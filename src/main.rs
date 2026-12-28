#![cfg_attr(windows, windows_subsystem = "windows")]
mod agendas;
mod agents;
mod ai;
mod caldav;
mod color;
mod config;
mod errand;
mod fonts;
mod glass;
mod google;
mod guard;
mod haptic;
mod headset;
mod host;
mod icons;
mod ics;
mod index;
mod knobs;
mod launch;
mod mail;
mod mcp;
mod qr;
mod query;
mod screen;
mod services;
mod share;
mod shelf;
mod shell;
#[cfg(target_os = "linux")]
mod shot;
mod spectrum;
mod state;
mod sys;
mod theme;
mod tools;
mod ui;
mod update;
mod vault;
#[cfg(target_os = "linux")]
mod webcam;
mod wifi;

const HELP: &str = "lucarne                     lance la barre
lucarne search|launcher|switch|clip|hub|quick|calendar|monitor|desks|agents|codes
                   |phone|prefs|close|quit
                            pilote la barre en cours
lucarne files [dossier]     explorateur (« files --rendre » rend sa place à celui d'avant)
lucarne tasks               moniteur (« tasks carte:memoire » : à cette page)
lucarne notes [fichier]     bloc-notes
lucarne calc                calculatrice
lucarne photos [image]      visionneuse
lucarne settings            réglages
lucarne agent …             suit un agent IA (détail : lucarne agent)
lucarne mcp                 répond aux assistants IA (à autoriser dans les réglages)
lucarne hotkey [restore]    donne Alt+Espace à Lucarne, ou le rend
lucarne remove              retire ce que l'AppImage a posé, garde notes et réglages
lucarne --version           version
lucarne kde                 remet la barre de KDE, si Lucarne s'est arrêtée brutalement";

fn main() {
    // Deux réserves de mémoire au plus, au lieu d'une par thread.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        // Une grosse image va dans sa propre réserve, rendue dès qu'elle ne sert plus. Sans ce seuil fixe, la
        // bibliothèque C le monte jusqu'à 32 Mo et garde ces trous pour elle.
        libc::mallopt(libc::M_MMAP_THRESHOLD, 512 << 10);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 2 << 20);
    }
    let a: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(target_os = "linux")]
    sys::appimage::settle(&a);
    if let Err(e) = match a.first().map(String::as_str) {
        #[cfg(target_os = "linux")]
        Some("shot") => shot::run(&a[1..]),
        None => bar(),
        Some("--help" | "-h" | "help") => {
            println!("{HELP}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("lucarne {}", update::VERSION);
            Ok(())
        }
        #[cfg(target_os = "linux")]
        Some("remove") => sys::appimage::remove(),
        #[cfg(target_os = "linux")]
        Some("files") if a.get(1).is_some_and(|x| x == "--rendre") => {
            sys::desk::manager(Some(false)).map(|_| ())
        }
        Some("agent") => agents::command(&a[1..]),
        Some("mcp") => mcp::serve(),
        Some("settings") if sys::send("prefs") => Ok(()),
        Some(t @ ("files" | "tasks" | "notes" | "calc" | "photos" | "settings")) => {
            tools::run(t, a.get(1).map_or("", String::as_str))
        }
        #[cfg(target_os = "linux")]
        Some("kde") => sys::replace_panel(false),
        Some("hotkey") => sys::alt_space(a.get(1).is_none_or(|x| x != "restore")),
        Some(c) if state::Cmd::parse(c).is_none() => {
            Err(format!("commande inconnue : {c}\n{HELP}"))
        }
        Some(c) => {
            if sys::send(c) {
                Ok(())
            } else {
                Err("Lucarne ne tourne pas".into())
            }
        }
    } {
        eprintln!("lucarne : {e}");
        std::process::exit(1);
    }
}
struct ExitGuard(state::S);
impl Drop for ExitGuard {
    fn drop(&mut self) {
        self.0.flush();
        sys::stop();
    }
}

fn bar() -> Result<(), String> {
    let s = state::Shared::new();
    if !sys::single(&s) {
        return Err("déjà lancée".into());
    }
    let _guard = ExitGuard(s.clone());
    #[cfg(target_os = "linux")]
    sys::install_signals(&s);
    #[cfg(target_os = "linux")]
    sys::revive(&s);
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .thread_name(|_| "index".into())
        .build_global();
    services::start(&s);
    #[cfg(target_os = "linux")]
    sys::refresh_autostart();
    #[cfg(windows)]
    update::watch(s.clone());
    #[cfg(target_os = "linux")]
    let r = if std::env::var_os("LUCARNE_WINDOW").is_some() {
        host::run(s.clone())
    } else {
        sys::layer::run(s.clone()).or_else(|e| {
            eprintln!("lucarne : pas de layer-shell ({e}), mode fenêtre");
            host::run(s.clone())
        })
    };
    #[cfg(windows)]
    let r = host::run(s.clone());
    drop(_guard);
    r
}
