//! Ce qu'il faut pour se passer de la barre de KDE : icônes de notification et leurs menus,
//! pastilles des applications, bureaux virtuels, miniatures, et la mise en retrait réversible du panneau.
use super::{bus::Heard, linux::*};
use crate::{
    services::{load_file, spawn},
    state::*,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool, mpsc},
    time::Duration,
};

static PANEL_LOCK: Mutex<()> = Mutex::new(());
static STOPPING: AtomicBool = AtomicBool::new(false);
use zbus::zvariant::{Fd, OwnedValue, Value};

const ITEM: &str = "org.kde.StatusNotifierItem";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const MENU: &str = "com.canonical.dbusmenu";

fn e(e: zbus::Error) -> String {
    e.to_string()
}

pub fn start(s: &S) {
    let (tx, rx) = mpsc::channel::<u8>();
    for (k, rule) in [
        (0u8, "type='signal',interface='org.kde.StatusNotifierItem'"),
        (0, "type='signal',interface='org.kde.StatusNotifierWatcher'"),
        (1, "type='signal',path='/VirtualDesktopManager'"),
    ] {
        let tx = tx.clone();
        spawn("signaux", move || {
            let Some(it) = session().and_then(|c| Heard::rule(rule, c).ok()) else {
                return;
            };
            for m in it {
                if m.is_ok() && tx.send(k).is_err() {
                    return;
                }
            }
        });
    }
    let c = s.clone();
    spawn("pastilles", move || {
        let _ = badges(&c);
    });
    let c = s.clone();
    spawn("zone", move || {
        if let (Some(b), Some(p)) = (
            session(),
            session().and_then(|b| proxy(b, WATCHER, "/StatusNotifierWatcher", WATCHER)),
        ) && let Some(n) = b.unique_name()
        {
            let _ = p.call_method("RegisterStatusNotifierHost", &(n.as_str(),));
        }
        let (mut tray, mut desks) = (true, true);
        loop {
            if tray {
                let v = items();
                c.update(|d| {
                    let ch = d.tray != v;
                    d.tray = v;
                    ch
                });
            }
            if desks {
                let v = desktops();
                c.update(|d| {
                    let ch = d.desks != v;
                    d.desks = v;
                    ch
                });
            }
            let Ok(k) = rx.recv() else { return };
            (tray, desks) = (k == 0, k == 1);
            // Une application bavarde n'impose pas plus de cinq lectures par seconde.
            std::thread::sleep(Duration::from_millis(if tray { 200 } else { 10 }));
            while let Ok(k) = rx.try_recv() {
                tray |= k == 0;
                desks |= k == 1
            }
        }
    });
    let c = s.clone();
    spawn("panneau", move || {
        let key = |g: &Config, zen: bool, on: &[String]| {
            (
                format!(
                    "{} {:?} {:?} {:?} {:?}",
                    g.zoom(),
                    g.style,
                    g.edge,
                    g.mode,
                    g.pill_mode
                ),
                zen,
                on.join("/"),
            )
        };
        let look = || {
            let g = c.get();
            (g.cfg.clone(), g.zen, g.screens.clone())
        };
        // Lancement : reprend la gestion, ou défait celle d'une session où elle a été coupée.
        let mut auto = c.get().cfg.desks_auto;
        super::kwin::auto_desks(auto);
        let (mut was, mut last) = (false, {
            let (g, z, on) = look();
            key(&g, z, &on)
        });
        loop {
            if STOPPING.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let (g, zen, bars) = look();
            let k = key(&g, zen, &bars);
            if k != last {
                last = k;
                super::kwin::watch(&g, zen, &bars)
            }
            if g.desks_auto != auto {
                auto = g.desks_auto;
                super::kwin::auto_desks(auto)
            }
            let on = c.get().cfg.hide_taskbar;
            if !STOPPING.load(std::sync::atomic::Ordering::SeqCst) && (on != was || on != away()) {
                if let Err(m) = stow(on, super::sentry::post)
                    && on != was
                {
                    c.toast(m)
                }
                was = on;
            }
            // Rangée comme demandé : plus rien à surveiller de près.
            let nap = if on == away() { 60 } else { 5 };
            c.pause(Duration::from_secs(nap), |d| {
                STOPPING.load(std::sync::atomic::Ordering::SeqCst)
                    || d.cfg.hide_taskbar != was
                    || d.cfg.desks_auto != auto
                    || key(&d.cfg, d.zen, &d.screens) != last
            });
        }
    });
}

// ---------- icônes de notification ----------
fn split(id: &str) -> (&str, &str) {
    id.find('/')
        .map_or((id, "/StatusNotifierItem"), |i| id.split_at(i))
}
fn item(id: &str) -> Option<zbus::blocking::Proxy<'static>> {
    let (a, b) = split(id);
    proxy(session()?, a, b, ITEM)
}
fn items() -> Vec<Tray> {
    let Some(p) = session().and_then(|c| proxy(c, WATCHER, "/StatusNotifierWatcher", WATCHER))
    else {
        return vec![];
    };
    p.get_property::<Vec<String>>("RegisteredStatusNotifierItems")
        .unwrap_or_default()
        .iter()
        .filter_map(|id| read(id))
        .collect()
}
fn read(id: &str) -> Option<Tray> {
    let (dest, path) = split(id);
    let m: HashMap<String, OwnedValue> =
        proxy(session()?, dest, path, "org.freedesktop.DBus.Properties")?
            .call("GetAll", &(ITEM,))
            .ok()?;
    let t = |k: &str| m.get(k).and_then(|v| s_of(v)).unwrap_or_default();
    let status = t("Status");
    if status == "Passive" {
        return None;
    }
    let alert = status == "NeedsAttention";
    let mut name = if alert {
        t("AttentionIconName")
    } else {
        String::new()
    };
    if name.is_empty() {
        name = t("IconName")
    }
    let theme = t("IconThemePath");
    let icon = if !name.is_empty() && tray_file(&name, &theme).is_some() {
        format!("tray:{name}|{theme}")
    } else {
        let px = if alert {
            m.get("AttentionIconPixmap").and_then(|v| pixmap(v))
        } else {
            None
        }
        .or_else(|| m.get("IconPixmap").and_then(|v| pixmap(v)));
        px.map_or(String::new(), |p| format!("tray:{}|", p.display()))
    };
    // Titre lisible : celui de l'infobulle, sinon Title, sinon l'identifiant.
    let tip = m
        .get("ToolTip")
        .and_then(|v| {
            if let Value::Structure(x) = &**v {
                x.fields().get(2).and_then(s_of)
            } else {
                None
            }
        })
        .unwrap_or_default();
    let label = [tip, t("Title"), t("Id")]
        .into_iter()
        .find(|x| !x.trim().is_empty())
        .unwrap_or_default();
    let menu = t("Menu");
    Some(Tray {
        id: id.into(),
        name: strip_tags(&label),
        icon,
        alert,
        menu: if menu == "/NO_DBUSMENU" {
            String::new()
        } else {
            menu
        },
        only_menu: m.get("ItemIsMenu").is_some_and(|v| b_of(v)),
        mic: t("Id") == "microphone" && name.starts_with("microphone-sensitivity"),
    })
}
/// Images brutes ARGB (ordre réseau) : on garde la plus proche de 48 px, rangée une fois sur le disque de session.
fn pixmap(v: &Value) -> Option<PathBuf> {
    let Value::Array(a) = v else { return None };
    let l: Vec<(i32, i32, Vec<u8>)> = a
        .iter()
        .filter_map(|x| {
            let Value::Structure(x) = x else { return None };
            let [w, h, Value::Array(b)] = x.fields() else {
                return None;
            };
            Some((
                n_of(w)? as i32,
                n_of(h)? as i32,
                b.iter()
                    .filter_map(|b| if let Value::U8(b) = b { Some(*b) } else { None })
                    .collect::<Vec<u8>>(),
            ))
        })
        .filter(|x| {
            x.0 > 0
                && x.1 > 0
                && x.0 <= 1024
                && x.1 <= 1024
                && x.2.len() == (x.0 * x.1 * 4) as usize
        })
        .collect();
    let (w, h, mut b) = l
        .into_iter()
        .min_by_key(|x| (x.0 - 48).abs() + if x.0 < 24 { 100 } else { 0 })?;
    use std::hash::{Hash, Hasher};
    let mut k = std::collections::hash_map::DefaultHasher::new();
    (w, &b).hash(&mut k);
    let f = dirs::runtime_dir()?
        .join("lucarne")
        .join(format!("zone-{:x}.png", k.finish()));
    // Toutes les icônes sont relues ensemble : celles qui servent rajeunissent, et ne sont jamais les plus vieilles.
    if let Ok(x) = std::fs::File::options().append(true).open(&f) {
        let _ = x.set_modified(std::time::SystemTime::now());
    } else {
        for p in b.as_chunks_mut::<4>().0 {
            p.rotate_left(1)
        }
        crate::services::put_png(&f, &b, w as u32, h as u32)?;
        // Une icône animée en fait sans cesse de nouvelles.
        crate::services::prune(f.parent()?, "zone-", 128, u64::MAX, |_| false);
    }
    Some(f)
}
fn tray_file(name: &str, theme: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Path::new(name).is_file().then(|| name.into());
    }
    let mut roots: Vec<PathBuf> = vec![];
    if !theme.is_empty() {
        roots.extend([theme.into(), Path::new(theme).join("hicolor")])
    }
    roots.extend(icon_theme().iter().cloned());
    // « nom-précis-symbolic » → « nom-précis » → « nom ».
    let mut names = vec![name.to_owned()];
    if let Some(n) = name.strip_suffix("-symbolic") {
        names.push(n.into())
    }
    for n in &names {
        for r in &roots {
            for ext in ["svg", "png"] {
                let f = r.join(format!("{n}.{ext}"));
                if f.is_file() {
                    return Some(f);
                }
            }
            for c in [
                "status",
                "apps",
                "devices",
                "actions",
                "panel",
                "preferences",
            ] {
                for z in [
                    "22", "24", "scalable", "symbolic", "32", "48", "16", "64", "128",
                ] {
                    let zz = format!("{z}x{z}");
                    for d in [r.join(c).join(z), r.join(z).join(c), r.join(&zz).join(c)] {
                        for ext in ["svg", "png"] {
                            let f = d.join(format!("{n}.{ext}"));
                            if f.is_file() {
                                return Some(f);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}
/// Une icône d'une seule teinte devient blanche : la barre la colore selon le thème.
pub fn tray_icon(key: &str, px: u32) -> Option<egui::ColorImage> {
    let (n, t) = key.rsplit_once('|').unwrap_or((key, ""));
    let i = load_file(&tray_file(n, t)?, px)?;
    let (mut lo, mut hi, mut tint) = (255i32, 0i32, 0i32);
    for p in i.pixels().iter().filter(|p| p.a() > 200) {
        let [r, g, b, _] = p.to_array().map(|x| x as i32);
        tint = tint.max(r.max(g).max(b) - r.min(g).min(b));
        lo = lo.min(g);
        hi = hi.max(g);
    }
    if tint < 24 && hi - lo < 40 {
        return Some(egui::ColorImage::new(
            i.resolution(),
            i.pixels()
                .iter()
                .map(|p| {
                    let a = p.a();
                    egui::Color32::from_rgba_premultiplied(a, a, a, a)
                })
                .collect::<Vec<_>>(),
        ));
    }
    Some(i)
}
/// `how` : Activate, SecondaryActivate ou ContextMenu.
pub fn tray_do(id: &str, how: &'static str) -> Result<(), String> {
    item(id)
        .ok_or("icône absente")?
        .call_method(how, &(0i32, 0i32))
        .map(|_| ())
        .map_err(e)
}
pub fn tray_scroll(id: &str, d: i32) -> Result<(), String> {
    item(id)
        .ok_or("icône absente")?
        .call_method("Scroll", &(d, "vertical"))
        .map(|_| ())
        .map_err(e)
}

// ---------- menus ----------
fn menu_of(v: &Value) -> Option<MenuItem> {
    let v = if let Value::Value(x) = v { x } else { v };
    let Value::Structure(x) = v else { return None };
    let [id, Value::Dict(p), Value::Array(kids)] = x.fields() else {
        return None;
    };
    let get = |k: &str| {
        p.iter()
            .find(|(a, _)| s_of(a).as_deref() == Some(k))
            .map(|(_, v)| v)
    };
    if get("visible").is_some_and(|v| !b_of(v)) {
        return None;
    }
    let label = get("label").and_then(s_of).unwrap_or_default();
    // « _ » marque la lettre d'accès, « __ » un vrai trait bas.
    let label = label
        .replace("__", "\u{1}")
        .replace('_', "")
        .replace('\u{1}', "_");
    let on = get("toggle-type")
        .and_then(s_of)
        .filter(|t| !t.is_empty())
        .map(|_| get("toggle-state").and_then(n_of) == Some(1.0));
    Some(MenuItem {
        id: n_of(id)? as i32,
        label,
        on,
        enabled: get("enabled").is_none_or(b_of),
        sep: get("type").and_then(s_of).as_deref() == Some("separator"),
        more: get("children-display").and_then(s_of).as_deref() == Some("submenu"),
        sub: kids.iter().filter_map(menu_of).collect(),
    })
}
pub fn tray_menu(s: &S, id: &str, path: &str) -> Result<(), String> {
    let p = proxy(
        session().ok_or("Le bureau ne répond pas")?,
        split(id).0,
        path,
        MENU,
    )
    .ok_or("menu absent")?;
    let _ = p.call_method("AboutToShow", &(0i32,));
    let mut v = layout(&p, -1)?;
    // Beaucoup d'applications ne remplissent un sous-menu qu'au moment de l'ouvrir : on les prévient, puis on relit.
    // Deux tours : les menus, puis les listes qu'ils contiennent (fichiers récents…).
    fn asleep(v: &[MenuItem], top: bool, out: &mut Vec<i32>) {
        for m in v {
            if m.more && (top || m.sub.is_empty()) {
                out.push(m.id)
            }
            asleep(&m.sub, false, out)
        }
    }
    // Une application lente ne retient pas le volume et les lancements, qui attendent derrière : on montre ce qu'on a.
    let end = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    for turn in 0..2 {
        let mut ids = vec![];
        asleep(&v, turn == 0, &mut ids);
        let mut again = false;
        for n in ids
            .into_iter()
            .take(40)
            .take_while(|_| std::time::Instant::now() < end)
        {
            again |= p.call::<_, _, bool>("AboutToShow", &(n,)).unwrap_or(false)
        }
        if !again {
            break;
        }
        v = layout(&p, -1)?;
    }
    tidy(&mut v);
    s.update(|d| {
        d.menu = Some((id.into(), v));
        true
    });
    Ok(())
}
/// Les titres d'une barre de menus, sans ce qu'ils contiennent.
pub(super) fn titles((dest, path): &(String, String)) -> Vec<(i32, String)> {
    session()
        .and_then(|c| proxy(c, dest, path, MENU))
        .and_then(|p| layout(&p, 1).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|m| !m.sep && m.enabled && !m.label.is_empty())
        .map(|m| (m.id, m.label))
        .take(12)
        .collect()
}
/// `deep` : combien d'étages, -1 pour tous.
fn layout(p: &zbus::blocking::Proxy, deep: i32) -> Result<Vec<MenuItem>, String> {
    let r = p
        .call_method(
            "GetLayout",
            &(
                0i32,
                deep,
                &[
                    "type",
                    "label",
                    "visible",
                    "enabled",
                    "toggle-type",
                    "toggle-state",
                    "children-display",
                ][..],
            ),
        )
        .map_err(e)?;
    let b = r.body();
    let st: zbus::zvariant::Structure = b.deserialize().map_err(e)?;
    Ok(st
        .fields()
        .get(1)
        .and_then(menu_of)
        .map(|m| m.sub)
        .unwrap_or_default())
}
/// Ni séparateur en tête, ni en queue, ni deux de suite.
fn tidy(v: &mut Vec<MenuItem>) {
    v.dedup_by(|a, b| a.sep && b.sep);
    if v.first().is_some_and(|m| m.sep) {
        v.remove(0);
    }
    if v.last().is_some_and(|m| m.sep) {
        v.pop();
    }
    for m in v {
        tidy(&mut m.sub)
    }
}
pub fn tray_pick(id: &str, path: &str, n: i32) -> Result<(), String> {
    let p = proxy(
        session().ok_or("Le bureau ne répond pas")?,
        split(id).0,
        path,
        MENU,
    )
    .ok_or("menu absent")?;
    p.call_method("Event", &(n, "clicked", Value::I32(0), 0u32))
        .map(|_| ())
        .map_err(e)
}

// ---------- pastilles (nombre de messages, progression) ----------
fn badges(s: &S) -> Option<()> {
    let it = Heard::rule(
        "type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'",
        session()?,
    )
    .ok()?;
    for m in it.flatten() {
        let b = m.body();
        let Ok((uri, p)) = b.deserialize::<(String, HashMap<String, OwnedValue>)>() else {
            continue;
        };
        let app = uri
            .trim_start_matches("application://")
            .trim_end_matches(".desktop")
            .to_owned();
        s.update(|d| {
            let old = d.badges.get(&app).cloned().unwrap_or_default();
            let mut x = old.clone();
            let n = |k: &str| p.get(k).and_then(|v| n_of(v));
            if let Some(v) = n("count") {
                x.count = v as i64
            }
            if let Some(v) = n("progress") {
                x.progress = v as f32
            }
            if let Some(v) = p.get("count-visible") {
                x.show_count = b_of(v)
            }
            if let Some(v) = p.get("progress-visible") {
                x.show_progress = b_of(v)
            }
            if let Some(v) = p.get("urgent") {
                x.urgent = b_of(v)
            }
            let ch = x != old;
            d.badges.insert(app.clone(), x);
            ch
        });
    }
    Some(())
}

// ---------- bureaux virtuels ----------
fn vdm() -> Option<zbus::blocking::Proxy<'static>> {
    proxy(
        session()?,
        "org.kde.KWin",
        "/VirtualDesktopManager",
        "org.kde.KWin.VirtualDesktopManager",
    )
}
fn desktops() -> Vec<(String, String, bool)> {
    let Some(p) = vdm() else { return vec![] };
    let cur: String = p.get_property("current").unwrap_or_default();
    p.get_property::<Vec<(u32, String, String)>>("desktops")
        .unwrap_or_default()
        .into_iter()
        .map(|(_, id, n)| {
            let on = id == cur;
            (id, n, on)
        })
        .collect()
}
pub(super) fn desk_count() -> Option<u32> {
    vdm()?.get_property("count").ok()
}
pub fn add_desktop() -> Result<(), String> {
    let p = vdm().ok_or("Le bureau ne répond pas")?;
    let n: u32 = p.get_property("count").map_err(|e| e.to_string())?;
    if n >= 20 {
        return Err("20 bureaux au plus".into());
    }
    p.call_method("createDesktop", &(n, format!("Bureau {}", n + 1)))
        .map(|_| ())
        .map_err(|e| e.to_string())
}
pub fn set_desktop(id: &str) -> Result<(), String> {
    vdm()
        .ok_or("Le bureau ne répond pas")?
        .set_property("current", id)
        .map_err(|e| e.to_string())
}

// ---------- miniatures ----------
/// KWin ne l'accorde qu'aux programmes dont le .desktop le demande (install.sh s'en charge).
pub fn shot(id: &str) -> Result<egui::ColorImage, String> {
    let p = proxy(
        session().ok_or("Le bureau ne répond pas")?,
        "org.kde.KWin",
        "/org/kde/KWin/ScreenShot2",
        "org.kde.KWin.ScreenShot2",
    )
    .ok_or("Le bureau ne répond pas")?;
    let (rd, wr) = std::io::pipe().map_err(|e| e.to_string())?;
    // KWin peut se taire en route : la miniature manque, rien ne reste en attente.
    let h = std::thread::spawn(move || super::read_by(rd, 160 << 20, Duration::from_secs(5)));
    let opt: HashMap<&str, Value> = [
        ("include-decoration", Value::Bool(false)),
        ("include-shadow", Value::Bool(false)),
        ("native-resolution", Value::Bool(false)),
    ]
    .into();
    let r = p.call_method("CaptureWindow", &(id, opt, Fd::from(&wr)));
    drop(wr); // sans quoi la lecture n'a pas de fin
    let px = h.join().ok().flatten();
    let m: HashMap<String, OwnedValue> = r.map_err(e)?.body().deserialize().map_err(e)?;
    let px = px.ok_or("Le bureau ne répond pas")?;
    let n = |k: &str| m.get(k).and_then(|v| n_of(v)).unwrap_or(0.0) as usize;
    shrink(
        &px,
        n("width"),
        n("height"),
        n("stride"),
        (16..=18).contains(&n("format")),
    )
    .ok_or_else(|| "image vide".into())
}
/// Réduction par moyenne, au plus 440 × 280. `rgba` : ordre des canaux annoncé par KWin (sinon BGRA).
fn shrink(px: &[u8], w: usize, h: usize, stride: usize, rgba: bool) -> Option<egui::ColorImage> {
    if w == 0 || h == 0 || stride < w * 4 || px.len() < stride * h {
        return None;
    }
    let k = (w as f32 / 440.0).max(h as f32 / 280.0).max(1.0);
    let (nw, nh) = (
        ((w as f32 / k) as usize).max(1),
        ((h as f32 / k) as usize).max(1),
    );
    let mut out = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        for x in 0..nw {
            let (y0, x0) = ((y as f32 * k) as usize, (x as f32 * k) as usize);
            let (y1, x1) = (
                (((y + 1) as f32 * k) as usize).clamp(y0 + 1, h),
                (((x + 1) as f32 * k) as usize).clamp(x0 + 1, w),
            );
            let mut a = [0u32; 4];
            for yy in y0..y1 {
                for q in px[yy * stride + x0 * 4..yy * stride + x1 * 4]
                    .as_chunks::<4>()
                    .0
                {
                    for i in 0..4 {
                        a[i] += q[i] as u32
                    }
                }
            }
            let c = ((y1 - y0) * (x1 - x0)) as u32;
            let [b, g, r, _] = a.map(|v| (v / c) as u8);
            out.push(if rgba {
                egui::Color32::from_rgb(b, g, r)
            } else {
                egui::Color32::from_rgb(r, g, b)
            });
        }
    }
    Some(egui::ColorImage::new([nw, nh], out))
}

// ---------- la barre de KDE en retrait ----------
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Saved {
    panels: Vec<(i64, String)>,
    #[serde(default)]
    shapes: Vec<(i64, String, String, i64, i64, i64)>,
    keys: Vec<(String, Vec<i32>)>,
    /// Alt+Espace a été emprunté à KRunner.
    #[serde(default)]
    alt_space: bool,
}
/// Écrit d'un coup : une coupure ne laisse jamais la moitié d'un souvenir.
fn keep(sv: &Saved) -> Result<(), String> {
    let f = saved_path();
    let tmp = f.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(sv).map_err(|e| e.to_string())?)
        .and_then(|_| std::fs::rename(&tmp, &f))
        .map_err(|e| e.to_string())
}
/// La barre de KDE est rangée, par cette Lucarne ou par une autre.
pub(super) fn away() -> bool {
    saved_path().exists()
}
fn saved_path() -> PathBuf {
    data_dir().join("barre-kde.json")
}
pub(super) fn plasma(js: &str) -> Result<String, String> {
    proxy(
        session().ok_or("Le bureau ne répond pas")?,
        "org.kde.plasmashell",
        "/PlasmaShell",
        "org.kde.PlasmaShell",
    )
    .ok_or("La barre de KDE ne répond pas")?
    .call("evaluateScript", &(js,))
    .map_err(|_| "La barre de KDE ne répond pas".into())
}
use super::linux::META_KEY;
/// Raccourci de Plasma → action de Lucarne. Seules les touches Meta+chiffre et Meta seule changent de main.
fn moves() -> Vec<(String, String, String)> {
    let mut v: Vec<_> = (1..=9)
        .map(|n| {
            (
                format!("activate task manager entry {n}"),
                format!("app{n}"),
                format!("Application {n}"),
            )
        })
        .collect();
    v.push((
        "activate application launcher".into(),
        "launcher".into(),
        "Lanceur".into(),
    ));
    v
}
/// Script Plasma qui restaure les panneaux sauvegardés, puis débloque en filet de sécurité
/// tout panneau du bas resté réduit à 1 px en autohide (ex. si plasmashell a réattribué les IDs).
fn restore_js(sv: Option<&Saved>) -> String {
    let mut js = String::new();
    let word = |h: &str| !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric());
    if let Some(sv) = sv {
        for (id, m, a, off, min, max) in &sv.shapes {
            if word(m) && word(a) {
                js += &format!(
                    "(function(){{ const p = panelById({id}); if (p) {{ p.minimumLength = {min}; p.maximumLength = {max}; p.alignment = '{a}'; p.offset = {off}; p.lengthMode = '{m}'; }} }})();"
                )
            }
        }
        for (id, h) in &sv.panels {
            if word(h) {
                js += &format!(
                    "(function(){{ const p = panelById({id}); if (p) p.hiding = '{h}'; }})();"
                )
            }
        }
    }
    js += "panels().filter(p => p.location == 'bottom' && p.hiding == 'autohide' && p.minimumLength == 1 && p.maximumLength == 1).forEach(p => { p.lengthMode = 'fill'; p.hiding = 'none'; });";
    js
}

/// Range ou rend la barre de KDE. Rangée, même à moitié, quelqu'un doit pouvoir la rendre : `post` y veille.
fn stow(on: bool, post: impl Fn()) -> Result<(), String> {
    let r = replace_panel(on);
    if on && away() {
        post()
    }
    r
}
/// Appelé à la fermeture de Lucarne : empêche tout masquage ultérieur et restaure la barre KDE.
pub(super) fn restore_on_stop() {
    STOPPING.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = replace_panel(false);
}
/// Range le panneau du bas (il reste joignable au bord de l'écran) et reprend ses touches. L'état d'origine
/// est écrit avant tout changement : même après un arrêt brutal, le prochain lancement sait le rendre.
pub fn replace_panel(on: bool) -> Result<(), String> {
    replace_panel_if(on, || true)
}
/// La même, si `ok` est encore vrai une fois son tour venu : la sentinelle et une Lucarne relancée ne se croisent pas.
pub(super) fn replace_panel_if(on: bool, ok: impl Fn() -> bool) -> Result<(), String> {
    use std::os::fd::AsRawFd;
    let _guard = PANEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::create_dir_all(data_dir());
    let turn = std::fs::File::create(data_dir().join("barre-kde.tour")).ok();
    if let Some(f) = &turn {
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
    }
    if !ok() {
        return Ok(());
    }
    if on && STOPPING.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(());
    }
    // Son « pop » et son panneau de volume partent et reviennent avec elle.
    if let Err(e) = super::osd::yields(on) {
        eprintln!("lucarne : son de Plasma : {e}")
    }
    let f = saved_path();
    let keys = |a: &zbus::blocking::Proxy<'static>, id: &[&str; 4]| -> Vec<i32> {
        a.call::<_, _, Vec<i32>>("shortcut", &(&id[..],))
            .unwrap_or_default()
            .into_iter()
            .filter(|k| *k != 0)
            .collect()
    };
    let set = |a: &zbus::blocking::Proxy<'static>, id: &[&str; 4], k: &[i32]| {
        a.call_method("setForeignShortcut", &(&id[..], k))
            .map(|_| ())
            .map_err(e)
    };
    if on {
        let a = accel().ok_or("Les raccourcis du bureau ne répondent pas")?;
        if !f.exists() {
            let mut sv = Saved { panels: serde_json::from_str(&plasma("print(JSON.stringify(panels().filter(p => p.location == 'bottom').map(p => [p.id, p.hiding])))")?).map_err(|e| e.to_string())?,
                shapes: serde_json::from_str(&plasma("print(JSON.stringify(panels().filter(p => p.location == 'bottom').map(p => [p.id, String(p.lengthMode), String(p.alignment), p.offset, p.minimumLength, p.maximumLength])))")?).unwrap_or_default(), keys: vec![], alt_space: false };
            for (from, _, _) in moves() {
                sv.keys.push((
                    from.clone(),
                    keys(&a, &["plasmashell", &from, "plasmashell", &from]),
                ))
            }
            let _ = std::fs::create_dir_all(data_dir());
            keep(&sv)?;
        }
        if STOPPING.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(());
        }
        plasma(
            "panels().filter(p => p.location == 'bottom').forEach(p => { p.hiding = 'autohide'; p.lengthMode = 'custom'; p.alignment = 'right'; p.minimumLength = 1; p.maximumLength = 1; })",
        )?;
        for (from, to, label) in moves() {
            let (src, dst) = (
                ["plasmashell", &from, "plasmashell", &from],
                ["lucarne", &to, "Lucarne", &label],
            );
            let have = keys(&a, &src);
            let (take, stay): (Vec<i32>, Vec<i32>) = have
                .into_iter()
                .partition(|k| to != "launcher" || *k == META_KEY);
            if take.is_empty() {
                continue;
            }
            set(&a, &src, &stay)?;
            // Inconnue de KDE, une action ne reçoit pas de touche : au tout premier lancement, elle n'est pas encore déclarée.
            let _ = a.call_method("doRegister", &(&dst[..],));
            let mut mine = keys(&a, &dst);
            mine.extend(take);
            mine.dedup();
            set(&a, &dst, &mine)?;
        }
        // Jusqu'à la 0.17, Meta ouvrait la recherche : la touche passe au lanceur, une fois, s'il n'en a pas déjà reçu une autre.
        let (find, grid) = (
            ["lucarne", "search", "Lucarne", "Rechercher"],
            ["lucarne", "launcher", "Lucarne", "Lanceur"],
        );
        let had = keys(&a, &find);
        let got = keys(&a, &grid);
        if had.contains(&META_KEY) && (got.is_empty() || got.contains(&META_KEY)) {
            let rest: Vec<i32> = had.into_iter().filter(|k| *k != META_KEY).collect();
            set(&a, &find, &rest)?;
            let _ = a.call_method("doRegister", &(&grid[..],));
            set(&a, &grid, &[META_KEY])?;
        }
        // Noté avant d'être pris, comme le reste.
        if super::linux::may_take_alt_space()
            && let Some(mut sv) = std::fs::read(&f)
                .ok()
                .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
        {
            sv.alt_space = true;
            keep(&sv)?;
            if let Err(e) = super::linux::alt_space(true) {
                eprintln!("lucarne : Alt+Espace : {e}")
            }
        }
        return Ok(());
    }
    let sv: Option<Saved> = std::fs::read(&f)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    // Même sans fichier ou si le JSON a été corrompu, on débloque tout panneau du bas resté réduit à 1 px.
    let js = restore_js(sv.as_ref());
    if sv.is_none() && !f.exists() {
        let _ = plasma(&js);
        return Ok(());
    }
    // Toujours restaurer la barre Plasma en premier, même si kglobalaccel est déjà coupé lors d'un arrêt système.
    // S'il ne répond plus (fin de session), les touches reviennent quand même ; le fichier reste, pour réessayer.
    let bar = plasma(&js);
    let lent = sv.as_ref().is_some_and(|s| s.alt_space);
    if let (Some(sv), Some(a)) = (sv, accel()) {
        // Meta a pu rester à la recherche, si une version d'avant l'y avait mise.
        let find = ["lucarne", "search", "Lucarne", "Rechercher"];
        let had = keys(&a, &find);
        if had.contains(&META_KEY) {
            let rest: Vec<i32> = had.into_iter().filter(|k| *k != META_KEY).collect();
            let _ = set(&a, &find, &rest);
        }
        for ((from, to, label), (_, old)) in moves().iter().zip(&sv.keys) {
            let dst = ["lucarne", to, "Lucarne", label];
            let mut mine: Vec<i32> = keys(&a, &dst)
                .into_iter()
                .filter(|k| !old.contains(k))
                .collect();
            if mine.is_empty()
                && let Some(n) = to.strip_prefix("app").and_then(|n| n.parse::<i32>().ok())
            {
                mine.push(app_fallback(n))
            }
            let _ = set(&a, &dst, &mine);
            let _ = set(&a, &["plasmashell", from, "plasmashell", from], old);
        }
    }
    if lent {
        super::linux::give_alt_space_back()
    }
    bar?;
    if f.exists() {
        std::fs::remove_file(&f).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn miniature() {
        // 880 × 560 bleu (BGRA) → 440 × 280, canaux remis dans l'ordre.
        let px = [200u8, 10, 20, 255].repeat(880 * 560);
        let i = shrink(&px, 880, 560, 880 * 4, false).unwrap();
        assert_eq!(i.resolution(), [440, 280]);
        assert_eq!(i.pixels()[1234], egui::Color32::from_rgb(20, 10, 200));
        assert!(
            shrink(&px, 880, 561, 880 * 4, false).is_none() && shrink(&[], 0, 0, 0, true).is_none()
        );
    }
    #[test]
    fn menu_range() {
        let sep = || MenuItem {
            sep: true,
            ..Default::default()
        };
        let it = |l: &str| MenuItem {
            label: l.into(),
            ..Default::default()
        };
        let mut v = vec![sep(), it("a"), sep(), sep(), it("b"), sep()];
        tidy(&mut v);
        assert_eq!(
            v.iter()
                .map(|m| if m.sep { "-" } else { &m.label })
                .collect::<String>(),
            "a-b"
        );
    }
    #[test]
    fn script_restauration_kde_toujours_sur() {
        let sv = Saved {
            panels: vec![(2, "none".into())],
            shapes: vec![(2, "fill".into(), "center".into(), 0, 1920, 1920)],
            keys: vec![],
            alt_space: false,
        };
        let js = restore_js(Some(&sv));
        assert!(js.contains("panelById(2)"));
        assert!(js.contains("p.hiding = 'none'"));
        assert!(js.contains("p.lengthMode = 'fill'"));
        assert!(js.contains("p.minimumLength == 1 && p.maximumLength == 1"));
        // Sans sauvegarde, le filet de sécurité débloque tout de même un panneau coincé à 1 px.
        let fallback = restore_js(None);
        assert!(fallback.contains("p.lengthMode = 'fill'; p.hiding = 'none'"));
    }
    /// Le script de restauration, vraiment exécuté sur de faux panneaux.
    fn play(sv: Option<&Saved>, panels: &str) -> serde_json::Value {
        let js = format!(
            "const ps = {panels}, panels = () => ps, panelById = i => ps.find(p => p.id == i); {} console.log(JSON.stringify(ps))",
            restore_js(sv)
        );
        let o = std::process::Command::new("node")
            .args(["-e", &js])
            .output()
            .expect("il faut `node` (paquet nodejs)");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    #[test]
    fn barre_kde_rendue() {
        let sv = Saved {
            panels: vec![(2, "none".into())],
            shapes: vec![(2, "fill".into(), "center".into(), 0, 1920, 1920)],
            keys: vec![],
            alt_space: false,
        };
        let stuck = |id: i32| {
            format!(
                "[{{id: {id}, location: 'bottom', hiding: 'autohide', minimumLength: 1, maximumLength: 1, lengthMode: 'custom', alignment: 'right'}}]"
            )
        };
        let p = play(Some(&sv), &stuck(2));
        assert!(
            p[0]["hiding"] == "none" && p[0]["lengthMode"] == "fill",
            "{p}"
        );
        assert!(p[0]["maximumLength"] == 1920 && p[0]["alignment"] == "center");
        // Plasma a renuméroté ses panneaux, ou la sauvegarde est perdue.
        for sv in [Some(&sv), None] {
            let p = play(sv, &stuck(47));
            assert!(
                p[0]["hiding"] == "none" && p[0]["lengthMode"] == "fill",
                "{p}"
            );
        }
        // Ceux que la personne masque elle-même restent comme elle les a voulus.
        let own = "[{id: 9, location: 'top', hiding: 'autohide', minimumLength: 1, maximumLength: 1, lengthMode: 'custom'}, {id: 8, location: 'bottom', hiding: 'autohide', minimumLength: 800, maximumLength: 800, lengthMode: 'custom'}]";
        let p = play(Some(&sv), own);
        assert!(
            p[0]["hiding"] == "autohide" && p[1]["hiding"] == "autohide",
            "{p}"
        );
        assert!(p[1]["lengthMode"] == "custom" && p[1]["maximumLength"] == 800);
    }
    /// Lucarne s'arrête : plus rien ne doit remasquer la barre qu'elle vient de rendre.
    #[test]
    fn jamais_remasquee_a_l_arret() {
        use super::super::essai::{Bureau, ailleurs, stowed};
        if ailleurs("sys::tray::tests::jamais_remasquee_a_l_arret") {
            return;
        }
        let (f, b) = (stowed(), Bureau::new(false));
        restore_on_stop();
        assert!(!f.exists() && b.count() == 1);
        let _ = replace_panel(true);
        assert_eq!(b.count(), 1, "{:?}", b.scripts.lock().unwrap());
        assert!(!f.exists());
    }
    /// Le bureau lâche au milieu : la barre est peut-être déjà masquée, la sentinelle doit être là.
    #[test]
    fn rangee_a_moitie() {
        use super::super::essai::{Bureau, ailleurs};
        if ailleurs("sys::tray::tests::rangee_a_moitie") {
            return;
        }
        let b = Bureau::new(true);
        let posted = std::cell::Cell::new(false);
        assert!(stow(true, || posted.set(true)).is_err());
        assert!(b.count() == 1 && away() && posted.get());
    }
    /// Plasma ne répond plus : les touches reviennent quand même, et le fichier reste pour réessayer.
    #[test]
    fn touches_rendues_sans_plasma() {
        use super::super::essai::{Bureau, Touches, ailleurs, serve, stowed};
        if ailleurs("sys::tray::tests::touches_rendues_sans_plasma") {
            return;
        }
        let (f, b) = (stowed(), Bureau::new(true));
        let all = moves();
        let (from, to, _) = &all[0];
        let keys: Vec<_> = all.iter().map(|(from, _, _)| (from, vec![77])).collect();
        std::fs::write(
            &f,
            serde_json::json!({ "panels": [[2, "none"]], "keys": keys }).to_string(),
        )
        .unwrap();
        let t = Touches::default();
        t.0.lock().unwrap().insert(to.clone(), vec![77]);
        let _bus = serve("org.kde.kglobalaccel", "/kglobalaccel", t.clone());
        assert!(replace_panel(false).is_err());
        assert!(b.count() == 1 && f.exists());
        let g = t.0.lock().unwrap();
        assert_eq!(g[from], [77]);
        assert!(!g[to].contains(&77));
    }
    /// Alt+Espace vient avec la barre et repart avec elle ; un raccourci choisi à la main ne bouge pas.
    #[test]
    fn alt_espace_suit_la_barre() {
        use super::super::{
            essai::{Bureau, Touches, ailleurs, serve},
            linux::{alt_space, give_alt_space_back, may_take_alt_space},
        };
        if ailleurs("sys::tray::tests::alt_espace_suit_la_barre") {
            return;
        }
        let _b = Bureau::new(false);
        let t = Touches::default();
        let (alt, meta, other) = (0x0800_0020, 0x1000_0020, 0x0100_0031);
        let _bus = serve("org.kde.kglobalaccel", "/kglobalaccel", t.clone());
        let put = |k: &str, v: Vec<i32>| t.0.lock().unwrap().insert(k.into(), v);
        let at = |k: &str| t.0.lock().unwrap()[k].clone();
        put("_launch", vec![alt, other]);
        put("search", vec![meta]);
        put("guide", vec![]);
        assert!(may_take_alt_space() && alt_space(true).is_ok());
        assert!(at("_launch") == [other] && at("search") == [alt]);
        assert!(!may_take_alt_space(), "déjà prise");
        // L'aide d'une ancienne version s'était servie entre-temps.
        put("guide", vec![meta]);
        give_alt_space_back();
        assert!(at("_launch") == [alt, other] && at("search") == [meta]);
        assert!(at("guide") == [0x1800_0020]);
        put("search", vec![other]);
        assert!(!may_take_alt_space());
        give_alt_space_back();
        assert!(at("_launch") == [alt, other] && at("search") == [other]);
    }
}
