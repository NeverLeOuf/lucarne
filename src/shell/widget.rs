//! Les widgets : chacun dans son verre, d'un côté ou de l'autre de l'encoche. Un widget qui tombe laisse un signe à sa place, et les
//! autres continuent. Hors de l'écran, aucun n'est dessiné ni mesuré.
use super::*;
use crate::{agents::Quota, config::Side};
use std::collections::HashMap;

/// Un widget tombé, et quand le redessiner.
struct Fall {
    falls: Retry,
    back: f64,
}
/// Largeur d'un widget réduit à son icône.
const BARE: f32 = 40.0;

/// Les widgets d'un côté.
#[derive(Default)]
pub(super) struct Deck {
    all: Vec<Module>,
    pub shown: Vec<(Module, f32)>,
    pub lost: Vec<Module>, // posés, mais sans place
    fell: HashMap<Module, Fall>,
    pub spots: Vec<(Module, Rect)>, // où ils sont à cette image
}
impl Deck {
    /// Ce que chacun voudrait. Mesurer peut aussi tomber.
    pub fn want(&mut self, p: &Painter, cx: &Look, side: Side) -> Vec<(f32, f32)> {
        let list = cx.v.cfg.studio.side(side);
        self.fell.retain(|m, _| list.contains(m));
        self.all = list.clone();
        list.iter()
            .map(|m| {
                let bare = (BARE, BARE);
                if self.out(*m, cx.now) {
                    return bare;
                }
                guard::catch(|| wide(*m, p, cx)).unwrap_or_else(|| {
                    self.fall(p.ctx(), *m, cx.now);
                    bare
                })
            })
            .collect()
    }
    pub fn got(&mut self, kept: &[f32]) {
        let (shown, lost): (Vec<_>, Vec<_>) = self
            .all
            .drain(..)
            .zip(kept.iter().copied().chain(std::iter::repeat(0.0)))
            .partition(|x| x.1 > 0.0);
        self.shown = shown;
        self.lost = lost.into_iter().map(|x| x.0).collect();
    }
    pub fn width(&self) -> f32 {
        self.shown.iter().map(|x| x.1).sum::<f32>()
            + self.shown.len().saturating_sub(1) as f32 * place::SPLIT
    }
    fn out(&self, m: Module, now: f64) -> bool {
        self.fell.get(&m).is_some_and(|f| now < f.back)
    }
    #[cfg(test)]
    pub fn down(&self, m: Module) -> bool {
        self.fell.contains_key(&m)
    }
    fn fall(&mut self, ctx: &Context, m: Module, now: f64) {
        let f = self.fell.entry(m).or_insert(Fall {
            falls: Retry::new(),
            back: 0.0,
        });
        let wait = f.falls.fell();
        // Trois fois de suite : il se tait jusqu'à ce qu'on le repose.
        f.back = if f.falls.fails() < 3 {
            now + wait.as_secs_f64()
        } else {
            f64::INFINITY
        };
        ctx.request_repaint_after(wait);
    }
    /// Leurs places à partir de `x`. Quand l'ordre change, chacun glisse jusqu'à la sienne.
    pub fn lay(&mut self, ctx: &Context, x: f32, r: Rect) {
        let was = std::mem::take(&mut self.spots);
        let mut at = x - r.left();
        for (m, w) in &self.shown {
            let new = !was.iter().any(|s| s.0 == *m);
            let left = glide(
                ctx,
                Id::unique(("place du widget", *m)),
                at,
                if new { 0.0 } else { 0.24 },
            );
            let q = Rect::from_min_size(pos2(r.left() + left, r.top()), vec2(*w, r.height()));
            self.spots.push((*m, q));
            at += w + place::SPLIT;
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, slot: Slot) {
        let edit = cx.open == Open::Studio;
        for (m, q) in self.spots.clone() {
            let held = edit && dragged(ui.ctx()) == Some(m);
            let mut u = ui.new_child(UiBuilder::new().max_rect(q).id_salt(("widget", m)));
            u.set_clip_rect(ui.clip_rect().intersect(cx.reach(q, slot)));
            if edit {
                u.disable()
            }
            u.set_opacity(
                ui.opacity() * fade(ui.ctx(), Id::unique(("tenu", m)), !held, 0.12).max(0.35),
            );
            if self.out(m, cx.now) || guard::catch(|| paint(m, &mut u, q, cx, slot)).is_none() {
                if !self.out(m, cx.now) {
                    self.fall(ui.ctx(), m, cx.now)
                }
                broken(ui, q, m, cx)
            }
            if edit {
                handle(ui, q, m, cx)
            } else if ui.rect_contains_pointer(q) && ui.input(|i| i.pointer.secondary_clicked()) {
                cx.peek.dismiss();
                cx.toggle(Open::Studio)
            }
        }
        if edit {
            let at: Vec<(Module, f32)> = self.spots.iter().map(|s| (s.0, s.1.center().x)).collect();
            ui.data_mut(|d| d.insert_temp(spots_id(slot), at));
        }
    }
}
/// Où sont les widgets de la vraie barre, pour le tiroir.
pub(super) fn spots_id(s: Slot) -> Id {
    Id::unique(("widgets posés", s))
}
fn drag_id() -> Id {
    Id::unique("widget tenu")
}
/// Le widget qu'on tient, qu'il vienne du tiroir ou de la barre.
pub(super) fn dragged(ctx: &Context) -> Option<Module> {
    ctx.data(|d| d.get_temp::<Option<Module>>(drag_id()))
        .flatten()
}
pub(super) fn drag(ctx: &Context, m: Option<Module>) {
    ctx.data_mut(|d| d.insert_temp(drag_id(), m));
}
/// Pendant la personnalisation, la barre se laisse faire : on prend un widget, ou on le retire d'un clic sur sa croix.
fn handle(ui: &Ui, q: Rect, m: Module, cx: &mut Cx) {
    let t = cx.t;
    let resp = ui.interact(q, ui.scope_id().with(("prise", m)), Sense::click_and_drag());
    if resp.drag_started() {
        drag(ui.ctx(), Some(m))
    }
    if dragged(ui.ctx()).is_some() {
        return;
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab)
    }
    let c = Rect::from_center_size(pos2(q.right() - 16.0, q.center().y), Vec2::splat(24.0));
    let (x, h) = hot(ui, c, ("retirer", m));
    let k = fade(
        ui.ctx(),
        resp.id.with("croix"),
        resp.hovered() || x.hovered(),
        0.12,
    );
    let p = ui.painter();
    rr(
        p,
        c,
        FULL,
        t.surface.lerp_to_gamma(t.raised, h).gamma_multiply(k),
    );
    text(
        p,
        c.center(),
        Align2::CENTER_CENTER,
        ic::X,
        icon(12.0),
        t.text.gamma_multiply(k),
    );
    if x.clicked() {
        cx.s.set(|c| c.studio.remove(m))
    }
}
fn broken(ui: &Ui, q: Rect, m: Module, cx: &mut Cx) {
    text(
        ui.painter(),
        q.center(),
        Align2::CENTER_CENTER,
        ic::INFO,
        icon(18.0),
        cx.t.dim,
    );
    if ui.rect_contains_pointer(q) {
        cx.peek.hover = Some((
            format!("widget {m:?}"),
            format!("{}\nCe widget a eu un souci, il va revenir", m.title()),
            q.center().x,
        ))
    }
}

// ---------- ce que chacun montre ----------
/// Le même dessin sert dans la barre et dans le tiroir.
pub(super) fn paint(m: Module, ui: &mut Ui, q: Rect, cx: &mut Cx, slot: Slot) {
    #[cfg(test)]
    guard::trap::here(&format!("widget {m:?}"));
    match m {
        Module::Media => media(ui, q, cx),
        Module::Perf => perf(ui, q, cx, slot),
        Module::Weather => weather(ui, q, cx),
        Module::Ai => ai(ui, q, cx),
        Module::ScreenTime => screen(ui, q, cx, slot),
        Module::Controls => {
            let mut x = q.left() + 8.0;
            let day = !tight(m, ui.painter(), q, cx);
            for (i, z) in status::controls(ui.painter(), cx, day)
                .into_iter()
                .enumerate()
            {
                let r = Rect::from_min_size(pos2(x, q.top()), vec2(z.w, q.height()));
                x += z.w;
                status::zone(ui, r, i, z, cx, slot);
            }
        }
    }
}
/// Il n'a pas eu toute sa place : il montre l'essentiel, le reste se lit au survol.
fn tight(m: Module, p: &Painter, q: Rect, cx: &Look) -> bool {
    q.width() + 0.5 < wide(m, p, cx).0
}
/// Sa largeur, au large et serré ; les chiffres y comptent tous pareil, rien ne danse.
pub(super) fn wide(m: Module, p: &Painter, cx: &Look) -> (f32, f32) {
    let zeros = |s: &str| s.replace(|c: char| c.is_ascii_digit(), "0");
    let say = |s: &str| width(p, &zeros(s), semi(12.0));
    let one = |w: f32| (w, w);
    match m {
        Module::Media => match song(cx) {
            Some(s) => {
                let bare = 8.0 + 24.0 + 4.0 + 56.0 + 4.0;
                (bare + 8.0 + width(p, s, semi(12.0)).min(SONG), bare)
            }
            None => one(BARE),
        },
        Module::Perf => {
            let v: Vec<f32> = gauges(cx).iter().map(|g| gauge_w(p, g) + 12.0).collect();
            (
                12.0 + v.iter().sum::<f32>(),
                12.0 + v.iter().take(FEW).sum::<f32>(),
            )
        }
        Module::Weather => {
            let (now, next) = sky_words(cx);
            let hour = next.as_ref().map_or(0.0, |(h, _)| say(h));
            let next = next.map_or(0.0, |(_, s)| {
                hour + 4.0 + width(p, &s, regular(12.0)).min(EVENT)
            });
            let now = now.map_or(0.0, |(_, s)| 24.0 + say(&s));
            match (now > 0.0, next > 0.0) {
                (false, false) => one(12.0 + 24.0 + width(p, FREE, regular(12.0)) + 12.0),
                (true, true) => (12.0 + now + 12.0 + next + 12.0, 12.0 + now + 12.0),
                (true, false) => one(12.0 + now + 12.0),
                (false, true) => (12.0 + 24.0 + next + 12.0, 12.0 + 24.0 + hour + 12.0),
            }
        }
        Module::Ai => {
            let q = quotas(cx);
            if q.is_empty() {
                return one(12.0
                    + 24.0
                    + width(p, &agent_words(cx).0, semi(12.0)).min(140.0)
                    + 12.0);
            }
            let w = |q: &Quota| ring_w(p, short(&q.who), q.used) + 12.0;
            (
                12.0 + q.iter().map(|q| w(q)).sum::<f32>(),
                12.0 + worst(&q).map_or(0.0, w),
            )
        }
        Module::ScreenTime => one(12.0 + 24.0 + say(&spent(cx.v.day.total())) + 12.0),
        Module::Controls => {
            let w = |day| {
                16.0 + status::controls(p, cx, day)
                    .iter()
                    .map(|z| z.w)
                    .sum::<f32>()
            };
            (w(true), w(false))
        }
    }
}
/// Ce qu'il montre en ce moment, en une phrase : au survol, et dans le tiroir.
pub(super) fn tell(m: Module, cx: &Look) -> String {
    match m {
        Module::Media => match &cx.v.media {
            Some(s) if !s.artist.is_empty() => format!("{} · {}", s.title, s.artist),
            Some(s) if !s.title.is_empty() => s.title.clone(),
            _ => "Rien en lecture".into(),
        },
        Module::Perf => {
            let v = gauges(cx);
            if v.is_empty() {
                return "Première mesure en cours".into();
            }
            v.iter()
                .map(|g| format!("{} {:.0} %", g.name, g.at * 100.0))
                .collect::<Vec<_>>()
                .join(" · ")
        }
        Module::Weather => match (sky_words(cx), &cx.v.weather) {
            ((_, Some((h, s))), _) => format!("{h} {s}"),
            (_, Some(w)) => format!("{}, {}", w.place, sky(w.code, w.day).1.to_lowercase()),
            _ => "Aucun rendez-vous prévu".into(),
        },
        Module::Ai => match quotas(cx).first() {
            Some(_) => quotas(cx)
                .iter()
                .map(|q| agents::left(q))
                .collect::<Vec<_>>()
                .join(" · "),
            None => agent_words(cx).1,
        },
        Module::ScreenTime => match cx.v.day.kinds().first() {
            Some((k, s, _)) => format!("Surtout {} : {}", k.title(), spent(*s)),
            None if cx.v.cfg.studio.has(m) => "Le compte vient de commencer".into(),
            None => "Compté sur ton PC seulement, une fois posé".into(),
        },
        Module::Controls => "Chacun ouvre son panneau".into(),
    }
}
fn hint(cx: &mut Cx, m: Module, q: Rect) {
    let what = tell(m, cx);
    cx.peek.hover = Some((
        format!("widget {m:?}"),
        format!("{what}\nClic : ouvrir · Clic droit : personnaliser"),
        q.center().x,
    ))
}
/// Le verre entier, cliquable.
fn base(ui: &Ui, q: Rect, m: Module, cx: &mut Cx) -> Response {
    let (resp, h) = hot(ui, q, ("fond", m));
    rr(
        ui.painter(),
        q.shrink(4.0),
        FULL,
        cx.t.raised.gamma_multiply(h),
    );
    if resp.hovered() {
        hint(cx, m, q)
    }
    if resp.clicked() {
        glow(ui, &resp, q.shrink(4.0), 14.0);
        cx.peek.dismiss()
    }
    resp
}

/// Un titre s'arrête là : la pochette et les boutons comptent plus.
const SONG: f32 = 120.0;
fn song<'a>(cx: &Look<'a>) -> Option<&'a str> {
    let v: &'a View = cx.v;
    v.media
        .as_ref()
        .map(|m| m.title.as_str())
        .filter(|t| !t.is_empty())
}
fn media(ui: &mut Ui, q: Rect, cx: &mut Cx) {
    let t = cx.t;
    let (y, p) = (q.center().y, ui.painter().clone());
    if base(ui, q, Module::Media, cx).clicked() {
        cx.toggle(Open::Music)
    }
    let Some(s) = song(cx).map(String::from) else {
        text(
            &p,
            q.center(),
            Align2::CENTER_CENTER,
            ic::MUSIC_NOTES,
            icon(18.0),
            t.dim,
        );
        return;
    };
    let (art, on) =
        cx.v.media
            .as_ref()
            .map(|m| (m.art.clone(), m.playing))
            .unwrap_or_default();
    let c = Rect::from_min_size(pos2(q.left() + 8.0, y - 12.0), Vec2::splat(24.0));
    if let Some(x) = cx.img.get(&art, 256) {
        cover(&p, c, R_CTRL, &x, 1.0)
    } else {
        rr(&p, c, R_CTRL, t.raised);
        text(
            &p,
            c.center(),
            Align2::CENTER_CENTER,
            ic::MUSIC_NOTE,
            icon_fill(14.0),
            t.accent,
        );
    }
    let x = c.right() + 8.0;
    if !tight(Module::Media, &p, q, cx) {
        text_clip(
            &p,
            pos2(x, y),
            Align2::LEFT_CENTER,
            &s,
            semi(12.0),
            if on { t.text } else { t.dim },
            q.right() - 64.0 - x + 1.0,
        );
    }
    for (dx, g, id, tip) in [
        (
            46.0,
            if on { ic::PAUSE } else { ic::PLAY },
            "PlayPause",
            if on { "Mettre en pause" } else { "Lire" },
        ),
        (18.0, ic::SKIP_FORWARD, "Next", "Titre suivant"),
    ] {
        let at = pos2(q.right() - dx, y);
        let b = icon_btn(ui, at, 14.0, g, &t, id);
        if b.hovered() {
            cx.peek.hover = Some((format!("musique {id}"), tip.into(), at.x))
        }
        if b.clicked() {
            cx.s.act(Action::Media(id))
        }
    }
}

struct Gauge {
    name: &'static str,
    short: &'static str,
    at: f32,
}
impl Gauge {
    fn high(&self) -> bool {
        self.at > 0.88
    }
}
/// Les chiffres sous les anneaux du tiroir, qui portent déjà leurs noms.
pub(super) fn figures(cx: &Look) -> String {
    let v: Vec<_> = gauges(cx)
        .iter()
        .map(|g| format!("{:.0} %", g.at * 100.0))
        .collect();
    match v.split_last() {
        Some((z, a)) if !a.is_empty() => format!("{} et {z} en ce moment", a.join(", ")),
        Some((z, _)) => format!("{z} en ce moment"),
        None => "Première mesure en cours".into(),
    }
}
/// À l'étroit, le processeur et la mémoire suffisent.
const FEW: usize = 2;
fn gauges(cx: &Look) -> Vec<Gauge> {
    let g = |name, short, at: Option<f32>| {
        Some(Gauge {
            name,
            short,
            at: at?.clamp(0.0, 1.0),
        })
    };
    [
        g("Processeur", "CPU", cx.v.cpu.last().copied()),
        g("Mémoire", "RAM", cx.v.ram.last().copied()),
        g("Carte graphique", "GPU", cx.v.gpu),
    ]
    .into_iter()
    .flatten()
    .collect()
}
/// Un anneau, son mot, et son chiffre seulement quand il devient un souci.
fn ring_w(p: &Painter, word: &str, used: f32) -> f32 {
    16.0 + 8.0
        + width(p, word, semi(12.0))
        + if used >= Quota::HIGH {
            4.0 + width(p, "00 %", regular(12.0))
        } else {
            0.0
        }
}
fn gauge_w(p: &Painter, g: &Gauge) -> f32 {
    ring_w(p, g.short, if g.high() { 100.0 } else { 0.0 })
}
fn dial(p: &Painter, o: Pos2, word: &str, at: f32, high: bool, c: Color32, t: &Theme) -> f32 {
    let (x, y) = (o.x, o.y);
    ring(p, pos2(x + 8.0, y), 7.0, at, 2.5, c, t.raised);
    let r = text(
        p,
        pos2(x + 24.0, y),
        Align2::LEFT_CENTER,
        word,
        semi(12.0),
        t.text,
    );
    if !high {
        return r.right();
    }
    text(
        p,
        pos2(r.right() + 4.0, y),
        Align2::LEFT_CENTER,
        format!("{:.0} %", at * 100.0),
        regular(12.0),
        t.warn,
    );
    r.right() + 4.0 + width(p, "00 %", regular(12.0))
}
fn perf(ui: &mut Ui, q: Rect, cx: &mut Cx, slot: Slot) {
    if base(ui, q, Module::Perf, cx).clicked() {
        cx.ask(Ask::Under(Open::Monitor, slot, q.center().x))
    }
    let (t, mut x) = (cx.t, q.left() + 12.0);
    let n = if tight(Module::Perf, ui.painter(), q, cx) {
        FEW
    } else {
        usize::MAX
    };
    for g in gauges(cx).into_iter().take(n) {
        let c = if g.high() { t.warn } else { t.fill };
        let at = glide(ui.ctx(), ui.scope_id().with(("jauge", g.short)), g.at, 0.3);
        x = dial(
            ui.painter(),
            pos2(x, q.center().y),
            g.short,
            at,
            g.high(),
            c,
            &t,
        ) + 12.0
    }
}

const FREE: &str = "Rien de prévu";
/// Un rendez-vous s'arrête là.
const EVENT: f32 = 96.0;
/// Le temps qu'il fait, et le prochain rendez-vous d'ici demain soir.
type Sky = (Option<(&'static str, String)>, Option<(String, String)>);
fn sky_words(cx: &Look) -> Sky {
    let now =
        cx.v.weather
            .as_ref()
            .map(|w| (sky(w.code, w.day).0, format!("{:.0}°", w.temp)));
    let next = cx
        .v
        .events
        .iter()
        .filter(|e| !e.all_day && e.at > cx.clock && e.at - cx.clock < chrono::Duration::hours(36))
        .min_by_key(|e| e.at)
        .map(|e| {
            let h = e.at.format("%H:%M");
            let day = if e.at.date_naive() == cx.clock.date_naive() {
                h.to_string()
            } else {
                format!("Demain {h}")
            };
            (day, e.title.clone())
        });
    (now, next)
}
fn weather(ui: &mut Ui, q: Rect, cx: &mut Cx) {
    if base(ui, q, Module::Weather, cx).clicked() {
        cx.toggle(Open::Calendar)
    }
    let (t, y, mut x) = (cx.t, q.center().y, q.left() + 12.0);
    let p = ui.painter();
    let (now, mut next) = sky_words(cx);
    if tight(Module::Weather, p, q, cx) {
        next = next.filter(|_| now.is_none()).map(|n| (n.0, String::new()))
    }
    let glyph = |x: f32, g: &str| {
        text(
            p,
            pos2(x + 8.0, y),
            Align2::CENTER_CENTER,
            g,
            icon(18.0),
            t.accent,
        );
    };
    if let Some((g, s)) = &now {
        glyph(x, g);
        x = text(
            p,
            pos2(x + 24.0, y),
            Align2::LEFT_CENTER,
            s,
            semi(12.0),
            t.text,
        )
        .right()
            + 12.0
    }
    if now.is_none() || next.is_some() {
        if now.is_none() {
            glyph(x, ic::CALENDAR_BLANK);
            x += 24.0
        }
        match &next {
            Some((h, s)) => {
                let a = text(p, pos2(x, y), Align2::LEFT_CENTER, h, semi(12.0), t.text);
                text_clip(
                    p,
                    pos2(a.right() + 4.0, y),
                    Align2::LEFT_CENTER,
                    s,
                    regular(12.0),
                    t.dim,
                    q.right() - 11.0 - a.right() - 4.0,
                );
            }
            None => {
                text(
                    p,
                    pos2(x, y),
                    Align2::LEFT_CENTER,
                    FREE,
                    regular(12.0),
                    t.dim,
                );
            }
        }
    }
}

/// Le quota le plus entamé de chaque assistant, trois au plus.
fn quotas<'a>(cx: &Look<'a>) -> Vec<&'a Quota> {
    let v: &'a View = cx.v;
    let mut all: Vec<&Quota> = v
        .agents
        .quotas
        .iter()
        .filter(|q| q.alive(cx.clock))
        .collect();
    all.sort_by(|a, b| b.used.total_cmp(&a.used));
    let mut kept: Vec<&Quota> = vec![];
    for q in all {
        if kept.len() < 3 && !kept.iter().any(|k| k.who == q.who) {
            kept.push(q)
        }
    }
    // Toujours dans le même ordre : ils ne changent pas de place en se consommant.
    kept.sort_by(|a, b| a.who.cmp(&b.who));
    kept
}
fn worst<'a>(all: &[&'a Quota]) -> Option<&'a Quota> {
    all.iter().copied().max_by(|a, b| a.used.total_cmp(&b.used))
}
fn short(who: &str) -> &str {
    who.split(' ').next().unwrap_or(who)
}
/// Sans quota connu : qui travaille, et sinon ce qu'il reste à faire.
fn agent_words(cx: &Look) -> (String, String) {
    match agents::brief(cx.v, cx.clock) {
        Some((_, short, detail, _)) => (short, detail),
        None => ("Aucun agent".into(), "À brancher dans les réglages".into()),
    }
}
fn ai(ui: &mut Ui, q: Rect, cx: &mut Cx) {
    if base(ui, q, Module::Ai, cx).clicked() {
        cx.toggle(Open::Agents)
    }
    let (t, y, mut x) = (cx.t, q.center().y, q.left() + 12.0);
    let (p, mut all) = (ui.painter(), quotas(cx));
    if tight(Module::Ai, p, q, cx) {
        all = worst(&all).into_iter().collect()
    }
    if all.is_empty() {
        text(
            p,
            pos2(x + 8.0, y),
            Align2::CENTER_CENTER,
            ic::SPARKLE,
            icon(18.0),
            t.accent,
        );
        text_clip(
            p,
            pos2(x + 24.0, y),
            Align2::LEFT_CENTER,
            &agent_words(cx).0,
            semi(12.0),
            t.text,
            141.0,
        );
    }
    for a in all {
        let high = a.used >= Quota::HIGH;
        x = dial(
            p,
            pos2(x, y),
            short(&a.who),
            a.used / 100.0,
            high,
            agents::heat(a, &t),
            &t,
        ) + 12.0
    }
}

/// « 2 h 05 », « 12 min ».
pub(super) fn spent(secs: u32) -> String {
    let m = secs / 60;
    if m < 60 {
        format!("{m} min")
    } else {
        format!("{} h {:02}", m / 60, m % 60)
    }
}
fn screen(ui: &mut Ui, q: Rect, cx: &mut Cx, slot: Slot) {
    if base(ui, q, Module::ScreenTime, cx).clicked() {
        cx.ask(Ask::Under(Open::Screen, slot, q.center().x))
    }
    let (t, y, x) = (cx.t, q.center().y, q.left() + 12.0);
    let p = ui.painter();
    text(
        p,
        pos2(x + 8.0, y),
        Align2::CENTER_CENTER,
        ic::HOURGLASS,
        icon(18.0),
        t.accent,
    );
    text(
        p,
        pos2(x + 24.0, y),
        Align2::LEFT_CENTER,
        spent(cx.v.day.total()),
        semi(12.0),
        t.text,
    );
}

// ---------- panneau du temps d'écran ----------
#[derive(Default)]
pub(super) struct Screen;
const ROW: f32 = 48.0;
impl Panel for Screen {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(
            320.0,
            72.0 + cx.v.day.kinds().len().max(1) as f32 * ROW + 48.0,
        )
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let day = cx.v.day.clone();
        let (l, w, base) = (r.left() + 16.0, r.width() - 32.0, ui.opacity());
        let p = ui.painter().clone();
        text(
            &p,
            pos2(l, r.top() + 32.0),
            Align2::LEFT_CENTER,
            "Aujourd'hui",
            semi(15.0),
            t.text,
        );
        text(
            &p,
            pos2(l + w, r.top() + 32.0),
            Align2::RIGHT_CENTER,
            spent(day.total()),
            display(20.0),
            t.text,
        );
        let all = day.kinds();
        let y = r.top() + 72.0;
        if all.is_empty() {
            text(
                &p,
                pos2(l, y + 8.0),
                Align2::LEFT_CENTER,
                "Reviens dans quelques minutes : le compte commence.",
                regular(12.0),
                t.dim,
            );
        }
        let most = all.first().map_or(1, |k| k.1).max(1);
        for (i, (k, secs, top)) in all.into_iter().enumerate() {
            let q = Rect::from_min_size(pos2(l, y + i as f32 * ROW), vec2(w, ROW));
            let (q, p) = cx.rise(ui, base, q, i);
            let a = text(
                &p,
                pos2(l, q.top() + 8.0),
                Align2::LEFT_CENTER,
                k.title(),
                semi(13.0),
                t.text,
            );
            let b = text(
                &p,
                pos2(l + w, q.top() + 8.0),
                Align2::RIGHT_CENTER,
                spent(secs),
                semi(12.0),
                t.text,
            );
            text_clip(
                &p,
                pos2(a.right() + 8.0, q.top() + 8.0),
                Align2::LEFT_CENTER,
                top,
                regular(12.0),
                t.dim,
                b.left() - a.right() - 16.0,
            );
            let bar = Rect::from_min_size(pos2(l, q.top() + 22.0), vec2(w, 4.0));
            rr(&p, bar, FULL, t.raised);
            rr(
                &p,
                bar.with_max_x(l + (w * secs as f32 / most as f32).max(4.0)),
                FULL,
                t.fill,
            );
        }
        ui.set_opacity(base);
        text(
            &p,
            pos2(l, cx.brim - 24.0),
            Align2::LEFT_CENTER,
            "Compté sur ton PC seulement, oublié chaque nuit.",
            regular(12.0),
            t.dim,
        );
    }
}
