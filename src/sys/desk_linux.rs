//! Ce qui relie les Fichiers au reste du bureau : presse-papiers, « Ouvrir avec », disques à brancher,
//! et la place d'explorateur par défaut.
use super::linux::*;
use crate::{
    services::{spawn, tool, unescape},
    state::*,
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

// ---------- presse-papiers ----------
pub enum Clip {
    Files(Vec<PathBuf>, bool),
    Image(Vec<u8>),
    Empty,
    Unknown,
}
const KDE_CUT: &str = "application/x-kde-cutselection";
const GNOME: &str = "x-special/gnome-copied-files";

pub fn uri(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str()
        .as_bytes()
        .iter()
        .fold("file://".to_owned(), |s, b| {
            if b.is_ascii_alphanumeric() || b"-_.~/".contains(b) {
                s + &(*b as char).to_string()
            } else {
                s + &format!("%{b:02X}")
            }
        })
}
/// « file:///a%20b » ou « file://machine/a » : le chemin. Les autres adresses ne sont pas des fichiers d'ici.
pub fn from_uri(u: &str) -> Option<PathBuf> {
    let p = u.trim().strip_prefix("file://")?;
    p.find('/').map(|i| unescape(&p[i..]).into())
}
pub(super) fn uris(t: &str) -> Vec<PathBuf> {
    t.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(from_uri)
        .collect()
}

/// Pose des fichiers comme le font Dolphin et Nautilus. Faux si ce bureau ne le permet pas.
pub fn clip_set(v: &[PathBuf], cut: bool) -> bool {
    use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
    let list: Vec<String> = v.iter().map(|p| uri(p)).collect();
    let plain: Vec<String> = v.iter().map(|p| p.display().to_string()).collect();
    let one = |m: &str, t: String| MimeSource {
        source: Source::Bytes(t.into_bytes().into()),
        mime_type: MimeType::Specific(m.into()),
    };
    Options::new()
        .copy_multi(vec![
            one("text/uri-list", list.join("\r\n") + "\r\n"),
            one(
                GNOME,
                format!("{}\n{}", if cut { "cut" } else { "copy" }, list.join("\n")),
            ),
            one(KDE_CUT, (cut as u8).to_string()),
            MimeSource {
                source: Source::Bytes(plain.join("\n").into_bytes().into()),
                mime_type: MimeType::Text,
            },
        ])
        .is_ok()
}
pub fn clip_get() -> Clip {
    use wl_clipboard_rs::paste::{
        ClipboardType, Error, MimeType, Seat, get_contents, get_mime_types,
    };
    let types = match get_mime_types(ClipboardType::Regular, Seat::Unspecified) {
        Ok(t) => t,
        Err(Error::ClipboardEmpty | Error::NoSeats) => return Clip::Empty,
        Err(_) => return Clip::Unknown,
    };
    let get = |m: &str| {
        read_by(
            get_contents(
                ClipboardType::Regular,
                Seat::Unspecified,
                MimeType::Specific(m),
            )
            .ok()?
            .0,
            64 << 20,
            Duration::from_secs(5),
        )
    };
    let read = |m: &str| {
        types
            .contains(m)
            .then(|| get(m))
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let gnome = read(GNOME);
    let v = read("text/uri-list")
        .map(|t| uris(&t))
        .filter(|v| !v.is_empty())
        .or_else(|| gnome.as_deref().map(uris))
        .unwrap_or_default();
    if !v.is_empty() {
        return Clip::Files(
            v,
            read(KDE_CUT).is_some_and(|t| t.starts_with('1'))
                || gnome.is_some_and(|t| t.starts_with("cut")),
        );
    }
    if types.contains("image/png")
        && let Some(b) = get("image/png")
        && b.starts_with(b"\x89PNG")
    {
        return Clip::Image(b);
    }
    Clip::Empty
}

// ---------- « Ouvrir avec » ----------
/// Type d'un fichier, d'après la base partagée du bureau, sinon d'après ses premiers octets.
pub fn mime(p: &Path) -> String {
    if p.is_dir() {
        return "inode/directory".into();
    }
    static G: std::sync::OnceLock<Vec<(u32, String, String)>> = std::sync::OnceLock::new();
    let g = G.get_or_init(|| {
        data_dirs()
            .iter()
            .rev()
            .filter_map(|d| fs::read_to_string(d.join("mime/globs2")).ok())
            .flat_map(|t| globs(&t))
            .collect()
    });
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    if let Some(m) = by_name(g, &name) {
        return m;
    }
    let mut b = vec![];
    if let Ok(f) = fs::File::open(p) {
        let _ = f.take(4096).read_to_end(&mut b);
    }
    if b.starts_with(b"\x7fELF") {
        "application/x-executable"
    } else if b.is_empty() || b.contains(&0) {
        "application/octet-stream"
    } else {
        "text/plain"
    }
    .into()
}
fn globs(t: &str) -> Vec<(u32, String, String)> {
    t.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut c = l.splitn(4, ':');
            Some((
                c.next()?.parse().ok()?,
                c.next()?.into(),
                c.next()?.to_owned(),
            ))
        })
        .collect()
}
/// Le motif le plus sûr, puis le plus long : « .tar.gz » avant « .gz ».
fn by_name(g: &[(u32, String, String)], name: &str) -> Option<String> {
    let low = name.to_lowercase();
    g.iter()
        .filter(|(_, _, pat)| {
            pat.strip_prefix('*').map_or(*pat == name, |s| {
                !s.contains(['*', '[', '?']) && (name.ends_with(s) || low.ends_with(s))
            })
        })
        .max_by_key(|x| (x.0, x.2.len()))
        .map(|x| x.1.clone())
}
/// Ce type, puis ceux dont il est un cas particulier : un script est aussi du texte.
fn parents(m: &str) -> Vec<String> {
    let t: String = data_dirs()
        .iter()
        .filter_map(|d| fs::read_to_string(d.join("mime/subclasses")).ok())
        .collect::<Vec<_>>()
        .join("\n");
    let mut v = vec![m.to_owned()];
    let mut i = 0;
    while i < v.len() && v.len() < 20 {
        for l in t.lines() {
            if let Some((a, b)) = l.split_once(' ')
                && a == v[i]
                && !v.iter().any(|x| x == b)
            {
                v.push(b.into())
            }
        }
        i += 1;
    }
    if m.starts_with("text/") && !v.iter().any(|x| x == "text/plain") {
        v.push("text/plain".into())
    }
    v
}
/// Où le bureau range ses choix, du plus fort au plus faible.
fn lists() -> Vec<PathBuf> {
    let (c, desk) = (
        dirs::config_dir().unwrap_or_default(),
        std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase(),
    );
    let dirs = [c]
        .into_iter()
        .chain(["/etc/xdg".into()])
        .chain(data_dirs().into_iter().map(|d| d.join("applications")));
    dirs.flat_map(|d| {
        desk.split(':')
            .filter(|x| !x.is_empty())
            .map(|x| d.join(format!("{x}-mimeapps.list")))
            .chain([d.join("mimeapps.list")])
            .collect::<Vec<_>>()
    })
    .collect()
}
fn chosen_in(f: &Path, m: &str) -> Option<String> {
    ini(f, "Default Applications", m)
        .and_then(|v| v.split(';').find(|x| !x.is_empty()).map(str::to_owned))
}
fn default_of(m: &str) -> Option<String> {
    lists().iter().find_map(|f| chosen_in(f, m))
}
/// L'utilisateur a-t-il choisi lui-même une application pour ce type ?
pub fn chose(p: &Path) -> bool {
    let (m, c) = (mime(p), dirs::config_dir().unwrap_or_default());
    lists()
        .iter()
        .filter(|f| f.starts_with(&c))
        .any(|f| chosen_in(f, &m).is_some())
}

/// Le type, les applications qui le connaissent (l'habituelle en premier), puis toutes les autres.
pub fn openers(p: &Path) -> (String, Vec<App>, Vec<App>) {
    let m = mime(p);
    let want = parents(&m);
    let by: HashMap<String, usize> = known(&want);
    let first = default_of(&m).map(|d| d.trim_end_matches(".desktop").to_owned());
    let (mut fit, rest): (Vec<App>, Vec<App>) = apps()
        .into_iter()
        .partition(|a| by.contains_key(&a.id) || first.as_ref() == Some(&a.id));
    fit.sort_by_key(|a| {
        (
            first.as_ref() != Some(&a.id),
            by.get(&a.id).copied().unwrap_or(0),
        )
    });
    (m, fit, rest)
}
/// Applications qui annoncent l'un de ces types, avec le rang du premier trouvé.
fn known(want: &[String]) -> HashMap<String, usize> {
    let mut v: HashMap<String, usize> = HashMap::new();
    let mut add = |id: &str, n: usize| {
        let k = v
            .entry(id.trim_end_matches(".desktop").to_owned())
            .or_insert(n);
        *k = n.min(*k)
    };
    for d in data_dirs() {
        let t = fs::read_to_string(d.join("applications/mimeinfo.cache")).unwrap_or_default();
        for l in t.lines() {
            if let Some((m, ids)) = l.split_once('=')
                && let Some(n) = want.iter().position(|w| w == m)
            {
                ids.split(';')
                    .filter(|x| !x.is_empty())
                    .for_each(|i| add(i, n))
            }
        }
    }
    for f in lists() {
        for (n, w) in want.iter().enumerate() {
            if let Some(x) = ini(&f, "Added Associations", w) {
                x.split(';')
                    .filter(|x| !x.is_empty())
                    .for_each(|i| add(i, n))
            }
        }
    }
    v
}
/// Réécrit une seule ligne de mimeapps.list et garde tout le reste. `None` retire le choix.
fn with_default(t: &str, sec: &str, m: &str, id: Option<&str>) -> String {
    let (mut out, mut on, mut done) = (vec![], false, id.is_none());
    for l in t.lines() {
        if l.starts_with('[') {
            on = l.trim() == format!("[{sec}]");
            out.push(l.to_owned());
            if on && !done {
                out.push(format!("{m}={};", id.unwrap_or_default()));
                done = true
            }
        } else if !(on && l.split_once('=').is_some_and(|x| x.0.trim() == m)) {
            out.push(l.to_owned())
        }
    }
    if !done {
        out.extend([
            format!("[{sec}]"),
            format!("{m}={};", id.unwrap_or_default()),
        ])
    }
    out.join("\n") + "\n"
}
fn write_default(m: &str, id: Option<&str>) -> Result<(), String> {
    let c = dirs::config_dir().ok_or("dossier de réglages introuvable")?;
    let main = c.join("mimeapps.list");
    // Le fichier propre à KDE passe devant l'autre : s'il a son mot à dire, il est corrigé aussi.
    for f in lists().into_iter().filter(|f| f.starts_with(&c)) {
        if f != main && chosen_in(&f, m).is_none() {
            continue;
        }
        let f = f.canonicalize().unwrap_or(f); // lien vers des réglages partagés
        let old = match fs::read_to_string(&f) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.to_string()),
        };
        let tmp = f.with_extension(format!("lucarne{}", std::process::id()));
        fs::create_dir_all(&c)
            .and_then(|_| fs::write(&tmp, with_default(&old, "Default Applications", m, id)))
            .and_then(|_| fs::rename(&tmp, &f))
            .map_err(|e| format!("{} : {e}", f.display()))?;
    }
    if have("kbuildsycoca6") {
        spawn("sycoca", || {
            let _ = Command::new("kbuildsycoca6").output();
        })
    }
    Ok(())
}
/// Ouvrir toujours ce type avec cette application.
pub fn always(m: &str, a: &App) -> Result<(), String> {
    write_default(m, Some(&format!("{}.desktop", a.id)))
}

// ---------- explorateur par défaut ----------
const DIR: &str = "inode/directory";
const ME: &str = "lucarne-files.desktop";
fn before() -> PathBuf {
    data_dir().join("explorateur-avant")
}
/// `None` : dit si Lucarne ouvre les dossiers. Sinon prend la place, ou la rend à celui d'avant.
pub fn manager(set: Option<bool>) -> Result<bool, String> {
    let now = default_of(DIR);
    let mine = now.as_deref() == Some(ME);
    match set {
        Some(true) if !mine => {
            entry()?;
            fs::create_dir_all(data_dir())
                .and_then(|_| fs::write(before(), now.unwrap_or_default()))
                .map_err(|e| e.to_string())?;
            write_default(DIR, Some(ME))?;
        }
        Some(false) if mine => {
            let old = fs::read_to_string(before()).unwrap_or_default();
            write_default(DIR, Some(old.trim()).filter(|o| !o.is_empty()))?;
            let _ = fs::remove_file(before());
        }
        None => return Ok(mine),
        _ => {}
    }
    Ok(set == Some(true))
}
/// L'entrée de menu qui sait ouvrir un dossier. Posée par install.sh ou par l'AppImage ; écrite ici à défaut.
fn entry() -> Result<(), String> {
    if data_dirs()
        .iter()
        .any(|d| d.join("applications").join(ME).is_file())
    {
        return Ok(());
    }
    let (d, exe) = (
        dirs::data_dir()
            .ok_or("dossier introuvable")?
            .join("applications"),
        std::env::current_exe().map_err(|e| e.to_string())?,
    );
    fs::create_dir_all(&d).and_then(|_| fs::write(d.join(ME), format!("[Desktop Entry]\nType=Application\nName=Fichiers (Lucarne)\nExec=\"{}\" files %f\nIcon=system-file-manager\nNoDisplay=true\nTerminal=false\nMimeType={DIR};\n", exe.display()))).map_err(|e| e.to_string())
}

/// « Afficher dans le dossier », demandé par les navigateurs et les autres applications.
struct Finder;
fn show(uris: Vec<String>) {
    for p in uris
        .iter()
        .filter_map(|u| from_uri(u))
        .filter(|p| p.symlink_metadata().is_ok())
        .take(5)
    {
        let _ = tool(&["files".into(), p.to_string_lossy().into_owned()]);
    }
}
#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Finder {
    fn show_folders(&self, uris: Vec<String>, _startup_id: &str) {
        show(uris)
    }
    /// Plusieurs fichiers d'un même dossier n'ouvrent qu'une fenêtre.
    fn show_items(&self, uris: Vec<String>, _startup_id: &str) {
        let mut seen = HashSet::new();
        show(
            uris.into_iter()
                .filter(|u| seen.insert(u.rsplit_once('/').map(|x| x.0.to_owned())))
                .collect(),
        )
    }
    fn show_item_properties(&self, uris: Vec<String>, id: &str) {
        self.show_items(uris, id)
    }
}
/// Tenu par la barre : la fenêtre Fichiers n'a pas besoin d'être ouverte. Le nom revient dès que Dolphin le lâche.
pub fn serve(s: &S) {
    const NAME: &str = "org.freedesktop.FileManager1";
    let s = s.clone();
    spawn("explorateur", move || {
        let mut on = false;
        loop {
            let want = s.get().cfg.files_default && manager(None) == Ok(true);
            if want != on
                && let Some(c) = session()
            {
                if want {
                    let _ = c
                        .object_server()
                        .at("/org/freedesktop/FileManager1", Finder);
                }
                let _ = if want {
                    c.request_name(NAME).map(|_| ())
                } else {
                    c.release_name(NAME).map(|_| ())
                };
            }
            on = want;
            let was = s.get().cfg.files_default;
            s.pause(Duration::from_secs(3600), |d| d.cfg.files_default != was);
        }
    });
}

// ---------- disques ----------
/// Une partition que le bureau connaît, montée ou non.
#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub dev: String,
    pub name: String,
    pub at: Option<PathBuf>,
    pub out: bool,
}
/// Change dès qu'un disque est branché, monté ou retiré. Deux lectures en mémoire, aucun disque réveillé.
pub fn volumes_stamp() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    for f in ["/proc/partitions", "/proc/self/mounts"] {
        fs::read(f).unwrap_or_default().hash(&mut h)
    }
    h.finish()
}
pub fn volumes() -> Vec<Volume> {
    Command::new("lsblk")
        .args([
            "-J",
            "-o",
            "PATH,LABEL,FSTYPE,MOUNTPOINT,SIZE,RM,HOTPLUG,TYPE,PARTTYPENAME",
        ])
        .output()
        .ok()
        .map(|o| parse_volumes(&o.stdout))
        .unwrap_or_default()
}
fn parse_volumes(b: &[u8]) -> Vec<Volume> {
    use serde_json::Value;
    fn walk(v: &Value, out: &mut Vec<Volume>) {
        for d in v.as_array().into_iter().flatten() {
            let t = |k: &str| d[k].as_str().unwrap_or("");
            // « true » ou « 1 » selon la version de lsblk.
            let yes = |k: &str| d[k].as_bool().unwrap_or(["1", "true"].contains(&t(k)));
            let fs = t("fstype");
            let inner = [
                "",
                "swap",
                "crypto_LUKS",
                "LVM2_member",
                "linux_raid_member",
                "zfs_member",
                "squashfs",
                "bcache",
            ]
            .contains(&fs)
                || t("type") == "loop";
            let system = ["EFI", "recovery", "reserved"]
                .iter()
                .any(|x| t("parttypename").to_lowercase().contains(&x.to_lowercase()))
                || t("mountpoint").starts_with("/boot")
                || t("mountpoint") == "[SWAP]";
            if !inner && !system {
                out.push(Volume {
                    dev: t("path").into(),
                    name: if t("label").is_empty() {
                        format!("Disque {}", t("size"))
                    } else {
                        unescape(&t("label").replace("\\x", "%"))
                    },
                    at: Some(t("mountpoint"))
                        .filter(|m| !m.is_empty())
                        .map(Into::into),
                    out: yes("rm") || yes("hotplug"),
                })
            }
            walk(&d["children"], out);
        }
    }
    let mut v = vec![];
    walk(
        &serde_json::from_slice::<Value>(b).unwrap_or_default()["blockdevices"],
        &mut v,
    );
    v
}
fn udisks(args: &[&str]) -> Result<(), String> {
    let o = Command::new("udisksctl")
        .args(args)
        .output()
        .map_err(|_| "udisks2 est introuvable".to_owned())?;
    if o.status.success() {
        return Ok(());
    }
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    Err(if e.contains("busy") {
        "Encore utilisé : ferme ce qui s'en sert, puis réessaie".into()
    } else if e.contains("NotAuthorized") {
        "Refusé par le système".into()
    } else {
        e.lines()
            .next()
            .unwrap_or("échec")
            .rsplit(": ")
            .next()
            .unwrap_or("échec")
            .to_owned()
    })
}
pub fn mount(dev: &str) -> Result<PathBuf, String> {
    udisks(&["mount", "-b", dev])?;
    volumes()
        .into_iter()
        .find(|v| v.dev == dev)
        .and_then(|v| v.at)
        .ok_or("Monté, mais introuvable".into())
}
/// Écrit ce qui reste, démonte, puis coupe une clé USB que plus rien n'utilise.
pub fn eject(dev: &str) -> Result<(), String> {
    udisks(&["unmount", "-b", dev])?;
    let ask = |c: &str| {
        Command::new("lsblk")
            .args(["-ndo", c, dev])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    };
    let disk = ask("PKNAME");
    let disk = if disk.is_empty() {
        dev.to_owned()
    } else {
        format!("/dev/{disk}")
    };
    let o = Command::new("lsblk")
        .args(["-nro", "TRAN,MOUNTPOINT", &disk])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    // Un lecteur de cartes intégré resterait éteint : seul l'USB est coupé, et si aucune autre partition ne sert.
    if o.trim() == "usb" {
        let _ = udisks(&["power-off", "-b", &disk]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adresses_de_fichiers() {
        let p = Path::new("/a b/été #1%.txt");
        assert_eq!(uri(p), "file:///a%20b/%C3%A9t%C3%A9%20%231%25.txt");
        assert_eq!(from_uri(&uri(p)).as_deref(), Some(p));
        assert_eq!(
            uris("# commentaire\r\nfile:///x\r\nhttps://a.fr\r\nfile://pc/y\r\n"),
            [PathBuf::from("/x"), "/y".into()]
        );
        assert_eq!(uris("cut\nfile:///x"), [PathBuf::from("/x")]);
    }
    #[test]
    fn types_par_nom() {
        let g = globs(
            "# x\n50:application/gzip:*.gz\n50:application/x-compressed-tar:*.tar.gz\n50:text/x-makefile:Makefile\n50:image/png:*.png\n",
        );
        let f = |n: &str| by_name(&g, n);
        assert_eq!(
            f("a.tar.gz").as_deref(),
            Some("application/x-compressed-tar")
        );
        assert_eq!(f("PHOTO.PNG").as_deref(), Some("image/png"));
        assert_eq!(
            (f("Makefile").as_deref(), f("mon Makefile"), f("rien")),
            (Some("text/x-makefile"), None, None)
        );
    }
    #[test]
    fn choix_par_defaut() {
        let t = "[Added Associations]\ninode/directory=x.desktop;\n\n[Default Applications]\ntext/plain=kate.desktop;\ninode/directory=org.kde.dolphin.desktop;\n";
        let n = with_default(t, "Default Applications", DIR, Some(ME));
        assert!(
            n.contains("inode/directory=lucarne-files.desktop;")
                && !n.contains("dolphin")
                && n.contains("text/plain=kate.desktop;")
                && n.contains("inode/directory=x.desktop;")
        );
        // Aller et retour : rien d'autre ne change.
        let b = with_default(
            &n,
            "Default Applications",
            DIR,
            Some("org.kde.dolphin.desktop"),
        );
        let s = |t: &str| {
            let mut v: Vec<String> = t.lines().map(str::to_owned).collect();
            v.sort();
            v
        };
        assert_eq!(s(&b), s(t));
        assert_eq!(
            with_default("", "Default Applications", DIR, Some(ME)),
            "[Default Applications]\ninode/directory=lucarne-files.desktop;\n"
        );
        assert!(!with_default(&n, "Default Applications", DIR, None).contains("lucarne"));
    }
    #[test]
    fn disques() {
        let v = parse_volumes(br#"{"blockdevices":[{"path":"/dev/sda","label":null,"fstype":null,"mountpoint":null,"size":"64G","rm":true,"hotplug":true,"type":"disk","parttypename":null,"children":[
            {"path":"/dev/sda1","label":"CL\\x20USB","fstype":"exfat","mountpoint":null,"size":"64G","rm":"1","hotplug":"1","type":"part","parttypename":"Microsoft basic data"}]},
            {"path":"/dev/nvme0n1","fstype":null,"type":"disk","children":[{"path":"/dev/nvme0n1p1","fstype":"vfat","type":"part","parttypename":"EFI System"},{"path":"/dev/nvme0n1p2","fstype":"btrfs","mountpoint":"/","size":"1T","rm":false,"type":"part"},{"path":"/dev/nvme0n1p3","fstype":"swap","type":"part"}]}]}"#);
        assert_eq!(
            v,
            [
                Volume {
                    dev: "/dev/sda1".into(),
                    name: "CL USB".into(),
                    at: None,
                    out: true
                },
                Volume {
                    dev: "/dev/nvme0n1p2".into(),
                    name: "Disque 1T".into(),
                    at: Some("/".into()),
                    out: false
                }
            ]
        );
        assert!(parse_volumes(b"").is_empty());
    }
}
