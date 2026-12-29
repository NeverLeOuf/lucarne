//! Entrée colle : la copie choisie arrive dans la fenêtre d'où l'on vient. Au moindre doute, elle reste copiée, et on le dit.
use crate::{services::spawn, state::*, sys};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    CtrlV,
    CtrlShiftV,
    /// Aucune touche sûre : la copie suffit.
    No,
}
/// Les terminaux gardent Ctrl+V pour eux.
pub fn how(app: &str) -> How {
    let a = app.to_lowercase();
    let name = a.rsplit(['/', '\\']).next().unwrap_or(&a);
    let name = name.trim_end_matches(".exe").trim_end_matches(".desktop");
    let name = name.rsplit('.').next().unwrap_or(name);
    match name {
        "mintty" | "xterm" | "uxterm" | "urxvt" | "st" | "st-256color" | "conhost" | "cmd" => {
            How::No
        }
        // Celui de Windows accepte Ctrl+V.
        "windowsterminal" => How::CtrlV,
        "konsole"
        | "yakuake"
        | "alacritty"
        | "kitty"
        | "ghostty"
        | "foot"
        | "footclient"
        | "wezterm"
        | "wezterm-gui"
        | "ptyxis"
        | "console"
        | "terminal"
        | "gnome-terminal"
        | "gnome-terminal-server"
        | "terminator"
        | "tilix"
        | "contour"
        | "rio"
        | "warp"
        | "cosmic-term"
        | "xfce4-terminal"
        | "blackbox" => How::CtrlShiftV,
        _ => How::CtrlV,
    }
}
/// La fenêtre qui recevra : celle d'où l'on vient, si elle est toujours là et sait recevoir.
pub fn target<'a>(can: bool, front: &str, wins: &'a [Win]) -> Option<&'a Win> {
    wins.iter()
        .find(|w| can && !front.is_empty() && w.id == front)
        .filter(|w| how(&w.app) != How::No)
}

/// Copie, puis colle dans cette fenêtre une fois qu'elle a repris la main.
pub fn run(s: &S, what: ClipEntry, to: String) -> Result<(), String> {
    match &what {
        ClipEntry::Text(t) => {
            s.get().own_copy = Some(t.clone());
            sys::copy(t)?
        }
        ClipEntry::Image { path, .. } => sys::copy_image(path)?,
        ClipEntry::Files(v) => sys::copy_files(v)?,
    }
    let s = s.clone();
    spawn("coller", move || {
        let t0 = Instant::now();
        // Le panneau se ferme et rend le clavier ; la fenêtre retrouve son champ.
        std::thread::sleep(Duration::from_millis(150));
        let app = |s: &S| {
            let d = s.get();
            let w = d.windows.iter().find(|w| w.id == to)?;
            Some((w.app.clone(), w.active && !d.desktop))
        };
        while t0.elapsed() < Duration::from_millis(1500) {
            let Some((name, active)) = app(&s) else { break };
            if sys::paste::there(&to, active) {
                std::thread::sleep(Duration::from_millis(40));
                // Une autre fenêtre a pu passer devant entre-temps.
                if !app(&s).is_some_and(|(_, active)| sys::paste::there(&to, active)) {
                    break;
                }
                if sys::paste::press(&to, how(&name) == How::CtrlShiftV) {
                    return;
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        s.toast("Copié, prêt à coller")
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn la_bonne_touche() {
        for (app, h) in [
            ("firefox", How::CtrlV),
            ("org.kde.konsole", How::CtrlShiftV),
            ("com.mitchellh.ghostty", How::CtrlShiftV),
            (r"C:\Program Files\Alacritty\alacritty.exe", How::CtrlShiftV),
            (r"C:\x\WindowsTerminal.exe", How::CtrlV),
            ("xterm", How::No),
            ("org.gnome.Terminal", How::CtrlShiftV),
            ("org.xfce.terminal", How::CtrlShiftV),
            ("org.kde.kate", How::CtrlV),
        ] {
            assert_eq!(how(app), h, "{app}")
        }
    }
    #[test]
    fn seulement_ou_l_on_etait() {
        let w = |id: &str, app: &str| Win {
            id: id.into(),
            app: app.into(),
            ..Default::default()
        };
        let v = [w("1", "kate"), w("2", "xterm")];
        let t = |can, front| target(can, front, &v).map(|w| w.id.as_str());
        assert_eq!(t(true, "1"), Some("1"));
        assert_eq!(t(false, "1"), None, "le bureau ne le permet pas");
        assert_eq!(t(true, ""), None, "aucune fenêtre devant");
        assert_eq!(t(true, "9"), None, "fermée depuis");
        assert_eq!(t(true, "2"), None, "terminal sans raccourci sûr");
    }
}
