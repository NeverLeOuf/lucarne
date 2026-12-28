//! Menus des applications dans la barre. Plasma ne les publie que si quelqu'un se déclare pour les montrer :
//! les applications les retirent alors de leurs fenêtres. KWin dit ensuite où lire celui de chaque fenêtre.
use super::linux::session;
use crate::{services::spawn, state::*};
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::WlRegistry,
};
use std::{sync::mpsc, time::Duration};
use wayland_protocols_plasma::plasma_window_management::client::{
    org_kde_plasma_window::{self as win, OrgKdePlasmaWindow as Window},
    org_kde_plasma_window_management::{self as man, OrgKdePlasmaWindowManagement as Man},
};

const VIEW: &str = "org.kde.kappmenuview";

pub fn start(s: &S) {
    let s = s.clone();
    spawn("menus", move || {
        // `ready` : KWin nous montre ses fenêtres. Sans cela, se déclarer viderait les fenêtres de leurs menus pour rien.
        let (mut on, mut ready) = (false, false);
        loop {
            let want = s.get().cfg.app_menu();
            if want != on {
                on = want;
                // Une fois lancée, l'écoute reste : elle dort tant que KWin n'a rien à dire.
                if on && !ready {
                    let (tx, rx) = mpsc::channel();
                    let c = s.clone();
                    spawn("menus-kwin", move || {
                        let _ = run(c, tx);
                    });
                    ready = rx.recv().is_ok();
                    if !ready {
                        s.toast(
                            "Le bureau ne donne pas les menus des applications : relance Lucarne",
                        )
                    }
                }
                if let Some(c) = session()
                    && ready
                {
                    let _ = if on {
                        c.request_name(VIEW).map(|_| ())
                    } else {
                        c.release_name(VIEW).map(|_| ())
                    };
                }
            }
            s.pause(Duration::from_secs(3600), |d| d.cfg.app_menu() != on);
        }
    });
}

struct St(S);
/// KWin écrit l'identifiant avec ou sans accolades selon l'endroit.
pub fn key(id: &str) -> String {
    id.trim_matches(['{', '}']).to_owned()
}

fn run(s: S, ready: mpsc::Sender<()>) -> Option<()> {
    let c = Connection::connect_to_env().ok()?;
    let (g, mut q) = registry_queue_init::<St>(&c).ok()?;
    let _man: Man = g.bind(&q.handle(), 13..=16, ()).ok()?;
    let mut st = St(s);
    q.roundtrip(&mut st).ok()?;
    let _ = ready.send(());
    while q.blocking_dispatch(&mut st).is_ok() {}
    Some(())
}
impl Dispatch<Man, ()> for St {
    fn event(_: &mut Self, m: &Man, e: man::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        if let man::Event::WindowWithUuid { uuid, .. } = e {
            let k = key(&uuid);
            m.get_window_by_uuid(uuid, q, k);
        }
    }
}
impl Dispatch<Window, String> for St {
    fn event(
        st: &mut Self,
        w: &Window,
        e: win::Event,
        id: &String,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            win::Event::ApplicationMenu {
                service_name,
                object_path,
            } => st.0.update(|d| {
                if service_name.is_empty() || object_path.is_empty() {
                    return d.app_menus.remove(id).is_some();
                }
                let v = (service_name, object_path);
                d.app_menus.insert(id.clone(), v.clone()) != Some(v)
            }),
            win::Event::Unmapped => {
                w.destroy();
                st.0.update(|d| d.app_menus.remove(id).is_some())
            }
            _ => {}
        }
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
