//! Réglages : appliqués aussitôt, la barre les relit d'elle-même.
mod agents;
use super::{Tool, theme};
use crate::{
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
    naming: Option<(String, String)>, // l'agenda qu'on renomme : son adresse, son nom
    aim_name: bool,
    agents: agents::Card,
    brain: super::brain::Brain,
    fonts: Option<super::typo::Picker>, // le choix d'une police, ouvert
    page: usize,
    deep: bool,
    #[cfg_attr(windows, allow(dead_code))]
    asked: bool,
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
            naming: None,
            aim_name: false,
            agents: Default::default(),
            brain: Default::default(),
            fonts: None,
            page: 0,
            deep: false,
            asked: false,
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
    /// Ouvert sur une page : « lucarne settings apparence ».
    /// Échap dans le choix d'une police revient aux réglages au lieu de tout fermer.
    pub fn back(&mut self) -> bool {
        if self.fonts.take().is_none() {
            return false;
        }
        self.s.get().font_try = None;
        true
    }
    pub fn at(s: &S, page: &str) -> Settings {
        let mut o = Settings::new(s);
        if let Some(i) = PAGES
            .iter()
            .position(|p| p.to_lowercase() == page.to_lowercase())
        {
            (o.page, o.deep) = (i, true)
        }
        if page == "polices" {
            o.fonts = Some(Default::default())
        }
        o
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
const PAGES: [&str; 4] = ["Barre", "Apparence", "Comportement", "Données"];
/// Ce qu'une vignette montre au bord de l'écran.
#[derive(Clone, Copy)]
enum Bit {
    Notch,
    Apps,
    Titles,
    Words,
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
/// Une barre toute prête, en image.
pub fn preset_art(p: &Painter, s: Rect, t: &Theme, i: usize) {
    desk(
        p,
        s,
        t,
        match i {
            BARE => &[(Bit::Notch, 0.5, true), (Bit::Apps, 0.5, false)],
            FLUID => &[
                (Bit::Notch, 0.5, true),
                (Bit::Buttons, 1.0, true),
                (Bit::Apps, 0.5, false),
            ],
            MAC => &[
                (Bit::Menus, 0.0, true),
                (Bit::Notch, 0.5, true),
                (Bit::Buttons, 1.0, true),
                (Bit::Apps, 0.5, false),
            ],
            _ => &[
                (Bit::Words, 0.0, true),
                (Bit::Notch, 0.5, true),
                (Bit::Buttons, 1.0, true),
                (Bit::Titles, 0.0, false),
            ],
        },
        i == BARE,
    );
}
/// Bureau miniature : fond, fenêtre, et les morceaux de la barre à leur place. `ghost` : cachés, à peine tracés.
fn desk(p: &Painter, s: Rect, t: &Theme, bits: &[(Bit, f32, bool)], ghost: bool) {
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
    let (glass, ink) = if ghost {
        (glass.gamma_multiply(0.3), ink.gamma_multiply(0.35))
    } else {
        (glass, ink)
    };
    let mute = |c: Color32| if ghost { c.gamma_multiply(0.3) } else { c };
    for &(b, x, top) in bits {
        let (w, h) = match b {
            Bit::Notch => (34.0, 9.0),
            Bit::Apps => (50.0, 11.0),
            Bit::Titles => (112.0, 9.0),
            Bit::Words => (30.0, 8.0),
            Bit::Menus => (40.0, 8.0),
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
        let y = if top {
            if matches!(b, Bit::Notch) {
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
                    mute(col(i)),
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
            Bit::Notch => {
                p.rect_filled(
                    r,
                    CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 5,
                        se: 5,
                    },
                    mute(Color32::from_black_alpha(225)),
                );
                if !ghost {
                    rr(
                        p,
                        Rect::from_center_size(pos2(cx, y), vec2(w * 0.4, 2.2 * k)),
                        1.2,
                        Color32::from_white_alpha(210),
                    )
                }
            }
            Bit::Apps => {
                rr(p, r, h / 2.0, glass);
                dots(cx, 5, &app)
            }
            Bit::Titles => {
                rr(p, r, h / 2.0, glass);
                for i in 0..4 {
                    let x = r.left() + (9.0 + i as f32 * 26.0) * k;
                    rr(
                        p,
                        Rect::from_center_size(pos2(x, y), Vec2::splat(5.0 * k)),
                        1.8,
                        mute(app(i)),
                    );
                    line(x + 10.0 * k, 11.0 * k)
                }
            }
            Bit::Words => {
                rr(p, r, h / 2.0, glass);
                line(cx, w * 0.62)
            }
            Bit::Buttons => {
                rr(p, r, h / 2.0, glass);
                for i in -1..=1 {
                    p.circle_filled(pos2(cx + i as f32 * 6.0 * k, y), 1.6 * k, ink);
                }
            }
            Bit::Menus => {
                rr(p, r, h / 2.0, glass);
                for (x, w) in [(-11.0, 10.0), (1.0, 7.0), (12.0, 8.0)] {
                    line(cx + x * k, w * k)
                }
            }
        }
    }
    p.rect_stroke(s, R_CTRL, Stroke::new(1.0, t.line), StrokeKind::Outside);
}
/// Les morceaux de chaque disposition, numérotées comme dans `LAYOUTS`.
fn bits(layout: usize) -> &'static [(Bit, f32, bool)] {
    match layout {
        0 => &[
            (Bit::Words, 0.0, true),
            (Bit::Apps, 0.5, true),
            (Bit::Buttons, 1.0, true),
        ],
        1 => &[
            (Bit::Notch, 0.5, true),
            (Bit::Words, 0.0, false),
            (Bit::Apps, 0.5, false),
            (Bit::Buttons, 1.0, false),
        ],
        3 => &[
            (Bit::Words, 0.0, true),
            (Bit::Notch, 0.5, true),
            (Bit::Buttons, 1.0, true),
            (Bit::Apps, 0.5, false),
        ],
        _ => &[
            (Bit::Words, 0.0, false),
            (Bit::Apps, 0.5, false),
            (Bit::Buttons, 1.0, false),
        ],
    }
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
/// Les barres toutes prêtes, en images ; ce que chacune fait s'écrit dessous. `big` : seules sur leur page, par deux.
fn preset_tiles(ui: &mut Ui, t: &Theme, art: &Theme, c: &mut Config, big: bool) {
    let now = c.preset_now();
    let mut seen = now;
    let n = if ui.available_width() < 600.0 || (big && ui.available_width() < 720.0) {
        2
    } else {
        4
    };
    let w = (ui.available_width() - 10.0 * (n - 1) as f32) / n as f32;
    ui.spacing_mut().item_spacing.y = 8.0;
    for row in PRESETS.chunks(n) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, name, ..) in row {
                let r = tile(
                    ui,
                    t,
                    vec2(w, if big { 146.0 } else { 124.0 }),
                    ("tout prêt", i),
                    name,
                    now == Some(*i),
                    |p, q| {
                        preset_art(
                            p,
                            Rect::from_min_max(
                                q.min + vec2(8.0, 8.0),
                                pos2(q.right() - 8.0, q.bottom() - 30.0),
                            ),
                            art,
                            *i,
                        )
                    },
                );
                if r.hovered() {
                    seen = Some(*i)
                }
                if r.clicked() {
                    c.choose(*i)
                }
            }
        });
    }
    // Toujours deux lignes : rien ne saute dessous quand on passe d'une vignette à l'autre.
    let say = seen.and_then(|i| PRESETS.iter().find(|p| p.0 == i)).map_or(
        "Ta barre à toi. Un clic sur une vignette l'essaie, « Ma barre » y revient.",
        |p| p.3,
    );
    ui.allocate_ui(vec2(ui.available_width(), 32.0), |ui| {
        ui.set_min_height(32.0);
        ui.add(Label::new(RichText::new(say).font(regular(12.0)).color(t.dim)).wrap())
    });
}
/// Clair, sombre ou les deux : ce que Lucarne donnera, dans les couleurs du thème en place.
fn shade_tiles(ui: &mut Ui, t: &Theme, seed: Seed, c: &mut Config) {
    let w = (ui.available_width() - 20.0) / 3.0;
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
                        Shade::Light => desk(p, q, &look(false), bits(1), false),
                        Shade::Dark => desk(p, q, &look(true), bits(1), false),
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
                                    bits(1),
                                    false,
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
    let w = (ui.available_width() - 30.0) / 4.0;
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
    let n = if ui.available_width() > 620.0 { 6 } else { 4 };
    let w = (ui.available_width() - 10.0 * (n - 1) as f32) / n as f32;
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
                    c.palette = *id;
                    c.accent = Accent::Auto
                }
            }
        });
    }
}
/// Dispositions, dans l'ordre où elles sont proposées.
pub const LAYOUTS: [(usize, &str); 4] = [
    (0, "Tout en haut"),
    (1, "Encoche + barre"),
    (3, "Deux barres"),
    (2, "Tout en bas"),
];
/// Une vignette par disposition.
pub fn layout_tiles(ui: &mut Ui, t: &Theme, c: &mut Config) {
    let w = (ui.available_width() - 30.0) / 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (i, name) in LAYOUTS {
            let (mut q, _) = ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
            let (resp, h) = tap(ui, &mut q, ("disposition", i));
            let on = c.layout() == i;
            let p = ui.painter();
            rr(p, q, R_CARD, t.surface.lerp_to_gamma(t.raised, h));
            if on {
                p.rect_stroke(
                    q,
                    CornerRadius::same(R_CARD as u8),
                    Stroke::new(2.0, t.fill),
                    StrokeKind::Inside,
                );
            }
            desk(
                p,
                Rect::from_min_max(
                    q.min + vec2(10.0, 10.0),
                    pos2(q.right() - 10.0, q.bottom() - 38.0),
                ),
                t,
                bits(i),
                false,
            );
            text(
                p,
                pos2(q.center().x, q.bottom() - 19.0),
                Align2::CENTER_CENTER,
                name,
                semi(13.0),
                if on { t.text } else { t.dim },
            );
            if resp.clicked() {
                c.set_layout(i)
            }
        }
    });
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
    /// Thème, couleurs et fond du bureau entier : suivre le soleil, ou en choisir un.
    #[cfg(target_os = "linux")]
    fn cycle_card(&mut self, ui: &mut Ui, t: &Theme) {
        use crate::sys::cycle::*;
        let (c, busy, err) = {
            let d = self.s.get();
            (d.cycle.clone(), d.cycle_busy, d.cycle_err.clone())
        };
        if !std::mem::replace(&mut self.asked, true) {
            change(&self.s, || Ok(()))
        }
        let Some(c) = c else { return };
        let three = |ui: &mut Ui, names: [&str; 3], on: Pick, sun: bool| {
            choice(
                ui,
                t,
                &[
                    (names[0], on == Pick::Auto),
                    (names[1], on == Pick::Light),
                    (names[2], on == Pick::Dark),
                ][if sun { 0 } else { 1 }..],
            )
            .map(|i| [Pick::Auto, Pick::Light, Pick::Dark][if sun { i } else { i + 1 }])
        };
        let s = self.s.clone();
        card(ui, t, "Jour et nuit, sur tout le bureau", |ui| {
            if let Some(e) = &err {
                ui.label(RichText::new(e).color(t.warn));
            }
            ui.add_enabled_ui(!busy, |ui| {
                let full = c.sun && c.theme == Pick::Auto && c.warm == Pick::Auto && matches!(c.wall, Some(Pick::Auto) | None);
                if c.sun {
                    line(ui, t, "Tout suivre le soleil", "Thème, couleurs et fond d'écran, en un clic.", |ui| {
                        if button(ui, "", if full { "Actif" } else { "Activer" }, full, t).clicked() && !full { let wall = c.wall.is_some(); change(&s, move || { set_theme(Pick::Auto)?; set_warm(Pick::Auto)?; if wall { set_wall(Pick::Auto)? } Ok(()) }) }
                    });
                }
                let say = if c.sun { format!("{} le jour, {} la nuit. KDE applique ces thèmes en entier : icônes et couleurs réglées à part sont remplacées.", c.light, c.dark) } else { "Le passage automatique demande Plasma 6.5.".into() };
                line(ui, t, "Thème", &say, |ui| if let Some(p) = three(ui, ["Auto", "Clair", "Sombre"], c.theme, c.sun) { change(&s, move || set_theme(p)) });
                line(ui, t, "Couleurs chaudes", "Moins de bleu à l'écran, pour les yeux et le sommeil.", |ui| if let Some(p) = three(ui, ["Le soir", "Jamais", "Toujours"], c.warm, true) { change(&s, move || set_warm(p)) });
                if c.warm != Pick::Light {
                    let v = [5200, 4500, 3600];
                    let near = (0..3).min_by_key(|i| c.heat.abs_diff(v[*i])).unwrap_or(1);
                    line(ui, t, "Chaleur", "L'écran la montre quelques secondes.", |ui| if let Some(i) = choice(ui, t, &[("Légère", near == 0), ("Moyenne", near == 1), ("Forte", near == 2)]) { change(&s, move || set_heat(v[i])) });
                }
                if let Some(w) = c.wall {
                    let say = if w == Pick::Own { "Lucarne en prépare une version claire et une version sombre. Ton image n'est pas modifiée." } else { "Deux versions de ton image. L'originale n'est pas modifiée." };
                    line(ui, t, "Fond d'écran", say, |ui| if c.sun { if let Some(p) = three(ui, ["Auto", "Clair", "Sombre"], w, true) { change(&s, move || set_wall(p)) } } else if button(ui, "", "Suivre le thème", w == Pick::Auto, t).clicked() { change(&s, || set_wall(Pick::Auto)) });
                }
                if c.sun { line(ui, t, "Horaires", "Lever et coucher du soleil, ou les heures que tu fixes dans KDE.", |ui| if button(ui, "", "Régler", false, t).clicked() { open_sun() }) }
                if c.changed { line(ui, t, "Remettre comme avant", "Thème, couleurs et fond d'avant Lucarne.", |ui| if button(ui, "", "Remettre", false, t).clicked() { change(&s, restore) }) }
            });
        });
    }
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
        if let Some(f) = &mut self.fonts {
            if f.ui(ui, &t, &self.s, &mut self.c, panel) {
                self.fonts = None
            }
            if self.c != before {
                self.s.set(|c| c.adopt(&before, &self.c));
                ui.ctx().request_repaint();
            }
            return;
        }
        // Deux niveaux : l'essentiel en images, ou tout. Une page demandée par son nom s'ouvre quoi qu'il en soit.
        let mut all = self.c.expert || self.deep;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Réglages").font(display(20.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if toggle(ui, &mut all, &t)
                    .on_hover_text("Montre tous les réglages, rangés par page")
                    .changed()
                {
                    (self.c.expert, self.deep) = (all, false)
                }
                ui.label(RichText::new("Avancé").font(semi(13.0)).color(if all {
                    t.text
                } else {
                    t.dim
                }));
            });
        });
        ui.add_space(4.0);
        if all
            && let Some(i) = segments(
                ui,
                &t,
                &[0, 1, 2, 3].map(|i| (PAGES[i], i == self.page)),
                true,
            )
        {
            self.page = i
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
        // Chaque page garde sa propre hauteur de lecture, avec un pied de page fixe pour quitter Lucarne en 1 clic.
        let scroll_h = (ui.available_height() - 52.0).max(120.0);
        ScrollArea::vertical()
            .id_salt((all, self.page))
            .max_height(scroll_h)
            .auto_shrink(false)
            .show(ui, |ui| {
                if panel {
                    ui.set_max_width(ui.available_width() - 8.0)
                }
                if !all {
                    return self.first_page(ui, &t);
                }
                match self.page {
                    0 => self.bar_page(ui, &t),
                    1 => self.look_page(ui, &t),
                    2 => self.use_page(ui, &t),
                    _ => self.data_page(ui, &t),
                }
            });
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
    /// Tout ce dont la plupart des gens auront besoin, en images. Le reste attend derrière « Avancé ».
    fn first_page(&mut self, ui: &mut Ui, t: &Theme) {
        let seed = self.s.get().seed;
        #[cfg(windows)]
        if matches!(self.s.get().update, crate::update::Update::Ready(..)) {
            self.version_card(ui, t)
        }
        card(ui, t, "Style de barre", |ui| {
            preset_tiles(ui, t, &theme(&self.s), &mut self.c, true);
            self.mine_lines(ui, t);
        });
        self.squeezed_card(ui, t);
        card(ui, t, "Clair ou sombre", |ui| {
            shade_tiles(ui, t, seed, &mut self.c)
        });
        card(ui, t, "Taille", |ui| size_tiles(ui, t, &mut self.c));
        card(ui, t, "Démarrage", |ui| self.start_line(ui, t));
        card(ui, t, "Aller plus loin", |ui| {
            line(
                ui,
                t,
                "Widget Studio",
                "Compose ta barre : musique, météo, performances, temps d'écran…",
                |ui| {
                    if button(ui, ic::SQUARES_FOUR, "Ouvrir", false, t).clicked() {
                        self.s.update(|d| {
                            d.cmds.push(Cmd::Studio);
                            true
                        });
                    }
                },
            );
            self.welcome_line(ui, t);
            line(
                ui,
                t,
                "Tous les réglages",
                "Thèmes de couleur, animations, agendas, météo, ce que montre chaque barre…",
                |ui| {
                    if button(ui, "", "Afficher", false, t).clicked() {
                        self.c.expert = true
                    }
                },
            );
        });
    }
    /// Ce que l'utilisateur a changé à la barre toute prête, et le chemin du retour.
    fn mine_lines(&mut self, ui: &mut Ui, t: &Theme) {
        let mine = self.c.touched();
        if !mine.is_empty() {
            line(
                ui,
                t,
                &format!("Avec tes choix : {}", mine.join(", ")),
                "Ils te suivent d'une barre toute prête à l'autre.",
                |ui| {
                    if button(ui, "", "Remettre d'origine", false, t).clicked() {
                        self.c.pristine()
                    }
                },
            )
        }
        if self.c.mine.is_some() && self.c.preset_now().is_some() {
            line(
                ui,
                t,
                "Ma barre",
                "La tienne, telle qu'elle était avant d'en essayer une autre.",
                |ui| {
                    if button(ui, "", "Reprendre", false, t).clicked() {
                        self.c.back()
                    }
                },
            )
        }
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
    fn bar_page(&mut self, ui: &mut Ui, t: &Theme) {
        // Les libellés suivent la disposition : « En bas » n'a de sens que s'il y a deux bords.
        let place = |ui: &mut Ui, split: bool, now: usize| {
            if split {
                choice(
                    ui,
                    t,
                    &[
                        ("Encoche", now == 0),
                        ("En haut", now == 1),
                        ("En bas", now == 2),
                    ],
                )
                .map(|i| [Place::Pill, Place::Top, Place::Bar][i])
            } else {
                choice(ui, t, &[("Encoche", now == 0), ("Barre", now != 0)])
                    .map(|i| [Place::Pill, Place::Bar][i])
            }
        };
        card(ui, t, "Style de barre", |ui| {
            preset_tiles(ui, t, &theme(&self.s), &mut self.c, false);
            self.mine_lines(ui, t);
            line(
                ui,
                t,
                "Économe",
                "Coupe d'un geste la transparence, les animations et les miniatures. Pour un vieux PC ou la batterie.",
                |ui| {
                    let mut on = self.c.frugal();
                    if toggle(ui, &mut on, t).changed() {
                        self.c.set_frugal(on)
                    }
                },
            );
        });
        self.squeezed_card(ui, t);
        card(ui, t, "Disposition", |ui| {
            if let Some(i) = segments(ui, t, &LAYOUTS.map(|l| (l.1, l.0 == self.c.layout())), true)
            {
                self.c.set_layout(LAYOUTS[i].0)
            }
            ui.label(
                RichText::new(match self.c.layout() {
                    0 => "Tout sur une ligne en haut. La barre du système reste en bas.",
                    1 => "L'encoche seule en haut, une barre des tâches en bas.",
                    2 => "Tout sur une ligne en bas, à la place de la barre du système.",
                    _ => {
                        "En haut les infos et les boutons, en bas la recherche et les applications."
                    }
                })
                .font(regular(12.0))
                .color(t.dim),
            );
            line(
                ui,
                t,
                "Fond",
                if self.c.solid {
                    "Une barre d'un bord à l'autre de l'écran."
                } else {
                    "Des îlots séparés : le fond d'écran reste visible entre eux."
                },
                |ui| {
                    if let Some(i) = choice(
                        ui,
                        t,
                        &[("Îlots", !self.c.solid), ("Barre pleine", self.c.solid)],
                    ) {
                        self.c.solid = i == 1
                    }
                },
            );
            if self.c.split {
                line(
                    ui,
                    t,
                    "Place des applications",
                    "Où elles se rangent dans la barre du bas.",
                    |ui| {
                        if let Some(i) = choice(
                            ui,
                            t,
                            &[("Au centre", self.c.center), ("À gauche", !self.c.center)],
                        ) {
                            self.c.center = i == 0
                        }
                    },
                );
                line(
                    ui,
                    t,
                    "Densité",
                    if self.c.thick {
                        "Grandes icônes, faciles à viser."
                    } else {
                        "Petites icônes, plus de place pour les fenêtres."
                    },
                    |ui| {
                        if let Some(i) = choice(
                            ui,
                            t,
                            &[("Compacte", !self.c.thick), ("Confort", self.c.thick)],
                        ) {
                            self.c.thick = i == 1
                        }
                    },
                );
            }
        });
        card(ui, t, "Applications", |ui| {
            line(
                ui,
                t,
                "Applications dans la barre",
                if self.c.show_apps {
                    "Les épinglées et celles qui sont ouvertes. Clic droit pour leurs options, glisser pour les ranger."
                } else {
                    "Coupé : il ne reste que le bouton de recherche."
                },
                |ui| {
                    toggle(ui, &mut self.c.show_apps, t);
                },
            );
            // Sans applications dans la barre, ces réglages ne changeraient rien.
            if self.c.show_apps {
                line(
                    ui,
                    t,
                    "Titres des fenêtres",
                    "Un bouton par fenêtre, avec son titre, au lieu d'une icône par application.",
                    |ui| {
                        toggle(ui, &mut self.c.labels, t);
                    },
                );
                line(
                    ui,
                    t,
                    "Clic du milieu",
                    if self.c.middle_close {
                        "Sur une icône : ferme la fenêtre."
                    } else {
                        "Sur une icône : ouvre une fenêtre de plus."
                    },
                    |ui| {
                        if let Some(i) = choice(
                            ui,
                            t,
                            &[
                                ("Fermer", self.c.middle_close),
                                ("Rouvrir", !self.c.middle_close),
                            ],
                        ) {
                            self.c.middle_close = i == 0
                        }
                    },
                );
            }
            if cfg!(target_os = "linux") {
                line(
                    ui,
                    t,
                    "Miniatures des fenêtres",
                    "Leur image en petit, au survol d'une icône et avec Meta+Tab.",
                    |ui| {
                        toggle(ui, &mut self.c.previews, t);
                    },
                );
                line(
                    ui,
                    t,
                    "Menus des applications",
                    "Façon Mac (KDE) : Fichier, Édition… quittent les fenêtres et s'ouvrent depuis le nom de l'application. Relance celles déjà ouvertes.",
                    |ui| {
                        toggle(ui, &mut self.c.app_menu, t);
                    },
                );
            }
        });
        card(ui, t, "Infos système", |ui| {
            let (p, h) = (self.c.info_in_pill(), self.c.info_top());
            line(
                ui,
                t,
                "Où les lire",
                if p {
                    "Dans l'encoche, onglet Système. Rien n'est affiché en permanence, sauf un vrai souci."
                } else {
                    "Affichées en permanence. Choisis lesquelles ci-dessous."
                },
                |ui| {
                    if let Some(v) = place(
                        ui,
                        self.c.split,
                        if p {
                            0
                        } else if h {
                            1
                        } else {
                            2
                        },
                    ) {
                        self.c.info = match v {
                            Place::Pill => Info::Pill,
                            Place::Top => Info::Top,
                            Place::Bar => Info::Bar,
                        }
                    }
                },
            );
            if !p {
                ui.horizontal_wrapped(|ui| {
                    for (id, n) in WIDGETS {
                        let g = match id {
                            Meter::Cpu => ic::CPU,
                            Meter::Ram => ic::MEMORY,
                            Meter::Net => ic::ARROW_DOWN,
                            Meter::Up => ic::ARROW_UP,
                            Meter::Temp => ic::THERMOMETER,
                            Meter::Disk => ic::HARD_DRIVE,
                            Meter::Weather => ic::CLOUD_SUN,
                            Meter::Todo => ic::CHECK_CIRCLE,
                            Meter::Event => ic::CALENDAR_BLANK,
                            Meter::Uptime => ic::HOURGLASS,
                        };
                        let on = self.c.widgets.contains(&id);
                        if pick(ui, g, n, on, t).clicked() {
                            if on {
                                self.c.widgets.retain(|w| *w != id)
                            } else {
                                self.c.widgets.push(id)
                            }
                        }
                    }
                });
                if self.c.widgets.contains(&Meter::Weather) && !self.c.weather {
                    ui.label(
                        RichText::new(
                            "La météo attend ta ville : page Données, Services en ligne.",
                        )
                        .font(regular(12.0))
                        .color(t.warn),
                    );
                }
                line(
                    ui,
                    t,
                    "Petits graphiques",
                    "Une courbe pour le processeur, un anneau pour la mémoire et le disque, s'il y a la place.",
                    |ui| {
                        toggle(ui, &mut self.c.gauges, t);
                    },
                );
            }
        });
        card(ui, t, "Réseau, son et autres boutons", |ui| {
            let (p, h) = (self.c.status_in_pill(), self.c.status_top());
            line(
                ui,
                t,
                "Où les mettre",
                if p {
                    "Dans l'encoche seulement, onglet Contrôles. La barre garde la recherche et les applications."
                } else {
                    "Sur la barre. L'onglet Contrôles de l'encoche les garde aussi."
                },
                |ui| {
                    if let Some(v) = place(
                        ui,
                        self.c.split,
                        if p {
                            0
                        } else if h {
                            1
                        } else {
                            2
                        },
                    ) {
                        self.c.status = v
                    }
                },
            );
            if !p {
                let is = |v: &[Btn]| {
                    self.c.buttons.len() == v.len() && v.iter().all(|x| self.c.buttons.contains(x))
                };
                let all = BUTTONS.map(|b| b.0);
                let (few, full) = (is(&MINIMAL), is(&all));
                line(
                    ui,
                    t,
                    "Lesquels",
                    "Micro coupé, silence et PC éveillé s'ajoutent seuls, le temps qu'ils durent.",
                    |ui| {
                        if let Some(i) = choice(ui, t, &[("L'essentiel", few), ("Tous", full)]) {
                            self.c.buttons = if i == 0 {
                                MINIMAL.to_vec()
                            } else {
                                all.to_vec()
                            }
                        }
                    },
                );
                ui.horizontal_wrapped(|ui| {
                    for (id, n) in BUTTONS {
                        let on = self.c.buttons.contains(&id);
                        if pick(ui, "", n, on, t).clicked() {
                            if on {
                                self.c.buttons.retain(|b| *b != id)
                            } else {
                                self.c.buttons.push(id)
                            }
                        }
                    }
                });
            }
            if cfg!(target_os = "linux") {
                line(
                    ui,
                    t,
                    "Applications en arrière-plan",
                    if p {
                        "Leurs petites icônes, dans l'onglet Contrôles. Clic droit pour leur menu."
                    } else {
                        "Leurs petites icônes, à côté des boutons. Clic droit pour leur menu."
                    },
                    |ui| {
                        toggle(ui, &mut self.c.tray, t);
                    },
                )
            }
        });
        card(ui, t, "Encoche", |ui| {
            // Fondue dans une barre pleine, sa forme ne se voit plus.
            if !self.c.fused() {
                line(
                    ui,
                    t,
                    "Forme",
                    if self.c.notch {
                        "Soudée au bord de l'écran, comme sur un MacBook."
                    } else {
                        "Une pilule détachée du bord."
                    },
                    |ui| {
                        if let Some(i) = choice(
                            ui,
                            t,
                            &[("Encoche", self.c.notch), ("Flottante", !self.c.notch)],
                        ) {
                            self.c.notch = i == 0
                        }
                    },
                )
            }
            line(ui, t, "Date", "À côté de l'heure.", |ui| {
                toggle(ui, &mut self.c.show_date, t);
            });
            if self.c.status_in_pill() || (self.c.split && !self.c.status_top()) {
                line(
                    ui,
                    t,
                    "Réseau et son à côté de l'heure",
                    if self.c.status_in_pill() {
                        "Un clic ouvre les contrôles, la molette règle le volume."
                    } else {
                        "Les mêmes que dans la barre du bas, toujours sous les yeux."
                    },
                    |ui| {
                        toggle(ui, &mut self.c.pill_status, t);
                    },
                )
            }
            line(
                ui,
                t,
                "S'ouvre au survol",
                if self.c.hub_hover {
                    "La souris dessus suffit à déplier le panneau."
                } else {
                    "Il faut cliquer pour l'ouvrir."
                },
                |ui| {
                    toggle(ui, &mut self.c.hub_hover, t);
                },
            );
            line(
                ui,
                t,
                "Attire ce que tu glisses",
                if self.c.magnet {
                    "Dès que tu glisses un fichier, une image ou du texte, elle s'ouvre pour le recevoir. Pas pour un onglet de navigateur."
                } else {
                    "Il faut amener le fichier jusqu'à la barre."
                },
                |ui| {
                    toggle(ui, &mut self.c.magnet, t);
                },
            );
            line(
                ui,
                t,
                "Surgit pour une alerte",
                "Même cachée, elle vient montrer un code, une notification ou la fin d'un minuteur.",
                |ui| {
                    toggle(ui, &mut self.c.peek, t);
                },
            );
            line(
                ui,
                t,
                "Discrète quand on partage l'écran",
                "Codes, notifications et notes se cachent dès que ton écran est partagé ou enregistré.",
                |ui| {
                    toggle(ui, &mut self.c.discreet, t);
                },
            );
            if cfg!(target_os = "linux") {
                line(
                    ui,
                    t,
                    "Micro, caméra et écran",
                    "Dit quelle application t'écoute, te filme ou reçoit ton écran, tant que ça dure.",
                    |ui| {
                        toggle(ui, &mut self.c.live, t);
                    },
                )
            }
        });
    }
    fn squeezed_card(&mut self, ui: &mut Ui, t: &Theme) {
        // Un réglage allumé qui ne change rien à l'écran laisse croire à un bug : on dit pourquoi, et quoi faire.
        let lost = self.s.get().squeezed.clone();
        if !lost.is_empty() {
            card(ui, t, "Pas assez de place", |ui| {
                let say = if self.c.split {
                    "Baisse la taille de l'interface (Apparence), ou mets moins de choses sur le même bord."
                } else {
                    "La barre partage sa ligne avec l'encoche. « Encoche + barre » ou « Deux barres » donnent toute la largeur."
                };
                line(
                    ui,
                    t,
                    &format!("Allumé, mais caché : {}", lost.join(", ")),
                    say,
                    |ui| {
                        if !self.c.split && button(ui, "", "Deux barres", true, t).clicked() {
                            self.c.set_layout(3)
                        }
                    },
                );
            });
        }
    }
    fn look_page(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Thèmes", |ui| {
            let seed = self.s.get().seed;
            theme_tiles(ui, t, seed, &mut self.c)
        });
        card(ui, t, "Apparence", |ui| {
            let m = &mut self.c.theme;
            line(
                ui,
                t,
                "Clair ou sombre",
                "Pour Lucarne seulement. Auto suit ton bureau.",
                |ui| {
                    let o = [Shade::Auto, Shade::Dark, Shade::Light];
                    if let Some(i) = choice(
                        ui,
                        t,
                        &[
                            ("Auto", *m == o[0]),
                            ("Sombre", *m == o[1]),
                            ("Clair", *m == o[2]),
                        ],
                    ) {
                        *m = o[i]
                    }
                },
            );
            line(
                ui,
                t,
                "Couleur des boutons",
                "« A » garde celle du thème.",
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for h in [300, 250, 200, 150, 95, 55, 20]
                        .map(Accent::Hue)
                        .into_iter()
                        .chain([Accent::Auto])
                    {
                        let on = self.c.accent == h;
                        let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                        let c = h.hue().map_or_else(
                            || {
                                self.c
                                    .palette
                                    .palette()
                                    .map_or_else(
                                        || Theme::from_seed(self.s.get().seed, t.dark),
                                        |p| Theme::from_palette(p, t.dark),
                                    )
                                    .fill
                            },
                            |h| t.accented(h).fill,
                        );
                        ui.painter().circle_filled(r.center(), 8.0, c);
                        if on || resp.hovered() {
                            ui.painter().circle_stroke(
                                r.center(),
                                10.5,
                                Stroke::new(1.5, if on { t.text } else { t.dim }),
                            );
                        }
                        if h == Accent::Auto {
                            text(
                                ui.painter(),
                                r.center(),
                                Align2::CENTER_CENTER,
                                "A",
                                semi(10.0),
                                t.on_accent,
                            );
                        }
                        if resp.clicked() {
                            self.c.accent = h
                        }
                    }
                },
            );
            line(
                ui,
                t,
                "Taille",
                "Textes, icônes et barres, tout ensemble.",
                |ui| {
                    if let Some(i) = choice(
                        ui,
                        t,
                        &SIZES.map(|(z, n)| (n, (self.c.zoom - z).abs() < 0.05)),
                    ) {
                        self.c.zoom = SIZES[i].0
                    }
                },
            );
            line(
                ui,
                t,
                "Police",
                "Cinq polices choisies pour l'écran, et toutes celles du PC.",
                |ui| {
                    if button(ui, ic::TEXT_AA, self.c.font.name(), false, t).clicked() {
                        self.fonts = Some(Default::default())
                    }
                },
            );
            line(
                ui,
                t,
                "Matière",
                if self.c.frost && self.c.liquid {
                    "Le fond d'écran se courbe sur les bords, comme sous une goutte. Devant une fenêtre, un simple flou."
                } else if self.c.frost {
                    "Ce qui est derrière se devine, flouté et teinté."
                } else {
                    "Un fond plein, sans flou : le plus lisible et le plus léger."
                },
                |ui| {
                    if let Some(i) = choice(
                        ui,
                        t,
                        &[
                            ("Unie", !self.c.frost),
                            ("Dépolie", self.c.frost && !self.c.liquid),
                            ("Liquide", self.c.frost && self.c.liquid),
                        ],
                    ) {
                        (self.c.frost, self.c.liquid) =
                            (i > 0, if i > 0 { i == 2 } else { self.c.liquid })
                    }
                },
            );
            if self.c.frost {
                line(
                    ui,
                    t,
                    "Transparence",
                    "À droite on voit mieux au travers, à gauche on lit mieux.",
                    |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover());
                        if let Some(v) = slider_page(ui, r, 1.0 - self.c.tint, ic::EYE, t, "verre")
                        {
                            self.c.tint = 1.0 - v
                        }
                    },
                );
            } else {
                line(
                    ui,
                    t,
                    "Fond de la barre",
                    "À gauche plus discret, à droite plein. Les panneaux restent pleins.",
                    |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover());
                        if let Some(v) =
                            slider_page(ui, r, (self.c.opacity - 0.3) / 0.7, ic::EYE, t, "opacite")
                        {
                            self.c.opacity = 0.3 + 0.7 * v
                        }
                    },
                );
            }
        });
        card(ui, t, "Animations", |ui| {
            let k = self.c.pace(self.s.get().still).kind;
            let say = match k {
                Motion::Off if self.c.motion == Moves::Auto => "Coupées, comme dans ton système.",
                Motion::Off => "Tout apparaît d'un coup.",
                Motion::Calm => "Les mêmes mouvements, sans rebond ni lumière au clic.",
                _ => "La barre sort depuis la souris, un clic s'éclaire, les icônes rebondissent.",
            };
            line(ui, t, "Style", say, |ui| {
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
            if k != Motion::Off {
                let v = [0.7, 1.0, 1.5];
                let cur = self.c.pace;
                let on = |i: usize| (cur - v[i]).abs() < 0.05;
                line(
                    ui,
                    t,
                    "Vitesse",
                    "Celle des panneaux et des barres.",
                    |ui| {
                        if let Some(i) = choice(
                            ui,
                            t,
                            &[("Lente", on(0)), ("Normale", on(1)), ("Rapide", on(2))],
                        ) {
                            self.c.pace = v[i]
                        }
                    },
                );
            }
        });
        card(ui, t, "Sons", |ui| {
            use crate::haptic::{Cue, try_on};
            let o = [Feel::Silk, Feel::Tactile, Feel::Silent];
            let say = match self.c.feel {
                Feel::Silk => "Ronds et lointains, comme étouffés par un tissu.",
                Feel::Tactile => "Courts et boisés, comme une touche sous le doigt.",
                Feel::Silent => "Lucarne ne fait aucun bruit.",
            };
            line(ui, t, "Toucher", say, |ui| {
                let now = self.c.feel;
                if let Some(i) = choice(
                    ui,
                    t,
                    &[
                        ("Soie", now == o[0]),
                        ("Tactile", now == o[1]),
                        ("Silencieux", now == o[2]),
                    ],
                ) {
                    self.c.feel = o[i];
                    try_on(Cue::Notice, o[i], self.c.feel_volume)
                }
            });
            if self.c.feel != Feel::Silent {
                line(
                    ui,
                    t,
                    "Volume des effets",
                    "Curseurs, notifications, codes et minuteur. Sous de la musique, les curseurs se taisent.",
                    |ui| {
                        if button(ui, "", "Écouter", false, t).clicked() {
                            try_on(Cue::Done, self.c.feel, self.c.feel_volume)
                        }
                        ui.add_space(8.0);
                        let (r, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover());
                        if let Some(v) =
                            slider_page(ui, r, self.c.feel_volume, ic::SPEAKER_HIGH, t, "effets")
                        {
                            self.c.feel_volume = v
                        }
                    },
                );
            }
        });
        #[cfg(target_os = "linux")]
        self.cycle_card(ui, t);
    }
    fn use_page(&mut self, ui: &mut Ui, t: &Theme) {
        let split = self.c.split;
        let show = |ui: &mut Ui, m: &mut Show, title: &str, say: [&str; 3]| {
            let o = [Show::Dodge, Show::Hidden, Show::Fixed];
            let i = o.iter().position(|x| x == m).unwrap_or(0);
            line(ui, t, title, say[i], |ui| {
                if let Some(i) = choice(
                    ui,
                    t,
                    &[("Auto", i == 0), ("Cachée", i == 1), ("Toujours", i == 2)],
                ) {
                    *m = o[i]
                }
            });
        };
        card(ui, t, "Quand se montrer", |ui| {
            show(
                ui,
                &mut self.c.mode,
                if split { "Barre du bas" } else { "La barre" },
                [
                    "Là quand rien ne la touche, elle s'efface devant une fenêtre. La souris au bord la ramène.",
                    "Jamais à l'écran. La souris au bord la fait venir.",
                    "Toujours visible. S'efface automatiquement devant un jeu ou une vidéo plein écran.",
                ],
            );
            let above = self.c.side_top() || self.c.status_top();
            if split {
                show(
                    ui,
                    &mut self.c.pill_mode,
                    if above { "Barre du haut" } else { "Encoche" },
                    [
                        "Là quand rien ne la touche, elle s'efface devant une fenêtre.",
                        "Jamais à l'écran, sauf alerte. La souris au milieu du bord haut la fait venir.",
                        "Toujours visible, posée discrètement au bord. S'efface devant un plein écran.",
                    ],
                )
            }
            line(
                ui,
                t,
                "Tout cacher maintenant",
                "Pour un vrai plein écran. Meta+Ctrl+B fait pareil ; la souris au bord rappelle les barres un instant.",
                |ui| {
                    let mut z = self.s.get().zen;
                    if toggle(ui, &mut z, t).changed() {
                        self.s.get().zen = z;
                        ui.ctx().request_repaint()
                    }
                },
            );
        });
        // Toujours visible, une barre n'a pas besoin qu'on l'appelle.
        if self.c.mode != Show::Fixed || (split && self.c.pill_mode != Show::Fixed) {
            card(ui, t, "La rappeler avec la souris", |ui| {
                line(
                    ui,
                    t,
                    "Bord de l'écran",
                    match self.c.edge {
                        Edge::Wide => {
                            "Toute la largeur du bord répond, même au-dessus des onglets d'un navigateur."
                        }
                        Edge::Never => {
                            "Le bord ne répond pas. Il reste le bureau vide et les raccourcis."
                        }
                        Edge::Smart => {
                            "Tout le bord répond (gauche, centre et droite). Devant un navigateur, un court maintien protège tes onglets."
                        }
                    },
                    |ui| {
                        let o = [Edge::Smart, Edge::Wide, Edge::Never];
                        if let Some(i) = choice(
                            ui,
                            t,
                            &[
                                ("Malin", self.c.edge == o[0]),
                                ("Partout", self.c.edge == o[1]),
                                ("Jamais", self.c.edge == o[2]),
                            ],
                        ) {
                            self.c.edge = o[i]
                        }
                    },
                );
                if self.c.edge != Edge::Never {
                    line(
                        ui,
                        t,
                        "Temps d'attente",
                        &format!(
                            "{:.0} ms contre le bord. Plus long, elle vient moins souvent par erreur.",
                            self.c.delay * 1000.0
                        ),
                        |ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover());
                            if let Some(v) =
                                slider_page(ui, r, self.c.delay / 0.8, ic::HOURGLASS, t, "delai")
                            {
                                self.c.delay = (v * 16.0).round() / 16.0 * 0.8
                            }
                        },
                    )
                }
            })
        }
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
                    "Elle se range, et Lucarne reprend la touche Meta (le lanceur) et Meta+1 à 9. Tout revient si tu coupes ce réglage ou fermes Lucarne.",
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
        });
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
                    line(ui, t, f.label(), &say, |ui| {
                        let (mut on, mut gone) = (f.on, false);
                        gone |= button(ui, ic::TRASH, "", false, t)
                            .on_hover_text("Retirer de Lucarne")
                            .clicked();
                        if button(ui, ic::PENCIL_SIMPLE, "", false, t)
                            .on_hover_text("Renommer")
                            .clicked()
                        {
                            self.naming = Some((f.url.clone(), f.label().to_owned()));
                            self.aim_name = true
                        }
                        if toggle(ui, &mut on, t).changed() || gone {
                            if gone {
                                crate::agendas::remove(&s, &f.url)
                            } else {
                                if let Some(x) = s.get().feeds.iter_mut().find(|x| x.url == f.url) {
                                    x.on = on
                                }
                                crate::agendas::changed(&s)
                            }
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
    /// Ce que les assistants IA de l'ordinateur peuvent demander, comment les brancher, et ce qu'ils ont demandé.
    fn ai_card(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Assistants IA", |ui| {
            line(
                ui,
                t,
                "Ouvrir Lucarne aux assistants",
                "Claude Code, Antigravity et d'autres peuvent demander ce que tu coches, rien de plus. Lucarne n'envoie rien, mais un assistant transmet ce qu'il lit à son propre service.",
                |ui| {
                    toggle(ui, &mut self.c.mcp, t);
                },
            );
            if !self.c.mcp {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for r in Reach::ALL {
                    let on = self.c.mcp_allow.contains(&r);
                    if pick(ui, "", r.label(), on, t).clicked() {
                        if on {
                            self.c.mcp_allow.retain(|x| *x != r)
                        } else {
                            self.c.mcp_allow.push(r)
                        }
                    }
                }
            });
            if self.c.mcp_allow.iter().any(|r| r.private()) {
                ui.label(
                    RichText::new("Copies et notes peuvent contenir un mot de passe. Lucarne retient ceux qu'elle reconnaît, pas tous.")
                        .font(regular(12.0))
                        .color(t.warn),
                );
            }
            let mut copy = |text: String, say: &str| {
                self.msg = Some((say.into(), false));
                crate::services::spawn("copier", move || {
                    let _ = crate::sys::copy(&text);
                })
            };
            line(
                ui,
                t,
                "Brancher Claude Code",
                "Copie une commande, à coller une seule fois dans un terminal.",
                |ui| {
                    if button(ui, "", "Copier la commande", false, t).clicked() {
                        copy(crate::mcp::claude_command(), "Commande copiée")
                    }
                },
            );
            line(
                ui,
                t,
                "Brancher un autre assistant",
                "Copie un bloc JSON pour son fichier de serveurs MCP. Antigravity : ~/.gemini/config/mcp_config.json.",
                |ui| {
                    if button(ui, "", "Copier le bloc", false, t).clicked() {
                        copy(crate::mcp::json_config(), "Bloc copié")
                    }
                },
            );
            let m = self.s.get().mcp.clone();
            if !m.log.is_empty() {
                ui.label(RichText::new("Dernières demandes").font(semi(13.0)));
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for a in m.log.iter().take(5) {
                        ui.label(
                            RichText::new(format!(
                                "{}   {} : {}{}",
                                a.at.format("%H:%M"),
                                a.who,
                                a.what.label(),
                                if a.ok { "" } else { ", sans réponse" }
                            ))
                            .font(regular(12.0))
                            .color(t.dim),
                        );
                    }
                });
            }
        });
    }
    fn data_page(&mut self, ui: &mut Ui, t: &Theme) {
        self.agendas_card(ui, t);
        let s = self.s.clone();
        self.agents.show(ui, t, &s, &mut self.c);
        self.ai_card(ui, t);
        self.brain.card(&self.s, ui, t);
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
        card(ui, t, "Fichiers", |ui| {
            line(
                ui,
                t,
                "Taille des dossiers",
                "Affichée à côté de chacun. À couper si tes fichiers sont sur un disque réseau lent.",
                |ui| {
                    toggle(ui, &mut self.c.files_sizes, t);
                },
            );
            if cfg!(target_os = "linux") {
                line(
                    ui,
                    t,
                    "Explorateur par défaut",
                    "Les dossiers s'ouvrent dans Lucarne, même depuis un navigateur. Coupé, celui d'avant reprend sa place.",
                    |ui| {
                        if toggle(ui, &mut self.c.files_default, t).changed() {
                            self.c.files_asked = true;
                            if let Err(e) = crate::sys::desk::manager(Some(self.c.files_default)) {
                                self.msg = Some((e, true));
                                self.c.files_default ^= true
                            }
                        }
                    },
                )
            }
        });
        self.version_card(ui, t);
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
                "Barres de musique en rythme",
                if cfg!(windows) {
                    "Elles suivent le son qui sort du PC, jamais le micro. Rien n'est gardé."
                } else {
                    "Elles suivent le son qui sort du PC, jamais le micro. Rien n'est gardé. KDE peut afficher son icône de micro pendant ce temps."
                },
                |ui| {
                    toggle(ui, &mut self.c.rhythm, t);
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
        card(ui, t, "Aide et fichier de réglages", |ui| {
            self.welcome_line(ui, t);
            line(
                ui,
                t,
                "Astuces",
                "Un mot à la première utilisation d'un panneau, jusqu'à ce qu'il ait servi.",
                |ui| {
                    toggle(ui, &mut self.c.hints, t);
                },
            );
            line(
                ui,
                t,
                "Fichier de réglages (config.json)",
                "Tous les réglages en texte, à modifier à la main pendant que la barre tourne.",
                |ui| {
                    if button(ui, "", "Ouvrir", false, t).clicked()
                        && let Err(e) = crate::sys::open(&crate::config::path())
                    {
                        self.msg = Some((e, true))
                    }
                },
            );
        });
    }
}
