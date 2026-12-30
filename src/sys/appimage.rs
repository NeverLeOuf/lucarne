//! AppImage : Lucarne se pose à une place fixe avant de démarrer.
//! KWin n'accorde miniatures et menus qu'à un programme dont le chemin figure dans un .desktop ; celui d'une
//! AppImage change à chaque lancement. Le fichier téléchargé reste la seule chose à mettre à jour.
use crate::state::data_dir;
use std::{
    ffi::OsStr,
    fs, io,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};

/// Où trouver l'AppImage, une fois ses propres variables retirées.
const FROM: &str = "LUCARNE_APPIMAGE";
const TOOLS: [(&str, &str, &str); 3] = [
    ("", "Lucarne", ""),
    ("-tasks", "Moniteur (Lucarne)", " tasks"),
    ("-settings", "Réglages de Lucarne", " settings"),
];
const GONE: [&str; 4] = ["-files", "-calc", "-photos", "-notes"];

fn home() -> PathBuf {
    data_dir().join("app")
}
fn menus() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join("applications")
}
/// L'AppImage d'où vient cette Lucarne, s'il y en a une.
pub fn source() -> Option<PathBuf> {
    std::env::var_os(FROM)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

/// Lancée depuis une AppImage : met la copie à jour s'il le faut, puis continue depuis elle.
pub fn settle(args: &[String]) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let (bin, note) = (home().join("lucarne"), home().join("source"));
    // Copie lancée seule, à l'ouverture de session : l'AppImage passe devant, au cas où elle aurait été mise à jour.
    if args.is_empty()
        && exe == bin
        && std::env::var_os(FROM).is_none()
        && let Some(img) = fs::read(&note)
            .ok()
            .and_then(|p| latest(Path::new(OsStr::from_bytes(&p))))
    {
        eprintln!("lucarne : {}", Command::new(img).exec());
        return;
    }
    let (Some(img), Some(dir)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) else {
        return;
    };
    // Ces variables peuvent aussi venir d'une autre AppImage, qui aurait lancé Lucarne.
    if !fs::canonicalize(dir).is_ok_and(|d| exe.starts_with(d)) {
        return;
    }
    // Un outil n'interrompt pas la barre : seule une barre relancée change de version.
    if !bin.exists() || (args.is_empty() && !same(&exe, &bin)) {
        if bin.exists() {
            super::send("quit");
        }
        if let Err(e) = place(&exe, &bin, &menus()) {
            eprintln!("lucarne : copie impossible ({e}), miniatures et menus indisponibles");
            return;
        }
        let _ = Command::new("kbuildsycoca6").output();
    }
    let _ = fs::write(note, img.as_bytes());
    // Sans cela, les applications lancées par Lucarne se croiraient dans son AppImage.
    let e = Command::new(&bin)
        .args(args)
        .env_remove("APPIMAGE")
        .env_remove("APPDIR")
        .env_remove("ARGV0")
        .env_remove("OWD")
        .env(FROM, img)
        .exec();
    eprintln!("lucarne : {e}");
}
/// L'AppImage notée, ou celle qui l'a remplacée : certains gestionnaires mettent la version dans le nom du fichier.
fn latest(old: &Path) -> Option<PathBuf> {
    if old.is_file() {
        return Some(old.into());
    }
    let ok = |p: &Path| {
        p.is_file()
            && p.file_name().is_some_and(|n| {
                let n = n.to_string_lossy().to_lowercase();
                n.starts_with("lucarne") && n.ends_with(".appimage")
            })
    };
    fs::read_dir(old.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| ok(p))
        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}
fn same(a: &Path, b: &Path) -> bool {
    let len = |p| fs::metadata(p).map(|m| m.len()).ok();
    len(a) == len(b) && fs::read(a).ok() == fs::read(b).ok()
}
fn place(exe: &Path, bin: &Path, menus: &Path) -> io::Result<()> {
    let dir = bin.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    fs::create_dir_all(menus)?;
    // Écrite à côté puis renommée : jamais de copie à moitié faite.
    let tmp = dir.join(format!("lucarne.{}", std::process::id()));
    fs::copy(exe, &tmp)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    fs::rename(&tmp, bin)?;
    let icon = dir.join("lucarne.svg");
    fs::write(&icon, include_bytes!("../../assets/lucarne.svg"))?;
    // D'anciens outils : leur entrée de menu n'ouvrirait plus rien.
    for id in GONE {
        let f = menus.join(file(id));
        if ours(&f, bin) {
            let _ = fs::remove_file(f);
        }
    }
    for (id, name, arg) in TOOLS {
        let f = menus.join(file(id));
        if f.exists() && !ours(&f, bin) {
            continue;
        }
        fs::write(
            f,
            format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{}\"{arg}\nIcon={}\nNoDisplay=true\nTerminal=false\nX-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2\nX-KDE-Wayland-Interfaces=org_kde_plasma_window_management,org_kde_kwin_fake_input\n",
                bin.display(),
                icon.display()
            ),
        )?;
    }
    Ok(())
}
/// Celui de la barre a son propre nom : « lucarne.desktop » revient au gestionnaire d'AppImage ou à install.sh.
fn file(id: &str) -> String {
    if id.is_empty() {
        "lucarne-kwin.desktop".into()
    } else {
        format!("lucarne{id}.desktop")
    }
}
fn ours(f: &Path, bin: &Path) -> bool {
    fs::read_to_string(f).is_ok_and(|t| t.contains(&format!("Exec=\"{}\"", bin.display())))
}

/// `lucarne remove` : rend le bureau tel qu'il était. Notes et réglages restent.
pub fn remove() -> Result<(), String> {
    super::send("quit");
    let _ = super::replace_panel(false);
    let _ = super::alt_space(false);
    super::desk::hand_back();
    let _ = crate::agents::command(&["unlink".into()]);
    let bin = home().join("lucarne");
    for id in TOOLS.iter().map(|t| t.0).chain(GONE) {
        let f = menus().join(file(id));
        if ours(&f, &bin) {
            let _ = fs::remove_file(f);
        }
    }
    let _ = super::autostart(Some(false));
    if home().exists() {
        fs::remove_dir_all(home()).map_err(|e| e.to_string())?
    }
    if let Some(c) = dirs::cache_dir() {
        let _ = fs::remove_dir_all(c.join("lucarne"));
    } // vignettes et index
    println!(
        "Lucarne est retirée. Tes notes et réglages sont conservés. Il reste à supprimer le fichier AppImage."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copie_et_droits() {
        let d = std::env::temp_dir().join(format!("lucarne appimage {}", std::process::id()));
        let (exe, bin, m) = (
            d.join("source"),
            d.join("app/lucarne"),
            d.join("applications"),
        );
        fs::create_dir_all(&m).unwrap();
        fs::write(&exe, "un").unwrap();
        // Une entrée posée par install.sh n'est pas la nôtre : elle reste.
        fs::write(
            m.join("lucarne-notes.desktop"),
            "Exec=\"/ailleurs/lucarne\" notes",
        )
        .unwrap();
        place(&exe, &bin, &m).unwrap();
        assert!(same(&exe, &bin));
        assert_eq!(
            fs::metadata(&bin).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert!(
            ours(&m.join("lucarne-kwin.desktop"), &bin)
                && ours(&m.join("lucarne-tasks.desktop"), &bin)
        );
        assert!(
            fs::read_to_string(m.join("lucarne-notes.desktop"))
                .unwrap()
                .contains("ailleurs")
        );
        // La nôtre, d'une version qui avait encore cet outil, s'en va.
        fs::write(
            m.join("lucarne-calc.desktop"),
            format!("Exec=\"{}\" calc", bin.display()),
        )
        .unwrap();
        fs::write(&exe, "de").unwrap();
        assert!(!same(&exe, &bin));
        place(&exe, &bin, &m).unwrap();
        assert!(same(&exe, &bin) && fs::read_dir(d.join("app")).unwrap().count() == 2);
        assert!(!m.join("lucarne-calc.desktop").exists());
        // Renommée par une mise à jour : retrouvée. Disparue : on s'en passe.
        let old = d.join("Lucarne-0.1.0.AppImage");
        assert_eq!(latest(&old), None);
        fs::write(d.join("Lucarne-0.2.0.AppImage"), "").unwrap();
        assert_eq!(latest(&old), Some(d.join("Lucarne-0.2.0.AppImage")));
        fs::remove_dir_all(d).unwrap();
    }
}
