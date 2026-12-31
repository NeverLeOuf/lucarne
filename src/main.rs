#![cfg_attr(windows, windows_subsystem = "windows")]
mod agendas;
mod agents;
mod caldav;
mod codes;
mod color;
mod config;
mod fonts;
mod google;
mod grab;
mod guard;
mod haptic;
mod headset;
mod host;
mod icons;
mod ics;
mod index;
mod knobs;
mod launch;
mod meant;
mod mirror;
mod paste;
mod pin;
mod plan;
mod qr;
mod query;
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
mod turns;
mod twice;
mod ui;
mod update;
mod vault;
mod wifi;

const HELP: &str = "lucarne                     lance la barre
lucarne search|launcher|hub|quick|calendar|clip|desks|agents|codes|phone|prefs
                   |close|quit
                            pilote la barre en cours
lucarne shelf <fichier>     met le fichier dans ta main (Dolphin : « Dans ta main »)
lucarne tasks               moniteur (« tasks carte:memoire » : à cette page)
lucarne settings            réglages
lucarne agent …             suit un agent IA (détail : lucarne agent)
lucarne remove              retire ce que l'AppImage a posé, garde notes et réglages
lucarne --version           version
lucarne restore             remet la barre du système, si Lucarne s'est arrêtée brutalement";

/// Envoie des fichiers à la barre déjà lancée. Un chemin manquant le dit tout de suite.
fn hold(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("Indique le fichier à prendre dans ta main".into());
    }
    let mut lines = Vec::new();
    for a in args {
        let p = std::path::Path::new(a);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().map_err(|e| e.to_string())?.join(p)
        };
        if !abs.exists() {
            return Err(format!("Ce fichier n'est plus là : {}", abs.display()));
        }
        lines.push(abs.to_string_lossy().into_owned());
    }
    let cmd = format!("shelf:{}", lines.join("\n"));
    if sys::send(&cmd) {
        Ok(())
    } else {
        Err("Lucarne ne tourne pas".into())
    }
}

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
    // Avant tout le reste : la sentinelle ne pèse presque rien.
    if let [how, pid, ..] = &a[..]
        && let Ok(pid) = pid.parse()
    {
        match how.as_str() {
            "garde" => return sys::sentry::watch(pid),
            #[cfg(windows)]
            "relais" => return sys::sentry::relay(pid),
            _ => {}
        }
    }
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
        // Lucarne a eu son explorateur : un dossier qu'on lui confie encore va à celui du bureau.
        Some("files") => {
            sys::desk::hand_back();
            a.get(1)
                .filter(|x| *x != "--rendre")
                .map_or(Ok(()), |p| sys::open(std::path::Path::new(p)))
        }
        Some("shelf") => hold(&a[1..]),
        Some("agent") => agents::command(&a[1..]),
        Some("settings") if sys::send("prefs") => Ok(()),
        Some(t @ ("tasks" | "settings")) => tools::run(t, a.get(1).map_or("", String::as_str)),
        #[cfg(target_os = "linux")]
        Some("restore" | "kde") => sys::replace_panel(false),
        #[cfg(windows)]
        Some("restore") => sys::give_back(),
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
