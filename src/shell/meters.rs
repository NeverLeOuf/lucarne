//! L'îlot de gauche d'une barre des menus : le nom de l'application au premier plan, puis ses menus.
use super::*;
use crate::tools::mesures::Page;

/// De part et d'autre d'un mot.
const PAD: f32 = 8.0;

#[derive(Default)]
pub(super) struct Meters {
    words: Vec<Word>,            // ce qu'il voudrait montrer
    pub shown: Vec<(Word, f32)>, // ce qui a trouvé sa place, et sa largeur
    at: Vec<(Word, f32)>,        // bord gauche de chacun, à l'écran
}
impl Meters {
    /// Où commence le titre d'un menu ; sans lui, le nom de l'application.
    pub fn x_of(&self, menu: Option<i32>) -> Option<f32> {
        let want = menu.map_or(Word::Front, Word::Menu);
        self.at.iter().find(|w| w.0 == want).map(|w| w.1)
    }
}
fn say(w: Word, v: &View) -> Option<String> {
    match w {
        Word::Front => v.front_name(),
        Word::Menu(n) => v.titles.iter().find(|t| t.0 == n).map(|t| t.1.clone()),
    }
}
impl Island for Meters {
    fn want(&mut self, p: &Painter, cx: &Look, w: &mut place::Want) {
        self.words.clear();
        if let Some(n) = cx.v.front_name() {
            self.words.push(Word::Front);
            let full = width(p, &n, semi(13.0));
            w.words
                .push((full.min(180.0) + 2.0 * PAD, full.min(80.0) + 2.0 * PAD));
            for (id, s) in &cx.v.titles {
                self.words.push(Word::Menu(*id));
                let x = width(p, s, regular(13.0)) + 2.0 * PAD;
                w.words.push((x, x))
            }
        }
    }
    fn got(&mut self, plan: &place::Plan) {
        self.shown = self
            .words
            .iter()
            .zip(&plan.words)
            .filter_map(|(w, got)| Some((*w, (*got)?)))
            .collect()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let resp = ui.interact(
            cx.reach(r, Slot::Meters),
            ui.scope_id().with("coin"),
            Sense::click(),
        );
        // Un menu est déjà déplié : passer sur le titre voisin le déplie à son tour.
        let open = cx.menu;
        let mut x = r.left() + 8.0;
        self.at.clear();
        for (word, w) in self.shown.clone() {
            let Some(s) = say(word, cx.v) else { continue };
            self.at.push((word, x));
            let q = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            let (b, h) = hot(ui, cx.reach(q, Slot::Meters), ("mot", word_id(word)));
            let on = open == Some(word);
            rr(
                ui.painter(),
                q.shrink2(vec2(0.0, 4.0)),
                R_CTRL,
                t.raised.gamma_multiply(if on { 1.0 } else { h }),
            );
            let (font, c) = match word {
                Word::Front => (semi(13.0), t.text),
                Word::Menu(_) => (regular(13.0), t.dim.lerp_to_gamma(t.text, 0.75)),
            };
            text_clip(
                ui.painter(),
                pos2(x + PAD, r.center().y),
                Align2::LEFT_CENTER,
                &s,
                font,
                if on { t.text } else { c },
                w - 2.0 * PAD + 1.0,
            );
            let menu = match word {
                Word::Front => None,
                Word::Menu(n) => Some(n),
            };
            if word == Word::Front && open.is_none() && b.hovered() {
                let what = if cx.v.titles.is_empty() {
                    "Clic : ses fenêtres et ses options"
                } else {
                    "Clic : tous ses menus"
                };
                cx.peek.hover = Some(("widget menu".into(), format!("{s}\n{what}"), q.center().x))
            }
            if b.clicked() || (open.is_some() && !on && menu.is_some() && b.hovered()) {
                cx.peek.dismiss();
                cx.ask(Ask::Front(menu))
            }
            if b.secondary_clicked() {
                cx.peek.dismiss();
                cx.ask(Ask::BarMenu(Slot::Meters))
            }
            x += w
        }
        if resp.secondary_clicked() {
            cx.peek.dismiss();
            cx.ask(Ask::BarMenu(Slot::Meters))
        }
    }
}
fn word_id(w: Word) -> i32 {
    match w {
        Word::Front => -1,
        Word::Menu(n) => n,
    }
}
/// Le Moniteur, à la page voulue ; un panneau ouvert lui laisse la place.
pub(super) fn watch(p: Page, cx: &mut Cx) {
    cx.s.act(Action::Monitor(p));
    cx.go(Open::None)
}
