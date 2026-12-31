//! Luminosité des écrans (KDE / DDC) et profil d'énergie. Rien n'est relu en boucle : le bureau prévient.
use super::linux::{proxy, session, system};
use crate::state::{Pace, S};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering::SeqCst},
};
use zbus::blocking::Connection;

const BRIGHT: &str = "org.kde.ScreenBrightness";
const PROFILES: &str = "org.freedesktop.UPower.PowerProfiles";
const PROFILES_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

static USER_TOUCHED: AtomicBool = AtomicBool::new(false);
static GAME: Mutex<Game> = Mutex::new(Game {
    held: false,
    before: None,
});

struct Game {
    held: bool,
    before: Option<Pace>,
}

fn lock() -> std::sync::MutexGuard<'static, Game> {
    GAME.lock().unwrap_or_else(|e| e.into_inner())
}

fn displays() -> Vec<String> {
    session()
        .and_then(|c| proxy(c, BRIGHT, "/org/kde/ScreenBrightness", BRIGHT))
        .and_then(|p| p.get_property::<Vec<String>>("DisplaysDBusNames").ok())
        .unwrap_or_default()
}

fn display(c: &Connection, name: &str) -> Option<zbus::blocking::Proxy<'static>> {
    proxy(
        c,
        BRIGHT,
        &format!("/org/kde/ScreenBrightness/{name}"),
        "org.kde.ScreenBrightness.Display",
    )
}

/// Luminosité 0..1 du premier écran réglable annoncé par KDE. Rien si le service est absent.
pub fn brightness() -> Option<f32> {
    let c = session()?;
    for name in displays() {
        let p = display(c, &name)?;
        let max: i32 = p.get_property("MaxBrightness").ok()?;
        let cur: i32 = p.get_property("Brightness").ok()?;
        if max > 0 {
            return Some((cur as f32 / max as f32).clamp(0.0, 1.0));
        }
    }
    None
}

pub fn set_brightness(v: f32) -> Result<(), String> {
    let c = session().ok_or("Le bureau ne répond pas")?;
    let names = displays();
    if names.is_empty() {
        return Err("Pas d'écran réglable".into());
    }
    let mut any = false;
    for name in names {
        let Some(p) = display(c, &name) else { continue };
        let Ok(max) = p.get_property::<i32>("MaxBrightness") else {
            continue;
        };
        if max <= 0 {
            continue;
        }
        let n = (v.clamp(0.02, 1.0) * max as f32).round() as i32;
        p.call_method("SetBrightness", &(n, 0u32))
            .map_err(|e| e.to_string())?;
        any = true;
    }
    if any {
        Ok(())
    } else {
        Err("Pas d'écran réglable".into())
    }
}

fn profiles() -> Option<zbus::blocking::Proxy<'static>> {
    proxy(system()?, PROFILES, PROFILES_PATH, PROFILES)
}

pub fn pace() -> Option<Pace> {
    let p = profiles()?;
    Pace::parse(&p.get_property::<String>("ActiveProfile").ok()?)
}

pub fn set_pace(pace: Pace) -> Result<(), String> {
    let p = profiles().ok_or("Les profils d'énergie ne sont pas là")?;
    p.set_property("ActiveProfile", pace.id())
        .map_err(|e| e.to_string())
}

/// Un tap dans les Contrôles : le jeu en cours ne reprend plus la main.
pub fn user_set(pace: Pace) -> Result<(), String> {
    USER_TOUCHED.store(true, SeqCst);
    set_pace(pace)
}

/// Écoute luminosité et profil, et prévient la barre. Dort entre deux signaux.
pub fn listen(s: &S) {
    let s2 = s.clone();
    crate::services::spawn("energie", move || {
        loop {
            let Some(c) = system() else {
                std::thread::sleep(std::time::Duration::from_secs(15));
                continue;
            };
            let Ok(it) = super::bus::Heard::rule(
                "type='signal',path='/org/freedesktop/UPower/PowerProfiles',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
                c,
            ) else {
                std::thread::sleep(std::time::Duration::from_secs(15));
                continue;
            };
            tell_pace(&s2);
            for _ in it.flatten() {
                tell_pace(&s2);
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
    loop {
        let Some(c) = session() else {
            std::thread::sleep(std::time::Duration::from_secs(15));
            continue;
        };
        let Ok(it) = super::bus::Heard::rule("type='signal',sender='org.kde.ScreenBrightness'", c)
        else {
            std::thread::sleep(std::time::Duration::from_secs(15));
            continue;
        };
        tell_light(s);
        for _ in it.flatten() {
            tell_light(s);
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

fn tell_light(s: &S) {
    if let Some(v) = brightness() {
        s.update(|d| {
            let c = d.status.brightness != Some(v);
            d.status.brightness = Some(v);
            c
        });
        s.poke();
    }
}

fn tell_pace(s: &S) {
    let v = pace();
    s.update(|d| {
        let c = d.status.pace != v;
        d.status.pace = v;
        c
    });
    s.poke();
}

/// Plein écran : Performance. Sortie : le profil d'avant, sauf si tu as choisi pendant ce temps.
pub fn follow_game(s: &S) {
    let mut seen = s.get().immersed();
    apply_game(s, seen);
    loop {
        s.pause(std::time::Duration::from_secs(600), |d| {
            d.immersed() != seen
        });
        seen = s.get().immersed();
        apply_game(s, seen);
    }
}

fn apply_game(s: &S, on: bool) {
    let mut g = lock();
    if on && !g.held {
        g.before = pace();
        g.held = true;
        USER_TOUCHED.store(false, SeqCst);
        drop(g);
        if pace() != Some(Pace::Perf) {
            let _ = set_pace(Pace::Perf);
        }
        tell_pace(s);
        return;
    }
    if !on && g.held {
        let restore = if USER_TOUCHED.load(SeqCst) {
            None
        } else {
            g.before
        };
        g.held = false;
        g.before = None;
        drop(g);
        if let Some(p) = restore {
            let _ = set_pace(p);
        }
        tell_pace(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profils_humains() {
        assert_eq!(Pace::parse("power-saver"), Some(Pace::Eco));
        assert_eq!(Pace::parse("balanced"), Some(Pace::Balance));
        assert_eq!(Pace::parse("performance"), Some(Pace::Perf));
        assert_eq!(Pace::Eco.label(), "Économie");
        assert_eq!(Pace::Balance.id(), "balanced");
        assert!(Pace::parse("turbo").is_none());
    }
}
