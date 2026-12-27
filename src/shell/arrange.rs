//! Où vivent les barres, en images. Le choix s'applique tout de suite.
use super::*;

#[derive(Default)]
pub(super) struct Arrange;
impl Panel for Arrange {
    fn size(&self, _: &Look) -> Vec2 {
        vec2(800.0, 314.0)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        text(
            &p,
            r.min + vec2(20.0, 32.0),
            Align2::LEFT_CENTER,
            "Choisis ta disposition",
            display(20.0),
            t.text,
        );
        text(
            &p,
            r.min + vec2(20.0, 57.0),
            Align2::LEFT_CENTER,
            "Clique pour l'essayer tout de suite. Tu pourras changer dans les réglages.",
            regular(13.0),
            t.dim,
        );
        let mut c = cx.s.get().cfg.clone();
        let old = c.layout();
        let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
            r.min + vec2(16.0, 78.0),
            vec2(r.width() - 32.0, 160.0),
        )));
        crate::tools::layout_tiles(&mut u, &t, &mut c);
        let d = pressed(ui, Key::ArrowRight) as i32 - pressed(ui, Key::ArrowLeft) as i32;
        if d != 0 {
            let l = crate::tools::LAYOUTS;
            let i = l.iter().position(|x| x.0 == c.layout()).unwrap_or(0) as i32;
            c.set_layout(l[(i + d).rem_euclid(4) as usize].0)
        }
        if c.layout() != old {
            let l = c.layout();
            cx.s.set(|x| x.set_layout(l));
            ui.ctx().request_repaint()
        }
        let note = if c.low_main() {
            "La barre de ton système est rangée. Elle revient si tu repasses en haut, ou quand Lucarne se ferme."
        } else {
            "La barre de ton système reste à sa place, en bas."
        };
        text_clip(
            &p,
            pos2(r.left() + 20.0, r.bottom() - 66.0),
            Align2::LEFT_CENTER,
            note,
            regular(12.0),
            t.dim,
            r.width() - 40.0,
        );
        if cx.chip(
            ui,
            Rect::from_min_size(
                pos2(r.right() - 134.0, r.bottom() - 48.0),
                vec2(120.0, 34.0),
            ),
            "C'est bon",
            "ok disposition",
        ) || pressed(ui, Key::Enter)
        {
            cx.go(Open::None)
        }
    }
}
