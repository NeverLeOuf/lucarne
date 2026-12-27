//! La capture volante : une capture vient d'être prise, l'encoche la montre quelques secondes, prête à être glissée ailleurs.
//! Les systèmes l'annoncent par le presse-papiers ou par un fichier dans le dossier des captures : rien n'est surveillé en boucle.
use crate::state::*;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

/// La dernière capture, tant qu'on ne s'en est pas servi.
#[derive(Clone, Debug, PartialEq)]
pub struct Fly {
    pub file: PathBuf,
    pub at: Instant,
    ours: bool, // écrite par nous depuis le presse-papiers, et non par l'outil de capture
}
/// Le même geste donne souvent une copie et un fichier : à moins de deux secondes d'écart, c'est la même capture.
const TWICE: Duration = Duration::from_secs(2);
/// Un presse-papiers sans fichier : la capture attend dans le cache, avec les précédentes.
const KEEP: usize = 20;

/// Quand la barre a elle-même demandé une capture : la prochaine image copiée est la bonne.
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
/// Les images que la barre écrit : l'une d'elles, posée dans le dossier des captures, n'en est pas une.
static OWN: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);

pub fn asked() {
    *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now())
}
pub fn expected() -> bool {
    ASKED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
}
pub fn own(p: &Path) {
    let mut g = OWN.lock().unwrap_or_else(|e| e.into_inner());
    g.push(p.into());
    if g.len() > 64 {
        g.remove(0);
    }
}

/// L'outil de capture a écrit un fichier.
pub fn file(s: &S, p: PathBuf) {
    if !crate::shelf::picture(&p) || OWN.lock().unwrap_or_else(|e| e.into_inner()).contains(&p) {
        return;
    }
    show(s, p, false)
}
/// Une capture n'est que dans le presse-papiers : elle devient un fichier, sans quoi aucune application ne la prendrait.
pub fn paste(s: &S, png: &[u8]) {
    *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let recent = |d: &Data| d.fly.as_ref().is_some_and(|f| f.at.elapsed() < TWICE);
    if recent(&s.get()) || image::guess_format(png).is_err() {
        return;
    }
    let Some(dir) = dirs::cache_dir().map(|d| d.join("lucarne/captures")) else {
        return;
    };
    if let Some(p) = save(&dir, png) {
        show(s, p, true)
    }
}
fn save(dir: &Path, png: &[u8]) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    let mut old: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|f| f.path())
        .filter(|p| crate::shelf::picture(p))
        .collect();
    // Le nom commence par la date : l'ordre des noms est celui des captures.
    old.sort();
    for p in old.iter().rev().skip(KEEP - 1) {
        let _ = std::fs::remove_file(p);
    }
    let p = dir.join(format!(
        "Capture {}.png",
        chrono::Local::now().format("%Y-%m-%d %H.%M.%S%.3f")
    ));
    std::fs::write(&p, png).ok()?;
    Some(p)
}
fn show(s: &S, file: PathBuf, ours: bool) {
    s.update(|d| {
        if !d.cfg.fly {
            return false;
        }
        if let Some(f) = d.fly.as_mut().filter(|f| f.at.elapsed() < TWICE) {
            // Le vrai fichier prend la place de notre copie, sans relancer l'annonce.
            if f.ours && !ours {
                (f.file, f.ours) = (file, false);
                return true;
            }
            if ours || f.file == file {
                return false;
            }
        }
        d.fly = Some(Fly {
            file,
            at: Instant::now(),
            ours,
        });
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const PNG: &[u8] = include_bytes!("../assets/essai-lecture.png");

    #[test]
    fn copie_puis_fichier_une_seule_capture() {
        let s = Shared::demo();
        s.get().cfg.fly = true;
        show(&s, "/tmp/copie.png".into(), true);
        let at = s.get().fly.as_ref().map(|f| f.at);
        file(&s, "/tmp/Capture.png".into());
        let f = s.get().fly.clone().unwrap();
        assert_eq!((f.file, Some(f.at)), ("/tmp/Capture.png".into(), at));
        // Dans l'autre sens, la copie n'apporte rien.
        paste(&s, PNG);
        assert_eq!(
            s.get().fly.as_ref().map(|f| f.file.clone()),
            Some("/tmp/Capture.png".into())
        );
    }
    #[test]
    fn ni_les_notres_ni_quand_c_est_coupe() {
        let s = Shared::demo();
        s.get().cfg.fly = true;
        own(Path::new("/tmp/Capture (léger).jpg"));
        file(&s, "/tmp/Capture (léger).jpg".into());
        file(&s, "/tmp/notes.txt".into());
        assert_eq!(s.get().fly, None);
        s.get().cfg.fly = false;
        file(&s, "/tmp/Autre.png".into());
        assert_eq!(s.get().fly, None);
    }
    #[test]
    fn cache_borne() {
        let d = std::env::temp_dir().join(format!("lucarne-captures-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for i in 0..30 {
            std::fs::write(d.join(format!("Capture 2020-01-01 00.00.{i:02}.png")), PNG).unwrap()
        }
        let p = save(&d, PNG).unwrap();
        let n = std::fs::read_dir(&d).unwrap().count();
        let last = p.exists() && d.join("Capture 2020-01-01 00.00.29.png").exists();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!((n, last), (KEEP, true));
    }
}
