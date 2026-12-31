#[cfg(target_os = "linux")]
pub mod appimage;
#[cfg(target_os = "linux")]
pub mod bus;
#[cfg(target_os = "linux")]
pub mod cast;
#[cfg(target_os = "linux")]
mod clip_wl;
#[cfg(target_os = "linux")]
#[path = "desk_linux.rs"]
pub mod desk;
#[cfg(target_os = "linux")]
#[path = "drag_linux.rs"]
pub mod drag;
#[cfg(target_os = "linux")]
mod ended;
#[cfg(target_os = "linux")]
#[path = "headset_linux.rs"]
mod headset;
#[cfg(target_os = "linux")]
#[path = "keyring_linux.rs"]
pub mod keyring;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
#[path = "phone_linux.rs"]
pub mod phone;
#[cfg(target_os = "linux")]
#[path = "power_linux.rs"]
mod power;
#[cfg(target_os = "linux")]
#[path = "probe_linux.rs"]
pub mod probe;
#[cfg(target_os = "linux")]
pub use drag::{copy_files, read_text};
#[cfg(target_os = "linux")]
pub mod damage;
#[cfg(target_os = "linux")]
pub mod layer;
#[cfg(target_os = "linux")]
pub mod x11;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "linux")]
pub mod appmenu;
#[cfg(target_os = "linux")]
pub mod cycle;
#[cfg(target_os = "linux")]
mod icons;
#[cfg(target_os = "linux")]
mod osd;
#[cfg(target_os = "linux")]
pub use icons::{icon, window_icon};
#[cfg(all(test, target_os = "linux"))]
#[path = "essai_linux.rs"]
pub(crate) mod essai;
#[cfg(target_os = "linux")]
mod kwin;
#[cfg(target_os = "linux")]
#[path = "paste_linux.rs"]
pub mod paste;
#[cfg(windows)]
#[path = "paste_win.rs"]
pub mod paste;
#[cfg(target_os = "linux")]
#[path = "sentry_linux.rs"]
pub mod sentry;
#[cfg(target_os = "linux")]
mod sound;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
pub use tray::{replace_panel, tray_icon};
#[cfg(target_os = "linux")]
pub mod portal;
#[cfg(target_os = "linux")]
pub use portal::{pick_dir, pick_file};
#[cfg(windows)]
#[path = "desk_win.rs"]
pub mod desk;
#[cfg(windows)]
#[path = "drag_win.rs"]
pub mod drag;
#[cfg(windows)]
#[path = "headset_win.rs"]
mod headset;
#[cfg(windows)]
#[path = "keyring_win.rs"]
pub mod keyring;
#[cfg(windows)]
mod notif_win;
#[cfg(windows)]
mod wifi_win;
#[cfg(windows)]
pub use wifi_win::wifi;
#[cfg(windows)]
#[path = "phone_win.rs"]
pub mod phone;
#[cfg(windows)]
pub mod pin_win;
#[cfg(windows)]
#[path = "probe_win.rs"]
pub mod probe;
#[cfg(windows)]
#[path = "sentry_win.rs"]
pub mod sentry;
#[cfg(windows)]
#[path = "sheet_win.rs"]
pub mod sheet;
#[cfg(windows)]
mod sound_win;
#[cfg(windows)]
mod tray_win;
#[cfg(windows)]
pub use drag::{copy_files, read_text};
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

// ---------- processus ----------
/// D'où vient un processus : son unité systemd, l'application que Lucarne a lancée, et s'il est à nous.
#[derive(Default, Clone, Debug)]
pub struct Origin {
    pub unit: Option<String>,
    pub tag: Option<String>,
    pub mine: bool,
}
/// Ce que fait la carte graphique, en tout et par processus.
#[derive(Default, Clone)]
pub struct GpuUse {
    pub busy: f32,
    pub mem: u64,
    pub total: u64,
    pub temp: Option<f32>,
    pub per: std::collections::HashMap<u32, f32>,
}
/// Un programme qui s'ouvre avec la session.
#[derive(Clone, Debug, PartialEq)]
pub struct Startup {
    pub id: String,
    pub name: String,
    pub cmd: String,
    pub on: bool,
}

// ---------- notifications ----------
/// Une notification vient d'arriver sur cet ordinateur.
/// `from` : le nom qu'elle se donne ; `app` : de quoi retrouver sa fenêtre.
fn notified(
    s: &crate::state::S,
    from: &str,
    app: &str,
    title: String,
    body: String,
    link: Option<crate::state::Origin>,
) {
    s.update(|d| {
        // Sans titre, le texte en tient lieu : rien ne se perd en silence.
        let (title, body) = if title.trim().is_empty() {
            (body, String::new())
        } else {
            (title, body)
        };
        // Redite dans la foulée (une progression, une correction) : une seule suffit.
        let again = d.notifs.first().is_some_and(|n| {
            n.title == title
                && n.body == body
                && (chrono::Local::now() - n.at).num_milliseconds() < 2000
        });
        if !d.cfg.notifications || title.trim().is_empty() || again {
            return false;
        }
        let all = format!("{title}\n{body}");
        let code = crate::codes::find(&all);
        let mail = match code {
            None => crate::codes::mail(from, &all),
            _ => None,
        };
        // En silence, pendant une prise ou un Focus, elle attend dans la liste ; un code demandé reste utile tout de suite.
        if !(d.quiet || d.calm()) || code.is_some() || mail.is_some() {
            d.notif_seq += 1;
            if !d.immersed() {
                crate::haptic::play(if code.is_some() || mail.is_some() {
                    crate::haptic::Cue::Code
                } else {
                    crate::haptic::Cue::Notice
                })
            }
        }
        d.notifs.insert(
            0,
            crate::state::Notif {
                title,
                body,
                at: chrono::Local::now(),
                code,
                mail,
                app: app.to_owned(),
                link,
            },
        );
        d.notifs.truncate(30);
        true
    });
}

// ---------- repartir après une erreur ----------
const AGAIN: &str = "LUCARNE_REPRISE";
fn again() -> u32 {
    std::env::var(AGAIN)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}
/// Combien de reprises de suite, ou None s'il vaut mieux s'arrêter : une erreur dès le départ se répéterait sans fin.
fn next_try(done: u32, up: std::time::Duration) -> Option<u32> {
    if up.as_secs() > 60 {
        Some(1)
    } else {
        (done < 3).then_some(done + 1)
    }
}
