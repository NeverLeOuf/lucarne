//! Une frappe et une ligne choisie : ce que partagent la recherche, les fenêtres et le presse-papiers.
use super::*;

pub(super) const ROW: f32 = 46.0;
pub(super) const HEAD: f32 = 58.0;

#[derive(Default)]
pub(super) struct Picker {
    pub q: String,
    pub sel: i32,
    pub scroll: usize,
    pub to_end: bool, // la frappe a changé d'elle-même : le curseur va au bout
    pub asked: Option<usize>, // clic droit sur une ligne
    hl: Option<Spring>,
    mouse: Pos2,
}
impl Picker {
    /// Garde la ligne choisie parmi `n`, et sous les yeux.
    pub fn clamp(&mut self, n: usize, rows: usize) {
        if n == 0 {
            self.sel = 0;
            return;
        }
        self.sel = self.sel.rem_euclid(n as i32);
        let s = self.sel as usize;
        self.scroll = self.scroll.min(s).max((s + 1).saturating_sub(rows));
    }
    /// Champ de saisie commun ; renvoie vrai si Entrée.
    pub fn field(&mut self, ui: &mut Ui, r: Rect, hint: &str, glyph: &str, cx: &Look) -> bool {
        let t = cx.t;
        text(
            ui.painter(),
            pos2(r.left() + 30.0, r.center().y),
            Align2::CENTER_CENTER,
            glyph,
            icon(22.0),
            t.accent,
        );
        let id = Id::unique("recherche");
        // Les flèches et Tab pilotent la liste, pas le champ.
        let on = ui.is_enabled(); // un panneau qui s'en va ne prend plus de touches
        let (dn, up, pd, pu) = ui.input_mut(|i| {
            if !on {
                return (0, 0, 0, 0);
            }
            (
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i32,
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i32,
                i.count_and_consume_key(Modifiers::NONE, Key::PageDown) as i32,
                i.count_and_consume_key(Modifiers::NONE, Key::PageUp) as i32,
            )
        });
        self.sel += dn - up + (pd - pu) * 6;
        let fr = Rect::from_min_max(
            pos2(r.left() + 54.0, r.top() + 6.0),
            pos2(r.right() - 20.0, r.bottom() - 6.0),
        );
        let e = TextEdit::singleline(&mut self.q)
            .char_limit(2000)
            .id(id)
            .frame(Frame::NONE)
            .font(regular(20.0))
            .align(Align2::LEFT_CENTER)
            .hint_text(RichText::new(hint).font(regular(20.0)).color(t.dim))
            .text_color(t.text)
            .desired_width(fr.width())
            .lock_focus(true);
        ui.put(fr, e);
        if std::mem::take(&mut self.to_end)
            && let Some(mut st) = text_edit::TextEditState::load(ui.ctx(), id)
        {
            st.cursor
                .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(
                    self.q.chars().count(),
                ))));
            st.store(ui.ctx(), id);
            ui.ctx().request_repaint();
        }
        if ui.is_enabled() && !ui.memory(|m| m.has_focus(id)) {
            ui.memory_mut(|m| m.request_focus(id))
        }
        ui.input(|i| i.key_pressed(Key::Enter))
    }
    /// `heads` : titres montrés en même temps. `top` : haut d'une ligne, d'après le défilement.
    /// Surbrillance glissante, survol, clic et molette d'une liste. Renvoie l'élément cliqué.
    #[allow(clippy::too_many_arguments)]
    pub fn list(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        n: usize,
        heads: usize,
        top: impl Fn(usize, usize) -> f32,
        cx: &Look,
    ) -> Option<usize> {
        if n == 0 {
            return None;
        }
        let rows = (((r.height() - heads as f32 * search::TITLE) / ROW).round() as usize).max(1);
        let d = ui.input(|i| i.smooth_scroll_delta().y);
        let mouse = ui.input(|i| i.pointer.hover_pos()).unwrap_or(self.mouse);
        if r.contains(mouse) && d != 0.0 && n > rows {
            let id = ui.scope_id().with("molette");
            let acc = ui.data(|x| x.get_temp::<f32>(id)).unwrap_or(0.0) - d;
            let k = (acc / ROW).trunc();
            ui.data_mut(|x| x.insert_temp(id, acc - k * ROW));
            self.scroll = (self.scroll as i32 + k as i32).clamp(0, (n - rows) as i32) as usize;
            self.sel = self
                .sel
                .clamp(self.scroll as i32, (self.scroll + rows - 1) as i32);
        }
        let mut hit = None;
        for row in 0..rows.min(n - self.scroll) {
            let q = Rect::from_min_size(
                r.min + vec2(0.0, top(self.scroll, row)),
                vec2(r.width(), ROW),
            );
            let resp = ui.interact(q, ui.scope_id().with(("ligne", row)), Sense::click());
            // La souris ne prend la main que si elle bouge.
            if resp.hovered() && mouse.distance(self.mouse) > 1.0 {
                self.sel = (self.scroll + row) as i32
            }
            if resp.clicked() {
                hit = Some(self.scroll + row)
            }
            if resp.secondary_clicked() {
                self.asked = Some(self.scroll + row)
            }
        }
        self.mouse = mouse;
        let y = r.top() + top(self.scroll, (self.sel - self.scroll as i32).max(0) as usize);
        let s = self.hl.get_or_insert(Spring::new(y));
        s.to = y;
        s.step(ui.input(|i| i.stable_dt).min(0.05), 32.0, 0.9);
        if !s.done() {
            ui.ctx().request_repaint()
        }
        let glow = if cx.t.dark {
            cx.t.raised
        } else {
            Color32::from_white_alpha(175)
        };
        rr(
            ui.painter(),
            Rect::from_min_size(pos2(r.left(), s.x), vec2(r.width(), ROW)),
            R_CARD,
            glow,
        );
        hit
    }
}
