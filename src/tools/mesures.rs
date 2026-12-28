//! Mesures du moniteur : relevés réguliers, application derrière chaque processus, et ce qui ralentit le PC.
use crate::{
    index::fold,
    state::App,
    sys::{
        self,
        probe::{self, GpuUse},
    },
};
use egui::Context;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

/// Dix minutes d'historique.
pub const KEEP: f32 = 600.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Cpu,
    Ram,
    Gpu,
    Disk,
    Net,
}
impl Kind {
    pub const ALL: [(Kind, &str); 5] = [
        (Kind::Cpu, "processeur"),
        (Kind::Ram, "memoire"),
        (Kind::Gpu, "graphique"),
        (Kind::Disk, "disque"),
        (Kind::Net, "reseau"),
    ];
    pub fn word(self) -> &'static str {
        Kind::ALL.iter().find(|k| k.0 == self).map_or("", |k| k.1)
    }
}
/// Ce que la barre demande au Moniteur de montrer : le détail d'une ressource, ou la vue d'ensemble.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    All,
    One(Kind),
}
/// Devant l'argument : « lucarne tasks carte:memoire ».
const CARD: &str = "carte:";
impl Page {
    pub fn arg(self) -> String {
        match self {
            Page::All => String::new(),
            Page::One(k) => format!("{CARD}{}", k.word()),
        }
    }
    pub fn parse(s: &str) -> Option<Page> {
        let w = s.strip_prefix(CARD)?;
        Kind::ALL.iter().find(|k| k.1 == w).map(|k| Page::One(k.0))
    }
    fn wish() -> std::path::PathBuf {
        if cfg!(test) {
            return std::env::temp_dir().join(format!("lucarne-moniteur-{}", std::process::id()));
        }
        dirs::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("lucarne/moniteur")
    }
    /// Laisse la demande à un Moniteur déjà ouvert, qui la prend à son prochain relevé.
    pub fn leave(self) {
        let p = Page::wish();
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(
            p,
            if self == Page::All {
                CARD.into()
            } else {
                self.arg()
            },
        );
    }
    /// La demande laissée, une seule fois. Vieille de plus de dix secondes, elle ne compte plus.
    fn take() -> Option<Page> {
        let p = Page::wish();
        let at = std::fs::metadata(&p).ok()?.modified().ok()?;
        let s = std::fs::read_to_string(&p).unwrap_or_default();
        let _ = std::fs::remove_file(&p);
        if at.elapsed().is_ok_and(|t| t.as_secs() > 10) {
            return None;
        }
        Some(Page::parse(&s).unwrap_or_default())
    }
}
/// Une application ouverte par quelqu'un, un programme de fond, ou un rouage du système.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Class {
    App,
    #[default]
    Back,
    System,
}
#[derive(Clone, Debug, Default)]
pub struct Owner {
    pub key: Arc<str>,
    pub name: String,
    pub icon: String,
    pub class: Class,
}

#[derive(Clone, Default)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub start: u64,
    pub name: Arc<str>,
    pub cmd: Arc<str>,
    pub owner: Arc<Owner>,
    pub cpu: f32,
    pub mem: u64,
    pub shared: u64,
    pub disk: u64,
    pub gpu: f32,
    pub paused: bool,
}
/// Un relevé, avec les applications les plus gourmandes à cet instant.
pub struct Sample {
    pub t: Instant,
    pub at: chrono::DateTime<chrono::Local>,
    pub cpu: f32,
    pub ram: f32,
    pub gpu: f32,
    pub read: f32,
    pub write: f32,
    pub down: f32,
    pub up: f32,
    pub top: [Vec<(Arc<Owner>, f32)>; 4],
}
#[derive(Clone, Default)]
pub struct Volume {
    pub mount: String,
    pub fs: String,
    pub used: u64,
    pub total: u64,
    pub read: f32,
    pub write: f32,
}
#[derive(Clone, Default)]
pub struct Link {
    pub name: String,
    pub ip: String,
    pub down: f32,
    pub up: f32,
    pub total: (u64, u64),
    pub real: bool,
}
#[derive(Default)]
pub struct Live {
    pub seq: u64,
    pub procs: Vec<Proc>,
    pub hist: VecDeque<Sample>,
    pub cores: Vec<f32>,
    pub used: u64,
    pub total: u64,
    pub free: u64,
    pub swap: (u64, u64),
    pub zram: bool,
    pub up_time: u64,
    pub brand: String,
    pub mhz: u64,
    pub physical: usize,
    pub load: f64,
    pub temp: Option<f32>,
    pub gpu: Option<GpuUse>,
    pub press: Option<[f32; 3]>,
    pub vols: Vec<Volume>,
    pub links: Vec<Link>,
    /// Depuis quand chaque application occupe au moins un cœur entier.
    pub busy: HashMap<Arc<str>, Instant>,
}

/// Ce que la fenêtre dit au relevé.
#[derive(Default)]
pub struct Tap {
    pub stop: AtomicBool,
    pub hold: AtomicBool,
    pub freq: AtomicBool,
    pub page: Mutex<Option<Page>>, // demandée par la barre
    drawn: AtomicU64,
    thread: OnceLock<std::thread::Thread>,
}
static ZERO: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
impl Tap {
    /// La fenêtre vient d'être dessinée ; si elle était cachée, le relevé reprend tout de suite.
    pub fn seen(&self) {
        if self.hidden() {
            self.kick()
        }
        self.drawn.store(ZERO.elapsed().as_millis() as u64, Relaxed)
    }
    fn hidden(&self) -> bool {
        ZERO.elapsed().as_millis() as u64 > self.drawn.load(Relaxed) + 4000
    }
    fn kick(&self) {
        if let Some(t) = self.thread.get() {
            t.unpark()
        }
    }
    pub fn end(&self) {
        self.stop.store(true, Relaxed);
        self.kick()
    }
}

// ---------- quelle application ? ----------
/// Commandes qui en lancent une autre : leur nom ne dit rien de l'application.
const WRAP: [&str; 24] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "env",
    "python",
    "python3",
    "perl",
    "node",
    "electron",
    "java",
    "gjs",
    "flatpak",
    "snap",
    "bwrap",
    "gapplication",
    "xdg-open",
    "kioclient",
    "kcmshell6",
    "pkexec",
    "sudo",
    "wine",
    "mono",
    "ruby",
];
fn base(s: &str) -> String {
    let b = s.rsplit(['/', '\\']).next().unwrap_or(s).to_lowercase();
    b.strip_suffix(".exe").map_or(b.clone(), str::to_owned)
}
fn wrapper(b: &str) -> bool {
    WRAP.contains(&b.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
        || WRAP.contains(&b)
}

/// Les applications installées, retrouvées par identifiant, commande ou classe de fenêtre.
#[derive(Default)]
pub struct Catalog {
    owners: Vec<Arc<Owner>>,
    ids: HashMap<String, usize>,
    cmds: HashMap<String, usize>,
    games: HashMap<String, usize>,
}
impl Catalog {
    pub fn new(apps: &[App]) -> Catalog {
        let mut c = Catalog::default();
        #[cfg(target_os = "linux")]
        let mut rank: HashMap<String, usize> = HashMap::new();
        for (i, a) in apps.iter().enumerate() {
            c.owners.push(Arc::new(Owner {
                key: format!("app:{}", a.id).into(),
                name: a.name.clone(),
                icon: a.icon.clone(),
                class: Class::App,
            }));
            let id = a.id.to_lowercase();
            // Sous Windows, l'identifiant d'un logiciel classique est le chemin de son programme.
            if id.ends_with(".exe") {
                c.cmds.entry(base(&id)).or_insert(i);
            }
            c.ids.insert(id, i);
            if cfg!(windows) {
                continue;
            }
            #[cfg(target_os = "linux")]
            {
                if let Some(n) = a.exec.split("rungameid/").nth(1) {
                    c.games
                        .insert(n.chars().take_while(char::is_ascii_digit).collect(), i);
                    continue;
                }
                let v: Vec<String> = sys::split_exec(&a.exec)
                    .into_iter()
                    .skip_while(|w| w == "env" || w.contains('='))
                    .collect();
                let Some(b) = v.first().map(|w| base(w)).filter(|b| !wrapper(b)) else {
                    continue;
                };
                // Plusieurs lanceurs pour un même programme : le plus simple est l'application elle-même.
                if rank.get(&b).is_none_or(|r| v.len() < *r) {
                    rank.insert(b.clone(), v.len());
                    c.cmds.insert(b, i);
                }
            }
        }
        // Une classe de fenêtre ne sert que si aucune commande ne porte déjà ce nom.
        for (i, a) in apps.iter().enumerate() {
            if !a.class.is_empty() {
                c.cmds.entry(a.class.to_lowercase()).or_insert(i);
            }
        }
        c
    }
    /// « flatpak-org.mozilla.firefox » : un lanceur peut précéder l'identifiant.
    fn unit(&self, u: &str) -> Option<usize> {
        let u = u.to_lowercase();
        self.ids
            .get(&u)
            .or_else(|| self.ids.get(u.split_once('-')?.1))
            .copied()
    }
    /// Ce que le processus dit de lui-même, sans regarder d'où il vient.
    fn direct(&self, name: &str, cmd: &[String]) -> Option<Arc<Owner>> {
        if let Some(n) = cmd.iter().find_map(|a| a.strip_prefix("AppId="))
            && cmd.iter().any(|a| a == "SteamLaunch")
        {
            if let Some(i) = self.games.get(n) {
                return Some(self.owners[*i].clone());
            }
            // Le dossier du jeu, une fois passés les outils de Valve qui le lancent.
            let title = cmd
                .iter()
                .filter_map(|a| a.split_once("steamapps/common/")?.1.split('/').next())
                .rfind(|t| !t.starts_with("SteamLinuxRuntime") && !t.starts_with("Proton"))
                .unwrap_or("Jeu Steam");
            return Some(Arc::new(Owner {
                key: format!("jeu:{n}").into(),
                name: title.into(),
                icon: format!("steam_icon_{n}"),
                class: Class::App,
            }));
        }
        let first = cmd.first().map(|c| base(c.split(' ').next().unwrap_or(c)));
        let by = |b: &str| {
            if wrapper(b) {
                None
            } else {
                self.cmds.get(b).map(|i| self.owners[*i].clone())
            }
        };
        if let Some(b) = &first {
            if let Some(o) = by(b) {
                return Some(o);
            }
            // « python3 /usr/bin/lutris » : le programme est le premier argument.
            if wrapper(b) {
                return cmd
                    .iter()
                    .skip(1)
                    .find(|a| !a.starts_with('-'))
                    .and_then(|a| {
                        let b = base(a);
                        by(b.split('.').next().unwrap_or(&b))
                    });
            }
        }
        by(&base(name))
    }
    /// `parent` : l'application du processus parent, si elle est connue.
    pub fn owner(
        &self,
        name: &str,
        cmd: &[String],
        from: &probe::Origin,
        parent: Option<&Arc<Owner>>,
    ) -> Arc<Owner> {
        let is_bar = |o: &Owner| o.key.contains("lucarne") || o.name == "Lucarne";
        if let Some(o) = self.direct(name, cmd) {
            return o;
        }
        // Ce que Lucarne lance partage son unité systemd : c'est la marque posée au lancement qui parle.
        let unit = from
            .unit
            .as_deref()
            .and_then(|u| self.unit(u))
            .map(|i| &self.owners[i])
            .filter(|o| !is_bar(o));
        let tag = || {
            self.ids
                .get(&from.tag.as_ref()?.to_lowercase())
                .map(|i| &self.owners[*i])
                .filter(|o| !is_bar(o))
        };
        if let Some(o) = parent
            .filter(|p| p.key.starts_with("jeu:"))
            .or(unit)
            .or_else(tag)
            .or(parent.filter(|p| p.class == Class::App && !is_bar(p)))
        {
            return o.clone();
        }
        let class = if from.mine && !probe::vital(name) {
            Class::Back
        } else {
            Class::System
        };
        Arc::new(Owner {
            key: format!("fond:{name}").into(),
            name: name.into(),
            icon: String::new(),
            class,
        })
    }
}

/// À quoi sert ce programme au nom obscur ?
pub fn about(name: &str) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 46] = [
        ("kwin_wayland", "Affiche les fenêtres"),
        ("kwin_x11", "Affiche les fenêtres"),
        ("plasmashell", "Bureau et panneaux de KDE"),
        ("xwayland", "Anciennes applications X11"),
        ("baloo_file", "Indexe tes fichiers pour la recherche KDE"),
        ("kded", "Services de KDE"),
        ("ksmserver", "Session KDE"),
        ("krunner", "Recherche de KDE"),
        ("kactivitymanage", "Activités de KDE"),
        ("ksystemstats", "Mesures pour les moniteurs de KDE"),
        (
            "xdg-desktop-por",
            "Dialogues et capture d'écran des applications",
        ),
        ("xdg-document-po", "Fichiers partagés avec les Flatpak"),
        ("polkit", "Demandes de mot de passe"),
        ("kwalletd", "Mots de passe enregistrés de KDE"),
        ("gnome-keyring", "Mots de passe enregistrés"),
        ("pipewire", "Son et capture d'écran"),
        ("wireplumber", "Choix des sorties son"),
        ("systemd-journal", "Journal du système"),
        ("systemd-udevd", "Branchement des appareils"),
        ("systemd-oomd", "Libère la mémoire en dernier recours"),
        ("systemd", "Démarre et surveille les services"),
        ("dbus", "Messages entre programmes"),
        ("networkmanager", "Connexions réseau"),
        ("wpa_supplicant", "Connexion Wi-Fi"),
        ("bluetoothd", "Bluetooth"),
        ("sddm", "Écran de connexion"),
        ("packagekitd", "Mises à jour en arrière-plan"),
        ("pacman", "Installation de paquets"),
        ("dockerd", "Conteneurs Docker"),
        ("containerd", "Conteneurs"),
        ("cupsd", "Impression"),
        ("scx_", "Partage du processeur (CachyOS)"),
        ("ananicy", "Priorités automatiques (CachyOS)"),
        ("lucarne", "Cette barre et ses outils"),
        ("gvfsd", "Accès aux disques et partages"),
        ("ssh-agent", "Clés SSH"),
        ("rustc", "Compilation Rust"),
        ("dwm", "Affiche les fenêtres"),
        ("explorer", "Bureau et barre de Windows"),
        ("svchost", "Services de Windows"),
        ("msmpeng", "Antivirus de Windows"),
        ("searchindexer", "Indexe tes fichiers"),
        ("tiworker", "Mises à jour de Windows"),
        ("audiodg", "Son"),
        ("csrss", "Rouage de Windows"),
        ("memory compression", "Mémoire compressée"),
    ];
    let n = name.to_lowercase();
    KNOWN.iter().find(|k| n.starts_with(k.0)).map(|k| k.1)
}

// ---------- totaux par application ----------
#[derive(Clone, Default)]
pub struct Sum {
    pub cpu: f32,
    pub private: u64,
    pub shared: u64,
    pub gpu: f32,
    pub disk: u64,
    pub count: u32,
    pub paused: bool,
}
impl Sum {
    pub fn add(&mut self, p: &Proc) {
        self.paused = (self.count == 0 || self.paused) && p.paused;
        self.cpu += p.cpu;
        self.private += p.mem.saturating_sub(p.shared);
        self.shared = self.shared.max(p.shared);
        self.gpu += p.gpu;
        self.disk += p.disk;
        self.count += 1;
    }
    /// Les processus d'une application se partagent des bibliothèques : on ne les compte qu'une fois.
    pub fn mem(&self) -> u64 {
        self.private + self.shared
    }
}
pub fn sums<'a>(ps: impl Iterator<Item = &'a Proc>) -> HashMap<Arc<str>, (Arc<Owner>, Sum)> {
    let mut m: HashMap<Arc<str>, (Arc<Owner>, Sum)> = HashMap::new();
    for p in ps {
        m.entry(p.owner.key.clone())
            .or_insert_with(|| (p.owner.clone(), Sum::default()))
            .1
            .add(p)
    }
    m
}
fn top(
    m: &HashMap<Arc<str>, (Arc<Owner>, Sum)>,
    f: impl Fn(&Sum) -> f32,
) -> Vec<(Arc<Owner>, f32)> {
    let mut v: Vec<(&Arc<Owner>, f32)> = m
        .values()
        .map(|(o, s)| (o, f(s)))
        .filter(|x| x.1 > 0.0)
        .collect();
    if v.len() > 5 {
        v.select_nth_unstable_by(5, |a, b| b.1.total_cmp(&a.1));
        v.truncate(5)
    }
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.into_iter().map(|(o, x)| (o.clone(), x)).collect()
}
/// Les fils du noyau ne sont pas des programmes.
pub fn kernel(p: &Proc) -> bool {
    cfg!(target_os = "linux") && (p.pid == 2 || p.ppid == 2)
}

// ---------- verdict ----------
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    /** 0 tout va bien, 1 bon à savoir, 2 gêne. */
    pub level: u8,
    pub text: String,
    pub kind: Option<Kind>,
    pub app: Option<Arc<str>>,
}
/// Ce qui ralentit le PC, et à cause de qui, en une phrase.
pub fn verdict(l: &Live) -> Verdict {
    use crate::ui::human;
    let say = |level, text: String, kind, app: Option<&(Arc<Owner>, f32)>| Verdict {
        level,
        text,
        kind: Some(kind),
        app: app.map(|a| a.0.key.clone()),
    };
    let Some(s) = l.hist.back() else {
        return Verdict {
            level: 0,
            text: "Mesure en cours…".into(),
            kind: None,
            app: None,
        };
    };
    // Une moyenne sur cinq secondes : un pic d'un instant ne gêne personne.
    let part = || {
        l.hist
            .iter()
            .rev()
            .take_while(|x| s.t.duration_since(x.t).as_secs_f32() < 5.0)
    };
    let mean = |f: fn(&Sample) -> f32| part().map(f).sum::<f32>() / part().count().max(1) as f32;
    let who = |k: usize| s.top[k].first();
    let press = l.press.unwrap_or_default();
    if s.ram > 0.92 || (press[1] > 0.10 && s.ram > 0.75) {
        let w = who(1);
        return say(
            2,
            format!(
                "La mémoire est presque pleine.{}",
                w.map_or(String::new(), |w| format!(
                    " {} en prend le plus : {}.",
                    w.0.name,
                    human(w.1 as u64)
                ))
            ),
            Kind::Ram,
            w,
        );
    }
    if let Some(t) = l.temp.filter(|t| *t > 92.0) {
        return say(
            2,
            format!(
                "Le processeur chauffe : {t:.0} °C.{}",
                who(0).map_or(String::new(), |w| format!(
                    " {} le fait travailler le plus.",
                    w.0.name
                ))
            ),
            Kind::Cpu,
            who(0),
        );
    }
    if let Some(v) = l
        .vols
        .iter()
        .find(|v| v.total > 0 && v.total - v.used < (v.total / 20).min(10 << 30))
    {
        return Verdict {
            level: 2,
            text: format!(
                "Le disque {} est presque plein : {} libres.",
                v.mount,
                human(v.total - v.used)
            ),
            kind: Some(Kind::Disk),
            app: None,
        };
    }
    if press[2] > 0.30 {
        return say(
            2,
            format!(
                "Le disque fait attendre les programmes.{}",
                who(3).map_or(String::new(), |w| format!(
                    " {} s'en sert le plus.",
                    w.0.name
                ))
            ),
            Kind::Disk,
            who(3),
        );
    }
    let cpu = mean(|s| s.cpu);
    if cpu > 0.85 {
        return say(
            2,
            format!(
                "Le processeur est à fond.{}",
                who(0).map_or(String::new(), |w| format!(
                    " {} en prend {:.0} %.",
                    w.0.name, w.1
                ))
            ),
            Kind::Cpu,
            who(0),
        );
    }
    // Un cœur entier occupé depuis longtemps ne se voit pas sur la moyenne, mais il chauffe et vide la batterie.
    if let Some((k, t)) = l
        .busy
        .iter()
        .filter(|b| b.1.elapsed().as_secs() >= 60)
        .min_by_key(|b| b.1)
        && let Some(p) = l.procs.iter().find(|p| p.owner.key == *k)
    {
        return Verdict {
            level: 1,
            text: format!(
                "{} travaille sans arrêt depuis {}.",
                p.owner.name,
                span(t.elapsed().as_secs())
            ),
            kind: Some(Kind::Cpu),
            app: Some(k.clone()),
        };
    }
    if l.gpu.is_some() && mean(|s| s.gpu) > 0.9 {
        return say(
            1,
            format!(
                "La carte graphique est à fond.{}",
                who(2).map_or(String::new(), |w| format!(
                    " {} s'en sert le plus.",
                    w.0.name
                ))
            ),
            Kind::Gpu,
            who(2),
        );
    }
    Verdict {
        level: 0,
        text: "Tout va bien, rien ne ralentit le PC.".into(),
        kind: None,
        app: None,
    }
}
/// « 3 min », « 2 h 05 », « 4 jours ».
pub fn span(s: u64) -> String {
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        3600..172_800 => format!("{} h {:02}", s / 3600, s / 60 % 60),
        _ => format!("{} jours", s / 86_400),
    }
}

// ---------- relevé ----------
struct Known {
    name: Arc<str>,
    cmd: Arc<str>,
    owner: Arc<Owner>,
}
/// Lit la machine tant que la fenêtre est ouverte. Rien ne tourne une fois qu'elle est fermée.
pub fn run(l: &Mutex<Live>, tap: &Tap, c: &Context) {
    use sysinfo::*;
    let _ = tap.thread.set(std::thread::current());
    let (Ok(mut sy), Ok(mut nets)) = (System::new(), Networks::new_with_refreshed_list()) else {
        return;
    };
    let mut disks = Disks::new_with_refreshed_list().ok();
    let mut comps = Components::new_with_refreshed_list().ok();
    let cat = Catalog::new(&sys::apps());
    let mut known: HashMap<(u32, u64), Known> = HashMap::new();
    let mut gpu = probe::Gpu::default();
    let (mut last, mut n) = (Instant::now(), 0u32);
    let physical = System::physical_core_count().unwrap_or(0);
    while !tap.stop.load(Relaxed) {
        if let Some(p) = Page::take() {
            *tap.page.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
            c.request_repaint()
        }
        sy.refresh_cpu_usage();
        sy.refresh_memory();
        nets.refresh(true);
        sy.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_disk_usage()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .without_tasks(),
        );
        if tap.freq.load(Relaxed) {
            sy.refresh_cpu_frequency()
        }
        if let Some(d) = &mut disks {
            if n % 30 == 29 {
                d.refresh(true)
            } else {
                d.refresh_specifics(false, DiskRefreshKind::nothing().with_io_usage())
            }
        }
        // Une seule sonde : relire toutes celles de la machine réveillerait aussi les disques.
        let hot = |c: &Component| {
            let l = c.label().to_lowercase();
            ["tctl", "package", "tdie", "cpu"]
                .iter()
                .any(|k| l.contains(k))
        };
        let temp = comps
            .iter_mut()
            .flat_map(|c| c.iter_mut())
            .find(|c| hot(c))
            .and_then(|c| {
                if n % 3 == 0 {
                    c.refresh()
                }
                c.temperature()
            })
            .filter(|t| t.is_finite() && *t > 0.0);
        let g = gpu.read();
        let dt = last.elapsed().as_secs_f32().max(0.2);
        last = Instant::now();
        let cpus = sy.cpus().len().max(1) as f32;
        let first = n == 0;
        let rate = |b: u64| if first { 0.0 } else { b as f32 / dt };

        // Les parents d'abord : un enfant hérite souvent de l'application du sien.
        let mut order: Vec<&Process> = sy.processes().values().collect();
        order.sort_unstable_by_key(|p| (p.start_time(), p.pid()));
        for p in &order {
            let (id, name) = (
                (p.pid().as_u32(), p.start_time()),
                p.name().to_string_lossy(),
            );
            // Un programme fraîchement lancé change de nom : on le reconnaît alors de nouveau.
            if known.get(&id).is_some_and(|k| *k.name == *name) {
                continue;
            }
            let cmd: Vec<String> = p
                .cmd()
                .iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            let up = p
                .parent()
                .and_then(|q| sy.process(q))
                .and_then(|q| known.get(&(q.pid().as_u32(), q.start_time())))
                .map(|k| &k.owner);
            let owner = cat.owner(&name, &cmd, &probe::origin(id.0), up);
            // Le même objet pour tous les processus d'une application.
            let owner = known
                .values()
                .find(|k| k.owner.key == owner.key)
                .map_or(owner, |k| k.owner.clone());
            known.insert(
                id,
                Known {
                    name: name.as_ref().into(),
                    cmd: cmd.join(" ").into(),
                    owner,
                },
            );
        }
        let procs: Vec<Proc> = order
            .iter()
            .filter_map(|p| {
                let (d, pid) = (p.disk_usage(), p.pid().as_u32());
                let k = known.get(&(pid, p.start_time()))?;
                Some(Proc {
                    pid,
                    ppid: p.parent().map_or(0, |p| p.as_u32()),
                    start: p.start_time(),
                    name: k.name.clone(),
                    cmd: k.cmd.clone(),
                    owner: k.owner.clone(),
                    cpu: p.cpu_usage() / cpus,
                    mem: p.memory(),
                    shared: if p.memory() > 0 {
                        probe::shared(pid).min(p.memory())
                    } else {
                        0
                    },
                    disk: rate(d.read_bytes + d.written_bytes) as u64,
                    gpu: g
                        .as_ref()
                        .and_then(|g| g.per.get(&pid))
                        .copied()
                        .unwrap_or(0.0),
                    paused: p.status() == ProcessStatus::Stop,
                })
            })
            .collect();
        if known.len() > procs.len() + 64 {
            let live: HashSet<(u32, u64)> = procs.iter().map(|p| (p.pid, p.start)).collect();
            known.retain(|k, _| live.contains(k))
        }

        let mut links: Vec<Link> = nets
            .iter()
            .filter(|(k, _)| !k.to_string_lossy().starts_with("lo"))
            .map(|(k, d)| {
                let name = k.to_string_lossy().into_owned();
                Link {
                    real: probe::real_net(&name),
                    ip: d
                        .ip_networks()
                        .iter()
                        .find(|i| i.addr.is_ipv4())
                        .map_or(String::new(), |i| i.addr.to_string()),
                    down: rate(d.received()),
                    up: rate(d.transmitted()),
                    total: (d.total_received(), d.total_transmitted()),
                    name,
                }
            })
            .collect();
        // Sans vraie carte visible (machine virtuelle), tout compte.
        if !links.iter().any(|l| l.real) {
            links.iter_mut().for_each(|l| l.real = true)
        }
        links.sort_by(|a, b| b.real.cmp(&a.real).then(b.total.0.cmp(&a.total.0)));
        // Un volume monté plusieurs fois ne compte qu'une fois, sous son chemin le plus court.
        let mut ds: Vec<&Disk> = disks.iter().flat_map(|d| d.iter()).collect();
        ds.sort_by_key(|d| d.mount_point().as_os_str().len());
        let mut seen = HashSet::new();
        let vols: Vec<Volume> = ds
            .into_iter()
            .filter(|d| d.total_space() > 0 && (cfg!(windows) || seen.insert(d.name().to_owned())))
            .map(|d| {
                let u = d.usage();
                Volume {
                    mount: d.mount_point().to_string_lossy().into_owned(),
                    fs: d.file_system().to_string_lossy().into_owned(),
                    used: d.total_space().saturating_sub(d.available_space()),
                    total: d.total_space(),
                    read: rate(u.read_bytes),
                    write: rate(u.written_bytes),
                }
            })
            .collect();

        let by = sums(procs.iter().filter(|p| !kernel(p)));
        let now = Instant::now();
        let s = Sample {
            t: now,
            at: chrono::Local::now(),
            cpu: sy.global_cpu_usage() / 100.0,
            ram: sy.used_memory() as f32 / sy.total_memory().max(1) as f32,
            gpu: g.as_ref().map_or(0.0, |g| g.busy),
            read: vols.iter().map(|v| v.read).sum(),
            write: vols.iter().map(|v| v.write).sum(),
            down: links.iter().filter(|l| l.real).map(|l| l.down).sum(),
            up: links.iter().filter(|l| l.real).map(|l| l.up).sum(),
            top: [
                top(&by, |s| s.cpu),
                top(&by, |s| s.mem() as f32),
                top(&by, |s| s.gpu),
                top(&by, |s| s.disk as f32),
            ],
        };
        let press = probe::pressure();
        {
            let mut g2 = l.lock().unwrap_or_else(|e| e.into_inner());
            // La toute première lecture ne connaît pas encore les pourcentages.
            if !first {
                g2.hist.push_back(s);
                while g2
                    .hist
                    .front()
                    .is_some_and(|s| now.duration_since(s.t).as_secs_f32() > KEEP)
                {
                    g2.hist.pop_front();
                }
                g2.busy
                    .retain(|k, _| by.get(k).is_some_and(|x| x.1.cpu * cpus > 80.0));
                for (k, x) in &by {
                    if x.1.cpu * cpus > 90.0 {
                        g2.busy.entry(k.clone()).or_insert(now);
                    }
                }
            }
            if !tap.hold.load(Relaxed) {
                g2.procs = procs;
                g2.seq += 1
            }
            g2.cores = sy.cpus().iter().map(|c| c.usage() / 100.0).collect();
            (g2.used, g2.total, g2.free, g2.swap) = (
                sy.used_memory(),
                sy.total_memory(),
                sy.free_memory(),
                (sy.used_swap(), sy.total_swap()),
            );
            (g2.gpu, g2.vols, g2.links, g2.temp, g2.press, g2.physical) =
                (g, vols, links, temp, press, physical);
            (g2.up_time, g2.load) = (
                System::uptime().unwrap_or(0),
                System::load_average().map_or(0.0, |l| l.one),
            );
            g2.mhz = sy.cpus().iter().map(|c| c.frequency()).max().unwrap_or(0);
            if first {
                g2.brand = sy
                    .cpus()
                    .first()
                    .map(|c| c.brand().trim().to_owned())
                    .unwrap_or_default();
                g2.zram = probe::zram()
            }
        }
        c.request_repaint();
        // Fenêtre cachée : l'historique continue, cinq fois moins souvent.
        std::thread::park_timeout(Duration::from_millis(if first {
            250
        } else if tap.hidden() {
            5000
        } else {
            1000
        }));
        n = n.wrapping_add(1);
    }
}

/// Le texte cherché se trouve-t-il dans ce processus ?
pub fn matches(p: &Proc, q: &str) -> bool {
    q.is_empty()
        || fold(&p.name).contains(q)
        || fold(&p.owner.name).contains(q)
        || fold(&p.cmd).contains(q)
        || p.pid.to_string() == q
}

/// Un bureau d'exemple, pour les captures et les tests.
pub fn demo(l: &mut Live) {
    const GO: u64 = 1 << 30;
    let own = |key: &str, name: &str, icon: &str, class| {
        Arc::new(Owner {
            key: key.into(),
            name: name.into(),
            icon: icon.into(),
            class,
        })
    };
    let list = [
        (
            own("app:firefox", "Firefox", "firefox", Class::App),
            "firefox",
            11,
            6.4,
            2 * GO,
            0.06,
            900_000,
        ),
        (
            own("app:code", "Visual Studio Code", "vscode", Class::App),
            "code",
            9,
            3.1,
            GO + GO / 2,
            0.02,
            120_000,
        ),
        (
            own("jeu:1", "Hollow Knight", "steam_icon_367520", Class::App),
            "hollow_knight",
            3,
            12.6,
            3 * GO,
            0.58,
            0,
        ),
        (
            own(
                "app:org.kde.konsole",
                "Konsole",
                "utilities-terminal",
                Class::App,
            ),
            "konsole",
            4,
            0.3,
            GO / 6,
            0.0,
            0,
        ),
        (
            own(
                "app:org.kde.dolphin",
                "Dolphin",
                "system-file-manager",
                Class::App,
            ),
            "dolphin",
            1,
            0.0,
            GO / 5,
            0.0,
            0,
        ),
        (
            own("app:spotify", "Spotify", "spotify", Class::App),
            "spotify",
            5,
            0.8,
            GO / 2,
            0.01,
            0,
        ),
        (
            own("fond:kwin_wayland", "kwin_wayland", "", Class::System),
            "kwin_wayland",
            1,
            1.4,
            GO / 4,
            0.05,
            0,
        ),
        (
            own("fond:plasmashell", "plasmashell", "", Class::System),
            "plasmashell",
            1,
            0.6,
            GO / 3,
            0.01,
            0,
        ),
        (
            own("fond:baloo_file", "baloo_file", "", Class::Back),
            "baloo_file",
            1,
            0.9,
            GO / 8,
            0.0,
            14_000_000,
        ),
        (
            own("fond:pipewire", "pipewire", "", Class::System),
            "pipewire",
            2,
            0.2,
            GO / 60,
            0.0,
            0,
        ),
        (
            own("fond:kded6", "kded6", "", Class::Back),
            "kded6",
            1,
            0.0,
            GO / 30,
            0.0,
            0,
        ),
        (
            own("fond:ssh-agent", "ssh-agent", "", Class::Back),
            "ssh-agent",
            1,
            0.0,
            GO / 200,
            0.0,
            0,
        ),
        (
            own("fond:sddm", "sddm", "", Class::System),
            "sddm",
            1,
            0.0,
            GO / 90,
            0.0,
            0,
        ),
    ];
    let start = chrono::Local::now().timestamp() as u64 - 7980;
    for (i, (o, name, n, cpu, mem, gpu, disk)) in list.iter().enumerate() {
        for j in 0..*n {
            let k = if j == 0 { 0.5 } else { 0.5 / (*n as f32 - 1.0) }
                * if *n == 1 { 2.0 } else { 1.0 };
            let pid = 1000 + i as u32 * 100 + j;
            l.procs.push(Proc {
                pid,
                ppid: if j == 0 { 1 } else { pid - j },
                start,
                name: (*name).into(),
                cmd: format!(
                    "/usr/bin/{name}{}",
                    if j == 0 {
                        String::new()
                    } else {
                        format!(" --partie {j}")
                    }
                )
                .into(),
                owner: o.clone(),
                cpu: cpu * k,
                mem: (*mem as f32 * k) as u64,
                shared: 0,
                disk: (*disk as f32 * k) as u64,
                gpu: gpu * k,
                paused: *name == "dolphin",
            });
        }
    }
    let by = sums(l.procs.iter());
    let now = Instant::now();
    for i in (0..60).rev() {
        let f = i as f32;
        let Some(t) = now.checked_sub(Duration::from_secs(i)) else {
            continue;
        };
        l.hist.push_back(Sample {
            t,
            at: chrono::Local::now() - chrono::Duration::seconds(i as i64),
            cpu: 0.27 + 0.09 * (f * 0.35).sin() + 0.05 * (f * 1.7).cos(),
            ram: 0.46 + 0.02 * (f * 0.1).sin(),
            gpu: 0.7 + 0.08 * (f * 0.5).sin(),
            read: 9e6 * (1.0 + (f * 0.4).sin()),
            write: 3e6 * (1.0 + (f * 0.9).cos()),
            down: 2.4e6 * (1.0 + (f * 0.5).sin()),
            up: 3e5 * (1.0 + (f * 0.8).cos()),
            top: [
                top(&by, |s| s.cpu),
                top(&by, |s| s.mem() as f32),
                top(&by, |s| s.gpu),
                top(&by, |s| s.disk as f32),
            ],
        });
    }
    l.cores = (0..16)
        .map(|i| 0.15 + 0.6 * ((i * 7 % 11) as f32 / 11.0))
        .collect();
    (l.seq, l.used, l.total, l.free, l.swap, l.zram) =
        (1, 15 * GO, 32 * GO, 4 * GO, (GO, 16 * GO), true);
    (l.up_time, l.brand, l.mhz, l.physical, l.load, l.temp) = (
        18_360,
        "AMD Ryzen 7 5800X 8-Core Processor".into(),
        4650,
        8,
        3.2,
        Some(61.0),
    );
    l.gpu = Some(GpuUse {
        busy: 0.71,
        mem: 5 * GO,
        total: 12 * GO,
        temp: Some(66.0),
        per: HashMap::new(),
    });
    l.press = Some([0.02, 0.0, 0.03]);
    l.vols = vec![
        Volume {
            mount: "/".into(),
            fs: "btrfs".into(),
            used: 312 * GO,
            total: 931 * GO,
            read: 9e6,
            write: 3e6,
        },
        Volume {
            mount: "/mnt/jeux".into(),
            fs: "ext4".into(),
            used: 1500 * GO,
            total: 1863 * GO,
            read: 0.0,
            write: 0.0,
        },
    ];
    l.links = vec![
        Link {
            name: "enp5s0".into(),
            ip: "192.168.1.20".into(),
            down: 2.4e6,
            up: 3e5,
            total: (9 * GO, GO),
            real: true,
        },
        Link {
            name: "wlan0".into(),
            real: true,
            ..Default::default()
        },
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Ce que la barre demande arrive au Moniteur, une seule fois.
    #[test]
    fn page_demandee_par_la_barre() {
        for (k, _) in Kind::ALL {
            assert_eq!(Page::parse(&Page::One(k).arg()), Some(Page::One(k)))
        }
        assert_eq!(Page::parse("firefox"), None);
        Page::One(Kind::Ram).leave();
        assert_eq!(Page::take(), Some(Page::One(Kind::Ram)));
        assert_eq!(Page::take(), None);
        Page::All.leave();
        assert_eq!(Page::take(), Some(Page::All));
    }
    fn app(id: &str, name: &str, exec: &str) -> App {
        App {
            id: id.into(),
            name: name.into(),
            hint: String::new(),
            exec: exec.into(),
            icon: id.into(),
            class: String::new(),
            terminal: false,
            acts: vec![],
        }
    }
    fn cat() -> Catalog {
        Catalog::new(&[
            app("libreoffice-writer", "Writer", "libreoffice --writer %U"),
            app("libreoffice", "LibreOffice", "libreoffice %U"),
            app("firefox", "Firefox", "/usr/lib/firefox/firefox %u"),
            app(
                "google-chrome",
                "Chrome",
                "/usr/bin/google-chrome-stable %U",
            ),
            app("org.kde.konsole", "Konsole", "konsole"),
            app(
                "org.videolan.VLC",
                "VLC",
                "/usr/bin/flatpak run --command=vlc org.videolan.VLC",
            ),
            app("net.lutris.Lutris", "Lutris", "env X=1 lutris %U"),
            app("Portal 2", "Portal 2", "steam steam://rungameid/620"),
            app("steam", "Steam", "/usr/bin/steam %U"),
            app("lucarne", "Lucarne", "lucarne"),
        ])
    }
    fn who(
        c: &Catalog,
        name: &str,
        cmd: &str,
        unit: &str,
        tag: &str,
        parent: Option<&Arc<Owner>>,
    ) -> Arc<Owner> {
        let o = |s: &str| (!s.is_empty()).then(|| s.to_owned());
        c.owner(
            name,
            &cmd.split(' ').map(String::from).collect::<Vec<_>>(),
            &probe::Origin {
                unit: o(unit),
                tag: o(tag),
                mine: true,
            },
            parent,
        )
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn application_derriere_un_processus() {
        let c = cat();
        let n = |name: &str, cmd: &str, unit: &str, tag: &str| {
            who(&c, name, cmd, unit, tag, None).name.clone()
        };
        assert_eq!(
            n(
                "Isolated Web Co",
                "/usr/lib/firefox/firefox -contentproc 3",
                "",
                ""
            ),
            "Firefox"
        );
        assert_eq!(
            n("libreoffice", "/usr/bin/libreoffice", "", ""),
            "LibreOffice"
        );
        assert_eq!(n("lutris", "python3 /usr/bin/lutris", "", ""), "Lutris");
        assert_eq!(
            n(
                "vlc",
                "/app/bin/vlc film.mkv",
                "flatpak-org.videolan.VLC",
                ""
            ),
            "VLC"
        );
        // Lancé depuis Lucarne : ni son nom, ni celui de la barre, mais celui de l'application.
        assert_eq!(
            n(
                "chrome",
                "/opt/google/chrome/chrome",
                "lucarne",
                "google-chrome"
            ),
            "Chrome"
        );
        assert_eq!(
            n("chrome", "/opt/google/chrome/chrome", "google-chrome", ""),
            "Chrome"
        );
        let bar = who(&c, "lucarne", "/usr/bin/lucarne", "", "", None);
        assert_eq!(
            who(&c, "outil", "outil", "lucarne", "", Some(&bar))
                .key
                .as_ref(),
            "fond:outil"
        );
        // Ce qui tourne dans un terminal compte pour ce terminal, sauf une application reconnue.
        let term = who(&c, "konsole", "konsole", "", "", None);
        assert_eq!(
            who(
                &c,
                "cargo",
                "cargo build",
                "org.kde.konsole",
                "",
                Some(&term)
            )
            .name,
            "Konsole"
        );
        assert_eq!(
            who(&c, "firefox", "firefox", "org.kde.konsole", "", Some(&term)).name,
            "Firefox"
        );
        // Un jeu n'est pas Steam, et ce qu'il lance reste à lui.
        let steam = who(&c, "steam", "/usr/bin/steam", "steam", "", None);
        assert_eq!(
            who(
                &c,
                "reaper",
                "reaper SteamLaunch AppId=620 -- x",
                "steam",
                "",
                Some(&steam)
            )
            .name,
            "Portal 2"
        );
        let jeu = who(
            &c,
            "reaper",
            "reaper SteamLaunch AppId=9 -- /s/steamapps/common/SteamLinuxRuntime_sniper/run -- /s/steamapps/common/Celeste/Celeste",
            "steam",
            "",
            Some(&steam),
        );
        assert_eq!((jeu.name.as_str(), jeu.key.as_ref()), ("Celeste", "jeu:9"));
        assert_eq!(
            who(&c, "Celeste.bin", "./Celeste.bin", "steam", "", Some(&jeu)).name,
            "Celeste"
        );
        assert_eq!(who(&c, "bash", "bash", "", "", None).class, Class::Back);
    }
    #[test]
    fn memoire_partagee_une_seule_fois() {
        let mut s = Sum::default();
        for m in [500, 300, 300] {
            s.add(&Proc {
                mem: m,
                shared: 200,
                ..Default::default()
            })
        }
        assert_eq!((s.mem(), s.count), (300 + 100 + 100 + 200, 3));
    }
    #[test]
    fn verdicts() {
        let mut l = Live::default();
        assert_eq!(verdict(&l).level, 0);
        demo(&mut l);
        assert_eq!(verdict(&l).level, 0, "{:?}", verdict(&l));
        l.hist.back_mut().unwrap().ram = 0.95;
        let v = verdict(&l);
        assert!(
            v.level == 2 && v.kind == Some(Kind::Ram) && v.text.contains("Hollow Knight"),
            "{v:?}"
        );
        l.hist.back_mut().unwrap().ram = 0.4;
        l.vols[0].used = l.vols[0].total - (2 << 30);
        assert!(verdict(&l).text.contains("presque plein"));
        l.vols.clear();
        if let Some(t) = Instant::now().checked_sub(Duration::from_secs(200)) {
            l.busy.insert("fond:baloo_file".into(), t);
            assert!(verdict(&l).text.contains("sans arrêt depuis 3 min"))
        }
        l.hist.iter_mut().for_each(|s| s.cpu = 0.97);
        assert!(verdict(&l).text.starts_with("Le processeur est à fond"));
    }
    #[test]
    fn durees() {
        assert_eq!(
            [span(5), span(200), span(7500), span(400_000)],
            ["5 s", "3 min", "2 h 05", "4 jours"]
        )
    }
}
