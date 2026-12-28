//! Adresses de fichiers de Windows.
use super::win::*;
use crate::state::*;
use std::path::{Path, PathBuf};

pub fn from_uri(u: &str) -> Option<PathBuf> {
    u.strip_prefix("file:///")
        .map(|p| crate::services::unescape(p).replace('/', "\\").into())
}
#[allow(dead_code)] // « Ouvrir avec » passe par la fenêtre de Windows
pub fn openers(_: &Path) -> (String, Vec<App>, Vec<App>) {
    (String::new(), vec![], apps())
}
