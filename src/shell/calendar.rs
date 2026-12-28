//! Le mois, déplié dans la Journée.
use super::*;
use crate::query::{self, Intent};

/// Hauteur du mois : titre, jours de la semaine, six rangées.
pub(super) const TALL: f32 = 256.0;
const ROW: f32 = 32.0;

/// Première lettre en capitale.
pub(super) fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}
/// Un rendez-vous écrit comme on le dit. Sans date, il va au jour sélectionné.
pub(super) fn written(s: &str, sel: NaiveDate, now: DateTime<Local>) -> Option<Intent> {
    // Un calcul ou un minuteur n'est pas un rendez-vous.
    match query::parse(s, now) {
        None | Some(Intent::Event { .. }) => query::said(s.trim(), now)?.place(now, sel, false),
        _ => None,
    }
}
/// Mois d'un jour, compté depuis celui d'aujourd'hui.
pub(super) fn away(day: NaiveDate, today: NaiveDate) -> i32 {
    (day.year() - today.year()) * 12 + day.month0() as i32 - today.month0() as i32
}
/// Le mois affiché, à `shift` mois d'ici. Renvoie le jour choisi.
pub(super) fn month(
    ui: &mut Ui,
    r: Rect,
    shift: &mut i32,
    sel: NaiveDate,
    cx: &Cx,
) -> Option<NaiveDate> {
    let (t, today) = (cx.t, cx.clock.date_naive());
    let p = ui.painter().clone();
    let m0 = today.year() * 12 + today.month0() as i32 + *shift;
    let (y, m) = (m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1);
    let mut pick = None;
    let top = r.top() + 16.0;
    text_clip(
        &p,
        pos2(r.left() + 12.0, top),
        Align2::LEFT_CENTER,
        &cap(&format!("{} {y}", MONTHS[m as usize - 1])),
        semi(15.0),
        t.text,
        r.width() - 184.0,
    );
    if *shift != 0 || sel != today {
        let q = Rect::from_center_size(pos2(r.right() - 114.0, top), vec2(92.0, 28.0));
        if cx.chip(ui, q, "Aujourd'hui", "aujourd-hui") {
            *shift = 0;
            pick = Some(today)
        }
    }
    for (x, g, id, by) in [
        (48.0, ic::CARET_LEFT, "mois avant", -1),
        (16.0, ic::CARET_RIGHT, "mois après", 1),
    ] {
        if icon_btn(ui, pos2(r.right() - x, top), 14.0, g, &t, id).clicked() {
            *shift += by
        }
    }
    let cw = r.width() / 7.0;
    for i in 0..7 {
        text(
            &p,
            pos2(r.left() + (i as f32 + 0.5) * cw, r.top() + 48.0),
            Align2::CENTER_CENTER,
            ["L", "M", "M", "J", "V", "S", "D"][i],
            semi(12.0),
            t.dim,
        );
    }
    let (lead, n) = month_days(y, m);
    if ui.rect_contains_pointer(r) {
        *shift -= notch(ui)
    }
    for d in 1..=n {
        let k = lead + d - 1;
        let c = pos2(
            r.left() + ((k % 7) as f32 + 0.5) * cw,
            r.top() + 64.0 + ROW * ((k / 7) as f32 + 0.5),
        );
        let Some(date) = NaiveDate::from_ymd_opt(y, m, d) else {
            continue;
        };
        let (resp, h) = hot(ui, Rect::from_center_size(c, vec2(cw, ROW)), ("j", d));
        let (is, on) = (date == today, date == sel);
        p.circle_filled(
            c,
            15.0,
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
            if is || on { semi(13.0) } else { regular(13.0) },
            if is { t.on_accent } else { t.text },
        );
        if cx.v.busy_days.contains(&date) {
            p.circle_filled(
                c + vec2(0.0, 11.0),
                2.0,
                if is { t.on_accent } else { t.accent },
            );
        }
        if resp.clicked() {
            pick = Some(date)
        }
    }
    pick
}
