//! Le mois et ses rendez-vous.
use super::*;
use crate::query::{self, Intent};

/// Première lettre en capitale.
fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

#[derive(Default)]
pub(super) struct Calendar {
    shift: i32,
    pub day: Option<NaiveDate>,
    note: note::Note,
    rdv: rdv::Rdv,
    seen: Option<NaiveDate>, // jour dont la liste s'est déjà placée
}
/// Un rendez-vous écrit comme on le dit. Sans date, il va au jour sélectionné.
pub(super) fn written(s: &str, sel: NaiveDate, now: DateTime<Local>) -> Option<Intent> {
    let s = s.trim();
    let plain = query::parse(s, now);
    let dated = s.contains('/')
        || sel == now.date_naive()
        || matches!(&plain, Some(Intent::Event { title, .. }) if title.split_whitespace().count() + 1 < s.split_whitespace().count());
    if dated {
        plain
    } else {
        query::parse(&format!("{s} {}", sel.format("%d/%m/%Y")), now)
    }
    .filter(|i| matches!(i, Intent::Event { .. }))
}
impl Calendar {
    pub fn writing(&self) -> bool {
        self.note.writing()
    }
}
impl Panel for Calendar {
    fn size(&self, _: &Look) -> Vec2 {
        vec2(344.0, 486.0)
    }
    fn open(&mut self, cx: &mut Cx) {
        *self = Default::default();
        crate::agendas::look(cx.s)
    }
    fn back(&mut self) -> bool {
        self.rdv.close() || self.note.close()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let now = cx.clock;
        let t = cx.t;
        let p = ui.painter().clone();
        let today = now.date_naive();
        let m0 = today.year() * 12 + today.month0() as i32 + self.shift;
        let (y, m) = (m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1);
        let away = self.shift != 0 || self.day.is_some_and(|d| d != today);
        text_clip(
            &p,
            r.min + vec2(20.0, 30.0),
            Align2::LEFT_CENTER,
            &cap(&format!("{} {y}", MONTHS[m as usize - 1])),
            display(20.0),
            t.text,
            if away {
                r.width() - 188.0
            } else {
                r.width() - 104.0
            },
        );
        if away {
            let jr =
                Rect::from_center_size(pos2(r.right() - 122.0, r.top() + 30.0), vec2(84.0, 24.0));
            let (rj, hj) = hot(ui, jr, "aujourd-hui");
            rr(&p, jr, FULL, t.surface.lerp_to_gamma(t.raised, hj));
            text(
                &p,
                jr.center(),
                Align2::CENTER_CENTER,
                "Aujourd'hui",
                semi(12.0),
                t.accent,
            );
            if rj.clicked() {
                self.shift = 0;
                self.day = Some(today);
            }
        }
        if icon_btn(
            ui,
            pos2(r.right() - 60.0, r.top() + 30.0),
            16.0,
            ic::CARET_LEFT,
            &t,
            "avant",
        )
        .clicked()
        {
            self.shift -= 1
        }
        if icon_btn(
            ui,
            pos2(r.right() - 32.0, r.top() + 30.0),
            16.0,
            ic::CARET_RIGHT,
            &t,
            "apres",
        )
        .clicked()
        {
            self.shift += 1
        }
        let (lead, n) = month_days(y, m);
        let cw = (r.width() - 32.0) / 7.0;
        for i in 0..7 {
            text(
                &p,
                pos2(r.left() + 16.0 + (i as f32 + 0.5) * cw, r.top() + 64.0),
                Align2::CENTER_CENTER,
                ["L", "M", "M", "J", "V", "S", "D"][i],
                semi(12.0),
                t.dim,
            );
        }
        let sel = self.day.unwrap_or(today);
        let weeks = (lead + n).div_ceil(7);
        let grid_r = Rect::from_min_size(
            pos2(r.left() + 12.0, r.top() + 52.0),
            vec2(r.width() - 24.0, 32.0 + weeks as f32 * 38.0),
        );
        if ui.rect_contains_pointer(grid_r) {
            self.shift -= notch(ui);
        }
        for d in 1..=n {
            let k = lead + d - 1;
            let c = pos2(
                r.left() + 16.0 + ((k % 7) as f32 + 0.5) * cw,
                r.top() + 92.0 + (k / 7) as f32 * 38.0,
            );
            let Some(date) = NaiveDate::from_ymd_opt(y, m, d) else {
                continue;
            };
            let (resp, h) = hot(ui, Rect::from_center_size(c, vec2(36.0, 36.0)), ("j", d));
            let (is, on) = (date == today, date == sel);
            p.circle_filled(
                c,
                17.0,
                if is {
                    t.fill
                } else {
                    t.raised.gamma_multiply(if on { 1.0 } else { h * 0.7 })
                },
            );
            text(
                &p,
                c,
                Align2::CENTER_CENTER,
                d,
                if is { semi(13.0) } else { regular(13.0) },
                if is { t.on_accent } else { t.text },
            );
            if cx.v.busy_days.contains(&date) {
                p.circle_filled(
                    c + vec2(0.0, 12.0),
                    2.2,
                    if is { t.on_accent } else { t.accent },
                );
            }
            if resp.clicked() {
                self.day = Some(date)
            }
        }
        // La liste monte quand le mois tient en cinq semaines, au lieu de laisser un trou.
        let y0 = r.top()
            + 84.0
            + 38.0 * glide(ui.ctx(), ui.scope_id().with("semaines"), weeks as f32, 0.18);
        p.hline(
            r.left() + 20.0..=r.right() - 20.0,
            y0,
            Stroke::new(1.0, t.line),
        );
        title(
            &p,
            pos2(r.left() + 20.0, y0 + 20.0),
            &cap(&format!(
                "{} {} {}",
                DAYS[sel.weekday().num_days_from_monday() as usize],
                sel.day(),
                MONTHS[sel.month0() as usize]
            )),
            &t,
        );
        let ev: Vec<Event> = cx.v.events.iter().filter(|e| e.on(sel)).cloned().collect();
        if ev.is_empty() {
            text(
                &p,
                pos2(r.left() + 20.0, y0 + 52.0),
                Align2::LEFT_CENTER,
                "Rien de prévu.",
                regular(13.0),
                t.dim,
            );
        }
        let list = Rect::from_min_max(
            pos2(r.left() + 16.0, y0 + 36.0),
            pos2(r.right() - 16.0, r.bottom() - 56.0),
        );
        if ev.is_empty()
            && cx.s.get().feeds.is_empty()
            && cx.chip(
                ui,
                Rect::from_min_size(pos2(list.left(), y0 + 72.0), vec2(list.width(), 32.0)),
                "Ajouter ton agenda iCloud ou Google",
                "agendas",
            )
        {
            cx.ask(Ask::Link(link::Way::Pick));
        }
        let mut u = ui.new_child(UiBuilder::new().max_rect(list).id_salt(("rdv", sel)));
        u.spacing_mut().item_spacing.y = 4.0;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                for (i, e) in ev.iter().enumerate() {
                    let (q, _) = ui.allocate_exact_size(vec2(list.width(), 32.0), Sense::hover());
                    // Aujourd'hui, la liste s'ouvre sur ce qui vient, pas sur ce qui est passé.
                    if self.seen != Some(sel) && !e.all_day && sel == today && e.ahead(now) {
                        self.seen = Some(sel);
                        ui.scroll_to_rect(q, Some(Align::Max))
                    }
                    if !ui.is_rect_visible(q) {
                        continue;
                    }
                    if self.rdv.asks(ui, q, e, cx) {
                        continue;
                    }
                    let p = ui.painter();
                    let (r0, h) = hot(ui, q, ("ev", i));
                    let end_at = e
                        .end
                        .unwrap_or_else(|| e.at + chrono::Duration::minutes(30));
                    let past = !e.all_day && (sel < today || (sel == today && end_at < now));
                    let ongoing = !e.all_day && sel == today && e.at <= now && now <= end_at;
                    rr(
                        p,
                        q,
                        R_CTRL,
                        if self.note.editing(e) {
                            t.accent.gamma_multiply(0.2)
                        } else if ongoing {
                            t.accent.gamma_multiply(0.12 + 0.10 * h)
                        } else {
                            t.raised.gamma_multiply(0.7 * h)
                        },
                    );
                    self.note.glow(p, q, &e.title, cx);
                    let bar_col = e.hue.map_or(t.accent, |h| feed_color(h, &t));
                    rr(
                        p,
                        Rect::from_min_size(q.min + vec2(8.0, 8.0), vec2(3.0, 16.0)),
                        FULL,
                        if past {
                            bar_col.gamma_multiply(0.4)
                        } else {
                            bar_col
                        },
                    );
                    let a = text(
                        p,
                        pos2(q.left() + 20.0, q.center().y),
                        Align2::LEFT_CENTER,
                        e.hour(sel),
                        semi(12.0),
                        if ongoing {
                            t.accent
                        } else if past {
                            t.dim.gamma_multiply(0.65)
                        } else {
                            t.dim
                        },
                    );
                    let x0 = (a.right() + 8.0).max(q.left() + 64.0);
                    let badge_w = if ongoing {
                        58.0
                    } else if past {
                        44.0
                    } else {
                        0.0
                    };
                    let end_w = self.rdv.tail(ui, q, e, i, h, cx);
                    let right_pad = end_w + badge_w + 4.0;
                    text_clip(
                        p,
                        pos2(x0, q.center().y),
                        Align2::LEFT_CENTER,
                        &e.title,
                        if ongoing { semi(13.0) } else { regular(13.0) },
                        if past {
                            t.dim.gamma_multiply(0.75)
                        } else {
                            t.text
                        },
                        (q.right() - x0 - right_pad).max(32.0),
                    );
                    if ongoing || past {
                        let tag_right = q.right() - end_w - 4.0;
                        text(
                            p,
                            pos2(tag_right, q.center().y),
                            Align2::RIGHT_CENTER,
                            if ongoing { "En cours" } else { "Passé" },
                            semi(10.0),
                            if ongoing {
                                t.accent
                            } else {
                                t.dim.gamma_multiply(0.7)
                            },
                        );
                    }
                    let end = e.end.filter(|_| !e.all_day);
                    if r0.clicked() && !self.note.take(e, cx) {
                        self.rdv.tell(e)
                    }
                    r0.on_hover_text(format!(
                        "{}{}{}",
                        e.title,
                        end.map_or(String::new(), |f| format!(
                            "\n{} à {}",
                            e.at.format("%H:%M"),
                            f.format("%H:%M")
                        )),
                        if e.locked {
                            ""
                        } else {
                            "\nClique pour le modifier"
                        }
                    ));
                }
            });
        let q = Rect::from_min_size(
            pos2(r.left() + 16.0, r.bottom() - 52.0),
            vec2(r.width() - 32.0, 36.0),
        );
        let told = self.note.draw(ui, &p, q, sel, cx);
        // On va voir le jour où il s'est posé.
        if let Some(Intent::Event { at, .. }) = told.noted {
            let d = at.date_naive();
            self.day = Some(d);
            self.shift =
                d.year() * 12 + d.month0() as i32 - today.year() * 12 - today.month0() as i32
        }
    }
}
