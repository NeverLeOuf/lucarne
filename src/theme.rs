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
    pub accent: Color32,
    pub on_accent: Color32,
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
        Seed { base_h: 255.0, base_c: 0.05, accent_h: 65.0, accent_c: 0.13 }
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
        let v = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    Color32::from_rgb(f(r), f(g), f(b))
}

fn to_oklab(r: u8, g: u8, b: u8) -> [f32; 3] {
    let f = |x: u8| {
        let x = x as f32 / 255.0;
        if x <= 0.040_45 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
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
        let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
        Some(Self::from_pixels(img.thumbnail(96, 96).to_rgb8().pixels().map(|p| p.0)))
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
            return Seed { base_h: 260.0, base_c: 0.008, accent_h: 250.0, accent_c: 0.06 };
        }
        let smooth = |v: &[f32; N], i: usize| v[(i + N - 1) % N] * 0.5 + v[i] + v[(i + 1) % N] * 0.5;
        let best = |f: &dyn Fn(usize) -> f32| (0..N).max_by(|a, b| f(*a).total_cmp(&f(*b))).unwrap();
        let base = best(&|i| smooth(&pop, i));
        // Accent : la teinte vive la plus présente ; une teinte franchement différente
        // du fond l'emporte dès qu'elle compte un peu dans l'image.
        let dist = |i: usize| i.abs_diff(base).min(N - i.abs_diff(base));
        let far = |i: usize| if dist(i) >= 6 { smooth(&vivid, i) } else { 0.0 };
        let (near, other) = (best(&|i| smooth(&vivid, i)), best(&far));
        let accent = if far(other) > smooth(&vivid, near) * 0.08 { other } else { near };
        Seed {
            base_h: base as f32 * 10.0 + 5.0,
            base_c: (chroma[base] * 0.4).clamp(0.012, 0.05),
            accent_h: accent as f32 * 10.0 + 5.0,
            accent_c: chroma[accent].clamp(0.08, 0.15),
        }
    }
}

impl Theme {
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
                on_accent: oklch(0.22, 0.04, s.accent_h),
                second: oklch(0.75, 0.10, h),
                warn: oklch(0.72, 0.17, 25.0),
                line: oklch(0.36, c, h),
            }
        } else {
            Theme {
                dark,
                bg: oklch(0.955, c * 0.20, h),
                surface: oklch(0.992, c * 0.06, h), // cartes blanches sur fond doux
                raised: oklch(0.905, c * 0.42, h),
                text: oklch(0.25, 0.025, h),
                dim: oklch(0.42, 0.03, h),
                accent: oklch(0.53, (s.accent_c * 1.35).min(0.19), s.accent_h),
                on_accent: oklch(0.985, 0.01, s.accent_h),
                second: oklch(0.55, 0.11, h),
                warn: oklch(0.56, 0.19, 25.0),
                line: oklch(0.86, c * 0.4, h),
            }
        }
    }

    /// La même palette sur du verre : une teinte égale sur un fond flouté, des tuiles en voile de lumière.
    pub fn frost(mut self, density: f32) -> Theme {
        let veil = |a: f32| if self.dark { Color32::from_white_alpha((a * 255.0) as u8) } else { Color32::from_black_alpha((a * 0.6 * 255.0) as u8) };
        (self.surface, self.raised, self.line) = (if self.dark { veil(0.065) } else { Color32::from_white_alpha(97) }, veil(0.13), veil(0.13));
        self.dim = self.dim.lerp_to_gamma(self.text, 0.35);
        self.bg = self.bg.gamma_multiply(density);
        self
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
            on_accent: m(self.on_accent, o.on_accent),
            second: m(self.second, o.second),
            warn: m(self.warn, o.warn),
            line: m(self.line, o.line),
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        let r = egui::CornerRadius::same(10);
        v.override_text_color = Some(self.text);
        v.panel_fill = self.bg;
        v.window_fill = self.surface;
        v.window_corner_radius = egui::CornerRadius::same(14);
        v.menu_corner_radius = egui::CornerRadius::same(10);
        v.window_stroke = egui::Stroke::new(1.0, self.line);
        v.extreme_bg_color = self.surface;
        v.faint_bg_color = self.surface;
        v.selection.bg_fill = self.accent.gamma_multiply(0.35);
        v.selection.stroke = egui::Stroke::new(1.0, self.text);
        v.hyperlink_color = self.accent;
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
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|s| {
            s.visuals = v.clone();
            s.spacing.button_padding = egui::vec2(10.0, 6.0);
            s.spacing.item_spacing = egui::vec2(8.0, 6.0);
            s.spacing.scroll = egui::style::ScrollStyle::floating();
            s.interaction.selectable_labels = false;
            s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
            s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.5));
            s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.5));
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

fn first_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

pub fn install_fonts(ctx: &egui::Context) {
    static INTER: &[u8] = include_bytes!("../assets/InterVariable.ttf");
    static PH: &[u8] = include_bytes!("../assets/Phosphor.ttf");
    static PHF: &[u8] = include_bytes!("../assets/Phosphor-Fill.ttf");
    let mut d = FontDefinitions::empty();
    for (name, wght, opsz) in [("inter", 440.0, 14.0), ("inter-semi", 600.0, 16.0), ("inter-display", 650.0, 32.0)] {
        let mut f = FontData::from_static(INTER);
        f.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", wght), (b"opsz", opsz)]);
        d.font_data.insert(name.into(), Arc::new(f));
    }
    d.font_data.insert("ph".into(), Arc::new(FontData::from_static(PH)));
    d.font_data.insert("phf".into(), Arc::new(FontData::from_static(PHF)));
    let mut fallback = vec!["ph".to_string()];
    // Police système de secours : écritures non latines et symboles.
    if let Some(b) = first_font(&["/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf", "C:\\Windows\\Fonts\\seguisym.ttf"]) {
        d.font_data.insert("sys".into(), Arc::new(FontData::from_owned(b)));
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
        d.font_data.insert("mono".into(), Arc::new(FontData::from_owned(b)));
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
    d.families.insert(FontFamily::Name("icon".into()), vec!["ph".into()]);
    d.families.insert(FontFamily::Name("icon-fill".into()), vec!["phf".into()]);
    ctx.set_fonts(d);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_suit_le_fond() {
        // 80 % de bleu nuit, 20 % de jaune : base bleue, accent jaune.
        let px = (0..100).map(|i| if i < 80 { [30, 50, 120] } else { [240, 200, 60] });
        let s = Seed::from_pixels(px);
        assert!((240.0..290.0).contains(&s.base_h), "{s:?}");
        assert!((70.0..110.0).contains(&s.accent_h), "{s:?}");
    }
    #[test]
    fn contraste_lisible() {
        let lum = |c: Color32| {
            let f = |x: u8| {
                let x = x as f32 / 255.0;
                if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let ratio = |a, b| {
            let (a, b): (f32, f32) = (lum(a), lum(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for h in (0..360).step_by(20) {
            for dark in [true, false] {
                let t = Theme::from_seed(Seed { base_h: h as f32, base_c: 0.05, accent_h: h as f32, accent_c: 0.15 }, dark);
                assert!(ratio(t.text, t.surface) > 7.0, "texte h={h} dark={dark}");
                assert!(ratio(t.dim, t.surface) > 4.0, "secondaire h={h} dark={dark} {}", ratio(t.dim, t.surface));
                assert!(ratio(t.on_accent, t.accent) > 4.0, "accent h={h} dark={dark} {}", ratio(t.on_accent, t.accent));
            }
        }
    }
}
