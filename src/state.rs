//! État partagé entre les services (threads) et l'interface.
use crate::{index::Index, theme::Seed, ui::{Motion, Pace}};
use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Instant,
};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    pub theme: String, // auto | sombre | clair
    pub palette: String, // fond (couleurs du fond d'écran) ou un des thèmes de theme::PALETTES
    pub accent: String, // auto | teinte en degrés
    pub opacity: f32,
    pub bottom: bool,
    pub mode: String, // esquive | cachee | fixe
    pub delay: f32,   // secondes au bord avant l'apparition
    pub peek: bool,   // la pilule surgit pour une alerte quand la barre est cachée
    pub show_apps: bool,
    pub show_date: bool,
    pub hub_hover: bool,
    pub hide_taskbar: bool,
    pub city: String,
    pub weather: bool,
    pub lyrics: bool,
    pub updates: bool,      // cherche une nouvelle version une fois par jour (Windows)
    pub clipboard: bool,
    pub notifications: bool,
    pub labels: bool,       // un bouton titré par fenêtre
    pub split: bool,        // encoche en haut, barre des tâches en bas
    pub pill_mode: String,  // esquive | cachee | fixe : l'encoche, quand elle est séparée
    pub info: String,       // auto (l'encoche, ou le haut avec deux barres) | encoche | barre | haut : où lire processeur, mémoire, disque…
    pub status: String,     // barre | haut | encoche : où vivent réseau, son, notifications…
    pub buttons: Vec<String>, // lesquels
    pub pill_status: bool,  // réseau et son aussi dans l'encoche fermée
    pub desks_auto: bool,   // un bureau vide toujours prêt, les vides de trop retirés
    pub frost: bool,        // verre au lieu d'un fond uni
    pub liquid: bool,       // verre liquide : le fond d'écran dévié sur les bords ; sinon, simplement dépoli
    pub tint: f32,          // densité du verre, 0 à 1
    pub solid: bool,        // barre pleine au lieu d'îlots
    pub center: bool,       // icônes au centre (dispositions séparées)
    pub thick: bool,        // grandes icônes en bas
    pub layout_seen: bool,
    pub auto_hide: bool,    // la barre du système a été rangée par le choix d'une disposition
    pub edge: String,       // malin | large | jamais : où le bord appelle la barre
    pub zoom: f32,          // taille de toute l'interface
    pub motion: String,     // auto | vives | calmes | aucune ; auto suit le système
    pub pace: f32,          // vitesse des animations
    pub live: bool,         // micro et caméra en service signalés dans la pilule
    pub gauges: bool,       // courbe et anneaux à côté des mesures
    pub guide_seen: bool,
    pub tried: String,      // lettres du guide déjà essayées
    pub screens: bool,      // une barre sur chaque écran (Linux)
    pub notch: bool,        // pilule en forme d'encoche
    pub tray: bool,         // icônes de notification
    pub app_menu: bool,     // nom et menus de l'application active dans la barre
    pub previews: bool,     // miniatures au survol
    pub middle_close: bool, // clic du milieu : ferme au lieu de rouvrir
    pub files_preview: bool,
    pub files_sizes: bool,
    pub files_grid: bool,
    pub files_hidden: bool,
    pub files_sort: String, // nom | date | taille, précédé de « - » à l'envers
    pub files_favs: Vec<PathBuf>,
    pub files_default: bool, // Lucarne ouvre les dossiers à la place de l'explorateur du bureau (Linux)
    pub files_asked: bool,   // la question a déjà été posée
    pub widgets: Vec<String>,
    pub mine: Option<serde_json::Map<String, serde_json::Value>>, // la barre d'avant une barre toute prête
    pub pinned: Vec<String>,
    pub roots: Vec<PathBuf>,
}
impl Config {
    /// La barre des tâches est-elle en bas ? Et la pilule ?
    pub fn low_main(&self) -> bool { self.bottom || self.split }
    pub fn low_pill(&self) -> bool { self.bottom && !self.split }
    /// Les boutons ont quitté la barre des tâches pour le coin haut droit.
    pub fn status_top(&self) -> bool { self.split && self.status == "haut" }
    /// Aucun bouton sur les barres : ils ne vivent que dans l'encoche.
    pub fn status_in_pill(&self) -> bool { self.status == "encoche" }
    /// Les mesures du PC vivent dans l'encoche : la barre ne garde que les applications et l'état.
    pub fn info_in_pill(&self) -> bool { match self.info.as_str() { "encoche" => true, "barre" | "haut" => false, _ => !self.status_top() } }
    pub fn info_top(&self) -> bool { self.split && match self.info.as_str() { "haut" => true, "auto" => self.status_top(), _ => false } }
    /// L'îlot de gauche est en haut : les mesures, ou seulement le nom de l'application, qui y va toujours comme sur Mac.
    pub fn side_top(&self) -> bool { self.info_top() || (self.split && self.app_menu && self.info_in_pill()) }
    /// La barre pleine passe sous l'encoche : celle-ci s'y fond au lieu d'y dessiner un deuxième fond.
    pub fn fused(&self) -> bool { self.solid && (!self.split || self.status_top() || self.side_top()) }
    /// Côté de chaque îlot : 0 applications, 1 mesures, 2 boutons, 4 pilule. Vrai : en bas.
    pub fn low(&self, i: usize) -> bool { match i { 1 => self.low_main() && !self.side_top(), 2 => self.low_main() && !self.status_top(), 4 => self.low_pill(), _ => self.low_main() } }
    /// Hauteur des îlots de la barre, et de la bande qu'elle occupe.
    pub fn bar_h(&self) -> f32 { if self.split && self.thick { 48.0 } else { 36.0 } }
    pub fn band(&self, low: bool) -> f32 { if low == self.low_main() { self.bar_h() + 12.0 } else { crate::shell::BAR } }
    pub fn layout(&self) -> usize { if self.status_top() { 3 } else if self.split { 1 } else if self.bottom { 2 } else { 0 } }
    /// 0 : tout en haut ; 1 : encoche et barre séparées ; 2 : tout en bas ; 3 : deux barres, l'état en haut et
    /// les applications en bas. En bas, celle du système laisse la place.
    pub fn set_layout(&mut self, i: usize) {
        if i == self.layout() { return }
        (self.split, self.bottom) = (i == 1 || i == 3, i == 2);
        // Les mesures suivent la disposition choisie ; les boutons rangés dans l'encoche y restent, sauf en deux barres.
        // Un choix fait à la main reste, tant qu'il a un sens dans la nouvelle disposition.
        if i == 3 || (self.info == "haut" && i != 1) { self.info = "auto".into() }
        if i == 3 { self.status = "haut".into() } else if self.status == "haut" { self.status = "barre".into() }
        if i > 0 && !self.hide_taskbar { (self.hide_taskbar, self.auto_hide) = (true, true) }
        if i == 0 && self.auto_hide { (self.hide_taskbar, self.auto_hide) = (false, false) }
    }
    /// Allure des animations. `still` : le système demande de les couper.
    pub fn pace(&self, still: bool) -> Pace {
        let kind = match self.motion.as_str() { "vives" => Motion::Lively, "calmes" => Motion::Calm, "aucune" => Motion::Off, _ if still => Motion::Off, _ => Motion::Lively };
        Pace { kind, speed: if self.pace.is_finite() { self.pace.clamp(0.5, 2.0) } else { 1.0 } }
    }
    /// Barres toutes prêtes : 0 rien à l'écran, 1 l'essentiel, 2 à la façon du Mac, 3 tout sous les yeux. Goûts et données
    /// (thème, taille, applications épinglées, mesures suivies…) n'y changent jamais.
    pub fn preset(&mut self, i: usize) {
        let words = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        self.set_layout([1, 1, 3, 3][i]);
        (self.info, self.status) = (if i == 2 { "encoche" } else { "auto" }.into(), ["barre", "encoche", "haut", "haut"][i].into());
        (self.mode, self.pill_mode) = if i == 0 { ("cachee".into(), "cachee".into()) } else { ("esquive".into(), "esquive".into()) };
        self.buttons = match i { 0 => words(&["son", "batterie"]), 3 => words(&["reseau", "bluetooth", "son", "batterie", "notifs"]), _ => words(&MINIMAL) };
        (self.notch, self.center, self.solid, self.labels, self.show_apps, self.pill_status) = (true, true, false, false, true, true);
        (self.thick, self.tray, self.app_menu) = (i > 0, i != 1, i == 2);
    }
    pub fn is_preset(&self, i: usize) -> bool { let mut c = self.clone(); c.preset(i); c == *self }
    /// Choisit une barre toute prête. Celle que l'utilisateur s'était faite est gardée, pour y revenir.
    pub fn choose(&mut self, i: usize) {
        if !(0..4).any(|i| self.is_preset(i)) && let Ok(serde_json::Value::Object(mut m)) = serde_json::to_value(&*self) {
            m.retain(|k, _| BAR.contains(&k.as_str()));
            self.mine = Some(m);
        }
        self.preset(i);
    }
    /// Revient à la barre que l'utilisateur s'était faite, sans toucher au reste.
    pub fn back(&mut self) {
        let Some(m) = self.mine.clone() else { return };
        if let Ok(serde_json::Value::Object(mut all)) = serde_json::to_value(&*self) {
            all.extend(m);
            if let Ok(c) = serde_json::from_value(serde_json::Value::Object(all)) { *self = c }
        }
    }
    /// Le moins de travail possible pour l'ordinateur : ni flou, ni mouvement, ni miniature.
    pub fn frugal(&self) -> bool { !self.frost && self.motion == "aucune" && !self.previews && !self.gauges && !self.files_sizes }
    pub fn set_frugal(&mut self, on: bool) { (self.frost, self.motion, self.previews, self.gauges, self.files_sizes) = (!on, if on { "aucune" } else { "auto" }.into(), !on, !on, !on) }
    pub fn zoom(&self) -> f32 { if self.zoom.is_finite() { self.zoom.clamp(0.8, 2.0) } else { 1.0 } }
}
/// Tout ce qu'une barre toute prête peut changer.
const BAR: [&str; 18] = ["split", "bottom", "info", "status", "hide_taskbar", "auto_hide", "mode", "pill_mode", "buttons", "notch", "center", "solid", "labels", "show_apps", "pill_status", "thick", "tray", "app_menu"];
/// Mesures et rappels qu'une barre peut montrer.
pub const WIDGETS: [(&str, &str); 10] = [("cpu", "Processeur"), ("ram", "Mémoire"), ("net", "Réception"), ("up", "Envoi"), ("temp", "Température"), ("disk", "Disque libre"), ("weather", "Météo"), ("todo", "À faire"), ("event", "Prochain rendez-vous"), ("uptime", "Durée d'allumage")];
/// Boutons gardés par défaut, et tous ceux qu'on peut ajouter.
pub const MINIMAL: [&str; 4] = ["reseau", "son", "batterie", "notifs"];
pub const BUTTONS: [(&str, &str); 7] = [("reseau", "Réseau"), ("bluetooth", "Bluetooth"), ("son", "Son"), ("batterie", "Batterie"), ("notifs", "Notifications"), ("guide", "Guide"), ("reglages", "Réglages")];
impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "auto".into(),
            palette: "fond".into(),
            accent: "auto".into(),
            opacity: 1.0,
            bottom: false,
            mode: "esquive".into(),
            delay: 0.12,
            peek: true,
            show_apps: true,
            show_date: true,
            hub_hover: true,
            hide_taskbar: false,
            city: String::new(),
            weather: false,
            lyrics: false,
            updates: true,
            clipboard: true,
            notifications: true,
            labels: false,
            split: false,
            pill_mode: "esquive".into(),
            info: "auto".into(),
            status: "barre".into(),
            buttons: MINIMAL.map(String::from).to_vec(),
            pill_status: true,
            desks_auto: false,
            frost: true,
            liquid: true,
            tint: 0.45,
            solid: false,
            center: true,
            thick: true,
            layout_seen: false,
            auto_hide: false,
            edge: "malin".into(),
            zoom: 1.2,
            screens: true,
            motion: "auto".into(),
            pace: 1.0,
            live: true,
            gauges: true,
            guide_seen: false,
            tried: String::new(),
            notch: false,
            tray: true,
            app_menu: false,
            previews: true,
            middle_close: true,
            files_preview: false,
            files_sizes: true,
            files_grid: false,
            files_hidden: false,
            files_sort: "nom".into(),
            files_favs: vec![],
            files_default: false,
            files_asked: false,
            widgets: ["cpu", "ram", "net"].map(String::from).to_vec(),
            mine: None,
            pinned: vec![],
            roots: vec![],
        }
    }
}
impl Config {
    pub fn roots(&self) -> Vec<PathBuf> {
        if self.roots.is_empty() { dirs::home_dir().into_iter().collect() } else { self.roots.clone() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Todo {
    pub text: String,
    pub done: bool,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub title: String,
    pub at: DateTime<Local>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<DateTime<Local>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
    #[serde(skip)]
    pub hue: Option<u16>, // teinte de l'agenda en ligne d'où il vient ; rien : écrit dans Lucarne
}
impl Event {
    /// Premier et dernier jour. Une fin à minuit pile ne déborde pas sur le lendemain.
    pub fn span(&self) -> (NaiveDate, NaiveDate) {
        let a = self.at.date_naive();
        (a, self.end.map_or(a, |e| (e - chrono::Duration::seconds(1)).date_naive()).max(a))
    }
    pub fn on(&self, d: NaiveDate) -> bool { let (a, b) = self.span(); a <= d && d <= b }
    /// Encore d'actualité : pas fini, ou commencé depuis moins de cinq minutes.
    pub fn ahead(&self, now: DateTime<Local>) -> bool { self.end.is_some_and(|e| e > now) || self.at > now - chrono::Duration::minutes(5) }
    /// Heure de début, vue d'un jour donné.
    pub fn hour(&self, d: NaiveDate) -> String { if self.all_day { "journée".into() } else if self.at.date_naive() < d { "suite".into() } else { self.at.format("%H:%M").to_string() } }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Timer {
    pub end: DateTime<Local>,
    pub total: u64,
    pub focus: bool,
}

/// Données personnelles persistées (locales, jamais envoyées).
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Store {
    pub todos: Vec<Todo>,
    pub events: Vec<Event>,
    pub stash: Vec<PathBuf>,
    pub timer: Option<Timer>,
    pub usage: HashMap<String, u32>,
    pub favs: Vec<String>,                // éléments en tête de la recherche vide : « app:… », « file:… »
    pub aliases: HashMap<String, String>, // mot tapé -> élément
    pub picks: HashMap<String, String>,   // début de frappe -> dernier élément choisi
    pub links: Vec<crate::launch::Link>,
    pub texts: Vec<crate::launch::Snip>,
    pub known: Vec<String>, // possibilités de la recherche déjà essayées
    pub no_tips: bool,      // ne plus rien proposer d'essayer
    pub opens: u32,         // ouvertures de la recherche, pour varier les propositions
    pub engine: String,                   // mot-clé du lien qui cherche sur le web par défaut
}
impl Store {
    pub fn used(&mut self, key: &str) {
        *self.usage.entry(key.into()).or_default() += 1;
        if self.usage.len() > 2000 {
            self.usage.retain(|_, n| { *n /= 2; *n > 0 });
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Win {
    pub id: String,
    pub title: String,
    pub app: String, // identifiant d'application (Linux) ou chemin de l'exécutable (Windows)
    pub active: bool,
    pub pid: u32,
    pub top: bool, // recouvre la bande de la barre, en haut
    pub low: bool, // idem en bas
    pub urgent: bool, // demande l'attention
    pub desks: Vec<String>, // bureaux virtuels où elle se trouve ; vide : partout
    pub out: String, // écran où elle se trouve ; vide : inconnu
    pub bare: bool, // sans barre de titre : ses onglets ou boutons touchent le bord
    pub area: Option<[i32; 4]>, // sa place sur l'écran (gauche, haut, largeur, hauteur) ; rien si on ne la voit pas
}
impl Win {
    /// Logo à dessiner : celui de l'application, sinon celui que porte la fenêtre.
    pub fn icon_key(&self, app: Option<&App>) -> String { format!("icon:{}\u{1f}{}\u{1f}{}\u{1f}{}", app.map_or(&self.app, |a| &a.icon), self.id, self.pid, self.app) }
}
/// Icône de la zone de notification.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tray { pub id: String, pub name: String, pub icon: String, pub alert: bool, pub menu: String, pub only_menu: bool }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItem { pub id: i32, pub label: String, pub on: Option<bool>, pub enabled: bool, pub sep: bool, pub more: bool, pub sub: Vec<MenuItem> }
/// Ce qu'une application affiche sur son icône.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Badge { pub count: i64, pub progress: f32, pub show_count: bool, pub show_progress: bool, pub urgent: bool }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub len: f64,
    pub art: String, // URL ou chemin
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub vol: f32,
    pub muted: bool,
    pub mic_muted: bool,
    pub wifi: Option<bool>,
    pub net_name: String,
    pub bt: Option<bool>,
    pub bt_dev: Option<(String, Option<u8>)>,
    pub battery: Option<(f32, bool)>,
    pub brightness: Option<f32>,
    pub mic_by: Vec<String>, // applications qui écoutent le micro
    pub cam_by: Vec<String>, // et qui regardent par la caméra
    pub night: Option<Night>,
}
/// Couleurs chaudes du soir, telles que KWin les annonce. `next` : prochain changement, en secondes ; 0 : aucun.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Night { pub on: bool, pub paused: bool, pub day: bool, pub next: i64 }
/// Suivre le soleil, ou s'en tenir à une version. `Own` : ce qu'il y avait avant Lucarne.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pick { Auto, Light, Dark, #[default] Own }
/// Cycle jour et nuit du bureau. Couleurs chaudes : `Auto` le soir, `Dark` toujours, `Light` jamais.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cycle { pub sun: bool, pub theme: Pick, pub warm: Pick, pub heat: u32, pub wall: Option<Pick>, pub light: String, pub dark: String, pub changed: bool }
/// Une application qui joue du son.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    pub id: String,
    pub name: String,
    pub exe: String,
    pub pids: Vec<u32>, // le processus et ses parents : le son vient souvent d'un processus auxiliaire
    pub vol: f32,
    pub muted: bool,
    pub live: bool,
}
impl Stream {
    pub fn from(&self, w: &Win) -> bool {
        (w.pid != 0 && self.pids.contains(&w.pid)) || (!self.exe.is_empty() && self.exe.eq_ignore_ascii_case(&w.app))
    }
}
#[derive(Clone, Debug)]
pub struct Notif {
    pub app: String,
    pub title: String,
    pub body: String,
    pub at: DateTime<Local>,
    pub code: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub hint: String,
    pub exec: String,
    pub icon: String,
    pub class: String,
    pub terminal: bool,
    pub acts: Vec<(String, String)>, // actions propres à l'application : nom, commande
}
impl App {
    /// La même application, avec des fichiers à ouvrir.
    pub fn with_files(&self, f: &[PathBuf]) -> App {
        let mut a = self.clone();
        for f in f { a.exec += &format!(" \"{}\"", f.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%")) }
        a
    }
}
#[derive(Clone, Debug, Default)]
pub struct Weather {
    pub place: String,
    pub temp: f32,
    pub code: u32,
    pub day: bool,
    pub wind: f32,
    pub days: Vec<(String, u32, f32, f32)>,
}

#[derive(Default)]
pub struct Stats {
    pub cpu: VecDeque<f32>,
    pub ram: VecDeque<f32>,
    pub down: VecDeque<f32>,
    pub up: VecDeque<f32>,
    pub cores: Vec<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    pub disks: Vec<(String, u64, u64)>,
    pub temp: Option<f32>,
    pub top: Vec<(String, f32, u64)>,
    pub alert: Option<(&'static str, f32)>, // seulement quand il y a un vrai problème
    pub uptime: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Search,
    Switch,
    Clip,
    Hub,
    Quick,
    Calendar,
    Monitor,
    Close,
    Quit,
    Prefs,
    Sound,
    Music,
    Desks, Guide,
    Do(char), // lettre du guide
    App(usize), // n-ième icône de la barre
}
impl Cmd {
    pub const ALL: [(&'static str, Cmd); 14] = [
        ("search", Cmd::Search), ("switch", Cmd::Switch), ("clip", Cmd::Clip), ("hub", Cmd::Hub), ("quick", Cmd::Quick),
        ("calendar", Cmd::Calendar), ("monitor", Cmd::Monitor), ("close", Cmd::Close), ("quit", Cmd::Quit), ("prefs", Cmd::Prefs),
        ("sound", Cmd::Sound), ("music", Cmd::Music), ("guide", Cmd::Guide), ("desks", Cmd::Desks),
    ];
    pub fn parse(s: &str) -> Option<Cmd> {
        if let Some(c) = s.strip_prefix("do-").and_then(|c| c.chars().next()) { return Some(Cmd::Do(c.to_ascii_uppercase())) }
        if let Some(n) = s.strip_prefix("app").and_then(|n| n.parse().ok()).filter(|n| (1..=9).contains(n)) { return Some(Cmd::App(n)) }
        Self::ALL.iter().find(|(n, _)| *n == s).map(|(_, c)| c.clone())
    }
}

/// Actions exécutées hors du thread d'interface.
#[derive(Clone, Debug)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Action {
    Volume(f32),
    Mute,
    MicMute,
    Media(&'static str), // PlayPause | Next | Previous
    Seek(f64),           // secondes
    Awake(bool),         // ni veille ni verrouillage automatiques
    Quiet(bool),         // ne pas déranger
    Pick,                // pipette
    Wifi(bool),
    Bluetooth(bool),
    Brightness(f32),
    Focus(String),
    CloseWin(String),
    Minimize(String),
    StreamVolume(Vec<String>, f32),
    StreamMute(Vec<String>, bool),
    Output(String),
    Launch(Box<App>),
    Open(PathBuf),
    Reveal(PathBuf),
    Url(String),       // http(s) seulement, dans le navigateur
    Trash(PathBuf),
    Terminal(PathBuf), // dans ce dossier
    Save,              // écrit les données personnelles
    Tool(Vec<String>),
    Copy(String),
    Lock,
    Suspend,
    Screenshot,
    Tray(String, &'static str), // Activate | SecondaryActivate | ContextMenu
    TrayScroll(String, i32),
    TrayMenu(String, String),
    TrayPick(String, String, i32),
    Desktop(String),
    DeskNew,
    DeskDrop(String), // ses fenêtres passent sur le bureau voisin
    DeskGather,       // toutes les fenêtres ici, un seul bureau
    DeskMove(String, String), // fenêtre, bureau
    Fresh, // va sur un bureau vide
    Shots(Vec<String>),
    Kwin(&'static str),  // action de KWin
    Power(&'static str), // promptShutDown | promptReboot | promptLogout
    NightLight,
    SystemSettings(&'static str),
}

#[derive(Default)]
pub struct Data {
    pub cfg: Config,
    pub store: Store,
    pub feeds: Vec<crate::agendas::Feed>, // agendas en ligne
    pub feeds_rev: u64, // change avec la liste
    pub feeds_look: Option<Instant>, // dernière ouverture du calendrier
    pub feed_reads: HashMap<u64, crate::agendas::Read>,
    pub agenda: Arc<Vec<Event>>, // ce qu'ils contiennent, réuni et trié
    pub seed: Seed,
    pub wall: Option<Arc<crate::glass::Wall>>, // fond d'écran, pour le verre liquide
    pub prefers_dark: Option<bool>,
    pub cycle: Option<Cycle>,
    pub cycle_busy: bool,
    pub cycle_err: Option<String>,
    pub still: bool, // le système demande de couper les animations
    pub zen: bool, // tout est caché jusqu'à nouvel ordre
    pub screens: Vec<String>, // écrans qui portent une barre
    pub edge_hit: [Option<String>; 2], // écran où l'on pousse, haut, bas — KWin : on pousse contre le bord
    pub edge_held: [Option<String>; 2], // écran dont la souris touche encore ce bord — KWin
    pub edge_kwin: bool,           // KWin surveille le bord à notre place, sans prendre de clic
    pub edge: [bool; 2], // haut, bas : curseur collé au bord (Windows)
    pub windows: Vec<Win>,
    pub desktop: bool, // « Afficher le bureau » est actif : les fenêtres existent mais ne se voient plus
    pub tray: Vec<Tray>,
    pub app_menus: HashMap<String, (String, String)>, // fenêtre → où lire son menu
    pub menu: Option<(String, Vec<MenuItem>)>, // menu demandé, une fois reçu
    pub badges: HashMap<String, Badge>,
    pub desks: Vec<(String, String, bool)>, // identifiant, nom, en cours
    pub shots: HashMap<String, (u64, Arc<egui::ColorImage>)>,
    pub shooting: bool,
    pub app_keys: HashMap<usize, String>, // raccourci réellement obtenu pour chaque icône
    pub ask_menu: Option<String>, // icône sans action directe : ouvrir son menu
    pub media: Option<Media>,
    pub media_pos: (f64, Option<Instant>),
    pub lyrics: Arc<Vec<(f64, String)>>,
    pub lyric_state: u8, // 1 recherche, 2 introuvables, 3 pas de réponse
    pub guide_key: String,
    pub status: Status,
    pub streams: Vec<Stream>,
    pub outputs: Vec<(String, String, bool)>, // identifiant, nom, en cours
    pub stats: Stats,
    pub want: u8, // qui regarde les mesures : 0 personne, 1 la barre, 2 un panneau détaillé
    pub blur: bool, // le compositeur sait flouter ce qu'il y a derrière
    pub looks: HashMap<usize, (u8, bool)>, // la même chose, barre par barre
    pub want_net: bool, // panneau rapide ouvert
    pub weather: Option<Weather>,
    pub weather_err: Option<String>,
    pub notifs: Vec<Notif>,
    pub notif_seq: u64,
    pub clips: VecDeque<String>,
    pub own_copy: Option<String>,
    pub apps: Arc<Vec<App>>,
    pub index: Arc<Index>,
    pub index_at: Option<Instant>,
    pub known: Arc<HashMap<PathBuf, Option<bool>>>, // fichiers familiers : dossier ou non, None s'il a disparu
    pub cmds: Vec<Cmd>,
    pub drops: Vec<PathBuf>,
    pub drag_over: bool,
    pub drag_pos: Option<egui::Pos2>, // fichier survolant la barre
    pub drop_pos: Option<egui::Pos2>,
    pub awake: bool,
    pub quiet: bool,
    pub toast: Option<(String, Instant)>,
    pub squeezed: Vec<String>, // demandé dans les réglages, mais sans place à l'écran
    #[cfg_attr(not(windows), allow(dead_code))]
    pub update: crate::update::Update,
}

impl Data {
    /// Une barre dit ce qu'elle montre ; on mesure pour la plus curieuse.
    pub fn look(&mut self, id: usize, f: impl FnOnce(&mut (u8, bool))) {
        f(self.looks.entry(id).or_default());
        self.looks.retain(|_, l| *l != (0, false));
        self.want = self.looks.values().map(|l| l.0).max().unwrap_or(0);
        self.want_net = self.looks.values().any(|l| l.1);
    }
}

pub struct Shared {
    data: Mutex<Data>,
    pub wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
    pub tx: Mutex<Option<std::sync::mpsc::Sender<Action>>>,
    cv: std::sync::Condvar,
}
pub type S = Arc<Shared>;

impl Shared {
    pub fn new() -> S {
        let d = Data { cfg: load(&cfg_path()), store: load(&store_path()), feeds: crate::agendas::load_feeds(), prefers_dark: None, ..Default::default() };
        Arc::new(Shared { data: Mutex::new(d), wake: OnceLock::new(), tx: Mutex::new(None), cv: Default::default() })
    }
    pub fn demo() -> S {
        Arc::new(Shared { data: Mutex::new(Data::default()), wake: OnceLock::new(), tx: Mutex::new(None), cv: Default::default() })
    }
    pub fn get(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Tire du sommeil les services qui attendent un changement.
    pub fn poke(&self) { self.cv.notify_all() }
    /// Dort au plus `d`, ou jusqu'à ce que `until` soit vrai après un `poke`.
    pub fn pause(&self, d: std::time::Duration, until: impl Fn(&Data) -> bool) {
        let _ = self.cv.wait_timeout_while(self.get(), d, |x| !until(x));
    }
    pub fn wake(&self) {
        if let Some(w) = self.wake.get() {
            w();
        }
    }
    /// Modifie l'état, et ne réveille l'interface que si `f` signale un changement.
    pub fn update(&self, f: impl FnOnce(&mut Data) -> bool) {
        let changed = f(&mut self.get());
        if changed {
            self.wake();
        }
    }
    pub fn act(&self, a: Action) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(a);
        }
    }
    pub fn toast(&self, s: impl Into<String>) {
        let s = s.into();
        self.update(|d| { d.toast = Some((s, Instant::now())); true });
    }
    pub fn save_store(&self) {
        let s = self.get().store.clone();
        save(&store_path(), &s);
    }
}

fn cfg_path() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("lucarne/config.json")
}
fn store_path() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join("lucarne/store.json")
}
pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join("lucarne")
}
pub fn load<T: Default + serde::de::DeserializeOwned>(p: &Path) -> T {
    let Ok(b) = std::fs::read(p) else { return T::default() };
    serde_json::from_slice(&b).unwrap_or_else(|e| {
        // Ne jamais écraser en silence un fichier illisible.
        eprintln!("lucarne : {} illisible ({e}), copie gardée en .bak", p.display());
        let _ = std::fs::rename(p, p.with_extension("json.bak"));
        T::default()
    })
}
/// Écriture atomique : fichier temporaire puis renommage.
pub fn save<T: Serialize>(p: &Path, v: &T) {
    let Some(dir) = p.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let tmp = p.with_extension(format!("tmp{}", std::process::id()));
    let ok = serde_json::to_vec_pretty(v).ok().and_then(|b| std::fs::write(&tmp, b).ok()).and_then(|_| std::fs::rename(&tmp, p).ok());
    if ok.is_none() {
        eprintln!("lucarne : écriture impossible de {}", p.display());
    }
}
/// Comme `save`, pour ce que les autres comptes de l'ordinateur ne doivent pas lire.
pub fn save_private<T: Serialize>(p: &Path, v: &T) {
    // Créé d'abord vide et fermé aux autres : le secret n'est jamais lisible, même un instant.
    let tmp = p.with_extension(format!("tmp{}", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let _ = (p.parent().map(std::fs::create_dir_all), std::fs::remove_file(&tmp));
    if o.open(&tmp).is_ok() { save(p, v) } else { eprintln!("lucarne : écriture impossible de {}", p.display()) }
}
pub fn load_config() -> Config {
    load(&cfg_path())
}
pub fn save_config(c: &Config) {
    save(&cfg_path(), c);
}
pub fn config_mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(cfg_path()).ok()?.modified().ok()
}

/// Repère un code de connexion (4 à 8 chiffres) si le texte en parle.
pub fn find_code(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    if !["code", "otp", "vérification", "verification", "passcode", "2fa"].iter().any(|k| low.contains(k)) {
        return None;
    }
    let ch: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < ch.len() {
        if !ch[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let st = i;
        let mut digits = String::new();
        while i < ch.len() && (ch[i].is_ascii_digit() || ((ch[i] == ' ' || ch[i] == '-') && digits.len() == 3 && ch.get(i + 1).is_some_and(|c| c.is_ascii_digit()))) {
            if ch[i].is_ascii_digit() { digits.push(ch[i]) }
            i += 1;
        }
        let before = st.checked_sub(1).map(|j| ch[j]);
        let glued = before.is_some_and(|c| c.is_alphanumeric() || "+.,/€$".contains(c)) || ch.get(i).is_some_and(|c| c.is_alphabetic() || "€$%/".contains(*c));
        if (4..=8).contains(&digits.len()) && !glued {
            return Some(digits);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn barres_toutes_pretes() {
        let mut c = Config { pinned: vec!["a".into()], theme: "clair".into(), zoom: 1.4, city: "Lille".into(), ..Default::default() };
        c.widgets = vec!["temp".into()];
        for i in [0, 2, 3, 1, 2, 0] {
            c.preset(i);
            assert_eq!([0, 1, 2, 3].map(|j| c.is_preset(j)), [0, 1, 2, 3].map(|j| i == j));
            assert!(c.pinned == ["a"] && c.theme == "clair" && c.zoom == 1.4 && c.city == "Lille" && c.widgets == ["temp"]);
        }
        let before = c.clone();
        c.set_frugal(true);
        assert!(c.frugal() && c.is_preset(0));
        c.set_frugal(false);
        assert!(c == before);
    }
    /// Un essai ne coûte rien : la barre qu'on s'était faite revient entière, les goûts changés entre-temps restent.
    #[test]
    fn retour_a_sa_barre() {
        let mut c = Config::default();
        c.choose(2);
        (c.solid, c.thick, c.buttons) = (true, false, vec!["son".into()]);
        let perso = c.clone();
        c.choose(0);
        c.choose(3);
        c.theme = "clair".into();
        c = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        c.back();
        assert!(c.solid && !c.thick && c.app_menu && c.buttons == ["son"] && c.theme == "clair");
        (c.theme, c.mine) = (perso.theme.clone(), perso.mine.clone());
        assert!(c == perso);
        // Tout ce qu'une barre toute prête modifie est bien gardé.
        let (a, b) = (serde_json::to_value(&perso).unwrap(), |i| { let mut c = perso.clone(); c.preset(i); serde_json::to_value(&c).unwrap() });
        for i in 0..4 { for (k, v) in b(i).as_object().unwrap() { assert!(a[k] == *v || BAR.contains(&k.as_str()), "{k}") } }
    }
    #[test]
    fn codes() {
        assert_eq!(find_code("Votre code est 482913.").as_deref(), Some("482913"));
        assert_eq!(find_code("G-123456 is your verification code").as_deref(), Some("123456"));
        assert_eq!(find_code("Code : 123 456").as_deref(), Some("123456"));
        assert_eq!(find_code("Rendez-vous en 2026"), None);
        assert_eq!(find_code("code promo : 1500€ offerts"), None);
        assert_eq!(find_code("aucun code ici"), None);
    }
    #[test]
    fn vieille_config_acceptee() {
        let c: Config = serde_json::from_str(r#"{"city":"Lille"}"#).unwrap();
        assert!(c.city == "Lille" && !c.weather && c.theme == "auto");
        // Le verre liquide n'existe plus : une configuration qui l'avait choisi revient au fond uni.
        let c: Config = serde_json::from_str(r#"{"glass":true,"split":true}"#).unwrap();
        assert!(c.frost && c.layout() == 1 && c.info_in_pill());
    }
    #[test]
    fn dispositions() {
        let mut c = Config::default();
        for i in [3, 1, 3, 0, 2, 3, 2, 1, 0] {
            c.set_layout(i);
            assert_eq!(c.layout(), i);
            // Applications, mesures, boutons, pilule : en bas ?
            assert_eq!([0, 1, 2, 4].map(|n| c.low(n)), match i { 0 => [false; 4], 1 => [true, true, true, false], 2 => [true; 4], _ => [true, false, false, false] }, "disposition {i}");
            assert_eq!(c.info_in_pill(), i != 3, "les chiffres ne s'affichent que là où on les demande");
            assert_eq!(c.fused(), false);
        }
        // Un choix fait à la main survit au changement de disposition, sauf s'il n'y a plus de place pour lui.
        c.set_layout(1);
        for (info, after) in [("barre", ["barre"; 3]), ("encoche", ["encoche"; 3]), ("haut", ["auto", "haut", "auto"])] {
            for (i, want) in after.into_iter().enumerate() { let mut c = Config { info: info.into(), ..c.clone() }; c.set_layout(i); assert_eq!(c.info, want, "{info} vers {i}") }
        }
        // Barre du bas réduite à la recherche et aux applications.
        c.set_layout(1);
        c.status = "encoche".into();
        assert!(c.layout() == 1 && c.status_in_pill() && c.info_in_pill());
        c.set_layout(2);
        assert!(c.status_in_pill());
    }
}
