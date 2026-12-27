//! Réglages : ce qu'ils peuvent valoir, et leur fichier, partagé par la barre et les outils.
//! Dans config.json, chaque choix garde son mot (« esquive », « encoche »…). Un mot inconnu ne fait perdre que lui : le
//! réglage reprend sa valeur d'origine, et le fichier n'y perd rien tant qu'on n'y touche pas.
use crate::{
    theme::{PALETTES, Palette},
    ui::{Motion, Pace},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime},
};

/// Un îlot de la barre.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Slot {
    /// Recherche et applications.
    Dock,
    /// Nom de l'application et mesures du PC.
    Meters,
    /// Réseau, son, notifications.
    Status,
    /// Un panneau qui sort d'un autre îlot.
    Bubble,
    /// La pilule, ou l'encoche.
    Pill,
}
impl Slot {
    pub const ALL: [Slot; 5] = [
        Slot::Dock,
        Slot::Meters,
        Slot::Status,
        Slot::Bubble,
        Slot::Pill,
    ];
    /// Ceux qui ont leur place sur un bord.
    pub const FIXED: [Slot; 4] = [Slot::Dock, Slot::Meters, Slot::Status, Slot::Pill];
}
/// Clair ou sombre, pour Lucarne seulement.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shade {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "sombre")]
    Dark,
    #[serde(rename = "clair")]
    Light,
}
/// Quand une barre se montre.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Show {
    /// S'efface devant une fenêtre.
    #[serde(rename = "esquive")]
    Dodge,
    /// Jamais, sauf si on l'appelle.
    #[serde(rename = "cachee")]
    Hidden,
    /// Toujours visible (s'efface uniquement devant un plein écran).
    #[default]
    #[serde(rename = "fixe")]
    Fixed,
}
/// Où lire les mesures du PC.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Info {
    /// L'encoche, ou le haut avec deux barres.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "encoche")]
    Pill,
    #[serde(rename = "barre")]
    Bar,
    #[serde(rename = "haut")]
    Top,
}
/// Où vivent les boutons.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Place {
    #[default]
    #[serde(rename = "barre")]
    Bar,
    #[serde(rename = "haut")]
    Top,
    #[serde(rename = "encoche")]
    Pill,
}
/// Où le bord de l'écran appelle la barre.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Edge {
    /// Partout, sauf devant un navigateur : là, le milieu seulement.
    #[default]
    #[serde(rename = "malin")]
    Smart,
    #[serde(rename = "large")]
    Wide,
    #[serde(rename = "jamais")]
    Never,
}
/// Animations. `Auto` suit le système.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Moves {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "vives")]
    Lively,
    #[serde(rename = "calmes")]
    Calm,
    #[serde(rename = "aucune")]
    Off,
}
/// Une mesure ou un rappel de la barre.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Meter {
    Cpu,
    Ram,
    Net,
    Up,
    Temp,
    Disk,
    Weather,
    Todo,
    Event,
    Uptime,
}
/// Un bouton de l'îlot d'état.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    #[serde(rename = "reseau")]
    Net,
    #[serde(rename = "bluetooth")]
    Bluetooth,
    #[serde(rename = "son")]
    Sound,
    #[serde(rename = "batterie")]
    Battery,
    #[serde(rename = "notifs")]
    Notifs,
    #[serde(rename = "guide")]
    Guide,
    #[serde(rename = "fichiers")]
    Files,
    #[serde(rename = "outils")]
    Tools,
    #[serde(rename = "reglages")]
    Prefs,
    #[serde(rename = "heure")]
    Clock,
}

/// Un widget de la barre, à poser d'un côté ou de l'autre de l'encoche.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Module {
    #[serde(rename = "media")]
    Media,
    #[serde(rename = "perf")]
    Perf,
    #[serde(rename = "meteo")]
    Weather,
    #[serde(rename = "ia")]
    Ai,
    #[serde(rename = "ecran")]
    ScreenTime,
    #[serde(rename = "controles")]
    Controls,
}
impl Module {
    pub const ALL: [Module; 6] = [
        Module::Media,
        Module::Perf,
        Module::Weather,
        Module::Ai,
        Module::ScreenTime,
        Module::Controls,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Module::Media => "Musique",
            Module::Perf => "Performances du PC",
            Module::Weather => "Météo et agenda",
            Module::Ai => "Assistants IA",
            Module::ScreenTime => "Temps d'écran",
            Module::Controls => "Contrôles",
        }
    }
    /// Le côté où il se pose quand on ne le dit pas : l'état de l'ordinateur se cherche à droite.
    pub fn home(self) -> Side {
        if self == Module::Controls {
            Side::Right
        } else {
            Side::Left
        }
    }
}
/// Un côté de l'encoche.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Side {
    Left,
    Right,
}
/// Les widgets posés, dans l'ordre où on les lit. Chacun n'a qu'une place.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(from = "Laid")]
pub struct Widgets {
    #[serde(rename = "gauche")]
    pub left: Vec<Module>,
    #[serde(rename = "droite")]
    pub right: Vec<Module>,
}
/// Ce que le fichier peut contenir : les deux côtés, ou la liste d'avant, qui n'avait que la gauche.
#[derive(Deserialize)]
#[serde(untagged)]
enum Laid {
    Left(#[serde(deserialize_with = "known")] Vec<Module>),
    Both {
        #[serde(default, deserialize_with = "known", rename = "gauche")]
        left: Vec<Module>,
        #[serde(default, deserialize_with = "known", rename = "droite")]
        right: Vec<Module>,
    },
}
impl From<Laid> for Widgets {
    fn from(l: Laid) -> Self {
        let (left, right) = match l {
            Laid::Left(v) => (v, vec![]),
            Laid::Both { left, right } => (left, right),
        };
        let mut w = Widgets::default();
        for (side, v) in [(Side::Left, left), (Side::Right, right)] {
            for m in v {
                if !w.has(m) {
                    w.side_mut(side).push(m)
                }
            }
        }
        w
    }
}
impl Widgets {
    pub fn side(&self, s: Side) -> &Vec<Module> {
        match s {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }
    fn side_mut(&mut self, s: Side) -> &mut Vec<Module> {
        match s {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }
    pub fn at(&self, m: Module) -> Option<(Side, usize)> {
        [Side::Left, Side::Right]
            .into_iter()
            .find_map(|s| Some((s, self.side(s).iter().position(|x| *x == m)?)))
    }
    pub fn has(&self, m: Module) -> bool {
        self.at(m).is_some()
    }
    pub fn is_empty(&self) -> bool {
        self.left.is_empty() && self.right.is_empty()
    }
    pub fn remove(&mut self, m: Module) {
        self.left.retain(|x| *x != m);
        self.right.retain(|x| *x != m)
    }
    /// À la `i`-ème place parmi les autres : lui-même ne compte pas.
    pub fn put(&mut self, m: Module, s: Side, i: usize) {
        self.remove(m);
        let v = self.side_mut(s);
        v.insert(i.min(v.len()), m)
    }
    /// Un cran vers la gauche ou la droite, en passant par-dessus l'encoche au bout d'un côté.
    pub fn shift(&mut self, m: Module, right: bool) {
        match (self.at(m), right) {
            (Some((Side::Left, i)), true) if i + 1 == self.left.len() => {
                self.put(m, Side::Right, 0)
            }
            (Some((Side::Right, 0)), false) => self.put(m, Side::Left, usize::MAX),
            (Some((s, i)), true) => self.put(m, s, i + 1),
            (Some((s, i)), false) => self.put(m, s, i.saturating_sub(1)),
            (None, _) => {}
        }
    }
}

/// Ce qu'un assistant IA peut demander à Lucarne, chacun autorisé à part.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    #[serde(rename = "agenda")]
    Agenda,
    #[serde(rename = "fichiers")]
    Files,
    #[serde(rename = "minuteur")]
    Timer,
    #[serde(rename = "presse-papiers")]
    Clip,
    #[serde(rename = "notes")]
    Notes,
}
impl Reach {
    pub const ALL: [Reach; 5] = [
        Reach::Agenda,
        Reach::Files,
        Reach::Timer,
        Reach::Clip,
        Reach::Notes,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Reach::Agenda => "Rendez-vous",
            Reach::Files => "Noms des fichiers",
            Reach::Timer => "Minuteur et focus",
            Reach::Clip => "Dernière copie",
            Reach::Notes => "Notes",
        }
    }
    /// Peut contenir un mot de passe : jamais autorisé d'origine, et la pilule surgit pour le dire.
    pub fn private(self) -> bool {
        matches!(self, Reach::Clip | Reach::Notes)
    }
}

/// Une astuce montrée tant qu'on ne s'en est pas servi.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Tip {
    #[serde(rename = "recherche")]
    Search,
    #[serde(rename = "copies")]
    Clip,
    #[serde(rename = "onglets")]
    Hub,
    #[serde(rename = "son")]
    Quick,
    #[serde(rename = "bord")]
    Edge,
    #[serde(rename = "encoche")]
    Pill,
}
impl Tip {
    /// Comprise : elle ne revient plus.
    pub const DONE: u8 = 255;
    /// Vue autant de fois sans être suivie, elle n'intéresse pas : elle se tait aussi.
    pub const ENOUGH: u8 = 5;
}

/// Couleur des boutons : celle du thème, ou une teinte en degrés. Écrite « auto » ou « 250 ».
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Accent {
    #[default]
    Auto,
    Hue(u16),
}
impl Accent {
    pub fn hue(self) -> Option<f32> {
        match self {
            Accent::Auto => None,
            Accent::Hue(h) => Some(h as f32),
        }
    }
}
impl Serialize for Accent {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Accent::Auto => s.serialize_str("auto"),
            Accent::Hue(h) => s.collect_str(h),
        }
    }
}
impl<'de> Deserialize<'de> for Accent {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if s == "auto" {
            return Ok(Accent::Auto);
        }
        s.parse::<f32>()
            .ok()
            .filter(|h| h.is_finite())
            .map(|h| Accent::Hue(h.rem_euclid(360.0) as u16))
            .ok_or_else(|| D::Error::custom("teinte inconnue"))
    }
}
/// Thème : les couleurs du fond d'écran, écrites « fond », ou un thème de `PALETTES`, par son nom.
#[derive(Clone, Copy, Default)]
pub enum Colors {
    #[default]
    Wall,
    Set(&'static Palette),
}
impl Colors {
    pub fn id(self) -> &'static str {
        match self {
            Colors::Wall => "fond",
            Colors::Set(p) => p.id,
        }
    }
    pub fn palette(self) -> Option<&'static Palette> {
        match self {
            Colors::Wall => None,
            Colors::Set(p) => Some(p),
        }
    }
}
impl PartialEq for Colors {
    fn eq(&self, o: &Self) -> bool {
        self.id() == o.id()
    }
}
impl std::fmt::Debug for Colors {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.id())
    }
}
impl Serialize for Colors {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.id())
    }
}
impl<'de> Deserialize<'de> for Colors {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if s == "fond" {
            return Ok(Colors::Wall);
        }
        PALETTES
            .iter()
            .find(|p| p.id == s)
            .map(Colors::Set)
            .ok_or_else(|| D::Error::custom("thème inconnu"))
    }
}
/// Ordre des fichiers. Écrit « nom », « date » ou « taille », précédé de « - » à l'envers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    #[default]
    Name,
    Size,
    Date,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SortBy {
    pub by: Sort,
    pub desc: bool,
}
impl Serialize for SortBy {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!(
            "{}{}",
            if self.desc { "-" } else { "" },
            match self.by {
                Sort::Name => "nom",
                Sort::Size => "taille",
                Sort::Date => "date",
            }
        ))
    }
}
impl<'de> Deserialize<'de> for SortBy {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        let by = match s.trim_start_matches('-') {
            "nom" => Sort::Name,
            "taille" => Sort::Size,
            "date" => Sort::Date,
            _ => return Err(D::Error::custom("ordre inconnu")),
        };
        Ok(SortBy {
            by,
            desc: s.starts_with('-'),
        })
    }
}
/// Une liste garde ce qu'elle reconnaît.
fn known<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<Value>::deserialize(d)?
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    pub theme: Shade,
    pub palette: Colors,
    pub accent: Accent,
    pub opacity: f32,
    pub bottom: bool,
    pub mode: Show,
    pub delay: f32, // secondes au bord avant l'apparition
    pub peek: bool, // la pilule surgit pour une alerte quand la barre est cachée
    pub show_apps: bool,
    pub show_date: bool,
    pub hub_hover: bool,
    pub magnet: bool, // l'encoche s'ouvre dès qu'un glisser-déposer commence
    pub hide_taskbar: bool,
    pub city: String,
    pub weather: bool,
    pub lyrics: bool,
    pub rhythm: bool,  // les barres de musique suivent le son
    pub updates: bool, // cherche une nouvelle version une fois par jour (Windows)
    pub clipboard: bool,
    pub share: bool, // échanges avec le téléphone ; éteint, rien n'écoute sur le réseau
    pub notifications: bool,
    pub vault: bool,     // le coffre propose le code quand une page le demande
    pub headset: bool,   // le son passe sur le casque Bluetooth qui se connecte
    pub labels: bool,    // un bouton titré par fenêtre
    pub split: bool,     // encoche en haut, barre des tâches en bas
    pub pill_mode: Show, // l'encoche, quand elle est séparée
    pub info: Info,      // où lire processeur, mémoire, disque…
    pub status: Place,   // où vivent réseau, son, notifications…
    #[serde(deserialize_with = "known")]
    pub buttons: Vec<Btn>, // lesquels
    pub pill_status: bool, // réseau et son aussi dans l'encoche fermée
    pub desks_auto: bool, // un bureau vide toujours prêt, les vides de trop retirés
    pub frost: bool,     // verre au lieu d'un fond uni
    pub liquid: bool, // verre liquide : le fond d'écran dévié sur les bords ; sinon, simplement dépoli
    pub tint: f32,    // densité du verre, 0 à 1
    pub solid: bool,  // barre pleine au lieu d'îlots
    pub center: bool, // icônes au centre (dispositions séparées)
    pub thick: bool,  // grandes icônes en bas
    pub auto_hide: bool, // la barre du système a été rangée par le choix d'une disposition
    pub edge: Edge,   // où le bord appelle la barre
    pub zoom: f32,    // taille de toute l'interface
    pub motion: Moves,
    pub pace: f32,                  // vitesse des animations
    pub live: bool,                 // micro et caméra en service signalés dans la pilule
    pub gauges: bool,               // courbe et anneaux à côté des mesures
    pub welcomed: bool,             // l'accueil du premier lancement est passé
    pub expert: bool,               // tous les réglages, au lieu de l'essentiel
    pub hints: bool,                // astuces à la première utilisation
    pub learned: BTreeMap<Tip, u8>, // combien de fois chacune a été vue, ou `Tip::DONE`
    pub tried: String,              // lettres du guide déjà essayées
    pub screens: bool,              // une barre sur chaque écran (Linux)
    pub notch: bool,                // pilule en forme d'encoche
    pub tray: bool,                 // icônes de notification
    pub app_menu: bool,             // nom et menus de l'application active dans la barre
    pub previews: bool,             // miniatures au survol
    pub middle_close: bool,         // clic du milieu : ferme au lieu de rouvrir
    pub files_preview: bool,
    pub files_sizes: bool,
    pub files_grid: bool,
    pub files_hidden: bool,
    pub files_sort: SortBy,
    pub files_favs: Vec<PathBuf>,
    pub files_default: bool, // Lucarne ouvre les dossiers à la place de l'explorateur du bureau (Linux)
    pub files_asked: bool,   // la question a déjà été posée
    #[serde(deserialize_with = "known")]
    pub widgets: Vec<Meter>,
    pub studio: Widgets,
    pub mine: Option<Fields>, // la barre d'avant une barre toute prête
    pub base: Option<usize>,  // la dernière barre toute prête choisie
    pub own: Vec<String>, // goûts réglés à la main, qui suivent d'une barre toute prête à l'autre
    pub pinned: Vec<String>,
    pub roots: Vec<PathBuf>,
    pub agents_awake: bool,  // pas de veille tant qu'un agent IA travaille
    pub github: Vec<String>, // dépôts dont on suit les pull requests et les builds
    pub mcp: bool,           // les assistants IA de cet ordinateur peuvent interroger la barre
    #[serde(deserialize_with = "known")]
    pub mcp_allow: Vec<Reach>, // sur quoi
}
impl Config {
    /// La barre des tâches est-elle en bas ? Et la pilule ?
    pub fn low_main(&self) -> bool {
        self.bottom || self.split
    }
    pub fn low_pill(&self) -> bool {
        self.bottom && !self.split
    }
    /// Les boutons ont quitté la barre des tâches pour le coin haut droit.
    pub fn status_top(&self) -> bool {
        self.split && self.status == Place::Top
    }
    /// Aucun bouton sur les barres : ils ne vivent que dans l'encoche.
    pub fn status_in_pill(&self) -> bool {
        self.status == Place::Pill
    }
    /// L'heure vit à droite avec les statuts permanents : l'encoche reste réservée aux activités en cours.
    pub fn clock_in_status(&self) -> bool {
        !self.status_in_pill() && self.buttons.contains(&Btn::Clock)
    }
    /// L'îlot de droite est en haut : ses boutons, ou des widgets posés à droite de l'encoche.
    pub fn right_top(&self) -> bool {
        self.status_top() || (self.split && !self.studio.right.is_empty())
    }
    /// Pose un widget. À droite de l'encoche, les boutons restés sur la barre du bas montent l'y rejoindre.
    pub fn lay(&mut self, m: Module, s: Side, i: usize) {
        if self.split && s == Side::Right && self.status == Place::Bar {
            if self.info_in_pill() {
                self.info = Info::Pill
            }
            self.status = Place::Top
        }
        self.studio.put(m, s, i)
    }
    /// Les mesures du PC vivent dans l'encoche : la barre ne garde que les applications et l'état.
    pub fn info_in_pill(&self) -> bool {
        match self.info {
            Info::Pill => true,
            Info::Bar | Info::Top => false,
            Info::Auto => !self.status_top(),
        }
    }
    pub fn info_top(&self) -> bool {
        self.split
            && match self.info {
                Info::Top => true,
                Info::Auto => self.status_top(),
                _ => false,
            }
    }
    /// L'îlot de gauche est en haut : les mesures, les widgets modulaires, ou le nom de l'application comme sur Mac.
    pub fn side_top(&self) -> bool {
        self.info_top()
            || (self.split
                && (!self.studio.left.is_empty() || (self.app_menu && self.info_in_pill())))
    }
    /// La barre pleine passe sous l'encoche : celle-ci s'y fond au lieu d'y dessiner un deuxième fond.
    pub fn fused(&self) -> bool {
        self.solid && (!self.split || self.right_top() || self.side_top())
    }
    /// Bord d'un îlot. Vrai : en bas. Une bulle suit l'îlot qui l'appelle : à lui de répondre.
    pub fn low(&self, i: Slot) -> bool {
        match i {
            Slot::Meters => self.low_main() && !self.side_top(),
            Slot::Status => self.low_main() && !self.right_top(),
            Slot::Pill => self.low_pill(),
            Slot::Dock | Slot::Bubble => self.low_main(),
        }
    }
    /// Hauteur des îlots de la barre, et de la bande qu'elle occupe.
    pub fn bar_h(&self) -> f32 {
        if self.split && self.thick { 48.0 } else { 36.0 }
    }
    pub fn band(&self, low: bool) -> f32 {
        if low == self.low_main() {
            self.bar_h() + 12.0
        } else {
            crate::shell::BAR
        }
    }
    pub fn layout(&self) -> usize {
        if self.status_top() {
            3
        } else if self.split {
            1
        } else if self.bottom {
            2
        } else {
            0
        }
    }
    /// 0 : tout en haut ; 1 : encoche et barre séparées ; 2 : tout en bas ; 3 : deux barres, l'état en haut et
    /// les applications en bas. En bas, celle du système laisse la place.
    pub fn set_layout(&mut self, i: usize) {
        if i == self.layout() {
            return;
        }
        (self.split, self.bottom) = (i == 1 || i == 3, i == 2);
        // Les mesures suivent la disposition choisie ; les boutons rangés dans l'encoche y restent, sauf en deux barres.
        // Un choix fait à la main reste, tant qu'il a un sens dans la nouvelle disposition.
        if i == 3 || (self.info == Info::Top && i != 1) {
            self.info = Info::Auto
        }
        if i == 3 {
            self.status = Place::Top
        } else if self.status == Place::Top {
            self.status = Place::Bar
        }
        if i > 0 && !self.hide_taskbar {
            (self.hide_taskbar, self.auto_hide) = (true, true)
        }
        if i == 0 && self.auto_hide {
            (self.hide_taskbar, self.auto_hide) = (false, false)
        }
    }
    /// Allure des animations. `still` : le système demande de les couper.
    pub fn pace(&self, still: bool) -> Pace {
        let kind = match self.motion {
            Moves::Lively => Motion::Lively,
            Moves::Calm => Motion::Calm,
            Moves::Off => Motion::Off,
            Moves::Auto => {
                if still {
                    Motion::Off
                } else {
                    Motion::Lively
                }
            }
        };
        Pace {
            kind,
            speed: if self.pace.is_finite() {
                self.pace.clamp(0.5, 2.0)
            } else {
                1.0
            },
        }
    }
    /// Barres toutes prêtes, numérotées comme dans `PRESETS`. Chacune est un tout : ce qui se montre, où, à quelle taille, avec quelle
    /// matière et quel mouvement. Données et confort (thème, taille, applications épinglées, mesures suivies…) n'y changent jamais.
    pub fn preset(&mut self, i: usize) {
        self.set_layout([1, 3, 3, 3][i]);
        (self.info, self.status) = (
            if i == FLUID || i == MAC {
                Info::Pill
            } else {
                Info::Auto
            },
            if i == BARE { Place::Pill } else { Place::Top },
        );
        (self.mode, self.pill_mode) = if i == BARE {
            (Show::Hidden, Show::Hidden)
        } else {
            (Show::Fixed, Show::Fixed)
        };
        self.buttons = if i == PRO {
            vec![
                Btn::Files,
                Btn::Tools,
                Btn::Guide,
                Btn::Net,
                Btn::Bluetooth,
                Btn::Sound,
                Btn::Battery,
                Btn::Notifs,
                Btn::Clock,
            ]
        } else {
            MINIMAL.to_vec()
        };
        // La barre du système est rangée : ses applications en arrière-plan doivent se retrouver quelque part.
        // L'encoche centrale reste dédiée aux activités vivantes ; les statuts permanents vivent à droite.
        (
            self.notch,
            self.solid,
            self.show_apps,
            self.pill_status,
            self.tray,
        ) = (true, false, true, false, true);
        // « Pro » se lit comme une barre des tâches : compacte, à gauche, une fenêtre par bouton.
        (self.thick, self.center, self.labels, self.app_menu) =
            (i == FLUID || i == MAC, i != PRO, i == PRO, i == MAC);
        self.studio = if i == FLUID {
            Widgets {
                left: vec![Module::Media, Module::Weather, Module::Perf],
                right: vec![Module::Controls],
            }
        } else {
            Widgets::default()
        };
        (self.frost, self.liquid) = (true, i != PRO);
        (self.motion, self.pace) = match i {
            FLUID | MAC => (Moves::Auto, 1.0),
            BARE => (Moves::Calm, 1.0),
            _ => (Moves::Calm, 1.5),
        };
        // Toutes s'effacent devant une fenêtre : sans le bord, on ne saurait plus les rappeler.
        if self.edge == Edge::Never {
            self.edge = Edge::Smart
        }
    }
    fn pure(&self, i: usize) -> Config {
        let mut c = self.clone();
        c.preset(i);
        c
    }
    /// Une barre toute prête, c'est ce qu'on montre et où : densité, boutons ou forme restent des goûts, libres.
    pub fn is_preset(&self, i: usize) -> bool {
        let shape = |c: &Config| {
            (
                c.layout(),
                c.info_in_pill(),
                c.info_top(),
                c.status,
                c.mode,
                c.pill_mode,
                c.app_menu,
            )
        };
        shape(&self.pure(i)) == shape(self)
    }
    pub fn preset_now(&self) -> Option<usize> {
        (0..4).find(|i| self.is_preset(*i))
    }
    /// Goûts réglés à la main : ceux qu'on suit déjà, et ceux qui s'écartent de la barre toute prête d'où l'on vient.
    fn tastes(&self) -> Vec<String> {
        let from = self
            .preset_now()
            .or(self.base)
            .map_or_else(Config::default, |i| self.pure(i));
        let (now, from) = (fields(self), fields(&from));
        // Les boutons qu'une mise à jour a gardés tels quels, et une barre sans widget, ne sont pas des choix : la barre toute prête
        // qu'on prend ensuite arrive avec les siens.
        let kept =
            self.buttons == [Btn::Net, Btn::Sound, Btn::Battery, Btn::Notifs] && self.pill_status;
        TASTES
            .iter()
            .map(|t| t.0)
            .filter(|k| match *k {
                "buttons" | "pill_status" => !kept,
                "studio" => !self.studio.is_empty(),
                _ => true,
            })
            .filter(|k| self.own.iter().any(|o| o == k) || now.get(*k) != from.get(*k))
            .map(String::from)
            .collect()
    }
    /// Ce que l'utilisateur a changé à la barre toute prête en place, en mots.
    pub fn touched(&self) -> Vec<&'static str> {
        let Some(i) = self.preset_now() else {
            return vec![];
        };
        let (now, from) = (fields(self), fields(&self.pure(i)));
        let mut v: Vec<_> = TASTES
            .iter()
            .filter(|t| now.get(t.0) != from.get(t.0))
            .map(|t| t.1)
            .collect();
        v.dedup();
        v
    }
    /// La barre toute prête en place, telle qu'elle est livrée.
    pub fn pristine(&mut self) {
        if let Some(i) = self.preset_now() {
            self.preset(i);
            (self.base, self.own) = (Some(i), vec![])
        }
    }
    /// Choisit une barre toute prête. Les goûts réglés à la main la suivent ; une barre composée soi-même est gardée,
    /// pour y revenir.
    pub fn choose(&mut self, i: usize) {
        if self.preset_now().is_none() {
            let mut m = fields(self);
            m.retain(|k, _| BAR.contains(&k.as_str()));
            self.mine = Some(m);
        }
        self.own = self.tastes();
        self.base = Some(i);
        let mut all = fields(&self.pure(i));
        all.extend(
            fields(self)
                .into_iter()
                .filter(|(k, _)| self.own.contains(k)),
        );
        *self = read(&all);
    }
    /// Reprend ce qui a changé de `old` à `new`, et rien d'autre.
    pub fn adopt(&mut self, old: &Config, new: &Config) {
        if self == old {
            return *self = new.clone();
        }
        let (old, mut all) = (fields(old), fields(self));
        all.extend(
            fields(new)
                .into_iter()
                .filter(|(k, v)| old.get(k) != Some(v)),
        );
        *self = read(&all);
    }
    /// Revient à la barre que l'utilisateur s'était faite, sans toucher au reste.
    pub fn back(&mut self) {
        let Some(mut m) = self.mine.clone() else {
            return;
        };
        m.retain(|k, _| BAR.contains(&k.as_str()));
        let mut all = fields(self);
        all.extend(m);
        *self = read(&all);
    }
    /// Le moins de travail possible pour l'ordinateur : ni flou, ni mouvement, ni miniature.
    pub fn frugal(&self) -> bool {
        !self.frost
            && self.motion == Moves::Off
            && !self.previews
            && !self.gauges
            && !self.files_sizes
    }
    /// Coupé, la matière et les animations de la barre toute prête reviennent.
    pub fn set_frugal(&mut self, on: bool) {
        let from = self
            .preset_now()
            .or(self.base)
            .map_or_else(Config::default, |i| self.pure(i));
        (self.frost, self.motion) = if on {
            (false, Moves::Off)
        } else {
            (from.frost, from.motion)
        };
        (self.previews, self.gauges, self.files_sizes) = (!on, !on, !on);
    }
    /// Une astuce a servi, ou vient d'être vue une fois de plus.
    pub fn tip_done(&mut self, t: Tip) {
        self.learned.insert(t, Tip::DONE);
    }
    pub fn tip_seen(&mut self, t: Tip) {
        let n = self.learned.entry(t).or_default();
        *n = n.saturating_add(1)
    }
    pub fn tip_due(&self, t: Tip) -> bool {
        self.hints && self.learned.get(&t).is_none_or(|n| *n < Tip::ENOUGH)
    }
    pub fn zoom(&self) -> f32 {
        if self.zoom.is_finite() {
            self.zoom.clamp(0.8, 2.0)
        } else {
            1.0
        }
    }
}
/// Les barres toutes prêtes, dans l'ordre où elles sont proposées : numéro de `Config::preset`, nom, promesse, détail.
pub const PRESETS: [(usize, &str, &str, &str); 4] = [
    (
        MAC,
        "Façon Mac",
        "Comme sur un MacBook",
        if cfg!(target_os = "linux") {
            "L'application en cours et ses menus à gauche, l'encoche au centre, le Wi-Fi, le son et l'heure à droite, tes applications en bas. Les menus quittent les fenêtres : relance celles déjà ouvertes."
        } else {
            "L'application en cours à gauche, l'encoche au centre, le Wi-Fi, le son et l'heure à droite, tes applications en bas."
        },
    ),
    (
        FLUID,
        "Îlots et widgets",
        "Compose ta barre",
        "Des widgets de verre de chaque côté de l'encoche : musique, météo, performances, contrôles. Clic droit sur la barre pour les changer.",
    ),
    (
        BARE,
        "Minimaliste",
        "L'écran rien qu'à toi",
        "100 % de la place pour tes fenêtres. Pousse la souris tout en bas : la barre vient. Tout en haut : l'encoche.",
    ),
    (
        PRO,
        "Productivité Pro",
        "Tout à portée de clic",
        "Mesures en haut à gauche, raccourcis et boutons à droite, un bouton titré par fenêtre en bas. Compacte et rapide.",
    ),
];
pub const BARE: usize = 0;
pub const FLUID: usize = 1;
pub const MAC: usize = 2;
pub const PRO: usize = 3;
/// Ce qui relève du goût, et son nom : une barre toute prête le propose, un choix fait à la main l'emporte.
const TASTES: [(&str, &str); 14] = [
    ("studio", "widgets"),
    ("thick", "densité"),
    ("buttons", "boutons"),
    ("labels", "titres des fenêtres"),
    ("show_apps", "applications"),
    ("center", "place des applications"),
    ("solid", "fond"),
    ("notch", "forme de l'encoche"),
    ("pill_status", "réseau et son près de l'heure"),
    ("tray", "applications en arrière-plan"),
    ("frost", "matière"),
    ("liquid", "matière"),
    ("motion", "animations"),
    ("pace", "animations"),
];
/// Tout ce qu'une barre toute prête peut changer, gardé dans « Ma barre ».
const BAR: [&str; 26] = [
    "studio",
    "base",
    "own",
    "split",
    "bottom",
    "info",
    "status",
    "hide_taskbar",
    "auto_hide",
    "mode",
    "pill_mode",
    "buttons",
    "notch",
    "center",
    "solid",
    "labels",
    "show_apps",
    "pill_status",
    "thick",
    "tray",
    "app_menu",
    "frost",
    "liquid",
    "motion",
    "pace",
    "edge",
];
/// Mesures et rappels qu'une barre peut montrer.
pub const WIDGETS: [(Meter, &str); 10] = [
    (Meter::Cpu, "Processeur"),
    (Meter::Ram, "Mémoire"),
    (Meter::Net, "Réception"),
    (Meter::Up, "Envoi"),
    (Meter::Temp, "Température"),
    (Meter::Disk, "Disque libre"),
    (Meter::Weather, "Météo"),
    (Meter::Todo, "À faire"),
    (Meter::Event, "Prochain rendez-vous"),
    (Meter::Uptime, "Durée d'allumage"),
];
/// Boutons gardés par défaut, et tous ceux qu'on peut ajouter.
pub const MINIMAL: [Btn; 6] = [
    Btn::Net,
    Btn::Bluetooth,
    Btn::Sound,
    Btn::Battery,
    Btn::Notifs,
    Btn::Clock,
];
pub const BUTTONS: [(Btn, &str); 10] = [
    (Btn::Files, "Fichiers"),
    (Btn::Tools, "Outils"),
    (Btn::Net, "Réseau"),
    (Btn::Bluetooth, "Bluetooth"),
    (Btn::Sound, "Son"),
    (Btn::Battery, "Batterie"),
    (Btn::Notifs, "Notifications"),
    (Btn::Clock, "Heure"),
    (Btn::Guide, "Guide"),
    (Btn::Prefs, "Réglages"),
];
/// Au premier lancement, la plus familière, sans rien à régler.
impl Default for Config {
    fn default() -> Self {
        let mut c = Self::plain();
        c.preset(MAC);
        c
    }
}
impl Config {
    /// Avant toute barre toute prête : tout sur une ligne, en haut.
    pub fn plain() -> Self {
        Self {
            theme: Shade::Auto,
            palette: Colors::Wall,
            accent: Accent::Auto,
            opacity: 1.0,
            bottom: false,
            mode: Show::Fixed,
            delay: 0.12,
            peek: true,
            show_apps: true,
            show_date: true,
            hub_hover: true,
            magnet: true,
            hide_taskbar: false,
            city: String::new(),
            weather: false,
            lyrics: false,
            rhythm: true,
            updates: true,
            clipboard: true,
            share: false,
            notifications: true,
            vault: false,
            headset: true,
            labels: false,
            split: false,
            pill_mode: Show::Fixed,
            info: Info::Auto,
            status: Place::Bar,
            buttons: MINIMAL.to_vec(),
            pill_status: false,
            desks_auto: false,
            frost: true,
            liquid: true,
            tint: 0.45,
            solid: false,
            center: true,
            thick: true,
            auto_hide: false,
            edge: Edge::Smart,
            zoom: 1.2,
            screens: true,
            motion: Moves::Auto,
            pace: 1.0,
            live: true,
            gauges: true,
            welcomed: false,
            expert: false,
            hints: true,
            learned: BTreeMap::new(),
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
            files_sort: SortBy::default(),
            files_favs: vec![],
            files_default: false,
            files_asked: false,
            widgets: vec![Meter::Cpu, Meter::Ram, Meter::Net],
            studio: Widgets::default(),
            mine: None,
            base: None,
            own: vec![],
            pinned: vec![],
            roots: vec![],
            agents_awake: true,
            github: vec![],
            mcp: false,
            mcp_allow: vec![Reach::Agenda, Reach::Files, Reach::Timer],
        }
    }
}
impl Config {
    pub fn roots(&self) -> Vec<PathBuf> {
        if self.roots.is_empty() {
            dirs::home_dir().into_iter().collect()
        } else {
            self.roots.clone()
        }
    }
}

// ---------- lecture et versions ----------
use serde_json::Value;
pub type Fields = serde_json::Map<String, Value>;
/// Une étape par version du fichier ; en ajouter une suffit. Elles passent aussi sur « Ma barre », gardée dans `mine`.
const STEPS: [fn(&mut Fields); 4] = [
    // 0 → 1 : jusqu'à la 0.4, sans numéro. L'ancien verre a disparu, son réglage aussi.
    |m| {
        m.remove("glass");
    },
    // 1 → 2 : jusqu'à la 0.6. La barre d'origine a changé, et le fichier ne garde que ce qu'on a touché : on y écrit celle
    // d'avant, pour que la mise à jour ne déplace rien. Qui se servait déjà de Lucarne garde aussi tous ses réglages sous la main.
    |m| {
        if m.is_empty() {
            return;
        }
        for (k, v) in [
            ("split", false.into()),
            ("info", "auto".into()),
            ("status", "barre".into()),
            ("notch", false.into()),
            ("hide_taskbar", false.into()),
            ("auto_hide", false.into()),
            ("expert", true.into()),
        ] {
            m.entry(k).or_insert(v);
        }
        m.remove("layout_seen");
        if let Some(v) = m.remove("guide_seen") {
            m.insert("welcomed".into(), v);
        }
    },
    // 2 → 3 : jusqu'à la 0.12. L'encoche s'allège dans la barre d'origine : qui avait la sienne la garde telle quelle.
    |m| {
        if m.is_empty() {
            return;
        }
        for (k, v) in [
            ("info", "auto".into()),
            ("status", "encoche".into()),
            ("pill_status", true.into()),
            (
                "buttons",
                serde_json::json!(["reseau", "son", "batterie", "notifs"]),
            ),
        ] {
            m.entry(k).or_insert(v);
        }
    },
    // 3 → 4 : la barre d'origine devient « Façon Mac ». Les menus ne quittent les fenêtres que chez les nouveaux.
    |m| {
        if !m.is_empty() {
            m.entry("app_menu").or_insert(false.into());
        }
    },
];
/// Version du fichier, écrite dans `version`.
const VERSION: u64 = STEPS.len() as u64;
fn version(m: &Fields) -> u64 {
    m.get("version").and_then(Value::as_u64).unwrap_or(0)
}
/// Amène le fichier à la version courante. Un fichier plus récent garde son numéro et ce que cette Lucarne ne connaît pas.
fn migrate(m: &mut Fields) {
    let v = version(m);
    for step in STEPS.iter().skip(v as usize) {
        step(m);
        if let Some(Value::Object(x)) = m.get_mut("mine") {
            step(x)
        }
    }
    m.insert("version".into(), v.max(VERSION).into());
}
/// Porte sa version : ce qui sort d'ici est déjà à jour, aucune étape n'y repassera.
fn fields(c: &Config) -> Fields {
    match serde_json::to_value(c) {
        Ok(Value::Object(mut m)) => {
            m.insert("version".into(), VERSION.into());
            m
        }
        _ => Fields::new(),
    }
}
/// Lit les réglages. Une valeur que Lucarne ne comprend pas ne coûte que ce réglage-là, pas tous les autres.
fn read(m: &Fields) -> Config {
    let mut m = m.clone();
    migrate(&mut m);
    let whole = |m: &Fields| serde_json::from_value(Value::Object(m.clone()));
    if let Ok(c) = whole(&m) {
        return c;
    }
    m.retain(|k, v| {
        let r = whole(&Fields::from_iter([(k.clone(), v.clone())]));
        if let Err(e) = &r {
            eprintln!("lucarne : réglage « {k} » ignoré ({e})")
        }
        r.is_ok()
    });
    whole(&m).unwrap_or_default()
}

// ---------- le fichier ----------
/// Ce qu'on trouve à la place du fichier.
enum Found {
    Good(Fields),
    None,
    Bad,
}
fn look(p: &Path) -> Found {
    match std::fs::read(p) {
        Ok(b) => match serde_json::from_slice(&b) {
            Ok(Value::Object(m)) => Found::Good(m),
            _ => Found::Bad,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Found::None,
        Err(_) => Found::Bad,
    }
}
/// Où vivent les réglages.
pub fn path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_default()
        .join("lucarne/config.json")
}
/// config.json, que la barre et chaque outil ouvert peuvent changer. Chacun n'écrit que les réglages qu'il a touchés,
/// l'un après l'autre, par-dessus ce que les autres ont laissé : personne n'efface le travail de personne.
pub struct File {
    path: PathBuf,
    wait: Mutex<Wait>,
    cv: Condvar,
    writing: Mutex<()>,
}
#[derive(Default)]
struct Wait {
    patch: Fields, // changés ici, pas encore écrits
    turn: u64,     // avance à chaque écriture d'ici
    good: Fields,  // dernier contenu lisible
}
impl File {
    pub fn open(path: PathBuf) -> Arc<File> {
        let f = Arc::new(File {
            path,
            wait: Default::default(),
            cv: Default::default(),
            writing: Default::default(),
        });
        let g = f.clone();
        crate::services::spawn("réglages", move || {
            loop {
                drop(
                    g.cv.wait_while(g.wait(), |w| w.patch.is_empty())
                        .unwrap_or_else(|e| e.into_inner()),
                );
                // Un curseur qu'on glisse change à chaque image : une écriture suffit.
                std::thread::sleep(Duration::from_millis(150));
                if !g.write() {
                    std::thread::sleep(Duration::from_secs(5))
                }
            }
        });
        f
    }
    fn wait(&self) -> MutexGuard<'_, Wait> {
        self.wait.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Au lancement. Illisible en entier, le fichier est gardé à côté avant de repartir à neuf.
    pub fn first(&self) -> Config {
        let m = match look(&self.path) {
            Found::Good(m) => m,
            Found::None => return Config::default(),
            Found::Bad => {
                self.keep("json.bak");
                return Config::default();
            }
        };
        let c = read(&m);
        self.wait().good = m;
        c
    }
    fn keep(&self, ext: &str) {
        let to = self.path.with_extension(ext);
        eprintln!(
            "lucarne : {} gardé dans {}",
            self.path.display(),
            to.display()
        );
        let _ = std::fs::copy(&self.path, to);
    }
    /// Note ce qui change entre deux états, pour l'écrire bientôt.
    pub fn push(&self, old: &Config, new: &Config) {
        let old = fields(old);
        let mut w = self.wait();
        w.patch.extend(
            fields(new)
                .into_iter()
                .filter(|(k, v)| old.get(k) != Some(v)),
        );
        self.cv.notify_all();
    }
    /// Contenu du disque, à passer à `merge`. Rien : illisible, sans doute en cours de modification à la main.
    pub fn read(&self) -> (u64, Option<Fields>) {
        let turn = self.wait().turn;
        (
            turn,
            match look(&self.path) {
                Found::Good(m) => Some(m),
                Found::None => Some(Fields::new()),
                Found::Bad => None,
            },
        )
    }
    /// Réglages lus, avec par-dessus ceux qui attendent ici. Rien si une écriture d'ici a rendu la lecture caduque.
    pub fn merge(&self, turn: u64, new: Option<Fields>) -> Option<Config> {
        let mut w = self.wait();
        if w.turn != turn {
            return None;
        }
        if let Some(m) = new {
            w.good = m
        }
        let mut m = w.good.clone();
        migrate(&mut m);
        m.extend(w.patch.clone());
        drop(w);
        Some(read(&m))
    }
    pub fn mtime(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.path).ok()?.modified().ok()
    }
    /// Écrit ce qui attend, sous verrou. Faux : rien n'est écrit ni perdu, à retenter.
    pub fn write(&self) -> bool {
        self.put(false)
    }
    /// Avant de quitter : il n'y aura pas d'autre essai, un voisin qui tient le verrou n'empêche plus d'écrire.
    pub fn last(&self) -> bool {
        self.put(true)
    }
    fn put(&self, last: bool) -> bool {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let (patch, good) = {
            let w = self.wait();
            (w.patch.clone(), w.good.clone())
        };
        if patch.is_empty() {
            return true;
        }
        let lock = self.lock();
        if lock.is_err() && !last {
            return false;
        }
        let mut m = match look(&self.path) {
            Found::Good(m) => m,
            Found::None => Fields::new(),
            Found::Bad => {
                self.keep("json.bak");
                good
            }
        };
        // Avant de changer de version, l'ancien fichier reste à côté, pour qui voudrait revenir en arrière.
        if !m.is_empty() && version(&m) < VERSION {
            self.keep(&format!("v{}.json", version(&m)))
        }
        migrate(&mut m);
        m.extend(patch.clone());
        if !crate::state::save(&self.path, &m) {
            return false;
        }
        let mut w = self.wait();
        w.patch.retain(|k, v| patch.get(k) != Some(v));
        w.turn += 1;
        w.good = m;
        true
    }
    /// Verrou entre programmes, rendu à la fermeture même après un plantage. Erreur : un voisin le tient encore, écrire
    /// quand même effacerait ce qu'il est en train de poser. Un disque qui n'offre pas de verrou n'empêche pas d'écrire.
    fn lock(&self) -> Result<Option<std::fs::File>, ()> {
        let _ = self.path.parent().map(std::fs::create_dir_all);
        let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.path.with_extension("lock"))
        else {
            return Ok(None);
        };
        let end = Instant::now() + Duration::from_secs(2);
        loop {
            match f.try_lock() {
                Ok(()) => return Ok(Some(f)),
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(std::fs::TryLockError::WouldBlock) => return Err(()),
                Err(_) => return Ok(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn barres_toutes_pretes() {
        let mut c = Config {
            pinned: vec!["a".into()],
            theme: Shade::Light,
            zoom: 1.4,
            city: "Lille".into(),
            ..Default::default()
        };
        c.widgets = vec![Meter::Temp];
        for i in [0, 2, 3, 1, 2, 0] {
            c.choose(i);
            assert!(
                c.own.is_empty() && c.touched().is_empty(),
                "sans réglage à la main, une barre toute prête arrive telle quelle"
            );
            assert_eq!(
                [0, 1, 2, 3].map(|j| c.is_preset(j)),
                [0, 1, 2, 3].map(|j| i == j)
            );
            assert!(
                c.pinned == ["a"]
                    && c.theme == Shade::Light
                    && c.zoom == 1.4
                    && c.city == "Lille"
                    && c.widgets == [Meter::Temp]
            );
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
        // Une disposition à soi, pas seulement des goûts.
        (c.solid, c.thick, c.buttons, c.status) = (true, false, vec![Btn::Sound], Place::Bar);
        let perso = c.clone();
        c.choose(0);
        c.choose(3);
        c.theme = Shade::Light;
        c = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        c.back();
        assert!(
            c.solid
                && !c.thick
                && c.app_menu
                && c.buttons == [Btn::Sound]
                && c.theme == Shade::Light
        );
        (c.theme, c.mine) = (perso.theme, perso.mine.clone());
        assert!(c == perso);
        // Tout ce qu'une barre toute prête modifie est bien gardé.
        let (a, b) = (serde_json::to_value(&perso).unwrap(), |i| {
            let mut c = perso.clone();
            c.preset(i);
            serde_json::to_value(&c).unwrap()
        });
        for i in 0..4 {
            for (k, v) in b(i).as_object().unwrap() {
                assert!(a[k] == *v || BAR.contains(&k.as_str()), "{k}")
            }
        }
    }
    /// Le cœur des barres toutes prêtes : on en change sans perdre ce qu'on aime.
    #[test]
    fn les_gouts_suivent() {
        let mut c = Config::default();
        c.choose(2);
        c.mine = None; // celle du premier lancement
        (c.thick, c.solid) = (false, true);
        assert!(c.is_preset(2) && c.touched() == ["densité", "fond"]);
        // « Minimaliste » est déjà compact : le choix y passe inaperçu, sans être oublié.
        c.choose(0);
        assert!(!c.thick && c.solid && c.touched() == ["fond"]);
        c.choose(3);
        assert!(
            !c.thick
                && c.solid
                && c.tray
                && c.buttons.contains(&Btn::Bluetooth)
                && c.mine.is_none()
        );
        c.pristine();
        assert!(c.is_preset(3) && !c.thick && c.labels && !c.solid && c.touched().is_empty());
        c.choose(1);
        assert!(c.thick && !c.solid);
        // Une configuration d'avant, sans mémoire de ses choix : ils se devinent.
        c = Config {
            base: None,
            own: vec![],
            thick: false,
            ..c
        };
        c.choose(2);
        assert!(!c.thick && c.own == ["thick"]);
    }
    #[test]
    fn vieille_config_acceptee() {
        let c: Config = serde_json::from_str(r#"{"city":"Lille"}"#).unwrap();
        assert!(c.city == "Lille" && !c.weather && c.theme == Shade::Auto);
        // Le verre liquide n'existe plus : une configuration qui l'avait choisi revient au fond uni.
        let c: Config = serde_json::from_str(r#"{"glass":true,"split":true}"#).unwrap();
        assert!(c.frost && c.layout() == 3 && c.info_in_pill());
    }
    #[test]
    fn dispositions() {
        let mut c = Config::plain();
        for i in [3, 1, 3, 0, 2, 3, 2, 1, 0] {
            c.set_layout(i);
            assert_eq!(c.layout(), i);
            // Applications, mesures, boutons, pilule : en bas ?
            assert_eq!(
                Slot::FIXED.map(|n| c.low(n)),
                match i {
                    0 => [false; 4],
                    1 => [true, true, true, false],
                    2 => [true; 4],
                    _ => [true, false, false, false],
                },
                "disposition {i}"
            );
            assert_eq!(
                c.info_in_pill(),
                i != 3,
                "les chiffres ne s'affichent que là où on les demande"
            );
            assert!(!c.fused());
        }
        // Un choix fait à la main survit au changement de disposition, sauf s'il n'y a plus de place pour lui.
        c.set_layout(1);
        for (info, after) in [
            (Info::Bar, [Info::Bar; 3]),
            (Info::Pill, [Info::Pill; 3]),
            (Info::Top, [Info::Auto, Info::Top, Info::Auto]),
        ] {
            for (i, want) in after.into_iter().enumerate() {
                let mut c = Config { info, ..c.clone() };
                c.set_layout(i);
                assert_eq!(c.info, want, "{info:?} vers {i}")
            }
        }
        // Barre du bas réduite à la recherche et aux applications.
        c.set_layout(1);
        c.status = Place::Pill;
        assert!(c.layout() == 1 && c.status_in_pill() && c.info_in_pill());
        c.set_layout(2);
        assert!(c.status_in_pill());
    }
    fn dossier(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lucarne-reglages-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("config.json")
    }
    fn json(s: &str) -> Fields {
        serde_json::from_str(s).unwrap()
    }
    fn disque(p: &Path) -> Fields {
        serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
    }
    /// Sans fil d'écriture : l'essai choisit quand le fichier est écrit.
    fn seul(p: &Path) -> File {
        File {
            path: p.into(),
            wait: Default::default(),
            cv: Default::default(),
            writing: Default::default(),
        }
    }

    /// Le fichier de la 0.4, mot pour mot : chaque choix y garde son nom, à l'aller comme au retour.
    #[test]
    fn mots_du_fichier() {
        let m = json(
            r#"{"theme":"sombre","palette":"nord","accent":"250","mode":"cachee","pill_mode":"fixe","info":"haut","status":"encoche","edge":"jamais","motion":"calmes","files_sort":"-date",
            "buttons":["fichiers","outils","reseau","bluetooth","son","batterie","notifs","heure","guide","reglages"],"widgets":["cpu","ram","net","up","temp","disk","weather","todo","event","uptime"],"studio":{"gauche":["media","perf","meteo"],"droite":["ia","ecran","controles"]}}"#,
        );
        let c = read(&m);
        assert!(
            (
                c.theme,
                c.mode,
                c.pill_mode,
                c.info,
                c.status,
                c.edge,
                c.motion
            ) == (
                Shade::Dark,
                Show::Hidden,
                Show::Fixed,
                Info::Top,
                Place::Pill,
                Edge::Never,
                Moves::Calm
            )
        );
        assert!(
            c.accent == Accent::Hue(250)
                && c.palette.id() == "nord"
                && c.files_sort
                    == SortBy {
                        by: Sort::Date,
                        desc: true
                    }
        );
        assert!(
            c.buttons == BUTTONS.map(|b| b.0)
                && c.widgets == WIDGETS.map(|w| w.0)
                && c.studio.left == Module::ALL[..3]
                && c.studio.right == Module::ALL[3..]
        );
        let out = fields(&c);
        for (k, v) in &m {
            assert_eq!(out.get(k), Some(v), "{k}")
        }
    }
    #[test]
    fn valeur_inconnue_ne_coute_qu_elle() {
        let c = read(&json(
            r#"{"mode":"flottante","palette":"futur","delay":null,"accent":"NaN","city":"Lille","solid":true,"widgets":["cpu","lune","temp"]}"#,
        ));
        assert!(
            c.mode == Show::Fixed
                && c.palette == Colors::Wall
                && c.delay == 0.12
                && c.accent == Accent::Auto
        );
        assert!(c.city == "Lille" && c.solid && c.widgets == [Meter::Cpu, Meter::Temp]);
    }
    #[test]
    fn migration() {
        let mut m = json(r#"{"glass":true,"city":"Lille","mine":{"glass":true,"solid":true}}"#);
        migrate(&mut m);
        assert_eq!(
            Value::Object(m.clone()),
            serde_json::json!({"version": VERSION, "city": "Lille", "expert": true, "split": false, "info": "auto", "status": "barre", "notch": false, "hide_taskbar": false, "auto_hide": false, "app_menu": false, "pill_status": true, "buttons": ["reseau", "son", "batterie", "notifs"],
            "mine": {"solid": true, "expert": true, "split": false, "info": "auto", "status": "barre", "notch": false, "hide_taskbar": false, "auto_hide": false, "app_menu": false, "pill_status": true, "buttons": ["reseau", "son", "batterie", "notifs"]}})
        );
        let once = m.clone();
        migrate(&mut m);
        assert_eq!(m, once);
        // Écrit par une Lucarne plus récente : ni son numéro ni ses réglages ne sont perdus.
        let p = dossier("futur");
        std::fs::write(&p, r#"{"version":99,"mode":"flottante","aurore":3}"#).unwrap();
        let f = seul(&p);
        let c = f.first();
        f.push(
            &c,
            &Config {
                city: "Lille".into(),
                ..c.clone()
            },
        );
        assert!(f.write());
        assert_eq!(
            Value::Object(disque(&p)),
            serde_json::json!({"version": 99, "mode": "flottante", "aurore": 3, "city": "Lille"})
        );
        // L'ancien fichier reste à côté quand le numéro change.
        std::fs::write(&p, r#"{"glass":true}"#).unwrap();
        let c = f.first();
        f.push(
            &c,
            &Config {
                solid: true,
                ..c.clone()
            },
        );
        assert!(f.write() && !disque(&p).contains_key("glass"));
        assert_eq!(
            std::fs::read_to_string(p.with_extension("v0.json")).unwrap(),
            r#"{"glass":true}"#
        );
    }
    /// Qui avait déjà Lucarne garde sa barre, et trouve les nouvelles entières s'il en choisit une.
    #[test]
    fn la_barre_d_avant_reste() {
        // Tel que l'écrivait la 0.12 après l'accueil : la barre d'origine n'y figure pas.
        let mut c = read(&json(r#"{"version":2,"welcomed":true}"#));
        assert!(c.status_in_pill() && c.pill_status && !c.app_menu && c.studio.is_empty());
        assert_eq!(c.buttons, [Btn::Net, Btn::Sound, Btn::Battery, Btn::Notifs]);
        for i in [MAC, FLUID, BARE] {
            c.choose(i);
            assert!(c.touched().is_empty(), "{i} : {:?}", c.touched());
        }
        c.back();
        assert!(c.status_in_pill() && c.pill_status && c.studio.is_empty());
    }
    /// Un widget n'a qu'une place. Le ranger, le changer de côté ou relire l'ancienne liste n'en perd ni n'en double aucun.
    #[test]
    fn widgets_ranges() {
        use Module::*;
        let w = |j: &str| read(&json(&format!(r#"{{"version":3,"studio":{j}}}"#))).studio;
        assert_eq!(
            w(r#"["media","perf","media","inconnu"]"#).left,
            [Media, Perf]
        );
        let mut v = w(r#"{"gauche":["media"],"droite":["media","controles"]}"#);
        assert_eq!(
            (v.left.clone(), v.right.clone()),
            (vec![Media], vec![Controls])
        );
        v.put(Perf, Side::Left, 0);
        assert_eq!(v.left, [Perf, Media]);
        v.put(Perf, Side::Left, usize::MAX);
        assert_eq!(v.left, [Media, Perf]);
        // Au clavier, l'encoche n'arrête pas : le dernier de gauche passe premier à droite, et revient.
        v.shift(Perf, true);
        assert_eq!(
            (v.left.clone(), v.right.clone()),
            (vec![Media], vec![Perf, Controls])
        );
        v.shift(Perf, false);
        assert_eq!(
            (v.left.clone(), v.right.clone()),
            (vec![Media, Perf], vec![Controls])
        );
        v.shift(Media, false);
        assert_eq!(v.left, [Media, Perf], "déjà au bout");
        let j = serde_json::to_string(&v).unwrap();
        assert_eq!(w(&j), v);
        // À droite de l'encoche, les boutons du bas montent rejoindre le widget.
        let mut c = Config::plain();
        c.set_layout(1);
        c.lay(Controls, Side::Right, 0);
        assert!(c.status == Place::Top && c.right_top() && !c.low(Slot::Status));
    }
    /// Un voisin tient le verrou : on attend son tour au lieu d'écrire par-dessus lui, sauf au moment de quitter.
    #[test]
    fn verrou_tenu() {
        let p = dossier("verrou");
        let (a, b) = (seul(&p), seul(&p));
        let c = a.first();
        a.push(
            &c,
            &Config {
                solid: true,
                ..c.clone()
            },
        );
        let held = b.lock().unwrap();
        assert!(!a.write() && !p.exists());
        drop(held);
        assert!(a.write() && read(&disque(&p)).solid);
        a.push(
            &c,
            &Config {
                city: "Lille".into(),
                ..c.clone()
            },
        );
        let _held = b.lock().unwrap();
        assert!(a.last() && read(&disque(&p)).city == "Lille");
    }
    /// La barre et les réglages écrivent chacun de leur côté, sans s'être relus.
    #[test]
    fn deux_programmes() {
        let p = dossier("deux");
        let (a, b) = (seul(&p), seul(&p));
        let (ca, cb) = (a.first(), b.first());
        let (na, nb) = (
            Config {
                pinned: vec!["firefox".into()],
                ..ca.clone()
            },
            Config {
                mode: Show::Fixed,
                ..cb.clone()
            },
        );
        a.push(&ca, &na);
        b.push(&cb, &nb);
        assert!(a.write() && b.write());
        let (turn, m) = a.read();
        let c = a.merge(turn, m).unwrap();
        assert!(c.pinned == ["firefox"] && c.mode == Show::Fixed);
        // Ce qui attend ici l'emporte sur ce qu'on relit ; une lecture d'avant l'écriture est refusée.
        a.push(
            &c,
            &Config {
                solid: true,
                ..c.clone()
            },
        );
        let (turn, m) = a.read();
        assert!(a.merge(turn, m.clone()).unwrap().solid);
        assert!(a.write() && a.merge(turn, m).is_none());
        // À moitié tapé dans un éditeur : on garde ce qu'on avait, et l'écriture suivante met la moitié de côté.
        std::fs::write(&p, r#"{"solid": tr"#).unwrap();
        let (turn, m) = a.read();
        let c = a.merge(turn, m).unwrap();
        assert!(c.solid && c.pinned == ["firefox"]);
        a.push(
            &c,
            &Config {
                city: "Lille".into(),
                ..c.clone()
            },
        );
        assert!(
            a.write()
                && read(&disque(&p)).pinned == ["firefox"]
                && p.with_extension("json.bak").exists()
        );
    }
    /// La barre d'origine a changé à la 0.7 : personne ne doit voir la sienne bouger en se mettant à jour.
    #[test]
    fn mise_a_jour_sans_surprise() {
        for old in [
            r#"{"city":"Lille"}"#,
            r#"{"version":1,"guide_seen":true,"layout_seen":true}"#,
        ] {
            let c = read(&json(old));
            let want = Config {
                city: c.city.clone(),
                welcomed: c.welcomed,
                expert: true,
                pill_status: true,
                buttons: vec![Btn::Net, Btn::Sound, Btn::Battery, Btn::Notifs],
                ..Config::plain()
            };
            assert!(
                c == want && c.welcomed == old.contains("guide_seen"),
                "{old}"
            );
        }
        // Une disposition choisie reste la sienne, « Ma barre » aussi.
        let mut c = read(&json(
            r#"{"version":1,"split":true,"notch":true,"status":"haut","guide_seen":true,"mine":{"split":false,"bottom":true}}"#,
        ));
        assert!(c.layout() == 3 && c.welcomed);
        c.expert = false;
        c.back();
        assert!(
            c.layout() == 2 && !c.expert,
            "reprendre sa barre ne touche qu'à la barre"
        );
        // Premier lancement : pas de fichier, rien à migrer, et il en reste ainsi après une première écriture.
        let p = dossier("neuf");
        let f = seul(&p);
        let c = f.first();
        assert!(
            c == Config::default()
                && c.is_preset(MAC)
                && !c.welcomed
                && !c.expert
                && c.touched().is_empty()
        );
        f.push(
            &c,
            &Config {
                welcomed: true,
                ..c.clone()
            },
        );
        assert!(
            f.write()
                && seul(&p).first()
                    == Config {
                        welcomed: true,
                        ..c
                    }
        );
    }
    /// D'où que l'on vienne, une barre toute prête arrive entière : visible ou rappelable, et rien d'allumé sans effet.
    #[test]
    fn barres_sans_contradiction() {
        let mut from = vec![
            Config::plain(),
            Config {
                edge: Edge::Never,
                ..Config::plain()
            },
        ];
        for l in 0..4 {
            let mut c = Config {
                solid: true,
                ..Config::plain()
            };
            c.set_layout(l);
            (c.info, c.status, c.edge) = (Info::Bar, Place::Pill, Edge::Never);
            from.push(c)
        }
        for f in from {
            for (i, name, ..) in PRESETS {
                let mut c = f.clone();
                c.preset(i);
                let same = {
                    let mut d = Config::plain();
                    d.preset(i);
                    (d.layout(), d.info, d.status, d.mode, d.motion)
                };
                assert!(
                    (c.layout(), c.info, c.status, c.mode, c.motion) == same,
                    "{name} dépend de ce qui précède"
                );
                assert!(
                    c.edge != Edge::Never && c.hide_taskbar && c.tray && c.show_apps,
                    "{name}"
                );
                assert!(c.preset_now() == Some(i), "{name}");
            }
        }
    }
    #[test]
    fn astuces_qui_se_taisent() {
        let mut c = Config::default();
        assert!(c.tip_due(Tip::Search));
        for _ in 0..Tip::ENOUGH {
            c.tip_seen(Tip::Search)
        }
        assert!(!c.tip_due(Tip::Search) && c.tip_due(Tip::Hub));
        c.tip_done(Tip::Hub);
        c.tip_seen(Tip::Hub);
        assert!(!c.tip_due(Tip::Hub));
        assert!(read(&fields(&c)) == c, "retenues dans le fichier");
        c.hints = false;
        assert!(!c.tip_due(Tip::Edge));
    }
    /// Huit programmes écrivent en même temps : aucun réglage ne se perd.
    #[test]
    fn ecritures_simultanees() {
        let p = dossier("foule");
        let base = Config::default();
        let change: [fn(&mut Config); 8] = [
            |c| c.solid = true,
            |c| c.center = false,
            |c| c.thick = false,
            |c| c.zoom = 1.4,
            |c| c.labels = true,
            |c| c.lyrics = true,
            |c| c.split = true,
            |c| c.edge = Edge::Wide,
        ];
        std::thread::scope(|t| {
            for f in change {
                let (p, base) = (&p, &base);
                t.spawn(move || {
                    let x = seul(p);
                    let mut c = base.clone();
                    f(&mut c);
                    for _ in 0..20 {
                        x.push(base, &c);
                        while !x.write() {}
                    }
                });
            }
        });
        let mut want = base.clone();
        for f in change {
            f(&mut want)
        }
        assert!(read(&disque(&p)) == want);
    }
}
