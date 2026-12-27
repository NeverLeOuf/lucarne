//! Panneaux : vue d'ensemble, contrôles rapides, calendrier, moniteur.
use super::*;
use crate::query::{self, Intent};

#[derive(Default)]
pub(crate) struct CalState { shift: i32, day: Option<NaiveDate>, input: String }

/// Ce que font les couleurs chaudes, et jusqu'à quand.
fn night_text(n: Option<&crate::state::Night>) -> String {
    let Some(n) = n else { return "Éclairage chaud".into() };
    let at = chrono::DateTime::from_timestamp(n.next, 0).filter(|_| n.next > 0).map(|d| d.with_timezone(&Local).format("%H:%M").to_string());
    match (n.on, n.paused, at) { (false, ..) => "Désactivée".into(), (_, true, _) => "En pause".into(), (.., None) => "Toujours chaude".into(), (.., Some(h)) => if n.day { format!("Dès {h}") } else { format!("Jusqu'à {h}") } }
}
/// Bande de musique de la Journée, écart compris.
const STRIP: f32 = 66.0;
/// Minuteur de la Journée, écart compris.
const QUICK: f32 = 48.0;
fn title(p: &Painter, pos: Pos2, s: &str, t: &Theme) { text(p, pos, Align2::LEFT_CENTER, s, semi(12.0), t.dim); }

/// Première lettre en capitale.
fn cap(s: &str) -> String { let mut c = s.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()) }

impl Shell {
    pub(super) fn hub_size(&self) -> Vec2 { vec2(680.0, 16.0 + 36.0 + 8.0 + 230.0 + 16.0 + if self.hub_tab == 0 { QUICK + if self.v.media.is_some() { STRIP } else { 0.0 } } else { 0.0 }) }
    /// Panneau central : un sujet par onglet, toujours la même taille ; la Journée porte en plus le minuteur, et la musique quand il y en a.
    pub(super) fn hub_ui(&mut self, ui: &mut Ui, r: Rect, now: DateTime<Local>) {
        let t = self.t;
        let p = ui.painter().clone();
        let bar = Rect::from_min_size(r.min + vec2(16.0, 16.0), vec2(r.width() - 32.0, 36.0));
        let n = self.v.notifs.len();
        let names = ["Journée".to_owned(), "Musique".into(), "Outils".into(), "Système".into(), if n > 0 { format!("Notifications  {n}") } else { "Notifications".into() }, "Contrôles".into()];
        // L'heure tient le coin, posée par `draw_hinge` ; un clic mène au calendrier, comme sur la pilule.
        let when = Rect::from_min_size(bar.min, vec2(width(&p, "00:00", display(20.0)) + 4.0, 36.0));
        let (resp, h) = hot(ui, when, "heure");
        rr(&p, Rect::from_center_size(when.center(), vec2(when.width() + 12.0, 28.0)), R_CTRL, t.raised.gamma_multiply(0.7 * h));
        if resp.clicked() { self.set_open(Open::Calendar) }
        // Chaque onglet a la largeur de son mot : la place qui reste se partage entre eux.
        let widths: Vec<f32> = names.iter().map(|s| width(&p, s, semi(13.0))).collect();
        let x0 = when.right() + 16.0;
        let gap = (bar.right() - x0 - widths.iter().sum::<f32>()) / 6.0;
        let mut x = x0;
        let cells: Vec<Rect> = widths.iter().map(|w| { let q = Rect::from_min_size(pos2(x, bar.top()), vec2(w + gap, 36.0)); x += w + gap; q }).collect();
        // La lumière file d'un onglet à l'autre et s'étire en route ; tout le panneau repose sur ce filet.
        let at = cells[self.hub_tab].x_range();
        let s = slide(ui.ctx(), Id::unique("onglet du panneau"), Rangef::new(at.min - r.left(), at.max - r.left()));
        let s = Rangef::new(s.min + r.left(), s.max + r.left());
        hrule(&p, bar.x_range(), bar.bottom(), &t);
        let p = p.with_clip_rect({ let c = p.clip_rect(); c.with_min_x(c.min.x.max(self.veil)) });
        gleam(&p, pos2(s.center(), bar.bottom()), s.span() * 0.5, 26.0, &t, 1.0);
        for (i, name) in names.iter().enumerate() {
            let q = cells[i];
            let (resp, h) = hot(ui, q, ("onglet", i));
            text(&p, q.center(), Align2::CENTER_CENTER, name, semi(13.0), t.dim.lerp_to_gamma(t.text, under(q.x_range(), s).max(h)));
            if resp.clicked() { self.set_tab(i) }
        }
        // Molette sur les onglets, ou glissement latéral n'importe où.
        let (d, over) = ui.input(|i| (i.smooth_scroll_delta(), i.pointer.hover_pos().is_some_and(|m| bar.contains(m))));
        self.spin = if d == Vec2::ZERO { 0.0 } else { self.spin + d.x + if over { d.y } else { 0.0 } };
        if self.spin.abs() > 45.0 { let up = self.spin < 0.0; self.spin = 0.0; self.learn(Tip::Hub); self.set_tab(if up { self.hub_tab + 1 } else { self.hub_tab.saturating_sub(1) }) }
        let b = Rect::from_min_max(pos2(bar.left(), bar.bottom() + 8.0), pos2(bar.right(), r.bottom() - 16.0));
        // L'onglet quitté sort d'un côté pendant que l'autre entre du sien : le panneau n'est jamais vide.
        if let Some((old, at, side)) = self.left_tab {
            let out = self.leaving(ui, at);
            if out < 1.0 {
                let (tab, wave, typing) = (std::mem::replace(&mut self.hub_tab, old), std::mem::replace(&mut self.wave, -9.0), self.pill.typing);
                let was = b.with_max_y(r.top() + self.hub_size().y - 16.0).translate(vec2(if pace().kind == Motion::Calm { 0.0 } else { -16.0 * side * out }, 0.0));
                let mut u = ui.new_child(UiBuilder::new().max_rect(was).id_salt("onglet quitté"));
                u.set_opacity(ui.opacity() * (1.0 - out).powi(2));
                u.disable();
                self.hub_page(&mut u, was, now);
                (self.hub_tab, self.wave, self.pill.typing) = (tab, wave, typing);
            } else { self.left_tab = None }
        }
        self.hub_page(ui, b, now);
    }
    fn hub_page(&mut self, ui: &mut Ui, b: Rect, now: DateTime<Local>) {
        let base = ui.opacity();
        match self.hub_tab { 0 => self.hub_day(ui, b, now), 1 => self.hub_music(ui, b), 2 => self.hub_tools(ui, b, now), 3 => self.hub_sys(ui, b), 4 => self.hub_notifs(ui, b), _ => self.hub_controls(ui, b) }
        ui.set_opacity(base);
    }

    /// Ce qui joue, sur une ligne : la pochette et le titre mènent aux paroles.
    fn music_strip(&mut self, ui: &mut Ui, r: Rect) {
        let (t, Some(m)) = (self.t, self.v.media.clone()) else { return };
        let base = ui.opacity();
        let (r, p) = self.rise(ui, base, r, 8);
        let hue = self.img.tint(&m.art).map_or(t.fill, |c| pill::vivid(c, t.dark));
        let y = r.center().y;
        let (tx, bx) = (r.left() + 60.0, r.right() - 122.0);
        let mid = r.left() + r.width() * 0.44;
        let (resp, h) = hot(ui, r.with_max_x(mid), "morceau");
        hrule(&p, r.x_range(), r.top() - 1.0, &t);
        let art = Rect::from_center_size(pos2(r.left() + 30.0, y), Vec2::splat(40.0));
        if let Some(x) = self.img.get(&m.art, 256) { cover(&p, art, R_CTRL, &x, 1.0) } else { rr(&p, art, R_CTRL, t.raised); text(&p, art.center(), Align2::CENTER_CENTER, ic::MUSIC_NOTES, icon_fill(22.0), hue); }
        let up = if m.artist.is_empty() { 0.0 } else { 9.0 };
        text_clip(&p, pos2(tx, y - up), Align2::LEFT_CENTER, &m.title, semi(13.0), t.text.lerp_to_gamma(t.accent, h), mid - tx - 16.0);
        text_clip(&p, pos2(tx, y + 9.0), Align2::LEFT_CENTER, &m.artist, regular(12.0), t.dim, mid - tx - 16.0);
        if resp.clicked() { self.set_open(Open::Music) }
        if m.len > 0.0 {
            let pos = (self.v.media_pos.0 + self.v.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64())).min(m.len);
            let bar = Rect::from_min_max(pos2(mid + 42.0, y - 2.0), pos2(bx - 50.0, y + 2.0));
            if let Some(x) = seek(ui, bar, pos, m.len, hue, &t, "position journee") { self.s.act(Action::Seek(x)) }
            text(&p, pos2(bar.left() - 8.0, y), Align2::RIGHT_CENTER, hms(pos as i64), regular(12.0), t.dim);
            text(&p, pos2(bar.right() + 8.0, y), Align2::LEFT_CENTER, hms(m.len as i64), regular(12.0), t.dim);
            if m.playing { ui.ctx().request_repaint_after_secs(1.0) }
        }
        for (i, (g, id, act)) in [(ic::SKIP_BACK, "prec", "Previous"), (if m.playing { ic::PAUSE } else { ic::PLAY }, "lecture", "PlayPause"), (ic::SKIP_FORWARD, "suiv", "Next")].into_iter().enumerate() {
            if icon_btn(ui, pos2(bx + 26.0 + i as f32 * 38.0, y), 18.0, g, &t, ("journee", id)).clicked() { self.s.act(Action::Media(act)) }
        }
        ui.set_opacity(base);
    }

    /// Un minuteur sans changer d'onglet : la souris sur l'encoche, un clic sur la durée.
    fn timer_strip(&mut self, ui: &mut Ui, r: Rect, now: DateTime<Local>) {
        let t = self.t;
        let base = ui.opacity();
        let (r, p) = self.rise(ui, base, r, 9);
        let y = r.center().y;
        hrule(&p, r.x_range(), r.top() - 1.0, &t);
        let lead = pos2(r.left() + 30.0, y);
        let cell = |i: usize| Rect::from_min_size(pos2(r.right() - (4 - i) as f32 * 94.0 + 6.0, y - 15.0), vec2(88.0, 30.0));
        if let Some(tm) = self.v.timer.clone() {
            let left = (tm.end - now).num_milliseconds() as f32 / 1000.0;
            ring(&p, lead, 9.0, left / tm.total.max(1) as f32, 2.5, t.fill, t.raised);
            let a = text(&p, pos2(r.left() + 60.0, y), Align2::LEFT_CENTER, hms(left.ceil() as i64), semi(15.0), t.text);
            text(&p, pos2(a.right() + 8.0, y), Align2::LEFT_CENTER, if tm.focus { "de concentration" } else { "avant la sonnerie" }, regular(13.0), t.dim);
            if self.chip(ui, cell(2), "+5 min", "plus") { self.add_time(5, now) }
            if self.chip(ui, cell(3), "Arrêter", "arret") { self.s.get().store.timer = None; self.s.save_store() }
        } else {
            text(&p, lead, Align2::CENTER_CENTER, ic::TIMER, icon(18.0), t.accent);
            text(&p, pos2(r.left() + 60.0, y), Align2::LEFT_CENTER, "Minuteur", semi(13.0), t.text);
            for (i, (n, m, f)) in [("5 min", 5, false), ("10 min", 10, false), ("30 min", 30, false), ("Focus 25", 25, true)].into_iter().enumerate() {
                if self.chip(ui, cell(i), n, n) { self.apply(Intent::Timer { secs: m * 60, focus: f }) }
            }
        }
        ui.set_opacity(base);
    }
    fn add_time(&self, m: i64, now: DateTime<Local>) {
        { let mut d = self.s.get(); if let Some(x) = &mut d.store.timer && x.end + chrono::Duration::minutes(m) > now { x.end += chrono::Duration::minutes(m); x.total = x.total.saturating_add_signed(m * 60).max(60) } }
        self.s.save_store();
    }

    fn hub_day(&mut self, ui: &mut Ui, mut b: Rect, now: DateTime<Local>) {
        let t = self.t;
        let base = ui.opacity();
        let r = b.with_min_y(b.bottom() - QUICK + 8.0);
        b.max.y -= QUICK;
        self.timer_strip(ui, r, now);
        if self.v.media.is_some() {
            let r = b.with_min_y(b.bottom() - STRIP + 8.0);
            b.max.y -= STRIP;
            self.music_strip(ui, r);
        }
        let p0 = ui.painter().clone();
        let today = now.date_naive();
        let sel = self.day_sel.unwrap_or(today);
        let dw = (b.width() - 6.0 * 10.0) / 7.0;
        for i in 0..7 {
            let d = now.date_naive() + chrono::Duration::days(i);
            let (mut q, p) = self.rise(ui, base, Rect::from_min_size(pos2(b.left() + i as f32 * (dw + 8.0), b.top()), vec2(dw, 60.0)), i as usize);
            let (resp, h) = tap(ui, &mut q, ("jour", i));
            let on = d == sel;
            let k = fade(ui.ctx(), resp.id.with("on"), on, 0.16);
            if k > 0.0 { thumb(&{ let mut p = p.clone(); p.multiply_opacity(k); p }, q, R_CARD, &t) }
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.6 * h * (1.0 - k)));
            text(&p, q.center() - vec2(0.0, 14.0), Align2::CENTER_CENTER, if i == 0 { "auj.".into() } else { day_short(d.weekday()).to_string() }, regular(12.0), t.dim);
            text(&p, q.center() + vec2(0.0, 7.0), Align2::CENTER_CENTER, d.day(), display(20.0), if i == 0 { t.accent } else { t.text });
            if self.v.busy_days.contains(&d) { p.circle_filled(q.center_bottom() - vec2(0.0, 6.0), 2.0, t.accent); }
            if resp.clicked() { if on { self.set_open(Open::Calendar); self.cal.day = Some(d) } else { self.day_sel = Some(d) } }
        }
        let cw = (b.width() - 20.0) / 3.0;
        let card = |i: f32| Rect::from_min_max(pos2(b.left() + i * (cw + 8.0), b.top() + 70.0), pos2(b.left() + i * (cw + 8.0) + cw, b.bottom()));
        // Trois colonnes sur le même verre, qu'un filet suffit à séparer.
        for i in [1.0, 2.0] { vrule(&p0, card(i).left() - 5.0, Rangef::new(b.top() + 82.0, b.bottom() - 6.0), &t) }
        // Rendez-vous
        let (c, p) = self.rise(ui, base, card(0.0), 5);
        title(&p, c.min + vec2(16.0, 20.0), &if sel == today { "Rendez-vous".to_owned() } else { format!("{} {}", DAYS[sel.weekday().num_days_from_monday() as usize], sel.day()) }, &t);
        let mut ev: Vec<&Event> = self.v.events.iter().filter(|e| if sel == today { e.ahead(now) } else { e.on(sel) }).collect();
        // Aujourd'hui, ce qui a une heure passe avant ce qui dure toute la journée.
        if sel == today { ev.sort_by_key(|e| (e.at.date_naive().max(today), e.all_day, e.at)) }
        if ev.len() > 3 { text(&p, pos2(c.right() - 16.0, c.top() + 20.0), Align2::RIGHT_CENTER, format!("+ {}", ev.len() - 3), regular(12.0), t.dim); }
        if ev.is_empty() { text(&p, c.min + vec2(16.0, 48.0), Align2::LEFT_CENTER, "Rien de prévu.", regular(13.0), t.dim); }
        for (i, e) in ev.iter().take(3).enumerate() {
            let y = c.top() + 48.0 + i as f32 * 38.0;
            let on = e.at.date_naive().max(sel);
            let day = if on == today { "aujourd'hui".into() } else { format!("{} {}", day_short(on.weekday()), on.day()) };
            text_clip(&p, pos2(c.left() + 16.0, y - 2.0), Align2::LEFT_CENTER, &e.title, semi(13.0), t.text, cw - 32.0);
            text(&p, pos2(c.left() + 16.0, y + 16.0), Align2::LEFT_CENTER, format!("{day}, {}", e.hour(on)), regular(12.0), t.dim);
        }
        // À faire
        let (c, p) = self.rise(ui, base, card(1.0), 6);
        title(&p, c.min + vec2(16.0, 20.0), "À faire", &t);
        let todo: Vec<(usize, Todo)> = self.v.todos.iter().cloned().enumerate().filter(|t| !t.1.done).take(3).collect();
        for (n, (i, td)) in todo.iter().enumerate() {
            let q = Rect::from_min_size(c.min + vec2(8.0, 34.0 + n as f32 * 26.0), vec2(cw - 16.0, 26.0));
            let (resp, h) = hot(ui, q, ("tache", i));
            text(&p, pos2(q.left() + 16.0, q.center().y), Align2::CENTER_CENTER, if h > 0.5 { ic::CHECK_CIRCLE } else { ic::CIRCLE }, icon(18.0), t.accent);
            text_clip(&p, pos2(q.left() + 30.0, q.center().y), Align2::LEFT_CENTER, &td.text, regular(13.0), t.text, q.width() - 34.0);
            // Cochée : le trait la barre, puis elle s'en va.
            if let Some(t0) = self.ticked.as_ref().filter(|x| x.0 == td.text).map(|x| x.1) {
                let k = ((self.now - t0) / 0.25).clamp(0.0, 1.0) as f32;
                let w = width(&p, &td.text, regular(13.0)).min(q.width() - 34.0);
                p.hline(q.left() + 30.0..=q.left() + 30.0 + w * k, q.center().y, Stroke::new(1.5, t.accent));
                ui.ctx().request_repaint();
                if self.now - t0 > 0.5 {
                    self.ticked = None;
                    if let Some(x) = self.s.get().store.todos.get_mut(*i).filter(|x| x.text == td.text) { x.done = true }
                    self.s.save_store();
                }
            } else if resp.clicked() && self.ticked.is_none() { self.ticked = Some((td.text.clone(), self.now)) }
        }
        if todo.is_empty() { text(&p, c.min + vec2(16.0, 48.0), Align2::LEFT_CENTER, "Tout est fait.", regular(13.0), t.dim); }
        let q = Rect::from_min_max(pos2(c.left() + 8.0, c.bottom() - 40.0), c.max - vec2(8.0, 8.0));
        rr(&p, q, R_CTRL, t.raised);
        let e = ui.put(q.shrink2(vec2(10.0, 2.0)), TextEdit::singleline(&mut self.todo_input).frame(Frame::NONE).font(regular(13.0)).align(Align2::LEFT_CENTER).hint_text(RichText::new("Ajouter…").color(t.dim)));
        // Le clavier n'est demandé au système que si on clique dans le champ.
        self.pill.typing = e.clicked() || e.has_focus();
        if ui.input(|i| i.key_pressed(Key::Enter)) && !self.todo_input.trim().is_empty() {
            let x = std::mem::take(&mut self.todo_input);
            self.apply(Intent::Todo(x.trim().into()));
        }
        // Météo
        let (c, p) = self.rise(ui, base, card(2.0), 7);
        title(&p, c.min + vec2(16.0, 20.0), "Météo", &t);
        if let Some(m) = &self.v.weather {
            text_clip(&p, pos2(c.right() - 16.0, c.top() + 20.0), Align2::RIGHT_CENTER, &m.place, regular(12.0), t.dim, cw - 80.0);
            let (g, name) = sky(m.code, m.day);
            text(&p, c.min + vec2(28.0, 55.0), Align2::CENTER_CENTER, g, icon_fill(28.0), t.accent);
            let a = text(&p, c.min + vec2(50.0, 55.0), Align2::LEFT_CENTER, format!("{:.0}°", m.temp), display(28.0), t.text);
            text_clip(&p, pos2(c.right() - 16.0, c.top() + 56.0), Align2::RIGHT_CENTER, name, regular(13.0), t.text, c.right() - 22.0 - a.right());
            let n = m.days.len().clamp(1, 4);
            for (i, (d, code, _, hi)) in m.days.iter().take(4).enumerate() {
                let x = c.left() + 6.0 + (i as f32 + 0.5) * (cw - 12.0) / n as f32;
                text(&p, pos2(x, c.top() + 92.0), Align2::CENTER_CENTER, d, regular(12.0), t.dim);
                text(&p, pos2(x, c.top() + 113.0), Align2::CENTER_CENTER, sky(*code, true).0, icon(18.0), t.text);
                text(&p, pos2(x, c.top() + 136.0), Align2::CENTER_CENTER, format!("{hi:.0}°"), semi(13.0), t.text);
            }
        } else {
            let wait = self.v.cfg.weather && !self.v.cfg.city.is_empty();
            text(&p, c.min + vec2(16.0, 48.0), Align2::LEFT_CENTER, if self.v.weather_err.is_some() { "Indisponible pour l'instant." } else if wait { "Chargement…" } else { "Aucune ville choisie." }, regular(13.0), t.dim);
            if !wait && self.chip(ui, Rect::from_min_max(pos2(c.left() + 8.0, c.bottom() - 40.0), c.max - vec2(8.0, 8.0)), "Choisir une ville", "meteo") { self.set_open(Open::Prefs) }
        }
    }

    /// L'état du PC en un coup d'œil : une phrase, quatre repères, ce qui travaille.
    fn hub_sys(&mut self, ui: &mut Ui, b: Rect) {
        let t = self.t;
        let base = ui.opacity();
        let (used, total, disk, temp, top, up) = { let d = self.s.get(); let s = &d.stats; (s.ram_used, s.ram_total, s.disks.first().cloned(), s.temp, s.top.clone(), s.uptime) };
        let last = |v: &[f32]| v.last().copied().unwrap_or(0.0);
        let (cpu, ram) = (last(&self.v.cpu), used as f32 / total.max(1) as f32);
        let full = disk.as_ref().map_or(0.0, |d| d.1 as f32 / d.2.max(1) as f32);
        let hot = temp.is_some_and(|x| x > 90.0);
        let cards: [(&str, String, String, Option<f32>, bool); 4] = [
            ("Processeur", format!("{:.0} %", cpu * 100.0), temp.map_or(String::new(), |x| format!("{x:.0} °C")), Some(cpu), hot),
            ("Mémoire", format!("{:.0} %", ram * 100.0), format!("sur {:.0} Go", total as f64 / (1u64 << 30) as f64), Some(ram), ram > 0.9),
            ("Disque", disk.as_ref().map_or("–".into(), |d| human(d.2 - d.1)), "libres".into(), Some(full), full > 0.92),
            ("Réseau", format!("{}/s", human(last(&self.v.down) as u64)), String::new(), None, false),
        ];
        let cw = (b.width() - 30.0) / 4.0;
        for (i, (n, v, sub, bar, bad)) in cards.into_iter().enumerate() {
            let (mut c, p) = self.rise(ui, base, Rect::from_min_size(pos2(b.left() + i as f32 * (cw + 8.0), b.top()), vec2(cw, 96.0)), i);
            let (resp, h) = tap(ui, &mut c, ("mesure", i));
            rr(&p, c, R_CARD, t.raised.gamma_multiply(0.7 * h));
            if i > 0 { vrule(&p, c.left() - 5.0, Rangef::new(b.top() + 12.0, b.top() + 84.0), &t) }
            title(&p, c.min + vec2(16.0, 20.0), n, &t);
            let a = text(&p, c.min + vec2(16.0, 48.0), Align2::LEFT_CENTER, v, display(20.0), if bad { t.warn } else { t.text });
            text_clip(&p, pos2(c.right() - 16.0, c.top() + 50.0), Align2::RIGHT_CENTER, &sub, regular(12.0), t.dim, c.right() - 20.0 - a.right());
            let q = Rect::from_min_size(pos2(c.left() + 16.0, c.bottom() - 20.0), vec2(cw - 32.0, 4.0));
            match bar {
                // La jauge glisse d'une mesure à l'autre au lieu de sauter.
                Some(f) => {
                    let f = glide(ui.ctx(), ui.scope_id().with(("jauge", i)), f.clamp(0.0, 1.0), 0.5);
                    rr(&p, q, FULL, t.raised.lerp_to_gamma(t.line, h));
                    rr(&p, q.with_max_x(q.left() + (q.width() * f).max(6.0)), FULL, if bad { t.warn } else { t.fill });
                }
                None => { text(&p, q.left_center(), Align2::LEFT_CENTER, format!("envoi {}/s", human(last(&self.v.up) as u64)), regular(12.0), t.dim); }
            }
            if resp.clicked() {
                self.s.act(Action::Tool(match &disk { Some(d) if i == 2 => vec!["files".into(), d.0.clone()], _ => vec!["tasks".into()] }));
                self.set_open(Open::None);
            }
        }
        let y = b.top() + 106.0;
        hrule(ui.painter(), b.x_range(), y - 5.0, &t);
        let (c, p) = self.rise(ui, base, Rect::from_min_max(pos2(b.left(), y), pos2(b.left() + 2.0 * cw + 60.0, b.bottom())), 4);
        title(&p, c.min + vec2(16.0, 20.0), "Ce qui travaille le plus", &t);
        if top.is_empty() { text(&p, c.min + vec2(16.0, 48.0), Align2::LEFT_CENTER, "Mesure en cours…", regular(13.0), t.dim); }
        for (i, (n, f, m)) in top.iter().take(3).enumerate() {
            let y = c.top() + 46.0 + i as f32 * 26.0;
            text_clip(&p, pos2(c.left() + 16.0, y), Align2::LEFT_CENTER, n, regular(13.0), t.text, c.width() - 170.0);
            text(&p, pos2(c.right() - 84.0, y), Align2::RIGHT_CENTER, if *f < 9.95 { format!("{f:.1} %").replace('.', ",") } else { format!("{f:.0} %") }, semi(12.0), t.text);
            text(&p, pos2(c.right() - 16.0, y), Align2::RIGHT_CENTER, human(*m), regular(12.0), t.dim);
        }
        let (c, p) = self.rise(ui, base, Rect::from_min_max(pos2(c.right() + 8.0, y), b.max), 5);
        vrule(&p, c.left() - 5.0, Rangef::new(c.top() + 12.0, c.bottom() - 6.0), &t);
        let (g, say, col) = if ram > 0.9 { (ic::MEMORY, "Mémoire presque pleine", t.warn) } else if full > 0.92 { (ic::HARD_DRIVE, "Disque presque plein", t.warn) } else if hot { (ic::THERMOMETER, "Le processeur chauffe", t.warn) } else if cpu > 0.85 { (ic::CPU, "Ton PC travaille dur", t.accent) } else { (ic::CHECK_CIRCLE, "Tout va bien", t.accent) };
        text(&p, c.min + vec2(26.0, 28.0), Align2::CENTER_CENTER, g, icon_fill(22.0), col);
        text_clip(&p, c.min + vec2(46.0, 28.0), Align2::LEFT_CENTER, say, semi(15.0), t.text, c.width() - 58.0);
        text(&p, c.min + vec2(16.0, 56.0), Align2::LEFT_CENTER, format!("Allumé depuis {} h {:02}", up / 3600, up / 60 % 60), regular(12.0), t.dim);
        if self.chip(ui, Rect::from_min_max(pos2(c.left() + 8.0, c.bottom() - 42.0), c.max - vec2(8.0, 8.0)), "Moniteur complet", "complet") { self.s.act(Action::Tool(vec!["tasks".into()])); self.set_open(Open::None) }
    }

    fn hub_music(&mut self, ui: &mut Ui, b: Rect) {
        let t = self.t;
        let base = ui.opacity();
        let (b, p) = self.rise(ui, base, b, 0);
        let Some(m) = self.v.media.clone() else {
            text(&p, b.center() - vec2(0.0, 26.0), Align2::CENTER_CENTER, ic::MUSIC_NOTES, icon_fill(28.0), t.accent);
            text(&p, b.center() + vec2(0.0, 8.0), Align2::CENTER_CENTER, "Aucune musique en cours", semi(15.0), t.text);
            text(&p, b.center() + vec2(0.0, 30.0), Align2::CENTER_CENTER, "Lance un titre dans ton lecteur ou ton navigateur.", regular(13.0), t.dim);
            return;
        };
        let hue = self.img.tint(&m.art).map_or(t.fill, |c| pill::vivid(c, t.dark));
        let art = Rect::from_min_size(b.min + vec2(0.0, 6.0), Vec2::splat(b.height() - 6.0));
        if let Some(x) = self.img.get(&m.art, 256) { cover(&p, art, R_CTRL, &x, 1.0) } else { rr(&p, art, R_CTRL, t.raised); text(&p, art.center(), Align2::CENTER_CENTER, ic::MUSIC_NOTES, icon_fill(56.0), hue); }
        let (x, right) = (art.right() + 24.0, b.right() - 6.0);
        let tw = right - x;
        if m.playing { pill::music_bars(&p, pos2(right - 9.0, art.top() + 18.0), 5, 18.0, self.now, hue); ui.ctx().request_repaint_after_secs(0.033) }
        text_clip(&p, pos2(x, art.top() + 18.0), Align2::LEFT_CENTER, &m.title, display(20.0), t.text, tw - 32.0);
        text_clip(&p, pos2(x, art.top() + 42.0), Align2::LEFT_CENTER, &m.artist, regular(13.0), t.dim, tw);
        // La ligne chantée, si on la connaît.
        if let Some((l, _)) = self.v.lyric.as_ref().filter(|l| !l.0.is_empty()) { text_clip(&p, pos2(x, art.top() + 76.0), Align2::LEFT_CENTER, l, semi(15.0), hue, tw); }
        let pos = self.v.media_pos.0 + self.v.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
        if m.len > 0.0 {
            let bar = Rect::from_min_size(pos2(x, art.top() + 106.0), vec2(tw, 4.0));
            if let Some(x) = seek(ui, bar, pos, m.len, hue, &t, "position") { self.s.act(Action::Seek(x)) }
            text(&p, bar.left_bottom() + vec2(0.0, 12.0), Align2::LEFT_CENTER, hms(pos.min(m.len) as i64), regular(12.0), t.dim);
            text(&p, bar.right_bottom() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, hms(m.len as i64), regular(12.0), t.dim);
        }
        let y = art.bottom() - 24.0;
        if icon_btn(ui, pos2(x + 16.0, y), 22.0, ic::SKIP_BACK, &t, "prec").clicked() { self.s.act(Action::Media("Previous")) }
        let c = pos2(x + 66.0, y);
        let (resp, h) = hot(ui, Rect::from_center_size(c, Vec2::splat(46.0)), "lecture");
        p.circle_filled(c, 22.0 + h * 1.5, hue);
        text(&p, c, Align2::CENTER_CENTER, if m.playing { ic::PAUSE } else { ic::PLAY }, icon_fill(22.0), over(hue));
        if resp.clicked() { self.s.act(Action::Media("PlayPause")) }
        if icon_btn(ui, pos2(x + 116.0, y), 22.0, ic::SKIP_FORWARD, &t, "suiv").clicked() { self.s.act(Action::Media("Next")) }
        if self.chip(ui, Rect::from_center_size(pos2(right - 42.0, y), vec2(84.0, 32.0)), "Paroles", "paroles") { self.set_open(Open::Music) }
    }

    fn hub_tools(&mut self, ui: &mut Ui, b: Rect, now: DateTime<Local>) {
        let t = self.t;
        let base = ui.opacity();
        let cw = (b.width() - 8.0) / 2.0;
        let (c, p) = self.rise(ui, base, Rect::from_min_size(b.min, vec2(cw, 148.0)), 0);
        title(&p, c.min + vec2(16.0, 20.0), "Minuteur", &t);
        let bw = (cw - 38.0) / 2.0;
        let cell = |i: usize| Rect::from_min_size(c.min + vec2(16.0 + (i % 2) as f32 * (bw + 8.0), 38.0 + (i / 2) as f32 * 50.0), vec2(bw, 44.0));
        if let Some(tm) = self.v.timer.clone() {
            let left = (tm.end - now).num_milliseconds() as f32 / 1000.0;
            let m = c.min + vec2(16.0 + bw / 2.0, 85.0);
            ring(&p, m, 46.0, left / tm.total.max(1) as f32, 5.0, t.fill, t.raised);
            text(&p, m - vec2(0.0, 5.0), Align2::CENTER_CENTER, hms(left.ceil() as i64), display(20.0), t.text);
            text(&p, m + vec2(0.0, 14.0), Align2::CENTER_CENTER, if tm.focus { "Focus" } else { "restant" }, regular(12.0), t.dim);
            if self.chip(ui, cell(1), "+5 min", "plus") { self.add_time(5, now) }
            if self.chip(ui, cell(3), "Arrêter", "arret") { self.s.get().store.timer = None; self.s.save_store() }
            // Molette sur le cadran : une minute par cran.
            let (d, over) = ui.input(|i| (i.smooth_scroll_delta().y, i.pointer.hover_pos().is_some_and(|x| x.distance(m) < 50.0)));
            if over && d != 0.0 { self.dial += d; if self.dial.abs() > 40.0 { self.add_time(self.dial.signum() as i64, now); self.dial = 0.0 } }
        } else {
            for (i, (n, m, f)) in [("5 min", 5, false), ("10 min", 10, false), ("30 min", 30, false), ("Focus 25", 25, true)].into_iter().enumerate() {
                if self.chip(ui, cell(i), n, n) { self.apply(Intent::Timer { secs: m * 60, focus: f }) }
            }
        }
        let (c, p) = self.rise(ui, base, Rect::from_min_size(b.min + vec2(cw + 8.0, 0.0), vec2(cw, 148.0)), 2);
        vrule(&p, c.left() - 5.0, Rangef::new(c.top() + 12.0, c.bottom() - 4.0), &t);
        hrule(&p, b.x_range(), b.top() + 153.0, &t);
        title(&p, c.min + vec2(16.0, 20.0), "Réserve de fichiers", &t);
        if self.v.stash.is_empty() {
            text(&p, c.center() - vec2(0.0, 4.0), Align2::CENTER_CENTER, ic::TRAY, icon(28.0), t.dim);
            text(&p, c.center() + vec2(0.0, 24.0), Align2::CENTER_CENTER, "Dépose un fichier au centre de la barre", regular(12.0), t.dim);
            text(&p, c.center() + vec2(0.0, 40.0), Align2::CENTER_CENTER, "pour le garder sous la main.", regular(12.0), t.dim);
        }
        for (i, f) in self.v.stash.clone().iter().take(3).enumerate() {
            let q = Rect::from_min_size(c.min + vec2(8.0, 36.0 + i as f32 * 35.0), vec2(cw - 16.0, 33.0));
            let (resp, h) = hot(ui, q, ("reserve", i));
            rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
            text(&p, pos2(q.left() + 18.0, q.center().y), Align2::CENTER_CENTER, kind_icon(f, self.is_dir(f)), icon(18.0), t.accent);
            text_clip(&p, pos2(q.left() + 36.0 + 3.0 * h, q.center().y), Align2::LEFT_CENTER, &f.file_name().unwrap_or_default().to_string_lossy(), regular(13.0), t.text, q.width() - 68.0);
            let x = Rect::from_center_size(pos2(q.right() - 16.0, q.center().y), vec2(24.0, 24.0));
            let (rx, hx) = hot(ui, x, ("oter", i));
            text(&p, x.center(), Align2::CENTER_CENTER, ic::X, icon(14.0), t.dim.lerp_to_gamma(t.text, hx).gamma_multiply(h.max(hx)));
            // Retire seulement de la réserve : le fichier n'est pas touché.
            if rx.clicked() { self.s.get().store.stash.retain(|s| s != f) } else if resp.clicked() { self.s.act(Action::Open(f.clone())) } else if resp.secondary_clicked() { self.s.act(Action::Reveal(f.clone())) }
        }
        let tw = (b.width() - 30.0) / 4.0;
        let tools: [(&str, &str, char); 4] = if cfg!(target_os = "linux") { [(ic::EYEDROPPER, "Pipette", 'G'), (ic::CAMERA, "Capture", 'I'), (ic::ARROW_LINE_UP, "Garder devant", 'H'), (ic::CLIPBOARD_TEXT, "Presse-papiers", 'V')] }
            else { [(ic::CALCULATOR, "Calculatrice", 'C'), (ic::CAMERA, "Capture", 'I'), (ic::NOTE_PENCIL, "Notes", 'N'), (ic::CLIPBOARD_TEXT, "Presse-papiers", 'V')] };
        for (i, (g, name, k)) in tools.into_iter().enumerate() {
            let (mut q, p) = self.rise(ui, base, Rect::from_min_size(pos2(b.left() + i as f32 * (tw + 8.0), b.top() + 158.0), vec2(tw, 72.0)), 3 + i);
            let (resp, h) = tap(ui, &mut q, name);
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
            text(&p, q.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, g, icon(22.0), t.text.lerp_to_gamma(t.accent, h));
            text(&p, q.center() + vec2(0.0, 17.0), Align2::CENTER_CENTER, name, regular(12.0), t.dim);
            if resp.clicked() { self.guide_do(k) }
        }
    }

    fn hub_notifs(&mut self, ui: &mut Ui, b: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        if self.v.notifs.is_empty() {
            text(&p, b.center() - vec2(0.0, 16.0), Align2::CENTER_CENTER, ic::BELL, icon(28.0), t.dim);
            text(&p, b.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, "Aucune notification", regular(13.0), t.dim);
            return;
        }
        let base = ui.opacity();
        for (i, n) in self.v.notifs.clone().iter().take(4).enumerate() {
            let (q, p) = self.rise(ui, base, Rect::from_min_size(b.min + vec2(0.0, i as f32 * 48.0), vec2(b.width(), 42.0)), i);
            let (resp, h) = hot(ui, q, ("notif", i));
            rr(&p, q, FULL, t.raised.gamma_multiply(0.7 * h));
            if i > 0 { hrule(&p, Rangef::new(q.left() + 42.0, q.right() - 16.0), q.top() - 3.0, &t) }
            text(&p, pos2(q.left() + 22.0, q.center().y), Align2::CENTER_CENTER, if n.code.is_some() { ic::KEY } else { ic::BELL }, icon(18.0), t.accent);
            let a = text_clip(&p, pos2(q.left() + 42.0, q.center().y), Align2::LEFT_CENTER, &n.title, semi(13.0), t.text, 220.0);
            text_clip(&p, pos2(a.right() + 8.0, q.center().y), Align2::LEFT_CENTER, &n.body, regular(13.0), t.dim, q.right() - 66.0 - a.right());
            // L'heure laisse place à la croix au survol.
            text(&p, pos2(q.right() - 16.0, q.center().y), Align2::RIGHT_CENTER, n.at.format("%H:%M"), regular(12.0), t.dim.gamma_multiply(1.0 - h));
            let x = Rect::from_center_size(pos2(q.right() - 24.0, q.center().y), Vec2::splat(28.0));
            let (rx, hx) = hot(ui, x, ("notif x", i));
            text(&p, x.center(), Align2::CENTER_CENTER, ic::X, icon(14.0), t.text.gamma_multiply(h.max(hx)));
            if rx.clicked() { self.s.get().notifs.retain(|m| m.at != n.at || m.title != n.title); (self.wave, self.wave_from) = (self.now, vec2(0.0, 10.0)) }
            else if resp.clicked() { self.s.act(Action::Copy(n.code.clone().unwrap_or_else(|| n.body.clone()))); self.s.toast(if n.code.is_some() { "Code copié" } else { "Message copié" }) }
        }
        if self.chip(ui, Rect::from_min_max(pos2(b.right() - 120.0, b.bottom() - 32.0), b.max), "Tout effacer", "vider") { self.s.get().notifs.clear() }
    }

    pub(super) fn chip(&self, ui: &Ui, mut r: Rect, s: &str, id: &str) -> bool {
        let (resp, h) = tap(ui, &mut r, id);
        rr(ui.painter(), r, R_CTRL, self.t.raised.lerp_to_gamma(self.t.line, h));
        text(ui.painter(), r.center(), Align2::CENTER_CENTER, s, semi(12.0), self.t.text);
        resp.clicked()
    }

    // ---------- contrôles rapides ----------
    /// Interrupteurs communs au panneau rapide et à l'encoche. Clic droit : la page du système.
    fn tiles(&mut self, ui: &mut Ui, at: Pos2, w: f32, cols: usize, th: f32) {
        let (t, st) = (self.t, self.v.st.clone());
        let cw = (w + 8.0) / cols as f32 - 8.0;
        let net = if st.net_name.is_empty() { "Hors ligne".to_owned() } else { st.net_name.clone() };
        let tiles: [(&str, &str, String, bool, Option<Action>, &'static str); 6] = [
            (if st.wifi.is_some() { ic::WIFI_HIGH } else { ic::NETWORK }, if st.wifi.is_some() { "Wi-Fi" } else { "Réseau" }, if st.wifi == Some(false) { "Désactivé".into() } else { net }, st.wifi.unwrap_or(!st.net_name.is_empty()), st.wifi.map(|w| Action::Wifi(!w)), "wifi"),
            (ic::BLUETOOTH, "Bluetooth", st.bt_dev.as_ref().map_or(match st.bt { None => "Absent", Some(true) => "Activé", _ => "Désactivé" }.into(), |d| d.0.clone()), st.bt == Some(true), st.bt.map(|b| Action::Bluetooth(!b)), "bluetooth"),
            (if st.mic_muted { ic::MICROPHONE_SLASH } else { ic::MICROPHONE }, "Micro", if st.mic_muted { "Coupé" } else { "Ouvert" }.into(), !st.mic_muted, Some(Action::MicMute), "sound"),
            (ic::MOON_STARS, "Nuit", night_text(st.night.as_ref()), st.night.as_ref().is_some_and(|n| n.on && !n.paused), Some(Action::NightLight), "night"),
            (ic::COFFEE, "Éveillé", if self.v.awake { "Ni veille ni verrou" } else { "Veille normale" }.into(), self.v.awake, Some(Action::Awake(!self.v.awake)), ""),
            (ic::BELL_SLASH, "Silence", if self.v.quiet { "Notifs en attente" } else { "Notifs affichées" }.into(), self.v.quiet, Some(Action::Quiet(!self.v.quiet)), ""),
        ];
        let base = ui.opacity();
        for (i, (g, name, sub, on, act, page)) in tiles.into_iter().enumerate() {
            let (mut q, p) = self.rise(ui, base, Rect::from_min_size(at + vec2((i % cols) as f32 * (cw + 8.0), (i / cols) as f32 * (th + 8.0)), vec2(cw, th)), i);
            let (resp, h) = tap(ui, &mut q, name);
            let k = fade(ui.ctx(), resp.id.with("on"), on, 0.2);
            // Posé à même le verre : seule la pastille s'allume, la zone n'apparaît qu'au survol.
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
            let c = pos2(q.left() + 24.0, q.center().y);
            p.circle_filled(c, 18.0, t.raised.lerp_to_gamma(t.fill, k));
            text(&p, c, Align2::CENTER_CENTER, g, icon_fill(18.0), t.text.lerp_to_gamma(t.on_accent, k));
            text(&p, pos2(q.left() + 52.0, q.center().y - 9.0), Align2::LEFT_CENTER, name, semi(13.0), t.text);
            text_clip(&p, pos2(q.left() + 52.0, q.center().y + 9.0), Align2::LEFT_CENTER, &sub, regular(12.0), t.dim, cw - 58.0);
            if resp.clicked() && let Some(a) = act {
                // Réponse immédiate ; le service corrigera si l'action échoue.
                { let mut d = self.s.get(); match &a { Action::Wifi(b) => d.status.wifi = Some(*b), Action::Bluetooth(b) => d.status.bt = Some(*b), Action::MicMute => d.status.mic_muted ^= true, Action::Awake(b) => d.awake = *b, Action::Quiet(b) => d.quiet = *b, Action::NightLight => if let Some(n) = &mut d.status.night { if n.on { n.paused ^= true } else { n.on = true } }, _ => {} } }
                self.s.act(a);
            }
            if resp.secondary_clicked() { if !page.is_empty() { self.s.act(Action::SystemSettings(page)); self.set_open(Open::None) } }
        }
        ui.set_opacity(base);
    }
    /// Volume général et son bouton muet.
    fn volume_row(&mut self, ui: &mut Ui, r: Rect) {
        let (t, vol, muted) = (self.t, self.v.st.vol, self.v.st.muted);
        if let Some(v) = slider(ui, r.with_max_x(r.right() - r.height() - 8.0), vol.min(1.0), vol_icon(vol, muted), &t, "volume") { self.s.get().status.vol = v; self.s.act(Action::Volume(v)) }
        let m = Rect::from_min_max(pos2(r.right() - r.height(), r.top()), r.max);
        let (resp, h) = hot(ui, m, "muet");
        rr(ui.painter(), m, R_CARD, if muted { t.fill } else { t.surface.lerp_to_gamma(t.raised, h) });
        text(ui.painter(), m.center(), Align2::CENTER_CENTER, ic::SPEAKER_X, icon(18.0), if muted { t.on_accent } else { t.text });
        if resp.clicked() { self.s.get().status.muted ^= true; self.s.act(Action::Mute) }
    }
    /// Réseau, son et le reste, sans quitter l'encoche.
    fn hub_controls(&mut self, ui: &mut Ui, b: Rect) {
        let t = self.t;
        // Les icônes de notification viennent ici quand elles n'ont plus de barre.
        let tray = self.v.cfg.status_in_pill() && !self.tray_items().is_empty();
        let (th, sh, ch, gap) = if tray { (52.0, 36.0, 30.0, 9.0) } else { (62.0, 40.0, 36.0, 10.0) };
        self.tiles(ui, b.min, b.width(), 3, th);
        let mut y = b.top() + 2.0 * th + 8.0 + gap;
        let half = (b.width() - 8.0) / 2.0;
        let light = self.v.st.brightness;
        self.volume_row(ui, Rect::from_min_size(pos2(b.left(), y), vec2(if light.is_some() { half } else { b.width() }, sh)));
        if let Some(l) = light && let Some(v) = slider(ui, Rect::from_min_size(pos2(b.left() + half + 8.0, y), vec2(half, sh)), l, ic::SUN, &t, "lum") { self.s.get().status.brightness = Some(v); self.s.act(Action::Brightness(v)) }
        y += sh + gap;
        let names = ["Son par appli", "Capture", "Verrouiller", if cfg!(target_os = "linux") { "Éteindre…" } else { "Veille" }, "Guide", "Réglages"];
        let cw = (b.width() - 50.0) / 6.0;
        for (i, n) in names.into_iter().enumerate() {
            if !self.chip(ui, Rect::from_min_size(pos2(b.left() + i as f32 * (cw + 8.0), y), vec2(cw, ch)), n, n) { continue }
            match i {
                0 => self.set_open(Open::Sound),
                1 => self.guide_do('I'),
                2 => self.guide_do('L'),
                3 => { self.set_open(Open::None); self.s.act(if cfg!(target_os = "linux") { Action::Power("promptAll") } else { Action::Suspend }) }
                4 => self.set_open(Open::Guide),
                _ => self.set_open(Open::Prefs),
            }
        }
        if tray { self.draw_tray(ui, Rect::from_min_max(pos2(b.left() - 6.0, y + ch + 4.0), b.max)) }
    }

    pub(super) fn quick_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        let st = self.v.st.clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let base = ui.opacity();
        self.tiles(ui, r.min + vec2(16.0, 16.0), w, 2, 50.0);
        ui.set_opacity(base);
        let mut y = r.top() + 194.0;
        self.volume_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 42.0)));
        y += 52.0;
        if let Some(b) = st.brightness {
            if let Some(v) = slider(ui, Rect::from_min_size(pos2(l, y), vec2(w, 42.0)), b, ic::SUN, &t, "lum") { self.s.get().status.brightness = Some(v); self.s.act(Action::Brightness(v)) }
            y += 52.0;
        }
        self.mixer_ui(ui, l, w, y);
        y += self.mixer_height();
        hrule(ui.painter(), Rangef::new(l + 6.0, l + w - 6.0), y - 3.0, &t);
        let bw = (w - 30.0) / 4.0;
        for (i, (g, name, a)) in [(ic::CAMERA, "Capture", Action::Screenshot), (ic::LOCK, "Verrouiller", Action::Lock), if cfg!(target_os = "linux") { (ic::POWER, "Éteindre…", Action::Power("promptAll")) } else { (ic::MOON, "Veille", Action::Suspend) }, (ic::GEAR_SIX, "Réglages", Action::Tool(vec!["settings".into()]))].into_iter().enumerate() {
            let (mut q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l + i as f32 * (bw + 8.0), y), vec2(bw, 66.0)), 6 + i);
            let (resp, h) = tap(ui, &mut q, name);
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
            text(&p, q.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, g, icon(22.0), t.text);
            text(&p, q.center() + vec2(0.0, 17.0), Align2::CENTER_CENTER, name, regular(12.0), t.dim);
            if resp.clicked() { self.set_open(Open::None); self.s.act(a) }
        }
        ui.set_opacity(base);
        if let Some((b, ch)) = st.battery {
            text(&p, pos2(l + 6.0, y + 83.0), Align2::LEFT_CENTER, if ch { "Batterie, en charge" } else { "Batterie" }, regular(12.0), t.dim);
            text(&p, pos2(l + w - 6.0, y + 83.0), Align2::RIGHT_CENTER, format!("{:.0} %", b * 100.0), semi(12.0), if b < 0.15 && !ch { t.warn } else { t.text });
        }
    }

    // ---------- calendrier ----------
    pub(super) fn calendar_ui(&mut self, ui: &mut Ui, r: Rect, now: DateTime<Local>) {
        let t = self.t;
        let p = ui.painter().clone();
        let today = now.date_naive();
        let m0 = today.year() * 12 + today.month0() as i32 + self.cal.shift;
        let (y, m) = (m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1);
        text(&p, r.min + vec2(20.0, 30.0), Align2::LEFT_CENTER, cap(&format!("{} {y}", MONTHS[m as usize - 1])), display(20.0), t.text);
        if icon_btn(ui, pos2(r.right() - 60.0, r.top() + 30.0), 16.0, ic::CARET_LEFT, &t, "avant").clicked() { self.cal.shift -= 1 }
        if icon_btn(ui, pos2(r.right() - 32.0, r.top() + 30.0), 16.0, ic::CARET_RIGHT, &t, "apres").clicked() { self.cal.shift += 1 }
        let (lead, n) = month_days(y, m);
        let cw = (r.width() - 32.0) / 7.0;
        for i in 0..7 { text(&p, pos2(r.left() + 16.0 + (i as f32 + 0.5) * cw, r.top() + 64.0), Align2::CENTER_CENTER, ["L", "M", "M", "J", "V", "S", "D"][i], semi(12.0), t.dim); }
        let sel = self.cal.day.unwrap_or(today);
        for d in 1..=n {
            let k = lead + d - 1;
            let c = pos2(r.left() + 16.0 + ((k % 7) as f32 + 0.5) * cw, r.top() + 92.0 + (k / 7) as f32 * 38.0);
            let Some(date) = NaiveDate::from_ymd_opt(y, m, d) else { continue };
            let (resp, h) = hot(ui, Rect::from_center_size(c, vec2(36.0, 36.0)), ("j", d));
            let (is, on) = (date == today, date == sel);
            p.circle_filled(c, 17.0, if is { t.fill } else { t.raised.gamma_multiply(if on { 1.0 } else { h * 0.7 }) });
            text(&p, c, Align2::CENTER_CENTER, d, if is { semi(13.0) } else { regular(13.0) }, if is { t.on_accent } else { t.text });
            if self.v.busy_days.contains(&date) { p.circle_filled(c + vec2(0.0, 12.0), 2.2, if is { t.on_accent } else { t.accent }); }
            if resp.clicked() { self.cal.day = Some(date) }
        }
        // La liste monte quand le mois tient en cinq semaines, au lieu de laisser un trou.
        let weeks = (lead + n).div_ceil(7);
        let y0 = r.top() + 84.0 + 38.0 * glide(ui.ctx(), ui.scope_id().with("semaines"), weeks as f32, 0.18);
        p.hline(r.left() + 20.0..=r.right() - 20.0, y0, Stroke::new(1.0, t.line));
        title(&p, pos2(r.left() + 20.0, y0 + 20.0), &cap(&format!("{} {} {}", DAYS[sel.weekday().num_days_from_monday() as usize], sel.day(), MONTHS[sel.month0() as usize])), &t);
        let ev: Vec<Event> = self.v.events.iter().filter(|e| e.on(sel)).cloned().collect();
        if ev.is_empty() { text(&p, pos2(r.left() + 20.0, y0 + 52.0), Align2::LEFT_CENTER, "Rien de prévu.", regular(13.0), t.dim); }
        let list = Rect::from_min_max(pos2(r.left() + 16.0, y0 + 36.0), pos2(r.right() - 16.0, r.bottom() - 56.0));
        if ev.is_empty() && self.s.get().feeds.is_empty() && self.chip(ui, Rect::from_min_size(pos2(list.left(), y0 + 72.0), vec2(list.width(), 32.0)), "Connecter Google Agenda ou un autre", "agendas") {
            self.set_open(Open::Prefs);
            self.prefs = Some(crate::tools::Prefs::at(&self.s, "Données"));
        }
        let mut u = ui.new_child(UiBuilder::new().max_rect(list).id_salt(("rdv", sel)));
        u.spacing_mut().item_spacing.y = 4.0;
        ScrollArea::vertical().auto_shrink(false).show(&mut u, |ui| for (i, e) in ev.iter().enumerate() {
            let (q, _) = ui.allocate_exact_size(vec2(list.width(), 32.0), Sense::hover());
            if !ui.is_rect_visible(q) { continue }
            let p = ui.painter();
            let (r0, h) = hot(ui, q, ("ev", i));
            rr(p, q, R_CTRL, t.raised.gamma_multiply(0.7 * h));
            rr(p, Rect::from_min_size(q.min + vec2(8.0, 8.0), vec2(3.0, 16.0)), FULL, e.hue.map_or(t.accent, |h| feed_color(h, &t)));
            let a = text(p, pos2(q.left() + 20.0, q.center().y), Align2::LEFT_CENTER, e.hour(sel), semi(12.0), t.dim);
            let x0 = (a.right() + 8.0).max(q.left() + 64.0);
            text_clip(p, pos2(x0, q.center().y), Align2::LEFT_CENTER, &e.title, regular(13.0), t.text, q.right() - x0 - if e.hue.is_some() { 12.0 } else { 36.0 });
            // Ceux d'un agenda en ligne se modifient là-bas.
            if e.hue.is_some() { r0.on_hover_text(format!("{}{}", e.title, e.end.filter(|_| !e.all_day).map_or(String::new(), |f| format!("\n{} à {}", e.at.format("%H:%M"), f.format("%H:%M"))))); continue }
            let x = Rect::from_center_size(pos2(q.right() - 16.0, q.center().y), vec2(24.0, 24.0));
            let (rx, hx) = hot(ui, x, ("evx", i));
            text(p, x.center(), Align2::CENTER_CENTER, ic::TRASH, icon(14.0), t.dim.lerp_to_gamma(t.warn, hx).gamma_multiply(h.max(hx)));
            if rx.clicked() { self.s.get().store.events.retain(|o| (o.at, &o.title) != (e.at, &e.title)); self.s.save_store() }
        });
        let q = Rect::from_min_size(pos2(r.left() + 16.0, r.bottom() - 50.0), vec2(r.width() - 32.0, 36.0));
        rr(&p, q, R_CTRL, t.surface);
        text(&p, pos2(q.left() + 18.0, q.center().y), Align2::CENTER_CENTER, ic::PLUS, icon(14.0), t.accent);
        ui.put(Rect::from_min_max(q.min + vec2(34.0, 4.0), q.max - vec2(10.0, 4.0)), TextEdit::singleline(&mut self.cal.input).frame(Frame::NONE).font(regular(13.0)).align(Align2::LEFT_CENTER).hint_text(RichText::new("Sport 7h, Dentiste 12/01 14h30").color(t.dim)));
        if ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.cal.input.trim().is_empty() {
            // Sans date écrite, le rendez-vous va au jour sélectionné.
            let s = self.cal.input.trim().to_owned();
            let with_day = format!("{s} {}", sel.format("%d/%m/%Y"));
            let plain = query::parse(&s, now);
            let dated = s.contains('/') || sel == today || matches!(&plain, Some(Intent::Event { title, .. }) if title.split_whitespace().count() + 1 < s.split_whitespace().count());
            match if dated { plain } else { query::parse(&with_day, now) } {
                Some(i @ Intent::Event { .. }) => { if let Intent::Event { at, .. } = &i { self.cal.day = Some(at.date_naive()) } self.apply(i); self.cal.input.clear() }
                _ => self.s.toast("Précise une heure, par exemple « Sport 7h »"),
            }
        }
    }

    // ---------- moniteur ----------
    pub(super) fn monitor_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let (cores, used, total, disks, temp, top) = { let d = self.s.get(); let s = &d.stats; (s.cores.clone(), s.ram_used, s.ram_total, s.disks.clone(), s.temp, s.top.clone()) };
        let cw = (w - 8.0) / 2.0;
        let peak = |v: &[f32]| v.iter().copied().fold(64_000.0, f32::max);
        let (mx, last) = (peak(&self.v.down).max(peak(&self.v.up)), |v: &[f32]| v.last().copied().unwrap_or(0.0));
        let norm = |v: &[f32]| v.iter().map(|x| x / mx).collect::<Vec<_>>();
        let cards: [(&str, String, String, Vec<f32>); 4] = [
            ("Processeur", format!("{:.0} %", last(&self.v.cpu) * 100.0), temp.map_or(format!("{} cœurs", cores.len()), |x| format!("{x:.0} °C")), self.v.cpu.clone()),
            ("Mémoire", format!("{:.0} %", last(&self.v.ram) * 100.0), format!("{} sur {}", human(used), human(total)), self.v.ram.clone()),
            ("Réception", format!("{}/s", human(last(&self.v.down) as u64)), String::new(), norm(&self.v.down)),
            ("Envoi", format!("{}/s", human(last(&self.v.up) as u64)), String::new(), norm(&self.v.up)),
        ];
        for (i, (n, v, sub, g)) in cards.into_iter().enumerate() {
            let q = Rect::from_min_size(pos2(l + (i % 2) as f32 * (cw + 8.0), r.top() + 16.0 + (i / 2) as f32 * 108.0), vec2(cw, 98.0));
            if i % 2 == 1 { vrule(&p, q.left() - 5.0, Rangef::new(q.top() + 8.0, q.bottom() - 8.0), &t) }
            if i > 1 { hrule(&p, q.x_range(), q.top() - 5.0, &t) }
            title(&p, q.min + vec2(16.0, 18.0), n, &t);
            text(&p, q.min + vec2(16.0, 40.0), Align2::LEFT_CENTER, v, display(20.0), t.text);
            text(&p, pos2(q.right() - 16.0, q.top() + 18.0), Align2::RIGHT_CENTER, sub, regular(12.0), t.dim);
            sparkline(&p, Rect::from_min_max(pos2(q.left() + 16.0, q.top() + 56.0), pos2(q.right() - 16.0, q.bottom() - 12.0)), &g, if i % 2 == 0 { t.fill } else { t.second });
        }
        let mut y = r.top() + 244.0;
        for (m, u, tot) in disks.iter().take(2) {
            text_clip(&p, pos2(l + 4.0, y), Align2::LEFT_CENTER, m, semi(12.0), t.text, w - 190.0);
            text(&p, pos2(l + w - 4.0, y), Align2::RIGHT_CENTER, format!("{} libres sur {}", human(tot - u), human(*tot)), regular(12.0), t.dim);
            let b = Rect::from_min_size(pos2(l + 4.0, y + 11.0), vec2(w - 8.0, 5.0));
            rr(&p, b, FULL, t.raised);
            let f = *u as f32 / (*tot).max(1) as f32;
            rr(&p, b.with_max_x(lerp(b.left()..=b.right(), f)), FULL, if f > 0.92 { t.warn } else { t.fill });
            y += 34.0;
        }
        y += 8.0;
        p.hline(l + 4.0..=l + w - 4.0, y - 8.0, Stroke::new(1.0, t.line));
        y += 12.0;
        if top.is_empty() { text(&p, pos2(l + 4.0, y), Align2::LEFT_CENTER, "Mesure en cours…", regular(13.0), t.dim); }
        for (n, c, m) in top.iter().take(((r.bottom() - 70.0 - y) / 26.0).max(0.0) as usize + 1) {
            text_clip(&p, pos2(l + 4.0, y), Align2::LEFT_CENTER, n, regular(13.0), t.text, w - 170.0);
            text(&p, pos2(l + w - 84.0, y), Align2::RIGHT_CENTER, format!("{c:.1} %").replace('.', ","), semi(12.0), t.text);
            text(&p, pos2(l + w - 4.0, y), Align2::RIGHT_CENTER, human(*m), regular(12.0), t.dim);
            y += 26.0;
        }
        let q = Rect::from_min_size(pos2(l, r.bottom() - 52.0), vec2(w, 38.0));
        if self.chip(ui, q, "Ouvrir le moniteur complet", "complet") { self.s.act(Action::Tool(vec!["tasks".into()])); self.set_open(Open::None) }
    }
}
