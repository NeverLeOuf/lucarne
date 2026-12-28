//! Ce qui relie les Fichiers au reste de Windows. L'Explorateur garde sa place par défaut.
use super::win::*;
use crate::state::*;
use std::path::{Path, PathBuf};

pub enum Clip {
    Files(Vec<PathBuf>, bool),
    #[allow(dead_code)] // seul Linux en lit
    Image(Vec<u8>),
    Empty,
    Unknown,
}
/// Windows ne reçoit pas « couper » par cette voie : collé dans l'Explorateur, un fichier coupé ici est copié.
pub fn clip_set(v: &[PathBuf], _cut: bool) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set().file_list(v))
        .is_ok()
}
pub fn clip_get() -> Clip {
    let Ok(mut c) = arboard::Clipboard::new() else {
        return Clip::Unknown;
    };
    match c.get().file_list() {
        Ok(v) if !v.is_empty() => Clip::Files(v, false),
        _ => Clip::Empty,
    }
}
pub fn from_uri(u: &str) -> Option<PathBuf> {
    u.strip_prefix("file:///")
        .map(|p| crate::services::unescape(p).replace('/', "\\").into())
}
pub fn chose(_: &Path) -> bool {
    false
}
/// La fenêtre « Ouvrir avec » de Windows.
pub fn ask_app(p: &Path) -> Result<(), String> {
    let mut c = std::process::Command::new("rundll32.exe");
    std::os::windows::process::CommandExt::raw_arg(c.arg("shell32.dll,OpenAs_RunDLL"), p);
    crate::services::detach(c)
}
#[allow(dead_code)] // « Ouvrir avec » passe par la fenêtre de Windows
pub fn openers(_: &Path) -> (String, Vec<App>, Vec<App>) {
    (String::new(), vec![], apps())
}
pub fn always(_: &str, _: &App) -> Result<(), String> {
    Ok(())
}
pub fn manager(_: Option<bool>) -> Result<bool, String> {
    Ok(false)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub dev: String,
    pub name: String,
    pub at: Option<PathBuf>,
    pub out: bool,
}
pub fn volumes_stamp() -> u64 {
    unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() as u64 }
}
pub fn volumes() -> Vec<Volume> {
    vec![]
}
pub fn mount(_: &str) -> Result<PathBuf, String> {
    Err("Déjà géré par Windows".into())
}
pub fn eject(_: &str) -> Result<(), String> {
    Err("Utilise « Retirer le périphérique » de Windows".into())
}
