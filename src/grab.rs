//! Le téléchargement dans la main : un fichier qui finit d'arriver se propose dans l'encoche, à glisser, ouvrir ou extraire.
//! Le système prévient ; rien ne tourne entre deux fichiers.
use crate::{services::spawn, state::*};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Ce qu'un clic fait de plus utile.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Open,
    Extract,
    Show, // un programme ne se lance pas d'un clic distrait ; plusieurs fichiers se voient ensemble
}
#[derive(Clone, Debug, PartialEq)]
pub struct Got {
    pub n: u64, // change à chaque arrivée
    pub files: Vec<PathBuf>,
    pub dir: bool, // un dossier qu'on vient d'extraire
    pub act: Do,
    pub busy: bool, // extraction en cours
    at: Instant,
}
impl Got {
    pub fn name(&self) -> String {
        match &self.files[..] {
            [f] => short(&f.file_name().unwrap_or_default().to_string_lossy(), 30),
            v => format!("{} fichiers", v.len()),
        }
    }
}
/// Coupé au milieu : la fin, qui dit ce que c'est vraiment, reste lisible.
fn short(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.into();
    }
    let tail = 10;
    let a: String = s.chars().take(max - tail - 1).collect();
    let b: String = s.chars().skip(n - tail).collect();
    format!("{}…{b}", a.trim_end())
}
/// Un numéro jamais repris, même quand l'annonce d'avant a disparu.
fn turn() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
/// Des arrivées rapprochées se prennent d'un seul geste.
const TOGETHER: Duration = Duration::from_secs(10);

fn low(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
/// Le nom provisoire d'un navigateur pendant qu'il télécharge.
fn partial(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        ".crdownload",
        ".part",
        ".partial",
        ".download",
        ".opdownload",
        ".tmp",
    ]
    .iter()
    .any(|e| n.ends_with(e))
        || [".com.", ".org."].iter().any(|h| n.starts_with(h))
}
fn archive(p: &Path) -> bool {
    let n = low(p);
    [
        ".zip", ".7z", ".rar", ".tar", ".tgz", ".tbz2", ".txz", ".tzst", ".tar.gz", ".tar.bz2",
        ".tar.xz", ".tar.zst",
    ]
    .iter()
    .any(|e| n.ends_with(e))
}
fn program(p: &Path) -> bool {
    let n = low(p);
    [
        ".exe",
        ".msi",
        ".bat",
        ".cmd",
        ".ps1",
        ".vbs",
        ".js",
        ".jse",
        ".wsf",
        ".scr",
        ".com",
        ".lnk",
        ".reg",
        ".hta",
        ".appimage",
        ".sh",
        ".run",
        ".desktop",
        ".jar",
        ".py",
        ".deb",
        ".rpm",
        ".flatpakref",
        ".msix",
        ".appx",
    ]
    .iter()
    .any(|e| n.ends_with(e))
}
fn best(v: &[PathBuf]) -> Do {
    match v {
        [f] if archive(f) => Do::Extract,
        [f] if !program(f) => Do::Open,
        _ => Do::Show,
    }
}

/// Ce que Lucarne écrit elle-même dans ce dossier est déjà annoncé ailleurs.
static OURS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
pub fn ours(p: &Path) {
    let mut v = OURS.lock().unwrap_or_else(|e| e.into_inner());
    v.push(p.to_owned());
    let n = v.len().saturating_sub(64);
    v.drain(..n);
}
/// Des fichiers semblent finis. Ils se proposent s'ils sont encore là, et pleins.
fn landed(s: &S, v: Vec<PathBuf>) {
    let mut v: Vec<PathBuf> = v
        .into_iter()
        .filter(|p| {
            let n = low(p);
            !n.starts_with('.')
                && !partial(&n)
                && p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
                && !OURS.lock().unwrap_or_else(|e| e.into_inner()).contains(p)
        })
        .collect();
    if v.is_empty() {
        return;
    }
    s.update(|d| {
        let old = d.got.as_ref();
        let n = turn();
        if let Some(g) = old.filter(|g| !g.dir && !g.busy && g.at.elapsed() < TOGETHER) {
            let mut all = g.files.clone();
            all.retain(|f| !v.contains(f));
            all.append(&mut v);
            v = all
        }
        d.got = Some(Arc::new(Got {
            n,
            act: best(&v),
            files: std::mem::take(&mut v),
            dir: false,
            busy: false,
            at: Instant::now(),
        }));
        true
    })
}
/// Supprimé ou rangé ailleurs : l'encoche ne tend pas un fichier qui n'est plus là.
fn gone(s: &S, p: &Path) {
    s.update(|d| {
        let Some(g) = d.got.as_mut().filter(|g| g.files.iter().any(|f| f == p)) else {
            return false;
        };
        let mut v = g.files.clone();
        v.retain(|f| f != p);
        if v.is_empty() {
            d.got = None
        } else {
            let g = Arc::make_mut(g);
            (g.act, g.files) = (best(&v), v)
        }
        true
    })
}
/// Le dossier des téléchargements. Rien si c'est tout le dossier personnel : le moindre fichier y passerait.
fn place() -> Option<PathBuf> {
    dirs::download_dir().filter(|d| Some(d) != dirs::home_dir().as_ref() && d.is_dir())
}
pub fn run(s: &S) {
    // Dossier déplacé, effacé ou sur un disque débranché : il est repris à son retour.
    loop {
        if let Some(d) = place() {
            follow(&d, |v| landed(s, v), |p| gone(s, &p));
        }
        std::thread::sleep(std::time::Duration::from_secs(300))
    }
}

/// Un changement dans le dossier, tel que le système le dit.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(windows, allow(dead_code))] // Windows ne dit que les changements de nom
enum Ev {
    New(String),
    Written(String),
    Renamed(String, String),
    Gone(String),
}
/// Reconnaît la fin d'un téléchargement parmi ces changements.
#[derive(Default)]
struct Judge {
    born: Vec<String>, // apparus ici, pas encore finis
}
impl Judge {
    fn see(&mut self, e: Ev) -> Option<String> {
        match e {
            Ev::New(n) => {
                self.born.retain(|x| *x != n);
                self.born.push(n);
                let k = self.born.len().saturating_sub(64);
                self.born.drain(..k);
                None
            }
            // Un fichier déjà là que l'on modifie n'est pas un téléchargement.
            Ev::Written(n) => {
                let new = self.born.contains(&n);
                // Annoncé une fois : l'enregistrer de nouveau n'en fait pas un autre téléchargement.
                self.born.retain(|x| *x != n);
                (new && !partial(&n)).then_some(n)
            }
            Ev::Renamed(a, b) => {
                self.born.retain(|x| *x != a && *x != b);
                (partial(&a) && !partial(&b)).then_some(b)
            }
            Ev::Gone(n) => {
                self.born.retain(|x| *x != n);
                None
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn follow(dir: &Path, f: impl Fn(Vec<PathBuf>), gone: impl Fn(PathBuf)) {
    use std::os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    };
    let raw = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return;
    };
    if raw < 0 {
        return;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mask = libc::IN_CREATE
        | libc::IN_CLOSE_WRITE
        | libc::IN_MOVE
        | libc::IN_DELETE
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF
        | libc::IN_ONLYDIR;
    if unsafe { libc::inotify_add_watch(raw, c.as_ptr(), mask) } < 0 {
        return;
    }
    let mut j = Judge::default();
    let mut ready: Vec<PathBuf> = vec![];
    let mut from: Vec<(u32, String)> = vec![]; // départs dont on attend l'arrivée
    // Aligné comme l'attend le noyau.
    let mut buf = [0u64; 1024];
    loop {
        let mut p = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Un navigateur touche plusieurs fois au même fichier en le finissant : on attend que cela se calme.
        let nap = if ready.is_empty() { -1 } else { 400 };
        if unsafe { libc::poll(&mut p, 1, nap) } == 0 {
            f(std::mem::take(&mut ready));
            continue;
        }
        const HEAD: usize = std::mem::size_of::<libc::inotify_event>();
        let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), size_of_val(&buf)) };
        if n <= 0 {
            match std::io::Error::last_os_error().kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => continue,
                _ => return,
            }
        }
        let b = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), n as usize) };
        let mut i = 0;
        while let Some(h) = b.get(i..i + HEAD) {
            let int = |k: usize| u32::from_ne_bytes([h[k], h[k + 1], h[k + 2], h[k + 3]]);
            let (mask, cookie, len) = (int(4), int(8), int(12) as usize);
            let name = b.get(i + HEAD..i + HEAD + len).unwrap_or_default();
            let name = name.split(|c| *c == 0).next().unwrap_or_default();
            let name = String::from_utf8_lossy(name).into_owned();
            i += HEAD + len;
            // Le dossier lui-même est parti.
            if mask & (libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED) != 0 {
                return;
            }
            if mask & libc::IN_ISDIR != 0 || name.is_empty() {
                continue;
            }
            let e = if mask & libc::IN_MOVED_FROM != 0 {
                from.push((cookie, name.clone()));
                if from.len() > 64 {
                    from.remove(0);
                }
                Ev::Gone(name)
            } else if mask & libc::IN_MOVED_TO != 0 {
                match from
                    .iter()
                    .position(|f| f.0 == cookie)
                    .map(|k| from.remove(k))
                {
                    Some((_, a)) => Ev::Renamed(a, name),
                    None => continue, // rangé ici à la main
                }
            } else if mask & libc::IN_DELETE != 0 {
                Ev::Gone(name)
            } else if mask & libc::IN_CREATE != 0 {
                Ev::New(name)
            } else {
                Ev::Written(name)
            };
            if let Ev::Gone(n) | Ev::Renamed(n, _) = &e {
                let x = dir.join(n);
                ready.retain(|p| *p != x);
                gone(x)
            }
            if let Some(x) = j.see(e).map(|n| dir.join(n)) {
                ready.retain(|p| *p != x);
                ready.push(x)
            }
        }
    }
}
#[cfg(windows)]
fn follow(dir: &Path, f: impl Fn(Vec<PathBuf>), gone: impl Fn(PathBuf)) {
    let mut j = Judge::default();
    let mut old = String::new();
    crate::sys::names(dir, |v| {
        let mut ready = vec![];
        for (what, name) in v {
            // Windows ne dit pas quand une écriture finit : seul le nom définitif d'un navigateur le montre.
            let e = match what {
                4 => {
                    old = name;
                    continue;
                }
                5 => Ev::Renamed(std::mem::take(&mut old), name),
                2 => Ev::Gone(name),
                _ => continue,
            };
            if let Ev::Gone(n) | Ev::Renamed(n, _) = &e {
                gone(dir.join(n))
            }
            ready.extend(j.see(e).map(|n| dir.join(n)))
        }
        if !ready.is_empty() {
            std::thread::sleep(Duration::from_millis(400));
            f(ready)
        }
    })
}

/// Déplie l'archive à côté d'elle, dans un dossier neuf à son nom. Elle-même ne bouge pas.
pub fn extract(s: &S, g: &Got) {
    let [f] = &g.files[..] else { return };
    let (f, n) = (f.clone(), g.n);
    let busy = move |s: &S, on: bool| {
        s.update(|d| {
            let Some(g) = d.got.as_mut().filter(|g| g.n == n) else {
                return false;
            };
            Arc::make_mut(g).busy = on;
            true
        })
    };
    busy(s, true);
    let s = s.clone();
    spawn("extraire", move || match unpack(&f) {
        Ok(dir) => {
            s.update(|d| {
                d.got = Some(Arc::new(Got {
                    n: turn(),
                    dir: dir.is_dir(),
                    act: Do::Open,
                    files: vec![dir],
                    busy: false,
                    at: Instant::now(),
                }));
                true
            });
        }
        Err(e) => {
            busy(&s, false);
            s.toast(e)
        }
    });
}
fn stem(p: &Path) -> String {
    let n = p.file_name().unwrap_or_default().to_string_lossy();
    let n = n.rsplit_once('.').map_or(&*n, |x| x.0);
    let n = n.strip_suffix(".tar").unwrap_or(n).trim();
    if n.is_empty() || n.starts_with('.') {
        "Archive".into()
    } else {
        n.into()
    }
}
/// Vide, avec un nom libre : rien n'est jamais remplacé.
fn unique(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    for n in 1..1000 {
        let p = dir.join(if n == 1 {
            name.to_owned()
        } else {
            format!("{name} ({n})")
        });
        match std::fs::create_dir(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            r => return r.map(|_| p),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}
fn unpack(f: &Path) -> Result<PathBuf, String> {
    let near = f.parent().ok_or("Ce fichier n'est plus là")?;
    if !f.is_file() {
        return Err("Ce fichier n'est plus là".into());
    }
    let name = stem(f);
    let to = unique(near, &name).map_err(|_| "Impossible d'écrire à côté de cette archive")?;
    let (mut done, mut found) = (false, false);
    for mut c in tools(f, &to) {
        // Ce qu'un premier essai manqué a laissé, un lien par exemple, ne doit pas guider le suivant.
        if found {
            let _ = std::fs::remove_dir_all(&to);
            if std::fs::create_dir(&to).is_err() {
                break;
            }
        }
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // sans console
        let Ok(x) = c.status() else { continue };
        found = true;
        if x.success() {
            done = true;
            break;
        }
    }
    let mut inside = std::fs::read_dir(&to)
        .into_iter()
        .flatten()
        .flatten()
        .collect::<Vec<_>>();
    if !done || inside.is_empty() {
        let _ = std::fs::remove_dir_all(&to); // le dossier créé juste au-dessus
        return Err(if found {
            "L'archive ne s'ouvre pas : protégée ou abîmée ?"
        } else {
            "Ton ordinateur ne sait pas ouvrir ce type d'archive"
        }
        .into());
    }
    #[cfg(windows)]
    if let Ok(mark) = std::fs::read(marked(f)) {
        stamp(&to, &mark)
    }
    // Une archive qui contient déjà un seul dossier du même nom n'en demande pas deux l'un dans l'autre.
    if inside.len() == 1
        && let Some(x) = inside.pop()
        && x.file_name().to_string_lossy() == name
        && x.file_type().is_ok_and(|t| t.is_dir())
    {
        return Ok(x.path());
    }
    Ok(to)
}
/// Là où Windows note qu'un fichier vient d'internet.
#[cfg(windows)]
fn marked(f: &Path) -> PathBuf {
    let mut z = f.as_os_str().to_owned();
    z.push(":Zone.Identifier");
    z.into()
}
/// Ce qui sort d'une archive venue d'internet en vient aussi : Windows prévient encore avant d'ouvrir un programme.
#[cfg(windows)]
fn stamp(d: &Path, mark: &[u8]) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => stamp(&e.path(), mark),
            Ok(t) if t.is_file() => {
                let f = e.path();
                if std::fs::write(marked(&f), mark).is_ok() {
                    continue;
                }
                // En lecture seule, il refuse aussi cette marque : le temps de l'écrire, il ne l'est plus.
                let Ok(was) = f.metadata().map(|m| m.permissions()) else {
                    continue;
                };
                let mut open = was.clone();
                open.set_readonly(false);
                if std::fs::set_permissions(&f, open).is_ok() {
                    let _ = std::fs::write(marked(&f), mark);
                    let _ = std::fs::set_permissions(&f, was);
                }
            }
            _ => {}
        }
    }
}
/// Ceux qui savent faire, le meilleur d'abord. Aucun n'écrit hors du dossier demandé, ni ne suit un lien posé par l'archive.
fn tools(f: &Path, to: &Path) -> Vec<Command> {
    let tar = |n: &str, more: &[&str]| {
        let mut c = Command::new(n);
        c.args(more).arg("-xf").arg(f).arg("-C").arg(to);
        c
    };
    // Un faux mot de passe : protégée, l'archive échoue tout de suite au lieu d'attendre qu'on le tape.
    let bsd = |n: &str| tar(n, &["--passphrase", "lucarne"]);
    if cfg!(windows) {
        return vec![bsd("tar.exe")];
    }
    let n = low(f);
    let zipped = [".zip", ".7z", ".rar"].iter().any(|e| n.ends_with(e));
    let other = if zipped {
        let mut c = Command::new("7z");
        let mut out = std::ffi::OsString::from("-o");
        out.push(to);
        c.args(["x", "-y", "-plucarne"]).arg(out).arg(f);
        c
    } else {
        tar("tar", &[])
    };
    vec![bsd("bsdtar"), other]
}

#[cfg(any(test, target_os = "linux"))]
impl Got {
    pub fn sample(files: &[&str]) -> Got {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        Got {
            n: 1,
            act: best(&files),
            files,
            dir: false,
            busy: false,
            at: Instant::now(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn la_fin_d_un_telechargement() {
        let mut j = Judge::default();
        let r = |a: &str, b: &str| Ev::Renamed(a.into(), b.into());
        assert_eq!(
            j.see(r("Non confirmé 12.crdownload", "a.pdf")).as_deref(),
            Some("a.pdf")
        );
        assert_eq!(j.see(r("a.zip.part", "a.zip")).as_deref(), Some("a.zip"));
        assert_eq!(
            j.see(r(".org.chromium.Chromium.x1", "b.png")).as_deref(),
            Some("b.png")
        );
        // Renommé, ou enregistré par un éditeur : ce n'est pas une arrivée.
        assert_eq!(j.see(r("a.pdf", "b.pdf")), None);
        assert_eq!(j.see(r("notes.txt.Xa81bQ", "notes.txt")), None);
        assert_eq!(j.see(r("a.crdownload", "b.crdownload")), None);
        // Écrit directement : seulement s'il vient d'apparaître.
        assert_eq!(j.see(Ev::Written("vieux.txt".into())), None);
        assert_eq!(j.see(Ev::New("neuf.txt".into())), None);
        assert!(j.see(Ev::Written("neuf.txt".into())).is_some());
        assert_eq!(j.see(Ev::Written("neuf.txt".into())), None, "une fois");
        // Firefox pose d'abord un fichier vide au nom définitif.
        j.see(Ev::New("f.pdf".into()));
        assert!(j.see(r("f.pdf.part", "f.pdf")).is_some());
        assert_eq!(j.see(Ev::Written("f.pdf".into())), None);
        j.see(Ev::Gone("neuf.txt".into()));
        assert_eq!(j.see(Ev::Written("neuf.txt".into())), None);
    }
    #[test]
    fn ce_qu_un_clic_fait() {
        let of = |v: &[&str]| Got::sample(v).act;
        assert_eq!(of(&["/d/a.pdf"]), Do::Open);
        assert_eq!(of(&["/d/a.TAR.gz"]), Do::Extract);
        assert_eq!(of(&["/d/facture.pdf.exe"]), Do::Show, "jamais lancé");
        assert_eq!(of(&["/d/a.zip", "/d/b.zip"]), Do::Show);
        // La vraie fin du nom se voit toujours.
        let n = Got::sample(&["/d/une facture au nom vraiment très long.pdf.exe"]).name();
        assert!(n.ends_with(".pdf.exe") && n.chars().count() <= 30, "{n}");
        assert_eq!(stem(Path::new("/d/src.tar.gz")), "src");
        assert_eq!(stem(Path::new("/d/.zip")), "Archive");
    }
    /// Supprimé, il n'est plus proposé ; les autres restent.
    #[test]
    fn disparu() {
        let s = Shared::demo();
        s.get().got = Some(Arc::new(Got::sample(&["/d/a.zip", "/d/b.zip"])));
        gone(&s, Path::new("/d/x"));
        gone(&s, Path::new("/d/a.zip"));
        assert_eq!(s.get().got.as_ref().map(|g| g.act), Some(Do::Extract));
        gone(&s, Path::new("/d/b.zip"));
        assert!(s.get().got.is_none());
    }
    /// Le vrai dossier, le vrai système : un fichier fini se propose, une archive se déplie sans rien remplacer.
    #[cfg(target_os = "linux")]
    #[test]
    fn pour_de_vrai() {
        let d = std::env::temp_dir().join(format!("lucarne-grab-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let at = d.clone();
        std::thread::spawn(move || {
            follow(
                &at,
                |v| {
                    let _ = tx.send(v);
                },
                |_| {},
            )
        });
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(d.join("x.crdownload"), "abc").unwrap();
        std::fs::rename(d.join("x.crdownload"), d.join("x.txt")).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).ok(),
            Some(vec![d.join("x.txt")])
        );
        if Command::new("tar").arg("--version").output().is_ok() {
            let ok = Command::new("tar")
                .arg("-cf")
                .arg(d.join("p.tar"))
                .arg("-C")
                .arg(&d)
                .arg("x.txt")
                .status();
            assert!(ok.unwrap().success());
            assert_eq!(unpack(&d.join("p.tar")), Ok(d.join("p")));
            assert_eq!(unpack(&d.join("p.tar")), Ok(d.join("p (2)")));
            assert!(d.join("p/x.txt").is_file());
            std::fs::write(d.join("faux.tar"), "rien").unwrap();
            assert!(unpack(&d.join("faux.tar")).is_err() && !d.join("faux").exists());
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
