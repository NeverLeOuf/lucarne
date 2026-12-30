//! L'îlot des applications : la recherche, les icônes, les points des bureaux.
use super::*;

/// Position, largeur et taille animées d'une icône de la barre.
pub(crate) struct Anim {
    pub x: Spring,
    pub w: Spring,
    pub s: Spring,
    pub near: f32,
    pub zoom: Spring, // la même proximité, avec de l'élan : sur un îlot, l'icône dépasse un peu et revient
    pub push: Spring, // ce que ses voisines s'écartent d'elle
    pub jump: Option<f64>,
    pub hop: Option<f64>,   // un seul saut : elle demande qu'on la regarde
    pub dip: Spring,        // elle s'affaisse quand une de ses fenêtres se ferme
    pub was: (usize, bool), // ses fenêtres, et si elle appelait
    pub seen: u64,
}

/// De combien, au plus, les voisines s'écartent de l'icône survolée.
const SPREAD: f32 = 4.0;
/// L'application demande qu'on la regarde.
fn calls(it: &DockItem, cx: &Look) -> bool {
    it.wins.iter().any(|w| w.urgent && !w.active) || cx.v.badge(it).is_some_and(|b| b.urgent)
}
/// Ces panneaux gardent le clavier : choisir une fenêtre dans la barre les referme.
fn covers(o: Open) -> bool {
    matches!(o, Open::App | Open::Search)
}
#[derive(Default)]
pub(super) struct Dock {
    pub items: Vec<DockItem>, // ce qu'il montre à cette image
    pub unit: f32,            // côté d'une case, serrée quand la place manque
    lens: f32,                // la recherche grossit sous la souris, comme les icônes
    pub anim: std::collections::HashMap<String, Anim>,
    gen_: u64,
    glide: Option<Rangef>,
    aside: f32, // écart de cette surbrillance, gardé pendant qu'elle s'efface
    vol_ring: Option<(String, f64)>, // volume réglé à la molette sur une icône : anneau montré un instant
    drag_app: Option<(String, f64)>,
}
impl Island for Dock {
    fn want(&mut self, _: &Painter, cx: &Look, w: &mut place::Want) {
        self.items = cx.v.dock();
        w.icons = self.items.len();
        (w.unit, w.ends, w.desks) = (cx.v.unit(), cx.v.bar_h(), cx.v.desks_width());
    }
    fn got(&mut self, plan: &place::Plan) {
        self.unit = plan.unit
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        // Prêtées le temps du dessin : cliquer une icône change l'îlot.
        let dock = std::mem::take(&mut self.items);
        self.apps(ui, r, &dock, cx);
        self.items = dock;
        desks(ui, r.right(), r.center().y, cx);
    }
}
impl Dock {
    /// Case de la barre sous un point.
    pub fn item_at(&self, m: Pos2, r: Rect, v: &View) -> Option<DockItem> {
        if !r.contains(m) {
            return None;
        }
        v.dock().into_iter().find(|i| {
            self.anim
                .get(&i.id())
                .is_some_and(|a| (a.x.x..a.x.x + a.w.x).contains(&(m.x - r.left())))
        })
    }
    /// Milieu de l'icône d'une application, depuis le bord gauche de l'îlot.
    pub fn middle(&self, key: &str) -> Option<f32> {
        self.anim
            .iter()
            .find(|a| a.0 == key)
            .map(|a| a.1.x.x + self.unit / 2.0)
    }
    pub fn activate(&mut self, it: &DockItem, cx: &Look) {
        match it.wins.iter().position(|w| w.active) {
            // Déjà devant : on la range ; s'il y en a plusieurs, on passe à la suivante.
            Some(0) if it.wins.len() == 1 => cx.s.act(Action::Minimize(it.wins[0].id.clone())),
            Some(n) => {
                cx.s.act(Action::Focus(it.wins[(n + 1) % it.wins.len()].id.clone()))
            }
            None if !it.wins.is_empty() => cx.s.act(Action::Focus(it.wins[0].id.clone())),
            None => {
                if let Some(a) = &it.app {
                    cx.s.act(Action::Launch(Box::new(a.clone())));
                    if let Some(x) = self.anim.get_mut(&it.id()) {
                        x.jump = Some(cx.now)
                    }
                }
            }
        }
    }
    fn apps(&mut self, ui: &mut Ui, r: Rect, dock: &[DockItem], cx: &mut Cx) {
        let t = cx.t;
        let (u, hb) = (self.unit, cx.v.bar_h());
        let mac = cx.v.cfg.dock();
        let z = u / 34.0;
        // Taille d'une icône au repos, et ce qu'elle gagne sous la souris. Sur un dock elle grandit vers le haut, posée
        // sur ses pieds, et sort un peu du verre.
        let isle = cx.v.cfg.single() && pace().kind == Motion::Lively;
        let (size, grows) = if mac {
            (40.0, 14.0)
        } else if isle {
            (u * 0.6, 8.0)
        } else {
            (u * 0.62, 5.0)
        };
        let c = pos2(r.left() + hb / 2.0, r.center().y);
        let (resp, h) = hot(
            ui,
            cx.reach(Rect::from_center_size(c, vec2(hb - 4.0, hb)), Slot::Dock),
            "loupe",
        );
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.05)));
        let mouse = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|m| cx.reach(r, Slot::Dock).contains(*m) && cx.open == Open::None);
        // Loupe douce : l'icône sous la souris grossit, ses voisines un peu.
        let near = |x: f32| {
            mouse.map_or(0.0, |m| {
                let d = ((m.x - x) / (1.7 * u)).abs().min(1.0);
                (1.0 - d * d).powi(2)
            })
        };
        let ink = t.accent.gamma_multiply(0.16 + 0.2 * h);
        let c = if mac {
            // Une icône parmi les autres : même taille, même geste.
            let to = near(c.x);
            self.lens += (to - self.lens) * (1.0 - (-dt * 18.0).exp());
            if (self.lens - to).abs() < 0.004 {
                self.lens = to
            } else {
                ui.ctx().request_repaint()
            }
            let s = size + grows * self.lens;
            let q = Rect::from_center_size(c - vec2(0.0, (s - size) / 2.0 + 1.0), Vec2::splat(s));
            rr(ui.painter(), q, R_CARD, ink);
            q.center()
        } else {
            ui.painter().circle_filled(
                c,
                if cx.v.cfg.single() {
                    18.0
                } else {
                    hb / 2.0 - 4.0
                } + h,
                ink,
            );
            c
        };
        text(
            ui.painter(),
            c,
            Align2::CENTER_CENTER,
            ic::MAGNIFYING_GLASS,
            icon(16.0 + h),
            t.accent,
        );
        if resp.hovered() {
            cx.peek.hover = Some((
                "loupe".into(),
                format!(
                    "Palette\nActions, calculs, réglages · {}",
                    keys::palette(&cx.v.cfg)
                ),
                c.x,
            ))
        }
        if resp.clicked() {
            cx.peek.dismiss();
            cx.toggle(Open::Search)
        }
        if resp.secondary_clicked() {
            cx.peek.dismiss();
            cx.ask(Ask::BarMenu(Slot::Dock))
        }
        let mut left = hb;
        let centers: Vec<(&str, f32)> = dock
            .iter()
            .scan(r.left() + left, |x, d| {
                let c = *x + u / 2.0;
                *x += u;
                Some((d.key.as_str(), c))
            })
            .collect();
        // Ressorts : une icône qui arrive grandit, celles qui la suivent s'écartent.
        self.gen_ += 1;
        let cold = self.anim.is_empty();
        let mut moving = false;
        let mut place = vec![];
        for it in dock {
            let a = self.anim.entry(it.id()).or_insert_with(|| Anim {
                x: Spring::new(left),
                w: Spring::new(u),
                s: Spring::new(if cold { 100.0 } else { 0.0 }),
                near: 0.0,
                zoom: Spring::new(0.0),
                push: Spring::new(0.0),
                jump: None,
                hop: None,
                dip: Spring::new(0.0),
                was: (it.wins.len(), calls(it, cx)),
                seen: 0,
            });
            (a.x.to, a.w.to, a.s.to, a.seen) = (left, u, 100.0, self.gen_);
            left += u;
            a.x.step(dt, 22.0, 0.82);
            a.w.step(dt, 22.0, 0.95);
            a.s.step(dt, 20.0, 0.62);
            let near = near(r.left() + a.x.x + u / 2.0);
            a.near += (near - a.near) * (1.0 - (-dt * 18.0).exp());
            if a.near < 0.004 {
                a.near = near
            }
            if !a.x.done() || !a.w.done() || !a.s.done() || (a.near - near).abs() > 0.01 {
                moving = true
            }
            let mut close = a.near;
            if isle {
                let mid = r.left() + a.x.x + u / 2.0;
                // Écart le plus fort à mi-chemin, nul sous la souris et au loin : les cases, elles, ne bougent pas.
                let away = mouse.map_or(0.0, |m| {
                    let d = (mid - m.x) / (2.4 * u);
                    if d.abs() < 1.0 {
                        d * (1.0 - d.abs()) * 4.0 * SPREAD
                    } else {
                        0.0
                    }
                });
                (a.zoom.to, a.push.to) = (near * 100.0, away);
                a.zoom.step(dt, 24.0, 0.55);
                a.push.step(dt, 22.0, 0.7);
                moving |= !a.zoom.done() || !a.push.done();
                close = a.zoom.x / 100.0
            } else {
                (a.zoom, a.push) = (Spring::new(a.near * 100.0), Spring::new(0.0))
            }
            // Lancement : l'icône rebondit jusqu'à ce que la fenêtre arrive.
            let (mut dy, mut squash) = (0.0, 0.0);
            if pace().kind == Motion::Off {
                (a.jump, a.hop) = (None, None)
            }
            let is = (it.wins.len(), calls(it, cx));
            let was = std::mem::replace(&mut a.was, is);
            if pace().kind == Motion::Lively {
                if is.0 < was.0 {
                    a.dip.v += 130.0
                }
                if is.1 && !was.1 && a.jump.is_none() {
                    a.hop = Some(now)
                }
            }
            a.dip.step(dt, 20.0, 0.7);
            moving |= !a.dip.done();
            if let Some(t0) = a.hop {
                let f = (now - t0) as f32 * 1.8;
                if f < 1.0 {
                    dy = -(f * std::f32::consts::PI).sin() * 8.0;
                    moving = true
                } else {
                    a.hop = None
                }
            }
            dy += a.dip.x;
            if let Some(t0) = a.jump {
                let k = (now - t0) as f32;
                if (!it.wins.is_empty() && (k * 1.8).fract() < 0.1) || k > 5.0 {
                    a.jump = None;
                    a.s.x = 94.0;
                    moving = true
                } else {
                    // Elle s'aplatit un peu en touchant la barre, puis repart.
                    let f = (k * 1.8).fract();
                    dy = -(f * std::f32::consts::PI).sin() * 8.0;
                    if pace().kind == Motion::Lively {
                        squash = (1.0 - f.min(1.0 - f) / 0.16).max(0.0)
                    }
                    moving = true
                }
            }
            place.push((
                a.x.x,
                a.w.x,
                (a.s.x / 100.0).max(0.0),
                close,
                dy,
                squash,
                a.push.x,
            ));
        }
        // Un fichier tenu sur une icône fait venir sa fenêtre, pour l'y déposer.
        let over =
            cx.v.drag
                .pos
                .filter(|_| cx.v.drag.over)
                .and_then(|m| self.item_at(m, cx.reach(r, Slot::Dock), cx.v));
        match over {
            Some(i) => {
                if self.drag_app.as_ref().is_none_or(|d| d.0 != i.id()) {
                    self.drag_app = Some((i.id(), now))
                }
                let t0 = self.drag_app.as_ref().map_or(now, |d| d.1);
                if now - t0 > 0.7 {
                    if let Some(w) = i.wins.first().filter(|w| !w.active && t0 > 0.0) {
                        cx.s.act(Action::Focus(w.id.clone()))
                    }
                    if let Some(d) = &mut self.drag_app {
                        d.1 = f64::MAX
                    }
                } else {
                    ui.ctx().request_repaint_after_secs(0.1)
                }
            }
            None => self.drag_app = None,
        }
        let g = self.gen_;
        self.anim.retain(|_, a| a.seen == g);
        if moving {
            ui.ctx().request_repaint()
        }
        // Une seule surbrillance, qui glisse d'une fenêtre à l'autre.
        let act = dock.iter().position(|d| d.wins.iter().any(|w| w.active));
        let k = fade(ui.ctx(), ui.scope_id().with("actif"), act.is_some(), 0.15);
        if let Some(i) = act {
            // Le bord de devant part vite, l'autre le rattrape : la surbrillance s'étire en route et on voit d'où elle vient.
            let to = Rangef::new(place[i].0, place[i].0 + place[i].1);
            self.glide = Some(slide(ui.ctx(), ui.scope_id().with("devant"), to))
        }
        if let Some(q) = self.glide
            && k > 0.0
        {
            // Elle suit son icône, écartée par la voisine qu'on survole.
            if let Some(i) = act {
                self.aside = place[i].6
            }
            let cell = Rect::from_x_y_ranges(r.left() + q.min..=r.left() + q.max, r.y_range())
                .translate(vec2(self.aside, 0.0));
            // Le dock laisse ses icônes nues : le trait dessous suffit à dire laquelle est devant.
            if !mac {
                rr(
                    ui.painter(),
                    cell.shrink2(vec2(2.0, 3.0)),
                    R_CTRL,
                    t.raised.gamma_multiply(0.8 * k),
                )
            }
            gleam(
                ui.painter(),
                pos2(cell.center().x, r.bottom() - 3.5),
                14.0 + (cell.width() - u).max(0.0) * 0.6,
                18.0,
                &t,
                k,
            );
        }
        for (n, it) in dock.iter().enumerate() {
            let (x, w, grow, near, dy, squash, push) = place[n];
            let cell = Rect::from_min_size(pos2(r.left() + x, r.top()), vec2(w, hb));
            let c = pos2(cell.left() + u / 2.0, r.center().y);
            let id = ui.scope_id().with(("app", it.id()));
            let resp = ui.interact(cx.reach(cell, Slot::Dock), id, Sense::click_and_drag());
            let h = fade(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
            let press = fade(
                ui.ctx(),
                id.with("p"),
                resp.is_pointer_button_down_on(),
                0.07,
            );
            let active = act == Some(n);
            let p = ui.painter();
            if !active && !mac {
                rr(
                    p,
                    cell.shrink2(vec2(2.0, 3.0)).translate(vec2(push, 0.0)),
                    R_CTRL,
                    t.raised.gamma_multiply(0.6 * h),
                );
            }
            if self.drag_app.as_ref().is_some_and(|d| d.0 == it.id()) {
                p.rect_stroke(
                    cell.shrink2(vec2(1.0, 2.0)),
                    CornerRadius::same(R_CTRL as u8),
                    Stroke::new(2.0, t.accent),
                    StrokeKind::Inside,
                );
            }
            let s = (size + grows * near) * grow * (1.0 - 0.14 * press);
            let up = if mac { grows * near / 2.0 } else { 0.0 };
            let at = c + vec2(push, dy - 1.0 - up);
            let flat = vec2(s * (1.0 + 0.08 * squash), s * (1.0 - 0.12 * squash));
            app_icon(
                p,
                Rect::from_center_size(at + vec2(0.0, (s - flat.y) / 2.0), flat),
                cx.img,
                &it.icon_key(),
                &it.name,
                &t,
            );
            // Le coin de l'icône, où qu'elle soit montée.
            let corner = at + vec2(0.43, -0.43) * s;
            let calls = calls(it, cx);
            // Un point par fenêtre, trois au plus.
            if !it.wins.is_empty() && !active {
                let m = it.wins.len().min(3);
                for j in 0..m {
                    p.circle_filled(
                        pos2(
                            c.x + push + (j as f32 - (m - 1) as f32 / 2.0) * 5.0,
                            r.bottom() - 4.0,
                        ),
                        if calls { 2.2 } else { 1.7 },
                        if calls { t.call() } else { t.dim },
                    );
                }
            }
            let b = cx.v.badge(it).cloned().unwrap_or_default();
            if b.show_progress {
                let q = Rect::from_center_size(pos2(c.x + push, r.bottom() - 4.0), vec2(24.0, 3.0));
                rr(p, q, FULL, t.bg);
                // Une application peut envoyer NaN, que `clamp` laisserait passer.
                let prog = if b.progress.is_nan() {
                    0.0
                } else {
                    b.progress.clamp(0.0, 1.0)
                };
                rr(
                    p,
                    q.with_max_x(lerp(q.left()..=q.right(), prog)),
                    FULL,
                    t.fill,
                );
            }
            // Son de l'application : pastille, molette pour le volume, Ctrl + clic du milieu pour couper.
            let (ids, vol, muted, live) = {
                let v = cx.v.sound(it);
                (
                    v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
                    v.iter().map(|s| s.vol).fold(0.0, f32::max),
                    !v.is_empty() && v.iter().all(|s| s.muted),
                    v.iter().any(|s| s.live),
                )
            };
            if b.show_count && b.count > 0 {
                let s = if b.count > 99 {
                    "99+".into()
                } else {
                    b.count.to_string()
                };
                let q = Rect::from_center_size(
                    corner,
                    vec2((width(p, &s, semi(10.0)) + 8.0).max(15.0), 15.0),
                );
                rr(p, q.expand(1.5), R_CTRL, t.bg);
                rr(p, q, R_CTRL, t.fill);
                text(
                    p,
                    q.center(),
                    Align2::CENTER_CENTER,
                    s,
                    semi(10.0),
                    t.on_accent,
                );
            } else if live || muted {
                let q = corner;
                p.circle_filled(q, 7.0, t.bg);
                text(
                    p,
                    q,
                    Align2::CENTER_CENTER,
                    if muted {
                        ic::SPEAKER_X
                    } else {
                        ic::SPEAKER_HIGH
                    },
                    icon(12.0),
                    if muted { t.warn } else { t.accent },
                );
            }
            if !active && calls {
                p.circle_filled(c + vec2(push, 0.0) + vec2(-10.0, -9.0) * z, 5.0, t.bg);
                p.circle_filled(c + vec2(push, 0.0) + vec2(-10.0, -9.0) * z, 3.5, t.call());
            }
            let d = ui.input(|i| i.smooth_scroll_delta().y);
            if resp.hovered() && d != 0.0 && !ids.is_empty() {
                cx.set_streams(ids.clone(), Some((vol + d / 500.0).clamp(0.0, 1.0)), None);
                self.vol_ring = Some((it.key.clone(), now));
            }
            // Sans son à régler, la molette passe d'une fenêtre à l'autre.
            if resp.hovered() && ids.is_empty() && it.wins.len() > 1 {
                let k = notch(ui);
                if k != 0 {
                    let n = it.wins.len();
                    let i = it
                        .wins
                        .iter()
                        .position(|w| w.active)
                        .map_or(0, |i| if k < 0 { (i + 1) % n } else { (i + n - 1) % n });
                    cx.s.act(Action::Focus(it.wins[i].id.clone()));
                }
            }
            if let Some((k, at)) = &self.vol_ring
                && *k == it.key
                && now - at < 1.2
            {
                let p = ui.painter();
                let c = c + vec2(push, 0.0);
                p.circle_filled(c, 16.0 * z, t.bg);
                ring(p, c, 13.5 * z, vol, 3.0, t.accent, t.raised);
                text(
                    p,
                    c,
                    Align2::CENTER_CENTER,
                    format!("{:.0}", vol * 100.0),
                    semi(10.0),
                    t.text,
                );
                ui.ctx().request_repaint_after_secs(0.2);
            }
            if resp.hovered() && !resp.dragged() {
                cx.peek.hover = Some((
                    it.id(),
                    format!(
                        "{}{}\n{}",
                        it.name,
                        app_key_label(n + 1, cx),
                        if it.wins.is_empty() {
                            "Clic : ouvrir · Clic droit : options"
                        } else if ids.is_empty() {
                            if it.wins.len() > 1 {
                                "Molette : changer de fenêtre · Clic droit : options"
                            } else {
                                "Clic droit : options"
                            }
                        } else {
                            "Molette : volume · Clic droit : options"
                        }
                    ),
                    c.x,
                ))
            }
            if resp.clicked() {
                glow(ui, &resp, cell.shrink2(vec2(2.0, 3.0)), 10.0);
                cx.peek.dismiss();
                if covers(cx.open) {
                    cx.go(Open::None)
                }
                self.activate(it, cx)
            }
            if resp.middle_clicked() {
                cx.peek.dismiss();
                if ui.input(|i| i.modifiers.command) && !ids.is_empty() {
                    cx.set_streams(ids, None, Some(!muted))
                } else if !it.wins.is_empty() {
                    let w = it.wins.iter().find(|w| w.active).unwrap_or(&it.wins[0]);
                    cx.s.act(Action::CloseWin(w.id.clone()))
                } else if let Some(a) = &it.app {
                    cx.s.act(Action::Launch(Box::new(a.clone())))
                }
            }
            if resp.secondary_clicked() {
                cx.ask(Ask::App(it.key.clone()))
            }
            // Glisser une icône épinglée la range à sa nouvelle place.
            if resp.dragged_by(PointerButton::Primary)
                && cx.v.cfg.pinned.contains(&it.key)
                && let Some(m) = resp.interact_pointer_pos()
            {
                cx.peek.dismiss();
                let near = centers
                    .iter()
                    .filter(|x| cx.v.cfg.pinned.iter().any(|k| k == x.0))
                    .min_by(|a, b| (a.1 - m.x).abs().total_cmp(&(b.1 - m.x).abs()))
                    .map(|x| x.0.to_owned());
                if let Some(to) = near.filter(|k| *k != it.key) {
                    cx.s.set(|c| {
                        let v = &mut c.pinned;
                        if let (Some(a), Some(b)) = (
                            v.iter().position(|k| *k == it.key),
                            v.iter().position(|k| *k == to),
                        ) {
                            let k = v.remove(a);
                            v.insert(b, k)
                        }
                    });
                }
            }
        }
    }
}
fn app_key_label(n: usize, cx: &Look) -> String {
    cx.s.get()
        .app_keys
        .get(&n)
        .filter(|k| !k.is_empty())
        .map_or(String::new(), |k| {
            format!(
                "   {}",
                if cx.v.cfg.hide_taskbar {
                    format!("Meta+{n}")
                } else {
                    k.clone()
                }
            )
        })
}
/// Un point par bureau.
fn desks(ui: &mut Ui, right: f32, y: f32, cx: &mut Cx) {
    let t = cx.t;
    let n = cx.v.desks.len();
    if n < 2 {
        return;
    }
    let w = cx.v.desks_width();
    let mut x = right - w + 4.0;
    let mut go = None;
    for (i, (id, _, on)) in cx.v.desks.clone().iter().enumerate() {
        let k = fade(ui.ctx(), Id::unique(("bureau", id)), *on, 0.2);
        let cw = 16.0 + 8.0 * k;
        let q = Rect::from_center_size(pos2(x + cw / 2.0, y), vec2(cw, cx.v.bar_h()));
        let (resp, h) = hot(ui, cx.reach(q, Slot::Dock), ("bureau", i));
        rr(
            ui.painter(),
            Rect::from_center_size(q.center(), vec2(7.0 + 8.0 * k + 1.5 * h, 7.0 + 1.5 * h)),
            FULL,
            t.dim
                .gamma_multiply(0.5 + 0.5 * h)
                .lerp_to_gamma(t.accent, k),
        );
        if resp.clicked() {
            if covers(cx.open) {
                cx.go(Open::None)
            }
            go = Some(i)
        }
        if resp.secondary_clicked() {
            cx.peek.dismiss();
            cx.toggle(Open::Desks)
        }
        if resp.hovered() {
            cx.peek.hover = Some((
                format!("bureau {i}"),
                format!(
                    "{}\n{}",
                    cx.v.desk_label(i),
                    if *on { "Tu es ici" } else { "Clic : y aller" }
                ) + " · Clic droit : gérer les bureaux",
                q.center().x,
            ));
            if let d @ (1 | -1) = notch(ui) {
                go = Some(
                    (cx.v.desks.iter().position(|d| d.2).unwrap_or(0) as i32 - d)
                        .clamp(0, n as i32 - 1) as usize,
                )
            }
        }
        x += cw;
    }
    if let Some(i) = go
        && !cx.v.desks[i].2
    {
        cx.s.act(Action::Desktop(cx.v.desks[i].0.clone()))
    }
}
