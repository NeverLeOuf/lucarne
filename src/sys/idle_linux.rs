//! Plus personne devant l'écran : le bureau le dit de lui-même, sans qu'on le lui demande sans cesse. Une vidéo qui empêche
//! la veille compte comme une présence.
use crate::{services::spawn, state::S};
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_registry::WlRegistry,
        wl_seat::{self, WlSeat},
    },
};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as note, ExtIdleNotificationV1 as Note},
    ext_idle_notifier_v1::{self as man, ExtIdleNotifierV1 as Man},
};

/// Une seule écoute, qui reste ensuite endormie jusqu'à ce qu'on parte ou revienne.
pub fn watch_away(s: &S) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, SeqCst) {
        return;
    }
    let s = s.clone();
    spawn("absence", move || {
        if run(St(s)).is_none() {
            eprintln!("lucarne : le bureau ne dit pas quand on s'absente")
        }
    });
}
struct St(S);
fn run(mut st: St) -> Option<()> {
    let c = Connection::connect_to_env().ok()?;
    let (g, mut q) = registry_queue_init::<St>(&c).ok()?;
    let man: Man = g.bind(&q.handle(), 1..=1, ()).ok()?;
    let seat: WlSeat = g.bind(&q.handle(), 1..=1, ()).ok()?;
    man.get_idle_notification(
        crate::screen::AWAY.as_millis() as u32,
        &seat,
        &q.handle(),
        (),
    );
    while q.blocking_dispatch(&mut st).is_ok() {}
    // Bureau parti : personne ne dira plus qu'on est revenu.
    st.0.get().away = false;
    Some(())
}
impl Dispatch<Note, ()> for St {
    fn event(
        st: &mut Self,
        _: &Note,
        e: note::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let away = matches!(e, note::Event::Idled);
        st.0.get().away = away;
        st.0.poke()
    }
}
impl Dispatch<Man, ()> for St {
    fn event(_: &mut Self, _: &Man, _: man::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlSeat, ()> for St {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as smithay_client_toolkit::reexports::client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
/// Ce qu'une application dit d'elle-même dans son fichier de lancement.
pub fn categories(id: &str) -> Option<String> {
    super::linux::data_dirs().iter().find_map(|d| {
        let t = std::fs::read_to_string(d.join("applications").join(id)).ok()?;
        t.lines()
            .find_map(|l| l.strip_prefix("Categories="))
            .map(String::from)
    })
}
