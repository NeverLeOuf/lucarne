//! Hôte Wayland : une surface layer-shell par écran, rendue par EGL, dessinée uniquement
//! quand quelque chose change et cadencée par le compositeur.
use crate::{shell::Shell, state::*};
use egui::{Event, Key, PointerButton, pos2, vec2};
use khronos_egl as egl;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{DataSourceHandler, DragSource},
    },
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, LoopHandle,
            ping::{Ping, make_ping},
        },
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, Proxy, QueueHandle,
            globals::registry_queue_init,
            protocol::{
                wl_data_device::WlDataDevice,
                wl_data_device_manager::DndAction,
                wl_data_source::WlDataSource,
                wl_keyboard::WlKeyboard,
                wl_output::{Transform, WlOutput},
                wl_pointer::WlPointer,
                wl_seat::WlSeat,
                wl_shm::Format,
                wl_surface::WlSurface,
            },
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{
            CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
        },
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};
use std::{
    ffi::c_void,
    sync::Arc,
    time::{Duration, Instant},
};

pub type Egl = egl::DynamicInstance<egl::EGL1_5>;

/// Contexte EGL + peintre egui. `native` : affichage Wayland, ou None pour un rendu hors écran.
pub struct Gfx {
    pub egl: Egl,
    pub dpy: egl::Display,
    pub cfg: egl::Config,
    pub ctx: egl::Context,
}
impl Gfx {
    pub fn new(native: Option<*mut c_void>) -> Result<Gfx, String> {
        let e = |e: egl::Error| format!("EGL : {e}");
        let egl = unsafe { Egl::load_required() }.map_err(|e| format!("EGL : {e}"))?;
        let dpy = match native {
            Some(p) => unsafe { egl.get_platform_display(0x31D8, p, &[egl::ATTRIB_NONE]) },
            None => unsafe {
                egl.get_platform_display(0x31DD, std::ptr::null_mut(), &[egl::ATTRIB_NONE])
            }, // surfaceless Mesa
        }
        .map_err(e)?;
        egl.initialize(dpy).map_err(e)?;
        egl.bind_api(egl::OPENGL_ES_API).map_err(e)?;
        let kind = if native.is_some() {
            egl::WINDOW_BIT
        } else {
            egl::PBUFFER_BIT
        };
        let cfg = egl
            .choose_first_config(
                dpy,
                &[
                    egl::SURFACE_TYPE,
                    kind,
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_ES3_BIT,
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::ALPHA_SIZE,
                    8,
                    egl::NONE,
                ],
            )
            .map_err(e)?
            .ok_or("EGL : aucune configuration")?;
        let ctx = egl
            .create_context(dpy, cfg, None, &[egl::CONTEXT_MAJOR_VERSION, 3, egl::NONE])
            .map_err(e)?;
        Ok(Gfx { egl, dpy, cfg, ctx })
    }
    pub fn painter(&self) -> Result<egui_glow::Painter, String> {
        let gl = unsafe {
            glow::Context::from_loader_function(|s| {
                self.egl
                    .get_proc_address(s)
                    .map_or(std::ptr::null(), |p| p as *const _)
            })
        };
        egui_glow::Painter::new(Arc::new(gl), "", None, true).map_err(|e| e.to_string())
    }
}

type SwapDamage = unsafe extern "C" fn(*mut c_void, *mut c_void, *const i32, i32) -> u32;

use smithay_client_toolkit::reexports::client::Dispatch;
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self as fx_mgr, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::{self as fx_surf, ExtBackgroundEffectSurfaceV1},
};
impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Host {
    fn event(
        h: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        e: fx_mgr::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let fx_mgr::Event::Capabilities { flags } = e {
            let on = flags
                .into_result()
                .is_ok_and(|f| f.contains(fx_mgr::Capability::Blur));
            h.s.get().blur = on;
            h.wake();
        }
    }
}
impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for Host {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectSurfaceV1,
        _: fx_surf::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{self as frac, WpFractionalScaleV1},
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
/// À 125 ou 150 %, le bureau dit l'échelle exacte : on dessine à cette taille, au lieu d'une image double qu'il réduirait en la floutant.
struct Fine {
    scale: WpFractionalScaleV1,
    port: WpViewport,
}
struct On(WlSurface);
impl Dispatch<WpFractionalScaleV1, On> for Host {
    fn event(
        h: &mut Self,
        _: &WpFractionalScaleV1,
        e: frac::Event,
        on: &On,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let frac::Event::PreferredScale { scale } = e {
            h.rescale(&on.0, scale as f32 / 120.0)
        }
    }
}
impl Dispatch<WpFractionalScaleManagerV1, ()> for Host {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: <WpFractionalScaleManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WpViewporter, ()> for Host {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WpViewport, ()> for Host {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
/// Un rectangle arrondi en bandes horizontales : les régions Wayland ne connaissent que des rectangles.
pub(super) fn bands(r: egui::Rect, rad: f32) -> Vec<[i32; 4]> {
    let (l, rt, t, b) = (
        r.left().round() as i32,
        r.right().round() as i32,
        r.top().round() as i32,
        r.bottom().round() as i32,
    );
    let n = (rad.round() as i32).clamp(0, ((b - t) / 2).max(0));
    let mut v = vec![];
    for y in 0..n {
        let d = n as f32 - y as f32 - 0.5;
        let cut = (n as f32 - ((n * n) as f32 - d * d).max(0.0).sqrt()).ceil() as i32;
        if rt - l > 2 * cut {
            v.push([l + cut, t + y, rt - l - 2 * cut, 1]);
            v.push([l + cut, b - 1 - y, rt - l - 2 * cut, 1])
        }
    }
    if b - t > 2 * n && rt > l {
        v.push([l, t + n, rt - l, b - t - 2 * n])
    }
    v
}

/// Après un changement de taille, le tampon déjà réservé peut partir à l'ancienne : sa suite aussi va en entier.
const FRESH: u8 = 3;

/// Réserve le haut de l'écran à la barre toujours visible qui s'y trouve. Une surface ne peut réserver qu'un seul bord, et la barre
/// tient déjà celui du bas : celle-ci, d'un point transparent, ne fait que ça.
struct Strut {
    layer: LayerSurface,
    band: i32,
    out: Option<WlOutput>,
}
/// Mesure la place que les autres barres laissent. Ancrée en bas, la nôtre monte de la hauteur de celle de KDE : à la taille de
/// l'écran, l'encoche en sortirait par le haut. Un point transparent, tendu du haut en bas derrière tout le reste, dit ce qui est libre.
struct Gauge {
    layer: LayerSurface,
    out: Option<WlOutput>,
}
/// Une barre, sur un écran.
struct Bar {
    id: usize,
    on: Option<WlOutput>,  // écran demandé ; None : au choix du compositeur
    out: Option<WlOutput>, // écran où elle se trouve
    fx: Option<ExtBackgroundEffectSurfaceV1>,
    fine: Option<Fine>,
    paste: crate::services::Paste,
    panes: Vec<(egui::Rect, f32)>,
    last: Vec<egui::ClippedPrimitive>, // image précédente
    full: u8,                          // images à envoyer en entier
    window: Option<(wayland_egl::WlEglSurface, egl::Surface)>,
    painter: Option<egui_glow::Painter>,
    layer: LayerSurface,
    ctx: egui::Context,
    shell: Shell,
    events: Vec<Event>,
    mouse: egui::Pos2,
    over: bool, // la souris est dessus
    size: (u32, u32),
    fresh: bool, // la surface n'a pas encore cette taille
    scale: f32,
    dirty: bool,
    waiting: bool,
    drawn: Instant,
    hurry: Instant, // jusque-là, une image en retard n'attend presque pas
    next: Option<Instant>,
    kb: bool,
    above: bool,
    focused: bool,
    region: Vec<egui::Rect>,
    cursor: egui::CursorIcon,
    fixed: bool,
    zoom: f32,
    band: i32,
    strut: Option<Strut>,
    gauge: Option<Gauge>,
    room: Option<u32>, // hauteur libre, notre propre réserve comprise
}
/// Une image flottante épinglée, avec sa propre surface layer-shell.
struct PinWin {
    pin: crate::pin::Pin,
    state: crate::pin::PinState,
    tex: Option<egui::TextureHandle>,
    on: Option<WlOutput>,
    out: Option<WlOutput>,
    fine: Option<Fine>,
    layer: LayerSurface,
    ctx: egui::Context,
    window: Option<(wayland_egl::WlEglSurface, egl::Surface)>,
    painter: Option<egui_glow::Painter>,
    last: Vec<egui::ClippedPrimitive>,
    full: u8,
    events: Vec<Event>,
    mouse: egui::Pos2,
    size: (u32, u32),
    fresh: bool,
    scale: f32,
    dirty: bool,
    waiting: bool,
    drawn: Instant,
    hurry: Instant,
    next: Option<Instant>,
    focused: bool,
    kb: bool,
    region: Option<egui::Rect>,
    cursor: egui::CursorIcon,
}
struct Host {
    bars: Vec<Bar>,
    pins: Vec<PinWin>,
    pins_rev: u64,
    pins_veil: bool,
    count: usize, // barres créées depuis le lancement : leur numéro ne ressert pas
    multi: bool,  // une barre par écran
    sync: Option<Instant>, // quand revoir quelles barres il faut
    drag: usize,  // barre que survole ou a reçu un fichier
    fx: Option<ExtBackgroundEffectManagerV1>,
    fine: Option<(WpFractionalScaleManagerV1, WpViewporter)>,
    swap: Option<SwapDamage>,
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    blank: Option<(Buffer, SlotPool)>, // le point transparent des réserves
    compositor: CompositorState,
    layers: LayerShell,
    dnd: Option<DataDeviceManagerState>,
    data_dev: Option<DataDevice>,
    press: u32, // le dernier clic : Wayland n'accorde un glisser qu'à lui
    lift: Option<(DragSource, Vec<std::path::PathBuf>)>, // ce qu'on emporte d'ici
    lh: LoopHandle<'static, Host>,
    keyboard: Option<WlKeyboard>,
    pointer: Option<ThemedPointer>,
    gfx: Gfx,
    conn: Connection,
    ping: Ping,
    s: S,
    mods: egui::Modifiers,
    start: Instant,
    exit: bool,
}

/// Err si le compositeur ne propose pas layer-shell (GNOME) : l'appelant passe en fenêtre.
pub fn run(s: S) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let conn = Connection::connect_to_env().map_err(|x| e(&x))?;
    let (globals, queue) = registry_queue_init(&conn).map_err(|x| e(&x))?;
    let qh: QueueHandle<Host> = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).map_err(|x| e(&x))?;
    let layers = LayerShell::bind(&globals, &qh).map_err(|x| e(&x))?;
    let shm = Shm::bind(&globals, &qh).map_err(|x| e(&x))?;
    let gfx = Gfx::new(Some(conn.backend().display_ptr() as *mut c_void))?;

    let mut el: EventLoop<Host> = EventLoop::try_new().map_err(|x| e(&x))?;
    let lh = el.handle();
    WaylandSource::new(conn.clone(), queue)
        .insert(lh.clone())
        .map_err(|x| e(&x))?;
    let (ping, src) = make_ping().map_err(|x| e(&x))?;
    lh.insert_source(src, |_, _, h: &mut Host| h.wake())
        .map_err(|x| e(&x))?;
    let p = ping.clone();
    let _ = s.wake.set(Box::new(move || p.ping()));

    let ext = gfx
        .egl
        .query_string(Some(gfx.dpy), egl::EXTENSIONS)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let swap = ["KHR", "EXT"]
        .iter()
        .filter(|k| ext.contains(&format!("EGL_{k}_swap_buffers_with_damage")))
        .find_map(|k| {
            gfx.egl
                .get_proc_address(&format!("eglSwapBuffersWithDamage{k}"))
        })
        .map(|f| unsafe { std::mem::transmute::<extern "system" fn(), SwapDamage>(f) });
    let multi = s.get().cfg.screens;
    let mut h = Host {
        bars: vec![],
        pins: vec![],
        pins_rev: 0,
        pins_veil: false,
        count: 0,
        multi,
        sync: Some(Instant::now()),
        drag: 0,
        fx: globals
            .bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ())
            .ok(),
        swap,
        fine: globals
            .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
            .ok()
            .zip(globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok()),
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        dnd: DataDeviceManagerState::bind(&globals, &qh).ok(),
        shm,
        blank: None,
        compositor,
        layers,
        data_dev: None,
        press: 0,
        lift: None,
        lh,
        keyboard: None,
        pointer: None,
        gfx,
        conn,
        ping,
        s,
        mods: Default::default(),
        start: Instant::now(),
        exit: false,
    };
    // Une panne en route n'est pas un bureau sans layer-shell : pas de repli en fenêtre, on se raccroche
    // (sauf si un arrêt a déjà été demandé par l'utilisateur ou par SIGTERM/SIGINT).
    match turn(&mut h, &mut el, &qh) {
        Err(_) if super::stop_requested() => Ok(()),
        Err(e) if h.bars.iter().any(|b| b.window.is_some()) => super::rejoin(&e),
        r => r,
    }
}
/// Jusqu'à quand attendre l'accord du compositeur pour dessiner. Rien : c'est assez attendu, on dessine sans lui.
fn patience(drawn: Instant, hurry: Instant, now: Instant) -> Option<Instant> {
    let late = drawn + Duration::from_millis(if now < hurry { 50 } else { 500 });
    (late > now).then_some(late)
}
fn turn(h: &mut Host, el: &mut EventLoop<Host>, qh: &QueueHandle<Host>) -> Result<(), String> {
    while !h.exit {
        if h.sync.is_some_and(|t| t <= Instant::now()) {
            h.arrange(qh)
        }
        h.sync_pins(qh);
        let now = Instant::now();
        let t = h
            .bars
            .iter()
            .filter_map(|b| b.next)
            .chain(h.pins.iter().filter_map(|p| p.next))
            .chain(h.sync)
            .min()
            .map(|n| n.saturating_duration_since(now));
        el.dispatch(t, h).map_err(|x| x.to_string())?;
        h.sync_pins(qh);
        let orders = {
            let d = h.s.get();
            (
                !d.cmds.is_empty() || d.edge_hit.iter().any(Option::is_some),
                d.cmds.iter().any(|c| matches!(c, Cmd::Quit)),
            )
        };
        if orders.1 || super::stop_requested() {
            return Ok(());
        }
        for i in 0..h.bars.len() {
            let b = &mut h.bars[i];
            if b.next.is_some_and(|n| n <= Instant::now()) {
                b.next = None;
                b.dirty = true;
            }
            if b.waiting && b.dirty {
                // Écran éteint, barre cachée derrière une application : le compositeur peut ne plus accorder
                // d'image. Un ordre, la souris au bord ou une annonce ne doivent pas attendre pour autant.
                if orders.1 {
                    return Ok(());
                }
                if orders.0 || !b.events.is_empty() {
                    b.hurry = Instant::now() + Duration::from_secs(1)
                }
                match patience(b.drawn, b.hurry, Instant::now()) {
                    None => b.waiting = false,
                    Some(late) => b.next = Some(b.next.map_or(late, |n| n.min(late))),
                }
            }
            if b.dirty && !b.waiting && (b.fresh || b.window.is_some()) {
                b.drawn = Instant::now();
                let had = b.kb;
                h.draw(i, qh)?;
                h.carry(i, qh);
                // Un seul panneau à la fois, tous écrans confondus.
                if h.bars[i].kb && !had {
                    for (_, o) in h.bars.iter_mut().enumerate().filter(|o| o.0 != i) {
                        o.shell.set_open(crate::shell::Open::None);
                        o.dirty = true
                    }
                }
            }
        }
        let mut i = 0;
        while i < h.pins.len() {
            let p = &mut h.pins[i];
            if p.next.is_some_and(|n| n <= Instant::now()) {
                p.next = None;
                p.dirty = true;
            }
            if p.waiting && p.dirty {
                if !p.events.is_empty() {
                    p.hurry = Instant::now() + Duration::from_secs(1);
                }
                match patience(p.drawn, p.hurry, Instant::now()) {
                    None => p.waiting = false,
                    Some(late) => p.next = Some(p.next.map_or(late, |n| n.min(late))),
                }
            }
            if p.dirty && !p.waiting && (p.fresh || p.window.is_some()) {
                p.drawn = Instant::now();
                if h.draw_pin(i, qh)? {
                    let id = h.pins[i].pin.id;
                    h.remove_pin(i);
                    h.s.unpin(id);
                    continue;
                }
            }
            i += 1;
        }
    }
    Ok(())
}

fn place(l: &LayerSurface, fixed: bool, band: i32) {
    l.set_anchor(Anchor::LEFT | Anchor::RIGHT | Anchor::BOTTOM);
    // Hors mode fixe, rien n'est réservé : les fenêtres gardent tout l'écran.
    l.set_exclusive_zone(if fixed { band } else { 0 });
    l.set_keyboard_interactivity(KeyboardInteractivity::None);
}

impl Host {
    /// La pièce demande à emporter des fichiers : le bureau prend la suite, avec la souris.
    fn carry(&mut self, i: usize, qh: &QueueHandle<Host>) {
        let files = std::mem::take(&mut self.s.get().drag.out);
        let (Some(dnd), Some(dev)) = (&self.dnd, &self.data_dev) else {
            return;
        };
        if files.is_empty() || self.lift.is_some() {
            return;
        }
        let mimes = ["text/uri-list", "text/plain;charset=utf-8", "text/plain"];
        let o = dnd.create_drag_and_drop_source(qh, mimes, DndAction::Copy);
        let b = &mut self.bars[i];
        o.start_drag(dev, b.layer.wl_surface(), None, self.press);
        self.lift = Some((o, files));
        // Le bouton sera relâché ailleurs : sans cela, la barre le croirait encore enfoncé.
        b.events.push(Event::PointerButton {
            pos: b.mouse,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: self.mods,
        });
        b.events.push(Event::PointerGone);
        b.dirty = true;
        self.s.get().drag.mine = true
    }
    /// Pendant qu'on emporte un fichier, le bureau ne donne plus la souris : sa place vient du glisser.
    fn hang(&mut self, at: Option<(f64, f64)>) {
        let id = self.drag;
        if let Some(b) = self.bars.iter_mut().find(|b| b.id == id) {
            b.events.push(match at {
                Some((x, y)) => {
                    b.mouse = pos2(x as f32, y as f32) / b.zoom;
                    Event::PointerMoved(b.mouse)
                }
                None => Event::PointerGone,
            });
            b.dirty = true
        }
    }
    /// Lâché quelque part, ou abandonné.
    fn landed(&mut self) {
        self.lift = None;
        self.s.get().drag.mine = false;
        self.wake()
    }
    fn wake(&mut self) {
        for b in &mut self.bars {
            b.events
                .extend(b.paste.take().into_iter().map(Event::Paste));
            b.dirty = true
        }
    }
    fn rescale(&mut self, s: &WlSurface, f: f32) {
        if let Some(b) = self.of(s).filter(|b| f != b.scale && f > 0.0) {
            b.scale = f;
            (b.fresh, b.dirty) = (b.size.0 > 0, true);
            return;
        }
        if let Some(p) = self
            .pins
            .iter_mut()
            .find(|p| p.layer.wl_surface() == s && f != p.scale && f > 0.0)
        {
            p.scale = f;
            (p.fresh, p.dirty) = (p.size.0 > 0, true);
        }
    }
    fn of(&mut self, s: &WlSurface) -> Option<&mut Bar> {
        self.bars.iter_mut().find(|b| b.layer.wl_surface() == s)
    }
    /// Les barres qu'il faut, ni plus ni moins : une par écran, ou une seule.
    fn arrange(&mut self, qh: &QueueHandle<Host>) {
        self.sync = None;
        self.multi = self.s.get().cfg.screens;
        let mut want: Vec<Option<WlOutput>> = vec![];
        if self.multi {
            let mut seen = vec![];
            for o in self.outputs.outputs() {
                let Some(i) = self.outputs.info(&o) else {
                    continue;
                };
                // Deux écrans qui montrent la même image n'ont besoin que d'une barre.
                let at = i.logical_position.zip(i.logical_size);
                if at.is_some() && seen.contains(&at) {
                    continue;
                }
                seen.push(at);
                want.push(Some(o));
            }
        } else {
            want.push(None)
        }
        for i in (0..self.bars.len()).rev() {
            if !want.contains(&self.bars[i].on) {
                self.remove(i)
            }
        }
        for o in want {
            if !self.bars.iter().any(|b| b.on == o) {
                self.add(o, qh)
            }
        }
        self.fit();
        self.name();
    }
    fn add(&mut self, on: Option<WlOutput>, qh: &QueueHandle<Host>) {
        let (fixed, zoom, band) = {
            let d = self.s.get();
            let c = &d.cfg;
            (
                c.mode == Show::Fixed,
                c.zoom(),
                (c.band(true) * c.zoom()) as i32,
            )
        };
        // « dock » : KWin la garde quand on affiche le bureau
        let layer = self.layers.create_layer_surface(
            qh,
            self.compositor.create_surface(qh),
            Layer::Top,
            Some("dock"),
            on.as_ref(),
        );
        place(&layer, fixed, band);
        layer.set_size(0, crate::shell::HEIGHT as u32); // ajustée dès que l'écran est connu
        let fx = self
            .fx
            .as_ref()
            .map(|m| m.get_background_effect(layer.wl_surface(), qh, ()));
        let fine = self.fine.as_ref().map(|(m, v)| {
            let s = layer.wl_surface();
            Fine {
                scale: m.get_fractional_scale(s, qh, On(s.clone())),
                port: v.get_viewport(s, qh, ()),
            }
        });
        layer.commit();
        let ctx = egui::Context::default();
        // Les threads d'images réveillent la boucle ; pendant une frame, repaint_delay suffit.
        let (ping, ui_thread) = (self.ping.clone(), std::thread::current().id());
        ctx.set_request_repaint_callback(move |i| {
            if i.delay.is_zero() && std::thread::current().id() != ui_thread {
                ping.ping()
            }
        });
        self.count += 1;
        let mut shell = Shell::new(&ctx, self.s.clone());
        shell.id = self.count;
        self.bars.push(Bar {
            id: self.count,
            out: on.clone(),
            on,
            fx,
            fine,
            paste: Default::default(),
            panes: vec![],
            last: vec![],
            full: FRESH,
            window: None,
            painter: None,
            layer,
            ctx,
            shell,
            events: vec![],
            mouse: pos2(-1.0, -1.0),
            over: false,
            size: (0, 0),
            fresh: false,
            scale: 1.0,
            dirty: true,
            waiting: false,
            drawn: Instant::now(),
            hurry: Instant::now(),
            next: None,
            kb: false,
            above: false,
            focused: false,
            region: vec![],
            cursor: Default::default(),
            fixed,
            zoom,
            band,
            strut: None,
            gauge: None,
            room: None,
        });
    }
    fn remove(&mut self, i: usize) {
        let mut b = self.bars.remove(i);
        if let Some(fx) = b.fx.take() {
            fx.destroy()
        }
        if let Some(f) = b.fine.take() {
            f.scale.destroy();
            f.port.destroy()
        }
        if let Some((_win, es)) = b.window.take() {
            destroy_egl(&self.gfx, b.painter.take(), es);
        }
    }
    /// Aligne les surfaces épinglées sur l'état partagé, et réveille si le voile change.
    fn sync_pins(&mut self, qh: &QueueHandle<Host>) {
        let (rev, veil, wanted) = {
            let d = self.s.get();
            (d.pins_rev, d.veiled(), d.pins.clone())
        };
        if veil != self.pins_veil {
            self.pins_veil = veil;
            for p in &mut self.pins {
                p.dirty = true;
            }
        }
        if rev == self.pins_rev && self.pins.len() == wanted.len() {
            return;
        }
        self.pins_rev = rev;
        for i in (0..self.pins.len()).rev() {
            if !wanted.iter().any(|w| w.id == self.pins[i].pin.id) {
                self.remove_pin(i);
            }
        }
        if self.outputs.outputs().next().is_none() {
            return;
        }
        for (idx, pin) in wanted.into_iter().enumerate() {
            if !self.pins.iter().any(|p| p.pin.id == pin.id) {
                self.add_pin(pin, idx, None, qh);
            }
        }
    }
    fn add_pin(
        &mut self,
        pin: crate::pin::Pin,
        index: usize,
        preferred: Option<WlOutput>,
        qh: &QueueHandle<Host>,
    ) {
        let named = (!pin.on.is_empty())
            .then(|| {
                self.outputs.outputs().find(|o| {
                    self.outputs.info(o).and_then(|i| i.name).as_deref() == Some(pin.on.as_str())
                })
            })
            .flatten();
        let on = preferred
            .or(named)
            .or_else(|| self.bars.get(self.lead()).and_then(|b| b.out.clone()))
            .or_else(|| self.outputs.outputs().next());
        let layer = self.layers.create_layer_surface(
            qh,
            self.compositor.create_surface(qh),
            Layer::Top,
            Some("lucarne-pin"),
            on.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        // −1 : toute la dalle, comme la barre dépliée. À 0, l'encoche fixe décale l'image sous sa bande.
        layer.set_exclusive_zone(-1);
        // Aucun focus au démarrage : le clavier n'est demandé qu'après un clic sur l'image.
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        if let Ok(r) = Region::new(&self.compositor) {
            layer.wl_surface().set_input_region(Some(r.wl_region()));
        }
        let fine = self.fine.as_ref().map(|(m, v)| {
            let s = layer.wl_surface();
            Fine {
                scale: m.get_fractional_scale(s, qh, On(s.clone())),
                port: v.get_viewport(s, qh, ()),
            }
        });
        layer.commit();
        let ctx = egui::Context::default();
        crate::fonts::wear(&ctx);
        let (ping, ui_thread) = (self.ping.clone(), std::thread::current().id());
        ctx.set_request_repaint_callback(move |i| {
            if i.delay.is_zero() && std::thread::current().id() != ui_thread {
                ping.ping()
            }
        });
        self.pins.push(PinWin {
            pin,
            state: crate::pin::PinState::new(index),
            tex: None,
            on,
            out: None,
            fine,
            layer,
            ctx,
            window: None,
            painter: None,
            last: vec![],
            full: FRESH,
            events: vec![],
            mouse: pos2(-1.0, -1.0),
            size: (0, 0),
            fresh: false,
            scale: 1.0,
            dirty: true,
            waiting: false,
            drawn: Instant::now(),
            hurry: Instant::now(),
            next: None,
            focused: false,
            kb: false,
            region: None,
            cursor: Default::default(),
        });
    }
    fn remove_pin(&mut self, i: usize) {
        let mut p = self.pins.remove(i);
        p.tex = None;
        if let Some(f) = p.fine.take() {
            f.scale.destroy();
            f.port.destroy();
        }
        if let Some((_win, es)) = p.window.take() {
            destroy_egl(&self.gfx, p.painter.take(), es);
        }
    }
    fn draw_pin(&mut self, i: usize, qh: &QueueHandle<Host>) -> Result<bool, String> {
        // Relâcher le verrou avant `theme`, qui relit l'état partagé.
        let (veil, still) = {
            let d = self.s.get();
            (d.veiled(), d.still)
        };
        let theme = crate::tools::theme(&self.s);
        crate::ui::set_pace(crate::config::Config::pace(still));
        let p = &mut self.pins[i];
        if p.fresh {
            p.fresh = false;
            p.full = FRESH;
            resize_egl(
                &self.gfx,
                &p.layer,
                &p.fine,
                p.size,
                p.scale,
                &mut p.window,
                &mut p.painter,
            )?;
        }
        p.dirty = false;
        let px = px_of(p.size, p.scale);
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(p.size.0 as f32, p.size.1 as f32),
            )),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut p.events),
            focused: p.focused,
            max_texture_side: p.painter.as_ref().map(|x| x.max_texture_side()),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(p.scale);
        let ctx = p.ctx.clone();
        let mut pin_out = crate::pin::PinOut {
            rect: egui::Rect::ZERO,
            close: false,
        };
        let mut out = ctx.run_ui(raw, |ui| {
            pin_out = crate::pin::draw_pin(ui, &p.pin, &mut p.state, &mut p.tex, &theme, veil);
        });
        if pin_out.close {
            return Ok(true);
        }
        if out.platform_output.cursor_icon != p.cursor {
            p.cursor = out.platform_output.cursor_icon;
            set_cursor(&self.pointer, &self.conn, p.cursor);
        }
        let mut told = false;
        if p.region != Some(pin_out.rect)
            && let Ok(r) = Region::new(&self.compositor)
        {
            for [x, y, w, h] in bands(pin_out.rect, crate::pin::RADIUS) {
                r.add(x, y, w, h);
            }
            p.layer.wl_surface().set_input_region(Some(r.wl_region()));
            p.region = Some(pin_out.rect);
            told = true;
        }
        let delay = out
            .viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
        p.next = Instant::now()
            .checked_add(delay)
            .filter(|_| delay < Duration::from_secs(3600));
        if delay.is_zero() {
            p.dirty = true;
            p.next = None;
        }
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let now = super::damage::damage(&p.last, &prims, &out.textures_delta);
        if p.full == 0 && now.is_empty() && out.textures_delta.is_empty() {
            if told {
                p.layer.commit();
            }
            if std::mem::take(&mut p.dirty) {
                p.next = Some(Instant::now() + Duration::from_millis(8));
            }
            return Ok(false);
        }
        let Some((_, es)) = p.window.as_ref() else {
            return Ok(false);
        };
        let Some(painter) = p.painter.as_mut() else {
            return Ok(false);
        };
        paint_egl(
            &self.gfx,
            self.swap,
            qh,
            &p.layer,
            p.fine.is_none(),
            *es,
            painter,
            px,
            p.scale,
            p.scale,
            out.pixels_per_point,
            &prims,
            &mut out.textures_delta,
            &now,
            &mut p.full,
            &mut p.waiting,
            &mut p.dirty,
        )?;
        p.last = prims;
        Ok(false)
    }
    /// Chaque barre connaît le nom de son écran ; KWin aussi, pour n'y surveiller que ceux-là.
    fn name(&mut self) {
        for b in &mut self.bars {
            b.shell.screen = b
                .out
                .as_ref()
                .and_then(|o| self.outputs.info(o)?.name)
                .unwrap_or_default();
            b.dirty = true
        }
        let v: Vec<String> = self
            .bars
            .iter()
            .map(|b| b.shell.screen.clone())
            .filter(|n| !n.is_empty())
            .collect();
        let mut d = self.s.get();
        if d.screens != v {
            d.screens = v;
            drop(d);
            self.s.poke()
        }
    }
    /// Barre à qui s'adressent un raccourci, un fichier déposé, une annonce : une seule à la fois.
    fn lead(&self) -> usize {
        let d = self.s.get();
        if (d.drag.over
            || d.drag.due.is_some()
            || !d.drag.files.is_empty()
            || d.drag.text.is_some())
            && let Some(i) = self.bars.iter().position(|b| b.id == self.drag)
        {
            return i;
        }
        let act = d.windows.iter().find(|w| w.active).map(|w| &w.out);
        self.bars
            .iter()
            .position(|b| b.kb)
            .or_else(|| self.bars.iter().position(|b| b.over))
            .or_else(|| {
                self.bars
                    .iter()
                    .position(|b| !b.shell.screen.is_empty() && Some(&b.shell.screen) == act)
            })
            .unwrap_or(0)
    }
    fn draw(&mut self, i: usize, qh: &QueueHandle<Host>) -> Result<(), String> {
        let lead = self.lead() == i;
        if self.multi != self.s.get().cfg.screens {
            self.sync = Some(Instant::now())
        }
        let b = &mut self.bars[i];
        b.shell.lead = lead;
        if b.fresh {
            b.resize(&self.gfx)?
        }
        let z = self.s.get().cfg.zoom();
        let band = (self.s.get().cfg.band(true) * z) as i32;
        if (z, band) != (b.zoom, b.band) {
            (b.zoom, b.band) = (z, band);
            b.region.clear();
            b.full = FRESH;
            place(&b.layer, b.fixed, band);
            b.kb = false;
        }
        b.dirty = false;
        // Agrandir l'interface revient à dessiner moins de points, plus gros : le texte reste net.
        let scale = b.scale * z;
        let px = b.px();
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(b.size.0 as f32, b.size.1 as f32) / z,
            )),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut b.events),
            focused: b.focused,
            max_texture_side: b.painter.as_ref().map(|p| p.max_texture_side()),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(scale);
        let ctx = b.ctx.clone();
        let mut out = ctx.run_ui(raw, |ui| b.shell.ui(ui));
        for c in out.platform_output.commands.drain(..) {
            if let egui::OutputCommand::CopyText(t) = c {
                self.s.act(Action::Copy(t))
            }
        }
        if out.platform_output.cursor_icon != b.cursor {
            b.cursor = out.platform_output.cursor_icon;
            set_cursor(&self.pointer, &self.conn, b.cursor);
        }
        // Clavier exclusif seulement quand un champ en a besoin.
        let mut told = false;
        // La place réservée suit l'image qui vient d'être décidée, pas la précédente : les fenêtres bougent avec le réglage.
        let (fixed, top) = b.shell.reserves();
        if fixed != b.fixed {
            b.fixed = fixed;
            b.layer.set_exclusive_zone(if fixed { band } else { 0 });
            told = true;
        }
        let top = top.then(|| ((self.s.get().cfg.band(false) * z) as i32, b.out.clone()));
        if b.strut.as_ref().map(|s| (s.band, s.out.clone())) != top {
            match (&mut b.strut, top) {
                (Some(s), Some((band, out))) if s.out == out => {
                    s.band = band;
                    s.layer.set_exclusive_zone(band);
                    s.layer.commit()
                }
                (s, Some((band, out))) => {
                    let layer = self.layers.create_layer_surface(
                        qh,
                        self.compositor.create_surface(qh),
                        Layer::Top,
                        Some("dock"),
                        out.as_ref(),
                    );
                    layer.set_anchor(Anchor::TOP);
                    layer.set_size(1, 1);
                    layer.set_exclusive_zone(band);
                    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                    if let Ok(r) = Region::new(&self.compositor) {
                        layer.wl_surface().set_input_region(Some(r.wl_region()))
                    }
                    layer.commit();
                    *s = Some(Strut { layer, band, out })
                }
                (s, None) => *s = None,
            }
        }
        if b.out.is_some() && b.gauge.as_ref().is_none_or(|g| g.out != b.out) {
            let layer = self.layers.create_layer_surface(
                qh,
                self.compositor.create_surface(qh),
                Layer::Background,
                Some("dock"),
                b.out.as_ref(),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT);
            layer.set_size(1, 0);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            if let Ok(r) = Region::new(&self.compositor) {
                layer.wl_surface().set_input_region(Some(r.wl_region()))
            }
            layer.commit();
            b.gauge = Some(Gauge {
                layer,
                out: b.out.clone(),
            });
            b.room = None
        }
        let kb = b.shell.keyboard();
        // Un panneau appelé au clavier passe aussi devant une application en plein écran ; le volume qu'on règle aussi.
        let above = kb || b.shell.above();
        if above != b.above {
            b.above = above;
            told = true;
            b.layer
                .set_layer(if above { Layer::Overlay } else { Layer::Top })
        }
        if kb != b.kb {
            b.kb = kb;
            told = true;
            b.layer.set_keyboard_interactivity(if kb {
                KeyboardInteractivity::Exclusive
            } else {
                KeyboardInteractivity::None
            });
        }
        let region = b.shell.regions();
        if region != b.region
            && let Ok(r) = Region::new(&self.compositor)
        {
            for q in region.iter().map(|q| *q * z) {
                r.add(
                    q.left().floor() as i32,
                    q.top().floor() as i32,
                    q.width().ceil() as i32 + 1,
                    q.height().ceil() as i32 + 1,
                );
            }
            b.layer.wl_surface().set_input_region(Some(r.wl_region()));
            b.region = region;
            told = true;
        }
        // Le flou suit les vitres au pixel près, sans déborder de leurs coins.
        if b.shell.panes != b.panes
            && let Some(fx) = &b.fx
            && let Ok(r) = Region::new(&self.compositor)
        {
            b.panes = b.shell.panes.clone();
            told = true;
            for [x, y, w, h] in b
                .panes
                .iter()
                .flat_map(|(q, rad)| bands((*q * z).shrink(1.0), rad * z - 1.0))
            {
                r.add(x, y, w, h)
            }
            fx.set_blur_region((!b.panes.is_empty()).then(|| r.wl_region()));
        }
        let delay = out
            .viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
        b.next = Instant::now()
            .checked_add(delay)
            .filter(|_| delay < Duration::from_secs(3600));
        if delay.is_zero() {
            b.dirty = true;
            b.next = None;
        }
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let now = super::damage::damage(&b.last, &prims, &out.textures_delta);
        if b.shell.quit {
            self.exit = true
        }
        if b.full == 0 && now.is_empty() && out.textures_delta.is_empty() {
            // Même image : la carte graphique et le compositeur restent au repos.
            if told {
                b.layer.commit()
            }
            // Une animation qui n'a encore rien montré : sans image rendue, c'est à nous de la cadencer.
            if std::mem::take(&mut b.dirty) {
                b.next = Some(Instant::now() + Duration::from_millis(8))
            }
            return Ok(());
        }
        let Some((_, es)) = b.window.as_ref() else {
            return Ok(());
        };
        let Some(p) = b.painter.as_mut() else {
            return Ok(());
        };
        paint_egl(
            &self.gfx,
            self.swap,
            qh,
            &b.layer,
            b.fine.is_none(),
            *es,
            p,
            px,
            b.scale,
            scale,
            out.pixels_per_point,
            &prims,
            &mut out.textures_delta,
            &now,
            &mut b.full,
            &mut b.waiting,
            &mut b.dirty,
        )?;
        b.last = prims;
        Ok(())
    }
    /// Une réserve ne compte qu'une fois affichée : il lui faut une image, même vide.
    fn fill(&mut self, l: &LayerSurface) {
        if self.blank.is_none() {
            self.blank = SlotPool::new(64, &self.shm).ok().and_then(|mut p| {
                let (b, px) = p.create_buffer(1, 1, 4, Format::Argb8888).ok()?;
                px.fill(0);
                Some((b, p))
            })
        }
        if let Some((b, _)) = &self.blank {
            l.wl_surface().attach(Some(b.wl_buffer()), 0, 0);
            l.wl_surface().damage_buffer(0, 0, 1, 1);
            l.commit()
        }
    }
    /// Toute la hauteur de l'écran, pour qu'un clic n'importe où referme un panneau.
    fn fit(&mut self) {
        let high = |o: &WlOutput| Some(self.outputs.info(o)?.logical_size?.1);
        // Tant que la barre n'est sur aucun écran, le plus haut de tous.
        let most = self.outputs.outputs().filter_map(|o| high(&o)).max();
        for b in &self.bars {
            let h = b.out.as_ref().and_then(high).or(most).unwrap_or(0);
            let h = b.room.map_or(h, |r| h.min(r as i32));
            if h >= 480 && h as u32 != b.size.1 {
                b.layer.set_size(0, h as u32);
                b.layer.commit()
            }
        }
    }
    fn key(&mut self, e: KeyEvent, pressed: bool, repeat: bool) {
        let (mods, ctrl) = (self.mods, self.mods.ctrl);
        let k = match e.keysym {
            Keysym::Return | Keysym::KP_Enter => Some(Key::Enter),
            Keysym::Escape => Some(Key::Escape),
            Keysym::Tab | Keysym::ISO_Left_Tab => Some(Key::Tab),
            Keysym::BackSpace => Some(Key::Backspace),
            Keysym::Delete => Some(Key::Delete),
            Keysym::Home => Some(Key::Home),
            Keysym::End => Some(Key::End),
            Keysym::Page_Up => Some(Key::PageUp),
            Keysym::Page_Down => Some(Key::PageDown),
            Keysym::Left => Some(Key::ArrowLeft),
            Keysym::Right => Some(Key::ArrowRight),
            Keysym::Up => Some(Key::ArrowUp),
            Keysym::Down => Some(Key::ArrowDown),
            Keysym::space => Some(Key::Space),
            k => k
                .key_char()
                .and_then(|c| Key::from_name(&c.to_uppercase().to_string())),
        };
        // Alt + rangée des chiffres : la touche compte, pas le caractère (« & é \" » en AZERTY).
        const ROW: [Key; 9] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        let k = if mods.alt && (2..=10).contains(&e.raw_code) {
            Some(ROW[e.raw_code as usize - 2])
        } else {
            k
        };
        if let Some(p) = self.pins.iter_mut().find(|p| p.focused) {
            if let Some(key) = k {
                p.events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat,
                    modifiers: mods,
                });
                p.dirty = true;
            }
            return;
        }
        let Some(b) = self.bars.iter_mut().find(|b| b.focused) else {
            return;
        };
        if pressed && ctrl {
            match k {
                Some(Key::C) => b.events.push(Event::Copy),
                Some(Key::X) => b.events.push(Event::Cut),
                Some(Key::V) => {
                    let ping = self.ping.clone();
                    b.paste.ask(move || ping.ping())
                }
                _ => {}
            }
        }
        if let Some(key) = k {
            b.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers: mods,
            });
        }
        if pressed
            && !ctrl
            && !mods.alt
            && let Some(t) = e.utf8.filter(|t| !t.chars().any(char::is_control))
        {
            b.events.push(Event::Text(t));
        }
        b.dirty = true;
    }
}
fn px_of(size: (u32, u32), scale: f32) -> [u32; 2] {
    [size.0, size.1].map(|n| ((n as f32 * scale).round() as u32).max(1))
}
fn destroy_egl(gfx: &Gfx, painter: Option<egui_glow::Painter>, es: egl::Surface) {
    let _ = gfx
        .egl
        .make_current(gfx.dpy, Some(es), Some(es), Some(gfx.ctx));
    if let Some(mut p) = painter {
        p.destroy();
    }
    let _ = gfx.egl.make_current(gfx.dpy, None, None, None);
    let _ = gfx.egl.destroy_surface(gfx.dpy, es);
}
fn resize_egl(
    gfx: &Gfx,
    layer: &LayerSurface,
    fine: &Option<Fine>,
    size: (u32, u32),
    scale: f32,
    window: &mut Option<(wayland_egl::WlEglSurface, egl::Surface)>,
    painter: &mut Option<egui_glow::Painter>,
) -> Result<(), String> {
    let [w, h] = px_of(size, scale).map(|n| n as i32);
    if let Some(f) = fine {
        f.port.set_destination(size.0 as i32, size.1 as i32);
    }
    if let Some((win, _)) = window {
        win.resize(w, h, 0, 0);
        return Ok(());
    }
    let win =
        wayland_egl::WlEglSurface::new(layer.wl_surface().id(), w, h).map_err(|e| e.to_string())?;
    let s = unsafe {
        gfx.egl
            .create_window_surface(gfx.dpy, gfx.cfg, win.ptr() as *mut c_void, None)
    }
    .map_err(|e| e.to_string())?;
    gfx.egl
        .make_current(gfx.dpy, Some(s), Some(s), Some(gfx.ctx))
        .map_err(|e| e.to_string())?;
    let _ = gfx.egl.swap_interval(gfx.dpy, 0);
    let p = match gfx.painter() {
        Ok(p) => p,
        Err(e) => {
            let _ = gfx.egl.make_current(gfx.dpy, None, None, None);
            let _ = gfx.egl.destroy_surface(gfx.dpy, s);
            return Err(e);
        }
    };
    *painter = Some(p);
    *window = Some((win, s));
    Ok(())
}
#[allow(clippy::too_many_arguments)]
fn paint_egl(
    gfx: &Gfx,
    swap: Option<SwapDamage>,
    qh: &QueueHandle<Host>,
    layer: &LayerSurface,
    set_buf_scale: bool,
    es: egl::Surface,
    painter: &mut egui_glow::Painter,
    px: [u32; 2],
    buf_scale: f32,
    damage_scale: f32,
    ppp: f32,
    prims: &[egui::ClippedPrimitive],
    delta: &mut egui::TexturesDelta,
    now: &[egui::Rect],
    full: &mut u8,
    waiting: &mut bool,
    dirty: &mut bool,
) -> Result<(), String> {
    gfx.egl
        .make_current(gfx.dpy, Some(es), Some(es), Some(gfx.ctx))
        .map_err(|e| format!("EGL : {e}"))?;
    painter.clear(px, [0.0; 4]);
    painter.paint_and_update_textures(px, ppp, prims, delta);
    let surf = layer.wl_surface();
    if set_buf_scale {
        surf.set_buffer_scale(buf_scale as i32);
    }
    surf.frame(qh, FrameCallbackData(surf.clone()));
    *waiting = true;
    let fast = *full == 0
        && swap.is_some_and(|f| {
            let (w, h) = (px[0] as f32, px[1] as f32);
            let mut v: Vec<i32> = vec![];
            for r in now {
                let r = (*r * damage_scale)
                    .expand(1.0)
                    .intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h)));
                if r.width() < 1.0 || r.height() < 1.0 {
                    continue;
                }
                let (a, b) = (r.left().floor() as i32, (h - r.bottom()).floor() as i32);
                v.extend([
                    a,
                    b,
                    r.right().ceil() as i32 - a,
                    (h - r.top()).ceil() as i32 - b,
                ]);
            }
            if v.is_empty() {
                v.extend([0, 0, 1, 1]);
            }
            unsafe {
                f(
                    gfx.dpy.as_ptr(),
                    es.as_ptr(),
                    v.as_ptr(),
                    v.len() as i32 / 4,
                ) != 0
            }
        });
    if !fast {
        gfx.egl
            .swap_buffers(gfx.dpy, es)
            .map_err(|e| format!("EGL : {e}"))?;
    }
    *full = full.saturating_sub(1);
    if *full > 0 {
        *dirty = true;
    }
    Ok(())
}
impl Bar {
    /// Taille de l'image en vrais points. Le protocole veut l'arrondi au plus proche.
    fn px(&self) -> [u32; 2] {
        px_of(self.size, self.scale)
    }
    /// Au moment de dessiner, quand la taille est arrêtée : l'écran en annonce souvent plusieurs d'affilée.
    fn resize(&mut self, gfx: &Gfx) -> Result<(), String> {
        self.fresh = false;
        self.full = FRESH;
        resize_egl(
            gfx,
            &self.layer,
            &self.fine,
            self.size,
            self.scale,
            &mut self.window,
            &mut self.painter,
        )
    }
}
fn set_cursor(p: &Option<ThemedPointer>, conn: &Connection, c: egui::CursorIcon) {
    use egui::CursorIcon as C;
    let i = match c {
        C::PointingHand => CursorIcon::Pointer,
        C::Text => CursorIcon::Text,
        C::Grab => CursorIcon::Grab,
        C::Grabbing => CursorIcon::Grabbing,
        C::ResizeHorizontal => CursorIcon::EwResize,
        _ => CursorIcon::Default,
    };
    if let Some(p) = p {
        let _ = p.set_cursor(conn, i);
    }
}

impl CompositorHandler for Host {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        s: &WlSurface,
        f: i32,
    ) {
        // L'échelle exacte, quand le bureau la donne, passe avant l'arrondie.
        if self.fine.is_none() {
            self.rescale(s, f as f32)
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, s: &WlSurface, _: u32) {
        if let Some(b) = self.of(s) {
            b.waiting = false;
        } else if let Some(p) = self.pins.iter_mut().find(|p| p.layer.wl_surface() == s) {
            p.waiting = false;
        }
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        s: &WlSurface,
        o: &WlOutput,
    ) {
        if let Some(b) = self.of(s) {
            b.out = Some(o.clone());
            self.fit();
            self.name();
        } else if let Some(p) = self.pins.iter_mut().find(|p| p.layer.wl_surface() == s) {
            p.out = Some(o.clone());
        }
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}
impl OutputHandler for Host {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.sync = Some(Instant::now())
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.sync = Some(Instant::now())
    }
    fn output_destroyed(&mut self, _: &Connection, qh: &QueueHandle<Self>, o: WlOutput) {
        for b in &mut self.bars {
            if b.out.as_ref() == Some(&o) {
                b.out = None
            }
        }
        if let Some(i) = self.bars.iter().position(|b| b.on.as_ref() == Some(&o)) {
            self.remove(i)
        }
        let next_out = self.outputs.outputs().find(|x| x != &o);
        for i in (0..self.pins.len()).rev() {
            let hit = self.pins[i].on.as_ref() == Some(&o) || self.pins[i].out.as_ref() == Some(&o);
            if hit {
                let pin = self.pins[i].pin.clone();
                self.remove_pin(i);
                if let Some(target) = next_out.clone() {
                    self.add_pin(pin, i, Some(target), qh);
                }
            }
        }
        self.sync = Some(Instant::now());
    }
}
impl LayerShellHandler for Host {
    /// L'écran est parti, ou le compositeur ne veut plus de cette barre : elle revient dès qu'elle a où se poser.
    fn closed(&mut self, _: &Connection, qh: &QueueHandle<Self>, l: &LayerSurface) {
        if let Some(i) = self.bars.iter().position(|b| &b.layer == l) {
            self.remove(i)
        }
        if let Some(i) = self.pins.iter().position(|p| &p.layer == l) {
            let pin = self.pins[i].pin.clone();
            let other = self
                .outputs
                .outputs()
                .find(|x| Some(x) != self.pins[i].on.as_ref());
            self.remove_pin(i);
            if let Some(target) = other {
                self.add_pin(pin, i, Some(target), qh);
            }
        }
        for b in &mut self.bars {
            if b.strut.as_ref().is_some_and(|s| &s.layer == l) {
                (b.strut, b.dirty) = (None, true)
            }
            if b.gauge.as_ref().is_some_and(|g| &g.layer == l) {
                (b.gauge, b.room, b.dirty) = (None, None, true)
            }
        }
        if self.outputs.outputs().next().is_some() {
            self.sync = Some(Instant::now() + Duration::from_millis(500))
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        l: &LayerSurface,
        c: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(p) = self.pins.iter_mut().find(|p| &p.layer == l) {
            let n = (c.new_size.0.max(80), c.new_size.1.max(80));
            if n != p.size || p.window.is_none() {
                p.size = n;
                (p.fresh, p.dirty) = (true, true);
            }
            return;
        }
        let Some(b) = self.bars.iter_mut().find(|b| &b.layer == l) else {
            self.fill(l);
            if let Some(b) = self
                .bars
                .iter_mut()
                .find(|b| b.gauge.as_ref().is_some_and(|g| &g.layer == l))
            {
                let own = if b.fixed { b.band } else { 0 } + b.strut.as_ref().map_or(0, |s| s.band);
                b.room = Some(c.new_size.1 + own.max(0) as u32);
                self.fit()
            }
            return;
        };
        let n = (
            c.new_size.0.max(320),
            if c.new_size.1 == 0 {
                crate::shell::HEIGHT as u32
            } else {
                c.new_size.1
            },
        );
        if n != b.size || b.window.is_none() {
            b.size = n;
            (b.fresh, b.dirty) = (true, true);
        }
    }
}
impl SeatHandler for Host {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        c: Capability,
    ) {
        if self.data_dev.is_none() {
            self.data_dev = self.dnd.as_ref().map(|d| d.get_data_device(qh, &seat))
        }
        if c == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self
                .seats
                .get_keyboard_with_repeat(
                    qh,
                    &seat,
                    None,
                    self.lh.clone(),
                    Box::new(|h: &mut Host, _, e| h.key(e, true, true)),
                )
                .ok();
        }
        if c == Capability::Pointer && self.pointer.is_none() {
            let surf = self.compositor.create_surface(qh);
            self.pointer = self
                .seats
                .get_pointer_with_theme::<_, ()>(
                    qh,
                    &seat,
                    self.shm.wl_shm(),
                    surf,
                    ThemeSpec::default(),
                )
                .ok();
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        c: Capability,
    ) {
        if c == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            k.release()
        }
        if c == Capability::Pointer {
            // Souris débranchée : aucun « Leave » ne suivra.
            self.pointer = None;
            for b in &mut self.bars {
                b.over = false;
                b.events.push(Event::PointerGone);
                b.dirty = true
            }
            for p in &mut self.pins {
                p.events.push(Event::PointerGone);
                p.dirty = true;
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}
impl KeyboardHandler for Host {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        s: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        if let Some(b) = self.of(s) {
            b.focused = true;
            b.events.push(Event::WindowFocused(true));
            b.dirty = true;
        } else if let Some(p) = self.pins.iter_mut().find(|p| p.layer.wl_surface() == s) {
            p.focused = true;
            p.events.push(Event::WindowFocused(true));
            p.dirty = true;
        }
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        s: &WlSurface,
        _: u32,
    ) {
        self.mods = Default::default();
        if let Some(b) = self.of(s) {
            b.focused = false;
            // Le relâchement ne nous parviendra pas.
            b.events.push(Event::ModifiersChanged(Default::default()));
            b.events.push(Event::WindowFocused(false));
            b.dirty = true;
        } else if let Some(p) = self.pins.iter_mut().find(|p| p.layer.wl_surface() == s) {
            p.focused = false;
            p.kb = false;
            p.layer
                .set_keyboard_interactivity(KeyboardInteractivity::None);
            p.layer.commit();
            p.events.push(Event::ModifiersChanged(Default::default()));
            p.events.push(Event::WindowFocused(false));
            p.dirty = true;
        }
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        e: KeyEvent,
    ) {
        self.key(e, true, false)
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    } // géré par calloop
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        e: KeyEvent,
    ) {
        self.key(e, false, false)
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        m: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.mods = egui::Modifiers {
            alt: m.alt,
            ctrl: m.ctrl,
            shift: m.shift,
            mac_cmd: false,
            command: m.ctrl,
        };
        let mods = self.mods;
        for b in self.bars.iter_mut().filter(|b| b.focused) {
            b.events.push(Event::ModifiersChanged(mods));
            b.dirty = true;
        }
        for p in self.pins.iter_mut().filter(|p| p.focused) {
            p.events.push(Event::ModifiersChanged(mods));
            p.dirty = true;
        }
    }
}
impl PointerHandler for Host {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        ev: &[PointerEvent],
    ) {
        for e in ev {
            let (events, mouse, over, cursor, zoom, ask_kb) = if let Some(b) = self
                .bars
                .iter_mut()
                .find(|b| b.layer.wl_surface() == &e.surface)
            {
                b.dirty = true;
                (
                    &mut b.events,
                    &mut b.mouse,
                    Some(&mut b.over),
                    b.cursor,
                    b.zoom,
                    None,
                )
            } else if let Some(p) = self
                .pins
                .iter_mut()
                .find(|p| p.layer.wl_surface() == &e.surface)
            {
                p.dirty = true;
                let close = crate::pin::close_rect(p.state.rect);
                (
                    &mut p.events,
                    &mut p.mouse,
                    None,
                    p.cursor,
                    1.0,
                    Some((&mut p.kb, &p.layer, close)),
                )
            } else {
                continue;
            };
            *mouse = pos2(e.position.0 as f32, e.position.1 as f32) / zoom;
            let modifiers = self.mods;
            if let PointerEventKind::Press { serial, button, .. } = &e.kind {
                self.press = *serial;
                // Le clavier n'est demandé qu'après un clic gauche sur l'image, jamais sur la croix.
                if *button == 0x110
                    && let Some((kb, layer, close)) = ask_kb
                    && !*kb
                    && !close.contains(*mouse)
                {
                    *kb = true;
                    layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
                    layer.commit();
                }
            }
            match &e.kind {
                PointerEventKind::Enter { .. } => {
                    events.push(Event::PointerMoved(*mouse));
                    if let Some(o) = over {
                        *o = true;
                    }
                    set_cursor(&self.pointer, &self.conn, cursor);
                }
                PointerEventKind::Motion { .. } => events.push(Event::PointerMoved(*mouse)),
                PointerEventKind::Leave { .. } => {
                    if let Some(o) = over {
                        *o = false;
                    }
                    events.push(Event::PointerGone);
                }
                k @ (PointerEventKind::Press { button, .. }
                | PointerEventKind::Release { button, .. }) => {
                    let button = match button {
                        0x110 => PointerButton::Primary,
                        0x111 => PointerButton::Secondary,
                        0x112 => PointerButton::Middle,
                        _ => continue,
                    };
                    events.push(Event::PointerButton {
                        pos: *mouse,
                        button,
                        pressed: matches!(k, PointerEventKind::Press { .. }),
                        modifiers,
                    });
                }
                PointerEventKind::Axis {
                    horizontal,
                    vertical,
                    ..
                } => {
                    let f = |a: &smithay_client_toolkit::seat::pointer::AxisScroll| {
                        if a.value120 != 0 {
                            a.value120 as f32 / 120.0 * 50.0
                        } else {
                            a.absolute as f32
                        }
                    };
                    events.push(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: -vec2(f(horizontal), f(vertical)),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers,
                    });
                }
            }
        }
    }
}

impl DataDeviceHandler for Host {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataDevice,
        x: f64,
        y: f64,
        s: &WlSurface,
    ) {
        let Some((id, zoom)) = self.of(s).map(|b| (b.id, b.zoom)) else {
            return;
        };
        // Le nôtre : le reposer sur la barre ne fait rien, mais le panneau survolé reste ouvert.
        if self.lift.is_some() {
            self.drag = id;
            self.hang(Some((x, y)));
            return;
        }
        self.drag = id;
        let Some(o) = self.data_dev.as_ref().and_then(|d| d.data().drag_offer()) else {
            return;
        };
        if let Some((kind, mime)) =
            o.with_mime_types(|m| Some((super::drag::kind(m)?, super::drag::best(m)?.to_owned())))
        {
            o.accept_mime_type(o.serial, Some(mime));
            o.set_actions(DndAction::Copy, DndAction::Copy);
            {
                let mut d = self.s.get();
                (d.drag.over, d.drag.kind, d.drag.pos) =
                    (true, kind, Some(pos2(x as f32, y as f32) / zoom));
            }
            self.wake();
        }
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        if self.lift.is_some() {
            return self.hang(None);
        }
        {
            let mut d = self.s.get();
            (d.drag.over, d.drag.pos) = (false, None);
        }
        self.wake();
    }
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, x: f64, y: f64) {
        if self.lift.is_some() {
            return self.hang(Some((x, y)));
        }
        let Some(b) = self.bars.iter_mut().find(|b| b.id == self.drag) else {
            return;
        };
        {
            let mut d = self.s.get();
            if d.drag.over {
                d.drag.pos = Some(pos2(x as f32, y as f32) / b.zoom)
            }
        }
        b.dirty = true;
    }
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
    fn drop_performed(&mut self, c: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        let Some(o) = self.data_dev.as_ref().and_then(|d| d.data().drag_offer()) else {
            return;
        };
        let mimes = o.with_mime_types(|m| m.to_vec());
        {
            let mut d = self.s.get();
            let g = &mut d.drag;
            if !std::mem::take(&mut g.over) {
                return;
            }
            (g.drop, g.due, g.away) = (g.pos.take(), Some(Instant::now()), None);
        }
        self.wake();
        let (s, c) = (self.s.clone(), c.clone());
        crate::services::spawn("drop", move || {
            // Celui qui donne peut être figé : on n'attend pas sans fin.
            let got = super::drag::take(&mimes, |m, max| {
                let pipe = o.receive(m.into()).ok()?;
                let _ = c.flush();
                super::read_by(pipe, max, Duration::from_secs(8))
            });
            o.finish();
            o.destroy();
            let _ = c.flush();
            s.update(|d| {
                d.drag.land(got.0, got.1);
                true
            });
            if let Some(why) = got.2 {
                s.toast(why)
            }
        });
    }
}
impl DataOfferHandler for Host {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        o: &mut DragOffer,
        _: DndAction,
    ) {
        o.set_actions(DndAction::Copy, DndAction::Copy)
    }
    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}
impl DataSourceHandler for Host {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        mime: String,
        to: WritePipe,
    ) {
        let Some((_, files)) = &self.lift else { return };
        let uris = mime == "text/uri-list";
        let list: Vec<String> = files
            .iter()
            .map(|p| {
                if uris {
                    super::desk::uri(p) + "\r\n"
                } else {
                    p.display().to_string()
                }
            })
            .collect();
        // Celui qui lit peut traîner : la barre n'attend pas.
        crate::services::spawn("emporter", move || {
            use std::io::Write;
            let mut f = std::fs::File::from(std::os::fd::OwnedFd::from(to));
            let _ = f.write_all(list.join(if uris { "" } else { "\n" }).as_bytes());
        })
    }
    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        self.landed()
    }
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        self.landed()
    }
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}
impl ShmHandler for Host {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
impl ProvidesRegistryState for Host {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}
delegate_registry!(Host);
smithay_client_toolkit::delegate_dispatch2!(Host);

#[cfg(test)]
mod tests {
    use super::*;
    /// KWin n'accorde plus d'image à une barre couverte : elle se redessine quand même, vite si quelqu'un attend.
    #[test]
    fn jamais_figee() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        assert_eq!(patience(t, t, ms(100)), Some(ms(500)));
        assert_eq!(patience(t, t, ms(500)), None);
        assert_eq!(patience(t, ms(1000), ms(20)), Some(ms(50)));
        assert_eq!(patience(t, ms(1000), ms(50)), None);
    }
}
