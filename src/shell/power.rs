//! Mini-panneau Batterie & Énergie, ouvert depuis l'icône batterie à droite.
use super::*;

#[derive(Default)]
pub(super) struct Power;
impl Panel for Power {
    fn size(&self, _: &Look) -> Vec2 {
        vec2(320.0, 260.0)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, st) = (cx.t, cx.v.st.clone());
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let (pct, charging, has_bat) = match st.battery {
            Some((b, ch)) => (b.clamp(0.0, 1.0), ch, true),
            None => (1.0, true, false),
        };
        let low = has_bat && pct < 0.18 && !charging;
        let ico = if !has_bat || charging {
            ic::BATTERY_CHARGING
        } else if pct > 0.5 {
            ic::BATTERY_HIGH
        } else {
            ic::BATTERY_LOW
        };

        text(
            &p,
            pos2(l + 16.0, r.top() + 32.0),
            Align2::CENTER_CENTER,
            ico,
            icon_fill(22.0),
            if low { t.warn } else { t.accent },
        );
        text(
            &p,
            pos2(l + 40.0, r.top() + 24.0),
            Align2::LEFT_CENTER,
            "Énergie",
            semi(15.0),
            t.text,
        );
        text(
            &p,
            pos2(l + 40.0, r.top() + 44.0),
            Align2::LEFT_CENTER,
            if !has_bat {
                "Branché sur secteur"
            } else if charging {
                "En charge"
            } else if low {
                "Batterie faible"
            } else {
                "Sur batterie"
            },
            regular(12.0),
            if low { t.warn } else { t.dim },
        );
        if has_bat {
            text(
                &p,
                pos2(l + w, r.top() + 32.0),
                Align2::RIGHT_CENTER,
                format!("{:.0} %", pct * 100.0),
                display(20.0),
                if low { t.warn } else { t.text },
            );
        }

        let mut y = r.top() + 64.0;
        let bar = Rect::from_min_size(pos2(l, y), vec2(w, 8.0));
        rr(&p, bar, FULL, t.raised);
        let smooth = glide(ui.ctx(), ui.scope_id().with("bat"), pct, 0.3);
        rr(
            &p,
            bar.with_max_x(lerp(bar.left()..=bar.right(), smooth.clamp(0.05, 1.0))),
            FULL,
            if low { t.warn } else { t.fill },
        );
        y += 24.0;

        // Rester éveillé
        let awake = cx.v.awake;
        let mut r1 = Rect::from_min_size(pos2(l, y), vec2(w, 48.0));
        let (resp1, h1) = tap(ui, &mut r1, "energie eveille");
        rr(&p, r1, R_CARD, t.raised.gamma_multiply(0.55 * h1));
        text(
            &p,
            pos2(r1.left() + 12.0, r1.center().y - 8.0),
            Align2::LEFT_CENTER,
            "Rester éveillé",
            semi(13.0),
            t.text,
        );
        text(
            &p,
            pos2(r1.left() + 12.0, r1.center().y + 10.0),
            Align2::LEFT_CENTER,
            "Empêche la mise en veille",
            regular(12.0),
            t.dim,
        );
        let k1 = fade(ui.ctx(), resp1.id.with("on"), awake, 0.16);
        switch(
            &p,
            Rect::from_center_size(pos2(r1.right() - 28.0, r1.center().y), vec2(42.0, 24.0)),
            k1,
            &t,
        );
        if resp1.clicked() {
            cx.s.get().awake = !awake;
            cx.s.act(Action::Awake(!awake));
        }
        y += 56.0;

        // Mode économe
        let frugal = cx.v.cfg.frugal();
        let mut r2 = Rect::from_min_size(pos2(l, y), vec2(w, 48.0));
        let (resp2, h2) = tap(ui, &mut r2, "energie econome");
        rr(&p, r2, R_CARD, t.raised.gamma_multiply(0.55 * h2));
        text(
            &p,
            pos2(r2.left() + 12.0, r2.center().y - 8.0),
            Align2::LEFT_CENTER,
            "Mode économe",
            semi(13.0),
            t.text,
        );
        text(
            &p,
            pos2(r2.left() + 12.0, r2.center().y + 10.0),
            Align2::LEFT_CENTER,
            "Moins d'effets, plus d'autonomie",
            regular(12.0),
            t.dim,
        );
        let k2 = fade(ui.ctx(), resp2.id.with("on"), frugal, 0.16);
        switch(
            &p,
            Rect::from_center_size(pos2(r2.right() - 28.0, r2.center().y), vec2(42.0, 24.0)),
            k2,
            &t,
        );
        if resp2.clicked() {
            cx.s.set(|c| c.set_frugal(!frugal));
        }
        y += 60.0;

        // Actions d'alimentation
        let cw = (w - 8.0) / 2.0;
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l, y), vec2(cw, 32.0)),
            "Verrouiller",
            "bat verr",
        ) {
            cx.go(Open::None);
            cx.s.act(Action::Lock);
        }
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l + cw + 8.0, y), vec2(cw, 32.0)),
            if cfg!(target_os = "linux") {
                "Éteindre…"
            } else {
                "Veille"
            },
            "bat eteindre",
        ) {
            cx.go(Open::None);
            cx.s.act(if cfg!(target_os = "linux") {
                Action::Power("promptAll")
            } else {
                Action::Suspend
            });
        }
    }
}
