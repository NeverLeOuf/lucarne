//! Fichiers posés dans le presse-papiers, et la place d'explorateur rendue à celui d'avant : Lucarne la prenait
//! jusqu'à la 0.23, quand il avait sa propre fenêtre Fichiers.
use super::linux::*;
use crate::{
    services::{spawn, unescape},
    state::*,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

// ---------- presse-papiers ----------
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
/// Retire les miniatures que le bureau a faites d'un fichier. Elles portent l'empreinte MD5 de son adresse.
pub fn forget_thumbs(cache: &Path, p: &Path) {
    // GNOME et KDE ne laissent pas les mêmes signes en clair.
    let plain = uri(p);
    let loose = "!$&'()*+,;=:@".chars().fold(plain.clone(), |s, c| {
        s.replace(&format!("%{:02X}", c as u32), &c.to_string())
    });
    for u in [plain, loose] {
        let name = format!("{}.png", md5(u.as_bytes()));
        for size in ["normal", "large", "x-large", "xx-large"] {
            let _ = std::fs::remove_file(cache.join(size).join(&name));
        }
    }
}
/// MD5, pour ce seul nom de fichier : jamais pour protéger quoi que ce soit.
fn md5(b: &[u8]) -> String {
    const R: [[u32; 4]; 4] = [
        [7, 12, 17, 22],
        [5, 9, 14, 20],
        [4, 11, 16, 23],
        [6, 10, 15, 21],
    ];
    let mut m = b.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0)
    }
    m.extend((b.len() as u64 * 8).to_le_bytes());
    let mut h = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in m.as_chunks::<64>().0 {
        let w = block.as_chunks::<4>().0;
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => (b & c | !b & d, i),
                1 => (d & b | !d & c, 5 * i + 1),
                2 => (b ^ c ^ d, 3 * i + 5),
                _ => (c ^ (b | !d), 7 * i),
            };
            let k = (((i + 1) as f64).sin().abs() * 4294967296.0) as u32;
            let x = a
                .wrapping_add(f)
                .wrapping_add(k)
                .wrapping_add(u32::from_le_bytes(w[g % 16]));
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(x.rotate_left(R[i / 16][i % 4]));
        }
        for (h, x) in h.iter_mut().zip([a, b, c, d]) {
            *h = h.wrapping_add(x)
        }
    }
    h.iter()
        .flat_map(|x| x.to_le_bytes())
        .map(|x| format!("{x:02x}"))
        .collect()
}
/// « file:///a%20b » ou « file://machine/a » : le chemin. Les autres adresses ne sont pas des fichiers d'ici.
pub fn from_uri(u: &str) -> Option<PathBuf> {
    let p = u.trim().strip_prefix("file://")?;
    p.find('/').map(|i| unescape(&p[i..]).into())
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

// ---------- « Ouvrir avec » ----------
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

// ---------- explorateur par défaut ----------
const DIR: &str = "inode/directory";
const ME: &str = "lucarne-files.desktop";
fn before() -> PathBuf {
    data_dir().join("explorateur-avant")
}
/// Rend l'ouverture des dossiers à l'explorateur d'avant, si une ancienne version de Lucarne l'avait prise.
pub fn hand_back() {
    if default_of(DIR).as_deref() != Some(ME) {
        return;
    }
    let old = fs::read_to_string(before()).unwrap_or_default();
    if write_default(DIR, Some(old.trim()).filter(|o| !o.is_empty())).is_ok() {
        let _ = fs::remove_file(before());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn miniatures_oubliees() {
        assert_eq!(md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5(&[b'a'; 200]), "887f30b43b2867f4a9accceee7d16e6c");
        let d = std::env::temp_dir().join(format!("lucarne-mini-{}", std::process::id()));
        std::fs::create_dir_all(d.join("large")).unwrap();
        // L'adresse telle que KDE l'écrit : parenthèses en clair, espace codée.
        let mini = d
            .join("large")
            .join(format!("{}.png", md5(b"file:///x/a%20(1).png")));
        std::fs::write(&mini, "x").unwrap();
        forget_thumbs(&d, Path::new("/x/a (1).png"));
        assert!(!mini.exists());
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn adresses_de_fichiers() {
        let p = Path::new("/a b/été #1%.txt");
        assert_eq!(uri(p), "file:///a%20b/%C3%A9t%C3%A9%20%231%25.txt");
        assert_eq!(from_uri(&uri(p)).as_deref(), Some(p));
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
}
