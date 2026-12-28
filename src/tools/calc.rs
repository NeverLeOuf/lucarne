//! Calculatrice : résultat en direct, historique, conversions.
use super::{Tool, theme};
use crate::{icons as ic, query, state::*, theme::*, ui::*};
use egui::*;

pub struct Calc {
    s: S,
    expr: String,
    hist: Vec<(String, String)>,
    copied: Option<f64>,
}
impl Calc {
    pub fn new(s: &S) -> Calc {
        Calc {
            s: s.clone(),
            expr: String::new(),
            hist: vec![],
            copied: None,
        }
    }
    fn value(&self) -> Option<String> {
        query::convert(&self.expr.to_lowercase())
            .or_else(|| query::calc(&self.expr).map(query::fmt))
    }
    fn enter(&mut self) {
        if let Some(v) = self.value()
            && !self.expr.trim().is_empty()
        {
            let e = std::mem::replace(
                &mut self.expr,
                if v.contains(char::is_alphabetic) {
                    String::new()
                } else {
                    v.replace('\u{202f}', "")
                },
            );
            if self.hist.last().is_none_or(|h| h.0 != e) {
                self.hist.push((e, v))
            }
        }
    }
}
impl Tool for Calc {
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        let id = Id::unique("expression");
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            self.enter();
            to_end(ui, id, &self.expr)
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.expr.clear()
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(16)))
            .show(ui, |ui| {
                let full = ui.available_rect_before_wrap();
                let gap = 7.0;
                let kh = ((full.height() * 0.56 - 4.0 * gap) / 5.0).clamp(38.0, 74.0);
                let ky = full.bottom() - 5.0 * kh - 4.0 * gap;
                // Historique : un clic reprend la valeur
                let hr = Rect::from_min_max(full.min, pos2(full.right(), ky - 118.0));
                let mut take = None;
                let mut u = ui.new_child(UiBuilder::new().max_rect(hr));
                ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink(false)
                    .show(&mut u, |ui| {
                        for (e, v) in &self.hist {
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 26.0),
                                Sense::click(),
                            );
                            if resp.hovered() {
                                rr(ui.painter(), r, R_CTRL, t.surface)
                            }
                            let a = text(
                                ui.painter(),
                                pos2(r.right() - 6.0, r.center().y),
                                Align2::RIGHT_CENTER,
                                v,
                                semi(13.0),
                                t.text,
                            );
                            text_clip(
                                ui.painter(),
                                pos2(a.left() - 10.0, r.center().y),
                                Align2::RIGHT_CENTER,
                                &format!("{e} ="),
                                regular(13.0),
                                t.dim,
                                a.left() - r.left() - 16.0,
                            );
                            if resp.clicked() {
                                take = Some(v.replace('\u{202f}', ""))
                            }
                        }
                    });
                if let Some(v) = take {
                    self.expr.push_str(&v);
                    to_end(ui, id, &self.expr)
                }
                let er =
                    Rect::from_min_size(pos2(full.left(), ky - 110.0), vec2(full.width(), 98.0));
                rr(ui.painter(), er, R_CARD, t.surface);
                let e = ui.put(
                    Rect::from_min_size(er.min + vec2(16.0, 10.0), vec2(er.width() - 32.0, 32.0)),
                    TextEdit::singleline(&mut self.expr)
                        .id(id)
                        .frame(Frame::NONE)
                        .font(regular(20.0))
                        .align(Align2::RIGHT_CENTER)
                        .hint_text(
                            RichText::new("12,5 × 3   ou   5 km en miles")
                                .font(regular(15.0))
                                .color(t.dim),
                        ),
                );
                if !e.has_focus() {
                    e.request_focus()
                }
                let v = self.value().unwrap_or_else(|| {
                    let e = self.expr.replace(' ', "").replace(['÷', ':'], "/");
                    if self.expr.is_empty() {
                        "0".into()
                    } else if e.trim_end_matches('/').ends_with("/0") {
                        "Division par zéro".into()
                    } else {
                        "…".into()
                    }
                });
                let size = (34.0 * (er.width() - 32.0)
                    / width(ui.painter(), &v, display(28.0)).max(1.0))
                .clamp(14.0, 34.0);
                let vr = text(
                    ui.painter(),
                    pos2(er.right() - 16.0, er.bottom() - 26.0),
                    Align2::RIGHT_CENTER,
                    &v,
                    display(size),
                    t.accent,
                );
                let (resp, _) = hot(ui, vr, "resultat");
                let now = ui.input(|i| i.time);
                if resp.clicked() {
                    ui.ctx().copy_text(v.replace('\u{202f}', ""));
                    self.copied = Some(now)
                }
                if self.copied.is_some_and(|t| now - t < 1.5) {
                    text(
                        ui.painter(),
                        pos2(er.left() + 16.0, er.bottom() - 26.0),
                        Align2::LEFT_CENTER,
                        "Copié",
                        semi(13.0),
                        t.dim,
                    );
                    ui.ctx().request_repaint_after_secs(0.2)
                }
                resp.on_hover_text("Copier");
                let kw = (full.width() - 3.0 * gap) / 4.0;
                let keys = [
                    "C", "( )", "%", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3",
                    "+", "0", ",", "⌫", "=",
                ];
                for (i, k) in keys.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(
                            full.left() + (i % 4) as f32 * (kw + gap),
                            ky + (i / 4) as f32 * (kh + gap),
                        ),
                        vec2(kw, kh),
                    );
                    let (resp, h) = hot(ui, r, *k);
                    let press = fade(
                        ui.ctx(),
                        resp.id.with("p"),
                        resp.is_pointer_button_down_on(),
                        0.07,
                    );
                    let (bg, fg) = if *k == "=" {
                        (t.fill, t.on_accent)
                    } else if i % 4 == 3 || i < 3 {
                        (t.raised, t.accent)
                    } else {
                        (t.surface, t.text)
                    };
                    rr(
                        ui.painter(),
                        r.shrink(press * 2.0),
                        R_CARD,
                        bg.lerp_to_gamma(t.text, h * 0.08),
                    );
                    if *k == "⌫" {
                        text(
                            ui.painter(),
                            r.center(),
                            Align2::CENTER_CENTER,
                            ic::ARROW_LEFT,
                            icon(22.0),
                            fg,
                        );
                    } else {
                        text(
                            ui.painter(),
                            r.center(),
                            Align2::CENTER_CENTER,
                            k,
                            semi(20.0),
                            fg,
                        );
                    }
                    if resp.clicked() {
                        match *k {
                            "C" => self.expr.clear(),
                            "⌫" => {
                                self.expr.pop();
                            }
                            "=" => self.enter(),
                            "( )" => {
                                let o = self.expr.matches('(').count()
                                    > self.expr.matches(')').count()
                                    && self.expr.ends_with(|c: char| {
                                        c.is_ascii_digit() || c == ')' || c == '%'
                                    });
                                self.expr.push(if o { ')' } else { '(' })
                            }
                            k => self.expr.push_str(k),
                        }
                        to_end(ui, id, &self.expr);
                    }
                }
            });
    }
}
fn to_end(ui: &Ui, id: Id, s: &str) {
    let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    st.cursor
        .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(
            s.chars().count(),
        ))));
    TextEdit::store_state(ui.ctx(), id, st);
}
