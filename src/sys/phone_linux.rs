//! KDE Connect, par D-Bus : les appareils déjà associés, ce qu'ils envoient, ce qu'on leur envoie.
//! C'est lui qui tient le réseau et l'association ; s'il ne tourne pas, on ne le lance pas.
use super::{
    bus::Heard,
    linux::{proxy, session},
};
use crate::{
    services::spawn,
    share::{self, Kind},
    state::*,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use zbus::blocking::{Connection, fdo::DBusProxy};

const NAME: &str = "org.kde.kdeconnect";
const ROOT: &str = "/modules/kdeconnect";

/// Ce qu'il a reçu, par appareil, et si la liste des appareils a changé.
type News = (Vec<(String, String)>, bool);

fn here(c: &Connection) -> bool {
    let name = NAME.try_into();
    DBusProxy::new(c).is_ok_and(|p| name.is_ok_and(|n| p.name_has_owner(n).unwrap_or(false)))
}
/// Appareils associés et à portée : identifiant, nom, genre.
fn devices(c: &Connection) -> Vec<(String, String, Kind)> {
    if !here(c) {
        return vec![];
    }
    let ids: Vec<String> = proxy(c, NAME, ROOT, "org.kde.kdeconnect.daemon")
        .and_then(|p| p.call("devices", &(true, true)).ok())
        .unwrap_or_default();
    ids.into_iter()
        .filter_map(|id| {
            let p = proxy(
                c,
                NAME,
                &format!("{ROOT}/devices/{id}"),
                "org.kde.kdeconnect.device",
            )?;
            let name = p.get_property::<String>("name").ok()?;
            let kind = match p.get_property::<String>("type").as_deref() {
                Ok("phone" | "smartphone" | "tablet") => Kind::Phone,
                _ => Kind::Computer,
            };
            Some((id, name, kind))
        })
        .collect()
}
/// Téléphones associés, à portée ou non, avec la batterie si KDE Connect la donne.
fn handset(c: &Connection) -> Option<crate::share::Handset> {
    if !here(c) {
        return None;
    }
    let ids: Vec<String> = proxy(c, NAME, ROOT, "org.kde.kdeconnect.daemon")
        .and_then(|p| p.call("devices", &(false, true)).ok())
        .unwrap_or_default();
    for id in ids {
        let Some(p) = proxy(
            c,
            NAME,
            &format!("{ROOT}/devices/{id}"),
            "org.kde.kdeconnect.device",
        ) else {
            continue;
        };
        let kind = p.get_property::<String>("type").unwrap_or_default();
        if !matches!(kind.as_str(), "phone" | "smartphone" | "tablet") {
            continue;
        }
        let name = p
            .get_property::<String>("name")
            .unwrap_or_else(|_| "Téléphone".into());
        let near = p.get_property::<bool>("isReachable").unwrap_or(false);
        let bat = proxy(
            c,
            NAME,
            &format!("{ROOT}/devices/{id}/battery"),
            "org.kde.kdeconnect.device.battery",
        );
        let charge = bat
            .as_ref()
            .and_then(|b| b.get_property::<i32>("charge").ok())
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n <= 100);
        let charging = bat
            .as_ref()
            .and_then(|b| b.get_property::<bool>("isCharging").ok())
            .unwrap_or(false);
        return Some(crate::share::Handset {
            id,
            name,
            near,
            charge,
            charging,
        });
    }
    None
}
fn tell_handset(s: &S, c: &Connection) {
    let h = handset(c);
    s.update(|d| {
        let changed = d.share.handset != h;
        if changed {
            std::sync::Arc::make_mut(&mut d.share).handset = h;
        }
        changed
    });
}
/// Suit KDE Connect tant que le partage est allumé. Rien à relire à intervalles : il annonce tout.
pub fn run(s: &S) {
    let Some(c) = session() else { return };
    let news: Arc<Mutex<News>> = Default::default();
    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }
    for rule in [
        "type='signal',path_namespace='/modules/kdeconnect'",
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.kdeconnect'",
    ] {
        let (news, s) = (news.clone(), s.clone());
        spawn("kdeconnect", move || {
            let Ok(it) = Heard::rule(rule, c) else {
                return;
            };
            for m in it.flatten() {
                let h = m.header();
                match h.member().map(|m| m.as_str()) {
                    Some("shareReceived") => {
                        let id = h.path().and_then(|p| {
                            let p = p.strip_prefix(ROOT)?.strip_prefix("/devices/")?;
                            Some(p.split('/').next()?.to_owned())
                        });
                        if let Some(x) = id.zip(m.body().deserialize::<String>().ok()) {
                            lock(&news).0.push(x)
                        }
                    }
                    Some(
                        "deviceListChanged" | "reachableChanged" | "pairStateChanged"
                        | "nameChanged" | "NameOwnerChanged",
                    ) => lock(&news).1 = true,
                    _ => continue,
                }
                // Sous le verrou : prévenu entre sa vérification et son sommeil, l'autre fil n'entendrait rien.
                drop(s.get());
                s.poke()
            }
        });
    }
    let mut known = None;
    loop {
        let (got, fresh) = std::mem::take(&mut *lock(&news));
        let (on, net) = {
            let d = s.get();
            (d.cfg.share, d.share.net.clone())
        };
        if on {
            if fresh || known.is_none() {
                known = Some(devices(c))
            }
            let all = known.as_deref().unwrap_or_default();
            share::kde_peers(s, all);
            tell_handset(s, c);
            for (id, url) in got {
                let who = all.iter().find(|k| k.0 == id);
                share::kde_got(s, who.map_or("Téléphone", |k| &k.1), &url)
            }
        } else {
            known = None;
            s.update(|d| {
                let had = d.share.handset.is_some();
                std::sync::Arc::make_mut(&mut d.share).handset = None;
                had
            });
        }
        // Le partage qui s'ouvre ou se ferme vide sa liste d'appareils : la nôtre est à remettre.
        s.pause(Duration::from_secs(3600), |d| {
            let n = lock(&news);
            !n.0.is_empty() || n.1 || d.cfg.share != on || d.share.net != net
        });
    }
}
/// Remet les fichiers à KDE Connect, qui montre lui-même où il en est.
pub fn send(id: &str, paths: &[PathBuf]) -> Result<(), String> {
    let gone = || "KDE Connect ne répond pas".to_owned();
    let c = session().filter(|c| here(c)).ok_or_else(gone)?;
    let urls: Vec<String> = paths.iter().map(|p| super::desk::uri(p)).collect();
    proxy(
        c,
        NAME,
        &format!("{ROOT}/devices/{id}/share"),
        "org.kde.kdeconnect.device.share",
    )
    .ok_or_else(gone)?
    .call::<_, _, ()>("shareUrls", &(urls,))
    .map_err(|e| {
        eprintln!("lucarne : KDE Connect : {e}");
        gone()
    })
}

/// Le pare-feu ne se lit qu'en administrateur : on retient l'avoir ouvert, et pour quel port.
fn opened() -> PathBuf {
    data_dir().join("pare-feu")
}
fn active(service: &str) -> bool {
    std::process::Command::new("systemctl")
        .args(["is-active", "--quiet", service])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
/// Un pare-feu actif, et de quoi y ouvrir le partage aux adresses privées seulement.
pub fn shut(port: u16) -> Option<String> {
    let how = commands(port, active)?;
    (std::fs::read_to_string(opened()).ok().as_ref() != Some(&how)).then_some(how)
}
fn commands(port: u16, active: impl Fn(&str) -> bool) -> Option<String> {
    // Les annonces arrivent toujours par le même port, les fichiers par le nôtre.
    let doors = [("udp", 53317), ("tcp", port)];
    let nets = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"];
    let each = |f: &dyn Fn(&str, &str, u16) -> String| -> String {
        let v: Vec<String> = nets
            .iter()
            .flat_map(|n| doors.map(|(p, d)| f(n, p, d)))
            .collect();
        v.join(" && ")
    };
    if active("ufw") {
        return Some(each(&|n, p, d| {
            format!("ufw allow proto {p} from {n} to any port {d} comment Lucarne")
        }));
    }
    active("firewalld").then(|| {
        each(&|n, p, d| format!("firewall-cmd --permanent --add-rich-rule='rule family=ipv4 source address={n} port port={d} protocol={p} accept'")) + " && firewall-cmd --reload"
    })
}
/// Les ports du pont par QR code quand un pare-feu veille : une seule autorisation vaut pour toutes les fois.
const BRIDGE: (u16, u16) = (53320, 53339);
/// La plage où ouvrir le pont, si un pare-feu est actif.
pub fn fenced() -> Option<(u16, u16)> {
    bridge_commands(active).map(|_| BRIDGE)
}
/// Un pare-feu garde le pont fermé : ce qui l'ouvrirait.
pub fn bridge_shut() -> Option<String> {
    let how = bridge_commands(active)?;
    let done = std::fs::read_to_string(bridged()).is_ok_and(|s| s == how)
        || std::fs::read_to_string("/etc/ufw/user.rules").is_ok_and(|r| allowed(&r));
    (!done).then_some(how)
}
/// La règle est déjà là, posée à la main : rien à demander.
fn allowed(rules: &str) -> bool {
    let (a, b) = BRIDGE;
    rules
        .lines()
        .any(|l| l.starts_with(&format!("### tuple ### allow tcp {a}:{b} ")))
}
fn bridge_commands(active: impl Fn(&str) -> bool) -> Option<String> {
    let (a, b) = BRIDGE;
    let nets = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"];
    if active("ufw") {
        let v = nets
            .map(|n| format!("ufw allow proto tcp from {n} to any port {a}:{b} comment Lucarne"));
        return Some(v.join(" && "));
    }
    active("firewalld").then(|| {
        let v = nets.map(|n| {
            format!("firewall-cmd --permanent --add-rich-rule='rule family=ipv4 source address={n} port port={a}-{b} protocol=tcp accept'")
        });
        v.join(" && ") + " && firewall-cmd --reload"
    })
}
fn bridged() -> PathBuf {
    data_dir().join("pare-feu-qr")
}
pub fn unlock_bridge(how: &str) -> Result<(), String> {
    allow(how, bridged())
}
pub fn unlock(how: &str) -> Result<(), String> {
    allow(how, opened())
}
fn allow(how: &str, mark: PathBuf) -> Result<(), String> {
    let o = std::process::Command::new("pkexec")
        .args(["sh", "-c", how])
        .output()
        .map_err(|_| "Ce bureau ne sait pas demander le mot de passe")?;
    if o.status.success() {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(mark, how);
        return Ok(());
    }
    if let Some(126 | 127) = o.status.code() {
        return Err("Autorisation refusée".into());
    }
    eprintln!(
        "lucarne : pare-feu : {}",
        String::from_utf8_lossy(&o.stderr).trim()
    );
    Err("Le pare-feu n'a pas voulu changer".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share::Stage;
    #[test]
    fn pont_par_qr() {
        let c = bridge_commands(|s| s == "ufw").unwrap();
        assert_eq!(c.matches("ufw allow proto tcp").count(), 3);
        assert!(c.contains("192.168.0.0/16 to any port 53320:53339"));
        assert!(bridge_commands(|_| false).is_none());
        assert!(allowed(
            "### tuple ### allow tcp 53320:53339 0.0.0.0/0 any 192.168.0.0/16 in"
        ));
        assert!(!allowed(
            "### tuple ### allow tcp 53317 0.0.0.0/0 any 192.168.0.0/16 in"
        ));
    }
    #[test]
    fn pare_feu() {
        let c = commands(53318, |s| s == "ufw").unwrap();
        assert!(c.contains("proto udp from 192.168.0.0/16 to any port 53317"));
        assert!(c.contains("proto tcp from 10.0.0.0/8 to any port 53318"));
        assert!(
            commands(1, |s| s == "firewalld")
                .unwrap()
                .ends_with("&& firewall-cmd --reload")
        );
        assert_eq!(commands(1, |_| false), None);
    }

    struct Daemon;
    #[zbus::interface(name = "org.kde.kdeconnect.daemon")]
    impl Daemon {
        #[zbus(name = "devices")]
        fn devices(&self, reachable: bool, paired: bool) -> Vec<String> {
            assert!(reachable && paired);
            vec!["abc".into()]
        }
    }
    struct Device;
    #[zbus::interface(name = "org.kde.kdeconnect.device")]
    impl Device {
        #[zbus(property, name = "name")]
        fn name(&self) -> String {
            "Pixel de Sam".into()
        }
        #[zbus(property, name = "type")]
        fn kind(&self) -> String {
            "phone".into()
        }
    }
    struct Sharing(std::sync::mpsc::Sender<Vec<String>>);
    #[zbus::interface(name = "org.kde.kdeconnect.device.share")]
    impl Sharing {
        #[zbus(name = "shareUrls")]
        fn share_urls(&self, urls: Vec<String>) {
            let _ = self.0.send(urls);
        }
    }
    /// Un faux KDE Connect, aux mêmes noms que le vrai : `dbus-run-session cargo test kde_connect -- --ignored`.
    #[test]
    #[ignore = "demande un bus de session"]
    fn kde_connect() {
        let s = Shared::demo();
        s.get().cfg.share = true;
        let s2 = s.clone();
        spawn("essai", move || run(&s2));
        std::thread::sleep(Duration::from_millis(500));
        assert!(s.get().share.peers.is_empty());
        let (tx, rx) = std::sync::mpsc::channel();
        let c = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.serve_at(ROOT, Daemon))
            .and_then(|b| b.serve_at(format!("{ROOT}/devices/abc"), Device))
            .and_then(|b| b.serve_at(format!("{ROOT}/devices/abc/share"), Sharing(tx)))
            .and_then(|b| b.name(NAME))
            .and_then(|b| b.build())
            .unwrap();
        s.pause(Duration::from_secs(5), |d| !d.share.peers.is_empty());
        let p = s.get().share.peers[0].clone();
        assert_eq!((p.name.as_str(), p.kind), ("Pixel de Sam", Kind::Phone));
        let at = std::env::temp_dir().join(format!("reçu de Sam {}", std::process::id()));
        std::fs::write(&at, "abc").unwrap();
        share::send(&s, "abc", vec![at.clone()]);
        let uri = crate::sys::desk::uri(&at);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            std::slice::from_ref(&uri)
        );
        for url in [uri.as_str(), "https://exemple.org/"] {
            let to = format!("{ROOT}/devices/abc/share");
            let n = s.get().share.jobs.len();
            c.emit_signal(
                None::<&str>,
                to,
                "org.kde.kdeconnect.device.share",
                "shareReceived",
                &url,
            )
            .unwrap();
            s.pause(Duration::from_secs(5), |d| d.share.jobs.len() > n);
        }
        let v = s.get().share.jobs.clone();
        assert_eq!(v[0].text.as_deref(), Some("https://exemple.org/"));
        assert_eq!(
            (&v[1].files[..], v[1].size, &v[1].stage),
            (std::slice::from_ref(&at), 3, &Stage::Done)
        );
        assert_eq!(v[1].who, "Pixel de Sam");
        drop(c);
        s.pause(Duration::from_secs(5), |d| d.share.peers.is_empty());
        assert!(s.get().share.peers.is_empty(), "KDE Connect est parti");
        let _ = std::fs::remove_file(at);
    }
}
