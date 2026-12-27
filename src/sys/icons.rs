//! Logos des applications. D'abord le thème d'icônes ; à défaut, l'image que la fenêtre porte elle-même,
//! celle que montre la barre de KDE : c'est la seule que donnent les jeux et les programmes Windows.
use super::appmenu::key;
use super::linux::{data_dirs, icon_theme};
use crate::services::{load_file, to_color};
use egui::ColorImage;
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::WlRegistry,
};
use std::{
    io::Read,
    os::fd::{AsFd, AsRawFd},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use wayland_protocols_plasma::plasma_window_management::client::{
    org_kde_plasma_window::{self as win, OrgKdePlasmaWindow as Window},
    org_kde_plasma_window_management::{self as man, OrgKdePlasmaWindowManagement as Man},
};
use x11rb::{
    connection::Connection as _,
    protocol::xproto::{AtomEnum, ConnectionExt as _},
    rust_connection::RustConnection,
};

fn read(f: &Path, px: u32) -> Option<ColorImage> {
    if f.is_file() { load_file(f, px) } else { None }
}
/// `name` : un nom du thème, ou le chemin d'une image.
pub fn icon(name: &str, px: u32) -> Option<ColorImage> {
    if name.starts_with('/') {
        return load_file(Path::new(name), px);
    }
    if name.is_empty() || name.contains('/') {
        return None;
    }
    // Certains lanceurs écrivent « logo.png » là où seul le nom est attendu.
    let name = name
        .strip_suffix(".png")
        .or(name.strip_suffix(".svg"))
        .or(name.strip_suffix(".xpm"))
        .unwrap_or(name);
    // Un jeu Steam sans lanceur sur le bureau : sa classe de fenêtre donne le nom de son icône.
    if let Some(n) = steam_id(name) {
        return icon(&format!("steam_icon_{n}"), px);
    }
    let one = |dir: &Path| {
        ["svg", "png", "svgz"]
            .iter()
            .find_map(|e| read(&dir.join(format!("{name}.{e}")), px))
    };
    let sizes = [
        "scalable", "64x64", "64", "96x96", "128x128", "128", "256x256", "48x48", "48", "512x512",
        "32x32", "32",
    ];
    for t in icon_theme() {
        for s in sizes {
            if let Some(i) = one(&t.join(s).join("apps")).or_else(|| one(&t.join("apps").join(s))) {
                return Some(i);
            }
        }
    }
    if let Some(i) = data_dirs().iter().find_map(|d| one(&d.join("pixmaps"))) {
        return Some(i);
    }
    // Rien aux tailles ni à l'endroit habituels : partout ailleurs dans les thèmes, la plus grande d'abord.
    icon_theme()
        .iter()
        .find_map(|t| leaves(t).iter().find_map(|d| one(d)))
}
/// Les dossiers d'un thème, du plus grand dessin au plus petit ; les pictogrammes d'une seule couleur en dernier.
fn leaves(theme: &Path) -> Vec<PathBuf> {
    let subs = |d: &Path| {
        std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect::<Vec<_>>()
    };
    let mut v: Vec<PathBuf> = subs(theme).iter().flat_map(|d| subs(d)).collect();
    v.sort_by_cached_key(|p| {
        let s = p
            .strip_prefix(theme)
            .unwrap_or(p)
            .to_string_lossy()
            .into_owned();
        let n = s
            .split('/')
            .find_map(|x| x.split(['x', '@']).next()?.parse::<u32>().ok())
            .unwrap_or(if s.contains("scalable") { 999 } else { 0 });
        (s.contains("symbolic"), std::cmp::Reverse(n), s)
    });
    v
}
/// « steam_app_3513350 » : le numéro du jeu. Zéro ou « default » : un programme que Steam ne connaît pas.
pub fn steam_id(class: &str) -> Option<&str> {
    class
        .strip_prefix("steam_app_")
        .filter(|n| !n.is_empty() && *n != "0" && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Le logo porté par une fenêtre : `id` chez KWin, `class` pour la reconnaître sous X11.
pub fn window_icon(id: &str, pid: u32, class: &str, px: u32) -> Option<ColorImage> {
    from_kwin(id, px)
        .or_else(|| from_x11(pid, class, px))
        .or_else(|| steam(&dirs::home_dir()?, steam_id(class)?, px))
}
/// Steam garde la petite icône de chaque jeu, même quand il n'a créé aucun raccourci.
fn steam(home: &Path, n: &str, px: u32) -> Option<ColorImage> {
    [
        ".local/share/Steam",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        "snap/steam/common/.local/share/Steam",
    ]
    .iter()
    .find_map(|r| {
        let dir = home.join(r).join("appcache/librarycache");
        read(&dir.join(format!("{n}_icon.jpg")), px).or_else(|| {
            // Parmi les affiches, l'icône est la seule nommée par son empreinte.
            let hex = |p: &Path| {
                p.extension().is_some_and(|e| e == "jpg")
                    && p.file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            };
            std::fs::read_dir(dir.join(n))
                .ok()?
                .flatten()
                .map(|e| e.path())
                .find(|p| hex(p))
                .and_then(|p| read(&p, px))
        })
    })
}
/// De plusieurs tailles, la plus petite qui suffit ; sinon la plus grande.
fn best<T>(v: Vec<(u32, T)>, px: u32) -> Option<T> {
    v.into_iter()
        .min_by_key(|(s, _)| {
            if *s >= px {
                (0, *s)
            } else {
                (1, u32::MAX - *s)
            }
        })
        .map(|x| x.1)
}

// ---------- KWin ----------
#[derive(Default)]
struct St {
    want: String,
    win: Option<Window>,
    theme: String,
}
fn from_kwin(id: &str, px: u32) -> Option<ColorImage> {
    if id.is_empty() || std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return None;
    }
    let c = Connection::connect_to_env().ok()?;
    let (g, mut q) = registry_queue_init::<St>(&c).ok()?;
    let _man: Man = g.bind(&q.handle(), 13..=16, ()).ok()?;
    let mut st = St {
        want: key(id),
        ..Default::default()
    };
    // La liste des fenêtres, puis ce que KWin dit de la nôtre.
    for _ in 0..2 {
        q.roundtrip(&mut st).ok()?;
    }
    let w = st.win.take()?;
    // « xorg » et « wayland » : KWin n'a rien trouvé de mieux.
    if !st.theme.is_empty() {
        return if ["xorg", "wayland"].contains(&st.theme.as_str()) {
            None
        } else {
            icon(&st.theme, px)
        };
    }
    let (mut r, wr) = std::io::pipe().ok()?;
    w.get_icon(wr.as_fd());
    c.flush().ok()?;
    drop(wr);
    pngs(&drain(&mut r, Duration::from_secs(2)), px)
}
/// Tout ce qui arrive dans le tube, sans attendre un bureau qui ne répondrait plus.
fn drain(r: &mut std::io::PipeReader, max: Duration) -> Vec<u8> {
    let (mut v, mut b, end) = (vec![], [0u8; 16384], Instant::now() + max);
    while v.len() < 32 << 20 {
        let mut p = libc::pollfd {
            fd: r.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let left = end.saturating_duration_since(Instant::now()).as_millis() as i32;
        if left == 0 || unsafe { libc::poll(&mut p, 1, left) } <= 0 {
            break;
        }
        match r.read(&mut b) {
            Ok(n) if n > 0 => v.extend_from_slice(&b[..n]),
            _ => break,
        }
    }
    v
}
/// KWin envoie l'icône à la façon de Qt : des PNG entiers, un par taille, entre des champs qui ne nous servent pas.
fn pngs(b: &[u8], px: u32) -> Option<ColorImage> {
    let at: Vec<usize> = memchr::memmem::find_iter(b, b"\x89PNG\r\n\x1a\n").collect();
    // La largeur est écrite au début de chaque image, juste après son en-tête.
    let v = at
        .iter()
        .filter_map(|i| {
            Some((
                u32::from_be_bytes(b.get(i + 16..i + 20)?.try_into().ok()?),
                *i,
            ))
        })
        .collect();
    let i = best(v, px)?;
    Some(to_color(
        image::load_from_memory_with_format(&b[i..], image::ImageFormat::Png).ok()?,
        px,
    ))
}
impl Dispatch<Man, ()> for St {
    fn event(st: &mut Self, m: &Man, e: man::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        if let man::Event::WindowWithUuid { uuid, .. } = e
            && key(&uuid) == st.want
        {
            st.win = Some(m.get_window_by_uuid(uuid, q, ()))
        }
    }
}
impl Dispatch<Window, ()> for St {
    fn event(
        st: &mut Self,
        _: &Window,
        e: win::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let win::Event::ThemedIconNameChanged { name } = e {
            st.theme = name
        }
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

// ---------- X11 ----------
/// Si KWin ne nous ouvre pas ses fenêtres : ce que la fenêtre a déclaré elle-même.
fn from_x11(pid: u32, class: &str, px: u32) -> Option<ColorImage> {
    std::env::var_os("DISPLAY")?;
    let (c, n) = x11rb::connect(None).ok()?;
    let atom = |s: &str| {
        Some(c.intern_atom(true, s.as_bytes()).ok()?.reply().ok()?.atom).filter(|a| *a != 0)
    };
    let list = words(
        &c,
        c.setup().roots.get(n)?.root,
        atom("_NET_CLIENT_LIST")?,
        4096,
    );
    let of_pid = atom("_NET_WM_PID");
    let image = atom("_NET_WM_ICON")?;
    // Même programme et même classe d'abord ; un lanceur et son jeu partagent souvent l'une ou l'autre.
    let mut v: Vec<(u8, u32)> = list
        .into_iter()
        .filter_map(|w| {
            let p = pid != 0 && of_pid.is_some_and(|a| words(&c, w, a, 1).first() == Some(&pid));
            let k = c
                .get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
                .ok()?
                .reply()
                .ok()?
                .value
                .split(|b| *b == 0)
                .any(|s| !s.is_empty() && s.eq_ignore_ascii_case(class.as_bytes()));
            (p || k).then_some((2 * k as u8 + p as u8, w))
        })
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter()
        .find_map(|(_, w)| argb(&words(&c, w, image, 4 << 20), px))
}
fn words(c: &RustConnection, w: u32, a: u32, max: u32) -> Vec<u32> {
    c.get_property(false, w, a, AtomEnum::ANY, 0, max)
        .ok()
        .and_then(|r| r.reply().ok())
        .and_then(|r| Some(r.value32()?.collect()))
        .unwrap_or_default()
}
/// `_NET_WM_ICON` : largeur, hauteur, points en ARVB, puis la taille suivante.
fn argb(d: &[u32], px: u32) -> Option<ColorImage> {
    let (mut v, mut i) = (vec![], 0);
    while let Some(&[w, h]) = d.get(i..i + 2) {
        let n = (w as usize)
            .checked_mul(h as usize)
            .filter(|n| *n > 0 && w <= 4096 && h <= 4096);
        let Some(p) = n.and_then(|n| d.get(i + 2..i + 2 + n)) else {
            break;
        };
        // Une image toute transparente ne vaut pas mieux que rien.
        if p.iter().any(|x| x >> 24 != 0) {
            v.push((w, (w, h, p)))
        }
        i += 2 + p.len();
    }
    let (w, h, p) = best(v, px)?;
    let b = p
        .iter()
        .flat_map(|x| [(x >> 16) as u8, (x >> 8) as u8, *x as u8, (x >> 24) as u8])
        .collect();
    Some(to_color(image::RgbaImage::from_raw(w, h, b)?.into(), px))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numero_steam() {
        assert_eq!(
            [
                "steam_app_3513350",
                "steam_app_0",
                "steam_app_default",
                "steam_app_",
                "steam"
            ]
            .map(steam_id),
            [Some("3513350"), None, None, None, None]
        );
    }
    #[test]
    fn logo_garde_par_steam() {
        let home = std::env::temp_dir().join(format!("lucarne-steam-{}", std::process::id()));
        let dir = home.join(".local/share/Steam/appcache/librarycache/3513350");
        std::fs::create_dir_all(&dir).unwrap();
        let save = |n: &str, s: u32| image::RgbImage::new(s, s).save(dir.join(n)).unwrap();
        save("library_600x900.jpg", 90);
        assert!(
            steam(&home, "3513350", 48).is_none(),
            "une affiche n'est pas un logo"
        );
        save("0123456789abcdef0123456789abcdef01234567.jpg", 32);
        assert_eq!(steam(&home, "3513350", 48).unwrap().resolution(), [32, 32]);
        std::fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn logo_d_une_fenetre_x11() {
        let solid = |s: u32, c: u32| [vec![s, s], vec![c; (s * s) as usize]].concat();
        let d = [
            solid(16, 0xff00_0000),
            solid(64, 0xff11_2233),
            solid(128, 0xffff_ffff),
        ]
        .concat();
        let i = argb(&d, 48).unwrap();
        assert_eq!(
            (i.resolution(), i.pixels()[0]),
            ([48, 48], egui::Color32::from_rgb(0x11, 0x22, 0x33))
        );
        assert_eq!(argb(&d, 512).unwrap().resolution(), [128, 128]);
        for bad in [
            &[][..],
            &[5],
            &[0, 0],
            &[9, 9, 1],
            &[u32::MAX, u32::MAX, 1],
            &[1, 1, 0],
        ] {
            assert!(argb(bad, 48).is_none())
        }
    }
    #[test]
    fn logo_envoye_par_kwin() {
        let png = |s: u32| {
            let mut v = std::io::Cursor::new(vec![]);
            image::RgbaImage::from_pixel(s, s, image::Rgba([9, 8, 7, 255]))
                .write_to(&mut v, image::ImageFormat::Png)
                .unwrap();
            v.into_inner()
        };
        let b = [
            b"QPixmapIconEngine\0\0\0\x02".to_vec(),
            png(32),
            vec![0; 9],
            png(96),
            vec![1; 5],
        ]
        .concat();
        assert_eq!(pngs(&b, 64).unwrap().resolution(), [64, 64]);
        assert_eq!(pngs(&b, 256).unwrap().resolution(), [96, 96]);
        assert!(pngs(&b[..60], 64).is_none() && pngs(b"rien", 64).is_none());
    }
}
