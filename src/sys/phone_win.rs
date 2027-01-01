//! KDE Connect ne se pilote que sous Linux ; ici, tout passe par LocalSend.
use crate::state::*;
use std::path::PathBuf;

pub fn run(_: &S) {}
pub fn send(_: &str, _: &[PathBuf]) -> Result<(), String> {
    Err("KDE Connect n'est pas là".into())
}
/// Windows demande lui-même, à la première écoute, s'il faut laisser passer.
pub fn shut(_: u16) -> Option<String> {
    None
}
pub fn unlock(_: &str) -> Result<(), String> {
    Ok(())
}
pub fn fenced() -> Option<(u16, u16)> {
    None
}
pub fn bridge_shut() -> Option<String> {
    None
}
pub fn unlock_bridge(_: &str) -> Result<(), String> {
    Ok(())
}
