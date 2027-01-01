//! La police de l'interface : Inter, dont les chiffres ont tous la même largeur, et les icônes.
use egui::{Context, FontData, FontDefinitions, FontFamily, epaint::text::VariationCoords};
use std::sync::Arc;

pub(crate) static INTER: &[u8] = include_bytes!("../assets/InterVariable.ttf");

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
fn tuned(wght: f32, opsz: f32) -> FontData {
    let mut f = FontData::from_static(INTER);
    f.tweak.coords = VariationCoords::new([(b"wght", wght), (b"opsz", opsz)]);
    f
}
/// Les icônes, réduites à celles d'icons.rs. Pour en ajouter une, repartir des fichiers entiers de Phosphor :
/// `pyftsubset Phosphor.ttf --unicodes=<tous les codes d'icons.rs> --layout-features=liga --no-layout-closure`
static PH: &[u8] = include_bytes!("../assets/Phosphor.ttf");
static PHF: &[u8] = include_bytes!("../assets/Phosphor-Fill.ttf");
/// Tout ce dont l'interface a besoin pour s'écrire : la police, ses chiffres, les icônes et les secours.
fn compose() -> FontDefinitions {
    let mut d = FontDefinitions::empty();
    let mut add = |n: String, f: FontData| {
        d.font_data.insert(n, Arc::new(f));
    };
    for (n, w, o) in CUTS {
        add(format!("inter-{n}"), tuned(w, o))
    }
    add("ph".into(), FontData::from_static(PH));
    add("phf".into(), FontData::from_static(PHF));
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
    for (fam, (n, ..)) in [
        FontFamily::Proportional,
        FontFamily::Name("semi".into()),
        FontFamily::Name("display".into()),
    ]
    .into_iter()
    .zip(CUTS)
    {
        let mut v = vec![format!("inter-{n}")];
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
/// Pose la police dans une fenêtre.
pub fn wear(ctx: &Context) {
    ctx.set_fonts(compose())
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::{FontRef, MetadataProvider};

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
    /// Les dix chiffres ont la même largeur et les lignes la même hauteur, dans les deux graisses : rien ne saute à l'essai.
    #[test]
    fn rien_ne_saute() {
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
        {
            let ctx = Context::default();
            wear(&ctx);
            for bold in [false, true] {
                let w = size(&ctx, "0".repeat(20), bold);
                for d in 1..10 {
                    let x = size(&ctx, d.to_string().repeat(20), bold);
                    assert!((x.x - w.x).abs() < 0.5, "{d} : {} et {}", x.x, w.x)
                }
                let text = size(&ctx, "Réglages".into(), bold);
                assert_eq!(text.y, w.y);
                assert_eq!(*high.get_or_insert(w.y), w.y)
            }
        }
    }
}
