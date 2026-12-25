//! Primitives visuelles partagées par la barre et les outils.
use crate::{icons as ic, theme::*, theme::Theme};
use egui::*;

/// Ressort amorti, intégré analytiquement (stable quel que soit le pas de temps).
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub to: f32,
}
impl Spring {
    pub fn new(x: f32) -> Self {
        Self { x, v: 0.0, to: x }
    }
    /// `k` : raideur (rad/s) ; `z` : amortissement (1 = critique, <1 = léger rebond).
    pub fn step(&mut self, dt: f32, k: f32, z: f32) -> f32 {
        let d = self.x - self.to;
        if d.abs() < 0.02 && self.v.abs() < 0.5 {
            self.x = self.to;
            self.v = 0.0;
            return self.x;
        }
        if z >= 1.0 {
            let e = (-k * dt).exp();
            let b = self.v + k * d;
            self.x = self.to + (d + b * dt) * e;
            self.v = (self.v - k * b * dt) * e;
        } else {
            let w = k * (1.0 - z * z).sqrt();
            let e = (-z * k * dt).exp();
            let (s, c) = (w * dt).sin_cos();
            let b = (self.v + z * k * d) / w;
            self.x = self.to + e * (d * c + b * s);
            self.v = e * ((b * w - z * k * d) * c - (d * w + z * k * b) * s);
        }
        self.x
    }
    pub fn done(&self) -> bool {
        self.x == self.to && self.v == 0.0
    }
}

/// Rectangle animé : centre x, haut, largeur, hauteur.
#[derive(Clone, Copy, Debug)]
pub struct SpringRect([Spring; 4]);
impl SpringRect {
    pub fn new(r: Rect) -> Self {
        Self([r.center().x, r.top(), r.width(), r.height()].map(Spring::new))
    }
    pub fn to(&mut self, r: Rect) {
        for (s, v) in self.0.iter_mut().zip([r.center().x, r.top(), r.width(), r.height()]) {
            s.to = v;
        }
    }
    pub fn step(&mut self, dt: f32) {
        let grow = self.0[3].to > self.0[3].x;
        let (k, z) = if grow { (19.0, 0.78) } else { (24.0, 0.95) };
        for s in &mut self.0 {
            s.step(dt, k, z);
        }
    }
    pub fn rect(&self) -> Rect {
        let [cx, t, w, h] = self.0.map(|s| s.x);
        Rect::from_min_size(pos2(cx - w / 2.0, t), vec2(w.max(1.0), h.max(1.0)))
    }
    pub fn done(&self) -> bool {
        self.0.iter().all(Spring::done)
    }
}

pub fn text(p: &Painter, pos: Pos2, a: Align2, s: impl ToString, f: FontId, c: Color32) -> Rect {
    p.text(pos, a, s, f, c)
}

/// Texte sur une ligne, tronqué par « … ».
pub fn text_clip(p: &Painter, pos: Pos2, a: Align2, s: &str, f: FontId, c: Color32, w: f32) -> Rect {
    // Aucun signe ne fait moins d'un pixel : inutile de mettre en page un mégaoctet pour en montrer une ligne.
    let s = s.chars().take(w.max(1.0) as usize + 8).map(|c| if c == '\n' { ' ' } else { c }).collect();
    let mut job = text::LayoutJob::simple_singleline(s, f, c);
    job.wrap = text::TextWrapping { max_width: w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = p.layout_job(job);
    let r = a.anchor_size(pos, g.size());
    p.galley(r.min, g, c);
    r
}

pub fn width(p: &Painter, s: &str, f: FontId) -> f32 {
    p.layout_no_wrap(s.to_owned(), f, Color32::WHITE).size().x
}

pub fn rr(p: &Painter, r: Rect, radius: f32, c: Color32) {
    p.rect_filled(r, CornerRadius::same(radius.min(r.height() / 2.0).min(127.0) as u8), c);
}

/// Fond d'un îlot : ombre douce, aplat, liseré.
pub fn island(p: &Painter, r: Rect, radius: f32, t: &Theme, lift: f32) {
    let cr = CornerRadius::same(radius.min(r.height() / 2.0) as u8);
    let shadow = epaint::Shadow {
        offset: [0, (2.0 + 8.0 * lift) as i8],
        blur: (8.0 + 26.0 * lift) as u8,
        spread: 0,
        color: Color32::from_black_alpha(if t.dark { 90 } else { 45 }),
    };
    p.add(shadow.as_shape(r, cr));
    p.rect_filled(r, cr, t.bg);
    p.rect_stroke(r, cr, Stroke::new(1.0, t.line.gamma_multiply(0.7)), StrokeKind::Inside);
}

/// Contour d'un rectangle arrondi : points et normales, dans le sens horaire.
fn outline(r: Rect, rad: f32) -> Vec<(Pos2, Vec2)> {
    let n = 14;
    let mut v = Vec::with_capacity(4 * (n + 1));
    for (c, a0) in [(pos2(r.left() + rad, r.top() + rad), 2.0f32), (pos2(r.right() - rad, r.top() + rad), 3.0), (pos2(r.right() - rad, r.bottom() - rad), 0.0), (pos2(r.left() + rad, r.bottom() - rad), 1.0)] {
        for i in 0..=n {
            let a = (a0 + i as f32 / n as f32) * std::f32::consts::FRAC_PI_2;
            let d = vec2(a.cos(), a.sin());
            v.push((c + d * rad, d));
        }
    }
    // Les côtés droits sont découpés aussi : un reflet doit pouvoir y glisser.
    let mut w = Vec::with_capacity(v.len() * 2);
    for i in 0..v.len() {
        let ((a, d), (b, _)) = (v[i], v[(i + 1) % v.len()]);
        w.push((a, d));
        let k = ((b - a).length() / 22.0).min(60.0) as usize;
        if k > 1 { let e = vec2(d.x.round(), d.y.round()); for j in 1..k { w.push((a + (b - a) * (j as f32 / k as f32), e)) } }
    }
    w
}
/// Vitre épaisse. Le flou vient du compositeur ; ici la teinte, la tranche et ses reflets.
/// `light` : d'où vient la lumière.
pub fn pane(p: &Painter, r: Rect, radius: f32, t: &Theme, lift: f32, light: Vec2) {
    let rad = radius.min(r.height() / 2.0).min(r.width() / 2.0).max(0.5);
    let cr = CornerRadius::same(rad.min(120.0) as u8);
    p.add(epaint::Shadow { offset: [0, (2.0 + 8.0 * lift) as i8], blur: (10.0 + 22.0 * lift) as u8, spread: 0, color: Color32::from_black_alpha(if t.dark { 46 } else { 26 }) }.as_shape(r, cr));
    let edge = outline(r, rad);
    let n = edge.len() as u32;
    // Corps : un peu plus clair en haut, comme une surface bombée.
    let shine = if t.dark { 0.055 } else { 0.30 };
    let body = |y: f32| { let k = ((y - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0); over(t.bg, Color32::from_white_alpha((255.0 * shine * (1.0 - k).powi(2)) as u8)) };
    let mut m = Mesh::default();
    m.colored_vertex(r.center(), body(r.center().y));
    for (q, _) in &edge { m.colored_vertex(*q, body(q.y)) }
    for i in 0..n { m.add_triangle(0, 1 + i, 1 + (i + 1) % n) }
    p.add(m);
    // Tranche : la lumière accroche le bord qui lui fait face, et ressort plus faible en face.
    let l = light.normalized();
    let half = r.size() / 2.0;
    // Le reflet principal, et son écho de l'autre côté : deux taches qui glissent le long du bord.
    let (hit, reach) = (l * half, (half.x * 0.9).max(half.y).max(30.0));
    let spot = |q: Pos2, s: f32| (-((q - r.center()) - hit * s).length_sq() / (reach * reach) * 1.6).exp();
    let ring = |loops: &[(f32, f32)]| {
        let mut m = Mesh::default();
        for (q, d) in &edge {
            let f = d.dot(l);
            let k = 0.15 + 0.95 * f.max(0.0).sqrt() * spot(*q, 1.0) + 0.55 * (-f).max(0.0) * spot(*q, -1.0);
            let tone = Color32::WHITE.lerp_to_gamma(t.accent, 0.35 * (-f).max(0.0));
            for (off, a) in loops { m.colored_vertex(*q + *d * *off, tone.gamma_multiply(a * k)) }
        }
        let w = loops.len() as u32;
        for i in 0..n {
            let j = (i + 1) % n;
            for s in 0..w - 1 { let (a, b, c, e) = (i * w + s, j * w + s, i * w + s + 1, j * w + s + 1); m.add_triangle(a, b, c); m.add_triangle(b, e, c) }
        }
        p.add(m);
    };
    let bright = if t.dark { 0.78 } else { 0.95 };
    let deep = 9.0f32.min(rad * 0.6).max(1.0);
    ring(&[(0.6, 0.0), (-0.3, bright), (-1.1, bright), (-1.9, 0.0)]);
    ring(&[(0.0, bright * 0.34), (-deep * 0.35, bright * 0.11), (-deep, 0.0)]);
}
/// Pose une couleur translucide sur une autre (alpha prémultiplié).
fn over(a: Color32, b: Color32) -> Color32 {
    let k = 255 - b.a() as u32;
    let f = |x: u8, y: u8| (x as u32 * k / 255 + y as u32).min(255) as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// Rayons emboîtés : panneau 28, carte 14 (posée à 14 du bord), commande 10.
pub const R_PANEL: f32 = 28.0;
/// Filet entre deux compartiments.
pub fn sep(p: &Painter, x: f32, y: f32, t: &Theme) { p.vline(x, y - 8.0..=y + 8.0, Stroke::new(1.0, t.line)); }

/// Zone cliquable avec survol animé ; renvoie (réponse, survol 0..1).
pub fn hot(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> (Response, f32) {
    let id = ui.scope_id().with(id);
    let resp = ui.interact(r, id, Sense::click());
    let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    (resp, h)
}

/// Comme `hot`, avec du relief : la zone se soulève au survol, s'enfonce au clic et rebondit en revenant.
pub fn tap(ui: &Ui, r: &mut Rect, id: impl std::hash::Hash + std::fmt::Debug) -> (Response, f32) {
    let (resp, h) = hot(ui, *r, id);
    let key = resp.id.with("ressort");
    let mut s = ui.data(|d| d.get_temp::<Spring>(key)).unwrap_or(Spring::new(0.0));
    s.to = if resp.is_pointer_button_down_on() { 100.0 } else if resp.hovered() { -28.0 } else { 0.0 };
    if !s.done() {
        s.step(ui.input(|i| i.stable_dt).min(0.05), 26.0, 0.5);
        ui.ctx().request_repaint();
        ui.data_mut(|d| d.insert_temp(key, s));
    }
    // Deux points et demi au plus, quelle que soit la taille : net sur une tuile, discret sur une ligne.
    *r = r.expand(-s.x * 0.025).translate(vec2(0.0, (s.x * 0.03).min(0.0)));
    (resp, h)
}
/// Barre de lecture : grossit au survol ; un clic ou un glissement renvoie la nouvelle position.
pub fn seek(ui: &Ui, r: Rect, pos: f64, len: f64, c: Color32, t: &Theme, id: &str) -> Option<f64> {
    let id = ui.scope_id().with(id);
    let resp = ui.interact(r.expand2(vec2(0.0, 8.0)), id, Sense::click_and_drag());
    let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered() || resp.dragged(), 0.12);
    let at = resp.interact_pointer_pos().map(|m| ((m.x - r.left()) / r.width()).clamp(0.0, 1.0));
    let k = at.filter(|_| resp.dragged()).unwrap_or((pos / len).clamp(0.0, 1.0) as f32);
    let p = ui.painter();
    let b = r.expand2(vec2(0.0, 1.5 * h));
    rr(p, b, 5.0, t.raised);
    let x = egui::lerp(b.left()..=b.right(), k);
    rr(p, b.with_max_x(x), 5.0, c);
    p.circle_filled(pos2(x, b.center().y), 7.0 * h, t.text);
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand) }
    at.filter(|_| resp.clicked() || resp.drag_stopped()).map(|k| k as f64 * len)
}

pub fn icon_btn(ui: &Ui, c: Pos2, size: f32, glyph: &str, t: &Theme, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    let r = Rect::from_center_size(c, Vec2::splat(size + 14.0));
    let (resp, h) = hot(ui, r, id);
    rr(ui.painter(), r, 99.0, t.raised.gamma_multiply(h));
    text(ui.painter(), c, Align2::CENTER_CENTER, glyph, icon(size), t.text);
    resp
}

/// Bouton (plein si `primary`), placé à la suite dans l'Ui.
pub fn button(ui: &mut Ui, glyph: &str, label: &str, primary: bool, t: &Theme) -> Response {
    let f = semi(13.0);
    let lw = if label.is_empty() { 0.0 } else { width(ui.painter(), label, f.clone()) };
    let iw = if glyph.is_empty() { 0.0 } else { 16.0 };
    let gap = if lw > 0.0 && iw > 0.0 { 7.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(lw + iw + gap + 22.0, 32.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let (bg, fg) = if primary { (t.accent.lerp_to_gamma(t.text, h * 0.15), t.on_accent) } else { (t.raised.gamma_multiply(0.55 + 0.45 * h), t.text) };
    let p = ui.painter();
    rr(p, r, 10.0, bg);
    if iw > 0.0 {
        text(p, pos2(r.left() + 19.0, r.center().y), Align2::CENTER_CENTER, glyph, icon(18.0), fg);
    }
    if lw > 0.0 {
        text(p, pos2(r.left() + 11.0 + iw + gap, r.center().y), Align2::LEFT_CENTER, label, f, fg);
    }
    resp
}

/// Curseur épais, façon îlot. Renvoie la nouvelle valeur si elle change.
pub fn slider(ui: &Ui, r: Rect, v: f32, glyph: &str, t: &Theme, id: &str) -> Option<f32> {
    let id = ui.scope_id().with(id);
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let shown = ui.ctx().animate_value_with_time(id.with("v"), v, if resp.dragged() { 0.0 } else { 0.12 });
    let p = ui.painter();
    rr(p, r, 14.0, t.surface);
    let mut fill = r;
    fill.set_width((r.width() * shown.clamp(0.0, 1.0)).max(r.height()));
    rr(p, fill, 14.0, t.accent);
    text(p, pos2(r.left() + r.height() / 2.0, r.center().y), Align2::CENTER_CENTER, glyph, icon_fill(18.0), t.on_accent);
    let over = shown > 0.88;
    text(p, r.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, format!("{:.0}", v * 100.0), semi(12.0), if over { t.on_accent } else { t.dim });
    if (resp.dragged() || resp.clicked())
        && let Some(m) = resp.interact_pointer_pos()
    {
        return Some(((m.x - r.left()) / r.width()).clamp(0.0, 1.0));
    }
    if resp.hovered() {
        let d = ui.input(|i| i.smooth_scroll_delta().y);
        if d != 0.0 {
            return Some((v + d / 900.0).clamp(0.0, 1.0));
        }
    }
    None
}

pub fn toggle(ui: &mut Ui, on: &mut bool, t: &Theme) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let k = ui.ctx().animate_bool_with_time(resp.id, *on, 0.16);
    let p = ui.painter();
    rr(p, r, 10.0, t.raised.lerp_to_gamma(t.accent, k));
    p.circle_filled(pos2(egui::lerp(r.left() + 12.0..=r.right() - 12.0, k), r.center().y), 8.5, t.text.lerp_to_gamma(t.on_accent, k));
    resp
}

/// Courbe remplie, dessinée en un seul maillage. `v` dans 0..=1.
pub fn sparkline(p: &Painter, r: Rect, v: &[f32], c: Color32) {
    if v.len() < 2 {
        return;
    }
    let pt = |i: usize| {
        pos2(
            egui::lerp(r.left()..=r.right(), i as f32 / (v.len() - 1) as f32),
            egui::lerp(r.bottom()..=r.top(), v[i].clamp(0.0, 1.0)),
        )
    };
    let mut m = Mesh::default();
    for i in 0..v.len() {
        let q = pt(i);
        m.colored_vertex(q, c.gamma_multiply(0.32));
        m.colored_vertex(pos2(q.x, r.bottom()), c.gamma_multiply(0.02));
        if i > 0 {
            let k = i as u32 * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(m);
    p.line((0..v.len()).map(pt).collect(), Stroke::new(1.8, c));
}

pub fn ring(p: &Painter, c: Pos2, radius: f32, frac: f32, w: f32, fg: Color32, bg: Color32) {
    let frac = frac.clamp(0.0, 1.0);
    p.circle_stroke(c, radius, Stroke::new(w, bg));
    let n = (frac * 64.0).ceil() as usize;
    if n > 0 {
        let pts = (0..=n)
            .map(|i| {
                let a = frac * std::f32::consts::TAU * i as f32 / n as f32 - std::f32::consts::FRAC_PI_2;
                c + radius * vec2(a.cos(), a.sin())
            })
            .collect();
        p.line(pts, Stroke::new(w, fg));
    }
}

/// Image recadrée façon « cover » avec coins arrondis.
pub fn cover(p: &Painter, r: Rect, radius: f32, tex: &TextureHandle, alpha: f32) {
    let s = tex.resolution_vec2();
    let k = (r.width() / s.x).max(r.height() / s.y);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(r.width() / (s.x * k), r.height() / (s.y * k)));
    p.add(epaint::RectShape::filled(r, CornerRadius::same(radius as u8), Color32::WHITE.gamma_multiply(alpha)).with_texture(tex.id(), uv));
}

pub fn kind_icon(path: &std::path::Path, dir: bool) -> &'static str {
    if dir {
        return ic::FOLDER;
    }
    let e = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match e.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "avif" | "heic" | "ico" | "tiff" => ic::FILE_IMAGE,
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "aac" => ic::FILE_AUDIO,
        "mp4" | "mkv" | "webm" | "mov" | "avi" => ic::FILE_VIDEO,
        "pdf" => ic::FILE_PDF,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" => ic::FILE_ZIP,
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go" | "java" | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "sh" | "fish" | "lua" | "cs" | "php" | "rb" => ic::FILE_CODE,
        "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "log" | "csv" | "xlsx" | "ods" => ic::FILE_TEXT,
        "exe" | "msi" | "appimage" => ic::APP_WINDOW,
        _ => ic::FILE,
    }
}

pub fn human(n: u64) -> String {
    const U: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    let mut x = n as f64;
    let mut i = 0;
    while x >= 1000.0 && i < 4 {
        x /= 1024.0;
        i += 1;
    }
    if i == 0 || x >= 100.0 { format!("{x:.0} {}", U[i]) } else { format!("{x:.1} {}", U[i]).replace('.', ",") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ressort_converge_et_reste_stable() {
        for z in [0.7, 1.0] {
            for dt in [0.004, 0.016, 0.2] {
                let mut s = Spring::new(0.0);
                s.to = 100.0;
                for _ in 0..(3.0 / dt) as usize {
                    s.step(dt, 20.0, z);
                    assert!(s.x.abs() < 200.0);
                }
                assert!(s.done(), "z={z} dt={dt} {s:?}");
            }
        }
    }
    /// Une seule échelle pour toute l'interface : aucune taille inventée au passage.
    #[test]
    fn echelle_unique() {
        let mut bad = vec![];
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(d).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() { dirs.push(f); continue }
                if f.ends_with("theme.rs") { continue }
                let s = std::fs::read_to_string(&f).unwrap();
                for (names, ok) in [(&["semi(", "regular(", "display("][..], &[10.0, 12.0, 13.0, 15.0, 20.0, 28.0, 46.0][..]), (&["icon(", "icon_fill("][..], &[12.0, 14.0, 18.0, 22.0, 28.0, 44.0, 56.0][..])] {
                    for n in names { for x in s.split(n).skip(1) { if let Some(v) = x.split(')').next().and_then(|v| v.parse::<f32>().ok()) && !ok.contains(&v) { bad.push(format!("{} {n}{v})", f.display())) } } }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    #[test]
    fn tailles() {
        assert_eq!(human(900), "900 o");
        assert_eq!(human(1536), "1,5 Ko");
        assert_eq!(human(5 << 30), "5,0 Go");
    }
}
