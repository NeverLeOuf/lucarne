//! Mini-panneau Réseau & Wi-Fi, ouvert depuis l'icône réseau à droite.
use super::*;

#[derive(Default)]
pub(super) struct Net;
impl Panel for Net {
    fn size(&self, cx: &Look) -> Vec2 {
        let extra = if cx.v.st.wifi.is_some() { 56.0 } else { 0.0 };
        vec2(320.0, 176.0 + extra)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, st) = (cx.t, cx.v.st.clone());
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let (g, label) = cx.v.net();
        let on = st.wifi.unwrap_or(!st.net_name.is_empty());

        text(
            &p,
            pos2(l + 16.0, r.top() + 32.0),
            Align2::CENTER_CENTER,
            g,
            icon_fill(22.0),
            if on { t.accent } else { t.dim },
        );
        text_clip(
            &p,
            pos2(l + 40.0, r.top() + 24.0),
            Align2::LEFT_CENTER,
            if st.wifi.is_some() {
                "Wi-Fi"
            } else {
                "Réseau"
            },
            semi(15.0),
            t.text,
            w - 48.0,
        );
        text_clip(
            &p,
            pos2(l + 40.0, r.top() + 44.0),
            Align2::LEFT_CENTER,
            &label,
            regular(12.0),
            t.dim,
            w - 48.0,
        );

        let mut y = r.top() + 64.0;
        hrule(&p, Rangef::new(l, l + w), y, &t);
        y += 12.0;

        if let Some(wifi) = st.wifi {
            let mut row = Rect::from_min_size(pos2(l, y), vec2(w, 44.0));
            let (resp, h) = tap(ui, &mut row, "wifi bascule");
            rr(&p, row, R_CARD, t.raised.gamma_multiply(0.55 * h));
            text(
                &p,
                pos2(row.left() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                if wifi {
                    "Wi-Fi activé"
                } else {
                    "Wi-Fi désactivé"
                },
                semi(13.0),
                t.text,
            );
            let k = fade(ui.ctx(), resp.id.with("on"), wifi, 0.16);
            switch(
                &p,
                Rect::from_center_size(pos2(row.right() - 28.0, row.center().y), vec2(42.0, 24.0)),
                k,
                &t,
            );
            if resp.clicked() {
                cx.s.get().status.wifi = Some(!wifi);
                cx.s.act(Action::Wifi(!wifi));
            }
            y += 56.0;
        }

        // Débits instantanés discrets (tabular-nums).
        let down = cx.v.down.last().copied().unwrap_or(0.0) as u64;
        let up = cx.v.up.last().copied().unwrap_or(0.0) as u64;
        let half = (w - 8.0) / 2.0;
        for (i, (ico, title_s, val)) in [
            (ic::ARROW_DOWN, "Réception", format!("{}/s", human(down))),
            (ic::ARROW_UP, "Envoi", format!("{}/s", human(up))),
        ]
        .into_iter()
        .enumerate()
        {
            let q = Rect::from_min_size(pos2(l + i as f32 * (half + 8.0), y), vec2(half, 44.0));
            rr(&p, q, R_CARD, t.surface);
            text(
                &p,
                pos2(q.left() + 16.0, q.center().y),
                Align2::CENTER_CENTER,
                ico,
                icon(14.0),
                t.accent,
            );
            text(
                &p,
                pos2(q.left() + 32.0, q.top() + 14.0),
                Align2::LEFT_CENTER,
                title_s,
                regular(12.0),
                t.dim,
            );
            text(
                &p,
                pos2(q.left() + 32.0, q.bottom() - 14.0),
                Align2::LEFT_CENTER,
                val,
                semi(12.0),
                t.text,
            );
        }
        y += 56.0;

        let cw = (w - 8.0) / 2.0;
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l, y), vec2(cw, 32.0)),
            "Réglages réseau",
            "wifi reg",
        ) {
            cx.go(Open::None);
            cx.s.act(Action::SystemSettings("wifi"));
        }
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l + cw + 8.0, y), vec2(cw, 32.0)),
            "Tous les contrôles",
            "wifi rapide",
        ) {
            cx.go(Open::Quick);
        }
    }
}
