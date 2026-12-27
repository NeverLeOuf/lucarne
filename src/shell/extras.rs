//! Aperçus au survol, menus des icônes de notification, petits raccourcis de la barre.
use super::*;

/// Position, largeur et taille animées d'une icône de la barre.
pub(crate) struct Anim { pub x: Spring, pub w: Spring, pub s: Spring, pub near: f32, pub jump: Option<f64>, pub seen: u64 }

#[derive(Default)]
pub(crate) struct Peek {
    /// Icône survolée pendant cette image : clé, texte de l'étiquette, centre x.
    pub hover: Option<(String, String, f32)>,
    wait: Option<(String, f64)>,
    leave: Option<f64>,
    cur: Option<(String, String, f32)>,
    last: Option<(String, String, f32)>,
    rect: Option<SpringRect>,
    a: f32,
    /// L'aperçu montré est celui d'une application, pas une simple étiquette.
    app: bool,
    pub block: bool,
    asked: f64,
    /// Bord d'où sort l'aperçu.
    pub low: bool,
    tex: std::collections::HashMap<String, (u64, TextureHandle)>,
}
impl Peek {
    pub fn on(&self) -> bool { self.cur.is_some() }
    pub fn visible(&self) -> bool { self.a > 0.0 }
    /// Où l'aperçu reçoit la souris : plus nulle part dès qu'il se referme.
    pub fn area(&self) -> Option<Rect> { self.rect.filter(|_| self.cur.is_some()).map(|r| r.rect()) }
    /// Où l'aperçu est peint, fondu de sortie compris.
    pub fn painted(&self) -> Option<Rect> { self.rect.map(|r| r.rect()) }
    /// Un clic a répondu : l'aperçu attend que la souris reparte pour revenir.
    pub fn dismiss(&mut self) { self.cur = None; self.wait = None; self.block = true }
}
const CARD: Vec2 = vec2(208.0, 158.0);

impl Shell {
    /// Dernière miniature connue d'une fenêtre.
    pub(super) fn thumb(&mut self, ctx: &Context, id: &str) -> Option<TextureHandle> {
        let d = self.s.get();
        if let Some((n, i)) = d.shots.get(id) && self.peek.tex.get(id).is_none_or(|t| t.0 != *n) {
            let i = i.clone();
            let n = *n;
            drop(d);
            match self.peek.tex.get_mut(id) {
                Some(t) => { t.0 = n; t.1.set(i, TextureOptions::LINEAR) }
                None => { self.peek.tex.insert(id.into(), (n, ctx.load_texture(format!("fenetre {id}"), i, TextureOptions::LINEAR))); }
            }
        }
        self.peek.tex.get(id).map(|t| t.1.clone())
    }
    /// Demande des miniatures fraîches, au plus une fois par `every` secondes.
    pub(super) fn ask_thumbs(&mut self, ctx: &Context, wins: &[Win], every: f64) {
        if !cfg!(target_os = "linux") || !self.v.cfg.previews || wins.is_empty() { return }
        let t = ctx.input(|i| i.time);
        if t - self.peek.asked >= every && !std::mem::replace(&mut self.s.get().shooting, true) {
            self.peek.asked = t;
            self.s.act(Action::Shots(wins.iter().map(|w| w.id.clone()).collect()));
        }
        ctx.request_repaint_after_secs(every as f32);
    }
    pub(super) fn forget_thumbs(&mut self) {
        let live: std::collections::HashSet<&String> = self.v.windows.iter().map(|w| &w.id).collect();
        self.peek.tex.retain(|k, _| live.contains(k));
        self.s.get().shots.retain(|k, _| live.contains(k));
    }
    /// Image d'une fenêtre dans un cadre, ou l'icône de l'application en attendant.
    pub(super) fn window_card(&mut self, ui: &Ui, q: Rect, w: &Win, icon_key: &str, name: &str) {
        let (p, t) = (ui.painter().clone(), self.t);
        rr(&p, q, 10.0, t.surface);
        if let Some(x) = self.thumb(ui.ctx(), &w.id) {
            let s = x.resolution_vec2();
            let k = (q.width() / s.x).min(q.height() / s.y);
            let r = Rect::from_center_size(q.center(), s * k);
            egui::Image::new((x.id(), r.size())).corner_radius(8).paint_at(ui, r);
            app_icon(&p, Rect::from_center_size(q.left_bottom() + vec2(16.0, -14.0), Vec2::splat(22.0)), &mut self.img, icon_key, name, &t);
        } else {
            app_icon(&p, Rect::from_center_size(q.center(), Vec2::splat(44.0)), &mut self.img, icon_key, name, &t);
        }
    }

    pub(super) fn peek_ui(&mut self, root: &mut Ui, dock: &[DockItem]) {
        let ctx = root.ctx().clone();
        let (t, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.05)));
        let hover = self.peek.hover.take();
        // L'aperçu sort du bord où se trouve ce qu'on survole ; changer de bord le fait repartir de zéro.
        if let Some((k, ..)) = &hover {
            let low = self.low(if k.starts_with("etat ") || k.starts_with("zone ") { Slot::Status } else if k.starts_with("widget ") { Slot::Meters } else { Slot::Dock });
            if low != self.peek.low { self.peek.low = low; self.peek.cur = None; self.peek.rect = None; self.peek.a = 0.0 }
        }
        let low = self.peek.low;
        let mouse = ctx.input(|i| i.pointer.hover_pos());
        // Le passage entre l'icône et l'aperçu compte comme dessus.
        let over = self.peek.area().is_some_and(|r| mouse.is_some_and(|m| self.fl(&ctx, r.with_min_y(self.band(low) - 8.0), low).expand2(vec2(6.0, 4.0)).contains(m)));
        if self.open != Open::None || self.vis[self.side(low)].hidden { self.peek.cur = None; self.peek.wait = None }
        else if let Some(h) = hover {
            self.peek.leave = None;
            if self.peek.block {}
            else if self.peek.on() { self.peek.cur = Some(h) }
            else {
                let since = match &self.peek.wait { Some((k, s)) if *k == h.0 => *s, _ => { self.peek.wait = Some((h.0.clone(), t)); t } };
                if t - since > 0.3 { self.peek.cur = Some(h); self.peek.asked = -10.0 } else { ctx.request_repaint_after_secs(0.05) }
            }
        } else {
            self.peek.wait = None;
            self.peek.block = false;
            if over { self.peek.leave = None } else if self.peek.on() {
                let s = *self.peek.leave.get_or_insert(t);
                if t - s > 0.18 { self.peek.cur = None } else { ctx.request_repaint_after_secs(0.04) }
            }
        }
        // L'application vient de se fermer : son aperçu n'a plus rien à montrer.
        if self.peek.app && self.peek.cur.as_ref().is_some_and(|c| self.peek.last.as_ref().is_some_and(|l| l.0 == c.0) && !dock.iter().any(|d| d.id() == c.0)) { self.peek.cur = None }
        let on = self.peek.cur.is_some();
        self.peek.a = (self.peek.a + if on { dt / 0.12 } else { -dt / 0.10 }).clamp(0.0, 1.0);
        if on { self.peek.last = self.peek.cur.clone() }
        if self.peek.a <= 0.0 { if self.peek.rect.take().is_some() { self.forget_thumbs() } return }
        if self.peek.a < 1.0 { ctx.request_repaint() }
        let Some((key, label, x)) = self.peek.last.clone() else { return };
        let it = dock.iter().find(|d| d.id() == key);
        if on { self.peek.app = it.is_some() }
        let wins: Vec<Win> = it.filter(|_| self.v.cfg.previews).map_or(vec![], |i| i.wins.iter().take(5).cloned().collect());
        // Première ligne : ce que c'est. Deuxième : ce qu'on peut en faire.
        let (label, hint) = label.split_once('\n').map_or((label.clone(), String::new()), |(a, b)| (a.to_owned(), b.to_owned()));
        let snd = it.map(|i| self.sound(i)).filter(|v| !v.is_empty()).map(|v| (v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), v.iter().map(|s| s.vol).fold(0.0, f32::max), v.iter().all(|s| s.muted)));
        let sh = if snd.is_some() { 44.0 } else { 0.0 };
        let tw = width(root.painter(), &label, semi(13.0)).max(width(root.painter(), &hint, regular(12.0)));
        let hh = if hint.is_empty() { 0.0 } else { 18.0 };
        let size = if wins.is_empty() { vec2((tw + 32.0).max(if sh > 0.0 { 240.0 } else { 0.0 }), 34.0 + hh + sh) } else { vec2((wins.len() as f32 * (CARD.x + 8.0) + 12.0).max(tw + 36.0).max(if sh > 0.0 { 260.0 } else { 0.0 }), CARD.y + 38.0 + sh + if hint.is_empty() { 0.0 } else { 24.0 }) };
        let sw = ctx.viewport_rect().width();
        let want = Rect::from_min_size(pos2((x - size.x / 2.0).clamp(M, (sw - M - size.x).max(M)), self.band(low) + 4.0), size);
        let r = {
            let s = self.peek.rect.get_or_insert_with(|| SpringRect::new(want.translate(vec2(0.0, -10.0))));
            s.to(want);
            s.step(dt);
            if !s.done() { ctx.request_repaint() }
            s.rect()
        };
        let r = self.fl(&ctx, r, low);
        let th = self.t;
        let mut u = root.new_child(UiBuilder::new().max_rect(r).id_salt("apercu"));
        u.set_opacity(self.peek.a);
        // Il s'efface : un clic à cet endroit ne vise plus ses boutons.
        if !on { u.disable() }
        let pn = u.painter().clone();
        self.plate(&pn, 5, r, r, if wins.is_empty() { 15.0 } else { 20.0 }, &th, 0.4);
        u.set_clip_rect(r.shrink(1.0));
        if let Some((ids, vol, muted)) = snd {
            let y = if wins.is_empty() { r.top() + 34.0 + hh } else { r.top() + 34.0 + CARD.y };
            self.stream_row(&mut u, Rect::from_min_size(pos2(r.left() + 12.0, y), vec2(r.width() - 24.0, 34.0)), ids, vol, muted, "apercu");
        }
        if wins.is_empty() {
            text(u.painter(), pos2(r.center().x, r.top() + 17.0), Align2::CENTER_CENTER, &label, semi(13.0), th.text);
            if !hint.is_empty() { text(u.painter(), pos2(r.center().x, r.top() + 37.0), Align2::CENTER_CENTER, &hint, regular(12.0), th.dim); }
            return;
        }
        if !hint.is_empty() { text(u.painter(), pos2(r.center().x, r.bottom() - 15.0), Align2::CENTER_CENTER, &hint, regular(12.0), th.dim); }
        if on { self.ask_thumbs(&ctx, &wins, 0.9) }
        let Some(it) = it else { return };
        let ik = it.icon_key();
        text_clip(u.painter(), r.min + vec2(18.0, 18.0), Align2::LEFT_CENTER, &label, semi(13.0), th.text, r.width() - 36.0);
        for (i, w) in wins.iter().enumerate() {
            let q = Rect::from_min_size(r.min + vec2(10.0 + i as f32 * (CARD.x + 8.0), 32.0), CARD);
            let (resp, h) = hot(&u, q, ("vignette", &w.id));
            rr(u.painter(), q, 14.0, th.raised.gamma_multiply(h.max(if w.active { 0.55 } else { 0.0 })));
            self.window_card(&u, Rect::from_min_size(q.min + vec2(6.0, 6.0), vec2(CARD.x - 12.0, 120.0)), w, &ik, &it.name);
            text_clip(u.painter(), pos2(q.left() + 10.0, q.bottom() - 15.0), Align2::LEFT_CENTER, &w.title, regular(12.0), th.text, CARD.x - 20.0);
            let x = pos2(q.right() - 18.0, q.top() + 18.0);
            let near = mouse.is_some_and(|m| q.contains(m));
            if near {
                u.painter().circle_filled(x, 12.0, th.bg);
                if icon_btn(&u, x, 11.0, ic::X, &th, ("fermer vignette", &w.id)).clicked() { self.s.act(Action::CloseWin(w.id.clone())); continue }
            }
            if resp.clicked() { self.s.act(Action::Focus(w.id.clone())); self.peek.dismiss() }
            if resp.middle_clicked() { self.s.act(Action::CloseWin(w.id.clone())) }
        }
    }

    // ---------- applications : gestes communs à la souris et au clavier ----------
    pub(super) fn activate(&mut self, it: &DockItem) {
        match it.wins.iter().position(|w| w.active) {
            // Déjà devant : on la range ; s'il y en a plusieurs, on passe à la suivante.
            Some(0) if it.wins.len() == 1 => self.s.act(Action::Minimize(it.wins[0].id.clone())),
            Some(n) => self.s.act(Action::Focus(it.wins[(n + 1) % it.wins.len()].id.clone())),
            None if !it.wins.is_empty() => self.s.act(Action::Focus(it.wins[0].id.clone())),
            None => if let Some(a) = &it.app {
                self.s.act(Action::Launch(Box::new(a.clone())));
                if let Some(x) = self.anim.get_mut(&it.id()) { x.jump = Some(self.now) }
            },
        }
    }
    pub(super) fn app_key_label(&self, n: usize) -> String {
        self.s.get().app_keys.get(&n).filter(|k| !k.is_empty()).map_or(String::new(), |k| format!("   {}", if self.v.cfg.hide_taskbar { format!("Meta+{n}") } else { k.clone() }))
    }
    pub(super) fn badge(&self, it: &DockItem) -> Option<&Badge> {
        let k = it.key.trim_end_matches(".desktop");
        self.v.badges.get(k).or_else(|| self.v.badges.iter().find(|b| b.0.eq_ignore_ascii_case(k)).map(|b| b.1))
    }

    // ---------- bureaux virtuels ----------
    pub(super) fn desks_width(&self) -> f32 { if self.v.desks.len() > 1 { self.v.desks.len() as f32 * 14.0 + 22.0 } else { 0.0 } }
    /// Un bureau porte le nom de ce qu'on y fait : « 2 : Firefox, Fichiers ».
    pub(super) fn desk_label(&self, i: usize) -> String {
        let Some((id, name, _)) = self.v.desks.get(i) else { return String::new() };
        let mut v: Vec<(usize, String)> = self.dock(false).into_iter().map(|d| (d.wins.iter().filter(|w| w.desks.contains(id)).count(), d.name)).filter(|x| x.0 > 0).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        let more = if v.len() > 2 { format!(" +{}", v.len() - 2) } else { String::new() };
        let apps = v.into_iter().take(2).map(|x| x.1).collect::<Vec<_>>().join(", ");
        // Un nom choisi à la main passe avant tout.
        let own = name.strip_prefix("Bureau ").or(name.strip_prefix("Desktop ")).is_none_or(|n| n.parse::<u32>().is_err());
        let head = if own { name.clone() } else { format!("Bureau {}", i + 1) };
        if apps.is_empty() { format!("{head}, vide") } else { format!("{head} : {apps}{more}") }
    }
    pub(super) fn draw_desks(&mut self, ui: &mut Ui, right: f32, y: f32) {
        let n = self.v.desks.len();
        if n < 2 { return }
        let w = self.desks_width();
        let mut x = right - w + 4.0;
        let mut go = None;
        for (i, (id, _, on)) in self.v.desks.clone().iter().enumerate() {
            let k = ui.ctx().animate_bool_with_time(Id::unique(("bureau", id)), *on, 0.2);
            let cw = 14.0 + 10.0 * k;
            let q = Rect::from_center_size(pos2(x + cw / 2.0, y), vec2(cw, self.bar_h()));
            let (resp, h) = hot(ui, self.reach(q, Slot::Dock), ("bureau", i));
            rr(ui.painter(), Rect::from_center_size(q.center(), vec2(7.0 + 10.0 * k + 1.5 * h, 7.0 + 1.5 * h)), 5.0, self.t.dim.gamma_multiply(0.5 + 0.5 * h).lerp_to_gamma(self.t.accent, k));
            if resp.clicked() { go = Some(i) }
            if resp.secondary_clicked() { self.peek.dismiss(); self.toggle(Open::Desks) }
            if resp.hovered() { self.peek.hover = Some((format!("bureau {i}"), format!("{}\n{}", self.desk_label(i), if *on { "Tu es ici" } else { "Clic : y aller" }) + " · Clic droit : gérer les bureaux", q.center().x)); if let d @ (1 | -1) = notch(ui) { go = Some((self.v.desks.iter().position(|d| d.2).unwrap_or(0) as i32 - d).clamp(0, n as i32 - 1) as usize) } }
            x += cw;
        }
        if let Some(i) = go && !self.v.desks[i].2 { self.s.act(Action::Desktop(self.v.desks[i].0.clone())) }
    }

    /// Le dernier bureau vide, que les bureaux automatiques recréent dès qu'il manque.
    fn spare(&self, i: usize) -> bool { self.v.cfg.desks_auto && i + 1 == self.v.desks.len() && !self.v.windows.iter().any(|w| w.desks.contains(&self.v.desks[i].0)) }
    pub(super) fn desks_size(&self) -> Vec2 { vec2(380.0, 50.0 + self.v.desks.len().min(12) as f32 * 40.0 + 54.0) }
    /// Aller sur un bureau, en retirer un, tout réunir : les fenêtres ne sont jamais fermées.
    pub(super) fn desks_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let (l, w, base) = (r.left() + 14.0, r.width() - 28.0, ui.opacity());
        text(ui.painter(), pos2(l + 4.0, r.top() + 27.0), Align2::LEFT_CENTER, "Bureaux", semi(15.0), t.text);
        let desks = self.v.desks.clone();
        if desks.is_empty() { text(ui.painter(), pos2(r.right() - 18.0, r.top() + 27.0), Align2::RIGHT_CENTER, "KDE ne répond pas", regular(12.0), t.dim); return }
        let mut y = r.top() + 50.0;
        for (i, (id, _, on)) in desks.iter().enumerate().take(12) {
            let (q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l, y), vec2(w, 36.0)), i);
            let (spare, only) = (self.spare(i), desks.len() < 2);
            let bin = Rect::from_min_max(pos2(q.right() - 92.0, q.top()), q.max);
            let (resp, h) = hot(ui, if spare || only { q } else { q.with_max_x(bin.left()) }, ("aller", id));
            rr(&p, q, 10.0, t.surface.lerp_to_gamma(t.raised, h));
            if *on { rr(&p, Rect::from_min_size(q.min + vec2(5.0, 10.0), vec2(3.0, 16.0)), 2.0, t.accent) }
            text_clip(&p, pos2(q.left() + 16.0, q.center().y), Align2::LEFT_CENTER, &self.desk_label(i), if *on { semi(13.0) } else { regular(13.0) }, t.text, bin.left() - q.left() - 22.0);
            if resp.clicked() && !on { self.s.act(Action::Desktop(id.clone())) }
            if spare { text(&p, pos2(q.right() - 12.0, q.center().y), Align2::RIGHT_CENTER, "toujours prêt", regular(12.0), t.dim); }
            else if !only {
                let (resp, h) = hot(ui, bin, ("retirer", id));
                text(&p, bin.center(), Align2::CENTER_CENTER, "Supprimer", semi(12.0), t.dim.lerp_to_gamma(t.warn, h));
                if resp.clicked() {
                    let busy = self.v.windows.iter().any(|w| w.desks.contains(id));
                    if busy { self.s.toast(format!("Ses fenêtres sont sur le bureau {}", if i > 0 { i } else { 1 })) }
                    self.s.act(Action::DeskDrop(id.clone()));
                }
            }
            y += 40.0;
        }
        ui.set_opacity(base);
        let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(l, y + 6.0), vec2(w, 34.0))).layout(Layout::left_to_right(Align::Center)));
        u.spacing_mut().item_spacing.x = 6.0;
        if !self.v.cfg.desks_auto && button(&mut u, ic::PLUS, "Nouveau", false, &t).clicked() { self.s.act(Action::DeskNew) }
        if desks.len() > 1 && button(&mut u, ic::STACK, "Tout réunir ici", false, &t).clicked() { self.s.act(Action::DeskGather); self.set_open(Open::None) }
    }
    /// « Bureau 1 2 3 » : y envoyer la fenêtre, sans la suivre.
    pub(super) fn send_row(&mut self, ui: &mut Ui, r: Rect, win: &Win) {
        let t = self.t;
        let n = self.v.desks.len().min(8);
        text(ui.painter(), pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, "Bureau", semi(12.0), t.dim);
        let bw = ((r.width() - 64.0) / n as f32).min(48.0);
        for (i, (id, ..)) in self.v.desks.clone().iter().enumerate().take(n) {
            let on = win.desks.contains(id);
            let q = Rect::from_min_size(pos2(r.left() + 64.0 + i as f32 * bw, r.top()), vec2(bw - 6.0, r.height()));
            let (resp, h) = hot(ui, q, ("envoyer", id));
            rr(ui.painter(), q, 10.0, if on { t.fill } else { t.surface.lerp_to_gamma(t.raised, h) });
            text(ui.painter(), q.center(), Align2::CENTER_CENTER, format!("{}", i + 1), semi(13.0), if on { t.on_accent } else { t.text });
            if resp.clicked() && !on { self.s.act(Action::DeskMove(win.id.clone(), id.clone())); self.s.toast(format!("Fenêtre envoyée sur le bureau {}", i + 1)) }
        }
    }

    // ---------- icônes de notification ----------
    pub(super) fn tray_items(&self) -> &[Tray] { if self.v.cfg.tray { &self.v.tray[..self.v.tray.len().min(self.tray_max)] } else { &[] } }
    pub(super) fn tray_width(&self) -> f32 { let n = self.tray_items().len() as f32; if n > 0.0 { n * 27.0 + 14.0 } else { 0.0 } }
    pub(super) fn draw_tray(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let mut x = r.left() + 22.0;
        for i in self.tray_items().to_vec() {
            let q = Rect::from_center_size(pos2(x, r.center().y), vec2(27.0, r.height()));
            let (resp, h) = hot(ui, self.reach(q, Slot::Status), ("zone", &i.id));
            let s = 17.0 + 2.0 * h;
            let ic_r = Rect::from_center_size(q.center(), Vec2::splat(s));
            match self.img.get(&i.icon, 64) {
                Some(tex) => { let c = if self.img.mono(&i.icon) { if i.alert { t.accent } else { t.dim.lerp_to_gamma(t.text, 0.6 + 0.4 * h) } } else { Color32::WHITE }; ui.painter().image(tex.id(), ic_r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), c); }
                None => { text(ui.painter(), q.center(), Align2::CENTER_CENTER, i.name.chars().next().unwrap_or('•').to_uppercase().to_string(), semi(12.0), t.dim); }
            }
            if i.alert { ui.painter().circle_filled(q.center() + vec2(8.0, -8.0), 3.5, t.warn); }
            if resp.hovered() {
                self.peek.hover = Some((format!("zone {}", i.id), format!("{}\nClic : ouvrir · Clic droit : menu", i.name), x));
                let d = notch(ui);
                if d != 0 { self.s.act(Action::TrayScroll(i.id.clone(), d * 120)) }
            }
            if resp.clicked() { self.peek.dismiss(); if i.only_menu { self.open_menu(&i.id) } else { self.s.act(Action::Tray(i.id.clone(), "Activate")) } }
            if resp.middle_clicked() { self.s.act(Action::Tray(i.id.clone(), "SecondaryActivate")) }
            if resp.secondary_clicked() { self.peek.dismiss(); self.open_menu(&i.id) }
            x += 27.0;
        }
        if !self.v.cfg.status_in_pill() { ui.painter().vline(x - 7.0, (r.center().y - 7.0)..=(r.center().y + 7.0), Stroke::new(1.0, t.line)); }
    }
    pub(super) fn open_menu(&mut self, id: &str) {
        let Some(i) = self.v.tray.iter().find(|i| i.id == id).cloned() else { return };
        if i.menu.is_empty() { self.s.act(Action::Tray(i.id, "ContextMenu")); return }
        self.menu_app = None;
        self.show_menu(i);
        self.set_open(Open::Tray);
    }
    fn show_menu(&mut self, i: Tray) {
        self.s.get().menu = None;
        self.v.menu = None;
        self.menu_path.clear();
        self.menu_id = i.id.clone();
        self.s.act(Action::TrayMenu(i.id, i.menu));
    }
    /// Application au premier plan. Nos propres panneaux prennent le clavier : la dernière fenêtre active reste la bonne.
    pub(super) fn track_front(&mut self) {
        if let Some(w) = self.v.windows.iter().find(|w| w.active) { self.front = w.id.clone() }
        else if !self.v.windows.iter().any(|w| w.id == self.front) { self.front.clear() }
    }
    pub(super) fn front_name(&self) -> Option<String> {
        let w = self.v.windows.iter().find(|w| self.v.cfg.app_menu && w.id == self.front)?;
        Some(find_app(&self.v.apps, &w.app).map_or_else(|| w.app.rsplit('.').next().unwrap_or_default().to_owned(), |a| a.name.clone())).filter(|n| !n.is_empty())
    }
    /// Menu de l'application au premier plan ; à défaut, son panneau habituel, pour que le nom ne soit jamais muet.
    pub(super) fn open_front(&mut self) {
        let was = self.open;
        self.set_open(Open::None);
        if matches!(was, Open::App) || (was == Open::Tray && self.menu_app.is_some()) { return }
        let Some(w) = self.v.windows.iter().find(|w| w.id == self.front).cloned() else { return };
        let app = find_app(&self.v.apps, &w.app).cloned();
        let at = self.s.get().app_menus.get(w.id.trim_matches(['{', '}'])).cloned();
        let Some((dest, path)) = at else { self.app_key = app.map_or(w.app, |a| a.id); self.set_open(Open::App); return };
        let i = Tray { id: format!("{dest}{path}"), name: self.front_name().unwrap_or_default(), icon: format!("icon:{}", app.map_or(w.app, |a| a.icon)), menu: path, ..Default::default() };
        self.show_menu(i.clone());
        self.menu_app = Some(i);
        self.set_open(Open::Tray);
    }
    fn menu_owner(&self) -> Option<Tray> { self.menu_app.clone().or_else(|| self.v.tray.iter().find(|i| i.id == self.menu_id).cloned()) }
    fn menu_rows(&self) -> Option<Vec<MenuItem>> {
        let (id, v) = self.v.menu.as_ref()?;
        if *id != self.menu_id { return None }
        let mut l = v;
        for n in &self.menu_path { l = &l.iter().find(|m| m.id == *n)?.sub }
        Some(l.clone())
    }
    pub(super) fn tray_size(&self) -> Vec2 {
        let h = self.menu_rows().map_or(44.0, |v| v.iter().map(|m| if m.sep { 11.0 } else { 34.0 }).sum::<f32>().max(34.0));
        vec2(300.0, (h + 58.0).min(640.0))
    }
    pub(super) fn tray_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let Some(i) = self.menu_owner() else { if self.open == Open::Tray { self.set_open(Open::None) } return };
        let head = Rect::from_min_size(r.min, vec2(r.width(), 46.0));
        if self.menu_path.is_empty() {
            let q = Rect::from_center_size(head.left_center() + vec2(28.0, 2.0), Vec2::splat(20.0));
            if let Some(x) = self.img.get(&i.icon, 64) { ui.painter().image(x.id(), q, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if self.img.mono(&i.icon) { t.text } else { Color32::WHITE }); }
        } else if icon_btn(ui, head.left_center() + vec2(28.0, 2.0), 15.0, ic::CARET_LEFT, &t, "retour").clicked() { self.menu_path.pop(); return }
        text_clip(ui.painter(), head.left_center() + vec2(50.0, 2.0), Align2::LEFT_CENTER, &i.name, semi(13.0), t.text, r.width() - 70.0);
        let Some(rows) = self.menu_rows() else { text(ui.painter(), r.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, "Ouverture…", regular(13.0), t.dim); return };
        if rows.is_empty() { text(ui.painter(), r.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, "Aucune action proposée", regular(13.0), t.dim); }
        let list = Rect::from_min_max(pos2(r.left() + 8.0, head.bottom()), pos2(r.right() - 8.0, r.bottom() - 10.0));
        let mut u = ui.new_child(UiBuilder::new().max_rect(list).id_salt(("menu", &self.menu_path)));
        let mut hit: Option<MenuItem> = None;
        ScrollArea::vertical().auto_shrink(false).show(&mut u, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for m in &rows {
                if m.sep { let (q, _) = ui.allocate_exact_size(vec2(list.width(), 11.0), Sense::hover()); ui.painter().hline(q.x_range().shrink(10.0), q.center().y, Stroke::new(1.0, t.line)); continue }
                let (q, resp) = ui.allocate_exact_size(vec2(list.width(), 34.0), if m.enabled { Sense::click() } else { Sense::hover() });
                let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), m.enabled && resp.hovered(), 0.1);
                let p = ui.painter();
                rr(p, q, 10.0, t.raised.gamma_multiply(h));
                let c = if m.enabled { t.text } else { t.dim.gamma_multiply(0.6) };
                if m.on == Some(true) { text(p, q.left_center() + vec2(18.0, 0.0), Align2::CENTER_CENTER, ic::CHECK, icon(14.0), t.accent); }
                text_clip(p, q.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, &m.label, regular(13.0), c, q.width() - 64.0);
                if m.more || !m.sub.is_empty() { text(p, q.right_center() - vec2(16.0, 0.0), Align2::CENTER_CENTER, ic::CARET_RIGHT, icon(12.0), t.dim); }
                if resp.clicked() { hit = Some(m.clone()) }
            }
        });
        if let Some(m) = hit {
            if m.sub.is_empty() && !m.more { self.s.act(Action::TrayPick(i.id, i.menu, m.id)); self.set_open(Open::None) } else { self.menu_path.push(m.id) }
        }
    }
}

/// Molette par crans : -1, 0 ou 1, avec cumul pour les pavés tactiles.
pub(super) fn notch(ui: &Ui) -> i32 {
    let d = ui.input(|i| i.smooth_scroll_delta().y);
    if d == 0.0 { return 0 }
    let id = Id::unique("crans");
    let (acc, at) = ui.data(|x| x.get_temp::<(f32, f64)>(id)).unwrap_or((0.0, -1.0));
    let t = ui.input(|i| i.time);
    let acc = if t - at > 0.4 { d } else { acc + d };
    let k = if acc.abs() >= 28.0 { acc.signum() as i32 } else { 0 };
    ui.data_mut(|x| x.insert_temp(id, (if k != 0 { 0.0 } else { acc }, t)));
    k
}

/// Encoche : soudée au bord, avec deux congés qui la fondent dans l'écran.
/// Rayon des deux arrondis qui soudent l'encoche au bord.
pub(crate) const EAR: f32 = 11.0;
pub(super) fn notch_shape(p: &Painter, r: Rect, radius: f32, c: Color32, shadow: Color32, bottom: bool) {
    let cr = |a: u8| if bottom { CornerRadius { nw: a, ne: a, sw: 0, se: 0 } } else { CornerRadius { nw: 0, ne: 0, sw: a, se: a } };
    let rad = cr(radius.min(r.height() / 2.0) as u8);
    p.add(epaint::Shadow { offset: [0, if bottom { -3 } else { 3 }], blur: (10.0 + r.height() * 0.06).min(34.0) as u8, spread: 0, color: shadow }.as_shape(r, rad));
    p.rect_filled(r, rad, c);
    const E: f32 = EAR;
    let (edge, s) = if bottom { (r.bottom(), -1.0) } else { (r.top(), 1.0) };
    for (x, d) in [(r.left(), -1.0f32), (r.right(), 1.0)] {
        // Dépolie, elle ne supporte aucun recouvrement : il se verrait comme un trait clair.
        let corner = pos2(if c.a() > 242 { x - d * 0.5 } else { x }, edge);
        let o = pos2(x + d * E, edge + s * E);
        let arc: Vec<Pos2> = (0..=10).map(|i| { let a = i as f32 / 10.0 * std::f32::consts::FRAC_PI_2; o + vec2(-d * a.cos() * E, -s * a.sin() * E) }).collect();
        let mut m = Mesh::default();
        m.colored_vertex(corner, c);
        for q in &arc { m.colored_vertex(*q, c) }
        for i in 1..arc.len() as u32 { m.add_triangle(0, i, i + 1) }
        p.add(m);
        p.add(Shape::line(arc, Stroke::new(0.8, c)));
    }
}
/// Tranche de l'encoche dépolie : un trait clair du bord de l'écran au bord de l'écran, sans toucher le haut.
pub(super) fn notch_rim(p: &Painter, r: Rect, radius: f32, dark: bool, bottom: bool) {
    let (edge, end, s) = if bottom { (r.bottom(), r.top(), -1.0) } else { (r.top(), r.bottom(), 1.0) };
    let q = |c: Pos2, a: f32| c + vec2(a.cos(), s * a.sin()) * (radius - 0.5);
    let arc = |n: usize| n as f32 / 10.0 * std::f32::consts::FRAC_PI_2;
    let mut v = vec![pos2(r.left() + 0.5, edge + s * EAR)];
    v.extend((0..=10).map(|n| q(pos2(r.left() + radius, end - s * radius), std::f32::consts::PI - arc(n))));
    v.extend((0..=10).map(|n| q(pos2(r.right() - radius, end - s * radius), std::f32::consts::FRAC_PI_2 - arc(n))));
    v.push(pos2(r.right() - 0.5, edge + s * EAR));
    p.add(Shape::line(v, Stroke::new(1.0, Color32::from_white_alpha(if dark { 30 } else { 110 }))));
}
