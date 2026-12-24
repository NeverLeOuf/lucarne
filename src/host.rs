//! Hôte en fenêtre (Windows, et repli Linux sans layer-shell) : une bande transparente
//! toujours au-dessus, agrandie seulement quand un panneau s'ouvre.
use crate::{shell::{BAR, HEIGHT, Shell}, state::*};
use egui::{ViewportCommand as V, pos2, vec2};

struct Host { shell: Shell, s: S, tall: bool, kb: bool, bottom: Option<(bool, bool)>, screen: egui::Vec2 }
impl eframe::App for Host {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0; 4] }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let z = self.s.get().cfg.zoom();
        if ctx.zoom_factor() != z { ctx.set_zoom_factor(z); self.bottom = None }
        if let Some(m) = ctx.input(|i| i.viewport().monitor_size).filter(|m| m.x > 100.0) { self.screen = m }
        #[cfg(windows)]
        {
            // Un seul verrou à la fois : deux dans la même expression bloqueraient tout.
            let (low, band) = { let g = self.s.get(); (g.cfg.low_main(), g.cfg.band(g.cfg.low_main())) };
            crate::sys::host_window(_frame, low, self.shell.fixed(), band * ctx.pixels_per_point());
            self.shell.super_held = crate::sys::alt_held();
            if self.shell.open == crate::shell::Open::Switch { ctx.request_repaint_after_secs(0.03) }
        }
        self.shell.ui(ui);
        #[cfg(windows)]
        crate::sys::shape(&self.shell.islands(), ctx.pixels_per_point());
        let (low, split) = { let g = self.s.get(); (g.cfg.low_main(), g.cfg.split) };
        let (tall, bottom) = (self.shell.expanded(), (low, split));
        if tall != self.tall || self.bottom != Some(bottom) {
            (self.tall, self.bottom) = (tall, Some(bottom));
            // Deux bords à la fois : toute la hauteur, découpée au contour des îlots.
            let h = if split { self.screen.y } else if tall { HEIGHT.min(self.screen.y) } else { BAR };
            ctx.send_viewport_cmd(V::InnerSize(vec2(self.screen.x, h)));
            ctx.send_viewport_cmd(V::OuterPosition(pos2(0.0, if low { self.screen.y - h } else { 0.0 })));
            ctx.request_repaint();
        }
        let kb = self.shell.keyboard();
        if kb != self.kb {
            self.kb = kb;
            #[cfg(windows)]
            crate::sys::grab_focus(kb);
            #[cfg(not(windows))]
            if kb { ctx.send_viewport_cmd(V::Focus) }
        }
        if self.shell.quit { ctx.send_viewport_cmd(V::Close) }
    }
}

pub fn run(s: S) -> Result<(), String> {
    let opt = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Lucarne").with_app_id("lucarne").with_icon(crate::tools::icon()).with_decorations(false).with_transparent(true).with_always_on_top().with_taskbar(false).with_resizable(false).with_position(pos2(0.0, 0.0)).with_inner_size(vec2(1280.0, BAR)).with_drag_and_drop(true),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native("Lucarne", opt, Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        let _ = s.wake.set(Box::new(move || ctx.request_repaint()));
        Ok(Box::new(Host { shell: Shell::new(&cc.egui_ctx, s.clone()), s, tall: false, kb: false, bottom: None, screen: vec2(1280.0, 720.0) }))
    })).map_err(|e| e.to_string())
}
