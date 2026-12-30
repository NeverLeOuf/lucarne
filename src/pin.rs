//! Images épinglées : garder jusqu'à quatre images flottantes au-dessus des fenêtres, en mémoire vive seulement.
use crate::{icons as ic, theme::*, ui::*};
use egui::{
    Align2, Color32, ColorImage, CornerRadius, CursorIcon, Key, PointerButton, Pos2, Rect, Sense,
    Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

pub const MAX_PINS: usize = 4;
pub const MAX_BYTES: usize = 4 << 20;
pub const MIN_SIDE: f32 = 80.0;
pub const RADIUS: f32 = R_CTRL;
const KEEP_VISIBLE: f32 = 48.0;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Une image décodée prête à flotter au-dessus des fenêtres.
#[derive(Clone)]
pub struct Pin {
    pub id: u64,
    pub orig: [u32; 2],
    pub image: Arc<ColorImage>,
    /// Bouton d'où l'image est partie, en points d'écran.
    pub from: Option<[f32; 4]>,
    /// Écran d'où l'on a épinglé : l'image y naît, même si le pointeur a bougé depuis.
    pub on: String,
}

impl PartialEq for Pin {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && Arc::ptr_eq(&self.image, &other.image)
    }
}

/// État d'affichage d'une image épinglée.
#[cfg_attr(windows, allow(dead_code))]
pub struct PinState {
    pub rect: Rect,
    pub screen: [f32; 2],
    pub index: usize,
    born: Option<f64>,
    dest: Rect,
    from: Option<Rect>,
}

impl Default for PinState {
    fn default() -> Self {
        Self {
            rect: Rect::ZERO,
            screen: [0.0, 0.0],
            index: 0,
            born: None,
            dest: Rect::ZERO,
            from: None,
        }
    }
}

#[cfg_attr(windows, allow(dead_code))]
impl PinState {
    pub fn new(index: usize) -> Self {
        Self {
            index,
            ..Default::default()
        }
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub struct PinOut {
    pub rect: Rect,
    pub close: bool,
}

/// Vrai si le format d'image est pris en charge pour l'épinglage.
pub fn supported(p: &Path) -> bool {
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "svg" | "svgz"
    )
}

/// Calcule la taille cible dans la limite de `MAX_BYTES` (4 Mo RGBA).
fn fit_bytes(w: u32, h: u32) -> [u32; 2] {
    let (w, h) = (w.max(1), h.max(1));
    let max_px = (MAX_BYTES / 4) as f64;
    let px = w as f64 * h as f64;
    if px <= max_px {
        return [w, h];
    }
    let k = (max_px / px).sqrt();
    let mut tw = ((w as f64 * k).floor() as u32).max(1);
    let mut th = ((h as f64 * k).floor() as u32).max(1);
    while (tw as usize).saturating_mul(th as usize) * 4 > MAX_BYTES {
        if tw >= th && tw > 1 {
            tw -= 1;
        } else if th > 1 {
            th -= 1;
        } else {
            break;
        }
    }
    [tw, th]
}

fn short_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

/// Lit et décode une image hors du fil d'interface, redimensionnée à 4 Mo au plus.
pub fn load(path: &Path) -> Result<Pin, String> {
    let name = short_name(path);
    let meta = std::fs::metadata(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("Image introuvable : « {name} »")
        } else {
            format!("Impossible d'ouvrir « {name} »")
        }
    })?;
    if !meta.is_file() {
        return Err(format!("Ce fichier n'est pas une image : « {name} »"));
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    let (orig, img) = if ext == "svg" || ext == "svgz" {
        if meta.len() > 16 << 20 {
            return Err(format!("Image trop lourde à ouvrir : « {name} »"));
        }
        let bytes = std::fs::read(path).map_err(|_| format!("Impossible de lire « {name} »"))?;
        load_svg(&bytes, &name)?
    } else {
        load_raster(path, &name)?
    };

    Ok(Pin {
        id: NEXT_ID.fetch_add(1, Relaxed),
        orig,
        image: Arc::new(img),
        from: None,
        on: String::new(),
    })
}

fn load_svg(bytes: &[u8], name: &str) -> Result<([u32; 2], ColorImage), String> {
    use resvg::{tiny_skia, usvg};
    let o = usvg::Options {
        max_depth: 128,
        ..Default::default()
    };
    let t = usvg::Tree::from_data(bytes, &o, &usvg::Resolvers::default())
        .map_err(|_| format!("Image illisible : « {name} »"))?;
    let s = t.size();
    if s.width() <= 0.0 || s.height() <= 0.0 {
        return Err(format!("Image vide ou illisible : « {name} »"));
    }
    let orig = [
        s.width().round().max(1.0) as u32,
        s.height().round().max(1.0) as u32,
    ];
    let [tw, th] = fit_bytes(orig[0], orig[1]);
    let k = (tw as f32 / s.width()).min(th as f32 / s.height());
    let (w, h) = (
        (s.width() * k).floor().max(1.0) as u32,
        (s.height() * k).floor().max(1.0) as u32,
    );
    let mut pm =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("Impossible de préparer « {name} »"))?;
    resvg::render(&t, tiny_skia::Transform::from_scale(k, k), &mut pm.as_mut());
    Ok((
        orig,
        ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data()),
    ))
}

fn load_raster(path: &Path, name: &str) -> Result<([u32; 2], ColorImage), String> {
    let reader = image::ImageReader::open(path)
        .map_err(|_| format!("Impossible de lire « {name} »"))?
        .with_guessed_format()
        .map_err(|_| format!("Format d'image illisible : « {name} »"))?;
    let mut r = reader;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(512 << 20);
    r.limits(lim);
    let mut dec = r
        .into_decoder()
        .map_err(|_| format!("Image illisible : « {name} »"))?;
    let side = image::ImageDecoder::orientation(&mut dec)
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut dyn_img = image::DynamicImage::from_decoder(dec)
        .map_err(|_| format!("Image illisible : « {name} »"))?;
    dyn_img.apply_orientation(side);
    let orig = [dyn_img.width().max(1), dyn_img.height().max(1)];
    let [tw, th] = fit_bytes(orig[0], orig[1]);
    let sized = if dyn_img.width() > tw || dyn_img.height() > th {
        dyn_img.thumbnail(tw, th)
    } else {
        dyn_img
    };
    let rgba = sized.into_rgba8();
    let img =
        ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba);
    Ok((orig, img))
}

/// Retient d'où l'image va naître, avant d'envoyer l'ordre d'épingler.
pub fn pin_here(s: &crate::state::S, r: Rect, zoom: f32, on: &str) {
    let mut d = s.get();
    d.pin_from = Some(to_screen(r, zoom));
    d.pin_on = on.to_owned();
}

/// Passe un rectangle de l'interface vers les points d'écran de l'image épinglée.
pub fn to_screen(r: Rect, zoom: f32) -> [f32; 4] {
    let z = if zoom.is_finite() {
        zoom.clamp(0.8, 2.0)
    } else {
        1.0
    };
    #[cfg(windows)]
    {
        crate::sys::ui_origin(r, z)
    }
    #[cfg(not(windows))]
    {
        [r.left() * z, r.top() * z, r.width() * z, r.height() * z]
    }
}

/// Petite image posée sur le bouton, prête à grandir jusqu'à sa place.
pub fn birth_rect(from: Rect, dest: Rect, screen: [f32; 2]) -> Rect {
    let side = dest.width().max(dest.height()).max(1.0);
    let scale = (56.0 / side).clamp(0.12, 1.0);
    clamp_rect(
        Rect::from_center_size(from.center(), dest.size() * scale),
        screen,
    )
}

/// Trajet de l'image, du bouton jusqu'à sa place.
pub fn fly_rect(from: Rect, to: Rect, k: f32) -> Rect {
    let k = ease(k.clamp(0.0, 1.0));
    Rect::from_min_max(from.min.lerp(to.min, k), from.max.lerp(to.max, k))
}

/// Taille et place de départ : taille réelle réduite pour tenir dans 40 % de l'écran.
pub fn initial_rect(orig: [u32; 2], screen: [f32; 2], index: usize) -> Rect {
    let (ow, oh) = (orig[0].max(1) as f32, orig[1].max(1) as f32);
    let (sw, sh) = (screen[0].max(MIN_SIDE), screen[1].max(MIN_SIDE));
    let scale = (sw * 0.40 / ow).min(sh * 0.40 / oh).min(1.0);
    let size = vec2((ow * scale).max(1.0), (oh * scale).max(1.0));
    let offset = (index % MAX_PINS) as f32 * 24.0;
    let x = ((sw - size.x) / 2.0 + offset).clamp(0.0, (sw - size.x).max(0.0));
    let y = ((sh - size.y) / 2.0 + offset).clamp(0.0, (sh - size.y).max(0.0));
    Rect::from_min_size(pos2(x, y), size)
}

/// Redimensionnement à la molette, de 80 px à l'écran entier, proportions gardées, autour du pointeur.
pub fn zoom_rect(
    rect: Rect,
    orig: [u32; 2],
    screen: [f32; 2],
    delta_y: f32,
    pointer: Pos2,
) -> Rect {
    if delta_y == 0.0 {
        return rect;
    }
    let (ow, oh) = (orig[0].max(1) as f32, orig[1].max(1) as f32);
    let (sw, sh) = (screen[0].max(MIN_SIDE), screen[1].max(MIN_SIDE));
    let cur = rect.width() / ow;
    let factor = 1.12f32.powf(delta_y / 50.0);
    let min_scale = (MIN_SIDE / ow.max(oh)).min(1.0);
    let max_scale = (sw / ow).min(sh / oh).max(min_scale);
    let next = (cur * factor).clamp(min_scale, max_scale);
    let size = vec2(ow * next, oh * next);

    let u = ((pointer.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    let v = ((pointer.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    let x = (pointer.x - u * size.x).clamp(0.0, (sw - size.x).max(0.0));
    let y = (pointer.y - v * size.y).clamp(0.0, (sh - size.y).max(0.0));
    Rect::from_min_size(pos2(x, y), size)
}

/// Déplace l'image en en gardant toujours une prise visible à l'écran.
pub fn drag_rect(rect: Rect, delta: egui::Vec2, screen: [f32; 2]) -> Rect {
    let moved = rect.translate(delta);
    clamp_rect(moved, screen)
}

/// Garde une prise d'au moins 48 px dans l'écran (par exemple si un écran disparaît).
pub fn clamp_rect(rect: Rect, screen: [f32; 2]) -> Rect {
    let (sw, sh) = (screen[0].max(MIN_SIDE), screen[1].max(MIN_SIDE));
    let kx = KEEP_VISIBLE.min(rect.width());
    let ky = KEEP_VISIBLE.min(rect.height());
    let x = rect.left().clamp(-(rect.width() - kx), sw - kx);
    let y = rect.top().clamp(-(rect.height() - ky), sh - ky);
    Rect::from_min_size(pos2(x, y), rect.size())
}

/// Emplacement de la croix « Fermer » dans le coin en haut à droite.
pub fn close_rect(rect: Rect) -> Rect {
    let sz = 32.0f32
        .min(rect.width().max(16.0) - 4.0)
        .min(rect.height().max(16.0) - 4.0)
        .max(16.0);
    let pad = 8.0f32
        .min((rect.width() - sz) / 2.0)
        .min((rect.height() - sz) / 2.0)
        .max(2.0);
    Rect::from_min_size(
        pos2(rect.right() - pad - sz, rect.top() + pad),
        vec2(sz, sz),
    )
}

/// Dessine une image épinglée et gère ses gestes (glisser, molette, double-clic, Échap, croix au survol).
#[cfg_attr(windows, allow(dead_code))]
pub fn draw_pin(
    ui: &mut Ui,
    pin: &Pin,
    st: &mut PinState,
    tex: &mut Option<TextureHandle>,
    theme: &Theme,
    veil: bool,
) -> PinOut {
    let vp = ui.ctx().viewport_rect();
    let screen = [vp.width().max(MIN_SIDE), vp.height().max(MIN_SIDE)];
    if st.rect == Rect::ZERO {
        st.dest = initial_rect(pin.orig, screen, st.index);
        st.from = pin.from.map(|[x, y, w, h]| {
            birth_rect(
                Rect::from_min_size(pos2(x, y), vec2(w.max(1.0), h.max(1.0))),
                st.dest,
                screen,
            )
        });
        st.rect = if pace().kind == Motion::Off {
            st.from = None;
            st.dest
        } else {
            st.from.unwrap_or(st.dest)
        };
        st.screen = screen;
    } else if st.screen != screen {
        st.dest = clamp_rect(st.dest, screen);
        st.rect = clamp_rect(st.rect, screen);
        st.screen = screen;
    }
    let tex = tex.get_or_insert_with(|| {
        ui.ctx().load_texture(
            format!("pin:{}", pin.id),
            (*pin.image).clone(),
            egui::TextureOptions::LINEAR,
        )
    });

    let now = ui.input(|i| i.time);
    let born = *st.born.get_or_insert(now);
    let flying = st.from.is_some() && pace().kind != Motion::Off;
    let k = if pace().kind == Motion::Off {
        1.0
    } else {
        let span = if flying { 0.28 } else { 0.18 };
        ((now - born) as f32 * pace().speed / span).clamp(0.0, 1.0)
    };
    if k < 1.0 {
        ui.ctx().request_repaint();
    }
    if flying {
        if let Some(from) = st.from {
            st.rect = fly_rect(from, st.dest, k);
        }
        if k >= 1.0 {
            st.from = None;
            st.rect = st.dest;
        }
    }
    let alpha = if flying { 1.0 } else { ease(k) };

    let id = ui.scope_id().with(("pin", pin.id));
    let img_resp = ui.interact(st.rect, id, Sense::click_and_drag());
    let close_r = close_rect(st.rect);
    let ptr = ui.input(|i| i.pointer.latest_pos());
    let hovered = !flying
        && (img_resp.hovered() || img_resp.dragged() || ptr.is_some_and(|p| st.rect.contains(p)));
    let close_resp = ui.interact(
        close_r,
        id.with("fermer"),
        if hovered {
            Sense::click()
        } else {
            Sense::hover()
        },
    );

    let close = !flying
        && (close_resp.clicked()
            || img_resp.double_clicked()
            || ui.input(|i| i.key_pressed(Key::Escape)));

    if flying {
        // Pendant le trajet, l'image n'est pas encore à prendre.
    } else if !close && img_resp.dragged_by(PointerButton::Primary) {
        let d = img_resp.drag_delta();
        if d != egui::Vec2::ZERO {
            st.rect = drag_rect(st.rect, d, screen);
        }
    }
    if !flying && !close && hovered {
        let dy = ui.input(|i| i.smooth_scroll_delta().y);
        if dy != 0.0 {
            let at = ptr.unwrap_or_else(|| st.rect.center());
            st.rect = zoom_rect(st.rect, pin.orig, screen, dy, at);
        }
    }
    if img_resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if hovered && close_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    } else if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }

    let p = ui.painter();
    let cr = CornerRadius::same(RADIUS as u8);
    if veil {
        p.rect_filled(st.rect, cr, theme.bg.gamma_multiply(alpha));
        p.rect_stroke(
            st.rect,
            cr,
            Stroke::new(1.0, theme.line.gamma_multiply(alpha)),
            StrokeKind::Inside,
        );
        let shift = if st.rect.width() >= 156.0 && st.rect.height() >= 76.0 {
            -10.0
        } else {
            0.0
        };
        text(
            p,
            st.rect.center() + vec2(0.0, shift),
            Align2::CENTER_CENTER,
            ic::EYE_SLASH,
            icon(22.0),
            theme.dim.gamma_multiply(alpha),
        );
        if shift < 0.0 {
            text_clip(
                p,
                st.rect.center() + vec2(0.0, 12.0),
                Align2::CENTER_CENTER,
                "Masquée au partage",
                regular(12.0),
                theme.dim.gamma_multiply(alpha),
                st.rect.width() - 16.0,
            );
        }
    } else {
        p.add(
            egui::epaint::RectShape::filled(st.rect, cr, Color32::WHITE.gamma_multiply(alpha))
                .with_texture(tex.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
        );
    }

    // Le survol est fréquent : la croix s'affiche tout de suite, et s'éteint en fondu.
    let hv = fade(
        ui.ctx(),
        id.with("survol"),
        hovered,
        if hovered { 0.0 } else { 0.12 },
    );
    if hv > 0.01 {
        let on_close = hovered && close_resp.hovered();
        let ch = fade(
            ui.ctx(),
            id.with("croix"),
            on_close,
            if on_close { 0.0 } else { 0.12 },
        );
        // Dès le survol, la croix doit se lire sur une image claire comme sur une image sombre.
        let fill = Color32::from_black_alpha((230.0 * hv * alpha).round() as u8)
            .lerp_to_gamma(LIVE, ch * 0.9);
        p.circle_filled(close_r.center(), close_r.width() / 2.0, fill);
        p.circle_stroke(
            close_r.center(),
            close_r.width() / 2.0,
            Stroke::new(
                1.5,
                Color32::from_white_alpha((220.0 * hv * alpha).round() as u8),
            ),
        );
        text(
            p,
            close_r.center(),
            Align2::CENTER_CENTER,
            ic::X,
            icon(18.0),
            Color32::WHITE.gamma_multiply(hv * alpha),
        );
        if ch > 0.05 && st.rect.width() >= 112.0 {
            let tag = Rect::from_min_max(
                pos2(close_r.left() - 64.0, close_r.top()),
                pos2(close_r.left() - 4.0, close_r.bottom()),
            );
            rr(
                p,
                tag,
                FULL,
                Color32::from_black_alpha((230.0 * ch * alpha).round() as u8),
            );
            text(
                p,
                tag.center(),
                Align2::CENTER_CENTER,
                "Fermer",
                semi(12.0),
                Color32::WHITE.gamma_multiply(ch * alpha),
            );
        }
    }

    if close {
        ui.ctx().request_repaint();
    }
    PinOut {
        rect: st.rect,
        close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: u64) -> Pin {
        Pin {
            id,
            orig: [200, 150],
            image: Arc::new(ColorImage::filled([200, 150], Color32::WHITE)),
            from: None,
            on: String::new(),
        }
    }

    #[test]
    fn taille_de_depart() {
        let screen = [1920.0, 1080.0];
        // Plus petite que 40 % de l'écran : reste à sa taille réelle.
        let r1 = initial_rect([300, 200], screen, 0);
        assert_eq!(r1.size(), vec2(300.0, 200.0));
        // Plus grande que 40 % (768 × 432) : réduite en gardant les proportions.
        let r2 = initial_rect([2000, 1000], screen, 0);
        assert!((r2.width() - 768.0).abs() < 0.1 && (r2.height() - 384.0).abs() < 0.1);
        let r3 = initial_rect([1000, 2000], screen, 0);
        assert!((r3.width() - 216.0).abs() < 0.1 && (r3.height() - 432.0).abs() < 0.1);
    }

    #[test]
    fn limites_et_ancrage_molette() {
        let screen = [1920.0, 1080.0];
        let orig = [400, 300];
        let start = Rect::from_min_size(pos2(400.0, 300.0), vec2(400.0, 300.0));
        let ptr = pos2(500.0, 375.0); // (0.25, 0.25) dans l'image
        let bigger = zoom_rect(start, orig, screen, 100.0, ptr);
        assert!(bigger.width() > start.width());
        let u = (ptr.x - bigger.left()) / bigger.width();
        let v = (ptr.y - bigger.top()) / bigger.height();
        assert!((u - 0.25).abs() < 1e-4 && (v - 0.25).abs() < 1e-4);
        assert!((bigger.width() / bigger.height() - 4.0 / 3.0).abs() < 1e-4);

        // Plafond à l'écran entier, proportions gardées.
        let max_r = zoom_rect(start, orig, screen, 5000.0, ptr);
        assert!((max_r.height() - 1080.0).abs() < 0.1);
        assert!((max_r.width() - 1440.0).abs() < 0.1);

        // Plancher à 80 px, proportions gardées.
        let min_r = zoom_rect(start, orig, screen, -5000.0, ptr);
        assert!((min_r.width() - 80.0).abs() < 0.1);
        assert!((min_r.height() - 60.0).abs() < 0.1);
    }

    #[test]
    fn trajet_depuis_le_bouton() {
        let screen = [1920.0, 1080.0];
        let dest = initial_rect([800, 600], screen, 0);
        let from = Rect::from_min_size(pos2(900.0, 12.0), vec2(72.0, 24.0));
        let start = birth_rect(from, dest, screen);
        assert!((start.center() - from.center()).length() < 1.0);
        assert!(start.width() < dest.width());
        let mid = fly_rect(start, dest, 0.5);
        assert!(mid.width() > start.width() && mid.width() < dest.width());
        let end = fly_rect(start, dest, 1.0);
        assert!((end.min - dest.min).length() < 0.5);
    }

    #[test]
    fn vers_l_ecran_suit_le_zoom() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(40.0, 16.0));
        let a = to_screen(r, 1.2);
        #[cfg(not(windows))]
        assert_eq!(a, [12.0, 24.0, 48.0, 19.2]);
        #[cfg(windows)]
        {
            assert!((a[2] - 48.0).abs() < 0.01 && (a[3] - 19.2).abs() < 0.01);
        }
        let s = crate::state::Shared::demo();
        pin_here(&s, r, 1.2, "HDMI-A-1");
        let d = s.get();
        assert_eq!(d.pin_from, Some(a));
        assert_eq!(d.pin_on, "HDMI-A-1");
    }

    #[test]
    fn trajet_sans_croix() {
        let ctx = egui::Context::default();
        crate::fonts::wear(&ctx);
        let mut pin = sample(9);
        pin.from = Some([900.0, 12.0, 72.0, 24.0]);
        let mut st = PinState::new(0);
        let mut tex = None;
        let theme = Theme::from_seed(Seed::default(), true);
        let draw = |st: &mut PinState, tex: &mut Option<TextureHandle>, t: f64| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))),
                time: Some(t),
                events: vec![egui::Event::PointerMoved(pos2(936.0, 24.0))],
                ..Default::default()
            };
            let mut close = false;
            let mut texts = Vec::new();
            let mut out = ctx.run_ui(raw, |ui| {
                close = draw_pin(ui, &pin, st, tex, &theme, false).close;
            });
            out.textures_delta.clear();
            for p in &out.shapes {
                if let egui::epaint::Shape::Text(t) = &p.shape {
                    texts.push(t.galley.text().to_owned());
                }
            }
            (close, texts)
        };
        let (close, texts) = draw(&mut st, &mut tex, 0.0);
        assert!(!close, "le trajet ne ferme pas l'image");
        assert!(
            texts.iter().all(|t| t != ic::X),
            "la croix attend que l'image soit posée : {texts:?}"
        );
        let _ = draw(&mut st, &mut tex, 0.05);
        let (_, texts) = draw(&mut st, &mut tex, 0.08);
        assert!(
            texts.iter().all(|t| t != ic::X),
            "toujours en vol : {texts:?}"
        );
    }

    #[test]
    fn limite_de_quatre() {
        let s = crate::state::Shared::demo();
        for i in 1..=4 {
            s.pin(sample(i));
        }
        {
            let d = s.get();
            let ids: Vec<u64> = d.pins.iter().map(|p| p.id).collect();
            assert_eq!(ids, [1, 2, 3, 4]);
            assert!(d.toast.is_none());
        }
        // La cinquième remplace la plus ancienne (1) en le disant.
        s.pin(sample(5));
        let d = s.get();
        let ids: Vec<u64> = d.pins.iter().map(|p| p.id).collect();
        assert_eq!(ids, [2, 3, 4, 5]);
        assert!(d.toast.as_ref().is_some_and(|t| t.0.contains("4")));
    }

    #[test]
    fn image_illisible() {
        let missing =
            std::env::temp_dir().join(format!("lucarne-absente-{}.png", std::process::id()));
        let _ = std::fs::remove_file(&missing);
        let e1 = load(&missing).err().expect("fichier absent");
        assert!(e1.contains("introuvable"), "{e1}");

        let bad =
            std::env::temp_dir().join(format!("lucarne-illisible-{}.png", std::process::id()));
        std::fs::write(&bad, b"pas une image").unwrap();
        let e2 = load(&bad).err().expect("image illisible");
        let _ = std::fs::remove_file(&bad);
        assert!(!e2.is_empty(), "{e2}");
    }

    #[test]
    fn poids_max_quatre_mo() {
        let p = std::env::temp_dir().join(format!("lucarne-lourde-{}.png", std::process::id()));
        let buf = image::RgbaImage::from_pixel(2400, 1600, image::Rgba([20, 140, 220, 255]));
        buf.save(&p).unwrap();
        let pin = load(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(pin.orig, [2400, 1600]);
        assert!(pin.image.pixels().len() * 4 <= MAX_BYTES);
    }

    #[test]
    fn survol_croix_anime_jusqu_au_bout() {
        let ctx = egui::Context::default();
        crate::fonts::wear(&ctx);
        let pin = sample(99);
        let mut st = PinState::new(0);
        let mut tex = None;
        let theme = Theme::from_seed(Seed::default(), true);
        let mut t = 0.0;
        let step = |events: Vec<egui::Event>,
                    st: &mut PinState,
                    tex: &mut Option<TextureHandle>,
                    t: &mut f64| {
            *t += 0.016;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                time: Some(*t),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                draw_pin(ui, &pin, st, tex, &theme, false);
            });
            out.textures_delta.clear();
            out
        };
        let _ = step(vec![], &mut st, &mut tex, &mut t);
        let _ = step(vec![], &mut st, &mut tex, &mut t);
        let rest = step(vec![], &mut st, &mut tex, &mut t);
        let rest_shapes = rest.shapes.len();
        let c = st.rect.center();
        let hovered = step(
            vec![egui::Event::PointerMoved(c)],
            &mut st,
            &mut tex,
            &mut t,
        );
        assert!(
            hovered.shapes.len() > rest_shapes,
            "la croix doit apparaître au survol"
        );
        let mut last_delay = None;
        for _ in 0..30 {
            let o = step(vec![], &mut st, &mut tex, &mut t);
            last_delay = o.viewport_output.values().map(|v| v.repaint_delay).min();
        }
        // Une fois stabilisé, aucun redessin continu.
        assert!(
            last_delay.is_some_and(|d| d > std::time::Duration::from_secs(1)),
            "dernier délai trop court: {last_delay:?}"
        );
        let gone = step(vec![egui::Event::PointerGone], &mut st, &mut tex, &mut t);
        for _ in 0..20 {
            let _ = step(vec![], &mut st, &mut tex, &mut t);
        }
        let after = step(vec![], &mut st, &mut tex, &mut t);
        let _ = gone;
        assert!(
            after.shapes.len() <= rest_shapes + 1,
            "après le départ du pointeur, la croix doit disparaître"
        );
        assert!(
            after
                .viewport_output
                .values()
                .map(|v| v.repaint_delay)
                .min()
                .is_some_and(|d| d > std::time::Duration::from_secs(1)),
            "au repos après le survol, pas de redessin continu"
        );
    }

    #[test]
    fn croix_lisible_au_survol() {
        let r = close_rect(Rect::from_min_size(pos2(100.0, 80.0), vec2(400.0, 240.0)));
        assert!(r.width() >= 32.0 && r.height() >= 32.0);
        assert!(r.right() <= 500.0 && r.top() >= 80.0);
    }
}
