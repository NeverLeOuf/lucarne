//! Les agents IA : ce que l'encoche en dit, et le panneau qui les détaille avec leurs quotas et les builds GitHub.
use super::*;
use crate::agents::{Agent, From, News, Phase, Quota, github::Build, show};

/// Ce que l'encoche montre des agents, en un mot.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Say {
    pub phase: Phase,
    pub words: String,
    pub one: Option<String>, // un seul est concerné : un clic mène droit à lui
}
impl Say {
    pub fn beats(&self) -> bool {
        self.phase == Phase::Works
    }
}
/// Une réponse finie ou une question dont la fenêtre a été regardée depuis : plus la peine d'en parler.
#[derive(Default)]
pub(super) struct Seen(Vec<(String, DateTime<Local>)>);
impl Seen {
    fn has(&self, a: &Agent) -> bool {
        self.0.iter().any(|(i, at)| *i == a.id && *at == a.since)
    }
    fn add(&mut self, a: &Agent) {
        if !self.has(a) {
            self.0.retain(|x| x.0 != a.id);
            self.0.push((a.id.clone(), a.since))
        }
    }
    pub fn look(&mut self, v: &View) {
        let list = &v.agents.list;
        self.0.retain(|x| list.iter().any(|a| a.id == x.0));
        for a in list
            .iter()
            .filter(|a| matches!(a.phase, Phase::Waits | Phase::Done))
        {
            if a.window(&v.windows).is_some_and(|w| w.active) {
                self.add(a)
            }
        }
    }
    /// Une question passe avant tout, puis une réponse à lire, puis le travail en cours.
    pub fn say(&self, v: &View) -> Option<Say> {
        let now = Local::now();
        let of = |a: &Agent| match a.phase {
            // Question vue : l'agent a sans doute repris, et ne le dit qu'à la fin de son outil.
            Phase::Waits if self.has(a) => Some(Phase::Works),
            Phase::Done if self.has(a) || now - a.since > chrono::Duration::minutes(10) => None,
            Phase::Rests => None,
            p => Some(p),
        };
        [Phase::Waits, Phase::Done, Phase::Works]
            .into_iter()
            .find_map(|p| {
                let mut l = v.agents.list.iter().filter(|a| of(a) == Some(p));
                let (first, n) = (l.next()?, l.count() + 1);
                let one = n == 1;
                let who = first.short();
                Some(Say {
                    phase: p,
                    words: match (p, one) {
                        (Phase::Waits, true) => format!("{who} t'attend"),
                        (Phase::Waits, _) => format!("{n} agents t'attendent"),
                        (Phase::Done, true) => format!("{who} a fini"),
                        (Phase::Done, _) => format!("{n} agents ont fini"),
                        (_, true) => who.to_owned(),
                        _ => format!("{n} agents"),
                    },
                    one: one.then(|| first.id.clone()),
                })
            })
    }
    /// Mène à ce qui est annoncé : le terminal de l'agent, ou la page du build.
    pub fn go(&mut self, f: &From, cx: &mut Cx) {
        match f {
            From::Web(u) => cx.s.act(Action::Url(u.clone())),
            From::Agent(id) => {
                let v = cx.v;
                let a = v.agents.list.iter().find(|a| a.id == *id);
                if let Some(a) = a {
                    self.add(a)
                }
                if a.is_some_and(|a| show(cx.s, a, &v.windows)) {
                    cx.go(Open::None)
                } else if cx.open == Open::Agents {
                    cx.s.toast("Fenêtre introuvable")
                } else {
                    cx.go(Open::Agents)
                }
            }
        }
    }
}

/// « Codex, reste 3 % ».
pub(super) fn left(q: &Quota) -> String {
    let who = q.who.split(' ').next().unwrap_or_default();
    format!("{who}, reste {:.0} %", (100.0 - q.used).max(0.0))
}
/// Pour le module « Activité IA » : le quota le plus entamé, sinon qui travaille. L'encoche, elle, dit déjà qui attend.
pub(super) fn brief(
    v: &View,
    now: DateTime<Local>,
) -> Option<(&'static str, String, String, bool)> {
    let worst = v
        .agents
        .quotas
        .iter()
        .filter(|q| q.alive(now))
        .max_by(|a, b| a.used.total_cmp(&b.used));
    if let Some(q) = worst {
        let detail = format!("{} · {}", q.who, q.name);
        return Some((ic::SPARKLE, left(q), detail, q.used >= Quota::HIGH));
    }
    let s = Seen::default().say(v)?;
    let detail = match s.phase {
        Phase::Works => "Au travail",
        Phase::Waits => "Une réponse est attendue",
        _ => "Réponse à lire",
    };
    Some((ic::SPARKLE, s.words, detail.into(), s.phase == Phase::Waits))
}

// ---------- pulsation ----------
/// Un battement court, puis rien : la barre dort les trois quarts du temps.
const EVERY: f64 = 3.0;
const BEAT: f64 = 0.8;
fn beating() -> bool {
    pace().kind == Motion::Lively
}
pub(super) fn beat_next(ctx: &Context) {
    if beating() {
        let at = ctx.input(|i| i.time) % EVERY;
        ctx.request_repaint_after_secs(if at < BEAT {
            0.033
        } else {
            (EVERY - at) as f32 + 0.005
        })
    }
}
/// Le point de l'encoche : il bat pendant le travail, il est plein quand on t'attend.
pub(super) fn pulse(p: &Painter, c: Pos2, s: &Say, t: &Theme) {
    match s.phase {
        Phase::Done => {
            text(
                p,
                c,
                Align2::CENTER_CENTER,
                ic::CHECK_CIRCLE,
                icon_fill(18.0),
                t.accent,
            );
        }
        Phase::Waits => {
            p.circle_filled(c, 8.0, t.warn.gamma_multiply(0.25));
            p.circle_filled(c, 4.0, t.warn);
        }
        _ => {
            let at = p.ctx().input(|i| i.time) % EVERY;
            if beating() && at < BEAT {
                let k = (at / BEAT) as f32;
                p.circle_filled(
                    c,
                    4.0 + 5.0 * ease(k),
                    t.fill.gamma_multiply(0.4 * (1.0 - k)),
                );
            }
            p.circle_filled(c, 4.0, t.fill);
        }
    }
}
pub(super) fn glyph(n: &News, t: &Theme) -> (&'static str, Color32) {
    match n.phase {
        Phase::Waits => (ic::BELL, t.warn),
        _ => (ic::CHECK_CIRCLE, t.accent),
    }
}
pub(super) fn heat(q: &Quota, t: &Theme) -> Color32 {
    if q.used >= 95.0 { t.warn } else { t.fill }
}

// ---------- panneau ----------
#[derive(Default)]
pub(super) struct Agents;
const W: f32 = 460.0;
const HEAD: f32 = 56.0;
const LINE: f32 = 48.0;
const TITLE: f32 = 32.0;
const FOOT: f32 = 58.0;
/// Ce qui tient, sur un petit écran comme sur un grand : agents, quotas, builds.
fn counts(cx: &Look) -> [usize; 3] {
    let a = &cx.v.agents;
    let quotas = a.quotas.iter().filter(|q| q.alive(cx.clock)).count();
    let mut n = [a.list.len().min(5), quotas.min(6), a.checks.len().min(6)];
    let room = cx.high - 2.0 * cx.band - BACK - 24.0;
    while height(n, a.trouble.is_some()) > room && n.iter().any(|n| *n > 1) {
        // Le plus long se raccourcit d'abord.
        let i = (0..3).max_by_key(|i| (n[*i], *i)).unwrap_or(2);
        n[i] -= 1
    }
    n
}
fn height(n: [usize; 3], trouble: bool) -> f32 {
    let list = |n: usize| if n > 0 { TITLE + n as f32 * LINE } else { 0.0 };
    let body = n[0].max(1) as f32 * LINE + list(n[1]) + list(n[2]);
    HEAD + body + if trouble { 24.0 } else { 0.0 } + FOOT
}
fn ago(now: DateTime<Local>, at: DateTime<Local>) -> String {
    let m = (now - at).num_minutes().max(0);
    match m {
        0 => "à l'instant".into(),
        1..60 => format!("depuis {m} min"),
        _ => format!("depuis {} h {:02}", m / 60, m % 60),
    }
}
/// « à 16:20 », même passé minuit, ou « mar. 29 à 09:00 » si c'est dans plus d'une demi-journée.
fn when(now: DateTime<Local>, at: DateTime<Local>) -> String {
    let h = at.format("à %H:%M");
    if at - now < chrono::Duration::hours(12) {
        h.to_string()
    } else {
        format!("{} {} {h}", day_short(at.weekday()), at.day())
    }
}
/// Une ligne : signe à gauche, deux lignes de texte, un mot à droite.
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &Ui,
    p: &Painter,
    q: Rect,
    id: (&str, usize),
    name: &str,
    sub: &str,
    end: (&str, Color32),
    t: &Theme,
) -> Response {
    let (resp, h) = hot(ui, q, id);
    rr(p, q, R_CTRL, t.raised.gamma_multiply(0.7 * h));
    let (x, right) = (q.left() + 40.0, q.right() - 12.0);
    let e = text(
        p,
        pos2(right, q.center().y),
        Align2::RIGHT_CENTER,
        end.0,
        semi(12.0),
        end.1,
    );
    let room = e.left() - 12.0 - x;
    text_clip(
        p,
        pos2(x, q.center().y - 9.0),
        Align2::LEFT_CENTER,
        name,
        semi(13.0),
        t.text,
        room,
    );
    text_clip(
        p,
        pos2(x, q.center().y + 9.0),
        Align2::LEFT_CENTER,
        sub,
        regular(12.0),
        t.dim,
        room,
    );
    resp
}
impl Panel for Agents {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(W, height(counts(cx), cx.v.agents.trouble.is_some()))
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, now, a, n) = (cx.t, cx.clock, cx.v.agents.clone(), counts(cx));
        let (l, w, base) = (r.left() + 12.0, r.width() - 24.0, ui.opacity());
        let (mut y, mut i) = (r.top() + HEAD, 0);
        text(
            ui.painter(),
            pos2(l + 8.0, r.top() + 28.0),
            Align2::LEFT_CENTER,
            "Agents IA",
            semi(15.0),
            t.text,
        );
        if a.awake {
            text(
                ui.painter(),
                pos2(r.right() - 20.0, r.top() + 28.0),
                Align2::RIGHT_CENTER,
                "Le PC reste éveillé",
                regular(12.0),
                t.dim,
            );
        }
        if a.list.is_empty() {
            text(
                ui.painter(),
                pos2(l + 8.0, y + LINE / 2.0 - 4.0),
                Align2::LEFT_CENTER,
                "Aucun agent au travail. Branche les tiens dans les réglages.",
                regular(13.0),
                t.dim,
            );
        }
        let mut go = None;
        // Le plus récent en tête.
        for x in a.list.iter().rev().take(n[0]) {
            let q = Rect::from_min_size(pos2(l, y), vec2(w, LINE - 4.0));
            let (q, p) = cx.rise(ui, base, q, i);
            let (state, c) = match x.phase {
                Phase::Works => ("Travaille", t.accent),
                Phase::Waits => ("T'attend", t.warn),
                Phase::Done => ("Terminé", t.dim),
                Phase::Rests => ("Interrompu", t.dim),
            };
            let mark = Say {
                phase: x.phase,
                words: String::new(),
                one: None,
            };
            if x.phase == Phase::Rests {
                p.circle_filled(pos2(q.left() + 20.0, q.center().y), 4.0, t.line);
            } else {
                pulse(&p, pos2(q.left() + 20.0, q.center().y), &mark, &t)
            }
            let name = match x.folder() {
                f if f.is_empty() => x.who.clone(),
                f => format!("{} · {f}", x.who),
            };
            let sub = match x.note.as_str() {
                "" => ago(now, x.since),
                n => format!("{n}, {}", ago(now, x.since)),
            };
            if row(ui, &p, q, ("agent", i), &name, &sub, (state, c), &t).clicked() {
                go = Some(From::Agent(x.id.clone()))
            }
            (y, i) = (y + LINE, i + 1)
        }
        if a.list.is_empty() {
            y += LINE
        }
        if a.list.iter().any(|x| x.phase == Phase::Works) {
            beat_next(ui.ctx())
        }
        ui.set_opacity(base);
        let head = |ui: &Ui, y: &mut f32, s: &str| {
            hrule(
                ui.painter(),
                Rangef::new(l + 8.0, l + w - 8.0),
                *y + 2.0,
                &t,
            );
            title(ui.painter(), pos2(l + 8.0, *y + 19.0), s, &t);
            *y += TITLE
        };
        if n[1] > 0 {
            head(ui, &mut y, "Quotas")
        }
        for x in a.quotas.iter().filter(|q| q.alive(now)).take(n[1]) {
            let q = Rect::from_min_size(pos2(l, y), vec2(w, LINE - 4.0));
            let (q, p) = cx.rise(ui, base, q, i);
            ring(
                &p,
                pos2(q.left() + 20.0, q.center().y),
                8.0,
                x.used / 100.0,
                2.5,
                heat(x, &t),
                t.raised,
            );
            let end = format!("Reste {:.0} %", 100.0 - x.used);
            let back = x
                .resets
                .map_or(String::new(), |r| format!("Se renouvelle {}", when(now, r)));
            let sub = match x.empty_at() {
                Some(e) if e > now => format!("À ce rythme, épuisé {}. {back}", when(now, e)),
                _ => back,
            };
            let c = if x.used >= Quota::HIGH {
                t.warn
            } else {
                t.text
            };
            row(
                ui,
                &p,
                q,
                ("quota", i),
                &format!("{} · {}", x.who, x.name),
                &sub,
                (&end, c),
                &t,
            );
            (y, i) = (y + LINE, i + 1)
        }
        ui.set_opacity(base);
        if n[2] > 0 {
            head(ui, &mut y, "GitHub")
        }
        for x in a.checks.iter().take(n[2]) {
            let q = Rect::from_min_size(pos2(l, y), vec2(w, LINE - 4.0));
            let (q, p) = cx.rise(ui, base, q, i);
            let (g, state, c) = match x.build {
                Build::None => (
                    ic::CIRCLE,
                    if x.draft { "Brouillon" } else { "Ouverte" },
                    t.dim,
                ),
                Build::Runs => (ic::HOURGLASS, "En cours", t.accent),
                Build::Good => (ic::CHECK_CIRCLE, "Réussi", t.dim),
                Build::Bad => (ic::X_CIRCLE, "En échec", t.warn),
                Build::Waits => (ic::BELL, "Ton accord", t.warn),
            };
            text(
                &p,
                pos2(q.left() + 20.0, q.center().y),
                Align2::CENTER_CENTER,
                g,
                icon(18.0),
                c,
            );
            let sub = match x.pr {
                Some(n) => format!("{} · PR {n}", x.repo),
                None => format!("{} · {}", x.repo, x.branch),
            };
            if row(ui, &p, q, ("build", i), &x.title, &sub, (state, c), &t).clicked() {
                go = Some(From::Web(x.url.clone()))
            }
            (y, i) = (y + LINE, i + 1)
        }
        ui.set_opacity(base);
        if let Some(e) = &a.trouble {
            text_clip(
                ui.painter(),
                pos2(l + 8.0, y + 12.0),
                Align2::LEFT_CENTER,
                e,
                regular(12.0),
                t.warn,
                w - 16.0,
            );
        }
        let q = Rect::from_min_size(pos2(l + 4.0, cx.brim - 48.0), vec2(w - 8.0, 36.0));
        if cx.chip(ui, q, "Brancher un agent ou un dépôt", "brancher") {
            cx.ask(Ask::Settings("Données"))
        }
        if let Some(f) = go {
            let mut seen = Seen::default();
            seen.go(&f, cx);
            if matches!(f, From::Web(_)) {
                cx.go(Open::None)
            }
        }
    }
}
