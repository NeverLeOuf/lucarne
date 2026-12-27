//! Les bureaux virtuels : y aller, en retirer un, tout réunir.
use super::*;

#[derive(Default)]
pub(super) struct Desks;
impl Panel for Desks {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(380.0, 50.0 + cx.v.desks.len().min(12) as f32 * 40.0 + 54.0)
    }
    /// Aller sur un bureau, en retirer un, tout réunir : les fenêtres ne sont jamais fermées.
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let (l, w, base) = (r.left() + 16.0, r.width() - 32.0, ui.opacity());
        text(
            ui.painter(),
            pos2(l + 4.0, r.top() + 27.0),
            Align2::LEFT_CENTER,
            "Bureaux",
            semi(15.0),
            t.text,
        );
        let desks = cx.v.desks.clone();
        if desks.is_empty() {
            text(
                ui.painter(),
                pos2(r.right() - 18.0, r.top() + 27.0),
                Align2::RIGHT_CENTER,
                "KDE ne répond pas",
                regular(12.0),
                t.dim,
            );
            return;
        }
        let mut y = r.top() + 50.0;
        for (i, (id, _, on)) in desks.iter().enumerate().take(12) {
            let (q, p) = cx.rise(ui, base, Rect::from_min_size(pos2(l, y), vec2(w, 36.0)), i);
            let (spare, only) = (cx.v.spare(i), desks.len() < 2);
            let bin = Rect::from_min_max(pos2(q.right() - 92.0, q.top()), q.max);
            let (resp, h) = hot(
                ui,
                if spare || only {
                    q
                } else {
                    q.with_max_x(bin.left())
                },
                ("aller", id),
            );
            rr(&p, q, R_CTRL, t.surface.lerp_to_gamma(t.raised, h));
            if *on {
                rr(
                    &p,
                    Rect::from_min_size(q.min + vec2(5.0, 10.0), vec2(3.0, 16.0)),
                    FULL,
                    t.accent,
                )
            }
            text_clip(
                &p,
                pos2(q.left() + 16.0, q.center().y),
                Align2::LEFT_CENTER,
                &cx.v.desk_label(i),
                if *on { semi(13.0) } else { regular(13.0) },
                t.text,
                bin.left() - q.left() - 22.0,
            );
            if resp.clicked() && !on {
                cx.s.act(Action::Desktop(id.clone()))
            }
            if spare {
                text(
                    &p,
                    pos2(q.right() - 12.0, q.center().y),
                    Align2::RIGHT_CENTER,
                    "toujours prêt",
                    regular(12.0),
                    t.dim,
                );
            } else if !only {
                let (resp, h) = hot(ui, bin, ("retirer", id));
                text(
                    &p,
                    bin.center(),
                    Align2::CENTER_CENTER,
                    "Supprimer",
                    semi(12.0),
                    t.dim.lerp_to_gamma(t.warn, h),
                );
                if resp.clicked() {
                    let busy = cx.v.windows.iter().any(|w| w.desks.contains(id));
                    if busy {
                        cx.s.toast(format!(
                            "Ses fenêtres sont sur le bureau {}",
                            if i > 0 { i } else { 1 }
                        ))
                    }
                    cx.s.act(Action::DeskDrop(id.clone()));
                }
            }
            y += 40.0;
        }
        ui.set_opacity(base);
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(pos2(l, y + 6.0), vec2(w, 34.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        u.spacing_mut().item_spacing.x = 8.0;
        if !cx.v.cfg.desks_auto && button(&mut u, ic::PLUS, "Nouveau", false, &t).clicked() {
            cx.s.act(Action::DeskNew)
        }
        if desks.len() > 1 && button(&mut u, ic::STACK, "Tout réunir ici", false, &t).clicked() {
            cx.s.act(Action::DeskGather);
            cx.go(Open::None)
        }
    }
}
