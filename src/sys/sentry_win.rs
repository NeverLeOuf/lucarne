//! La sentinelle : un second Lucarne, minuscule et endormi, qui attend la fin du premier. Tué net, celui-ci ne peut plus
//! rendre la barre des tâches ; elle le fait à sa place. Arrêté proprement, elle s'en va sans rien toucher.
use super::win::{hw_real, running, show_all};
use std::{os::windows::process::CommandExt, process::Command, time::Duration};
use windows::Win32::{
    Foundation::*, System::Threading::*, UI::WindowsAndMessaging::IsWindowVisible,
};

fn send(how: &str, pid: u32) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe)
            .args([how, &pid.to_string()])
            .creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0)
            .spawn();
    }
}
/// À appeler dès que la barre des tâches est cachée. Une seule par Lucarne.
pub(super) fn post() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| send("relais", std::process::id()));
}
/// Lancée par un programme qui finit aussitôt, elle n'est l'enfant de personne : « Terminer l'arborescence » ne l'atteint pas.
pub fn relay(pid: u32) {
    send("garde", pid)
}
fn hidden() -> bool {
    hw_real().is_none_or(|h| !unsafe { IsWindowVisible(h) }.as_bool())
}
/// Le corps de la sentinelle.
pub fn watch(pid: u32) {
    let code = unsafe {
        // Introuvable : déjà partie, et sans doute mal.
        let mut code = 1;
        if let Ok(p) = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        ) {
            // Pendant l'attente, elle ne garde presque rien en mémoire.
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            let _ = WaitForSingleObject(p, INFINITE);
            let _ = GetExitCodeProcess(p, &mut code);
            let _ = CloseHandle(p);
        }
        code
    };
    // Un départ propre a déjà tout rendu : s'en aller tout de suite, l'installateur attend peut-être le fichier.
    if code == 0 && !hidden() {
        return;
    }
    // Une relance, ou une mise à jour, prend un instant : elle passe avant.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(250));
        if running() {
            return;
        }
    }
    // L'explorateur est peut-être tombé avec elle : on attend qu'il y ait une barre à rendre.
    for _ in 0..600 {
        if running() {
            return;
        }
        show_all();
        std::thread::sleep(Duration::from_secs(1));
        if !hidden() {
            return;
        }
    }
}
