//! Les couleurs chaudes du soir, que Plasma sait déjà faire : Lucarne les montre et les allume, rien de plus.
use super::linux::*;
use crate::state::Night;

fn put(key: &str, v: Option<&str>) -> Result<(), String> {
    let mut a = vec![
        "--notify",
        "--file",
        "kwinrc",
        "--group",
        "NightColor",
        "--key",
        key,
    ];
    match v {
        Some(v) => a.push(v),
        None => a.extend(["--delete", ""]),
    }
    sh("kwriteconfig6", &a)
}
/// Allumées, elles suivent le soleil.
pub fn enable() -> Result<(), String> {
    put("Mode", None)?;
    put("Active", Some("true"))
}
pub fn night() -> Option<Night> {
    let p = proxy(
        session()?,
        "org.kde.KWin.NightLight",
        "/org/kde/KWin/NightLight",
        "org.freedesktop.DBus.Properties",
    )?;
    let a: Props = p.call("GetAll", &("org.kde.KWin.NightLight",)).ok()?;
    let f = |k: &str| a.get(k).is_some_and(|v| b_of(v));
    let n = |k: &str| a.get(k).and_then(|v| n_of(v)).unwrap_or(0.0);
    if !f("available") {
        return None;
    }
    Some(Night {
        on: f("enabled"),
        paused: f("inhibited"),
        day: f("daylight"),
        next: n("scheduledTransitionDateTime") as i64,
    })
}
