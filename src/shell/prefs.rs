//! Les réglages, au milieu de l'écran : la même page que dans leur fenêtre.
use super::*;

#[derive(Default)]
pub(super) struct Prefs {
    pub page: Option<crate::tools::Prefs>,
}
impl Panel for Prefs {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(560.0, 640.0f32.min(cx.high - 2.0 * (cx.band + 8.0) - BACK))
    }
    fn open(&mut self, cx: &mut Cx) {
        self.page = Some(crate::tools::Prefs::new(cx.s))
    }
    fn shut(&mut self) {
        self.page = None
    }
    fn back(&mut self) -> bool {
        self.page.as_mut().is_some_and(|p| p.back())
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, _: &mut Cx) {
        let Some(p) = &mut self.page else { return };
        let clip = ui.clip_rect();
        let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(18.0, 16.0))));
        c.set_clip_rect(clip);
        p.body(&mut c, true);
    }
}
