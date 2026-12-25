//! Hôte Wayland : une seule surface layer-shell, rendue par EGL, dessinée uniquement
//! quand quelque chose change et cadencée par le compositeur.
use crate::{shell::Shell, state::*};
use egui::{Event, Key, PointerButton, pos2, vec2};
use khronos_egl as egl;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    data_device_manager::{DataDeviceManagerState, WritePipe, data_device::{DataDevice, DataDeviceHandler}, data_offer::{DataOfferHandler, DragOffer}, data_source::DataSourceHandler},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{EventLoop, LoopHandle, ping::make_ping},
        calloop_wayland_source::WaylandSource,
        client::{Connection, Proxy, QueueHandle, globals::registry_queue_init, protocol::{wl_data_device::WlDataDevice, wl_data_device_manager::DndAction, wl_data_source::WlDataSource, wl_keyboard::WlKeyboard, wl_output::{Transform, WlOutput}, wl_pointer::WlPointer, wl_seat::WlSeat, wl_surface::WlSurface}},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{Capability, SeatHandler, SeatState, keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers}, pointer::{CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer}},
    shell::{WaylandSurface, wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure}},
    shm::{Shm, ShmHandler},
};
use std::{ffi::c_void, sync::Arc, time::{Duration, Instant}};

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
            None => unsafe { egl.get_platform_display(0x31DD, std::ptr::null_mut(), &[egl::ATTRIB_NONE]) }, // surfaceless Mesa
        }.map_err(e)?;
        egl.initialize(dpy).map_err(e)?;
        egl.bind_api(egl::OPENGL_ES_API).map_err(e)?;
        let kind = if native.is_some() { egl::WINDOW_BIT } else { egl::PBUFFER_BIT };
        let cfg = egl.choose_first_config(dpy, &[egl::SURFACE_TYPE, kind, egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT, egl::RED_SIZE, 8, egl::GREEN_SIZE, 8, egl::BLUE_SIZE, 8, egl::ALPHA_SIZE, 8, egl::NONE]).map_err(e)?.ok_or("EGL : aucune configuration")?;
        let ctx = egl.create_context(dpy, cfg, None, &[egl::CONTEXT_MAJOR_VERSION, 3, egl::NONE]).map_err(e)?;
        Ok(Gfx { egl, dpy, cfg, ctx })
    }
    pub fn painter(&self) -> Result<egui_glow::Painter, String> {
        let gl = unsafe { glow::Context::from_loader_function(|s| self.egl.get_proc_address(s).map_or(std::ptr::null(), |p| p as *const _)) };
        egui_glow::Painter::new(Arc::new(gl), "", None, true).map_err(|e| e.to_string())
    }
}

type SwapDamage = unsafe extern "C" fn(*mut c_void, *mut c_void, *const i32, i32) -> u32;

use wayland_protocols::ext::background_effect::v1::client::{ext_background_effect_manager_v1::{self as fx_mgr, ExtBackgroundEffectManagerV1}, ext_background_effect_surface_v1::{self as fx_surf, ExtBackgroundEffectSurfaceV1}};
use smithay_client_toolkit::reexports::client::Dispatch;
impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Host {
    fn event(h: &mut Self, _: &ExtBackgroundEffectManagerV1, e: fx_mgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let fx_mgr::Event::Capabilities { flags } = e {
            let on = flags.into_result().is_ok_and(|f| f.contains(fx_mgr::Capability::Blur));
            h.s.get().blur = on;
            h.dirty = true;
        }
    }
}
impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for Host {
    fn event(_: &mut Self, _: &ExtBackgroundEffectSurfaceV1, _: fx_surf::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
/// Un rectangle arrondi en bandes horizontales : les régions Wayland ne connaissent que des rectangles.
fn bands(r: egui::Rect, rad: f32) -> Vec<[i32; 4]> {
    let (l, rt, t, b) = (r.left().round() as i32, r.right().round() as i32, r.top().round() as i32, r.bottom().round() as i32);
    let n = (rad.round() as i32).clamp(0, (b - t) / 2);
    let mut v = vec![];
    for y in 0..n {
        let d = n as f32 - y as f32 - 0.5;
        let cut = (n as f32 - ((n * n) as f32 - d * d).max(0.0).sqrt()).ceil() as i32;
        if rt - l > 2 * cut { v.push([l + cut, t + y, rt - l - 2 * cut, 1]); v.push([l + cut, b - 1 - y, rt - l - 2 * cut, 1]) }
    }
    if b - t > 2 * n && rt > l { v.push([l, t + n, rt - l, b - t - 2 * n]) }
    v
}

/// Après un changement de taille, le tampon déjà réservé peut partir à l'ancienne : sa suite aussi va en entier.
const FRESH: u8 = 3;

struct Host {
    fx: Option<(ExtBackgroundEffectManagerV1, ExtBackgroundEffectSurfaceV1)>,
    panes: Vec<(egui::Rect, f32)>,
    swap: Option<SwapDamage>,
    last: Vec<egui::ClippedPrimitive>, // image précédente
    out: Option<WlOutput>, // écran où se trouve la barre
    full: u8, // images à envoyer en entier
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    compositor: CompositorState,
    dnd: Option<DataDeviceManagerState>,
    data_dev: Option<DataDevice>,
    layer: LayerSurface,
    lh: LoopHandle<'static, Host>,
    keyboard: Option<WlKeyboard>,
    pointer: Option<ThemedPointer>,
    window: Option<(wayland_egl::WlEglSurface, egl::Surface)>,
    painter: Option<egui_glow::Painter>,
    gfx: Gfx,
    conn: Connection,
    ctx: egui::Context,
    shell: Shell,
    s: S,
    events: Vec<Event>,
    mods: egui::Modifiers,
    mouse: egui::Pos2,
    size: (u32, u32),
    scale: i32,
    start: Instant,
    dirty: bool,
    waiting: bool,
    drawn: Instant,
    next: Option<Instant>,
    kb: bool,
    focused: bool,
    region: Vec<egui::Rect>,
    cursor: egui::CursorIcon,
    bottom: bool,
    fixed: bool,
    zoom: f32,
    band: i32,
    exit: bool,
}

/// Err si le compositeur ne propose pas layer-shell (GNOME) : l'appelant passe en fenêtre.
pub fn run(s: S) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let conn = Connection::connect_to_env().map_err(|x| e(&x))?;
    let (globals, queue) = registry_queue_init(&conn).map_err(|x| e(&x))?;
    let qh: QueueHandle<Host> = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).map_err(|x| e(&x))?;
    let shell = LayerShell::bind(&globals, &qh).map_err(|x| e(&x))?;
    let shm = Shm::bind(&globals, &qh).map_err(|x| e(&x))?;
    let gfx = Gfx::new(Some(conn.backend().display_ptr() as *mut c_void))?;
    let bottom = s.get().cfg.low_main();
    let layer = shell.create_layer_surface(&qh, compositor.create_surface(&qh), Layer::Top, Some("dock"), None); // « dock » : KWin la garde quand on affiche le bureau
    let fixed = s.get().cfg.mode == "fixe";
    let zoom = s.get().cfg.zoom();
    let band = (s.get().cfg.band(bottom) * zoom) as i32;
    place(&layer, bottom, fixed, band);
    layer.set_size(0, crate::shell::HEIGHT as u32); // ajustée dès que l'écran est connu
    let fx = globals.bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ()).ok().map(|m| { let e = m.get_background_effect(layer.wl_surface(), &qh, ()); (m, e) });
    layer.commit();

    let mut el: EventLoop<Host> = EventLoop::try_new().map_err(|x| e(&x))?;
    let lh = el.handle();
    WaylandSource::new(conn.clone(), queue).insert(lh.clone()).map_err(|x| e(&x))?;
    let (ping, src) = make_ping().map_err(|x| e(&x))?;
    lh.insert_source(src, |_, _, h: &mut Host| h.dirty = true).map_err(|x| e(&x))?;
    let ctx = egui::Context::default();
    let p = ping.clone();
    let _ = s.wake.set(Box::new(move || p.ping()));
    // Les threads d'images réveillent la boucle ; pendant une frame, repaint_delay suffit.
    let ui_thread = std::thread::current().id();
    ctx.set_request_repaint_callback(move |i| if i.delay.is_zero() && std::thread::current().id() != ui_thread { ping.ping() });

    let ext = gfx.egl.query_string(Some(gfx.dpy), egl::EXTENSIONS).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let swap = ["KHR", "EXT"].iter().filter(|k| ext.contains(&format!("EGL_{k}_swap_buffers_with_damage"))).find_map(|k| gfx.egl.get_proc_address(&format!("eglSwapBuffersWithDamage{k}"))).map(|f| unsafe { std::mem::transmute::<extern "system" fn(), SwapDamage>(f) });
    let mut h = Host {
        fx, panes: vec![], swap, last: vec![], out: None, full: FRESH,
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        dnd: DataDeviceManagerState::bind(&globals, &qh).ok(),
        shell: Shell::new(&ctx, s.clone()),
        shm, compositor, data_dev: None, layer, lh, keyboard: None, pointer: None, window: None, painter: None, gfx, conn, ctx, s,
        events: vec![], mods: Default::default(), mouse: pos2(-1.0, -1.0), size: (0, 0), scale: 1, start: Instant::now(),
        dirty: true, waiting: false, drawn: Instant::now(), next: None, kb: false, focused: false, region: vec![], cursor: Default::default(), bottom, fixed, zoom, band, exit: false,
    };
    while !h.exit {
        let now = Instant::now();
        let t = h.next.map(|n| n.saturating_duration_since(now));
        el.dispatch(t, &mut h).map_err(|x| e(&x))?;
        if h.next.is_some_and(|n| n <= Instant::now()) {
            h.next = None;
            h.dirty = true;
        }
        if h.waiting && h.dirty && !h.s.get().cmds.is_empty() {
            // Écran éteint ou verrouillé, application en plein écran : le compositeur n'accorde plus
            // d'image. Un ordre ne doit pas attendre pour autant.
            if h.s.get().cmds.iter().any(|c| matches!(c, Cmd::Quit)) { break }
            let late = h.drawn + Duration::from_millis(250);
            if late <= Instant::now() { h.waiting = false } else { h.next = Some(h.next.map_or(late, |n| n.min(late))) }
        }
        if h.dirty && !h.waiting && h.window.is_some() {
            h.drawn = Instant::now();
            h.draw(&qh)?;
        }
    }
    Ok(())
}

fn place(l: &LayerSurface, bottom: bool, fixed: bool, band: i32) {
    l.set_anchor(Anchor::LEFT | Anchor::RIGHT | if bottom { Anchor::BOTTOM } else { Anchor::TOP });
    // Hors mode fixe, rien n'est réservé : les fenêtres gardent tout l'écran.
    l.set_exclusive_zone(if fixed { band } else { 0 });
    l.set_keyboard_interactivity(KeyboardInteractivity::None);
}

impl Host {
    fn draw(&mut self, qh: &QueueHandle<Host>) -> Result<(), String> {
        let bottom = self.s.get().cfg.low_main();
        let fixed = self.s.get().cfg.mode == "fixe";
        let z = self.s.get().cfg.zoom();
        let band = (self.s.get().cfg.band(bottom) * z) as i32;
        if (bottom, fixed, z, band) != (self.bottom, self.fixed, self.zoom, self.band) {
            (self.bottom, self.fixed, self.zoom, self.band) = (bottom, fixed, z, band);
            self.region.clear();
            self.full = FRESH;
            place(&self.layer, bottom, fixed, band);
            self.kb = false;
        }
        self.dirty = false;
        // Agrandir l'interface revient à dessiner moins de points, plus gros : le texte reste net.
        let scale = self.scale as f32 * z;
        let px = [self.size.0 * self.scale as u32, self.size.1 * self.scale as u32];
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(self.size.0 as f32, self.size.1 as f32) / z)),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            focused: self.focused,
            max_texture_side: self.painter.as_ref().map(|p| p.max_texture_side()),
            ..Default::default()
        };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let ctx = self.ctx.clone();
        let mut out = ctx.run_ui(raw, |ui| self.shell.ui(ui));
        for c in out.platform_output.commands.drain(..) {
            if let egui::OutputCommand::CopyText(t) = c { self.s.act(Action::Copy(t)) }
        }
        if out.platform_output.cursor_icon != self.cursor {
            self.cursor = out.platform_output.cursor_icon;
            self.set_cursor();
        }
        // Clavier exclusif seulement quand un champ en a besoin.
        let mut told = false;
        let kb = self.shell.keyboard();
        if kb != self.kb {
            self.kb = kb;
            told = true;
            // Un panneau appelé au clavier passe aussi devant une application en plein écran.
            self.layer.set_layer(if kb { Layer::Overlay } else { Layer::Top });
            self.layer.set_keyboard_interactivity(if kb { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None });
        }
        let region = self.shell.regions();
        if region != self.region && let Ok(r) = Region::new(&self.compositor) {
            for q in region.iter().map(|q| *q * z) {
                r.add(q.left().floor() as i32, q.top().floor() as i32, q.width().ceil() as i32 + 1, q.height().ceil() as i32 + 1);
            }
            self.layer.wl_surface().set_input_region(Some(r.wl_region()));
            self.region = region;
            told = true;
        }
        // Le flou suit les vitres au pixel près, sans déborder de leurs coins.
        if self.shell.panes != self.panes && let Some((_, fx)) = &self.fx && let Ok(r) = Region::new(&self.compositor) {
            self.panes = self.shell.panes.clone();
            told = true;
            for [x, y, w, h] in self.panes.iter().flat_map(|(q, rad)| bands((*q * z).shrink(1.0), rad * z - 1.0)) { r.add(x, y, w, h) }
            fx.set_blur_region((!self.panes.is_empty()).then(|| r.wl_region()));
        }
        let delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        self.next = Instant::now().checked_add(delay).filter(|_| delay < Duration::from_secs(3600));
        if delay.is_zero() {
            self.dirty = true;
            self.next = None;
        }
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let now = super::damage::damage(&self.last, &prims, &out.textures_delta);
        if self.shell.quit { self.exit = true }
        if self.full == 0 && now.is_empty() && out.textures_delta.is_empty() {
            // Même image : la carte graphique et le compositeur restent au repos.
            if told { self.layer.commit() }
            // Une animation qui n'a encore rien montré : sans image rendue, c'est à nous de la cadencer.
            if std::mem::take(&mut self.dirty) { self.next = Some(Instant::now() + Duration::from_millis(8)) }
            return Ok(());
        }
        let p = self.painter.as_mut().unwrap();
        p.clear(px, [0.0; 4]);
        p.paint_and_update_textures(px, out.pixels_per_point, &prims, &mut out.textures_delta);
        let surf = self.layer.wl_surface();
        surf.set_buffer_scale(self.scale);
        surf.frame(qh, FrameCallbackData(surf.clone()));
        self.waiting = true;
        // Seul ce qui a changé : le compositeur n'a pas à recomposer tout l'écran.
        let (_, es) = self.window.as_ref().unwrap();
        let es = *es;
        let fast = self.full == 0 && self.swap.is_some_and(|f| {
            let (w, h) = (px[0] as f32, px[1] as f32);
            // EGL compte depuis le bas.
            let mut v: Vec<i32> = vec![];
            for r in &now {
                let r = (*r * scale).expand(1.0).intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h)));
                if r.width() < 1.0 || r.height() < 1.0 { continue }
                let (a, b) = (r.left().floor() as i32, (h - r.bottom()).floor() as i32);
                v.extend([a, b, r.right().ceil() as i32 - a, (h - r.top()).ceil() as i32 - b]);
            }
            if v.is_empty() { v.extend([0, 0, 1, 1]) }
            unsafe { f(self.gfx.dpy.as_ptr(), es.as_ptr(), v.as_ptr(), v.len() as i32 / 4) != 0 }
        });
        if !fast { self.gfx.egl.swap_buffers(self.gfx.dpy, es).map_err(|e| format!("EGL : {e}"))?; }
        self.full = self.full.saturating_sub(1);
        if self.full > 0 { self.dirty = true }
        self.last = prims;
        Ok(())
    }
    fn set_cursor(&self) {
        use egui::CursorIcon as C;
        let i = match self.cursor { C::PointingHand => CursorIcon::Pointer, C::Text => CursorIcon::Text, C::Grab => CursorIcon::Grab, C::Grabbing => CursorIcon::Grabbing, C::ResizeHorizontal => CursorIcon::EwResize, _ => CursorIcon::Default };
        if let Some(p) = &self.pointer { let _ = p.set_cursor(&self.conn, i); }
    }
    /// Toute la hauteur de l'écran, pour qu'un clic n'importe où referme un panneau.
    fn fit(&mut self) {
        let high = |o: &WlOutput| Some(self.outputs.info(o)?.logical_size?.1);
        // Tant que la barre n'est sur aucun écran, le plus haut de tous.
        let h = self.out.as_ref().and_then(high).or_else(|| self.outputs.outputs().filter_map(|o| high(&o)).max()).unwrap_or(0);
        if h >= 480 && h as u32 != self.size.1 { self.layer.set_size(0, h as u32); self.layer.commit() }
    }
    fn resize(&mut self) {
        self.full = FRESH;
        let (w, h) = ((self.size.0 as i32 * self.scale).max(1), (self.size.1 as i32 * self.scale).max(1));
        if let Some((win, _)) = &self.window {
            win.resize(w, h, 0, 0);
        } else {
            let r = (|| -> Result<_, String> {
                let win = wayland_egl::WlEglSurface::new(self.layer.wl_surface().id(), w, h).map_err(|e| e.to_string())?;
                let s = unsafe { self.gfx.egl.create_window_surface(self.gfx.dpy, self.gfx.cfg, win.ptr() as *mut c_void, None) }.map_err(|e| e.to_string())?;
                self.gfx.egl.make_current(self.gfx.dpy, Some(s), Some(s), Some(self.gfx.ctx)).map_err(|e| e.to_string())?;
                let _ = self.gfx.egl.swap_interval(self.gfx.dpy, 0);
                Ok(((win, s), self.gfx.painter()?))
            })();
            match r {
                Ok((w, p)) => { self.window = Some(w); self.painter = Some(p) }
                Err(e) => { eprintln!("lucarne : {e}"); self.exit = true }
            }
        }
        self.dirty = true;
    }
    fn key(&mut self, e: KeyEvent, pressed: bool, repeat: bool) {
        let ctrl = self.mods.ctrl;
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
            k => k.key_char().and_then(|c| Key::from_name(&c.to_uppercase().to_string())),
        };
        // Alt + rangée des chiffres : la touche compte, pas le caractère (« & é \" » en AZERTY).
        const ROW: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        let k = if self.mods.alt && (2..=10).contains(&e.raw_code) { Some(ROW[e.raw_code as usize - 2]) } else { k };
        if pressed && ctrl {
            match k {
                Some(Key::C) => self.events.push(Event::Copy),
                Some(Key::X) => self.events.push(Event::Cut),
                Some(Key::V) => {
                    use std::io::Read;
                    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};
                    let mut t = String::new();
                    if let Ok((r, _)) = get_contents(ClipboardType::Regular, Seat::Unspecified, MimeType::Text) {
                        let _ = r.take(1 << 20).read_to_string(&mut t);
                        self.events.push(Event::Paste(t));
                    }
                }
                _ => {}
            }
        }
        if let Some(key) = k {
            self.events.push(Event::Key { key, physical_key: None, pressed, repeat, modifiers: self.mods });
        }
        if pressed && !ctrl && !self.mods.alt && let Some(t) = e.utf8.filter(|t| !t.chars().any(char::is_control)) {
            self.events.push(Event::Text(t));
        }
        self.dirty = true;
    }
}

impl CompositorHandler for Host {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, f: i32) {
        if f != self.scale && f > 0 {
            self.scale = f;
            if self.window.is_some() { self.resize() }
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) { self.waiting = false }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, s: &WlSurface, o: &WlOutput) {
        if s == self.layer.wl_surface() { self.out = Some(o.clone()); self.fit() }
    }
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}
impl OutputHandler for Host {
    fn output_state(&mut self) -> &mut OutputState { &mut self.outputs }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) { self.fit() }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) { self.fit() }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, o: WlOutput) {
        if self.out.as_ref() == Some(&o) { self.out = None }
        self.fit()
    }
}
impl LayerShellHandler for Host {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) { self.exit = true }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        let n = (c.new_size.0.max(320), if c.new_size.1 == 0 { crate::shell::HEIGHT as u32 } else { c.new_size.1 });
        if n != self.size || self.window.is_none() {
            self.size = n;
            self.resize();
        }
    }
}
impl SeatHandler for Host {
    fn seat_state(&mut self) -> &mut SeatState { &mut self.seats }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, c: Capability) {
        if self.data_dev.is_none() { self.data_dev = self.dnd.as_ref().map(|d| d.get_data_device(qh, &seat)) }
        if c == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seats.get_keyboard_with_repeat(qh, &seat, None, self.lh.clone(), Box::new(|h: &mut Host, _, e| h.key(e, true, true))).ok();
        }
        if c == Capability::Pointer && self.pointer.is_none() {
            let surf = self.compositor.create_surface(qh);
            self.pointer = self.seats.get_pointer_with_theme::<_, ()>(qh, &seat, self.shm.wl_shm(), surf, ThemeSpec::default()).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, c: Capability) {
        if c == Capability::Keyboard && let Some(k) = self.keyboard.take() { k.release() }
        if c == Capability::Pointer {
            // Souris débranchée : aucun « Leave » ne suivra.
            self.pointer = None;
            self.events.push(Event::PointerGone);
            self.dirty = true;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}
impl KeyboardHandler for Host {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32, _: &[u32], _: &[Keysym]) {
        self.focused = true;
        self.events.push(Event::WindowFocused(true));
        self.dirty = true;
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {
        self.focused = false;
        self.mods = Default::default();
        // Le relâchement ne nous parviendra pas.
        self.shell.super_held = false;
        self.events.push(Event::ModifiersChanged(self.mods));
        self.events.push(Event::WindowFocused(false));
        self.dirty = true;
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, e: KeyEvent) { self.key(e, true, false) }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {} // géré par calloop
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, e: KeyEvent) { self.key(e, false, false) }
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, m: Modifiers, _: RawModifiers, _: u32) {
        self.mods = egui::Modifiers { alt: m.alt, ctrl: m.ctrl, shift: m.shift, mac_cmd: false, command: m.ctrl };
        self.shell.super_held = m.logo || m.alt;
        self.events.push(Event::ModifiersChanged(self.mods));
        self.dirty = true;
    }
}
impl PointerHandler for Host {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlPointer, ev: &[PointerEvent]) {
        for e in ev {
            if &e.surface != self.layer.wl_surface() { continue }
            self.mouse = pos2(e.position.0 as f32, e.position.1 as f32) / self.zoom;
            let modifiers = self.mods;
            match &e.kind {
                PointerEventKind::Enter { .. } => { self.events.push(Event::PointerMoved(self.mouse)); self.set_cursor() }
                PointerEventKind::Motion { .. } => self.events.push(Event::PointerMoved(self.mouse)),
                PointerEventKind::Leave { .. } => self.events.push(Event::PointerGone),
                k @ (PointerEventKind::Press { button, .. } | PointerEventKind::Release { button, .. }) => {
                    let button = match button { 0x110 => PointerButton::Primary, 0x111 => PointerButton::Secondary, 0x112 => PointerButton::Middle, _ => continue };
                    self.events.push(Event::PointerButton { pos: self.mouse, button, pressed: matches!(k, PointerEventKind::Press { .. }), modifiers });
                }
                PointerEventKind::Axis { horizontal, vertical, .. } => {
                    let f = |a: &smithay_client_toolkit::seat::pointer::AxisScroll| if a.value120 != 0 { a.value120 as f32 / 120.0 * 50.0 } else { a.absolute as f32 };
                    self.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: -vec2(f(horizontal), f(vertical)), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers });
                }
            }
        }
        self.dirty = true;
    }
}

const URIS: &str = "text/uri-list";
impl DataDeviceHandler for Host {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, x: f64, y: f64, _: &WlSurface) {
        let Some(o) = self.data_dev.as_ref().and_then(|d| d.data().drag_offer()) else { return };
        if o.with_mime_types(|m| m.iter().any(|m| m == URIS)) {
            o.accept_mime_type(o.serial, Some(URIS.into()));
            o.set_actions(DndAction::Copy, DndAction::Copy);
            { let mut d = self.s.get(); d.drag_over = true; d.drag_pos = Some(pos2(x as f32, y as f32) / self.zoom); }
            self.dirty = true;
        }
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        { let mut d = self.s.get(); d.drag_over = false; d.drag_pos = None; }
        self.dirty = true;
    }
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, x: f64, y: f64) { self.s.get().drag_pos = Some(pos2(x as f32, y as f32) / self.zoom); self.dirty = true }
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
    fn drop_performed(&mut self, c: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        { let mut d = self.s.get(); d.drag_over = false; d.drop_pos = d.drag_pos.take(); }
        self.dirty = true;
        let Some(o) = self.data_dev.as_ref().and_then(|d| d.data().drag_offer()) else { return };
        let Ok(mut pipe) = o.receive(URIS.into()) else { return };
        let _ = c.flush();
        let (s, c) = (self.s.clone(), c.clone());
        crate::services::spawn("drop", move || {
            use std::io::Read;
            let mut t = String::new();
            let _ = (&mut pipe).take(1 << 20).read_to_string(&mut t);
            o.finish();
            o.destroy();
            let _ = c.flush();
            let v: Vec<_> = t.lines().filter_map(|l| l.trim().strip_prefix("file://")).map(|l| std::path::PathBuf::from(crate::services::unescape(l))).collect();
            s.update(|d| { d.drops.extend(v); true });
        });
    }
}
impl DataOfferHandler for Host {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, o: &mut DragOffer, _: DndAction) { o.set_actions(DndAction::Copy, DndAction::Copy) }
    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
}
impl DataSourceHandler for Host {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: Option<String>) {}
    fn send_request(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: String, _: WritePipe) {}
    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}
impl ShmHandler for Host { fn shm_state(&mut self) -> &mut Shm { &mut self.shm } }
impl ProvidesRegistryState for Host {
    fn registry(&mut self) -> &mut RegistryState { &mut self.registry }
    registry_handlers![OutputState, SeatState];
}
delegate_registry!(Host);
smithay_client_toolkit::delegate_dispatch2!(Host);
