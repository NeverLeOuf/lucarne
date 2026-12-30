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
/// Une barre complète : ce qui se montre, où, et à quelle taille. On choisit un tout, on ne l'assemble pas.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Style {
    /// L'encoche en haut, les applications en bas.
    #[default]
    #[serde(rename = "lucarne")]
    Lucarne,
    /// La barre des menus en haut, un dock détaché en bas.
    #[serde(rename = "mac")]
    Mac,
    /// Trois îlots de verre sur une seule rangée, en bas ou en haut.
    #[serde(rename = "pro")]
    Pro,
}
impl Style {
    /// Nom, promesse, détail : dans l'ordre où ils sont proposés.
    pub const ALL: [(Style, &str, &str); 3] = [
        (
            Style::Lucarne,
            "Lucarne",
            "Une encoche en haut, tes applications en bas. Les deux s'effacent devant une fenêtre et reviennent au bord.",
        ),
        (
            Style::Mac,
            "Façon Mac",
            if cfg!(target_os = "linux") {
                "Les menus de l'application, l'encoche et l'état du PC sur une fine barre en haut ; un grand dock en bas."
            } else {
                "Le nom de l'application, l'encoche et l'état du PC sur une fine barre en haut ; un grand dock en bas."
            },
        ),
        (
            Style::Pro,
            "Îlots flottants",
            "Une seule rangée, détachée du bord : trois îlots de verre teintés par ton fond d'écran. Applications, heure, état du PC.",
        ),
    ];
}
/// Où se tiennent les îlots flottants.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Edge {
    #[default]
    #[serde(rename = "bas")]
    Bottom,
    #[serde(rename = "haut")]
    Top,
}
/// Quand une barre se montre.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Show {
    /// S'efface devant une fenêtre ; le bord la rappelle.
    #[serde(rename = "esquive", alias = "cachee")]
    Dodge,
    /// Toujours visible (s'efface uniquement devant un plein écran).
    #[default]
    #[serde(rename = "fixe")]
    Fixed,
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
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    pub style: Style,
    pub edge: Edge,      // des îlots flottants
    pub mode: Show,      // la barre du bas, ou les îlots flottants
    pub pill_mode: Show, // l'encoche, et ce qui l'entoure
    pub notch: bool,     // soudée au bord ; sinon, une pilule
    pub corner: bool,    // réseau, son, batterie et notifications en haut à droite
    pub theme: Shade,
    pub palette: Colors,
    pub font: crate::fonts::Face,
    pub frost: bool, // verre dépoli au lieu d'un fond uni
    pub sounds: bool,
    pub motion: Moves,
    pub zoom: f32,       // taille de toute l'interface
    pub hub_hover: bool, // l'encoche s'ouvre au survol
    pub magnet: bool,    // et dès qu'un glisser-déposer commence
    pub hide_taskbar: bool,
    pub screens: bool,    // une barre sur chaque écran (Linux)
    pub desks_auto: bool, // un bureau vide toujours prêt, les vides de trop retirés
    pub city: String,
    pub weather: bool,
    pub lyrics: bool,
    pub updates: bool, // cherche une nouvelle version une fois par jour (Windows)
    pub clipboard: bool,
    pub share: bool, // échanges avec le téléphone ; éteint, rien n'écoute sur le réseau
    pub notifications: bool,
    pub vault: bool,        // le coffre propose le code quand une page le demande
    pub headset: bool,      // le son passe sur le casque Bluetooth qui se connecte
    pub agents_awake: bool, // pas de veille tant qu'un agent IA travaille
    pub pinned: Vec<String>,
    pub roots: Vec<PathBuf>,
    pub welcomed: bool,                // l'accueil du premier lancement est passé
    pub setup: BTreeMap<Step, Answer>, // réponses au parcours de l'accueil
    pub learned: BTreeMap<Tip, u8>,    // combien de fois chaque astuce a été vue, ou `Tip::DONE`
}
/// Au premier lancement, la plus belle, sans rien à régler.
impl Default for Config {
    fn default() -> Self {
        Self {
            style: Style::Lucarne,
            edge: Edge::Bottom,
            mode: Show::Dodge,
            pill_mode: Show::Dodge,
            notch: true,
            corner: true,
            theme: Shade::Auto,
            palette: Colors::Wall,
            font: Default::default(),
            frost: true,
            sounds: true,
            motion: Moves::Auto,
            zoom: 1.2,
            hub_hover: true,
            magnet: true,
            hide_taskbar: true,
            screens: true,
            desks_auto: false,
            city: String::new(),
            weather: false,
            lyrics: false,
            updates: true,
            clipboard: true,
            share: false,
            notifications: true,
            vault: false,
            headset: true,
            agents_awake: true,
            pinned: vec![],
            roots: vec![],
            welcomed: false,
            setup: BTreeMap::new(),
            learned: BTreeMap::new(),
        }
    }
}
impl Config {
    /// Change de style. Lucarne laisse l'écran entier aux fenêtres ; les deux autres portent des informations qu'on lit d'un
    /// coup d'œil, elles restent.
    pub fn wear(&mut self, s: Style) {
        self.style = s;
        let show = if s == Style::Lucarne {
            Show::Dodge
        } else {
            Show::Fixed
        };
        (self.mode, self.pill_mode) = (show, show);
    }
    /// Une bande pleine court d'un côté à l'autre de l'écran, l'encoche posée dessus.
    pub fn strip(&self) -> bool {
        self.style == Style::Mac
    }
    /// Un dock détaché du bord, aux grandes icônes nues.
    pub fn dock(&self) -> bool {
        self.style == Style::Mac
    }
    /// Tout tient sur une rangée d'îlots, d'un seul côté de l'écran.
    pub fn single(&self) -> bool {
        self.style == Style::Pro
    }
    /// L'encoche tient au bord de l'écran, au lieu de flotter.
    pub fn welded(&self) -> bool {
        match self.style {
            Style::Lucarne => self.notch,
            Style::Mac => true,
            Style::Pro => false,
        }
    }
    /// L'état du PC à droite : au choix avec l'encoche seule, toujours ailleurs.
    pub fn corners(&self) -> bool {
        self.corner || self.style != Style::Lucarne
    }
    /// L'heure au bout de la barre des menus, là où un Mac la montre. Ailleurs, l'encoche la porte.
    pub fn clock_in_status(&self) -> bool {
        self.style == Style::Mac
    }
    /// Les menus de l'application active quittent sa fenêtre.
    pub fn app_menu(&self) -> bool {
        self.style == Style::Mac
    }
    /// Les applications et leurs panneaux vivent en bas, le reste en haut ; les îlots flottants mettent tout du même côté. Une bulle
    /// suit l'îlot qui l'appelle : à lui de répondre.
    pub fn low(&self, i: Slot) -> bool {
        if self.single() {
            self.edge == Edge::Bottom
        } else {
            matches!(i, Slot::Dock | Slot::Bubble)
        }
    }
    /// Quand se montre ce qui vit à ce bord.
    pub fn show(&self, low: bool) -> Show {
        if low || self.single() {
            self.mode
        } else {
            self.pill_mode
        }
    }
    /// Les îlots d'un bord : leur distance au bord de l'écran, et leur hauteur.
    pub fn row(&self, low: bool) -> (f32, f32) {
        match (self.style, low) {
            (Style::Lucarne, true) => (6.0, 48.0),
            (Style::Lucarne, false) => (6.0, 36.0),
            (Style::Mac, true) => (8.0, 60.0),
            (Style::Mac, false) => (0.0, 32.0),
            (Style::Pro, _) => (8.0, 44.0),
        }
    }
    /// L'encoche fermée, comptée de même.
    pub fn pill_row(&self) -> (f32, f32) {
        self.row(false)
    }
    /// Hauteur des applications.
    pub fn bar_h(&self) -> f32 {
        self.row(true).1
    }
    /// Ce qu'un bord occupe, marges comprises ; rien au bord opposé aux îlots flottants.
    pub fn band(&self, low: bool) -> f32 {
        let (y, h) = self.row(low);
        if self.single() && low != self.low(Slot::Dock) {
            0.0
        } else {
            2.0 * y + h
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
        Pace { kind, speed: 1.15 }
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
        self.learned.get(&t).is_none_or(|n| *n < Tip::ENOUGH)
    }
    pub fn zoom(&self) -> f32 {
        if self.zoom.is_finite() {
            self.zoom.clamp(0.8, 2.0)
        } else {
            1.0
        }
    }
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
/// Une étape par version du fichier ; en ajouter une suffit.
const STEPS: [fn(&mut Fields); 6] = [
    // 0 → 3 : elles posaient les valeurs d'origine de barres qu'on composait soi-même. La dernière étape n'en a plus besoin.
    |_| {},
    |m| {
        if let Some(v) = m.remove("guide_seen") {
            m.insert("welcomed".into(), v);
        }
    },
    |_| {},
    |_| {},
    |_| {},
    // 5 → 6 : des dizaines de réglages deviennent trois styles. Chacun garde celui qui ressemble le plus à sa barre, et les
    // choix qui existent encore. L'ancien fichier reste à côté, sous le nom config.v5.json.
    |m| {
        let is = |m: &Fields, k: &str, v: Value| m.get(k) == Some(&v);
        if m.is_empty() {
            return;
        }
        let style = if is(m, "app_menu", true.into()) {
            Style::Mac
        } else if is(m, "labels", true.into()) {
            Style::Pro
        } else {
            Style::Lucarne
        };
        // L'encoche restait là, sauf choix contraire : elle continue.
        m.entry("pill_mode").or_insert("fixe".into());
        for (k, v) in [
            ("style", serde_json::to_value(style).unwrap_or_default()),
            ("corner", (!is(m, "buttons", Value::Array(vec![]))).into()),
            ("sounds", (!is(m, "feel", "silencieux".into())).into()),
        ] {
            m.insert(k.into(), v);
        }
        m.retain(|k, _| !GONE.contains(&k.as_str()))
    },
];
/// Réglages que plus rien ne lit.
const GONE: [&str; 54] = [
    "accent",
    "app_menu",
    "auto_hide",
    "base",
    "bottom",
    "buttons",
    "center",
    "delay",
    "discreet",
    "edge",
    "expert",
    "feel",
    "feel_volume",
    "files_asked",
    "files_default",
    "files_favs",
    "files_grid",
    "files_hidden",
    "files_preview",
    "files_sizes",
    "files_sort",
    "gauges",
    "glass",
    "hints",
    "info",
    "labels",
    "layout_seen",
    "liquid",
    "live",
    "mcp",
    "middle_close",
    "mine",
    "opacity",
    "own",
    "pace",
    "peek",
    "pill_status",
    "previews",
    "rhythm",
    "show_apps",
    "show_date",
    "solid",
    "split",
    "status",
    "studio",
    "studio_sides",
    "thick",
    "tint",
    "top_strip",
    "tray",
    "tried",
    "widgets",
    "github",
    "mcp_allow",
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
        step(m)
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
        // Un autre style s'écrit entier : aucun ancien réglage du fichier ne lui survit.
        let whole = old.style != new.style;
        let old = fields(old);
        let mut w = self.wait();
        w.patch.extend(fields(new).into_iter().filter(|(k, v)| {
            old.get(k) != Some(v) || (whole && ["style", "mode", "pill_mode"].contains(&k.as_str()))
        }));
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
        // Au moment de quitter, le système ne laisse qu'un instant.
        let lock = self.lock(Duration::from_millis(if last { 250 } else { 2000 }));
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
    fn lock(&self, wait: Duration) -> Result<Option<std::fs::File>, ()> {
        let _ = self.path.parent().map(std::fs::create_dir_all);
        let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.path.with_extension("lock"))
        else {
            return Ok(None);
        };
        let end = Instant::now() + wait;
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
    /// Un style change la barre, jamais les goûts ; et il se montre tel qu'annoncé, d'où qu'on vienne.
    #[test]
    fn trois_styles() {
        for (style, show, places) in [
            (Style::Lucarne, Show::Dodge, [true, false, false, false]),
            (Style::Mac, Show::Fixed, [true, false, false, false]),
            (Style::Pro, Show::Fixed, [true; 4]),
        ] {
            let mut c = Config {
                pinned: vec!["a".into()],
                theme: Shade::Light,
                zoom: 1.4,
                city: "Lille".into(),
                corner: false,
                ..Default::default()
            };
            c.wear(style);
            assert_eq!((c.style, c.mode, c.pill_mode), (style, show, show));
            assert_eq!(Slot::FIXED.map(|n| c.low(n)), places);
            assert_eq!(c.app_menu(), style == Style::Mac);
            assert!(!c.corner && c.corners() == (style != Style::Lucarne));
            // Un seul bord occupé par les îlots flottants, celui qu'on a choisi.
            for (edge, low) in [(Edge::Bottom, true), (Edge::Top, false)] {
                c.edge = edge;
                let empty = c.band(!low) == 0.0;
                assert!(c.band(low) > 0.0 && empty == (style == Style::Pro));
            }
            assert!(
                c.pinned == ["a"] && c.theme == Shade::Light && c.zoom == 1.4 && c.city == "Lille"
            );
        }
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

    /// Chaque mot du fichier garde son sens, à l'aller comme au retour.
    #[test]
    fn mots_du_fichier() {
        let m = json(
            r#"{"version":6,"style":"mac","theme":"sombre","palette":"encre","mode":"esquive","pill_mode":"fixe","motion":"calmes","font":"systeme","frost":false,"sounds":false}"#,
        );
        let c = read(&m);
        assert!(
            (c.style, c.theme, c.mode, c.pill_mode, c.motion)
                == (
                    Style::Mac,
                    Shade::Dark,
                    Show::Dodge,
                    Show::Fixed,
                    Moves::Calm
                )
        );
        assert!(c.palette.id() == "encre" && c.font == crate::fonts::Face::System);
        assert!(!c.frost && !c.sounds);
        let out = fields(&c);
        for (k, v) in &m {
            assert_eq!(out.get(k), Some(v), "{k}")
        }
    }
    #[test]
    fn valeur_inconnue_ne_coute_qu_elle() {
        let c = read(&json(
            r#"{"version":6,"mode":"flottante","palette":"nord","zoom":null,"font":"Comic Sans","city":"Lille","notch":false}"#,
        ));
        assert!(c.mode == Show::Dodge && c.palette == Colors::Wall && c.zoom == 1.2);
        assert!(c.font == crate::fonts::Face::Inter && c.city == "Lille" && !c.notch);
    }
    #[test]
    fn migration() {
        // Une barre composée à la main devient le style qui lui ressemble ; les goûts restent, le reste s'en va.
        for (old, style, corner, sounds) in [
            (
                r#"{"glass":true,"city":"Lille"}"#,
                Style::Lucarne,
                true,
                true,
            ),
            (
                r#"{"version":5,"city":"Lille","app_menu":true,"labels":true,"feel":"soie"}"#,
                Style::Mac,
                true,
                true,
            ),
            (
                r#"{"version":5,"city":"Lille","labels":true,"tint":0.4,"buttons":["son"]}"#,
                Style::Pro,
                true,
                true,
            ),
            (
                r#"{"version":5,"city":"Lille","buttons":[],"feel":"silencieux","mine":{"notch":true}}"#,
                Style::Lucarne,
                false,
                false,
            ),
        ] {
            let mut m = json(old);
            migrate(&mut m);
            let c = read(&m);
            assert_eq!(
                (c.style, c.corner, c.sounds),
                (style, corner, sounds),
                "{old}"
            );
            assert!(c.city == "Lille" && c.pill_mode == Show::Fixed);
            assert!(GONE.iter().all(|k| !m.contains_key(*k)), "{m:?}");
            let known = fields(&Config::default());
            assert!(m.keys().all(|k| known.contains_key(k)), "{m:?}");
            let once = m.clone();
            migrate(&mut m);
            assert_eq!(m, once);
        }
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
                notch: false,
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
                notch: false,
                ..c.clone()
            },
        );
        let held = b.lock(Duration::ZERO).unwrap();
        assert!(!a.write() && !p.exists());
        drop(held);
        assert!(a.write() && !read(&disque(&p)).notch);
        a.push(
            &c,
            &Config {
                city: "Lille".into(),
                ..c.clone()
            },
        );
        let _held = b.lock(Duration::ZERO).unwrap();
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
                notch: false,
                ..c.clone()
            },
        );
        let (turn, m) = a.read();
        assert!(!a.merge(turn, m.clone()).unwrap().notch);
        assert!(a.write() && a.merge(turn, m).is_none());
        // À moitié tapé dans un éditeur : on garde ce qu'on avait, et l'écriture suivante met la moitié de côté.
        std::fs::write(&p, r#"{"notch": tr"#).unwrap();
        let (turn, m) = a.read();
        let c = a.merge(turn, m).unwrap();
        assert!(!c.notch && c.pinned == ["firefox"]);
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
    #[test]
    fn premier_lancement() {
        // Premier lancement : pas de fichier, rien à migrer, et il en reste ainsi après une première écriture.
        let p = dossier("neuf");
        let f = seul(&p);
        let c = f.first();
        assert!(c == Config::default() && !c.welcomed);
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
    /// Le fichier a gardé un ancien réglage que la mémoire n'a pas vu : choisir un style l'emporte quand même.
    #[test]
    fn une_barre_choisie_ecrase_le_fichier() {
        let p = dossier("barre-choisie");
        let f = seul(&p);
        let old = Config::default();
        let mut new = old.clone();
        new.wear(Style::Mac);
        std::fs::write(&p, r#"{"version":6,"mode":"esquive","city":"Lille"}"#).unwrap();
        f.push(&old, &new);
        assert!(f.write());
        let c = seul(&p).first();
        assert!(c.mode == Show::Fixed && c.style == Style::Mac && c.city == "Lille");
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
    }
    /// Huit programmes écrivent en même temps : aucun réglage ne se perd.
    #[test]
    fn ecritures_simultanees() {
        let p = dossier("foule");
        let base = Config::default();
        let change: [fn(&mut Config); 8] = [
            |c| c.notch = false,
            |c| c.corner = false,
            |c| c.frost = false,
            |c| c.zoom = 1.4,
            |c| c.sounds = false,
            |c| c.lyrics = true,
            |c| c.magnet = false,
            |c| c.mode = Show::Dodge,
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
