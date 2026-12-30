//! Le panneau central : la journée, les notifications, les contrôles.
use super::*;
use crate::{query::Intent, state::Back};

/// Bande de musique de la Journée, écart compris.
const STRIP: f32 = 66.0;
/// Minuteur de la Journée, écart compris.
const QUICK: f32 = 48.0;
/// Les fichiers gardés sous la main, écart compris.
const KEPT: f32 = 56.0;
/// Le champ du bas, écart compris.
const FIELD: f32 = 44.0;
/// Ce qu'une note demande de plus que trois tâches.
const PAGE: f32 = 96.0;
/// Largeur des notifications quand elles sortent seules de leur cloche.
const LONE: f32 = 440.0;

#[derive(Default)]
pub(super) struct Hub {
    pub tab: usize,
    pub side: Option<&'static str>, // sortie de cet état, à droite : une seule page, sans onglets
    left: Option<(usize, f64, f32)>, // onglet quitté, quand, et de quel côté il sort
    pub day: Option<NaiveDate>,     // jour choisi dans la Journée
    pub month: Option<i32>,         // le mois est déplié, à tant de mois d'ici
    note: note::Note,               // ce qui est en train de s'écrire
    ink: bool,                      // elle a le clavier
    #[cfg(test)]
    pub spots: std::collections::HashMap<String, Pos2>, // où sont les boutons des notes
    pub memo: bool,                 // les notes, à la place des tâches
    page: usize,                    // celle qu'on lit
    pen: bool,                      // elle prend le clavier dès qu'elle est là
    seen: Option<NaiveDate>,        // jour dont la liste s'est déjà placée
    line: rdv::Rdv,                 // supprimer, ou savoir pourquoi c'est impossible
    ticked: Option<(String, f64)>,  // tâche cochée, qui s'en va
    spin: f32,                      // glissement latéral entre les onglets
}
/// Le bandeau de la Journée, en haut de la page : résumé, météo, heures. `k` : la ligne des heures, dépliée ou non.
pub(super) fn band(page: Rect, k: f32) -> Rect {
    page.with_max_y(page.top() + hours::tall(k))
}
/// L'écart sous le bandeau.
const GAP: f32 = 12.0;
pub(super) const TABS: [&str; 3] = ["Journée", "Notifications", "Contrôles"];
pub(super) const DAY: usize = 0;
pub(super) const NOTIFS: usize = 1;
pub(super) const CONTROLS: usize = 2;
/// Combien de notifications attendent, en trois signes au plus.
pub(super) fn tally(n: usize) -> String {
    match n {
        0 => String::new(),
        1..100 => n.to_string(),
        _ => "99+".into(),
    }
}
/// Place de la pastille, écart compris.
pub(super) fn chip(p: &Painter, count: &str) -> f32 {
    if count.is_empty() {
        0.0
    } else {
        4.0 + (width(p, count, semi(12.0)) + 10.0).max(18.0)
    }
}
/// Chaque onglet a la largeur de son mot : la place qui reste se partage entre eux.
pub(super) fn tabs(p: &Painter, r: Rect, count: &str) -> [Rect; TABS.len()] {
    let mut w = TABS.map(|s| width(p, s, semi(13.0)));
    w[NOTIFS] += chip(p, count);
    let gap = (r.width() - w.iter().sum::<f32>()) / TABS.len() as f32;
    let mut x = r.left();
    w.map(|w| {
        let q = Rect::from_min_size(pos2(x, r.top()), vec2(w + gap, r.height()));
        x += w + gap;
        q
    })
}
impl Panel for Hub {
    fn size(&self, cx: &Look) -> Vec2 {
        let alone = self.side.is_some();
        let head = 16.0 + 36.0 + 8.0;
        if alone && self.tab == NOTIFS {
            // Juste la place de ce qui attend.
            let n = cx.v.notifs.len().clamp(3, 7) as f32;
            return vec2(LONE, head + n * 48.0 + 40.0 + 16.0);
        }
        let (music, kept) = self.strips(cx);
        let day = self.day.unwrap_or(cx.clock.date_naive());
        let day = hours::tall(hours::busy(cx.v, day) as u8 as f32)
            + GAP
            + if self.month.is_some() {
                calendar::TALL + FIELD
            } else {
                230.0 + if self.memo { PAGE } else { 0.0 }
            }
            + QUICK
            + if music { STRIP } else { 0.0 }
            + if kept { KEPT } else { 0.0 };
        let body = match self.tab {
            // Barre en bas, l'encoche grandit vers le haut et emporterait ses onglets : elle garde alors la même
            // taille de l'un à l'autre. En haut, ils ne bougent pas, et chaque page prend la sienne.
            _ if !alone && cx.low(Slot::Pill) => day.max(controls::tall(cx)),
            DAY => day,
            CONTROLS => controls::tall(cx),
            _ => 230.0,
        };
        // Sur un petit écran, les listes défilent au lieu de sortir par le haut.
        let room = cx.high - 24.0 - if alone { cx.band } else { tips::TIP };
        vec2(680.0, (head + body + 16.0).min(room))
    }
    fn open(&mut self, cx: &mut Cx) {
        (self.day, self.month, self.memo, self.seen) = (None, None, false, None);
        (self.page, self.ink, self.pen) = (0, false, false);
        self.note.close();
        // La phrase commencée reste, pas l'heure choisie : elle a pu passer.
        self.note.pin = None;
        self.tick(true, cx);
        crate::agendas::look(cx.s);
        let s = cx.s.clone();
        spawn("encoche", move || {
            crate::mirror::look(&s);
            peek(&s)
        })
    }
    fn back(&mut self) -> bool {
        self.line.close() || self.note.close() || self.month.take().is_some()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        self.tick(false, cx);
        let bar = Rect::from_min_size(r.min + vec2(16.0, 16.0), vec2(r.width() - 32.0, 36.0));
        if self.side.is_some() {
            self.title(ui, bar, cx)
        } else {
            self.head(ui, r, bar, cx)
        }
        let b = Rect::from_min_max(
            pos2(bar.left(), bar.bottom() + 8.0),
            pos2(bar.right(), r.bottom() - 16.0),
        );
        // L'onglet quitté sort d'un côté pendant que l'autre entre du sien : le panneau n'est jamais vide.
        if let Some((old, at, side)) = self.left {
            let out = cx.leaving(ui, at);
            if out < 1.0 {
                let (tab, wave, typing) = (
                    std::mem::replace(&mut self.tab, old),
                    std::mem::replace(&mut cx.wave.0, -9.0),
                    cx.typing,
                );
                let size = self.size(cx);
                let was = b
                    .with_min_x(b.right() - size.x + 32.0)
                    .with_max_y(r.top() + size.y - 16.0)
                    .translate(vec2(-16.0 * side * out, 0.0));
                let mut u = ui.new_child(UiBuilder::new().max_rect(was).id_salt("onglet quitté"));
                u.set_opacity(ui.opacity() * (1.0 - out).powi(2));
                u.disable();
                self.page(&mut u, was, cx);
                (self.tab, cx.wave.0, cx.typing) = (tab, wave, typing);
            } else {
                self.left = None
            }
        }
        self.page(ui, b, cx);
    }
}
impl Hub {
    /// Sortie de son état, la page dit ce qu'elle est, sans proposer les autres.
    fn title(&self, ui: &Ui, bar: Rect, cx: &Look) {
        let (t, p) = (cx.t, ui.painter().clone());
        let name = if self.tab == DAY {
            let d = cx.clock.date_naive();
            let day = DAYS[d.weekday().num_days_from_monday() as usize];
            calendar::cap(&format!(
                "{day} {} {}",
                d.day(),
                MONTHS[d.month0() as usize]
            ))
        } else {
            TABS[self.tab].to_owned()
        };
        let a = text(
            &p,
            bar.left_center() + vec2(if self.tab == CONTROLS { 8.0 } else { 16.0 }, 0.0),
            Align2::LEFT_CENTER,
            name,
            semi(15.0),
            t.text,
        );
        let count = tally(cx.v.notifs.len());
        if self.tab == NOTIFS && !count.is_empty() {
            let c = Rect::from_center_size(
                pos2(a.right() + 4.0 + chip(&p, &count) / 2.0, bar.center().y),
                vec2(chip(&p, &count) - 4.0, 18.0),
            );
            rr(&p, c, FULL, t.raised);
            text(
                &p,
                c.center(),
                Align2::CENTER_CENTER,
                &count,
                semi(12.0),
                t.text,
            );
        }
    }
    /// L'heure, puis les trois onglets.
    fn head(&mut self, ui: &mut Ui, r: Rect, bar: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        // Si l'heure vit déjà à droite, un bouton Calendrier discret évite tout doublon ; sinon l'heure tient le coin.
        let day_lbl = format!("{} {}", day_short(cx.clock.weekday()), cx.clock.day());
        let when_w = if cx.v.cfg.clock_in_status() {
            (width(&p, &day_lbl, semi(12.0)) + 34.0).max(width(&p, "00:00", display(20.0)) + 4.0)
        } else {
            width(&p, "00:00", display(20.0)) + 4.0
        };
        let when = Rect::from_min_size(bar.min, vec2(when_w, 36.0));
        let (resp, h) = hot(ui, when, "heure");
        rr(
            &p,
            Rect::from_center_size(when.center(), vec2(when.width() + 12.0, 28.0)),
            R_CTRL,
            t.raised.gamma_multiply(0.7 * h),
        );
        if cx.v.cfg.clock_in_status() {
            text(
                &p,
                pos2(when.left() + 10.0, when.center().y),
                Align2::CENTER_CENTER,
                ic::CALENDAR_BLANK,
                icon(18.0),
                t.accent,
            );
            text(
                &p,
                pos2(when.left() + 24.0, when.center().y),
                Align2::LEFT_CENTER,
                &day_lbl,
                semi(12.0),
                t.text,
            );
        }
        if resp.clicked() {
            self.turn(DAY, cx);
            self.unfold(cx)
        }
        let count = tally(cx.v.notifs.len());
        let cells = tabs(&p, bar.with_min_x(when.right() + 16.0), &count);
        // La lumière file d'un onglet à l'autre et s'étire en route ; tout le panneau repose sur ce filet.
        let at = cells[self.tab].x_range();
        let s = slide(
            ui.ctx(),
            Id::unique("onglet du panneau"),
            Rangef::new(at.min - r.left(), at.max - r.left()),
        );
        let s = Rangef::new(s.min + r.left(), s.max + r.left());
        hrule(&p, bar.x_range(), bar.bottom(), &t);
        let p = p.with_clip_rect({
            let c = p.clip_rect();
            c.with_min_x(c.min.x.max(cx.veil))
        });
        gleam(
            &p,
            pos2(s.center(), bar.bottom()),
            s.span() * 0.5,
            26.0,
            &t,
            1.0,
        );
        for (i, name) in TABS.into_iter().enumerate() {
            let q = cells[i];
            let (resp, h) = hot(ui, q, ("onglet", i));
            let more = if i == NOTIFS { chip(&p, &count) } else { 0.0 };
            let a = text(
                &p,
                q.center() - vec2(more / 2.0, 0.0),
                Align2::CENTER_CENTER,
                name,
                semi(13.0),
                t.dim.lerp_to_gamma(t.text, under(q.x_range(), s).max(h)),
            );
            if more > 0.0 {
                let c = Rect::from_min_size(
                    pos2(a.right() + 4.0, q.center().y - 9.0),
                    vec2(more - 4.0, 18.0),
                );
                rr(&p, c, FULL, t.raised);
                text(
                    &p,
                    c.center(),
                    Align2::CENTER_CENTER,
                    &count,
                    semi(12.0),
                    t.text,
                );
            }
            if resp.clicked() {
                self.turn(i, cx)
            }
        }
        // Molette sur les onglets, ou glissement latéral n'importe où.
        let k = if ui.rect_contains_pointer(bar) {
            notch(ui)
        } else {
            0
        };
        let d = ui.input(|i| i.smooth_scroll_delta().x);
        self.spin = if d == 0.0 { 0.0 } else { self.spin + d };
        if k != 0 || self.spin.abs() > 45.0 {
            let up = if k != 0 { k < 0 } else { self.spin < 0.0 };
            self.spin = 0.0;
            cx.learn(Tip::Hub);
            self.turn(
                if up {
                    self.tab + 1
                } else {
                    self.tab.saturating_sub(1)
                },
                cx,
            )
        }
    }
    /// La musique et les fichiers gardés : l'affaire de l'encoche. Un petit écran les cède au mois déplié.
    fn strips(&self, cx: &Look) -> (bool, bool) {
        let room = self.side.is_none() && (self.month.is_none() || cx.high >= 680.0);
        (room && cx.v.media.is_some(), room && !cx.v.stash.is_empty())
    }
    /// Quelque chose est commencé : on ne referme pas dessus.
    pub fn writing(&self) -> bool {
        self.note.writing() || self.ink
    }
    /// Une heure choisie sur la ligne : il ne reste qu'à écrire ce que c'est.
    pub fn plan(&mut self, at: DateTime<Local>) {
        (self.note.pin, self.note.aim) = (Some(at), true)
    }
    /// Une tâche cochée part une fois barrée, même si elle a quitté la vue entre-temps.
    fn tick(&mut self, now: bool, cx: &Cx) {
        let Some((what, _)) = self
            .ticked
            .take_if(|x| now || pace().kind == Motion::Off || cx.now - x.1 > 0.5)
        else {
            return;
        };
        {
            let mut d = cx.s.get();
            let mut left = d.store.todos.iter_mut();
            if let Some(x) = left.find(|x| !x.done && x.text == what) {
                x.done = true
            }
        }
        cx.s.save_soon();
        cx.s.offer(format!("« {what} » : fait"), Back::Todo(what))
    }
    pub fn turn(&mut self, i: usize, cx: &mut Cx) {
        if i == self.tab || i >= TABS.len() {
            return;
        }
        let side = if i > self.tab { 1.0 } else { -1.0 };
        self.left = Some((self.tab, cx.now, side));
        cx.wave = (cx.now + 0.07, vec2(32.0 * side, 0.0));
        self.tab = i;
        // Le champ de saisie appartient à l'onglet quitté.
        cx.typing = false;
    }
    fn page(&mut self, ui: &mut Ui, b: Rect, cx: &mut Cx) {
        let base = ui.opacity();
        match self.tab {
            DAY => self.day(ui, b, cx),
            NOTIFS => Self::notifs(ui, b, cx),
            _ => controls::draw(ui, b, cx),
        }
        ui.set_opacity(base);
    }
    /// Montre un jour : dans la semaine s'il y est, sinon dans son mois.
    pub fn show(&mut self, day: NaiveDate, unfold: bool, cx: &Cx) {
        let today = cx.clock.date_naive();
        self.day = Some(day);
        if unfold || !(0..7).contains(&(day - today).num_days()) {
            self.month = Some(calendar::away(day, today))
        }
    }
    /// Déplie le mois, ou le replie sur la semaine.
    fn unfold(&mut self, cx: &mut Cx) {
        let today = cx.clock.date_naive();
        let day = self.day.unwrap_or(today);
        self.month = match self.month {
            None => Some(calendar::away(day, today)),
            Some(_) => {
                // La semaine n'affiche que les sept jours qui viennent.
                if !(0..7).contains(&(day - today).num_days()) {
                    self.day = None
                }
                None
            }
        };
        self.seen = None;
        cx.wave = (cx.now, vec2(0.0, 12.0));
    }
    fn choose(&mut self, d: NaiveDate, now: DateTime<Local>) {
        (self.day, self.seen) = (Some(d), None);
        // Un rendez-vous en cours d'écriture suit le jour choisi.
        self.note.pin = self
            .note
            .pin
            .map(|p| hours::at(d, hours::hour_of(p)))
            .filter(|p| *p > now)
    }
    fn day(&mut self, ui: &mut Ui, mut b: Rect, cx: &mut Cx) {
        // Seule une note à l'écran peut garder le clavier.
        self.ink = false;
        let now = cx.clock;
        let t = cx.t;
        let base = ui.opacity();
        let mut strip = |tall: f32| {
            let r = b.with_min_y(b.bottom() - tall + 8.0);
            b.max.y -= tall;
            r
        };
        timer_strip(ui, strip(QUICK), cx);
        let (music, kept) = self.strips(cx);
        if music {
            music_strip(ui, strip(STRIP), cx);
        }
        if kept {
            stash_strip(ui, strip(KEPT), cx)
        }
        let p0 = ui.painter().clone();
        let today = now.date_naive();
        let sel = self.day.unwrap_or(today);
        // Un jour vide n'a pas de ligne : la page remonte, sans à-coup.
        let k = fade(
            ui.ctx(),
            Id::unique("ligne des heures"),
            hours::busy(cx.v, sel),
            0.22,
        );
        let told = hours::draw(ui, band(b, k), sel, self.note.pin, k, cx);
        if let Some(at) = told.picked {
            self.plan(at)
        }
        if told.plan {
            // Une heure plausible, à changer d'une flèche ou en l'écrivant.
            let next = if sel == today { now.hour() + 1 } else { 9 };
            self.note.pin = (next < 24).then(|| hours::at(sel, next as f32));
            self.note.aim = true
        }
        b.min.y += hours::tall(k) + GAP;
        let field = b.with_min_y(b.bottom() - FIELD + 8.0);
        b.max.y -= FIELD;
        let cw = (b.width() - 8.0) / 2.0;
        // Deux colonnes sur le même verre, qu'un filet suffit à séparer.
        let half = |i: f32, top: f32| {
            Rect::from_min_size(
                pos2(b.left() + i * (cw + 8.0), b.top() + top),
                vec2(cw, b.height() - top),
            )
        };
        let top = if self.month.is_some() { 0.0 } else { 70.0 };
        vrule(
            &p0,
            half(1.0, top).left() - 4.0,
            Rangef::new(b.top() + top + 12.0, b.bottom() - 4.0),
            &t,
        );
        if let Some(mut shift) = self.month {
            let (c, _) = cx.rise(ui, base, half(0.0, 0.0).with_max_x(b.left() + cw - 12.0), 0);
            if let Some(d) = calendar::month(ui, c, &mut shift, sel, cx) {
                self.choose(d, now)
            }
            self.month = Some(shift);
            let (c, p) = cx.rise(ui, base, half(1.0, 0.0), 2);
            self.agenda(ui, &p, c, sel, cx);
        } else {
            self.week(ui, b, sel, cx);
            let (c, p) = cx.rise(ui, base, half(0.0, top), 5);
            self.agenda(ui, &p, c, sel, cx);
            // Ce qui n'a pas d'heure : des choses à faire, ou une note libre.
            let (c, p) = cx.rise(ui, base, half(1.0, top), 6);
            self.aside(ui, &p, c, cx);
        }
        let inked = self.ink;
        // Un seul champ : il comprend si c'est un rendez-vous, une tâche ou un minuteur, et le dit.
        let (q, p) = cx.rise(ui, base, field.shrink2(vec2(8.0, 0.0)), 7);
        let wrote = self.note.draw(ui, &p, q, sel, cx);
        // Le clavier n'est demandé au système que si on clique dans un champ, ou sur la ligne des heures.
        cx.typing = wrote.typing || inked || told.picked.is_some();
        if let Some(Intent::Event { at, .. }) = wrote.noted {
            // On va voir le jour où il s'est posé.
            self.show(at.date_naive(), self.month.is_some(), cx);
            self.seen = None
        }
    }
    /// Les sept jours qui viennent. Un second clic sur un jour déplie son mois.
    fn week(&mut self, ui: &mut Ui, b: Rect, sel: NaiveDate, cx: &mut Cx) {
        let (t, now, base) = (cx.t, cx.clock, ui.opacity());
        let dw = (b.width() - 6.0 * 8.0) / 7.0;
        for i in 0..7 {
            let d = now.date_naive() + chrono::Duration::days(i);
            let (mut q, p) = cx.rise(
                ui,
                base,
                Rect::from_min_size(
                    pos2(b.left() + i as f32 * (dw + 8.0), b.top()),
                    vec2(dw, 60.0),
                ),
                i as usize,
            );
            let (resp, h) = tap(ui, &mut q, ("jour", i));
            let on = d == sel;
            let k = fade(ui.ctx(), resp.id.with("on"), on, 0.16);
            if k > 0.0 {
                thumb(
                    &{
                        let mut p = p.clone();
                        p.multiply_opacity(k);
                        p
                    },
                    q,
                    R_CARD,
                    &t,
                )
            }
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.6 * h * (1.0 - k)));
            let sky_of = cx.v.weather.as_ref().and_then(|w| w.on(d));
            let mid = q.center() - vec2(if sky_of.is_some() { 18.0 } else { 0.0 }, 0.0);
            text(
                &p,
                mid - vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                if i == 0 {
                    "auj.".into()
                } else {
                    day_short(d.weekday()).to_string()
                },
                regular(12.0),
                t.dim,
            );
            text(
                &p,
                mid + vec2(0.0, 7.0),
                Align2::CENTER_CENTER,
                d.day(),
                display(20.0),
                if i == 0 { t.accent } else { t.text },
            );
            if let Some((_, code, _, hi)) = sky_of {
                let at = q.center() + vec2(18.0, 0.0);
                text(
                    &p,
                    at - vec2(0.0, 13.0),
                    Align2::CENTER_CENTER,
                    sky(*code, true).0,
                    icon(18.0),
                    t.dim,
                );
                text(
                    &p,
                    at + vec2(1.0, 8.0),
                    Align2::CENTER_CENTER,
                    format!("{hi:.0}°"),
                    regular(12.0),
                    t.dim,
                );
            }
            if cx.v.busy_days.contains(&d) {
                p.circle_filled(pos2(mid.x, q.bottom() - 6.0), 2.0, t.accent);
            }
            if resp.clicked() {
                if on {
                    self.unfold(cx)
                } else {
                    self.choose(d, now)
                }
            }
        }
        ui.set_opacity(base)
    }
    /// Les rendez-vous d'un jour ; ceux qui viennent, pour aujourd'hui.
    fn agenda(&mut self, ui: &mut Ui, p: &Painter, c: Rect, sel: NaiveDate, cx: &mut Cx) {
        let (t, now, v) = (cx.t, cx.clock, cx.v);
        let today = now.date_naive();
        let whole = self.month.is_some();
        let soon = !whole && sel == today;
        let day_name = |d: NaiveDate| {
            format!(
                "{} {}",
                DAYS[d.weekday().num_days_from_monday() as usize],
                d.day()
            )
        };
        let mut ev: Vec<&Event> = v
            .events
            .iter()
            .filter(|e| if soon { e.ahead(now) } else { e.on(sel) })
            .collect();
        // Aujourd'hui, ce qui a une heure passe avant ce qui dure toute la journée.
        if soon {
            ev.sort_by_key(|e| (e.at.date_naive().max(today), e.all_day, e.at))
        }
        // Journée vide : le prochain, et lui seul. Le reste attend son tour.
        let rest = soon && !ev.is_empty() && !ev.iter().any(|e| e.on(today));
        ev.truncate(if rest { 1 } else { 24 });
        title(
            p,
            c.min + vec2(16.0, 20.0),
            &if rest {
                "Prochain rendez-vous".into()
            } else if soon {
                "Rendez-vous".into()
            } else {
                calendar::cap(&day_name(sel))
            },
            &t,
        );
        if word(
            ui,
            pos2(c.right() - 16.0, c.top() + 20.0),
            if whole { "Replier" } else { "Calendrier" },
            &t,
        ) {
            self.unfold(cx)
        }
        if ev.is_empty() {
            text(
                p,
                c.min + vec2(16.0, 48.0),
                Align2::LEFT_CENTER,
                "Rien de prévu.",
                regular(13.0),
                t.dim,
            );
            let q = Rect::from_min_size(c.min + vec2(8.0, 68.0), vec2(200.0, 32.0));
            if cx.s.get().feeds.is_empty() && cx.chip(ui, q, "Ajouter mon agenda", "hub-agendas") {
                cx.ask(Ask::Link(link::Way::Pick))
            }
            return;
        }
        let list = Rect::from_min_max(c.min + vec2(4.0, 34.0), c.max - vec2(4.0, 0.0));
        let tall = if rest { 44.0 } else { 28.0 };
        let mut u = ui.new_child(UiBuilder::new().max_rect(list).id_salt(("rdv", sel, whole)));
        u.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                for (i, e) in ev.iter().enumerate() {
                    let (q, _) = ui.allocate_exact_size(vec2(list.width(), tall), Sense::hover());
                    // Aujourd'hui, la liste s'ouvre sur ce qui vient, pas sur ce qui est passé.
                    if self.seen != Some(sel) && !e.all_day && sel == today && e.ahead(now) {
                        self.seen = Some(sel);
                        ui.scroll_to_rect(q, Some(Align::Max))
                    }
                    if ui.is_rect_visible(q) && !self.line.asks(ui, q, e, cx) {
                        self.event(ui, q, i, e, sel, cx)
                    }
                }
            });
    }
    /// Une ligne de rendez-vous. Elle s'écrit sur deux étages quand elle est seule.
    fn event(&mut self, ui: &mut Ui, q: Rect, i: usize, e: &Event, sel: NaiveDate, cx: &mut Cx) {
        let (t, now) = (cx.t, cx.clock);
        let today = now.date_naive();
        let (resp, h) = hot(ui, q, ("rdv", i));
        let p = ui.painter().clone();
        let end = e
            .end
            .unwrap_or_else(|| e.at + chrono::Duration::minutes(30));
        let past = !e.all_day && end < now;
        let live = !e.all_day && e.at <= now && now <= end;
        rr(
            &p,
            q,
            R_CTRL,
            if self.note.editing(e) {
                t.accent.gamma_multiply(0.2)
            } else if live {
                t.accent.gamma_multiply(0.12 + 0.10 * h)
            } else {
                t.raised.gamma_multiply(0.7 * h)
            },
        );
        self.note.glow(&p, q, &e.title, cx);
        // Sa couleur dit de quel agenda il vient.
        let hue = e.hue.map_or(t.accent, |h| feed_color(h, &t));
        rr(
            &p,
            Rect::from_center_size(
                pos2(q.left() + 5.5, q.center().y),
                vec2(3.0, q.height() - 12.0),
            ),
            FULL,
            hue.gamma_multiply(if past { 0.4 } else { 1.0 }),
        );
        let join = !e.all_day && !past && sel == today && e.on(today) && e.join.is_some();
        let tail = self.line.tail(ui, q, e, (i, h, join), cx);
        let ink = if past { t.dim } else { t.text };
        let x = q.left() + 12.0;
        let room = q.right() - x - tail - 4.0;
        if q.height() > 40.0 {
            let day = e.at.date_naive();
            let name = format!(
                "{} {}",
                DAYS[day.weekday().num_days_from_monday() as usize],
                day.day()
            );
            let when = if e.all_day {
                name
            } else {
                format!("{name} à {}", e.at.format("%H:%M"))
            };
            for (s, y, f, k) in [
                (&e.title, -10.0, semi(15.0), t.text),
                (&when, 10.0, regular(13.0), t.dim),
            ] {
                text_clip(
                    &p,
                    pos2(x, q.center().y + y),
                    Align2::LEFT_CENTER,
                    s,
                    f,
                    k,
                    room,
                );
            }
        } else {
            let on = e.at.date_naive().max(sel);
            let a = text(
                &p,
                pos2(x, q.center().y),
                Align2::LEFT_CENTER,
                if on == sel {
                    e.hour(on)
                } else {
                    format!("{} {}", day_short(on.weekday()), on.day())
                },
                if live { semi(13.0) } else { regular(13.0) },
                if live { t.accent } else { t.dim },
            );
            let x0 = (a.right() + 8.0).max(q.left() + 70.0);
            text_clip(
                &p,
                pos2(x0, q.center().y),
                Align2::LEFT_CENTER,
                &e.title,
                if live { semi(13.0) } else { regular(13.0) },
                ink,
                (q.right() - x0 - tail - 4.0).max(32.0),
            );
        }
        if resp.clicked() && !self.note.take(e, cx) {
            self.line.tell(e)
        }
        let fin = if e.all_day || e.end.is_none() {
            String::new()
        } else {
            format!("\n{} à {}", e.at.format("%H:%M"), end.format("%H:%M"))
        };
        let today = if live && sel == today {
            "\nEn cours"
        } else {
            ""
        };
        resp.on_hover_text(format!(
            "{}{fin}{today}{}",
            e.title,
            if e.locked {
                ""
            } else {
                "\nClique pour le modifier"
            }
        ));
    }
    /// Les tâches, ou les notes : deux mots, et la lumière passe de l'un à l'autre.
    fn aside(&mut self, ui: &mut Ui, p: &Painter, c: Rect, cx: &mut Cx) {
        let t = cx.t;
        let mut x = c.left() + 8.0;
        for (i, name) in ["À faire", "Notes"].into_iter().enumerate() {
            let on = self.memo == (i == 1);
            let w = width(p, name, semi(12.0)) + 16.0;
            let q = Rect::from_min_size(pos2(x, c.top() + 8.0), vec2(w, 24.0));
            let (resp, h) = hot(ui, q, ("volet", i));
            let k = fade(ui.ctx(), resp.id.with("on"), on, 0.16);
            rr(p, q, FULL, t.raised.gamma_multiply(k));
            text(
                p,
                q.center(),
                Align2::CENTER_CENTER,
                name,
                semi(12.0),
                t.dim.lerp_to_gamma(t.text, h.max(k)),
            );
            if resp.clicked() {
                self.memo = i == 1
            }
            x += w + 4.0
        }
        let list = Rect::from_min_max(c.min + vec2(8.0, 36.0), c.max - vec2(8.0, 0.0));
        if self.memo {
            return self.notes(ui, p, c, list, cx);
        }
        let todo: Vec<Todo> = cx.v.todos.iter().filter(|t| !t.done).cloned().collect();
        if todo.len() > 3 {
            text(
                p,
                pos2(c.right() - 16.0, c.top() + 20.0),
                Align2::RIGHT_CENTER,
                todo.len(),
                semi(12.0),
                t.dim,
            );
        }
        if todo.is_empty() {
            text(
                p,
                list.min + vec2(8.0, 12.0),
                Align2::LEFT_CENTER,
                "Rien à faire.",
                regular(13.0),
                t.dim,
            );
        }
        let mut u = ui.new_child(UiBuilder::new().max_rect(list).id_salt("taches"));
        u.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                for (i, td) in todo.iter().enumerate() {
                    let (q, _) = ui.allocate_exact_size(vec2(list.width(), 26.0), Sense::hover());
                    if ui.is_rect_visible(q) {
                        self.todo(ui, q, i, td, cx)
                    }
                }
            });
    }
    /// Passe à une autre note. Celles qu'on a laissées vides s'en vont.
    /// Vrai si une note vide a disparu en route.
    fn leaf(&mut self, ctx: &Context, to: usize, v: &mut Vec<String>) -> bool {
        let (mut at, was) = (0, v.len());
        self.page = v[..to.min(v.len())]
            .iter()
            .filter(|n| !n.trim().is_empty())
            .count();
        v.retain(|n| {
            at += 1;
            at - 1 == to || !n.trim().is_empty()
        });
        // Ctrl+Z dans l'une ne doit jamais y ramener les mots d'une autre.
        TextEdit::store_state(ctx, Id::unique("note libre"), Default::default());
        v.len() != was
    }
    /// Les notes : du texte libre, gardé à mesure qu'il s'écrit. `c` : la carte, dont l'en-tête porte les boutons.
    fn notes(&mut self, ui: &mut Ui, p: &Painter, c: Rect, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        self.ink = false;
        if cx.v.veil {
            text(
                p,
                r.center() - vec2(0.0, 20.0),
                Align2::CENTER_CENTER,
                "Cachée pendant que ton écran est partagé.",
                regular(13.0),
                t.dim,
            );
            let q = Rect::from_center_size(r.center() + vec2(0.0, 16.0), vec2(168.0, 32.0));
            if cx.chip(ui, q, "Montrer quand même", "note voilée") {
                cx.s.get().unveil = true
            }
            return;
        }
        let mut all = cx.s.get().store.notes.clone().unwrap_or_default();
        let mut dirty = false;
        self.page = self.page.min(all.len().saturating_sub(1));
        let blank = all.get(self.page).is_none_or(|n| n.trim().is_empty());
        // Les deux gestes, en toutes lettres, là où on les cherche.
        let mut x = c.right() - 8.0;
        #[cfg(test)]
        let mut spots = std::collections::HashMap::new();
        let mut button = |ui: &mut Ui, glyph: &str, s: &str, strong: bool| {
            let w = width(p, s, semi(12.0)) + 36.0;
            let q = Rect::from_min_size(pos2(x - w, c.top() + 8.0), vec2(w, 24.0));
            x -= w + 4.0;
            let (resp, h) = hot(ui, q, ("notes", s));
            #[cfg(test)]
            spots.insert(s.to_owned(), q.center());
            let ink = if strong { t.accent } else { t.dim };
            let back = if strong {
                t.accent.gamma_multiply(0.14 + 0.12 * h)
            } else {
                t.raised.gamma_multiply(h)
            };
            rr(p, q, R_CTRL, back);
            text(
                p,
                pos2(q.left() + 14.0, q.center().y),
                Align2::CENTER_CENTER,
                glyph,
                icon(14.0),
                ink,
            );
            text(
                p,
                pos2(q.left() + 26.0, q.center().y),
                Align2::LEFT_CENTER,
                s,
                semi(12.0),
                ink.lerp_to_gamma(t.text, if strong { 0.6 } else { h }),
            );
            resp.clicked()
        };
        let new = button(ui, ic::PLUS, "Nouvelle", true);
        let gone = !blank && button(ui, ic::TRASH, "Supprimer", false);
        #[cfg(test)]
        {
            self.spots = spots
        }
        if new {
            if !blank {
                all.insert(0, String::new());
                self.leaf(ui.ctx(), 0, &mut all);
                dirty = true
            }
            self.pen = true
        }
        if gone && self.page < all.len() {
            let old = all.remove(self.page);
            let to = self.page.min(all.len().saturating_sub(1));
            let at = self.page;
            self.leaf(ui.ctx(), to, &mut all);
            dirty = true;
            ui.memory_mut(|m| m.surrender_focus(Id::unique("note libre")));
            cx.s.offer("Note supprimée", crate::state::Back::Note(at, old))
        }
        // Une seule note n'a pas besoin de liste.
        let mut r = r;
        if all.len() > 1 {
            let row = r.with_max_y(r.top() + 24.0);
            r.min.y += 32.0;
            let mut to = None;
            let mut u = ui.new_child(UiBuilder::new().max_rect(row).id_salt("liste des notes"));
            u.spacing_mut().item_spacing.x = 4.0;
            ScrollArea::horizontal()
                .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut u, |ui| {
                    ui.horizontal(|ui| {
                        for (i, n) in all.iter().enumerate() {
                            let name = n.lines().map(str::trim).find(|l| !l.is_empty());
                            let name = name.unwrap_or("Nouvelle note");
                            let name: String = name.chars().take(40).collect();
                            let w = width(p, &name, semi(12.0)).min(112.0) + 24.0;
                            let (q, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
                            let (resp, h) = hot(ui, q, ("une note", i));
                            #[cfg(test)]
                            self.spots.insert(name.clone(), q.center());
                            let k = fade(ui.ctx(), resp.id.with("on"), i == self.page, 0.16);
                            let back = t.raised.gamma_multiply((0.45 + 0.3 * h).max(k));
                            rr(ui.painter(), q, FULL, back);
                            text_clip(
                                ui.painter(),
                                pos2(q.left() + 12.0, q.center().y),
                                Align2::LEFT_CENTER,
                                &name,
                                semi(12.0),
                                t.dim.lerp_to_gamma(t.text, h.max(k)),
                                w - 22.0,
                            );
                            if i == self.page && self.pen {
                                ui.scroll_to_rect(q, None)
                            }
                            if resp.clicked() && i != self.page {
                                to = Some(i)
                            }
                        }
                    })
                });
            if let Some(i) = to {
                dirty |= self.leaf(ui.ctx(), i, &mut all);
                self.pen = true
            }
        }
        rr(p, r, R_CTRL, t.surface);
        let mut s = all.get(self.page).cloned().unwrap_or_default();
        let id = Id::unique("note libre");
        let pen = std::mem::take(&mut self.pen);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink(8.0)).id_salt("note"));
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                let e = ui.add_sized(
                    ui.available_size(),
                    TextEdit::multiline(&mut s)
                        .id(id)
                        .char_limit(200_000)
                        .frame(Frame::NONE)
                        .font(regular(13.0))
                        .text_color(t.text)
                        .desired_width(f32::INFINITY)
                        .hint_text(
                            RichText::new("Écris ici. Tout est gardé.")
                                .font(regular(13.0))
                                .color(t.dim),
                        ),
                );
                if pen {
                    e.request_focus()
                }
                if e.changed() {
                    dirty = true;
                    match all.get_mut(self.page) {
                        Some(n) => *n = s,
                        None => all = vec![s],
                    }
                }
                self.ink = e.has_focus() || pen
            });
        if dirty {
            cx.s.get().store.notes = Some(all);
            cx.s.save_soon()
        }
    }
    fn todo(&mut self, ui: &mut Ui, q: Rect, i: usize, td: &Todo, cx: &mut Cx) {
        let t = cx.t;
        let (resp, h) = hot(ui, q, ("tache", i));
        let p = ui.painter();
        self.note.glow(p, q, &td.text, cx);
        text(
            p,
            pos2(q.left() + 16.0, q.center().y),
            Align2::CENTER_CENTER,
            if h > 0.5 {
                ic::CHECK_CIRCLE
            } else {
                ic::CIRCLE
            },
            icon(18.0),
            t.accent,
        );
        text_clip(
            p,
            pos2(q.left() + 30.0, q.center().y),
            Align2::LEFT_CENTER,
            &td.text,
            regular(13.0),
            t.text,
            q.width() - 34.0,
        );
        // Cochée : le trait la barre, puis elle s'en va.
        if let Some(t0) = self.ticked.as_ref().filter(|x| x.0 == td.text).map(|x| x.1) {
            let k = ((cx.now - t0) as f32 * pace().speed / 0.25).clamp(0.0, 1.0);
            let w = width(p, &td.text, regular(13.0)).min(q.width() - 34.0);
            p.hline(
                q.left() + 30.0..=q.left() + 30.0 + w * k,
                q.center().y,
                Stroke::new(1.5, t.accent),
            );
            if k < 1.0 {
                ui.ctx().request_repaint()
            } else {
                ui.ctx()
                    .request_repaint_after_secs((0.51 - (cx.now - t0) as f32).max(0.02))
            }
        } else if resp.clicked() {
            // La précédente n'attend pas la fin de son trait.
            self.tick(true, cx);
            self.ticked = Some((td.text.clone(), cx.now));
            self.tick(false, cx); // sans animations, elle part tout de suite
            ui.ctx().request_repaint()
        }
    }
    fn notifs(ui: &mut Ui, b: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        if cx.v.notifs.is_empty() {
            let off = !cx.v.cfg.notifications;
            text(
                &p,
                b.center() - vec2(0.0, 16.0),
                Align2::CENTER_CENTER,
                ic::BELL,
                icon(28.0),
                t.dim,
            );
            text(
                &p,
                b.center() + vec2(0.0, 18.0),
                Align2::CENTER_CENTER,
                if off {
                    "Lucarne n'affiche pas les notifications"
                } else if cx.v.notif_no {
                    "Windows ne laisse pas encore Lucarne les lire"
                } else if cx.v.quiet {
                    "Le silence est activé : rien ne s'affiche ici"
                } else {
                    "Aucune notification"
                },
                regular(13.0),
                t.dim,
            );
            let q = Rect::from_center_size(b.center() + vec2(0.0, 52.0), vec2(168.0, 32.0));
            if off {
                if cx.chip(ui, q, "Les afficher", "notifs-oui") {
                    cx.s.set(|c| c.notifications = true)
                }
            } else if cx.v.notif_no {
                if cx.chip(ui, q, "Autoriser", "notifs-accord") {
                    cx.s.act(Action::SystemSettings("notifications"))
                }
            } else if cx.v.quiet && cx.chip(ui, q, "Couper le silence", "notifs-silence") {
                cx.s.get().quiet = false;
                cx.s.act(Action::Quiet(false))
            }
            return;
        }
        let base = ui.opacity();
        let all = cx.v.notifs.clone();
        // Partage d'écran actif : elles restent masquées ici, donc leur bulle demeure.
        if !cx.v.veil {
            cx.s.unbubble(false, |_| true);
        }
        let list = b.with_max_y(b.bottom() - 40.0);
        let mut u = ui.new_child(UiBuilder::new().max_rect(list).id_salt("notifs"));
        u.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                for (i, n) in all.iter().enumerate() {
                    let (q, _) = ui.allocate_exact_size(vec2(b.width(), 48.0), Sense::hover());
                    if !ui.is_rect_visible(q) {
                        continue;
                    }
                    let (q, p) = cx.rise(ui, base, q.with_max_y(q.bottom() - 6.0), i.min(6));
                    let (resp, h) = hot(ui, q, ("notif", i));
                    rr(&p, q, FULL, t.raised.gamma_multiply(0.7 * h));
                    if i > 0 {
                        hrule(
                            &p,
                            Rangef::new(q.left() + 42.0, q.right() - 16.0),
                            q.top() - 3.0,
                            &t,
                        )
                    }
                    text(
                        &p,
                        pos2(q.left() + 22.0, q.center().y),
                        Align2::CENTER_CENTER,
                        if n.code.is_some() || n.mail.is_some() {
                            ic::KEY
                        } else {
                            ic::BELL
                        },
                        icon(18.0),
                        t.accent,
                    );
                    let a = text_clip(
                        &p,
                        pos2(q.left() + 42.0, q.center().y),
                        Align2::LEFT_CENTER,
                        if cx.v.veil {
                            "Masquée au partage"
                        } else {
                            &n.title
                        },
                        semi(13.0),
                        t.text,
                        220.0,
                    );
                    let x = Rect::from_center_size(
                        pos2(q.right() - 24.0, q.center().y),
                        Vec2::splat(28.0),
                    );
                    let c = Rect::from_center_size(
                        x.center() - vec2(50.0, 0.0),
                        vec2(width(&p, "Copier", semi(12.0)) + 16.0, 28.0),
                    );
                    let (rx, hx) = hot(ui, x, ("notif x", i));
                    // Un code se copie déjà d'un clic, et un mail se lit dans sa boîte.
                    let plain = !cx.v.veil && n.code.is_none() && n.mail.is_none();
                    let (rc, hc) = if plain {
                        let (r, h) = hot(ui, c, ("notif copier", i));
                        (Some(r), h)
                    } else {
                        (None, 0.0)
                    };
                    let h = h.max(hx).max(hc);
                    let room = lerp(
                        q.right() - 58.0..=if plain { c.left() } else { x.left() },
                        h,
                    );
                    text_clip(
                        &p,
                        pos2(a.right() + 8.0, q.center().y),
                        Align2::LEFT_CENTER,
                        if cx.v.veil { "" } else { &n.body },
                        regular(13.0),
                        t.dim,
                        room - 16.0 - a.right(),
                    );
                    let full = width(&p, &n.title, semi(13.0)) > 220.0
                        || width(&p, &n.body, regular(13.0)) > room - 16.0 - a.right();
                    if plain && full && ui.rect_contains_pointer(q) {
                        cx.peek.tip = Some(Whole::aside(format!("{}\n{}", n.title, n.body), q))
                    }
                    // L'heure laisse place à la croix au survol.
                    text(
                        &p,
                        pos2(q.right() - 16.0, q.center().y),
                        Align2::RIGHT_CENTER,
                        n.at.format("%H:%M"),
                        regular(12.0),
                        t.dim.gamma_multiply(1.0 - h),
                    );
                    text(
                        &p,
                        x.center(),
                        Align2::CENTER_CENTER,
                        ic::X,
                        icon(14.0),
                        t.dim.lerp_to_gamma(t.text, hx).gamma_multiply(h),
                    );
                    if plain {
                        text(
                            &p,
                            c.center(),
                            Align2::CENTER_CENTER,
                            "Copier",
                            semi(12.0),
                            t.dim.lerp_to_gamma(t.accent, hc).gamma_multiply(h),
                        );
                    }
                    if rx.clicked() {
                        cx.s.unbubble(true, |m| m.at == n.at && m.title == n.title);
                        let old = {
                            let mut d = cx.s.get();
                            let old = d.notifs.clone();
                            d.notifs.retain(|m| m.at != n.at || m.title != n.title);
                            old
                        };
                        cx.s.offer("Notification effacée", Back::Notifs(old));
                        cx.wave = (cx.now, vec2(0.0, 10.0))
                    } else if rc.is_some_and(|r| r.clicked()) {
                        cx.s.act(Action::Copy(if n.body.trim().is_empty() {
                            n.title.clone()
                        } else {
                            n.body.clone()
                        }));
                        cx.s.toast("Message copié")
                    } else if resp.clicked() {
                        if let Some(m) = &n.mail {
                            crate::codes::open(cx.s, m)
                        } else if let Some(c) = &n.code {
                            cx.s.act(Action::Secret(crate::vault::Hush::new(c.clone())));
                            cx.s.toast("Code copié")
                        } else {
                            cx.ask(Ask::Reply(Box::new(n.clone()), true))
                        }
                    }
                }
            });
        if cx.chip(
            ui,
            Rect::from_min_max(pos2(b.right() - 120.0, b.bottom() - 32.0), b.max),
            "Tout effacer",
            "vider",
        ) {
            cx.s.unbubble(true, |_| true);
            let old = std::mem::take(&mut cx.s.get().notifs);
            cx.s.offer("Notifications effacées", Back::Notifs(old))
        }
        // Le partage tourne : dit pourquoi c'est vide, et laisse le choix.
        if cx.v.veil
            && cx.chip(
                ui,
                Rect::from_min_size(pos2(b.left(), b.bottom() - 32.0), vec2(168.0, 32.0)),
                "Montrer quand même",
                "voile",
            )
        {
            cx.s.get().unveil = true
        }
    }
}
/// Ce qui joue, sur une ligne : la pochette et le titre mènent aux paroles.
fn music_strip(ui: &mut Ui, r: Rect, cx: &mut Cx) {
    let (t, Some(m)) = (cx.t, cx.v.media.clone()) else {
        return;
    };
    let base = ui.opacity();
    let (r, p) = cx.rise(ui, base, r, 8);
    let hue = cx
        .img
        .tint(&m.art)
        .map_or(t.fill, |c| pill::vivid(c, t.dark));
    let y = r.center().y;
    let (tx, bx) = (r.left() + 60.0, r.right() - 122.0);
    // Durée inconnue : pas de barre, et le titre prend sa place.
    let live = cx.v.live;
    let mid = if live {
        r.center().x - 32.0
    } else if m.valid_len().is_some() {
        r.left() + r.width() * 0.44
    } else {
        bx
    };
    let (resp, h) = hot(ui, r.with_max_x(mid), "morceau");
    hrule(&p, r.x_range(), r.top() - 1.0, &t);
    let art = Rect::from_center_size(pos2(r.left() + 30.0, y), Vec2::splat(40.0));
    if let Some(x) = cx.img.get(&m.art, 256) {
        cover(&p, art, R_CTRL, &x, 1.0)
    } else {
        rr(&p, art, R_CTRL, t.raised);
        text(
            &p,
            art.center(),
            Align2::CENTER_CENTER,
            ic::MUSIC_NOTES,
            icon_fill(22.0),
            hue,
        );
    }
    let up = if m.artist.is_empty() && !(live && (cx.v.stuck || cx.v.waking)) {
        0.0
    } else {
        9.0
    };
    text_clip(
        &p,
        pos2(tx, y - up),
        Align2::LEFT_CENTER,
        &m.title,
        semi(13.0),
        t.text.lerp_to_gamma(t.accent, h),
        mid - tx - 16.0,
    );
    text_clip(
        &p,
        pos2(tx, y + 9.0),
        Align2::LEFT_CENTER,
        if live {
            cx.v.live_line(&m.artist)
        } else {
            &m.artist
        },
        regular(12.0),
        t.dim,
        mid - tx - 16.0,
    );
    if resp.clicked() {
        cx.go(Open::Music)
    }
    if let Some(len) = m.valid_len() {
        let pos = cx.v.media_at().min(len);
        let bar = Rect::from_min_max(pos2(mid + 42.0, y - 2.0), pos2(bx - 50.0, y + 2.0));
        let s = seek(ui, bar, pos, len, hue, &t, "position journee", m.no_seek);
        if let Some(target) = s.commit {
            cx.s.act(Action::Seek(target))
        }
        text(
            &p,
            pos2(bar.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            hms(s.shown.round() as i64),
            regular(12.0),
            t.dim,
        );
        text(
            &p,
            pos2(bar.right() + 8.0, y),
            Align2::LEFT_CENTER,
            hms(len.round() as i64),
            regular(12.0),
            t.dim,
        );
        if m.playing {
            ui.ctx().request_repaint_after_secs(1.0)
        }
    } else if live {
        // Rien à avancer ni à passer : la pause au milieu, « LIVE » au bout.
        let at = pos2(r.right() - 12.0, y);
        live_badge(&p, at, Align2::RIGHT_CENTER, &t, m.playing);
        let g = if m.playing { ic::PAUSE } else { ic::PLAY };
        if icon_btn(ui, pos2(r.center().x, y), 22.0, g, &t, "direct journee").clicked() {
            cx.s.act(Action::Media("PlayPause"))
        }
        ui.set_opacity(base);
        return;
    }
    let (prev, next) = cx.v.skips();
    for (i, (g, id, act)) in [
        (ic::SKIP_BACK, "prec", "Previous"),
        (
            if m.playing { ic::PAUSE } else { ic::PLAY },
            "lecture",
            "PlayPause",
        ),
        (ic::SKIP_FORWARD, "suiv", "Next"),
    ]
    .into_iter()
    .enumerate()
    .filter(|(i, _)| [prev, true, next][*i])
    {
        if icon_btn(
            ui,
            pos2(bx + 26.0 + i as f32 * 38.0, y),
            18.0,
            g,
            &t,
            ("journee", id),
        )
        .clicked()
        {
            cx.s.act(Action::Media(act))
        }
    }
    ui.set_opacity(base);
}
/// Un minuteur sans changer d'onglet : la souris sur l'encoche, un clic sur la durée.
fn timer_strip(ui: &mut Ui, r: Rect, cx: &mut Cx) {
    let now = cx.clock;
    let t = cx.t;
    let base = ui.opacity();
    let (r, p) = cx.rise(ui, base, r, 9);
    let y = r.center().y;
    hrule(&p, r.x_range(), r.top() - 1.0, &t);
    let lead = pos2(r.left() + 30.0, y);
    let cell = |i: usize| {
        Rect::from_min_size(
            pos2(r.right() - (4 - i) as f32 * 94.0 + 6.0, y - 15.0),
            vec2(88.0, 30.0),
        )
    };
    if let Some(tm) = cx.v.timer.clone() {
        let left = (tm.end - now).num_milliseconds() as f32 / 1000.0;
        let dial_r = Rect::from_min_max(
            pos2(r.left() + 8.0, r.top() + 4.0),
            pos2(cell(1).left() - 8.0, r.bottom() - 4.0),
        );
        let over_dial = ui.rect_contains_pointer(dial_r);
        if over_dial {
            let k = notch(ui);
            if k != 0 {
                add_time(k as i64, cx)
            }
            cx.peek.tip = Some(Whole::under("Molette : ±1 min", dial_r));
        }
        ring(
            &p,
            lead,
            9.0,
            (left / tm.total.max(1) as f32).clamp(0.0, 1.0),
            2.5,
            t.fill,
            t.raised,
        );
        let a = text(
            &p,
            pos2(r.left() + 60.0, y),
            Align2::LEFT_CENTER,
            pill::left_text(&tm, now),
            semi(15.0),
            t.text,
        );
        text_clip(
            &p,
            pos2(a.right() + 8.0, y),
            Align2::LEFT_CENTER,
            if tm.focus {
                "de concentration"
            } else {
                "avant la sonnerie"
            },
            regular(13.0),
            t.dim,
            (cell(1).left() - a.right() - 16.0).max(24.0),
        );
        if cx.chip(ui, cell(1), "-1 min", "moins") {
            add_time(-1, cx)
        }
        if cx.chip(ui, cell(2), "+5 min", "plus") {
            add_time(5, cx)
        }
        if cx.chip(ui, cell(3), "Arrêter", "arret") {
            cx.s.get().store.timer = None;
            cx.s.save_soon()
        }
    } else {
        text(
            &p,
            lead,
            Align2::CENTER_CENTER,
            ic::TIMER,
            icon(18.0),
            t.accent,
        );
        text(
            &p,
            pos2(r.left() + 60.0, y),
            Align2::LEFT_CENTER,
            "Minuteur",
            semi(13.0),
            t.text,
        );
        for (i, (n, m, f)) in [
            ("5 min", 5, false),
            ("10 min", 10, false),
            ("30 min", 30, false),
            ("Focus 25", 25, true),
        ]
        .into_iter()
        .enumerate()
        {
            if cx.chip(ui, cell(i), n, n) {
                cx.apply(Intent::Timer {
                    secs: m * 60,
                    focus: f,
                })
            }
        }
    }
    ui.set_opacity(base);
}
fn add_time(m: i64, cx: &Look) {
    let now = cx.clock;
    {
        let mut d = cx.s.get();
        if let Some(x) = &mut d.store.timer {
            // Moins d'une minute à retirer : c'est fini.
            x.end = (x.end + chrono::Duration::minutes(m)).max(now);
            x.total = x.total.saturating_add_signed(m * 60).max(60)
        }
    }
    cx.s.save_soon();
}
/// Un mot qui se clique, calé à droite.
fn word(ui: &Ui, at: Pos2, s: &str, t: &Theme) -> bool {
    let w = width(ui.painter(), s, semi(12.0));
    let q = Rect::from_center_size(at - vec2(w / 2.0, 0.0), vec2(w + 16.0, 28.0));
    let (resp, h) = hot(ui, q, s);
    text(
        ui.painter(),
        at,
        Align2::RIGHT_CENTER,
        s,
        semi(12.0),
        t.dim.lerp_to_gamma(t.text, h),
    );
    resp.clicked()
}
/// Les fichiers gardés : un clic ouvre, glisser les emporte. Rien à montrer, pas de bande.
fn stash_strip(ui: &mut Ui, r: Rect, cx: &mut Cx) {
    let (t, base) = (cx.t, ui.opacity());
    let (r, p) = cx.rise(ui, base, r, 7);
    hrule(&p, r.x_range(), r.top() - 1.0, &t);
    let all = cx.v.stash.clone();
    let y = r.center().y;
    let end = r.right() - 152.0;
    let cell = |i: f32, w: f32| Rect::from_min_size(pos2(end + 8.0 + i, y - 15.0), vec2(w, 30.0));
    if cx.chip(ui, cell(0.0, 72.0), "Actions", "réserve actions") {
        crate::shelf::put(cx.s, &mut cx.s.get(), all.clone(), None);
        cx.go(Open::Shelf)
    }
    if cx.chip(ui, cell(80.0, 64.0), "Vider", "réserve vider") {
        let old = std::mem::take(&mut cx.s.get().store.stash);
        cx.s.save_soon();
        cx.s.offer("Fichiers retirés d'ici, pas de ton PC", Back::Stash(old))
    }
    const W: f32 = 156.0;
    let mut room = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(r.min, pos2(end, r.bottom())))
            .id_salt("réserve"),
    );
    room.spacing_mut().item_spacing.x = 4.0;
    ScrollArea::horizontal()
        .auto_shrink(false)
        .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_viewport(&mut room, |ui, _| {
            ui.horizontal(|ui| {
                let p = ui.painter().clone();
                for (i, f) in all.iter().enumerate() {
                    let (q, _) = ui.allocate_exact_size(vec2(W, r.height()), Sense::hover());
                    if !ui.is_rect_visible(q) {
                        continue;
                    }
                    let q = Rect::from_center_size(q.center(), vec2(W, 40.0));
                    let (resp, h) = hot(ui, q, ("réserve", i));
                    rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
                    let pic = Rect::from_center_size(pos2(q.left() + 20.0, y), Vec2::splat(28.0));
                    let tex = crate::shelf::previewable(f)
                        .then(|| cx.img.get(&format!("file:{}", f.to_string_lossy()), 128))
                        .flatten();
                    if let Some(tex) = tex {
                        cover(&p, pic, R_CTRL, &tex, ui.opacity());
                    } else {
                        rr(&p, pic, R_CTRL, t.surface);
                        text(
                            &p,
                            pic.center(),
                            Align2::CENTER_CENTER,
                            kind_icon(f, cx.is_dir(f)),
                            icon(18.0),
                            t.accent,
                        );
                    }
                    let name = f.file_name().unwrap_or_default().to_string_lossy();
                    text_clip(
                        &p,
                        pos2(q.left() + 40.0, y),
                        Align2::LEFT_CENTER,
                        &name,
                        regular(12.0),
                        t.text,
                        W - 48.0 - 20.0 * h,
                    );
                    let x = Rect::from_center_size(pos2(q.right() - 14.0, y), Vec2::splat(24.0));
                    let (rx, hx) = hot(ui, x, ("ôter", i));
                    text(
                        &p,
                        x.center(),
                        Align2::CENTER_CENTER,
                        ic::X,
                        icon(12.0),
                        t.dim.lerp_to_gamma(t.text, hx).gamma_multiply(h.max(hx)),
                    );
                    cx.carry(ui, &resp, std::slice::from_ref(f));
                    // Retire seulement d'ici : le fichier n'est pas touché.
                    if rx.clicked() {
                        cx.s.get().store.stash.retain(|s| s != f);
                        cx.s.save_soon();
                    } else if resp.clicked() {
                        cx.s.act(Action::Open(f.clone()))
                    } else if resp.secondary_clicked() {
                        cx.s.act(Action::Reveal(f.clone()))
                    }
                    resp.on_hover_text(format!("{name}\nClic : ouvrir · Glisser : l'emporter"));
                }
            })
        });
    ui.set_opacity(base);
}
