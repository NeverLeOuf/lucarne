//! Couche système Linux : D-Bus (MPRIS, NetworkManager, BlueZ, KWin…), .desktop, icônes.
use super::{AGAIN, again, bus::Heard, next_try};
use crate::{
    services::{detach, spawn},
    state::*,
};
use chrono::{DateTime, Local};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
    time::{Duration, Instant},
};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

pub(super) const NAME: &str = "org.lucarne.Shell";
pub(super) type Props = HashMap<String, OwnedValue>;
pub(super) type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

pub(super) fn session() -> Option<&'static Connection> {
    static C: OnceLock<Option<Connection>> = OnceLock::new();
    C.get_or_init(|| {
        let b = zbus::connection::Builder::session().ok()?;
        super::bus::link(b.method_timeout(Duration::from_secs(3))).ok()
    })
    .as_ref()
}
pub(super) fn system() -> Option<&'static Connection> {
    static C: OnceLock<Option<Connection>> = OnceLock::new();
    C.get_or_init(|| {
        let b = zbus::connection::Builder::system().ok()?;
        super::bus::link(b.method_timeout(Duration::from_secs(3))).ok()
    })
    .as_ref()
}
pub(super) fn proxy(c: &Connection, dest: &str, path: &str, iface: &str) -> Option<Proxy<'static>> {
    zbus::blocking::proxy::Builder::new(c)
        .destination(dest.to_owned())
        .ok()?
        .path(path.to_owned())
        .ok()?
        .interface(iface.to_owned())
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .ok()
}
pub(super) fn s_of(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(s) => Some(s.to_string()),
        Value::Value(v) => s_of(v),
        Value::Array(a) => {
            let l: Vec<String> = a.iter().filter_map(s_of).collect();
            (!l.is_empty()).then(|| l.join(", "))
        }
        _ => None,
    }
}
pub(super) fn n_of(v: &Value) -> Option<f64> {
    Some(match v {
        Value::I64(x) => *x as f64,
        Value::U64(x) => *x as f64,
        Value::I32(x) => *x as f64,
        Value::U32(x) => *x as f64,
        Value::F64(x) => *x,
        Value::U8(x) => *x as f64,
        Value::Value(v) => return n_of(v),
        _ => return None,
    })
}
pub(super) fn b_of(v: &Value) -> bool {
    matches!(v, Value::Bool(true)) || matches!(v, Value::Value(v) if b_of(v))
}

/// Pas de veille tant qu'un agent IA travaille. L'écran, lui, peut s'éteindre et se verrouiller. Rend ce qui est obtenu.
pub fn stay(on: bool) -> bool {
    static HELD: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
    const NAME: &str = "org.freedesktop.PowerManagement.Inhibit";
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let Some(c) = session() else { return false };
    let (to, path) = (
        "org.freedesktop.PowerManagement",
        "/org/freedesktop/PowerManagement/Inhibit",
    );
    if let Some(id) = held.take_if(|_| !on) {
        let _ = c.call_method(Some(to), path, Some(NAME), "UnInhibit", &(id,));
    }
    if on && held.is_none() {
        *held = c
            .call_method(
                Some(to),
                path,
                Some(NAME),
                "Inhibit",
                &("Lucarne", "Un agent IA travaille"),
            )
            .and_then(|m| m.body().deserialize::<u32>())
            .ok()
    }
    held.is_some()
}
/// Ramène l'onglet de Konsole où tourne un agent : service, fenêtre, session, tels que Konsole les donne à ses programmes.
pub fn konsole_tab(t: &[String; 3]) {
    let [to, window, session_path] = t;
    if let (Some(c), Some(n)) = (
        session(),
        session_path
            .rsplit('/')
            .next()
            .and_then(|n| n.parse::<i32>().ok()),
    ) {
        let _ = c.call_method(
            Some(to.as_str()),
            window.as_str(),
            Some("org.kde.konsole.Window"),
            "setCurrentSession",
            &(n,),
        );
    }
}

// ---------- instance unique et commandes ----------
struct Bus(S);
#[zbus::interface(name = "org.lucarne.Shell")]
impl Bus {
    fn command(&self, name: &str) {
        if let Some(rest) = name.strip_prefix("shelf:") {
            let files = rest
                .split('\n')
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect();
            self.0.hold(files);
            return;
        }
        if let Some(c) = Cmd::parse(name) {
            self.0.order(c)
        }
    }
    /// Appelé par notre script KWin à chaque changement de fenêtre.
    fn windows(&self, json: &str) {
        super::kwin::windows(&self.0, json)
    }
    /// Le script demande ce qu'il a à faire ; la réponse attend qu'il y ait quelque chose.
    async fn orders(&self, turn: &str) -> String {
        super::kwin::Orders {
            turn: turn.parse().unwrap_or(0),
            since: None,
        }
        .await
    }
    /// Ce que tient le curseur au début d'un glisser.
    fn grip(&self, n: &str, tab: bool) {
        super::kwin::grip(n.parse().unwrap_or(0), tab)
    }
    /// Le script KWin annonce qu'on pousse contre le bord.
    fn edge(&self, low: bool, screen: &str, held: bool) {
        self.0.update(|d| {
            d.edge_hit[low as usize] = Some(screen.into());
            d.edge_held[low as usize] = held.then(|| screen.into());
            true
        })
    }
    /// La souris a quitté le bord, ou est montée sur la barre.
    fn edge_left(&self, low: bool) {
        self.0
            .update(|d| d.edge_held[low as usize].take().is_some())
    }
    fn edge_ready(&self) {
        self.0.update(|d| {
            (d.edge_kwin, d.edge_held) = (true, Default::default());
            true
        })
    }
}

/// Reprend une écoute coupée, de moins en moins vite tant qu'elle ne tient pas. `listen` dit combien de temps elle a tenu ;
/// `nap` attend, et rend faux pour en finir.
fn keep_on(mut listen: impl FnMut() -> Duration, mut nap: impl FnMut(Duration) -> bool) {
    let mut rest = 1;
    loop {
        rest = if listen() > Duration::from_secs(60) {
            1
        } else {
            (rest * 2).min(30)
        };
        if !nap(Duration::from_secs(rest)) {
            return;
        }
    }
}
/// Envoie une commande à l'instance en cours. Faux si aucune ne tourne.
pub fn send(cmd: &str) -> bool {
    let Some(c) = session().filter(|c| {
        c.call_method(Some(NAME), "/", Some(NAME), "Command", &(cmd,))
            .is_ok()
    }) else {
        return false;
    };
    if cmd == "quit" {
        gone(c)
    }
    true
}

/// Attend l'arrêt réel : relancée aussitôt, Lucarne se croirait sinon déjà ouverte. Figée, elle est arrêtée de force.
fn gone(c: &zbus::blocking::Connection) {
    let ask = |m: &str| {
        c.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            m,
            &(NAME,),
        )
        .ok()
    };
    let pid = ask("GetConnectionUnixProcessID").and_then(|r| r.body().deserialize::<u32>().ok());
    for _ in 0..200 {
        if ask("NameHasOwner").and_then(|r| r.body().deserialize::<bool>().ok()) != Some(true) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let Some(pid) = pid.filter(|p| *p > 1 && *p != std::process::id()) else {
        return;
    };
    eprintln!("lucarne : ne répond plus, arrêt forcé");
    unsafe {
        libc::kill(pid as i32, libc::SIGKILL);
    }
    std::thread::sleep(Duration::from_millis(100));
    stop();
}

/// Prend le nom D-Bus. Faux si Lucarne tourne déjà.
pub fn single(s: &S) -> bool {
    let Some(c) = session() else { return true };
    let _ = c.object_server().at("/", Bus(s.clone()));
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let ask = || {
        matches!(
            c.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()),
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
        )
    };
    // Repartie après une erreur : l'ancien nom met un instant à se libérer.
    ask()
        || (again() > 0
            && (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(20));
                ask()
            }))
}

// ---------- repartir après une erreur ----------
/// Relance Lucarne dans le même processus. Ne revient que si les erreurs s'enchaînent : la barre de KDE est alors rendue.
fn relaunch() {
    use std::os::unix::process::CommandExt;
    if stop_requested() {
        stop();
        return;
    }
    let (n, born) = BORN.get().copied().unwrap_or((0, Instant::now()));
    // Mise à jour entre-temps : le noyau ajoute « (deleted) » au nom de l'ancien fichier.
    let Ok(exe) = std::env::current_exe()
        .map(|e| PathBuf::from(e.to_string_lossy().trim_end_matches(" (deleted)")))
    else {
        stop();
        return;
    };
    let mut c = Command::new(exe);
    match next_try(n, born.elapsed()) {
        Some(k) => {
            eprintln!("lucarne : reprise {k}");
            let _ = c.env(AGAIN, k.to_string()).exec();
            // exec() ne revient qu'en cas d'échec (binaire supprimé/démonté) : toujours rendre la barre KDE.
            stop();
        }
        None => {
            eprintln!("lucarne : trop d'erreurs de suite, arrêt");
            let _ = c.arg("kde").status();
            // Filet de sécurité direct via D-Bus si le sous-processus n'a pas pu s'exécuter.
            stop();
        }
    }
}
static BORN: OnceLock<(u32, Instant)> = OnceLock::new();
/// Une erreur dans le programme ne laisse pas sans barre : elle est notée, puis Lucarne repart à la même place.
pub fn revive(s: &S) {
    let _ = BORN.set((again(), Instant::now()));
    if again() > 0 {
        s.toast("Lucarne est repartie après une erreur")
    }
    let s = s.clone();
    crate::guard::install(move || {
        s.rescue();
        relaunch()
    });
}
/// Le bureau a coupé la liaison : s'il revient (KWin redémarré), Lucarne aussi. Sinon la session se ferme.
pub(super) fn rejoin(why: &str) -> ! {
    if stop_requested() {
        stop();
        std::process::exit(0);
    }
    eprintln!("lucarne : liaison avec le bureau perdue ({why})");
    if (0..100).any(|_| {
        if stop_requested() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
        !stop_requested()
            && smithay_client_toolkit::reexports::client::Connection::connect_to_env().is_ok()
    }) {
        relaunch()
    }
    stop();
    std::process::exit(if stop_requested() { 0 } else { 1 })
}

pub fn start(s: &S) {
    let c = s.clone();
    crate::guard::service("status", move || status_loop(&c));
    let c = s.clone();
    crate::guard::service("lumiere-ecran", move || super::power::listen(&c));
    let c = s.clone();
    crate::guard::service("jeu-energie", move || super::power::follow_pace(&c));
    let c = s.clone();
    crate::guard::service("audio", move || super::sound::follow(&c));
    let c = s.clone();
    crate::guard::service("bluetooth", move || super::headset::follow(&c));
    let c = s.clone();
    crate::guard::service("spectre", move || {
        crate::spectrum::run(&c, super::sound::Listen::open)
    });
    let c = s.clone();
    crate::guard::service("ecran-vu", move || cast_loop(&c));
    let c = s.clone();
    crate::guard::service("fini", move || super::ended::run(&c));
    let c = s.clone();
    crate::guard::service("camera", move || camera_loop(&c));
    let c = s.clone();
    crate::guard::service("mpris", move || media_loop(&c));
    let c = s.clone();
    crate::guard::service("verrou", move || lock_loop(&c));
    let c = s.clone();
    crate::guard::service("notifs", move || {
        // Le bureau peut couper la liaison : on la reprend, sinon plus aucune notification n'arriverait.
        keep_on(
            || {
                let t = Instant::now();
                let _ = notif_loop(&c);
                t.elapsed()
            },
            |rest| {
                std::thread::sleep(rest);
                true
            },
        )
    });
    let c = s.clone();
    spawn("keys", move || hotkeys(&c));
    let c = s.clone();
    spawn("keys-in", move || enlist(&c));
    super::clip_wl::start(s);
    super::appmenu::start(s);
    super::drag::watch(s);
    crate::services::spawn("explorateur", super::desk::hand_back);
    let c = s.get().cfg.clone();
    super::kwin::watch(&c, false, &[]);
    super::tray::start(s); // après : il donne ses ordres au script
    let c = s.clone();
    spawn("bureau", move || {
        let _ = desktop_loop(&c);
    });
}
/// « Afficher le bureau » (Meta+D) cache les fenêtres sans les réduire : KWin le dit seulement ici.
fn desktop_loop(s: &S) -> Option<()> {
    let p = proxy(session()?, "org.kde.KWin", "/KWin", "org.kde.KWin")?;
    let sig = Heard::signal(&p, "showingDesktopChanged").ok()?;
    let set = |on: bool| {
        s.update(|d| {
            let c = d.desktop != on;
            d.desktop = on;
            c
        })
    };
    set(p.get_property("showingDesktop").unwrap_or(false));
    for m in sig {
        if let Ok(on) = m.body().deserialize::<bool>() {
            set(on)
        }
    }
    Some(())
}
static STOP_REQ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static STOPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SIG_PIPE_WR: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

const SIG_CODE_STOP: u8 = 1;
const SIG_CODE_HUP: u8 = 2;

extern "C" fn on_signal(sig: libc::c_int) {
    let code = if sig == libc::SIGHUP {
        SIG_CODE_HUP
    } else {
        STOP_REQ.store(true, std::sync::atomic::Ordering::SeqCst);
        SIG_CODE_STOP
    };
    let fd = SIG_PIPE_WR.load(std::sync::atomic::Ordering::Relaxed);
    if fd >= 0 {
        unsafe {
            let _ = libc::write(fd, (&code as *const u8).cast(), 1);
        }
    }
}

/// Détache proprement stdin/stdout/stderr vers `/dev/null` quand le terminal parent se ferme (SIGHUP),
/// afin d'éviter toute erreur `EIO` sur les prochains `eprintln!` tout en laissant Lucarne tourner.
fn detach_terminal() {
    unsafe {
        let devnull = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC);
        if devnull < 0 {
            return;
        }
        for fd in [libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO] {
            if libc::isatty(fd) == 1 {
                let _ = libc::dup2(devnull, fd);
            }
        }
        if devnull > 2 {
            let _ = libc::close(devnull);
        }
    }
}

/// Intercepte SIGTERM, SIGINT et SIGQUIT pour restaurer immédiatement la barre KDE et quitter proprement.
/// Intercepte SIGHUP pour détacher Lucarne du terminal fermé (sans fermer la barre ni casser stdout/stderr).
pub fn install_signals(s: &S) {
    let mut fds = [-1i32; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return;
    }
    unsafe {
        for fd in fds {
            let _ = libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        let flags = libc::fcntl(fds[1], libc::F_GETFL);
        if flags >= 0 {
            let _ = libc::fcntl(fds[1], libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
    SIG_PIPE_WR.store(fds[1], std::sync::atomic::Ordering::SeqCst);
    unsafe {
        let mut act: libc::sigaction = std::mem::zeroed();
        act.sa_sigaction = on_signal as *const () as usize;
        libc::sigemptyset(&mut act.sa_mask);
        act.sa_flags = libc::SA_RESTART;
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGQUIT, libc::SIGHUP] {
            libc::sigaction(sig, &act, std::ptr::null_mut());
        }
    }
    let rx = fds[0];
    let s = s.clone();
    spawn("signaux-os", move || {
        let mut buf = [0u8; 16];
        loop {
            let n = unsafe { libc::read(rx, buf.as_mut_ptr().cast(), buf.len()) };
            if n > 0 {
                let bytes = &buf[..n as usize];
                if bytes.contains(&SIG_CODE_HUP) {
                    detach_terminal();
                }
                if bytes.contains(&SIG_CODE_STOP) {
                    // Sauvegarde et restauration immédiate de KDE avant même d'attendre la boucle UI,
                    // afin de ne jamais laisser un bureau sans barre si Wayland/GPU tarde ou est figé.
                    s.flush();
                    stop();
                    s.update(|d| {
                        d.cmds.push(Cmd::Quit);
                        true
                    });
                    // Filet de sécurité si la boucle graphique ne sort pas sous 1,5 s.
                    std::thread::sleep(Duration::from_millis(1500));
                    std::process::exit(0);
                }
                continue;
            }
            if n == 0 {
                break;
            }
            let err = std::io::Error::last_os_error();
            if err.kind() != std::io::ErrorKind::Interrupted {
                break;
            }
        }
        unsafe {
            libc::close(rx);
        }
    });
}

pub fn stop_requested() -> bool {
    STOP_REQ.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn stop() {
    if STOPPED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    // La barre de KDE revient telle qu'elle était, quoi qu'il arrive.
    super::tray::restore_on_stop();
    super::kwin::stop();
    stay(false);
    if let Some(dir) = dirs::runtime_dir().map(|d| d.join("lucarne"))
        && let Ok(entries) = std::fs::read_dir(&dir)
    {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("clip-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Les programmes reliés à ce port de ce PC.
pub fn peers(port: u16) -> Vec<u32> {
    // Adresse distante : ce PC, écrit des trois façons possibles ; et liaison établie.
    let to = [
        "0100007F",
        "00000000000000000000000001000000",
        "0000000000000000FFFF00000100007F",
    ]
    .map(|a| format!("{a}:{port:04X}"));
    let socks: HashSet<String> = ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .filter_map(read)
        .flat_map(|all| {
            all.lines()
                .filter_map(|l| {
                    let v: Vec<&str> = l.split_whitespace().collect();
                    let on =
                        to.iter().any(|t| v.get(2) == Some(&t.as_str())) && v.get(3) == Some(&"01");
                    v.get(9)
                        .filter(|i| on && **i != "0")
                        .map(|inode| format!("socket:[{inode}]"))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    if socks.is_empty() {
        return vec![];
    }
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|p| {
            // Les programmes des autres comptes ne se lisent pas : ils n'ont rien à faire ici.
            std::fs::read_dir(format!("/proc/{p}/fd"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|f| std::fs::read_link(f.path()).ok())
                .any(|l| l.to_str().is_some_and(|l| socks.contains(l)))
        })
        .collect()
}

// ---------- raccourcis globaux ----------
const ALT: i32 = 0x0800_0000;
const META: i32 = 0x1000_0000;
const SHIFT: i32 = 0x0200_0000;
const CTRL: i32 = 0x0400_0000;
const ENTER: i32 = 0x0100_0004;
const SPACE: i32 = 0x20;
const V: i32 = 0x56;
pub(super) const META_KEY: i32 = 16_777_250; // la touche Meta seule
/// Meta+chiffre appartient à la barre de KDE tant qu'on ne l'a pas remplacée.
pub(super) fn app_fallback(n: i32) -> i32 {
    META | ALT | digit_row()[n as usize - 1]
}
/// Ce que la rangée des chiffres envoie sans Maj. En AZERTY, « Meta+1 » n'arrive jamais : c'est « Meta+& ».
fn digit_row() -> [i32; 9] {
    let kde = ini(
        &dirs::config_dir().unwrap_or_default().join("kxkbrc"),
        "Layout",
        "LayoutList",
    );
    let l = kde
        .or_else(|| {
            read("/etc/X11/xorg.conf.d/00-keyboard.conf")
                .and_then(|t| Some(t.split("XkbLayout\"").nth(1)?.split('"').nth(1)?.to_owned()))
        })
        .unwrap_or_default();
    match l.split(',').next().unwrap_or_default() {
        "fr" => [0x26, 0xC9, 0x22, 0x27, 0x28, 0x2D, 0xC8, 0x5F, 0xC7],
        "be" => [0x26, 0xC9, 0x22, 0x27, 0x28, 0xA7, 0xC8, 0x21, 0xC7],
        _ => [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39],
    }
}
const SEARCH: [&str; 4] = ["lucarne", "search", "Lucarne", "Rechercher"];
const KRUNNER: [&str; 4] = ["org.kde.krunner.desktop", "_launch", "KRunner", "KRunner"];

pub(super) fn accel() -> Option<Proxy<'static>> {
    proxy(
        session()?,
        "org.kde.kglobalaccel",
        "/kglobalaccel",
        "org.kde.KGlobalAccel",
    )
}
/// Inscrit les raccourcis, puis recommence chaque fois que le service de KDE repart de zéro.
fn enlist(s: &S) {
    let rule = "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.kglobalaccel'";
    let mut back = session().and_then(|c| Heard::rule(rule, c).ok());
    loop {
        // À l'ouverture de session, il arrive parfois après nous. Un bureau sans lui n'est pas harcelé.
        for wait in [2, 5, 10, 30, 60, 0] {
            if register(s).is_some() || wait == 0 {
                break;
            }
            std::thread::sleep(Duration::from_secs(wait))
        }
        loop {
            let Some(m) = back.as_mut().and_then(|b| b.next()) else {
                return;
            };
            let who = m.ok().and_then(|m| {
                let (_, _, new) = m.body().deserialize::<(String, String, String)>().ok()?;
                Some(new)
            });
            if who.is_some_and(|w| !w.is_empty()) {
                break;
            }
        }
    }
}
/// Rien si le service ne répond pas : ce qu'on ignore alors ne doit pas remplacer ce que la personne a choisi.
fn register(s: &S) -> Option<()> {
    let p = accel()?;
    let mut all = vec![
        (
            "search".to_owned(),
            "Rechercher".to_owned(),
            vec![ALT | SPACE, META | SPACE],
        ),
        // La touche Meta seule appartient au menu de KDE tant qu'on n'a pas remplacé sa barre (tray.rs).
        ("launcher".into(), "Lanceur".into(), vec![META_KEY]),
        (
            "clip".into(),
            "Presse-papiers".into(),
            vec![META | V, META | SHIFT | V],
        ),
    ];
    let row = digit_row();
    all.push((
        "go".into(),
        crate::shell::keys::GO.1.into(),
        vec![META | ENTER, META | CTRL | ENTER],
    ));
    all.push((
        "guide".into(),
        "Aide et raccourcis".into(),
        vec![META | ALT | SPACE],
    ));
    all.extend((1..=9).map(|n| {
        (
            format!("app{n}"),
            format!("Application {n}"),
            vec![META | row[n - 1], META | ALT | row[n - 1]],
        )
    }));
    all.extend(crate::shell::keys::KEYS.iter().map(|k| {
        (
            format!("do-{}", k.0.to_ascii_lowercase()),
            k.1.to_owned(),
            vec![META | CTRL | k.0 as i32, META | CTRL | SHIFT | k.0 as i32],
        )
    }));
    for (name, label, keys) in all {
        let id = ["lucarne", &name, "Lucarne", &label];
        p.call_method("doRegister", &(&id[..],)).ok()?;
        // Déjà attribué (lancement précédent, ou choix de l'utilisateur) : on le garde. KGlobalAccel
        // déclare « indisponible » une touche que l'on possède déjà.
        let own: Vec<i32> = p
            .call::<_, _, Vec<i32>>("shortcut", &(&id[..],))
            .ok()?
            .into_iter()
            .filter(|k| *k != 0)
            .collect();
        // Premier raccourci libre : on ne vole jamais celui d'une autre application.
        let free: Vec<i32> = if !own.is_empty() {
            own
        } else {
            let mut free = vec![];
            for k in keys {
                if p.call("isGlobalShortcutAvailable", &(k, "lucarne")).ok()? {
                    free.push(k);
                    break;
                }
            }
            free
        };
        // 2 = SetPresent, 4 = NoAutoloading
        p.call_method("setShortcut", &(&id[..], &free, 2u32 | 4))
            .ok()?;
        if let Some(n) = name
            .strip_prefix("app")
            .and_then(|n| n.parse::<usize>().ok())
        {
            let k = if free.iter().any(|k| k & ALT == 0) {
                format!("Meta+{n}")
            } else if free.is_empty() {
                String::new()
            } else {
                format!("Meta+Alt+{n}")
            };
            s.get().app_keys.insert(n, k);
        }
        if name == "go" {
            // Changée dans les réglages du bureau, elle ne se devine pas : on ne dit que celles qu'on a choisies.
            s.get().go_key = match free.first() {
                Some(k) if *k == META | ENTER => "Meta+Entrée".into(),
                Some(k) if *k == META | CTRL | ENTER => "Meta+Ctrl+Entrée".into(),
                _ => String::new(),
            }
        }
        if free.is_empty() {
            eprintln!("lucarne : aucun raccourci libre pour « {label} »")
        }
    }
    Some(())
}
/// Écoute les raccourcis pressés. À part de l'inscription, pour survivre à un redémarrage du service.
fn hotkeys(s: &S) {
    let rule = "type='signal',interface='org.kde.kglobalaccel.Component',member='globalShortcutPressed',arg0='lucarne'";
    let Some(it) = session().and_then(|c| Heard::rule(rule, c).ok()) else {
        return;
    };
    for m in it.flatten() {
        if let Ok((_, action, _)) = m.body().deserialize::<(String, String, i64)>()
            && let Some(cmd) = Cmd::parse(&action)
        {
            s.update(|d| {
                d.cmds.push(cmd);
                true
            });
        }
    }
}
/// Alt+Espace appartient à KRunner et la recherche n'a que son raccourci d'office : en prenant la place de la barre de KDE, Lucarne
/// peut l'emprunter. Un raccourci choisi à la main, d'un côté ou de l'autre, ne bouge pas.
pub(super) fn may_take_alt_space() -> bool {
    let Some(p) = accel() else { return false };
    let keys = |id: &[&str; 4]| -> Vec<i32> { p.call("shortcut", &(&id[..],)).unwrap_or_default() };
    keys(&KRUNNER).contains(&(ALT | SPACE))
        && keys(&SEARCH).iter().all(|k| [0, META | SPACE].contains(k))
}
/// Rend ce qui a été emprunté, sauf si la personne a changé la touche entre-temps.
pub(super) fn give_alt_space_back() {
    let mine: Vec<i32> = accel()
        .and_then(|p| p.call("shortcut", &(&SEARCH[..],)).ok())
        .unwrap_or_default();
    if mine.contains(&(ALT | SPACE))
        && let Err(e) = alt_space(false)
    {
        eprintln!("lucarne : Alt+Espace : {e}")
    }
}
/// Donne Alt+Espace à Lucarne (ou le rend à KRunner).
pub fn alt_space(take: bool) -> Result<(), String> {
    let p = accel().ok_or("Ce bureau ne laisse pas choisir le raccourci d'ici : associe Alt+Espace à « lucarne search » dans ton bureau")?;
    let e = |e: zbus::Error| e.to_string();
    let mine = SEARCH;
    let old: Vec<i32> = p.call("shortcut", &(&KRUNNER[..],)).map_err(e)?;
    let rest: Vec<i32> = old
        .into_iter()
        .filter(|k| *k != ALT | SPACE && *k != 0)
        .collect();
    if take {
        p.call_method("setForeignShortcut", &(&KRUNNER[..], &rest))
            .map_err(e)?;
        p.call_method("doRegister", &(&mine[..],)).map_err(e)?;
        p.call_method("setForeignShortcut", &(&mine[..], &[ALT | SPACE][..]))
            .map_err(e)?;
    } else {
        // Avant la 0.34, l'aide prenait Meta+Espace dès qu'il était libre : la recherche passe d'abord.
        let help = ["lucarne", "guide", "Lucarne", "Aide et raccourcis"];
        let had: Vec<i32> = p.call("shortcut", &(&help[..],)).unwrap_or_default();
        if had.contains(&(META | SPACE)) {
            p.call_method(
                "setForeignShortcut",
                &(&help[..], &[META | ALT | SPACE][..]),
            )
            .map_err(e)?;
        }
        p.call_method("setForeignShortcut", &(&mine[..], &[META | SPACE][..]))
            .map_err(e)?;
        p.call_method(
            "setForeignShortcut",
            &(&KRUNNER[..], &[&[ALT | SPACE][..], &rest].concat()),
        )
        .map_err(e)?;
    }
    Ok(())
}
// ---------- état : réseau, bluetooth, batterie, luminosité ----------
fn read(p: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_owned())
}
pub(super) fn sysfs(class: &str) -> Vec<PathBuf> {
    std::fs::read_dir(format!("/sys/class/{class}"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}
fn backlight() -> Option<(PathBuf, f32)> {
    let p = sysfs("backlight").into_iter().next()?;
    let max: f32 = read(p.join("max_brightness"))?.parse().ok()?;
    (max > 0.0).then_some((p, max))
}
fn nm() -> Option<Proxy<'static>> {
    proxy(
        system()?,
        "org.freedesktop.NetworkManager",
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager",
    )
}
/// Le Wi-Fi connecté, ou le dernier utilisé, avec sa clé. NetworkManager la donne à la personne devant l'écran.
pub fn wifi() -> Result<crate::wifi::Wifi, String> {
    const NM: &str = "org.freedesktop.NetworkManager";
    const RADIO: &str = "802-11-wireless";
    const LOCK: &str = "802-11-wireless-security";
    type Conf = HashMap<String, Props>;
    let c = system().ok_or("Le système ne répond pas")?;
    let one = |p: &str| {
        proxy(
            c,
            NM,
            p,
            "org.freedesktop.NetworkManager.Settings.Connection",
        )
    };
    let read = |p: &OwnedObjectPath| -> Option<(Conf, OwnedObjectPath)> {
        let m: Conf = one(p.as_str())?.call("GetSettings", &()).ok()?;
        m.contains_key(RADIO).then(|| (m, p.clone()))
    };
    let live = nm()
        .and_then(|p| {
            p.get_property::<Vec<OwnedObjectPath>>("ActiveConnections")
                .ok()
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|a| {
            proxy(
                c,
                NM,
                a.as_str(),
                "org.freedesktop.NetworkManager.Connection.Active",
            )?
            .get_property::<OwnedObjectPath>("Connection")
            .ok()
        })
        .find_map(|p| read(&p));
    let (conf, path) = live
        .or_else(|| {
            let all: Vec<OwnedObjectPath> = proxy(
                c,
                NM,
                "/org/freedesktop/NetworkManager/Settings",
                "org.freedesktop.NetworkManager.Settings",
            )?
            .call("ListConnections", &())
            .ok()?;
            all.iter().filter_map(read).max_by_key(|(m, _)| {
                m.get("connection")
                    .and_then(|p| p.get("timestamp"))
                    .and_then(|v| n_of(v))
                    .unwrap_or(0.0) as u64
            })
        })
        .ok_or("Aucun Wi-Fi connu sur ce PC")?;
    let radio = conf.get(RADIO).ok_or("Réseau illisible")?;
    let name = radio
        .get("ssid")
        .and_then(|v| Vec::<u8>::try_from(v.try_clone().ok()?).ok())
        .ok_or("Réseau sans nom")?;
    let kind = conf
        .get(LOCK)
        .and_then(|p| p.get("key-mgmt"))
        .and_then(|v| s_of(v))
        .unwrap_or_default();
    let (wep, field) = match kind.as_str() {
        "" | "owe" => (false, ""),
        "none" => (true, "wep-key0"),
        "wpa-psk" | "sae" => (false, "psk"),
        _ => return Err("Ce réseau demande un compte : il ne se partage pas".into()),
    };
    let mut key = String::new();
    if !field.is_empty() {
        let all: Conf = one(path.as_str())
            .ok_or("Le réseau ne répond pas")?
            .call("GetSecrets", &(LOCK,))
            .map_err(|_| "Le système refuse de donner la clé de ce réseau")?;
        key = all
            .get(LOCK)
            .and_then(|p| p.get(field))
            .and_then(|v| s_of(v))
            .ok_or("La clé de ce réseau n'est pas gardée sur ce PC")?
    }
    Ok(crate::wifi::Wifi {
        name: String::from_utf8_lossy(&name).into_owned(),
        key: crate::vault::Hush::new(key),
        wep,
        hidden: radio.get("hidden").is_some_and(|v| b_of(v)),
    })
}
pub(super) fn bluez() -> Objects {
    system()
        .and_then(|c| proxy(c, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager"))
        .and_then(|p| p.call("GetManagedObjects", &()).ok())
        .unwrap_or_default()
}
/// Ce que le réseau ou la lumière de nuit vient de changer. Ils l'annoncent : inutile de leur demander sans cesse.
struct News {
    fresh: [std::sync::atomic::AtomicBool; 2], // réseau, lumière de nuit
    ears: std::sync::atomic::AtomicUsize,      // combien d'écoutes tiennent
}
const NET: usize = 0;
const NIGHT: usize = 1;
static NEWS: News = News {
    fresh: [const { std::sync::atomic::AtomicBool::new(false) }; 2],
    ears: std::sync::atomic::AtomicUsize::new(0),
};
impl News {
    fn listen(&'static self, s: &S) {
        use std::sync::atomic::Ordering::SeqCst;
        for (k, bus, rule) in [
            (
                NET,
                system as fn() -> Option<&'static Connection>,
                "type='signal',path='/org/freedesktop/NetworkManager',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
            ),
            (
                NIGHT,
                session,
                "type='signal',path='/org/kde/KWin/NightLight',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
            ),
        ] {
            let s = s.clone();
            spawn("nouvelles", move || {
                let Some(it) = bus().and_then(|c| Heard::rule(rule, c).ok()) else {
                    return;
                };
                self.ears.fetch_add(1, SeqCst);
                self.tell(&s, k); // ce qui a changé avant l'écoute
                for _ in it.flatten() {
                    self.tell(&s, k)
                }
                self.ears.fetch_sub(1, SeqCst);
                self.tell(&s, k) // plus d'écoute : on retourne voir de temps en temps
            });
        }
    }
    fn tell(&self, s: &S, k: usize) {
        self.fresh[k].store(true, std::sync::atomic::Ordering::SeqCst);
        // Le verrou pris un instant : `pause` ne peut pas s'endormir entre la nouvelle et l'appel.
        drop(s.get());
        s.poke()
    }
    fn any(&self) -> bool {
        (self.fresh.iter()).any(|f| f.load(std::sync::atomic::Ordering::SeqCst))
    }
    fn take(&self, k: usize) -> bool {
        self.fresh[k].swap(false, std::sync::atomic::Ordering::SeqCst)
    }
}

fn status_loop(s: &S) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| NEWS.listen(s));
    let has_wifi = sysfs("net")
        .iter()
        .any(|p| p.join("wireless").exists() || p.join("phy80211").exists());
    // Ce qui passe par D-Bus est lu quand il change, et souvent seulement si le panneau rapide est ouvert.
    let (mut wifi, mut name, mut at) = (None, String::new(), [None::<Instant>; 2]);
    loop {
        let open = s.get().want_net;
        // Sans écoute (autre bureau, bus relancé), un coup d'œil régulier. Avec, un de loin en loin, par prudence.
        let deaf = NEWS.ears.load(std::sync::atomic::Ordering::SeqCst) < 2;
        let rest = if deaf { 15 } else { 600 };
        let mut due = |k: usize| {
            let go = NEWS.take(k) | open | at[k].is_none_or(|t| t.elapsed().as_secs() + 1 >= rest);
            if go {
                at[k] = Some(Instant::now())
            }
            go
        };
        let (net, dusk) = (due(NET), due(NIGHT));
        if net {
            (wifi, name) = (None, String::new());
            if let Some(p) = nm() {
                if has_wifi {
                    wifi = p.get_property::<bool>("WirelessEnabled").ok()
                }
                if let Ok(a) = p.get_property::<OwnedObjectPath>("PrimaryConnection")
                    && a.as_str() != "/"
                {
                    name = system()
                        .and_then(|c| {
                            proxy(
                                c,
                                "org.freedesktop.NetworkManager",
                                a.as_str(),
                                "org.freedesktop.NetworkManager.Connection.Active",
                            )
                        })
                        .and_then(|p| p.get_property("Id").ok())
                        .unwrap_or_default();
                }
            }
        }
        let bat = sysfs("power_supply")
            .into_iter()
            .find(|p| {
                read(p.join("type")).as_deref() == Some("Battery")
                    && read(p.join("scope")).as_deref() != Some("Device")
            })
            .and_then(|p| {
                Some((
                    read(p.join("capacity"))?.parse::<f32>().ok()? / 100.0,
                    read(p.join("status")).is_some_and(|s| s != "Discharging"),
                ))
            });
        let night = dusk.then(super::cycle::night);
        let sys_br = backlight()
            .and_then(|(p, m)| Some(read(p.join("brightness"))?.parse::<f32>().ok()? / m));
        // Portable : la dalle se lit dans sysfs. Bureau : `lumiere-ecran` suit déjà KDE, on ne relit pas le DDC ici.
        // Un capteur de lumière qui gère déjà l'écran : pas de curseur, rien à proposer.
        let br = if super::power::ambient() {
            None
        } else if sys_br.is_some() {
            sys_br
        } else {
            s.get().status.brightness
        };
        let pace = super::power::pace();
        let bat_was = s.get().status.battery;
        let mut moved = false;
        s.update(|d| {
            let mut n = d.status.clone();
            (n.wifi, n.net_name, n.battery, n.brightness) = (wifi, name.clone(), bat, br);
            n.pace = pace;
            // Pas relue, elle garde ce qu'un clic vient d'y mettre : KWin confirmera.
            if let Some(x) = night {
                n.night = x
            }
            let c = n != d.status;
            moved = n.net_name != d.status.net_name;
            d.status = n;
            c
        });
        // Un autre réseau : le partage y cherche aussitôt les téléphones.
        // La batterie prévient l'énergie : sous 25 % sur un portable, Économie.
        if moved || bat_was != bat {
            s.poke()
        }
        let slow = bat.is_none() && sys_br.is_none();
        s.pause(
            Duration::from_secs(if open {
                2
            } else if slow {
                rest
            } else {
                4
            }),
            |d| d.want_net != open || NEWS.any(),
        );
    }
}

/// Comme `output()`, mais une commande qui ne répond plus est arrêtée : un son en panne ne bloque pas les boutons suivants.
fn bounded(c: &mut Command, max: Duration) -> std::io::Result<std::process::Output> {
    let ch = c
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let pid = ch.id() as i32;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    // Le veilleur s'en va dès que la réponse arrive.
    let w = std::thread::Builder::new()
        .stack_size(1 << 16)
        .spawn(move || {
            let late = rx.recv_timeout(max) == Err(std::sync::mpsc::RecvTimeoutError::Timeout);
            if late {
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                }
            }
            late
        })?;
    let o = ch.wait_with_output();
    drop(tx);
    if w.join().unwrap_or(false) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "pas de réponse",
        ));
    }
    o
}
/// Changer tout le thème de Plasma peut être long ; le reste répond en un instant.
fn patience(cmd: &str) -> Duration {
    Duration::from_secs(if cmd.starts_with("plasma-") { 90 } else { 8 })
}
pub(super) fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = bounded(Command::new(cmd).args(args), patience(cmd)).ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}
/// Processus de l'utilisateur qui tiennent un fichier dont le chemin commence par `prefix`.
fn holders(prefix: &str) -> Vec<String> {
    let mut v = vec![];
    for p in std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
    {
        if !p
            .file_name()
            .is_some_and(|n| n.as_encoded_bytes()[0].is_ascii_digit())
        {
            continue;
        }
        let held = std::fs::read_dir(p.join("fd"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|f| {
                std::fs::read_link(f.path()).is_ok_and(|l| l.to_string_lossy().starts_with(prefix))
            });
        // WirePlumber garde un œil sur la caméra sans la filmer.
        if held
            && let Some(n) = read(p.join("comm"))
            && n != "wireplumber"
        {
            v.push(n)
        }
    }
    v.sort();
    v.dedup();
    v
}
/// Caméra : le noyau signale chaque ouverture et fermeture. Rien ne tourne entre deux.
fn camera_loop(s: &S) {
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    if fd < 0 {
        return;
    }
    let watch = |p: &str, mask: u32| {
        if let Ok(c) = std::ffi::CString::new(p) {
            unsafe {
                libc::inotify_add_watch(fd, c.as_ptr(), mask);
            }
        }
    };
    watch("/dev", libc::IN_CREATE); // une webcam qu'on branche
    let cams = || {
        for f in std::fs::read_dir("/dev").into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with("video") {
                watch(
                    &f.path().to_string_lossy(),
                    libc::IN_OPEN | libc::IN_CLOSE_WRITE | libc::IN_CLOSE_NOWRITE,
                )
            }
        }
    };
    let mut buf = [0u8; 4096];
    loop {
        cams();
        let v = holders("/dev/video");
        s.update(|d| {
            let c = d.status.cam_by != v;
            d.status.cam_by = v;
            c
        });
        // Un coup d'œil d'une application aux caméras présentes dure moins que ce délai : il ne clignote pas.
        if unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } <= 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
        let mut more = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        while unsafe { libc::poll(&mut more, 1, 0) } > 0
            && unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } > 0
        {}
    }
}
/// Partages d'écran et enregistrements : PipeWire les annonce. S'il redémarre, on se rebranche.
pub fn cast_loop(s: &S) {
    let mut retry = crate::guard::Retry::new();
    loop {
        let _ = super::cast::follow(|v| seen_by(s, v));
        seen_by(s, vec![]);
        std::thread::sleep(retry.fell())
    }
}
fn seen_by(s: &S, v: Vec<String>) {
    s.update(|d| d.seen_by(v))
}
/// Ce thread passe après tout le reste, processeur et disque : personne n'attend ce qu'il fait.
pub fn calm() {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10); // sous Linux, 0 désigne le thread et non le programme
        libc::syscall(libc::SYS_ioprio_set, 1, 0, 2 << 13 | 7);
    }
}
/// KDE : vitesse des animations réglée sur « instantanée ».
pub fn still() -> bool {
    dirs::config_dir()
        .and_then(|d| ini(&d.join("kdeglobals"), "KDE", "AnimationDurationFactor"))
        .and_then(|v| v.parse::<f32>().ok())
        .is_some_and(|v| v <= 0.0)
}

// ---------- session verrouillée ----------
/// Le bureau le dit de lui-même : rien n'est demandé tant que rien ne change.
fn lock_loop(s: &S) {
    const NAME: &str = "org.freedesktop.ScreenSaver";
    let set = |on: bool| {
        s.update(|d| d.lock(on));
    };
    loop {
        if let Some(c) = session()
            && let Ok(it) = Heard::rule(
                "type='signal',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
                c,
            )
        {
            if let Some(on) = proxy(c, NAME, "/ScreenSaver", NAME)
                .and_then(|p| p.call::<_, _, bool>("GetActive", &()).ok())
            {
                set(on)
            }
            for m in it.flatten() {
                if let Ok(on) = m.body().deserialize::<bool>() {
                    set(on);
                    if !on {
                        super::kwin::nudge();
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(60))
    }
}

// ---------- MPRIS ----------
fn players(c: &Connection) -> Vec<String> {
    zbus::blocking::fdo::DBusProxy::new(c)
        .and_then(|p| Ok(p.list_names()?))
        .map(|v| {
            v.into_iter()
                .map(|n| n.to_string())
                .filter(|n| n.starts_with("org.mpris.MediaPlayer2.") && !n.contains("playerctld"))
                .collect()
        })
        .unwrap_or_default()
}
fn order(c: &Connection, who: &str, what: &str) -> zbus::Result<()> {
    c.call_method(
        Some(who),
        "/org/mpris/MediaPlayer2",
        Some("org.mpris.MediaPlayer2.Player"),
        what,
        &(),
    )
    .map(|_| ())
}
/// Un ordre vient de partir : la boucle suit sa prise d'effet sans attendre sa prochaine lecture.
static MEDIA: std::sync::OnceLock<std::sync::mpsc::Sender<bool>> = std::sync::OnceLock::new();
fn media_look() {
    if let Some(tx) = MEDIA.get() {
        let _ = tx.send(false);
    }
}
fn media_loop(s: &S) {
    let Some(c) = session() else { return };
    // Les lecteurs annoncent leurs changements. Une relecture lente rattrape ceux qui se taisent.
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let _ = MEDIA.set(tx.clone());
    for (who, rule) in [
        (false, "type='signal',path='/org/mpris/MediaPlayer2'"),
        (
            true,
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'",
        ),
    ] {
        let tx = tx.clone();
        spawn("signaux", move || {
            let Some(it) = session().and_then(|c| Heard::rule(rule, c).ok()) else {
                return;
            };
            for m in it {
                if m.is_ok() && tx.send(who).is_err() {
                    return;
                }
            }
        });
    }
    let mut names = vec![];
    let mut relist = true;
    let mut turns = crate::turns::Turns::default();
    loop {
        if relist {
            names = players(c)
        }
        let mut best: Option<(Media, f64)> = None;
        let mut all = vec![];
        let waking = s.get().waking;
        for name in &names {
            let Some(p) = proxy(
                c,
                name,
                "/org/mpris/MediaPlayer2",
                "org.freedesktop.DBus.Properties",
            ) else {
                continue;
            };
            let Ok(a) = p.call::<_, _, Props>("GetAll", &("org.mpris.MediaPlayer2.Player",)) else {
                continue;
            };
            let meta: HashMap<String, OwnedValue> = a
                .get("Metadata")
                .and_then(|v| v.try_clone().ok())
                .and_then(|v| v.try_into().ok())
                .unwrap_or_default();
            let g = |k: &str| meta.get(k).and_then(|v| s_of(v)).unwrap_or_default();
            let state = a.get("PlaybackStatus").and_then(|v| s_of(v));
            let mut m = Media {
                player: name.clone(),
                track_id: g("mpris:trackid"),
                title: g("xesam:title"),
                artist: g("xesam:artist"),
                album: g("xesam:album"),
                art: g("mpris:artUrl"),
                url: g("xesam:url"),
                playing: state.as_deref() == Some("Playing"),
                no_prev: a.get("CanGoPrevious").is_some_and(|v| !b_of(v)),
                no_next: a.get("CanGoNext").is_some_and(|v| !b_of(v)),
                no_seek: a.get("CanSeek").is_some_and(|v| !b_of(v)),
                len: meta
                    .get("mpris:length")
                    .and_then(|v| n_of(v))
                    .unwrap_or(0.0)
                    / 1e6,
            };
            // Presque tous la donnent avec le reste : une question de moins à chaque lecture.
            let pos = a
                .get("Position")
                .and_then(|v| n_of(v))
                .or_else(|| {
                    let ask = &("org.mpris.MediaPlayer2.Player", "Position");
                    let v: OwnedValue = p.call("Get", ask).ok()?;
                    n_of(&v)
                })
                .unwrap_or(0.0)
                / 1e6;
            let ended = m.len > 3.0 && pos >= m.len - 1.5;
            // Un onglet qui ne joue rien et ne dit pas quoi n'est pas un lecteur.
            if m.playing || !m.title.is_empty() {
                all.push(crate::turns::Player {
                    id: name.clone(),
                    // Un titre seul : un même morceau change parfois d'identifiant en cours de route.
                    track: format!("{}\n{}", m.title, m.artist),
                    playing: m.playing,
                    over: !m.playing && (ended || state.as_deref() == Some("Stopped")),
                })
            }
            let again = s.get().wished(&mut m, Instant::now());
            if let Some(what) = again {
                let _ = order(c, name, what);
            }
            if !m.title.is_empty() && best.as_ref().is_none_or(|b| m.playing && !b.0.playing) {
                best = Some((m, pos))
            }
        }
        // Même sans titre, donc jamais affiché.
        let on = all.iter().any(|p| p.playing);
        let call = !s.get().status.mic_by.is_empty();
        let (todo, soon) = turns.step(&all, call, Instant::now());
        if let Some(o) = todo {
            use crate::turns::Order;
            let (id, what) = match &o {
                Order::Pause(id) => (id, "Pause"),
                Order::Play(id) => (id, "Play"),
            };
            if order(c, id, what).is_ok() {
                crate::turns::tell(s, &o)
            }
        }
        let mut ch = false;
        s.update(|d| {
            let (m, pos) = best.map_or((None, 0.0), |(m, p)| (Some(m), p));
            // Un saut dans le morceau compte aussi comme un changement.
            let seen = d.media_pos.0 + d.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
            d.media_pos = (
                pos,
                m.as_ref().filter(|m| m.playing).map(|_| Instant::now()),
            );
            ch = m != d.media || waking != d.waking || (seen - pos).abs() > 1.0;
            d.media = m;
            ch
        });
        // Rien de neuf : les autres services dorment.
        if ch {
            s.poke()
        }
        let nap = if s.get().waiting() {
            Wish::TICK
        } else {
            Duration::from_secs(if on {
                5
            } else if names.is_empty() {
                60
            } else if soon.is_none() {
                30 // en pause : le lecteur prévient quand il repart
            } else {
                10
            })
        };
        relist = match rx.recv_timeout(soon.map_or(nap, |x| x.min(nap))) {
            Ok(mut r) => {
                std::thread::sleep(Duration::from_millis(80));
                while let Ok(x) = rx.try_recv() {
                    r |= x
                }
                r
            }
            // Les fils d'écoute sont morts : on retombe sur une lecture régulière.
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_secs(2));
                true
            }
            Err(_) => true,
        };
    }
}

// ---------- notifications (lecture seule, sur ce PC) ----------
fn notif_loop(s: &S) -> zbus::Result<()> {
    let c = super::bus::link(zbus::connection::Builder::session()?)?;
    // L'appel ne porte pas de numéro : il est dans la réponse. Les signaux disent ce qui s'est refermé.
    let rules = [
        "type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
        "type='method_return',sender='org.freedesktop.Notifications'",
        "type='signal',interface='org.freedesktop.Notifications'",
    ];
    c.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus.Monitoring"),
        "BecomeMonitor",
        &(&rules[..], 0u32),
    )?;
    let mut calls = 0;
    // Qui attend son numéro : l'appelant, son message, notre compte.
    let mut asked: std::collections::VecDeque<(String, u32, u64)> = Default::default();
    for m in Heard::all(&c) {
        let Ok(m) = m else { continue };
        let h = m.header();
        if let Some(to) = h.reply_serial() {
            let who = h.destination().map(|d| d.to_string()).unwrap_or_default();
            if let Some(i) = asked.iter().position(|a| a.1 == to.get() && a.0 == who)
                && let Some((_, _, call)) = asked.remove(i)
                && let Ok(id) = m.body().deserialize::<u32>()
            {
                {
                    let mut v = IDS.lock().unwrap_or_else(|e| e.into_inner());
                    v.truncate(31);
                    v.insert(0, id)
                }
                linked(s, |l| l.call == call, |l| l.id = id)
            }
            continue;
        }
        match h.member().map(|x| x.as_str()) {
            Some("Notify") => {}
            Some("ActionInvoked") => {
                if let Ok((id, _)) = m.body().deserialize::<(u32, String)>() {
                    linked(s, |l| l.id == id, |l| l.done = true)
                }
                continue;
            }
            Some("NotificationClosed") => {
                // 1 : la bulle s'en est allée toute seule. Sinon la personne ou l'application l'a refermée : c'est vu.
                if let Ok((id, why)) = m.body().deserialize::<(u32, u32)>() {
                    linked(
                        s,
                        |l| l.id == id,
                        |l| (l.id, l.done) = (0, l.done || why != 1),
                    )
                }
                continue;
            }
            _ => continue,
        }
        type N = (
            String,
            u32,
            String,
            String,
            String,
            Vec<String>,
            HashMap<String, OwnedValue>,
            i32,
        );
        let Ok((app, old, _, title, body, acts, hints, life)) = m.body().deserialize::<N>() else {
            continue;
        };
        calls += 1;
        // Remplacée : son numéro passe à la nouvelle.
        if old != 0 {
            linked(s, |l| l.id == old, |l| (l.id, l.done) = (0, true))
        }
        asked.push_back((
            h.sender().map(|x| x.to_string()).unwrap_or_default(),
            m.primary_header().serial_num().get(),
            calls,
        ));
        // Les plus vieilles s'en vont : la dernière arrivée attend encore son numéro.
        while asked.len() > 32 {
            asked.pop_front();
        }
        let link = Origin {
            call: calls,
            click: acts.iter().step_by(2).any(|a| a == "default"),
            site: site(&body),
            // Plasma garde une urgence à l'écran, même si on lui demande de la retirer.
            stays: life == 0
                || (hints.get("urgency")).is_some_and(|v| u8::try_from(v).is_ok_and(|u| u >= 2)),
            buttons: acts.iter().step_by(2).any(|a| a != "default"),
            ..Default::default()
        };
        let (title, body) = (strip_tags(&title), strip_tags(&body));
        let title = if title.is_empty() && body.is_empty() {
            app.clone()
        } else {
            title
        };
        let id = hints
            .get("desktop-entry")
            .and_then(|v| <&str>::try_from(v).ok())
            .filter(|x| !x.is_empty())
            .unwrap_or(&app);
        super::notified(s, &app, id, title, body, Some(link));
    }
    Ok(())
}
fn linked(s: &S, which: impl Fn(&Origin) -> bool, f: impl Fn(&mut Origin)) {
    s.update(|d| {
        let mut l = d.notifs.iter_mut().filter_map(|n| n.link.as_mut());
        l.find(|l| which(l)).map(f).is_some()
    })
}
/// Le site d'où vient la notification d'un navigateur : Chromium et ses cousins commencent par un lien vers lui.
fn site(body: &str) -> String {
    body.trim_start()
        .strip_prefix("<a href=\"")
        .and_then(|b| b.split('"').next()?.split_once("://"))
        .map(|(_, r)| r.split('/').next().unwrap_or_default().to_owned())
        .unwrap_or_default()
}
/// Clique la notification à la place de la personne : l'application ouvre elle-même le bon onglet, la bonne conversation.
fn click(id: u32) -> bool {
    session().is_some_and(|c| {
        c.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.kde.NotificationManager"),
            "InvokeAction",
            &(id, "default"),
        )
        .is_ok()
    })
}
/// Montre l'onglet d'un navigateur, par l'extension « Plasma Integration » si elle y est. `what` : son site ou son titre ;
/// `hint` : de quoi choisir entre deux onglets du même site.
pub fn tab(what: &str, hint: &str) -> bool {
    type Found = Vec<(
        String,
        String,
        String,
        i32,
        f64,
        HashMap<String, OwnedValue>,
    )>;
    let (Some(c), false) = (session(), what.is_empty()) else {
        return false;
    };
    let Ok(names) = c.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "ListNames",
        &(),
    ) else {
        return false;
    };
    let names: Vec<String> = names.body().deserialize().unwrap_or_default();
    // Un service par navigateur ouvert.
    names
        .iter()
        .filter(|n| n.starts_with("org.kde.plasma.browser_integration"))
        .any(|n| {
            let ask = |m: &str, a: &[&str]| {
                let on = Some("org.kde.krunner1");
                match a {
                    [a] => c.call_method(Some(n.as_str()), "/TabsRunner", on, m, &(a,)),
                    _ => c.call_method(Some(n.as_str()), "/TabsRunner", on, m, &(a[0], a[1])),
                }
            };
            // L'extension cherche le nom du site : le port se vérifie ensuite dans l'adresse.
            let name = what.split(':').next().unwrap_or(what);
            let found: Found = ask("Match", &[name])
                .ok()
                .and_then(|r| r.body().deserialize().ok())
                .unwrap_or_default();
            // Celui qui nomme l'auteur du message, sinon celui qui compte des messages non lus : « (2) Discord ».
            let rank = |title: &str| {
                (!hint.is_empty() && title.contains(hint)) as u8 * 2 + title.starts_with('(') as u8
            };
            found
                .iter()
                .filter(|x| {
                    let at = x.5.get("subtext").and_then(|v| <&str>::try_from(v).ok());
                    let host = at.and_then(|u| u.split_once("://")?.1.split('/').next());
                    host == Some(what) || x.1.contains(what)
                })
                .rev()
                .max_by(|a, b| rank(&a.1).cmp(&rank(&b.1)).then(a.4.total_cmp(&b.4)))
                .is_some_and(|x| ask("Run", &[&x.0, ""]).is_ok())
        })
}
/// Va à ce qui a prévenu : la conversation si l'application s'en souvient, son onglet si on le trouve, sinon sa fenêtre.
fn visit(s: &S, win: String, l: Origin) {
    if !l.win.is_empty() {
        if let Some(t) = &l.tab {
            konsole_tab(t)
        }
        let _ = super::kwin::order(json!(["focus", l.win]));
        return;
    }
    let look = || -> Vec<(String, String)> {
        let d = s.get();
        let app = d.windows.iter().find(|w| w.id == win).map(|w| &w.app);
        d.windows
            .iter()
            .filter(|w| Some(&w.app) == app)
            .map(|w| (w.id.clone(), w.title.clone()))
            .collect()
    };
    let was = look();
    let who = s
        .get()
        .notifs
        .iter()
        .find(|n| n.link.as_ref().is_some_and(|x| x.call == l.call))
        .map(|n| n.title.clone())
        .unwrap_or_default();
    let hit = l.id != 0 && l.click && click(l.id) || tab(&l.site, &who);
    // L'onglet peut être dans une autre fenêtre du même programme : celle dont le titre vient de changer.
    let mut to = None;
    for _ in 0..if hit && was.len() > 1 { 12 } else { 0 } {
        std::thread::sleep(Duration::from_millis(50));
        to = look().into_iter().find(|w| !was.contains(w)).map(|w| w.0);
        if to.is_some() {
            break;
        }
    }
    let to = to.unwrap_or(win);
    // Sans fenêtre connue, l'application cliquée ouvre elle-même la sienne.
    if !to.is_empty() {
        let _ = super::kwin::order(json!(["focus", to]));
    }
    if !hit && !l.site.is_empty() {
        s.toast(format!("Le message vient de l'onglet {}", l.site))
    }
}
pub(super) fn strip_tags(s: &str) -> String {
    let mut o = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => o.push(c),
            _ => {}
        }
    }
    o.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

// ---------- actions ----------
pub(super) fn sh(cmd: &str, args: &[&str]) -> Result<(), String> {
    let o =
        bounded(Command::new(cmd).args(args), patience(cmd)).map_err(|e| format!("{cmd} : {e}"))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{cmd} : {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ))
    }
}
/// Un réglage de Plasma ; rien : sa valeur d'office. `--notify` : appliqué aussitôt, sans rien relancer.
pub(super) fn kwrite(file: &str, group: &str, key: &str, v: Option<&str>) -> Result<(), String> {
    let mut a = vec!["--notify", "--file", file, "--group", group, "--key", key];
    match v {
        Some(v) => a.push(v),
        None => a.extend(["--delete", ""]),
    }
    sh("kwriteconfig6", &a)
}
pub use super::sound::play;
/// Les derniers numéros donnés par le bureau à ses notifications, le plus récent d'abord.
static IDS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(vec![]);
/// Le numéro de la bulle que Plasma s'envoie à lui-même en rendant les siennes, sans passer par le bus : le suivant du
/// dernier donné, si aucune vraie notification ne l'a pris. `before` : le plus grand numéro au début du calme.
fn recap(before: u32, ids: &[u32], now: &[u32]) -> Option<u32> {
    let last = *ids.iter().max()?;
    (last > before && !now.contains(&(last + 1))).then_some(last + 1)
}
/// Demande au bureau de garder ses bulles, ou les lui rend. Lucarne arrêtée, il les rend tout seul.
fn hold_bubbles(held: &std::sync::Mutex<Option<u32>>, on: bool, why: &str) -> Result<(), String> {
    let c = session().ok_or("Le bureau ne répond pas")?;
    let mut held = held.lock().unwrap_or_else(|e| e.into_inner());
    let (n, at) = (
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
    );
    if let Some(id) = held.take() {
        let _ = c.call_method(Some(n), at, Some(n), "UnInhibit", &(id,));
    }
    if on {
        let more = HashMap::<String, OwnedValue>::new();
        *held = c
            .call_method(Some(n), at, Some(n), "Inhibit", &("lucarne", why, more))
            .ok()
            .and_then(|m| m.body().deserialize::<u32>().ok());
    }
    Ok(())
}
pub fn act(s: &S, a: Action) -> Result<(), String> {
    let z = |e: zbus::Error| e.to_string();
    match a {
        Action::Volume(v) => super::sound::volume(v),
        Action::Mute => super::sound::mute(),
        Action::MicMute => super::sound::mic_mute(),
        Action::Media(m) => {
            let c = session().ok_or("Le bureau ne répond pas")?;
            if m == "PlayPause" && s.get().stuck() {
                let who = s.get().media.clone().unwrap_or_default();
                // Demandé quand même : c'est ce qui le fera repartir seul une fois l'onglet revenu.
                let _ = order(c, &who.player, "Play");
                if !tab("www.twitch.tv", &who.artist) {
                    s.toast(STUCK)
                }
                return Ok(());
            }
            let (p, m) = if m == "PlayPause" {
                let p = s.get().press(Instant::now());
                s.poke();
                s.wake();
                media_look();
                p
            } else {
                s.get().media.as_ref().map(|x| (x.player.clone(), m))
            }
            .ok_or("Aucun lecteur")?;
            order(c, &p, m).map_err(|e| {
                s.get().wish = None;
                media_look();
                z(e)
            })
        }
        Action::Seek(x) => {
            let (who, track_id, max_len) = {
                let d = s.get();
                let m = d.media.as_ref().ok_or("Aucun lecteur")?;
                (m.player.clone(), m.track_id.clone(), m.valid_len())
            };
            let target = match max_len {
                Some(l) => x.clamp(0.0, l),
                None => x.max(0.0),
            };
            let target_us = (target * 1e6).round() as i64;
            let conn = session().ok_or("Le bureau ne répond pas")?;
            let p = proxy(
                conn,
                &who,
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
            )
            .ok_or("Le lecteur ne répond pas")?;
            // Position absolue via MPRIS SetPosition dès qu'on connaît le track_id, avec repli relatif Seek.
            let mut sent = false;
            if let Ok(path) = zbus::zvariant::ObjectPath::try_from(track_id.as_str())
                && p.call_method("SetPosition", &(path, target_us)).is_ok()
            {
                sent = true;
            }
            if !sent {
                let now = proxy(
                    conn,
                    &who,
                    "/org/mpris/MediaPlayer2",
                    "org.freedesktop.DBus.Properties",
                )
                .and_then(|pr| {
                    pr.call::<_, _, OwnedValue>(
                        "Get",
                        &("org.mpris.MediaPlayer2.Player", "Position"),
                    )
                    .ok()
                })
                .and_then(|v| n_of(&v))
                .unwrap_or_else(|| {
                    let d = s.get();
                    (d.media_pos.0 + d.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64())) * 1e6
                });
                p.call_method("Seek", &((target_us as f64 - now).round() as i64,))
                    .map_err(z)?;
            }
            s.update(|d| {
                d.media_pos = (
                    target,
                    d.media
                        .as_ref()
                        .filter(|m| m.playing)
                        .map(|_| Instant::now()),
                );
                true
            });
            s.poke();
            Ok(())
        }
        Action::Awake(on) => {
            // Levées d'elles-mêmes si Lucarne s'arrête : elles tiennent à sa connexion.
            static HELD: std::sync::Mutex<Vec<(&str, &str, u32)>> = std::sync::Mutex::new(vec![]);
            let c = session().ok_or("Le bureau ne répond pas")?;
            let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
            let to = |n: &'static str| n.trim_end_matches(".Inhibit");
            for (n, p, id) in held.drain(..) {
                let _ = c.call_method(Some(to(n)), p, Some(n), "UnInhibit", &(id,));
            }
            if on {
                for (n, p) in [
                    ("org.freedesktop.ScreenSaver", "/ScreenSaver"),
                    (
                        "org.freedesktop.PowerManagement.Inhibit",
                        "/org/freedesktop/PowerManagement/Inhibit",
                    ),
                ] {
                    if let Ok(id) = c
                        .call_method(
                            Some(to(n)),
                            p,
                            Some(n),
                            "Inhibit",
                            &("Lucarne", "Rester éveillé"),
                        )
                        .and_then(|m| m.body().deserialize::<u32>())
                    {
                        held.push((n, p, id))
                    }
                }
            }
            let ok = !on || !held.is_empty();
            s.update(|d| {
                d.awake = on && ok;
                true
            });
            if ok {
                Ok(())
            } else {
                Err("Le système refuse de rester éveillé".into())
            }
        }
        Action::Quiet(on) => {
            static HELD: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
            hold_bubbles(&HELD, on, "Silence")?;
            s.update(|d| {
                d.quiet = on;
                true
            });
            Ok(())
        }
        Action::Calm(on) => {
            static HELD: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
            static BEFORE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            use std::sync::atomic::Ordering::Relaxed;
            let ids = || IDS.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let had = ids();
            hold_bubbles(&HELD, on, "Prise ou Focus en cours")?;
            if on {
                BEFORE.store(had.iter().max().copied().unwrap_or(0), Relaxed);
                return Ok(());
            }
            // L'encoche fait le bilan : celui de Plasma dirait la même chose, dans un coin de l'écran.
            // En silence, Plasma retient encore ses bulles : aucun bilan ne part.
            let quiet = s.get().quiet;
            let before = BEFORE.load(Relaxed);
            if !quiet && recap(before, &had, &had).is_some() {
                let s = s.clone();
                spawn("bilan de Plasma", move || {
                    for ms in [50, 150, 300] {
                        std::thread::sleep(Duration::from_millis(ms));
                        if let Some(id) = recap(before, &had, &ids()) {
                            let _ = act(&s, Action::Unbubble(vec![id]));
                        }
                    }
                })
            }
            Ok(())
        }
        Action::Unbubble(ids) => {
            let c = session().ok_or("Le bureau ne répond pas")?;
            let n = "org.freedesktop.Notifications";
            for id in ids {
                let at = "/org/freedesktop/Notifications";
                let _ = c.call_method(Some(n), at, Some(n), "CloseNotification", &(id,));
            }
            Ok(())
        }
        Action::Wifi(on) => nm()
            .ok_or("Le réseau ne répond pas")?
            .set_property("WirelessEnabled", on)
            .map_err(|e| e.to_string()),
        Action::Bluetooth(on) => {
            let s = s.clone();
            // À part : la fenêtre du mot de passe peut rester ouverte longtemps.
            spawn("bluetooth", move || {
                if let Err(e) = super::headset::power(on) {
                    s.toast(e);
                    s.update(|d| {
                        d.status.bt = d.status.bt.map(|_| !on);
                        true
                    })
                }
            });
            Ok(())
        }
        Action::Brightness(v) => {
            if let Some((p, m)) = backlight() {
                let n = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                proxy(
                    system().ok_or("Le système ne répond pas")?,
                    "org.freedesktop.login1",
                    "/org/freedesktop/login1/session/auto",
                    "org.freedesktop.login1.Session",
                )
                .ok_or("Le système ne répond pas")?
                .call_method(
                    "SetBrightness",
                    &("backlight", n, (v.clamp(0.02, 1.0) * m) as u32),
                )
                .map(|_| ())
                .map_err(z)
            } else {
                super::power::set_brightness(v)
            }
        }
        Action::Focus(id) => super::kwin::order(json!(["focus", id])),
        Action::Visit(id, l) => {
            let s = s.clone();
            spawn("onglet", move || visit(&s, id, l));
            Ok(())
        }
        Action::CloseWin(id) => super::kwin::order(json!(["close", id])),
        Action::Minimize(id) => super::kwin::order(json!(["minimize", id])),
        Action::StreamVolume(v, x) => super::sound::stream_volume(&v, x),
        Action::StreamMute(v, on) => super::sound::stream_mute(&v, on),
        Action::Output(n) => super::sound::output(&n),
        Action::Tray(id, how) => {
            let r = super::tray::tray_do(&id, how);
            // Certaines applications n'offrent qu'un menu, sans l'annoncer.
            if r.is_err() && how == "Activate" {
                s.update(|d| {
                    d.ask_menu = Some(id);
                    true
                });
                return Ok(());
            }
            r
        }
        Action::TrayScroll(id, d) => super::tray::tray_scroll(&id, d),
        Action::TrayMenu(id, path) => super::tray::tray_menu(s, &id, &path),
        Action::TrayPick(id, path, n) => super::tray::tray_pick(&id, &path, n),
        Action::DeskNew => super::tray::add_desktop(),
        Action::DeskDrop(id) => super::kwin::order(json!(["drop", id])),
        Action::DeskGather => super::kwin::gather(s),
        Action::DeskMove(w, d) => super::kwin::order(json!(["move", w, d])),
        Action::Desktop(id) => super::tray::set_desktop(&id),
        Action::Fresh => super::kwin::order(json!(["fresh"])),
        Action::Shots(ids) => {
            let s = s.clone();
            // À part : une capture ne doit retarder ni un clic ni le volume.
            spawn("miniatures", move || {
                for id in ids {
                    if let Ok(i) = super::tray::shot(&id) {
                        s.update(|d| {
                            let old = d.shots.get(&id);
                            // Fenêtre immobile : rien à renvoyer à la carte graphique.
                            if old.is_some_and(|x| *x.1 == i) {
                                return false;
                            }
                            let n = old.map_or(0, |x| x.0) + 1;
                            d.shots.insert(id, (n, std::sync::Arc::new(i)));
                            true
                        })
                    }
                }
                s.get().shooting = false;
            });
            Ok(())
        }
        Action::Kwin(n) => {
            // Laisse à la recherche le temps de rendre le clavier à la fenêtre visée.
            std::thread::sleep(Duration::from_millis(160));
            session()
                .ok_or("Le bureau ne répond pas")?
                .call_method(
                    Some("org.kde.kglobalaccel"),
                    "/component/kwin",
                    Some("org.kde.kglobalaccel.Component"),
                    "invokeShortcut",
                    &(n,),
                )
                .map(|_| ())
                .map_err(z)
        }
        Action::Power(n) => session()
            .ok_or("Le bureau ne répond pas")?
            .call_method(
                Some("org.kde.LogoutPrompt"),
                "/LogoutPrompt",
                Some("org.kde.LogoutPrompt"),
                n,
                &(),
            )
            .map(|_| ())
            .map_err(z),
        Action::Lock => sh("loginctl", &["lock-session"]),
        Action::Suspend => sh("systemctl", &["suspend"]),
        Action::Screenshot => {
            let mut c = if have("spectacle") {
                let mut c = Command::new("spectacle");
                c.args(["-r", "-b", "-c"]);
                c
            } else {
                let mut c = Command::new("sh");
                c.args(["-c", "grim -g \"$(slurp)\" - | wl-copy"]);
                c
            };
            c.env_remove("LUCARNE");
            detach(c)
        }
        // Coupées dans KDE : un raccourci n'y ferait rien, on les allume.
        Action::NightLight if super::cycle::night().is_some_and(|n| !n.on) => {
            super::cycle::enable()
        }
        Action::NightLight => session()
            .ok_or("Le bureau ne répond pas")?
            .call_method(
                Some("org.kde.kglobalaccel"),
                "/component/kwin",
                Some("org.kde.kglobalaccel.Component"),
                "invokeShortcut",
                &("Toggle Night Color",),
            )
            .map(|_| ())
            .map_err(z),
        Action::Pace(p) => super::power::choose(s, p),
        Action::SystemSettings(p) => {
            let (cmd, arg) = if have("systemsettings") {
                (
                    "systemsettings",
                    match p {
                        "wifi" => "kcm_networkmanagement",
                        "bluetooth" => "kcm_bluetooth",
                        "sound" => "kcm_pulseaudio",
                        "night" => "kcm_nightlight",
                        _ => "",
                    },
                )
            } else {
                ("gnome-control-center", p)
            };
            let mut c = Command::new(cmd);
            if !arg.is_empty() {
                c.arg(arg);
            }
            detach(c)
        }
        _ => Ok(()),
    }
}
/// Fichiers dont dépend l'allure de la barre : thème et fond de KDE ou de GNOME, réglages de Lucarne.
/// Prévient dès qu'ils changent, au lieu de les relire toutes les trois secondes.
pub struct Watch {
    fd: i32,
    recent: bool,
}
impl Watch {
    pub fn new() -> Watch {
        Watch::on(&dirs::config_dir().unwrap_or_default())
    }
    fn on(d: &Path) -> Watch {
        use std::os::unix::ffi::OsStrExt;
        let _ = std::fs::create_dir_all(d.join("lucarne"));
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        for p in [
            d.to_owned(),
            d.join("lucarne"),
            d.join("kdedefaults"),
            d.join("dconf"),
        ] {
            if let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) {
                unsafe {
                    libc::inotify_add_watch(
                        fd,
                        c.as_ptr(),
                        libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO,
                    );
                }
            }
        }
        Watch { fd, recent: true }
    }
    /// Vrai si l'un de ces fichiers a changé avant `max`.
    fn changed(&self, max: Duration) -> bool {
        let end = Instant::now() + max;
        loop {
            let mut p = libc::pollfd {
                fd: self.fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let left = end.saturating_duration_since(Instant::now());
            if unsafe { libc::poll(&mut p, 1, left.as_millis() as i32) } > 0 && self.read() {
                return true;
            }
            if left.is_zero() {
                return false;
            }
        }
    }
    /// Vide la file ; vrai si un fichier qui compte y figure.
    fn read(&self) -> bool {
        const HEAD: usize = std::mem::size_of::<libc::inotify_event>();
        let (mut buf, mut hit) = ([0u8; 4096], false);
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                return hit;
            }
            let (mut i, n) = (0, n as usize);
            while i + HEAD <= n {
                let len = u32::from_ne_bytes(buf[i + 12..i + 16].try_into().unwrap()) as usize;
                let name = buf[i + HEAD..(i + HEAD + len).min(n)]
                    .split(|b| *b == 0)
                    .next()
                    .unwrap_or_default();
                hit |= [
                    &b"kdeglobals"[..],
                    b"plasma-org.kde.plasma.desktop-appletsrc",
                    b"config.json",
                    b"user",
                ]
                .contains(&name);
                i += HEAD + len;
            }
        }
    }
    /// Dort jusqu'au prochain changement. Le bureau annonce parfois son thème un peu après l'avoir écrit : on
    /// repasse une fois. Le reste du temps, un coup d'œil toutes les trente secondes suffit.
    pub fn wait(&mut self) {
        if self.fd < 0 {
            return std::thread::sleep(Duration::from_secs(3));
        }
        let was = std::mem::replace(&mut self.recent, false);
        if self.changed(Duration::from_secs(if was { 3 } else { 30 })) {
            // Une rafale d'écritures ne compte que pour une.
            std::thread::sleep(Duration::from_millis(300));
            self.read();
            self.recent = true;
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
        }
    }
}

/// Suit les dossiers de l'index : le noyau dit où un nom apparaît ou disparaît, rien ne tourne entre-temps.
pub struct Follow {
    fd: i32,
    at: std::sync::Mutex<Eyes>,
}
#[derive(Default)]
struct Eyes {
    on: HashMap<i32, PathBuf>,
    seen: HashSet<PathBuf>,
}
impl Follow {
    pub fn new() -> Option<Follow> {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        (fd >= 0).then(|| Follow {
            fd,
            at: Default::default(),
        })
    }
    /// Suit ces dossiers, les plus hauts d'abord. Le noyau en accorde un nombre limité à toutes les applications : on n'en
    /// prend qu'une part, et la date des autres est revue à l'ouverture de la recherche.
    pub fn cover(&self, _: &[PathBuf], dirs: impl Iterator<Item = PathBuf>) {
        use std::os::unix::ffi::OsStrExt;
        let max = std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
            .ok()
            .and_then(|t| t.trim().parse::<usize>().ok())
            .unwrap_or(8192)
            / 4;
        for d in dirs.take(max.min(16384)) {
            let mut g = self.at.lock().unwrap_or_else(|e| e.into_inner());
            if g.seen.contains(&d) {
                continue;
            }
            let Ok(c) = std::ffi::CString::new(d.as_os_str().as_bytes()) else {
                continue;
            };
            let w = unsafe {
                libc::inotify_add_watch(
                    self.fd,
                    c.as_ptr(),
                    libc::IN_CREATE
                        | libc::IN_DELETE
                        | libc::IN_MOVE
                        | libc::IN_ONLYDIR
                        | libc::IN_EXCL_UNLINK,
                )
            };
            if w < 0 {
                if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOSPC) {
                    return;
                }
                continue;
            }
            // Un dossier déplacé garde son numéro : son ancien chemin ne vaut plus rien.
            if let Some(o) = g.on.insert(w, d.clone()) {
                g.seen.remove(&o);
            }
            g.seen.insert(d);
        }
    }
    /// Dort jusqu'au prochain changement, et rend les dossiers touchés. None : trop de changements d'un coup, il faut tout revoir.
    pub fn wait(&self) -> Option<HashSet<PathBuf>> {
        loop {
            let mut p = libc::pollfd {
                fd: self.fd,
                events: libc::POLLIN,
                revents: 0,
            };
            unsafe { libc::poll(&mut p, 1, -1) };
            // Une archive qui se déplie ne compte que pour une fois.
            std::thread::sleep(Duration::from_millis(700));
            let v = self.drain();
            if v.as_ref().is_none_or(|v| !v.is_empty()) {
                return v;
            }
        }
    }
    fn drain(&self) -> Option<HashSet<PathBuf>> {
        const HEAD: usize = std::mem::size_of::<libc::inotify_event>();
        let (mut buf, mut out, mut lost) = ([0u8; 16384], HashSet::new(), false);
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                return (!lost).then_some(out);
            }
            let (mut i, n) = (0, n as usize);
            while i + HEAD <= n {
                let int = |k: usize| u32::from_ne_bytes(buf[i + k..i + k + 4].try_into().unwrap());
                let (w, mask, len) = (int(0) as i32, int(4), int(12) as usize);
                let name = String::from_utf8_lossy(
                    buf[i + HEAD..(i + HEAD + len).min(n)]
                        .split(|b| *b == 0)
                        .next()
                        .unwrap_or_default(),
                )
                .into_owned();
                i += HEAD + len;
                let mut g = self.at.lock().unwrap_or_else(|e| e.into_inner());
                if mask & libc::IN_Q_OVERFLOW != 0 {
                    lost = true;
                    continue;
                }
                if mask & libc::IN_IGNORED != 0 {
                    if let Some(d) = g.on.remove(&w) {
                        g.seen.remove(&d);
                    }
                    continue;
                }
                let Some(d) =
                    g.on.get(&w)
                        .cloned()
                        .filter(|_| !crate::index::skipped(&name))
                else {
                    continue;
                };
                if mask & libc::IN_ISDIR != 0 && mask & (libc::IN_MOVED_FROM | libc::IN_DELETE) != 0
                {
                    let gone = d.join(&name);
                    let old: Vec<i32> =
                        g.on.iter()
                            .filter(|x| x.1.starts_with(&gone))
                            .map(|x| *x.0)
                            .collect();
                    for w in old {
                        unsafe {
                            libc::inotify_rm_watch(self.fd, w);
                        }
                        if let Some(p) = g.on.remove(&w) {
                            g.seen.remove(&p);
                        }
                    }
                }
                out.insert(d);
            }
        }
    }
}
impl Drop for Follow {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

pub fn have(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}
pub fn copy(t: &str) -> Result<(), String> {
    use wl_clipboard_rs::copy::{MimeType, Options, Source};
    if Options::new()
        .copy(Source::Bytes(t.as_bytes().into()), MimeType::Text)
        .is_ok()
    {
        return Ok(());
    }
    x_clip(|c| c.set_text(t))
}
pub fn copy_image(p: &Path) -> Result<(), String> {
    use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
    let bytes = std::fs::read(p).map_err(|e| format!("Image introuvable : {e}"))?;
    let mime = match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/png",
    };
    // Discord et les navigateurs ne collent que du PNG : les autres formats partent avec leur copie en PNG.
    let mut all = vec![];
    if mime != "image/png"
        && let Some(i) = image::load_from_memory(&bytes).ok()
    {
        let mut b = std::io::Cursor::new(vec![]);
        if i.write_to(&mut b, image::ImageFormat::Png).is_ok() {
            all.push((b.into_inner(), "image/png"))
        }
    }
    all.push((bytes, mime));
    let all = all.into_iter().map(|(b, m)| MimeSource {
        source: Source::Bytes(b.into()),
        mime_type: MimeType::Specific(m.into()),
    });
    if Options::new().copy_multi(all.collect()).is_ok() {
        return Ok(());
    }
    super::drag::copy_files(&[p.to_path_buf()])
}
/// Une copie que Klipper et l'historique de Lucarne ignorent, marquée comme le font les gestionnaires de mots de passe.
pub fn copy_secret(t: &str) -> Result<(), String> {
    use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
    let one = |b: &[u8], mime_type| MimeSource {
        source: Source::Bytes(b.into()),
        mime_type,
    };
    if Options::new()
        .copy_multi(vec![
            one(t.as_bytes(), MimeType::Text),
            one(
                b"secret",
                MimeType::Specific("x-kde-passwordManagerHint".into()),
            ),
        ])
        .is_ok()
    {
        return Ok(());
    }
    x_clip(|c| c.set_text(t))
}
pub fn copy_nothing() {
    use wl_clipboard_rs::copy::{ClipboardType, Seat, clear};
    if clear(ClipboardType::Regular, Seat::All).is_err() {
        let _ = x_clip(|c| c.clear());
    }
}
/// Sous X11, ou quand le bureau ne partage pas son presse-papiers Wayland. Gardé ouvert : le fermer viderait ce qu'on vient d'y poser.
pub(super) fn x_clip<T>(
    f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, String> {
    static C: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);
    let mut c = C.lock().unwrap_or_else(|e| e.into_inner());
    if c.is_none() {
        *c = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?)
    }
    f(c.as_mut().unwrap()).map_err(|e| e.to_string())
}
pub fn paste(limit: Duration) -> Option<String> {
    use wl_clipboard_rs::paste::{ClipboardType, Error, MimeType, Seat, get_contents};
    match get_contents(ClipboardType::Regular, Seat::Unspecified, MimeType::Text) {
        Ok((r, _)) => read_by(r, 1 << 20, limit).map(|b| String::from_utf8_lossy(&b).into_owned()),
        Err(Error::ClipboardEmpty | Error::NoMimeType | Error::NoSeats) => None,
        Err(_) => x_clip(|c| c.get_text()).ok(),
    }
}
/// Le texte surligné à la souris, sans passer par Ctrl+C. À lire hors du fil de l'interface.
pub fn primary(limit: Duration) -> Option<String> {
    use wl_clipboard_rs::paste::{ClipboardType, Error, MimeType, Seat, get_contents};
    match get_contents(ClipboardType::Primary, Seat::Unspecified, MimeType::Text) {
        Ok((r, _)) => read_by(r, 8 << 10, limit)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .filter(|t| !t.trim().is_empty()),
        Err(
            Error::ClipboardEmpty
            | Error::NoMimeType
            | Error::NoSeats
            | Error::PrimarySelectionUnsupported,
        ) => x_primary(limit),
        Err(_) => x_primary(limit),
    }
}
fn x_primary(limit: Duration) -> Option<String> {
    let mut c = Command::new(
        if have("wl-paste") && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            "wl-paste"
        } else if have("xclip") {
            "xclip"
        } else {
            return None;
        },
    );
    if c.get_program() == "xclip" {
        c.args(["-selection", "primary", "-o"]);
    } else {
        c.args(["--primary", "--no-newline"]);
    }
    let mut child = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    let text = read_by(out, 8 << 10, limit)?;
    let _ = child.kill();
    let t = String::from_utf8_lossy(&text).into_owned();
    (!t.trim().is_empty()).then_some(t)
}
/// Pourquoi un tube n'a pas été lu.
#[derive(Debug, PartialEq)]
pub enum Halt {
    Big,  // plus que ce qu'on accepte
    Lost, // muet, ou coupé
}
/// Lit un tube jusqu'au bout, ou renonce au bout de `limit` : celui qui écrit en face peut être figé. Tout ou rien : un
/// morceau passerait pour le contenu entier.
pub fn read_by(
    r: impl std::io::Read + std::os::fd::AsRawFd,
    max: usize,
    limit: Duration,
) -> Option<Vec<u8>> {
    read_all(r, max, limit).ok()
}
pub fn read_all(
    mut r: impl std::io::Read + std::os::fd::AsRawFd,
    max: usize,
    limit: Duration,
) -> Result<Vec<u8>, Halt> {
    let (end, mut b, mut buf) = (std::time::Instant::now() + limit, vec![], [0u8; 16384]);
    loop {
        let left = end
            .checked_duration_since(std::time::Instant::now())
            .ok_or(Halt::Lost)?
            .as_millis() as i32
            + 1;
        let mut p = libc::pollfd {
            fd: r.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut p, 1, left) } <= 0 {
            continue;
        }
        match r.read(&mut buf) {
            Ok(0) => return Ok(b),
            Ok(n) => {
                b.extend_from_slice(&buf[..n]);
                if b.len() > max {
                    return Err(Halt::Big);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(Halt::Lost),
        }
    }
}
pub fn open(p: &Path) -> Result<(), String> {
    let mut c = Command::new("xdg-open");
    c.arg(p);
    detach(c)
}
/// Le montre dans l'explorateur du bureau, choisi parmi les autres. S'il ne sait pas faire, son dossier s'ouvre.
pub fn reveal(p: &Path) -> Result<(), String> {
    let asked = session().is_some_and(|c| {
        c.call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &(vec![super::desk::uri(p)], ""),
        )
        .is_ok()
    });
    if asked {
        return Ok(());
    }
    open(p.parent().filter(|_| !p.is_dir()).unwrap_or(p))
}
pub fn terminal(dir: &Path) -> Result<(), String> {
    let t = [
        "konsole",
        "kitty",
        "alacritty",
        "foot",
        "gnome-terminal",
        "xterm",
    ]
    .into_iter()
    .find(|t| have(t))
    .ok_or("Aucun terminal trouvé")?;
    let mut c = Command::new(t);
    c.current_dir(dir);
    detach(c)
}

// ---------- applications ----------
/// Découpe une ligne Exec= (guillemets et champs %x).
pub fn split_exec(s: &str) -> Vec<String> {
    let (mut v, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true
            }
            '\\' if quoted => {
                if let Some(n) = it.next() {
                    cur.push(n)
                }
            }
            '%' => {
                if it.next() == Some('%') {
                    cur.push('%')
                }
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    v.push(std::mem::take(&mut cur))
                }
                any = false
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        v.push(cur)
    }
    v
}
/// Derniers fichiers ouverts avec cette application, d'après l'historique partagé du bureau.
pub fn recents(a: &App) -> Vec<PathBuf> {
    let t = dirs::data_dir()
        .and_then(|d| std::fs::read_to_string(d.join("recently-used.xbel")).ok())
        .unwrap_or_default();
    let mut v: Vec<(String, PathBuf)> = parse_recents(&t, a)
        .into_iter()
        .filter(|x| x.1.exists())
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).take(4).collect()
}
/// Derniers fichiers ouverts sur ce bureau, toutes applications confondues.
pub fn latest() -> Vec<(DateTime<Local>, PathBuf)> {
    let t = dirs::data_dir()
        .and_then(|d| std::fs::read_to_string(d.join("recently-used.xbel")).ok())
        .unwrap_or_default();
    let mut v = parse_latest(&t);
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.truncate(60);
    v
}
fn parse_latest(t: &str) -> Vec<(DateTime<Local>, PathBuf)> {
    t.split("<bookmark ")
        .skip(1)
        // Une application peut marquer un fichier comme privé : il reste chez elle.
        .filter(|b| !b.contains("<bookmark:private"))
        .filter_map(|b| {
            let at = ["modified", "visited"]
                .iter()
                .filter_map(|k| DateTime::parse_from_rfc3339(&attr(b, k)).ok())
                .max()?;
            let p = crate::services::unescape(attr(b, "href").strip_prefix("file://")?);
            Some((at.with_timezone(&Local), PathBuf::from(p)))
        })
        .collect()
}
fn attr(s: &str, k: &str) -> String {
    s.split_once(&format!("{k}=\""))
        .and_then(|x| x.1.split('"').next())
        .unwrap_or("")
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}
fn parse_recents(t: &str, a: &App) -> Vec<(String, PathBuf)> {
    let bin = |e: &str| {
        split_exec(e.trim_matches('\''))
            .first()
            .and_then(|c| c.rsplit('/').next().map(str::to_lowercase))
            .unwrap_or_default()
    };
    let me = bin(&a.exec);
    t.split("<bookmark ")
        .skip(1)
        .filter(|b| {
            b.split("<bookmark:application ").skip(1).any(|x| {
                let n = attr(x, "name");
                n.eq_ignore_ascii_case(&a.id)
                    || n.eq_ignore_ascii_case(&a.name)
                    || (!me.is_empty() && bin(&attr(x, "exec")) == me)
            })
        })
        .filter_map(|b| {
            Some((
                attr(b, "modified"),
                PathBuf::from(crate::services::unescape(
                    attr(b, "href").strip_prefix("file://")?,
                )),
            ))
        })
        .collect()
}
/// Donne à une application son propre groupe avant qu'elle démarre. Dans celui de Lucarne, systemd l'arrêterait avec
/// elle : Discord y laissait ses processus d'affichage, et se fermait à chaque mise à jour.
pub fn apart(c: Command) -> Command {
    let name = c.get_program().to_owned();
    // Sans gestionnaire de session, ou pour un programme absent (l'erreur doit se voir) : lancement direct.
    if !dirs::runtime_dir().is_some_and(|d| d.join("systemd/private").exists())
        || !have("systemd-run")
        || !(Path::new(&name).is_file() || have(&name.to_string_lossy()))
    {
        return c;
    }
    let id = c
        .get_envs()
        .find(|(k, _)| *k == super::probe::TAG)
        .and_then(|(_, v)| v)
        .map(|v| v.to_string_lossy().trim_end_matches(".desktop").to_owned())
        .unwrap_or_else(|| {
            Path::new(&name)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros());
    let mut out = Command::new("systemd-run");
    out.args(["--user", "--scope", "--collect", "--quiet"])
        .arg("--slice=app.slice")
        .arg(format!("--unit=app-{}-{n}.scope", unit_name(&id)));
    // Sans quoi un « $ » dans un nom de fichier serait pris pour une variable.
    if literal() {
        out.arg("--expand-environment=no");
    }
    out.arg("--").arg(name).args(c.get_args());
    for (k, v) in c.get_envs() {
        match v {
            Some(v) => out.env(k, v),
            None => out.env_remove(k),
        };
    }
    if let Some(d) = c.get_current_dir() {
        out.current_dir(d);
    }
    out
}
/// systemd-run sait laisser les arguments tels quels depuis la version 254 ; avant, il n'y touchait pas.
fn literal() -> bool {
    static NEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *NEW.get_or_init(|| {
        Command::new("systemd-run")
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| {
                let v = String::from_utf8_lossy(&o.stdout);
                v.split_whitespace().nth(1)?.parse::<u32>().ok()
            })
            .is_some_and(|v| v >= 254)
    })
}
/// Un nom comme systemd les écrit : ce qui n'est ni lettre, ni chiffre, ni « _ . : » devient « \\xNN ».
fn unit_name(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes().take(60) {
        if b.is_ascii_alphanumeric() || b"_.:".contains(&b) {
            o.push(b as char)
        } else {
            o += &format!("\\x{b:02x}")
        }
    }
    if o.is_empty() { "programme".into() } else { o }
}
pub fn launch(a: &App) -> Result<(), String> {
    let mut v = split_exec(&a.exec);
    if a.terminal {
        let t = ["konsole", "kitty", "alacritty", "foot", "xterm"]
            .into_iter()
            .find(|t| have(t))
            .ok_or("Aucun terminal trouvé")?;
        v.splice(0..0, [t.to_string(), "-e".into()]);
    }
    let (cmd, args) = v
        .split_first()
        .ok_or("Cette application ne dit pas comment la lancer")?;
    let mut c = Command::new(cmd);
    c.args(args);
    // Le moniteur retrouve ainsi l'application derrière chaque processus.
    if !a.id.is_empty() {
        c.env(super::probe::TAG, &a.id);
    } else {
        c.env_remove(super::probe::TAG);
    }
    if let Some(h) = dirs::home_dir() {
        c.current_dir(h);
    }
    detach(c)
}
pub(super) fn data_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
    let sys = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').map(PathBuf::from));
    v
}
/// Prévient quand une application est installée, changée ou retirée. À créer avant de lire leur liste : rien n'y échappe.
pub struct AppsWatch {
    fd: i32,
    /// Pas encore de dossier d'applications là : le plus proche qui existe, et le nom qui doit y naître.
    due: Vec<(i32, std::ffi::OsString)>,
}
impl AppsWatch {
    pub fn new() -> AppsWatch {
        AppsWatch::on(&data_dirs())
    }
    fn on(dirs: &[PathBuf]) -> AppsWatch {
        use std::os::unix::ffi::OsStrExt;
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        let mut w = AppsWatch { fd, due: vec![] };
        if fd < 0 {
            return w;
        }
        let see = |d: &Path, what: u32| -> Option<i32> {
            let c = std::ffi::CString::new(d.as_os_str().as_bytes()).ok()?;
            let n = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), what | libc::IN_ONLYDIR) };
            (n >= 0).then_some(n)
        };
        // `left` : un lien peut tourner en rond.
        fn deep(d: &Path, left: u8, see: &impl Fn(&Path) -> Option<i32>) -> bool {
            let ok = see(d).is_some();
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if left > 0 && e.path().is_dir() {
                    deep(&e.path(), left - 1, see);
                }
            }
            ok
        }
        for d in dirs {
            let what = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVE | libc::IN_CLOSE_WRITE;
            let mut at = d.join("applications");
            if deep(&at, 4, &|d| see(d, what)) {
                continue;
            }
            while let (Some(name), Some(up)) = (at.file_name(), at.parent()) {
                if let Some(n) = see(up, libc::IN_CREATE | libc::IN_MOVED_TO) {
                    w.due.push((n, name.to_owned()));
                    break;
                }
                at = up.to_owned()
            }
        }
        w
    }
    /// Dort jusqu'au prochain changement, ou au plus `max`. Sans suivi possible, un coup d'œil toutes les deux minutes.
    pub fn wait(self, max: Duration) {
        if self.fd < 0 {
            return std::thread::sleep(max.min(Duration::from_secs(120)));
        }
        let end = Instant::now() + max;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let mut p = libc::pollfd {
                fd: self.fd,
                events: libc::POLLIN,
                revents: 0,
            };
            if unsafe { libc::poll(&mut p, 1, left.as_millis() as i32) } == 0 {
                return;
            }
            if self.news() {
                // Une installation écrit plusieurs fichiers : la relire une fois, quand elle est finie.
                return std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    /// Lit ce qui est arrivé. Vrai si cela parle d'applications, et pas du reste d'un dossier où l'on attend le leur.
    fn news(&self) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let (mut b, mut yes) = ([0u8; 4096], false);
        loop {
            let n = unsafe { libc::read(self.fd, b.as_mut_ptr().cast(), b.len()) };
            if n <= 0 {
                return yes;
            }
            // Un événement : dossier, nature, lien, longueur du nom (quatre octets chacun), puis le nom.
            let mut e = &b[..n as usize];
            while let Some((head, rest)) = e.split_first_chunk::<16>() {
                let int =
                    |i: usize| i32::from_ne_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
                let Some((name, next)) = rest.split_at_checked(int(12) as usize) else {
                    break;
                };
                let name = name.split(|c| *c == 0).next().unwrap_or_default();
                let mut here = self.due.iter().filter(|x| x.0 == int(0)).peekable();
                yes |= here.peek().is_none() || here.any(|x| x.1.as_bytes() == name);
                e = next
            }
        }
    }
}
impl Drop for AppsWatch {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe { libc::close(self.fd) };
        }
    }
}
pub fn apps() -> Vec<App> {
    fn walk(d: &Path, base: &Path, f: &mut dyn FnMut(String, PathBuf)) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, f)
            } else if p.extension().is_some_and(|e| e == "desktop") {
                f(
                    p.strip_prefix(base)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace('/', "-"),
                    p.clone(),
                )
            }
        }
    }
    let lang = std::env::var("LC_MESSAGES")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let lang = lang.split(['.', '_']).next().unwrap_or("en").to_owned();
    let (mut seen, mut v) = (HashSet::new(), vec![]);
    for d in data_dirs() {
        let base = d.join("applications");
        walk(&base, &base, &mut |id, p| {
            if !seen.insert(id.clone()) {
                return;
            }
            let Ok(t) = std::fs::read_to_string(&p) else {
                return;
            };
            v.extend(parse_desktop(&id, &t, &lang));
        });
    }
    v.sort_by_key(|a: &App| a.name.to_lowercase());
    v
}
pub fn parse_desktop(id: &str, t: &str, lang: &str) -> Option<App> {
    let mut m: HashMap<&str, &str> = HashMap::new();
    let mut on = false;
    for l in t.lines() {
        if l.starts_with('[') {
            on = l.trim() == "[Desktop Entry]";
            continue;
        }
        if on && let Some((k, v)) = l.split_once('=') {
            m.entry(k.trim()).or_insert(v.trim());
        }
    }
    let g = |k: &str| m.get(k).copied().unwrap_or("");
    let loc = |k: &str| {
        m.get(format!("{k}[{lang}]").as_str())
            .copied()
            .unwrap_or(g(k))
            .to_owned()
    };
    if g("Type") != "Application"
        || g("NoDisplay") == "true"
        || g("Hidden") == "true"
        || g("Exec").is_empty()
    {
        return None;
    }
    let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    // Actions du lanceur : « Nouvelle fenêtre privée », etc.
    let mut acts: Vec<(String, String)> = vec![];
    for x in t.split("\n[Desktop Action ").skip(1) {
        let x = x.split("\n[").next().unwrap_or("");
        let k = |k: &str| {
            x.lines().find_map(|l| {
                l.split_once('=')
                    .filter(|p| p.0.trim() == k)
                    .map(|p| p.1.trim().to_owned())
            })
        };
        if let (Some(n), Some(e)) = (k(&format!("Name[{lang}]")).or_else(|| k("Name")), k("Exec")) {
            acts.push((n, e))
        }
    }
    let has = |k: &str| {
        g(k).split(';')
            .any(|x| !x.is_empty() && desk.split(':').any(|d| d == x))
    };
    if (m.contains_key("OnlyShowIn") && !has("OnlyShowIn")) || has("NotShowIn") {
        return None;
    }
    let hint = {
        let h = loc("GenericName");
        if h.is_empty() { loc("Comment") } else { h }
    };
    Some(App {
        id: id.trim_end_matches(".desktop").into(),
        name: loc("Name"),
        hint,
        exec: g("Exec").into(),
        icon: g("Icon").into(),
        class: g("StartupWMClass").into(),
        terminal: g("Terminal") == "true",
        acts,
    })
}

pub(super) fn icon_theme() -> &'static Vec<PathBuf> {
    static T: OnceLock<Vec<PathBuf>> = OnceLock::new();
    T.get_or_init(|| {
        let cfg = dirs::config_dir().unwrap_or_default();
        let kde = ini(&cfg.join("kdeglobals"), "Icons", "Theme");
        let first = kde
            .or_else(|| {
                out(
                    "gsettings",
                    &["get", "org.gnome.desktop.interface", "icon-theme"],
                )
                .map(|s| s.trim().trim_matches('\'').to_owned())
            })
            .unwrap_or_else(|| "breeze".into());
        let bases: Vec<PathBuf> = data_dirs()
            .into_iter()
            .map(|d| d.join("icons"))
            .chain(dirs::home_dir().map(|h| h.join(".icons")))
            .collect();
        let (mut names, mut i) = (vec![first], 0);
        while i < names.len() {
            for b in &bases {
                if let Some(inh) = ini(
                    &b.join(&names[i]).join("index.theme"),
                    "Icon Theme",
                    "Inherits",
                ) {
                    for n in inh.split(',').map(|s| s.trim().to_owned()) {
                        if !names.contains(&n) {
                            names.push(n)
                        }
                    }
                }
            }
            i += 1;
        }
        names.retain(|n| n != "hicolor");
        names.push("hicolor".into());
        names
            .iter()
            .flat_map(|n| bases.iter().map(move |b| b.join(n)))
            .filter(|p| p.is_dir())
            .collect()
    })
}
pub(super) fn ini(p: &Path, sec: &str, key: &str) -> Option<String> {
    let t = std::fs::read_to_string(p).ok()?;
    let mut on = false;
    for l in t.lines() {
        if l.starts_with('[') {
            on = l.trim() == format!("[{sec}]");
        } else if on
            && let Some((k, v)) = l.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().into());
        }
    }
    None
}
// ---------- apparence ----------
pub fn wallpaper() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LUCARNE_WALLPAPER") {
        return Some(p.into());
    }
    let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if desk.contains("KDE") {
        let t = std::fs::read_to_string(
            dirs::config_dir()?.join("plasma-org.kde.plasma.desktop-appletsrc"),
        )
        .unwrap_or_default();
        let img = t
            .lines()
            .find_map(|l| l.strip_prefix("Image="))
            .map(|s| s.trim_start_matches("file://").to_owned())
            .unwrap_or_else(|| {
                // Rien de choisi : fond par défaut du thème global.
                let laf = ini(
                    &dirs::config_dir().unwrap_or_default().join("kdeglobals"),
                    "KDE",
                    "LookAndFeelPackage",
                )
                .or_else(|| {
                    ini(
                        &dirs::config_dir()
                            .unwrap_or_default()
                            .join("kdedefaults/kdeglobals"),
                        "KDE",
                        "LookAndFeelPackage",
                    )
                })
                .unwrap_or_else(|| "org.kde.breeze.desktop".into());
                ini(
                    Path::new(&format!(
                        "/usr/share/plasma/look-and-feel/{laf}/contents/defaults"
                    )),
                    "Wallpaper",
                    "Image",
                )
                .unwrap_or_else(|| "Next".into())
            });
        let mut p = PathBuf::from(&img);
        if !p.is_absolute() {
            p = Path::new("/usr/share/wallpapers").join(img)
        }
        // Plasma note après un « # » quelle version d'un fond à deux images il montre.
        let s = p.to_string_lossy().into_owned();
        let (path, frag) = s
            .rsplit_once('#')
            .filter(|x| ["day-night", "light", "dark"].contains(&x.1))
            .unwrap_or((&s, ""));
        let p = PathBuf::from(path);
        let dark = p.join("contents/images_dark");
        // De jour comme de nuit les teintes se valent : le thème en cours suffit à choisir.
        if dark.is_dir() && frag != "light" && (frag == "dark" || prefers_dark() == Some(true)) {
            return smallest(&dark);
        }
        return pick_wall(p);
    }
    let dark = prefers_dark() == Some(true);
    let u = out(
        "gsettings",
        &[
            "get",
            "org.gnome.desktop.background",
            if dark {
                "picture-uri-dark"
            } else {
                "picture-uri"
            },
        ],
    )?;
    let p = PathBuf::from(crate::services::unescape(
        u.trim().trim_matches('\'').trim_start_matches("file://"),
    ));
    p.is_file().then_some(p)
}
/// Un paquet Plasma contient une image par résolution ; une petite suffit pour les couleurs.
pub(super) fn pick_wall(p: PathBuf) -> Option<PathBuf> {
    if p.is_file() {
        Some(p)
    } else {
        smallest(&p.join("contents/images"))
    }
}
fn smallest(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ["png", "jpg", "jpeg", "webp"].contains(&e))
        })
        .min_by_key(|p| std::fs::metadata(p).map_or(u64::MAX, |m| m.len()))
}
pub fn prefers_dark() -> Option<bool> {
    let p = proxy(
        session()?,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    let v: OwnedValue = p
        .call("ReadOne", &("org.freedesktop.appearance", "color-scheme"))
        .ok()?;
    match n_of(&v)? as u32 {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}
/// Prénom de la session, pour la saluer. Vide si le compte n'en porte pas.
pub fn first_name() -> String {
    let mut buf = [0 as libc::c_char; 4096];
    // SAFETY : `buf` porte les chaînes de `pw`, et lui survit.
    let full = unsafe {
        let mut pw: libc::passwd = std::mem::zeroed();
        let mut out = std::ptr::null_mut();
        let r = libc::getpwuid_r(
            libc::getuid(),
            &mut pw,
            buf.as_mut_ptr(),
            buf.len(),
            &mut out,
        );
        if r != 0 || out.is_null() || pw.pw_gecos.is_null() {
            return String::new();
        }
        std::ffi::CStr::from_ptr(pw.pw_gecos)
            .to_string_lossy()
            .into_owned()
    };
    given(&full)
}
/// « Camille Martin,,, » → « Camille ».
fn given(gecos: &str) -> String {
    let w = gecos
        .split(',')
        .next()
        .and_then(|n| n.split_whitespace().next())
        .unwrap_or("");
    let mut c = w.chars();
    match c.next() {
        Some(a) if w.chars().count() <= 16 => a.to_uppercase().chain(c).collect(),
        _ => String::new(),
    }
}
/// None : lit l'état ; Some : active ou désactive le lancement à l'ouverture de session.
pub fn autostart(set: Option<bool>) -> Result<bool, String> {
    let f = dirs::config_dir()
        .ok_or("pas de dossier de configuration")?
        .join("autostart/lucarne.desktop");
    match set {
        Some(true) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            std::fs::write(&f, format!("[Desktop Entry]\nType=Application\nName=Lucarne\nExec=\"{}\"\nX-KDE-autostart-phase=2\n", exe.display())).map_err(|e| e.to_string())?;
        }
        Some(false) if f.exists() => std::fs::remove_file(&f).map_err(|e| e.to_string())?,
        _ => {}
    }
    Ok(f.exists())
}
/// Un lancement automatique réglé avant l'AppImage viserait encore l'ancienne Lucarne.
pub fn refresh_autostart() {
    if super::appimage::source().is_some() && autostart(None) == Ok(true) {
        let _ = autostart(Some(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Une application posée réveille l'attente ; sans rien, elle dort jusqu'au bout.
    #[test]
    fn application_installee() {
        let d = std::env::temp_dir().join(format!("lucarne-apps-{}", std::process::id()));
        std::fs::create_dir_all(d.join("applications/wine/jeux")).unwrap();
        let t = Instant::now();
        AppsWatch::on(&[d.clone(), d.join("absent")]).wait(Duration::from_millis(150));
        assert!(t.elapsed() >= Duration::from_millis(149));
        // Un sous-dossier compte, et un dossier qui n'existait pas encore aussi.
        let late = d.join("tard");
        std::fs::create_dir_all(&late).unwrap();
        for new in ["applications/a.desktop", "applications/wine/jeux/b.desktop"] {
            let w = AppsWatch::on(&[d.clone(), late.clone()]);
            std::fs::write(d.join(new), "x").unwrap();
            let t = Instant::now();
            w.wait(Duration::from_secs(30));
            assert!(t.elapsed() < Duration::from_secs(5), "{new}");
        }
        // Autre chose qui naît à côté n'intéresse personne ; un parent encore absent non plus n'échappe à rien.
        let far = d.join("plus/loin");
        let w = AppsWatch::on(&[late.clone(), far]);
        std::fs::write(late.join("recents.xbel"), "x").unwrap();
        let t = Instant::now();
        w.wait(Duration::from_millis(200));
        assert!(t.elapsed() < Duration::from_millis(900));
        let w = AppsWatch::on(&[d.join("plus/loin")]);
        std::fs::create_dir_all(d.join("plus")).unwrap();
        let t = Instant::now();
        w.wait(Duration::from_secs(30));
        assert!(t.elapsed() < Duration::from_secs(5));
        let w = AppsWatch::on(std::slice::from_ref(&late));
        std::fs::create_dir(late.join("applications")).unwrap();
        let t = Instant::now();
        w.wait(Duration::from_secs(30));
        assert!(t.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(d);
    }
    /// Une application mise à part garde sa commande, son dossier et son environnement ; un programme absent reste tel quel.
    #[test]
    fn application_a_part() {
        assert_eq!(unit_name("com.x.y-z é"), "com.x.y\\x2dz\\x20\\xc3\\xa9");
        assert_eq!(unit_name(""), "programme");
        let mut c = Command::new("introuvable-ici");
        c.arg("a");
        assert_eq!(apart(c).get_program(), "introuvable-ici");
        let mut c = Command::new("sh");
        c.args([
            "-c",
            "cat /proc/self/cgroup; pwd; echo $LUCARNE_APP '$HOME'",
        ])
        .env(super::super::probe::TAG, "com.essai-x.desktop")
        .current_dir("/");
        let c = &mut apart(c);
        // Sans session systemd (intégration continue), la commande est lancée directement.
        if c.get_program() == "systemd-run" {
            let o = String::from_utf8(c.output().unwrap().stdout).unwrap();
            assert!(o.contains("/app-com.essai\\x2dx-"), "{o}");
            assert!(o.ends_with("/\ncom.essai-x.desktop $HOME\n"), "{o}");
        }
    }
    /// À lancer contre un faux NetworkManager, jamais contre le vrai : il lit une clé.
    #[test]
    #[ignore]
    fn wifi_simule() {
        let w = wifi().map(|w| (w.name.clone(), w.key.show().to_owned(), w.wep, w.hidden));
        let want = ("Maison été".to_owned(), "clé;1234".to_owned(), false, true);
        assert_eq!(w, Ok(want));
    }
    #[test]
    fn commande_muette_arretee() {
        let t = Instant::now();
        assert!(bounded(Command::new("sleep").arg("20"), Duration::from_millis(200)).is_err());
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(
            bounded(Command::new("echo").arg("oui"), Duration::from_secs(8))
                .unwrap()
                .stdout,
            b"oui\n"
        );
    }
    #[test]
    fn reprises_sans_boucle() {
        let s = Duration::from_secs;
        assert_eq!(
            (next_try(0, s(5)), next_try(2, s(5)), next_try(3, s(5))),
            (Some(1), Some(3), None)
        );
        assert_eq!(
            next_try(3, s(600)),
            Some(1),
            "une erreur isolée repart toujours"
        );
    }
    #[test]
    fn decoupe_d_un_panneau_minuscule() {
        for h in [0.0, 1.0, 2.0, 3.0] {
            let r = egui::Rect::from_min_size(egui::pos2(5.0, 5.0), egui::vec2(9.0, h)).shrink(2.0);
            crate::sys::layer::bands(r, 12.0);
        }
    }
    #[test]
    fn qui_tient_un_fichier() {
        let p = std::env::temp_dir().join(format!("lucarne-camera-{}", std::process::id()));
        let f = std::fs::File::create(&p).unwrap();
        assert_eq!(holders(&p.to_string_lossy()).len(), 1);
        drop(f);
        assert!(holders(&p.to_string_lossy()).is_empty());
        let _ = std::fs::remove_file(p);
    }
    #[test]
    fn exec() {
        assert_eq!(
            split_exec(r#"sh -c "echo \"a b\" 100%%" %U"#),
            ["sh", "-c", "echo \"a b\" 100%"]
        );
    }
    #[test]
    fn reglages_surveilles() {
        let d = std::env::temp_dir().join(format!("lucarne-veille-{}", std::process::id()));
        let w = Watch::on(&d);
        assert!(!w.changed(Duration::from_millis(50)));
        // Un fichier quelconque ne réveille personne.
        std::fs::write(d.join("autrerc"), "x").unwrap();
        assert!(!w.changed(Duration::from_millis(50)));
        for f in ["kdeglobals", "lucarne/config.json"] {
            std::fs::write(d.join("tmp"), "x").unwrap();
            std::fs::rename(d.join("tmp"), d.join(f)).unwrap();
            assert!(w.changed(Duration::from_secs(2)), "{f}");
            assert!(!w.changed(Duration::from_millis(50)));
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn listes_de_raccourcis() {
        let t = "[Desktop Entry]\nType=Application\nName=Kate\nExec=kate -b %U\nIcon=k\n\n[Desktop Action n]\nName=New\nName[fr]=Nouveau\nExec=kate -n\n[Desktop Action p]\nName=Vide\n";
        let a = parse_desktop("org.kde.kate.desktop", t, "fr").unwrap();
        assert_eq!(a.acts, [("Nouveau".to_owned(), "kate -n".to_owned())]);
        let x = "<xbel><bookmark href=\"file:///tmp/a%20b.txt\" modified=\"2026-01-02\"><bookmark:application name=\"autre\" exec=\"&apos;/usr/bin/kate %u&apos;\"/></bookmark><bookmark href=\"file:///tmp/c\" modified=\"2026-01-01\"><bookmark:application name=\"gimp\" exec=\"&apos;gimp %u&apos;\"/></bookmark></xbel>";
        assert_eq!(
            parse_recents(x, &a),
            [("2026-01-02".to_owned(), PathBuf::from("/tmp/a b.txt"))]
        );
        // Toutes applications confondues : le privé et le mal daté restent dehors.
        let x = "<xbel><bookmark href=\"file:///tmp/a%20b.txt\" added=\"x\" modified=\"2026-01-02T10:00:00Z\" visited=\"2026-01-03T10:00:00.5Z\"></bookmark><bookmark href=\"file:///tmp/c\" modified=\"2026-01-01T10:00:00Z\"><metadata><bookmark:private/></metadata></bookmark><bookmark href=\"https://a.fr\" modified=\"2026-01-01T10:00:00Z\"/><bookmark href=\"file:///tmp/d\" modified=\"hier\"/></xbel>";
        let v = parse_latest(x);
        assert_eq!(v.len(), 1);
        assert_eq!(
            (v[0].0.timestamp(), v[0].1.as_path()),
            (1_767_434_400, Path::new("/tmp/a b.txt"))
        );
        assert_eq!(
            split_exec(&a.with_files(&[PathBuf::from("/tmp/a \"b\" 100%.txt")]).exec),
            ["kate", "-b", "/tmp/a \"b\" 100%.txt"]
        );
    }
    #[test]
    fn desktop() {
        let t = "[Desktop Entry]\nType=Application\nName=Files\nName[fr]=Fichiers\nExec=x %u\nIcon=i\n[Desktop Action n]\nName=Autre\nExec=y";
        let a = parse_desktop("x.desktop", t, "fr").unwrap();
        assert_eq!(
            (a.id.as_str(), a.name.as_str(), a.exec.as_str()),
            ("x", "Fichiers", "x %u")
        );
        assert!(
            parse_desktop(
                "x",
                "[Desktop Entry]\nType=Application\nNoDisplay=true\nExec=x",
                "fr"
            )
            .is_none()
        );
    }
    #[test]
    fn balises() {
        assert_eq!(strip_tags("<b>Code</b> &amp; 12"), "Code & 12");
    }
    #[test]
    fn ecoute_reprise() {
        let mut held = [0, 0, 0, 0, 0, 90, 0].map(Duration::from_secs).into_iter();
        let mut rests = vec![];
        keep_on(
            || held.next().unwrap(),
            |r| {
                rests.push(r.as_secs());
                rests.len() < 7
            },
        );
        assert_eq!(rests, [2, 4, 8, 16, 30, 1, 2]);
    }
    /// Fermer le terminal d'où elle vient ne ferme pas Lucarne.
    #[test]
    fn terminal_ferme() {
        if super::super::essai::ailleurs("sys::linux::tests::terminal_ferme") {
            return;
        }
        let s = Shared::demo();
        s.get().cmds.clear();
        install_signals(&s);
        unsafe { libc::raise(libc::SIGHUP) };
        std::thread::sleep(Duration::from_millis(400));
        assert!(!stop_requested() && s.get().cmds.is_empty());
    }
    /// `lucarne quit` rend la main une fois l'autre vraiment partie : relancée aussitôt, elle ne se croit pas déjà ouverte.
    #[test]
    fn quit_attend_le_depart() {
        if super::super::essai::ailleurs("sys::linux::tests::quit_attend_le_depart") {
            return;
        }
        let s = Shared::demo();
        let old = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.serve_at("/", Bus(s)))
            .and_then(|b| b.name(NAME))
            .and_then(|b| b.build())
            .unwrap();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            old.release_name(NAME).unwrap();
            old
        });
        let at = Instant::now();
        assert!(send("quit"));
        assert!(at.elapsed() > Duration::from_millis(300), "partie trop tôt");
        assert!(!send("quit"), "plus personne ne répond");
        drop(t.join())
    }
    #[derive(Default)]
    struct Bulles(u32, Told);
    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Bulles {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &mut self,
            _app: String,
            old: u32,
            _icon: String,
            _title: String,
            _body: String,
            _acts: Vec<String>,
            _hints: HashMap<String, OwnedValue>,
            _t: i32,
        ) -> u32 {
            if old != 0 {
                return old;
            }
            self.0 += 1;
            self.0
        }
        fn close_notification(&self, id: u32) {
            self.1.lock().unwrap().push(format!("ferme {id}"))
        }
    }
    type Told = std::sync::Arc<std::sync::Mutex<Vec<String>>>;
    struct Clics(Told);
    #[zbus::interface(name = "org.kde.NotificationManager")]
    impl Clics {
        fn invoke_action(&self, id: u32, key: String) {
            self.0.lock().unwrap().push(format!("clic {id} {key}"))
        }
    }
    type Row = (
        String,
        String,
        String,
        i32,
        f64,
        HashMap<String, OwnedValue>,
    );
    struct Onglets(Told);
    #[zbus::interface(name = "org.kde.krunner1")]
    impl Onglets {
        #[zbus(name = "Match")]
        fn find(&self, q: String) -> Vec<Row> {
            let row = |id: &str, title: &str, url: &str| {
                let url = OwnedValue::try_from(zbus::zvariant::Value::from(url)).unwrap();
                let more = HashMap::from([("subtext".into(), url)]);
                (id.into(), title.into(), String::new(), 70, 0.8, more)
            };
            // Comme la vraie : elle ne connaît que les noms de site et les titres, jamais un port.
            match &*q {
                "discord.com" => vec![
                    row("5", "Aide", "https://support.discord.com/"),
                    row("6", "Discord", "https://discord.com/a"),
                    row("9", "(1) Discord", "https://discord.com/b"),
                    row("7", "Discord", "https://discord.com/c"),
                ],
                "localhost" => vec![
                    row("1", "Un", "http://localhost:3000/"),
                    row("2", "Deux", "http://localhost:4000/"),
                ],
                "T3 Code" => vec![row("8", "projet - T3 Code", "http://localhost:3773/")],
                _ => vec![],
            }
        }
        #[zbus(name = "Run")]
        fn run(&self, id: String, act: String) {
            self.0.lock().unwrap().push(format!("onglet {id}{act}"))
        }
    }
    /// La touche clique la notification tant qu'elle vit, puis cherche son onglet, et le dit si elle n'y arrive pas.
    #[test]
    fn bilan_de_plasma() {
        // Rien reçu pendant le calme : Plasma ne dit rien, on ne ferme rien.
        assert_eq!(recap(0, &[], &[]), None);
        assert_eq!(recap(7, &[7, 6], &[7, 6]), None);
        assert_eq!(recap(7, &[9, 8, 7], &[9, 8, 7]), Some(10));
        // Une vraie est arrivée après la sienne, ou à sa place.
        assert_eq!(recap(7, &[9, 8], &[11, 9, 8]), Some(10));
        assert_eq!(recap(7, &[9, 8], &[10, 9, 8]), None);
    }
    #[test]
    fn jusqu_a_l_onglet() {
        if super::super::essai::ailleurs("sys::linux::tests::jusqu_a_l_onglet") {
            return;
        }
        let told = Told::default();
        const N: &str = "org.freedesktop.Notifications";
        const AT: &str = "/org/freedesktop/Notifications";
        let desk = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(N))
            .and_then(|b| b.serve_at(AT, Bulles(0, told.clone())))
            .and_then(|b| b.serve_at(AT, Clics(told.clone())))
            .and_then(|b| b.build())
            .unwrap();
        let s = Shared::demo();
        s.get().cfg.notifications = true;
        s.get().notifs.clear();
        let s2 = s.clone();
        std::thread::spawn(move || notif_loop(&s2).unwrap());
        std::thread::sleep(Duration::from_millis(400));
        let web = Connection::session().unwrap();
        let post = |title: &str, body: &str, old: u32, acts: &[&str], urgency: u8| -> u32 {
            let hints = HashMap::from([("urgency", zbus::zvariant::Value::from(urgency))]);
            web.call_method(
                Some(N),
                AT,
                Some(N),
                "Notify",
                &("Helium", old, "", title, body, acts, hints, 10_000i32),
            )
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
        };
        let send = |title: &str, body: &str, old: u32| -> u32 {
            post(title, body, old, &["default", "Ouvrir"], 1)
        };
        let wait = |f: &dyn Fn() -> bool, what: &str| {
            assert!(
                (0..60).any(|_| {
                    std::thread::sleep(Duration::from_millis(50));
                    f()
                }),
                "{what} : {:?} {:?}",
                s.get().notifs,
                told.lock().unwrap()
            )
        };
        let link = |title: &str| {
            s.get()
                .notifs
                .iter()
                .find(|n| n.title == title)
                .and_then(|n| n.link.clone())
                .unwrap_or_default()
        };
        let say = |id: u32, why: u32| {
            desk.emit_signal(None::<&str>, AT, N, "NotificationClosed", &(id, why))
                .unwrap()
        };
        let body = "<a href=\"https://discord.com/\">discord.com</a>\n\nTu viens ?";
        let id = send("Maman", body, 0);
        wait(&|| link("Maman").id == id, "numéro connu");
        let l = link("Maman");
        assert!(l.click && !l.done && l.site == "discord.com", "{l:?}");
        visit(&s, "w".into(), l);
        wait(
            &|| {
                told.lock()
                    .unwrap()
                    .last()
                    .is_some_and(|x| *x == format!("clic {id} default"))
            },
            "clic",
        );

        // La bulle partie toute seule : le navigateur ne la connaît plus, mais rien n'a été lu.
        say(id, 1);
        wait(&|| link("Maman").id == 0, "oubliée");
        assert!(!link("Maman").done);
        s.get().toast = None;
        visit(&s, "w".into(), link("Maman"));
        assert!(s.get().toast.is_some(), "sans extension, le site est nommé");
        let _browser = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name("org.kde.plasma.browser_integration"))
            .and_then(|b| b.serve_at("/TabsRunner", Onglets(told.clone())))
            .and_then(|b| b.build())
            .unwrap();
        s.get().toast = None;
        visit(&s, "w".into(), link("Maman"));
        assert_eq!(told.lock().unwrap().last().unwrap(), "onglet 9");
        assert!(s.get().toast.is_none());
        assert!(!tab("inconnu.fr", "") && !tab("", ""));
        for (what, id) in [
            ("localhost:4000", "2"),
            ("localhost:3000", "1"),
            ("T3 Code", "8"),
        ] {
            assert!(tab(what, ""));
            assert_eq!(
                told.lock().unwrap().last().unwrap(),
                &format!("onglet {id}")
            );
        }
        assert!(!tab("localhost:5000", ""), "jamais un autre site");

        // Remplacée, puis refermée à la main : elle n'attend plus.
        let id = send("Paul", "Un", 0);
        wait(&|| link("Paul").id == id, "Paul");
        assert_eq!(link("Paul").site, "");
        assert_eq!(send("Paul bis", "Deux", id), id);
        wait(
            &|| link("Paul bis").id == id && link("Paul").done,
            "remplacée",
        );
        say(id, 2);
        wait(&|| link("Paul bis").done, "refermée");

        // Une urgence ne quitte pas l'écran d'elle-même : montrée par Lucarne, sa bulle se referme, une seule fois.
        let (tx, rx) = std::sync::mpsc::channel();
        *s.tx.lock().unwrap() = Some(tx);
        let (urgent, plain) = (post("Redémarrer", "", 0, &[], 2), send("Léa", "Coucou", 0));
        let choice = post("Appareil", "", 0, &["oui", "Accepter"], 2);
        for (t, id) in [("Redémarrer", urgent), ("Léa", plain), ("Appareil", choice)] {
            wait(&|| link(t).id == id, t)
        }
        s.unbubble(false, |_| true);
        s.unbubble(false, |_| true);
        for a in rx.try_iter() {
            act(&s, a).unwrap()
        }
        let shut = || -> Vec<String> {
            let v = told.lock().unwrap();
            v.iter()
                .filter(|x| x.starts_with("ferme"))
                .cloned()
                .collect()
        };
        assert_eq!(shut(), [format!("ferme {urgent}")]);
        assert!(link("Appareil").id == choice, "ses boutons ne sont que là");
        s.unbubble(true, |n| n.title == "Appareil");
        for a in rx.try_iter() {
            act(&s, a).unwrap()
        }
        assert_eq!(shut().len(), 2, "rangée par la personne");
    }
}
