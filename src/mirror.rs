//! L'écran de l'iPhone sur le PC, par UxPlay s'il est installé. Rien ne tourne tant qu'on ne le demande pas.
use crate::state::S;
#[cfg(target_os = "linux")]
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicI32, Ordering::SeqCst},
};

/// Le récepteur en cours ; 0 : aucun, -1 : il démarre.
#[cfg(target_os = "linux")]
static RUN: AtomicI32 = AtomicI32::new(0);
/// Fermé exprès : ce n'est pas une panne.
#[cfg(target_os = "linux")]
static SHUT: AtomicBool = AtomicBool::new(false);
/// Le code à taper sur l'iPhone, tant qu'il attend.
#[cfg(target_os = "linux")]
static PIN: Mutex<String> = Mutex::new(String::new());

/// UxPlay est-il là ? Regardé à part, à chaque ouverture de l'encoche.
#[cfg(target_os = "linux")]
pub fn look(s: &S) {
    let there = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("uxplay").is_file()));
    let pin = || PIN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let new = there.then(|| (RUN.load(SeqCst) > 0).then(pin));
    s.update(|d| {
        let changed = d.mirror != new;
        d.mirror = new;
        changed
    })
}
#[cfg(not(target_os = "linux"))]
pub fn look(_: &S) {}

/// Allume le récepteur, ou l'éteint. Le code à taper sur l'iPhone reste affiché dans les Contrôles.
#[cfg(target_os = "linux")]
pub fn toggle(s: &S) {
    use std::{hash::BuildHasher, os::unix::process::CommandExt, process::*};
    // Réservé d'abord : deux clics rapides n'en lancent pas deux.
    if let Err(pid) = RUN.compare_exchange(0, -1, SeqCst, SeqCst) {
        if pid > 0 {
            SHUT.store(true, SeqCst);
            // SAFETY : un simple signal, à notre propre enfant, pas encore attendu.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        return;
    }
    SHUT.store(false, SeqCst);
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
            RUN.store(0, SeqCst);
            s.toast("L'écran de l'iPhone n'a pas pu démarrer");
            return look(&s);
        };
        *PIN.lock().unwrap_or_else(|e| e.into_inner()) = pin;
        RUN.store(child.id() as i32, SeqCst);
        look(&s);
        let at = std::time::Instant::now();
        // Ce fil attend jusqu'au bout : c'est lui qui le retient en vie.
        let _ = child.wait();
        RUN.store(0, SeqCst);
        look(&s);
        s.toast(if at.elapsed().as_secs() < 3 && !SHUT.load(SeqCst) {
            "L'écran de l'iPhone n'a pas pu démarrer"
        } else {
            "Écran de l'iPhone fermé"
        })
    })
}
#[cfg(not(target_os = "linux"))]
pub fn toggle(_: &S) {}
