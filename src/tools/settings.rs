//! Réglages : appliqués aussitôt, la barre les relit d'elle-même.
mod agents;
use super::{Tool, theme};
use crate::{
    config::Style,
    icons as ic,
    state::*,
    theme::{Theme, *},
    ui::*,
};
use egui::*;
use std::sync::{Arc, Mutex};

/// Le raccourci en place, et ce que le changement demandé a donné.
type Told = (String, Option<(String, bool)>);
pub struct Settings {
    s: S,
    c: Config,
    auto: bool,
    key: String,
    wait: Option<Arc<Mutex<Option<Told>>>>,
    msg: Option<(String, bool)>,
    msg_at: Option<(String, f64)>, // depuis quand il est affiché
    dir: std::sync::Arc<std::sync::Mutex<Option<std::path::PathBuf>>>, // dossier choisi
    root: String,
    feed: String,
    bar: bool,                        // dans la barre, et non dans une fenêtre à part
    leaving: Option<String>,          // l'agenda qu'on s'apprête à retirer : son adresse
    naming: Option<(String, String)>, // l'agenda qu'on renomme : son adresse, son nom
    aim_name: bool,
    agents: agents::Card,
    aim: Option<usize>,       // le chapitre à amener sous les yeux
    tops: [f32; PARTS.len()], // où commence chacun dans la page
    at: f32,                  // ce qui a déjà défilé
}
impl Settings {
    pub fn new(s: &S) -> Settings {
        let c = s.get().cfg.clone();
        Settings {
            s: s.clone(),
            c,
            auto: crate::sys::autostart(None).unwrap_or(false),
            key: String::new(),
            wait: None,
            msg: None,
            msg_at: None,
            dir: Default::default(),
            root: String::new(),
            feed: String::new(),
            bar: false,
            leaving: None,
            naming: None,
            aim_name: false,
            agents: Default::default(),
            aim: None,
            tops: [0.0; PARTS.len()],
            at: 0.0,
        }
        .ask_key(None)
    }
    /// KDE peut mettre plusieurs secondes à répondre : la question part à part, la fenêtre reste vive.
    fn ask_key(mut self, take: Option<bool>) -> Settings {
        self.key_job(take);
        self
    }
    fn key_job(&mut self, take: Option<bool>) {
        let slot: Arc<Mutex<Option<Told>>> = Default::default();
        self.wait = Some(slot.clone());
        let s = self.s.clone();
        crate::services::spawn("raccourci", move || {
            let msg = take.map(|on| match crate::sys::alt_space(on) {
                Ok(()) => ("Raccourci mis à jour".into(), false),
                Err(e) => (e, true),
            });
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((crate::sys::search_key(), msg));
            s.update(|_| true);
        });
    }
    /// Ouvert sur un chapitre : « lucarne settings apparence ».
    pub fn at(s: &S, part: &str) -> Settings {
        Settings {
            aim: PARTS
                .iter()
                .position(|p| p.to_lowercase() == part.to_lowercase()),
            ..Settings::new(s)
        }
    }
}
pub(super) fn card(ui: &mut Ui, t: &Theme, title: &str, f: impl FnOnce(&mut Ui)) {
    // Un titre, ses réglages, un filet : la page se lit d'un trait, sans boîtes empilées.
    ui.label(RichText::new(title).font(semi(15.0)).color(t.text));
    ui.add_space(8.0);
    ui.scope(|ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 16.0;
        f(ui)
    });
    ui.add_space(16.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    hrule(ui.painter(), r.x_range(), r.center().y, t);
    ui.add_space(16.0);
}
pub(super) fn line(ui: &mut Ui, t: &Theme, title: &str, sub: &str, f: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        // Le texte prend tout ce que la commande laisse ; sa largeur vient de l'image d'avant.
        let (w, id) = (
            ui.available_width(),
            ui.scope_id().with(("commande", title)),
        );
        let taken = ui.data(|d| d.get_temp::<f32>(id));
        ui.vertical(|ui| {
            ui.set_width(taken.map_or(w * 0.5, |c| (w - c - 28.0).max(w * 0.4)));
            ui.spacing_mut().item_spacing.y = 4.0;
            if sub.is_empty() {
                ui.add_space(8.0)
            } // centré sur son bouton
            ui.label(RichText::new(title).font(semi(13.0)));
            if !sub.is_empty() {
                ui.add(Label::new(RichText::new(sub).font(regular(12.0)).color(t.dim)).wrap());
            }
        });
        let used = ui
            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                f(ui);
                ui.min_rect().width()
            })
            .inner;
        if taken.is_none_or(|c| (c - used).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_discard("largeur d'une commande")
        }
    });
}
pub(super) fn choice(ui: &mut Ui, t: &Theme, opts: &[(&str, bool)]) -> Option<usize> {
    segments(ui, t, opts, false)
}
/// Une seule page ; ces mots y mènent.
const PARTS: [&str; 5] = ["Barre", "Apparence", "Agendas", "Services", "Système"];
/// Ce qu'une vignette montre au bord de l'écran.
#[derive(Clone, Copy)]
enum Bit {
    Notch,
    Apps,
    Menus,
    Buttons,
}
/// Fond d'écran miniature.
fn backdrop(p: &Painter, s: Rect, t: &Theme) {
    let (a, b) = if t.dark {
        (
            t.fill.lerp_to_gamma(t.bg, 0.55),
            t.second.lerp_to_gamma(t.bg, 0.78),
        )
    } else {
        (
            t.fill.lerp_to_gamma(Color32::WHITE, 0.45),
            t.second.lerp_to_gamma(Color32::WHITE, 0.62),
        )
    };
    wash(p, s, 10.0, a, b);
}
/// Les morceaux de chaque style : lesquels, où (0 à gauche, 1 à droite), et si c'est en haut.
fn bits(s: Style, edge: Edge) -> &'static [(Bit, f32, bool)] {
    match s {
        Style::Lucarne => &[
            (Bit::Notch, 0.5, true),
            (Bit::Buttons, 1.0, true),
            (Bit::Apps, 0.5, false),
        ],
        Style::Mac => &[
            (Bit::Menus, 0.0, true),
            (Bit::Notch, 0.5, true),
            (Bit::Buttons, 1.0, true),
            (Bit::Apps, 0.5, false),
        ],
        Style::Pro if edge == Edge::Top => &[
            (Bit::Apps, 0.0, true),
            (Bit::Notch, 0.5, true),
            (Bit::Buttons, 1.0, true),
        ],
        Style::Pro => &[
            (Bit::Apps, 0.0, false),
            (Bit::Notch, 0.5, false),
            (Bit::Buttons, 1.0, false),
        ],
    }
}
/// Bureau miniature : fond, fenêtre, et les morceaux de la barre à leur place.
fn desk(p: &Painter, s: Rect, t: &Theme, style: Style, edge: Edge) {
    backdrop(p, s, t);
    let k = (s.width() / 160.0).clamp(0.7, 1.4);
    let win = Rect::from_center_size(s.center(), vec2(s.width() * 0.5, s.height() * 0.44));
    rr(
        p,
        win.translate(vec2(0.0, 1.5)).expand(1.0),
        6.0,
        Color32::from_black_alpha(if t.dark { 60 } else { 24 }),
    );
    rr(p, win, 5.0, t.surface);
    for (i, w) in [0.34, 0.7, 0.55].into_iter().enumerate() {
        let y = win.top() + win.height() * (0.24 + 0.24 * i as f32);
        rr(
            p,
            Rect::from_min_size(
                pos2(win.left() + 7.0 * k, y - 1.2),
                vec2(win.width() * w, 2.4),
            ),
            1.2,
            if i == 0 { t.dim } else { t.line },
        );
    }
    let glass = if t.dark {
        Color32::from_black_alpha(175)
    } else {
        Color32::from_white_alpha(225)
    };
    let ink = if t.dark {
        Color32::from_white_alpha(200)
    } else {
        Color32::from_black_alpha(150)
    };
    // La barre continue : fine en haut façon Mac, plus haute quand elle porte tout.
    let mac = style == Style::Mac;
    let strip = match style {
        Style::Lucarne => 0.0,
        Style::Mac => 7.0 * k,
        Style::Pro => 0.0,
    };
    let high = mac || edge == Edge::Top;
    if strip > 0.0 {
        let r = if high {
            s.with_max_y(s.top() + strip)
        } else {
            s.with_min_y(s.bottom() - strip)
        };
        let c = R_CTRL as u8;
        let round = if high {
            CornerRadius {
                nw: c,
                ne: c,
                ..CornerRadius::ZERO
            }
        } else {
            CornerRadius {
                sw: c,
                se: c,
                ..CornerRadius::ZERO
            }
        };
        p.rect_filled(r, round, glass);
    }
    for &(b, x, top) in bits(style, edge) {
        let on = strip > 0.0 && top == high;
        let (w, h) = match b {
            Bit::Notch if mac => (30.0, 7.0),
            Bit::Notch if style == Style::Pro => (34.0, 11.0),
            Bit::Notch => (34.0, 9.0),
            Bit::Apps if mac => (62.0, 14.0),
            Bit::Apps => (50.0, 11.0),
            Bit::Menus => (40.0, 8.0),
            Bit::Buttons if style == Style::Pro => (28.0, 11.0),
            Bit::Buttons => (24.0, 8.0),
        };
        let (w, h) = (w * k, h * k);
        let cx = if x == 0.0 {
            s.left() + 5.0 + w / 2.0
        } else if x == 1.0 {
            s.right() - 5.0 - w / 2.0
        } else {
            s.center().x
        };
        let y = if on {
            if high {
                s.top() + strip / 2.0
            } else {
                s.bottom() - strip / 2.0
            }
        } else if top {
            if matches!(b, Bit::Notch) && style != Style::Pro {
                s.top() + h / 2.0
            } else {
                s.top() + 4.0 + h / 2.0
            }
        } else {
            s.bottom() - 4.0 - h / 2.0
        };
        let r = Rect::from_center_size(pos2(cx, y), vec2(w, h));
        let dots = |cx: f32, n: usize, col: &dyn Fn(usize) -> Color32| {
            for i in 0..n {
                let d = h * 0.52;
                rr(
                    p,
                    Rect::from_center_size(
                        pos2(cx + (i as f32 - (n - 1) as f32 / 2.0) * d * 1.45, y),
                        Vec2::splat(d),
                    ),
                    d * 0.32,
                    col(i),
                )
            }
        };
        let app = |i: usize| {
            [
                t.fill,
                t.second,
                t.warn,
                t.fill.lerp_to_gamma(t.second, 0.5),
                t.dim,
            ][i % 5]
        };
        let line = |x: f32, w: f32| {
            rr(
                p,
                Rect::from_center_size(pos2(x, y), vec2(w, 2.2 * k)),
                1.2,
                ink,
            )
        };
        match b {
            Bit::Notch if style == Style::Pro => {
                rr(p, r, FULL, glass);
                line(cx, w * 0.45)
            }
            Bit::Notch => {
                p.rect_filled(
                    r,
                    CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 5,
                        se: 5,
                    },
                    Color32::from_black_alpha(225),
                );
                rr(
                    p,
                    Rect::from_center_size(pos2(cx, y), vec2(w * 0.4, 2.2 * k)),
                    1.2,
                    Color32::from_white_alpha(210),
                )
            }
            Bit::Apps => {
                if !on {
                    rr(p, r, if mac { 4.0 * k } else { h / 2.0 }, glass)
                }
                dots(cx, 5, &app)
            }
            Bit::Buttons => {
                if !on {
                    rr(p, r, h / 2.0, glass)
                }
                for i in -1..=1 {
                    p.circle_filled(pos2(cx + i as f32 * 6.0 * k, y), 1.6 * k, ink);
                }
            }
            Bit::Menus => {
                for (x, w) in [(-11.0, 10.0), (1.0, 7.0), (12.0, 8.0)] {
                    line(cx + x * k, w * k)
                }
            }
        }
    }
    p.rect_stroke(s, R_CTRL, Stroke::new(1.0, t.line), StrokeKind::Outside);
}
/// Une vignette à choisir : cadre, survol, nom dessous.
fn tile(
    ui: &mut Ui,
    t: &Theme,
    size: Vec2,
    id: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
    on: bool,
    draw: impl FnOnce(&Painter, Rect),
) -> Response {
    let (mut q, _) = ui.allocate_exact_size(size, Sense::hover());
    let (resp, h) = tap(ui, &mut q, id);
    let p = ui.painter();
    rr(p, q, R_CARD, t.raised.gamma_multiply(0.35 + 0.5 * h));
    draw(p, q);
    if on {
        p.rect_stroke(
            q,
            CornerRadius::same(R_CARD as u8),
            Stroke::new(2.0, t.fill),
            StrokeKind::Inside,
        );
    }
    text_clip(
        p,
        pos2(q.center().x, q.bottom() - 15.0),
        Align2::CENTER_CENTER,
        name,
        if on { semi(12.0) } else { regular(12.0) },
        if on { t.text } else { t.dim },
        (q.width() - 12.0).max(24.0),
    );
    resp
}
/// Largeur d'un champ où l'on colle une adresse, son bouton « Ajouter » à côté.
fn field_w(ui: &Ui) -> f32 {
    (ui.available_width() - 124.0).clamp(180.0, 440.0)
}
/// Les trois styles, en images ; ce que chacun fait s'écrit dessous.
fn style_tiles(ui: &mut Ui, t: &Theme, art: &Theme, c: &mut Config) {
    let w = (ui.available_width() - 16.0) / 3.0;
    let mut seen = c.style;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (i, name, _) in Style::ALL {
            let r = tile(
                ui,
                t,
                vec2(w, 130.0),
                ("style", name),
                name,
                c.style == i,
                |p, q| {
                    let q = Rect::from_min_max(
                        q.min + vec2(8.0, 8.0),
                        pos2(q.right() - 8.0, q.bottom() - 30.0),
                    );
                    desk(p, q, art, i, c.edge)
                },
            );
            if r.hovered() {
                seen = i
            }
            if r.clicked() {
                c.wear(i)
            }
        }
    });
    let say = Style::ALL.iter().find(|x| x.0 == seen).map_or("", |x| x.2);
    ui.label(RichText::new(say).font(regular(12.0)).color(t.dim));
}
/// Clair, sombre ou les deux : ce que Lucarne donnera, dans les couleurs du thème en place.
fn shade_tiles(ui: &mut Ui, t: &Theme, seed: Seed, c: &mut Config) {
    let w = (ui.available_width() - 16.0) / 3.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (s, name) in [
            (Shade::Auto, "Comme le système"),
            (Shade::Light, "Clair"),
            (Shade::Dark, "Sombre"),
        ] {
            let r = tile(
                ui,
                t,
                vec2(w, 112.0),
                ("clarté", name),
                name,
                c.theme == s,
                |p, q| {
                    let q = Rect::from_min_max(
                        q.min + vec2(8.0, 8.0),
                        pos2(q.right() - 8.0, q.bottom() - 30.0),
                    );
                    let look = |dark: bool| {
                        c.palette.palette().map_or_else(
                            || Theme::from_seed(seed, dark),
                            |p| Theme::from_palette(p, dark),
                        )
                    };
                    match s {
                        Shade::Light => desk(p, q, &look(false), c.style, c.edge),
                        Shade::Dark => desk(p, q, &look(true), c.style, c.edge),
                        // Une moitié de chaque : le jour à gauche, la nuit à droite.
                        Shade::Auto => {
                            for dark in [false, true] {
                                let h = if dark {
                                    q.with_min_x(q.center().x)
                                } else {
                                    q.with_max_x(q.center().x)
                                };
                                desk(
                                    &p.with_clip_rect(
                                        h.expand2(vec2(0.0, 2.0)).intersect(p.clip_rect()),
                                    ),
                                    q,
                                    &look(dark),
                                    c.style,
                                    c.edge,
                                )
                            }
                        }
                    }
                },
            );
            if r.clicked() {
                c.theme = s
            }
        }
    });
}
const SIZES: [(f32, &str); 4] = [
    (1.0, "Petite"),
    (1.2, "Normale"),
    (1.4, "Grande"),
    (1.6, "Très grande"),
];
/// La taille, montrée par la taille.
fn size_tiles(ui: &mut Ui, t: &Theme, c: &mut Config) {
    let w = (ui.available_width() - 24.0) / 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (i, (z, name)) in SIZES.into_iter().enumerate() {
            let r = tile(
                ui,
                t,
                vec2(w, 82.0),
                ("taille", i),
                name,
                (c.zoom - z).abs() < 0.05,
                |p, q| {
                    text(
                        p,
                        pos2(q.center().x, q.top() + 30.0),
                        Align2::CENTER_CENTER,
                        "Aa",
                        display([13.0, 15.0, 20.0, 28.0][i]),
                        t.text,
                    );
                },
            );
            if r.clicked() {
                c.zoom = z
            }
        }
    });
}
/// Les thèmes, chacun montré en clair et en sombre.
fn theme_tiles(ui: &mut Ui, t: &Theme, seed: Seed, c: &mut Config) {
    let n = 3;
    let w = (ui.available_width() - 8.0 * (n - 1) as f32) / n as f32;
    let all: Vec<(Colors, &str)> = std::iter::once((Colors::Wall, "Fond d'écran"))
        .chain(PALETTES.iter().map(|p| (Colors::Set(p), p.name)))
        .collect();
    let now = c.palette;
    ui.spacing_mut().item_spacing.y = 8.0;
    for row in all.chunks(n) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (id, name) in row {
                let r = tile(
                    ui,
                    t,
                    vec2(w, 96.0),
                    ("thème", id.id()),
                    name,
                    now == *id,
                    |p, q| {
                        let s = Rect::from_min_max(
                            q.min + vec2(8.0, 8.0),
                            pos2(q.right() - 8.0, q.bottom() - 30.0),
                        );
                        for dark in [false, true] {
                            let m = id.palette().map_or_else(
                                || Theme::from_seed(seed, dark),
                                |p| Theme::from_palette(p, dark),
                            );
                            let h = if dark {
                                s.with_min_x(s.center().x)
                            } else {
                                s.with_max_x(s.center().x)
                            };
                            p.rect_filled(
                                h,
                                if dark {
                                    CornerRadius {
                                        ne: 10,
                                        se: 10,
                                        nw: 0,
                                        sw: 0,
                                    }
                                } else {
                                    CornerRadius {
                                        nw: 10,
                                        sw: 10,
                                        ne: 0,
                                        se: 0,
                                    }
                                },
                                m.bg,
                            );
                            let k = Rect::from_min_max(
                                h.min + vec2(6.0, 7.0),
                                pos2(h.right() - 6.0, h.bottom() - 19.0),
                            );
                            rr(p, k, 5.0, m.surface);
                            rr(
                                p,
                                Rect::from_min_size(
                                    k.min + vec2(5.0, 6.0),
                                    vec2(k.width() * 0.62, 3.0),
                                ),
                                5.0,
                                m.text,
                            );
                            rr(
                                p,
                                Rect::from_min_size(
                                    k.min + vec2(5.0, 13.0),
                                    vec2(k.width() * 0.42, 3.0),
                                ),
                                5.0,
                                m.dim,
                            );
                            for (i, c) in [m.fill, m.second, m.warn].into_iter().enumerate() {
                                p.circle_filled(
                                    pos2(h.left() + 11.0 + i as f32 * 11.0, h.bottom() - 9.5),
                                    3.8,
                                    c,
                                );
                            }
                        }
                    },
                );
                if r.clicked() {
                    c.palette = *id
                }
            }
        });
    }
}
impl Tool for Settings {
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(24)))
            .show(ui, |ui| self.body(ui, false));
    }
}
impl Settings {
    /// Contenu commun à la fenêtre et au panneau de la barre.
    pub fn body(&mut self, ui: &mut Ui, panel: bool) {
        self.bar = panel;
        let mut t = theme(&self.s);
        if panel && self.s.get().cfg.frost {
            t = Theme {
                bg: t.bg,
                ..crate::shell::Shell::target(&self.s)
            }
        }
        // Repart toujours de l'état courant : la barre épingle aussi des applications.
        self.c = self.s.get().cfg.clone();
        let before = self.c.clone();
        ui.label(RichText::new("Réglages").font(display(20.0)));
        ui.add_space(4.0);
        // Le chapitre qu'on lit s'allume ; un clic y mène.
        let now = (0..PARTS.len())
            .rev()
            .find(|i| self.tops[*i] <= self.at + 24.0)
            .unwrap_or(0);
        let parts: [_; PARTS.len()] = std::array::from_fn(|i| (PARTS[i], i == now));
        if let Some(i) = segments(ui, &t, &parts, true) {
            self.aim = Some(i)
        }
        // Un message ne reste pas : lu, il s'en va.
        let now = ui.input(|i| i.time);
        match (&self.msg, &self.msg_at) {
            (Some((m, _)), Some((x, at))) if m == x && now - at > 6.0 => {
                (self.msg, self.msg_at) = (None, None)
            }
            (Some((m, _)), Some((x, _))) if m == x => ui.ctx().request_repaint_after_secs(1.0),
            (Some((m, _)), _) => {
                self.msg_at = Some((m.clone(), now));
                ui.ctx().request_repaint_after_secs(1.0)
            }
            _ => self.msg_at = None,
        }
        if let Some((m, bad)) = &self.msg {
            ui.add_space(4.0);
            ui.label(RichText::new(m).color(if *bad { t.warn } else { t.accent }));
        }
        ui.add_space(8.0);
        // Un pied fixe pour quitter Lucarne en un clic.
        let scroll_h = (ui.available_height() - 52.0).max(120.0);
        let out = ScrollArea::vertical()
            .id_salt("page")
            .max_height(scroll_h)
            .auto_shrink(false)
            .show(ui, |ui| {
                if panel {
                    ui.set_max_width(ui.available_width() - 8.0)
                }
                self.page(ui, &t)
            });
        self.at = out.state.clamped_offset().y;
        ui.add_space(8.0);
        let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        hrule(ui.painter(), sep.x_range(), sep.center().y, &t);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Lucarne {}", crate::update::VERSION))
                    .font(regular(12.0))
                    .color(t.dim),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (mut q, _) = ui.allocate_exact_size(vec2(156.0, 32.0), Sense::hover());
                let (resp, h) = tap(ui, &mut q, "quitter lucarne reglages");
                rr(
                    ui.painter(),
                    q,
                    R_CTRL,
                    t.warn.gamma_multiply(0.12 + 0.16 * h),
                );
                text(
                    ui.painter(),
                    pos2(q.left() + 18.0, q.center().y),
                    Align2::CENTER_CENTER,
                    ic::SIGN_OUT,
                    icon(14.0),
                    t.warn,
                );
                text(
                    ui.painter(),
                    pos2(q.left() + 34.0, q.center().y),
                    Align2::LEFT_CENTER,
                    "Quitter Lucarne",
                    semi(12.0),
                    t.warn.lerp_to_gamma(t.text, 0.2 * (1.0 - h)),
                );
                if resp
                    .on_hover_text("Ferme Lucarne et restaure automatiquement la barre du système")
                    .clicked()
                {
                    if panel {
                        self.s.update(|d| {
                            d.cmds.push(Cmd::Quit);
                            true
                        });
                    } else {
                        let _ = crate::sys::send("quit");
                        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            });
        });
        if self.c != before {
            self.s.set(|c| c.adopt(&before, &self.c));
            ui.ctx().request_repaint();
        }
    }
    /// Un chapitre commence ici.
    fn part(&mut self, ui: &mut Ui, i: usize) {
        let y = ui.next_widget_position().y;
        self.tops[i] = y - ui.min_rect().top();
        if self.aim == Some(i) {
            self.aim = None;
            let r = Rect::from_min_size(ui.next_widget_position(), vec2(1.0, 1.0));
            ui.scroll_to_rect(r, Some(Align::Min))
        }
    }
    fn page(&mut self, ui: &mut Ui, t: &Theme) {
        #[cfg(windows)]
        if matches!(self.s.get().update, crate::update::Update::Ready(..)) {
            self.version_card(ui, t)
        }
        self.part(ui, 0);
        self.bar_part(ui, t);
        self.part(ui, 1);
        self.look_part(ui, t);
        self.part(ui, 2);
        self.agendas_card(ui, t);
        self.part(ui, 3);
        self.services_part(ui, t);
        self.part(ui, 4);
        self.system_part(ui, t);
    }
    fn bar_part(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Style de barre", |ui| {
            style_tiles(ui, t, &theme(&self.s), &mut self.c);
            let fixed = |ui: &mut Ui, m: &mut Show, title: &str| {
                line(
                    ui,
                    t,
                    title,
                    if *m == Show::Fixed {
                        "Ne s'efface que devant un plein écran."
                    } else {
                        "S'efface devant une fenêtre ; pousse la souris contre le bord pour l'appeler."
                    },
                    |ui| {
                        let mut on = *m == Show::Fixed;
                        if toggle(ui, &mut on, t).changed() {
                            *m = if on { Show::Fixed } else { Show::Dodge }
                        }
                    },
                )
            };
            if self.c.single() {
                line(
                    ui,
                    t,
                    "Place",
                    "Les îlots changent de bord, leurs panneaux avec eux.",
                    |ui| {
                        let e = self.c.edge;
                        let of = [Edge::Bottom, Edge::Top];
                        let opts = [("En bas", e == of[0]), ("En haut", e == of[1])];
                        if let Some(i) = choice(ui, t, &opts) {
                            self.c.edge = of[i]
                        }
                    },
                );
                fixed(ui, &mut self.c.mode, "Îlots toujours visibles")
            } else {
                let (low, top) = if self.c.strip() {
                    ("Dock toujours visible", "Barre du haut toujours visible")
                } else {
                    ("Barre du bas toujours visible", "Encoche toujours visible")
                };
                fixed(ui, &mut self.c.mode, low);
                fixed(ui, &mut self.c.pill_mode, top)
            }
            if self.c.style == Style::Lucarne {
                line(
                    ui,
                    t,
                    "Forme",
                    "Soudée au bord de l'écran, ou posée juste dessous.",
                    |ui| {
                        let n = self.c.notch;
                        if let Some(i) = choice(ui, t, &[("Encoche", n), ("Pilule", !n)]) {
                            self.c.notch = i == 0
                        }
                    },
                );
            }
            if self.c.style == Style::Lucarne {
                line(
                    ui,
                    t,
                    "Réseau, son et batterie en haut à droite",
                    "Sans eux, tout reste à portée dans l'encoche, onglet Contrôles.",
                    |ui| {
                        toggle(ui, &mut self.c.corner, t);
                    },
                );
            }
            line(
                ui,
                t,
                "Ouvrir l'encoche au survol",
                "Sinon, un clic l'ouvre.",
                |ui| {
                    toggle(ui, &mut self.c.hub_hover, t);
                },
            );
            line(
                ui,
                t,
                "Attirer ce que tu glisses",
                "Un fichier, une image ou un texte pris à la souris : l'encoche descend pour le garder ou l'envoyer.",
                |ui| {
                    toggle(ui, &mut self.c.magnet, t);
                },
            );
        });
    }
    fn look_part(&mut self, ui: &mut Ui, t: &Theme) {
        let seed = self.s.get().seed;
        card(ui, t, "Clair ou sombre", |ui| {
            shade_tiles(ui, t, seed, &mut self.c)
        });
        card(ui, t, "Couleurs", |ui| {
            theme_tiles(ui, t, seed, &mut self.c);
            line(
                ui,
                t,
                "Verre dépoli",
                "Le bureau se devine derrière, flouté. Sinon, un fond uni.",
                |ui| {
                    toggle(ui, &mut self.c.frost, t);
                },
            );
        });
        card(ui, t, "Taille et police", |ui| {
            size_tiles(ui, t, &mut self.c);
            use crate::fonts::Face;
            line(
                ui,
                t,
                "Police",
                "Inter est celle de Lucarne ; l'autre, celle de ton bureau.",
                |ui| {
                    let f = &mut self.c.font;
                    let o = [
                        ("Inter", *f == Face::Inter),
                        ("Système", *f == Face::System),
                    ];
                    if let Some(i) = choice(ui, t, &o) {
                        *f = [Face::Inter, Face::System][i]
                    }
                },
            );
        });
        card(ui, t, "Mouvement et sons", |ui| {
            let k = self.c.pace(self.s.get().still).kind;
            let say = match k {
                Motion::Off if self.c.motion == Moves::Auto => "Coupées, comme dans ton système.",
                Motion::Off => "Tout apparaît d'un coup.",
                Motion::Calm => "Les mêmes mouvements, sans rebond ni lumière au clic.",
                _ => "La barre sort depuis la souris, un clic s'éclaire, les icônes rebondissent.",
            };
            line(ui, t, "Animations", say, |ui| {
                if let Some(i) = choice(
                    ui,
                    t,
                    &[
                        ("Vives", k == Motion::Lively),
                        ("Calmes", k == Motion::Calm),
                        ("Aucune", k == Motion::Off),
                    ],
                ) {
                    self.c.motion = [Moves::Lively, Moves::Calm, Moves::Off][i]
                }
            });
            line(
                ui,
                t,
                "Sons",
                "Discrets : un cran sous les curseurs, une note pour les notifications et le minuteur.",
                |ui| {
                    if toggle(ui, &mut self.c.sounds, t).changed() && self.c.sounds {
                        crate::haptic::sound(crate::haptic::Cue::Notice)
                    }
                },
            );
        });
    }
    fn start_line(&mut self, ui: &mut Ui, t: &Theme) {
        line(
            ui,
            t,
            "Lancer au démarrage",
            "Lucarne s'ouvre avec ta session.",
            |ui| {
                if toggle(ui, &mut self.auto, t).changed()
                    && let Err(e) = crate::sys::autostart(Some(self.auto))
                {
                    self.msg = Some((e.to_string(), true));
                    self.auto = false
                }
            },
        );
    }
    fn welcome_line(&mut self, ui: &mut Ui, t: &Theme) {
        // La barre voit le réglage changer, même depuis une autre fenêtre, et rouvre l'accueil.
        line(
            ui,
            t,
            "Revoir l'accueil",
            "Les deux gestes et la configuration, à revoir. Les astuces reviennent aussi.",
            |ui| {
                if button(ui, "", "Revoir", false, t).clicked() {
                    self.c.welcomed = false;
                    self.c.learned.clear()
                }
            },
        );
    }
    fn system_part(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Avec le système", |ui| {
            if cfg!(windows) {
                line(
                    ui,
                    t,
                    "Masquer la barre des tâches",
                    "Celle de Windows. Ses petites icônes passent dans Lucarne, et elle revient dès que Lucarne se ferme.",
                    |ui| {
                        toggle(ui, &mut self.c.hide_taskbar, t);
                    },
                )
            }
            if cfg!(target_os = "linux") {
                line(
                    ui,
                    t,
                    "Remplacer la barre de KDE",
                    "Elle se range, et Lucarne reprend la touche Meta, Meta+1 à 9, le son et l'affichage du volume. Tout revient si tu coupes ce réglage ou fermes Lucarne.",
                    |ui| {
                        toggle(ui, &mut self.c.hide_taskbar, t);
                    },
                );
                line(
                    ui,
                    t,
                    "Une barre sur chaque écran",
                    if self.c.screens {
                        "Chacune s'efface selon les fenêtres de son écran."
                    } else {
                        "Une seule, sur l'écran actif au lancement."
                    },
                    |ui| {
                        toggle(ui, &mut self.c.screens, t);
                    },
                );
                line(
                    ui,
                    t,
                    "Bureaux automatiques",
                    "Un bureau vide t'attend toujours à droite, ceux que tu vides disparaissent. Meta+Ctrl+→ y va ; avec Maj, la fenêtre te suit.",
                    |ui| {
                        toggle(ui, &mut self.c.desks_auto, t);
                    },
                );
            }
            self.start_line(ui, t);
            self.welcome_line(ui, t);
        });
        #[cfg(windows)]
        if matches!(self.s.get().update, crate::update::Update::Ready(..)) {
            return;
        }
        self.version_card(ui, t);
    }
    /// Google Agenda et les autres : une adresse à coller, puis plus rien à faire.
    fn agendas_card(&mut self, ui: &mut Ui, t: &Theme) {
        let s = self.s.clone();
        let feeds = s.get().feeds.clone();
        // Fenêtre à part : ce qu'on y dépose n'arrive qu'à elle.
        if !self.bar {
            let v: Vec<_> = ui.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect()
            });
            if crate::agendas::likely(&v) {
                crate::agendas::import_now(&s, v)
            }
        }
        card(ui, t, "Agendas", |ui| {
            ui.label(
                RichText::new(
                    "Tous tes agendas dans une seule journée, relus tous les quarts d'heure.",
                )
                .font(regular(12.0))
                .color(t.dim),
            );
            for f in &feeds {
                let r = s
                    .get()
                    .feed_reads
                    .get(&f.key())
                    .cloned()
                    .unwrap_or_default();
                let when = r.at.filter(|_| !f.file()).map(|a| {
                    if a.date_naive() == chrono::Local::now().date_naive() {
                        format!("Lu à {}", a.format("%H:%M"))
                    } else {
                        format!("Lu le {}", a.format("%d/%m à %H:%M"))
                    }
                });
                let say = if !f.on {
                    "Masqué".into()
                } else if r.busy {
                    "Lecture…".into()
                } else {
                    match (r.err, when) {
                        (Some(e), Some(w)) => format!("{e}. {w}"),
                        (Some(e), None) => e,
                        (None, Some(w)) => w,
                        _ if f.file() => "Copie, sans mise à jour".into(),
                        _ => "En attente de la première lecture".into(),
                    }
                };
                ui.horizontal(|ui| {
                    let (q, dot) = ui.allocate_exact_size(vec2(24.0, 32.0), Sense::click());
                    ui.painter()
                        .circle_filled(q.center(), 6.0, feed_color(f.hue, t));
                    if dot
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Changer de couleur")
                        .clicked()
                    {
                        if let Some(x) = s.get().feeds.iter_mut().find(|x| x.url == f.url) {
                            x.hue = crate::agendas::next_hue(x.hue)
                        }
                        crate::agendas::changed(&s)
                    }
                    let say = match (f.writes(), f.file()) {
                        (true, _) => format!("Tu peux le modifier ici. {say}"),
                        (_, false) => format!("Lecture seule. {say}"),
                        _ => say,
                    };
                    let from = f.from();
                    let say = if from == f.label() || from == "Agenda" {
                        say
                    } else {
                        format!("{from}. {say}")
                    };
                    // Une adresse retirée est perdue, et le mot de passe avec : on le redemande, sur place.
                    let leaving = self.leaving.as_ref() == Some(&f.url);
                    let say = if leaving {
                        "Le retirer de Lucarne ? Rien n'est effacé dans l'agenda d'origine.".into()
                    } else {
                        say
                    };
                    line(ui, t, f.label(), &say, |ui| {
                        if leaving {
                            if button(ui, ic::TRASH, "Retirer", true, t).clicked() {
                                crate::agendas::remove(&s, &f.url);
                                self.leaving = None
                            } else if button(ui, "", "Garder", false, t).clicked() {
                                self.leaving = None
                            }
                            return;
                        }
                        let mut on = f.on;
                        if button(ui, ic::TRASH, "", false, t)
                            .on_hover_text("Retirer de Lucarne")
                            .clicked()
                        {
                            self.leaving = Some(f.url.clone())
                        }
                        if button(ui, ic::PENCIL_SIMPLE, "", false, t)
                            .on_hover_text("Renommer")
                            .clicked()
                        {
                            self.naming = Some((f.url.clone(), f.label().to_owned()));
                            self.aim_name = true
                        }
                        if toggle(ui, &mut on, t).changed() {
                            if let Some(x) = s.get().feeds.iter_mut().find(|x| x.url == f.url) {
                                x.on = on
                            }
                            crate::agendas::changed(&s)
                        }
                    });
                });
            }
            if let Some((url, name)) = &mut self.naming {
                let (mut end, mut quit) = (false, false);
                ui.horizontal(|ui| {
                    let e = ui.add(
                        TextEdit::singleline(name)
                            .char_limit(40)
                            .desired_width(field_w(ui))
                            .margin(Margin::symmetric(8, 8))
                            .background_color(t.raised)
                            .hint_text("Perso, Travail, Famille…"),
                    );
                    if self.aim_name {
                        self.aim_name = false;
                        e.request_focus()
                    }
                    end = button(ui, ic::CHECK, "Renommer", false, t).clicked()
                        || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                    quit = button(ui, "", "Annuler", false, t).clicked()
                        || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                });
                if quit {
                    self.naming = None
                } else if end {
                    if let Some(x) = s.get().feeds.iter_mut().find(|x| x.url == *url) {
                        x.name = name.trim().into()
                    }
                    crate::agendas::changed(&s);
                    self.naming = None
                }
            }
            let mine: Vec<_> = feeds.iter().filter(|f| f.on && f.writes()).collect();
            if !mine.is_empty() {
                let to = crate::agendas::target(&feeds).map(|f| f.url.clone());
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(RichText::new("Où vont tes nouveaux rendez-vous").font(semi(13.0)));
                    ui.horizontal_wrapped(|ui| {
                        for f in &mine {
                            if pick(ui, "", f.label(), to.as_ref() == Some(&f.url), t).clicked() {
                                crate::agendas::aim(&s, Some(&f.url))
                            }
                        }
                        if pick(ui, "", "Lucarne seulement", to.is_none(), t).clicked() {
                            crate::agendas::aim(&s, None)
                        }
                    })
                });
            }
            let mut who: Vec<_> = feeds.iter().filter_map(|f| f.account.clone()).collect();
            who.dedup();
            for a in who {
                line(ui, t, &format!("Compte {}", a.who.name()), &a.user, |ui| {
                    if button(ui, "", "Déconnecter", false, t)
                        .on_hover_text(
                            "Lucarne oublie le mot de passe. Tes rendez-vous ne sont pas supprimés",
                        )
                        .clicked()
                    {
                        crate::agendas::leave(&s, &a)
                    }
                })
            }
            if self.bar {
                ui.horizontal(|ui| {
                    if button(ui, ic::PLUS, "Ajouter un agenda", feeds.is_empty(), t).clicked() {
                        s.order(Cmd::Link)
                    }
                    ui.label(
                        RichText::new("Ou glisse ici un fichier .ics ou .zip")
                            .font(regular(12.0))
                            .color(t.dim),
                    );
                });
                return;
            }
            // Sans la barre, pas d'assistant : un lien, ou un fichier.
            ui.horizontal(|ui| {
                let e = ui.add(
                    TextEdit::singleline(&mut self.feed)
                        .password(true)
                        .desired_width(field_w(ui))
                        .margin(Margin::symmetric(8, 8))
                        .background_color(t.raised)
                        .hint_text("Colle ici le lien d'un agenda"),
                );
                let go = button(ui, ic::PLUS, "Ajouter", false, t).clicked()
                    || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                if go && !self.feed.trim().is_empty() {
                    crate::agendas::add_now(&s, std::mem::take(&mut self.feed))
                }
            });
            ui.horizontal(|ui| {
                if button(ui, ic::FILE, "Choisir un fichier", false, t).clicked() {
                    crate::agendas::browse(&s)
                }
                ui.label(
                    RichText::new(
                        "Ou glisse ici un .ics ou un .zip. Pour relier iCloud, lance la barre.",
                    )
                    .font(regular(12.0))
                    .color(t.dim),
                );
            });
            let link = s.get().link.clone();
            if let Some(say) = link.err.or(link.done.map(|d| d.say)) {
                ui.label(RichText::new(say).font(regular(12.0)).color(t.dim));
            }
        });
    }
    fn version_card(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Version", |ui| {
            let title = format!("Lucarne {}", crate::update::VERSION);
            #[cfg(target_os = "linux")]
            line(
                ui,
                t,
                &title,
                if crate::sys::appimage::source().is_some() {
                    "Ton gestionnaire d'AppImage installe les nouvelles versions ; relance ensuite Lucarne."
                } else {
                    "Compilée sur ce PC : git pull, puis ./install.sh."
                },
                |_| {},
            );
            #[cfg(windows)]
            {
                use crate::update::{self, Update as U};
                if !update::installed() {
                    line(
                        ui,
                        t,
                        &title,
                        "Lancée sans installation. Lucarne-Setup.exe apporte les mises à jour.",
                        |_| {},
                    );
                    return;
                }
                let u = self.s.get().update.clone();
                let say = match &u {
                    U::Idle => String::new(),
                    U::Busy(m) => (*m).into(),
                    U::Latest => "C'est la dernière.".into(),
                    U::Ready(v, _) => {
                        format!("La version {v} est disponible. Lucarne se relancera.")
                    }
                    U::Failed(e) => e.clone(),
                };
                line(ui, t, &title, &say, |ui| match u {
                    U::Busy(_) => {}
                    U::Ready(_, url) => {
                        if button(ui, "", "Installer", true, t).clicked() {
                            update::install(&self.s, url)
                        }
                    }
                    _ => {
                        if button(ui, "", "Chercher", false, t).clicked() {
                            update::look(&self.s)
                        }
                    }
                });
                line(
                    ui,
                    t,
                    "Chercher les mises à jour",
                    "Demande à GitHub une fois par jour, sans rien envoyer sur toi.",
                    |ui| {
                        toggle(ui, &mut self.c.updates, t);
                    },
                );
            }
        });
    }
    fn services_part(&mut self, ui: &mut Ui, t: &Theme) {
        let s = self.s.clone();
        self.agents.show(ui, t, &s, &mut self.c);
        card(ui, t, "Recherche", |ui| {
            let told = self
                .wait
                .as_ref()
                .and_then(|w| w.lock().unwrap_or_else(|e| e.into_inner()).take());
            if let Some((k, m)) = told {
                (self.key, self.wait) = (k, None);
                if m.is_some() {
                    self.msg = m
                }
            }
            let busy = self.wait.is_some();
            if busy {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100))
            }
            line(
                ui,
                t,
                "Raccourci",
                &if busy {
                    "Le bureau répond…".to_owned()
                } else if self.key.is_empty() {
                    "Aucun raccourci actif.".to_owned()
                } else {
                    format!("Actuel : {}", self.key)
                },
                |ui| {
                    let mine = self.key == "Alt+Espace";
                    if !busy
                        && !(cfg!(windows) && mine)
                        && button(
                            ui,
                            "",
                            if mine {
                                "Rendre Alt+Espace au bureau"
                            } else {
                                "Utiliser Alt+Espace"
                            },
                            !mine,
                            t,
                        )
                        .clicked()
                    {
                        self.key_job(Some(!mine));
                    }
                },
            );
            let roots = self.c.roots();
            for r in &roots {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ic::FOLDER).font(icon(18.0)).color(t.accent));
                    ui.label(r.display().to_string());
                    if roots.len() > 1 && button(ui, ic::X, "", false, t).clicked() {
                        self.c.roots = roots.iter().filter(|x| *x != r).cloned().collect()
                    }
                });
            }
            ui.horizontal(|ui| {
                let e = ui.add(
                    TextEdit::singleline(&mut self.root)
                        .desired_width(field_w(ui))
                        .margin(Margin::symmetric(8, 8))
                        .background_color(t.raised)
                        .hint_text("Un autre dossier où chercher"),
                );
                if button(ui, ic::FOLDER, "Choisir…", false, t).clicked() {
                    let slot = self.dir.clone();
                    let c = ui.ctx().clone();
                    crate::services::spawn("choisir", move || {
                        // Sans fenêtre du bureau, le champ reste là.
                        if let Ok(Some(p)) = crate::sys::pick_dir("Où chercher tes fichiers") {
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
                            c.request_repaint()
                        }
                    });
                }
                let chosen = self.dir.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(p) = &chosen {
                    self.root = p.display().to_string()
                }
                let enter = (e.has_focus() || e.lost_focus())
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && !self.root.is_empty();
                if enter || chosen.is_some() {
                    let p = std::path::PathBuf::from(self.root.trim());
                    if p.is_dir() && p.is_absolute() {
                        let mut v = roots.clone();
                        if !v.contains(&p) {
                            v.push(p)
                        }
                        self.c.roots = v;
                        self.root.clear()
                    } else {
                        self.msg = Some((
                            "Dossier introuvable : choisis-le avec le bouton".into(),
                            true,
                        ))
                    }
                }
            });
        });
        card(ui, t, "Services en ligne", |ui| {
            line(
                ui,
                t,
                "Météo",
                "Pour l'afficher, Lucarne envoie le nom de ta ville à Open-Meteo.",
                |ui| {
                    toggle(ui, &mut self.c.weather, t);
                },
            );
            if self.c.weather {
                ui.add(
                    TextEdit::singleline(&mut self.c.city)
                        .desired_width(field_w(ui))
                        .margin(Margin::symmetric(8, 8))
                        .background_color(t.raised)
                        .hint_text("Ta ville"),
                );
                let err = self.s.get().weather_err.clone();
                if let Some(e) = err.filter(|_| !self.c.city.trim().is_empty()) {
                    ui.label(RichText::new(e).font(regular(12.0)).color(t.warn));
                }
            }
            line(
                ui,
                t,
                "Paroles synchronisées",
                "Pour les trouver, Lucarne envoie le titre et l'artiste à LRCLIB.",
                |ui| {
                    toggle(ui, &mut self.c.lyrics, t);
                },
            );
        });
        card(ui, t, "Sur cet ordinateur seulement", |ui| {
            line(
                ui,
                t,
                "Historique du presse-papiers",
                "Retrouve tes dernières copies. Oublié à l'arrêt ; les gestionnaires de mots de passe sont ignorés.",
                |ui| {
                    toggle(ui, &mut self.c.clipboard, t);
                },
            );
            line(
                ui,
                t,
                "Partage avec le téléphone",
                "Fichiers et liens par LocalSend ou KDE Connect, sur ton réseau seulement. Éteint, Lucarne y est invisible.",
                |ui| {
                    toggle(ui, &mut self.c.share, t);
                },
            );
            line(
                ui,
                t,
                "Le son suit le casque Bluetooth",
                "Il y passe quand le casque se connecte, et revient où il était quand il s'en va. Un choix fait à la main reste.",
                |ui| {
                    toggle(ui, &mut self.c.headset, t);
                },
            );
            line(
                ui,
                t,
                "Notifications dans l'encoche",
                if cfg!(windows) {
                    "Elles s'y affichent et s'y rangent, si Windows l'autorise (Confidentialité, Notifications)."
                } else {
                    "Elles s'y affichent et s'y rangent. Un code de connexion se copie d'un clic."
                },
                |ui| {
                    toggle(ui, &mut self.c.notifications, t);
                },
            );
            line(
                ui,
                t,
                "Codes de connexion",
                "L'encoche propose le code à 6 chiffres quand une page le demande. Les clés restent dans le trousseau du système. Pour en ajouter : Alt+Espace, « codes ».",
                |ui| {
                    toggle(ui, &mut self.c.vault, t);
                },
            );
        });
    }
}
