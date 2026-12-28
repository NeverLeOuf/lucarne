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
/// Le toucher des sons : curseurs, notifications, codes, minuteur.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Feel {
    /// Ronds et lointains.
    #[default]
    #[serde(rename = "soie")]
    Silk,
    /// Secs et boisés, sous le doigt.
    #[serde(rename = "tactile")]
    Tactile,
    #[serde(rename = "silencieux")]
    Silent,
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

/// Côté de la barre où vit un module du Widget Studio.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Side {
    #[default]
    #[serde(rename = "gauche")]
    Left,
    #[serde(rename = "droite")]
    Right,
}

/// Un module des îlots, réorganisable dans le Widget Studio ou directement sur la barre.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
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
    /// Répartition naturelle : Média à gauche avec l'application active ; Perf, Météo, IA, Temps d'écran et Contrôles à droite.
    pub fn default_side(self) -> Side {
        match self {
            Module::Media => Side::Left,
            Module::Perf | Module::Weather | Module::Ai | Module::ScreenTime | Module::Controls => {
                Side::Right
            }
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Module::Media => "Média",
            Module::Perf => "Performances",
            Module::Weather => "Météo & Agenda",
            Module::Ai => "Activité IA",
            Module::ScreenTime => "Temps d'écran",
            Module::Controls => "Contrôles",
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

/// Une étape du parcours qui suit l'accueil.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Step {
    #[serde(rename = "journee")]
    Day,
    #[serde(rename = "telephone")]
    Phone,
    #[serde(rename = "ia")]
    Ai,
}
impl Step {
    pub const ALL: [Step; 3] = [Step::Day, Step::Phone, Step::Ai];
}
/// Ce qu'on y a répondu.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    #[serde(rename = "fait")]
    Done,
    /// Remise, et quand (secondes Unix).
    #[serde(rename = "plus_tard")]
    Later(i64),
    /// Remise, et déjà rappelée une fois.
    #[serde(rename = "rappele")]
    Reminded,
    #[serde(rename = "jamais")]
    Never,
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
    pub top_strip: bool, // bandeau supérieur continu intégrant l'encoche et les widgets (dock bas flottant)
    pub center: bool,    // icônes au centre (dispositions séparées)
    pub thick: bool,     // grandes icônes en bas
    pub auto_hide: bool, // la barre du système a été rangée par le choix d'une disposition
    pub edge: Edge,      // où le bord appelle la barre
    pub font: crate::fonts::Face,
    pub feel: Feel,
    pub feel_volume: f32, // des sons de Lucarne, de 0 à 1
    pub zoom: f32,        // taille de toute l'interface
    pub motion: Moves,
    pub pace: f32,                     // vitesse des animations
    pub live: bool,                    // micro et caméra en service signalés dans la pilule
    pub gauges: bool,                  // courbe et anneaux à côté des mesures
    pub welcomed: bool,                // l'accueil du premier lancement est passé
    pub setup: BTreeMap<Step, Answer>, // réponses au parcours de l'accueil
    pub expert: bool,                  // tous les réglages, au lieu de l'essentiel
    pub hints: bool,                   // astuces à la première utilisation
    pub learned: BTreeMap<Tip, u8>,    // combien de fois chacune a été vue, ou `Tip::DONE`
    pub tried: String,                 // lettres du guide déjà essayées
    pub screens: bool,                 // une barre sur chaque écran (Linux)
    pub notch: bool,                   // pilule en forme d'encoche
    pub tray: bool,                    // icônes de notification
    pub app_menu: bool,                // nom et menus de l'application active dans la barre
    pub previews: bool,                // miniatures au survol
    pub middle_close: bool,            // clic du milieu : ferme au lieu de rouvrir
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
    #[serde(deserialize_with = "known")]
    pub studio: Vec<Module>,
    #[serde(default)]
    pub studio_sides: BTreeMap<Module, Side>,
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
    /// Côté effectif d'un module : choix explicite de l'utilisateur, sinon répartition naturelle Gauche/Droite.
    pub fn module_side(&self, m: Module) -> Side {
        self.studio_sides
            .get(&m)
            .copied()
            .unwrap_or_else(|| m.default_side())
    }
    /// Modules actifs assignés à un côté donné (Gauche ou Droite), dans l'ordre choisi.
    pub fn studio_on(&self, side: Side) -> Vec<Module> {
        self.studio
            .iter()
            .copied()
            .filter(|&m| self.module_side(m) == side)
            .collect()
    }
    /// L'îlot de gauche est en haut : les mesures, les widgets modulaires de gauche, ou le nom de l'application comme sur Mac.
    pub fn side_top(&self) -> bool {
        self.info_top()
            || (self.split
                && (self.app_menu || !self.studio_on(Side::Left).is_empty())
                && self.info_in_pill())
    }
    /// Bandeau supérieur continu en verre dépoli intégrant l'encoche vivante et les widgets gauche/droite.
    pub fn top_bar_continuous(&self) -> bool {
        self.top_strip && self.split && (self.status_top() || self.side_top() || !self.low_pill())
    }
    /// La barre pleine passe sous l'encoche : celle-ci s'y fond au lieu d'y dessiner un deuxième fond.
    pub fn fused(&self) -> bool {
        self.top_bar_continuous()
            || (self.solid && (!self.split || self.status_top() || self.side_top()))
    }
    /// Bord d'un îlot. Vrai : en bas. Une bulle suit l'îlot qui l'appelle : à lui de répondre.
    pub fn low(&self, i: Slot) -> bool {
        match i {
            Slot::Meters => self.low_main() && !self.side_top(),
            Slot::Status => self.low_main() && !self.status_top(),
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
    /// La barre du haut reste-t-elle toujours visible (hors plein écran) ?
    pub fn top_pinned(&self) -> bool {
        if self.split {
            self.pill_mode == Show::Fixed
        } else {
            !self.bottom && self.mode == Show::Fixed
        }
    }
    /// Bascule limpide entre barre du haut toujours visible et mode Auto réactif sur tout le bord haut.
    pub fn set_top_pinned(&mut self, keep: bool) {
        let next = if keep { Show::Fixed } else { Show::Dodge };
        if self.split {
            self.pill_mode = next;
        } else {
            self.mode = next;
        }
        if !keep && self.edge == Edge::Never {
            self.edge = Edge::Smart;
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
        (self.mode, self.pill_mode) = Self::rule(i);
        self.buttons = if i == PRO {
            vec![
                Btn::Files,
                Btn::Tools,
                Btn::Net,
                Btn::Bluetooth,
                Btn::Sound,
                Btn::Battery,
                Btn::Notifs,
                Btn::Clock,
            ]
        } else {
            // L'heure ne se lit qu'à un endroit : dans l'encoche, sauf en façon Mac.
            let mut v = MINIMAL.to_vec();
            v.retain(|b| i != FLUID || *b != Btn::Clock);
            v
        };
        // Modules du Widget Studio adaptés à chaque style (« zéro trifouillage »).
        self.studio_sides.clear();
        self.studio = match i {
            PRO => {
                self.studio_sides.insert(Module::Media, Side::Left);
                self.studio_sides.insert(Module::Perf, Side::Left);
                self.studio_sides.insert(Module::Weather, Side::Right);
                self.studio_sides.insert(Module::ScreenTime, Side::Right);
                self.studio_sides.insert(Module::Ai, Side::Right);
                vec![
                    Module::Media,
                    Module::Perf,
                    Module::Weather,
                    Module::ScreenTime,
                    Module::Ai,
                ]
            }
            _ => vec![],
        };
        // La barre du système est rangée : ses applications en arrière-plan doivent se retrouver quelque part.
        // L'encoche centrale reste dédiée aux activités vivantes ; les statuts permanents vivent à droite.
        (
            self.notch,
            self.solid,
            self.top_strip,
            self.show_apps,
            self.pill_status,
            self.tray,
        ) = (true, false, i == PRO || i == MAC, true, false, true);
        // « Pro » se lit comme une barre des tâches : compacte, à gauche, une fenêtre par bouton.
        (self.thick, self.center, self.labels, self.app_menu) =
            (i == FLUID || i == MAC, i != PRO, i == PRO, i == MAC);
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
    /// Quand se montrent les barres (bas, haut) d'une barre toute prête : toujours là si le haut porte des informations, effacées
    /// devant une fenêtre sinon. Le haut de l'écran appartient aux onglets.
    fn rule(i: usize) -> (Show, Show) {
        match i {
            BARE => (Show::Dodge, Show::Dodge),
            FLUID => (Show::Fixed, Show::Dodge),
            _ => (Show::Fixed, Show::Fixed),
        }
    }
    /// Des modules posés en haut de l'écran.
    pub fn widgets_top(&self) -> bool {
        self.split && !self.studio.is_empty()
    }
    /// Change les modules de la barre. Les premiers posés en haut la rendent toujours visible ; les derniers retirés lui
    /// rendent la règle d'où l'on vient. Entre les deux, le choix fait à la main reste.
    pub fn arrange(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.widgets_top();
        f(self);
        match (was, self.widgets_top()) {
            (false, true) => self.pill_mode = Show::Fixed,
            (true, false) => {
                self.pill_mode = self
                    .base
                    .filter(|i| *i < PRESETS.len())
                    .map_or(Show::Dodge, |i| Self::rule(i).1)
            }
            _ => {}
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
                c.app_menu,
            )
        };
        // Des modules en haut l'y gardent visible ; « Minimaliste » s'est longtemps cachée tout à fait.
        let now = (self.mode, self.pill_mode);
        let seen = now == Self::rule(i)
            || (self.widgets_top() && now == (Self::rule(i).0, Show::Fixed))
            || (i == BARE && now == (Show::Hidden, Show::Hidden));
        seen && shape(&self.pure(i)) == shape(self)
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
        TASTES
            .iter()
            .map(|t| t.0)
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
        // Des modules choisis un par un sont aussi une composition : « Reprendre » les rend.
        let composed = match self.preset_now() {
            Some(i) => !self.studio.is_empty() && self.studio != self.pure(i).studio,
            None => true,
        };
        if composed {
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
    /// Retient une réponse. Déjà rappelée, une étape remise de nouveau ne le sera plus.
    pub fn answer(&mut self, s: Step, a: Answer) {
        let again = self.setup.get(&s) == Some(&Answer::Reminded);
        if !(again && matches!(a, Answer::Later(_))) {
            self.setup.insert(s, a);
        }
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
        FLUID,
        "Lucarne",
        "L'essentiel, et rien de trop",
        "Une encoche qui s'écarte devant tes fenêtres, ta journée dedans, tes applications en bas. Le reste vient quand il sert.",
    ),
    (
        PRO,
        "Productivité Pro",
        "Poste de pilotage",
        "Média et performances à gauche, encoche au centre, météo, temps d'écran, quotas IA et statuts à droite, fenêtres titrées en bas.",
    ),
    (
        MAC,
        "Façon Mac",
        "Comme sur un MacBook",
        if cfg!(target_os = "linux") {
            "Nom et menus d'app à gauche, encoche vivante au centre, statuts indépendants à droite, dock fluide en bas."
        } else {
            "Nom de l'application à gauche, encoche vivante au centre, statuts indépendants à droite, dock fluide en bas."
        },
    ),
    (
        BARE,
        "Minimaliste",
        "L'écran rien qu'à toi",
        "100 % de place pour tes fenêtres : la barre s'efface dès que l'une d'elles l'approche. Touche le bord pour la rappeler.",
    ),
];
pub const BARE: usize = 0;
pub const FLUID: usize = 1;
pub const MAC: usize = 2;
pub const PRO: usize = 3;
/// Ce qui relève du goût, et son nom : une barre toute prête le propose, un choix fait à la main l'emporte.
const TASTES: [(&str, &str); 13] = [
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
const BAR: [&str; 28] = [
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
    "studio",
    "studio_sides",
    "notch",
    "center",
    "solid",
    "top_strip",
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
/// Au premier lancement, la plus belle, sans rien à régler.
impl Default for Config {
    fn default() -> Self {
        let mut c = Self::plain();
        c.preset(FLUID);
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
            top_strip: false,
            center: true,
            thick: true,
            auto_hide: false,
            edge: Edge::Smart,
            font: Default::default(),
            feel: Default::default(),
            feel_volume: 0.6,
            zoom: 1.2,
            screens: true,
            motion: Moves::Auto,
            pace: 1.0,
            live: true,
            gauges: true,
            welcomed: false,
            setup: BTreeMap::new(),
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
            studio: vec![],
            studio_sides: BTreeMap::new(),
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
const STEPS: [fn(&mut Fields); 5] = [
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
    // 2 → 3 : encoche vivante et Widget Studio. Les préférences existantes restent intactes.
    |_| {},
    // 3 → 4 : Signature Smooth arrive avec bandeau supérieur continu, Média et Météo pré-posés. Les fichiers existants gardent leurs réglages.
    |m| {
        if !m.is_empty() {
            m.entry("studio").or_insert(serde_json::json!([]));
            m.entry("top_strip").or_insert(false.into());
        }
    },
    // 4 → 5 : la barre d'origine s'allège. Qui avait la précédente la garde telle quelle.
    |m| {
        if m.is_empty() {
            return;
        }
        for (k, v) in [
            ("pill_mode", "fixe".into()),
            ("top_strip", true.into()),
            ("studio", serde_json::json!(["media", "meteo"])),
            (
                "buttons",
                serde_json::json!(["reseau", "bluetooth", "son", "batterie", "notifs", "heure"]),
            ),
        ] {
            m.entry(k).or_insert(v);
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
        // Une autre barre toute prête s'écrit entière : aucun ancien réglage du fichier ne lui survit.
        let whole = old.base != new.base;
        let old = fields(old);
        let mut w = self.wait();
        w.patch.extend(
            fields(new)
                .into_iter()
                .filter(|(k, v)| old.get(k) != Some(v) || (whole && BAR.contains(&k.as_str()))),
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
            "buttons":["fichiers","outils","reseau","bluetooth","son","batterie","notifs","heure","guide","reglages"],"widgets":["cpu","ram","net","up","temp","disk","weather","todo","event","uptime"],"studio":["media","perf","meteo","ia","ecran","controles"]}"#,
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
                && c.studio == Module::ALL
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
            serde_json::json!({"version": VERSION, "city": "Lille", "expert": true, "split": false, "info": "auto", "status": "barre", "notch": false, "hide_taskbar": false, "auto_hide": false, "studio": [], "top_strip": false, "pill_mode": "fixe", "buttons": MINIMAL,
            "mine": {"solid": true, "expert": true, "split": false, "info": "auto", "status": "barre", "notch": false, "hide_taskbar": false, "auto_hide": false, "studio": [], "top_strip": false, "pill_mode": "fixe", "buttons": MINIMAL}})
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
        // La barre d'origine de la 0.18 reste celle de qui l'avait.
        let c = read(&json(r#"{"version":4,"city":"Lille"}"#));
        assert!(
            c.pill_mode == Show::Fixed
                && c.top_strip
                && c.studio == [Module::Media, Module::Weather]
                && c.buttons == MINIMAL
        );
        // Premier lancement : pas de fichier, rien à migrer, et il en reste ainsi après une première écriture.
        let p = dossier("neuf");
        let f = seul(&p);
        let c = f.first();
        assert!(
            c == Config::default()
                && c.is_preset(FLUID)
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
    /// La visibilité suit la barre choisie, et les modules posés en haut, sans jamais rester sur un ancien réglage.
    #[test]
    fn visibilite_de_chaque_barre() {
        let want = [
            (BARE, Show::Dodge, Show::Dodge),
            (FLUID, Show::Fixed, Show::Dodge),
            (MAC, Show::Fixed, Show::Fixed),
            (PRO, Show::Fixed, Show::Fixed),
        ];
        for stuck in [Show::Dodge, Show::Hidden, Show::Fixed] {
            for (i, low, top) in want {
                let mut c = Config::default();
                (c.mode, c.pill_mode) = (stuck, stuck);
                c.choose(i);
                assert_eq!((c.mode, c.pill_mode), (low, top), "{i} après {stuck:?}");
                // La même, choisie de nouveau, revient aussi à sa règle.
                (c.mode, c.pill_mode) = (stuck, stuck);
                c.choose(i);
                assert_eq!((c.mode, c.pill_mode), (low, top));
            }
        }
        let mut c = Config::default();
        c.choose(FLUID);
        c.arrange(|c| c.studio.push(Module::Media));
        assert!(c.pill_mode == Show::Fixed && c.is_preset(FLUID));
        c.set_top_pinned(false);
        c.arrange(|c| c.studio.push(Module::Weather));
        assert!(c.pill_mode == Show::Dodge, "un choix à la main reste");
        c.set_top_pinned(true);
        c.arrange(|c| c.studio.clear());
        assert!(
            c.pill_mode == Show::Dodge,
            "plus de module : retour à la règle"
        );
        // Une composition n'est pas perdue en rappelant la barre d'origine.
        c.arrange(|c| c.studio.push(Module::Media));
        c.choose(FLUID);
        assert!(c.studio.is_empty() && c.pill_mode == Show::Dodge);
        c.back();
        assert!(c.studio == [Module::Media] && c.pill_mode == Show::Fixed);
    }
    /// Le fichier a gardé un ancien réglage que la mémoire n'a pas vu : choisir une barre toute prête l'emporte quand même.
    #[test]
    fn une_barre_choisie_ecrase_le_fichier() {
        let p = dossier("barre-choisie");
        let f = seul(&p);
        let mut old = Config::default();
        old.choose(FLUID);
        let mut new = old.clone();
        new.choose(MAC);
        std::fs::write(&p, r#"{"version":5,"mode":"cachee","city":"Lille"}"#).unwrap();
        f.push(&old, &new);
        assert!(f.write());
        let c = seul(&p).first();
        assert!(c.mode == Show::Fixed && c.is_preset(MAC) && c.city == "Lille");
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
