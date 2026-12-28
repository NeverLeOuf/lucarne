//! Les agents IA : ce que l'encoche en dit, et le panneau qui les détaille.
use super::*;
use crate::agents::{Agent, News, Phase, show};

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
    pub fn has(&self, a: &Agent) -> bool {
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
        if list.iter().any(|a| a.t3) {
            crate::agents::t3::note(&v.windows)
        }
        self.0.retain(|x| list.iter().any(|a| a.id == x.0));
        for a in list
            .iter()
            .filter(|a| matches!(a.phase, Phase::Waits | Phase::Done))
        {
            if a.watched(&v.windows) {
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
    /// Celui qui attend vraiment : une question d'abord, puis une réponse pas encore lue.
    pub fn next<'a>(&self, v: &'a View) -> Option<&'a Agent> {
        let phase = self.say(v).map(|s| s.phase)?;
        (phase != Phase::Works)
            .then(|| {
                v.agents
                    .list
                    .iter()
                    .find(|a| a.phase == phase && !self.has(a))
            })
            .flatten()
    }
    /// Mène au terminal de l'agent.
    pub fn go(&mut self, id: &str, cx: &mut Cx) {
        let v = cx.v;
        let a = v.agents.list.iter().find(|a| a.id == *id);
        // On peut répondre d'ici : la demande s'ouvre, au lieu de T3 Code.
        if cx.open != Open::Agents && v.agents.asks.iter().any(|x| x.from == *id) {
            return cx.go(Open::Agents);
        }
        if let Some(a) = a {
            self.add(a)
        }
        if a.is_some_and(|a| show(cx.s, a, &v.windows)) {
            cx.ask(Ask::Hop);
            cx.go(Open::None)
        } else if cx.open == Open::Agents {
            cx.s.toast("Fenêtre introuvable")
        } else {
            cx.go(Open::Agents)
        }
    }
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

// ---------- panneau ----------
#[derive(Default)]
pub(super) struct Agents {
    since: Option<(u32, f64)>, // la demande affichée, et depuis quand
}
/// Une demande qui vient d'apparaître sous la souris ne se valide pas d'un clic destiné à autre chose.
const CALM: f64 = 0.6;
const ROW: f32 = 16.0;
/// La demande à montrer, et ses lignes si elles se lisent en entier.
fn asked(v: &View) -> Option<(&crate::agents::ask::Ask, Option<Vec<String>>)> {
    let a = v.agents.asks.first()?;
    Some((a, a.rows().filter(|_| !v.veil)))
}
fn ask_high(v: &View) -> f32 {
    asked(v).map_or(0.0, |(_, rows)| {
        108.0 + rows.map_or(ROW, |r| r.len() as f32 * ROW) + 12.0
    })
}
impl Agents {
    /// La carte : ce que Claude veut faire, mot pour mot, puis oui ou non.
    fn request(&mut self, ui: &Ui, q: Rect, cx: &mut Cx) {
        let v = cx.v;
        let Some((a, rows)) = asked(v) else { return };
        let (t, p) = (cx.t, ui.painter().clone());
        // Une ligne plus large que la carte ne se lirait pas en entier.
        let fits = |s: &String| width(&p, s, FontId::monospace(12.0)) <= q.width() - 32.0;
        let rows = rows.filter(|r| r.iter().all(fits));
        // Compté depuis que la commande se lit : ni un partage d'écran qui finit, ni une carte rouverte n'abrègent ce temps.
        if rows.is_none() {
            self.since = None
        } else if self.since.is_none_or(|s| s.0 != a.pid) {
            self.since = Some((a.pid, cx.now))
        }
        let ready = self.since.is_some_and(|s| cx.now - s.1 >= CALM);
        rr(&p, q, R_CARD, t.raised.gamma_multiply(0.55));
        let l = q.left() + 16.0;
        text(
            &p,
            pos2(l, q.top() + 24.0),
            Align2::LEFT_CENTER,
            a.title(),
            semi(13.0),
            t.text,
        );
        // De quel projet, et combien d'autres attendent : deux agents peuvent demander en même temps.
        let from = v.agents.list.iter().find(|x| x.id == a.from);
        let place = from.map_or_else(String::new, |x| x.folder());
        let n = v.agents.asks.len();
        let place = match n {
            0 | 1 => place,
            _ => format!("{place} · 1 sur {n}"),
        };
        text_clip(
            &p,
            pos2(q.right() - 16.0, q.top() + 24.0),
            Align2::RIGHT_CENTER,
            &place,
            regular(12.0),
            t.dim,
            q.width() - 48.0 - width(&p, &a.title(), semi(13.0)),
        );
        let top = q.top() + 44.0;
        for (i, s) in rows.iter().flatten().enumerate() {
            text(
                &p,
                pos2(l, top + (i as f32 + 0.5) * ROW),
                Align2::LEFT_CENTER,
                s,
                FontId::monospace(12.0),
                t.text,
            );
        }
        let b = |i: f32, n: f32| {
            let w = (q.width() - 32.0 - 8.0 * (n - 1.0)) / n;
            Rect::from_min_size(pos2(l + i * (w + 8.0), q.bottom() - 48.0), vec2(w, 36.0))
        };
        if rows.is_none() {
            text(
                &p,
                pos2(l, top + ROW / 2.0),
                Align2::LEFT_CENTER,
                if v.veil {
                    "Masqué pendant le partage d'écran."
                } else {
                    "Trop long pour être relu ici."
                },
                regular(12.0),
                t.dim,
            );
            if cx.chip(ui, b(0.0, 1.0), "Répondre dans T3 Code", "y aller") {
                Seen::default().go(&a.from, cx)
            }
            return;
        }
        if !ready {
            ui.ctx().request_repaint_after_secs(0.1)
        }
        let no = cx.chip(ui, b(0.0, 2.0), "Refuser", "refuser");
        let mut r = b(1.0, 2.0);
        let (yes, h) = tap(ui, &mut r, "autoriser");
        rr(&p, r, R_CTRL, t.fill.lerp_to_gamma(t.accent, 0.35 * h));
        text(
            &p,
            r.center(),
            Align2::CENTER_CENTER,
            "Autoriser",
            semi(12.0),
            t.on_accent,
        );
        if ready && (no || yes.clicked()) {
            crate::agents::ask::answer(cx.s, a, yes.clicked());
            // Une autre attend : elle prend la place, avec le même temps pour la lire.
            self.since = None;
            if n < 2 {
                cx.go(Open::None)
            }
        }
    }
}
const W: f32 = 460.0;
const HEAD: f32 = 56.0;
const LINE: f32 = 48.0;
const FOOT: f32 = 58.0;
/// Ce qui tient, sur un petit écran comme sur un grand.
fn count(cx: &Look) -> usize {
    let room = cx.high - 2.0 * cx.band - BACK - 24.0 - HEAD - FOOT - ask_high(cx.v);
    cx.v.agents
        .list
        .len()
        .min(8)
        .min((room / LINE).max(1.0) as usize)
}
fn ago(now: DateTime<Local>, at: DateTime<Local>) -> String {
    let m = (now - at).num_minutes().max(0);
    match m {
        0 => "à l'instant".into(),
        1..60 => format!("depuis {m} min"),
        _ => format!("depuis {} h {:02}", m / 60, m % 60),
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
    fn open(&mut self, _: &mut Cx) {
        self.since = None
    }
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(
            W,
            HEAD + ask_high(cx.v) + count(cx).max(1) as f32 * LINE + FOOT,
        )
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, now, a, n) = (cx.t, cx.clock, cx.v.agents.clone(), count(cx));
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
        let high = ask_high(cx.v);
        if high > 0.0 {
            let q = Rect::from_min_size(pos2(l, y), vec2(w, high - 12.0));
            self.request(ui, q, cx);
            y += high
        } else {
            self.since = None
        }
        if a.list.is_empty() {
            text(
                ui.painter(),
                pos2(l + 8.0, y + LINE / 2.0 - 4.0),
                Align2::LEFT_CENTER,
                "Aucun agent au travail. Ils apparaîtront ici dès qu'ils travaillent.",
                regular(13.0),
                t.dim,
            );
        }
        let mut go = None;
        // Le plus récent en tête.
        for x in a.list.iter().rev().take(n) {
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
            let mut sub = match x.note.as_str() {
                "" => ago(now, x.since),
                n => format!("{n}, {}", ago(now, x.since)),
            };
            if x.t3 && x.id != "t3" {
                sub = format!("{} · {sub}", crate::agents::t3::NAME)
            }
            if row(ui, &p, q, ("agent", i), &name, &sub, (state, c), &t).clicked() {
                go = Some(x.id.clone())
            }
            (y, i) = (y + LINE, i + 1)
        }
        if a.list.iter().any(|x| x.phase == Phase::Works) {
            beat_next(ui.ctx())
        }
        ui.set_opacity(base);
        let q = Rect::from_min_size(pos2(l + 4.0, cx.brim - 48.0), vec2(w - 8.0, 36.0));
        if cx.chip(ui, q, "Choisir les agents à suivre", "brancher") {
            cx.ask(Ask::Settings("Services"))
        }
        if let Some(f) = go {
            Seen::default().go(&f, cx)
        }
    }
}
