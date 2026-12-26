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
