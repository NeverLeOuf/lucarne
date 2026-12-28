//! Hôte en fenêtre (Windows, et repli Linux sans layer-shell) : une bande transparente
//! toujours au-dessus, agrandie seulement quand un panneau s'ouvre.
use crate::{
    shell::{BAR, HEIGHT, Shell},
    state::*,
};
use egui::{Rect, ViewportCommand as V, pos2, vec2};

struct Host {
    shell: Shell,
    s: S,
    tall: bool,
    kb: bool,
    bottom: Option<(bool, bool)>,
    screen: egui::Vec2,
    paste: crate::services::Paste,
}
impl eframe::App for Host {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
    fn raw_input_hook(&mut self, c: &egui::Context, i: &mut egui::RawInput) {
        self.paste.keys(c, i);
        #[cfg(windows)]
        if crate::sys::drag::landed() {
            i.events.push(egui::Event::PointerButton {
                pos: egui::Pos2::ZERO,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
            i.events.push(egui::Event::PointerGone)
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let z = self.s.get().cfg.zoom();
        if ctx.zoom_factor() != z {
            ctx.set_zoom_factor(z);
            self.bottom = None
        }
        if let Some(m) = ctx
            .input(|i| i.viewport().monitor_size)
            .filter(|m| m.x > 100.0)
        {
            self.screen = m
        }
        #[cfg(windows)]
        {
            // Un seul verrou à la fois : deux dans la même expression bloqueraient tout.
            let (low, band) = {
                let g = self.s.get();
                (
                    g.cfg.low_main(),
                    [g.cfg.band(g.cfg.low_main()), g.cfg.band(false)],
                )
            };
            crate::sys::host_window(
                _frame,
                low,
                self.shell.reserves(),
                band.map(|b| b * ctx.pixels_per_point()),
            );
            self.shell.super_held = crate::sys::alt_held();
            if self.shell.open == crate::shell::Open::Switch {
                ctx.request_repaint_after_secs(0.03)
            }
        }
        // La fenêtre n'est qu'une bande de l'écran : le verre a besoin de savoir où est le reste.
        #[cfg(windows)]
        let kept = self.shell.reserves();
        let h = ctx.viewport_rect().height();
        self.shell.full = Some(Rect::from_min_size(
            pos2(
                0.0,
                if self.s.get().cfg.low_main() {
                    h - self.screen.y
                } else {
                    0.0
                },
            ),
            self.screen,
        ));
        #[cfg(windows)]
        crate::sys::sheet::open(ui);
        self.shell.ui(ui);
        crate::services::copied(&ctx);
        #[cfg(windows)]
        {
            // Le réglage vient de changer : les fenêtres reprennent leur place dès l'image suivante.
            if kept != self.shell.reserves() {
                ctx.request_repaint()
            }
            let v = self.shell.islands();
            crate::sys::shape(&v, ctx.pixels_per_point());
            crate::sys::sheet::close(&ctx, &v);
            crate::sys::shield(_frame, self.shell.private());
            if !self.s.get().drag.out.is_empty() {
                crate::sys::drag::carry(&self.s);
                ctx.request_repaint()
            }
        }
        #[cfg(target_os = "linux")]
        {
            crate::sys::x11::attach(_frame);
            crate::sys::x11::shape(
                &self.shell.islands(),
                &self.shell.regions(),
                ctx.pixels_per_point(),
            );
        }
        let (low, split) = {
            let g = self.s.get();
            (g.cfg.low_main(), g.cfg.split)
        };
        let (tall, bottom) = (self.shell.expanded(), (low, split));
        // Deux bords à la fois : toute la hauteur, découpée au contour des îlots.
        let h = if split {
            self.screen.y
        } else if tall {
            HEIGHT.min(self.screen.y)
        } else if cfg!(windows) {
            BAR + 24.0
        } else {
            BAR
        }; // sous Windows, de la place pour l'ombre
        // Exactement à la taille de l'écran, certains pilotes passent en plein écran et noircissent tout : un pixel de plus l'évite.
        let more = if cfg!(windows) && split {
            1.0 / ctx.pixels_per_point()
        } else {
            0.0
        };
        let want = Rect::from_min_size(
            pos2(0.0, if low { self.screen.y - h } else { 0.0 }),
            vec2(self.screen.x + more, h),
        );
        // En réservant sa bande d'écran, la barre fixe en est elle-même chassée par Windows : elle y revient.
        let away = cfg!(windows)
            && ctx.input(|i| i.viewport().outer_rect).is_some_and(|r| {
                (r.min - want.min).abs().max_elem() > 1.5
                    || (r.size() - want.size()).abs().max_elem() > 1.5
            });
        if tall != self.tall || self.bottom != Some(bottom) || away {
            (self.tall, self.bottom) = (tall, Some(bottom));
            ctx.send_viewport_cmd(V::InnerSize(want.size()));
            ctx.send_viewport_cmd(V::OuterPosition(want.min));
            // Windows déplace la barre un peu après, sans toujours le dire.
            if away {
                ctx.request_repaint_after_secs(0.3)
            } else {
                ctx.request_repaint()
            }
            #[cfg(windows)]
            ctx.request_repaint_after_secs(0.5);
        }
        let kb = self.shell.keyboard();
        if kb != self.kb {
            self.kb = kb;
            #[cfg(windows)]
            crate::sys::grab_focus(kb);
            #[cfg(not(windows))]
            crate::sys::x11::focus(kb);
        }
        if self.shell.quit || crate::sys::stop_requested() {
            ctx.send_viewport_cmd(V::Close)
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.s.flush();
        crate::sys::stop();
    }
}

pub fn run(s: S) -> Result<(), String> {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Lucarne")
        .with_app_id("lucarne")
        .with_icon(crate::tools::icon())
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_position(pos2(0.0, 0.0))
        .with_inner_size(vec2(1280.0, BAR))
        .with_drag_and_drop(true);
    // Une barre, pour le gestionnaire de fenêtres : devant, sur tous les bureaux, hors de la liste des fenêtres.
    #[cfg(target_os = "linux")]
    let viewport = viewport.with_window_type(egui::X11WindowType::Dock);
    let opt = eframe::NativeOptions {
        viewport,
        // GNOME n'offre pas de layer-shell, et Wayland interdit à une fenêtre de se placer : par X11, elle le peut.
        #[cfg(target_os = "linux")]
        event_loop_builder: std::env::var_os("DISPLAY").filter(|d| !d.is_empty()).map(
            |_| -> eframe::EventLoopBuilderHook {
                Box::new(|b| {
                    winit::platform::x11::EventLoopBuilderExtX11::with_x11(b);
                })
            },
        ),
        persist_window: false,
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native(
        "Lucarne",
        opt,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let _ = s.wake.set(Box::new(move || ctx.request_repaint()));
            Ok(Box::new(Host {
                shell: Shell::new(&cc.egui_ctx, s.clone()),
                s,
                tall: false,
                kb: false,
                bottom: None,
                screen: vec2(1280.0, 720.0),
                paste: Default::default(),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}
