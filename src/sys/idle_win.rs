//! Plus personne devant l'écran : Windows garde l'instant du dernier geste. Lu une fois par minute, seulement si on le demande.
use crate::{config::Module, screen::AWAY, services::spawn, state::S};
use std::{
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::Duration,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

fn since() -> Option<Duration> {
    let mut i = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if !GetLastInputInfo(&mut i).as_bool() {
            return None;
        }
        // Ce compteur repart de zéro tous les 49 jours : la différence, elle, reste juste.
        let now = windows::Win32::System::SystemInformation::GetTickCount();
        Some(Duration::from_millis(now.wrapping_sub(i.dwTime) as u64))
    }
}
pub fn watch_away(s: &S) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, SeqCst) {
        return;
    }
    let s = s.clone();
    spawn("absence", move || {
        while s.get().cfg.studio.contains(&Module::ScreenTime) {
            let idle = since().is_some_and(|t| t > AWAY);
            let changed = {
                let mut d = s.get();
                // Un film se regarde sans toucher à rien.
                let away = idle && !d.media.as_ref().is_some_and(|m| m.playing);
                std::mem::replace(&mut d.away, away) != away
            };
            if changed {
                s.poke()
            }
            // Parti, on guette le retour de plus près.
            let nap = if s.get().away { 5 } else { 60 };
            s.pause(Duration::from_secs(nap), |d| {
                !d.cfg.studio.contains(&Module::ScreenTime)
            });
        }
        s.get().away = false;
        ON.store(false, SeqCst)
    });
}
/// Windows ne range pas ses applications : leur nom fera l'affaire.
pub fn categories(_: &str) -> Option<String> {
    None
}
