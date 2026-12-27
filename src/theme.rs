//! Couleurs (dérivées du fond d'écran, en OKLCH) et polices.
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::{path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color32,      // fond des îlots
    pub surface: Color32, // tuiles
    pub raised: Color32,  // tuiles survolées, pistes
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,    // mots, icônes et traits fins : lisible sur le fond
    pub fill: Color32, // aplats (curseurs, interrupteurs, bouton principal) : la même teinte, franche
    pub on_accent: Color32, // ce qui est écrit sur `fill`
    pub second: Color32, // seconde teinte du fond d'écran
    pub warn: Color32,
    pub line: Color32,
}

/// Teintes extraites du fond d'écran.
#[derive(Clone, Copy, Debug)]
pub struct Seed {
    pub base_h: f32,
    pub base_c: f32,
    pub accent_h: f32,
    pub accent_c: f32,
}
impl Default for Seed {
    fn default() -> Self {
        Seed {
            base_h: 255.0,
            base_c: 0.05,
            accent_h: 65.0,
            accent_c: 0.13,
        }
    }
}

pub fn oklch(l: f32, c: f32, h: f32) -> Color32 {
    let (s, co) = h.to_radians().sin_cos();
    let (a, b) = (c * co, c * s);
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let r = 4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_;
    let g = -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_;
    let b = -0.004_196_086 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_;
    let f = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    };
    Color32::from_rgb(f(r), f(g), f(b))
}

fn to_oklab(r: u8, g: u8, b: u8) -> [f32; 3] {
    let f = |x: u8| {
        let x = x as f32 / 255.0;
        if x <= 0.040_45 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (f(r), f(g), f(b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

impl Seed {
    pub fn from_image(path: &Path) -> Option<Seed> {
        let img = image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?;
        Some(Self::from_pixels(
            img.thumbnail(96, 96).to_rgb8().pixels().map(|p| p.0),
        ))
    }

    /// Histogramme de teintes pondéré par la chroma, puis choix d'un accent contrasté.
    pub fn from_pixels(px: impl Iterator<Item = [u8; 3]>) -> Seed {
        const N: usize = 36;
        let (mut pop, mut chroma, mut vivid) = ([0f32; N], [0f32; N], [0f32; N]);
        let mut n = 0f32;
        for [r, g, b] in px {
            let [l, a, bb] = to_oklab(r, g, b);
            let c = a.hypot(bb);
            let h = bb.atan2(a).to_degrees().rem_euclid(360.0);
            let i = (h / 10.0) as usize % N;
            n += 1.0;
            pop[i] += c.min(0.12);
            chroma[i] = chroma[i].max(c);
            vivid[i] += c * c * (1.0 - (l - 0.7).abs()).max(0.0);
        }
        // Image quasi grise : on garde un accent neutre et doux.
        if n == 0.0 || pop.iter().sum::<f32>() / n < 0.008 {
            return Seed {
                base_h: 260.0,
                base_c: 0.008,
                accent_h: 250.0,
                accent_c: 0.06,
            };
        }
        let smooth =
            |v: &[f32; N], i: usize| v[(i + N - 1) % N] * 0.5 + v[i] + v[(i + 1) % N] * 0.5;
        let best =
            |f: &dyn Fn(usize) -> f32| (0..N).max_by(|a, b| f(*a).total_cmp(&f(*b))).unwrap();
        let base = best(&|i| smooth(&pop, i));
        // Accent : la teinte vive la plus présente ; une teinte franchement différente
        // du fond l'emporte dès qu'elle compte un peu dans l'image.
        let dist = |i: usize| i.abs_diff(base).min(N - i.abs_diff(base));
        let far = |i: usize| if dist(i) >= 6 { smooth(&vivid, i) } else { 0.0 };
        let (near, other) = (best(&|i| smooth(&vivid, i)), best(&far));
        let accent = if far(other) > smooth(&vivid, near) * 0.08 {
            other
        } else {
            near
        };
        Seed {
            base_h: base as f32 * 10.0 + 5.0,
            base_c: (chroma[base] * 0.4).clamp(0.012, 0.05),
            accent_h: accent as f32 * 10.0 + 5.0,
            accent_c: chroma[accent].clamp(0.08, 0.15),
        }
    }
}

/// Un thème tout prêt : fond, carte, carte survolée, texte, texte second, accent, seconde teinte, alerte ; en sombre puis en clair.
pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    dark: [u32; 8],
    light: [u32; 8],
}
/// Graphite et Encre sont de Lucarne. Les autres reprennent des palettes libres (licence MIT, voir assets/PALETTES.md).
pub static PALETTES: [Palette; 11] = [
    Palette {
        id: "graphite",
        name: "Graphite",
        dark: [
            0x1c1c1e, 0x2c2c2e, 0x3a3a3c, 0xf5f5f7, 0xaeaeb2, 0x0a84ff, 0x64d2ff, 0xff453a,
        ],
        light: [
            0xf2f2f7, 0xffffff, 0xe5e5ea, 0x1d1d1f, 0x6e6e73, 0x007aff, 0x5856d6, 0xff3b30,
        ],
    },
    Palette {
        id: "encre",
        name: "Encre",
        dark: [
            0x0a0a0a, 0x171717, 0x262626, 0xfafafa, 0xa3a3a3, 0xfafafa, 0xa3a3a3, 0xff6166,
        ],
        light: [
            0xf5f5f5, 0xffffff, 0xe8e8e8, 0x0a0a0a, 0x525252, 0x171717, 0x737373, 0xdc2626,
        ],
    },
    Palette {
        id: "catppuccin",
        name: "Catppuccin",
        dark: [
            0x1e1e2e, 0x313244, 0x45475a, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0x89b4fa, 0xf38ba8,
        ],
        light: [
            0xe6e9ef, 0xeff1f5, 0xccd0da, 0x4c4f69, 0x6c6f85, 0x8839ef, 0x1e66f5, 0xd20f39,
        ],
    },
    Palette {
        id: "rose-pine",
        name: "Rosé Pine",
        dark: [
            0x191724, 0x26233a, 0x403d52, 0xe0def4, 0x908caa, 0xebbcba, 0xc4a7e7, 0xeb6f92,
        ],
        light: [
            0xfaf4ed, 0xfffaf3, 0xf2e9e1, 0x575279, 0x797593, 0xd7827e, 0x907aa9, 0xb4637a,
        ],
    },
    Palette {
        id: "tokyo-night",
        name: "Tokyo Night",
        dark: [
            0x1a1b26, 0x24283b, 0x3b4261, 0xc0caf5, 0xa9b1d6, 0x7aa2f7, 0xbb9af7, 0xf7768e,
        ],
        light: [
            0xe6e7ed, 0xf2f3f7, 0xd5d6db, 0x343b58, 0x6172b0, 0x34548a, 0x7847bd, 0x8c4351,
        ],
    },
    Palette {
        id: "nord",
        name: "Nord",
        dark: [
            0x2e3440, 0x3b4252, 0x4c566a, 0xeceff4, 0xd8dee9, 0x88c0d0, 0x81a1c1, 0xbf616a,
        ],
        light: [
            0xe5e9f0, 0xf4f6f9, 0xd8dee9, 0x2e3440, 0x4c566a, 0x5e81ac, 0xb48ead, 0xbf616a,
        ],
    },
    Palette {
        id: "gruvbox",
        name: "Gruvbox",
        dark: [
            0x282828, 0x3c3836, 0x504945, 0xebdbb2, 0xbdae93, 0xfabd2f, 0x83a598, 0xfb4934,
        ],
        light: [
            0xf2e5bc, 0xfbf1c7, 0xebdbb2, 0x3c3836, 0x665c54, 0xaf3a03, 0x076678, 0x9d0006,
        ],
    },
    Palette {
        id: "everforest",
        name: "Everforest",
        dark: [
            0x2d353b, 0x3d484d, 0x475258, 0xd3c6aa, 0x9da9a0, 0xa7c080, 0x7fbbb3, 0xe67e80,
        ],
        light: [
            0xefebd4, 0xfdf6e3, 0xe6e2cc, 0x5c6a72, 0x829181, 0x8da101, 0x3a94c5, 0xf85552,
        ],
    },
    Palette {
        id: "kanagawa",
        name: "Kanagawa",
        dark: [
            0x1f1f28, 0x2a2a37, 0x363646, 0xdcd7ba, 0xc8c093, 0x7e9cd8, 0x957fb8, 0xe82424,
        ],
        light: [
            0xf2ecbc, 0xf9f5da, 0xe4d794, 0x545464, 0x716e61, 0x4d699b, 0xb35b79, 0xc84053,
        ],
    },
    Palette {
        id: "dracula",
        name: "Dracula",
        dark: [
            0x282a36, 0x343746, 0x44475a, 0xf8f8f2, 0x6272a4, 0xbd93f9, 0xff79c6, 0xff5555,
        ],
        light: [
            0xf5f0de, 0xfffbeb, 0xe6e2d3, 0x1f1f1f, 0x6c664b, 0x644ac9, 0xa3144d, 0xcb3a2a,
        ],
    },
    Palette {
        id: "ayu",
        name: "Ayu",
        dark: [
            0x1f2430, 0x282e3b, 0x3a4254, 0xcccac2, 0x707a8c, 0xffcc66, 0x6acdff, 0xff6666,
        ],
        light: [
            0xf3f4f5, 0xfcfcfc, 0xe7e9eb, 0x5c6166, 0x787b80, 0xf29718, 0x21a1e2, 0xe65050,
        ],
    },
];

fn lum(c: Color32) -> f32 {
    let f = |x: u8| {
        let x = x as f32 / 255.0;
        if x <= 0.03928 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}
pub(crate) fn ratio(a: Color32, b: Color32) -> f32 {
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
/// La même teinte, éclaircie ou assombrie juste assez pour se lire sur `on` : bien des palettes sont faites pour du code, pas pour de petits mots.
fn fit(c: Color32, on: Color32, min: f32) -> Color32 {
    if ratio(c, on) >= min {
        return c;
    }
    let [mut l, a, b] = to_oklab(c.r(), c.g(), c.b());
    let (ch, h) = (a.hypot(b), b.atan2(a).to_degrees());
    let step = if lum(on) < 0.2 { 0.01 } else { -0.01 };
    let mut o = c;
    while ratio(o, on) < min && (0.0..=1.0).contains(&l) {
        l += step;
        o = oklch(l, ch, h)
    }
    o
}

impl Theme {
    pub fn from_palette(p: &Palette, dark: bool) -> Theme {
        let [bg, surface, raised, text, dim, accent, second, warn] =
            if dark { p.dark } else { p.light }
                .map(|x| Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8));
        // Le mot le plus exigeant est posé sur la carte survolée en sombre, sur le fond en clair.
        let (text, dim) = (
            fit(fit(text, surface, 7.0), raised, 5.0),
            fit(fit(dim, surface, 4.6), bg, 4.6),
        );
        let fill = fit(accent, surface, if dark { 3.6 } else { 2.1 });
        let accent = fit(fit(accent, surface, 3.6), bg, 3.6);
        Theme {
            dark,
            bg,
            surface,
            raised,
            text,
            dim,
            accent,
            fill,
            on_accent: over(fill),
            second: fit(second, surface, 3.0),
            warn: fit(warn, surface, 3.6),
            line: raised.lerp_to_gamma(text, 0.08),
        }
    }
    /// Un accent choisi à la main, sur n'importe quel thème.
    pub fn accented(mut self, h: f32) -> Theme {
        self.accent = fit(
            fit(
                oklch(
                    if self.dark { 0.82 } else { 0.53 },
                    if self.dark { 0.13 } else { 0.175 },
                    h,
                ),
                self.surface,
                3.6,
            ),
            self.bg,
            3.6,
        );
        self.fill = if self.dark {
            self.accent
        } else {
            vivid(0.18, h)
        };
        self.on_accent = over(self.fill);
        self
    }
    pub fn from_seed(s: Seed, dark: bool) -> Theme {
        let (h, c) = (s.base_h, s.base_c);
        if dark {
            Theme {
                dark,
                bg: oklch(0.195, c * 0.75, h),
                surface: oklch(0.255, c * 0.85, h),
                raised: oklch(0.325, c, h),
                text: oklch(0.965, 0.008, h),
                dim: oklch(0.80, 0.022, h),
                accent: oklch(0.82, s.accent_c, s.accent_h),
                fill: oklch(0.82, s.accent_c, s.accent_h),
                on_accent: oklch(0.22, 0.04, s.accent_h),
                second: oklch(0.75, 0.10, h),
                warn: oklch(0.72, 0.17, 25.0),
                line: oklch(0.36, c, h),
            }
        } else {
            let fill = vivid((s.accent_c * 1.35).min(0.19), s.accent_h);
            Theme {
                dark,
                bg: oklch(0.955, c * 0.20, h),
                surface: oklch(0.992, c * 0.06, h), // cartes blanches sur fond doux
                raised: oklch(0.905, c * 0.42, h),
                text: oklch(0.25, 0.025, h),
                dim: oklch(0.42, 0.03, h),
                accent: oklch(0.53, (s.accent_c * 1.35).min(0.19), s.accent_h),
                fill,
                on_accent: over(fill),
                second: oklch(0.55, 0.11, h),
                warn: oklch(0.56, 0.19, 25.0),
                line: oklch(0.86, c * 0.4, h),
            }
        }
    }

    /// La même palette sur du verre : une teinte égale sur un fond flouté, des tuiles en voile de lumière.
    pub fn frost(mut self, density: f32) -> Theme {
        // Le fond d'écran transparaît : les mots prennent de la marge.
        self.text = fit(self.text, self.surface, 10.0);
        let veil = |a: f32| {
            if self.dark {
                Color32::from_white_alpha((a * 255.0) as u8)
            } else {
                Color32::from_black_alpha((a * 0.6 * 255.0) as u8)
            }
        };
        (self.surface, self.raised, self.line) = (
            if self.dark {
                veil(0.065)
            } else {
                Color32::from_white_alpha(97)
            },
            veil(0.13),
            veil(0.13),
        );
        self.dim = self.dim.lerp_to_gamma(self.text, 0.35);
        self.bg = self.bg.gamma_multiply(density);
        self
    }

    /// Le verre posé sur un fond de clarté `luma` (0 noir, 1 blanc). La teinte demandée est un souhait : elle monte
    /// jusqu'à ce que les mots se lisent, y compris sur la partie du fond la plus défavorable, puis les mots seconds
    /// et les petits signes se rapprochent du texte juste assez.
    pub fn frost_over(self, density: f32, luma: f32) -> Theme {
        // Le haut d'un îlot, là où la teinte est la plus légère sous les mots.
        let under = |g: &Theme, luma: f32| {
            Color32::from_gray((luma.clamp(0.0, 1.0) * 255.0) as u8)
                .blend(g.bg.gamma_multiply(0.94))
        };
        let foe = if self.dark { 1.0 } else { 0.0 };
        let mut k = density;
        let mut g = self.frost(k);
        while k < 0.95
            && (ratio(g.text, under(&g, luma)) < 6.5 || ratio(g.text, under(&g, foe)) < 4.5)
        {
            k = (k + 0.02).min(0.95);
            g = self.frost(k)
        }
        let on = under(&g, luma);
        let near = |c: Color32, min: f32| {
            (0..=20)
                .map(|i| c.lerp_to_gamma(g.text, i as f32 / 20.0))
                .find(|c| ratio(*c, on) >= min)
                .unwrap_or(g.text)
        };
        (g.dim, g.accent) = (near(g.dim, 4.5), near(g.accent, 3.0));
        g
    }

    /// Case choisie d'une piste : plus claire que tout ce qui l'entoure, sans couleur.
    pub fn thumb(&self) -> Color32 {
        if self.dark {
            Color32::from_white_alpha(34)
        } else {
            Color32::from_white_alpha(240)
        }
    }

    pub fn lerp(&self, o: &Theme, t: f32) -> Theme {
        if t >= 1.0 {
            return *o;
        }
        let m = |a: Color32, b: Color32| a.lerp_to_gamma(b, t);
        Theme {
            dark: o.dark,
            bg: m(self.bg, o.bg),
            surface: m(self.surface, o.surface),
            raised: m(self.raised, o.raised),
            text: m(self.text, o.text),
            dim: m(self.dim, o.dim),
            accent: m(self.accent, o.accent),
            fill: m(self.fill, o.fill),
            on_accent: m(self.on_accent, o.on_accent),
            second: m(self.second, o.second),
            warn: m(self.warn, o.warn),
            line: m(self.line, o.line),
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let r = egui::CornerRadius::same(crate::ui::R_CTRL as u8);
        v.override_text_color = Some(self.text);
        v.panel_fill = self.bg;
        v.window_fill = self.surface;
        v.window_corner_radius = egui::CornerRadius::same(crate::ui::R_PANEL as u8);
        v.menu_corner_radius = egui::CornerRadius::same(crate::ui::R_CARD as u8);
        v.window_stroke = egui::Stroke::new(1.0, self.line);
        v.extreme_bg_color = self.surface;
        v.faint_bg_color = self.surface;
        v.selection.bg_fill = self.accent.gamma_multiply(0.35);
        v.selection.stroke = egui::Stroke::new(1.0, self.text);
        v.hyperlink_color = self.accent;
        v.text_cursor.stroke.color = self.accent;
        for (w, f) in [
            (&mut v.widgets.noninteractive, self.surface),
            (&mut v.widgets.inactive, self.raised),
            (&mut v.widgets.hovered, self.raised),
            (&mut v.widgets.active, self.line),
            (&mut v.widgets.open, self.raised),
        ] {
            w.bg_fill = f;
            w.weak_bg_fill = f;
            w.corner_radius = r;
            w.bg_stroke = egui::Stroke::NONE;
            w.fg_stroke = egui::Stroke::new(1.0, self.text);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, self.line);
        ctx.set_theme(if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.all_styles_mut(|s| {
            s.visuals = v.clone();
            s.spacing.button_padding = egui::vec2(12.0, 8.0);
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.spacing.scroll = egui::style::ScrollStyle::floating();
            s.interaction.selectable_labels = false;
            s.text_styles.insert(egui::TextStyle::Body, regular(13.0));
            s.text_styles.insert(egui::TextStyle::Button, regular(13.0));
            s.text_styles.insert(egui::TextStyle::Small, regular(12.0));
        });
    }
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icon".into()))
}
pub fn icon_fill(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icon-fill".into()))
}

/// Teinte franche d'un aplat en clair. Assombrir un orange pour qu'il se lise en donne un marron : ici, c'est le mot posé dessus qui s'adapte.
fn vivid(c: f32, h: f32) -> Color32 {
    let away = ((h - 80.0 + 180.0).rem_euclid(360.0) - 180.0).abs();
    let k = ((75.0 - away) / 40.0).clamp(0.0, 1.0);
    let k = k * k * (3.0 - 2.0 * k);
    oklch(0.57 + 0.195 * k, c * (1.0 - 0.16 * k), h)
}
/// Noir teinté ou blanc, selon ce qui se lit le mieux.
pub fn over(fill: Color32) -> Color32 {
    let [_, a, b] = to_oklab(fill.r(), fill.g(), fill.b());
    let ink = oklch(0.22, a.hypot(b).min(0.04), b.atan2(a).to_degrees());
    if ratio(Color32::WHITE, fill) >= 4.0 {
        Color32::WHITE
    } else {
        ink
    }
}

fn first_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

pub fn install_fonts(ctx: &egui::Context) {
    static INTER: &[u8] = include_bytes!("../assets/InterVariable.ttf");
    static PH: &[u8] = include_bytes!("../assets/Phosphor.ttf");
    static PHF: &[u8] = include_bytes!("../assets/Phosphor-Fill.ttf");
    let mut d = FontDefinitions::empty();
    for (name, wght, opsz) in [
        ("inter", 440.0, 14.0),
        ("inter-semi", 600.0, 16.0),
        ("inter-display", 650.0, 32.0),
    ] {
        let mut f = FontData::from_static(INTER);
        f.tweak.coords =
            egui::epaint::text::VariationCoords::new([(b"wght", wght), (b"opsz", opsz)]);
        d.font_data.insert(name.into(), Arc::new(f));
    }
    d.font_data
        .insert("ph".into(), Arc::new(FontData::from_static(PH)));
    d.font_data
        .insert("phf".into(), Arc::new(FontData::from_static(PHF)));
    let mut fallback = vec!["ph".to_string()];
    // Police système de secours : écritures non latines et symboles.
    if let Some(b) = first_font(&[
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
    ]) {
        d.font_data
            .insert("sys".into(), Arc::new(FontData::from_owned(b)));
        fallback.push("sys".into());
    }
    let mut mono = vec!["inter".to_string()];
    if let Some(b) = first_font(&[
        "C:\\Windows\\Fonts\\CascadiaMono.ttf",
        "C:\\Windows\\Fonts\\consola.ttf",
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/Hack-Regular.ttf",
    ]) {
        d.font_data
            .insert("mono".into(), Arc::new(FontData::from_owned(b)));
        mono.insert(0, "mono".into());
    }
    for (fam, first) in [
        (FontFamily::Proportional, "inter"),
        (FontFamily::Name("semi".into()), "inter-semi"),
        (FontFamily::Name("display".into()), "inter-display"),
    ] {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        d.families.insert(fam, v);
    }
    d.families.insert(FontFamily::Monospace, mono);
    d.families
        .insert(FontFamily::Name("icon".into()), vec!["ph".into()]);
    d.families
        .insert(FontFamily::Name("icon-fill".into()), vec!["phf".into()]);
    ctx.set_fonts(d);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_suit_le_fond() {
        // 80 % de bleu nuit, 20 % de jaune : base bleue, accent jaune.
        let px = (0..100).map(|i| {
            if i < 80 {
                [30, 50, 120]
            } else {
                [240, 200, 60]
            }
        });
        let s = Seed::from_pixels(px);
        assert!((240.0..290.0).contains(&s.base_h), "{s:?}");
        assert!((70.0..110.0).contains(&s.accent_h), "{s:?}");
    }
    #[test]
    fn contraste_lisible() {
        for p in &PALETTES {
            for dark in [true, false] {
                let t = Theme::from_palette(p, dark);
                let base = t;
                for t in [0, 40, 95, 150, 200, 250, 300]
                    .map(|h| base.accented(h as f32))
                    .into_iter()
                    .chain([base])
                {
                    let n = format!("{} sombre={dark}", p.name);
                    assert!(
                        ratio(t.text, t.surface) >= 6.9
                            && ratio(t.text, t.bg) >= 5.5
                            && ratio(t.text, t.raised) >= 4.9,
                        "texte {n}"
                    );
                    assert!(
                        ratio(t.dim, t.surface) >= 4.5 && ratio(t.dim, t.bg) >= 4.5,
                        "second {n}"
                    );
                    assert!(
                        ratio(t.accent, t.surface) >= 3.5
                            && ratio(t.accent, t.bg) >= 3.5
                            && ratio(t.on_accent, t.fill) >= 4.0
                            && ratio(t.fill, t.surface) >= 1.8,
                        "accent {n} {:?}",
                        (t.fill, ratio(t.on_accent, t.fill), ratio(t.fill, t.surface))
                    );
                    assert!(ratio(t.warn, t.surface) >= 3.5, "alerte {n}");
                }
            }
        }
        for h in (0..360).step_by(20) {
            for dark in [true, false] {
                let t = Theme::from_seed(
                    Seed {
                        base_h: h as f32,
                        base_c: 0.05,
                        accent_h: h as f32,
                        accent_c: 0.15,
                    },
                    dark,
                );
                assert!(ratio(t.text, t.surface) > 7.0, "texte h={h} dark={dark}");
                assert!(
                    ratio(t.dim, t.surface) > 4.0,
                    "secondaire h={h} dark={dark} {}",
                    ratio(t.dim, t.surface)
                );
                assert!(
                    ratio(t.on_accent, t.fill) >= 4.0,
                    "accent h={h} dark={dark} {}",
                    ratio(t.on_accent, t.fill)
                );
            }
        }
    }
}
