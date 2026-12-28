//! Menu contextuel (clic droit) sur la pilule ou la barre : réglages, Studio, visibilité et Quitter Lucarne.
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
    fn size(&self, _: &Look) -> Vec2 {
        // 5 actions (5×36) + filet (12) + 2 bascules (2×40) + filet (12) + Quitter (48) + marges (24)
        vec2(272.0, 356.0)
    }
    fn from(&self) -> Option<Slot> {
        Some(self.anchor)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 12.0, r.width() - 24.0);
        let mut y = r.top() + 12.0;

        let mut row = Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
        let (r_ed, h_ed) = tap(ui, &mut row, "menu-reorganiser");
        rr(&p, row, R_CTRL, t.raised.gamma_multiply(0.7 * h_ed));
        text(
            &p,
            pos2(row.left() + 18.0, row.center().y),
            Align2::CENTER_CENTER,
            ic::ARROWS_DOWN_UP,
            icon(18.0),
            t.accent,
        );
        text(
            &p,
            pos2(row.left() + 38.0, row.center().y),
            Align2::LEFT_CENTER,
            if cx.edit_widgets {
                "Terminer la réorganisation"
            } else {
                "Réorganiser les widgets"
            },
            semi(13.0),
            t.text,
        );
        if r_ed.clicked() {
            if !cx.edit_widgets && cx.v.cfg.studio.is_empty() {
                cx.go(Open::Studio);
            } else {
                cx.ask(Ask::EditWidgets(!cx.edit_widgets));
                cx.go(Open::None);
            }
        }
        y += 36.0;

        let actions = [
            (
                ic::APP_WINDOW,
                "Toutes les applications",
                Open::Launcher,
                "menu-lanceur",
            ),
            (
                ic::SLIDERS_HORIZONTAL,
                "Contrôles rapides",
                Open::Quick,
                "menu-rapide",
            ),
            (
                ic::SQUARES_FOUR,
                "Widget Studio",
                Open::Studio,
                "menu-studio",
            ),
            (ic::GEAR_SIX, "Réglages", Open::Prefs, "menu-reglages"),
        ];
        for (g, label, target, id) in actions {
            let mut row = Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
            let (resp, h) = tap(ui, &mut row, id);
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
                cx.go(target);
            }
            y += 36.0;
        }

        y += 6.0;
        hrule(&p, Rangef::new(l + 4.0, l + w - 4.0), y, &t);
        y += 6.0;

        // Bascule « Toujours visible » (fixe sauf plein écran) <-> « Masquage auto ».
        let fixed =
            cx.v.cfg.mode == Show::Fixed && (!cx.v.cfg.split || cx.v.cfg.pill_mode == Show::Fixed);
        let mut vis_row = Rect::from_min_size(pos2(l, y), vec2(w, 40.0));
        let (r_vis, h_vis) = tap(ui, &mut vis_row, "menu-toujours");
        rr(&p, vis_row, R_CTRL, t.raised.gamma_multiply(0.7 * h_vis));
        text(
            &p,
            pos2(vis_row.left() + 18.0, vis_row.center().y),
            Align2::CENTER_CENTER,
            if fixed { ic::EYE } else { ic::EYE_SLASH },
            icon(18.0),
            if fixed { t.accent } else { t.dim },
        );
        text(
            &p,
            pos2(vis_row.left() + 38.0, vis_row.center().y),
            Align2::LEFT_CENTER,
            "Toujours visible",
            semi(13.0),
            t.text,
        );
        let k_vis = fade(ui.ctx(), r_vis.id.with("on"), fixed, 0.16);
        switch(
            &p,
            Rect::from_center_size(
                pos2(vis_row.right() - 24.0, vis_row.center().y),
                vec2(38.0, 22.0),
            ),
            k_vis,
            &t,
        );
        if r_vis.clicked() {
            let next = if fixed { Show::Dodge } else { Show::Fixed };
            cx.s.set(|c| {
                c.mode = next;
                if c.split {
                    c.pill_mode = next;
                }
            });
        }
        y += 40.0;

        // Mode discret (Zen) : tout cacher jusqu'au retour au bord.
        let zen = cx.v.zen;
        let mut zen_row = Rect::from_min_size(pos2(l, y), vec2(w, 40.0));
        let (r_zen, h_zen) = tap(ui, &mut zen_row, "menu-zen");
        rr(&p, zen_row, R_CTRL, t.raised.gamma_multiply(0.7 * h_zen));
        text(
            &p,
            pos2(zen_row.left() + 18.0, zen_row.center().y),
            Align2::CENTER_CENTER,
            ic::MOON_STARS,
            icon(18.0),
            if zen { t.accent } else { t.dim },
        );
        text(
            &p,
            pos2(zen_row.left() + 38.0, zen_row.center().y),
            Align2::LEFT_CENTER,
            "Masquer tout (Zen)",
            semi(13.0),
            t.text,
        );
        let k_zen = fade(ui.ctx(), r_zen.id.with("on"), zen, 0.16);
        switch(
            &p,
            Rect::from_center_size(
                pos2(zen_row.right() - 24.0, zen_row.center().y),
                vec2(38.0, 22.0),
            ),
            k_zen,
            &t,
        );
        if r_zen.clicked() {
            cx.s.get().zen = !zen;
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
            "Restaure la barre du système",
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
