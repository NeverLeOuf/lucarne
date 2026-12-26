//! Services communs : statistiques, index, météo, paroles, actions, icônes.
use crate::{index::Index, state::*, sys, theme::Seed};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).stack_size(1 << 20).spawn(f);
}

pub fn start(s: &S) {
    let (tx, rx) = std::sync::mpsc::channel::<Action>();
    *s.tx.lock().unwrap() = Some(tx);
    let s2 = s.clone();
    spawn("actions", move || {
        let mut next: Option<Action> = None;
        while let Some(mut a) = next.take().or_else(|| rx.recv().ok()) {
            // Un curseur qu'on fait glisser n'envoie que sa dernière valeur.
            while matches!(a, Action::Volume(_) | Action::Brightness(_) | Action::StreamVolume(..)) {
                match rx.try_recv() {
                    Ok(b) if std::mem::discriminant(&a) == std::mem::discriminant(&b) && !matches!((&a, &b), (Action::StreamVolume(x, _), Action::StreamVolume(y, _)) if x != y) => a = b,
                    Ok(b) => { next = Some(b); break }
                    Err(_) => break,
                }
            }
            run(&s2, a);
        }
    });
    let s2 = s.clone();
    spawn("apps", move || loop {
        let seen = sys::apps_stamp();
        let apps = sys::apps();
        s2.update(|d| { let ch = *d.apps != apps; if ch { d.apps = Arc::new(apps) } ch });
        // Une application installée ou retirée se voit en quelques secondes ; relecture complète de temps en temps.
        for _ in 0..24 { std::thread::sleep(Duration::from_secs(5)); if sys::apps_stamp() != seen { break } }
    });
    let s2 = s.clone();
    spawn("index", move || reindex(&s2));
    let s2 = s.clone();
    spawn("stats", move || stats(&s2));
    let s2 = s.clone();
    spawn("web", move || web(&s2));
    let s2 = s.clone();
    spawn("look", move || look(&s2, true));
    let s2 = s.clone();
    spawn("agendas", move || crate::agendas::run(&s2));
    sys::start(s);
}

fn run(s: &S, a: Action) {
    let r = match a {
        Action::Copy(t) => {
            s.get().own_copy = Some(t.clone());
            sys::copy(&t)
        }
        // Sans identifiant : une commande tapée, qu'on ne retient pas.
        Action::Launch(app) if app.id.is_empty() => sys::launch(&app),
        Action::Launch(app) => { s.get().store.used(&app.id); s.save_store(); sys::launch(&app) }
        Action::Open(p) => { s.get().store.used(&p.to_string_lossy()); s.save_store(); open(&p) }
        Action::Url(u) if u.starts_with("https://") || u.starts_with("http://") => sys::open(Path::new(&u)),
        Action::Url(u) => Err(format!("Adresse refusée : {u}")),
        Action::Trash(p) => trash::delete(&p).map(|_| s.toast("Mis à la corbeille")).map_err(|e| e.to_string()),
        Action::Terminal(p) => sys::terminal(&p),
        Action::Save => { s.save_store(); Ok(()) }
        Action::Reveal(p) => tool(&["files".into(), p.to_string_lossy().into_owned()]),
        // Dans la barre, les réglages sont un panneau et non une fenêtre.
        Action::Tool(v) if v.first().is_some_and(|x| x == "settings") => { s.update(|d| { d.cmds.push(Cmd::Prefs); true }); Ok(()) }
        Action::Tool(v) => tool(&v),
        a => sys::act(s, a),
    };
    if let Err(e) = r {
        s.toast(e);
    }
}

/// Ouvre avec nos outils ce qu'ils savent traiter, sinon avec l'application par défaut.
pub fn open(p: &Path) -> Result<(), String> {
    if p.is_dir() {
        return tool(&["files".into(), p.to_string_lossy().into_owned()]);
    }
    sys::open(p)
}

pub fn tool(args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(exe);
    c.args(args);
    detach(c)
}

pub fn detach(mut c: std::process::Command) -> Result<(), String> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut ch = c
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("{} : {e}", c.get_program().to_string_lossy()))?;
    spawn("wait", move || { let _ = ch.wait(); });
    Ok(())
}

pub fn reindex(s: &S) {
    {
        let mut d = s.get();
        if d.index_at.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            return;
        }
        d.index_at = Some(Instant::now());
    }
    let roots = s.get().cfg.roots();
    let ix = Arc::new(Index::build(&roots));
    let old = { let mut d = s.get(); std::mem::replace(&mut d.index, ix) };
    s.wake();
    drop(old);
    tidy();
}

/// Rend au système la mémoire déjà libérée, que la bibliothèque C garderait sinon pour elle.
pub fn tidy() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe { libc::malloc_trim(0); }
}

/// Un souci qui dure : (quoi, valeur). Un seuil pour l'annoncer, un plus bas pour l'oublier.
fn trouble(was: bool, ram: f32, temp: Option<f32>) -> Option<(&'static str, f32)> {
    let k = if was { 0.05 } else { 0.0 };
    if ram > 0.93 - k { return Some(("Mémoire", ram * 100.0)) }
    temp.filter(|t| *t > 92.0 - k * 100.0).map(|t| ("Processeur", t))
}

fn stats(s: &S) {
    use sysinfo::*;
    let (Ok(mut sy), Ok(mut nets), Ok(mut disks)) = (System::new(), Networks::new_with_refreshed_list(), Disks::new_with_refreshed_list()) else { return };
    let mut comps = Components::new_with_refreshed_list().ok();
    const CPU: [&str; 4] = ["Tctl", "Package", "CPU", "Tdie"];
    let (mut last, mut disk_at, mut temp_at) = (Instant::now(), None::<Instant>, None::<Instant>);
    let (mut level, mut fresh, mut said, mut hot) = (1u8, true, String::new(), 0u8);
    loop {
        // Personne ne regarde : un coup d'œil toutes les dix secondes, juste pour les alertes.
        let nap = match level { 2 if fresh => 400, 2 => 1500, 1 => 2000, _ => 10_000 };
        s.pause(Duration::from_millis(nap), |d| d.want != level);
        let want = s.get().want;
        fresh = want == 2 && level != 2;
        let left = level == 2 && want != 2;
        level = want;
        sy.refresh_cpu_usage();
        sy.refresh_memory();
        let due = |t: &mut Option<Instant>, secs: u64| { let go = t.is_none_or(|t| t.elapsed() > Duration::from_secs(secs)); if go { *t = Some(Instant::now()) } go };
        // Une seule sonde : relire toutes celles de la machine réveillerait aussi les disques.
        if due(&mut temp_at, if level == 2 { 2 } else { 9 }) && let Some(c) = comps.iter_mut().flat_map(|c| c.iter_mut()).find(|c| CPU.iter().any(|k| c.label().contains(k))) { c.refresh() }
        let temp = comps.iter().flat_map(|c| c.iter()).find(|c| CPU.iter().any(|k| c.label().contains(k))).and_then(|c| c.temperature());
        let ram = sy.used_memory() as f32 / sy.total_memory().max(1) as f32;
        let had = s.get().stats.alert.is_some();
        let bad = trouble(had, ram, temp);
        // Trois mesures de suite avant de déranger.
        hot = if bad.is_some() { (hot + 1).min(3) } else { 0 };
        let alert = bad.filter(|_| had || hot == 3).map(|(k, v)| (k, v.round()));
        if level == 0 {
            s.update(|d| {
                let st = &mut d.stats;
                (st.ram_used, st.ram_total, st.temp) = (sy.used_memory(), sy.total_memory(), temp);
                let c = st.alert != alert;
                st.alert = alert;
                c
            });
            if left { sy.refresh_processes_specifics(ProcessesToUpdate::Some(&[]), true, ProcessRefreshKind::nothing()); tidy() }
            continue;
        }
        nets.refresh(true);
        if due(&mut disk_at, 30) { disks.refresh(true) }
        let dt = last.elapsed().as_secs_f32().max(0.1);
        last = Instant::now();
        let (rx, tx) = nets.iter().filter(|(k, _)| !k.to_string_lossy().starts_with("lo")).fold((0, 0), |a, (_, d)| (a.0 + d.received(), a.1 + d.transmitted()));
        let mut list: Vec<(String, f32, u64)> = vec![];
        if level == 2 {
            sy.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory().without_tasks());
            let mut procs: HashMap<String, (f32, u64)> = HashMap::new();
            for p in sy.processes().values() {
                let e = procs.entry(p.name().to_string_lossy().into_owned()).or_default();
                e.0 += p.cpu_usage() / sy.cpus().len().max(1) as f32;
                e.1 += p.memory();
            }
            list.extend(procs.into_iter().map(|(k, (c, m))| (k, c, m)));
            list.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)));
            list.truncate(6);
        }
        s.update(|d| {
            let st = &mut d.stats;
            for (q, v) in [(&mut st.cpu, sy.global_cpu_usage() / 100.0), (&mut st.ram, ram), (&mut st.down, rx as f32 / dt), (&mut st.up, tx as f32 / dt)] {
                q.push_back(v);
                if q.len() > 60 { q.pop_front(); }
            }
            st.cores = sy.cpus().iter().map(|c| c.usage() / 100.0).collect();
            (st.ram_used, st.ram_total, st.temp) = (sy.used_memory(), sy.total_memory(), temp);
            st.uptime = System::uptime().unwrap_or(0);
            let mut seen = HashSet::new();
            st.disks = disks.iter().filter(|x| x.total_space() > 2_000_000_000 && seen.insert(x.name().to_owned())).map(|x| (x.mount_point().to_string_lossy().into_owned(), x.total_space() - x.available_space(), x.total_space())).collect();
            // La toute première mesure par programme n'a pas encore de durée : elle vaudrait zéro.
            if level == 2 && !fresh { st.top = list }
            let new_alert = st.alert != alert;
            st.alert = alert;
            // Dans la barre, on ne redessine que si un chiffre affiché change.
            let on = |k: &str, f: &dyn Fn() -> String| if d.cfg.widgets.iter().any(|w| w == k) { f() } else { String::new() };
            let pct = |v: f32| format!("{:.0}", v * 100.0);
            let now = [
                on("cpu", &|| pct(sy.global_cpu_usage() / 100.0)), on("ram", &|| pct(ram)), on("temp", &|| format!("{:.0}", temp.unwrap_or(0.0))),
                on("net", &|| crate::ui::human((rx as f32 / dt) as u64)), on("up", &|| crate::ui::human((tx as f32 / dt) as u64)), on("uptime", &|| (st.uptime / 60).to_string()),
                on("disk", &|| st.disks.first().map_or(String::new(), |x| crate::ui::human(x.2 - x.1))),
            ].join(" ");
            let c = now != said;
            said = now;
            c || new_alert || level == 2
        });
        if left { tidy() }
    }
}

/// Fond d'écran, mode sombre et configuration : relus quand ils changent.
/// `bar` : la barre, seule à porter du verre liquide, garde aussi une copie du fond d'écran.
pub fn look(s: &S, bar: bool) {
    let mut kept = None;
    let (mut wall, mut stamp) = (None, None);
    let mut cfg_t = config_mtime();
    let mut watch = sys::Watch::new();
    loop {
        let w = sys::wallpaper();
        let m = w.as_ref().and_then(|w| std::fs::metadata(w).ok()).and_then(|m| m.modified().ok());
        if (w != wall || m != stamp) && let Some(p) = &w && let Some(seed) = Seed::from_image(p) {
            s.update(|d| { d.seed = seed; true });
        }
        if bar {
            // L'image n'est lue que si elle sert, et rendue dès qu'elle ne sert plus.
            let on = { let d = s.get(); d.cfg.frost && d.cfg.liquid };
            let key = on.then(|| (w.clone(), m, sys::wall_stamp()));
            if key != kept {
                let new = w.as_ref().filter(|_| on && sys::plain_wall()).and_then(|p| crate::glass::Wall::load(p));
                kept = key;
                s.update(|d| { let c = d.wall.is_some() || new.is_some(); d.wall = new; c });
            }
        }
        (wall, stamp) = (w, m);
        let dark = sys::prefers_dark();
        let still = sys::still();
        s.update(|d| { let c = (d.prefers_dark, d.still) != (dark, still); (d.prefers_dark, d.still) = (dark, still); c });
        let t = config_mtime();
        if t != cfg_t {
            cfg_t = t;
            let c = load_config();
            s.update(|d| { let ch = d.cfg != c; if d.cfg.roots != c.roots { d.index_at = None } d.cfg = c; ch });
        }
        watch.wait();
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION"))).build().into()
}

/// Météo et paroles, désactivées par défaut. Les autres lectures en ligne : agendas (agendas.rs) et, sous Windows, `update`.
fn web(s: &S) {
    let ag = agent();
    let (mut song, mut wkey, mut wat) = (String::new(), String::new(), None::<Instant>);
    loop {
        let town = |d: &Data| if d.cfg.weather { d.cfg.city.clone() } else { String::new() };
        // Une ville qu'on est en train de taper : on attend la fin du mot avant de la demander.
        let typed = town(&s.get());
        if typed != wkey && !typed.is_empty() {
            s.pause(Duration::from_millis(1200), |d| town(d) != typed);
            if town(&s.get()) != typed { continue }
        }
        let (city, lyr, media) = { let d = s.get(); (if d.cfg.weather { d.cfg.city.clone() } else { String::new() }, d.cfg.lyrics, d.media.clone()) };
        if city != wkey || (!city.is_empty() && wat.is_none_or(|t| t.elapsed() > Duration::from_secs(1800))) {
            let r = if city.is_empty() { Ok(None) } else { weather(&ag, &city).map(Some) };
            // En cas d'échec, nouvel essai dans une minute.
            wat = Some(Instant::now() - if r.is_err() { Duration::from_secs(1740) } else { Duration::ZERO });
            wkey = city;
            s.update(|d| { match r { Ok(w) => { d.weather = w; d.weather_err = None } Err(e) => d.weather_err = Some(e) } true });
        }
        let key = media.as_ref().filter(|_| lyr).map(|m| format!("{}\n{}", m.artist, m.title)).unwrap_or_default();
        if key != song {
            song = key;
            { let mut d = s.get(); d.lyrics = Default::default(); d.lyric_state = 0; }
            if let Some(m) = media.filter(|m| lyr && !m.title.is_empty()) {
                s.update(|d| { d.lyric_state = 1; true });
                let r = lyrics(&ag, &m);
                s.update(|d| { d.lyric_state = match &r { Ok(l) if l.is_empty() => 2, Ok(_) => 0, Err(_) => 3 }; d.lyrics = Arc::new(r.unwrap_or_default()); true });
            }
        }
        // Rien à demander tant que ni le morceau ni la ville ne changent.
        s.pause(Duration::from_secs(60), |d| {
            let key = d.media.as_ref().filter(|_| d.cfg.lyrics).map(|m| format!("{}\n{}", m.artist, m.title)).unwrap_or_default();
            key != song || wkey != if d.cfg.weather { d.cfg.city.as_str() } else { "" }
        });
    }
}

fn get(ag: &ureq::Agent, url: &str, q: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    let mut r = ag.get(url);
    for (k, v) in q { r = r.query(*k, *v) }
    r.call().and_then(|mut r| r.body_mut().read_json()).map_err(|e| e.to_string())
}
fn weather(ag: &ureq::Agent, city: &str) -> Result<Weather, String> {
    let g = get(ag, "https://geocoding-api.open-meteo.com/v1/search", &[("name", city), ("count", "1"), ("language", "fr")])?;
    let p = g["results"].get(0).ok_or_else(|| format!("Ville introuvable : {city}"))?;
    let (la, lo) = (p["latitude"].to_string(), p["longitude"].to_string());
    let f = get(ag, "https://api.open-meteo.com/v1/forecast", &[("latitude", &la), ("longitude", &lo), ("current", "temperature_2m,weather_code,is_day,wind_speed_10m"), ("daily", "weather_code,temperature_2m_max,temperature_2m_min"), ("timezone", "auto"), ("forecast_days", "5")])?;
    let n = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
    let (c, dd) = (&f["current"], &f["daily"]);
    let days = dd["time"].as_array().ok_or("réponse météo inattendue")?.iter().enumerate().map(|(i, t)| {
        let d = chrono::NaiveDate::parse_from_str(t.as_str().unwrap_or(""), "%Y-%m-%d").unwrap_or_default();
        (day_short(chrono::Datelike::weekday(&d)).into(), n(&dd["weather_code"][i]) as u32, n(&dd["temperature_2m_min"][i]), n(&dd["temperature_2m_max"][i]))
    }).collect();
    Ok(Weather { place: p["name"].as_str().unwrap_or(city).into(), temp: n(&c["temperature_2m"]), code: n(&c["weather_code"]) as u32, day: n(&c["is_day"]) > 0.0, wind: n(&c["wind_speed_10m"]), days })
}
/// D'abord le titre exact, puis une recherche sur un titre nettoyé (« Artiste - Titre (Official Video) »).
fn lyrics(ag: &ureq::Agent, m: &Media) -> Result<Vec<(f64, String)>, String> {
    let (artist, title) = clean_song(&m.artist, &m.title);
    if !artist.is_empty() && let Ok(v) = get(ag, "https://lrclib.net/api/get", &[("track_name", &title), ("artist_name", &artist)]) && let Some(l) = v["syncedLyrics"].as_str() && (m.len <= 0.0 || (v["duration"].as_f64().unwrap_or(m.len) - m.len).abs() < 6.0) { return Ok(parse_lrc(l)) }
    let v = get(ag, "https://lrclib.net/api/search", &[("q", format!("{artist} {title}").trim())])?;
    let fold = crate::index::fold;
    let (ft, fa) = (fold(&title), fold(&artist));
    // Même titre, artiste compatible, durée la plus proche : sinon mieux vaut rien que les mauvaises paroles.
    let best = v.as_array().into_iter().flatten().filter_map(|x| {
        let l = x["syncedLyrics"].as_str()?;
        let (t, a) = (fold(x["trackName"].as_str()?), fold(x["artistName"].as_str().unwrap_or("")));
        if !(t.contains(&ft) || ft.contains(&t)) || !(fa.is_empty() || a.contains(&fa) || fa.contains(&a)) { return None }
        let d = if m.len > 0.0 { (x["duration"].as_f64()? - m.len).abs() } else { 0.0 };
        (d < 12.0).then_some((d, l))
    }).min_by(|a, b| a.0.total_cmp(&b.0));
    Ok(best.map(|b| parse_lrc(b.1)).unwrap_or_default())
}
pub fn clean_song(artist: &str, title: &str) -> (String, String) {
    const NOISE: [&str; 15] = ["official", "officiel", "video", "vidéo", "clip", "audio", "lyric", "paroles", "remaster", "visualizer", "feat", "ft.", " hd", "4k", "prod"];
    let mut t = String::new();
    let mut rest = title;
    while let Some(i) = rest.find(['(', '[']) {
        let close = if rest[i..].starts_with('(') { ')' } else { ']' };
        let Some(j) = rest[i..].find(close) else { break };
        let part = rest[i..=i + j].to_lowercase();
        t += &rest[..i];
        if !NOISE.iter().any(|n| part.contains(n)) { t += &rest[i..=i + j] }
        rest = &rest[i + j + 1..];
    }
    t += rest;
    // Invités en fin de titre, hors parenthèses.
    let low = t.to_lowercase();
    if low.len() == t.len() && let Some(i) = [" ft. ", " feat. ", " feat "].iter().filter_map(|n| low.find(n)).min() { t.truncate(i) }
    let mut a = artist.trim().trim_end_matches(" - Topic").to_owned();
    for s in ["VEVO", "Vevo"] { a = a.trim_end_matches(s).trim().to_owned() }
    for sep in [" - ", " – ", " — "] {
        if let Some((x, y)) = t.split_once(sep) {
            // « Titre - Remastered 2011 » : la suite n'est pas le titre.
            if NOISE.iter().any(|n| y.to_lowercase().contains(n)) { t = x.to_owned() } else { a = x.trim().to_owned(); t = y.to_owned() }
            break;
        }
    }
    (a, t.split_whitespace().collect::<Vec<_>>().join(" "))
}
pub fn parse_lrc(s: &str) -> Vec<(f64, String)> {
    let mut v: Vec<_> = s.lines().filter_map(|l| {
        let (t, x) = l.strip_prefix('[')?.split_once(']')?;
        let (m, sec) = t.split_once(':')?;
        Some((m.parse::<f64>().ok()? * 60.0 + sec.parse::<f64>().ok()?, x.trim().to_string()))
    }).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

pub fn day_short(d: chrono::Weekday) -> &'static str {
    ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."][d.num_days_from_monday() as usize]
}
pub const DAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
pub const MONTHS: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

// ---------- images (icônes, pochettes, vignettes) ----------
type Queue = (Mutex<Vec<(String, u32)>>, Condvar);
enum Tex { Pending, None, Ready(egui::TextureHandle) }
/// Cache de textures chargées par un petit groupe de threads.
pub struct Images {
    q: Arc<Queue>,
    rx: std::sync::mpsc::Receiver<(String, Option<egui::ColorImage>)>,
    map: HashMap<String, (Tex, u64)>,
    frame: u64,
    mono: HashSet<String>,
    tint: HashMap<String, egui::Color32>,
    lost: HashMap<String, (u32, Instant)>, // logos introuvables : nombre d'essais, prochain essai
}
impl Images {
    pub fn new(ctx: &egui::Context) -> Self {
        let q: Arc<Queue> = Default::default();
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..3 {
            let (q, tx, ctx) = (q.clone(), tx.clone(), ctx.clone());
            spawn("images", move || loop {
                let (k, px) = {
                    let mut g = q.0.lock().unwrap();
                    while g.is_empty() { g = q.1.wait(g).unwrap() }
                    g.pop().unwrap()
                };
                let img = load_image(&k, px);
                if tx.send((k, img)).is_err() { return }
                ctx.request_repaint();
            });
        }
        Images { q, rx, map: HashMap::new(), frame: 0, mono: HashSet::new(), tint: HashMap::new(), lost: HashMap::new() }
    }
    /// À appeler une fois par image : reçoit les textures et libère les moins utilisées.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok((k, i)) = self.rx.try_recv() {
            if k.starts_with("tray:") && i.as_ref().is_some_and(|i| i.pixels().iter().all(|p| p.r() == p.a() && p.g() == p.a() && p.b() == p.a())) { self.mono.insert(k.clone()); }
            if k.starts_with("http") || k.starts_with("file://") { if self.tint.len() > 50 { self.tint.clear() } if let Some(c) = i.as_ref().and_then(tint_of) { self.tint.insert(k.clone(), c); } }
            // Un jeu pose son logo un moment après sa fenêtre, et une application s'installe pendant que la barre tourne.
            if i.is_some() { self.lost.remove(&k); } else if k.starts_with("fen:") || k.starts_with("icon:") {
                if self.lost.len() > 200 { self.lost.clear() }
                let x = self.lost.entry(k.clone()).or_insert((0, Instant::now()));
                let wait = Duration::from_secs(2 << x.0.min(7));
                *x = (x.0 + 1, Instant::now() + wait);
                if x.0 <= 5 && k.starts_with("fen:") { ctx.request_repaint_after(wait) }
            }
            let t = i.map_or(Tex::None, |i| Tex::Ready(ctx.load_texture(&k, i, egui::TextureOptions::LINEAR)));
            self.map.insert(k, (t, self.frame));
        }
        if self.map.len() > 400 {
            let mut ages: Vec<u64> = self.map.values().map(|v| v.1).collect();
            ages.sort_unstable();
            let cut = ages[ages.len() - 300];
            self.map.retain(|_, v| v.1 >= cut || matches!(v.0, Tex::Pending));
        }
    }
    /// Couleur dominante d'une pochette.
    pub fn tint(&self, key: &str) -> Option<egui::Color32> { self.tint.get(key).copied() }
    /// Vrai pour une icône d'une seule teinte, à colorer selon le thème.
    pub fn mono(&self, key: &str) -> bool { self.mono.contains(key) }
    /// `key` : « icon:nom », « file:chemin » ou une URL http(s)/file. Après « icon:nom », `Win::icon_key` ajoute la fenêtre à interroger si le thème n'a rien.
    pub fn get(&mut self, key: &str, px: u32) -> Option<egui::TextureHandle> {
        if key.is_empty() { return None }
        if key.starts_with("icon:") && let Some((name, win)) = key.split_once('\u{1f}') {
            return self.get(name, px).or_else(|| if matches!(self.map.get(name), Some((Tex::None, _))) { self.get(&format!("fen:{win}"), px) } else { None });
        }
        // L'ancienne réponse reste en place pendant le nouvel essai : rien ne clignote.
        if let Some(x) = self.lost.get_mut(key).filter(|x| x.1 <= Instant::now()) {
            x.1 = Instant::now() + Duration::from_secs(600);
            self.q.0.lock().unwrap().push((key.into(), px));
            self.q.1.notify_one();
        }
        if let Some((t, used)) = self.map.get_mut(key) {
            *used = self.frame;
            return if let Tex::Ready(t) = t { Some(t.clone()) } else { None };
        }
        self.map.insert(key.into(), (Tex::Pending, self.frame));
        self.q.0.lock().unwrap().push((key.into(), px));
        self.q.1.notify_one();
        None
    }
}

/// Moyenne des pixels, les plus colorés pesant davantage. Rien pour une image grise.
fn tint_of(i: &egui::ColorImage) -> Option<egui::Color32> {
    let (mut a, mut w) = ([0.0f32; 3], 0.0);
    for p in i.pixels().iter().step_by((i.pixels().len() / 2000).max(1)) {
        let c = [p.r(), p.g(), p.b()].map(|x| x as f32);
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let k = ((hi - lo) / 255.0).powi(2) * hi / 255.0;
        for j in 0..3 { a[j] += c[j] * k }
        w += k;
    }
    (w > 4.0).then(|| { let [r, g, b] = a.map(|x| (x / w) as u8); egui::Color32::from_rgb(r, g, b) })
}
fn load_image(key: &str, px: u32) -> Option<egui::ColorImage> {
    #[cfg(target_os = "linux")]
    if let Some(n) = key.strip_prefix("tray:") { return sys::tray_icon(n, px) }
    if let Some(c) = key.strip_prefix("emoji:") { return emoji(c, px) }
    if let Some(p) = key.strip_prefix("grand:") { return load_file(Path::new(p), px) } // même fichier, autre taille
    if let Some(n) = key.strip_prefix("icon:") { return sys::icon(n, px) }
    if let Some(w) = key.strip_prefix("fen:") {
        #[cfg(target_os = "linux")]
        { let mut v = w.splitn(3, '\u{1f}'); return sys::window_icon(v.next()?, v.next()?.parse().ok()?, v.next()?, px) }
        #[cfg(windows)]
        { let _ = w; return None }
    }
    if key.starts_with("https://") || key.starts_with("http://") {
        let b = agent().get(key).call().ok()?.body_mut().with_config().limit(8 << 20).read_to_vec().ok()?;
        return Some(to_color(image::load_from_memory(&b).ok()?, px));
    }
    let p = key.strip_prefix("file://").map(|u| PathBuf::from(unescape(u))).unwrap_or_else(|| key.strip_prefix("file:").unwrap_or(key).into());
    load_file(&p, px)
}
pub fn to_color(i: image::DynamicImage, px: u32) -> egui::ColorImage {
    let i = if i.width() > px || i.height() > px { i.thumbnail(px, px) } else { i }.into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)
}
pub fn load_file(p: &Path, px: u32) -> Option<egui::ColorImage> {
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz")) {
        return svg(&std::fs::read(p).ok()?, px);
    }
    let mut r = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?;
    let mut l = image::Limits::default();
    l.max_alloc = Some(1 << 30);
    r.limits(l);
    Some(to_color(r.decode().ok()?, px))
}
pub fn svg(b: &[u8], px: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg};
    let t = usvg::Tree::from_data(b, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let s = t.size();
    let k = px as f32 / s.width().max(s.height());
    let (w, h) = ((s.width() * k).ceil().max(1.0) as u32, (s.height() * k).ceil().max(1.0) as u32);
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&t, tiny_skia::Transform::from_scale(k, k), &mut pm.as_mut());
    Some(egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data()))
}
/// Dessine un émoji avec la police en couleur du système. Rien si elle manque ou ne le connaît pas.
fn emoji(c: &str, px: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg::{self, fontdb::Database}};
    static FONT: std::sync::LazyLock<Option<(Arc<Database>, String)>> = std::sync::LazyLock::new(|| {
        let f = ["/usr/share/fonts/noto/NotoColorEmoji.ttf", "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf", "/usr/share/fonts/google-noto-color-emoji-fonts/NotoColorEmoji.ttf", "/usr/share/fonts/noto-emoji/NotoColorEmoji.ttf", "C:\\Windows\\Fonts\\seguiemj.ttf"].into_iter().find(|f| Path::new(f).is_file())?;
        let mut db = Database::new();
        db.load_font_file(f).ok()?;
        let name = db.faces().next()?.families.first()?.0.clone();
        Some((Arc::new(db), name))
    });
    let (db, name) = FONT.as_ref()?;
    let s = format!("<svg xmlns='http://www.w3.org/2000/svg' width='120' height='120'><text x='60' y='93' font-size='90' text-anchor='middle' font-family='{name}'>{c}</text></svg>");
    let db = db.clone();
    let font = usvg::FontdbResolver::new(move || db);
    let t = usvg::Tree::from_str(&s, &usvg::Options::default(), &usvg::Resolvers { font: &font, ..Default::default() }).ok()?;
    let mut pm = tiny_skia::Pixmap::new(px, px)?;
    resvg::render(&t, tiny_skia::Transform::from_scale(px as f32 / 120.0, px as f32 / 120.0), &mut pm.as_mut());
    pm.data().iter().any(|b| *b != 0).then(|| egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data()))
}
pub fn unescape(s: &str) -> String {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' && let Some(h) = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            o.push(h);
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn titres_de_chansons() {
        let f = |a: &str, t: &str| { let (a, t) = clean_song(a, t); format!("{a}|{t}") };
        assert_eq!(f("DaftPunkVEVO", "Daft Punk - Get Lucky (Official Video) ft. Pharrell"), "Daft Punk|Get Lucky");
        assert_eq!(f("RickAstleyVEVO", "Rick Astley - Never Gonna Give You Up (Official Music Video)"), "Rick Astley|Never Gonna Give You Up");
        assert_eq!(f("Queen", "Bohemian Rhapsody - Remastered 2011"), "Queen|Bohemian Rhapsody");
        assert_eq!(f("Stromae - Topic", "Papaoutai"), "Stromae|Papaoutai");
        assert_eq!(f("A", "Titre (Partie 2)"), "A|Titre (Partie 2)");
    }
    #[test]
    fn lrc() {
        assert_eq!(parse_lrc("[ar:x]\n[00:12.50] Salut\n[01:02.00]Toi"), vec![(12.5, "Salut".into()), (62.0, "Toi".into())]);
    }
    #[test]
    fn uri() {
        assert_eq!(unescape("/a%20b/%C3%A9t%C3%A9%"), "/a b/été%");
    }
}
