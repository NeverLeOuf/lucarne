//! Choisir sa police : chacune s'écrit avec ses propres lettres, et celle qu'on survole habille toute la barre le temps du regard.
use crate::{
    config::Config,
    errand::Errand,
    fonts::{Face, SAMPLE, Swatches, forget, installed},
    icons as ic,
    services::spawn,
    state::*,
    theme::{Theme, *},
    ui::*,
};
use egui::*;
use std::time::{Duration, Instant};

const ROW: f32 = 48.0;
/// La barre oublie un essai sans nouvelles au bout de cinq secondes : on lui en redonne avant.
const AGAIN: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Picker {
    filter: String,
    sel: Option<usize>,
    trying: Option<Face>,
    told: Option<Instant>,
    art: Swatches,
    begun: bool,
    at: f32, // la hauteur de lecture
}
impl Picker {
    /// `here` : dans la barre elle-même. Rend vrai quand on a fini.
    pub fn ui(&mut self, ui: &mut Ui, t: &Theme, s: &S, c: &mut Config, here: bool) -> bool {
        let mut done = ui.input(|i| i.key_pressed(Key::Escape));
        ui.horizontal(|ui| {
            done |= button(ui, ic::CARET_LEFT, "Retour", false, t).clicked();
            ui.add_space(8.0);
            ui.label(RichText::new("Police").font(display(20.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let e = ui.add(
                    TextEdit::singleline(&mut self.filter)
                        .desired_width(168.0)
                        .char_limit(80)
                        .margin(Margin::symmetric(8, 8))
                        .background_color(t.raised)
                        .hint_text("Filtrer"),
                );
                if !std::mem::replace(&mut self.begun, true) {
                    e.request_focus()
                }
                if e.changed() {
                    self.sel = None
                }
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new("Survole pour essayer, clique pour garder.")
                .font(regular(12.0))
                .color(t.dim),
        );
        ui.add_space(12.0);
        let pc = installed(ui.ctx());
        let f = crate::index::fold(self.filter.trim());
        let list: Vec<Face> = Face::CHOICE
            .into_iter()
            .chain(
                pc.iter()
                    .flat_map(|v| v.iter().cloned().map(Face::Installed)),
            )
            .filter(|x| crate::index::fold(x.name()).contains(&f))
            .collect();
        let (step, enter) = ui.input_mut(|i| {
            let n = i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i32
                - i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i32;
            (n, i.key_pressed(Key::Enter))
        });
        if step != 0 && !list.is_empty() {
            let now = self
                .sel
                .or_else(|| list.iter().position(|x| *x == c.font))
                .map_or(-1, |i| i as i32);
            self.sel = Some((now + step).clamp(0, list.len() as i32 - 1) as usize)
        }
        self.sel = self.sel.filter(|i| *i < list.len());
        if enter && let Some(i) = self.sel {
            c.font = list[i].clone()
        }
        if list.is_empty() {
            ui.label(
                RichText::new(if pc.is_none() {
                    "Lecture des polices du PC…"
                } else {
                    "Aucune police à ce nom."
                })
                .color(t.dim),
            );
        }
        // La souris immobile ne reprend pas la main au clavier.
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_click());
        let mut over = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical()
            .id_salt("polices")
            .auto_shrink(false)
            .max_height(ui.available_height());
        if step != 0
            && let Some(i) = self.sel
        {
            // La ligne choisie au clavier reste à l'écran, avec sa voisine.
            let (top, h) = (i as f32 * ROW, ui.available_height());
            area = area.vertical_scroll_offset(self.at.clamp(
                (top + 2.0 * ROW - h).max(0.0),
                (top - ROW).max(0.0).max(top + 2.0 * ROW - h),
            ))
        }
        let seen = area.show_rows(ui, ROW, list.len(), |ui, rows| {
            for i in rows {
                let face = &list[i];
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 8.0, ROW), Sense::click());
                if resp.hovered() {
                    over = Some(i)
                }
                let (on, lit) = (c.font == *face, self.sel == Some(i));
                let p = ui.painter();
                if lit {
                    rr(p, r, R_CTRL, t.raised)
                }
                let w = r.width() - 24.0 - 164.0;
                let x = r.left() + 12.0;
                let px = (24.0 * ui.ctx().pixels_per_point()).round() as u32;
                match self.art.get(ui.ctx(), face, px) {
                    Some([name, sample]) => {
                        stamp(p, pos2(x, r.center().y), &name, 24.0, w, t.text);
                        stamp(
                            p,
                            pos2(r.right() - 160.0, r.center().y),
                            &sample,
                            24.0,
                            124.0,
                            t.dim,
                        )
                    }
                    None => {
                        text_clip(
                            p,
                            pos2(x, r.center().y),
                            Align2::LEFT_CENTER,
                            face.name(),
                            regular(15.0),
                            t.dim,
                            w,
                        );
                    }
                }
                if on {
                    text(
                        p,
                        pos2(r.right() - 16.0, r.center().y),
                        Align2::CENTER_CENTER,
                        ic::CHECK,
                        icon(14.0),
                        t.accent,
                    );
                }
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        true,
                        on,
                        format!("{}, {SAMPLE}", face.name()),
                    )
                });
                if resp.clicked() {
                    self.sel = Some(i);
                    c.font = face.clone()
                }
            }
        });
        self.at = seen.state.clamped_offset().y;
        if moved {
            self.sel = over
        }
        let want = self.sel.and_then(|i| list.get(i).cloned());
        self.wear(ui.ctx(), s, (!done).then_some(want).flatten(), here);
        done
    }
    fn wear(&mut self, ctx: &Context, s: &S, want: Option<Face>, here: bool) {
        let new = want != self.trying;
        if new {
            s.get().font_try = want.clone().map(|f| (f, None));
            ctx.request_repaint()
        }
        // Une fenêtre à part : la barre est ailleurs, elle l'apprend par un message.
        if !here {
            let late = want.is_some() && self.told.is_none_or(|t| t.elapsed() >= AGAIN);
            if new || late {
                self.told = Some(Instant::now());
                let f = want.clone();
                spawn("essai-police", move || {
                    let _ = crate::errand::ask(Errand::Font(f));
                });
            }
            if want.is_some() {
                ctx.request_repaint_after(AGAIN)
            }
        }
        self.trying = want
    }
}
impl Drop for Picker {
    fn drop(&mut self) {
        forget()
    }
}
