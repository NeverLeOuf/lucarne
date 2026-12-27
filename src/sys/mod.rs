#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub mod appimage;
#[cfg(target_os = "linux")]
#[path = "probe_linux.rs"]
pub mod probe;
#[cfg(target_os = "linux")]
#[path = "desk_linux.rs"]
pub mod desk;
#[cfg(target_os = "linux")]
mod clip_wl;
#[cfg(target_os = "linux")]
pub mod damage;
#[cfg(target_os = "linux")]
pub mod layer;
#[cfg(target_os = "linux")]
pub mod x11;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "linux")]
pub mod cycle;
#[cfg(target_os = "linux")]
pub mod appmenu;
#[cfg(target_os = "linux")]
mod icons;
#[cfg(target_os = "linux")]
pub use icons::{icon, window_icon};
#[cfg(target_os = "linux")]
mod kwin;
#[cfg(target_os = "linux")]
mod sound;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
pub use tray::{replace_panel, tray_icon};
#[cfg(windows)]
mod win;
#[cfg(windows)]
#[path = "probe_win.rs"]
pub mod probe;
#[cfg(windows)]
#[path = "desk_win.rs"]
pub mod desk;
#[cfg(windows)]
pub use win::*;

// ---------- repartir après une erreur ----------
const AGAIN: &str = "LUCARNE_REPRISE";
fn again() -> u32 { std::env::var(AGAIN).ok().and_then(|v| v.parse().ok()).unwrap_or(0) }
/// Combien de reprises de suite, ou None s'il vaut mieux s'arrêter : une erreur dès le départ se répéterait sans fin.
fn next_try(done: u32, up: std::time::Duration) -> Option<u32> {
    if up.as_secs() > 60 { Some(1) } else { (done < 3).then_some(done + 1) }
}
/// Garde la dernière erreur dans un fichier, pour pouvoir la montrer.
fn note_crash(i: &std::panic::PanicHookInfo) {
    let t = format!("{} · Lucarne {} · {}\n{i}\n", chrono::Local::now().format("%d/%m/%Y %H:%M:%S"), env!("CARGO_PKG_VERSION"), std::thread::current().name().unwrap_or("?"));
    let _ = std::fs::create_dir_all(crate::state::data_dir());
    let _ = std::fs::write(crate::state::data_dir().join("plantage.txt"), t);
}
