//! Mini-panneau Bluetooth & casque, ouvert depuis l'icône Bluetooth à droite.
use super::*;

#[derive(Default)]
pub(super) struct Bluetooth;
impl Panel for Bluetooth {
    fn size(&self, cx: &Look) -> Vec2 {
        if cx.v.st.bt_off {
            return vec2(320.0, 208.0);
        }
        let toggle = if cx.v.st.bt.is_some() { 56.0 } else { 0.0 };
        vec2(320.0, 232.0 + toggle)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, st) = (cx.t, cx.v.st.clone());
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let on = st.bt == Some(true);
        let sub = match (&st.bt_dev, st.bt) {
            _ if st.bt_off => "Service arrêté".into(),
            (Some((n, Some(b))), _) => format!("{n} · {b} %"),
            (Some((n, None)), _) => n.clone(),
            (None, Some(true)) => "Activé · Aucun appareil".into(),
            (None, Some(false)) => "Désactivé".into(),
            (None, None) => "Aucun adaptateur détecté".into(),
        };

        text(
            &p,
            pos2(l + 16.0, r.top() + 32.0),
            Align2::CENTER_CENTER,
            if st.bt_dev.is_some() {
                ic::HEADPHONES
            } else if on {
                ic::BLUETOOTH
            } else {
                ic::BLUETOOTH_SLASH
            },
            icon_fill(22.0),
            if on { t.accent } else { t.dim },
        );
        text(
            &p,
            pos2(l + 40.0, r.top() + 24.0),
            Align2::LEFT_CENTER,
            "Bluetooth",
            semi(15.0),
            t.text,
        );
        text_clip(
            &p,
            pos2(l + 40.0, r.top() + 44.0),
            Align2::LEFT_CENTER,
            &sub,
            regular(12.0),
            t.dim,
            w - 48.0,
        );

        let mut y = r.top() + 64.0;
        hrule(&p, Rangef::new(l, l + w), y, &t);
        y += 12.0;

        // Un clic lance l'activation ; elle a réussi quand le service répond, échoué quand l'interrupteur retombe.
        if st.bt_off {
            let busy = st.bt == Some(true);
            for (i, m) in [
                "Le service du système qui le gère est éteint :",
                "aucun appareil ne peut se connecter.",
            ]
            .into_iter()
            .enumerate()
            {
                let at = pos2(l, y + 8.0 + i as f32 * 20.0);
                text_clip(&p, at, Align2::LEFT_CENTER, m, regular(13.0), t.text, w);
            }
            y += 48.0;
            let mut q = Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
            let (resp, h) = tap(ui, &mut q, "bt activer");
            let (back, fore) = if busy {
                (t.raised, t.dim)
            } else {
                (t.fill.lerp_to_gamma(t.text, 0.14 * h), t.on_accent)
            };
            rr(&p, q, R_CTRL, back);
            let say = if busy {
                "Activation…"
            } else {
                "Activer le Bluetooth"
            };
            text(&p, q.center(), Align2::CENTER_CENTER, say, semi(13.0), fore);
            if resp.clicked() && !busy {
                cx.s.get().status.bt = Some(true);
                cx.s.act(Action::Bluetooth(true));
            }
            text_clip(
                &p,
                pos2(l, y + 52.0),
                Align2::LEFT_CENTER,
                "Mot de passe demandé ; il restera actif ensuite.",
                regular(12.0),
                t.dim,
                w,
            );
            return;
        }

        if let Some(bt) = st.bt {
            let mut row = Rect::from_min_size(pos2(l, y), vec2(w, 44.0));
            let (resp, h) = tap(ui, &mut row, "bt bascule");
            rr(&p, row, R_CARD, t.raised.gamma_multiply(0.55 * h));
            text(
                &p,
                pos2(row.left() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                if bt {
                    "Bluetooth activé"
                } else {
                    "Bluetooth désactivé"
                },
                semi(13.0),
                t.text,
            );
            let k = fade(ui.ctx(), resp.id.with("on"), bt, 0.16);
            switch(
                &p,
                Rect::from_center_size(pos2(row.right() - 28.0, row.center().y), vec2(42.0, 24.0)),
                k,
                &t,
            );
            if resp.clicked() {
                cx.s.get().status.bt = Some(!bt);
                cx.s.act(Action::Bluetooth(!bt));
            }
            y += 56.0;
        }

        // Carte de l'appareil connecté.
        let card = Rect::from_min_size(pos2(l, y), vec2(w, 48.0));
        rr(&p, card, R_CARD, t.surface);
        if let Some((name, bat)) = &st.bt_dev {
            let (resp, h) = hot(ui, card, "bt appareil");
            if h > 0.01 {
                rr(&p, card, R_CARD, t.raised.gamma_multiply(0.7 * h));
            }
            text(
                &p,
                pos2(card.left() + 20.0, card.center().y),
                Align2::CENTER_CENTER,
                ic::HEADPHONES,
                icon_fill(18.0),
                t.accent,
            );
            text_clip(
                &p,
                pos2(card.left() + 40.0, card.center().y - 8.0),
                Align2::LEFT_CENTER,
                name,
                semi(13.0),
                t.text,
                w - 104.0,
            );
            text_clip(
                &p,
                pos2(card.left() + 40.0, card.center().y + 10.0),
                Align2::LEFT_CENTER,
                "Connecté · Cliquer pour les sorties audio",
                regular(12.0),
                t.dim.lerp_to_gamma(t.accent, h),
                w - 104.0,
            );
            if let Some(b) = bat {
                text(
                    &p,
                    pos2(card.right() - 12.0, card.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{b} %"),
                    semi(12.0),
                    if *b < 20 { t.warn } else { t.accent },
                );
            }
            if resp.clicked() {
                cx.go(Open::Sound);
            }
        } else {
            let (resp, h) = hot(ui, card, "bt associer");
            if h > 0.01 {
                rr(&p, card, R_CARD, t.raised.gamma_multiply(0.7 * h));
            }
            text_clip(
                &p,
                card.center(),
                Align2::CENTER_CENTER,
                "Aucun appareil · Cliquer pour associer",
                regular(12.0),
                t.dim.lerp_to_gamma(t.accent, h),
                w - 24.0,
            );
            if resp.clicked() {
                cx.go(Open::None);
                cx.s.act(Action::SystemSettings("bluetooth"));
            }
        }
        y += 56.0;

        // Option simple : bascule automatique du son sur le casque.
        let follow = cx.v.cfg.headset;
        let mut hrow = Rect::from_min_size(pos2(l, y), vec2(w, 44.0));
        let (resp, h) = tap(ui, &mut hrow, "suivre casque");
        rr(&p, hrow, R_CARD, t.raised.gamma_multiply(0.55 * h));
        text(
            &p,
            pos2(hrow.left() + 12.0, hrow.center().y),
            Align2::LEFT_CENTER,
            "Le son suit le casque",
            semi(13.0),
            t.text,
        );
        let k = fade(ui.ctx(), resp.id.with("on"), follow, 0.16);
        switch(
            &p,
            Rect::from_center_size(pos2(hrow.right() - 28.0, hrow.center().y), vec2(42.0, 24.0)),
            k,
            &t,
        );
        if resp.clicked() {
            cx.s.set(|c| c.headset = !follow);
        }
        y += 56.0;

        let cw = (w - 8.0) / 2.0;
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l, y), vec2(cw, 32.0)),
            "Réglages Bluetooth",
            "bt reg",
        ) {
            cx.go(Open::None);
            cx.s.act(Action::SystemSettings("bluetooth"));
        }
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l + cw + 8.0, y), vec2(cw, 32.0)),
            "Sorties audio",
            "bt son",
        ) {
            cx.go(Open::Sound);
        }
    }
}
