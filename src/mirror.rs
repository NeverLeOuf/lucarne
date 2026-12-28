//! L'écran de l'iPhone sur le PC, par UxPlay s'il est installé. Rien ne tourne tant qu'on ne le demande pas.
use crate::state::S;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

/// Le récepteur en cours ; 0 : aucun.
#[cfg(target_os = "linux")]
static RUN: AtomicI32 = AtomicI32::new(0);

/// UxPlay est-il là ? Regardé à part, à chaque ouverture de l'encoche.
#[cfg(target_os = "linux")]
pub fn look(s: &S) {
    let there = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("uxplay").is_file()));
    let new = there.then(|| RUN.load(SeqCst) != 0);
    s.update(|d| std::mem::replace(&mut d.mirror, new) != new)
}
#[cfg(not(target_os = "linux"))]
pub fn look(_: &S) {}

/// Allume le récepteur, ou l'éteint. Le code à taper sur l'iPhone s'affiche dans l'encoche.
#[cfg(target_os = "linux")]
pub fn toggle(s: &S) {
    use std::{hash::BuildHasher, os::unix::process::CommandExt, process::*};
    let pid = RUN.load(SeqCst);
    if pid != 0 {
        // SAFETY : un simple signal, à notre propre enfant, pas encore attendu.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        return;
    }
    let s = s.clone();
    crate::services::spawn("miroir", move || {
        let pin = format!(
            "{:04}",
            std::hash::RandomState::new().hash_one("lucarne") % 10_000
        );
        let mut c = Command::new("uxplay");
        c.args(["-n", "Lucarne", "-nh", "-pin", &pin])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY : `prctl` est permis entre fork et exec. Il s'éteint avec Lucarne, jamais oublié en marche.
        unsafe {
            c.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            })
        };
        let Ok(mut child) = c.spawn() else {
            s.toast("L'écran de l'iPhone n'a pas pu démarrer");
            return look(&s);
        };
        RUN.store(child.id() as i32, SeqCst);
        look(&s);
        s.toast(format!(
            "Sur l'iPhone : Recopie de l'écran, « Lucarne », code {pin}"
        ));
        let at = std::time::Instant::now();
        // Ce fil attend jusqu'au bout : c'est lui qui le retient en vie.
        let _ = child.wait();
        RUN.store(0, SeqCst);
        look(&s);
        s.toast(if at.elapsed().as_secs() < 3 {
            "L'écran de l'iPhone n'a pas pu démarrer"
        } else {
            "Écran de l'iPhone fermé"
        })
    })
}
#[cfg(not(target_os = "linux"))]
pub fn toggle(_: &S) {}
