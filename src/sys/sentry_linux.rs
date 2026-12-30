//! La sentinelle : un second Lucarne, minuscule et endormi, qui attend la fin du premier. Tué net, celui-ci ne peut plus
//! rendre la barre de KDE ; elle le fait à sa place. Arrêté proprement, elle s'en va sans rien toucher.
use super::linux::{proxy, session};
use std::{io::Write, os::fd::AsRawFd, path::PathBuf, process::Command, time::Duration};

/// À appeler dès que la barre de KDE est rangée, ou KWin mis à contribution. Une seule par Lucarne.
pub(super) fn post() {
    use std::os::unix::process::CommandExt;
    static ONCE: std::sync::Once = std::sync::Once::new();
    if cfg!(test) {
        return;
    }
    ONCE.call_once(|| {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        // Mise à jour entre-temps : le noyau ajoute « (deleted) » au nom de l'ancien fichier.
        let exe = PathBuf::from(exe.to_string_lossy().trim_end_matches(" (deleted)"));
        let null = std::process::Stdio::null;
        let mut c = Command::new(exe);
        c.args(["garde", &std::process::id().to_string()])
            .stdin(null())
            .stdout(null())
            .process_group(0);
        match c.spawn() {
            // Celle qui est de trop finit aussitôt : on la laisse partir.
            Ok(mut x) => {
                let _ = std::thread::Builder::new()
                    .name("sentinelle".into())
                    .stack_size(64 * 1024)
                    .spawn(move || x.wait());
            }
            Err(e) => eprintln!("lucarne : pas de sentinelle ({e})"),
        }
    });
}

/// Une nouvelle Lucarne a pris la suite : la barre de KDE est son affaire.
fn taken() -> bool {
    session()
        .and_then(|c| {
            proxy(
                c,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
            )
        })
        .and_then(|p| {
            p.call::<_, _, bool>("NameHasOwner", &(super::linux::NAME,))
                .ok()
        })
        .unwrap_or(false)
}
/// La session se ferme, ou le bureau arrête tout : faire vite.
static HURRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
extern "C" fn hurry(_: libc::c_int) {
    HURRY.store(true, std::sync::atomic::Ordering::Relaxed)
}
fn hurried() -> bool {
    HURRY.load(std::sync::atomic::Ordering::Relaxed)
}
/// Le corps de la sentinelle.
pub fn watch(pid: i32) {
    unsafe {
        libc::prctl(libc::PR_SET_NAME, c"lucarne-garde".as_ptr());
        // Le bureau arrête tout le groupe d'un coup : elle finit d'abord son travail, qui est court.
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT] {
            libc::signal(s, hurry as *const () as libc::sighandler_t);
        }
    }
    let Some(_lock) = alone(pid) else { return };
    ended(pid);
    // Une relance prend un instant : elle passe avant.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(250));
        // La session se ferme et la barre est à sa place : KWin s'en va aussi, rien à faire.
        if taken() || hurried() && !super::tray::away() {
            return;
        }
    }
    // La barre du bureau est à sa place : départ propre, ou jamais rangée. Il peut rester notre script dans KWin.
    if !super::tray::away() {
        return super::kwin::stop();
    }
    // Plasma est peut-être tombé avec elle : il lui faut quelques secondes pour revenir.
    for i in 0..15 {
        // Plus de bureau à qui parler, ou une session qui se ferme : inutile de la retenir.
        if session().is_none() || i > 1 && hurried() || taken() || !super::tray::away() {
            return;
        }
        let done = super::tray::replace_panel_if(false, || !taken()).is_ok();
        if done && !super::tray::away() {
            // Relancée à l'instant même, Lucarne a déjà repris la main sur KWin.
            if !taken() {
                super::kwin::stop();
                tell()
            }
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
/// Dort jusqu'à la fin de ce programme, sans un seul réveil. Le numéro ne peut pas désigner un autre entre-temps.
fn ended(pid: i32) {
    unsafe {
        let fd = libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32;
        if fd < 0 {
            // Déjà parti, ou noyau trop ancien pour cet appel : alors un coup d'œil par seconde.
            while libc::kill(pid, 0) == 0 {
                std::thread::sleep(Duration::from_secs(1))
            }
            return;
        }
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        while libc::poll(&mut p, 1, -1) < 0 {}
        libc::close(fd);
    }
}
/// Repartie après une erreur, Lucarne garde son numéro : la sentinelle d'avant veille toujours sur elle, celle-ci est de trop.
fn alone(pid: i32) -> Option<std::fs::File> {
    let dir = dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lucarne");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("garde");
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .ok()?;
    let lock = |how| unsafe { libc::flock(f.as_raw_fd(), how) } == 0;
    if !lock(libc::LOCK_EX | libc::LOCK_NB) {
        if std::fs::read_to_string(&path).is_ok_and(|t| t.trim() == pid.to_string()) {
            return None;
        }
        // Celle d'une Lucarne d'avant finit son tour.
        if !lock(libc::LOCK_EX) {
            return None;
        }
    }
    let _ = f.set_len(0);
    let _ = write!(f, "{pid}");
    Some(f)
}
/// Une barre qui change sans un mot inquiète : on dit ce qui s'est passé, et comment revenir.
fn tell() {
    let Some(p) = session().and_then(|c| {
        proxy(
            c,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
    }) else {
        return;
    };
    let none: std::collections::HashMap<&str, zbus::zvariant::Value> = Default::default();
    let _ = p.call_method(
        "Notify",
        &(
            "Lucarne",
            0u32,
            "lucarne",
            "Lucarne s'est arrêtée d'un coup",
            "Ta barre habituelle est revenue. Pour retrouver Lucarne, ouvre-la depuis le menu des applications.",
            Vec::<&str>::new(),
            none,
            8000i32,
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::super::essai::{Bureau, Scripts, ailleurs, serve, stowed};
    use std::{path::Path, process::Command, time::Duration};
    /// Joue une Lucarne tuée net, puis laisse la sentinelle faire son tour.
    fn killed() {
        let mut c = Command::new("sleep")
            .arg("60")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = c.id() as i32;
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            c.kill().unwrap();
            c.wait().unwrap();
        });
        super::watch(pid);
        t.join().unwrap();
    }
    fn given_back(f: &Path) {
        let b = Bureau::new(false);
        killed();
        assert_eq!(b.count(), 1, "la barre de KDE est rendue une fois");
        assert!(!f.exists());
    }
    #[test]
    fn tuee_net() {
        if ailleurs("sys::sentry::tests::tuee_net") {
            return;
        }
        given_back(&stowed())
    }
    /// Son fichier a été coupé en pleine écriture : la barre revient quand même.
    #[test]
    fn sauvegarde_illisible() {
        if ailleurs("sys::sentry::tests::sauvegarde_illisible") {
            return;
        }
        let f = stowed();
        std::fs::write(&f, "{\"panels\":[[2,").unwrap();
        given_back(&f)
    }
    /// Relancée aussitôt, c'est la nouvelle Lucarne qui tient la barre : la sentinelle ne lui reprend pas.
    #[test]
    fn relancee_aussitot() {
        if ailleurs("sys::sentry::tests::relancee_aussitot") {
            return;
        }
        let (f, b) = (stowed(), Bureau::new(false));
        let _new = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(super::super::linux::NAME))
            .and_then(|b| b.build())
            .unwrap();
        killed();
        assert!(b.count() == 0 && f.exists());
    }
    #[test]
    fn depart_propre() {
        if ailleurs("sys::sentry::tests::depart_propre") {
            return;
        }
        let (b, k) = (Bureau::new(false), Scripts::default());
        let _kwin = serve("org.kde.KWin", "/Scripting", k.clone());
        killed();
        assert_eq!(b.count(), 0);
        // Jamais rangée, la barre de KDE n'a pas bougé ; le script, lui, ne doit pas rester.
        assert!(!k.0.lock().unwrap().is_empty());
    }
}
