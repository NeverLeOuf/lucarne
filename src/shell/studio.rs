//! Personnaliser les widgets : une maquette de la barre, et tous les widgets en vrai dans un tiroir.
//!
//! On les glisse d'un côté ou de l'autre de l'encoche, sur la maquette comme sur la vraie barre, qui change aussitôt. Au clavier,
//! les flèches choisissent, Entrée pose ou retire, Maj et les flèches déplacent.
use super::*;
use crate::config::{BARE, FLUID, MAC, Side};

#[derive(Default)]
pub(super) struct Studio {
    sel: usize,
    keys: bool,                // on se sert du clavier : le choix se voit
    chips: Vec<(Module, f32)>, // sur la maquette, à l'image précédente
    new: bool, // celui qu'on tient n'était pas posé : lâché ailleurs, il retourne au tiroir
    fell: [bool; 6], // tombés dans le tiroir ; la barre, elle, réessaie
}
const PAD: f32 = 24.0;
const CARD: f32 = 112.0;

impl Panel for Studio {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(880.0f32.min(cx.width - 2.0 * M), 524.0)
    }
    fn open(&mut self, cx: &mut Cx) {
        *self = Studio::default();
        cx.s.poke()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w, base) = (r.left() + PAD, r.width() - 2.0 * PAD, ui.opacity());
        text(
            &p,
            pos2(l, r.top() + 36.0),
            Align2::LEFT_CENTER,
            "Personnaliser les widgets",
            display(20.0),
            t.text,
        );
        text(
            &p,
            pos2(l, r.top() + 60.0),
            Align2::LEFT_CENTER,
            "Glisse-les à gauche ou à droite de l'encoche. Un clic les pose ou les retire.",
            regular(13.0),
            t.dim,
        );
        self.styles(ui, pos2(l + w, r.top() + 44.0), cx);
        self.keyboard(ui, cx);
        let strip = Rect::from_min_size(pos2(l, r.top() + 88.0), vec2(w, 56.0));
        self.strip(ui, strip, cx);
        self.buttons(ui, pos2(l, strip.bottom() + 16.0), w, cx);
        // Le tiroir.
        let (y, cw) = (strip.bottom() + 60.0, (w - 32.0) / 3.0);
        for (i, m) in Module::ALL.into_iter().enumerate() {
            let q = Rect::from_min_size(
                pos2(
                    l + (i % 3) as f32 * (cw + 16.0),
                    y + (i / 3) as f32 * (CARD + 16.0),
                ),
                vec2(cw, CARD),
            );
            let (q, _) = cx.rise(ui, base, q, i);
            self.card(ui, q, i, m, cx);
        }
        ui.set_opacity(base);
        self.carry(ui, strip, cx);

        let y = cx.brim - 32.0;
        keys(
            &p,
            l,
            y,
            &[
                ("Flèches", "choisir"),
                ("Entrée", "poser"),
                ("Maj + flèches", "déplacer"),
            ],
            &t,
        );
        if !cx.v.cfg.studio.is_empty()
            && cx.chip(
                ui,
                Rect::from_min_size(pos2(l + w - 216.0, y - 16.0), vec2(104.0, 32.0)),
                "Tout retirer",
                "widgets vider",
            )
        {
            cx.s.set(|c| c.studio = Default::default());
        }
        let mut b = Rect::from_min_size(pos2(l + w - 104.0, y - 16.0), vec2(104.0, 32.0));
        let (ok, h) = tap(ui, &mut b, "widgets fini");
        rr(&p, b, R_CTRL, t.fill.lerp_to_gamma(t.text, 0.15 * h));
        text(
            &p,
            b.center(),
            Align2::CENTER_CENTER,
            "Terminer",
            semi(13.0),
            t.on_accent,
        );
        if ok.clicked() {
            cx.go(Open::None)
        }
    }
}
impl Studio {
    /// Les trois dispositions, d'un clic. Les widgets posés à la main suivent de l'une à l'autre.
    fn styles(&self, ui: &mut Ui, right: Pos2, cx: &mut Cx) {
        let t = cx.t;
        let now = cx.v.cfg.preset_now();
        let all = [
            (MAC, "Façon Mac"),
            (FLUID, "Îlots et widgets"),
            (BARE, "Minimaliste"),
        ];
        let ws = all.map(|a| width(ui.painter(), a.1, semi(12.0)) + 24.0);
        let mut x = right.x - ws.iter().sum::<f32>();
        let r = Rect::from_min_max(pos2(x, right.y - 16.0), pos2(right.x, right.y + 16.0));
        rr(ui.painter(), r, R_CTRL, t.raised.gamma_multiply(0.5));
        for ((id, name), w) in all.into_iter().zip(ws) {
            let q = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            x += w;
            let (resp, h) = hot(ui, q, ("style", id));
            let on = now == Some(id);
            if on {
                thumb(ui.painter(), q.shrink(2.0), R_CTRL, &t)
            }
            text(
                ui.painter(),
                q.center(),
                Align2::CENTER_CENTER,
                name,
                semi(12.0),
                if on {
                    t.text
                } else {
                    t.dim.lerp_to_gamma(t.text, h)
                },
            );
            if resp.clicked() && !on {
                cx.s.set(|c| c.choose(id))
            }
        }
    }
    fn keyboard(&mut self, ui: &Ui, cx: &mut Cx) {
        let hit = |m: Modifiers, k: Key| ui.is_enabled() && ui.input_mut(|i| i.consume_key(m, k));
        let m = Module::ALL[self.sel];
        for (k, right) in [(Key::ArrowLeft, false), (Key::ArrowRight, true)] {
            if hit(Modifiers::SHIFT, k) {
                self.keys = true;
                cx.s.set(|c| match c.studio.at(m) {
                    Some(_) => c.studio.shift(m, right),
                    None if right => c.lay(m, Side::Right, 0),
                    None => c.lay(m, Side::Left, usize::MAX),
                })
            }
        }
        for (k, d) in [
            (Key::ArrowLeft, 5),
            (Key::ArrowRight, 1),
            (Key::ArrowUp, 3),
            (Key::ArrowDown, 3),
        ] {
            if hit(Modifiers::NONE, k) {
                (self.keys, self.sel) = (true, (self.sel + d) % 6)
            }
        }
        if hit(Modifiers::NONE, Key::Enter) || hit(Modifiers::NONE, Key::Space) {
            self.keys = true;
            flip(m, cx)
        }
        if ui.input(|i| i.pointer.any_pressed()) {
            self.keys = false
        }
    }
    /// La barre en petit : l'encoche au milieu, les widgets de chaque côté.
    fn strip(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let held = widget::dragged(ui.ctx());
        let k = fade(
            ui.ctx(),
            ui.scope_id().with("accueille"),
            held.is_some(),
            0.16,
        );
        rr(&p, r, R_CARD, t.surface);
        p.rect_stroke(
            r,
            CornerRadius::same(R_CARD as u8),
            Stroke::new(1.5, t.fill.gamma_multiply(k)),
            StrokeKind::Inside,
        );
        let notch = Rect::from_center_size(r.center(), vec2(96.0, 32.0));
        rr(&p, notch, FULL, t.bg.to_opaque());
        text(
            &p,
            notch.center(),
            Align2::CENTER_CENTER,
            "Encoche",
            regular(12.0),
            t.dim,
        );
        self.chips.clear();
        for side in [Side::Left, Side::Right] {
            let zone = match side {
                Side::Left => r.with_max_x(notch.left()),
                Side::Right => r.with_min_x(notch.right()),
            }
            .shrink(8.0);
            let v = cx.v.cfg.studio.side(side).clone();
            if v.is_empty() {
                text(
                    &p,
                    zone.center(),
                    Align2::CENTER_CENTER,
                    match (side, held.is_some()) {
                        (_, true) => "Lâche-le ici",
                        (Side::Left, _) => "À gauche",
                        _ => "À droite",
                    },
                    regular(12.0),
                    t.dim,
                );
                continue;
            }
            let n = v.len() as f32;
            let cw = ((zone.width() + 8.0) / n - 8.0).min(152.0);
            // Chacun se tient du côté où il est sur la vraie barre.
            let mut x = match side {
                Side::Left => zone.left(),
                Side::Right => zone.right() - n * (cw + 8.0) + 8.0,
            };
            for m in v {
                let at = x - r.left();
                x += cw + 8.0;
                self.chips.push((m, r.left() + at + cw / 2.0));
                let at = glide(ui.ctx(), ui.scope_id().with(("jeton", m)), at, 0.24);
                let q =
                    Rect::from_min_size(pos2(r.left() + at, r.center().y - 16.0), vec2(cw, 32.0));
                self.token(ui, q, m, held == Some(m), cx)
            }
        }
    }
    fn token(&mut self, ui: &Ui, q: Rect, m: Module, held: bool, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter();
        let resp = ui.interact(
            q,
            ui.scope_id().with(("jeton pris", m)),
            Sense::click_and_drag(),
        );
        let h = fade(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
        let a = if held { 0.35 } else { 1.0 };
        rr(
            p,
            q,
            FULL,
            t.raised.lerp_to_gamma(t.line, 0.4 * h).gamma_multiply(a),
        );
        let lost = !cx.v.shows(m);
        let ink = if lost { t.dim } else { t.text }.gamma_multiply(a);
        let wide = q.width() > 88.0;
        let c = if wide {
            pos2(q.left() + 18.0, q.center().y)
        } else {
            q.center()
        };
        text(p, c, Align2::CENTER_CENTER, glyph(m), icon(18.0), ink);
        if resp.drag_started() {
            self.new = false;
            widget::drag(ui.ctx(), Some(m))
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if wide {
            text_clip(
                p,
                pos2(q.left() + 32.0, q.center().y),
                Align2::LEFT_CENTER,
                brief(m),
                semi(12.0),
                ink,
                q.width() - 60.0,
            );
            let b = Rect::from_center_size(pos2(q.right() - 16.0, q.center().y), Vec2::splat(24.0));
            let (x, h) = hot(ui, b, ("ôter", m));
            rr(p, b, FULL, t.line.gamma_multiply(h * a));
            text(
                p,
                b.center(),
                Align2::CENTER_CENTER,
                ic::X,
                icon(12.0),
                t.dim.lerp_to_gamma(t.text, h).gamma_multiply(a),
            );
            if x.clicked() {
                cx.s.set(|c| c.studio.remove(m))
            }
        }
    }
    /// Les boutons d'état, qui ne sont pas des widgets mais se choisissent au même endroit.
    fn buttons(&self, ui: &mut Ui, at: Pos2, w: f32, cx: &mut Cx) {
        let t = cx.t;
        let l = text(
            ui.painter(),
            at + vec2(0.0, 14.0),
            Align2::LEFT_CENTER,
            "Boutons à droite",
            regular(12.0),
            t.dim,
        );
        let mut x = l.right() + 12.0;
        let twice = cx.v.shows(Module::Controls);
        for (b, name) in [
            (Btn::Net, "Wi-Fi"),
            (Btn::Bluetooth, "Bluetooth"),
            (Btn::Sound, "Son"),
            (Btn::Battery, "Batterie"),
            (Btn::Notifs, "Notifications"),
            (Btn::Clock, "Heure"),
        ] {
            // Le widget « Contrôles » s'en occupe.
            if twice && status::TOGETHER.contains(&b) {
                continue;
            }
            let cw = width(ui.painter(), name, semi(12.0)) + 24.0;
            if x + cw > at.x + w {
                break;
            }
            let q = Rect::from_min_size(pos2(x, at.y), vec2(cw, 28.0));
            x += cw + 8.0;
            let on = !cx.v.cfg.status_in_pill() && cx.v.cfg.buttons.contains(&b);
            let (resp, h) = hot(ui, q, ("bouton d'état", name));
            let k = fade(ui.ctx(), resp.id.with("choisi"), on, 0.16);
            rr(
                ui.painter(),
                q,
                FULL,
                t.raised.gamma_multiply(0.35 + 0.25 * h + 0.4 * k),
            );
            if k > 0.0 {
                ui.painter().rect_stroke(
                    q,
                    CornerRadius::same(14),
                    Stroke::new(1.5, t.fill.gamma_multiply(k)),
                    StrokeKind::Inside,
                );
            }
            text(
                ui.painter(),
                q.center(),
                Align2::CENTER_CENTER,
                name,
                semi(12.0),
                t.dim.lerp_to_gamma(t.text, k.max(h)),
            );
            if resp.clicked() {
                cx.s.set(|c| {
                    let pill = c.status_in_pill();
                    if pill {
                        c.status = if c.split { Place::Top } else { Place::Bar };
                        c.pill_status = false;
                    }
                    if on {
                        c.buttons.retain(|x| *x != b)
                    } else if !c.buttons.contains(&b) {
                        c.buttons.push(b)
                    }
                })
            }
        }
    }
    /// Un widget du tiroir, tel qu'il sera dans la barre.
    fn card(&mut self, ui: &mut Ui, q: Rect, i: usize, m: Module, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let resp = ui.interact(
            q,
            ui.scope_id().with(("tiroir", m)),
            Sense::click_and_drag(),
        );
        let h = fade(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
        let on = cx.v.cfg.studio.has(m);
        rr(&p, q, R_CARD, t.surface.lerp_to_gamma(t.raised, 0.5 * h));
        if self.keys && self.sel == i {
            p.rect_stroke(
                q.expand(3.0),
                CornerRadius::same(R_CARD as u8 + 3),
                Stroke::new(2.0, t.accent),
                StrokeKind::Inside,
            );
        }
        text(
            &p,
            pos2(q.left() + 16.0, q.top() + 20.0),
            Align2::LEFT_CENTER,
            m.title(),
            semi(13.0),
            t.text,
        );
        let k = fade(ui.ctx(), resp.id.with("posé"), on, 0.16);
        let say = match (on, cx.v.shows(m)) {
            (true, false) => "Pas la place",
            (true, _) => "Dans la barre",
            _ => "Ajouter",
        };
        let a = text(
            &p,
            pos2(q.right() - 16.0, q.top() + 20.0),
            Align2::RIGHT_CENTER,
            say,
            regular(12.0),
            t.dim.lerp_to_gamma(t.accent, k.max(h)),
        );
        text(
            &p,
            pos2(a.left() - 12.0, a.center().y),
            Align2::CENTER_CENTER,
            match (on, cx.v.shows(m)) {
                (true, false) => ic::INFO,
                (true, _) => ic::CHECK,
                _ => ic::PLUS,
            },
            icon(12.0),
            t.dim.lerp_to_gamma(t.accent, k.max(h)),
        );
        // Le vrai dessin, sans ses clics.
        let room = Rect::from_center_size(
            pos2(q.center().x, q.top() + 54.0),
            vec2(q.width() - 32.0, 36.0),
        );
        rr(&p, room, FULL, t.bg.to_opaque());
        let mut u = ui.new_child(UiBuilder::new().max_rect(room).id_salt(("essai", m)));
        u.set_clip_rect(ui.clip_rect().intersect(room));
        u.disable();
        u.set_opacity(ui.opacity());
        if !self.fell[i] {
            // Ce qu'il dirait au survol de la barre ne vaut pas ici.
            let hover = cx.peek.hover.take();
            self.fell[i] = guard::catch(|| {
                let w = widget::wide(m, &p, cx);
                let w = if w.0 <= room.width() { w.0 } else { w.1 };
                let at = Rect::from_center_size(room.center(), vec2(w, room.height()));
                widget::paint(m, &mut u, at, cx, Slot::Bubble)
            })
            .is_none();
            cx.peek.hover = hover;
        }
        let mut detail = if self.fell[i] {
            "Il a eu un souci".into()
        } else {
            match m {
                Module::Perf => widget::figures(cx),
                m => widget::tell(m, cx),
            }
        };
        let low = pos2(q.left() + 16.0, q.bottom() - 18.0);
        // La météo demande une ville : le dire là où on la cherche.
        let mut right = q.right() - 16.0;
        if m == Module::Weather && !cx.v.cfg.weather {
            let b =
                Rect::from_min_max(pos2(right - 104.0, low.y - 12.0), pos2(right, low.y + 12.0));
            if cx.chip(ui, b, "Choisir ma ville", "ville") {
                cx.ask(Ask::Settings("Données"));
                return;
            }
            right = b.left() - 8.0;
            detail = "Sans météo".into();
        }
        text_clip(
            &p,
            low,
            Align2::LEFT_CENTER,
            &detail,
            regular(12.0),
            t.dim,
            right - low.x,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab)
        }
        if resp.drag_started() {
            self.new = !on;
            widget::drag(ui.ctx(), Some(m))
        }
        if resp.clicked() {
            self.sel = i;
            flip(m, cx)
        }
    }
    /// Pendant qu'on tient un widget : la barre prend tout de suite la forme qu'elle aura si on le lâche là.
    fn carry(&mut self, ui: &Ui, strip: Rect, cx: &mut Cx) {
        let ctx = ui.ctx();
        let Some(m) = widget::dragged(ctx) else {
            return;
        };
        let (at, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        if !down {
            return widget::drag(ctx, None);
        }
        let Some(at) = at else { return };
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        match self.target(ctx, strip, m, at, cx) {
            Some((side, i)) => {
                if cx.v.cfg.studio.at(m) != Some((side, i)) {
                    cx.s.set(|c| c.lay(m, side, i))
                }
            }
            // Il venait du tiroir : rien n'est décidé tant qu'on ne l'a pas lâché sur la barre.
            None if self.new => cx.s.set(|c| c.studio.remove(m)),
            None => {}
        }
        // Il suit la souris par-dessus tout, panneau et barre.
        let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("widget en main")));
        let t = cx.t;
        let w = width(&p, m.title(), semi(13.0)) + 56.0;
        let r = Rect::from_center_size(at, vec2(w, 36.0));
        shade(&p, r, FULL, t.dark, 1.0, 0.0);
        rr(&p, r, FULL, t.fill);
        text(
            &p,
            pos2(r.left() + 24.0, at.y),
            Align2::CENTER_CENTER,
            glyph(m),
            icon(18.0),
            t.on_accent,
        );
        text(
            &p,
            pos2(r.left() + 40.0, at.y),
            Align2::LEFT_CENTER,
            m.title(),
            semi(13.0),
            t.on_accent,
        );
    }
    /// La place que montre la souris, sur la maquette ou sur la vraie barre.
    fn target(
        &self,
        ctx: &Context,
        strip: Rect,
        m: Module,
        at: Pos2,
        cx: &Look,
    ) -> Option<(Side, usize)> {
        let (mid, v) = if strip.expand(16.0).contains(at) {
            (strip.center().x, self.chips.clone())
        } else {
            let real = |s: Slot| {
                let near = if cx.low(s) {
                    at.y > cx.high - cx.band
                } else {
                    at.y < cx.band
                };
                near.then(|| {
                    ctx.data(|d| d.get_temp::<Vec<(Module, f32)>>(widget::spots_id(s)))
                        .unwrap_or_default()
                })
            };
            let v: Vec<_> = [Slot::Meters, Slot::Status]
                .into_iter()
                .filter_map(real)
                .collect();
            if v.is_empty() {
                return None;
            }
            (cx.width / 2.0, v.concat())
        };
        let side = if at.x < mid { Side::Left } else { Side::Right };
        let list = cx.v.cfg.studio.side(side);
        let i = list
            .iter()
            .filter(|x| **x != m)
            .filter_map(|x| v.iter().find(|c| c.0 == *x))
            .filter(|c| c.1 < at.x)
            .count();
        Some((side, i))
    }
}
/// Posé de son côté habituel, ou retiré.
fn flip(m: Module, cx: &mut Cx) {
    cx.s.set(|c| {
        if c.studio.has(m) {
            c.studio.remove(m)
        } else {
            c.lay(m, m.home(), usize::MAX)
        }
    })
}
/// Son nom sur la maquette, où la place est comptée.
fn brief(m: Module) -> &'static str {
    match m {
        Module::Perf => "PC",
        Module::Weather => "Météo",
        Module::Ai => "IA",
        Module::ScreenTime => "Écran",
        m => m.title(),
    }
}
fn glyph(m: Module) -> &'static str {
    match m {
        Module::Media => ic::MUSIC_NOTES,
        Module::Perf => ic::GAUGE,
        Module::Weather => ic::CLOUD_SUN,
        Module::Ai => ic::SPARKLE,
        Module::ScreenTime => ic::HOURGLASS,
        Module::Controls => ic::SLIDERS_HORIZONTAL,
    }
}
