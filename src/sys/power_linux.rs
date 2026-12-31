//! Luminosité des écrans (KDE / DDC) et profil d'énergie. Rien n'est relu en boucle : le bureau prévient.
use super::linux::{proxy, session, system};
use crate::state::{Pace, S};
use std::collections::HashSet;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering::SeqCst},
};
use zbus::blocking::Connection;

const BRIGHT: &str = "org.kde.ScreenBrightness";
const PROFILES: &str = "org.freedesktop.UPower.PowerProfiles";
const PROFILES_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

static HEAVY: AtomicBool = AtomicBool::new(false);
static PIDS: std::sync::LazyLock<Mutex<HashSet<u32>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));
static WATCH: Mutex<Option<S>> = Mutex::new(None);
/// Un choix fait dans Alt+Espace : tenu jusqu'à ce que le contexte (jeu, charge, batterie) change.
static HOLD: Mutex<Option<(Pace, Pace)>> = Mutex::new(None);
/// Un seul geste à la fois : le choix dans Alt+Espace et l'automatisme n'écrivent pas le profil ensemble.
static PACE: Mutex<()> = Mutex::new(());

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

/// Un capteur de lumière ambiante est là : l'écran se règle déjà, le curseur n'a rien à faire.
pub fn ambient() -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/bus/iio/devices") else {
        return false;
    };
    dir.flatten().any(|e| {
        let p = e.path();
        let name = std::fs::read_to_string(p.join("name")).unwrap_or_default();
        let n = name.to_ascii_lowercase();
        n.contains("als")
            || n.contains("light")
            || p.join("in_illuminance_raw").exists()
            || p.join("in_illuminance_input").exists()
    })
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
/// Choix explicite : on le pose, et l'automatisme attend le prochain vrai changement de contexte.
pub fn choose(s: &S, pace: Pace) -> Result<(), String> {
    let _g = PACE.lock().unwrap_or_else(|e| e.into_inner());
    *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some((pace, aim(s)));
    if let Err(e) = set_pace(pace) {
        *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = None;
        tell_pace(s);
        return Err(e);
    }
    tell_pace(s);
    Ok(())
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
    if ambient() {
        s.update(|d| {
            let c = d.status.brightness.is_some();
            d.status.brightness = None;
            c
        });
        s.poke();
        return;
    }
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

fn heavy_name(name: &str) -> bool {
    let n = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let n = n.trim().trim_end_matches(".exe").to_ascii_lowercase();
    matches!(
        n.as_str(),
        "cargo" | "rustc" | "ffmpeg" | "blender" | "kdenlive" | "resolve"
    )
}

fn comm_of(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|c| c.trim().to_string())
}

fn scan_heavy() -> HashSet<u32> {
    let mut set = HashSet::new();
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return set;
    };
    for e in dir.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse().ok()) else {
            continue;
        };
        if comm_of(pid).is_some_and(|c| heavy_name(&c)) {
            set.insert(pid);
        }
    }
    set
}

fn note_heavy(s: &S) {
    let set = scan_heavy();
    let on = !set.is_empty();
    *PIDS.lock().unwrap_or_else(|e| e.into_inner()) = set;
    if HEAVY.swap(on, SeqCst) != on {
        s.poke();
    }
}

fn see_pid(s: &S, pid: u32, gone: bool) {
    let mut set = PIDS.lock().unwrap_or_else(|e| e.into_inner());
    if gone {
        set.remove(&pid);
    } else if comm_of(pid).is_some_and(|c| heavy_name(&c)) {
        set.insert(pid);
    } else {
        set.remove(&pid);
    }
    let on = !set.is_empty();
    drop(set);
    if HEAVY.swap(on, SeqCst) != on {
        s.poke();
    }
}

fn watch_slot() -> std::sync::MutexGuard<'static, Option<S>> {
    WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

/// Signaux du noyau : un programme naît ou s'arrête. Au repos, ce fil dort.
fn watch_procs(s: S) {
    *watch_slot() = Some(s.clone());
    note_heavy(&s);
    if proc_listen(&s) {
        return;
    }
    loop {
        let wait = if HEAVY.load(SeqCst) { 2 } else { 20 };
        std::thread::sleep(std::time::Duration::from_secs(wait));
        note_heavy(&s);
    }
}

fn proc_listen(s: &S) -> bool {
    let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM, libc::NETLINK_CONNECTOR) };
    if fd < 0 {
        return false;
    }
    let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    addr.nl_family = libc::AF_NETLINK as u16;
    addr.nl_pid = 0;
    addr.nl_groups = 1;
    let ok = unsafe {
        libc::bind(
            fd,
            &addr as *const _ as *const libc::sockaddr,
            std::mem::size_of_val(&addr) as u32,
        )
    };
    if ok < 0 {
        unsafe { libc::close(fd) };
        return false;
    }
    if !proc_mcast(fd, true) {
        unsafe { libc::close(fd) };
        return false;
    }
    let mut buf = [0u8; 256];
    loop {
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr() as *mut _, buf.len(), 0) };
        if n <= 0 {
            break;
        }
        if let Some((pid, gone)) = proc_pid(&buf[..n as usize]) {
            see_pid(s, pid, gone);
        }
    }
    let _ = proc_mcast(fd, false);
    unsafe { libc::close(fd) };
    false
}

/// Pid d'un EXEC, COMM ou EXIT. Rien pour le reste : inutile de relire tout `/proc`.
fn proc_pid(buf: &[u8]) -> Option<(u32, bool)> {
    if buf.len() < 64 {
        return None;
    }
    let what = u32::from_ne_bytes(buf[36..40].try_into().ok()?);
    let pid = u32::from_ne_bytes(buf[60..64].try_into().ok()?); // process_tgid
    match what {
        0x0000_0002 | 0x0000_0200 => Some((pid, false)), // EXEC, COMM
        0x8000_0000 => Some((pid, true)),                // EXIT
        _ => None,
    }
}

fn proc_mcast(fd: i32, on: bool) -> bool {
    // nlmsghdr (16) + cn_msg (20) + op (4)
    let mut msg = [0u8; 40];
    msg[0..4].copy_from_slice(&40u32.to_ne_bytes());
    msg[4..6].copy_from_slice(&(3u16).to_ne_bytes()); // NLMSG_DONE
    msg[16..20].copy_from_slice(&1u32.to_ne_bytes()); // CN_IDX_PROC
    msg[20..24].copy_from_slice(&1u32.to_ne_bytes()); // CN_VAL_PROC
    msg[34..36].copy_from_slice(&4u16.to_ne_bytes());
    let op: u32 = if on { 1 } else { 2 };
    msg[36..40].copy_from_slice(&op.to_ne_bytes());
    let n = unsafe { libc::send(fd, msg.as_ptr() as *const _, msg.len(), 0) };
    n == msg.len() as isize
}

fn leaf(app: &str) -> String {
    app.rsplit(['/', '\\', '.'])
        .next()
        .unwrap_or(app)
        .to_ascii_lowercase()
}

fn media_app(app: &str) -> bool {
    let a = app
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(app)
        .to_ascii_lowercase();
    matches!(
        a.as_str(),
        "mpv"
            | "vlc"
            | "celluloid"
            | "smplayer"
            | "totem"
            | "kodi"
            | "firefox"
            | "chrome"
            | "chromium"
            | "brave"
            | "msedge"
            | "zen"
            | "librewolf"
            | "plasma-browser-integration"
    ) || a.contains("firefox")
        || a.contains("chrom")
}

/// Plein écran de travail : éditeur, terminal, lecteur de documents. Pas un jeu.
fn desk_app(app: &str) -> bool {
    let a = leaf(app);
    matches!(
        a.as_str(),
        "code"
            | "codium"
            | "vscodium"
            | "cursor"
            | "zed"
            | "sublime_text"
            | "kate"
            | "kwrite"
            | "konsole"
            | "alacritty"
            | "kitty"
            | "wezterm"
            | "gnome-terminal"
            | "xterm"
            | "foot"
            | "ghostty"
            | "okular"
            | "evince"
            | "atril"
            | "xreader"
            | "libreoffice"
            | "soffice"
            | "zathura"
            | "sioyek"
            | "mupdf"
    ) || a.starts_with("libreoffice")
        || app.to_ascii_lowercase().contains("soffice")
}

/// Un jeu en plein écran : la fenêtre active couvre l'écran, hors film, navigateur, éditeur, terminal ou document.
fn gaming(s: &S) -> bool {
    s.get()
        .windows
        .iter()
        .any(|w| w.active && w.fullscreen && !media_app(&w.app) && !desk_app(&w.app))
}

/// Ce que le contexte demande, sans bouton.
fn aim(s: &S) -> Pace {
    if gaming(s) || HEAVY.load(SeqCst) {
        return Pace::Perf;
    }
    if let Some((level, charging)) = s.get().status.battery
        && !charging
        && level < 0.25
    {
        return Pace::Eco;
    }
    Pace::Balance
}

fn apply(s: &S) {
    let _g = PACE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(now) = pace() else {
        return;
    };
    let want = aim(s);
    let held = {
        let mut h = HOLD.lock().unwrap_or_else(|e| e.into_inner());
        match *h {
            Some((p, then)) if then == want => Some(p),
            Some(_) => {
                *h = None;
                None
            }
            None => None,
        }
    };
    let want = held.unwrap_or(want);
    if now != want {
        let _ = set_pace(want);
    }
    tell_pace(s);
}

/// Puissance automatique : plein écran, charge lourde, batterie. Dort jusqu'au prochain signal.
pub fn follow_pace(s: &S) {
    let watch = s.clone();
    crate::services::spawn("charge-lourde", move || watch_procs(watch));
    apply(s);
    loop {
        let seen = (gaming(s), s.get().status.battery, HEAVY.load(SeqCst));
        s.pause(std::time::Duration::from_secs(600), |d| {
            d.windows
                .iter()
                .any(|w| w.active && w.fullscreen && !media_app(&w.app) && !desk_app(&w.app))
                != seen.0
                || d.status.battery != seen.1
                || HEAVY.load(SeqCst) != seen.2
        });
        apply(s);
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
        assert_eq!(Pace::Balance.id(), "balanced");
        assert!(Pace::parse("turbo").is_none());
    }
    #[test]
    fn charges_lourdes() {
        assert!(heavy_name("cargo"));
        assert!(heavy_name("rustc"));
        assert!(heavy_name("/usr/bin/ffmpeg"));
        assert!(heavy_name("Blender"));
        assert!(heavy_name("kdenlive"));
        assert!(heavy_name("resolve"));
        assert!(!heavy_name("firefox"));
        assert!(!heavy_name("lucarne"));
        assert!(media_app("firefox"));
        assert!(media_app("mpv"));
        assert!(!media_app("steam_app_570"));
        assert!(!media_app("gamescope"));
        assert!(desk_app("code"));
        assert!(desk_app("org.kde.konsole"));
        assert!(desk_app("okular"));
        assert!(!desk_app("steam_app_570"));
        assert!(!desk_app("gamescope"));
    }
}
