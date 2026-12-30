//! Menu contextuel (clic droit) sur la pilule ou la barre : réglages, visibilité et Quitter Lucarne.
use super::*;

pub(super) struct BarMenu {
    pub anchor: Slot,
}
impl Default for BarMenu {
    fn default() -> Self {
        Self { anchor: Slot::Pill }
    }
}

impl Panel for BarMenu {
    fn size(&self, cx: &Look) -> Vec2 {
        // 3 actions (3×36) + filet (12) + 2 bascules (2×40) + filet (12) + Quitter (48) + marges (24)
        let offer = if welcome::beside(&cx.v.cfg) {
            36.0
        } else {
            0.0
        };
        vec2(272.0, 284.0 + offer)
    }
    fn from(&self) -> Option<Slot> {
        Some(self.anchor)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 12.0, r.width() - 24.0);
        let mut y = r.top() + 12.0;

        let actions = [
            (ic::SQUARES_FOUR, "Tes applications"),
            (ic::SLIDERS_HORIZONTAL, "Contrôles"),
            (ic::GEAR_SIX, "Réglages"),
        ];
        // Encore à côté de la barre du système : la porte reste ouverte, sans que rien ne la rappelle.
        let offer = welcome::beside(&cx.v.cfg).then_some((ic::LAYOUT, crate::knobs::TASKBAR));
        for (i, (g, label)) in actions.into_iter().chain(offer).enumerate() {
            let mut row = Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
            let (resp, h) = tap(ui, &mut row, label);
            rr(&p, row, R_CTRL, t.raised.gamma_multiply(0.7 * h));
            text(
                &p,
                pos2(row.left() + 18.0, row.center().y),
                Align2::CENTER_CENTER,
                g,
                icon(18.0),
                t.accent,
            );
            text(
                &p,
                pos2(row.left() + 38.0, row.center().y),
                Align2::LEFT_CENTER,
                label,
                semi(13.0),
                t.text,
            );
            if resp.clicked() {
                match i {
                    0 => cx.ask(Ask::Apps),
                    1 => cx.ask(Ask::Hub(hub::CONTROLS)),
                    2 => cx.go(Open::Prefs),
                    _ => {
                        cx.s.set(|c| c.hide_taskbar = true);
                        cx.go(Open::None)
                    }
                }
            }
            y += 36.0;
        }

        y += 6.0;
        hrule(&p, Rangef::new(l + 4.0, l + w - 4.0), y, &t);
        y += 6.0;

        // Bascule « Toujours visible » (fixe sauf plein écran) <-> « Masquage auto ».
        let fixed = cx.v.cfg.mode == Show::Fixed && cx.v.cfg.pill_mode == Show::Fixed;
        let row = Rect::from_min_size(pos2(l, y), vec2(w, 40.0));
        let eye = if fixed { ic::EYE } else { ic::EYE_SLASH };
        if switch_row(
            ui,
            row,
            Some(eye),
            "Toujours visible",
            fixed,
            &t,
            "menu-toujours",
        ) {
            let next = if fixed { Show::Dodge } else { Show::Fixed };
            cx.s.set(|c| {
                (c.mode, c.pill_mode) = (next, next);
            });
        }
        y += 40.0;

        // Mode discret (Zen) : tout cacher jusqu'au retour au bord.
        let zen = cx.v.zen;
        let row = Rect::from_min_size(pos2(l, y), vec2(w, 40.0));
        let moon = Some(ic::MOON_STARS);
        if switch_row(ui, row, moon, "Masquer tout (Zen)", zen, &t, "menu-zen") {
            cx.s.hush(!zen);
            cx.go(Open::None);
        }
        y += 40.0;

        y += 6.0;
        hrule(&p, Rangef::new(l + 4.0, l + w - 4.0), y, &t);
        y += 6.0;

        // Action critique et évidente : Quitter Lucarne (restaure automatiquement la barre du système).
        let mut quit_row = Rect::from_min_size(pos2(l, y), vec2(w, 48.0));
        let (r_quit, h_quit) = tap(ui, &mut quit_row, "menu-quitter");
        rr(
            &p,
            quit_row,
            R_CTRL,
            t.warn.gamma_multiply(0.10 + 0.14 * h_quit),
        );
        text(
            &p,
            pos2(quit_row.left() + 18.0, quit_row.center().y),
            Align2::CENTER_CENTER,
            ic::SIGN_OUT,
            icon(18.0),
            t.warn,
        );
        text(
            &p,
            pos2(quit_row.left() + 38.0, quit_row.center().y - 8.0),
            Align2::LEFT_CENTER,
            "Quitter Lucarne",
            semi(13.0),
            t.warn.lerp_to_gamma(t.text, 0.25 * (1.0 - h_quit)),
        );
        text(
            &p,
            pos2(quit_row.left() + 38.0, quit_row.center().y + 10.0),
            Align2::LEFT_CENTER,
            if cx.v.cfg.hide_taskbar {
                "Restaure la barre du système"
            } else {
                "Ta barre habituelle reste là"
            },
            regular(12.0),
            t.dim,
        );
        if r_quit.clicked() {
            cx.s.update(|d| {
                d.cmds.push(Cmd::Quit);
                true
            });
            cx.go(Open::None);
        }
    }
}
