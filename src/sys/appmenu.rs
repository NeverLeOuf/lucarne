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
    let c = s.clone();
    spawn("titres-menus", move || titles(c));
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

/// Les titres des menus de la fenêtre au premier plan, relus quand elle change. La barre qui prend le clavier ne compte
/// pas : la dernière fenêtre active reste la bonne.
fn titles(s: S) {
    let front = |d: &Data| {
        d.windows
            .iter()
            .find(|w| w.active)
            .map(|w| key(&w.id))
            .filter(|_| d.cfg.app_menu())
    };
    let mut was: Option<(String, Option<(String, String)>)> = None;
    loop {
        let now = {
            let d = s.get();
            if d.cfg.app_menu() {
                front(&d)
                    .map(|k| {
                        let at = d.app_menus.get(&k).cloned();
                        (k, at)
                    })
                    .or_else(|| was.clone())
            } else {
                None
            }
        };
        if now != was {
            let at = now.as_ref().and_then(|n| n.1.clone());
            // Une application qui démarre publie parfois son menu avant de l'avoir rempli : un second essai suffit.
            let mut v = at.as_ref().map(super::tray::titles).unwrap_or_default();
            if v.is_empty() && at.is_some() {
                std::thread::sleep(Duration::from_millis(600));
                v = at.as_ref().map(super::tray::titles).unwrap_or_default()
            }
            s.update(|d| {
                let c = d.titles != v;
                d.titles = v;
                c
            });
            was = now;
            continue;
        }
        s.pause(Duration::from_secs(3600), |d| {
            if !d.cfg.app_menu() {
                return was.is_some();
            }
            front(d).is_some_and(|k| {
                was.as_ref()
                    .is_none_or(|w| w.0 != k || w.1.as_ref() != d.app_menus.get(&k))
            })
        })
    }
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
            } => {
                let mut new = false;
                st.0.update(|d| {
                    let v = (service_name, object_path);
                    new = if v.0.is_empty() || v.1.is_empty() {
                        d.app_menus.remove(id).is_some()
                    } else {
                        d.app_menus.insert(id.clone(), v.clone()) != Some(v)
                    };
                    new
                });
                if new {
                    st.0.poke()
                }
            }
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
