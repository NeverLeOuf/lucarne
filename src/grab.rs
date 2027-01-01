//! Dans ta main : ce qui finit d'arriver (téléchargement, vidéo ou son exporté, capture) se propose dans l'encoche, à glisser,
//! ouvrir, extraire ou retoucher.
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
    Edit, // une capture : cacher un nom, alléger, avant de l'envoyer
    Show, // un programme ne se lance pas d'un clic distrait ; plusieurs fichiers se copient ensemble
}
#[derive(Clone, Debug, PartialEq)]
pub struct Got {
    pub n: u64, // change à chaque arrivée
    pub files: Vec<PathBuf>,
    pub dir: bool, // un dossier qu'on vient d'extraire
    pub act: Do,
    pub busy: bool, // extraction en cours
    /// Capture arrivée pendant qu'un outil de création visuelle était devant : Épingler passe devant.
    pub pin: bool,
    pub bytes: u64, // poids du lot, lu hors du fil de l'interface
    /// Un téléchargement : son annonce dure un peu plus longtemps.
    pub download: bool,
    at: Instant,
}
impl Got {
    pub fn name(&self) -> String {
        match &self.files[..] {
            [f] if pictured(f) => "Image copiée".into(),
            [f] if copied(f) => "Capture d'écran".into(),
            [f] if self.dir => {
                let path = f.to_string_lossy();
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy())
                    .filter(|n| !n.is_empty());
                short(name.as_deref().unwrap_or(path.as_ref()), 30)
            }
            [f] => short(&f.file_name().unwrap_or_default().to_string_lossy(), 30),
            [_, ..] => format!(
                "{} fichiers · {}",
                self.files.len(),
                crate::ui::human(self.bytes)
            ),
            [] => String::new(),
        }
    }
    /// L'image unique de cette annonce, s'il s'agit bien d'une image épinglable.
    pub fn image(&self) -> Option<&PathBuf> {
        match &self.files[..] {
            [f] if !self.dir && crate::pin::supported(f) => Some(f),
            _ => None,
        }
    }
    /// Encore dans la main : une minute, tant que l'annonce n'est pas finie.
    pub fn held(&self) -> bool {
        !self.busy && !self.files.is_empty() && self.at.elapsed() < Duration::from_secs(60)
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
/// Un fichier venu de Dolphin ou de la ligne de commande : l'encoche le propose comme un téléchargement.
pub fn offer(s: &S, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    s.update(|d| {
        d.got = Some(Arc::new(held(d, files, false, None)));
        true
    });
}
/// Un dossier copié : l'encoche propose de l'ouvrir, sans le prendre pour un fichier.
pub fn offer_dir(s: &S, dir: PathBuf) {
    s.update(|d| {
        d.got = Some(Arc::new(held(d, vec![dir], true, Some(Do::Open))));
        true
    });
}
/// Assez pour une sélection, trop peu pour coller un dossier entier par accident.
const LOT: usize = 32;
/// Ce qu'une copie désigne encore sur ce disque : un fichier, ou tout un lot. Le reste ne demande rien.
pub fn from_clip(c: &ClipEntry) -> Vec<PathBuf> {
    match c {
        ClipEntry::Text(t) => paths_in(t),
        ClipEntry::Files(v) => kept(v.iter().map(PathBuf::as_path)),
        ClipEntry::Image { .. } => vec![],
    }
}
/// Un seul dossier local encore là. Un mélange avec des fichiers garde les fichiers.
pub fn folder_in(c: &ClipEntry) -> Option<PathBuf> {
    match c {
        ClipEntry::Text(t) => folder_text(t),
        ClipEntry::Files(v) => match v.as_slice() {
            [p] if local_dir(p) => Some(p.clone()),
            _ => None,
        },
        ClipEntry::Image { .. } => None,
    }
}
fn folder_text(text: &str) -> Option<PathBuf> {
    if text.len() > 16 << 10 {
        return None;
    }
    let mut found = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let line = linked(listed(line));
        let p = resolve(line)?;
        if !local_dir(&p) || found.is_some() {
            return None;
        }
        found = Some(p);
    }
    found
}
fn local_dir(p: &Path) -> bool {
    !far(&p.to_string_lossy()) && p.is_absolute() && p.is_dir()
}
/// Vrai si la main tient déjà chacun de ces fichiers : les reprendre ferait une boucle.
pub fn already(g: &Got, files: &[PathBuf]) -> bool {
    g.held() && !files.is_empty() && files.iter().all(|f| g.files.iter().any(|h| h == f))
}
fn paths_in(text: &str) -> Vec<PathBuf> {
    if text.len() > 16 << 10 {
        return vec![];
    }
    let mut raw = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let line = linked(listed(line));
        match resolve(line) {
            Some(p) => raw.push(p),
            // Un chemin réseau, ou une ligne qui n'en est pas un : dans le second cas, ce n'est pas une liste de fichiers.
            None if pathish(line) => {}
            None => return vec![],
        }
        if raw.len() > LOT {
            return vec![];
        }
    }
    kept(raw.iter().map(PathBuf::as_path))
}
/// `[nom](file:///chemin)` : le chemin réel, pas le libellé.
fn linked(line: &str) -> &str {
    let t = line.trim();
    let Some(rest) = t.strip_prefix('[') else {
        return t;
    };
    let Some(i) = rest.find("](") else {
        return t;
    };
    rest[i + 2..]
        .strip_suffix(')')
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .unwrap_or(t)
}
/// `- chemin` ou `* chemin` : la puce d'une liste, pas le début du nom.
fn listed(line: &str) -> &str {
    let t = line.trim();
    t.strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))
        .unwrap_or(t)
        .trim()
}
fn unquote(t: &str) -> &str {
    let b = t.as_bytes();
    if b.len() >= 2
        && ((b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\''))
    {
        t[1..t.len() - 1].trim()
    } else {
        t
    }
}
fn pathish(t: &str) -> bool {
    let t = unquote(t);
    far(t)
        || t.starts_with('/')
        || t.starts_with('~')
        || t.starts_with("file:")
        || t.as_bytes().get(1) == Some(&b':')
}
fn resolve(t: &str) -> Option<PathBuf> {
    let t = unquote(t);
    if t.is_empty() || t.len() > 512 || far(t) {
        return None;
    }
    let p = if let Some(u) = t.strip_prefix("file://") {
        from_file_url(u)?
    } else if let Some(rest) = t.strip_prefix("~/").or_else(|| t.strip_prefix("~\\")) {
        dirs::home_dir()?.join(rest)
    } else if t == "~" {
        return None;
    } else {
        PathBuf::from(t)
    };
    (!far(&p.to_string_lossy()) && p.is_absolute()).then_some(p)
}
/// `\\serveur\fichier` ou `//serveur/fichier` : le lire donnerait un mot de passe au réseau.
fn far(t: &str) -> bool {
    t.len() > 1 && t.chars().take(2).all(|c| c == '/' || c == '\\')
}
fn from_file_url(u: &str) -> Option<PathBuf> {
    // Sous Windows, `file://C:\…` et `file://C:/…` n'ont pas d'hôte : la lettre de lecteur n'en est pas un.
    #[cfg(windows)]
    if drive_path(u) {
        let path = crate::services::unescape(&u.replace('\\', "/"));
        return Some(PathBuf::from(path));
    }
    let slash = u.find('/')?;
    let host = &u[..slash];
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    let path = crate::services::unescape(&u[slash..]);
    #[cfg(windows)]
    let path = path
        .strip_prefix('/')
        .filter(|w| w.as_bytes().get(1) == Some(&b':'))
        .map(str::to_owned)
        .unwrap_or(path);
    Some(PathBuf::from(path))
}
#[cfg(windows)]
fn drive_path(u: &str) -> bool {
    let b = u.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}
fn kept<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if out.len() == LOT {
            break;
        }
        if far(&p.to_string_lossy()) || !p.is_absolute() || !p.is_file() {
            continue;
        }
        if out.iter().any(|h| h == p) {
            continue;
        }
        out.push(p.to_path_buf());
    }
    out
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
    // Windows donne le chemin depuis le dossier suivi.
    let n = name.rsplit('\\').next().unwrap_or(name).to_lowercase();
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
pub fn archive(p: &Path) -> bool {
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
        [f] if capture(f) => Do::Edit,
        [f] if archive(f) => Do::Extract,
        [f] if !program(f) => Do::Open,
        _ => Do::Show,
    }
}
/// Outil où l'on a souvent besoin de revoir la capture sans quitter le geste.
pub fn visual(app: &str) -> bool {
    let a = app.to_ascii_lowercase();
    ["blender", "krita", "gimp", "figma", "inkscape", "kdenlive"]
        .iter()
        .any(|n| {
            a.split(|c: char| !c.is_ascii_alphanumeric())
                .any(|p| p == *n)
        })
}
fn pin_now(d: &Data, files: &[PathBuf]) -> bool {
    let [f] = files else {
        return false;
    };
    capture(f) && d.windows.iter().any(|w| w.active && visual(&w.app))
}
fn held(d: &Data, files: Vec<PathBuf>, dir: bool, act: Option<Do>) -> Got {
    let act = act.unwrap_or_else(|| best(&files));
    Got {
        n: turn(),
        pin: !dir && pin_now(d, &files),
        act,
        dir,
        busy: false,
        bytes: files
            .iter()
            .filter_map(|p| p.metadata().ok().map(|m| m.len()))
            .sum(),
        download: false,
        at: Instant::now(),
        files,
    }
}
/// Le fichier transformé reprend la main, prêt à glisser ou à copier.
pub fn keep(s: &S, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    s.update(|d| {
        crate::shelf::put(s, d, files.clone(), None);
        d.got = Some(Arc::new(held(d, files, false, None)));
        true
    });
}

/// Une capture seulement copiée : elle attend en mémoire vive, sous un nom qui ne dit rien à personne.
pub fn copied(p: &Path) -> bool {
    low(p).starts_with("clip-") && p.parent() == Some(&session())
}
/// Une image venue d'une page, pas d'un outil de capture.
pub fn pictured(p: &Path) -> bool {
    PAGE.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|f| f == p)
}
static PAGE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// « Copier l'image » : le fichier de session passe dans la main, prêt à épingler, retoucher ou glisser.
pub fn pictured_offer(s: &S, p: PathBuf) {
    {
        let mut v = PAGE.lock().unwrap_or_else(|e| e.into_inner());
        if !v.iter().any(|f| f == &p) {
            v.push(p.clone());
        }
        let n = v.len().saturating_sub(32);
        v.drain(..n);
    }
    let held = s.get().got.clone();
    if held
        .as_ref()
        .is_some_and(|g| already(g, std::slice::from_ref(&p)))
    {
        return;
    }
    offer(s, vec![p]);
}
/// Ce qui ne vaut que pour cette session : en mémoire vive, vidé à la fermeture.
pub fn session() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lucarne")
}
fn capture(p: &Path) -> bool {
    let is = |s: &str| {
        ["screenshot", "capture d", "captures d"]
            .iter()
            .any(|w| s.contains(w))
    };
    crate::shelf::picture(p)
        && (copied(p)
            || is(&low(p))
            || p.parent().is_some_and(|d| {
                let n = low(d);
                is(&n) || n == "captures"
            }))
}
fn film(p: &Path) -> bool {
    [".mp4", ".mkv", ".mov", ".webm", ".avi", ".m4v"]
        .iter()
        .any(|e| low(p).ends_with(e))
}
/// Ce qui s'enregistre au fil du temps : un film ou un son, jamais une image.
#[cfg(any(target_os = "linux", windows))]
fn tape(p: &Path) -> bool {
    film(p)
        || [".wav", ".flac", ".mp3", ".ogg", ".opus", ".m4a", ".aiff"]
            .iter()
            .any(|e| low(p).ends_with(e))
}
/// Ce qui reste sur ce disque, en Go.
#[cfg(target_os = "linux")]
fn free(p: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut v = unsafe { std::mem::zeroed::<libc::statvfs>() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut v) } == 0)
        .then(|| v.f_bavail * v.f_frsize / 1_000_000_000)
}
#[cfg(windows)]
fn free(p: &Path) -> Option<u64> {
    crate::sys::disk_free(p)
}
/// En dessous, un enregistrement peut s'arrêter avant la fin.
#[cfg(any(target_os = "linux", windows, test))]
const TIGHT: u64 = 5;
/// Ce qui s'écrit en ce moment, et la place qu'il lui reste. Dit une fois, quand elle vient à manquer pendant une prise.
#[cfg(any(target_os = "linux", windows, test))]
fn rolls(s: &S, v: &[PathBuf], left: Option<u64>, told: &std::sync::atomic::AtomicBool) {
    let mut say = None;
    if v.is_empty() {
        told.store(false, std::sync::atomic::Ordering::Relaxed)
    }
    s.update(|d| {
        let low = left.filter(|n| *n < TIGHT);
        let c = d.rolling != v || d.low != low;
        (d.rolling, d.low) = (v.to_vec(), low);
        // Le micro peut s'ouvrir après le film : c'est à la prise qu'on le dit.
        if low.is_some() && d.take() && !told.swap(true, std::sync::atomic::Ordering::Relaxed) {
            say = low
        }
        c
    });
    if let Some(n) = say {
        s.toast(match n {
            0 => "Le disque est presque plein : ton enregistrement peut s'arrêter".into(),
            n => format!("Il reste {n} Go : ton enregistrement peut s'arrêter"),
        })
    }
}
/// Ce qu'une personne crée : le reste d'un dossier de projet (réglages, sauvegardes) ne regarde qu'elle.
fn made(p: &Path) -> bool {
    film(p)
        || [
            ".gif", ".png", ".jpg", ".jpeg", ".webp", ".avif", ".tif", ".tiff", ".svg", ".pdf",
            ".wav", ".flac", ".mp3", ".ogg", ".opus", ".m4a", ".aiff",
        ]
        .iter()
        .any(|e| low(p).ends_with(e))
}
/// Copié d'ailleurs, un fichier garde sa date ; exporté, il vient d'être écrit.
fn now(p: &Path) -> bool {
    let age = p.metadata().and_then(|m| m.modified()).map(|t| t.elapsed());
    // Une horloge remise à l'heure peut le dater de demain.
    age.is_ok_and(|a| a.map_or(true, |a| a < Duration::from_secs(60)))
}
/// Le numéro d'une image dans une suite : « plan_0042.png ». Un rendu 3D en pose une par minute pendant des heures.
fn frame(p: &Path) -> Option<(PathBuf, u64)> {
    let n = p.file_stem()?.to_str()?;
    let k = n.trim_end_matches(|c: char| c.is_ascii_digit());
    let d = &n[k.len()..];
    (4..=8)
        .contains(&d.len())
        .then(|| Some((p.with_file_name(k), d.parse().ok()?)))?
}
/// Ce qu'on garde de ce qui vient de finir, hors des téléchargements : la première image d'une suite, jamais les suivantes.
fn worth(v: Vec<PathBuf>, last: &mut Option<(PathBuf, u64)>) -> Vec<PathBuf> {
    v.into_iter()
        .filter(|p| {
            if !made(p) || !now(p) {
                return false;
            }
            // Deux captures prises à une seconde d'écart se suivent aussi, mais on les a voulues toutes les deux.
            let Some(f) = frame(p).filter(|_| !capture(p)) else {
                return true;
            };
            let follows = last
                .as_ref()
                .is_some_and(|l| l.0 == f.0 && f.1 == l.1.wrapping_add(1));
            *last = Some(f);
            !follows
        })
        .collect()
}
/// Une capture vient d'être copiée, par un outil de capture et pas depuis une page.
#[cfg(any(target_os = "linux", windows))]
pub fn captured(s: &S, p: PathBuf) {
    // Enregistrée aussi dans un dossier, elle s'annonce par là.
    std::thread::sleep(Duration::from_millis(600));
    let twin = s.get().got.as_ref().is_some_and(|g| {
        // Une capture déjà copiée juste avant n'est pas celle-ci.
        g.act == Do::Edit
            && g.at.elapsed() < Duration::from_secs(2)
            && !g.files.iter().any(|f| copied(f))
    });
    if !twin {
        landed(s, vec![p])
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
    landed_in(s, v, dirs::download_dir().as_deref())
}
/// `down` : le dossier des téléchargements.
fn landed_in(s: &S, v: Vec<PathBuf>, down: Option<&Path>) {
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
        let n = turn();
        if let Some(g) = d
            .got
            .as_ref()
            .filter(|g| !g.dir && !g.busy && g.at.elapsed() < TOGETHER)
        {
            let mut all = g.files.clone();
            // OBS récrit son .mkv en .mp4 : c'est le même film. Et une capture copiée chasse la précédente.
            let same = |a: &Path, b: &Path| {
                film(a) && film(b) && a.with_extension("") == b.with_extension("")
            };
            all.retain(|f| !copied(f) && !v.iter().any(|x| x == f || copied(x) || same(f, x)));
            all.append(&mut v);
            v = all
        }
        let mut g = held(d, std::mem::take(&mut v), false, None);
        g.n = n;
        g.download = g.files.iter().any(|f| f.parent() == down);
        d.got = Some(Arc::new(g));
        true
    })
}
/// Supprimé ou rangé ailleurs, lui ou son dossier : l'encoche ne tend pas un fichier qui n'est plus là.
fn gone(s: &S, p: &Path) {
    s.update(|d| {
        let Some(g) = d
            .got
            .as_mut()
            .filter(|g| g.files.iter().any(|f| f.starts_with(p)))
        else {
            return false;
        };
        let mut v = g.files.clone();
        v.retain(|f| !f.starts_with(p));
        if v.is_empty() {
            d.got = None
        } else {
            let g = Arc::make_mut(g);
            (g.act, g.files, g.pin) = (best(&v), v, false)
        }
        true
    })
}
/// Les dossiers suivis, et jusqu'à quelle profondeur. Jamais tout le dossier personnel : le moindre fichier y passerait.
fn places() -> Vec<(PathBuf, u8)> {
    let home = dirs::home_dir();
    [
        (dirs::download_dir(), 0),
        (dirs::video_dir(), 2),
        (dirs::picture_dir(), 2),
        (dirs::audio_dir(), 2),
    ]
    .into_iter()
    .filter_map(|(d, n)| Some((d?, n)))
    .filter(|(d, _)| Some(d) != home.as_ref())
    .collect()
}
pub fn run(s: &S) {
    let last = Mutex::new(None);
    let done = |v: Vec<PathBuf>| {
        let down = dirs::download_dir();
        let (mut a, b): (Vec<_>, Vec<_>) =
            v.into_iter().partition(|p| p.parent() == down.as_deref());
        a.extend(worth(
            b,
            &mut last.lock().unwrap_or_else(|e| e.into_inner()),
        ));
        landed(s, a)
    };
    #[cfg(any(target_os = "linux", windows))]
    let told = std::sync::atomic::AtomicBool::new(false);
    // Dossier déplacé, effacé ou sur un disque débranché : il est repris à son retour.
    loop {
        let t = Instant::now();
        #[cfg(any(target_os = "linux", windows))]
        {
            follow(&places(), &done, &|p| gone(s, &p), &|v| {
                rolls(s, v, v.first().and_then(|p| free(p)), &told)
            });
            rolls(s, &[], None, &told)
        }
        std::thread::sleep(again(t))
    }
}
/// Un dossier suivi depuis un moment vient de partir : les autres se reprennent aussitôt. Introuvables, ils peuvent attendre.
fn again(since: Instant) -> Duration {
    Duration::from_secs(if since.elapsed() > Duration::from_secs(5) {
        2
    } else {
        300
    })
}

/// Un changement dans le dossier, tel que le système le dit.
#[derive(Clone, Debug, PartialEq)]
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

/// Un dossier suivi, avec ce qu'il lui reste de profondeur.
#[cfg(target_os = "linux")]
struct Spot {
    dir: PathBuf,
    deep: u8,
    root: bool,
    judge: Judge,
}
/// Dossiers de travail d'un logiciel : ce qui s'y écrit ne se montre pas.
fn backstage(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.')
        || [
            "cache", "proxy", "proxies", "preview", "backup", "autosave", "thumb",
        ]
        .iter()
        .any(|w| n.contains(w))
}
#[cfg(target_os = "linux")]
fn watch(
    fd: i32,
    spots: &mut std::collections::HashMap<i32, Spot>,
    dir: PathBuf,
    deep: u8,
    root: bool,
) {
    use std::os::unix::ffi::OsStrExt;
    // Une grande photothèque ne remplit pas la mémoire du noyau.
    const MOST: usize = 256;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return;
    };
    let mask = libc::IN_CREATE
        | libc::IN_CLOSE_WRITE
        | libc::IN_MOVE
        | libc::IN_DELETE
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF
        | libc::IN_ONLYDIR;
    if spots.len() >= MOST {
        return;
    }
    let w = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), mask) };
    // Deux réglages du bureau peuvent mener au même dossier.
    if w < 0 || spots.contains_key(&w) {
        return;
    }
    if deep > 0 {
        let mut v: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| !backstage(&e.file_name().to_string_lossy()))
            .map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path()))
            .collect();
        v.sort_by(|a, b| b.cmp(a)); // les plus récents d'abord, s'il n'y a pas de place pour tous
        spots.insert(
            w,
            Spot {
                dir,
                deep,
                root,
                judge: Judge::default(),
            },
        );
        for (_, d) in v {
            watch(fd, spots, d, deep - 1, false)
        }
    } else {
        spots.insert(
            w,
            Spot {
                dir,
                deep,
                root,
                judge: Judge::default(),
            },
        );
    }
}
/// Rend la main quand un des dossiers demandés s'en va.
#[cfg(target_os = "linux")]
fn follow(
    dirs: &[(PathBuf, u8)],
    f: &dyn Fn(Vec<PathBuf>),
    gone: &dyn Fn(PathBuf),
    rolls: &dyn Fn(&[PathBuf]),
) {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let raw = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    if raw < 0 {
        return;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut spots = std::collections::HashMap::<i32, Spot>::new();
    for (d, deep) in dirs {
        watch(raw, &mut spots, d.clone(), *deep, true)
    }
    if spots.is_empty() {
        return;
    }
    let mut ready: Vec<PathBuf> = vec![];
    // Films et sons créés ici et pas encore refermés : un enregistrement, ou un export.
    let mut tapes: Vec<PathBuf> = vec![];
    let mut from: Vec<(u32, i32, String)> = vec![]; // départs dont on attend l'arrivée
    // Aligné comme l'attend le noyau.
    let mut buf = [0u64; 1024];
    loop {
        let mut p = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Un navigateur touche plusieurs fois au même fichier en le finissant : on attend que cela se calme.
        // Pendant qu'un film s'écrit, un coup d'œil à la place qui reste, deux fois par minute.
        let nap = match (ready.is_empty(), tapes.is_empty()) {
            (false, _) => 400,
            (_, false) => 30_000,
            _ => -1,
        };
        if unsafe { libc::poll(&mut p, 1, nap) } == 0 {
            if ready.is_empty() {
                rolls(&tapes)
            } else {
                f(std::mem::take(&mut ready))
            }
            continue;
        }
        let was = tapes.clone();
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
            let (wd, mask, cookie, len) = (int(0) as i32, int(4), int(8), int(12) as usize);
            let name = b.get(i + HEAD..i + HEAD + len).unwrap_or_default();
            let name = name.split(|c| *c == 0).next().unwrap_or_default();
            let name = String::from_utf8_lossy(name).into_owned();
            i += HEAD + len;
            // Trop de changements d'un coup, le noyau en a perdu : une fin a pu passer, on ne se tait pas pour rien.
            if mask & libc::IN_Q_OVERFLOW != 0 {
                tapes.clear()
            }
            let Some(at) = spots.get_mut(&wd) else {
                continue;
            };
            // Le dossier lui-même est parti. Un dossier de projet s'oublie ; un des principaux se cherche de nouveau.
            if mask & (libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED) != 0 {
                if at.root {
                    return;
                }
                if let Some(gone) = spots.remove(&wd) {
                    tapes.retain(|p| !p.starts_with(&gone.dir));
                }
                unsafe { libc::inotify_rm_watch(raw, wd) };
                continue;
            }
            if name.is_empty() {
                continue;
            }
            if mask & libc::IN_ISDIR != 0 {
                let (x, left) = (at.dir.join(&name), at.deep);
                let calls = !backstage(&name);
                // Renommé, il garde son numéro chez le noyau : l'oublier avec ses sous-dossiers avant de le reprendre
                // sous son nouveau nom.
                if mask & (libc::IN_MOVED_FROM | libc::IN_DELETE) != 0 {
                    spots.retain(|wd, s| {
                        let keep = s.root || !s.dir.starts_with(&x);
                        if !keep {
                            unsafe { libc::inotify_rm_watch(raw, *wd) };
                        }
                        keep
                    });
                    ready.retain(|p| !p.starts_with(&x));
                    tapes.retain(|p| !p.starts_with(&x));
                    gone(x);
                    continue;
                }
                if mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0 && left > 0 && calls {
                    watch(raw, &mut spots, x, left - 1, false)
                }
                continue;
            }
            let e = if mask & libc::IN_MOVED_FROM != 0 {
                from.push((cookie, wd, name.clone()));
                if from.len() > 64 {
                    from.remove(0);
                }
                Ev::Gone(name)
            } else if mask & libc::IN_MOVED_TO != 0 {
                match from
                    .iter()
                    .position(|f| (f.0, f.1) == (cookie, wd))
                    .map(|k| from.remove(k))
                {
                    Some((_, _, a)) => Ev::Renamed(a, name),
                    None => continue, // rangé ici à la main
                }
            } else if mask & libc::IN_DELETE != 0 {
                Ev::Gone(name)
            } else if mask & libc::IN_CREATE != 0 {
                Ev::New(name)
            } else {
                Ev::Written(name)
            };
            match &e {
                Ev::New(n) => {
                    use std::os::unix::fs::MetadataExt;
                    let x = at.dir.join(n);
                    // Un lien, un tube nommé ou un second nom donné à un fichier n'ouvre pas la prise : rien ne dirait sa fin.
                    if tape(&x)
                        && !tapes.contains(&x)
                        && x.symlink_metadata()
                            .is_ok_and(|m| m.is_file() && m.nlink() < 2)
                    {
                        tapes.push(x)
                    }
                }
                Ev::Written(n) => {
                    let x = at.dir.join(n);
                    tapes.retain(|p| *p != x)
                }
                Ev::Gone(n) | Ev::Renamed(n, _) => {
                    let x = at.dir.join(n);
                    ready.retain(|p| *p != x);
                    tapes.retain(|p| *p != x);
                    gone(x)
                }
            }
            if let Some(x) = at.judge.see(e).map(|n| at.dir.join(n)) {
                ready.retain(|p| *p != x);
                ready.push(x)
            }
        }
        if tapes != was {
            rolls(&tapes)
        }
    }
}
/// Un fil par dossier : Windows n'en surveille qu'un à la fois. Chacun reprend le sien quand il revient.
#[cfg(windows)]
fn follow(
    dirs: &[(PathBuf, u8)],
    f: &(dyn Fn(Vec<PathBuf>) + Sync),
    gone: &(dyn Fn(PathBuf) + Sync),
    rolls: &(dyn Fn(&[PathBuf]) + Sync),
) {
    std::thread::scope(|t| {
        for (d, deep) in dirs {
            t.spawn(move || {
                loop {
                    let t = Instant::now();
                    let _ = crate::guard::catch(|| one(d, *deep, f, gone, rolls));
                    std::thread::sleep(again(t))
                }
            });
        }
    })
}
/// L'essai attend que le dossier soit vraiment suivi, avant d'y poser un fichier.
#[cfg(all(windows, test))]
static WATCH_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Un fichier encore tenu, ou dont la taille vient de bouger, n'est pas fini.
#[cfg(windows)]
fn busy(p: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const TAKEN: i32 = 32; // ERROR_SHARING_VIOLATION
    match std::fs::OpenOptions::new().read(true).share_mode(0).open(p) {
        Ok(_) => false,
        Err(e) => e.raw_os_error() == Some(TAKEN) || p.exists(),
    }
}
#[cfg(windows)]
fn settled(p: &Path) -> bool {
    if partial(&low(p)) || busy(p) {
        return false;
    }
    let Ok(a) = p.metadata() else {
        return false;
    };
    if !a.is_file() || a.len() == 0 {
        return false;
    }
    std::thread::sleep(Duration::from_millis(200));
    p.metadata()
        .is_ok_and(|b| b.is_file() && b.len() == a.len() && b.len() > 0)
        && !busy(p)
}
/// Assez près du dossier suivi, et pas dans les coulisses d'un logiciel. `name` : son chemin depuis ce dossier.
#[cfg(any(windows, test))]
fn fits(name: &str, deep: u8) -> bool {
    let mut v = name.split('\\');
    v.next_back();
    let mut n = 0;
    v.all(|d| {
        n += 1;
        n <= deep && !backstage(d)
    })
}
/// Ce qui est déjà là : un changement manqué se retrouve en relisant le dossier, sans reprendre l'existant.
#[cfg(windows)]
fn beneath(dir: &Path, deep: u8) -> Vec<PathBuf> {
    fn walk(at: &Path, prefix: &str, left: u8, deep: u8, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(at) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let rel = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}\\{name}")
            };
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if left > 0 && !backstage(&name) {
                    walk(&p, &rel, left - 1, deep, out);
                }
            } else if fits(&rel, deep) {
                out.push(p);
            }
        }
    }
    let mut out = vec![];
    walk(dir, "", deep, deep, &mut out);
    out
}
#[cfg(windows)]
fn hold(open: &mut Vec<PathBuf>, tapes: &mut Vec<PathBuf>, shown: &[PathBuf], p: PathBuf) {
    if partial(&low(&p)) || shown.iter().any(|s| same(s, &p)) {
        return;
    }
    if !open.iter().any(|o| same(o, &p)) {
        open.push(p.clone());
        let k = open.len().saturating_sub(64);
        open.drain(..k);
    }
    if tape(&p) && !tapes.iter().any(|t| same(t, &p)) {
        tapes.push(p);
    }
}
/// Windows ne distingue pas la casse : le même fichier peut arriver sous deux écritures.
#[cfg(windows)]
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .replace('/', "\\")
        .eq_ignore_ascii_case(&b.to_string_lossy().replace('/', "\\"))
}
#[cfg(windows)]
fn remember(known: &mut Vec<PathBuf>, p: &Path) {
    if !known.iter().any(|k| same(k, p)) {
        known.push(p.to_owned());
    }
}
#[cfg(windows)]
fn under(p: &Path, root: &Path) -> bool {
    let p = p.to_string_lossy().replace('/', "\\");
    let root = root.to_string_lossy().replace('/', "\\");
    p.eq_ignore_ascii_case(&root)
        || p.len() > root.len()
            && p.as_bytes().get(root.len()) == Some(&b'\\')
            && p[..root.len()].eq_ignore_ascii_case(&root)
}
#[cfg(windows)]
fn rebase_path(p: &mut PathBuf, from: &Path, to: &Path) {
    if !under(p, from) {
        return;
    }
    let path = p.to_string_lossy().replace('/', "\\");
    let root = from.to_string_lossy().replace('/', "\\");
    let rest = path.get(root.len()..).unwrap_or("");
    *p = to.join(rest.trim_start_matches('\\'));
}
/// Un dossier renommé : le fichier déjà proposé ne se remontre pas sous son nouveau chemin.
#[cfg(windows)]
fn moved_shown(shown: &mut [PathBuf], p: &Path) -> bool {
    let Some(name) = p.file_name() else {
        return false;
    };
    if let Some(old) = shown
        .iter_mut()
        .find(|s| !s.exists() && s.file_name() == Some(name))
    {
        *old = p.to_owned();
        true
    } else {
        shown.iter().any(|s| same(s, p))
    }
}
/// Un fichier né pendant qu'on traitait le lot d'avant : Windows ne le redit pas.
#[cfg(windows)]
fn catch_up(
    dir: &Path,
    deep: u8,
    known: &mut Vec<PathBuf>,
    open: &mut Vec<PathBuf>,
    tapes: &mut Vec<PathBuf>,
    shown: &mut [PathBuf],
) -> bool {
    let mut found = false;
    for p in beneath(dir, deep) {
        if !known.iter().any(|k| same(k, &p)) {
            known.push(p.clone());
            if !moved_shown(shown, &p) {
                hold(open, tapes, shown, p);
                found = true;
            }
        }
    }
    known.retain(|p| p.exists());
    found
}
#[cfg(windows)]
fn one(
    dir: &Path,
    deep: u8,
    f: &dyn Fn(Vec<PathBuf>),
    gone: &dyn Fn(PathBuf),
    rolls: &dyn Fn(&[PathBuf]),
) {
    let mut j = Judge::default();
    let mut old = String::new();
    let mut open: Vec<PathBuf> = vec![]; // apparus, encore en écriture
    let mut tapes: Vec<PathBuf> = vec![];
    let Some(mut seen) = crate::sys::DirWatch::open(dir, deep > 0) else {
        return;
    };
    // Armer la lecture avant de photographier le dossier : sinon un fichier né entre les deux est déjà « connu » et jamais proposé.
    let _ = seen.wait(Some(Duration::ZERO));
    // Déjà là au départ : on ne les propose pas. Un fichier né pendant qu'on traitait le lot d'avant, si.
    let mut known = beneath(dir, deep);
    #[cfg(test)]
    WATCH_READY.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut told: Vec<PathBuf> = vec![];
    let mut shown: Vec<PathBuf> = vec![];
    loop {
        // Fermer un film ne prévient pas toujours : tant qu'il s'écrit, on revérifie.
        let nap = (!tapes.is_empty() || !open.is_empty()).then_some(Duration::from_secs(1));
        let v = match seen.wait(nap) {
            Ok(Some(v)) => v,
            Err(()) => return,
            Ok(None) => {
                let mut ready = vec![];
                let found = catch_up(dir, deep, &mut known, &mut open, &mut tapes, &mut shown);
                if found && !open.is_empty() {
                    std::thread::sleep(Duration::from_millis(400));
                }
                open.retain(|p| {
                    if settled(p) {
                        ready.push(p.clone());
                        false
                    } else {
                        p.exists()
                    }
                });
                tapes.retain(|p| p.exists() && busy(p));
                // La place qui reste se relit tant que ça s'écrit, même si la liste n'a pas bougé.
                if tapes != told || !tapes.is_empty() {
                    rolls(&tapes);
                    told = tapes.clone();
                }
                if !ready.is_empty() {
                    ready.sort();
                    ready.dedup();
                    ready.retain(|p| !shown.iter().any(|s| same(s, p)));
                    shown.extend(ready.iter().cloned());
                    if !ready.is_empty() {
                        f(ready);
                    }
                }
                continue;
            }
        };
        let mut ready = vec![];
        // Trop de changements d'un coup, Windows en a perdu : ce qu'on attendait est peut-être fini.
        let mut look = v.is_empty();
        for (what, name) in v {
            if !fits(&name, deep) && what != 4 {
                if what == 5 {
                    let _ = std::mem::take(&mut old);
                }
                continue;
            }
            let e = match what {
                4 => {
                    old = name;
                    continue;
                }
                5 => Ev::Renamed(std::mem::take(&mut old), name),
                2 => Ev::Gone(name),
                1 => {
                    let p = dir.join(&name);
                    if p.is_dir() {
                        continue;
                    }
                    let _ = j.see(Ev::New(name.clone()));
                    remember(&mut known, &p);
                    hold(&mut open, &mut tapes, &shown, p);
                    look = true;
                    continue;
                }
                3 => {
                    let p = dir.join(&name);
                    if open.iter().any(|o| same(o, &p)) || tape(&p) {
                        remember(&mut known, &p);
                        hold(&mut open, &mut tapes, &shown, p);
                        look = true;
                    }
                    continue;
                }
                _ => continue,
            };
            if let Ev::Gone(n) = &e {
                let x = dir.join(n);
                open.retain(|p| !under(p, &x));
                tapes.retain(|p| !under(p, &x));
                shown.retain(|p| !under(p, &x));
                known.retain(|p| !under(p, &x));
                gone(x)
            }
            if let Ev::Renamed(a, b) = &e {
                let (from, to) = (dir.join(a), dir.join(b));
                for p in open
                    .iter_mut()
                    .chain(tapes.iter_mut())
                    .chain(shown.iter_mut())
                    .chain(known.iter_mut())
                {
                    rebase_path(p, &from, &to);
                }
                gone(from);
                remember(&mut known, &to);
                if to.is_file() {
                    hold(&mut open, &mut tapes, &shown, to);
                }
            }
            ready.extend(j.see(e).map(|n| dir.join(n)).filter(|p| settled(p)))
        }
        if catch_up(dir, deep, &mut known, &mut open, &mut tapes, &mut shown) {
            look = true;
        }
        if !ready.is_empty() || look && !open.is_empty() {
            std::thread::sleep(Duration::from_millis(400));
            open.retain(|p| {
                if settled(p) {
                    ready.push(p.clone());
                    tapes.retain(|t| !same(t, p));
                    false
                } else {
                    p.exists()
                }
            });
        }
        if tapes != told {
            rolls(&tapes);
            told = tapes.clone();
        }
        if !ready.is_empty() {
            ready.sort();
            ready.dedup();
            ready.retain(|p| !shown.iter().any(|s| same(s, p)));
            shown.extend(ready.iter().cloned());
            if !ready.is_empty() {
                f(ready)
            }
        }
    }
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
            let folder = dir.is_dir();
            s.update(|d| {
                d.got = Some(Arc::new(held(d, vec![dir.clone()], folder, Some(Do::Open))));
                crate::shelf::put(&s, d, vec![dir], None);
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
        let mut v = vec![bsd("tar.exe")];
        let n = low(f);
        if [".7z", ".rar"].iter().any(|e| n.ends_with(e)) {
            for exe in [
                "7z",
                r"C:\Program Files\7-Zip\7z.exe",
                r"C:\Program Files (x86)\7-Zip\7z.exe",
            ] {
                let mut c = Command::new(exe);
                let mut out = std::ffi::OsString::from("-o");
                out.push(to);
                c.args(["x", "-y", "-plucarne"]).arg(out).arg(f);
                v.push(c);
            }
        }
        return v;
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
            pin: false,
            bytes: 0,
            download: false,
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
    fn un_lot_de_chemins_copies() {
        let dir = std::env::temp_dir().join(format!("lucarne-lot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok();
        let a = dir.join("annie.json");
        let b = dir.join("purple.json");
        std::fs::write(&a, "{}").ok();
        std::fs::write(&b, "{}").ok();
        let text = format!(
            "- {}\n* {}\n- {}\n- {}\n- \\\\serveur\\partage\\x.json\n- {}\n",
            a.display(),
            b.display(),
            dir.display(),
            dir.join("absent.json").display(),
            a.display()
        );
        let got = from_clip(&ClipEntry::Text(text));
        assert_eq!(got, [a.clone(), b.clone()]);
        let md = format!(
            "- [annie.json](file://{})\n* [purple.json](file://{})\n",
            a.display(),
            b.display()
        );
        assert_eq!(from_clip(&ClipEntry::Text(md)), [a.clone(), b.clone()]);
        assert_eq!(
            from_clip(&ClipEntry::Text(format!("file://{}", a.display()))),
            std::slice::from_ref(&a)
        );
        // La forme que Windows écrit vraiment : trois barres, et des barres obliques.
        #[cfg(windows)]
        {
            let url = format!("file:///{}", a.display().to_string().replace('\\', "/"));
            assert_eq!(
                from_clip(&ClipEntry::Text(format!("[annie.json]({url})"))),
                std::slice::from_ref(&a)
            );
        }
        let spaced = dir.join("nom avec espace.json");
        std::fs::write(&spaced, "{}").ok();
        let encoded = format!(
            "[nom](file://{})",
            spaced.display().to_string().replace(' ', "%20")
        );
        assert_eq!(
            from_clip(&ClipEntry::Text(encoded)),
            std::slice::from_ref(&spaced)
        );
        assert!(from_clip(&ClipEntry::Text(dir.display().to_string())).is_empty());
        assert_eq!(
            folder_in(&ClipEntry::Text(dir.display().to_string())),
            Some(dir.clone())
        );
        assert_eq!(
            folder_in(&ClipEntry::Text(format!(
                "- [themes](file://{})",
                dir.display()
            ))),
            Some(dir.clone())
        );
        assert!(from_clip(&ClipEntry::Text("\\\\serveur\\partage\\x.json".into())).is_empty());
        assert!(from_clip(&ClipEntry::Text("//serveur/partage/x.json".into())).is_empty());
        let home = dirs::home_dir().map(|h| h.join(".lucarne-lot-essai"));
        if let Some(p) = home {
            std::fs::write(&p, "x").ok();
            assert_eq!(
                from_clip(&ClipEntry::Text("~/.lucarne-lot-essai".into())),
                std::slice::from_ref(&p)
            );
            let _ = std::fs::remove_file(&p);
        }
        let s = Shared::demo();
        s.copied(ClipEntry::Text(format!(
            "- [dossier](file://{})",
            dir.display()
        )));
        let g = s.get().got.clone().unwrap();
        assert!(g.dir && g.act == Do::Open);
        assert_eq!(g.files, std::slice::from_ref(&dir));
        s.copied(ClipEntry::Text(format!(
            "- {}\n- {}",
            a.display(),
            b.display()
        )));
        let n = s.get().got.as_ref().map(|g| g.n);
        assert_eq!(
            s.get().got.as_ref().map(|g| g.files.clone()),
            Some(vec![a.clone(), b.clone()])
        );
        s.copied(ClipEntry::Text(format!(
            "- {}\n- {}",
            a.display(),
            b.display()
        )));
        assert_eq!(s.get().got.as_ref().map(|g| g.n), n, "déjà en main");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn une_image_copiee_passe_dans_la_main() {
        let dir = session();
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("clip-essai-{}.png", std::process::id()));
        std::fs::write(&p, b"png").unwrap();
        let s = Shared::demo();
        pictured_offer(&s, p.clone());
        let g = s.get().got.clone().unwrap();
        assert_eq!(g.files, std::slice::from_ref(&p));
        assert_eq!(g.name(), "Image copiée");
        assert_eq!(g.act, Do::Edit);
        pictured_offer(&s, p.clone());
        assert_eq!(s.get().got.as_ref().map(|g| g.n), Some(g.n), "déjà en main");
        let _ = std::fs::remove_file(&p);
    }
    #[test]
    fn ce_qu_un_clic_fait() {
        let of = |v: &[&str]| Got::sample(v).act;
        assert_eq!(of(&["/d/a.pdf"]), Do::Open);
        assert_eq!(of(&["/d/a.TAR.gz"]), Do::Extract);
        assert_eq!(of(&["/d/facture.pdf.exe"]), Do::Show, "jamais lancé");
        assert_eq!(of(&["/d/a.zip", "/d/b.zip"]), Do::Show);
        let pile = Got::sample(&["/d/annie.json", "/d/b.json", "/d/c.json"]).name();
        assert_eq!(pile, "3 fichiers · 0 o");
        // La vraie fin du nom se voit toujours.
        let n = Got::sample(&["/d/une facture au nom vraiment très long.pdf.exe"]).name();
        assert!(n.ends_with(".pdf.exe") && n.chars().count() <= 30, "{n}");
        assert_eq!(stem(Path::new("/d/src.tar.gz")), "src");
        assert_eq!(stem(Path::new("/d/.zip")), "Archive");
    }
    /// Un export se propose ; un vieux fichier recopié, un projet ou la suite d'un rendu image par image, non.
    #[test]
    fn ce_qui_vaut_la_peine() {
        let d = std::env::temp_dir().join(format!("lucarne-main-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let new = |n: &str| {
            std::fs::write(d.join(n), "abc").unwrap();
            d.join(n)
        };
        let mut last = None;
        let mut on = |v: &[&str]| -> Vec<String> {
            let v = v.iter().map(|n| new(n)).collect();
            worth(v, &mut last).iter().map(|p| low(p)).collect()
        };
        assert_eq!(
            on(&["film.mp4", "film.kdenlive", "voix.wav"]),
            ["film.mp4", "voix.wav"]
        );
        assert_eq!(on(&["plan_0001.png", "plan_0002.png"]), ["plan_0001.png"]);
        assert!(on(&["plan_0003.png"]).is_empty());
        assert_eq!(on(&["photo-12.png", "photo-13.png"]).len(), 2);
        let shots = [
            "Screenshot_20261230_120001.png",
            "Screenshot_20261230_120002.png",
        ];
        assert_eq!(on(&shots).len(), 2, "deux captures à une seconde");
        let old = new("vacances.mp4");
        let t = std::time::SystemTime::now() - Duration::from_secs(86_400);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(t)
            .unwrap();
        assert!(worth(vec![old], &mut None).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// L'enregistrement qu'OBS récrit reste un seul film ; une capture se retouche, la dernière seulement.
    #[test]
    fn le_meme_film() {
        let d = std::env::temp_dir().join(format!("lucarne-obs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let s = Shared::demo();
        let put = |n: &str| {
            std::fs::write(d.join(n), "abc").unwrap();
            landed(&s, vec![d.join(n)]);
            let g = s.get().got.clone().unwrap();
            (g.files.len(), g.act, g.name())
        };
        put("prise.mkv");
        assert_eq!(put("prise.mp4"), (1, Do::Open, "prise.mp4".into()));
        assert_eq!(put("autre.mp4").0, 2);
        assert_eq!(
            put("clip-intro.mp4").2,
            "3 fichiers · 9 o",
            "un vrai fichier"
        );
        std::fs::create_dir_all(session()).unwrap();
        let mem = |n: &str| {
            let p = session().join(format!("clip-{n}-{}.png", std::process::id()));
            std::fs::write(&p, "abc").unwrap();
            landed(&s, vec![p.clone()]);
            let _ = std::fs::remove_file(p);
            let g = s.get().got.clone().unwrap();
            (g.files.len(), g.act, g.name())
        };
        assert_eq!(mem("a1"), (1, Do::Edit, "Capture d'écran".into()));
        assert_eq!(mem("b2").0, 1);
        assert_eq!(best(&["/i/Captures d'écran/x.png".into()]), Do::Edit);
        assert_eq!(best(&["/i/Screenshot_1.jpg".into()]), Do::Edit);
        assert_eq!(best(&["/i/affiche.png".into()]), Do::Open);
        assert!(visual("org.kde.krita"));
        assert!(visual("blender"));
        assert!(!visual("firefox"));
        let s = Shared::demo();
        s.get().windows = vec![Win {
            id: "k".into(),
            app: "org.kde.krita".into(),
            title: "Toile".into(),
            active: true,
            ..Default::default()
        }];
        let p = session().join(format!("clip-pin-{}.png", std::process::id()));
        std::fs::write(&p, "abc").unwrap();
        landed(&s, vec![p.clone()]);
        let _ = std::fs::remove_file(&p);
        assert!(s.get().got.as_ref().is_some_and(|g| g.pin));
        let _ = std::fs::remove_dir_all(&d);
    }
    /// La place qui manque se dit une fois par prise, même si le micro s'ouvre après le film. Un simple export n'en dit rien.
    #[test]
    fn place_qui_manque() {
        let s = Shared::demo();
        s.get().toast = None;
        let told = std::sync::atomic::AtomicBool::new(false);
        let v = [PathBuf::from("/v/prise.mkv")];
        rolls(&s, &v, Some(3), &told);
        assert!(s.get().toast.is_none() && !s.get().take() && !s.get().calm());
        s.get().status.mic_by = vec!["OBS".into()];
        rolls(&s, &v, Some(3), &told);
        assert!(s.get().take() && s.get().calm());
        assert!(s.get().toast.take().is_some_and(|t| t.0.contains("3 Go")));
        rolls(&s, &v, Some(2), &told);
        assert!(s.get().toast.is_none() && s.get().low == Some(2));
        rolls(&s, &[], None, &told);
        assert!(
            !s.get().take()
                && s.get().low.is_none()
                && !told.load(std::sync::atomic::Ordering::Relaxed)
        );
        rolls(&s, &v, Some(80), &told);
        assert!(s.get().take() && s.get().low.is_none());
    }
    /// Windows donne des chemins : ni trop loin, ni dans les coulisses, mais un film peut s'appeler « preview ».
    #[test]
    fn a_portee() {
        assert!(fits("preview.mp4", 0) && fits(r"Projet\Rendu\a.mp4", 2));
        assert!(!fits(r"a\b\c\d.mp4", 2) && !fits(r"CacheClip\a.mp4", 2));
        assert!(partial(r"Projet\.com.google.Chrome.x") && !partial(r"a.part\film.mp4"));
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
    /// Téléchargements, avec le vrai système : ce qui finit d'être écrit passe dans la main, le reste non.
    #[cfg(target_os = "linux")]
    #[test]
    fn telechargements_en_main() {
        let d = std::env::temp_dir().join(format!("lucarne-dl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sous")).unwrap();
        let at = |n: &str| d.join(n);
        let put = |n: &str| std::fs::write(at(n), "abc").unwrap();
        put("vieux.zip");
        let s = Shared::demo();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (dir, shared, count) = (d.clone(), s.clone(), calls.clone());
        std::thread::spawn(move || {
            follow(
                &[(dir.clone(), 0)],
                &|v| {
                    count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    landed_in(&shared, v, Some(&dir))
                },
                &|p| gone(&shared, &p),
                &|_| {},
            )
        });
        let rest = || std::thread::sleep(Duration::from_millis(700));
        let held = || {
            let g = s.get().got.clone();
            let mut v: Vec<String> = g.iter().flat_map(|g| &g.files).map(|p| low(p)).collect();
            v.sort();
            v
        };
        rest();
        assert!(held().is_empty(), "déjà là au démarrage");
        // Firefox : un fichier vide au nom définitif, le contenu à côté, puis le renommage.
        std::fs::write(at("film.mp4"), "").unwrap();
        put("film.mp4.part");
        rest();
        assert!(held().is_empty(), "ni le vide ni le .part");
        std::fs::rename(at("film.mp4.part"), at("film.mp4")).unwrap();
        rest();
        assert_eq!(held(), ["film.mp4"]);
        assert!(s.get().got.as_ref().is_some_and(|g| g.download && g.held()));
        // Chromium : .crdownload, puis renommé. Les fichiers cachés et temporaires ne comptent pas.
        s.get().got = None;
        put("page.pdf.crdownload");
        put(".cache");
        put("brouillon.tmp");
        put("sous/dedans.txt");
        rest();
        assert!(held().is_empty());
        std::fs::rename(at("page.pdf.crdownload"), at("page.pdf")).unwrap();
        rest();
        assert_eq!(held(), ["page.pdf"]);
        // Un fichier d'ailleurs arrivé juste après ne fait pas oublier le téléchargement.
        landed_in(&s, vec![at("sous/dedans.txt")], Some(&d));
        assert_eq!(held(), ["dedans.txt", "page.pdf"]);
        assert!(s.get().got.as_ref().is_some_and(|g| g.download));
        // Encore ouvert en écriture : il attend d'être refermé.
        s.get().got = None;
        let mut open = std::fs::File::create(at("gros.iso")).unwrap();
        std::io::Write::write_all(&mut open, b"abc").unwrap();
        rest();
        assert!(held().is_empty(), "encore en cours d'écriture");
        drop(open);
        rest();
        assert_eq!(held(), ["gros.iso"]);
        // Récrit, il ne s'empile pas et ne se réannonce pas.
        let n = s.get().got.as_ref().map(|g| g.n);
        put("gros.iso");
        put("vieux.zip");
        rest();
        assert_eq!(held(), ["gros.iso"]);
        assert_eq!(s.get().got.as_ref().map(|g| g.n), n);
        // Une archive dépliée ici : une seule annonce pour tout.
        s.get().got = None;
        let before = calls.load(std::sync::atomic::Ordering::Relaxed);
        for i in 0..40 {
            put(&format!("photo-{i:02}.jpg"));
        }
        rest();
        assert_eq!(held().len(), 40);
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), before + 1);
        // Supprimé ou rangé ailleurs entre-temps : il quitte la main.
        for i in 0..38 {
            std::fs::remove_file(at(&format!("photo-{i:02}.jpg"))).unwrap();
        }
        std::fs::rename(at("photo-38.jpg"), at("sous/photo-38.jpg")).unwrap();
        rest();
        assert_eq!(held(), ["photo-39.jpg"]);
        std::fs::remove_file(at("photo-39.jpg")).unwrap();
        rest();
        assert!(s.get().got.is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// Le vrai dossier, le vrai système : un fichier fini se propose, une archive se déplie sans rien remplacer.
    #[cfg(target_os = "linux")]
    #[test]
    fn pour_de_vrai() {
        let d = std::env::temp_dir().join(format!("lucarne-grab-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (roll, rolling) = std::sync::mpsc::channel();
        let at = d.clone();
        std::thread::spawn(move || {
            follow(
                &[(at, 2)],
                &|v| {
                    let _ = tx.send(v);
                },
                &|_| {},
                &|v| {
                    let _ = roll.send(v.to_vec());
                },
            )
        });
        std::thread::sleep(Duration::from_millis(100));
        // Un film qui s'écrit se sait jusqu'à sa fin ; une image, non.
        let film = d.join("prise.mkv");
        let mut on = std::fs::File::create(&film).unwrap();
        std::io::Write::write_all(&mut on, b"abc").unwrap();
        std::fs::write(d.join("a.txt"), "abc").unwrap();
        let next = || rolling.recv_timeout(Duration::from_secs(5)).ok();
        assert_eq!(next(), Some(vec![film.clone()]));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).ok(),
            Some(vec![d.join("a.txt")])
        );
        drop(on);
        assert_eq!(next(), Some(vec![]));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).ok(),
            Some(vec![film.clone()])
        );
        // Un lien symbolique .mkv n'entre jamais dans les prises en cours.
        std::os::unix::fs::symlink(&film, d.join("lien.mkv")).unwrap();
        let autre = d.join("autre.mkv");
        let on = std::fs::File::create(&autre).unwrap();
        assert_eq!(next(), Some(vec![autre.clone()]));
        drop(on);
        assert_eq!(next(), Some(vec![]));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).ok(),
            Some(vec![autre])
        );
        std::fs::write(d.join("x.crdownload"), "abc").unwrap();
        std::fs::rename(d.join("x.crdownload"), d.join("x.txt")).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).ok(),
            Some(vec![d.join("x.txt")])
        );
        // Un dossier de projet créé après coup est suivi ; les coulisses d'un logiciel, non.
        for x in ["projet", "projet/rendu", "CacheClip"] {
            std::fs::create_dir(d.join(x)).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        std::fs::write(d.join("CacheClip/a.mov"), "abc").unwrap();
        std::fs::write(d.join("projet/rendu/film.mp4"), "abc").unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).ok(),
            Some(vec![d.join("projet/rendu/film.mp4")])
        );
        // Renommé, il reste suivi avec ses sous-dossiers, sous son nouveau nom.
        std::fs::rename(d.join("projet"), d.join("clip")).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(d.join("clip/rendu/fin.mp4"), "abc").unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).ok(),
            Some(vec![d.join("clip/rendu/fin.mp4")])
        );
        std::fs::remove_dir_all(d.join("clip")).unwrap();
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
    /// Windows dit les naissances, les écritures et les renommages : un fichier fini se propose, un film encore ouvert attend.
    #[cfg(windows)]
    #[test]
    fn pour_de_vrai() {
        let d = std::env::temp_dir().join(format!("lucarne-grab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (roll, rolling) = std::sync::mpsc::channel();
        let at = d.clone();
        WATCH_READY.store(false, std::sync::atomic::Ordering::Relaxed);
        std::thread::spawn(move || {
            follow(
                &[(at, 2)],
                &|v| {
                    let _ = tx.send(v);
                },
                &|_| {},
                &|v| {
                    let _ = roll.send(v.to_vec());
                },
            )
        });
        let t = Instant::now();
        while !WATCH_READY.load(std::sync::atomic::Ordering::Relaxed) {
            assert!(
                t.elapsed() < Duration::from_secs(5),
                "le dossier n'est pas suivi"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let film = d.join("prise.mkv");
        let mut on = std::fs::File::create(&film).unwrap();
        std::io::Write::write_all(&mut on, b"abc").unwrap();
        std::fs::write(d.join("a.txt"), "abc").unwrap();
        let next = || rolling.recv_timeout(Duration::from_secs(8)).ok();
        assert_eq!(next(), Some(vec![film.clone()]));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(8)).ok(),
            Some(vec![d.join("a.txt")])
        );
        drop(on);
        // Tant que le film s'écrit, la même liste peut être redite : on attend qu'elle se vide.
        let t = Instant::now();
        let mut fin = None;
        while t.elapsed() < Duration::from_secs(8) {
            match rolling.recv_timeout(Duration::from_secs(8).saturating_sub(t.elapsed())) {
                Ok(v) if v.is_empty() => {
                    fin = Some(v);
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        assert_eq!(fin, Some(vec![]));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(8)).ok(),
            Some(vec![film.clone()])
        );
        std::fs::write(d.join("x.crdownload"), "abc").unwrap();
        std::fs::rename(d.join("x.crdownload"), d.join("x.txt")).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(8)).ok(),
            Some(vec![d.join("x.txt")])
        );
        for x in ["projet", "projet/rendu", "CacheClip"] {
            std::fs::create_dir(d.join(x)).unwrap();
            std::thread::sleep(Duration::from_millis(150));
        }
        std::fs::write(d.join("CacheClip/a.mov"), "abc").unwrap();
        std::fs::write(d.join("projet/rendu/film.mp4"), "abc").unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(8)).ok(),
            Some(vec![d.join("projet/rendu/film.mp4")])
        );
        std::fs::rename(d.join("projet"), d.join("clip")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(d.join("clip/rendu/fin.mp4"), "abc").unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(8)).ok(),
            Some(vec![d.join("clip/rendu/fin.mp4")])
        );
        std::fs::remove_dir_all(d.join("clip")).unwrap();
        if Command::new("tar.exe").arg("--version").output().is_ok() {
            let zip = d.join("p.zip");
            let ok = Command::new("tar.exe")
                .args(["-a", "-cf"])
                .arg(&zip)
                .arg("-C")
                .arg(&d)
                .arg("x.txt")
                .status();
            assert!(ok.unwrap().success());
            assert_eq!(unpack(&zip), Ok(d.join("p")));
            assert_eq!(unpack(&zip), Ok(d.join("p (2)")));
            assert!(d.join("p/x.txt").is_file());
            std::fs::write(d.join("faux.zip"), "rien").unwrap();
            assert!(unpack(&d.join("faux.zip")).is_err() && !d.join("faux").exists());
        }
        let shot = d.join("Captures").join("jeu.png");
        std::fs::create_dir_all(shot.parent().unwrap()).unwrap();
        std::fs::write(&shot, "abc").unwrap();
        assert_eq!(best(std::slice::from_ref(&shot)), Do::Edit);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// Un film qui s'écrit pendant que la caméra, le micro ou l'écran est pris : c'est une prise.
    #[cfg(windows)]
    #[test]
    fn take() {
        let s = Shared::demo();
        s.get().rolling = vec![PathBuf::from(r"C:\Videos\prise.mkv")];
        assert!(!s.get().take());
        s.get().status.mic_by = vec!["Teams".into()];
        assert!(s.get().take() && s.get().calm());
        s.get().status.mic_by.clear();
        s.get().status.cam_by = vec!["Camera".into()];
        assert!(s.get().take());
        s.get().status.cam_by.clear();
        s.get().status.seen_by = vec!["obs".into()];
        assert!(s.get().take() && s.get().veiled());
        s.get().rolling.clear();
        assert!(!s.get().take());
    }
}
