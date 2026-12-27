//! Cycle jour et nuit. Plasma sait déjà suivre le soleil : Lucarne règle ses options au lieu de les doubler,
//! et garde l'état d'avant dans `jour-nuit.json` pour le rendre.
use super::linux::*;
use crate::{
    services::detach,
    state::{Cycle, Night, Pick, S, data_dir},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

const LIGHT: &str = "org.kde.breeze.desktop";
const DARK: &str = "org.kde.breezedark.desktop";
/// Préfixe des fonds d'écran que Lucarne fabrique.
const OURS: &str = "lucarne-jour-nuit-";

/// Une clé de configuration de KDE et sa valeur d'origine ; `None` : elle n'était pas écrite.
type Key = (&'static str, &'static str, &'static str);
const AUTO: Key = ("kdeglobals", "KDE", "AutomaticLookAndFeel");
const LAF: Key = ("kdeglobals", "KDE", "LookAndFeelPackage");
const LAF_LIGHT: Key = ("kdeglobals", "KDE", "DefaultLightLookAndFeel");
const LAF_DARK: Key = ("kdeglobals", "KDE", "DefaultDarkLookAndFeel");
const SCHEME: Key = ("kdeglobals", "General", "ColorScheme");
const ICONS: Key = ("kdeglobals", "Icons", "Theme");
const WARM: Key = ("kwinrc", "NightColor", "Active");
const WARM_MODE: Key = ("kwinrc", "NightColor", "Mode");
const HEAT: Key = ("kwinrc", "NightColor", "NightTemperature");
const THEME_KEYS: [Key; 6] = [AUTO, LAF, LAF_LIGHT, LAF_DARK, SCHEME, ICONS];
const WARM_KEYS: [Key; 3] = [WARM, WARM_MODE, HEAT];

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Before {
    theme: Option<Vec<Option<String>>>,
    warm: Option<Vec<Option<String>>>,
    /// Par bureau : fond d'origine, fond posé par Lucarne.
    walls: BTreeMap<String, (String, String)>,
}
fn path() -> PathBuf {
    data_dir().join("jour-nuit.json")
}
impl Before {
    fn load() -> Before {
        std::fs::read(path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    /// Écrit avant tout changement : même après un arrêt brutal, l'origine reste connue.
    fn save(&self) -> Result<(), String> {
        let _ = std::fs::create_dir_all(data_dir());
        // À côté puis renommé : une écriture coupée ferait passer les réglages de Lucarne pour ceux d'origine.
        let tmp = path().with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self).map_err(|e| e.to_string())?)
            .and_then(|_| std::fs::rename(&tmp, path()))
            .map_err(|e| e.to_string())
    }
}

/// Valeur en vigueur, réglages de la distribution compris.
fn get((file, group, key): Key) -> Option<String> {
    let v = out(
        "kreadconfig6",
        &["--file", file, "--group", group, "--key", key],
    )?
    .trim()
    .to_owned();
    (!v.is_empty()).then_some(v)
}
fn put((file, group, key): Key, v: Option<&str>) -> Result<(), String> {
    let mut a = vec!["--notify", "--file", file, "--group", group, "--key", key];
    match v {
        Some(v) => a.push(v),
        None => a.extend(["--delete", ""]),
    }
    sh("kwriteconfig6", &a)
}
/// Valeur écrite par l'utilisateur, pour la rendre à l'identique ; le thème global, lui, doit rester nommable.
fn own(k: Key) -> Option<String> {
    if k == LAF {
        return get(k);
    }
    let (file, group, key) = k;
    ini(&dirs::config_dir()?.join(file), group, key)
}

/// Plasma 6.5 et après : un service commun donne les heures du soleil au thème, au fond et aux couleurs.
fn sun() -> bool {
    session()
        .and_then(|c| {
            zbus::blocking::fdo::DBusProxy::new(c)
                .ok()?
                .list_activatable_names()
                .ok()
        })
        .is_some_and(|v| v.iter().any(|n| n.as_str() == "org.kde.NightTime"))
}

/// Où en est le bureau. `None` : pas de Plasma, rien à régler.
pub fn cycle() -> Option<Cycle> {
    if !std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .contains("KDE")
        || !have("kwriteconfig6")
    {
        return None;
    }
    let on = |k| get(k).is_some_and(|v| v == "true");
    let sun = sun();
    let name = |id: String| {
        let f = dirs::data_dir()
            .into_iter()
            .map(|d| d.join("plasma"))
            .chain([PathBuf::from("/usr/share/plasma")])
            .map(|d| d.join("look-and-feel").join(&id).join("metadata.json"))
            .find(|p| p.is_file());
        f.and_then(|f| serde_json::from_slice::<serde_json::Value>(&std::fs::read(f).ok()?).ok()?["KPlugin"]["Name"].as_str().map(String::from)).unwrap_or_else(|| id.trim_start_matches("org.kde.").trim_end_matches(".desktop").into())
    };
    let walls = walls().unwrap_or_default();
    let wall = walls
        .iter()
        .find(|w| w.1 == "org.kde.image")
        .map(|w| match Wall::parse(&w.2) {
            Wall {
                frag: "day-night", ..
            } => Pick::Auto,
            Wall { frag: "light", .. } => Pick::Light,
            Wall { frag: "dark", .. } => Pick::Dark,
            w if !sun && w.path.to_string_lossy().contains(OURS) => Pick::Auto,
            _ => Pick::Own,
        });
    Some(Cycle {
        sun,
        wall,
        theme: if sun && on(AUTO) {
            Pick::Auto
        } else if prefers_dark() == Some(true) {
            Pick::Dark
        } else {
            Pick::Light
        },
        warm: if !on(WARM) {
            Pick::Light
        } else if get(WARM_MODE).as_deref() == Some("Constant") {
            Pick::Dark
        } else {
            Pick::Auto
        },
        heat: get(HEAT).and_then(|v| v.parse().ok()).unwrap_or(4500),
        light: name(get(LAF_LIGHT).unwrap_or(LIGHT.into())),
        dark: name(get(LAF_DARK).unwrap_or(DARK.into())),
        changed: path().exists(),
    })
}

/// Thèmes du jour et de la nuit. Un thème choisi par l'utilisateur garde sa moitié de la journée.
fn pair(
    now: Option<String>,
    light: Option<String>,
    dark: Option<String>,
    is_dark: bool,
) -> (String, String) {
    let (mut l, mut d) = (light.unwrap_or(LIGHT.into()), dark.unwrap_or(DARK.into()));
    if let Some(n) = now.filter(|n| *n != l && *n != d) {
        if is_dark { d = n } else { l = n }
    }
    (l, d)
}
pub fn set_theme(p: Pick) -> Result<(), String> {
    let mut b = Before::load();
    if b.theme.is_none() {
        b.theme = Some(THEME_KEYS.map(own).to_vec());
        b.save()?
    }
    let (l, d) = pair(
        get(LAF),
        get(LAF_LIGHT),
        get(LAF_DARK),
        prefers_dark() == Some(true),
    );
    put(LAF_LIGHT, Some(&l))?;
    put(LAF_DARK, Some(&d))?;
    if p == Pick::Auto {
        return put(AUTO, Some("true"));
    }
    put(AUTO, Some("false"))?;
    sh(
        "plasma-apply-lookandfeel",
        &["-a", if p == Pick::Dark { &d } else { &l }],
    )
}
pub fn set_warm(p: Pick) -> Result<(), String> {
    let mut b = Before::load();
    if b.warm.is_none() {
        b.warm = Some(WARM_KEYS.map(own).to_vec());
        b.save()?
    }
    if p != Pick::Light {
        put(WARM_MODE, (p == Pick::Dark).then_some("Constant"))?
    }
    put(WARM, Some(if p == Pick::Light { "false" } else { "true" }))
}
pub fn set_heat(k: u32) -> Result<(), String> {
    let mut b = Before::load();
    if b.warm.is_none() {
        b.warm = Some(WARM_KEYS.map(own).to_vec());
        b.save()?
    }
    put(HEAT, Some(&k.to_string()))?;
    // L'écran montre la teinte quelques secondes, même en plein jour.
    if let Some(p) = night_light() {
        let _ = p.call_method("preview", &(k,));
    }
    Ok(())
}

// ---------- couleurs chaudes ----------
fn night_light() -> Option<zbus::blocking::Proxy<'static>> {
    proxy(
        session()?,
        "org.kde.KWin.NightLight",
        "/org/kde/KWin/NightLight",
        "org.kde.KWin.NightLight",
    )
}
pub fn night() -> Option<Night> {
    let p = proxy(
        session()?,
        "org.kde.KWin.NightLight",
        "/org/kde/KWin/NightLight",
        "org.freedesktop.DBus.Properties",
    )?;
    let a: Props = p.call("GetAll", &("org.kde.KWin.NightLight",)).ok()?;
    let f = |k: &str| a.get(k).is_some_and(|v| b_of(v));
    let n = |k: &str| a.get(k).and_then(|v| n_of(v)).unwrap_or(0.0);
    if !f("available") {
        return None;
    }
    Some(Night {
        on: f("enabled"),
        paused: f("inhibited"),
        day: f("daylight"),
        next: n("scheduledTransitionDateTime") as i64,
    })
}

// ---------- fond d'écran ----------
struct Wall {
    path: PathBuf,
    frag: &'static str,
}
impl Wall {
    fn parse(s: &str) -> Wall {
        let s = s.trim_start_matches("file://");
        for f in ["day-night", "light", "dark"] {
            if let Some(p) = s.strip_suffix(f).and_then(|p| p.strip_suffix('#')) {
                return Wall {
                    path: p.into(),
                    frag: f,
                };
            }
        }
        Wall {
            path: s.into(),
            frag: "",
        }
    }
}
/// Chaque bureau : identifiant, type de fond, image.
fn walls() -> Result<Vec<(String, String, String)>, String> {
    let js = "print(JSON.stringify(desktops().map(d => { d.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General']; return [String(d.id), String(d.wallpaperPlugin), String(d.readConfig('Image'))] })))";
    serde_json::from_str(super::tray::plasma(js)?.trim()).map_err(|e| e.to_string())
}
fn hang(v: &[(String, String)]) -> Result<(), String> {
    let j = serde_json::to_string(v).map_err(|e| e.to_string())?;
    super::tray::plasma(&format!("var v = {j}; desktops().forEach(d => {{ var w = v.find(x => x[0] == String(d.id)); if (w) {{ d.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General']; d.writeConfig('Image', w[1]) }} }})")).map(|_| ())
}
pub fn set_wall(p: Pick) -> Result<(), String> {
    let mut b = Before::load();
    let now: Vec<_> = walls()?
        .into_iter()
        .filter(|w| w.1 == "org.kde.image")
        .collect();
    if now.is_empty() {
        return Err("Ce fond d'écran est un diaporama ou une animation : choisis une image dans KDE d'abord".into());
    }
    let sun = sun();
    let mut new = vec![];
    for (id, _, cur) in now {
        // Une image changée dans KDE depuis devient la nouvelle origine.
        let first = b
            .walls
            .get(&id)
            .filter(|w| w.1 == cur)
            .map_or(cur, |w| w.0.clone());
        let src = Wall::parse(&first).path;
        let src = if src.as_os_str().is_empty() {
            wallpaper().ok_or("Fond d'écran introuvable")?
        } else if src.is_absolute() {
            src
        } else {
            Path::new("/usr/share/wallpapers").join(src)
        };
        let pkg = if src.join("contents/images_dark").is_dir() {
            src
        } else {
            make(&pick_wall(src, false).ok_or("Image du fond d'écran introuvable")?)?
        };
        let frag = match p {
            _ if !sun => "",
            Pick::Light => "#light",
            Pick::Dark => "#dark",
            _ => "#day-night",
        };
        let to = format!("file://{}{frag}", pkg.display());
        b.walls.insert(id.clone(), (first, to.clone()));
        new.push((id, to));
    }
    b.save()?;
    hang(&new)
}

/// Fabrique un fond d'écran de Plasma à deux images à partir d'une seule.
fn make(src: &Path) -> Result<PathBuf, String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let m = std::fs::metadata(src).map_err(|e| e.to_string())?;
    let mut h = DefaultHasher::new();
    (src, m.len(), m.modified().ok()).hash(&mut h);
    let id = format!("{OURS}{:016x}", h.finish());
    let dir = dirs::data_dir()
        .ok_or("pas de dossier de données")?
        .join("wallpapers")
        .join(&id);
    // Le fichier de description est écrit en dernier : présent, tout le reste l'est aussi.
    if dir.join("metadata.json").is_file() {
        return Ok(dir);
    }
    let e = |e: image::ImageError| e.to_string();
    let mut dec = image::ImageReader::open(src)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|_| "Format du fond d'écran non pris en charge (png, jpg ou webp)")?;
    use image::{ImageDecoder, ImageEncoder};
    let (icc, turn) = (
        dec.icc_profile().ok().flatten(),
        dec.orientation().map_err(e)?,
    );
    let mut img = image::DynamicImage::from_decoder(dec).map_err(e)?;
    img.apply_orientation(turn);
    let img = img.into_rgb8();
    let (day, night) = curves(&img);
    for (sub, lut) in [("images", day), ("images_dark", night)] {
        let d = dir.join("contents").join(sub);
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let mut i = img.clone();
        for p in i.pixels_mut() {
            for c in 0..3 {
                p.0[c] = lut[c][p.0[c] as usize]
            }
        }
        let f = std::io::BufWriter::new(
            std::fs::File::create(d.join(format!("{}x{}.jpg", i.width(), i.height())))
                .map_err(|e| e.to_string())?,
        );
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(f, 94);
        if let Some(p) = &icc {
            let _ = enc.set_icc_profile(p.clone());
        }
        enc.write_image(
            i.as_raw(),
            i.width(),
            i.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(e)?;
    }
    let meta = serde_json::json!({ "KPlugin": { "Id": id, "Name": format!("{} (jour et nuit)", src.file_stem().unwrap_or_default().to_string_lossy()), "Authors": [{ "Name": "Lucarne" }] }, "KPackageStructure": "Wallpaper/Images", "X-KDE-CrossFade": true });
    std::fs::write(dir.join("metadata.json"), meta.to_string()).map_err(|e| e.to_string())?;
    Ok(dir)
}
type Lut = [[u8; 256]; 3];
/// Courbes du jour et de la nuit, par couleur. Une image déjà claire garde son jour, une image déjà sombre garde
/// presque sa nuit ; entre les deux, l'écart se voit toujours.
fn curves(i: &image::RgbImage) -> (Lut, Lut) {
    let step = (i.len() / 3 / 100_000).max(1);
    let (sum, n) = i
        .pixels()
        .step_by(step)
        .fold((0.0f32, 0.0f32), |(s, n), p| {
            (
                s + (0.299 * p.0[0] as f32 + 0.587 * p.0[1] as f32 + 0.114 * p.0[2] as f32) / 255.0,
                n + 1.0,
            )
        });
    let mean = (sum / n.max(1.0)).clamp(0.02, 0.98);
    let lift = if mean < 0.42 {
        (0.42f32.ln() / mean.ln()).clamp(0.6, 1.0)
    } else {
        1.0
    };
    let dim = (0.20 / mean).clamp(0.36, 0.80);
    let lut = |f: &dyn Fn(f32) -> f32| {
        std::array::from_fn(|v| (f(v as f32 / 255.0).clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    // La nuit tire un peu vers le bleu, comme un ciel après le coucher du soleil.
    (
        [(); 3].map(|_| lut(&|x| x.powf(lift))),
        [0.90, 0.96, 1.12].map(|tint| lut(&move |x| x.powf(1.08) * dim * tint)),
    )
}

// ---------- retour ----------
/// Tout revient comme avant le premier réglage.
pub fn restore() -> Result<(), String> {
    let b = Before::load();
    if !b.walls.is_empty() {
        // Un fond choisi dans KDE entre-temps reste en place.
        let v: Vec<_> = walls()?
            .into_iter()
            .filter_map(|(id, _, cur)| {
                b.walls
                    .get(&id)
                    .filter(|w| w.1 == cur)
                    .map(|w| (id, w.0.clone()))
            })
            .collect();
        if !v.is_empty() {
            hang(&v)?
        }
    }
    if let Some(v) = &b.warm {
        for (k, v) in WARM_KEYS.iter().zip(v) {
            put(*k, v.as_deref())?
        }
    }
    if let Some(v) = &b.theme {
        let old = |k: Key| {
            THEME_KEYS
                .iter()
                .position(|x| *x == k)
                .and_then(|i| v.get(i)?.clone())
        };
        put(AUTO, Some("false"))?;
        // Rien d'écrit : c'était le thème par défaut, avec ses propres couleurs.
        sh(
            "plasma-apply-lookandfeel",
            &["-a", old(LAF).as_deref().unwrap_or(LIGHT)],
        )?;
        if let Some(s) = old(SCHEME) {
            let _ = Command::new("plasma-apply-colorscheme").arg(s).output();
        }
        for k in [ICONS, LAF_LIGHT, LAF_DARK, AUTO] {
            put(k, old(k).as_deref())?
        }
    }
    std::fs::remove_file(path()).map_err(|e| e.to_string())?;
    // Les images fabriquées ne servent plus.
    let kept = walls().map(|v| v.into_iter().map(|w| w.2).collect::<Vec<_>>());
    if let (Ok(kept), Some(d)) = (kept, dirs::data_dir()) {
        for f in std::fs::read_dir(d.join("wallpapers"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let n = f.file_name().to_string_lossy().into_owned();
            if n.starts_with(OURS) && !kept.iter().any(|k| k.contains(&n)) {
                let _ = std::fs::remove_dir_all(f.path());
            }
        }
    }
    Ok(())
}
/// Heures du cycle, dans les réglages de KDE.
pub fn open_sun() {
    if have("systemsettings") {
        let mut c = Command::new("systemsettings");
        c.arg("kcm_nighttime");
        let _ = detach(c);
    }
}
/// Applique un réglage hors du fil de l'interface, puis relit l'état.
pub fn change(s: &S, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    if std::mem::replace(&mut s.get().cycle_busy, true) {
        return;
    }
    let s = s.clone();
    crate::services::spawn("jour-nuit", move || {
        let r = f();
        let c = cycle();
        s.update(|d| {
            (d.cycle, d.cycle_busy, d.cycle_err) = (c, false, r.err());
            d.status.night = night();
            true
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragments() {
        let f = |s: &str| {
            let w = Wall::parse(s);
            (w.path.display().to_string(), w.frag)
        };
        assert_eq!(f("file:///a b/c#day-night"), ("/a b/c".into(), "day-night"));
        assert_eq!(f("/a/moon#dark"), ("/a/moon".into(), "dark"));
        assert_eq!(f("/a/dark"), ("/a/dark".into(), ""));
        assert_eq!(f("Next"), ("Next".into(), ""));
    }
    #[test]
    fn chaque_theme_garde_sa_moitie() {
        let s = |x: &str| Some(x.to_owned());
        assert_eq!(pair(None, None, None, true), (LIGHT.into(), DARK.into()));
        assert_eq!(pair(s(DARK), None, None, true), (LIGHT.into(), DARK.into()));
        assert_eq!(
            pair(s("nord"), None, None, true),
            (LIGHT.into(), "nord".into())
        );
        assert_eq!(
            pair(s("paper"), None, s("nord"), false),
            ("paper".into(), "nord".into())
        );
    }
    #[test]
    fn la_nuit_est_plus_sombre_que_le_jour() {
        let mean = |i: &image::RgbImage, l: &Lut| {
            i.pixels()
                .map(|p| (0..3).map(|c| l[c][p.0[c] as usize] as f32).sum::<f32>())
                .sum::<f32>()
                / (i.len() as f32 * 255.0)
        };
        for v in [10u8, 60, 130, 250] {
            let i = image::RgbImage::from_fn(64, 64, |x, y| {
                image::Rgb([v, v.saturating_add(x as u8), v.saturating_sub(y as u8 / 4)])
            });
            let (day, night) = curves(&i);
            assert!(mean(&i, &night) < mean(&i, &day) * 0.85, "{v}");
            // Dégradés intacts : jamais d'inversion.
            assert!(
                day.iter()
                    .chain(&night)
                    .all(|l| l.windows(2).all(|w| w[0] <= w[1]))
            );
        }
    }
}
