//! La sentinelle : un second Lucarne, minuscule et endormi, qui attend la fin du premier. Tué net, celui-ci ne peut plus
//! rendre la barre de KDE ; elle le fait à sa place. Arrêté proprement, elle s'en va sans rien toucher.
use super::linux::{proxy, session};
use std::{io::Write, os::fd::AsRawFd, path::PathBuf, process::Command, time::Duration};

/// À appeler dès que la barre de KDE est rangée. Une seule par Lucarne.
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
        if let Err(e) = c.spawn() {
            eprintln!("lucarne : pas de sentinelle ({e})")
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
/// Le corps de la sentinelle.
pub fn watch(pid: i32) {
    unsafe {
        libc::prctl(libc::PR_SET_NAME, c"lucarne-garde".as_ptr());
        // Le bureau arrête tout le groupe d'un coup : elle finit d'abord son travail, qui est court.
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT] {
            libc::signal(s, libc::SIG_IGN);
        }
    }
    let Some(_lock) = alone(pid) else { return };
    ended(pid);
    // Un départ propre a déjà tout rendu.
    if !super::tray::away() {
        return;
    }
    // Une relance prend un instant : elle passe avant.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(250));
        if taken() {
            return;
        }
    }
    // Plasma est peut-être tombé avec elle : il lui faut quelques secondes pour revenir.
    for _ in 0..15 {
        if super::replace_panel(false).is_ok() && !super::tray::away() {
            super::kwin::stop();
            return tell();
        }
        std::thread::sleep(Duration::from_secs(1));
        if taken() || !super::tray::away() {
            return;
        }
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
