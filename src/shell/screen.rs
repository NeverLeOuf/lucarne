//! Mini-panneau Temps d'écran : répartition du jour par catégorie, 100 % local, oublié chaque nuit.
use super::*;
use crate::screen::spent;

const ROW: f32 = 48.0;

pub(super) struct Screen {
    pub anchor: Slot,
}
impl Default for Screen {
    fn default() -> Self {
        Self {
            anchor: Slot::Status,
        }
    }
}
impl Panel for Screen {
    fn size(&self, cx: &Look) -> Vec2 {
        let kinds = cx.v.day.kinds().len();
        let body = if kinds == 0 {
            112.0
        } else {
            kinds as f32 * ROW + 8.0
        };
        vec2(348.0, 72.0 + body + 48.0)
    }
    fn from(&self) -> Option<Slot> {
        Some(self.anchor)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let day = cx.v.day.clone();
        let (l, w, base) = (r.left() + 16.0, r.width() - 32.0, ui.opacity());
        let p = ui.painter().clone();
        text(
            &p,
            pos2(l + 12.0, r.top() + 32.0),
            Align2::CENTER_CENTER,
            ic::HOURGLASS,
            icon_fill(22.0),
            t.accent,
        );
        text(
            &p,
            pos2(l + 32.0, r.top() + 32.0),
            Align2::LEFT_CENTER,
            "Temps d'écran",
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
        hrule(&p, Rangef::new(l, l + w), r.top() + 56.0, &t);

        let all = day.kinds();
        let y = r.top() + 72.0;
        if all.is_empty() {
            let active = cx.v.cfg.studio.contains(&Module::ScreenTime);
            let msg = if active {
                "Le suivi vient de commencer. Tes catégories (Internet, Code, Messages…) apparaîtront dès la première minute active."
            } else {
                "Active le module Temps d'écran dans ta barre pour suivre tes catégories du jour, 100 % sur ce PC."
            };
            let g = p.layout(msg.into(), regular(12.0), t.dim, w);
            p.galley(pos2(l, y + 4.0), g, t.dim);
            let act_r = Rect::from_min_size(pos2(l, y + 66.0), vec2(w, 32.0));
            if !active {
                if cx.chip(ui, act_r, "Activer dans la barre", "ecran activer") {
                    cx.s.set(|c| {
                        if !c.studio.contains(&Module::ScreenTime) {
                            c.studio.push(Module::ScreenTime);
                        }
                    });
                }
            } else if cx.chip(ui, act_r, "Organiser mes widgets", "ecran studio") {
                cx.go(Open::Studio);
            }
        } else {
            let most = all.first().map_or(1, |k| k.1).max(1);
            for (i, (k, secs, top)) in all.into_iter().enumerate() {
                let q = Rect::from_min_size(pos2(l, y + i as f32 * ROW), vec2(w, ROW));
                let (q, p) = cx.rise(ui, base, q, i);
                let a = text(
                    &p,
                    pos2(l, q.top() + 10.0),
                    Align2::LEFT_CENTER,
                    k.title(),
                    semi(13.0),
                    t.text,
                );
                let b = text(
                    &p,
                    pos2(l + w, q.top() + 10.0),
                    Align2::RIGHT_CENTER,
                    spent(secs),
                    semi(12.0),
                    t.text,
                );
                let room = (b.left() - a.right() - 16.0).max(0.0);
                if room > 24.0 {
                    text_clip(
                        &p,
                        pos2(a.right() + 8.0, q.top() + 10.0),
                        Align2::LEFT_CENTER,
                        top,
                        regular(12.0),
                        t.dim,
                        room,
                    );
                }
                let bar = Rect::from_min_size(pos2(l, q.top() + 26.0), vec2(w, 4.0));
                rr(&p, bar, FULL, t.raised);
                rr(
                    &p,
                    bar.with_max_x(l + (w * secs as f32 / most as f32).max(4.0)),
                    FULL,
                    t.fill,
                );
            }
        }
        ui.set_opacity(base);
        text_clip(
            &p,
            pos2(l, cx.brim - 24.0),
            Align2::LEFT_CENTER,
            "Compté sur ce PC seulement, oublié chaque nuit.",
            regular(12.0),
            t.dim,
            w,
        );
    }
}
