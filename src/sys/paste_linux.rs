//! Appuie sur « coller » à la place de l'utilisateur. KWin ne le permet qu'aux programmes dont le .desktop le demande,
//! et Lucarne n'envoie rien d'autre que ces deux ou trois touches.
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_keyboard::{self, WlKeyboard},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use std::os::fd::OwnedFd;
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput as Fake;

#[derive(Default)]
struct St {
    map: Option<(OwnedFd, u32)>, // les touches du clavier, telles que le bureau les lit
}
delegate_noop!(St: ignore Fake);
delegate_noop!(St: ignore WlSeat);
impl Dispatch<WlKeyboard, ()> for St {
    fn event(
        s: &mut Self,
        _: &WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Keymap { fd, size, .. } = e {
            s.map = Some((fd, size))
        }
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
/// La touche qui écrit « v » : en Bépo ou en Dvorak, elle n'est pas à la place habituelle, et l'autre ferait tout autre chose.
fn key_of_v(map: Option<(OwnedFd, u32)>) -> u32 {
    use xkbcommon::xkb;
    const USUAL: u32 = 47;
    let layout = super::linux::session()
        .and_then(|c| {
            super::linux::proxy(c, "org.kde.keyboard", "/Layouts", "org.kde.KeyboardLayouts")
        })
        .and_then(|p| p.call::<_, _, u32>("getLayout", &()).ok())
        .unwrap_or(0);
    let Some((fd, size)) = map else { return USUAL };
    let map = unsafe {
        xkb::Keymap::new_from_fd(
            &xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
            fd,
            size as usize,
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
    };
    map.ok().flatten().map_or(USUAL, |m| find_v(&m, layout))
}
/// Un alphabet sans « v » (cyrillique, grec) garde la place habituelle, que les applications comprennent.
fn find_v(m: &xkbcommon::xkb::Keymap, layout: u32) -> u32 {
    use xkbcommon::xkb::Keysym;
    let layout = if layout < m.num_layouts() { layout } else { 0 };
    let v = |k: u32| {
        m.key_get_syms_by_level(k.into(), layout, 0)
            .contains(&Keysym::v)
    };
    // Le système numérote les touches huit crans plus haut.
    (m.min_keycode().raw()..=m.max_keycode().raw())
        .find(|k| v(*k))
        .map_or(47, |k| k.saturating_sub(8))
}
fn open() -> Option<(EventQueue<St>, Fake, Option<WlSeat>)> {
    let c = Connection::connect_to_env().ok()?;
    let (g, q) = registry_queue_init::<St>(&c).ok()?;
    let f = g.bind(&q.handle(), 4..=5, ()).ok()?;
    let h = q.handle();
    let seat = g.bind(&h, 1..=5, ()).ok();
    Some((q, f, seat))
}
/// Le bureau le permet-il ? Sans autorisation, KWin ne montre même pas cette porte.
pub fn ready() -> bool {
    open().is_some()
}
/// La fenêtre a-t-elle repris la main ?
pub fn there(_: &str, active: bool) -> bool {
    active
}
/// Ctrl+V, ou Ctrl+Maj+V. La touche dépend de la disposition du clavier.
pub fn press(_: &str, shift: bool) -> bool {
    const CTRL: u32 = 29;
    const SHIFT: u32 = 42;
    let Some((mut q, f, seat)) = open() else {
        return false;
    };
    let mut st = St::default();
    if let Some(s) = seat {
        s.get_keyboard(&q.handle(), ());
        let _ = q.roundtrip(&mut st);
    }
    let v = key_of_v(st.map.take());
    f.authenticate("Lucarne".into(), "Coller la copie choisie".into());
    let keys: &[u32] = if shift { &[CTRL, SHIFT, v] } else { &[CTRL, v] };
    // Relâchées dans l'ordre inverse, et toujours : une touche restée enfoncée bloquerait le clavier.
    let down = keys.iter().map(|k| (*k, 1));
    for (k, on) in down.chain(keys.iter().rev().map(|k| (*k, 0))) {
        f.keyboard_key(k, on)
    }
    q.roundtrip(&mut st).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use xkbcommon::xkb;
    /// Dans un KWin à part, jamais dans la vraie session : « scripts/essai-collage.sh ».
    #[test]
    #[ignore]
    fn colle_pour_de_vrai() {
        let Ok(how) = std::env::var("LUCARNE_ESSAI_COLLAGE") else {
            return;
        };
        assert!(ready(), "KWin n'accorde pas les touches");
        crate::sys::copy("collé pour de vrai").expect("copie");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(press("", how == "maj"));
        // La copie vit avec ce programme : le temps d'être lue.
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    #[test]
    fn la_touche_v() {
        let c = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let map = |l: &str, v: &str| {
            xkb::Keymap::new_from_names(&c, "", "", l, v, None, xkb::KEYMAP_COMPILE_NO_FLAGS)
        };
        // Sans la liste des claviers sur la machine, rien à vérifier.
        let (Some(fr), Some(bepo), Some(ru)) = (map("fr", ""), map("fr", "bepo"), map("ru", ""))
        else {
            return;
        };
        assert_eq!((find_v(&fr, 0), find_v(&ru, 0)), (47, 47));
        assert_eq!(find_v(&bepo, 0), 22);
        let two = map("fr,fr", ",bepo").expect("deux claviers");
        assert_eq!((find_v(&two, 0), find_v(&two, 1)), (47, 22));
    }
}
