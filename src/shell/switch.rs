//! Changer de fenêtre.
use super::{picker::HEAD, *};
use crate::index;

#[derive(Default)]
pub(super) struct Switch {
    pub pick: Picker,
    pub held: bool, // ouvert touche tenue : la relâcher choisit
}
impl Switch {
    fn wins(&self, v: &View) -> Vec<Win> {
        v.windows
            .iter()
            .filter(|w| {
                self.pick.q.is_empty()
                    || index::fuzzy(
                        &format!(
                            "{} {}",
                            w.title,
                            find_app(&v.apps, &w.app).map_or("", |a| &a.name)
                        ),
                        &self.pick.q,
                    )
                    .is_some()
            })
            .take(12)
            .cloned()
            .collect()
    }
}
impl Panel for Switch {
    fn size(&self, cx: &Look) -> Vec2 {
        let n = self.wins(cx.v).len().max(1);
        vec2(
            (n.clamp(3, 6) as f32 * 148.0 + 24.0).max(468.0),
            HEAD + n.div_ceil(6) as f32 * 132.0 + 12.0,
        )
    }
    fn open(&mut self, _: &mut Cx) {
        self.pick = Default::default()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        if ui.is_enabled() {
            let d = ui.input_mut(|i| {
                i.count_and_consume_key(Modifiers::NONE, Key::Tab) as i32
                    + i.count_and_consume_key(Modifiers::NONE, Key::ArrowRight) as i32
                    - i.count_and_consume_key(Modifiers::SHIFT, Key::Tab) as i32
                    - i.count_and_consume_key(Modifiers::NONE, Key::ArrowLeft) as i32
            });
            self.pick.sel += d;
        }
        let enter = self.pick.field(
            ui,
            Rect::from_min_size(r.min, vec2(r.width(), HEAD)),
            "Nom de la fenêtre…",
            ic::STACK,
            cx,
        );
        let w = self.wins(cx.v);
        if cx.open == Open::Switch {
            cx.peek.ask_thumbs(ui.ctx(), &w, 1.5, cx.look.s, cx.look.v)
        }
        self.pick.clamp(w.len(), usize::MAX);
        let mut go = (enter && ui.is_enabled()).then_some(self.pick.sel as usize);
        if self.held && !cx.held {
            self.held = false;
            go = Some(self.pick.sel as usize)
        }
        if w.is_empty() {
            text(
                ui.painter(),
                pos2(r.center().x, r.top() + HEAD + 50.0),
                Align2::CENTER_CENTER,
                "Aucune fenêtre",
                regular(13.0),
                t.dim,
            );
        }
        for (i, x) in w.iter().enumerate() {
            let c = Rect::from_min_size(
                pos2(
                    r.left() + 16.0 + (i % 6) as f32 * 148.0,
                    r.top() + HEAD + (i / 6) as f32 * 132.0,
                ),
                vec2(140.0, 124.0),
            );
            let (resp, h) = hot(ui, c, ("carte", &x.id));
            let on = fade(
                ui.ctx(),
                resp.id.with("on"),
                i as i32 == self.pick.sel,
                0.14,
            );
            let p = ui.painter().clone();
            rr(
                &p,
                c,
                R_CARD,
                t.surface
                    .gamma_multiply(0.5 + 0.5 * h)
                    .lerp_to_gamma(t.raised, on),
            );
            if on > 0.0 {
                p.rect_stroke(
                    c,
                    CornerRadius::same(R_CARD as u8),
                    Stroke::new(2.0, t.accent.gamma_multiply(on)),
                    StrokeKind::Inside,
                );
            }
            let a = find_app(&cx.v.apps, &x.app);
            let (key, name) = (
                x.icon_key(a),
                a.map_or_else(
                    || {
                        search::TOOLS
                            .iter()
                            .find(|t| x.app.ends_with(&format!("lucarne-{}", t.0)))
                            .map_or_else(
                                || {
                                    x.app
                                        .rsplit(['\\', '/'])
                                        .next()
                                        .unwrap_or_default()
                                        .to_owned()
                                },
                                |t| t.1.into(),
                            )
                    },
                    |a| a.name.clone(),
                ),
            );
            if cx.v.cfg.previews && cx.peek.thumb(ui.ctx(), &x.id, cx.look.s).is_some() {
                extras::window_card(
                    ui,
                    Rect::from_center_size(
                        pos2(c.center().x, c.top() + 43.0),
                        vec2(124.0, 72.0) + Vec2::splat(4.0 * on),
                    ),
                    x,
                    &key,
                    &name,
                    cx,
                )
            } else {
                app_icon(
                    &p,
                    Rect::from_center_size(
                        pos2(c.center().x, c.top() + 42.0),
                        Vec2::splat(44.0 + 5.0 * on),
                    ),
                    cx.img,
                    &key,
                    &name,
                    &t,
                )
            }
            text_clip(
                &p,
                pos2(c.center().x, c.bottom() - 36.0),
                Align2::CENTER_CENTER,
                &name,
                semi(13.0),
                t.text,
                124.0,
            );
            text_clip(
                &p,
                pos2(c.center().x, c.bottom() - 18.0),
                Align2::CENTER_CENTER,
                &x.title,
                regular(12.0),
                t.dim,
                124.0,
            );
            if resp.clicked() {
                go = Some(i)
            }
            if resp.middle_clicked() {
                cx.s.act(Action::CloseWin(x.id.clone()))
            }
        }
        if let Some(x) = go.and_then(|i| w.get(i)) {
            cx.s.act(Action::Focus(x.id.clone()))
        }
        if go.is_some() {
            cx.go(Open::None)
        }
    }
}
