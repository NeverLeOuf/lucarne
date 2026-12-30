//! La police de l'interface : celle de Lucarne, ou celle du bureau.
//!
//! Quelle que soit la police, rien ne saute : ses dix chiffres sont redessinés dans des cases de même largeur, et la hauteur des
//! lignes reste celle d'Inter. Une police du PC se lit à part, puis prend la place de l'ancienne d'un coup.
use crate::services::spawn;
use egui::{
    Context, FontData, FontDefinitions, FontFamily, FontTweak, epaint::text::VariationCoords,
};
use fontdb::{Database, Stretch, Style};
use serde::{Deserialize, Serialize};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use std::{
    borrow::Cow,
    sync::{Arc, Mutex, MutexGuard},
};

/// La police choisie.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Face {
    #[default]
    #[serde(rename = "inter")]
    Inter,
    #[serde(rename = "systeme")]
    System,
}
static INTER: &[u8] = include_bytes!("../assets/InterVariable.ttf");

// ---------- trouver les fichiers ----------
/// Un fichier de police, et sa place dedans quand il en contient plusieurs.
type Data = (Cow<'static, [u8]>, u32);
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn database() -> Database {
    let mut db = Database::new();
    db.load_system_fonts();
    db
}
/// Le nom de la police du bureau.
fn system_name() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        // « font=Noto Sans,10,-1,… » : ce que KDE donne à toutes ses applications.
        let kde = dirs::config_dir()
            .and_then(|d| std::fs::read_to_string(d.join("kdeglobals")).ok())
            .and_then(|t| kde_font(&t));
        kde.or_else(|| {
            let o = std::process::Command::new("fc-match")
                .args(["-f", "%{family[0]}", "sans-serif"])
                .output()
                .ok()?;
            String::from_utf8(o.stdout).ok().filter(|s| !s.is_empty())
        })
    }
    #[cfg(windows)]
    {
        Some("Segoe UI".into())
    }
}
#[cfg(target_os = "linux")]
fn kde_font(t: &str) -> Option<String> {
    let mut on = false;
    for l in t.lines().map(str::trim) {
        if l.starts_with('[') {
            on = l == "[General]"
        } else if on && let Some(v) = l.strip_prefix("font=") {
            return v
                .split(',')
                .next()
                .map(str::to_owned)
                .filter(|s| !s.is_empty());
        }
    }
    None
}
/// Les trois graisses d'une famille installée : texte, demi-gras, titre. Une seule suffit, si la police sait varier.
fn family(db: &Database, name: &str) -> Option<[Data; 3]> {
    let faces: Vec<_> = db
        .faces()
        .filter(|f| f.families.iter().any(|x| x.0.eq_ignore_ascii_case(name)))
        .collect();
    let near = |w: u16| {
        faces.iter().min_by_key(|f| {
            (
                f.style != Style::Normal,
                f.stretch != Stretch::Normal,
                f.weight.0.abs_diff(w),
            )
        })
    };
    let read = |w: u16| {
        let f = near(w)?;
        db.with_face_data(f.id, |b, i| (Cow::Owned(b.to_vec()), i))
    };
    Some([read(400)?, read(600)?, read(700)?])
}
// ---------- des chiffres qui ne bougent pas ----------
/// Proportions d'Inter, en parts de la taille du texte : toute police s'y range.
const UP: f32 = 0.96875;
const DOWN: f32 = 0.2412;
const CAPS: f32 = 0.7275;
#[derive(Default)]
struct Pen {
    lines: Vec<Vec<(i16, i16, bool)>>, // points, et s'ils sont sur la courbe
    dx: f32,
    at: (f32, f32),
}
impl Pen {
    fn put(&mut self, x: f32, y: f32, on: bool) {
        let p = ((x + self.dx).round() as i16, y.round() as i16, on);
        if let Some(l) = self.lines.last_mut() {
            l.push(p)
        }
        if on {
            self.at = (x, y)
        }
    }
}
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.lines.push(vec![]);
        self.put(x, y, true)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.put(x, y, true)
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.put(cx, cy, false);
        self.put(x, y, true)
    }
    /// Une courbe cubique devient quatre quadratiques : l'écart ne se voit pas, même en très grand.
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (sx, sy) = self.at;
        let on = |t: f32, s: f32, a: f32, b: f32, e: f32| {
            let u = 1.0 - t;
            u * u * u * s + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * e
        };
        let slope = |t: f32, s: f32, a: f32, b: f32, e: f32| {
            let u = 1.0 - t;
            3.0 * u * u * (a - s) + 6.0 * u * t * (b - a) + 3.0 * t * t * (e - b)
        };
        for i in 0..4 {
            let (t, n) = (i as f32 / 4.0, (i + 1) as f32 / 4.0);
            // Le point de contrôle moyen que donnent les deux bouts et leurs pentes.
            let mid = |s, a, b, e| {
                (on(t, s, a, b, e) + on(n, s, a, b, e)) / 2.0
                    + (slope(t, s, a, b, e) - slope(n, s, a, b, e)) / 16.0
            };
            self.quad_to(
                mid(sx, ax, bx, x),
                mid(sy, ay, by, y),
                on(n, sx, ax, bx, x),
                on(n, sy, ay, by, y),
            )
        }
    }
    fn close(&mut self) {}
}
/// Une petite police faite des dix chiffres de `f`, tous dans la même case, chacun au milieu de la sienne. Elle passe devant
/// l'originale, qui n'est pas modifiée. Sa hauteur de ligne est celle d'Inter.
fn digits(f: &FontRef, at: LocationRef) -> Option<Vec<u8>> {
    let units = f.metrics(Size::unscaled(), at).units_per_em;
    let (sizes, shapes) = (f.glyph_metrics(Size::unscaled(), at), f.outline_glyphs());
    let ids: Vec<_> = ('0'..='9')
        .map(|c| f.charmap().map(c))
        .collect::<Option<_>>()?;
    let wide = ids
        .iter()
        .map(|g| sizes.advance_width(*g))
        .try_fold(0.0f32, |m, w| Some(m.max(w?)))?
        .round();
    let (mut glyf, mut loca, mut hmtx) = (vec![], vec![0u32, 0], vec![]);
    let mut metric = |lsb: i16| {
        hmtx.extend((wide as u16).to_be_bytes());
        hmtx.extend(lsb.to_be_bytes())
    };
    metric(0);
    let mut most = (0u16, 0u16);
    for g in ids {
        let mut pen = Pen {
            dx: (wide - sizes.advance_width(g)?) / 2.0,
            ..Default::default()
        };
        shapes
            .get(g)?
            .draw(DrawSettings::unhinted(Size::unscaled(), at), &mut pen)
            .ok()?;
        pen.lines.retain(|l| l.len() > 2);
        let all: Vec<_> = pen.lines.iter().flatten().copied().collect();
        let edge = |v: &dyn Fn(&(i16, i16, bool)) -> i16| {
            let i = all.iter().map(v);
            (i.clone().min().unwrap_or(0), i.max().unwrap_or(0))
        };
        let ((x0, x1), (y0, y1)) = (edge(&|p| p.0), edge(&|p| p.1));
        metric(x0);
        most = (
            most.0.max(all.len() as u16),
            most.1.max(pen.lines.len() as u16),
        );
        for v in [pen.lines.len() as i16, x0, y0, x1, y1] {
            glyf.extend(v.to_be_bytes())
        }
        let mut end = 0u16;
        for l in &pen.lines {
            end += l.len() as u16;
            glyf.extend((end - 1).to_be_bytes())
        }
        glyf.extend([0, 0]);
        glyf.extend(all.iter().map(|p| p.2 as u8));
        for axis in [0, 1] {
            let mut last = 0i16;
            for p in &all {
                let v = if axis == 0 { p.0 } else { p.1 };
                glyf.extend(v.wrapping_sub(last).to_be_bytes());
                last = v
            }
        }
        glyf.resize(glyf.len().next_multiple_of(4), 0);
        loca.push(glyf.len() as u32)
    }
    let be = |v: &[u16]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let em = |x: f32| (x * units as f32).round() as i16 as u16;
    let (up, down) = (em(UP), em(-DOWN));
    let head = be(&[
        1,
        0,
        1,
        0,
        0,
        0,
        0x5F0F,
        0x3CF5,
        0,
        units,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        down,
        wide as u16,
        up,
        0,
        8,
        2,
        1,
        0,
    ]);
    let hhea = be(&[
        1,
        0,
        up,
        down,
        0,
        wide as u16,
        0,
        0,
        wide as u16,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        11,
    ]);
    let maxp = be(&[1, 0, 11, most.0, most.1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Une seule plage : de « 0 » à « 9 », vers les dessins 1 à 10.
    let cmap = be(&[
        0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0, 0x39, 0xFFFF, 0, 0x30, 0xFFFF, 0xFFD1, 1, 0, 0,
    ]);
    let loca: Vec<u8> = loca.iter().flat_map(|x| x.to_be_bytes()).collect();
    let tables: [(&[u8; 4], Vec<u8>); 7] = [
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    let mut out = be(&[1, 0, tables.len() as u16, 64, 2, 48]);
    let mut at = out.len() + 16 * tables.len();
    for (tag, b) in &tables {
        out.extend(*tag);
        for x in [0, at as u32, b.len() as u32] {
            out.extend(x.to_be_bytes())
        }
        at += b.len().next_multiple_of(4)
    }
    for (_, b) in tables {
        out.extend(b);
        out.resize(out.len().next_multiple_of(4), 0)
    }
    Some(out)
}

// ---------- composer ----------
/// Les graisses de l'interface : texte, demi-gras, titre ; et la taille optique d'Inter pour chacune.
const CUTS: [(&str, f32, f32); 3] = [
    ("texte", 440.0, 14.0),
    ("semi", 600.0, 16.0),
    ("titre", 650.0, 32.0),
];
fn first_file(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}
fn tuned(data: &Data, wght: f32, opsz: f32, size: bool) -> FontData {
    let mut f = match &data.0 {
        Cow::Borrowed(b) => FontData::from_static(b),
        Cow::Owned(b) => FontData::from_owned(b.clone()),
    };
    f.index = data.1;
    f.tweak.coords = if size {
        VariationCoords::new([(b"wght", wght), (b"opsz", opsz)])
    } else {
        VariationCoords::new([(b"wght", wght)])
    };
    f
}
/// Les icônes, réduites à celles d'icons.rs. Pour en ajouter une, repartir des fichiers entiers de Phosphor :
/// `pyftsubset Phosphor.ttf --unicodes=<tous les codes d'icons.rs> --layout-features=liga --no-layout-closure`
static PH: &[u8] = include_bytes!("../assets/Phosphor.ttf");
static PHF: &[u8] = include_bytes!("../assets/Phosphor-Fill.ttf");
/// Tout ce dont l'interface a besoin pour s'écrire : la police, ses chiffres, les icônes et les secours.
fn compose(cuts: Option<[Data; 3]>) -> FontDefinitions {
    let inter: Data = (Cow::Borrowed(INTER), 0);
    let mut d = FontDefinitions::empty();
    let mut add = |n: String, f: FontData| {
        d.font_data.insert(n, Arc::new(f));
    };
    for (n, w, o) in CUTS {
        add(format!("inter-{n}"), tuned(&inter, w, o, true))
    }
    add("ph".into(), FontData::from_static(PH));
    add("phf".into(), FontData::from_static(PHF));
    let mut lead: [Vec<String>; 3] = Default::default();
    if let Some(cuts) = &cuts {
        for (i, (n, w, _)) in CUTS.into_iter().enumerate() {
            let Ok(f) = FontRef::from_index(&cuts[i].0, cuts[i].1) else {
                continue;
            };
            let at = f.axes().location([("wght", w)]);
            let caps = f
                .metrics(Size::new(1.0), &at)
                .cap_height
                .filter(|c| (0.4..1.0).contains(c))
                .unwrap_or(CAPS);
            // Le milieu des capitales tombe au même endroit qu'avec Inter : tout reste centré.
            let tweak = |mut f: FontData| {
                f.tweak = FontTweak {
                    y_offset_factor: (caps - CAPS) / 2.0,
                    ..f.tweak
                };
                f
            };
            // Sans ses chiffres à elle, la police n'a pas la bonne hauteur de ligne : mieux vaut s'en passer.
            let Some(ten) = digits(&f, (&at).into()) else {
                continue;
            };
            // Une même graisse deux fois n'est gardée qu'une.
            let same =
                (0..i).find(|j| cuts[*j] == cuts[i] && f.axes().is_empty() && lead[*j].len() == 2);
            let main = same.map_or_else(|| format!("police-{n}"), |j| lead[j][1].clone());
            if same.is_none() {
                add(main.clone(), tweak(tuned(&cuts[i], w, 0.0, false)))
            }
            add(format!("chiffres-{n}"), tweak(FontData::from_owned(ten)));
            lead[i] = vec![format!("chiffres-{n}"), main]
        }
    }
    let mut spare = vec!["ph".to_string()];
    // Police système de secours : écritures non latines et symboles.
    if let Some(b) = first_file(&[
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
    ]) {
        add("sys".into(), FontData::from_owned(b));
        spare.push("sys".into())
    }
    let mut mono = vec!["inter-texte".to_string()];
    if let Some(b) = first_file(&[
        "C:\\Windows\\Fonts\\CascadiaMono.ttf",
        "C:\\Windows\\Fonts\\consola.ttf",
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/Hack-Regular.ttf",
    ]) {
        add("mono".into(), FontData::from_owned(b));
        mono.insert(0, "mono".into())
    }
    for ((fam, lead), (n, ..)) in [
        FontFamily::Proportional,
        FontFamily::Name("semi".into()),
        FontFamily::Name("display".into()),
    ]
    .into_iter()
    .zip(lead)
    .zip(CUTS)
    {
        let mut v = lead;
        v.push(format!("inter-{n}"));
        v.extend(spare.iter().cloned());
        d.families.insert(fam, v);
    }
    d.families.insert(FontFamily::Monospace, mono);
    d.families
        .insert(FontFamily::Name("icon".into()), vec!["ph".into()]);
    d.families
        .insert(FontFamily::Name("icon-fill".into()), vec!["phf".into()]);
    d
}
fn cuts(f: Face) -> Option<[Data; 3]> {
    match f {
        Face::Inter => None,
        Face::System => family(&database(), &system_name()?),
    }
}

// ---------- la poser ----------
/// La police du bureau, une fois lue : elle sert à toutes les fenêtres.
struct Desk {
    ready: Option<Arc<FontDefinitions>>,
    busy: bool,
    ctx: Vec<Context>,
}
static DESK: Mutex<Desk> = Mutex::new(Desk {
    ready: None,
    busy: false,
    ctx: vec![],
});
/// Ce qu'une fenêtre affiche en ce moment.
#[derive(Default)]
pub struct Worn(Option<Face>);
impl Worn {
    /// Amène `ctx` à la police voulue, sans attendre : celle du bureau arrive quelques images plus tard.
    pub fn follow(&mut self, ctx: &Context, want: Face) {
        if self.0 == Some(want) {
            return;
        }
        if want == Face::Inter {
            ctx.set_fonts(compose(None));
            self.0 = Some(want);
            return;
        }
        let mut d = hold(&DESK);
        if let Some(defs) = &d.ready {
            ctx.set_fonts((**defs).clone());
            self.0 = Some(want);
            return;
        }
        // Première image : Inter, le temps de lire l'autre.
        if self.0.is_none() {
            ctx.set_fonts(compose(None));
            self.0 = Some(Face::Inter)
        }
        if !d.ctx.contains(ctx) {
            d.ctx.push(ctx.clone())
        }
        if !std::mem::replace(&mut d.busy, true) {
            spawn("police", || {
                // Absente ou illisible : Inter garde sa place, et on n'y revient pas à chaque image.
                let defs = crate::guard::catch(|| compose(cuts(Face::System)))
                    .unwrap_or_else(|| compose(None));
                let mut d = hold(&DESK);
                (d.ready, d.busy) = (Some(Arc::new(defs)), false);
                for c in d.ctx.drain(..) {
                    c.request_repaint()
                }
            })
        }
    }
}
/// Pour une image ou un essai : la police tout de suite, quitte à attendre.
#[cfg(test)]
pub fn wear_now(ctx: &Context, f: Face) {
    ctx.set_fonts(compose(cuts(f)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn police_du_bureau() {
        let f = "[Colors]\nfont=Non\n[General]\nfixed=Hack,10\nfont=Noto Sans,10,-1,5\n";
        assert_eq!(kde_font(f).as_deref(), Some("Noto Sans"));
        assert_eq!(kde_font("[General]\nfont=\n"), None);
    }
    /// Les polices d'icônes sont réduites : chaque icône nommée doit y être, dans les deux graisses.
    #[test]
    fn icones_presentes() {
        for font in [PH, PHF] {
            let map = FontRef::new(font).unwrap().charmap();
            let mut n = 0;
            for l in include_str!("icons.rs").lines() {
                let Some((_, x)) = l.split_once("\\u{") else {
                    continue;
                };
                let c = u32::from_str_radix(x.split('}').next().unwrap(), 16).unwrap();
                assert!(map.map(c).is_some_and(|g| g.to_u32() > 0), "{l}");
                n += 1
            }
            assert!(n > 100)
        }
    }
    /// Les dix chiffres ont la même largeur et les lignes la même hauteur, quelle que soit la police : rien ne saute à l'essai.
    #[test]
    fn rien_ne_saute() {
        // Les deux du réglage, et quelques polices du PC prises de loin en loin.
        let mut all = vec![None, cuts(Face::System)];
        let db = database();
        let mut pc: Vec<String> = db
            .faces()
            .filter_map(|f| Some(f.families.first()?.0.clone()))
            .collect();
        pc.sort();
        pc.dedup();
        let n = (pc.len() / 12).max(1);
        all.extend(pc.iter().step_by(n).map(|x| family(&db, x)));
        let size = |ctx: &Context, s: String, bold: bool| {
            let f = if bold {
                crate::theme::semi(13.0)
            } else {
                crate::theme::regular(13.0)
            };
            let mut z = egui::Vec2::ZERO;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                z = ui
                    .painter()
                    .layout_no_wrap(s.clone(), f.clone(), egui::Color32::WHITE)
                    .size()
            });
            out.textures_delta.clear();
            z
        };
        let mut high = None;
        for (f, cuts) in all.into_iter().enumerate() {
            let ctx = Context::default();
            ctx.set_fonts(compose(cuts));
            for bold in [false, true] {
                let w = size(&ctx, "0".repeat(20), bold);
                for d in 1..10 {
                    let x = size(&ctx, d.to_string().repeat(20), bold);
                    assert!((x.x - w.x).abs() < 0.5, "{f:?} {d} : {} et {}", x.x, w.x)
                }
                let text = size(&ctx, "Réglages".into(), bold);
                assert_eq!(text.y, w.y, "{f:?}");
                assert_eq!(*high.get_or_insert(w.y), w.y, "{f:?}")
            }
        }
    }
}
