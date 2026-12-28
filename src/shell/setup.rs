//! La suite de l'accueil : ce qui demande une information qu'on ne peut pas deviner, en une passe, sans ouvrir les réglages.
//! Chaque étape se configure, se remet à demain ou s'écarte pour de bon. Remise, elle ne revient qu'une fois, dans l'encoche.
use super::{
    welcome::{LINE, PAD, Welcome, tick},
    *,
};
use crate::{
    agents::link::{self, Kind},
    config::{Answer, Step},
};
use std::sync::Mutex;

/// Une étape remise revient un jour plus tard.
const DAY: i64 = 24 * 3600;

/// Ce qu'on tape pendant le parcours, et où l'on en est.
#[derive(Default)]
pub(super) struct Setup {
    pub plan: Vec<Step>,
    pub at: usize,
    town: String,
    fault: Option<String>,
    pub found: Option<Arc<Mutex<Option<Vec<Kind>>>>>, // agents trouvés sur ce PC ; rien : on cherche encore
}
impl Setup {
    pub fn new(plan: Vec<Step>) -> Setup {
        Setup {
            plan,
            ..Default::default()
        }
    }
    fn step(&self) -> Option<Step> {
        self.plan.get(self.at).copied()
    }
}
/// Déjà en place, d'ici ou des réglages : rien à demander.
fn settled(step: Step, d: &Data) -> bool {
    match step {
        Step::Day => (d.cfg.weather && !d.cfg.city.is_empty()) || !d.feeds.is_empty(),
        Step::Phone => phoned(d) || d.cfg.vault,
        Step::Ai => !d.agents.list.is_empty(),
    }
}
fn phoned(d: &Data) -> bool {
    d.cfg.share || !d.share.peers.is_empty()
}
/// Ce qu'il reste à proposer. `again` : seulement ce qu'on avait remis à plus tard.
pub(super) fn pending(d: &Data, again: bool) -> Vec<Step> {
    Step::ALL
        .into_iter()
        .filter(|s| match d.cfg.setup.get(s) {
            Some(Answer::Never | Answer::Done) => false,
            Some(_) => true,
            None => !again,
        })
        .filter(|s| !settled(*s, d))
        .collect()
}
fn name(s: Step) -> &'static str {
    match s {
        Step::Day => "météo et agenda",
        Step::Phone => "téléphone et codes",
        Step::Ai => "agents IA",
    }
}

impl Welcome {
    pub(super) fn draw_setup(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        // Le clavier n'est retenu que par un champ où l'on écrit.
        cx.typing = false;
        let Some(step) = self.setup.step() else {
            return;
        };
        let t = cx.t;
        let p = ui.painter().clone();
        let (x, right) = (r.left() + PAD, r.right() - PAD);
        let (title, sub) = match step {
            Step::Day => (
                "Météo et agenda",
                "Ta ville part à Open-Meteo. Ton agenda arrive ici sans intermédiaire.",
            ),
            Step::Phone => (
                "Téléphone et codes",
                "Des fichiers sans câble, et tes codes de connexion sous la main.",
            ),
            Step::Ai => (
                "Agents IA",
                "L'encoche dit quand ils travaillent, ont fini ou t'attendent. Rien ne quitte ce PC.",
            ),
        };
        // Tout passer, d'un clic.
        let all = "Configurer plus tard";
        let w = width(&p, all, regular(13.0)) + 24.0;
        let c = Rect::from_min_size(pos2(right + 12.0 - w, r.top() + 22.0), vec2(w, 36.0));
        let (resp, h) = hot(ui, c, "tout plus tard");
        text(
            &p,
            c.center(),
            Align2::CENTER_CENTER,
            all,
            regular(13.0),
            t.dim.lerp_to_gamma(t.text, h),
        );
        if resp
            .on_hover_text("Passer toutes les étapes qui restent")
            .clicked()
        {
            return cx.ask(Ask::Welcomed);
        }
        let base = ui.opacity();
        let (_, q) = cx.rise(ui, base, r, 0);
        text(
            &q,
            pos2(x, r.top() + 40.0),
            Align2::LEFT_CENTER,
            title,
            display(28.0),
            t.text,
        );
        let fault = self.setup.fault.clone();
        text_clip(
            &q,
            pos2(x, r.top() + 70.0),
            Align2::LEFT_CENTER,
            fault.as_deref().unwrap_or(sub),
            regular(13.0),
            if fault.is_some() { t.warn } else { t.dim },
            r.width() - 2.0 * PAD,
        );
        let row =
            |i: f32| Rect::from_min_size(pos2(x, r.top() + 96.0 + LINE * i), vec2(right - x, LINE));
        let mut enter = false;
        match step {
            Step::Day => {
                enter |= entry(
                    ui,
                    row(0.0),
                    0.0,
                    ("Ta ville", "Lyon"),
                    &mut self.setup.town,
                    false,
                    cx,
                );
                let feeds = cx.s.get().feeds.len();
                let (say, go) = if feeds > 0 {
                    ("Ton agenda est là", "En ajouter un")
                } else {
                    ("Ajouter ton agenda iCloud, Google ou un autre", "Ouvrir")
                };
                if self.gesture(ui, r, 1, feeds > 0, say, "", go, cx) {
                    cx.ask(Ask::Link(super::link::Way::Pick))
                }
            }
            Step::Phone => {
                let (phone, codes) = {
                    let d = cx.s.get();
                    (phoned(&d), d.cfg.vault)
                };
                for (i, (done, say, go)) in [
                    (phone, "Relier mon téléphone", Open::Phone),
                    (codes, "Ajouter un premier code de connexion", Open::Codes),
                ]
                .into_iter()
                .enumerate()
                {
                    if self.gesture(ui, r, i, done, say, "", "Ouvrir", cx) {
                        if go == Open::Phone {
                            phone::pair(cx)
                        } else {
                            cx.go(go)
                        }
                    }
                }
            }
            Step::Ai => {
                let found = self.agents(cx);
                let (done, say) = match &found {
                    None => (false, "Je cherche tes agents…".to_owned()),
                    Some(v) if v.is_empty() => (false, "Aucun agent trouvé sur ce PC".into()),
                    Some(v) => (
                        true,
                        format!(
                            "{} sur ce PC",
                            v.iter().map(|k| k.name()).collect::<Vec<_>>().join(", ")
                        ),
                    ),
                };
                let b = row(0.0);
                tick(ui, pos2(b.left() + 10.0, b.center().y), done, 2, &t);
                text_clip(
                    &p,
                    pos2(b.left() + 32.0, b.center().y),
                    Align2::LEFT_CENTER,
                    &say,
                    semi(13.0),
                    if done { t.text } else { t.dim },
                    b.width() - 32.0,
                );
            }
        }
        // Le pied : trois réponses, et où l'on en est.
        let y = r.bottom() - PAD - 18.0;
        text(
            &p,
            pos2(x, y),
            Align2::LEFT_CENTER,
            format!("{} sur {}", self.setup.at + 1, self.setup.plan.len()),
            regular(13.0),
            t.dim,
        );
        // Déjà fait dans le panneau du téléphone ou des codes : il n'y a plus qu'à avancer.
        let ready = step == Step::Phone && settled(step, &cx.s.get());
        let mut edge = right;
        let main = answer(
            ui,
            &mut edge,
            y,
            if ready { "Continuer" } else { "Configurer" },
            true,
            cx,
        );
        let later = answer(ui, &mut edge, y, "Plus tard", false, cx);
        let never = answer(ui, &mut edge, y, "Ne m'intéresse pas", false, cx);
        if never {
            self.say(step, Answer::Never, cx)
        } else if later {
            self.say(step, Answer::Later(cx.clock.timestamp()), cx)
        } else if main || enter {
            match self.fix(step, cx) {
                Ok(true) => self.say(step, Answer::Done, cx),
                Ok(false) => {}
                Err(e) => self.setup.fault = Some(e),
            }
        }
    }
    /// Applique l'étape. Vrai : elle est faite. Faux : elle se finit dans un panneau, et l'accueil attend.
    fn fix(&mut self, step: Step, cx: &mut Cx) -> Result<bool, String> {
        let m = &mut self.setup;
        match step {
            Step::Day => {
                let town = m.town.trim().to_owned();
                if town.is_empty() && cx.s.get().feeds.is_empty() {
                    return Err("Écris ta ville, ou ajoute ton agenda".into());
                }
                if !town.is_empty() {
                    cx.s.set(|c| (c.weather, c.city) = (true, town))
                }
                Ok(true)
            }
            Step::Phone => {
                let d = cx.s.get();
                if settled(step, &d) {
                    return Ok(true);
                }
                drop(d);
                phone::pair(cx);
                Ok(false)
            }
            Step::Ai => {
                let kinds = m
                    .found
                    .as_ref()
                    .and_then(|f| f.lock().unwrap_or_else(|e| e.into_inner()).clone())
                    .unwrap_or_default();
                let s = cx.s.clone();
                spawn("agents", move || {
                    for k in kinds {
                        if let Err(e) = link::set(k, true) {
                            s.toast(format!("{} : {e}", k.name()))
                        }
                    }
                });
                Ok(true)
            }
        }
    }
    /// Retient la réponse et passe à la suite.
    fn say(&mut self, step: Step, a: Answer, cx: &mut Cx) {
        cx.s.set(|c| c.answer(step, a));
        self.setup.fault = None;
        self.setup.at += 1;
        cx.typing = false;
        cx.wave = (cx.now, vec2(32.0, 0.0));
        cx.s.poke();
        if self.setup.step().is_none() {
            cx.ask(Ask::Welcomed)
        }
    }
    /// Les agents installés, cherchés à part : cela lit le disque.
    fn agents(&mut self, cx: &Cx) -> Option<Vec<Kind>> {
        let slot = self.setup.found.get_or_insert_with(|| {
            let slot: Arc<Mutex<Option<Vec<Kind>>>> = Default::default();
            let (out, s) = (slot.clone(), cx.s.clone());
            spawn("agents", move || {
                // Les essais ne regardent pas dans le dossier de la personne qui les lance.
                let v = if cfg!(test) { vec![] } else { link::all() };
                let v = v.into_iter().filter(|l| l.found).map(|l| l.kind).collect();
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
                s.update(|_| true)
            });
            slot
        });
        slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
/// Un mot, un champ. Vrai quand on y presse Entrée. `keep` : place laissée à droite.
fn entry(
    ui: &mut Ui,
    r: Rect,
    keep: f32,
    (what, hint): (&str, &str),
    s: &mut String,
    hide: bool,
    cx: &mut Cx,
) -> bool {
    let t = cx.t;
    text(
        ui.painter(),
        pos2(r.left(), r.center().y),
        Align2::LEFT_CENTER,
        what,
        semi(13.0),
        t.text,
    );
    let q = Rect::from_min_max(
        pos2(r.left() + 96.0, r.top() + 6.0),
        pos2(r.right() - keep, r.bottom() - 6.0),
    );
    rr(ui.painter(), q, R_CTRL, t.raised);
    let e = ui.put(
        q.shrink2(vec2(12.0, 4.0)),
        TextEdit::singleline(s)
            .id(Id::unique(("accueil", what)))
            .char_limit(2000)
            .password(hide)
            .frame(Frame::NONE)
            .font(regular(13.0))
            .align(Align2::LEFT_CENTER)
            .hint_text(RichText::new(hint).color(t.dim)),
    );
    cx.typing |= e.has_focus() || e.clicked();
    if e.has_focus() {
        ui.painter().rect_stroke(
            q,
            CornerRadius::same(R_CTRL as u8),
            Stroke::new(1.5, t.fill),
            StrokeKind::Inside,
        );
    }
    e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}
/// Un bouton du pied, posé à gauche du précédent.
fn answer(ui: &Ui, edge: &mut f32, y: f32, s: &str, main: bool, cx: &Cx) -> bool {
    let t = cx.t;
    let w = width(ui.painter(), s, semi(13.0)) + if main { 40.0 } else { 24.0 };
    let mut c = Rect::from_min_size(pos2(*edge - w, y - 18.0), vec2(w, 36.0));
    *edge = c.left() - 8.0;
    let (resp, h) = tap(ui, &mut c, ("réponse", if main { "oui" } else { s }));
    rr(
        ui.painter(),
        c,
        R_CTRL,
        if main {
            t.fill.lerp_to_gamma(t.text, h * 0.15)
        } else {
            t.raised.gamma_multiply(0.55 + 0.45 * h)
        },
    );
    text(
        ui.painter(),
        c.center(),
        Align2::CENTER_CENTER,
        s,
        semi(13.0),
        if main { t.on_accent } else { t.text },
    );
    resp.clicked()
}

impl Shell {
    /// Ce qu'on a remis hier : un mot dans l'encoche, un seul pour tout, et jamais deux fois.
    pub(super) fn remind(&mut self) {
        let now = self.clock.timestamp();
        let due = |a: &Answer| matches!(a, Answer::Later(at) if now - at >= DAY);
        if !self.v.cfg.setup.values().any(due)
            || !self.lead
            || self.now < 20.0
            || self.open != Open::None
            || self.v.zen
            || self.fullscreen_here()
        {
            return;
        }
        let left = pending(&self.s.get(), true);
        let mark = |c: &mut Config| {
            for (s, a) in c.setup.iter_mut() {
                if matches!(a, Answer::Later(_)) {
                    *a = if left.contains(s) {
                        Answer::Reminded
                    } else {
                        Answer::Done
                    }
                }
            }
        };
        mark(&mut self.v.cfg);
        self.s.set(mark);
        if !left.is_empty() {
            let v: Vec<_> = left.into_iter().map(name).collect();
            self.pieces
                .pill
                .remind(format!("À configurer : {}", v.join(", ")))
        }
    }
    /// Un clic sur ce rappel rouvre les étapes remises, et elles seules.
    pub(super) fn setup_again(&mut self) {
        let plan = pending(&self.s.get(), true);
        if !plan.is_empty() {
            self.pieces.welcome = Welcome::resume(plan);
            self.set_open(Open::Welcome)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ce_qui_reste_a_proposer() {
        let s = Shared::demo();
        let mut d = s.get();
        d.cfg = Config::default();
        (d.feeds, d.share, d.agents) = Default::default();
        assert_eq!(pending(&d, false), Step::ALL);
        assert!(pending(&d, true).is_empty(), "rien n'a été remis");
        d.cfg.answer(Step::Day, Answer::Later(0));
        d.cfg.answer(Step::Ai, Answer::Never);
        assert_eq!(pending(&d, false), [Step::Day, Step::Phone]);
        assert_eq!(pending(&d, true), [Step::Day]);
        (d.cfg.weather, d.cfg.city) = (true, "Lyon".into());
        assert!(pending(&d, true).is_empty(), "fait entre-temps, ailleurs");
    }
    /// Rappelée une fois, une étape remise encore ne se rappelle plus.
    #[test]
    fn un_seul_rappel() {
        let mut c = Config::default();
        c.answer(Step::Day, Answer::Reminded);
        c.answer(Step::Day, Answer::Later(5));
        assert_eq!(c.setup[&Step::Day], Answer::Reminded);
        c.answer(Step::Day, Answer::Never);
        assert_eq!(c.setup[&Step::Day], Answer::Never);
    }
}
