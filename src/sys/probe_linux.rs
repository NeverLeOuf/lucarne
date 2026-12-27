//! Sondes Linux : qui tient un fichier ou un port, carte graphique, pause, démarrage.
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Instant,
};

fn pids() -> impl Iterator<Item = u32> {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
}
fn name(pid: u32) -> String {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .unwrap_or_default()
        .trim()
        .to_owned()
}
fn parent(pid: u32) -> Option<u32> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.rsplit_once(") ")?.1.split(' ').nth(1)?.parse().ok()
}
/// Le processus puis ses parents, sans remonter jusqu'au gestionnaire de session.
pub fn ancestors(pid: u32) -> Vec<u32> {
    let mut v = vec![];
    let mut p = pid;
    while p > 1 && v.len() < 8 && name(p) != "systemd" {
        v.push(p);
        p = parent(p).unwrap_or(0)
    }
    v
}

/// Processus qui ont ce fichier (ou quelque chose dans ce dossier) ouvert.
pub fn users_of(path: &Path) -> Vec<(u32, String)> {
    let Ok(want) = path.canonicalize() else {
        return vec![];
    };
    let hit = |p: PathBuf| p.starts_with(&want);
    pids()
        .filter(|p| {
            let d = PathBuf::from(format!("/proc/{p}"));
            ["cwd", "exe"]
                .iter()
                .any(|l| fs::read_link(d.join(l)).is_ok_and(hit))
                || fs::read_dir(d.join("fd"))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|f| fs::read_link(f.path()).is_ok_and(hit))
        })
        .map(|p| (p, name(p)))
        .collect()
}
/// Processus à l'écoute sur ce port (TCP en écoute, ou UDP lié).
pub fn port_users(port: u16) -> Vec<u32> {
    let mut nodes = vec![];
    for (f, tcp) in [
        ("tcp", true),
        ("tcp6", true),
        ("udp", false),
        ("udp6", false),
    ] {
        for l in fs::read_to_string(format!("/proc/net/{f}"))
            .unwrap_or_default()
            .lines()
            .skip(1)
        {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() > 9
                && c[1]
                    .rsplit(':')
                    .next()
                    .and_then(|h| u16::from_str_radix(h, 16).ok())
                    == Some(port)
                && (!tcp || c[3] == "0A")
            {
                nodes.push(format!("socket:[{}]", c[9]))
            }
        }
    }
    if nodes.is_empty() {
        return vec![];
    }
    pids()
        .filter(|p| {
            fs::read_dir(format!("/proc/{p}/fd"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|f| {
                    fs::read_link(f.path())
                        .is_ok_and(|l| nodes.iter().any(|n| l.as_os_str() == n.as_str()))
                })
        })
        .collect()
}

/// D'où vient un processus : son unité systemd, l'application que Lucarne a lancée, et s'il est à nous.
#[derive(Default, Clone, Debug)]
pub struct Origin {
    pub unit: Option<String>,
    pub tag: Option<String>,
    pub mine: bool,
}
/// Posée au lancement par Lucarne : ses applications restent sinon mêlées à la sienne.
pub const TAG: &str = "LUCARNE_APP";
pub fn origin(pid: u32) -> Origin {
    let read = |f: &str| fs::read(format!("/proc/{pid}/{f}")).unwrap_or_default();
    let status = String::from_utf8_lossy(&read("status")).into_owned();
    let mine = status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|l| l.split_whitespace().next()?.parse::<u32>().ok())
        == Some(unsafe { libc::getuid() });
    let unit = String::from_utf8_lossy(&read("cgroup"))
        .lines()
        .find_map(|l| l.strip_prefix("0::"))
        .and_then(unit_app);
    let tag = if mine {
        read("environ")
            .split(|b| *b == 0)
            .find_map(|v| v.strip_prefix(TAG.as_bytes())?.strip_prefix(b"="))
            .map(|v| String::from_utf8_lossy(v).into_owned())
    } else {
        None
    };
    Origin { unit, tag, mine }
}
/// « app-flatpak-org.mozilla.firefox-123.scope » → « flatpak-org.mozilla.firefox ». Le lanceur en tête reste : lui seul ne se devine pas.
fn unit_app(path: &str) -> Option<String> {
    let u = path
        .rsplit('/')
        .find(|u| u.starts_with("app-") && !u.ends_with(".slice"))?;
    let u = u.strip_prefix("app-")?;
    let u = if let Some(s) = u.strip_suffix(".scope") {
        s.rsplit_once('-').map_or(s, |x| x.0)
    } else {
        let s = u.strip_suffix(".service")?;
        s.split_once('@').map_or(s, |x| x.0)
    };
    // systemd écrit « \x2d » pour un tiret qui fait partie du nom.
    let (mut out, mut rest) = (String::new(), u);
    while let Some(i) = rest.find("\\x") {
        let Some(c) = rest
            .get(i + 2..i + 4)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
        else {
            break;
        };
        out += &rest[..i];
        out.push(c as char);
        rest = &rest[i + 4..];
    }
    Some(out + rest)
}
/// Mémoire partagée avec d'autres processus : à ne compter qu'une fois par application.
pub fn shared(pid: u32) -> u64 {
    static PAGE: std::sync::LazyLock<u64> =
        std::sync::LazyLock::new(|| unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64);
    fs::read_to_string(format!("/proc/{pid}/statm"))
        .ok()
        .and_then(|s| s.split(' ').nth(2)?.parse::<u64>().ok())
        .unwrap_or(0)
        * *PAGE
}
/// Part du temps (0..1) où des programmes ont attendu le processeur, la mémoire, le disque, sur dix secondes.
pub fn pressure() -> Option<[f32; 3]> {
    let one = |f: &str| {
        fs::read_to_string(format!("/proc/pressure/{f}"))
            .ok()?
            .split_once("avg10=")?
            .1
            .split(' ')
            .next()?
            .parse::<f32>()
            .ok()
            .map(|x| x / 100.0)
    };
    Some([one("cpu")?, one("memory")?, one("io")?])
}
/// La mémoire d'échange est-elle compressée en mémoire vive (zram) plutôt que sur le disque ?
pub fn zram() -> bool {
    fs::read_to_string("/proc/swaps")
        .is_ok_and(|s| s.lines().skip(1).any(|l| l.starts_with("/dev/zram")))
}
/// Les ponts et tunnels répètent le trafic des vraies cartes : ils ne comptent pas dans le total.
pub fn real_net(name: &str) -> bool {
    Path::new("/sys/class/net")
        .join(name)
        .join("device")
        .exists()
}

#[derive(Default, Clone)]
pub struct GpuUse {
    pub busy: f32,
    pub mem: u64,
    pub total: u64,
    pub temp: Option<f32>,
    pub per: HashMap<u32, f32>,
}

/// Pilote NVIDIA, chargé seulement s'il est là : ses mesures ne passent pas par /sys.
struct Nv {
    lib: *mut libc::c_void,
    dev: *mut libc::c_void,
    last: u64,
    calm: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvProc {
    pid: u32,
    at: u64,
    sm: u32,
    mem: u32,
    enc: u32,
    dec: u32,
}
type NvGet<T> = unsafe extern "C" fn(*mut libc::c_void, *mut T) -> i32;
impl Nv {
    /// `F` doit être le type exact de la fonction demandée.
    unsafe fn sym<F: Copy>(lib: *mut libc::c_void, n: &std::ffi::CStr) -> Option<F> {
        let p = unsafe { libc::dlsym(lib, n.as_ptr()) };
        assert_eq!(size_of::<F>(), size_of::<*mut libc::c_void>());
        (!p.is_null()).then(|| unsafe { std::mem::transmute_copy(&p) })
    }
    fn open() -> Option<Nv> {
        unsafe {
            let lib = libc::dlopen(
                c"libnvidia-ml.so.1".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            );
            if lib.is_null() {
                return None;
            }
            let mut n = Nv {
                lib,
                dev: std::ptr::null_mut(),
                last: 0,
                calm: 0,
            };
            let init: unsafe extern "C" fn() -> i32 = Self::sym(lib, c"nvmlInit_v2")?;
            let by: unsafe extern "C" fn(u32, *mut *mut libc::c_void) -> i32 =
                Self::sym(lib, c"nvmlDeviceGetHandleByIndex_v2")?;
            (init() == 0 && by(0, &mut n.dev) == 0).then_some(n)
        }
    }
    fn get<T: Default>(&self, f: &std::ffi::CStr) -> Option<T> {
        let mut v = T::default();
        unsafe {
            let f: NvGet<T> = Self::sym(self.lib, f)?;
            (f(self.dev, &mut v) == 0).then_some(v)
        }
    }
    fn read(&mut self) -> Option<GpuUse> {
        let [busy, _] = self.get::<[u32; 2]>(c"nvmlDeviceGetUtilizationRates")?;
        let [total, _, used] = self
            .get::<[u64; 3]>(c"nvmlDeviceGetMemoryInfo")
            .unwrap_or_default();
        let mut g = GpuUse {
            busy: busy as f32 / 100.0,
            mem: used,
            total,
            ..Default::default()
        };
        unsafe {
            if let Some(f) = Self::sym::<
                unsafe extern "C" fn(*mut libc::c_void, u32, *mut u32) -> i32,
            >(self.lib, c"nvmlDeviceGetTemperature")
            {
                let mut t = 0;
                if f(self.dev, 0, &mut t) == 0 {
                    g.temp = Some(t as f32)
                }
            }
            if let Some(f) = Self::sym::<
                unsafe extern "C" fn(*mut libc::c_void, *mut NvProc, *mut u32, u64) -> i32,
            >(self.lib, c"nvmlDeviceGetProcessUtilization")
            {
                let mut v = [NvProc::default(); 256];
                let mut n = v.len() as u32;
                if f(self.dev, v.as_mut_ptr(), &mut n, self.last) == 0 {
                    // Plusieurs relevés par processus : le plus récent l'emporte.
                    let v = &mut v[..(n as usize).min(256)];
                    v.sort_by_key(|p| p.at);
                    for p in v.iter().filter(|p| p.pid > 0 && p.sm <= 100) {
                        g.per
                            .insert(p.pid, p.sm.max(p.enc).max(p.dec).min(100) as f32 / 100.0);
                        self.last = p.at
                    }
                }
            }
        }
        self.calm = if busy == 0 { self.calm + 1 } else { 0 };
        Some(g)
    }
}
impl Drop for Nv {
    fn drop(&mut self) {
        unsafe {
            if let Some(f) = Self::sym::<unsafe extern "C" fn() -> i32>(self.lib, c"nvmlShutdown") {
                f();
            }
            libc::dlclose(self.lib);
        }
    }
}

/// Mesure la carte graphique ; garde de quoi calculer des écarts entre deux lectures.
#[derive(Default)]
pub struct Gpu {
    files: Vec<(u32, PathBuf)>,
    n: u32,
    last: HashMap<(u32, String, String), u64>,
    at: Option<Instant>,
    nv: Option<Nv>,
    nv_wait: u32,
}
impl Gpu {
    pub fn read(&mut self) -> Option<GpuUse> {
        let word = |p: PathBuf| fs::read_to_string(p).map(|s| s.trim().to_owned()).ok();
        let num = |p: PathBuf| word(p)?.parse::<u64>().ok();
        let cards: Vec<PathBuf> = fs::read_dir("/sys/class/drm")
            .ok()?
            .flatten()
            .filter(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                n.starts_with("card") && !n.contains('-')
            })
            .map(|e| e.path().join("device"))
            .collect();
        if cards.is_empty() {
            return None;
        }
        // Une carte endormie le reste : la lire la réveillerait et viderait la batterie d'un portable.
        let nvidia = cards
            .iter()
            .find(|d| word(d.join("vendor")).as_deref() == Some("0x10de"));
        let asleep = nvidia
            .is_some_and(|d| word(d.join("power/runtime_status")).as_deref() == Some("suspended"));
        self.nv_wait = self.nv_wait.saturating_sub(1);
        if self.nv.is_none() && nvidia.is_some() && !asleep && self.nv_wait == 0 {
            self.nv = Nv::open();
            if self.nv.is_none() {
                self.nv_wait = 60
            }
        }
        let nv = self.nv.as_mut().and_then(Nv::read);
        // Tenir le pilote empêche la carte de s'endormir : sans travail, on la lâche une demi-minute.
        if self.nv.as_ref().is_some_and(|n| n.calm > 10)
            && nvidia.is_some_and(|d| word(d.join("power/control")).as_deref() == Some("auto"))
        {
            self.nv = None;
            self.nv_wait = 30
        }

        // Quels processus tiennent la carte : recensé de temps en temps seulement.
        if self.n.is_multiple_of(6) {
            self.files = pids()
                .flat_map(|p| {
                    fs::read_dir(format!("/proc/{p}/fd"))
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter(|f| {
                            fs::read_link(f.path()).is_ok_and(|l| l.starts_with("/dev/dri"))
                        })
                        .map(move |f| {
                            (
                                p,
                                PathBuf::from(format!("/proc/{p}/fdinfo")).join(f.file_name()),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        self.n += 1;
        let dt = self
            .at
            .replace(Instant::now())
            .map_or(0.0, |t| t.elapsed().as_nanos() as f32);
        let mut now = HashMap::new();
        for (p, f) in &self.files {
            let Ok(t) = fs::read_to_string(f) else {
                continue;
            };
            // Un même client ouvert deux fois ne compte qu'une fois.
            for (id, engine, ns) in engines(&t) {
                now.insert((*p, id, engine), ns);
            }
        }
        let (mut per, mut by): (HashMap<u32, f32>, HashMap<&str, f32>) = Default::default();
        if dt > 0.0 {
            for (k, v) in &now {
                if let Some(o) = self.last.get(k) {
                    let x = (v.saturating_sub(*o) as f32 / dt).min(1.0);
                    *per.entry(k.0).or_default() += x;
                    *by.entry(&k.2).or_default() += x
                }
            }
        }
        // Intel ne donne pas d'occupation globale : celle du moteur le plus chargé la remplace.
        let most = by.into_values().fold(0.0, f32::max).min(1.0);
        self.last = now;
        per.values_mut().for_each(|v| *v = v.min(1.0));

        let temp = |d: &Path| {
            fs::read_dir(d.join("hwmon"))
                .ok()?
                .flatten()
                .find_map(|h| num(h.path().join("temp1_input")))
                .map(|t| t as f32 / 1000.0)
        };
        let mut g = nv
            .or_else(|| {
                // Plusieurs cartes : celle qui a le plus de mémoire est la principale.
                let d = cards
                    .iter()
                    .filter(|d| d.join("gpu_busy_percent").exists())
                    .max_by_key(|d| num(d.join("mem_info_vram_total")).unwrap_or(0))?;
                Some(GpuUse {
                    busy: num(d.join("gpu_busy_percent"))? as f32 / 100.0,
                    mem: num(d.join("mem_info_vram_used")).unwrap_or(0),
                    total: num(d.join("mem_info_vram_total")).unwrap_or(0),
                    temp: temp(d),
                    per: HashMap::new(),
                })
            })
            .or_else(|| {
                (!self.last.is_empty()).then(|| GpuUse {
                    busy: most,
                    ..Default::default()
                })
            })?;
        for (p, v) in per {
            let e = g.per.entry(p).or_default();
            *e = e.max(v)
        }
        Some(g)
    }
}
/// (client, moteur, temps occupé en ns) d'une fiche fdinfo.
fn engines(t: &str) -> Vec<(String, String, u64)> {
    let id = t
        .lines()
        .find_map(|l| l.strip_prefix("drm-client-id:"))
        .unwrap_or("")
        .trim();
    t.lines()
        .filter_map(|l| {
            let (k, v) = l.strip_prefix("drm-engine-")?.split_once(':')?;
            if k.starts_with("capacity") {
                return None;
            }
            Some((
                id.to_owned(),
                k.to_owned(),
                v.split_whitespace().next()?.parse().ok()?,
            ))
        })
        .collect()
}

/// Suspend ou reprend. Ne s'applique jamais à ce qui affiche le bureau : l'écran se figerait.
pub fn pause(pid: u32, on: bool) -> bool {
    unsafe { libc::kill(pid as i32, if on { libc::SIGSTOP } else { libc::SIGCONT }) == 0 }
}
pub fn vital(name: &str) -> bool {
    [
        "kwin",
        "plasmashell",
        "xwayland",
        "xorg",
        "systemd",
        "dbus",
        "gnome-shell",
        "sddm",
        "gdm",
        "pipewire",
        "wireplumber",
        "lucarne",
        "ksmserver",
        "startplasma",
        "mutter",
        "hyprland",
        "sway",
        "labwc",
    ]
    .iter()
    .any(|v| name.to_lowercase().starts_with(v))
}
/// Dossiers de même volume : un déplacement y est instantané.
pub fn same_disk(a: &Path, b: &Path) -> bool {
    fn dir_of(p: &Path) -> &Path {
        if p.is_dir() {
            p
        } else {
            p.parent().unwrap_or(p)
        }
    }
    matches!((fs::metadata(a), fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev())
        || matches!(
            (fs::metadata(dir_of(a)), fs::metadata(dir_of(b))),
            (Ok(a), Ok(b)) if a.dev() == b.dev()
        )
}
pub fn exe(pid: u32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}

// ---------- démarrage ----------
#[derive(Clone, Debug, PartialEq)]
pub struct Startup {
    pub id: String,
    pub name: String,
    pub cmd: String,
    pub on: bool,
}

fn key<'a>(t: &'a str, k: &str) -> Option<&'a str> {
    let mut sec = false;
    t.lines().find_map(|l| {
        if l.starts_with('[') {
            sec = l.trim() == "[Desktop Entry]"
        }
        l.split_once('=')
            .filter(|(a, _)| sec && a.trim() == k)
            .map(|(_, v)| v.trim())
    })
}
/// Remplace `Hidden` dans la section principale en gardant le reste du fichier tel quel.
fn with_hidden(t: &str, v: bool) -> String {
    let mut out = vec![];
    let mut sec = false;
    for l in t.lines() {
        if l.starts_with('[') {
            sec = l.trim() == "[Desktop Entry]"
        }
        if sec && l.split_once('=').is_some_and(|(k, _)| k.trim() == "Hidden") {
            continue;
        }
        out.push(l.to_owned());
        if l.trim() == "[Desktop Entry]" {
            out.push(format!("Hidden={v}"))
        }
    }
    out.join("\n") + "\n"
}
fn user_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("autostart")
}
fn entries() -> BTreeMap<String, PathBuf> {
    let mut m = BTreeMap::new();
    // Le fichier de l'utilisateur l'emporte sur celui du système.
    for d in [PathBuf::from("/etc/xdg/autostart"), user_dir()] {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.ends_with(".desktop") {
                m.insert(n, e.path());
            }
        }
    }
    m
}
pub fn startup() -> Vec<Startup> {
    let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let lang = std::env::var("LANG")
        .unwrap_or_default()
        .chars()
        .take(2)
        .collect::<String>();
    entries()
        .into_iter()
        .filter_map(|(id, p)| {
            let t = fs::read_to_string(p).ok()?;
            let has = |k: &str| {
                key(&t, k).map(|v| {
                    v.split(';')
                        .any(|x| !x.is_empty() && desk.split(':').any(|d| d == x))
                })
            };
            if has("OnlyShowIn") == Some(false) || has("NotShowIn") == Some(true) {
                return None;
            }
            // Les rouages du bureau ne sont pas proposés : les couper casserait la session.
            if key(&t, "NoDisplay") == Some("true") {
                return None;
            }
            let name = key(&t, &format!("Name[{lang}]"))
                .or(key(&t, "Name"))
                .unwrap_or(&id)
                .to_owned();
            Some(Startup {
                cmd: key(&t, "Exec").unwrap_or("").to_owned(),
                on: key(&t, "Hidden") != Some("true"),
                name,
                id,
            })
        })
        .collect()
}
pub fn set_startup(e: &Startup, on: bool) -> Result<(), String> {
    let src = entries().remove(&e.id).ok_or("Entrée disparue")?;
    let t = fs::read_to_string(&src).map_err(|e| e.to_string())?;
    let to = user_dir().join(&e.id);
    fs::create_dir_all(user_dir()).map_err(|e| e.to_string())?;
    // Le fichier du système n'est jamais modifié : on dépose une version personnelle.
    let tmp = to.with_extension("lucarne-tmp");
    fs::write(&tmp, with_hidden(&t, !on))
        .and_then(|_| fs::rename(&tmp, fs::canonicalize(&to).unwrap_or(to)))
        .map_err(|e| e.to_string())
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
    fn unites_et_moteurs() {
        let u = |s: &str| {
            unit_app(&format!(
                "/user.slice/user-1000.slice/user@1000.service/app.slice/{s}"
            ))
        };
        assert_eq!(
            u("app-org.kde.konsole-1234.scope").as_deref(),
            Some("org.kde.konsole")
        );
        assert_eq!(u("app-firefox@0a1b2c.service").as_deref(), Some("firefox"));
        assert_eq!(
            u("app-flatpak-org.mozilla.firefox-99.scope").as_deref(),
            Some("flatpak-org.mozilla.firefox")
        );
        assert_eq!(
            u(r"app-google\x2dchrome@autostart.service").as_deref(),
            Some("google-chrome")
        );
        assert_eq!(
            u("app-org.kde.konsole-12.scope/tab(34).scope").as_deref(),
            Some("org.kde.konsole")
        );
        assert_eq!(unit_app("/system.slice/sddm.service"), None);
        assert_eq!(
            engines(
                "pos:\t0\ndrm-client-id:\t7\ndrm-engine-gfx:\t1500 ns\ndrm-engine-capacity-gfx:\t1\ndrm-engine-dec:\t20 ns\n"
            ),
            [
                ("7".into(), "gfx".into(), 1500),
                ("7".into(), "dec".into(), 20)
            ]
        );
    }
    /// Sans pilote, rien ne se passe ; avec, les chiffres restent dans leurs bornes.
    #[test]
    fn pilote_nvidia() {
        let Some(mut n) = Nv::open() else { return };
        for _ in 0..3 {
            if let Some(g) = n.read() {
                eprintln!("{} {} {} {:?} {:?}", g.busy, g.mem, g.total, g.temp, g.per);
                assert!(g.busy <= 1.0 && g.mem <= g.total && g.per.values().all(|v| *v <= 1.0))
            }
        }
    }
    #[test]
    fn pause_et_reprise() {
        // Un processus créé pour l'occasion, jamais un vrai.
        let mut c = std::process::Command::new("sleep")
            .arg("20")
            .spawn()
            .unwrap();
        let etat = || {
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            fs::read_to_string(format!("/proc/{}/stat", c.id()))
                .unwrap()
                .rsplit_once(") ")
                .unwrap()
                .1
                .chars()
                .next()
        };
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
