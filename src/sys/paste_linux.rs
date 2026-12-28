//! Appuie sur « coller » à la place de l'utilisateur. KWin ne le permet qu'aux programmes dont le .desktop le demande,
//! et Lucarne n'envoie rien d'autre que ces deux ou trois touches.
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::{self, WlRegistry},
};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput as Fake;

struct St;
delegate_noop!(St: ignore Fake);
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
fn open() -> Option<(EventQueue<St>, Fake)> {
    let c = Connection::connect_to_env().ok()?;
    let (g, q) = registry_queue_init::<St>(&c).ok()?;
    let f = g.bind(&q.handle(), 4..=5, ()).ok()?;
    Some((q, f))
}
/// Le bureau le permet-il ? Sans autorisation, KWin ne montre même pas cette porte.
pub fn ready() -> bool {
    open().is_some()
}
/// La fenêtre a-t-elle repris la main ?
pub fn there(_: &str, active: bool) -> bool {
    active
}
/// Ctrl+V, ou Ctrl+Maj+V. Les touches sont celles du clavier : la même place en AZERTY.
pub fn press(_: &str, shift: bool) -> bool {
    const CTRL: u32 = 29;
    const SHIFT: u32 = 42;
    const V: u32 = 47;
    let Some((mut q, f)) = open() else {
        return false;
    };
    f.authenticate("Lucarne".into(), "Coller la copie choisie".into());
    let keys: &[u32] = if shift { &[CTRL, SHIFT, V] } else { &[CTRL, V] };
    // Relâchées dans l'ordre inverse, et toujours : une touche restée enfoncée bloquerait le clavier.
    let down = keys.iter().map(|k| (*k, 1));
    for (k, on) in down.chain(keys.iter().rev().map(|k| (*k, 0))) {
        f.keyboard_key(k, on)
    }
    q.roundtrip(&mut St).is_ok()
}
