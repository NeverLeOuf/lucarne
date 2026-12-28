//! Le panneau central : un sujet par onglet.
use super::*;
use crate::tools::mesures::{Kind, Page};
use crate::{query::Intent, state::Back};

/// Bande de musique de la Journée, écart compris.
const STRIP: f32 = 66.0;
/// Le détail qu'ouvre chaque repère de l'onglet Système, dans leur ordre.
const PAGES: [Kind; 4] = [Kind::Cpu, Kind::Ram, Kind::Disk, Kind::Net];
/// Minuteur de la Journée, écart compris.
const QUICK: f32 = 48.0;
/// Le téléphone, sous les outils, écart compris.
const PHONE: f32 = 64.0;

#[derive(Default)]
pub(super) struct Hub {
    pub tab: usize,
    left: Option<(usize, f64, f32)>, // onglet quitté, quand, et de quel côté il sort
    pub day: Option<NaiveDate>,      // jour choisi dans la Journée
    note: note::Note,                // ce qui est en train de s'écrire
    line: rdv::Rdv,                  // supprimer, ou savoir pourquoi c'est impossible
    ticked: Option<(String, f64)>,   // tâche cochée, qui s'en va
    spin: f32,                       // glissement latéral entre les onglets
}
/// Le bandeau de la Journée, en haut de la page : résumé, météo, heures. `k` : la ligne des heures, dépliée ou non.
pub(super) fn band(page: Rect, k: f32) -> Rect {
    page.with_max_y(page.top() + hours::tall(k))
}
/// L'écart sous le bandeau.
const GAP: f32 = 12.0;
/// Des mots courts : les six tiennent, quoi qu'il arrive.
pub(super) const TABS: [&str; 6] = [
    "Journée",
    "Musique",
    "Outils",
    "Système",
    "Notifs",
    "Contrôles",
];
const NOTIFS: usize = 4;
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
pub(super) fn tabs(p: &Painter, r: Rect, count: &str) -> [Rect; 6] {
    let mut w = TABS.map(|s| width(p, s, semi(13.0)));
    w[NOTIFS] += chip(p, count);
    let gap = (r.width() - w.iter().sum::<f32>()) / 6.0;
    let mut x = r.left();
    w.map(|w| {
        let q = Rect::from_min_size(pos2(x, r.top()), vec2(w + gap, r.height()));
        x += w + gap;
        q
    })
}
impl Panel for Hub {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(
            680.0,
            16.0 + 36.0
                + 8.0
                + 230.0
                + 16.0
                + if self.tab == 0 {
                    let day = self.day.unwrap_or(cx.clock.date_naive());
                    hours::tall(hours::busy(cx.v, day) as u8 as f32)
                        + GAP
                        + QUICK
                        + if cx.v.media.is_some() { STRIP } else { 0.0 }
                } else if self.tab == 2 {
                    PHONE
                } else if self.tab == 5 {
                    44.0
                } else {
                    0.0
                },
        )
    }
    fn open(&mut self, cx: &mut Cx) {
        self.day = None;
        self.note.close();
        self.tick(true, cx);
        crate::agendas::look(cx.s);
        let s = cx.s.clone();
        spawn("fichiers", move || peek(&s))
    }
    fn back(&mut self) -> bool {
        self.line.close() || self.note.close()
    }
    /// Panneau central : un sujet par onglet, toujours la même taille ; la Journée porte en plus le minuteur, et la musique quand il y en a.
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        self.tick(false, cx);
        let bar = Rect::from_min_size(r.min + vec2(16.0, 16.0), vec2(r.width() - 32.0, 36.0));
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
            cx.go(Open::Calendar)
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
                let was = b
                    .with_max_y(r.top() + self.size(cx).y - 16.0)
                    .translate(vec2(
                        if pace().kind == Motion::Calm {
                            0.0
                        } else {
                            -16.0 * side * out
                        },
                        0.0,
                    ));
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
    /// Quelque chose est commencé : on ne referme pas dessus.
    pub fn writing(&self) -> bool {
        self.note.writing()
    }
    /// Une heure choisie sur la ligne : il ne reste qu'à écrire ce que c'est.
    pub fn plan(&mut self, at: DateTime<Local>) {
        (self.note.pin, self.note.aim) = (Some(at), true)
    }
    /// Le fond d'une ligne : survolée, en train d'être changée, ou à peine arrivée.
    fn row(&self, p: &Painter, q: Rect, e: &Event, h: f32, cx: &Cx) {
        let on = self.note.editing(e);
        rr(
            p,
            q,
            R_CTRL,
            if on {
                cx.t.accent.gamma_multiply(0.2)
            } else {
                cx.t.raised.gamma_multiply(0.6 * h)
            },
        );
        self.note.glow(p, q, &e.title, cx)
    }
    /// Une tâche cochée part une fois barrée, même si elle a quitté la vue entre-temps.
    fn tick(&mut self, now: bool, cx: &Cx) {
        let Some((what, _)) = self.ticked.take_if(|x| now || cx.now - x.1 > 0.5) else {
            return;
        };
        {
            let mut d = cx.s.get();
            let mut left = d.store.todos.iter_mut();
            if let Some(x) = left.find(|x| !x.done && x.text == what) {
                x.done = true
            }
        }
        cx.s.save_store();
        cx.s.offer(format!("« {what} » : fait"), Back::Todo(what))
    }
    pub fn turn(&mut self, i: usize, cx: &mut Cx) {
        if i == self.tab || i > 5 {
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
            0 => self.day(ui, b, cx),
            1 => Self::music(ui, b, cx),
            2 => self.tools(ui, b, cx),
            3 => Self::sys(ui, b, cx),
            4 => Self::notifs(ui, b, cx),
            _ => Self::controls(ui, b, cx),
        }
        ui.set_opacity(base);
    }
    fn day(&mut self, ui: &mut Ui, mut b: Rect, cx: &mut Cx) {
        let now = cx.clock;
        let t = cx.t;
        let base = ui.opacity();
        let r = b.with_min_y(b.bottom() - QUICK + 8.0);
        b.max.y -= QUICK;
        timer_strip(ui, r, cx);
        if cx.v.media.is_some() {
            let r = b.with_min_y(b.bottom() - STRIP + 8.0);
            b.max.y -= STRIP;
            music_strip(ui, r, cx);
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
                    cx.ask(Ask::Day(d))
                } else {
                    self.day = Some(d);
                    // Un rendez-vous en cours d'écriture suit le jour choisi.
                    self.note.pin = self
                        .note
                        .pin
                        .map(|p| hours::at(d, hours::hour_of(p)))
                        .filter(|p| *p > now)
                }
            }
        }
        let cw = (b.width() - 8.0) / 2.0;
        let card = |i: f32| {
            Rect::from_min_max(
                pos2(b.left() + i * (cw + 8.0), b.top() + 70.0),
                pos2(b.left() + i * (cw + 8.0) + cw, b.bottom() - 44.0),
            )
        };
        // Deux colonnes sur le même verre, qu'un filet suffit à séparer : ce qui a une heure, et ce qui n'en a pas.
        vrule(
            &p0,
            card(1.0).left() - 4.0,
            Rangef::new(b.top() + 82.0, b.bottom() - 48.0),
            &t,
        );
        // Rendez-vous
        let (c, p) = cx.rise(ui, base, card(0.0), 5);
        let day_name = |d: NaiveDate| {
            format!(
                "{} {}",
                DAYS[d.weekday().num_days_from_monday() as usize],
                d.day()
            )
        };
        let mut ev: Vec<&Event> =
            cx.v.events
                .iter()
                .filter(|e| {
                    if sel == today {
                        e.ahead(now)
                    } else {
                        e.on(sel)
                    }
                })
                .collect();
        // Aujourd'hui, ce qui a une heure passe avant ce qui dure toute la journée.
        if sel == today {
            ev.sort_by_key(|e| (e.at.date_naive().max(today), e.all_day, e.at))
        }
        // Journée vide : le prochain, et lui seul. Le reste attend son tour.
        let rest = sel == today && !ev.iter().any(|e| e.on(today));
        if rest {
            ev.truncate(1)
        }
        let more = ev.len().saturating_sub(3);
        title(
            &p,
            c.min + vec2(16.0, 20.0),
            &if sel != today {
                day_name(sel)
            } else if rest && !ev.is_empty() {
                "Prochain rendez-vous".into()
            } else {
                "Rendez-vous".into()
            },
            &t,
        );
        let all = Rect::from_min_max(
            pos2(c.right() - 104.0, c.top() + 6.0),
            pos2(c.right() - 8.0, c.top() + 34.0),
        );
        let (resp, h) = hot(ui, all, "hub-calendrier");
        text(
            &p,
            pos2(all.right() - 8.0, all.center().y),
            Align2::RIGHT_CENTER,
            if more > 0 {
                format!("{more} de plus")
            } else {
                "Calendrier".into()
            },
            semi(12.0),
            t.dim.lerp_to_gamma(t.text, h),
        );
        if resp.clicked() {
            cx.ask(Ask::Day(sel))
        }
        if ev.is_empty() {
            text(
                &p,
                c.min + vec2(16.0, 48.0),
                Align2::LEFT_CENTER,
                "Rien de prévu.",
                regular(13.0),
                t.dim,
            );
            let q = Rect::from_min_size(c.min + vec2(8.0, 68.0), vec2(200.0, 32.0));
            if cx.s.get().feeds.is_empty() && cx.chip(ui, q, "Ajouter ton agenda", "hub-agendas") {
                cx.ask(Ask::Link(link::Way::Pick))
            }
        }
        // Sa couleur dit de quel agenda il vient.
        let mark = |e: &Event, y: f32, h: f32| {
            if let Some(hue) = e.hue {
                rr(
                    &p,
                    Rect::from_min_size(pos2(c.left() + 8.0, y - h / 2.0), vec2(3.0, h)),
                    FULL,
                    feed_color(hue, &t),
                )
            }
        };
        let place =
            |y: f32, h: f32| Rect::from_center_size(pos2(c.center().x, y), vec2(cw - 12.0, h));
        if let Some(e) = ev.first().filter(|_| rest)
            && !self.line.asks(ui, place(c.top() + 57.0, 40.0), e, cx)
        {
            let q = place(c.top() + 57.0, 40.0);
            let (rq, h) = hot(ui, q, "rdv suivant");
            self.row(&p, q, e, h, cx);
            if rq.clicked() && !self.note.take(e, cx) {
                self.line.tell(e)
            }
            let end_w = self.line.tail(ui, q, e, 0, h, cx);
            let day = e.at.date_naive();
            let when = if e.all_day {
                day_name(day)
            } else {
                format!("{} à {}", day_name(day), e.at.format("%H:%M"))
            };
            mark(e, c.top() + 57.0, 36.0);
            for (s, y, f, k) in [
                (&e.title, 48.0, semi(15.0), t.text),
                (&when, 68.0, regular(13.0), t.dim),
            ] {
                text_clip(
                    &p,
                    c.min + vec2(16.0, y),
                    Align2::LEFT_CENTER,
                    s,
                    f,
                    k,
                    cw - 24.0 - end_w,
                );
            }
        }
        for (i, e) in ev.iter().take(3).enumerate().filter(|_| !rest) {
            let y = c.top() + 47.0 + i as f32 * 26.0;
            let q = place(y, 26.0);
            if self.line.asks(ui, q, e, cx) {
                continue;
            }
            let (rq, h) = hot(ui, q, ("rdv jour", i));
            self.row(&p, q, e, h, cx);
            if rq.clicked() && !self.note.take(e, cx) {
                self.line.tell(e)
            }
            let end_w = self.line.tail(ui, q, e, i, h, cx);
            mark(e, y, 14.0);
            let on = e.at.date_naive().max(sel);
            text(
                &p,
                pos2(c.left() + 16.0, y),
                Align2::LEFT_CENTER,
                if on == sel {
                    e.hour(on)
                } else {
                    format!("{} {}", day_short(on.weekday()), on.day())
                },
                regular(13.0),
                t.dim,
            );
            text_clip(
                &p,
                pos2(c.left() + 74.0, y),
                Align2::LEFT_CENTER,
                &e.title,
                regular(13.0),
                t.text,
                cw - 82.0 - end_w,
            );
        }
        // À faire
        let (c, p) = cx.rise(ui, base, card(1.0), 6);
        title(&p, c.min + vec2(16.0, 20.0), "À faire", &t);
        let todo: Vec<Todo> = cx.v.todos.iter().filter(|t| !t.done).cloned().collect();
        if todo.len() > 3 {
            text(
                &p,
                pos2(c.right() - 16.0, c.top() + 20.0),
                Align2::RIGHT_CENTER,
                todo.len(),
                semi(12.0),
                t.dim,
            );
        }
        if todo.is_empty() {
            text(
                &p,
                c.min + vec2(16.0, 48.0),
                Align2::LEFT_CENTER,
                "Rien à faire.",
                regular(13.0),
                t.dim,
            );
        }
        let list = Rect::from_min_max(c.min + vec2(8.0, 34.0), c.max - vec2(8.0, 0.0));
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
        // Un seul champ : il comprend si c'est un rendez-vous, une tâche ou un minuteur, et le dit.
        let q = Rect::from_min_max(
            pos2(b.left() + 8.0, b.bottom() - 36.0),
            b.max - vec2(8.0, 0.0),
        );
        let (q, p) = cx.rise(ui, base, q, 7);
        let wrote = self.note.draw(ui, &p, q, sel, cx);
        // Le clavier n'est demandé au système que si on clique dans un champ, ou sur la ligne des heures.
        cx.typing = wrote.typing || told.picked.is_some();
        if let Some(Intent::Event { at, .. }) = wrote.noted {
            // Noté pour un des jours affichés : on y va, il est là.
            let d = at.date_naive();
            if (0..7).contains(&(d - today).num_days()) {
                self.day = Some(d)
            }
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
            let k = ((cx.now - t0) / 0.25).clamp(0.0, 1.0) as f32;
            let w = width(p, &td.text, regular(13.0)).min(q.width() - 34.0);
            p.hline(
                q.left() + 30.0..=q.left() + 30.0 + w * k,
                q.center().y,
                Stroke::new(1.5, t.accent),
            );
            ui.ctx().request_repaint();
        } else if resp.clicked() {
            // La précédente n'attend pas la fin de son trait.
            self.tick(true, cx);
            self.ticked = Some((td.text.clone(), cx.now))
        }
    }
    /// L'état du PC en un coup d'œil : une phrase, quatre repères, ce qui travaille.
    fn sys(ui: &mut Ui, b: Rect, cx: &mut Cx) {
        let t = cx.t;
        let base = ui.opacity();
        let (used, total, disk, temp, top, up) = {
            let d = cx.s.get();
            let s = &d.stats;
            (
                s.ram_used,
                s.ram_total,
                s.disks.first().cloned(),
                s.temp,
                s.top.clone(),
                s.uptime,
            )
        };
        let last = |v: &[f32]| v.last().copied().unwrap_or(0.0);
        let (cpu, ram) = (last(&cx.v.cpu), used as f32 / total.max(1) as f32);
        let full = disk
            .as_ref()
            .map_or(0.0, |d| d.1 as f32 / d.2.max(1) as f32);
        let hot = temp.is_some_and(|x| x > 90.0);
        let cards: [(&str, String, String, Option<f32>, bool); 4] = [
            (
                "Processeur",
                format!("{:.0} %", cpu * 100.0),
                temp.map_or(String::new(), |x| format!("{x:.0} °C")),
                Some(cpu),
                hot,
            ),
            (
                "Mémoire",
                format!("{:.0} %", ram * 100.0),
                format!("sur {:.0} Go", total as f64 / (1u64 << 30) as f64),
                Some(ram),
                ram > 0.9,
            ),
            (
                "Disque",
                disk.as_ref().map_or("–".into(), |d| human(d.2 - d.1)),
                "libres".into(),
                Some(full),
                full > 0.92,
            ),
            (
                "Réseau",
                format!("{}/s", human(last(&cx.v.down) as u64)),
                String::new(),
                None,
                false,
            ),
        ];
        let cw = (b.width() - 24.0) / 4.0;
        for (i, (n, v, sub, bar, bad)) in cards.into_iter().enumerate() {
            let (mut c, p) = cx.rise(
                ui,
                base,
                Rect::from_min_size(
                    pos2(b.left() + i as f32 * (cw + 8.0), b.top()),
                    vec2(cw, 96.0),
                ),
                i,
            );
            let (resp, h) = tap(ui, &mut c, ("mesure", i));
            rr(&p, c, R_CARD, t.raised.gamma_multiply(0.7 * h));
            if i > 0 {
                vrule(
                    &p,
                    c.left() - 5.0,
                    Rangef::new(b.top() + 12.0, b.top() + 84.0),
                    &t,
                )
            }
            title(&p, c.min + vec2(16.0, 20.0), n, &t);
            let a = text(
                &p,
                c.min + vec2(16.0, 48.0),
                Align2::LEFT_CENTER,
                v,
                display(20.0),
                if bad { t.warn } else { t.text },
            );
            text_clip(
                &p,
                pos2(c.right() - 16.0, c.top() + 50.0),
                Align2::RIGHT_CENTER,
                &sub,
                regular(12.0),
                t.dim,
                c.right() - 20.0 - a.right(),
            );
            let q = Rect::from_min_size(
                pos2(c.left() + 16.0, c.bottom() - 20.0),
                vec2(cw - 32.0, 4.0),
            );
            match bar {
                // La jauge glisse d'une mesure à l'autre au lieu de sauter.
                Some(f) => {
                    let f = glide(
                        ui.ctx(),
                        ui.scope_id().with(("jauge", i)),
                        f.clamp(0.0, 1.0),
                        0.5,
                    );
                    rr(&p, q, FULL, t.raised.lerp_to_gamma(t.line, h));
                    rr(
                        &p,
                        q.with_max_x(q.left() + (q.width() * f).max(6.0)),
                        FULL,
                        if bad { t.warn } else { t.fill },
                    );
                }
                None => {
                    text(
                        &p,
                        q.left_center(),
                        Align2::LEFT_CENTER,
                        format!("envoi {}/s", human(last(&cx.v.up) as u64)),
                        regular(12.0),
                        t.dim,
                    );
                }
            }
            if resp.clicked() {
                cx.s.act(match &disk {
                    Some(d) if i == 2 => Action::Tool(vec!["files".into(), d.0.clone()]),
                    _ => Action::Monitor(Page::One(PAGES[i])),
                });
                cx.go(Open::None);
            }
        }
        let y = b.top() + 106.0;
        hrule(ui.painter(), b.x_range(), y - 5.0, &t);
        let (c, p) = cx.rise(
            ui,
            base,
            Rect::from_min_max(
                pos2(b.left(), y),
                pos2(b.left() + 2.0 * cw + 60.0, b.bottom()),
            ),
            4,
        );
        title(&p, c.min + vec2(16.0, 20.0), "Ce qui travaille le plus", &t);
        if top.is_empty() {
            text(
                &p,
                c.min + vec2(16.0, 48.0),
                Align2::LEFT_CENTER,
                "Mesure en cours…",
                regular(13.0),
                t.dim,
            );
        }
        for (i, (n, f, m)) in top.iter().take(3).enumerate() {
            let y = c.top() + 46.0 + i as f32 * 26.0;
            text_clip(
                &p,
                pos2(c.left() + 16.0, y),
                Align2::LEFT_CENTER,
                n,
                regular(13.0),
                t.text,
                c.width() - 170.0,
            );
            text(
                &p,
                pos2(c.right() - 84.0, y),
                Align2::RIGHT_CENTER,
                if *f < 9.95 {
                    format!("{f:.1} %").replace('.', ",")
                } else {
                    format!("{f:.0} %")
                },
                semi(12.0),
                t.text,
            );
            text(
                &p,
                pos2(c.right() - 16.0, y),
                Align2::RIGHT_CENTER,
                human(*m),
                regular(12.0),
                t.dim,
            );
        }
        let (c, p) = cx.rise(
            ui,
            base,
            Rect::from_min_max(pos2(c.right() + 8.0, y), b.max),
            5,
        );
        vrule(
            &p,
            c.left() - 5.0,
            Rangef::new(c.top() + 12.0, c.bottom() - 6.0),
            &t,
        );
        let (g, say, col) = if ram > 0.9 {
            (ic::MEMORY, "Mémoire presque pleine", t.warn)
        } else if full > 0.92 {
            (ic::HARD_DRIVE, "Disque presque plein", t.warn)
        } else if hot {
            (ic::THERMOMETER, "Le processeur chauffe", t.warn)
        } else if cpu > 0.85 {
            (ic::CPU, "Ton PC travaille dur", t.accent)
        } else {
            (ic::CHECK_CIRCLE, "Tout va bien", t.accent)
        };
        text(
            &p,
            c.min + vec2(26.0, 28.0),
            Align2::CENTER_CENTER,
            g,
            icon_fill(22.0),
            col,
        );
        text_clip(
            &p,
            c.min + vec2(46.0, 28.0),
            Align2::LEFT_CENTER,
            say,
            semi(15.0),
            t.text,
            c.width() - 58.0,
        );
        text(
            &p,
            c.min + vec2(16.0, 56.0),
            Align2::LEFT_CENTER,
            format!("Allumé depuis {} h {:02}", up / 3600, up / 60 % 60),
            regular(12.0),
            t.dim,
        );
        if cx.chip(
            ui,
            Rect::from_min_max(
                pos2(c.left() + 8.0, c.bottom() - 42.0),
                c.max - vec2(8.0, 8.0),
            ),
            "Moniteur complet",
            "complet",
        ) {
            meters::watch(Page::All, cx)
        }
    }
    fn music(ui: &mut Ui, b: Rect, cx: &mut Cx) {
        let t = cx.t;
        let base = ui.opacity();
        let (b, p) = cx.rise(ui, base, b, 0);
        let Some(m) = cx.v.media.clone() else {
            text(
                &p,
                b.center() - vec2(0.0, 26.0),
                Align2::CENTER_CENTER,
                ic::MUSIC_NOTES,
                icon_fill(28.0),
                t.accent,
            );
            text(
                &p,
                b.center() + vec2(0.0, 8.0),
                Align2::CENTER_CENTER,
                "Aucune musique en cours",
                semi(15.0),
                t.text,
            );
            text(
                &p,
                b.center() + vec2(0.0, 30.0),
                Align2::CENTER_CENTER,
                "Lance un titre dans ton lecteur ou ton navigateur.",
                regular(13.0),
                t.dim,
            );
            return;
        };
        let hue = cx
            .img
            .tint(&m.art)
            .map_or(t.fill, |c| pill::vivid(c, t.dark));
        let art = Rect::from_min_size(b.min + vec2(0.0, 6.0), Vec2::splat(b.height() - 6.0));
        cx.aura(&p, art.center(), vec2(420.0, 230.0), &m.art);
        if let Some(x) = cx.img.get(&m.art, 256) {
            cover(&p, art, R_CTRL, &x, 1.0)
        } else {
            rr(&p, art, R_CTRL, t.raised);
            text(
                &p,
                art.center(),
                Align2::CENTER_CENTER,
                ic::MUSIC_NOTES,
                icon_fill(56.0),
                hue,
            );
        }
        let (x, right) = (art.right() + 24.0, b.right() - 6.0);
        let tw = right - x;
        if m.playing {
            cx.music_bars(&p, pos2(right - 9.0, art.top() + 18.0), 18.0, hue)
        }
        text_clip(
            &p,
            pos2(x, art.top() + 18.0),
            Align2::LEFT_CENTER,
            &m.title,
            display(20.0),
            t.text,
            tw - 32.0,
        );
        text_clip(
            &p,
            pos2(x, art.top() + 42.0),
            Align2::LEFT_CENTER,
            &m.artist,
            regular(13.0),
            t.dim,
            tw,
        );
        // La ligne chantée, si on la connaît.
        if let Some((l, _)) = cx.v.lyric.as_ref().filter(|l| !l.0.is_empty()) {
            text_clip(
                &p,
                pos2(x, art.top() + 76.0),
                Align2::LEFT_CENTER,
                l,
                semi(15.0),
                hue,
                tw,
            );
        }
        let pos = cx.v.media_at();
        if let Some(len) = m.valid_len() {
            let bar = Rect::from_min_size(pos2(x, art.top() + 106.0), vec2(tw, 4.0));
            let s = seek(ui, bar, pos, len, hue, &t, "position");
            if let Some(target) = s.commit {
                cx.s.act(Action::Seek(target))
            }
            text(
                &p,
                bar.left_bottom() + vec2(0.0, 12.0),
                Align2::LEFT_CENTER,
                hms(s.shown.round() as i64),
                regular(12.0),
                t.dim,
            );
            text(
                &p,
                bar.right_bottom() + vec2(0.0, 12.0),
                Align2::RIGHT_CENTER,
                hms(len.round() as i64),
                regular(12.0),
                t.dim,
            );
        } else {
            let badge = live_badge(&p, pos2(x, art.top() + 108.0), Align2::LEFT_CENTER, &t);
            text(
                &p,
                pos2(badge.right() + 10.0, badge.center().y),
                Align2::LEFT_CENTER,
                "Diffusion en direct",
                regular(12.0),
                t.dim,
            );
        }
        let y = art.bottom() - 24.0;
        if icon_btn(ui, pos2(x + 16.0, y), 22.0, ic::SKIP_BACK, &t, "prec").clicked() {
            cx.s.act(Action::Media("Previous"))
        }
        let c = pos2(x + 66.0, y);
        let (resp, h) = hot(ui, Rect::from_center_size(c, Vec2::splat(46.0)), "lecture");
        p.circle_filled(c, 22.0 + h * 1.5, hue);
        text(
            &p,
            c,
            Align2::CENTER_CENTER,
            if m.playing { ic::PAUSE } else { ic::PLAY },
            icon_fill(22.0),
            over(hue),
        );
        if resp.clicked() {
            cx.s.act(Action::Media("PlayPause"))
        }
        if icon_btn(ui, pos2(x + 116.0, y), 22.0, ic::SKIP_FORWARD, &t, "suiv").clicked() {
            cx.s.act(Action::Media("Next"))
        }
        if cx.chip(
            ui,
            Rect::from_center_size(pos2(right - 42.0, y), vec2(84.0, 32.0)),
            "Paroles",
            "paroles",
        ) {
            cx.go(Open::Music)
        }
    }
    fn tools(&mut self, ui: &mut Ui, b: Rect, cx: &mut Cx) {
        let now = cx.clock;
        let t = cx.t;
        let base = ui.opacity();
        let cw = (b.width() - 8.0) / 2.0;
        let (c, p) = cx.rise(ui, base, Rect::from_min_size(b.min, vec2(cw, 148.0)), 0);
        title(&p, c.min + vec2(16.0, 20.0), "Minuteur", &t);
        let bw = (cw - 38.0) / 2.0;
        let cell = |i: usize| {
            Rect::from_min_size(
                c.min
                    + vec2(
                        16.0 + (i % 2) as f32 * (bw + 8.0),
                        38.0 + (i / 2) as f32 * 50.0,
                    ),
                vec2(bw, 44.0),
            )
        };
        if let Some(tm) = cx.v.timer.clone() {
            let left = (tm.end - now).num_milliseconds() as f32 / 1000.0;
            let m = c.min + vec2(16.0 + bw / 2.0, 85.0);
            ring(
                &p,
                m,
                46.0,
                left / tm.total.max(1) as f32,
                5.0,
                t.fill,
                t.raised,
            );
            text(
                &p,
                m - vec2(0.0, 5.0),
                Align2::CENTER_CENTER,
                hms(left.ceil() as i64),
                display(20.0),
                t.text,
            );
            text(
                &p,
                m + vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                if tm.focus { "Focus" } else { "restant" },
                regular(12.0),
                t.dim,
            );
            if cx.chip(ui, cell(1), "+5 min", "plus") {
                add_time(5, cx)
            }
            if cx.chip(ui, cell(3), "Arrêter", "arret") {
                cx.s.get().store.timer = None;
                cx.s.save_store()
            }
            // Molette sur le cadran : une minute par cran.
            let over = ui.input(|i| i.pointer.hover_pos().is_some_and(|x| x.distance(m) < 50.0));
            if over {
                let k = notch(ui);
                if k != 0 {
                    add_time(k as i64, cx)
                }
            }
        } else {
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
        let (c, p) = cx.rise(
            ui,
            base,
            Rect::from_min_size(b.min + vec2(cw + 8.0, 0.0), vec2(cw, 148.0)),
            2,
        );
        vrule(
            &p,
            c.left() - 5.0,
            Rangef::new(c.top() + 12.0, c.bottom() - 4.0),
            &t,
        );
        hrule(&p, b.x_range(), b.top() + 153.0, &t);
        let stash_len = cx.v.stash.len();
        let stash_title = if stash_len > 3 {
            format!("Réserve de fichiers · {stash_len}")
        } else {
            "Réserve de fichiers".into()
        };
        title(&p, c.min + vec2(16.0, 20.0), &stash_title, &t);
        if stash_len > 0 {
            let clr = Rect::from_min_size(pos2(c.right() - 56.0, c.top() + 8.0), vec2(46.0, 24.0));
            let (rc, hc) = hot(ui, clr, "vider-reserve");
            rr(&p, clr, FULL, t.raised.gamma_multiply(0.6 * hc));
            text(
                &p,
                clr.center(),
                Align2::CENTER_CENTER,
                "Vider",
                regular(12.0),
                t.dim.lerp_to_gamma(t.text, hc),
            );
            if rc.clicked() {
                let old = std::mem::take(&mut cx.s.get().store.stash);
                cx.s.save_store();
                cx.s.offer("Réserve vidée", Back::Stash(old))
            }
        }
        if cx.v.stash.is_empty() {
            text(
                &p,
                c.center() - vec2(0.0, 20.0),
                Align2::CENTER_CENTER,
                ic::TRAY,
                icon(22.0),
                t.dim,
            );
            text_clip(
                &p,
                c.center() + vec2(0.0, 4.0),
                Align2::CENTER_CENTER,
                "Dépose un fichier sur l'encoche pour le garder ici",
                regular(12.0),
                t.dim,
                c.width() - 24.0,
            );
            if cx.chip(
                ui,
                Rect::from_center_size(c.center() + vec2(0.0, 34.0), vec2(128.0, 28.0)),
                "Ouvrir Fichiers",
                "hub-reserve-fichiers",
            ) {
                cx.s.act(Action::Tool(vec!["files".into()]));
                cx.go(Open::None);
            }
        }
        let all = cx.v.stash.clone();
        let list = Rect::from_min_size(c.min + vec2(8.0, 36.0), vec2(cw - 16.0, 108.0));
        let mut u = ui.new_child(UiBuilder::new().max_rect(list).id_salt("reserve"));
        u.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                let p = ui.painter().clone();
                for (i, f) in all.iter().enumerate() {
                    let (q, _) = ui.allocate_exact_size(vec2(list.width(), 36.0), Sense::hover());
                    let q = q.with_max_y(q.bottom() - 2.0);
                    if !ui.is_rect_visible(q) {
                        continue;
                    }
                    let (resp, h) = hot(ui, q, ("reserve", i));
                    rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
                    let pic = Rect::from_center_size(
                        pos2(q.left() + 18.0, q.center().y),
                        vec2(26.0, 26.0),
                    );
                    let tex = crate::shelf::previewable(f)
                        .then(|| cx.img.get(&format!("file:{}", f.to_string_lossy()), 128))
                        .flatten();
                    if let Some(tex) = tex {
                        cover(&p, pic, R_CTRL, &tex, ui.opacity());
                        p.rect_stroke(
                            pic,
                            CornerRadius::same(R_CTRL as u8),
                            Stroke::new(1.0, t.line),
                            StrokeKind::Inside,
                        );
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
                    text_clip(
                        &p,
                        pos2(q.left() + 38.0 + 2.0 * h, q.center().y),
                        Align2::LEFT_CENTER,
                        &f.file_name().unwrap_or_default().to_string_lossy(),
                        regular(13.0),
                        t.text,
                        q.width() - 70.0 - 60.0 * h,
                    );
                    let x = Rect::from_center_size(
                        pos2(q.right() - 16.0, q.center().y),
                        vec2(24.0, 24.0),
                    );
                    let (rx, hx) = hot(ui, x, ("oter", i));
                    text(
                        &p,
                        x.center(),
                        Align2::CENTER_CENTER,
                        ic::X,
                        icon(14.0),
                        t.dim.lerp_to_gamma(t.text, hx).gamma_multiply(h.max(hx)),
                    );
                    // Le même panneau qu'après un dépôt : alléger, convertir, lire le texte…
                    let acts = Rect::from_min_max(
                        pos2(x.left() - 60.0, q.top() + 4.0),
                        pos2(x.left() - 4.0, q.bottom() - 4.0),
                    );
                    let (ra, ha) = hot(ui, acts, ("agir", i));
                    text(
                        &p,
                        acts.center(),
                        Align2::CENTER_CENTER,
                        "Actions",
                        regular(12.0),
                        t.dim.lerp_to_gamma(t.accent, ha).gamma_multiply(h.max(ha)),
                    );
                    cx.carry(ui, &resp, std::slice::from_ref(f));
                    // Retire seulement de la réserve : le fichier n'est pas touché.
                    if rx.clicked() {
                        cx.s.get().store.stash.retain(|s| s != f);
                        cx.s.save_store();
                    } else if ra.clicked() {
                        crate::shelf::put(cx.s, &mut cx.s.get(), vec![f.clone()], None);
                        cx.ask(Ask::Open(Open::Shelf))
                    } else if resp.clicked() {
                        cx.s.act(Action::Open(f.clone()))
                    } else if resp.secondary_clicked() {
                        cx.s.act(Action::Reveal(f.clone()))
                    }
                }
            });
        let tw = (b.width() - 24.0) / 4.0;
        let tools: [(&str, &str, char); 4] = if cfg!(target_os = "linux") {
            [
                (ic::EYEDROPPER, "Pipette", 'G'),
                (ic::CAMERA, "Capture", 'I'),
                (ic::ARROW_LINE_UP, "Garder devant", 'H'),
                (ic::CLIPBOARD_TEXT, "Presse-papiers", 'V'),
            ]
        } else {
            [
                (ic::CALCULATOR, "Calculatrice", 'C'),
                (ic::CAMERA, "Capture", 'I'),
                (ic::NOTE_PENCIL, "Notes", 'N'),
                (ic::CLIPBOARD_TEXT, "Presse-papiers", 'V'),
            ]
        };
        for (i, (g, name, k)) in tools.into_iter().enumerate() {
            let (mut q, p) = cx.rise(
                ui,
                base,
                Rect::from_min_size(
                    pos2(b.left() + i as f32 * (tw + 8.0), b.top() + 158.0),
                    vec2(tw, 72.0),
                ),
                3 + i,
            );
            let (resp, h) = tap(ui, &mut q, name);
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
            text(
                &p,
                q.center() - vec2(0.0, 10.0),
                Align2::CENTER_CENTER,
                g,
                icon(22.0),
                t.text.lerp_to_gamma(t.accent, h),
            );
            text(
                &p,
                q.center() + vec2(0.0, 17.0),
                Align2::CENTER_CENTER,
                name,
                regular(12.0),
                t.dim,
            );
            if resp.clicked() {
                cx.key(k)
            }
        }
        // Le téléphone, qu'il soit déjà à portée ou pas encore relié.
        let row = Rect::from_min_size(
            pos2(b.left(), b.top() + 238.0),
            vec2(b.width(), PHONE - 8.0),
        );
        hrule(&p, row.x_range(), row.top() - 1.0, &t);
        let (mut q, p) = cx.rise(ui, base, row.with_min_y(row.top() + 8.0), 7);
        let near =
            cx.v.share
                .peers
                .iter()
                .find(|x| x.kind == crate::share::Kind::Phone);
        let (say, sub, go) = match near {
            Some(x) => (
                x.name.clone(),
                "À portée. Glisse un fichier sur l'encoche pour l'envoyer.",
                "Ouvrir",
            ),
            None => (
                "Connecter mon iPhone ou Android".into(),
                "Photos, fichiers et liens par le Wi-Fi, sans câble ni compte.",
                "Connecter",
            ),
        };
        let (resp, h) = tap(ui, &mut q, "téléphone");
        rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
        text(
            &p,
            pos2(q.left() + 24.0, q.center().y),
            Align2::CENTER_CENTER,
            ic::DEVICE_MOBILE,
            icon(22.0),
            t.accent,
        );
        for (s, y, f, k) in [
            (say.as_str(), -9.0, semi(13.0), t.text),
            (sub, 9.0, regular(12.0), t.dim),
        ] {
            text_clip(
                &p,
                pos2(q.left() + 48.0, q.center().y + y),
                Align2::LEFT_CENTER,
                s,
                f,
                k,
                q.width() - 160.0,
            );
        }
        text(
            &p,
            pos2(q.right() - 16.0, q.center().y),
            Align2::RIGHT_CENTER,
            go,
            semi(13.0),
            t.accent,
        );
        if resp.clicked() {
            phone::pair(cx)
        }
    }
    fn notifs(ui: &mut Ui, b: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        if cx.v.notifs.is_empty() {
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
                if cx.v.quiet {
                    "Le silence est activé : rien ne s'affiche ici"
                } else {
                    "Aucune notification"
                },
                regular(13.0),
                t.dim,
            );
            let q = Rect::from_center_size(b.center() + vec2(0.0, 52.0), vec2(168.0, 32.0));
            if cx.v.quiet && cx.chip(ui, q, "Couper le silence", "notifs-silence") {
                cx.s.get().quiet = false;
                cx.s.act(Action::Quiet(false))
            }
            return;
        }
        let base = ui.opacity();
        let all = cx.v.notifs.clone();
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
                        if n.code.is_some() { ic::KEY } else { ic::BELL },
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
                    text_clip(
                        &p,
                        pos2(a.right() + 8.0, q.center().y),
                        Align2::LEFT_CENTER,
                        if cx.v.veil { "" } else { &n.body },
                        regular(13.0),
                        t.dim,
                        q.right() - 66.0 - a.right(),
                    );
                    // L'heure laisse place à la croix au survol.
                    text(
                        &p,
                        pos2(q.right() - 16.0, q.center().y),
                        Align2::RIGHT_CENTER,
                        n.at.format("%H:%M"),
                        regular(12.0),
                        t.dim.gamma_multiply(1.0 - h),
                    );
                    let x = Rect::from_center_size(
                        pos2(q.right() - 24.0, q.center().y),
                        Vec2::splat(28.0),
                    );
                    let (rx, hx) = hot(ui, x, ("notif x", i));
                    text(
                        &p,
                        x.center(),
                        Align2::CENTER_CENTER,
                        ic::X,
                        icon(14.0),
                        t.text.gamma_multiply(h.max(hx)),
                    );
                    if rx.clicked() {
                        let old = {
                            let mut d = cx.s.get();
                            let old = d.notifs.clone();
                            d.notifs.retain(|m| m.at != n.at || m.title != n.title);
                            old
                        };
                        cx.s.offer("Notification effacée", Back::Notifs(old));
                        cx.wave = (cx.now, vec2(0.0, 10.0))
                    } else if resp.clicked() {
                        cx.s.act(match &n.code {
                            Some(c) => Action::Secret(crate::vault::Hush::new(c.clone())),
                            None => Action::Copy(n.body.clone()),
                        });
                        cx.s.toast(if n.code.is_some() {
                            "Code copié"
                        } else {
                            "Message copié"
                        })
                    }
                }
            });
        if cx.chip(
            ui,
            Rect::from_min_max(pos2(b.right() - 120.0, b.bottom() - 32.0), b.max),
            "Tout effacer",
            "vider",
        ) {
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
    /// Réseau, son et le reste, sans quitter l'encoche.
    fn controls(ui: &mut Ui, b: Rect, cx: &mut Cx) {
        let t = cx.t;
        // Les icônes de notification viennent ici quand elles n'ont plus de barre.
        let tray = cx.v.cfg.status_in_pill() && !cx.tray_items().is_empty();
        let (th, sh, ch, gap) = if tray {
            (50.0, 34.0, 30.0, 6.0)
        } else {
            (60.0, 40.0, 34.0, 8.0)
        };
        quick::tiles(ui, b.min, b.width(), 3, th, cx);
        let mut y = b.top() + 2.0 * th + 8.0 + gap;
        let half = (b.width() - 8.0) / 2.0;
        let light = cx.v.st.brightness;
        quick::volume_row(
            ui,
            Rect::from_min_size(
                pos2(b.left(), y),
                vec2(if light.is_some() { half } else { b.width() }, sh),
            ),
            cx,
        );
        if let Some(l) = light
            && let Some(v) = slider(
                ui,
                Rect::from_min_size(pos2(b.left() + half + 8.0, y), vec2(half, sh)),
                l,
                ic::SUN,
                &t,
                "lum",
            )
        {
            cx.s.get().status.brightness = Some(v);
            cx.s.act(Action::Brightness(v))
        }
        y += sh + gap;
        let names = [
            "Son par appli",
            "Widget Studio",
            "Capture",
            "Verrouiller",
            if cfg!(target_os = "linux") {
                "Éteindre…"
            } else {
                "Veille"
            },
        ];
        let cw = (b.width() - 32.0) / 5.0;
        for (i, n) in names.into_iter().enumerate() {
            if !cx.chip(
                ui,
                Rect::from_min_size(pos2(b.left() + i as f32 * (cw + 8.0), y), vec2(cw, ch)),
                n,
                n,
            ) {
                continue;
            }
            match i {
                0 => cx.go(Open::Sound),
                1 => cx.go(Open::Studio),
                2 => cx.key('I'),
                3 => cx.key('L'),
                _ => {
                    cx.go(Open::None);
                    cx.s.act(if cfg!(target_os = "linux") {
                        Action::Power("promptAll")
                    } else {
                        Action::Suspend
                    })
                }
            }
        }
        let mut fy = y + ch + 8.0;
        if tray {
            let tr = Rect::from_min_size(pos2(b.left() - 6.0, fy), vec2(b.width() + 12.0, 26.0));
            tray::icons(ui, tr, cx);
            fy += 28.0;
        }
        let p = ui.painter().clone();
        hrule(&p, b.x_range(), fy, &t);
        let foot_y = fy + 8.0;
        let btn_h = (b.bottom() - foot_y).clamp(28.0, 34.0);
        // Réglages à gauche, Quitter Lucarne bien lisible à droite (distinct de Éteindre le PC).
        let mut reg_r = Rect::from_min_size(pos2(b.left(), foot_y), vec2(140.0, btn_h));
        let (r_reg, h_reg) = tap(ui, &mut reg_r, "hub-reglages");
        rr(&p, reg_r, R_CTRL, t.raised.lerp_to_gamma(t.line, h_reg));
        text(
            &p,
            pos2(reg_r.left() + 18.0, reg_r.center().y),
            Align2::CENTER_CENTER,
            ic::GEAR_SIX,
            icon(14.0),
            t.accent,
        );
        text(
            &p,
            pos2(reg_r.left() + 34.0, reg_r.center().y),
            Align2::LEFT_CENTER,
            "Réglages",
            semi(12.0),
            t.text,
        );
        if r_reg.clicked() {
            cx.go(Open::Prefs);
        }
        let mut quit_r = Rect::from_min_size(pos2(b.right() - 168.0, foot_y), vec2(168.0, btn_h));
        let (r_quit, h_quit) = tap(ui, &mut quit_r, "hub-quitter");
        rr(
            &p,
            quit_r,
            R_CTRL,
            t.warn.gamma_multiply(0.10 + 0.16 * h_quit),
        );
        text(
            &p,
            pos2(quit_r.left() + 18.0, quit_r.center().y),
            Align2::CENTER_CENTER,
            ic::SIGN_OUT,
            icon(14.0),
            t.warn,
        );
        text(
            &p,
            pos2(quit_r.left() + 36.0, quit_r.center().y),
            Align2::LEFT_CENTER,
            "Quitter Lucarne",
            semi(12.0),
            t.warn.lerp_to_gamma(t.text, 0.2 * (1.0 - h_quit)),
        );
        if r_quit.clicked() {
            cx.go(Open::None);
            cx.s.update(|d| {
                d.cmds.push(Cmd::Quit);
                true
            });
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
    let mid = r.left() + r.width() * 0.44;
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
    let up = if m.artist.is_empty() { 0.0 } else { 9.0 };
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
        &m.artist,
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
        let s = seek(ui, bar, pos, len, hue, &t, "position journee");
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
    } else {
        let mid_bar = (mid + bx) * 0.5;
        live_badge(&p, pos2(mid_bar, y), Align2::CENTER_CENTER, &t);
    }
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
            cx.peek.hover = Some((
                "timer-strip-wheel".into(),
                "Molette : ±1 min".into(),
                dial_r.center().x,
            ));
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
            hms(left.ceil() as i64),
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
            cx.s.save_store()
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
    cx.s.save_store();
}
