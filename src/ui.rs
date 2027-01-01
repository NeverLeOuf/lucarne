//! Primitives visuelles partagées par la barre et les outils.
use crate::{icons as ic, theme::Theme, theme::*};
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
    /// `k` : raideur (rad/s) ; `z` : amortissement (1 = critique, <1 = léger rebond). L'allure choisie s'y applique.
    pub fn step(&mut self, dt: f32, k: f32, z: f32) -> f32 {
        let pace = pace();
        if pace.kind == Motion::Off {
            (self.x, self.v) = (self.to, 0.0);
            return self.x;
        }
        let dt = dt * pace.speed;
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
        // Dès que l'écart ne se voit plus, le ressort est posé : plus rien à redessiner.
        self.settle(0.02, 0.5);
        self.x
    }
    pub fn done(&self) -> bool {
        self.x == self.to && self.v == 0.0
    }
    fn near(&self, gap: f32, speed: f32) -> bool {
        (self.x - self.to).abs() < gap && self.v.abs() < speed
    }
    /// Pose ce qui est assez près et assez lent pour que l'œil n'y voie plus rien.
    fn settle(&mut self, gap: f32, speed: f32) {
        if self.near(gap, speed) {
            (self.x, self.v) = (self.to, 0.0)
        }
    }
    /// Avance, puis pose. Vrai quand plus aucune image n'est utile.
    pub fn rest(&mut self, dt: f32, k: f32, z: f32, gap: f32, speed: f32) -> bool {
        if !self.done() {
            self.step(dt, k, z);
            self.settle(gap, speed);
        }
        self.done()
    }
}

/// Allure des animations : vives, calmes (sans rebond ni détour) ou coupées.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion {
    Lively,
    Off,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pace {
    pub kind: Motion,
    pub speed: f32,
}
thread_local! { static PACE: std::cell::Cell<Pace> = const { std::cell::Cell::new(Pace { kind: Motion::Lively, speed: 1.0 }) }; }
/// Tout le dessin se fait sur un seul fil : l'allure y est posée au début de chaque image.
pub fn set_pace(p: Pace) {
    PACE.set(p)
}
pub fn pace() -> Pace {
    PACE.get()
}

/// Une valeur qui rejoint `to` en `secs` environ, sans à-coup : un ressort amorti qu'on peut détourner en route, il garde
/// son élan. Première fois : elle y est déjà. Animations coupées : elle y est toujours.
pub fn glide(ctx: &Context, id: Id, to: f32, secs: f32) -> f32 {
    if secs <= 0.0 || pace().kind == Motion::Off {
        ctx.data_mut(|d| d.insert_temp(id, (Spring::new(to * 100.0), 0u64)));
        return to;
    }
    let (n, dt) = (
        ctx.cumulative_frame_nr(),
        ctx.input(|i| i.stable_dt).min(0.05),
    );
    let (mut s, seen) = ctx
        .data(|d| d.get_temp::<(Spring, u64)>(id))
        .unwrap_or((Spring::new(to * 100.0), n));
    s.to = to * 100.0;
    // Demandée deux fois dans la même image, elle n'avance qu'une fois. 4,7 : à 95 % du chemin au temps dit.
    if seen != n && !s.done() {
        s.step(dt, 4.7 / secs, 1.0);
        // La fin d'un ressort ne se voit plus, mais redessinerait encore longtemps.
        s.settle(0.3, 4.0)
    }
    if !s.done() {
        ctx.request_repaint()
    }
    ctx.data_mut(|d| d.insert_temp(id, (s, n)));
    s.x / 100.0
}
/// La même, pour une place en pixels : au tiers de pixel près, elle est arrivée.
pub fn glide_px(ctx: &Context, id: Id, to: f32, secs: f32) -> f32 {
    glide(ctx, id, to / 100.0, secs) * 100.0
}
/// L'entrée de tout ce qui arrive : part vite, se pose doucement. Au plus près de cubic-bezier(.22, .8, .2, 1).
pub fn ease(k: f32) -> f32 {
    1.0 - (1.0 - k.clamp(0.0, 1.0)).powi(4)
}
/// Ce qui s'allume et s'éteint, de 0 à 1.
pub fn fade(ctx: &Context, id: Id, on: bool, secs: f32) -> f32 {
    glide(ctx, id, on as u8 as f32, secs).clamp(0.0, 1.0)
}
/// La sélection qui passe d'un choix à l'autre : le bord de devant part vite, l'autre le rattrape. Elle s'étire en route
/// et ne quitte jamais l'écran : on voit d'où elle vient.
pub fn slide(ctx: &Context, id: Id, to: Rangef) -> Rangef {
    let was = ctx
        .data(|d| d.get_temp::<f32>(id.with("vers")))
        .unwrap_or(to.min);
    let right = ctx
        .data(|d| d.get_temp::<bool>(id.with("sens")))
        .unwrap_or(true);
    let right = if (to.min - was).abs() > 0.5 {
        to.min > was
    } else {
        right
    };
    ctx.data_mut(|d| {
        d.insert_temp(id.with("vers"), to.min);
        d.insert_temp(id.with("sens"), right)
    });
    let (front, back) = (0.13, 0.26);
    Rangef::new(
        glide_px(
            ctx,
            id.with("gauche"),
            to.min,
            if right { back } else { front },
        ),
        glide_px(
            ctx,
            id.with("droite"),
            to.max,
            if right { front } else { back },
        ),
    )
}
/// Part d'une case sous la sélection : son mot s'éclaire quand elle passe dessus, pas avant.
pub fn under(cell: Rangef, sel: Rangef) -> f32 {
    ((cell.max.min(sel.max) - cell.min.max(sel.min)) / cell.span().max(1.0)).clamp(0.0, 1.0)
}

/// Rectangle animé : centre x, haut, largeur, hauteur.
#[derive(Clone, Copy, Debug)]
pub struct SpringRect([Spring; 4]);
impl SpringRect {
    pub fn new(r: Rect) -> Self {
        Self([r.center().x, r.top(), r.width(), r.height()].map(Spring::new))
    }
    pub fn to(&mut self, r: Rect) {
        for (s, v) in self
            .0
            .iter_mut()
            .zip([r.center().x, r.top(), r.width(), r.height()])
        {
            s.to = v;
        }
    }
    pub fn step(&mut self, dt: f32) {
        let grow = self.0[3].to > self.0[3].x;
        self.step_with(dt, if grow { (19.0, 0.78) } else { (24.0, 0.95) });
    }
    pub fn step_with(&mut self, dt: f32, (k, z): (f32, f32)) {
        for s in &mut self.0 {
            s.step(dt, k, z);
        }
        // Les quatre à la fois : un bord posé seul ferait un accroc.
        if self.0.iter().all(|s| s.near(0.25, 6.0)) {
            for s in &mut self.0 {
                (s.x, s.v) = (s.to, 0.0)
            }
        }
    }
    /// Quelque chose vient de s'y poser : il s'enfonce à peine, s'élargit d'autant, et revient.
    pub fn land(&mut self) {
        self.0[2].v += 150.0;
        self.0[3].v -= 110.0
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
pub fn text_clip(
    p: &Painter,
    pos: Pos2,
    a: Align2,
    s: &str,
    f: FontId,
    c: Color32,
    w: f32,
) -> Rect {
    // Aucun signe ne fait moins d'un pixel : inutile de mettre en page un mégaoctet pour en montrer une ligne.
    let s = s
        .chars()
        .take(w.max(1.0) as usize + 8)
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect();
    let mut job = text::LayoutJob::simple_singleline(s, f, c);
    job.wrap = text::TextWrapping {
        max_width: w.max(1.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let g = p.layout_job(job);
    // Une pilule qui s'ouvre à peine : pas de « … » posé hors de sa place, le texte vient avec elle.
    let bare = g.rows.first().is_none_or(|r| r.glyphs.len() <= 1);
    if g.elided && bare && g.size().x > w + 1.0 {
        return a.anchor_size(pos, Vec2::ZERO);
    }
    let r = a.anchor_size(pos, g.size());
    p.galley(r.min, g, c);
    r
}

pub fn width(p: &Painter, s: &str, f: FontId) -> f32 {
    p.layout_no_wrap(s.to_owned(), f, Color32::WHITE).size().x
}

pub fn rr(p: &Painter, r: Rect, radius: f32, c: Color32) {
    p.rect_filled(
        r,
        CornerRadius::same(radius.min(r.height() / 2.0).min(127.0) as u8),
        c,
    );
}

/// Fond d'un îlot : ombre douce, aplat, liseré. L'ombre s'allège sous un fond translucide, qu'elle salirait ;
/// le verre porte un liseré clair, égal tout autour.
pub fn island(p: &Painter, r: Rect, radius: f32, t: &Theme, lift: f32) {
    let cr = CornerRadius::same(radius.min(r.height() / 2.0) as u8);
    let shadow = epaint::Shadow {
        offset: [0, (2.0 + 8.0 * lift) as i8],
        blur: (8.0 + 26.0 * lift) as u8,
        spread: 0,
        color: Color32::from_black_alpha(
            ((if t.dark { 90.0 } else { 45.0 })
                * (t.bg.a() as f32 / 255.0).powi(if t.dark { 1 } else { 3 })) as u8,
        ),
    };
    p.add(shadow.as_shape(r, cr));
    p.rect_filled(r, cr, t.bg);
    if t.bg.a() > 242 {
        p.rect_stroke(
            r,
            cr,
            Stroke::new(1.0, t.line.gamma_multiply(0.7)),
            StrokeKind::Inside,
        );
    } else {
        rim(p, r, cr, t.dark)
    }
}
/// Tranche d'une plaque dépolie : claire en haut, là où tombe la lumière, presque éteinte en bas. Ni reflet ni relief.
pub fn rim(p: &Painter, r: Rect, cr: CornerRadius, dark: bool) {
    // Un îlot qui naît ou s'efface n'a pas encore d'intérieur : son contour n'aurait pas de sens.
    if !(r.width() > 2.0 && r.height() > 2.0) {
        return;
    }
    let mut v = vec![];
    epaint::tessellator::path::rounded_rectangle(
        &mut v,
        epaint::RoundedRect::new(r.shrink(0.5), cr),
    );
    let (top, low) = if dark { (62.0, 14.0) } else { (190.0, 60.0) };
    // Sur un grand panneau, la lumière s'arrête vite : le bas ne doit pas dépendre de la hauteur.
    let fade = r.height().min(120.0);
    p.add(epaint::PathShape {
        points: v,
        closed: true,
        fill: Color32::TRANSPARENT,
        stroke: epaint::PathStroke::new_uv(1.0, move |b, q| {
            Color32::from_white_alpha(
                lerp(top..=low, ((q.y - b.top()) / fade).clamp(0.0, 1.0)) as u8
            )
        }),
    });
}

/// Les rayons, et il n'y en a pas d'autres : ce qu'on presse, ce qui regroupe, ce qui s'ouvre. Le reste est tout rond.
pub const R_CTRL: f32 = 8.0;
pub const R_CARD: f32 = 12.0;
pub const R_PANEL: f32 = 16.0;
pub const FULL: f32 = 99.0;
/// Filet entre deux compartiments.
pub fn sep(p: &Painter, x: f32, y: f32, t: &Theme) {
    p.vline(x, y - 8.0..=y + 8.0, Stroke::new(1.0, t.line));
}

/// Zone cliquable avec survol animé ; renvoie (réponse, survol 0..1).
pub fn hot(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> (Response, f32) {
    let id = ui.scope_id().with(id);
    let resp = ui.interact(r, id, Sense::click());
    let h = fade(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    (resp, h)
}

/// Bouton qu'on presse : il rentre à 97 % en un dixième de seconde, puis revient.
fn press(ui: &Ui, resp: &Response, r: Rect) -> Rect {
    shrunk(
        r,
        fade(
            ui.ctx(),
            resp.id.with("appui"),
            resp.is_pointer_button_down_on(),
            0.10,
        ),
    )
}
/// Une zone réduite à 97 %, de quatre points au plus : une longue ligne ne doit pas s'écrouler.
fn shrunk(r: Rect, k: f32) -> Rect {
    r.shrink2(
        (r.size() * 0.015)
            .min(Vec2::splat(4.0))
            .max(Vec2::splat(1.0))
            * k,
    )
}
/// Comme `hot`, avec du relief : la zone se soulève au survol, s'enfonce au clic et rebondit en revenant.
pub fn tap(ui: &Ui, r: &mut Rect, id: impl std::hash::Hash + std::fmt::Debug) -> (Response, f32) {
    let (resp, h) = hot(ui, *r, id);
    let key = resp.id.with("ressort");
    let mut s = ui
        .data(|d| d.get_temp::<Spring>(key))
        .unwrap_or(Spring::new(0.0));
    s.to = if resp.is_pointer_button_down_on() {
        100.0
    } else if resp.hovered() {
        -28.0
    } else {
        0.0
    };
    if !s.done() {
        s.step(ui.input(|i| i.stable_dt).min(0.05), 26.0, 0.5);
        ui.ctx().request_repaint();
        ui.data_mut(|d| d.insert_temp(key, s));
    }
    if resp.clicked() {
        glow(ui, &resp, *r, 14.0)
    }
    *r = shrunk(*r, s.x / 100.0).translate(vec2(0.0, (s.x * 0.03).min(0.0)));
    (resp, h)
}
/// Lumière qui part du point touché et se perd dans la zone.
#[derive(Clone, Copy)]
struct Glow {
    rect: Rect,
    radius: f32,
    at: Pos2,
    clip: Rect,
    t0: f64,
}
fn glow_id() -> Id {
    Id::unique("lueur")
}
pub fn glow(ui: &Ui, resp: &Response, rect: Rect, radius: f32) {
    if pace().kind != Motion::Lively {
        return;
    }
    let g = Glow {
        rect,
        radius,
        at: rect.clamp(resp.interact_pointer_pos().unwrap_or(rect.center())),
        clip: ui.clip_rect(),
        t0: ui.input(|i| i.time),
    };
    ui.data_mut(|d| d.insert_temp(glow_id(), g));
    ui.ctx().request_repaint();
}
/// Ce qui était sous le doigt a disparu : sa lumière aussi.
pub fn drop_glow(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Glow>(glow_id()))
}
/// À appeler en dernier : la lueur se pose sur ce qui vient d'être dessiné.
pub fn draw_glow(ui: &Ui, t: &Theme) {
    let Some(g) = ui.data(|d| d.get_temp::<Glow>(glow_id())) else {
        return;
    };
    let k = (ui.input(|i| i.time) - g.t0) as f32 * pace().speed / 0.45;
    if k >= 1.0 {
        return drop_glow(ui.ctx());
    }
    ui.ctx().request_repaint();
    let reach = g.rect.size().length() * (1.0 - (1.0 - k).powi(3)).max(0.05);
    ui.painter().with_clip_rect(g.clip).add(glow_mesh(
        g.rect,
        g.radius,
        g.at,
        reach,
        t.text.gamma_multiply(0.26 * (1.0 - k).powf(1.4)),
    ));
}
/// Halo découpé au contour arrondi. Le contour est convexe : un éventail depuis le point touché suffit.
fn glow_mesh(r: Rect, radius: f32, at: Pos2, reach: f32, c: Color32) -> Mesh {
    const RINGS: u32 = 6;
    let q = radius.min(r.height() / 2.0).min(r.width() / 2.0);
    let i = r.shrink(q);
    let mut edge = vec![];
    for (o, a0) in [
        (i.right_bottom(), 0.0f32),
        (i.left_bottom(), 90.0),
        (i.left_top(), 180.0),
        (i.right_top(), 270.0),
    ] {
        for n in 0..=8 {
            edge.push(o + q * Vec2::angled((a0 + n as f32 * 11.25).to_radians()))
        }
    }
    let mut m = Mesh::default();
    m.colored_vertex(at, c);
    for e in &edge {
        for n in 1..=RINGS {
            let f = n as f32 / RINGS as f32;
            let d = (*e - at).length().min(reach * f);
            m.colored_vertex(
                at + (*e - at).normalized() * d,
                c.gamma_multiply((1.0 - d / reach).clamp(0.0, 1.0).powi(2)),
            );
        }
    }
    let len = edge.len() as u32;
    for e in 0..len {
        let (a, b) = (1 + e * RINGS, 1 + (e + 1) % len * RINGS);
        m.add_triangle(0, a, b);
        for n in 1..RINGS {
            m.add_triangle(a + n - 1, a + n, b + n);
            m.add_triangle(a + n - 1, b + n, b + n - 1)
        }
    }
    m
}
/// Résultat de la barre de lecture : position à envoyer (clic, glissement continu ou relâchement) et position affichée.
#[derive(Clone, Copy, Debug)]
pub struct SeekOut {
    pub commit: Option<f64>,
    pub shown: f64,
}

/// Barre de lecture : grossit au survol, affiche le timecode sous le curseur et envoie la position exacte au clic comme au glisser.
/// Avec `fixed`, le lecteur ne se laisse pas déplacer : la barre montre où l'on en est, sans réagir à la souris.
#[allow(clippy::too_many_arguments)]
pub fn seek(
    ui: &Ui,
    r: Rect,
    pos: f64,
    len: f64,
    c: Color32,
    t: &Theme,
    id: &str,
    fixed: bool,
) -> SeekOut {
    if !len.is_finite() || len <= 0.0 {
        return SeekOut {
            commit: None,
            shown: 0.0,
        };
    }
    if fixed {
        let k = (pos / len).clamp(0.0, 1.0) as f32;
        rr(ui.painter(), r, FULL, t.raised);
        rr(
            ui.painter(),
            r.with_max_x(egui::lerp(r.left()..=r.right(), k)),
            FULL,
            c,
        );
        return SeekOut {
            commit: None,
            shown: pos.clamp(0.0, len),
        };
    }
    let id = ui.scope_id().with(id);
    let resp = ui.interact(r.expand2(vec2(0.0, 10.0)), id, Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();
    let h = fade(ui.ctx(), id.with("h"), active, 0.12);
    let pointer_x = resp
        .interact_pointer_pos()
        .or_else(|| resp.hover_pos())
        .map(|m| m.x);
    let at = pointer_x.map(|mx| ((mx - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0));
    let mem_id = id.with("drag_state");
    // (dernière fraction glissée, horodatage du dernier envoi continu, dernière fraction envoyée)
    let (mut last_k, mut last_sent_t, mut last_sent_k) = ui
        .ctx()
        .data(|d| d.get_temp::<(f32, f64, f32)>(mem_id))
        .unwrap_or((-1.0, -10.0, -1.0));
    let now = ui.input(|i| i.time);
    let mut commit = None;
    if resp.dragged() {
        if let Some(k) = at {
            last_k = k;
            let moved_secs = ((k - last_sent_k).abs() as f64) * len;
            if last_sent_k < 0.0 || (now - last_sent_t >= 0.12 && moved_secs >= 0.4) {
                commit = Some(k as f64 * len);
                last_sent_t = now;
                last_sent_k = k;
            }
        }
    } else if resp.drag_stopped() {
        let final_k = at.or((last_k >= 0.0).then_some(last_k));
        if let Some(k) = final_k {
            commit = Some(k as f64 * len);
        }
        last_k = -1.0;
        last_sent_k = -1.0;
    } else if resp.clicked() {
        if let Some(k) = at {
            commit = Some(k as f64 * len);
        }
        last_k = -1.0;
        last_sent_k = -1.0;
    } else {
        last_k = -1.0;
        last_sent_k = -1.0;
    }
    ui.ctx()
        .data_mut(|d| d.insert_temp(mem_id, (last_k, last_sent_t, last_sent_k)));

    let k = if resp.dragged() && last_k >= 0.0 {
        last_k
    } else {
        (pos / len).clamp(0.0, 1.0) as f32
    };
    let shown = (k as f64 * len).clamp(0.0, len);
    let p = ui.painter();
    let b = r.expand2(vec2(0.0, 1.5 * h));
    rr(p, b, FULL, t.raised);
    let x = egui::lerp(b.left()..=b.right(), k);
    rr(p, b.with_max_x(x), FULL, c);
    // Repère fin sous le curseur au survol (avant le clic).
    if resp.hovered()
        && !resp.dragged()
        && let Some(hk) = at
    {
        let hx = egui::lerp(b.left()..=b.right(), hk);
        p.line_segment(
            [pos2(hx, b.top() - 1.5), pos2(hx, b.bottom() + 1.5)],
            Stroke::new(1.5, t.text.gamma_multiply(0.75 * h)),
        );
    }
    p.circle_filled(pos2(x, b.center().y), 6.5 * h, t.text);
    // Pastille d'aperçu du timecode sous le curseur (survol ou glisser).
    if active
        && let Some(pk) = if resp.dragged() && last_k >= 0.0 {
            Some(last_k)
        } else {
            at
        }
    {
        let label = crate::shell::hms((pk as f64 * len).round() as i64);
        let tw = width(p, &label, semi(12.0)) + 12.0;
        let px = egui::lerp(b.left()..=b.right(), pk).clamp(
            b.left() + tw * 0.5,
            (b.right() - tw * 0.5).max(b.left() + tw * 0.5),
        );
        let tip = Rect::from_center_size(pos2(px, b.top() - 15.0), vec2(tw, 20.0));
        let bg = if t.dark {
            t.surface.lerp_to_gamma(Color32::WHITE, 0.08)
        } else {
            t.surface
        };
        rr(p, tip, R_CTRL, bg);
        p.rect_stroke(
            tip,
            CornerRadius::same(R_CTRL as u8),
            Stroke::new(1.0, t.line),
            StrokeKind::Inside,
        );
        text(
            p,
            tip.center(),
            Align2::CENTER_CENTER,
            &label,
            semi(12.0),
            t.text,
        );
    }
    if active {
        ui.ctx().set_cursor_icon(if resp.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::PointingHand
        });
    }
    SeekOut { commit, shown }
}

/// Badge « ● LIVE » rouge vif à contraste WCAG AA pour les flux en direct (YouTube Live, Twitch, radio).
pub const LIVE: Color32 = Color32::from_rgb(220, 38, 38);
/// Rouge quand le direct se joue, éteint quand il est en pause : on ne regarde plus le direct.
pub fn live_badge(p: &Painter, at: Pos2, align: Align2, t: &Theme, on: bool) -> Rect {
    let (back, ink) = if on {
        (LIVE, Color32::WHITE)
    } else {
        (t.raised, t.dim)
    };
    let label = "LIVE";
    let w = width(p, label, semi(10.0)) + 24.0;
    let size = vec2(w, 20.0);
    let r = align.anchor_size(at, size);
    rr(p, r, FULL, back);
    p.circle_filled(pos2(r.left() + 9.0, r.center().y), 3.0, ink);
    text(
        p,
        pos2(r.left() + 16.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        semi(10.0),
        ink,
    );
    r
}

pub fn icon_btn(
    ui: &Ui,
    c: Pos2,
    size: f32,
    glyph: &str,
    t: &Theme,
    id: impl std::hash::Hash + std::fmt::Debug,
) -> Response {
    let r = Rect::from_center_size(c, Vec2::splat(size + 14.0));
    let (resp, h) = hot(ui, r, id);
    let r = press(ui, &resp, r);
    rr(ui.painter(), r, FULL, t.raised.gamma_multiply(h));
    text(
        ui.painter(),
        c,
        Align2::CENTER_CENTER,
        glyph,
        icon(size),
        t.text,
    );
    resp
}

/// Bouton (plein si `primary`), placé à la suite dans l'Ui.
pub fn button(ui: &mut Ui, glyph: &str, label: &str, primary: bool, t: &Theme) -> Response {
    let f = semi(13.0);
    let lw = if label.is_empty() {
        0.0
    } else {
        width(ui.painter(), label, f.clone())
    };
    let iw = if glyph.is_empty() { 0.0 } else { 16.0 };
    let gap = if lw > 0.0 && iw > 0.0 { 7.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(lw + iw + gap + 22.0, 32.0), Sense::click());
    let r = press(ui, &resp, r);
    let h = fade(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let (bg, fg) = if primary {
        (t.fill.lerp_to_gamma(t.text, h * 0.15), t.on_accent)
    } else {
        (t.raised.gamma_multiply(0.55 + 0.45 * h), t.text)
    };
    let p = ui.painter();
    rr(p, r, R_CTRL, bg);
    if iw > 0.0 {
        text(
            p,
            pos2(r.left() + 19.0, r.center().y),
            Align2::CENTER_CENTER,
            glyph,
            icon(18.0),
            fg,
        );
    }
    if lw > 0.0 {
        text(
            p,
            pos2(r.left() + 11.0 + iw + gap, r.center().y),
            Align2::LEFT_CENTER,
            label,
            f,
            fg,
        );
    }
    resp
}

/// Puce à cocher, pour choisir plusieurs choses : teintée et cochée, jamais aussi forte qu'un bouton d'action.
pub fn pick(ui: &mut Ui, glyph: &str, label: &str, on: bool, t: &Theme) -> Response {
    let f = semi(13.0);
    let lw = width(ui.painter(), label, f.clone());
    let (r, resp) = ui.allocate_exact_size(vec2(lw + 48.0, 32.0), Sense::click());
    let r = press(ui, &resp, r);
    let h = fade(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let k = fade(ui.ctx(), resp.id.with("on"), on, 0.16);
    let p = ui.painter();
    rr(
        p,
        r,
        R_CTRL,
        t.raised
            .gamma_multiply(0.45 + 0.45 * h)
            .lerp_to_gamma(t.surface.lerp_to_gamma(t.fill, 0.24 + 0.08 * h), k),
    );
    let (c, dim) = (
        pos2(r.left() + 19.0, r.center().y),
        t.dim.gamma_multiply(1.0 - k),
    );
    text(
        p,
        c,
        Align2::CENTER_CENTER,
        if glyph.is_empty() { ic::PLUS } else { glyph },
        icon(14.0),
        dim,
    );
    text(
        p,
        c,
        Align2::CENTER_CENTER,
        ic::CHECK,
        icon(14.0),
        t.text.gamma_multiply(k),
    );
    text(
        p,
        pos2(r.left() + 34.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        f,
        t.dim.lerp_to_gamma(t.text, k.max(h)),
    );
    resp
}

/// La signature de Lucarne : un trait de lumière sous ce qui est en cours, et la lueur qu'il jette au-dessus de lui.
/// `c` est le milieu du trait, `k` son intensité. Un seul par panneau : il répond à « où suis-je ? ».
pub fn gleam(p: &Painter, c: Pos2, w: f32, up: f32, t: &Theme, k: f32) {
    if k <= 0.0 {
        return;
    }
    let mut m = Mesh::default();
    const N: u32 = 12;
    let a = if t.dark { 0.34 } else { 0.40 } * k;
    for i in 0..=N {
        // Plus forte au milieu, nulle aux deux bouts comme en haut.
        let x = i as f32 / N as f32 * 2.0 - 1.0;
        m.colored_vertex(
            c + vec2(x * w * 0.95, 0.0),
            t.fill.gamma_multiply(a * (1.0 - x * x).powi(2)),
        );
        m.colored_vertex(c + vec2(x * w * 1.15, -up), Color32::TRANSPARENT);
    }
    for i in 0..N {
        let j = i * 2;
        m.add_triangle(j, j + 1, j + 2);
        m.add_triangle(j + 1, j + 2, j + 3)
    }
    p.add(m);
    rr(
        p,
        Rect::from_center_size(c, vec2(w, 2.5)),
        FULL,
        t.fill.gamma_multiply(k),
    );
}
/// Filets qui séparent sans enfermer : debout entre deux colonnes, couché entre deux étages.
pub fn vrule(p: &Painter, x: f32, y: Rangef, t: &Theme) {
    p.vline(x, y, Stroke::new(1.0, t.line));
}
pub fn hrule(p: &Painter, x: Rangef, y: f32, t: &Theme) {
    p.hline(x, y, Stroke::new(1.0, t.line));
}
/// Case choisie, posée sur sa piste : une ombre fine suffit à la détacher, la couleur reste pour ce qui agit.
pub fn thumb(p: &Painter, r: Rect, radius: f32, t: &Theme) {
    p.add(
        epaint::Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(if t.dark { 40 } else { 34 }),
        }
        .as_shape(r, CornerRadius::same(radius as u8)),
    );
    rr(p, r, radius, t.thumb());
}
/// Touche dessinée, à plat : `x` est son bord gauche. Renvoie son bord droit.
pub fn key(p: &Painter, x: f32, y: f32, s: &str, t: &Theme) -> f32 {
    let w = (width(p, s, semi(12.0)) + 12.0).max(22.0);
    let r = Rect::from_min_size(pos2(x, y - 10.0), vec2(w, 20.0));
    rr(p, r, R_CTRL, t.raised);
    text(p, r.center(), Align2::CENTER_CENTER, s, semi(12.0), t.text);
    r.right()
}
/// Suite de touches suivies de ce qu'elles font.
pub fn keys(p: &Painter, mut x: f32, y: f32, all: &[(&str, &str)], t: &Theme) -> f32 {
    for (k, what) in all {
        x = key(p, x, y, k, t) + 6.0;
        x = text(
            p,
            pos2(x, y),
            Align2::LEFT_CENTER,
            what,
            regular(12.0),
            t.dim,
        )
        .right()
            + 16.0;
    }
    x
}
/// Un choix parmi quelques mots, dans une seule piste où la sélection glisse. Renvoie celui qu'on vient de cliquer.
pub fn segments(ui: &mut Ui, t: &Theme, opts: &[(&str, bool)], full: bool) -> Option<usize> {
    let ws: Vec<f32> = opts
        .iter()
        .map(|o| width(ui.painter(), o.0, semi(13.0)) + 22.0)
        .collect();
    let sum: f32 = ws.iter().sum();
    let more = if full {
        ((ui.available_width() - sum - 6.0) / ws.len() as f32).max(0.0)
    } else {
        0.0
    };
    let (r, resp) = ui.allocate_exact_size(
        vec2(sum + more * ws.len() as f32 + 6.0, 34.0),
        Sense::hover(),
    );
    let mut x = r.left() + 3.0;
    let cells: Vec<Rect> = ws
        .iter()
        .map(|w| {
            let c = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(w + more, 28.0));
            x += w + more;
            c
        })
        .collect();
    let p = ui.painter().clone();
    rr(&p, r, R_CARD, t.raised.gamma_multiply(0.55));
    // Comptée depuis la piste : faire défiler la page ne la fait pas glisser.
    let sel = opts.iter().position(|o| o.1).map(|i| {
        let s = slide(
            ui.ctx(),
            resp.id.with("sel"),
            Rangef::new(cells[i].left() - r.left(), cells[i].right() - r.left()),
        );
        Rangef::new(s.min + r.left(), s.max + r.left())
    });
    if let Some(s) = sel {
        thumb(&p, Rect::from_x_y_ranges(s, cells[0].y_range()), R_CTRL, t)
    }
    let mut hit = None;
    for (i, (c, o)) in cells.iter().zip(opts).enumerate() {
        let (b, h) = hot(ui, *c, (resp.id, i));
        let k = sel.map_or(0.0, |s| under(c.x_range(), s));
        rr(&p, *c, R_CTRL, t.raised.gamma_multiply(0.7 * h * (1.0 - k)));
        text(
            &p,
            c.center(),
            Align2::CENTER_CENTER,
            o.0,
            semi(13.0),
            t.dim.lerp_to_gamma(t.text, k.max(h)),
        );
        if b.clicked() && !o.1 {
            hit = Some(i)
        }
    }
    hit
}

/// La valeur qu'un curseur prend, entre 0 et 1, avec un cran sous le doigt.
pub fn felt(old: f32, new: f32) -> f32 {
    let new = new.clamp(0.0, 1.0);
    crate::haptic::slide(old, new);
    new
}
/// Curseur épais, façon îlot. Renvoie la nouvelle valeur si elle change.
pub fn slider(ui: &Ui, r: Rect, v: f32, glyph: &str, t: &Theme, id: &str) -> Option<f32> {
    slider_muted(ui, r, v, false, glyph, t, id)
}

/// Curseur épais avec état muet explicite (piste neutre + mention « Muet », ou pourcentage « 65 % »).
pub fn slider_muted(
    ui: &Ui,
    r: Rect,
    v: f32,
    muted: bool,
    glyph: &str,
    t: &Theme,
    id: &str,
) -> Option<f32> {
    let (new, on) = thick(ui, r, v, muted, glyph, t, id);
    new.or_else(|| on.then(|| rolled(ui, v)).flatten())
}
/// Le curseur épais : sa nouvelle valeur s'il est tiré, et si la souris est dessus.
#[allow(clippy::too_many_arguments)]
fn thick(
    ui: &Ui,
    r: Rect,
    v: f32,
    muted: bool,
    glyph: &str,
    t: &Theme,
    id: &str,
) -> (Option<f32>, bool) {
    let id = ui.scope_id().with(id);
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let frame = ui.ctx().cumulative_frame_nr();
    let seen = ui.ctx().data(|d| d.get_temp::<u64>(id.with("vu")));
    // Absent une image : le curseur revient, sa jauge repart de vide.
    let fresh = seen.is_none_or(|n| frame > n + 1);
    ui.ctx().data_mut(|d| d.insert_temp(id.with("vu"), frame));
    let mut arrive = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(id.with("arrive")))
        .unwrap_or(false);
    if pace().kind == Motion::Off {
        arrive = false;
    } else if fresh && !resp.dragged() {
        arrive = true;
        ui.ctx().data_mut(|d| {
            d.insert_temp(id.with("v"), (Spring::new(0.0), frame));
        });
    }
    // Tant que la carte n'est pas encore visible, la jauge attend : elle se remplit à l'arrivée.
    let held = arrive && ui.opacity() <= 0.02 && !resp.dragged();
    if held {
        ui.ctx().request_repaint();
    }
    let shown = if held {
        0.0
    } else {
        glide(
            ui.ctx(),
            id.with("v"),
            v,
            if resp.dragged() {
                0.0
            } else if arrive {
                0.34
            } else {
                0.12
            },
        )
    };
    if arrive && (resp.dragged() || (!held && (shown - v).abs() < 0.004)) {
        arrive = false;
    }
    ui.ctx()
        .data_mut(|d| d.insert_temp(id.with("arrive"), arrive));
    let p = ui.painter();
    rr(p, r, R_CARD, t.raised.gamma_multiply(0.7));
    let mut fill = r;
    fill.set_width((r.width() * shown.clamp(0.0, 1.0)).max(r.height()));
    let bar_col = if muted {
        t.dim.gamma_multiply(0.45)
    } else {
        t.fill
    };
    rr(p, fill, R_CARD, bar_col);
    text(
        p,
        pos2(r.left() + r.height() / 2.0, r.center().y),
        Align2::CENTER_CENTER,
        glyph,
        icon_fill(18.0),
        if muted { t.text } else { t.on_accent },
    );
    let over = !muted && shown > 0.84;
    let label = if muted {
        "Muet".to_owned()
    } else {
        format!("{:.0} %", shown * 100.0)
    };
    text(
        p,
        r.right_center() - vec2(12.0, 0.0),
        Align2::RIGHT_CENTER,
        label,
        semi(12.0),
        if over { t.on_accent } else { t.dim },
    );
    if (resp.dragged() || resp.clicked())
        && let Some(m) = resp.interact_pointer_pos()
    {
        return (Some(felt(v, (m.x - r.left()) / r.width())), false);
    }
    (None, resp.hovered())
}
/// La molette sur un curseur ne règle que lui : la liste qui le porte ne défile pas en même temps. En butée, rien à dire.
fn rolled(ui: &Ui, v: f32) -> Option<f32> {
    let d = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
    let new = (v + d / 900.0).clamp(0.0, 1.0);
    ((new - v).abs() > 1e-4).then(|| felt(v, new))
}
/// Régler un son coupé le rétablit, sauf si la molette ne fait que le baisser.
pub fn unmutes(ui: &Ui, old: f32, new: f32) -> bool {
    new > old || ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) && new > 0.0
}

pub fn toggle(ui: &mut Ui, on: &mut bool, t: &Theme) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    switch(ui.painter(), r, fade(ui.ctx(), resp.id, *on, 0.16), t);
    resp
}
/// L'interrupteur lui-même, `k` de 0 (coupé) à 1 (allumé).
pub fn switch(p: &Painter, r: Rect, k: f32, t: &Theme) {
    rr(
        p,
        r,
        R_CARD,
        t.raised.lerp_to_gamma(t.dim, 0.35).lerp_to_gamma(t.fill, k),
    );
    // Le bouton s'étire un peu en route, comme poussé du doigt.
    let c = pos2(
        egui::lerp(r.left() + 12.0..=r.right() - 12.0, k),
        r.center().y,
    );
    let b = Rect::from_center_size(c, vec2(18.0 + 5.0 * (k * (1.0 - k) * 4.0), 18.0));
    p.add(
        epaint::Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(60),
        }
        .as_shape(b, CornerRadius::same(12)),
    );
    rr(p, b, FULL, Color32::WHITE);
}
/// Une ligne qui s'allume ou s'éteint, pressable d'un bout à l'autre. Avec une icône, elle prend la mise d'un menu.
pub fn switch_row(
    ui: &Ui,
    mut r: Rect,
    glyph: Option<&str>,
    say: &str,
    on: bool,
    t: &Theme,
    id: &str,
) -> bool {
    let (resp, h) = tap(ui, &mut r, id);
    let p = ui.painter();
    let (round, lit, left, edge, size) = match glyph {
        Some(_) => (R_CTRL, 0.7, 38.0, 24.0, vec2(38.0, 22.0)),
        None => (R_CARD, 0.55, 12.0, 28.0, vec2(42.0, 24.0)),
    };
    rr(p, r, round, t.raised.gamma_multiply(lit * h));
    if let Some(g) = glyph {
        text(
            p,
            pos2(r.left() + 18.0, r.center().y),
            Align2::CENTER_CENTER,
            g,
            icon(18.0),
            if on { t.accent } else { t.dim },
        );
    }
    text(
        p,
        pos2(r.left() + left, r.center().y),
        Align2::LEFT_CENTER,
        say,
        semi(13.0),
        t.text,
    );
    let k = fade(ui.ctx(), resp.id.with("on"), on, 0.16);
    let at = pos2(r.right() - edge, r.center().y);
    switch(p, Rect::from_center_size(at, size), k, t);
    resp.clicked()
}
/// Le bouton muet au bout d'un curseur de volume. Vrai quand on le presse.
pub fn mute(
    ui: &Ui,
    r: Rect,
    muted: bool,
    t: &Theme,
    id: impl std::hash::Hash + std::fmt::Debug,
) -> bool {
    let (resp, h) = hot(ui, r, id);
    let fill = if muted {
        t.fill
    } else {
        t.surface.lerp_to_gamma(t.raised, h)
    };
    rr(ui.painter(), r, R_CARD, fill);
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        ic::SPEAKER_X,
        icon(18.0),
        if muted { t.on_accent } else { t.text },
    );
    resp.clicked()
}
/// La même courbe, à partir de points déjà placés : les mesures n'y sont pas forcément régulières.
pub fn curve(p: &Painter, pts: &[Pos2], bottom: f32, c: Color32) {
    if pts.len() < 2 {
        return;
    }
    let mut m = Mesh::default();
    for (i, q) in pts.iter().enumerate() {
        m.colored_vertex(*q, c.gamma_multiply(0.32));
        m.colored_vertex(pos2(q.x, bottom), c.gamma_multiply(0.02));
        if i > 0 {
            let k = i as u32 * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(m);
    p.line(pts.to_vec(), Stroke::new(1.8, c));
}

pub fn ring(p: &Painter, c: Pos2, radius: f32, frac: f32, w: f32, fg: Color32, bg: Color32) {
    let frac = frac.clamp(0.0, 1.0);
    p.circle_stroke(c, radius, Stroke::new(w, bg));
    let n = (frac * 64.0).ceil() as usize;
    if n > 0 {
        let pts = (0..=n)
            .map(|i| {
                let a = frac * std::f32::consts::TAU * i as f32 / n as f32
                    - std::f32::consts::FRAC_PI_2;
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
    let uv = Rect::from_center_size(
        pos2(0.5, 0.5),
        vec2(r.width() / (s.x * k), r.height() / (s.y * k)),
    );
    p.add(
        epaint::RectShape::filled(
            r,
            CornerRadius::same(radius as u8),
            Color32::WHITE.gamma_multiply(alpha),
        )
        .with_texture(tex.id(), uv),
    );
}

pub fn kind_icon(path: &std::path::Path, dir: bool) -> &'static str {
    if dir {
        return ic::FOLDER;
    }
    let e = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match e.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "avif" | "heic" | "ico"
        | "tiff" => ic::FILE_IMAGE,
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "aac" => ic::FILE_AUDIO,
        "mp4" | "mkv" | "webm" | "mov" | "avi" => ic::FILE_VIDEO,
        "pdf" => ic::FILE_PDF,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" => ic::FILE_ZIP,
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go" | "java"
        | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "sh" | "fish" | "lua" | "cs"
        | "php" | "rb" => ic::FILE_CODE,
        "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "log" | "csv" | "xlsx" | "ods" => {
            ic::FILE_TEXT
        }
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
    if i == 0 || x >= 100.0 {
        format!("{x:.0} {}", U[i])
    } else {
        format!("{x:.1} {}", U[i]).replace('.', ",")
    }
}

/// Dégradé en biais dans un rectangle arrondi : un éventail de triangles depuis le centre.
pub fn wash(p: &Painter, r: Rect, rad: f32, a: Color32, b: Color32) {
    let hue = |q: Pos2| {
        let k = (q - r.min) / r.size();
        a.lerp_to_gamma(b, ((k.x + k.y) / 2.0).clamp(0.0, 1.0))
    };
    let mut m = Mesh::default();
    m.colored_vertex(r.center(), hue(r.center()));
    let k = r.shrink(rad);
    for (i, c) in [
        k.right_bottom(),
        k.left_bottom(),
        k.left_top(),
        k.right_top(),
    ]
    .into_iter()
    .enumerate()
    {
        for j in 0..=6 {
            let q =
                c + rad * Vec2::angled(std::f32::consts::FRAC_PI_2 * (i as f32 + j as f32 / 6.0));
            m.colored_vertex(q, hue(q))
        }
    }
    for i in 1..=28 {
        m.add_triangle(0, i, i % 28 + 1)
    }
    p.add(m);
}

/// Couleur d'un agenda en ligne, lisible sur fond clair comme sur fond sombre.
pub fn feed_color(hue: u16, t: &Theme) -> Color32 {
    if t.dark {
        oklch(0.78, 0.13, hue as f32)
    } else {
        oklch(0.56, 0.15, hue as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Une sélection arrive vite, puis se tait : la fin invisible du ressort ne redessine plus la barre.
    #[test]
    fn arrivee_sans_traine() {
        let ctx = Context::default();
        let (mut last, mut still, mut jump) = (0.0f32, None, 0.0f32);
        for n in 0..90 {
            let to = if n < 5 { 0.0 } else { 220.0 };
            let raw = RawInput {
                time: Some(n as f64 / 60.0),
                ..Default::default()
            };
            let mut x = 0.0;
            let mut out = ctx.run_ui(raw, |ui| {
                x = slide(ui.ctx(), Id::unique("essai"), Rangef::new(to, to + 100.0)).min
            });
            out.textures_delta.clear();
            if x == 220.0 && still.is_none() {
                (still, jump) = (Some(n - 5), x - last)
            }
            last = x
        }
        let n = still.expect("arrivée");
        assert!((15..=36).contains(&n), "arrivée après {n} images");
        assert!(jump < 0.5, "accroc de {jump} px");
        let mut r = SpringRect::new(Rect::from_min_size(Pos2::ZERO, vec2(150.0, 40.0)));
        r.to(Rect::from_min_size(Pos2::ZERO, vec2(680.0, 420.0)));
        let mut n = 0;
        while !r.done() {
            let was = r.rect();
            r.step(1.0 / 60.0);
            n += 1;
            if r.done() {
                assert!((r.rect().width() - was.width()).abs() < 0.5)
            }
        }
        assert!(n <= 36, "panneau posé après {n} images");
    }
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
    #[test]
    fn allure_des_animations() {
        let run = |kind, speed| {
            set_pace(Pace { kind, speed });
            let mut s = Spring::new(0.0);
            s.to = 100.0;
            let (mut top, mut n) = (0.0f32, 0);
            while !s.done() {
                top = top.max(s.step(1.0 / 60.0, 20.0, 0.5));
                n += 1
            }
            (top, n)
        };
        let (vive, lente, vite) = (
            run(Motion::Lively, 1.0),
            run(Motion::Lively, 0.7),
            run(Motion::Lively, 1.5),
        );
        assert!(vive.0 > 105.0 && lente.1 > vive.1 && vite.1 < vive.1);
        assert_eq!(run(Motion::Off, 1.0).1, 1, "coupées : arrivé tout de suite");
        set_pace(Pace {
            kind: Motion::Lively,
            speed: 1.0,
        });
    }
    /// La lumière du clic ne déborde jamais de son bouton.
    #[test]
    fn lueur_dans_son_bouton() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(120.0, 40.0));
        for at in [r.center(), r.left_top(), r.right_bottom()] {
            let m = glow_mesh(r, 14.0, at, 300.0, Color32::WHITE);
            assert!(m.is_valid() && m.vertices.iter().all(|v| r.expand(0.01).contains(v.pos)));
        }
    }
    /// Une seule échelle pour toute l'interface : aucune taille inventée au passage.
    #[test]
    fn echelle_unique() {
        let mut bad = vec![];
        let mut dirs = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(d).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() {
                    dirs.push(f);
                    continue;
                }
                let s = std::fs::read_to_string(&f).unwrap();
                for (names, ok) in [
                    (
                        &["semi(", "regular(", "display("][..],
                        &[10.0, 12.0, 13.0, 15.0, 20.0, 28.0, 46.0][..],
                    ),
                    (
                        &["FontId::proportional(", "FontId::monospace("][..],
                        &[12.0, 13.0, 14.0][..],
                    ),
                    (
                        &["icon(", "icon_fill("][..],
                        &[12.0, 14.0, 18.0, 22.0, 28.0, 44.0, 56.0][..],
                    ),
                ] {
                    for n in names {
                        for x in s.split(n).skip(1) {
                            if let Some(v) = x
                                .split(')')
                                .next()
                                .and_then(|v| v.trim().trim_end_matches(',').parse::<f32>().ok())
                                && !ok.contains(&v)
                            {
                                bad.push(format!("{} {n}{v})", f.display()))
                            }
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    /// Les arguments d'un appel, découpés à la virgule.
    fn args(s: &str) -> Vec<&str> {
        let (mut v, mut deep, mut from) = (vec![], 0, 0);
        for (i, c) in s.char_indices() {
            match c {
                '(' | '[' | '{' => deep += 1,
                ')' | ']' | '}' if deep == 0 => {
                    v.push(s[from..i].trim());
                    break;
                }
                ')' | ']' | '}' => deep -= 1,
                ',' if deep == 0 => {
                    v.push(s[from..i].trim());
                    from = i + 1
                }
                _ => {}
            }
        }
        v
    }
    /// Rayons, espacements et animations passent par les mêmes règles partout.
    #[test]
    fn rayons_espacements_mouvements() {
        let mut bad = vec![];
        let mut dirs = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(d).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() {
                    dirs.push(f);
                    continue;
                }
                let s = std::fs::read_to_string(&f).unwrap().replace("\r\n", "\n");
                // Le texte entier, sans les essais : un appel peut tenir sur plusieurs lignes.
                let s = s.split("#[cfg(test)]\nmod ").next().unwrap();
                let line = |rest: &str| s[..s.len() - rest.len()].lines().count();
                let mut no = |rest: &str, why: &str| {
                    bad.push(format!("{}:{} {why}", f.display(), line(rest)))
                };
                // Ce qui suit chaque `mot`, jusqu'à la fin du fichier.
                let after =
                    |mot: &'static str| s.match_indices(mot).map(move |(i, m)| &s[i + m.len()..]);
                for x in ["rr(", "cover(", "thumb("].into_iter().flat_map(after) {
                    let a = args(x);
                    // Les vignettes de barres sont un dessin réduit, pas des contrôles.
                    let sketch = f.ends_with("settings.rs")
                        && a.iter().any(|a| {
                            *a == "k" || ["* k", "k.min", "win"].iter().any(|w| a.contains(w))
                        });
                    if !sketch
                        && a.get(2)
                            .and_then(|r| r.parse::<f32>().ok())
                            .is_some_and(|r| r != 0.0)
                    {
                        no(x, "rayon hors de R_CTRL, R_CARD, R_PANEL, FULL")
                    }
                }
                for x in ["add_space(", "item_spacing.x = ", "item_spacing.y = "]
                    .into_iter()
                    .flat_map(after)
                {
                    let v = x
                        .trim_start()
                        .split([')', ';', ' ', ',', '\n'])
                        .next()
                        .and_then(|v| v.parse::<f32>().ok());
                    if v.is_some_and(|v| {
                        ![0.0, 4.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0].contains(&v)
                    }) {
                        no(x, "espacement hors échelle")
                    }
                }
                for x in after(".animate_") {
                    no(
                        x,
                        "animation d'egui : prendre fade() ou glide(), qui suivent le réglage des animations",
                    )
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    /// Une heure qui avance ne fait pas bouger ce qui l'entoure : tous les chiffres ont la même largeur.
    #[test]
    fn chiffres_fixes() {
        let ctx = Context::default();
        crate::fonts::wear(&ctx);
        ctx.run_ui(Default::default(), |ui| {
            for f in [regular(13.0), semi(13.0), display(20.0)] {
                let w: Vec<f32> = (0..10)
                    .map(|d| width(ui.painter(), &d.to_string().repeat(8), f.clone()))
                    .collect();
                assert!(w.iter().all(|x| (x - w[0]).abs() < 0.01), "{f:?} {w:?}");
            }
        })
        .textures_delta
        .clear();
    }
    #[test]
    fn tailles() {
        assert_eq!(human(900), "900 o");
        assert_eq!(human(1536), "1,5 Ko");
        assert_eq!(human(5 << 30), "5,0 Go");
    }
    /// Au retour du curseur, la jauge repart de vide, rejoint sa valeur, puis se tait.
    #[test]
    fn jauge_se_remplit_a_larrivee() {
        set_pace(Pace {
            kind: Motion::Lively,
            speed: 1.0,
        });
        let ctx = Context::default();
        crate::fonts::wear(&ctx);
        let t = Theme::from_seed(crate::theme::Seed::default(), true);
        let r = Rect::from_min_size(pos2(20.0, 20.0), vec2(200.0, 40.0));
        let draw = |time: f64, show: bool| {
            let mut id = Id::NULL;
            let mut out = ctx.run_ui(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))),
                    ..Default::default()
                },
                |ui| {
                    id = ui.scope_id().with("vol");
                    if show {
                        slider(ui, r, 0.4, "♪", &t, "vol");
                    }
                },
            );
            out.textures_delta.clear();
            let fill = ctx
                .data(|d| d.get_temp::<(Spring, u64)>(id.with("v")))
                .map(|s| s.0.x);
            let arrive = ctx.data(|d| d.get_temp::<bool>(id.with("arrive")));
            (fill, arrive)
        };
        for n in 0..40 {
            draw(n as f64 / 60.0, true);
        }
        let (settled, arrive) = draw(40.0 / 60.0, true);
        assert!(
            settled.is_some_and(|x| (x - 40.0).abs() < 0.5),
            "jauge posée {settled:?}"
        );
        assert_eq!(arrive, Some(false));
        for n in 41..45 {
            draw(n as f64 / 60.0, false);
        }
        let (again, arrive) = draw(45.0 / 60.0, true);
        assert!(
            again.is_some_and(|x| x < 2.0),
            "retour, jauge encore vide {again:?}"
        );
        assert_eq!(arrive, Some(true));
        for n in 46..90 {
            draw(n as f64 / 60.0, true);
        }
        let (settled, arrive) = draw(90.0 / 60.0, true);
        assert!(
            settled.is_some_and(|x| (x - 40.0).abs() < 0.5),
            "jauge revenue {settled:?}"
        );
        assert_eq!(arrive, Some(false));
    }
}
