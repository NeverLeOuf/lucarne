//! Sondes Linux : qui tient un fichier ou un port, carte graphique, pause, démarrage.
use std::{collections::{BTreeMap, HashMap}, fs, os::unix::fs::MetadataExt, path::{Path, PathBuf}, time::Instant};

fn pids() -> impl Iterator<Item = u32> { fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()) }
fn name(pid: u32) -> String { fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim().to_owned() }
fn parent(pid: u32) -> Option<u32> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.rsplit_once(") ")?.1.split(' ').nth(1)?.parse().ok()
}
/// Le processus puis ses parents, sans remonter jusqu'au gestionnaire de session.
pub fn ancestors(pid: u32) -> Vec<u32> {
    let mut v = vec![];
    let mut p = pid;
    while p > 1 && v.len() < 8 && name(p) != "systemd" { v.push(p); p = parent(p).unwrap_or(0) }
    v
}

/// Processus qui ont ce fichier (ou quelque chose dans ce dossier) ouvert.
pub fn users_of(path: &Path) -> Vec<(u32, String)> {
    let Ok(want) = path.canonicalize() else { return vec![] };
    let hit = |p: PathBuf| p.starts_with(&want);
    pids().filter(|p| {
        let d = PathBuf::from(format!("/proc/{p}"));
        ["cwd", "exe"].iter().any(|l| fs::read_link(d.join(l)).is_ok_and(hit))
            || fs::read_dir(d.join("fd")).into_iter().flatten().flatten().any(|f| fs::read_link(f.path()).is_ok_and(hit))
    }).map(|p| (p, name(p))).collect()
}
/// Processus à l'écoute sur ce port (TCP en écoute, ou UDP lié).
pub fn port_users(port: u16) -> Vec<u32> {
    let mut nodes = vec![];
    for (f, tcp) in [("tcp", true), ("tcp6", true), ("udp", false), ("udp6", false)] {
        for l in fs::read_to_string(format!("/proc/net/{f}")).unwrap_or_default().lines().skip(1) {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() > 9 && c[1].rsplit(':').next().and_then(|h| u16::from_str_radix(h, 16).ok()) == Some(port) && (!tcp || c[3] == "0A") { nodes.push(format!("socket:[{}]", c[9])) }
        }
    }
    if nodes.is_empty() { return vec![] }
    pids().filter(|p| fs::read_dir(format!("/proc/{p}/fd")).into_iter().flatten().flatten().any(|f| fs::read_link(f.path()).is_ok_and(|l| nodes.iter().any(|n| l.as_os_str() == n.as_str())))).collect()
}

#[derive(Default, Clone)]
pub struct GpuUse { pub busy: f32, pub mem: u64, pub total: u64, pub per: HashMap<u32, f32> }
/// Mesure la carte graphique ; garde de quoi calculer des écarts entre deux lectures.
#[derive(Default)]
pub struct Gpu { files: Vec<(u32, PathBuf)>, n: u32, last: HashMap<(u32, String), u64>, at: Option<Instant> }
impl Gpu {
    pub fn read(&mut self) -> Option<GpuUse> {
        let num = |p: PathBuf| fs::read_to_string(p).ok()?.trim().parse::<u64>().ok();
        // Plusieurs cartes : celle qui a le plus de mémoire est la principale.
        let card = fs::read_dir("/sys/class/drm").ok()?.flatten().map(|e| e.path().join("device")).filter(|d| d.join("gpu_busy_percent").exists()).max_by_key(|d| num(d.join("mem_info_vram_total")).unwrap_or(0))?;
        let mut g = GpuUse { busy: num(card.join("gpu_busy_percent"))? as f32 / 100.0, mem: num(card.join("mem_info_vram_used")).unwrap_or(0), total: num(card.join("mem_info_vram_total")).unwrap_or(0), per: HashMap::new() };
        // Quels processus tiennent la carte : recensé de temps en temps seulement.
        if self.n % 6 == 0 {
            self.files = pids().flat_map(|p| fs::read_dir(format!("/proc/{p}/fd")).into_iter().flatten().flatten().filter(|f| fs::read_link(f.path()).is_ok_and(|l| l.starts_with("/dev/dri"))).map(move |f| (p, PathBuf::from(format!("/proc/{p}/fdinfo")).join(f.file_name()))).collect::<Vec<_>>()).collect();
        }
        self.n += 1;
        let dt = self.at.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_nanos() as f32);
        let mut now = HashMap::new();
        for (p, f) in &self.files {
            let Ok(t) = fs::read_to_string(f) else { continue };
            let id = t.lines().find_map(|l| l.strip_prefix("drm-client-id:")).unwrap_or("").trim().to_owned();
            // Un même client ouvert deux fois ne compte qu'une fois.
            let ns: u64 = t.lines().filter(|l| l.starts_with("drm-engine-") && !l.starts_with("drm-engine-capacity")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum();
            now.insert((*p, id), ns);
        }
        if dt > 0.0 { for (k, v) in &now { if let Some(o) = self.last.get(k) { *g.per.entry(k.0).or_default() += (v.saturating_sub(*o) as f32 / dt).min(1.0) } } }
        self.last = now;
        Some(g)
    }
}

/// Suspend ou reprend. Ne s'applique jamais à ce qui affiche le bureau : l'écran se figerait.
pub fn pause(pid: u32, on: bool) -> bool { unsafe { libc::kill(pid as i32, if on { libc::SIGSTOP } else { libc::SIGCONT }) == 0 } }
pub fn vital(name: &str) -> bool {
    ["kwin", "plasmashell", "xwayland", "xorg", "systemd", "dbus", "gnome-shell", "sddm", "gdm", "pipewire", "wireplumber", "lucarne", "ksmserver", "startplasma", "mutter", "hyprland", "sway", "labwc"].iter().any(|v| name.to_lowercase().starts_with(v))
}
/// Dossiers de même volume : un déplacement y est instantané.
pub fn same_disk(a: &Path, b: &Path) -> bool { matches!((fs::metadata(a), fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev()) }
pub fn exe(pid: u32) -> Option<PathBuf> { fs::read_link(format!("/proc/{pid}/exe")).ok() }

// ---------- démarrage ----------
#[derive(Clone, Debug, PartialEq)]
pub struct Startup { pub id: String, pub name: String, pub cmd: String, pub on: bool }

fn key<'a>(t: &'a str, k: &str) -> Option<&'a str> {
    let mut sec = false;
    t.lines().find_map(|l| { if l.starts_with('[') { sec = l.trim() == "[Desktop Entry]" } l.split_once('=').filter(|(a, _)| sec && a.trim() == k).map(|(_, v)| v.trim()) })
}
/// Remplace `Hidden` dans la section principale en gardant le reste du fichier tel quel.
fn with_hidden(t: &str, v: bool) -> String {
    let mut out = vec![];
    let mut sec = false;
    for l in t.lines() {
        if l.starts_with('[') { sec = l.trim() == "[Desktop Entry]" }
        if sec && l.split_once('=').is_some_and(|(k, _)| k.trim() == "Hidden") { continue }
        out.push(l.to_owned());
        if l.trim() == "[Desktop Entry]" { out.push(format!("Hidden={v}")) }
    }
    out.join("\n") + "\n"
}
fn user_dir() -> PathBuf { dirs::config_dir().unwrap_or_default().join("autostart") }
fn entries() -> BTreeMap<String, PathBuf> {
    let mut m = BTreeMap::new();
    // Le fichier de l'utilisateur l'emporte sur celui du système.
    for d in [PathBuf::from("/etc/xdg/autostart"), user_dir()] {
        for e in fs::read_dir(d).into_iter().flatten().flatten() { let n = e.file_name().to_string_lossy().into_owned(); if n.ends_with(".desktop") { m.insert(n, e.path()); } }
    }
    m
}
pub fn startup() -> Vec<Startup> {
    let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let lang = std::env::var("LANG").unwrap_or_default().chars().take(2).collect::<String>();
    entries().into_iter().filter_map(|(id, p)| {
        let t = fs::read_to_string(p).ok()?;
        let has = |k: &str| key(&t, k).map(|v| v.split(';').any(|x| !x.is_empty() && desk.split(':').any(|d| d == x)));
        if has("OnlyShowIn") == Some(false) || has("NotShowIn") == Some(true) { return None }
        // Les rouages du bureau ne sont pas proposés : les couper casserait la session.
        if key(&t, "NoDisplay") == Some("true") { return None }
        let name = key(&t, &format!("Name[{lang}]")).or(key(&t, "Name")).unwrap_or(&id).to_owned();
        Some(Startup { cmd: key(&t, "Exec").unwrap_or("").to_owned(), on: key(&t, "Hidden") != Some("true"), name, id })
    }).collect()
}
pub fn set_startup(e: &Startup, on: bool) -> Result<(), String> {
    let src = entries().remove(&e.id).ok_or("Entrée disparue")?;
    let t = fs::read_to_string(&src).map_err(|e| e.to_string())?;
    let to = user_dir().join(&e.id);
    fs::create_dir_all(user_dir()).map_err(|e| e.to_string())?;
    // Le fichier du système n'est jamais modifié : on dépose une version personnelle.
    let tmp = to.with_extension("lucarne-tmp");
    fs::write(&tmp, with_hidden(&t, !on)).and_then(|_| fs::rename(&tmp, fs::canonicalize(&to).unwrap_or(to))).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cle_hidden() {
        let t = "[Desktop Entry]\nName=A\nHidden=true\nExec=a\n[Desktop Action x]\nHidden=non\n";
        let u = with_hidden(t, false);
        assert_eq!(key(&u, "Hidden"), Some("false"));
        assert!(u.contains("Exec=a") && u.contains("[Desktop Action x]\nHidden=non"));
        assert_eq!(with_hidden(&u, false), u);
    }
    #[test]
    fn pause_et_reprise() {
        // Un processus créé pour l'occasion, jamais un vrai.
        let mut c = std::process::Command::new("sleep").arg("20").spawn().unwrap();
        let etat = || { for _ in 0..50 { std::thread::sleep(std::time::Duration::from_millis(10)); } fs::read_to_string(format!("/proc/{}/stat", c.id())).unwrap().rsplit_once(") ").unwrap().1.chars().next() };
        assert!(pause(c.id(), true) && etat() == Some('T'));
        assert!(pause(c.id(), false) && etat() == Some('S'));
        c.kill().unwrap();
        c.wait().unwrap();
        assert!(vital("kwin_wayland") && vital("plasmashell") && !vital("firefox"));
    }
    #[test]
    fn fichier_et_port_ouverts() {
        let f = std::env::temp_dir().join(format!("lucarne-probe-{}", std::process::id()));
        let h = fs::File::create(&f).unwrap();
        let me = std::process::id();
        assert!(users_of(&f).iter().any(|p| p.0 == me));
        drop(h);
        assert!(users_of(&f).iter().all(|p| p.0 != me));
        fs::remove_file(&f).unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        assert_eq!(port_users(l.local_addr().unwrap().port()), [me]);
        assert_eq!(ancestors(me)[0], me);
    }
}
