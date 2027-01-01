//! La barre : des îlots, une pilule au centre, et des panneaux qui naissent des îlots.
// La barre : ses pièces, leur place, ce qu'elles voient.
mod extras;
mod piece;
mod place;
mod swing;
mod tips;
mod view;
// Les îlots.
mod dock;
mod meters;
mod pill;
mod status;
// Les panneaux.
mod agents;
mod app;
mod away;
mod bar_menu;
mod beam;
mod bluetooth;
mod calendar;
mod clip;
mod controls;
mod desks;
mod grid;
mod headset;
mod hours;
mod hub;
pub(crate) mod keys;
mod link;
mod music;
mod net;
mod note;
mod phone;
mod picker;
mod prefs;
mod rdv;
pub(crate) mod search;
mod shelf;
mod sound;
mod tray;
mod vault;
mod welcome;
use crate::{
    guard::{self, Retry},
    icons as ic,
    services::*,
    state::*,
    theme::*,
    ui::*,
};
pub(crate) use crate::{state::Event, theme::Theme};
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};
use egui::*;
use extras::{Whole, notch};
pub use piece::Open;
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};
pub use welcome::beside;
use {
    picker::Picker,
    piece::{Anchor, Ask, Cx, Island, Look, Panel, Pieces, Scene, pressed, title},
};

pub const HEIGHT: f32 = 720.0;
const Y: f32 = 6.0;
const H: f32 = 36.0;
const M: f32 = 10.0;
/// Bandeau du bouton de retour, au-dessus d'un panneau ouvert depuis l'encoche.
const BACK: f32 = 40.0;
/// Le temps de partir : plus court que celui d'arriver, on regarde déjà ailleurs.
const LEAVE: f32 = 0.10;

/// Un groupe d'îlots qui se montre et se cache ensemble : la barre des tâches, ou le haut quand il vit à part.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Band {
    Main,
    Top,
}
#[derive(Default)]
struct Bands([Vis; 2]);
impl std::ops::Index<Band> for Bands {
    type Output = Vis;
    fn index(&self, b: Band) -> &Vis {
        &self.0[b as usize]
    }
}
impl std::ops::IndexMut<Band> for Bands {
    fn index_mut(&mut self, b: Band) -> &mut Vis {
        &mut self.0[b as usize]
    }
}
/// Une valeur par îlot.
struct Slots<T>([T; 5]);
impl<T> std::ops::Index<Slot> for Slots<T> {
    type Output = T;
    fn index(&self, s: Slot) -> &T {
        &self.0[s as usize]
    }
}
impl<T> std::ops::IndexMut<Slot> for Slots<T> {
    fn index_mut(&mut self, s: Slot) -> &mut T {
        &mut self.0[s as usize]
    }
}
/// Le corps d'un îlot : où il est, et comment il y va.
struct Body {
    rect: SpringRect,
    shown: Open,       // panneau ouvert, ou qui se referme
    prog: f32,         // 0 fermé, 1 panneau ouvert
    low: bool,         // bord à l'image précédente
    set: bool,         // panneau arrivé : son contenu suit ensuite les bords du verre
    gone: bool,        // hors de l'écran à l'image précédente
    due: f64,          // instant où il part à son tour
    near: Option<f32>, // arrivée en cours : 1 sous la souris, 0 au loin
    lift: [Spring; 2], // élan vers la souris
    breath: Spring,    // le verre se gonfle sous la souris, se tasse sous le doigt
    falls: Retry,      // erreurs de suite en dessinant son contenu
    back: f64,         // après une erreur, instant où il se montre de nouveau
}
impl Body {
    fn new() -> Body {
        Body {
            rect: SpringRect::new(Rect::from_center_size(Pos2::ZERO, vec2(1.0, 1.0))),
            shown: Open::None,
            prog: 0.0,
            low: false,
            set: false,
            gone: false,
            due: 0.0,
            near: None,
            lift: [Spring::new(0.0); 2],
            breath: Spring::new(0.0),
            falls: Retry::new(),
            back: 0.0,
        }
    }
}

/// Présence d'un bord : caché, appelé, et depuis quand.
#[derive(Clone, Copy, Default)]
struct Vis {
    summoned: bool,
    hidden: bool,
    edge_since: Option<f64>,
    away_since: Option<f64>,
    grace: f64,
}

/// Ce que montre l'îlot de gauche : le nom de l'application au premier plan, puis ses menus.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Word {
    Front,
    Menu(i32),
}

/// Instantané de l'état partagé, pris une fois par image.
#[derive(Default)]
pub(crate) struct View {
    floor: f32, // hauteur de la barre des tâches restée en place
    veil: bool, // l'écran est partagé : ce qui est privé se cache
    take: bool, // quelqu'un s'enregistre
    calm: bool, // une prise ou un Focus : ce qui arrive attend
    cfg: Config,
    st: Status,
    desktop: bool,
    windows: Vec<Win>,
    tray: Vec<Tray>,
    menu: Option<(String, Vec<MenuItem>)>,
    titles: Vec<(i32, String)>, // les menus de l'application au premier plan
    badges: std::collections::HashMap<String, Badge>,
    desks: Vec<(String, String, bool)>,
    streams: Vec<Stream>,
    outputs: Vec<(String, String, bool)>,
    headsets: Option<Arc<Vec<crate::headset::Headset>>>,
    heard: Option<Media>, // tel que reçu ; `media` en est la version lisible
    live: bool,           // un vrai direct, jugé avant d'en tirer un titre lisible
    media: Option<Media>,
    waking: bool, // la reprise demandée se fait attendre
    stuck: bool,  // elle attend que l'onglet du direct revienne
    media_pos: (f64, Option<Instant>),
    lyric: Option<String>,
    lyrics: Arc<Vec<crate::state::LyricLine>>,
    lyric_state: u8,
    notifs: Vec<Notif>,
    notif_seq: u64,
    vault: Arc<crate::vault::Vault>,
    wanted: crate::vault::Wanted, // le code que la fenêtre active demande
    asked: String,                // son titre, tel qu'il a été jugé
    plan: Option<(crate::meant::Meant, Instant)>, // ce que la dernière copie propose dans l'encoche
    twice: Option<(crate::twice::Twice, Instant)>, // copié deux fois de suite
    got: Option<Arc<crate::grab::Got>>, // un téléchargement fini
    go_key: String,
    notif_no: bool,
    can_paste: bool,
    locked: bool,
    left: Option<(DateTime<Local>, Option<DateTime<Local>>)>, // le dernier verrouillage : début, fin
    caught: Option<(String, Instant)>, // un lien pour le coffre vient d'être copié : son site, et quand
    weather: Option<Weather>,
    apps: Arc<Vec<App>>,
    todos: Vec<Todo>,
    events: Vec<Event>, // les siens et ceux des agendas en ligne
    mine: Vec<Event>,
    agenda: Arc<Vec<Event>>,
    busy_days: HashSet<NaiveDate>,
    stash: Vec<std::path::PathBuf>,
    share: Arc<crate::share::Share>,
    timer: Option<Timer>,
    toast: Option<(String, Instant)>,
    undo: bool, // ce message propose d'annuler
    drag: crate::shelf::Drag,
    shelf: Arc<crate::shelf::Shelf>,
    awake: bool,
    quiet: bool,
    agents: Arc<crate::agents::Agents>,
    edge: [bool; 2],
    zen: bool,
    edge_hit: [bool; 2],
    edge_held: [bool; 2],
    edge_kwin: bool,
    cpu: Vec<f32>,
    room: Option<f32>, // place de l'encoche entre ses voisins, si elle lui est comptée
    slim: usize,       // boutons effacés faute de place
    tray_keep: usize,  // icônes d'arrière-plan qui tiennent encore sur la barre
    effort: Option<[u8; 2]>, // ce que font le processeur et la mémoire, en seizièmes
    down: Vec<f32>,
    up: Vec<f32>,
    alert: Option<(&'static str, f32)>,
    front: String, // dernière fenêtre active
}

pub struct Shell {
    pub(crate) s: S,
    img: Images,
    pub(crate) t: Theme,
    from: Theme,
    to: Theme,
    fade: f32,
    pub(crate) v: View,
    pub open: Open,
    body: Slots<Body>,
    first: bool,
    landed: (u64, u64), // le dernier fichier déposé, le dernier téléchargement
    hover_since: Option<f64>, // la souris est sur l'encoche fermée
    visited: bool,      // la souris est venue dans le panneau : la voir repartir peut le fermer
    shut: bool, // panneau fermé sous la souris : elle doit s'éloigner avant de le rouvrir au survol
    leave_since: Option<f64>,
    pieces: Pieces,
    typing: bool, // un champ de l'encoche a le clavier
    high: f32,    // hauteur de l'écran
    clock: DateTime<Local>,
    #[cfg(test)]
    clock_override: Option<DateTime<Local>>,
    /// Plusieurs barres : laquelle, sur quel écran, et si les ordres sont pour elle.
    pub id: usize,
    pub screen: String,
    pub lead: bool,
    active: Option<String>,
    focus_seen: bool,
    pub quit: bool,
    /// La barre est appelée par le curseur alors qu'une fenêtre la recouvre.
    vis: Bands,
    lid: f32,  // place prise au-dessus du contenu par un message, barre en bas
    brim: f32, // bas du verre à cet instant : les pieds de panneau s'y tiennent
    veil: f32, // rien de la ligne d'onglets ne se montre à gauche d'ici
    left: Option<(Open, f64)>, // panneau quitté pour un autre, et quand
    way: swing::Way,
    peek: extras::Peek,
    tips: tips::Tips,
    now: f64,
    back: Open,        // panneau qui offre un retour
    from_dock: bool,   // la recherche demandée sort de la barre, pas de l'encoche
    within: bool,      // réseau, Bluetooth ou son ouverts depuis l'encoche : ils y restent
    wave: (f64, Vec2), // début de l'arrivée des cartes, et d'où elles viennent
    width: f32,
    want: (u8, bool),
    pub panes: Vec<(Rect, f32)>, // verres de cette image : le compositeur floute derrière
    from_side: Option<&'static str>, // l'état cliqué d'où sortira la page demandée
    back_aside: bool,            // le bouton de retour ramène à une page du coin, pas à l'encoche
    carried: Open,               // ce qu'on a ouvert depuis elle, et qui reste à sa place
    by_key: bool,                // panneau central ouvert au clavier : il attend la souris ou Échap
    beat: pill::Beat,            // les barres de musique, à la hauteur où on les voit
    heard: bool,                 // elles se montrent : le son est écouté
    was: (Open, usize),          // panneau et onglet de l'image précédente
    fallen: Open,                // panneau tombé sur une erreur : il se referme sans être redessiné
    busy_at: Option<f64>, // dernière image avec un panneau ou un aperçu ; rien une fois la mémoire rendue
}

impl Drop for Shell {
    /// Son écran a été débranché : plus personne n'y regarde les mesures.
    fn drop(&mut self) {
        self.s.get().look(self.id, |l| *l = Default::default());
        self.s.meter.look(self.id, false)
    }
}
/// Au milieu d'une phrase, dans n'importe quel champ : il y a du texte derrière le curseur.
fn midway(ctx: &Context) -> bool {
    ctx.memory(|m| m.focused())
        .and_then(|id| TextEdit::load_state(ctx, id))
        .and_then(|s| s.cursor.char_range())
        .is_some_and(|r| r.primary.index.max(r.secondary.index) > text::CCursor::default().index)
}
/// Recopie seulement ce qui a changé : une image au repos n'alloue rien.
fn follow<T: Clone + PartialEq>(to: &mut T, from: &T) {
    if to != from {
        to.clone_from(from)
    }
}
impl Shell {
    pub fn new(ctx: &Context, s: S) -> Shell {
        crate::fonts::wear(ctx);
        let t = Self::target(&s);
        t.apply(ctx);
        Shell {
            img: Images::new(ctx),
            s,
            t,
            from: t,
            to: t,
            fade: 1.0,
            v: View::default(),
            open: Open::None,
            body: Slots(std::array::from_fn(|_| Body::new())),
            first: true,
            landed: (0, 0),
            hover_since: None,
            visited: false,
            shut: false,
            leave_since: None,
            pieces: Default::default(),
            typing: false,
            high: HEIGHT,
            clock: Local::now(),
            #[cfg(test)]
            clock_override: None,
            id: 0,
            screen: String::new(),
            lead: true,
            active: None,
            focus_seen: false,
            quit: false,
            vis: Default::default(),
            lid: 0.0,
            brim: 0.0,
            veil: f32::NEG_INFINITY,
            left: None,
            way: Default::default(),
            peek: Default::default(),
            tips: Default::default(),
            now: 0.0,
            back: Open::None,
            from_dock: false,
            within: false,
            wave: (-9.0, Vec2::ZERO),
            width: 1280.0,
            want: (0, false),
            panes: vec![],
            from_side: None,
            back_aside: false,
            carried: Open::None,
            by_key: false,
            beat: Default::default(),
            heard: false,
            was: (Open::None, 0),
            fallen: Open::None,
            busy_at: None,
        }
    }
    /// Les couleurs, sans le verre.
    fn solid(s: &S) -> Theme {
        let t = crate::tools::theme(s);
        let d = s.get();
        if d.cfg.single() && d.cfg.palette.palette().is_none() {
            return Theme::from_seed(d.seed.steeped(), t.dark);
        }
        t
    }
    pub(crate) fn target(s: &S) -> Theme {
        let t = Self::solid(s);
        let d = s.get();
        // Verre dépoli d'office : si le compositeur ne sait pas flouter, la densité rend le fond presque plein.
        t.frost_over(Self::density(d.blur, t.dark), 0.5)
    }
    /// Toujours assez dense pour lire dessus ; sans flou derrière, le fond devient presque plein.
    fn density(blur: bool, dark: bool) -> f32 {
        match (blur, dark) {
            (false, _) => 0.95,
            (true, true) => 0.66,
            (true, false) => 0.71,
        }
    }
    /// Fond d'un îlot ou d'un panneau : uni, ou en verre que le bureau floute derrière.
    fn plate(&mut self, p: &Painter, r: Rect, radius: f32, skin: &Theme, lift: f32) {
        if p.opacity() > 0.3 {
            self.panes.push((r, radius.min(r.height() / 2.0)))
        }
        island(p, r, radius, skin, lift)
    }
    /// Contours visibles : sous Windows, le reste de la fenêtre laisse passer les clics.
    pub fn islands(&self) -> Vec<(Rect, f32)> {
        let mut v: Vec<(Rect, f32)> = Slot::ALL
            .into_iter()
            .map(|i| (self.seen(i), lerp(24.0..=R_PANEL, self.body[i].prog)))
            .collect();
        v.extend(
            self.peek
                .painted()
                .map(|r| (self.on(r, self.peek.low), 18.0)),
        );
        v.extend(self.peek.told().map(|r| (r, R_CARD)));
        v.extend(
            self.strips()
                .into_iter()
                .map(|(r, low)| (self.on(r, low), 0.0)),
        );
        v.retain(|r| {
            r.0.width() > 2.0 && r.0.height() > 9.0 && r.0.bottom() > 0.0 && r.0.top() < self.high
        });
        v
    }
    /// Le volume se montre par-dessus un plein écran, comme le faisait celui du bureau.
    #[cfg(target_os = "linux")]
    pub fn above(&self) -> bool {
        self.pieces.pill.loud()
    }
    #[cfg(target_os = "linux")]
    /// Zones qui reçoivent la souris ; plein écran quand un panneau attend un clic extérieur.
    pub fn regions(&self) -> Vec<Rect> {
        // Un fichier qu'on emporte doit pouvoir se lâcher à côté du panneau, même épinglé.
        if self.modal() && !self.v.drag.mine {
            return vec![Rect::from_min_size(Pos2::ZERO, vec2(16000.0, 16000.0))];
        }
        let mut v: Vec<Rect> = Slot::ALL
            .into_iter()
            .filter(|i| *i != Slot::Bubble || self.body[Slot::Bubble].prog > 0.0)
            .map(|i| (i, self.seen(i)))
            .filter(|(_, r)| r.bottom() > 0.0 && r.top() < self.high)
            .map(|(i, r)| self.see().reach(r, i))
            .collect();
        if let Some(r) = self.peek.area() {
            v.push(self.on(r.with_min_y(self.band(self.peek.low) - 6.0), self.peek.low))
        }
        // Barre cachée : deux pixels au bord suffisent à la rappeler.
        // KWin s'en charge s'il le peut : aucun clic volé aux onglets d'un navigateur.
        for (g, low) in [(Band::Main, true), (Band::Top, false)] {
            if (self.vis[g].hidden && (!self.v.edge_kwin || self.staged().is_some()))
                || self.vis[g].summoned
            {
                v.push(self.on(Rect::from_min_size(Pos2::ZERO, vec2(16000.0, 3.0)), low))
            }
        }
        v.extend(self.strips().into_iter().map(|(r, low)| self.on(r, low)));
        v
    }
    /// Bord d'un îlot. Une bulle sort du même bord que l'îlot qui l'appelle.
    fn low(&self, i: Slot) -> bool {
        self.v.cfg.low(if i == Slot::Bubble {
            self.anchor(if self.opened() == Some(i) {
                self.open
            } else {
                self.body[Slot::Bubble].shown
            })
        } else {
            i
        })
    }
    /// Îlot d'où sort la bulle d'un panneau ; la pilule quand le coin de droite est vide.
    fn anchor(&self, o: Open) -> Slot {
        if self.aside(o) {
            return Slot::Status;
        }
        self.pieces
            .panel(o)
            .and_then(|p| p.from())
            .or(if let Some(Anchor::Under(i)) = o.from() {
                Some(i)
            } else {
                None
            })
            .unwrap_or(Slot::Status)
    }
    /// Groupe de présence d'un bord.
    fn side(&self, low: bool) -> Band {
        if !low { Band::Top } else { Band::Main }
    }
    fn vis_of(&self, i: Slot) -> &Vis {
        &self.vis[self.side(self.low(i))]
    }
    /// Bande occupée par les îlots d'un bord, marges comprises.
    fn band(&self, low: bool) -> f32 {
        self.v.cfg.band(low)
    }
    /// La barre continue, quand le style en a une : ce qui vit à ce bord s'y pose sans fond à soi.
    fn strips(&self) -> Vec<(Rect, bool)> {
        if !self.v.cfg.strip() {
            return vec![];
        }
        let low = self.v.cfg.low(Slot::Pill);
        let y = self.body[Slot::Status].rect.rect().top() - self.v.cfg.row(low).0;
        if y <= -self.band(low) {
            return vec![];
        }
        let r = Rect::from_min_size(pos2(0.0, y), vec2(self.width, self.band(low)));
        vec![(r, low)]
    }
    /// D'où sort la bulle d'un panneau.
    fn pop_x(&self, o: Open) -> f32 {
        match o {
            _ if self.aside(o) => {
                let x = self
                    .pieces
                    .hub
                    .side
                    .and_then(|k| self.pieces.status.x_of(k));
                x.unwrap_or_else(|| self.body[Slot::Status].rect.rect().center().x)
            }
            Open::App if self.pieces.app.top => {
                self.pieces.meters.x_of(None).unwrap_or(M) + self.panel_size(o).x / 2.0
            }
            Open::App => {
                let r = self.body[Slot::Dock].rect.rect();
                self.pieces
                    .dock
                    .middle(&self.pieces.app.key)
                    .map_or(r.center().x, |x| r.left() + x)
            }
            // Au-dessus des points, à droite des icônes.
            Open::Desks => {
                let r = self.body[Slot::Dock].rect.rect();
                if self.v.desks.len() > 1 {
                    r.right() - self.v.desks_width() / 2.0
                } else {
                    r.center().x
                }
            }
            // Le menu tombe sous son titre, bord gauche contre bord gauche.
            Open::Tray if self.pieces.tray.app.is_some() => {
                let at = self.pieces.meters.x_of(self.pieces.tray.root());
                at.unwrap_or(M) + tray::WIDE / 2.0
            }
            Open::Tray => self
                .pieces
                .status
                .tray_x(&self.pieces.tray.id)
                .unwrap_or_else(|| self.body[Slot::Status].rect.rect().center().x),
            Open::Net => self
                .pieces
                .status
                .x_of("reseau")
                .unwrap_or_else(|| self.body[self.anchor(o)].rect.rect().center().x),
            Open::Bluetooth => self
                .pieces
                .status
                .x_of("bluetooth")
                .unwrap_or_else(|| self.body[self.anchor(o)].rect.rect().center().x),
            Open::Sound => self
                .pieces
                .status
                .x_of("son")
                .unwrap_or_else(|| self.body[self.anchor(o)].rect.rect().center().x),
            _ => self.body[self.anchor(o)].rect.rect().center().x,
        }
    }
    fn modal(&self) -> bool {
        let free = match self.open {
            Open::None
            | Open::Hub
            | Open::Welcome
            | Open::Shelf
            | Open::Card
            | Open::Beam
            | Open::Link => true,
            Open::Phone => self.pieces.phone.auto || self.pieces.phone.moving,
            _ => false,
        };
        !free || self.by_key
    }
    /// Une fenêtre plein écran (jeu ou vidéo) couvre cet écran : même en mode Toujours visible, la barre s'efface.
    /// Laissée ouverte derrière la fenêtre où l'on est, elle ne compte plus. Une petite fenêtre posée dessus ne change rien.
    fn fullscreen_here(&self) -> bool {
        let here = || self.v.windows.iter().filter(|w| self.here(w));
        let Some(big) = here().find(|w| w.fullscreen) else {
            return false;
        };
        // Sa surface, et non les bords qu'elle touche : réserver la place de la barre l'en écarte, et tout recommencerait.
        let covers = |w: &Win| match (w.area, big.area) {
            (Some(w), Some(b)) => {
                let size = |a: [i32; 4]| a[2] as f32 * a[3] as f32;
                size(w) >= size(b) * 0.4
            }
            _ => w.top || w.low,
        };
        !self.v.desktop && !here().any(|w| w.id == self.v.front && !w.fullscreen && covers(w))
    }
    /// Les bords où une barre toujours visible réserve sa place, les fenêtres s'arrêtent dessous : celui de la barre principale,
    /// puis le haut de l'écran quand il a la sienne. Cachée (plein écran, tout cacher), elle rend la place.
    /// Quelque chose de privé est à l'écran. Windows ne dit pas qui filme : la barre sort alors de toutes les captures.
    #[cfg(windows)]
    pub fn private(&self) -> bool {
        matches!(
            self.open,
            Open::Codes | Open::Phone | Open::Net | Open::Beam
        ) || self.open == Open::Hub && self.pieces.hub.tab == hub::NOTIFS
            || self.pieces.pill.private()
    }
    pub fn reserves(&self) -> (bool, bool) {
        if self.v.zen || self.fullscreen_here() {
            return (false, false);
        }
        let c = &self.v.cfg;
        let kept = |low| c.band(low) > 0.0 && c.show(low) == Show::Fixed;
        (kept(true), kept(false))
    }
    /// La pilule prend la forme d'une encoche soudée au bord.
    pub fn notched(&self) -> bool {
        self.v.cfg.welded()
    }
    pub fn keyboard(&self) -> bool {
        self.modal() || (matches!(self.open, Open::Hub | Open::Welcome | Open::Link) && self.typing)
    }

    pub fn set_open(&mut self, o: Open) {
        if o == self.open {
            return;
        }
        let left_search = self.open == Open::Search && o == Open::None;
        if o == Open::Search {
            self.pieces.search.dock = std::mem::take(&mut self.from_dock)
        }
        let deep = |o| matches!(o, Open::Net | Open::Bluetooth | Open::Sound);
        if deep(o) {
            self.within = self.open == Open::Hub || self.within && deep(self.open)
        }
        if o != Open::None {
            // On revient là d'où l'on vient.
            let home = o != Open::Hub
                && (self.open == Open::Hub || o == Open::Music || deep(o) && self.within);
            self.back = if home { o } else { Open::None };
            // Ouvert depuis une page sortie du coin : la suite reste là, sous la souris.
            let side = self.open == Open::Hub && self.aside(Open::Hub)
                || self.follows() && deep(o) && self.within;
            let stays = matches!(
                o,
                Open::Net
                    | Open::Bluetooth
                    | Open::Sound
                    | Open::Clip
                    | Open::Link
                    | Open::Music
                    | Open::Codes
                    | Open::Phone
                    | Open::Tray
            );
            self.back_aside = side;
            self.carried = if side && stays { o } else { Open::None };
            if o == Open::Hub {
                self.pieces.hub.side = self.from_side.take()
            }
        }
        self.open = o;
        // Le code à viser disparaît : le pont ferme avec lui.
        if o != Open::Phone {
            (self.pieces.phone.bridge, self.pieces.phone.moving) = (None, false)
        }
        // La palette rend le clavier à la fenêtre d'où l'on vient. Échap s'arrête là ; Entrée colle ensuite.
        if left_search {
            let id = self.v.front.clone();
            if self.v.windows.iter().any(|w| w.id == id) {
                self.s.act(Action::Focus(id));
            }
        }
        if o != Open::None {
            self.fallen = Open::None
        }
        self.by_key = false;
        self.focus_seen = false;
        self.leave_since = None;
        self.hover_since = None;
        self.visited = false;
        self.shut = o == Open::None;
        self.typing = false;
        if o != Open::None {
            self.greet(o)
        }
        if let Some(i) = self.slot_of(o) {
            // Le même panneau, sorti d'ailleurs : l'ancien ne le montre plus.
            for j in [Slot::Pill, Slot::Bubble] {
                if j != i && self.body[j].shown == o {
                    self.body[j].shown = Open::None
                }
            }
            // La recherche, le presse-papiers et les fenêtres repartent de zéro : ce qu'ils montraient n'existe déjà plus.
            let was = self.body[i].shown;
            self.left = (was != Open::None
                && was != o
                && self.body[i].prog > 0.3
                && !matches!(o, Open::Search | Open::Clip))
            .then_some((was, self.now));
            self.body[i].shown = o;
            self.wave = (self.now + 0.02, vec2(0.0, 16.0));
        }
        self.lend(|p, cx| {
            if let Some(p) = p.panel_mut(o) {
                p.open(cx)
            }
        });
        self.s.poke();
    }
    fn set_tab(&mut self, i: usize) {
        self.lend(|p, cx| p.hub.turn(i, cx))
    }
    /// Ouvre le panneau central sur un onglet, sans attendre la souris ; un second appel le referme.
    fn hub_at(&mut self, tab: usize) {
        if self.open == Open::Hub && self.aside(Open::Hub) {
            self.set_open(Open::None)
        }
        if self.open == Open::Hub && self.pieces.hub.tab != tab {
            return self.set_tab(tab);
        }
        self.pieces.hub.tab = tab;
        self.toggle(Open::Hub);
        self.by_key = self.open == Open::Hub;
    }
    /// Une page de l'encoche, seule, sortie de l'état cliqué. D'un état à l'autre, le panneau glisse sans se refermer.
    fn hub_aside(&mut self, from: &'static str, tab: usize) {
        if self.open == Open::Hub && self.aside(Open::Hub) {
            if self.pieces.hub.tab == tab {
                return self.set_open(Open::None);
            }
            self.pieces.hub.side = Some(from);
            return self.set_tab(tab);
        }
        if self.open == Open::Hub {
            self.set_open(Open::None)
        }
        self.pieces.hub.tab = tab;
        self.from_side = Some(from);
        self.set_open(Open::Hub);
        self.by_key = true
    }
    /// Le panneau ouvert est la suite d'une page du coin.
    fn follows(&self) -> bool {
        self.open != Open::None && self.carried == self.open
    }
    /// Un raccourci ou le lanceur ne sont pas la suite de ce que le coin montrait.
    fn leave_corner(&mut self) {
        if self.aside(self.open) {
            self.set_open(Open::None)
        }
    }
    /// Ce panneau vit d'ordinaire dans l'encoche, mais sort ici de l'îlot de droite.
    fn aside(&self, o: Open) -> bool {
        match o {
            Open::None => false,
            Open::Hub => self.pieces.hub.side.is_some(),
            _ => self.carried == o,
        }
    }
    /// Retour à l'encoche, sur l'onglet quitté.
    fn go_back(&mut self) {
        if self.back_aside {
            self.from_side = self.pieces.hub.side
        }
        let (day, month) = (self.pieces.hub.day, self.pieces.hub.month);
        self.set_open(Open::Hub);
        (self.by_key, self.pieces.hub.day, self.pieces.hub.month) = (true, day, month)
    }
    /// L'îlot qui porte un panneau.
    fn slot_of(&self, o: Open) -> Option<Slot> {
        match o {
            _ if self.aside(o) => Some(Slot::Bubble),
            Open::Search if self.pieces.search.dock => Some(Slot::Bubble),
            Open::Net | Open::Bluetooth | Open::Sound if self.within => Some(Slot::Pill),
            _ => o.slot(),
        }
    }
    /// La grille des applications, depuis la barre ; une seconde fois la referme.
    fn apps(&mut self) {
        if self.open == Open::Search {
            let mine = self.pieces.search.dock;
            self.set_open(Open::None);
            if mine {
                return;
            }
        }
        self.leave_corner();
        self.from_dock = true;
        self.set_open(Open::Search)
    }
    fn has_back(&self, o: Open) -> bool {
        o != Open::None && self.back == o
    }
    fn toggle(&mut self, o: Open) {
        if self.open == o {
            return self.set_open(Open::None);
        }
        self.leave_corner();
        self.set_open(o)
    }

    /// Îlot dont un panneau est ouvert.
    fn opened(&self) -> Option<Slot> {
        self.slot_of(self.open)
    }

    /// Ce que la barre montre d'elle-même à ses pièces.
    fn see(&self) -> Look<'_> {
        Look {
            s: &self.s,
            v: &self.v,
            scene: self.scene(),
            screen: &self.screen,
        }
    }
    fn scene(&self) -> Scene {
        let pill = &self.body[Slot::Pill];
        Scene {
            t: self.t,
            open: self.open,
            now: self.now,
            clock: self.clock,
            width: self.width,
            high: self.high,
            band: self.band(true).max(self.band(false)),
            brim: self.brim,
            veil: self.veil,
            hub: pill.prog > 0.0 && pill.shown == Open::Hub,
            lead: self.lead,
            notched: self.notched(),
            menu: match self.open {
                Open::Tray if self.pieces.tray.app.is_some() => {
                    Some(self.pieces.tray.root().map_or(Word::Front, Word::Menu))
                }
                Open::App if self.pieces.app.top => Some(Word::Front),
                _ => None,
            },
            low: Slot::ALL.map(|i| self.low(i)),
            shut: Slot::ALL.map(|i| self.body[i].prog == 0.0),
        }
    }
    /// Prête la barre à une pièce, puis exécute ce qu'elle a demandé.
    fn lend<R>(&mut self, f: impl FnOnce(&mut Pieces, &mut Cx) -> R) -> R {
        let look = Look {
            scene: self.scene(),
            s: &self.s,
            v: &self.v,
            screen: &self.screen,
        };
        let mut cx = Cx {
            look,
            img: &mut self.img,
            peek: &mut self.peek,
            beat: &mut self.beat,
            wave: self.wave,
            typing: self.typing,
            asks: vec![],
        };
        let r = f(&mut self.pieces, &mut cx);
        let Cx {
            wave, typing, asks, ..
        } = cx;
        (self.wave, self.typing) = (wave, typing);
        for a in asks {
            self.obey(a)
        }
        r
    }
    /// La Journée, son mois déplié sur ce jour.
    fn day(&mut self, d: NaiveDate) {
        match self.pieces.hub.side {
            Some(from) if self.follows() => self.hub_aside(from, hub::DAY),
            _ if self.open != Open::Hub || self.pieces.hub.tab != hub::DAY => self.hub_at(hub::DAY),
            _ => {}
        }
        self.lend(|p, cx| p.hub.show(d, true, cx))
    }
    fn obey(&mut self, a: Ask) {
        match a {
            Ask::Open(o) => self.set_open(o),
            Ask::Toggle(o) => self.toggle(o),
            // Demandé depuis un petit panneau du coin : la page sort du même endroit.
            Ask::Hub(tab) => match self.open {
                Open::Net if self.follows() => {
                    let from = self.pieces.hub.side.unwrap_or("reseau");
                    self.hub_aside(from, tab)
                }
                Open::Net if !self.within => self.hub_aside("reseau", tab),
                _ => self.hub_at(tab),
            },
            Ask::State(o) => {
                let again = self.open == o && !self.within;
                self.set_open(Open::None);
                if !again {
                    self.set_open(o)
                }
            }
            Ask::Aside(from, tab) => self.hub_aside(from, tab),
            Ask::Apps => self.apps(),
            Ask::BarMenu(slot) => {
                if self.open == Open::BarMenu && self.pieces.bar_menu.anchor == slot {
                    self.set_open(Open::None);
                } else {
                    self.set_open(Open::None);
                    self.pieces.bar_menu.anchor = slot;
                    self.set_open(Open::BarMenu);
                }
            }
            Ask::Day(d) => self.day(d),
            Ask::Settings(page) => {
                self.set_open(Open::Prefs);
                self.pieces.prefs.page = Some(crate::tools::Prefs::at(&self.s, page))
            }
            Ask::Link(way) => {
                self.set_open(Open::Link);
                self.lend(|p, cx| p.link.take(way, cx))
            }
            Ask::App(key) => {
                self.set_open(Open::None);
                (self.pieces.app.key, self.pieces.app.top) = (key, false);
                self.set_open(Open::App)
            }
            Ask::Agent(id) => self.lend(|p, cx| p.pill.seen.go(&id, cx)),
            Ask::Front(at) => self.open_front(at),
            Ask::Menu(id) => self.open_menu(&id),
            Ask::Fill(q) => {
                self.set_open(Open::Search);
                self.pieces.search.fill(q)
            }
            Ask::Key(c) => self.key_do(c),
            Ask::Learn(t) => self.learn(t),
            Ask::Welcomed => self.welcome_end(),
            Ask::Reply(n, list) => self.reply(&n, list),
            Ask::Hop => self.way.leave(&self.v.front),
        }
    }
    fn snapshot(&mut self) {
        let held = self.modal() && self.open != Open::Phone || self.fullscreen_here();
        let mut d = self.s.get();
        // Déposé sur une icône : ouvrir avec cette application.
        let open = self.open == Open::Shelf
            && d.drag.drop.is_some_and(|m| {
                // Le panneau grandit encore : ses zones sont déjà là où l'on vise.
                self.seen(Slot::Pill).contains(m)
                    || self.pieces.shelf.aims.iter().any(|a| a.0.contains(m))
            });
        if self.lead
            && !open
            && !d.drag.files.is_empty()
            && let Some(m) = d.drag.drop.take()
            && let Some(a) = self.item_at(m).and_then(|i| i.app)
        {
            self.s.act(Action::Launch(Box::new(
                a.with_files(&std::mem::take(&mut d.drag.files)),
            )));
        }
        let v = &mut self.v;
        v.take = d.take();
        let calm = d.calm();
        if std::mem::replace(&mut v.calm, calm) != calm && self.lead {
            self.s.act(Action::Calm(calm))
        }
        // Pendant une prise, la place qui manque passe avant tout le reste.
        let low = d.low.filter(|_| v.take);
        v.alert = low.map(|n| (pill::DISK, n as f32)).or(d.stats.alert);
        set_pace(Config::pace(d.still));
        let turned = v.cfg != d.cfg || v.zen != d.zen;
        if v.cfg != d.cfg {
            v.cfg = d.cfg.clone()
        }
        if v.st != d.status {
            v.st = d.status.clone()
        }
        v.desktop = d.desktop;
        if v.windows != d.windows {
            v.windows = d.windows.clone();
            crate::agents::t3::note(&v.windows)
        }
        // KDE prend toute écoute pour celle d'un micro. Quand c'est la nôtre, et que personne n'ouvre le micro, son icône mentirait.
        let ours = |t: &Tray| t.mic && d.status.mic_by.is_empty() && self.s.meter.busy();
        if !v.tray.iter().eq(d.tray.iter().filter(|t| !ours(t))) {
            v.tray = d.tray.iter().filter(|t| !ours(t)).cloned().collect()
        }
        if v.menu != d.menu {
            v.menu = d.menu.clone()
        }
        if v.titles != d.titles {
            v.titles = d.titles.clone()
        }
        if v.badges != d.badges {
            v.badges = d.badges.clone()
        }
        let cur = |v: &[(String, String, bool)]| v.iter().find(|x| x.2).map(|x| x.0.clone());
        let moved = !v.desks.is_empty() && cur(&v.desks) != cur(&d.desks) && d.desks.len() > 1;
        if v.desks != d.desks {
            v.desks = d.desks.clone()
        }
        if v.streams != d.streams {
            v.streams = d.streams.clone()
        }
        if v.outputs != d.outputs {
            v.outputs = d.outputs.clone()
        }
        if !crate::headset::same(&v.headsets, &d.headsets) {
            v.headsets = d.headsets.clone()
        }
        if v.heard != d.media {
            (v.heard, v.media) = (d.media.clone(), d.media.clone());
            // « Artiste - Titre (Official Video) » → un titre lisible.
            if let Some(m) = &mut v.media {
                // Le badge le dit déjà.
                if m.is_live() {
                    m.title = without_live(&m.title).to_owned()
                }
                let (a, t) = clean_song(&m.artist, &m.title);
                if !t.is_empty() {
                    (m.artist, m.title) = (a, t)
                }
            }
        }
        d.air();
        (v.live, v.waking, v.stuck) = (d.live(), d.waking, d.stuck());
        v.media_pos = d.media_pos;
        let pos = d.media_pos.0 + d.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let i = d.lyrics.partition_point(|l| l.at <= pos);
        (v.lyrics, v.lyric_state) = (d.lyrics.clone(), d.lyric_state);
        v.lyric = (i > 0).then(|| d.lyrics[i - 1].text.clone());
        v.veil = d.veiled();
        v.floor = d.floor;
        let same = |a: &Notif, b: &Notif| a.link == b.link;
        if v.notif_seq != d.notif_seq
            || v.notifs.len() != d.notifs.len()
            || !v.notifs.iter().zip(&d.notifs).all(|(a, b)| same(a, b))
        {
            v.notifs = d.notifs.clone()
        }
        v.notif_seq = d.notif_seq;
        // Jugé une fois par titre, pas à chaque image.
        let title = d
            .windows
            .iter()
            .find(|w| w.active)
            // Nos panneaux prennent le clavier : la page d'avant compte encore.
            .or_else(|| d.windows.iter().find(|w| w.id == v.front))
            .map_or("", |w| &w.title);
        if turned || v.asked != title || !Arc::ptr_eq(&v.vault, &d.vault) {
            if v.asked != title {
                v.asked = title.to_owned()
            }
            v.vault = d.vault.clone();
            v.wanted = v.vault.wanted(title)
        }
        follow(&mut v.plan, &d.plan);
        follow(&mut v.twice, &d.twice);
        v.got = d.got.clone();
        follow(&mut v.go_key, &d.go_key);
        (v.notif_no, v.can_paste) = (d.notif_no, d.can_paste);
        (v.locked, v.left) = (d.locked, d.left);
        v.caught = d.caught.as_ref().map(|c| (c.site.clone(), c.at));
        follow(&mut v.weather, &d.weather);
        v.apps = d.apps.clone();
        follow(&mut v.todos, &d.store.todos);
        // Réunis seulement quand l'un des deux change, pas à chaque image.
        if v.mine != d.store.events || !Arc::ptr_eq(&v.agenda, &d.agenda) {
            (v.mine, v.agenda) = (d.store.events.clone(), d.agenda.clone());
            v.events = v.mine.iter().chain(v.agenda.iter()).cloned().collect();
            v.events.sort_by_key(|e| e.at);
            v.busy_days = v
                .events
                .iter()
                .flat_map(|e| {
                    let (a, b) = e.span();
                    a.iter_days().take_while(move |d| *d <= b).take(400)
                })
                .collect();
        }
        follow(&mut v.stash, &d.store.stash);
        v.share = d.share.clone();
        follow(&mut v.timer, &d.store.timer);
        follow(&mut v.toast, &d.toast);
        v.undo = d.regrets();
        // Passé le délai, ce qui a été effacé l'est vraiment.
        if d.back
            .as_ref()
            .is_some_and(|b| b.0.elapsed() >= crate::state::REGRET)
        {
            d.back = None
        }
        (v.awake, v.quiet) = (d.awake, d.quiet);
        if !Arc::ptr_eq(&v.agents, &d.agents) {
            v.agents = d.agents.clone()
        }
        v.edge = d.edge;
        v.edge_held = [0, 1].map(|i| {
            d.edge_held[i]
                .as_ref()
                .is_some_and(|n| self.screen.is_empty() || *n == self.screen)
        });
        (v.edge_hit, v.edge_kwin, v.zen) = (
            [0, 1].map(|i| {
                d.edge_hit[i]
                    .take_if(|n| self.screen.is_empty() || *n == self.screen)
                    .is_some()
            }),
            d.edge_kwin,
            d.zen,
        );
        for (to, q) in [
            (&mut v.cpu, &d.stats.cpu),
            (&mut v.down, &d.stats.down),
            (&mut v.up, &d.stats.up),
        ] {
            if !to.iter().eq(q) {
                to.clear();
                to.extend(q)
            }
        }
        v.effort = d.stats.effort;
        let (mut send, mut key, mut take) = (None, false, vec![]);
        // Un raccourci ou un fichier déposé ne concerne qu'une barre.
        let (files, words, cmds, ask) = if self.lead {
            (
                std::mem::take(&mut d.drag.files),
                d.drag.text.take(),
                std::mem::take(&mut d.cmds),
                d.ask_menu.take(),
            )
        } else {
            Default::default()
        };
        if !files.is_empty() || words.is_some() {
            // Lâché sur un appareil : ça part, sans passer par la réserve.
            let aim = d.drag.drop.take().filter(|_| open).and_then(|m| {
                let x = self.pieces.shelf.aims.iter().find(|a| a.0.contains(m))?;
                Some(x.1.clone())
            });
            if let Some(to) = aim.filter(|_| !files.is_empty()) {
                send = Some((to, files))
            } else if (matches!(self.open, Open::Link | Open::Prefs)
                || self.open == Open::Hub && self.pieces.hub.month.is_some())
                && crate::agendas::likely(&files)
            {
                // Lâché là où l'on range ses agendas : il n'y a rien à demander de plus.
                take = files
            } else {
                for p in files.iter().rev() {
                    d.store.keep(p.clone())
                }
                v.stash = d.store.stash.clone();
                key = files.is_empty() && words.as_deref().is_some_and(crate::vault::is_key);
                crate::shelf::put(&self.s, &mut d, files, words);
                self.pieces.shelf.landed = !key;
            }
        }
        v.drag = if self.lead {
            d.drag.clone()
        } else {
            Default::default()
        };
        // Un autre panneau attend une réponse : la proposition vient quand il se ferme.
        if self.lead && d.shelf.call && !held {
            std::sync::Arc::make_mut(&mut d.shelf).call = false;
            self.pieces.shelf.landed = true
        }
        v.shelf = d.shelf.clone();
        let saved = v.stash.len();
        drop(d);
        if !take.is_empty() {
            crate::agendas::import_now(&self.s, take)
        }
        if let Some((_, files)) = send.take_if(|s| s.0.is_empty()) {
            // Pas encore de téléphone : le fichier attend dans le panneau qui explique comment le relier.
            self.s.set(|c| c.share = true);
            self.set_open(Open::Phone);
            self.pieces.phone.give(files)
        }
        if let Some((to, files)) = send {
            crate::share::send(&self.s, &to, files);
            self.set_open(Open::Phone);
            self.pieces.phone.auto = true
        }
        if key {
            // L'encoche, refermée, le propose au coffre.
            self.set_open(Open::None)
        }
        if turned {
            self.s.poke()
        }
        if moved && let Some(i) = self.v.desks.iter().position(|x| x.2) {
            let s = self.v.desk_label(i);
            self.pieces.pill.note(ic::DESKTOP, s)
        }
        if saved != self.pieces.pill.stash_n {
            if self.pieces.pill.stash_n != usize::MAX {
                self.s.save_soon()
            }
            self.pieces.pill.stash_n = saved;
        }
        self.v.track_front();
        self.way.look(&self.v);
        if let Some(id) = ask {
            self.open_menu(&id)
        }
        for c in cmds {
            match c {
                // Du lanceur à la palette : chaque touche ouvre la sienne, et ne referme qu'elle.
                Cmd::Search if self.open == Open::Search && self.pieces.search.dock => {
                    self.set_open(Open::None);
                    self.set_open(Open::Search)
                }
                Cmd::Search => self.toggle(Open::Search),
                Cmd::Launcher => self.apps(),
                Cmd::Clip => self.toggle(Open::Clip),
                Cmd::Hub => {
                    self.toggle(Open::Hub);
                    self.by_key = self.open == Open::Hub
                }
                Cmd::Quick => self.hub_at(hub::CONTROLS),
                Cmd::Calendar if self.open == Open::Hub && self.pieces.hub.month.is_some() => {
                    self.set_open(Open::None)
                }
                Cmd::Calendar => self.day(self.clock.date_naive()),
                Cmd::Monitor => self
                    .s
                    .act(Action::Monitor(crate::tools::mesures::Page::All)),
                Cmd::Close => self.set_open(Open::None),
                Cmd::Quit => self.quit = true,
                Cmd::Prefs => self.toggle(Open::Prefs),
                Cmd::Sound => self.toggle(Open::Sound),
                Cmd::Music => self.toggle(Open::Music),
                Cmd::Guide => self.obey(Ask::Fill("?".into())),
                Cmd::Desks => self.toggle(Open::Desks),
                Cmd::Agents => self.toggle(Open::Agents),
                Cmd::Go => self.swing(),
                Cmd::Stir => {}
                Cmd::Codes => self.toggle(Open::Codes),
                Cmd::Scanned => self.set_open(Open::Codes),
                // Descendu tout seul, il prend le clavier au lieu de se refermer.
                Cmd::Phone if self.open == Open::Phone && self.pieces.phone.auto => {
                    self.pieces.phone.auto = false
                }
                Cmd::Phone => self.toggle(Open::Phone),
                Cmd::Link => self.toggle(Open::Link),
                Cmd::Send(v) => {
                    self.set_open(Open::Phone);
                    self.pieces.phone.give(v)
                }
                Cmd::Do(c) => self.key_do(c),
                Cmd::App(n) => {
                    if let Some(it) = self.v.dock().get(n - 1).cloned() {
                        self.lend(|p, cx| p.dock.activate(&it, cx))
                    }
                }
            }
        }
    }

    /// Le pont par QR code vit exactement le temps du code à l'écran, dans un panneau ouvert à la main.
    fn bridge_tick(&mut self) {
        let shown = !self.pieces.phone.apps || !self.v.share.peers.is_empty();
        let wanted = self.open == Open::Phone
            && !self.pieces.phone.auto
            && shown
            && self.v.cfg.share
            && !self.v.locked;
        let phone = &mut self.pieces.phone;
        if !wanted {
            phone.bridge = None
        } else {
            let files = phone.picked(&self.v);
            match &phone.bridge {
                Some(b) => b.offer(files),
                None => phone.bridge = Some(crate::share::Pont::open(&self.s, files)),
            }
        }
        let moving = phone
            .bridge
            .as_ref()
            .is_some_and(|b| b.asking() || self.v.share.jobs.iter().any(|j| j.stage.live()));
        if moving != phone.moving {
            phone.moving = moving;
            // Le clavier est rendu puis repris : ce n'est pas un départ.
            self.focus_seen = false
        }
    }

    /// Le téléphone envoie quelque chose : l'encoche descend le dire, dès que rien d'autre n'est ouvert.
    fn phone_calls(&mut self) {
        let x = &self.v.share;
        let seen = self.pieces.phone.seen;
        let came = |j: &&crate::share::Job| !j.out && j.id > seen;
        // KDE Connect range sans demander : c'est une fois arrivé qu'on le montre.
        let done = x.jobs.iter().filter(came).any(|j| !j.stage.live());
        let last = (x.jobs.iter().filter(came).map(|j| j.id))
            .chain(x.offer.iter().map(|o| o.id))
            .max()
            .unwrap_or(seen);
        if last <= seen {
            return;
        }
        let calls = done || x.offer.as_ref().is_some_and(|o| o.id > seen);
        // Devant un jeu ou un film, il attend : l'écran se libère, et il se montre.
        let free = !self.v.zen && !self.fullscreen_here();
        if calls && self.lead && free && self.open == Open::None {
            self.set_open(Open::Phone);
            self.pieces.phone.auto = true
        }
        if !calls || self.open == Open::Phone {
            self.pieces.phone.seen = last
        }
    }

    pub fn ui(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.now = ctx.input(|i| i.time);
        self.img.poll(&ctx);
        self.snapshot();
        self.phone_calls();
        self.panes.clear();
        {
            let d = self.s.get();
            crate::haptic::follow(&d);
        }
        let tgt = Self::target(&self.s);
        if tgt != self.to {
            self.from = self.t;
            self.to = tgt;
            self.fade = 0.0
        }
        if self.fade < 1.0 {
            self.fade = if pace().kind == Motion::Off {
                1.0
            } else {
                (self.fade
                    + dt * pace().speed
                        / if self.from.dark == self.to.dark {
                            0.6
                        } else {
                            1.0
                        })
                .min(1.0)
            };
            self.t = self
                .from
                .lerp(&self.to, self.fade * self.fade * (3.0 - 2.0 * self.fade));
            self.t.apply(&ctx);
            ctx.request_repaint();
        }
        #[cfg(test)]
        let now = self.clock_override.unwrap_or_else(Local::now);
        #[cfg(not(test))]
        let now = Local::now();
        self.clock = now;
        let screen = ctx.viewport_rect();
        let dropped: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !dropped.is_empty() {
            let g = &mut self.s.get().drag;
            g.away = None;
            g.land(dropped, None);
            ctx.request_repaint()
        }
        self.v.drag.over |= hovering;

        // Fermetures : Échap, perte de focus, clic à côté, autre fenêtre activée.
        let act = self
            .v
            .windows
            .iter()
            .find(|w| w.active)
            .map(|w| w.id.clone());
        if act != self.active {
            if self.modal() && act.is_some() && !matches!(self.open, Open::Search | Open::App) {
                self.set_open(Open::None)
            }
            self.active = act;
        }
        let focused = ctx.input(|i| i.focused);
        if focused {
            self.focus_seen = true
        }
        if self.keyboard() && self.focus_seen && !focused {
            // L'accueil reste là quand on va copier une adresse dans une fenêtre : il rend seulement le clavier.
            if matches!(self.open, Open::Welcome | Open::Link) {
                (self.typing, self.focus_seen) = (false, false);
                ctx.memory_mut(|m| m.stop_text_input())
            } else {
                self.set_open(Open::None)
            }
        }
        // Ctrl+Z revient sur ce que le message vient de dire, sauf au milieu d'une phrase : là, il corrige la frappe.
        if self.v.undo
            && !midway(&ctx)
            && self.s.get().undoable()
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z))
        {
            self.s.undo();
        }
        if ctx.input(|i| i.key_pressed(Key::Escape))
            && !self.pieces.panel_mut(self.open).is_some_and(|p| p.back())
        {
            if self.open == Open::Welcome {
                self.welcome_end()
            } else if self.has_back(self.open) {
                self.go_back()
            } else {
                self.set_open(Open::None)
            }
        }

        // Places au repos.
        let p = root.painter().clone();
        let hb = self.v.bar_h();
        self.width = screen.width();
        // À côté de la barre des tâches, le bas de l'écran s'arrête à elle.
        let floor = self.v.floor / crate::config::UI_SCALE;
        self.high = screen.height() - floor;
        self.headset_tick(&ctx);
        self.beam_tick(&ctx);
        self.bridge_tick();
        let full = self.fullscreen_here();
        let around = pill::Around {
            busy: self.open != Open::None,
            seen: !self.vis_of(Slot::Pill).hidden,
            away: full || self.v.locked,
            blind: full || self.v.locked || self.v.zen || self.opened() == Some(Slot::Pill),
            read: self.open == Open::Hub && self.pieces.hub.tab == hub::NOTIFS,
            agents: self.open == Open::Agents,
        };
        self.pieces.pill.update(&self.v, now, &ctx, around);
        let pw = self.lend(|pieces, cx| pieces.pill.width(&p, cx));
        let plan = self.plan(&p, pw);
        let (ww, sw) = (plan.meters.w, plan.buttons.w);
        let mk =
            |s: place::Span, (y, h): (f32, f32)| Rect::from_min_size(pos2(s.x, y), vec2(s.w, h));
        let row = |i: Slot| self.v.cfg.row(self.low(i));
        let mut closed = Slots([Rect::NOTHING; 5]);
        closed[Slot::Dock] = mk(plan.apps, row(Slot::Dock));
        closed[Slot::Meters] = mk(plan.meters, row(Slot::Meters));
        closed[Slot::Status] = mk(plan.buttons, row(Slot::Status));
        closed[Slot::Pill] = mk(plan.pill, self.v.cfg.pill_row());
        // Une bulle naît au ras de la barre, sous l'élément qui l'appelle.
        let pop = if self.opened() == Some(Slot::Bubble) {
            self.open
        } else {
            self.body[Slot::Bubble].shown
        };
        let (y, h) = row(Slot::Bubble);
        let under = y + h;
        closed[Slot::Bubble] =
            Rect::from_center_size(pos2(self.pop_x(pop), under + 6.0), vec2(70.0, 8.0));
        let nh = self.notched();
        if nh {
            closed[Slot::Pill].min.y = 0.0
        }

        self.visibility(&ctx, Band::Main);
        self.visibility(&ctx, Band::Top);
        // Les îlots glissent hors de l'écran ; une alerte peut laisser la pilule seule.
        let keep = if self.v.zen || full {
            self.pieces.pill.loud()
        } else {
            self.pieces.pill.alert()
        };
        let leaves = Slot::ALL.map(|i| self.vis_of(i).hidden && !(i == Slot::Pill && keep));
        for (i, away) in Slot::ALL.into_iter().zip(leaves) {
            if away {
                let r = &mut closed[i];
                let out = Y + r.height().max(hb) + 14.0 + if self.low(i) { floor } else { 0.0 };
                *r = r.translate(vec2(0.0, -out))
            }
        }
        // Devant un navigateur, l'alerte flotte sous les onglets et l'adresse au lieu de les couvrir.
        if self.vis_of(Slot::Pill).hidden && keep && self.over_tabs(self.low(Slot::Pill)) {
            closed[Slot::Pill] =
                mk(plan.pill, (Y, H)).translate(vec2(0.0, 96.0 / crate::config::UI_SCALE))
        }
        let mut targets = Slots(closed.0);
        // Dès que la souris arrive, l'encoche s'étire vers elle : on sent qu'elle va s'ouvrir.
        if self.hover_since.is_some() && self.open == Open::None && pace().kind != Motion::Off {
            let r = &mut targets[Slot::Pill];
            *r = Rect::from_min_max(r.min - vec2(9.0, 0.0), r.max + vec2(9.0, 5.0))
        }
        if let Some(i) = self.opened() {
            let bubble = i == Slot::Bubble;
            let sz = self.panel_size(self.open);
            let x = if bubble {
                (self.pop_x(self.open) - sz.x / 2.0).clamp(M, (screen.right() - M - sz.x).max(M))
            } else {
                (screen.width() - sz.x) / 2.0
            };
            targets[i] = Rect::from_min_size(
                pos2(
                    x,
                    if bubble {
                        under + 8.0
                    } else if nh {
                        0.0
                    } else {
                        Y
                    },
                ),
                sz,
            );
            // Les réglages restent au centre de l'écran : ils ne bougent pas quand on change la barre depuis eux.
            if self.open.from() == Some(Anchor::Center) {
                targets[i] = Rect::from_center_size(screen.center(), sz)
            }
        }
        let landed = (self.v.shelf.n, self.v.got.as_ref().map_or(0, |g| g.n));
        let was = std::mem::replace(&mut self.landed, landed);
        // Un fichier vient d'arriver dans l'encoche : elle le reçoit.
        if !self.first && pace().kind == Motion::Lively && (landed.0 > was.0 || landed.1 > was.1) {
            self.body[Slot::Pill].rect.land()
        }
        let mouse = ctx
            .input(|i| i.pointer.latest_pos())
            .map_or(screen.center().x, |m| m.x);
        for (i, away) in Slot::ALL.into_iter().zip(leaves) {
            let opened = self.opened() == Some(i);
            let gone = i != Slot::Bubble && away;
            // La barre sort depuis la souris : l'îlot le plus proche part d'abord, et avec le plus d'élan.
            if self.body[i].gone
                && !gone
                && pace().kind == Motion::Lively
                && self.opened().unwrap_or(Slot::Pill) != i
            {
                let far = (targets[i].left() - mouse)
                    .max(mouse - targets[i].right())
                    .max(0.0);
                (self.body[i].due, self.body[i].near) = (
                    self.now + (far as f64 / 8000.0).min(0.12),
                    Some((1.0 - far / 500.0).max(0.0)),
                );
            }
            if gone || opened {
                self.body[i].near = None
            }
            self.body[i].gone = gone;
            if self.body[i].near.is_some() && self.now < self.body[i].due {
                ctx.request_repaint_after_secs((self.body[i].due - self.now) as f32);
                continue;
            }
            if self.first {
                self.body[i].rect = SpringRect::new(targets[i]);
                // Le tout premier lancement : la barre entre en scène, l'encoche d'abord.
                if self.welcoming() && pace().kind == Motion::Lively && i != Slot::Bubble {
                    let away = vec2(0.0, -(targets[i].bottom() + 14.0));
                    self.body[i].rect = SpringRect::new(targets[i].translate(away));
                    let turn = match i {
                        Slot::Pill => 0.0,
                        Slot::Dock => 0.14,
                        _ => 0.26,
                    };
                    (self.body[i].due, self.body[i].near) = (self.now + 0.15 + turn, Some(0.5));
                    self.body[i].low = self.low(i);
                    ctx.request_repaint();
                    continue;
                }
            }
            // Un îlot qui change de bord entre par le nouveau au lieu d'y apparaître d'un coup.
            else if i != Slot::Bubble && self.body[i].low != self.low(i) {
                self.body[i].rect =
                    SpringRect::new(closed[i].translate(vec2(0.0, -(closed[i].bottom() + 14.0))))
            }
            // Une bulle naît sous le bouton pressé, pas là où la précédente s'est refermée.
            // Elle passe d'un bord à l'autre : pareil, sans traverser l'écran.
            else if i == Slot::Bubble
                && opened
                && (self.body[i].prog == 0.0 || self.body[i].low != self.low(i))
            {
                if self.body[i].prog > 0.0 {
                    self.left = None
                }
                self.body[i].set = false;
                self.body[i].rect = SpringRect::new(closed[i])
            }
            self.body[i].low = self.low(i);
            self.body[i].rect.to(targets[i]);
            match self.body[i].near {
                // Soudée au bord, l'encoche ne rebondit pas : on verrait le jour derrière.
                Some(n) => {
                    self.body[i].rect.step_with(
                        dt,
                        (
                            19.0 + 6.0 * n,
                            if i == Slot::Pill && nh {
                                0.95
                            } else {
                                0.90 - 0.36 * n
                            },
                        ),
                    );
                    if self.body[i].rect.done() {
                        self.body[i].near = None
                    }
                }
                None => self.body[i].rect.step(dt),
            }
            if !self.body[i].rect.done() {
                ctx.request_repaint()
            }
            let h = self.body[i].rect.rect().height();
            let full = if opened {
                targets[i].height()
            } else {
                self.panel_size(self.body[i].shown).y
            };
            let base = closed[i].height();
            self.body[i].prog = if self.body[i].shown == Open::None {
                0.0
            } else {
                ((h - base) / (full - base).max(1.0)).clamp(0.0, 1.0)
            };
            // Une fois ouvert, il l'est : changer de taille ou de contenu n'est pas s'ouvrir à nouveau.
            let b = &mut self.body[i];
            b.set = opened && (b.set || b.prog > 0.97);
            if b.set {
                b.prog = 1.0
            }
            if self.body[i].prog == 0.0 && !opened {
                self.body[i].shown = Open::None
            }
        }
        self.first = false;
        self.rest(&ctx);

        self.welcome_tick(&ctx);
        self.shelf_tick(&ctx);
        self.hover_logic(&ctx, now);
        // L'îlot ouvert (encoche centrale / bulle) passe strictement au-dessus des îlots latéraux.
        let mut order = Slot::ALL;
        order.sort_by(|a, b| {
            let z = |s: Slot| {
                let p = self.body[s].prog;
                if p > 0.0 {
                    2.0 + p
                } else if s == Slot::Pill {
                    1.0
                } else {
                    0.0
                }
            };
            z(*a).total_cmp(&z(*b))
        });
        for (r, low) in self.strips() {
            let r = self.on(r, low);
            self.panes.push((r, 0.0));
            root.painter().rect_filled(r, 0.0, self.t.bg);
            root.painter().hline(
                r.x_range(),
                if low { r.top() } else { r.bottom() },
                Stroke::new(1.0, self.t.line),
            );
        }
        for i in order {
            if (i == Slot::Meters && ww < 1.0)
                || (i == Slot::Status && sw < 1.0)
                || (i == Slot::Bubble
                    && self.opened() != Some(i)
                    && self.body[Slot::Bubble].prog < 0.02)
                || self.body[i].rect.rect().bottom() < -8.0
            {
                continue;
            }
            self.draw_island(root, i, targets[i]);
        }
        let dock = std::mem::take(&mut self.pieces.dock.items);
        self.img.guest = true;
        self.peek_ui(root, &dock);
        self.whole_ui(root);
        self.img.guest = false;
        self.pieces.dock.items = dock;
        // Les mesures ne tournent vraiment que si quelqu'un les regarde.
        let controls = self.open == Open::Hub && self.pieces.hub.tab == hub::CONTROLS;
        let want = if controls {
            2
        } else if matches!(self.open, Open::Net) {
            1
        } else {
            0
        };
        let want = (want, controls || self.open == Open::Net);
        if want != self.want {
            self.want = want;
            self.s.get().look(self.id, |l| *l = want);
            self.s.poke()
        }
        // Le son non plus n'est écouté que si des barres de musique se voient.
        let heard = std::mem::take(&mut self.beat.heard);
        if heard != self.heard {
            self.heard = heard;
            self.s.meter.look(self.id, heard)
        }
        // Clic à côté d'un panneau.
        if self.modal()
            && ctx.input(|i| i.pointer.any_pressed())
            && let Some(m) = ctx.input(|i| i.pointer.interact_pos())
            && let Some(o) = self.opened()
            && !self.on(targets[o], self.low(o)).contains(m)
            && !Slot::FIXED.iter().any(|i| {
                self.see()
                    .reach(self.on(closed[*i], self.low(*i)), *i)
                    .contains(m)
            })
        {
            self.set_open(Open::None);
            ctx.request_repaint();
        }
        // Un panneau qui se ferme ou change de page emporte la lumière du bouton pressé.
        if (self.was.0 != Open::None && self.was.0 != self.open)
            || self.was.1 != self.pieces.hub.tab
        {
            drop_glow(&ctx)
        }
        self.was = (self.open, self.pieces.hub.tab);
        draw_glow(root, &self.t);
        let ms = 60_000 - (now.second() * 1000 + now.timestamp_subsec_millis()) as u64 % 60_000;
        ctx.request_repaint_after(std::time::Duration::from_millis(ms + 20));
    }

    /// Un panneau refermé rend sa mémoire : son état, ses images, celles des fenêtres. La barre garde ses icônes.
    /// Une seconde et demie de répit : rouvrir aussitôt le même panneau ne recharge rien.
    fn rest(&mut self, ctx: &Context) {
        const WAIT: f64 = 1.5;
        if self.open != Open::None
            || Slot::ALL.iter().any(|i| self.body[*i].shown != Open::None)
            || self.peek.visible()
        {
            self.busy_at = Some(self.now);
            return;
        }
        let Some(at) = self.busy_at else { return };
        let left = WAIT - (self.now - at);
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            return;
        }
        self.busy_at = None;
        self.pieces.shut();
        self.peek.rest(&self.s, &self.v);
        self.img.rest();
        // La carte graphique ne reprend les images qu'à la fin de celle-ci : on range juste après, hors de l'interface.
        crate::services::tidy_soon()
    }

    /// Place sur l'écran de ce qui se compte depuis un bord.
    fn on(&self, r: Rect, low: bool) -> Rect {
        place::on_screen(r, low, self.high)
    }
    /// Où l'on voit un îlot en ce moment.
    fn seen(&self, i: Slot) -> Rect {
        self.on(self.body[i].rect.rect(), self.low(i))
    }

    /// Décide si la barre se montre : jamais devant une application, sauf appel du curseur au bord.
    fn visibility(&mut self, ctx: &Context, g: Band) {
        let low = g == Band::Main;
        // Rien ne vit au bord opposé aux îlots flottants.
        if self.band(low) == 0.0 {
            self.vis[g] = Vis::default();
            return;
        }
        let covered = if let Some(hide) = self.staged() {
            hide
        } else {
            self.v.zen
                || match self.v.cfg.show(low) {
                    Show::Fixed => self.fullscreen_here(),
                    Show::Dodge => {
                        !self.v.desktop
                            && self
                                .v
                                .windows
                                .iter()
                                .any(|w| self.here(w) && if low { w.low } else { w.top })
                    }
                }
        };
        let t = ctx.input(|i| i.time);
        let m = ctx.input(|i| i.pointer.hover_pos());
        let mut v = self.vis[g];
        let was = v.summoned;
        if self.v.edge_hit[low as usize] && covered && !v.summoned {
            v.summoned = true;
            v.grace = t + 0.9;
            v.away_since = None
        }
        let edge = self.v.edge_held[low as usize]
            || self.v.edge[low as usize]
            || m.is_some_and(|m| {
                if low {
                    m.y >= ctx.viewport_rect().bottom() - 3.0
                } else {
                    m.y < 3.0
                }
            });
        if !covered {
            self.vis[g] = Vis::default();
            return;
        }
        if v.summoned && !was {
            self.pushed()
        }
        // Une bulle appelée au clavier fait venir la barre d'où elle sort : jamais de panneau suspendu dans le vide.
        if self.opened() == Some(Slot::Bubble)
            && self.open.from() != Some(Anchor::Center)
            && self.side(self.low(Slot::Bubble)) == g
        {
            v.summoned = true
        }
        if v.summoned {
            // Chaque bord ne retient que ce qui en sort : ses îlots, sa bulle, son aperçu.
            let mine = |i: Slot| self.side(self.low(i)) == g;
            let on = t < v.grace
                || edge
                || (self.side(self.peek.low) == g && self.peek.on())
                || self.opened().is_some_and(mine)
                || ctx.input(|i| i.pointer.any_down())
                || m.is_some_and(|m| {
                    (!low && m.y < self.band(false) + 8.0)
                        || Slot::ALL.into_iter().any(|i| {
                            mine(i)
                                && (i != Slot::Bubble || self.body[Slot::Bubble].prog > 0.0)
                                && self
                                    .on(self.body[i].rect.rect(), low)
                                    .expand(6.0)
                                    .contains(m)
                        })
                        || self
                            .strips()
                            .iter()
                            .any(|s| s.1 == low && self.on(s.0, low).contains(m))
                });
            if on {
                v.away_since = None
            } else {
                let st = *v.away_since.get_or_insert(t);
                if t - st > if self.over_tabs(low) { 0.22 } else { 0.45 } {
                    v.summoned = false;
                    v.away_since = None
                } else {
                    ctx.request_repaint_after_secs(0.05)
                }
            }
        } else if edge {
            let st = *v.edge_since.get_or_insert(t);
            if t - st >= 0.12 {
                v.summoned = true;
                v.edge_since = None;
                self.pushed()
            } else {
                ctx.request_repaint_after_secs(0.02)
            }
        } else {
            v.edge_since = None
        }
        if v.summoned && t < v.grace {
            ctx.request_repaint_after_secs((v.grace - t) as f32 + 0.02)
        }
        v.hidden = !v.summoned;
        self.vis[g] = v;
    }
    /// La fenêtre sous la barre a ses propres onglets ou boutons contre le bord.
    fn over_tabs(&self, low: bool) -> bool {
        !low && !self.v.desktop
            && self
                .v
                .windows
                .iter()
                .find(|w| w.top && self.here(w))
                .is_some_and(|w| w.bare)
    }
    fn here(&self, w: &Win) -> bool {
        self.screen.is_empty() || w.out.is_empty() || w.out == self.screen
    }

    fn hover_logic(&mut self, ctx: &Context, _now: DateTime<Local>) {
        let t = ctx.input(|i| i.time);
        let margin = if self.open == Open::Hub { 12.0 } else { 4.0 };
        let over = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|m| {
            self.see()
                .reach(self.seen(Slot::Pill).expand(margin), Slot::Pill)
                .contains(m)
        });
        if over {
            self.visited = true;
            // Une annonce lue ou rangée sous la souris ne laisse pas place au panneau : on n'a rien demandé d'autre.
            self.shut |= !self.pieces.pill.hoverable()
        } else {
            self.shut = false
        }
        match self.open {
            Open::None
                if over
                    && !self.shut
                    && !ctx.input(|i| i.pointer.any_down())
                    && !self.v.drag.over
                    && !self.pieces.pill.direct(&self.v, self.clock) =>
            {
                let st = *self.hover_since.get_or_insert(t);
                if t - st > 0.34 {
                    if let Some(c) = self.pieces.pill.cell {
                        self.pieces.hub.tab = c.tab()
                    }
                    self.set_open(Open::Hub);
                    ctx.request_repaint()
                } else {
                    ctx.request_repaint_after_secs((0.35 - (t - st) as f32).max(0.0))
                }
            }
            // Un texte commencé retient le panneau ; un champ vide ou une lecture au survol garde une marge confortable.
            Open::Hub
                if !self.aside(Open::Hub)
                    && !over
                    && (!self.by_key || self.visited)
                    && !(self.typing && self.pieces.hub.writing())
                    && !ctx.input(|i| i.pointer.any_down()) =>
            {
                let st = *self.leave_since.get_or_insert(t);
                let wait = if self.typing { 3.0 } else { 0.55 };
                if t - st > wait {
                    self.set_open(Open::None);
                    ctx.request_repaint()
                } else {
                    ctx.request_repaint_after_secs((wait - (t - st)) as f32 + 0.01)
                }
            }
            _ => {
                self.hover_since = None;
                self.leave_since = None
            }
        }
    }

    /// Un îlot fermé se penche à peine vers la souris, et se repose quand on appuie. Ce qui est soudé au bord ne bouge pas.
    fn lean(&mut self, ctx: &Context, i: Slot, r: Rect) -> Vec2 {
        let in_strip = self.strips().iter().any(|s| s.1 == self.low(i));
        let free = i != Slot::Bubble
            && !in_strip
            && !(i == Slot::Pill && self.notched())
            && self.open == Open::None
            && self.body[i].rect.done()
            && pace().kind == Motion::Lively;
        let (at, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        // Jugé sur la place de repos, sans quoi l'îlot fuirait la souris posée sur son bord.
        let to = at
            .filter(|m| free && !down && r.contains(*m))
            .map_or(Vec2::ZERO, |m| {
                let d = (m - r.center()) / r.size() * 2.0;
                vec2(d.x * 3.0, d.y * 2.0)
            });
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let [x, y] = &mut self.body[i].lift;
        (x.to, y.to) = (to.x, to.y);
        let v = vec2(x.step(dt, 18.0, 0.7), y.step(dt, 18.0, 0.7));
        let still = x.done() && y.done();
        // Appuyer tasse le verre, relâcher le laisse rebondir : l'îlot entier répond au doigt.
        let over = free && self.v.cfg.single() && at.is_some_and(|m| r.contains(m));
        let b = &mut self.body[i].breath;
        b.to = match (over, down) {
            (true, true) => -1.6,
            (true, false) => 1.0,
            _ => 0.0,
        };
        b.step(dt, 24.0, 0.45);
        if !still || !b.done() {
            ctx.request_repaint()
        }
        v
    }

    fn draw_island(&mut self, root: &mut Ui, i: Slot, target: Rect) {
        let ctx = root.ctx().clone();
        // Tombé sur une erreur : il laisse sa place vide un moment. Un panneau peut encore en sortir.
        if self.body[i].prog == 0.0 && self.now < self.body[i].back {
            return;
        }
        let (r, k) = (self.seen(i), self.body[i].prog);
        let r = r.translate(self.lean(&ctx, i, r) * (1.0 - k));
        let radius = lerp(24.0..=R_PANEL, k);
        // Le panneau central recouvre un îlot voisin : au lieu de le trancher au milieu d'un mot ou de le laisser
        // transparaître sous le verre, l'îlot voisin s'efface proprement pendant l'ouverture du panneau central.
        let mut shown = Rect::EVERYTHING;
        let neighbour = !matches!(i, Slot::Bubble | Slot::Pill);
        let mut fade_side = 1.0f32;
        if neighbour && self.body[Slot::Pill].prog > 0.0 && self.low(Slot::Pill) == self.low(i) {
            let c = self.seen(Slot::Pill);
            if r.intersects(c.expand2(vec2(12.0, 0.0))) {
                fade_side = (1.0 - self.body[Slot::Pill].prog * 2.5).clamp(0.0, 1.0);
                if fade_side <= 0.01 {
                    return;
                }
            }
            if r.center().x < c.center().x {
                shown.max.x = c.left()
            } else {
                shown.min.x = c.right()
            }
        }
        let mut skin = self.t;
        // Un panneau porte du texte : son fond est plus dense que celui de la barre.
        skin.bg = skin.bg.lerp_to_gamma(Self::solid(&self.s).bg, 0.35 * k);
        // Sur une barre pleine, l'encoche fermée n'a pas de fond à elle ; il vient quand elle s'ouvre.
        let fused = i == Slot::Pill && !self.strips().is_empty();
        if i == Slot::Pill && self.notched() && self.body[Slot::Pill].rect.rect().top() < 1.5 {
            // Plus sombre que les îlots : elle prolonge le bord de l'écran.
            let shadow = if self.t.dark { 110.0 } else { 50.0 };
            // Sur la barre des menus, rien ne la soulève tant qu'elle est fermée.
            let lift = if fused { (k * 3.0).min(1.0) } else { 1.0 };
            let shadow = Color32::from_black_alpha((shadow * lift) as u8);
            let c = if fused {
                // Posée sur la barre des menus, elle s'en détache par un ton plus sombre ; ouverte, c'est un panneau.
                if k > 0.0 {
                    self.panes
                        .push((r.with_min_y(r.top() - radius), radius.min(r.height() / 2.0)))
                }
                let mark = if self.t.dark {
                    Color32::from_black_alpha(150)
                } else {
                    self.t.raised.gamma_multiply(0.75)
                };
                skin.bg = skin.bg.gamma_multiply((k * 5.0).min(1.0));
                skin.bg.lerp_to_gamma(mark, (1.0 - k * 5.0).max(0.0))
            } else {
                // Le flou déborde de l'écran : les deux coins du bord restent droits.
                self.panes
                    .push((r.with_min_y(r.top() - radius), radius.min(r.height() / 2.0)));
                skin.bg
            };
            extras::notch_shape(root.painter(), r, radius, c, shadow, self.low(i));
        } else if !(self.strips().iter().any(|s| s.1 == self.low(i)) && neighbour) {
            let mut p = root.painter().with_clip_rect(shown);
            if i == Slot::Bubble || fused {
                p.set_opacity((k * 5.0).min(1.0))
            } else if fade_side < 1.0 {
                p.set_opacity(fade_side)
            }
            self.plate(
                &p,
                r.expand(self.body[i].breath.x * (1.0 - k)),
                radius,
                &skin,
                k,
            )
        }
        let mut clip = r.shrink(1.0).intersect(shown);
        // Une pastille déborde un peu de son îlot : rien à rogner.
        if i == Slot::Dock && self.v.cfg.single() {
            clip = r.expand(4.0).intersect(shown)
        }
        // Les icônes du dock sortent du verre en grandissant.
        if i == Slot::Dock && self.v.cfg.dock() {
            clip.min.y -= 20.0
        }
        // Contenu fermé : s'efface pendant que l'îlot grandit, sans laisser le verre vide.
        // L'heure qui part vers son coin passe sur la date : celle-ci lui laisse la place aussitôt.
        let hub = self.body[i].shown == Open::Hub;
        let a = if hub {
            (1.0 - k / 0.38).clamp(0.0, 1.0)
        } else {
            (1.0 - k * 3.0).clamp(0.0, 1.0)
        } * fade_side;
        if a > 0.0 {
            let mut u = root.new_child(UiBuilder::new().max_rect(r).id_salt(("ilot", i)));
            u.set_clip_rect(self.see().reach(clip, i));
            u.set_opacity(a);
            let drawn = guard::catch(|| {
                #[cfg(test)]
                guard::trap::here(&format!("{i:?}"));
                // Le verre grandit, la ligne de la pilule reste où elle est : elle s'efface sur place au lieu de tomber avec lui.
                let h = 2.0 * self.pieces.pill.hinge.y;
                let at = if i != Slot::Pill || k == 0.0 {
                    r
                } else if self.low(i) {
                    r.with_min_y(r.bottom() - h)
                } else {
                    r.with_max_y(r.top() + h)
                };
                self.lend(|p, cx| {
                    if let Some(p) = p.island(i) {
                        p.draw(&mut u, at, cx)
                    }
                })
            });
            if drawn.is_none() {
                self.island_fell(&ctx, i)
            }
        }
        // Panneau : posé à sa taille finale, révélé par la découpe de l'îlot.
        // La Journée arrive dès que le verre s'ouvre, pendant que la date s'efface encore.
        let b = if hub {
            ((k - 0.10) / 0.70).clamp(0.0, 1.0)
        } else {
            ((k - 0.25) / 0.6).clamp(0.0, 1.0)
        };
        if b > 0.0 && self.body[i].shown != Open::None && self.body[i].shown != self.fallen {
            let what = self.body[i].shown;
            let mut full = if self.open == what {
                target
            } else {
                Rect::from_min_size(self.body[i].rect.rect().min, self.panel_size(what))
            };
            if self.open != what {
                full = Rect::from_center_size(
                    pos2(self.body[i].rect.rect().center().x, full.center().y),
                    full.size(),
                )
            }
            // Arrivé, il se tient aux bords du verre pendant que celui-ci change de taille : ni saut ni vide.
            let live = |full: Rect| {
                if self.body[i].set {
                    full.translate(vec2(0.0, r.top() - full.top()))
                } else {
                    full
                }
            };
            let full = live(self.on(full, self.low(i)));
            let brim = if self.body[i].set {
                r.bottom()
            } else {
                full.bottom()
            };
            let mut b = b;
            if let Some((old, at)) = self
                .left
                .filter(|l| self.slot_of(l.0) == Some(i) && self.open == what)
            {
                let out = self.see().leaving(root, at);
                if out < 1.0 {
                    let size = self.panel_size(old);
                    let was = Rect::from_min_size(pos2(r.center().x - size.x / 2.0, r.top()), size);
                    let mut u =
                        root.new_child(UiBuilder::new().max_rect(was).id_salt(("sortie", i)));
                    u.set_clip_rect(clip);
                    u.set_opacity(b * (1.0 - out).powi(2));
                    u.disable();
                    let (wave, typing) = (std::mem::replace(&mut self.wave.0, -9.0), self.typing);
                    // Celui qui s'en va peut être celui qui vient de tomber : il part alors sans fondu.
                    self.img.guest = true;
                    if guard::catch(|| self.panel(&mut u, old, was, r.bottom(), clip)).is_none() {
                        self.left = None
                    }
                    self.img.guest = false;
                    (self.wave.0, self.typing) = (wave, typing);
                    if old == Open::Hub && i == Slot::Pill && !self.v.cfg.clock_in_status() {
                        self.draw_hinge(root, was, clip, 1.0, b * (1.0 - out))
                    }
                } else {
                    self.left = None
                }
                b *= ((self.now - at) as f32 * pace().speed / 0.16 - 0.35)
                    .clamp(0.0, 1.0)
                    .max((pace().kind == Motion::Off) as u8 as f32);
            }
            let mut u = root.new_child(UiBuilder::new().max_rect(full).id_salt(("panneau", i)));
            u.set_clip_rect(clip);
            u.set_opacity(b);
            if self.open != what {
                u.disable()
            }
            let lit =
                self.left.is_none() && self.pieces.pill.idle() && !self.v.cfg.clock_in_status();
            // Les onglets se découvrent derrière l'heure, à mesure qu'elle va vers son coin : rien ne se lit dessous.
            self.veil = if what == Open::Hub && i == Slot::Pill && lit && k < 1.0 {
                let (at, size, _) = self.hinge_at(root.painter(), r, k);
                at.x + size.x / 2.0 + 12.0
            } else {
                f32::NEG_INFINITY
            };
            self.img.guest = true;
            if guard::catch(|| self.panel(&mut u, what, full, brim, clip)).is_none() {
                self.panel_fell(what)
            }
            self.img.guest = false;
            // Partie de la pilule, l'heure reste allumée tout le long ; si l'heure vit déjà à droite, jamais de doublon.
            if what == Open::Hub && i == Slot::Pill && !self.v.cfg.clock_in_status() {
                self.draw_hinge(root, r, clip, k, if lit { 1.0 } else { b })
            }
        } else if k > 0.0
            && self.body[i].shown == Open::Hub
            && i == Slot::Pill
            && self.pieces.pill.idle()
            && !self.v.cfg.clock_in_status()
        {
            self.draw_hinge(root, r, clip, k, 1.0)
        }
    }
    /// L'heure est la charnière de l'encoche : la même, de la pilule jusqu'au coin du panneau, sans jamais s'éteindre.
    fn draw_hinge(&self, root: &Ui, r: Rect, clip: Rect, k: f32, alpha: f32) {
        let p = root.painter().with_clip_rect(clip);
        let (at, size, g) = self.hinge_at(&p, r, k);
        let zoom = size.y / g.size().y;
        let mut s = epaint::TextShape::new(Pos2::ZERO, g, self.t.text);
        if zoom < 1.0 {
            s.transform(emath::TSTransform::from_scaling(zoom))
        }
        s.pos = at - size / 2.0;
        s.opacity_factor = alpha;
        p.add(s);
    }
    /// Son milieu, sa taille et son texte à ce point du trajet.
    fn hinge_at(&self, p: &Painter, r: Rect, k: f32) -> (Pos2, Vec2, std::sync::Arc<Galley>) {
        let from = pos2(
            r.center().x + self.pieces.pill.hinge.x,
            if self.low(Slot::Pill) {
                r.bottom() - self.pieces.pill.hinge.y
            } else {
                r.top() + self.pieces.pill.hinge.y
            },
        );
        let g = p.layout_no_wrap(
            Local::now().format("%H:%M").to_string(),
            display(20.0),
            self.t.text,
        );
        let to = pos2(
            r.left() + 16.0 + g.size().x / 2.0,
            r.top() + 34.0 + self.lid,
        );
        if self.v.cfg.clock_in_status() {
            return (to, g.size(), g);
        }
        let (at, size) = (from + (to - from) * k, k);
        (at, g.size() * lerp(13.0 / 20.0..=1.0, size), g)
    }
    /// Contenu d'un panneau. `brim` : bas du verre à cet instant.
    fn panel(&mut self, u: &mut Ui, what: Open, mut full: Rect, brim: f32, clip: Rect) {
        self.brim = brim;
        let foot = self.tip_h(what);
        let mut above = false;
        if what == self.open || self.open == Open::None {
            self.lid = 0.0
        }
        if what == self.open {
            let i = self.slot_of(what).unwrap_or(Slot::Pill);
            // Barre en bas : le message vient au-dessus, et rien ne bouge sous la souris.
            if self.tips.lifts(foot > 0.0, self.now) && self.low(i) && self.body[i].set {
                let h = full.height() - foot;
                self.lid = brim - h - full.top();
                full = Rect::from_min_size(pos2(full.left(), brim - h), vec2(full.width(), h));
                if foot > 0.0 {
                    above = true;
                    let q = Rect::from_min_size(
                        full.min - vec2(0.0, tips::TIP),
                        vec2(full.width(), tips::TIP),
                    );
                    self.tip_ui(u, q, q.bottom());
                    u.set_clip_rect(clip.with_min_y(clip.min.y.max(full.top())));
                }
            }
        }
        if self.has_back(what) {
            // La musique garde le retour dans la marge de la pochette : pas de bande vide au-dessus.
            let music = what == Open::Music;
            let at = full.min + vec2(16.0, if music { 16.0 } else { 12.0 });
            if self.see().chip(
                u,
                Rect::from_min_size(at, vec2(112.0, 28.0)),
                &format!("‹  {}", hub::TABS[self.pieces.hub.tab]),
                "retour",
            ) {
                self.go_back()
            }
            if !music {
                full.min.y += BACK;
            }
        }
        if foot > 0.0 && !above {
            full.max.y -= tips::TIP;
            self.brim -= tips::TIP;
            let q =
                Rect::from_min_size(pos2(full.left(), self.brim), vec2(full.width(), tips::TIP));
            self.tip_ui(u, q, q.top());
            u.set_clip_rect(clip.with_max_y(clip.max.y.min(self.brim)));
        }
        #[cfg(test)]
        guard::trap::here(&format!("{what:?}"));
        self.lend(|p, cx| {
            if let Some(p) = p.panel_mut(what) {
                p.draw(u, full, cx)
            }
        })
    }
    /// Trois erreurs de suite : l'îlot reste éteint jusqu'au prochain lancement, les autres continuent.
    fn island_fell(&mut self, ctx: &Context, i: Slot) {
        let (now, b) = (self.now, &mut self.body[i]);
        let wait = b.falls.fell();
        b.back = if b.falls.fails() < 3 {
            now + wait.as_secs_f64()
        } else {
            f64::INFINITY
        };
        ctx.request_repaint_after(wait);
    }
    /// Le panneau se referme ; rouvert, il repart à neuf.
    fn panel_fell(&mut self, what: Open) {
        if self.open == what {
            self.set_open(Open::None)
        }
        self.fallen = what;
        self.s.toast("Ce panneau a eu un souci, il s'est refermé");
    }

    fn panel_size(&self, o: Open) -> Vec2 {
        self.pieces
            .panel(o)
            .map_or(vec2(10.0, H), |p| p.size(&self.see()))
            + vec2(
                0.0,
                if self.has_back(o) && o != Open::Music {
                    BACK
                } else {
                    0.0
                } + self.tip_h(o),
            )
    }

    // ---------- widgets ----------
    /// Demande sa part à chaque îlot, partage, puis dit à chacun ce qu'il a obtenu.
    fn plan(&mut self, p: &Painter, pill: f32) -> place::Plan {
        let width = self.width;
        let (mut room, mut slim) = (0.0, 0);
        let (plan, keep) = self.lend(|pieces, cx| {
            let mut want = place::Want {
                pill,
                single: cx.v.cfg.single(),
                ..Default::default()
            };
            for i in Slot::FIXED {
                if let Some(x) = pieces.island(i) {
                    x.want(p, cx, &mut want)
                }
            }
            slim = place::yield_soft(width, &mut want);
            room = place::pill_room(width, &want);
            let keep = (want.tray / 32.0).round() as usize;
            let plan = place::solve(width, &want);
            for i in Slot::FIXED {
                if let Some(x) = pieces.island(i) {
                    x.got(&plan)
                }
            }
            (plan, keep)
        });
        self.v.slim = slim;
        self.v.tray_keep = keep;
        // Elle choisit quoi dire avec la place d'ici ; à l'image suivante, elle tient dedans.
        if self.v.room != Some(room) {
            self.v.room = Some(room);
            p.ctx().request_repaint()
        }
        plan
    }
    /// Case de la barre sous un point.
    fn item_at(&self, m: Pos2) -> Option<DockItem> {
        self.pieces.dock.item_at(
            m,
            self.see().reach(self.seen(Slot::Dock), Slot::Dock),
            &self.v,
        )
    }

    // ---------- îlot d'état ----------
}

impl View {
    /// Une fenêtre attend là où l'on était, et peut recevoir la copie.
    pub(super) fn pastes(&self) -> bool {
        !self.desktop && crate::paste::target(self.can_paste, &self.front, &self.windows).is_some()
    }
    /// Ce qui vient d'être dit, et si l'on peut revenir dessus.
    fn said(&self) -> Option<(&str, bool)> {
        let (s, at) = self.toast.as_ref()?;
        let life = if self.undo {
            crate::state::REGRET
        } else {
            Duration::from_secs(4)
        };
        (at.elapsed() < life).then_some((s.as_str(), self.undo))
    }
}
#[derive(Clone)]
pub(crate) struct DockItem {
    app: Option<App>,
    key: String,
    name: String,
    wins: Vec<Win>,
}
impl DockItem {
    fn id(&self) -> String {
        self.key.clone()
    }
    fn icon_key(&self) -> String {
        if let Some(w) = self.wins.first() {
            w.icon_key(self.app.as_ref())
        } else {
            format!("icon:{}", self.app.as_ref().map_or(&self.key, |a| &a.icon))
        }
    }
}

pub(crate) fn find_app<'a>(apps: &'a [App], w: &str) -> Option<&'a App> {
    if w.is_empty() {
        return None;
    }
    let l = w.to_lowercase();
    // Un jeu Steam : son lanceur porte le même numéro que sa fenêtre.
    if let Some(n) = l.strip_prefix("steam_app_")
        && let Some(a) = apps.iter().find(|a| {
            a.exec
                .split("rungameid/")
                .nth(1)
                .is_some_and(|x| x.split(|c: char| !c.is_ascii_digit()).next() == Some(n))
        })
    {
        return Some(a);
    }
    // Identifiants Windows du type « {GUID}\\dossier\\app.exe ».
    if let Some(f) = l.rsplit('\\').next().filter(|f| f.ends_with(".exe"))
        && let Some(a) = apps.iter().find(|a| a.id.to_lowercase().ends_with(f))
    {
        return Some(a);
    }
    apps.iter()
        .find(|a| {
            a.id.eq_ignore_ascii_case(w)
                || a.class.eq_ignore_ascii_case(w)
                || a.exec.eq_ignore_ascii_case(w)
        })
        .or_else(|| {
            apps.iter()
                .find(|a| a.id.to_lowercase().rsplit('.').next() == Some(&l))
        })
        .or_else(|| {
            let f = std::path::Path::new(&l).file_stem()?.to_str()?.to_owned();
            apps.iter().find(|a| a.name.to_lowercase() == f)
        })
}

/// Icône d'application, ou pastille avec l'initiale en attendant.
pub(crate) fn app_icon(p: &Painter, r: Rect, img: &mut Images, key: &str, name: &str, t: &Theme) {
    // Nos propres outils : le glyphe suffit.
    let base = key.split('\u{1f}').next().unwrap_or(key);
    let own = base
        .rsplit("lucarne-")
        .next()
        .filter(|_| base.contains("lucarne-"))
        .and_then(|k| search::TOOLS.iter().find(|t| t.0 == k));
    if let Some(o) = own {
        rr(p, r, r.width() * 0.3, t.fill);
        text(
            p,
            r.center(),
            Align2::CENTER_CENTER,
            o.3,
            icon_fill(r.height() * 0.62),
            t.on_accent,
        );
    } else if let Some(x) = img.get(key, 96) {
        p.image(
            x.id(),
            r,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        rr(p, r, r.width() * 0.3, t.accent.gamma_multiply(0.25));
        let c = name
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        text(
            p,
            r.center(),
            Align2::CENTER_CENTER,
            c,
            semi(r.height() * 0.5),
            t.accent,
        );
    }
}
pub(crate) fn vol_icon(v: f32, muted: bool) -> &'static str {
    if muted {
        ic::SPEAKER_X
    } else if v <= 0.01 {
        ic::SPEAKER_NONE
    } else if v < 0.5 {
        ic::SPEAKER_LOW
    } else {
        ic::SPEAKER_HIGH
    }
}
pub(crate) fn sky(code: u32, day: bool) -> (&'static str, &'static str) {
    match code {
        0 => (if day { ic::SUN } else { ic::MOON_STARS }, "Dégagé"),
        1 | 2 => (if day { ic::CLOUD_SUN } else { ic::MOON }, "Éclaircies"),
        3 => (ic::CLOUD, "Couvert"),
        45 | 48 => (ic::CLOUD_FOG, "Brouillard"),
        71..=77 | 85 | 86 => (ic::CLOUD_SNOW, "Neige"),
        95..=99 => (ic::CLOUD_LIGHTNING, "Orage"),
        _ => (ic::CLOUD_RAIN, "Pluie"),
    }
}
pub(crate) fn hms(s: i64) -> String {
    let s = s.max(0);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
pub(crate) fn month_days(y: i32, m: u32) -> (u32, u32) {
    let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or_default();
    let next = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1)
    }
    .unwrap_or_default();
    (
        first.weekday().num_days_from_monday(),
        (next - first).num_days() as u32,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Style;
    #[test]
    fn calendrier() {
        assert_eq!(month_days(2026, 12), (1, 31)); // mardi
        assert_eq!(month_days(2028, 2), (1, 29));
    }
    /// Toutes les dispositions, à plusieurs largeurs : rien ne se chevauche, rien ne sort de l'écran.
    #[test]
    fn ilots_a_leur_place() {
        let run = |c: Config, size: Vec2, open: Open| {
            let (ctx, s) = (Context::default(), crate::state::Shared::demo());
            {
                let mut d = s.get();
                d.cfg = Config {
                    welcomed: true,
                    ..c
                };
                d.status = Status {
                    vol: 0.5,
                    wifi: Some(true),
                    battery: Some((0.5, false)),
                    brightness: Some(0.5),
                    bt: Some(true),
                    mic_muted: true,
                    ..Default::default()
                };
                d.windows = (0..9)
                    .map(|i| Win {
                        id: i.to_string(),
                        title: format!("Fenêtre {i}"),
                        app: format!("app{i}"),
                        ..Default::default()
                    })
                    .collect();
                d.tray = (0..12)
                    .map(|i| Tray {
                        id: i.to_string(),
                        name: "x".into(),
                        ..Default::default()
                    })
                    .collect();
                (d.stats.cpu, d.stats.down) = ([0.5].into(), [1e6].into());
                d.desktop = true;
            }
            let mut sh = Shell::new(&ctx, s);
            // Date fixe (lundi 28 décembre 2026) : places.txt ne casse plus selon le jour de la semaine ou le fuseau horaire.
            sh.clock_override = chrono::NaiveDate::from_ymd_opt(2026, 12, 28)
                .and_then(|d| d.and_hms_opt(12, 0, 0))
                .and_then(|dt| dt.and_local_timezone(Local).single());
            for f in 0..60 {
                if f == 1 {
                    sh.set_open(open)
                }
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    time: Some(f as f64 / 30.0),
                    focused: true,
                    ..Default::default()
                };
                ctx.run_ui(raw, |ui| sh.ui(ui)).textures_delta.clear();
            }
            sh
        };
        let mut places = String::new();
        for w in [1066.0, 1600.0] {
            let size = vec2(w, 800.0);
            let screen = Rect::from_min_size(Pos2::ZERO, size).expand(0.5);
            for (style, name, _) in Style::ALL {
                let mut c = Config::default();
                c.wear(style);
                let ctx = format!("largeur {w}, {name}");
                let sh = run(c, size, Open::None);
                places += &format!("{w} {style:?}");
                // La largeur de l'encoche dépend de l'heure qu'il est : seuls son centre et sa hauteur comptent.
                for i in Slot::FIXED {
                    let r = sh.seen(i);
                    places += &if i == Slot::Pill {
                        format!(" {:.1}/{:.1}/{:.1}", r.center().x, r.top(), r.height())
                    } else {
                        format!(
                            " {:.1}/{:.1}/{:.1}/{:.1}",
                            r.left(),
                            r.top(),
                            r.width(),
                            r.height()
                        )
                    }
                }
                places += "\n";
                let v: Vec<Rect> = Slot::FIXED
                    .into_iter()
                    .map(|i| sh.seen(i))
                    .filter(|r| r.width() > 2.0)
                    .collect();
                for (i, a) in v.iter().enumerate() {
                    assert!(screen.contains_rect(*a), "{a:?} sort de l'écran : {ctx}");
                    for b in &v[i + 1..] {
                        assert!(
                            !a.shrink(0.5).intersects(b.shrink(0.5)),
                            "{a:?} et {b:?} se chevauchent : {ctx}"
                        )
                    }
                }
                // Chaque bulle s'ouvre du côté de son bouton, sans sortir de l'écran ; les réglages, au centre.
                for o in [Open::Sound, Open::Prefs] {
                    let sh = run(sh.v.cfg.clone(), size, o);
                    let r = sh.seen(Slot::Bubble);
                    places += &format!(
                        "{o:?} {:.1}/{:.1}/{:.1}/{:.1}\n",
                        r.left(),
                        r.top(),
                        r.width(),
                        r.height()
                    );
                    assert!(
                        screen.contains_rect(r) && r.height() > 100.0,
                        "{o:?} {r:?} : {ctx}"
                    );
                    if o == Open::Prefs {
                        assert!(
                            (r.center() - screen.center()).length() < 1.0,
                            "réglages hors du centre : {ctx}"
                        );
                        continue;
                    }
                    assert_eq!(
                        r.center().y > 400.0,
                        sh.low(sh.anchor(o)),
                        "{o:?} du mauvais côté : {ctx}"
                    );
                }
            }
        }
        // Places relevées avant la découpe en îlots nommés. Un écart voulu : relancer avec LUCARNE_PLACES=1 et relire la différence.
        let kept = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shell/places.txt");
        if std::env::var_os("LUCARNE_PLACES").is_some() {
            std::fs::write(kept, &places).unwrap()
        }
        let old = std::fs::read_to_string(kept).unwrap();
        let split = |s: &str| s.split([' ', '/']).map(String::from).collect::<Vec<_>>();
        assert_eq!(old.lines().count(), places.lines().count());
        for (a, b) in old.lines().zip(places.lines()) {
            let same = split(a).iter().zip(&split(b)).all(|(a, b)| a == b || matches!((a.parse::<f32>(), b.parse::<f32>()), (Ok(a), Ok(b)) if (a - b).abs() <= 0.5));
            assert!(same, "avant : {a}\naprès : {b}");
        }
    }
    #[test]
    fn durees() {
        assert_eq!((hms(59), hms(3661)), ("00:59".into(), "1:01:01".into()))
    }
}
/// Arrêts sur image : ce qu'on lit à chaque instant d'un mouvement.
#[cfg(test)]
mod mouvement {
    use super::*;
    struct Film {
        ctx: Context,
        sh: Shell,
        n: u32,
    }
    /// Un texte à l'écran : ses mots, son milieu, son opacité.
    type Seen = (String, Pos2, f32);
    fn read(shape: &Shape, v: &mut Vec<Seen>) {
        match shape {
            Shape::Vec(l) => l.iter().for_each(|s| read(s, v)),
            Shape::Text(t) => {
                let a = t
                    .galley
                    .rows
                    .iter()
                    .flat_map(|r| &r.visuals.mesh.vertices)
                    .map(|x| {
                        if x.color == Color32::PLACEHOLDER {
                            t.fallback_color.a()
                        } else {
                            x.color.a()
                        }
                    })
                    .max()
                    .unwrap_or(0);
                let a =
                    t.override_text_color.map_or(a, |c| c.a()) as f32 / 255.0 * t.opacity_factor;
                if a > 0.02 {
                    v.push((t.galley.text().into(), t.visual_bounding_rect().center(), a))
                }
            }
            _ => {}
        }
    }
    impl Film {
        fn new(still: bool) -> Film {
            let (ctx, s) = (Context::default(), Shared::demo());
            s.get().still = still;
            s.get().cfg = Config {
                welcomed: true,
                ..Config::default()
            };
            s.get().store.todos = vec![Todo {
                text: "Relire le devis".into(),
                done: false,
            }];
            let mut f = Film {
                sh: Shell::new(&ctx, s),
                ctx,
                n: 0,
            };
            for _ in 0..30 {
                f.next();
            }
            f
        }
        fn next(&mut self) -> Vec<Seen> {
            self.n += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                time: Some(self.n as f64 / 60.0),
                focused: true,
                ..Default::default()
            };
            let mut o = self.ctx.run_ui(raw, |ui| self.sh.ui(ui));
            o.textures_delta.clear();
            let mut v = vec![];
            for s in &o.shapes {
                read(&s.shape, &mut v)
            }
            v
        }
    }
    fn clock(v: &[Seen]) -> Vec<&Seen> {
        v.iter()
            .filter(|t| t.0.len() == 5 && t.0.as_bytes()[2] == b':')
            .collect()
    }

    /// De la pilule au coin du panneau et retour, on lit toujours l'heure, une seule fois, et elle ne saute pas.
    #[test]
    fn heure_charniere() {
        let mut f = Film::new(false);
        let mut at = clock(&f.next())[0].1;
        for step in 0..120 {
            if step == 1 {
                f.sh.hub_at(0)
            }
            if step == 60 {
                f.sh.set_open(Open::None)
            }
            let v = f.next();
            let c = clock(&v);
            assert!(c.len() == 1 && c[0].2 > 0.8, "image {step} : {c:?}");
            assert!(
                c[0].1.distance(at) < 90.0,
                "image {step} : de {at:?} à {:?}",
                c[0].1
            );
            at = c[0].1;
            if step == 59 {
                assert!(at.x < 600.0 && at.y > 20.0, "arrivée en {at:?}")
            }
        }
        assert!((at.x - 800.0).abs() < 120.0);
    }
    /// D'un onglet ou d'un panneau à l'autre, le verre n'est jamais vide plus de trois images.
    #[test]
    fn jamais_vide() {
        for to in 0..4 {
            let mut f = Film::new(false);
            f.sh.hub_at(0);
            for _ in 0..60 {
                f.next();
            }
            if to == 0 {
                f.sh.day(Local::now().date_naive() + chrono::Duration::days(40))
            } else {
                f.sh.set_tab(to % 3)
            }
            let mut void = 0;
            for step in 0..40 {
                let v = f.next();
                let glass = f.sh.seen(Slot::Pill);
                let best = v
                    .iter()
                    .filter(|t| glass.contains(t.1) && t.1.y > glass.top() + 60.0)
                    .map(|t| t.2)
                    .fold(0.0, f32::max);
                void = if best < 0.12 { void + 1 } else { 0 };
                assert!(void <= 3, "vers {to}, image {step}");
            }
        }
    }
    /// Une alerte attend que l'heure soit sortie : deux textes ne se lisent jamais l'un sur l'autre.
    #[test]
    fn alerte_sans_superposition() {
        let mut f = Film::new(false);
        f.sh.s.toast("Copié, prêt à coller");
        let mut seen = false;
        for step in 0..60 {
            let v = f.next();
            let of = |t: Option<&&Seen>| t.map_or(0.0, |t| t.2);
            let (a, b) = (
                of(clock(&v).first()),
                v.iter()
                    .find(|t| t.0.starts_with("Copié"))
                    .map_or(0.0, |t| t.2),
            );
            assert!(a.min(b) < 0.1, "image {step} : heure {a}, alerte {b}");
            seen |= b > 0.9;
        }
        assert!(seen);
    }
    /// Animations coupées : tout est en place dès la deuxième image.
    #[test]
    fn animations_coupees() {
        let mut f = Film::new(true);
        for act in 0..4 {
            match act {
                0 => f.sh.hub_at(0),
                1 => f.sh.set_tab(1),
                2 => f.sh.day(Local::now().date_naive()),
                _ => f.sh.set_open(Open::None),
            }
            f.next();
            let a = f.next();
            for _ in 0..30 {
                f.next();
            }
            let b = f.next();
            assert_eq!(a.len(), b.len(), "étape {act}");
            for (a, b) in a.iter().zip(&b) {
                assert!(
                    a.1.distance(b.1) < 0.5 && (a.2 - b.2).abs() < 0.02,
                    "étape {act} : {a:?} puis {b:?}"
                )
            }
        }
    }
}
#[cfg(all(test, target_os = "linux"))]
mod essais {
    use super::*;
    use crate::config::Style;
    fn push_texts(shape: &Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| push_texts(s, out)),
            Shape::Text(t) => out.push((t.galley.text().into(), t.visual_bounding_rect().center())),
            _ => {}
        }
    }
    /// Une barre complète, sans écran. Chaque image rend les zones que l'hôte montrerait au compositeur.
    struct Banc {
        ctx: Context,
        s: S,
        shell: Shell,
        n: u32,
        last: Vec<ClippedPrimitive>,
        texts: Vec<(String, Pos2)>,
        next: f32,
        size: Vec2,
    }
    impl Banc {
        fn new() -> Banc {
            let (ctx, s) = (Context::default(), Shared::demo());
            {
                let mut d = s.get();
                d.cfg = Config {
                    welcomed: true,
                    ..Config::default()
                };
                d.windows = ["a", "b"]
                    .map(|n| Win {
                        id: n.into(),
                        title: format!("Fenêtre {n}"),
                        app: n.into(),
                        ..Default::default()
                    })
                    .to_vec();
            }
            let shell = Shell::new(&ctx, s.clone());
            let mut b = Banc {
                ctx,
                s,
                shell,
                n: 0,
                last: vec![],
                texts: vec![],
                next: 0.0,
                size: vec2(1600.0, 900.0),
            };
            b.images(30, vec![]);
            b
        }
        /// La barre se réveille à chaque minute pour l'heure : un essai de repos ne doit pas tomber dessus.
        fn au_calme() -> Banc {
            let s = Local::now().second() as u64;
            if s >= 55 {
                std::thread::sleep(std::time::Duration::from_secs(60 - s))
            }
            Banc::new()
        }
        fn image(&mut self, events: Vec<egui::Event>) -> Vec<Rect> {
            self.n += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.n as f64 / 60.0),
                focused: true,
                events,
                ..Default::default()
            };
            let shell = &mut self.shell;
            let mut out = self.ctx.run_ui(raw, |ui| shell.ui(ui));
            self.next = out
                .viewport_output
                .values()
                .map(|v| v.repaint_delay.as_secs_f32())
                .fold(f32::MAX, f32::min);
            self.texts.clear();
            for s in &out.shapes {
                push_texts(&s.shape, &mut self.texts);
            }
            let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
            let d = crate::sys::damage::damage(&self.last, &prims, &out.textures_delta);
            self.last = prims;
            out.textures_delta.clear(); // aucun peintre ici pour les recevoir
            d
        }
        fn clic(&mut self, m: Pos2) {
            self.images(4, vec![egui::Event::PointerMoved(m)]);
            for pressed in [true, false] {
                self.images(
                    2,
                    vec![egui::Event::PointerButton {
                        pos: m,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                )
            }
        }
        fn images(&mut self, n: usize, first: Vec<egui::Event>) {
            let mut e = Some(first);
            for _ in 0..n {
                self.image(e.take().unwrap_or_default());
            }
        }
        /// Laisse passer `n` soixantièmes de seconde en ne dessinant que quand la barre l'a demandé, comme l'hôte.
        fn laisse(&mut self, n: u32, first: Vec<egui::Event>) {
            self.image(first);
            let (end, mut due) = (self.n + n, self.n as f32 + self.next * 60.0);
            while self.n < end {
                if self.n as f32 + 1.0 >= due {
                    self.image(vec![]);
                    due = self.n as f32 + self.next * 60.0
                } else {
                    self.n += 1
                }
            }
        }
        fn icone(&self, key: &str) -> Pos2 {
            let r = self.shell.seen(Slot::Dock);
            let it = self.shell.v.dock();
            let id = it.iter().find(|i| i.key == key).unwrap().id();
            pos2(
                r.left() + self.shell.pieces.dock.anim[&id].x.x + self.shell.pieces.dock.unit / 2.0,
                r.center().y,
            )
        }
        fn survole(&mut self, key: &str) {
            let m = self.icone(key);
            self.images(40, vec![egui::Event::PointerMoved(m)]);
        }
    }
    /// Un agent attend : l'encoche le dit, un clic mène à son terminal, et elle n'en parle plus.
    #[test]
    fn agent_dans_l_encoche() {
        use crate::agents::{Agent, Agents, News, Phase};
        let mut b = Banc::au_calme();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        let now = Local::now();
        let mut a = Agent {
            id: "claude:1".into(),
            who: "Claude Code".into(),
            place: "/x/lucarne".into(),
            phase: Phase::Waits,
            note: String::new(),
            since: now,
            at: now,
            pid: None,
            pids: vec![7],
            tab: None,
            t3: false,
        };
        b.s.get().windows[1].pid = 7;
        let put = |b: &Banc, a: &Agent, news: Option<News>, seq| {
            b.s.get().agents = Arc::new(Agents {
                list: vec![a.clone()],
                news,
                seq,
                ..Default::default()
            })
        };
        let news = News {
            title: "Claude Code t'attend".into(),
            body: "lucarne".into(),
            phase: Phase::Waits,
            from: a.id.clone(),
        };
        let cell = |b: &Banc| {
            b.shell
                .pieces
                .pill
                .seen
                .say(&b.shell.v)
                .map(|s| (s.phase, s.words))
        };
        put(&b, &a, Some(news), 1);
        b.images(40, vec![]);
        assert!(
            b.shell.pieces.pill.alert(),
            "l'annonce mérite de montrer la barre"
        );
        assert_eq!(cell(&b), Some((Phase::Waits, "Claude t'attend".to_owned())));
        // Un clic sur l'annonce : son terminal passe devant.
        let m = b.shell.seen(Slot::Pill).center();
        for pressed in [true, false] {
            b.image(vec![
                egui::Event::PointerMoved(m),
                egui::Event::PointerButton {
                    pos: m,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        b.images(2, vec![egui::Event::PointerGone]);
        assert!(
            rx.try_iter()
                .any(|x| matches!(x, Action::Focus(id) if id == "b"))
        );
        assert!(!b.shell.pieces.pill.alert() && b.shell.open == Open::None);
        // Question vue : l'agent a sans doute repris.
        assert_eq!(cell(&b), Some((Phase::Works, "Claude".to_owned())));
        // Réponse finie sous les yeux : rien à dire.
        (a.phase, a.since) = (Phase::Done, now + chrono::Duration::seconds(1));
        put(&b, &a, None, 1);
        b.images(5, vec![]);
        assert_eq!(cell(&b).map(|c| c.0), Some(Phase::Done));
        b.s.get().windows[1].active = true;
        b.images(5, vec![]);
        assert_eq!(cell(&b), None);
    }
    /// Un agent au travail ne coûte que son battement : la barre dort le reste du temps.
    #[test]
    fn battement_econome() {
        let mut b = Banc::au_calme();
        let now = Local::now();
        b.s.get().agents = Arc::new(crate::agents::Agents {
            list: vec![crate::agents::Agent {
                id: "a".into(),
                who: "Codex".into(),
                place: "/x".into(),
                phase: crate::agents::Phase::Works,
                note: String::new(),
                since: now,
                at: now,
                pid: None,
                pids: vec![],
                tab: None,
                t3: false,
            }],
            ..Default::default()
        });
        b.images(60, vec![]);
        // Dix secondes, image par image seulement quand la barre le demande.
        let (end, mut due, mut n) = (b.n + 600, 0.0, 0);
        while b.n < end {
            if b.n as f32 + 1.0 >= due {
                b.image(vec![]);
                n += 1;
                due = b.n as f32 + b.next * 60.0
            } else {
                b.n += 1
            }
        }
        assert!((20..150).contains(&n), "{n} images en dix secondes");
    }
    /// Le premier lancement, geste par geste, sans jamais prendre l'écran en otage.
    #[test]
    fn accueil_du_premier_lancement() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg = Config::default();
            d.windows
                .iter_mut()
                .for_each(|w| (w.top, w.low) = (true, true));
        }
        b.images(100, vec![]);
        assert_eq!(b.shell.open, Open::Welcome);
        assert!(
            b.texts
                .iter()
                .any(|t| t.0.contains("Glisse un fichier jusqu'ici pour le garder")),
            "l'accueil dit le geste"
        );
        assert!(
            b.texts.iter().any(|t| t.0 == "Dépose-le ici"),
            "le puits ne répète pas la même phrase"
        );
        assert!(
            !b.texts.iter().any(|t| t.0 == "Glisse un fichier jusqu'ici"),
            "une seule fois le geste"
        );
        assert!(
            !b.shell.modal() && !b.shell.keyboard(),
            "on continue à se servir de son PC"
        );
        assert!(
            b.shell.seen(Slot::Dock).bottom() <= 900.0,
            "la barre se montre malgré les fenêtres"
        );
        let clic = |b: &mut Banc, m: Pos2| {
            for pressed in [true, false] {
                b.image(vec![
                    egui::Event::PointerMoved(m),
                    egui::Event::PointerButton {
                        pos: m,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
        };
        // Sorti de l'encoche, il la garde : la souris qui le quitte ne le ferme pas.
        let r = b.shell.seen(Slot::Pill);
        assert!((r.center().x - 800.0).abs() < 1.0 && r.height() > 200.0);
        b.images(120, vec![egui::Event::PointerMoved(pos2(20.0, 500.0))]);
        assert_eq!(b.shell.open, Open::Welcome);
        // La recherche passe devant, puis l'accueil revient.
        b.s.get().cmds.push(Cmd::Search);
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Search);
        b.s.get().cmds.push(Cmd::Close);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Welcome && !b.shell.pieces.welcome.kept);
        // Un fichier déposé : l'aimant le prend, et l'accueil revient le dire.
        b.s.get().drag.land(vec![std::env::temp_dir()], None);
        b.images(5, vec![]);
        assert_eq!(b.shell.open, Open::Shelf);
        b.s.get().cmds.push(Cmd::Close);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Welcome && b.shell.pieces.welcome.kept);
        // La barre du système n'a pas bougé ; un clic la remplace, un autre la rend.
        for on in [true, false] {
            assert_ne!(b.s.get().cfg.hide_taskbar, on);
            let r = b.shell.seen(Slot::Pill);
            clic(&mut b, r.right_bottom() - vec2(90.0, 96.0));
            b.images(10, vec![]);
            assert_eq!(b.s.get().cfg.hide_taskbar, on);
        }
        // Échap le ferme pour de bon. Pas « Commencer » : il règle le démarrage de la vraie session.
        b.image(vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::None && b.s.get().cfg.welcomed);
        // Redemandé depuis les réglages, il les remplace.
        b.shell.set_open(Open::Prefs);
        b.images(10, vec![]);
        b.s.set(|c| c.welcomed = false);
        b.images(10, vec![]);
        assert_eq!(b.shell.open, Open::Welcome);
    }
    /// À côté de la barre des tâches de Windows : Lucarne se pose au-dessus d'elle, et disparaît quand même tout entière.
    #[test]
    fn a_cote_de_la_barre_du_systeme() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.floor = 48.0;
            d.windows.clear();
        }
        b.images(90, vec![]);
        let edge = 900.0 - 48.0 / crate::config::UI_SCALE;
        let r = b.shell.seen(Slot::Dock);
        assert!((r.bottom() + 6.0 - edge).abs() < 1.0, "{r:?}");
        b.s.get().zen = true;
        b.images(90, vec![]);
        assert!(b.shell.seen(Slot::Dock).top() >= 900.0);
    }
    /// Les onglets tiennent toujours, avec cent notifications et la date devant.
    #[test]
    fn onglets_entiers() {
        let mut b = Banc::new();
        b.images(4, vec![]);
        let p = b.ctx.debug_painter();
        let when = width(&p, "mer. 28", semi(12.0)) + 34.0;
        let bar = Rect::from_min_size(Pos2::ZERO, vec2(648.0 - when - 16.0, 36.0));
        for n in [0, 9, 99, 100, 5000] {
            let count = hub::tally(n);
            let v = hub::tabs(&p, bar, &count);
            assert!((v[2].right() - bar.right()).abs() < 0.1);
            for (i, q) in v.iter().enumerate() {
                let w = width(&p, hub::TABS[i], semi(13.0))
                    + if i == hub::NOTIFS {
                        hub::chip(&p, &count)
                    } else {
                        0.0
                    };
                assert!(q.width() - w >= 16.0, "{n} : {} serré", hub::TABS[i]);
            }
        }
    }
    /// Un jour vide n'a pas de ligne d'heures : « Planifier » y mène quand même. Un rendez-vous posé, elle se déplie, et un clic y
    /// choisit l'heure du suivant.
    #[test]
    fn rendez_vous_sur_la_ligne() {
        let mut b = Banc::new();
        b.s.get().store.events.clear();
        b.s.get().cmds.push(Cmd::Hub);
        // Demain : toute la journée est encore à venir.
        let day = chrono::Local::now().date_naive() + chrono::Duration::days(1);
        b.images(2, vec![]);
        b.shell.pieces.hub.day = Some(day);
        b.images(60, vec![]);
        let clic = |b: &mut Banc, m: Pos2| {
            for pressed in [true, false] {
                b.image(vec![
                    egui::Event::PointerMoved(m),
                    egui::Event::PointerButton {
                        pos: m,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            b.images(4, vec![]);
        };
        let ecrit = |b: &mut Banc, s: &str| {
            assert!(b.shell.keyboard(), "on écrit aussitôt");
            b.images(4, vec![egui::Event::Text(s.into())]);
            b.image(vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]);
            b.images(4, vec![]);
            assert!(b.shell.v.undo, "on peut revenir dessus");
            b.s.get().toast = None;
            b.images(60, vec![]);
        };
        let page = |b: &Banc| {
            let r = b.shell.seen(Slot::Pill);
            Rect::from_min_max(r.min + vec2(16.0, 60.0), r.max - vec2(16.0, 16.0))
        };
        let short = page(&b);
        // « Planifier » suit « Journée libre » et le nom du jour, dont la longueur change.
        let p = b.ctx.debug_painter();
        let x = short.left()
            + 16.0
            + width(&p, "Journée libre", semi(15.0))
            + width(
                &p,
                &format!(
                    "{} {}",
                    DAYS[day.weekday().num_days_from_monday() as usize],
                    day.day()
                ),
                regular(13.0),
            )
            + 24.0;
        clic(&mut b, pos2(x + 30.0, short.top() + 12.0));
        ecrit(&mut b, "Sport");
        assert_eq!(b.s.get().store.events[0].at, hours::at(day, 9.0));
        let long = page(&b);
        // Elle prend d'abord la place libre : l'encoche a déjà la taille des Contrôles.
        let more = long.height() - short.height();
        assert!(
            (0.0..=40.0).contains(&more),
            "la ligne s'est dépliée : {more}"
        );
        let band = hub::band(long, 1.0);
        clic(&mut b, pos2(hours::x_of(band, 6.0, 16.0), band.center().y));
        ecrit(&mut b, "Dentiste");
        let d = b.s.get();
        let e = d.store.events.iter().find(|e| e.title == "Dentiste");
        assert_eq!(e.map(|e| e.at), Some(hours::at(day, 16.0)));
    }
    #[test]
    fn astuce_puis_silence() {
        let mut b = Banc::new();
        b.s.get().cmds.push(Cmd::Hub);
        b.images(40, vec![]);
        let tall = b.shell.seen(Slot::Pill);
        assert_eq!(b.s.get().cfg.learned.get(&Tip::Hub), Some(&1));
        // Le geste conseillé la fait taire, pour toujours.
        b.images(
            20,
            vec![
                egui::Event::PointerMoved(tall.min + vec2(340.0, 30.0)),
                egui::Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, -50.0),
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Default::default(),
                },
            ],
        );
        assert!(
            b.shell.pieces.hub.tab == 1 && b.s.get().cfg.learned.get(&Tip::Hub) == Some(&Tip::DONE)
        );
        b.shell.set_open(Open::None);
        b.images(60, vec![egui::Event::PointerMoved(pos2(800.0, 800.0))]);
        b.shell.hub_at(0);
        b.images(60, vec![]);
        assert_eq!(b.shell.seen(Slot::Pill).height(), tall.height() - tips::TIP);
    }
    /// Alt+Espace puis « / » : la barre se règle au clavier, sous les yeux, sans que la recherche se ferme.
    #[test]
    fn regler_au_clavier() {
        let mut b = Banc::new();
        let tape = |b: &mut Banc, s: &str| b.images(4, vec![egui::Event::Text(s.into())]);
        let touche = |b: &mut Banc, key: Key| {
            b.images(
                4,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            )
        };
        b.s.get().cmds.push(Cmd::Search);
        b.images(40, vec![]);
        tape(&mut b, "/sons");
        touche(&mut b, Key::Enter);
        assert!(
            !b.s.get().cfg.sounds && b.shell.open == Open::Search,
            "un interrupteur bascule et la liste reste"
        );
        touche(&mut b, Key::Enter);
        assert!(b.s.get().cfg.sounds, "Entrée encore : retour en arrière");
        // Un choix : on entre, on essaie, Échap ramène à la liste puis ferme.
        b.shell.set_open(Open::None);
        b.images(30, vec![]);
        b.s.get().cmds.push(Cmd::Search);
        b.images(40, vec![]);
        tape(&mut b, "/style");
        touche(&mut b, Key::Enter);
        for want in [Style::Mac, Style::Pro] {
            touche(&mut b, Key::ArrowDown);
            touche(&mut b, Key::Enter);
            assert!(b.s.get().cfg.style == want && b.shell.open == Open::Search)
        }
        touche(&mut b, Key::Escape);
        assert!(
            b.shell.open == Open::Search,
            "Échap revient d'abord à la liste"
        );
        touche(&mut b, Key::Escape);
        assert!(b.shell.open == Open::None);
        // En toutes lettres, sans « / ».
        b.images(30, vec![]);
        b.s.get().cmds.push(Cmd::Search);
        b.images(40, vec![]);
        tape(&mut b, "sons");
        touche(&mut b, Key::Enter);
        assert!(!b.s.get().cfg.sounds);
    }
    /// Les mots se lisent à travers le verre, dans chaque thème, sur un fond d'écran tout noir comme tout blanc.
    #[test]
    fn verre_lisible() {
        use crate::theme::{PALETTES, ratio};
        let mut worst = std::collections::BTreeMap::<String, (f32, String)>::new();
        {
            for p in &PALETTES {
                for dark in [true, false] {
                    for grey in [0u8, 30, 60, 90, 128, 160, 190, 225, 255] {
                        let g = Theme::from_palette(p, dark)
                            .frost_over(Shell::density(true, dark), grey as f32 / 255.0);
                        // Le haut de l'îlot, là où la teinte est la plus légère sous les mots.
                        let over =
                            |grey: u8| Color32::from_gray(grey).blend(g.bg.gamma_multiply(0.94));
                        let bg = over(grey);
                        for (what, v, min) in [
                            (
                                "texte au pire endroit",
                                ratio(g.text, over(if dark { 255 } else { 0 })),
                                4.5,
                            ),
                            ("texte", ratio(g.text, bg), 4.5),
                            ("second", ratio(g.dim, bg), 4.5),
                            ("signe", ratio(g.accent, bg), 3.0),
                        ] {
                            let w = worst
                                .entry(what.to_string())
                                .or_insert((99.0, String::new()));
                            if v / min < w.0 {
                                *w = (
                                    v / min,
                                    format!("{} sombre={dark} fond={grey} : {v:.2}", p.name),
                                )
                            }
                        }
                    }
                }
            }
        }
        for (k, v) in &worst {
            println!("{k} {v:?}")
        }
        assert!(worst.values().all(|w| w.0 >= 1.0), "{worst:#?}");
    }
    /// Une pochette jaune vif ou bleu nuit : la lueur se voit, et les mots posés dessus se lisent.
    #[test]
    fn lueur_lisible() {
        use crate::theme::{PALETTES, ratio};
        for p in &PALETTES {
            for dark in [true, false] {
                for h in 0..12 {
                    let t = Theme::from_palette(p, dark);
                    let hue = pill::vivid(
                        epaint::Hsva::new(h as f32 / 12.0, 0.9, 0.9, 1.0).into(),
                        dark,
                    );
                    let a = pill::soft(hue, &t);
                    let bg = t.bg.to_opaque().blend(hue.gamma_multiply(a));
                    assert!(
                        a >= 0.05 && ratio(t.text, bg) >= 5.0 && ratio(t.dim, bg) >= 3.4,
                        "{} sombre={dark} teinte {h} : force {a:.2}, texte {:.1}, second {:.1}",
                        p.name,
                        ratio(t.text, bg),
                        ratio(t.dim, bg)
                    );
                }
            }
        }
    }
    /// L'îlot se penche vers la souris, puis revient et se rendort.
    #[test]
    fn ilot_se_penche() {
        let mut b = Banc::au_calme();
        let r = b.shell.body[Slot::Status].rect.rect();
        b.images(
            40,
            vec![egui::Event::PointerMoved(pos2(
                r.right() - 4.0,
                r.center().y,
            ))],
        );
        assert!(
            (1.0..=3.0).contains(&b.shell.body[Slot::Status].lift[0].x),
            "{}",
            b.shell.body[Slot::Status].lift[0].x
        );
        b.images(60, vec![egui::Event::PointerGone]);
        assert!(
            b.shell
                .body
                .0
                .iter()
                .flat_map(|x| &x.lift)
                .all(|s| s.x == 0.0)
                && b.next > 0.5,
            "la barre se rendort"
        );
    }
    #[test]
    fn apercu_efface_jusqu_au_bout() {
        for (style, name, _) in Style::ALL {
            let mut b = Banc::new();
            b.s.get().cfg.wear(style);
            b.images(60, vec![]);
            b.survole("a");
            assert!(b.shell.peek.on(), "{name} : l'aperçu s'ouvre");
            let low = b.shell.low(Slot::Dock);
            let shown = b.shell.on(b.shell.peek.painted().unwrap(), low);
            let mut first = vec![egui::Event::PointerGone];
            let (mut faded, mut wiped) = (0, false);
            for _ in 0..40 {
                let was = b.shell.peek.visible();
                let told = b.image(std::mem::take(&mut first));
                if b.shell.peek.visible() && !b.shell.peek.on() {
                    faded += 1
                }
                // La dernière image, celle où il n'est plus peint, doit bien effacer toute sa place.
                if was && !b.shell.peek.visible() {
                    wiped = told.iter().any(|t| t.expand(1.0).contains_rect(shown));
                    assert!(wiped, "{name} : {shown:?} hors de {told:?}")
                }
            }
            assert!(faded > 2 && wiped && b.shell.peek.painted().is_none());
        }
    }
    /// Ouvrir l'historique après de très longues copies ne met en page que ce qui se voit, et suit chaque ajout.
    #[test]
    fn copies_tres_longues() {
        let mut b = Banc::new();
        b.s.get().clips = ["Été", "deux"].map(ClipEntry::from).into();
        let a = b.shell.pieces.clip.copies("", &b.s);
        assert!(a.len() == 2 && Arc::ptr_eq(&a, &b.shell.pieces.clip.copies("", &b.s)));
        assert_eq!(
            *b.shell.pieces.clip.copies("ete", &b.s),
            [ClipEntry::from("Été")]
        );
        b.s.get()
            .clips
            .push_front(ClipEntry::from("ete\n".repeat(200_000)));
        assert_eq!(b.shell.pieces.clip.copies("ete", &b.s).len(), 2);
        // Au plafond, une copie de plus ne change pas le nombre.
        {
            let mut d = b.s.get();
            d.clips.push_front(ClipEntry::from("neuf"));
            d.clips.truncate(3)
        }
        assert_eq!(
            b.shell.pieces.clip.copies("", &b.s)[0],
            ClipEntry::from("neuf")
        );
        b.s.get().clips.clear();
        assert!(b.shell.pieces.clip.copies("", &b.s).is_empty());
        let ctx = Context::default();
        let mut o = ctx.run_ui(RawInput::default(), |ui| {
            text_clip(
                ui.painter(),
                pos2(0.0, 20.0),
                Align2::LEFT_CENTER,
                &"ete\n".repeat(200_000),
                regular(13.0),
                Color32::WHITE,
                200.0,
            );
        });
        o.textures_delta.clear();
        let laid = o
            .shapes
            .iter()
            .find_map(|x| {
                if let Shape::Text(t) = &x.shape {
                    Some(t.galley.clone())
                } else {
                    None
                }
            })
            .unwrap();
        assert!(laid.text().len() < 300 && laid.elided && laid.size().x <= 200.0);
    }
    /// Un glisser commence loin de la barre : l'encoche s'ouvre sans rien prendre au reste du bureau, puis s'efface s'il finit ailleurs.
    #[test]
    fn aimant_s_ouvre_et_s_efface() {
        let mut b = Banc::au_calme();
        let begin = |b: &Banc, ago: u64| {
            b.s.get().drag.away = Instant::now().checked_sub(Duration::from_millis(ago))
        };
        begin(&b, 0);
        b.image(vec![]);
        assert!(
            b.shell.open == Open::None && b.next < 0.2,
            "un clic tremblé n'ouvre rien, mais on y revient"
        );
        begin(&b, 200);
        b.images(40, vec![]);
        assert_eq!(b.shell.open, Open::Shelf);
        assert!(
            !b.shell.modal() && !b.shell.keyboard(),
            "le glisser en cours continue"
        );
        assert!(b.next > 0.5, "immobile, il ne redessine rien : {}", b.next);
        b.s.get().drag.away = None;
        b.images(60, vec![]);
        assert!(b.shell.open == Open::None && b.shell.body[Slot::Pill].prog == 0.0);
        // On écrit dans la recherche : elle reste.
        b.shell.set_open(Open::Search);
        begin(&b, 200);
        b.images(20, vec![]);
        assert_eq!(b.shell.open, Open::Search);
    }
    /// Lâché dans l'encoche : le texte y reste, avec de quoi en faire quelque chose, puis s'efface quand on n'y touche plus.
    #[test]
    fn aimant_recoit_un_depot() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            (d.drag.over, d.drag.pos) = (true, Some(pos2(800.0, 20.0)));
        }
        b.images(40, vec![]);
        assert_eq!(b.shell.open, Open::Shelf);
        {
            let mut d = b.s.get();
            let g = &mut d.drag;
            (g.over, g.drop, g.due) = (false, g.pos.take(), Some(Instant::now()));
        }
        b.images(5, vec![]);
        assert_eq!(b.shell.open, Open::Shelf, "le contenu est en route");
        b.s.get()
            .drag
            .land(vec![], Some("Un texte à garder".into()));
        b.images(60, vec![egui::Event::PointerMoved(pos2(800.0, 60.0))]);
        assert!(
            b.shell.open == Open::Shelf
                && b.s.get().shelf.about == "4 mots"
                && b.s.get().store.stash.is_empty()
        );
        b.images(200, vec![egui::Event::PointerMoved(pos2(800.0, 60.0))]);
        assert_eq!(b.shell.open, Open::Shelf, "la souris dessus le retient");
        b.images(300, vec![egui::Event::PointerMoved(pos2(5.0, 700.0))]);
        assert_eq!(b.shell.open, Open::None);
    }
    /// Lâché sur un appareil : ça part, sans rien garder dans la réserve, et le panneau montre l'envoi.
    #[cfg(target_os = "linux")]
    #[test]
    fn aimant_envoie_au_telephone() {
        let mut b = Banc::new();
        b.s.get().share = Arc::new(crate::share::demo(""));
        {
            let mut d = b.s.get();
            (d.drag.over, d.drag.pos) = (true, Some(pos2(800.0, 20.0)));
        }
        b.images(60, vec![]);
        assert_eq!(b.shell.pieces.shelf.aims.len(), 3);
        // Le second est tenu par KDE Connect, qui refuse les dossiers : rien ne sort d'ici.
        let m = b.shell.pieces.shelf.aims[1].0.center();
        assert!(b.shell.seen(Slot::Pill).contains(m));
        {
            let mut d = b.s.get();
            let g = &mut d.drag;
            (g.over, g.pos, g.drop, g.due) = (false, None, Some(m), Some(Instant::now()));
        }
        b.images(3, vec![]);
        b.s.get().drag.land(vec![std::env::temp_dir()], None);
        b.images(5, vec![]);
        assert_eq!(b.shell.open, Open::Phone);
        assert!(b.s.get().store.stash.is_empty() && b.s.get().shelf.is_empty());
        let until = Instant::now() + Duration::from_secs(5);
        while b.s.get().share.jobs.iter().all(|j| j.stage.live()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5))
        }
        let j = b.s.get().share.jobs.first().cloned().unwrap();
        assert!(j.out && j.who == "Pixel de Sam" && !j.stage.live());
    }
    /// Sans téléphone, l'encoche survolée propose d'en relier un ; ce qu'on y lâche attend dans son panneau.
    #[test]
    fn premier_telephone_par_un_glisser() {
        let mut b = Banc::new();
        b.s.get().share = Default::default();
        b.s.get().cfg.share = false;
        {
            let mut d = b.s.get();
            (d.drag.over, d.drag.pos) = (true, Some(pos2(800.0, 20.0)));
            d.drag.kind = crate::shelf::Kind::File;
        }
        b.images(90, vec![]);
        let aims = b.shell.pieces.shelf.aims.clone();
        assert!(aims.len() == 1 && aims[0].1.is_empty());
        let m = aims[0].0.center();
        assert!(b.shell.seen(Slot::Pill).contains(m));
        {
            let mut d = b.s.get();
            let g = &mut d.drag;
            (g.over, g.pos, g.drop, g.due) = (false, None, Some(m), Some(Instant::now()));
        }
        b.images(3, vec![]);
        b.s.get().drag.land(vec![std::env::temp_dir()], None);
        b.images(5, vec![]);
        assert_eq!(b.shell.open, Open::Phone);
        assert!(b.s.get().cfg.share && b.s.get().store.stash.is_empty());
        assert_eq!(b.shell.pieces.phone.picked(&b.shell.v).len(), 1);
    }
    /// Les contrôles mènent au téléphone, et l'allument.
    #[test]
    fn telephone_depuis_les_controles() {
        let mut b = Banc::new();
        b.s.get().cfg.tip_done(Tip::Hub);
        b.s.get().share = Arc::new(crate::share::demo(""));
        b.s.get().cfg.share = false;
        b.shell.hub_at(2);
        b.images(60, vec![]);
        let p = b.shell.seen(Slot::Pill);
        // La ligne du téléphone, juste au-dessus de Réglages / Verrouiller / Éteindre.
        let m = pos2(p.center().x, p.bottom() - 16.0 - 32.0 - 16.0 - 20.0);
        for pressed in [true, false] {
            b.image(vec![
                egui::Event::PointerMoved(m),
                egui::Event::PointerButton {
                    pos: m,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        b.images(10, vec![]);
        assert!(b.shell.open == Open::Phone && b.s.get().cfg.share);
    }
    /// Une demande descend une fois ; refermée, elle reste dans l'encoche sans revenir de force.
    #[cfg(target_os = "linux")]
    #[test]
    fn telephone_descend_une_fois() {
        let mut b = Banc::au_calme();
        b.s.get().share = Arc::new(crate::share::demo("demande"));
        b.images(40, vec![]);
        assert_eq!(b.shell.open, Open::Phone);
        assert!(
            !b.shell.keyboard(),
            "on peut être en train d'écrire ailleurs"
        );
        b.shell.set_open(Open::None);
        b.images(60, vec![]);
        assert_eq!(b.shell.open, Open::None);
    }
    /// Sur l'icône d'une application, un fichier s'ouvre avec elle ; ailleurs sur la barre, il va dans l'encoche et la réserve.
    #[test]
    fn aimant_laisse_les_icones() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        b.s.get().apps = Arc::new(vec![App {
            id: "a".into(),
            name: "A".into(),
            hint: String::new(),
            exec: "a".into(),
            icon: String::new(),
            class: "a".into(),
            terminal: false,
            acts: vec![],
        }]);
        b.images(30, vec![]);
        let m = b.icone("a");
        {
            let mut d = b.s.get();
            (d.drag.over, d.drag.pos) = (true, Some(m));
        }
        b.images(20, vec![]);
        assert_eq!(b.shell.open, Open::None);
        {
            let mut d = b.s.get();
            (d.drag.over, d.drag.pos, d.drag.drop) = (false, None, Some(m));
            d.drag.land(vec!["/tmp/a.pdf".into()], None);
        }
        b.images(5, vec![]);
        assert!(
            rx.try_iter()
                .any(|a| matches!(a, Action::Launch(x) if x.exec.contains("/tmp/a.pdf")))
                && b.shell.open == Open::None
        );
        {
            let mut d = b.s.get();
            d.drag.drop = Some(pos2(800.0, 20.0));
            d.drag.land(vec!["/tmp/b.pdf".into()], None);
        }
        b.images(30, vec![]);
        assert!(
            b.shell.open == Open::Shelf
                && b.s.get().store.stash == [std::path::PathBuf::from("/tmp/b.pdf")]
        );
    }
    fn casque(level: Option<u8>) -> crate::headset::Headset {
        crate::headset::Headset {
            id: "AA_BB".into(),
            name: "Mes écouteurs".into(),
            level,
            ..Default::default()
        }
    }
    /// Un casque arrive : sa carte descend sans rien prendre au clavier, propose de revenir à la sortie d'avant, puis s'en va.
    #[test]
    fn carte_du_casque() {
        let mut b = Banc::au_calme();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        let outs = |on: bool| {
            vec![
                ("pc".into(), "Enceintes".into(), !on),
                ("bluez_output.AA_BB.1".into(), "Mes écouteurs".into(), on),
            ]
        };
        b.s.get().outputs = outs(false);
        b.images(5, vec![]);
        crate::headset::seen(&b.s, None, vec![]);
        b.images(5, vec![]);
        assert_eq!(b.shell.open, Open::None);
        crate::headset::seen(&b.s, None, vec![casque(None)]);
        b.s.get().outputs = outs(true);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Card && !b.shell.modal() && !b.shell.keyboard());
        // La batterie arrive ensuite, sans rouvrir la carte ; puis tout se tient tranquille.
        crate::headset::seen(&b.s, None, vec![casque(Some(84))]);
        b.images(90, vec![]);
        assert!(b.shell.open == Open::Card && b.next > 0.5, "{}", b.next);
        // Le bouton, au bas de la carte.
        let r = b.shell.seen(Slot::Pill);
        let m = pos2(r.center().x, r.bottom() - 30.0);
        let click = |pressed| egui::Event::PointerButton {
            pos: m,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        b.images(500, vec![egui::Event::PointerMoved(m)]);
        assert_eq!(b.shell.open, Open::Card, "la souris dessus la retient");
        b.images(3, vec![click(true)]);
        b.images(3, vec![click(false)]);
        assert!(
            rx.try_iter()
                .any(|a| matches!(a, Action::Output(o) if o == "pc"))
        );
        b.images(420, vec![egui::Event::PointerMoved(pos2(5.0, 700.0))]);
        assert_eq!(b.shell.open, Open::None);
        // Il s'en va, revient : la carte aussi. Il repart pendant qu'on la lit : elle se ferme.
        crate::headset::seen(&b.s, None, vec![]);
        b.images(10, vec![]);
        crate::headset::seen(&b.s, None, vec![casque(Some(84))]);
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Card);
        crate::headset::seen(&b.s, None, vec![]);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::None && b.shell.body[Slot::Pill].prog == 0.0);
    }
    /// Déjà là au lancement, il n'arrive pas ; et pendant une recherche, la carte ne prend pas sa place.
    #[test]
    fn carte_du_casque_discrete() {
        let mut b = Banc::new();
        crate::headset::seen(&b.s, None, vec![casque(Some(84))]);
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::None);
        crate::headset::seen(&b.s, None, vec![]);
        b.shell.set_open(Open::Search);
        b.images(30, vec![]);
        crate::headset::seen(&b.s, None, vec![casque(Some(84))]);
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Search);
    }
    #[test]
    fn au_repos_rien_ne_bouge() {
        let mut b = Banc::au_calme();
        b.images(120, vec![]);
        for _ in 0..30 {
            assert!(b.image(vec![]).is_empty());
        }
        assert!(b.next > 0.5, "la barre se réveille dans {} s", b.next);
    }
    /// Les barres suivent le son mesuré, dorment dans le silence, et l'écoute s'arrête dès qu'on ne les voit plus.
    #[test]
    fn musique_mesuree_puis_repos() {
        let mut b = Banc::au_calme();
        assert!(!b.s.meter.wanted(), "rien ne joue");
        b.s.get().media = Some(Media {
            title: "Titre".into(),
            playing: true,
            ..Default::default()
        });
        b.images(60, vec![]);
        assert!(
            b.s.meter.wanted() && b.next > 0.5,
            "sans mesure, un dessin immobile"
        );
        b.s.meter.put([1.0, 0.2, 0.5, 0.0, 0.8]);
        b.images(40, vec![]);
        assert!(
            b.next < 0.05 && b.shell.beat.x[0] > 0.95 && b.shell.beat.x[3] < 0.05,
            "{:?}",
            b.shell.beat.x
        );
        b.s.meter.put(Default::default());
        b.images(200, vec![]);
        for _ in 0..20 {
            assert!(b.image(vec![]).is_empty(), "silence : rien ne bouge")
        }
        assert!(b.next > 0.5 && b.s.meter.wanted());
        // Animations coupées, en pause : plus d'écoute.
        b.s.get().still = true;
        b.images(3, vec![]);
        assert!(!b.s.meter.wanted());
        b.s.get().still = false;
        b.images(3, vec![]);
        assert!(b.s.meter.wanted());
        if let Some(m) = &mut b.s.get().media {
            m.playing = false
        }
        b.images(3, vec![]);
        assert!(!b.s.meter.wanted());
        // Barre cachée : on ne les voit pas, on n'écoute pas.
        if let Some(m) = &mut b.s.get().media {
            m.playing = true
        }
        b.images(3, vec![]);
        assert!(b.s.meter.wanted());
        b.s.get().zen = true;
        b.images(200, vec![]);
        assert!(!b.s.meter.wanted());
    }
    /// Notre écoute n'est pas un micro : l'icône de KDE ne se montre que si quelqu'un d'autre enregistre.
    #[test]
    fn icone_de_micro_honnete() {
        let mut b = Banc::new();
        b.s.get().tray = vec![
            Tray {
                id: "a".into(),
                ..Default::default()
            },
            Tray {
                id: "m".into(),
                mic: true,
                ..Default::default()
            },
        ];
        b.images(2, vec![]);
        assert_eq!(b.shell.v.tray.len(), 2);
        b.s.meter.put(Default::default());
        b.images(2, vec![]);
        assert_eq!(b.shell.v.tray.len(), 1);
        b.s.get().status.mic_by = vec!["Discord".into()];
        b.images(2, vec![]);
        assert_eq!(b.shell.v.tray.len(), 2);
    }
    #[test]
    fn le_centre_s_ouvre_et_se_referme_seul() {
        let mut b = Banc::new();
        b.laisse(60, vec![]);
        b.laisse(60, vec![egui::Event::PointerMoved(pos2(800.0, 30.0))]);
        assert!(b.shell.open == Open::Hub && b.shell.body[Slot::Pill].rect.done());
        b.laisse(60, vec![egui::Event::PointerGone]);
        assert!(
            b.shell.open == Open::None && b.shell.body[Slot::Pill].prog == 0.0,
            "le centre reste à l'écran"
        );
    }
    /// La souris arrive : l'encoche répond tout de suite, puis s'ouvre ; un seul clic lance un minuteur.
    #[test]
    fn encoche_au_survol() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg = Config {
                welcomed: true,
                ..Config::default()
            };
            d.cfg.tip_done(Tip::Hub);
            d.windows.clear();
        }
        b.images(60, vec![]);
        let calme = b.shell.seen(Slot::Pill);
        b.images(12, vec![egui::Event::PointerMoved(calme.center())]);
        assert!(
            b.shell.open == Open::None && b.shell.seen(Slot::Pill).width() > calme.width() + 4.0
        );
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Hub && b.shell.pieces.hub.tab == 0);
        let r = b.shell.seen(Slot::Pill);
        let m = pos2(r.right() - 14.0 - 4.0 * 94.0 + 50.0, r.bottom() - 33.0);
        for pressed in [true, false] {
            b.image(vec![
                egui::Event::PointerMoved(m),
                egui::Event::PointerButton {
                    pos: m,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        assert!(
            b.s.get()
                .store
                .timer
                .as_ref()
                .is_some_and(|t| t.total == 300)
        );
        b.images(90, vec![egui::Event::PointerMoved(pos2(5.0, 700.0))]);
        assert!(b.shell.open == Open::None);
    }
    #[test]
    fn champ_vide_rend_le_clavier() {
        let mut b = Banc::new();
        b.shell.set_open(Open::Hub);
        b.images(60, vec![egui::Event::PointerMoved(pos2(800.0, 30.0))]);
        b.shell.typing = true;
        b.shell.set_tab(1);
        assert!(!b.shell.keyboard(), "changer d'onglet rend le clavier");
        // Champ cliqué, rien d'écrit, souris partie : le panneau finit par se refermer.
        b.shell.typing = true;
        b.images(60, vec![egui::Event::PointerMoved(pos2(5.0, 880.0))]);
        assert!(b.shell.open == Open::Hub);
        b.images(200, vec![]);
        assert!(b.shell.open == Open::None && !b.shell.keyboard());
    }
    #[test]
    fn bureaux_a_la_souris() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        {
            let mut d = b.s.get();
            d.desks = (0..3)
                .map(|i| (format!("d{i}"), format!("Bureau {}", i + 1), i == 0))
                .collect();
            d.windows[0].desks = vec!["d1".into()];
        }
        b.images(60, vec![]);
        b.shell.set_open(Open::Desks);
        b.images(60, vec![]);
        let r = b.shell.seen(Slot::Bubble);
        assert!(
            r.height() > 200.0
                && Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0)).contains_rect(r),
            "{r:?}"
        );
        let clic = |b: &mut Banc, m: Pos2| {
            for pressed in [true, false] {
                b.image(vec![
                    egui::Event::PointerMoved(m),
                    egui::Event::PointerButton {
                        pos: m,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            b.images(5, vec![]);
            rx.try_iter()
                .filter(|a| !matches!(a, Action::Shots(_)))
                .collect::<Vec<_>>()
        };
        let row = |i: f32| r.top() + 68.0 + i * 40.0;
        assert!(
            matches!(&clic(&mut b, pos2(r.right() - 50.0, row(1.0)))[..], [Action::DeskDrop(d)] if d == "d1"),
            "supprimer le deuxième"
        );
        assert!(
            matches!(&clic(&mut b, pos2(r.left() + 60.0, row(2.0)))[..], [Action::Desktop(d)] if d == "d2"),
            "aller sur le troisième"
        );
        // Automatiques : le vide de droite reviendrait aussitôt, il ne se propose pas à la suppression.
        b.s.get().cfg.desks_auto = true;
        b.images(5, vec![]);
        assert!(
            matches!(&clic(&mut b, pos2(r.right() - 50.0, row(2.0)))[..], [Action::Desktop(d)] if d == "d2")
        );
    }
    #[test]
    fn retour_a_l_encoche() {
        let mut b = Banc::new();
        for o in [
            Open::Music,
            Open::Prefs,
            Open::Sound,
            Open::Net,
            Open::Bluetooth,
        ] {
            b.shell.set_open(Open::None);
            b.shell.hub_at(1);
            b.images(5, vec![]);
            b.shell.set_open(o);
            b.images(60, vec![]);
            assert!(
                b.shell.open == o && b.shell.has_back(o),
                "{o:?} offre un retour"
            );
            // Ouvert depuis l'encoche, il y reste ; seuls les réglages ont leur place à eux.
            assert!(
                o == Open::Prefs || b.shell.opened() == Some(Slot::Pill),
                "{o:?}"
            );
            b.shell.go_back();
            b.images(60, vec![]);
            assert!(
                b.shell.open == Open::Hub && b.shell.pieces.hub.tab == 1,
                "retour à l'onglet quitté"
            );
        }
        // Ouvert d'ailleurs, un panneau n'a pas de retour ; la musique mène toujours à l'encoche.
        b.shell.set_open(Open::None);
        b.shell.set_open(Open::Prefs);
        assert!(!b.shell.has_back(Open::Prefs));
        b.shell.set_open(Open::None);
        b.shell.set_open(Open::Music);
        assert!(b.shell.has_back(Open::Music));
    }
    /// Ctrl+Z revient sur ce qui vient d'être noté, mais au milieu d'une phrase il ne touche qu'à la frappe.
    #[test]
    fn annuler_au_clavier() {
        let mut b = Banc::new();
        let key = |k, modifiers| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let undo = || key(Key::Z, Modifiers::COMMAND);
        b.s.get().store.todos.clear();
        b.shell.hub_at(hub::DAY);
        b.images(60, vec![]);
        let field = Id::unique("à noter");
        let n = |b: &Banc| b.s.get().store.todos.len();
        for turn in 0..2 {
            b.ctx.memory_mut(|m| m.request_focus(field));
            b.images(3, vec![]);
            b.images(3, vec![egui::Event::Text("Pain".into())]);
            b.images(5, vec![key(Key::Enter, Modifiers::NONE)]);
            assert_eq!(n(&b), 1);
            if turn == 0 {
                b.images(5, vec![undo()]);
                assert_eq!(n(&b), 0, "noté puis annulé");
            }
        }
        b.images(3, vec![egui::Event::Text("Lait".into())]);
        b.images(5, vec![undo()]);
        assert_eq!(n(&b), 1, "une phrase est commencée");
    }
    /// Meta ouvre la grille depuis la barre ; Alt+Espace ouvre la même recherche dans l'encoche. Un seul panneau à la fois.
    #[test]
    fn une_recherche_deux_portes() {
        let mut b = Banc::new();
        for (cmd, slot, other) in [
            (Cmd::Launcher, Slot::Bubble, Slot::Pill),
            (Cmd::Search, Slot::Pill, Slot::Bubble),
            (Cmd::Launcher, Slot::Bubble, Slot::Pill),
        ] {
            b.s.get().cmds.push(cmd.clone());
            b.images(60, vec![]);
            assert!(b.shell.open == Open::Search && b.shell.opened() == Some(slot));
            assert_eq!(b.shell.body[other].prog, 0.0);
            // La même touche referme, d'où qu'elle vienne.
            b.s.get().cmds.push(cmd);
            b.images(5, vec![]);
            assert_eq!(b.shell.open, Open::None);
        }
    }
    /// Un état cliqué à droite ouvre son panneau au-dessus de lui ; l'encoche ne bouge pas.
    #[test]
    fn chaque_etat_ouvre_sur_place() {
        for style in [Style::Mac, Style::Pro] {
            let mut b = Banc::new();
            {
                let mut d = b.s.get();
                d.cfg.wear(style);
                d.cfg.weather = true;
                d.status.battery = Some((0.5, false));
                d.weather = Some(Weather {
                    place: "Exemple".into(),
                    temp: 9.0,
                    code: 2,
                    day: true,
                    days: vec![],
                });
            }
            b.images(40, vec![]);
            let clique = |b: &mut Banc, k: &str| {
                let y = b.shell.seen(Slot::Status).center().y;
                let x = b.shell.pieces.status.x_of(k).unwrap();
                b.clic(pos2(x, y));
                b.images(60, vec![]);
                x
            };
            let day = if style == Style::Mac {
                "heure"
            } else {
                "temps"
            };
            let idle = b.shell.seen(Slot::Pill);
            for (k, tab) in [
                (day, hub::DAY),
                ("notifs", hub::NOTIFS),
                ("batterie", hub::CONTROLS),
            ] {
                let x = clique(&mut b, k);
                assert!(
                    b.shell.open == Open::Hub && b.shell.pieces.hub.tab == tab,
                    "{k}"
                );
                assert_eq!(b.shell.opened(), Some(Slot::Bubble), "{k}");
                let r = b.shell.seen(Slot::Bubble);
                assert!(r.x_range().contains(x), "{k} : {r:?} loin de {x}");
                assert!(r.left() >= 0.0 && r.right() <= 1600.0, "{k} : {r:?}");
                assert_eq!(b.shell.body[Slot::Pill].prog, 0.0, "{k}");
                assert!((b.shell.seen(Slot::Pill).height() - idle.height()).abs() < 1.0);
                // La souris qui s'en va ne referme pas ce qu'on a ouvert d'un clic.
                b.images(90, vec![egui::Event::PointerMoved(pos2(300.0, 450.0))]);
                assert_eq!(b.shell.open, Open::Hub, "{k}");
            }
            // La suite d'un réglage reste sous la souris, et le retour aussi.
            b.shell.obey(Ask::Open(Open::Sound));
            b.images(40, vec![]);
            assert_eq!(b.shell.opened(), Some(Slot::Bubble));
            assert!(b.shell.has_back(Open::Sound));
            b.shell.go_back();
            b.images(40, vec![]);
            assert_eq!(b.shell.opened(), Some(Slot::Bubble));
            // Un second clic referme.
            clique(&mut b, "batterie");
            assert_eq!(b.shell.open, Open::None);
            // L'encoche garde ses onglets, même appelée pendant que le coin est ouvert.
            clique(&mut b, "notifs");
            b.shell.hub_at(hub::NOTIFS);
            b.images(40, vec![]);
            assert_eq!(b.shell.opened(), Some(Slot::Pill));
            assert!(b.shell.pieces.hub.side.is_none());
            assert_eq!(b.shell.body[Slot::Bubble].prog, 0.0);
            // Et dans l'autre sens.
            clique(&mut b, "notifs");
            assert_eq!(b.shell.opened(), Some(Slot::Bubble));
            // Un autre état prend la suite chez lui, sans bouton de retour, même depuis l'encoche.
            for tab in [Some(hub::NOTIFS), None] {
                if let Some(tab) = tab {
                    b.shell.hub_at(tab);
                    b.images(40, vec![]);
                }
                clique(&mut b, "reseau");
                assert_eq!(b.shell.open == Open::Net, tab.is_some(), "{tab:?}");
                if tab.is_some() {
                    assert_eq!(b.shell.opened(), Some(Slot::Bubble));
                    assert!(!b.shell.has_back(Open::Net));
                }
            }
            // « Tous les contrôles », depuis le réseau : du même endroit.
            clique(&mut b, "reseau");
            assert_eq!(b.shell.open, Open::Net);
            b.shell.obey(Ask::Hub(hub::CONTROLS));
            b.images(40, vec![]);
            assert_eq!(b.shell.opened(), Some(Slot::Bubble));
            // La musique lancée ailleurs retrouve l'encoche.
            b.shell.set_open(Open::None);
            b.images(60, vec![]);
            b.shell.set_open(Open::Music);
            assert_eq!(b.shell.opened(), Some(Slot::Pill));
        }
    }
    /// Une note quittée rend le clavier : l'encoche ne le garde pas, et se referme quand la souris s'en va.
    #[test]
    fn note_quittee_rend_le_clavier() {
        let mut b = Banc::new();
        b.shell.hub_at(hub::DAY);
        b.shell.pieces.hub.memo = true;
        b.images(40, vec![]);
        let m = b.shell.pieces.hub.spots["Nouvelle"];
        b.clic(m);
        b.images(10, vec![]);
        assert!(b.shell.typing && b.shell.pieces.hub.writing());
        b.shell.pieces.hub.memo = false;
        b.images(10, vec![]);
        assert!(!b.shell.pieces.hub.writing(), "retour aux tâches");
        assert!(!b.shell.typing);
        b.shell.pieces.hub.memo = true;
        b.images(10, vec![]);
        let m = b.shell.pieces.hub.spots["Nouvelle"];
        b.clic(m);
        b.images(10, vec![]);
        b.shell.set_open(Open::None);
        b.images(60, vec![]);
        b.shell.set_open(Open::Hub);
        b.images(20, vec![]);
        assert!(!b.shell.keyboard(), "rouverte au survol");
    }
    /// Du dock du bas à un état du haut, la bulle naît au bon bord au lieu d'y sauter toute grande.
    #[test]
    fn bulle_qui_change_de_bord() {
        let mut b = Banc::new();
        b.s.get().cfg.wear(Style::Mac);
        b.images(40, vec![]);
        b.s.get().cmds.push(Cmd::Launcher);
        b.images(60, vec![]);
        assert!(b.shell.low(Slot::Bubble) && b.shell.body[Slot::Bubble].set);
        b.shell.obey(Ask::Aside("notifs", hub::NOTIFS));
        b.images(2, vec![]);
        let r = b.shell.seen(Slot::Bubble);
        assert!(!b.shell.low(Slot::Bubble) && r.height() < 150.0, "{r:?}");
        b.images(60, vec![]);
        assert!(b.shell.seen(Slot::Bubble).height() > 200.0);
    }
    /// Ce qu'on ouvre depuis un panneau du coin y ramène ; un raccourci, lui, repart de zéro.
    #[test]
    fn retours_du_coin() {
        let mut b = Banc::new();
        b.s.get().cfg.wear(Style::Pro);
        b.images(40, vec![]);
        let ouvre = |b: &mut Banc| {
            b.shell.set_open(Open::None);
            b.images(40, vec![]);
            b.shell.obey(Ask::Aside("notifs", hub::CONTROLS));
            b.images(40, vec![]);
            assert_eq!(b.shell.opened(), Some(Slot::Bubble));
        };
        // « Tous les contrôles », depuis le réseau ouvert par les contrôles.
        ouvre(&mut b);
        b.shell.obey(Ask::Open(Open::Net));
        b.images(20, vec![]);
        b.shell.obey(Ask::Hub(hub::CONTROLS));
        assert!(b.shell.open == Open::Hub && b.shell.opened() == Some(Slot::Bubble));
        for o in [Open::Prefs, Open::Tray, Open::Net, Open::Clip] {
            ouvre(&mut b);
            b.shell.obey(Ask::Open(o));
            b.images(20, vec![]);
            assert!(b.shell.has_back(o), "{o:?}");
            b.shell.go_back();
            assert_eq!(b.shell.opened(), Some(Slot::Bubble), "{o:?}");
            assert_eq!(b.shell.pieces.hub.side, Some("notifs"), "{o:?}");
        }
        // L'agenda relié, on revient à sa journée, au même endroit.
        ouvre(&mut b);
        b.shell.obey(Ask::Link(link::Way::Pick));
        b.images(20, vec![]);
        b.shell.obey(Ask::Day(Local::now().date_naive()));
        assert!(b.shell.open == Open::Hub && b.shell.opened() == Some(Slot::Bubble));
        for (c, o, slot) in [
            (Cmd::Clip, Open::Clip, Slot::Pill),
            (Cmd::Sound, Open::Sound, Slot::Bubble),
            (Cmd::Launcher, Open::Search, Slot::Bubble),
        ] {
            ouvre(&mut b);
            b.s.get().cmds.push(c);
            b.images(20, vec![]);
            assert!(b.shell.open == o && b.shell.opened() == Some(slot), "{o:?}");
            assert!(!b.shell.has_back(o) && !b.shell.aside(o), "{o:?}");
        }
        // Le petit écran : rien ne sort par le haut.
        ouvre(&mut b);
        b.shell.pieces.hub.memo = true;
        b.shell.high = 600.0;
        let tall = b.shell.panel_size(Open::Hub).y;
        assert!(tall <= 600.0 - b.shell.band(true) - 16.0, "{tall}");
    }
    /// Les onglets de l'encoche restent sous la souris quand on passe de l'un à l'autre, barre en haut comme en bas.
    #[test]
    fn onglets_immobiles() {
        for style in [Style::Lucarne, Style::Mac, Style::Pro] {
            let mut b = Banc::new();
            b.s.get().cfg.wear(style);
            b.images(20, vec![]);
            b.shell.hub_at(hub::DAY);
            b.images(60, vec![]);
            let day = b.shell.seen(Slot::Pill).top();
            for tab in [hub::NOTIFS, hub::CONTROLS, hub::NOTIFS] {
                b.shell.set_tab(tab);
                for _ in 0..40 {
                    b.images(1, vec![]);
                    assert_eq!(b.shell.seen(Slot::Pill).top(), day, "{tab}")
                }
            }
        }
    }
    /// Le mois se déplie dans la Journée, sur le bon jour, et Échap le replie avant de fermer.
    #[test]
    fn mois_dans_la_journee() {
        let mut b = Banc::new();
        let far = Local::now().date_naive() + chrono::Duration::days(80);
        b.shell.obey(Ask::Day(far));
        b.images(60, vec![]);
        let h = &b.shell.pieces.hub;
        assert!(b.shell.open == Open::Hub && h.tab == hub::DAY && h.day == Some(far));
        assert!(h.month.is_some_and(|m| m >= 2));
        let tall = b.shell.seen(Slot::Pill).height();
        let esc = || egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        b.images(60, vec![esc()]);
        assert!(b.shell.open == Open::Hub && b.shell.pieces.hub.month.is_none());
        assert!(b.shell.seen(Slot::Pill).height() < tall);
        b.images(5, vec![esc()]);
        assert_eq!(b.shell.open, Open::None);
    }
    /// Écrire, en commencer une autre, passer de l'une à l'autre, supprimer, se raviser : une note ne déborde jamais sur une autre.
    #[test]
    fn notes_de_bout_en_bout() {
        let mut b = Banc::new();
        b.s.get().store.notes = Some(vec![]);
        b.shell.hub_at(hub::DAY);
        b.images(60, vec![]);
        b.shell.pieces.hub.memo = true;
        b.images(30, vec![]);
        let has = |b: &Banc, want: &[&str]| {
            let v = b.s.get().store.notes.clone().unwrap_or_default();
            assert_eq!(v, want)
        };
        let press = |b: &mut Banc, s: &str| {
            let m = b.shell.pieces.hub.spots[s];
            b.clic(m);
            b.images(20, vec![])
        };
        let write = |b: &mut Banc, s: &str| b.images(4, vec![egui::Event::Text(s.into())]);
        let undo = egui::Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        assert!(!b.shell.pieces.hub.spots.contains_key("Supprimer"));
        press(&mut b, "Nouvelle");
        write(&mut b, "Courses");
        has(&b, &["Courses"]);
        press(&mut b, "Nouvelle");
        write(&mut b, "Idée");
        has(&b, &["Idée", "Courses"]);
        // Deux fois « Nouvelle » sans rien écrire : une seule page blanche, qui s'en va quand on la quitte.
        press(&mut b, "Nouvelle");
        press(&mut b, "Nouvelle");
        has(&b, &["", "Idée", "Courses"]);
        press(&mut b, "Courses");
        has(&b, &["Idée", "Courses"]);
        write(&mut b, " !");
        has(&b, &["Idée", "Courses !"]);
        // Ctrl+Z dans la note n'y ramène pas les mots de la précédente.
        b.images(4, vec![undo.clone()]);
        assert_eq!(b.s.get().store.notes.as_ref().unwrap()[0], "Idée");
        let left = b.s.get().store.notes.as_ref().unwrap()[1].clone();
        assert!(left.starts_with("Courses"), "{left}");
        press(&mut b, "Supprimer");
        has(&b, &["Idée"]);
        assert!(b.s.get().undoable());
        b.images(10, vec![undo]);
        has(&b, &["Idée", &left]);
        // Copier ailleurs n'y écrit rien.
        b.s.get().clips = ["un secret".into()].into();
        b.images(60, vec![]);
        has(&b, &["Idée", &left]);
    }
    /// Un panneau ou un îlot en faute ne fait tomber ni la barre ni ses voisins.
    #[test]
    fn une_panne_reste_chez_elle() {
        use guard::trap::ON;
        let mut b = Banc::new();
        ON.set("Sound");
        b.shell.set_open(Open::Sound);
        b.images(60, vec![]);
        assert!(
            b.shell.open == Open::None && b.shell.body[Slot::Bubble].prog == 0.0,
            "le panneau se referme"
        );
        assert!(
            b.s.get()
                .toast
                .as_ref()
                .is_some_and(|t| t.0.contains("souci"))
        );
        b.shell.set_open(Open::Net);
        b.images(60, vec![]);
        assert!(
            b.shell.open == Open::Net && b.shell.body[Slot::Bubble].prog == 1.0,
            "les autres s'ouvrent toujours"
        );
        // Un autre panneau prend sa place pendant qu'il est encore à l'écran : celui qui s'en va retombe, sans plus de dégâts.
        ON.set("");
        b.shell.set_open(Open::Net);
        b.images(60, vec![]);
        ON.set("Net");
        b.shell.set_open(Open::Sound);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Sound, "celui qui arrive reste ouvert");
        b.shell.set_open(Open::None);
        b.images(60, vec![]);
        ON.set("");
        b.shell.set_open(Open::Sound);
        b.images(60, vec![]);
        assert!(
            b.shell.open == Open::Sound && b.shell.body[Slot::Bubble].prog == 1.0,
            "réparé, il revient"
        );
        b.shell.set_open(Open::None);
        b.images(60, vec![]);
        // Un îlot s'efface, revient deux secondes plus tard, et reste éteint à la troisième erreur de suite.
        ON.set("Status");
        b.image(vec![]);
        assert!(
            b.shell.body[Slot::Status].back > b.shell.now && b.shell.body[Slot::Dock].back == 0.0
        );
        ON.set("");
        b.images(130, vec![]);
        assert!(
            b.shell.body[Slot::Status].back < b.shell.now
                && b.shell.body[Slot::Status].falls.fails() == 1
        );
        ON.set("Status");
        for _ in 0..2 {
            b.shell.body[Slot::Status].back = 0.0;
            b.image(vec![]);
        }
        assert_eq!(b.shell.body[Slot::Status].back, f64::INFINITY);
        ON.set("");
    }
    /// Une page de connexion ne fait plus surgir le code : trop de faux positifs.
    #[test]
    fn code_propose_a_la_connexion() {
        let mut b = Banc::new();
        let page = |b: &mut Banc, title: &str| {
            {
                let mut d = b.s.get();
                d.windows[0].active = true;
                d.windows[0].title = title.into()
            }
            b.images(60, vec![])
        };
        b.s.get().vault = Arc::new(crate::vault::demo());
        page(&mut b, "Sign in to GitHub");
        assert!(!b.shell.pieces.pill.alert() && b.shell.open == Open::None);
        page(&mut b, "Connexion : comptes Google");
        assert!(!b.shell.pieces.pill.alert() && b.shell.open == Open::None);
        page(&mut b, "Boîte de réception");
        assert!(!b.shell.pieces.pill.alert());
    }
    /// Un panneau refermé rend ce qu'il gardait, après un court répit ; et la barre se rendort.
    #[test]
    fn panneau_ferme_memoire_rendue() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
        b.images(60, vec![]);
        b.shell.set_open(Open::Search);
        b.shell.pieces.search.pick.q = "firefox".into();
        b.images(60, vec![]);
        b.shell.set_open(Open::None);
        b.images(30, vec![]);
        assert!(b.shell.body[Slot::Pill].prog == 0.0);
        assert!(!b.shell.pieces.search.pick.q.is_empty(), "le répit");
        b.images(120, vec![]);
        assert!(b.shell.pieces.search.pick.q.is_empty() && b.shell.busy_at.is_none());
        // La barre se réveille à chaque minute, pour l'heure : juste avant, l'attente est courte à bon droit.
        let minute = (1..59).contains(&Local::now().second());
        assert!(
            b.next > 0.9 || !minute,
            "rien ne tourne ensuite : {}",
            b.next
        );
        b.shell.set_open(Open::Prefs);
        b.images(60, vec![]);
        assert!(b.shell.pieces.prefs.page.is_some());
        b.shell.set_open(Open::None);
        b.images(150, vec![]);
        assert!(b.shell.pieces.prefs.page.is_none());
    }
    /// Des fichiers choisis dans Fichiers : tous proposés, rien d'envoyé avant le choix de l'appareil.
    #[cfg(target_os = "linux")]
    #[test]
    fn fichiers_vers_le_telephone() {
        let mut b = Banc::new();
        b.s.get().share = Arc::new(crate::share::demo("seul"));
        let v: Vec<std::path::PathBuf> = (0..6).map(|i| format!("/x/{i}.jpg").into()).collect();
        b.s.get().store.stash = vec!["/x/ancien.pdf".into()];
        b.s.get().cmds.push(Cmd::Send(v.clone()));
        b.images(60, vec![]);
        assert_eq!(b.shell.open, Open::Phone);
        assert_eq!(b.shell.pieces.phone.picked(&b.shell.v), v);
        // Rouvert plus tard, il repart de la réserve.
        b.shell.set_open(Open::None);
        b.images(60, vec![]);
        b.shell.set_open(Open::Phone);
        b.images(5, vec![]);
        assert_eq!(
            b.shell.pieces.phone.picked(&b.shell.v),
            [std::path::PathBuf::from("/x/ancien.pdf")]
        );
    }
    /// « Dans ta main » depuis l'explorateur, puis « Téléphone » : les fichiers sont déjà prêts à partir.
    #[test]
    fn le_depot_part_avec_le_telephone() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
        let v: Vec<std::path::PathBuf> = vec!["/x/a.jpg".into(), "/x/b.pdf".into()];
        b.s.get().store.stash = vec!["/x/ancien.pdf".into()];
        b.s.get().shelf = Arc::new(crate::shelf::Shelf {
            files: v.clone(),
            ..Default::default()
        });
        b.images(60, vec![]);
        b.shell.set_open(Open::Phone);
        b.images(5, vec![]);
        assert_eq!(b.shell.pieces.phone.picked(&b.shell.v), v);
    }
    /// Le pont n'existe que code à l'écran, et le mot de passe du pare-feu ne le ferme pas.
    #[test]
    fn le_pont_suit_le_code() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
        b.s.get().cfg.share = true;
        b.s.get().windows = vec![Default::default()];
        b.images(60, vec![]);
        assert!(b.shell.pieces.phone.bridge.is_none());
        b.shell.set_open(Open::Phone);
        b.images(5, vec![]);
        let bridge = b.shell.pieces.phone.bridge.as_ref();
        bridge.expect("un code").pretend_asking(true);
        b.images(3, vec![]);
        // La fenêtre du mot de passe prend la main : le panneau reste.
        b.s.get().windows[0].active = true;
        b.images(3, vec![]);
        assert_eq!(b.shell.open, Open::Phone);
        let bridge = b.shell.pieces.phone.bridge.as_ref();
        bridge.expect("le même code").pretend_asking(false);
        b.images(3, vec![]);
        // Partir vers une autre fenêtre ferme le panneau, et le pont avec.
        b.s.get().windows[0].id = "autre".into();
        b.images(3, vec![]);
        assert_eq!(b.shell.open, Open::None);
        assert!(b.shell.pieces.phone.bridge.is_none());
    }
    /// Un lien `otpauth://` copié : l'encoche le propose, un clic suffit.
    #[test]
    fn lien_du_coffre_en_un_clic() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
        b.images(60, vec![]);
        b.s.copied(ClipEntry::Text(
            "otpauth://totp/Discord:moi?secret=JBSWY3DPEHPK3PXP".into(),
        ));
        b.images(60, vec![]);
        assert!(b.shell.pieces.pill.alert());
        let c = b.shell.body[Slot::Pill].rect.rect().center();
        for pressed in [true, false] {
            b.images(
                2,
                vec![
                    egui::Event::PointerMoved(c),
                    egui::Event::PointerButton {
                        pos: c,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            )
        }
        assert!(b.s.get().caught.is_none(), "il est parti vers le coffre");
        assert_eq!(b.shell.open, Open::None);
    }
    /// Le presse-papiers : une touche garde le texte choisi dans Notes.
    #[test]
    fn copie_gardee_en_note() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        b.s.get().clips = ["un".into(), "deux".into()].into();
        b.shell.set_open(Open::Clip);
        b.images(30, vec![]);
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        b.images(2, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        b.images(2, vec![key(Key::N, Modifiers::COMMAND)]);
        assert!(
            matches!(rx.try_iter().last(), Some(Action::Note(t)) if t == "deux"),
            "la copie choisie"
        );
        assert_eq!(b.shell.open, Open::None);
    }
    /// Entrée colle dans la fenêtre d'où l'on vient, mais seulement une fois la touche relâchée. Ctrl+Entrée copie.
    #[test]
    fn entree_colle() {
        let essai = |can: bool, modifiers: Modifiers| {
            let mut b = Banc::new();
            let (tx, rx) = std::sync::mpsc::channel();
            *b.s.tx.lock().unwrap() = Some(tx);
            {
                let mut d = b.s.get();
                (d.cfg.clipboard, d.can_paste) = (true, can);
                d.clips = ["un", "deux"].map(ClipEntry::from).into();
                d.windows[0].active = true;
            }
            b.images(5, vec![]);
            b.shell.set_open(Open::Clip);
            b.images(40, vec![]);
            let key = |pressed| egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            };
            b.images(10, vec![key(true)]);
            let tenue = rx
                .try_iter()
                .any(|a| matches!(a, Action::Paste(..) | Action::Copy(_)));
            b.images(3, vec![key(false)]);
            assert!(!tenue, "touche encore enfoncée");
            assert_eq!(b.shell.open, Open::None);
            rx.try_iter()
                .find(|a| matches!(a, Action::Paste(..) | Action::Copy(_)))
        };
        assert!(
            matches!(essai(true, Modifiers::NONE), Some(Action::Paste(ClipEntry::Text(t), w)) if t == "un" && w == "a")
        );
        assert!(matches!(essai(true, Modifiers::CTRL), Some(Action::Copy(t)) if t == "un"));
        assert!(
            matches!(essai(false, Modifiers::NONE), Some(Action::Copy(_))),
            "sans autorisation, elle copie"
        );
    }
    /// Échap pendant l'attente : rien n'est collé. Entrée gardée enfoncée : la copie suffit.
    #[test]
    fn coller_change_d_avis() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        {
            let mut d = b.s.get();
            (d.cfg.clipboard, d.can_paste) = (true, true);
            d.clips = ["un"].map(ClipEntry::from).into();
            d.windows[0].active = true;
        }
        let entree = egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let sorties = |b: &mut Banc, annule: bool| {
            b.images(5, vec![]);
            b.shell.set_open(Open::Clip);
            b.images(40, vec![]);
            b.images(2, vec![entree.clone()]);
            if annule {
                b.shell.set_open(Open::None);
            }
            b.images(80, vec![]);
            rx.try_iter()
                .filter(|a| matches!(a, Action::Paste(..) | Action::Copy(_)))
                .collect::<Vec<_>>()
        };
        assert!(sorties(&mut b, true).is_empty(), "annulé");
        b.images(
            2,
            vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(matches!(&sorties(&mut b, false)[..], [Action::Copy(_)]));
    }
    /// L'icône saute une fois quand on l'appelle, s'affaisse quand une fenêtre se ferme, puis tout se repose.
    #[test]
    fn gestes_des_icones() {
        let mut b = Banc::au_calme();
        let plus = |b: &mut Banc| {
            let (mut haut, mut bas) = (0f32, 0f32);
            for _ in 0..60 {
                b.image(vec![]);
                let a = b.shell.pieces.dock.anim.values();
                haut = haut.max(a.clone().filter(|a| a.hop.is_some()).count() as f32);
                bas = a.map(|a| a.dip.x).fold(bas, f32::max);
            }
            (haut, bas)
        };
        b.s.get().windows[1].urgent = true;
        assert_eq!(plus(&mut b), (1.0, 0.0), "un seul saut");
        assert_eq!(plus(&mut b), (0.0, 0.0), "et pas deux");
        b.s.get().windows.remove(0);
        // Sans autre fenêtre ni épingle, elle s'en va ; une seconde fenêtre fermée se sent.
        let w = b.s.get().windows[0].clone();
        b.s.get().windows.push(Win {
            id: "c".into(),
            ..w
        });
        plus(&mut b);
        b.s.get().windows.pop();
        let (_, bas) = plus(&mut b);
        assert!((1.5..5.0).contains(&bas), "{bas}");
        assert!(b.next > 0.5, "au repos : {}", b.next);
    }
    /// Un fichier arrive : l'encoche s'enfonce à peine, puis reprend sa taille.
    #[test]
    fn encoche_recoit() {
        let mut b = Banc::au_calme();
        let h = |b: &Banc| b.shell.body[Slot::Pill].rect.rect().height();
        let repos = h(&b);
        b.shell.landed.1 = 0;
        b.shell.body[Slot::Pill].rect.land();
        let mut min = repos;
        for _ in 0..60 {
            b.image(vec![]);
            min = min.min(h(&b));
        }
        assert!((1.0..5.0).contains(&(repos - min)), "{}", repos - min);
        assert_eq!(h(&b), repos);
    }
    /// Chaque panneau de la liste s'ouvre à sa taille, se dessine sans faute, puis rend la place.
    #[test]
    fn tous_les_panneaux_s_ouvrent() {
        let mut b = Banc::new();
        let entry = |id, sub| MenuItem {
            id,
            label: "Ouvrir".into(),
            enabled: true,
            more: true,
            sub,
            ..Default::default()
        };
        {
            let mut d = b.s.get();
            d.cfg.welcomed = true;
            d.tray = vec![Tray {
                id: "steam".into(),
                name: "Steam".into(),
                ..Default::default()
            }];
            d.menu = Some((
                "steam".into(),
                vec![entry(1, vec![entry(2, vec![])]), entry(3, vec![])],
            ));
        }
        b.images(60, vec![]);
        for &o in Open::ALL {
            (b.shell.pieces.app.key, b.shell.pieces.tray.id) = ("a".into(), "steam".into());
            b.shell.set_open(o);
            b.shell.by_key = true; // sans souris, l'encoche se refermerait
            b.images(60, vec![]);
            assert!(
                b.shell.open == o,
                "{o:?} s'est refermé : {:?}",
                b.s.get().toast.as_ref().map(|t| t.0.clone())
            );
            let i = o.slot().unwrap();
            let (want, got) = (b.shell.panel_size(o), b.shell.body[i].rect.rect().size());
            assert!(
                b.shell.body[i].prog == 1.0 && (want - got).length() < 1.0,
                "{o:?} : {got:?} au lieu de {want:?}"
            );
            b.shell.set_open(Open::None);
            b.images(60, vec![]);
            assert!(b.shell.body[i].prog == 0.0, "{o:?} reste à l'écran");
        }
        // Dans un sous-menu, Échap remonte d'abord d'un cran.
        b.shell.set_open(Open::Tray);
        b.shell.pieces.tray.path = vec![1];
        b.images(60, vec![]);
        let esc = |pressed| egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for left in [Open::Tray, Open::None] {
            b.images(2, vec![esc(true)]);
            b.images(2, vec![esc(false)]);
            assert!(b.shell.open == left && b.shell.pieces.tray.path.is_empty());
        }
    }
    /// Un clic au milieu de l'encoche.
    fn mot(b: &Banc, s: &str) -> Pos2 {
        b.texts
            .iter()
            .find(|t| t.0 == s)
            .map(|t| t.1)
            .unwrap_or_else(|| panic!("mot absent : {s}"))
    }
    fn presse(b: &mut Banc, m: Pos2) {
        for pressed in [true, false] {
            b.image(vec![
                egui::Event::PointerMoved(m),
                egui::Event::PointerButton {
                    pos: m,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        b.images(2, vec![egui::Event::PointerGone]);
    }
    /// Une partie d'une minute : au retour, une phrase dit tout, et un clic mène au plus pressé.
    #[test]
    fn retour_d_une_partie() {
        let mut b = Banc::au_calme();
        b.images(30, vec![]);
        b.s.get().toast = None;
        b.shell.pieces.pill.hush();
        b.s.get().windows[0].fullscreen = true;
        b.images(5, vec![]);
        b.shell.pieces.pill.trip().long_ago();
        for i in 0..2 {
            let mut d = b.s.get();
            d.notif_seq += 1;
            d.notifs.insert(
                0,
                crate::state::Notif {
                    title: format!("Message {i}"),
                    body: String::new(),
                    at: Local::now(),
                    code: None,
                    mail: None,
                    app: String::new(),
                    link: None,
                },
            );
        }
        b.images(30, vec![]);
        assert!(
            b.shell.pieces.pill.trip().say().is_none(),
            "rien pendant le jeu"
        );
        b.s.get().windows[0].fullscreen = false;
        b.images(60, vec![]);
        let say = b.shell.pieces.pill.trip().say().map(|s| s.words.clone());
        assert_eq!(say.as_deref(), Some("2 notifications"));
        assert!(b.shell.pieces.pill.alert());
        let m = b.shell.seen(Slot::Pill).center();
        presse(&mut b, m);
        assert!(b.shell.open == Open::Hub && b.shell.pieces.hub.tab == hub::NOTIFS);
        assert!(b.shell.pieces.pill.trip().say().is_none());
    }
    /// Une phrase copiée : l'encoche propose, un clic la range dans l'agenda, et Annuler la retire.
    #[test]
    fn copier_c_est_planifier() {
        let mut b = Banc::au_calme();
        b.images(30, vec![]);
        b.s.get().toast = None;
        b.shell.pieces.pill.hush();
        let n = b.s.get().store.events.len();
        b.s.copied("Déjeuner avec Paul demain à 12h17".into());
        b.images(40, vec![]);
        assert!(b.shell.pieces.pill.alert(), "proposé");
        assert_eq!(b.s.get().store.events.len(), n, "rien sans un oui");
        let m = mot(&b, "Ajouter à l'agenda");
        presse(&mut b, m);
        assert_eq!(b.s.get().store.events.len(), n + 1);
        assert!(b.s.get().undoable());
        assert!(b.s.undo() && b.s.get().store.events.len() == n);
        // Déjà noté : la même phrase ne demande plus rien.
        b.s.copied("une phrase sans date".into());
        assert!(b.s.get().plan.is_none());
    }
    /// Une adresse ou un colis copié : l'encoche propose d'y aller, sans rien ouvrir toute seule.
    #[test]
    fn copier_c_est_agir() {
        let mut b = Banc::au_calme();
        b.images(30, vec![]);
        b.s.get().toast = None;
        b.shell.pieces.pill.hush();
        b.s.copied("12 rue de la Paix 75002 Paris".into());
        b.images(40, vec![]);
        assert!(b.shell.pieces.pill.alert(), "itinéraire proposé");
        assert!(matches!(
            b.s.get().plan.as_ref().map(|p| &p.0),
            Some(crate::meant::Meant::Route { .. })
        ));
        b.s.copied("1Z999AA10123456784".into());
        b.images(40, vec![]);
        assert!(b.shell.pieces.pill.alert(), "suivi proposé");
        assert!(matches!(
            b.s.get().plan.as_ref().map(|p| &p.0),
            Some(crate::meant::Meant::Parcel { who: "UPS", .. })
        ));
        b.s.copied("bonjour".into());
        assert!(b.s.get().plan.is_none());
    }
    /// Des chemins copiés passent dans la main : un lot se glisse d'un coup, le même lot ne revient pas.
    #[test]
    fn copier_des_chemins() {
        let mut b = Banc::au_calme();
        b.images(30, vec![]);
        b.s.get().toast = None;
        b.shell.pieces.pill.hush();
        let dir = std::env::temp_dir().join(format!("lucarne-copie-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok();
        let a = dir.join("annie.json");
        let c = dir.join("gray.json");
        std::fs::write(&a, "{}").ok();
        std::fs::write(&c, "{}").ok();
        b.s.copied(
            format!(
                "- [annie.json](file://{})\n- [gray.json](file://{})",
                a.display(),
                c.display()
            )
            .into(),
        );
        b.images(40, vec![]);
        assert!(b.shell.pieces.pill.alert(), "le lot est dans la main");
        assert!(
            b.texts.iter().any(|t| t.0.contains("2 fichiers")),
            "la pile se lit : {:?}",
            b.texts.iter().map(|t| &t.0).collect::<Vec<_>>()
        );
        assert!(
            b.texts.iter().any(|t| t.0 == "Copier"),
            "le lot se copie pour être collé"
        );
        let m = b.shell.seen(Slot::Pill).center();
        b.images(2, vec![egui::Event::PointerMoved(m)]);
        b.image(vec![egui::Event::PointerButton {
            pos: m,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        b.images(3, vec![egui::Event::PointerMoved(m + vec2(0.0, 40.0))]);
        assert_eq!(
            std::mem::take(&mut b.s.get().drag.out),
            [a.clone(), c.clone()]
        );
        b.images(
            8,
            vec![egui::Event::PointerButton {
                pos: m + vec2(0.0, 40.0),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        let copier = mot(&b, "Copier");
        presse(&mut b, copier);
        assert!(
            rx.try_iter()
                .any(|x| matches!(x, Action::CopyFiles(v) if v == [a.clone(), c.clone()])),
            "Copier pose les vrais fichiers"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// Pendant une annonce, un clic hors du mot d'action ouvre l'encoche.
    #[test]
    fn encoche_pendant_une_annonce() {
        let mut b = Banc::au_calme();
        b.images(30, vec![]);
        b.s.get().toast = None;
        b.shell.pieces.pill.hush();
        b.s.get().got = Some(Arc::new(crate::grab::Got::sample(&["/tmp/a.pdf"])));
        b.images(40, vec![]);
        assert!(b.shell.pieces.pill.alert());
        let pill = b.shell.seen(Slot::Pill);
        presse(&mut b, pos2(pill.left() + 28.0, pill.center().y));
        b.images(20, vec![]);
        assert_eq!(b.shell.open, Open::Hub, "l'encoche s'ouvre");
        assert!(b.s.get().got.is_some(), "le fichier reste dans la main");
    }
    /// Copier deux fois : un texte se propose en note, un lien descend en QR code, et le même geste le remonte.
    #[test]
    fn copier_deux_fois() {
        let mut b = Banc::au_calme();
        b.images(30, vec![]);
        b.s.get().toast = None;
        b.shell.pieces.pill.hush();
        let deux = |b: &mut Banc, t: &str| {
            b.s.copied(t.into());
            std::thread::sleep(Duration::from_millis(150));
            b.s.copied(t.into());
            b.images(40, vec![]);
        };
        b.s.copied("un texte".into());
        assert!(b.s.get().twice.is_none(), "une seule fois ne demande rien");
        std::thread::sleep(Duration::from_millis(500));
        deux(&mut b, "un texte");
        assert!(b.shell.pieces.pill.alert());
        let notes = |b: &Banc| b.s.get().store.notes.clone().unwrap_or_default();
        assert!(notes(&b).is_empty(), "rien sans un clic");
        let m = mot(&b, "Garder en note");
        presse(&mut b, m);
        assert_eq!(notes(&b), ["un texte"]);
        assert!(b.s.undo() && notes(&b).is_empty());
        std::thread::sleep(Duration::from_millis(500));
        deux(&mut b, "https://example.org/a");
        assert!(b.shell.open == Open::Beam && !b.shell.modal() && !b.shell.keyboard());
        std::thread::sleep(Duration::from_millis(500));
        deux(&mut b, "https://example.org/a");
        assert_eq!(b.shell.open, Open::None);
    }
    /// Trois copies d'affilée ne proposent qu'une fois, et ce que Lucarne copie elle-même jamais.
    #[test]
    fn copies_qui_ne_demandent_rien() {
        let s = Shared::demo();
        let twice = |t: &str| {
            s.copied(t.into());
            std::thread::sleep(Duration::from_millis(150));
            s.copied(t.into());
            s.get().twice.take().is_some()
        };
        assert!(twice("un texte"));
        std::thread::sleep(Duration::from_millis(150));
        s.copied("un texte".into());
        assert!(s.get().twice.is_none(), "la troisième");
        s.get().own_copy = Some("un code".into());
        assert!(!twice("un code"), "sa propre copie");
    }
    /// Jusqu'à l'écran : un film sans durée n'est pas un direct, et un vrai direct le reste une fois son titre nettoyé.
    #[test]
    fn direct_a_l_ecran() {
        for (player, title, artist, len, live) in [
            ("chromium", "France 24 – LIVE", "", 0.0, true),
            ("chromium", "France 24 – LIVE", "", 5400.0, false),
            ("nuvio", "Dune", "Radio Nova", 0.0, false),
        ] {
            let mut b = Banc::au_calme();
            b.s.get().media = Some(Media {
                title: title.into(),
                player: player.into(),
                artist: artist.into(),
                len,
                playing: true,
                ..Default::default()
            });
            b.images(5, vec![]);
            assert_eq!(b.shell.v.live, live, "{player}, {title}, {len}");
        }
    }
    /// Twitch reprend par à-coups : le bouton n'en montre rien, et un ordre perdu est redonné une fois.
    #[test]
    fn reprise_d_un_direct() {
        let mut d = crate::state::Data {
            media: Some(Media {
                player: "x".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let t = Instant::now();
        let say = |d: &mut crate::state::Data, ms, playing| {
            let mut m = Media {
                player: "x".into(),
                playing,
                ..Default::default()
            };
            let again = d.wished(&mut m, t + Duration::from_millis(ms));
            (m.playing, d.waking, again)
        };
        assert_eq!(d.press(t), Some(("x".into(), "Play")));
        for (ms, raw, want) in [
            (0, false, (true, false, None)),
            (100, true, (true, false, None)),
            (200, false, (true, false, None)),
            (900, false, (true, true, None)),
            (1700, true, (true, false, None)),
            (3000, true, (true, false, None)),
            // La demande est tenue : une pause faite dans l'onglet se voit aussitôt.
            (3100, false, (false, false, None)),
        ] {
            assert_eq!(say(&mut d, ms, raw), want, "{ms}");
        }
        // Une autre vidéo du même navigateur, en pause : la demande ne la concerne pas.
        assert_eq!(d.press(t), Some(("x".into(), "Pause")));
        assert_eq!(d.press(t), Some(("x".into(), "Play")));
        let mut other = Media {
            player: "x".into(),
            title: "Autre vidéo".into(),
            ..Default::default()
        };
        assert_eq!(d.wished(&mut other, t + Duration::from_secs(5)), None);
        assert!(!other.playing && d.wish.is_none());
        // Un lecteur qui n'obéit pas : redemandé une fois, puis la vérité, et un mot.
        if let Some(m) = &mut d.media {
            m.playing = false
        }
        assert_eq!(d.press(t), Some(("x".into(), "Play")));
        assert_eq!(say(&mut d, 4100, false), (true, true, Some("Play")));
        assert_eq!(say(&mut d, 4400, false), (true, true, None));
        assert!(d.toast.is_none());
        assert_eq!(say(&mut d, 9100, false), (false, false, None));
        assert!(d.toast.is_some());
    }
    /// Un direct reste un direct quand son onglet passe derrière, et ne propose ni avant ni après.
    #[test]
    fn direct_onglet_quitte() {
        let tab = |title: &str| {
            vec![Win {
                id: "1".into(),
                title: title.into(),
                app: "chromium".into(),
                ..Default::default()
            }]
        };
        let song = |title: &str, artist: &str, len| Media {
            title: title.into(),
            artist: artist.into(),
            player: "chromium.instance42".into(),
            playing: true,
            len,
            ..Default::default()
        };
        let mut b = Banc::au_calme();
        b.s.get().windows = tab("Sardoche - Twitch - Helium");
        b.s.get().media = Some(song("Ranked du soir", "Sardoche", 9.2e12));
        b.images(5, vec![]);
        assert!(b.shell.v.live);
        assert_eq!(b.shell.v.skips(), (false, false));
        b.s.get().windows = tab("Recettes - Helium");
        b.images(5, vec![]);
        assert!(b.shell.v.live, "l'onglet est derrière, le direct continue");
        assert!(!b.shell.v.stuck, "il se joue");
        // En pause derrière un autre onglet, Twitch ne repart pas : la barre le dit au lieu de le promettre.
        let pause = |b: &Banc, on| {
            if let Some(m) = &mut b.s.get().media {
                m.playing = on
            }
        };
        pause(&b, false);
        b.images(5, vec![]);
        assert!(b.shell.v.stuck);
        b.s.get().windows = tab("Sardoche - Twitch - Helium");
        b.images(5, vec![]);
        assert!(!b.shell.v.stuck, "son onglet est revenu");
        b.s.get().windows = tab("Recettes - Helium");
        pause(&b, true);
        // La chaîne change le titre de son direct.
        b.s.get().media = Some(song("On passe à autre chose", "Sardoche", 0.0));
        b.images(5, vec![]);
        assert!(b.shell.v.live);
        // Lucarne relancée alors que l'onglet est déjà derrière : une durée sans fin, dans un vrai navigateur, suffit.
        {
            let mut d = b.s.get();
            (d.aired, d.twitch) = (None, false);
            d.media = Some(song("Ranked du soir", "Sardoche", i64::MAX as f64 / 1e6));
            d.windows[0].pid = 41;
        }
        b.images(5, vec![]);
        assert!(!b.shell.v.live, "un autre programme bâti sur Chromium");
        b.s.get().windows[0].pid = 42;
        b.images(5, vec![]);
        assert!(b.shell.v.live);
        // Un morceau ensuite : tout revient.
        b.s.get().media = Some(song("Clair de lune", "Debussy", 300.0));
        b.images(5, vec![]);
        assert!(!b.shell.v.live);
        assert_eq!(b.shell.v.skips(), (true, true));
        // Une vidéo sans durée, elle, n'hérite de rien.
        b.s.get().media = Some(song("Dune", "", 0.0));
        b.images(5, vec![]);
        assert!(!b.shell.v.live);
        // Le lecteur dit lui-même qu'il n'y a rien après.
        b.s.get().media = Some(Media {
            no_next: true,
            ..song("Dernier", "Debussy", 300.0)
        });
        b.images(5, vec![]);
        assert_eq!(b.shell.v.skips(), (true, false));
    }
    /// Un fichier fini reste dix secondes, se prend à la souris, et disparaît une fois lâché.
    #[test]
    fn telechargement_dans_la_main() {
        let mut b = Banc::au_calme();
        b.images(30, vec![]);
        b.s.get().toast = None;
        b.shell.pieces.pill.hush();
        b.s.get().got = Some(Arc::new(crate::grab::Got::sample(&["/tmp/a.pdf"])));
        b.images(40, vec![]);
        assert!(b.shell.pieces.pill.alert());
        assert!(
            !b.texts.iter().any(|t| t.0.contains("à glisser")),
            "Dans ta main ne dit plus « à glisser »"
        );
        let m = b.shell.seen(Slot::Pill).center();
        b.images(2, vec![egui::Event::PointerMoved(m)]);
        b.image(vec![egui::Event::PointerButton {
            pos: m,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        b.images(3, vec![egui::Event::PointerMoved(m + vec2(0.0, 40.0))]);
        assert_eq!(
            std::mem::take(&mut b.s.get().drag.out),
            [std::path::PathBuf::from("/tmp/a.pdf")]
        );
        b.s.get().drag.mine = true;
        b.images(5, vec![]);
        assert!(b.shell.pieces.pill.alert(), "encore au bout de la souris");
        b.s.get().drag.mine = false;
        b.images(5, vec![egui::Event::PointerGone]);
        assert!(!b.shell.pieces.pill.alert(), "lâché");
    }
    /// La même touche mène au message, ramène, puis refait le trajet.
    #[test]
    fn aller_retour() {
        let mut b = Banc::au_calme();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        let devant = |b: &mut Banc, id: &str| {
            for w in &mut b.s.get().windows {
                w.active = w.id == id
            }
            b.images(3, vec![]);
        };
        let touche = |b: &mut Banc| {
            b.s.order(Cmd::Go);
            b.images(3, vec![]);
            rx.try_iter()
                .filter_map(|a| match a {
                    Action::Focus(id) => Some(id),
                    _ => None,
                })
                .last()
        };
        devant(&mut b, "a");
        assert_eq!(touche(&mut b), None, "rien n'attend");
        b.s.get().notifs.insert(
            0,
            crate::state::Notif {
                title: "Maman".into(),
                body: String::new(),
                at: Local::now(),
                code: None,
                mail: None,
                app: "b".into(),
                link: None,
            },
        );
        b.images(3, vec![]);
        assert_eq!(touche(&mut b).as_deref(), Some("b"));
        devant(&mut b, "b");
        assert_eq!(touche(&mut b).as_deref(), Some("a"), "retour");
        devant(&mut b, "a");
        assert_eq!(touche(&mut b).as_deref(), Some("b"), "et de nouveau");
        devant(&mut b, "b");
        // Du neuf arrivé depuis passe avant le retour.
        {
            let mut d = b.s.get();
            let mut c = d.windows[0].clone();
            (c.id, c.app, c.active) = ("c".into(), "c".into(), false);
            d.windows.push(c);
            let mut n = d.notifs[0].clone();
            (n.app, n.at) = ("c".into(), Local::now());
            d.notifs.insert(0, n);
        }
        b.images(3, vec![]);
        assert_eq!(touche(&mut b).as_deref(), Some("c"));
        devant(&mut b, "c");
        assert_eq!(touche(&mut b).as_deref(), Some("b"));
        devant(&mut b, "b");
        // La fenêtre d'origine a été fermée : rien à ramener.
        b.s.get().windows.retain(|w| w.id == "b");
        b.images(3, vec![]);
        assert_eq!(touche(&mut b), None);
    }
    /// Dans le navigateur, un message venu d'un autre onglet attend quand même : la touche y mène, une fois.
    #[test]
    fn message_d_un_autre_onglet() {
        let mut b = Banc::au_calme();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        for w in &mut b.s.get().windows {
            w.active = w.id == "b"
        }
        b.images(3, vec![]);
        let link = |site: &str| Origin {
            id: 4,
            click: true,
            site: site.into(),
            ..Default::default()
        };
        let touche = |b: &mut Banc| {
            b.s.order(Cmd::Go);
            b.images(3, vec![]);
            rx.try_iter()
                .find(|a| matches!(a, Action::Visit(..) | Action::Focus(_)))
        };
        b.s.get().notifs.insert(
            0,
            Notif {
                title: "Maman".into(),
                body: String::new(),
                at: Local::now(),
                code: None,
                mail: None,
                app: "b".into(),
                link: Some(link("")),
            },
        );
        b.images(3, vec![]);
        assert!(touche(&mut b).is_none(), "une application devant est lue");
        b.s.get().notifs[0].link = Some(link("discord.com"));
        b.images(3, vec![]);
        assert!(matches!(touche(&mut b), Some(Action::Visit(w, l)) if w == "b" && l.id == 4));
        assert!(touche(&mut b).is_none(), "une seule fois");
        // Lue dans la page : elle n'appelle plus.
        b.s.get().notifs[0].at = Local::now();
        b.s.get().notifs[0].link.as_mut().unwrap().done = true;
        b.images(3, vec![]);
        assert!(touche(&mut b).is_none(), "déjà vue");
        // Un onglet visité, puis une autre application, puis un message : la touche y mène, sans faire demi-tour.
        let neuf = |b: &mut Banc| {
            let mut d = b.s.get();
            let mut n = d.notifs[0].clone();
            (n.at, n.link) = (Local::now(), Some(link("discord.com")));
            d.notifs.insert(0, n);
            d.notif_seq += 1;
        };
        neuf(&mut b);
        b.images(3, vec![]);
        assert!(matches!(touche(&mut b), Some(Action::Visit(..))));
        neuf(&mut b);
        for w in &mut b.s.get().windows {
            w.active = w.id == "a"
        }
        b.images(3, vec![]);
        assert!(matches!(touche(&mut b), Some(Action::Visit(w, _)) if w == "b"));
    }
    /// Un accord demandé s'ouvre d'un clic ; ses boutons ne prennent pas un clic arrivé trop tôt.
    #[test]
    fn accord_depuis_l_encoche() {
        let mut b = Banc::au_calme();
        let ask = crate::agents::ask::Ask::sample();
        let now = Local::now();
        b.s.get().agents = Arc::new(crate::agents::Agents {
            list: vec![crate::agents::Agent {
                id: ask.from.clone(),
                who: "Claude Code".into(),
                place: "/x/lucarne".into(),
                phase: crate::agents::Phase::Waits,
                note: String::new(),
                since: now,
                at: now,
                pid: None,
                pids: vec![],
                tab: None,
                t3: true,
            }],
            asks: vec![ask],
            ..Default::default()
        });
        b.shell.set_open(Open::Agents);
        b.images(20, vec![]);
        assert_eq!(b.shell.open, Open::Agents);
        let r = b.shell.seen(Slot::Pill);
        // Le bouton « Autoriser », dans la moitié droite de la carte.
        let yes = pos2(r.center().x + 100.0, r.top() + 56.0 + 100.0);
        presse(&mut b, yes);
        assert_eq!(b.shell.open, Open::Agents, "trop tôt");
        b.images(60, vec![]);
        presse(&mut b, yes);
        assert_eq!(b.shell.open, Open::None, "répondu");
    }
    /// Un agent ouvert depuis le panneau est lu, même si sa fenêtre tarde à venir devant.
    #[test]
    fn agent_ouvert_du_panneau() {
        let mut b = Banc::au_calme();
        let now = Local::now();
        let a = crate::agents::Agent {
            id: "un".into(),
            who: "Claude Code".into(),
            place: "/x/lucarne".into(),
            phase: crate::agents::Phase::Done,
            note: String::new(),
            since: now,
            at: now,
            pid: None,
            pids: vec![4242],
            tab: None,
            t3: false,
        };
        b.s.get().windows[1].pid = 4242;
        b.s.get().agents = Arc::new(crate::agents::Agents {
            list: vec![a.clone()],
            ..Default::default()
        });
        b.shell.set_open(Open::Agents);
        b.images(40, vec![]);
        assert!(!b.shell.pieces.pill.seen.has(&a));
        let r = b.shell.seen(Slot::Pill);
        let mut y = r.top() + 48.0;
        while b.shell.open == Open::Agents && y < r.bottom() - 56.0 {
            presse(&mut b, pos2(r.center().x, y));
            y += 12.0
        }
        assert_eq!(b.shell.open, Open::None, "parti vers sa fenêtre");
        assert!(b.shell.pieces.pill.seen.has(&a), "et lu");
    }
    fn avis(title: &str, body: &str, app: &str) -> crate::state::Notif {
        crate::state::Notif {
            title: title.into(),
            body: body.into(),
            at: Local::now(),
            code: None,
            mail: None,
            app: app.into(),
            link: None,
        }
    }
    fn arrive(b: &Banc, n: crate::state::Notif) {
        let mut d = b.s.get();
        d.notif_seq += 1;
        d.notifs.insert(0, n)
    }
    /// Sous la souris, une annonce ne s'en va pas pendant qu'on la lit, et sa suite se lit dessous. Quittée, elle repart.
    #[test]
    fn annonce_lue_sous_la_souris() {
        let mut b = Banc::new();
        b.shell.pieces.pill.hush();
        let long = "Tu rentres quand ? ".repeat(12);
        arrive(&b, avis("Maman", &long, ""));
        b.images(40, vec![]);
        let m = b.shell.seen(Slot::Pill).center();
        b.images(40, vec![egui::Event::PointerMoved(m)]);
        let tip = b.shell.peek.told().expect("le message entier");
        assert!(tip.top() >= b.shell.seen(Slot::Pill).bottom());
        // Son temps est presque écoulé, puis dépassé : il ne passe pas.
        b.shell.pieces.pill.age(6.9);
        std::thread::sleep(std::time::Duration::from_millis(300));
        b.images(3, vec![]);
        assert!(b.shell.pieces.pill.alert(), "toujours là");
        b.images(3, vec![egui::Event::PointerMoved(pos2(200.0, 700.0))]);
        assert!(b.shell.pieces.pill.alert(), "le temps de partir");
        b.shell.pieces.pill.age(1.6);
        b.images(3, vec![]);
        assert!(!b.shell.pieces.pill.alert(), "puis elle repart");
        assert!(b.shell.peek.told().is_none());
    }
    /// Le clic du milieu range l'annonce. Il ne coupe la musique que si rien ne la couvre.
    #[test]
    fn clic_du_milieu_range() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        b.s.get().media = Some(crate::state::Media {
            title: "Chanson".into(),
            playing: true,
            ..Default::default()
        });
        b.shell.pieces.pill.hush();
        arrive(&b, avis("Maman", "Coucou", ""));
        b.images(40, vec![]);
        let milieu = |b: &mut Banc| {
            let pos = b.shell.seen(Slot::Pill).center();
            b.images(4, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                b.images(
                    2,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: PointerButton::Middle,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                )
            }
        };
        assert!(b.shell.pieces.pill.alert());
        milieu(&mut b);
        assert!(!b.shell.pieces.pill.alert() && b.s.get().notifs.len() == 1);
        let pause = || rx.try_iter().any(|a| matches!(a, Action::Media(_)));
        assert!(!pause(), "la musique continue");
        b.images(40, vec![]);
        milieu(&mut b);
        assert!(pause(), "sans annonce, il met en pause");
    }
    /// Un clic sur une notification mène à son application, ouverte ou non. Personne au bout : le message se copie, et on le dit.
    #[test]
    fn notification_mene_a_son_application() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        b.s.get().apps = Arc::new(vec![App {
            id: "org.courrier".into(),
            name: "Courrier".into(),
            hint: String::new(),
            exec: String::new(),
            icon: String::new(),
            class: String::new(),
            terminal: false,
            acts: vec![],
        }]);
        b.images(3, vec![]);
        for (app, want) in [("b", "b"), ("Courrier", "org.courrier"), ("cron", "corps")] {
            b.s.get().notifs.clear();
            b.images(3, vec![]);
            b.s.get().notifs = vec![avis("Titre", "corps", app)];
            b.shell.hub_at(hub::NOTIFS);
            b.images(60, vec![]);
            let r = b.shell.seen(Slot::Pill);
            let mut y = r.top() + 60.0;
            let mut got = None;
            while got.is_none() && y < r.top() + 140.0 {
                b.clic(pos2(r.left() + 120.0, y));
                got = rx.try_iter().find_map(|a| match a {
                    Action::Focus(x) | Action::Copy(x) => Some(x),
                    Action::Launch(a) => Some(a.id),
                    _ => None,
                });
                y += 12.0
            }
            assert_eq!(got.as_deref(), Some(want), "{app}");
            b.shell.set_open(Open::None);
            b.images(60, vec![]);
        }
        // Depuis l'annonce elle-même aussi.
        b.shell.pieces.pill.hush();
        arrive(&b, avis("Titre", "corps", "b"));
        b.images(40, vec![]);
        b.clic(b.shell.seen(Slot::Pill).center());
        assert!(
            rx.try_iter()
                .any(|a| matches!(a, Action::Focus(x) if x == "b"))
        );
        assert_eq!(b.shell.open, Open::None);
    }
    /// Survoler une longue copie la montre en entier, à côté du panneau. Une courte se lit déjà.
    #[test]
    fn longue_copie_en_entier() {
        let mut b = Banc::new();
        b.s.get().clips = ["ligne 1\nligne 2\nligne 3", "court"]
            .map(ClipEntry::from)
            .into();
        b.shell.set_open(Open::Clip);
        b.images(60, vec![]);
        let r = b.shell.seen(Slot::Pill);
        let mut seen = vec![];
        for i in 0..12 {
            let m = pos2(r.center().x - 100.0, r.top() + 60.0 + 20.0 * i as f32);
            b.images(40, vec![egui::Event::PointerMoved(m)]);
            seen.push(b.shell.peek.told())
        }
        let tip = seen.iter().flatten().next().expect("jamais montrée");
        assert!(!tip.intersects(r), "{tip:?} sur {r:?}");
        assert!(
            seen.iter().filter(|x| x.is_some()).count() < 6,
            "la courte non"
        );
        assert!(b.shell.islands().iter().all(|i| i.0.is_finite()));
    }
    /// Devant un jeu, rien ne s'ouvre : le téléphone attend la fin, et le casque ne dit rien.
    #[test]
    fn rien_devant_un_jeu() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            (d.windows[0].fullscreen, d.windows[0].active) = (true, true);
            assert!(d.immersed());
        }
        b.images(3, vec![]);
        {
            let mut d = b.s.get();
            Arc::make_mut(&mut d.share).jobs.push(crate::share::Job {
                id: 9,
                out: false,
                who: "Téléphone".into(),
                files: vec![],
                text: None,
                count: 1,
                size: 1,
                stage: crate::share::Stage::Done,
                flow: Default::default(),
            });
            Arc::make_mut(&mut d.shelf).call = true;
        }
        b.images(60, vec![]);
        assert_eq!(b.shell.open, Open::None);
        assert!(b.s.get().shelf.call, "la proposition attend aussi");
        b.s.get().windows[0].fullscreen = false;
        b.images(60, vec![]);
        assert_ne!(b.shell.open, Open::None, "elle vient après");
    }
    /// Un jeu laissé en plein écran derrière le navigateur ne retient plus l'encoche ; une petite fenêtre par-dessus, si.
    #[test]
    fn jeu_laisse_derriere() {
        let mut b = Banc::new();
        b.s.get().windows[0].fullscreen = true;
        let mut devant = |i: usize, top: bool| {
            for (k, w) in b.s.get().windows.iter_mut().enumerate() {
                w.active = k == i
            }
            b.s.get().windows[1].top = top;
            b.s.get().windows[1].area = None;
            b.images(3, vec![]);
            b.shell.fullscreen_here()
        };
        assert!(devant(0, false), "en pleine partie");
        assert!(devant(1, false), "une petite fenêtre par-dessus");
        assert!(!devant(1, true), "le navigateur");
        assert!(devant(0, true), "retour au jeu");
        // Agrandi sous une barre qui réserve sa place, il ne touche plus aucun bord : elle ne doit pas clignoter.
        for (area, loin) in [([0, 40, 1920, 1040], false), ([600, 300, 700, 400], true)] {
            {
                let mut d = b.s.get();
                (d.windows[0].area, d.windows[1].area) = (Some([0, 0, 1920, 1080]), Some(area));
                (d.windows[0].active, d.windows[1].active) = (false, true);
                (d.windows[1].top, d.windows[1].low) = (false, false)
            }
            b.images(3, vec![]);
            assert_eq!(b.shell.fullscreen_here(), loin, "{area:?}");
        }
    }
    /// Barre cachée par une fenêtre : une notification descend quand même, se lit, puis repart. Pas devant un jeu ni en silence.
    #[test]
    fn notification_barre_cachee() {
        let arrive = |b: &Banc| {
            let mut d = b.s.get();
            d.notif_seq += 1;
            d.notifs.insert(
                0,
                crate::state::Notif {
                    title: "Maman".into(),
                    body: "Tu rentres quand ?".into(),
                    at: chrono::Local::now(),
                    code: None,
                    mail: None,
                    app: String::new(),
                    link: None,
                },
            );
        };
        for bare in [false, true] {
            let mut b = Banc::new();
            {
                let mut d = b.s.get();
                (d.cfg.mode, d.cfg.pill_mode) = (Show::Dodge, Show::Dodge);
                (d.windows[0].top, d.windows[0].low, d.windows[0].bare) = (true, true, bare);
            }
            b.images(90, vec![]);
            // La démonstration arrive avec ses propres annonces.
            b.s.get().toast = None;
            b.shell.pieces.pill.hush();
            b.images(60, vec![]);
            assert!(b.shell.seen(Slot::Pill).bottom() <= 0.0, "cachée au repos");
            arrive(&b);
            b.images(60, vec![]);
            let r = b.shell.seen(Slot::Pill);
            assert!(r.top() >= 0.0 && r.width() > 150.0, "{bare} : {r:?}");
            assert!(b.shell.vis[Band::Main].hidden, "elle vient seule");
            // Devant un plein écran, elle attend ; il se ferme, elle se montre.
            b.shell.pieces.pill.hush();
            b.s.get().windows[0].fullscreen = true;
            arrive(&b);
            b.images(60, vec![]);
            assert!(
                b.shell.seen(Slot::Pill).bottom() <= 0.0,
                "rien par-dessus un jeu"
            );
            b.s.get().windows[0].fullscreen = false;
            b.images(60, vec![]);
            assert!(
                b.shell.seen(Slot::Pill).top() >= 0.0,
                "elle n'est pas perdue"
            );
            // Un clic la montre en entier, et elle ne revient pas ensuite.
            let m = b.shell.seen(Slot::Pill).center();
            for pressed in [true, false] {
                b.image(vec![
                    egui::Event::PointerMoved(m),
                    egui::Event::PointerButton {
                        pos: m,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            b.images(2, vec![egui::Event::PointerGone]);
            assert!(b.shell.open == Open::Hub && b.shell.pieces.hub.tab == hub::NOTIFS);
            b.shell.set_open(Open::None);
            b.images(5, vec![]);
            assert!(!b.shell.pieces.pill.alert());
        }
    }
    #[test]
    fn une_bulle_fait_venir_sa_barre() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            (d.cfg.mode, d.cfg.pill_mode) = (Show::Dodge, Show::Dodge);
            (d.windows[0].top, d.windows[0].low) = (true, true);
        }
        b.images(60, vec![]);
        assert!(b.shell.vis[Band::Main].hidden, "rien à l'écran au repos");
        b.shell.set_open(Open::Sound);
        b.images(60, vec![]);
        assert!(!b.shell.vis_of(Slot::Bubble).hidden);
        b.shell.set_open(Open::None);
        b.images(300, vec![]);
        assert!(b.shell.vis[Band::Main].hidden, "elle repart avec la bulle");
    }
    #[test]
    fn reglages_au_centre_partout() {
        let mut b = Banc::new();
        b.shell.set_open(Open::Prefs);
        let mut seen: Option<Rect> = None;
        for (style, name, _) in Style::ALL {
            b.s.get().cfg.wear(style);
            b.images(120, vec![]);
            assert!(b.shell.open == Open::Prefs);
            let (r, screen) = (b.shell.body[Slot::Bubble].rect.rect(), b.shell.width);
            assert!(
                (r.center().x - screen / 2.0).abs() < 1.0
                    && (r.center().y - b.shell.high / 2.0).abs() < 1.0,
                "{name} : {r:?}"
            );
            if let Some(o) = seen {
                assert!(
                    (o.min - r.min).length() < 1.0 && (o.max - r.max).length() < 1.0,
                    "{name} : {o:?} puis {r:?}"
                )
            }
            seen = Some(r);
        }
    }
    #[test]
    fn la_barre_reste_tant_que_la_souris_est_au_bord() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.mode = Show::Dodge;
            (d.windows[0].top, d.windows[0].low) = (true, true);
        }
        b.images(10, vec![]);
        assert!(b.shell.vis[Band::Main].hidden);
        let low = b.shell.low(Slot::Dock) as usize;
        {
            let mut d = b.s.get();
            (d.edge_hit[low], d.edge_held[low]) = (Some(String::new()), Some(String::new()));
        }
        b.images(300, vec![]);
        assert!(!b.shell.vis[Band::Main].hidden, "souris immobile au bord");
        b.s.get().edge_held[low] = None;
        b.images(300, vec![]);
        assert!(b.shell.vis[Band::Main].hidden, "souris partie");
    }
    #[test]
    fn bord_superieur_revele_toute_la_rangee() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.wear(Style::Mac);
            d.cfg.pill_mode = Show::Dodge;
            d.windows[0].top = true;
            d.edge_kwin = false;
        }
        b.images(30, vec![]);
        assert!(
            b.shell.vis[Band::Top].hidden,
            "la barre du haut s'efface en mode Auto devant une fenêtre"
        );
        // Toucher le bord supérieur tout à gauche (loin de l'encoche centrale) révèle toute la rangée supérieure.
        b.images(30, vec![egui::Event::PointerMoved(pos2(24.0, 0.5))]);
        assert!(
            !b.shell.vis[Band::Top].hidden,
            "toucher en haut à gauche révèle toute la rangée supérieure"
        );
        // Glisser vers le coin droit dans la bande supérieure maintient la rangée ouverte sans repli.
        b.images(30, vec![egui::Event::PointerMoved(pos2(1200.0, 24.0))]);
        assert!(
            !b.shell.vis[Band::Top].hidden,
            "la rangée supérieure reste ouverte pendant le passage vers les widgets de droite"
        );
    }
    /// Un cran de molette change d'un onglet, pas de deux, que le bureau compte 40 points par cran ou 50.
    #[test]
    fn un_cran_un_onglet() {
        for pas in [40.0, 50.0] {
            let mut b = Banc::new();
            b.shell.hub_at(0);
            b.images(60, vec![]);
            let r = b.shell.seen(Slot::Pill);
            for (y, want) in [(-pas, 1), (-pas, 2), (pas, 1)] {
                b.images(
                    60,
                    vec![
                        egui::Event::PointerMoved(r.min + vec2(340.0, 30.0)),
                        egui::Event::MouseWheel {
                            unit: MouseWheelUnit::Point,
                            delta: vec2(0.0, y),
                            phase: TouchPhase::Move,
                            source: MouseWheelSource::Unknown,
                            modifiers: Default::default(),
                        },
                    ],
                );
                assert_eq!(b.shell.pieces.hub.tab, want, "cran de {y}")
            }
        }
    }
    /// Tirer un fichier de la réserve le confie au bureau ; un clic ou un tremblement, non.
    #[test]
    fn emporte_un_fichier() {
        let mut b = Banc::new();
        b.s.get().store.stash = vec!["/tmp/a.txt".into()];
        b.s.get().cfg.tip_done(Tip::Hub);
        b.shell.hub_at(hub::DAY);
        b.images(60, vec![]);
        let r = b.shell.seen(Slot::Pill);
        // La bande des fichiers, juste au-dessus du minuteur.
        let at = pos2(r.left() + 100.0, r.bottom() - 16.0 - 48.0 - 24.0);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        b.images(3, vec![egui::Event::PointerMoved(at)]);
        b.images(3, vec![press(at, true)]);
        b.images(3, vec![egui::Event::PointerMoved(at + vec2(3.0, 0.0))]);
        assert!(b.s.get().drag.out.is_empty());
        b.images(3, vec![egui::Event::PointerMoved(at + vec2(0.0, 30.0))]);
        assert_eq!(b.s.get().drag.out, [std::path::PathBuf::from("/tmp/a.txt")]);
        // Épinglé, le panneau retient tout l'écran ; pas pendant qu'on emporte un fichier ailleurs.
        let bas = |b: &Banc| {
            b.shell
                .regions()
                .iter()
                .any(|r| r.contains(pos2(800.0, 700.0)))
        };
        assert!(bas(&b));
        b.s.get().drag.mine = true;
        b.images(2, vec![]);
        assert!(!bas(&b));
    }
    /// Écran partagé : le masque tombe tout seul, « Montrer quand même » ne vaut que pour ceux qui regardaient.
    #[test]
    fn masque_au_partage() {
        let s = Shared::demo();
        let mut d = s.get();
        assert!(!d.veiled());
        assert!(d.seen_by(vec!["obs".into()]) && d.veiled());
        d.unveil = true;
        assert!(!d.seen_by(vec!["obs".into()]) && !d.veiled());
        d.seen_by(vec!["obs".into(), "discord".into()]);
        assert!(d.veiled(), "un nouveau venu remet le masque");
        d.unveil = true;
        d.seen_by(vec![]);
        assert!(!d.veiled() && !d.unveil);
    }
    /// Échap ferme pour de bon : la souris restée sur l'encoche ne la rouvre pas, un vrai retour si.
    #[test]
    fn echap_ne_rouvre_pas_au_survol() {
        let mut b = Banc::new();
        b.images(40, vec![]);
        let at = b.shell.seen(Slot::Pill).center();
        let on = || vec![egui::Event::PointerMoved(at)];
        b.shell.set_open(Open::Clip);
        b.images(40, on());
        b.images(
            1,
            vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        b.images(120, on());
        assert!(b.shell.open == Open::None);
        b.images(20, vec![egui::Event::PointerMoved(pos2(800.0, 800.0))]);
        b.images(60, on());
        assert!(b.shell.open == Open::Hub);
    }
    #[test]
    fn chaque_ecran_sa_barre() {
        let mut b = Banc::new();
        b.shell.screen = "DP-1".into();
        // Une fenêtre de l'autre écran ne cache pas cette barre, une d'ici si.
        {
            let mut d = b.s.get();
            d.cfg.mode = Show::Dodge;
            (d.windows[0].top, d.windows[0].low, d.windows[0].out) = (true, true, "HDMI-1".into());
        }
        b.images(10, vec![]);
        assert!(!b.shell.vis[Band::Main].hidden);
        b.s.get().windows[0].out = "DP-1".into();
        b.images(10, vec![]);
        assert!(b.shell.vis[Band::Main].hidden);
        // On pousse contre le bord de l'autre écran, puis d'ici.
        let low = b.shell.low(Slot::Dock) as usize;
        b.s.get().edge_hit[low] = Some("HDMI-1".into());
        b.images(2, vec![]);
        assert!(b.shell.vis[Band::Main].hidden && b.s.get().edge_hit[low].is_some());
        b.s.get().edge_hit[low] = Some("DP-1".into());
        b.images(2, vec![]);
        assert!(!b.shell.vis[Band::Main].hidden);
        // Un ordre attend la barre à qui il s'adresse.
        b.shell.lead = false;
        b.s.get().cmds.push(Cmd::Search);
        b.images(2, vec![]);
        assert!(b.shell.open == Open::None && b.s.get().cmds.len() == 1);
        b.shell.lead = true;
        b.images(2, vec![]);
        assert!(b.shell.open == Open::Search && b.s.get().cmds.is_empty());
    }
    #[test]
    fn mesures_pour_la_barre_la_plus_curieuse() {
        let (ctx, s) = (Context::default(), Shared::demo());
        let mut a = Shell::new(&ctx, s.clone());
        a.id = 1;
        s.get().look(1, |l| *l = (2, true));
        s.get().look(2, |l| l.0 = 1);
        assert!(s.get().want == 2 && s.get().want_net);
        drop(a);
        assert!(
            s.get().want == 1 && !s.get().want_net,
            "un écran débranché ne compte plus"
        );
    }
    /// Le nom de l'application est en haut à gauche en deux barres : son étiquette sort du haut, elle aussi.
    #[test]
    fn etiquette_du_menu_du_bon_bord() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.wear(Style::Mac);
            d.windows[0].active = true;
        }
        b.images(60, vec![]);
        assert_eq!(
            b.shell.pieces.meters.shown.first().map(|w| w.0),
            Some(Word::Front)
        );
        let r = b.shell.seen(Slot::Meters);
        b.images(
            60,
            vec![egui::Event::PointerMoved(pos2(
                r.left() + 24.0,
                r.center().y,
            ))],
        );
        assert!(b.shell.peek.on() && !b.shell.peek.low);
    }
    /// Un titre de menu déplie le sien ; passer sur le voisin y mène sans rien refermer ; un second clic le range.
    #[test]
    fn menus_dans_la_barre() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.wear(Style::Mac);
            d.windows[0].active = true;
            d.titles = vec![(4, "Fichier".into()), (7, "Édition".into())];
            d.app_menus
                .insert("a".into(), (":1.9".into(), "/MenuBar".into()));
        }
        b.images(60, vec![]);
        let y = b.shell.seen(Slot::Meters).center().y;
        let at = |b: &Banc, n| b.shell.pieces.meters.x_of(Some(n)).unwrap() + 12.0;
        b.clic(pos2(at(&b, 4), y));
        b.images(30, vec![]);
        assert!(b.shell.open == Open::Tray && b.shell.pieces.tray.root() == Some(4));
        let left = b.shell.seen(Slot::Bubble).left();
        assert!(
            (left - (at(&b, 4) - 12.0)).abs() < 2.0,
            "sous son titre : {left}"
        );
        let next = pos2(at(&b, 7), y);
        b.images(40, vec![egui::Event::PointerMoved(next)]);
        assert!(b.shell.open == Open::Tray && b.shell.pieces.tray.root() == Some(7));
        b.clic(next);
        assert_eq!(b.shell.open, Open::None);
        // Une application sans menus : son nom ouvre ses fenêtres, juste dessous.
        (b.s.get().titles, b.s.get().app_menus) = Default::default();
        b.images(30, vec![]);
        b.clic(pos2(b.shell.pieces.meters.x_of(None).unwrap() + 12.0, y));
        b.images(40, vec![]);
        assert!(b.shell.open == Open::App && b.shell.seen(Slot::Bubble).top() < 100.0);
    }
    /// Les îlots flottants tiennent d'un seul côté, leurs panneaux avec eux, et ne réservent rien en face.
    #[test]
    fn barre_unique_d_un_bord_a_l_autre() {
        use crate::config::Edge;
        let mut b = Banc::new();
        b.s.get().cfg.wear(Style::Pro);
        for (edge, low) in [
            (Edge::Bottom, true),
            (Edge::Top, false),
            (Edge::Bottom, true),
        ] {
            b.s.get().cfg.edge = edge;
            b.images(90, vec![]);
            assert_eq!(b.shell.reserves(), (low, !low));
            for i in [Slot::Dock, Slot::Pill, Slot::Status] {
                assert_eq!(b.shell.seen(i).center().y > 450.0, low, "{i:?} {edge:?}")
            }
            b.shell.set_open(Open::Sound);
            b.images(60, vec![]);
            assert_eq!(b.shell.seen(Slot::Bubble).center().y > 450.0, low);
            b.shell.set_open(Open::None);
            // Effacée devant une fenêtre, elle revient du bord où elle vit.
            b.s.get().cfg.mode = Show::Dodge;
            (b.s.get().windows[0].top, b.s.get().windows[0].low) = (!low, low);
            b.images(90, vec![egui::Event::PointerMoved(pos2(800.0, 450.0))]);
            assert!(b.shell.vis_of(Slot::Dock).hidden && b.shell.vis_of(Slot::Pill).hidden);
            let y = if low { 899.5 } else { 0.5 };
            b.images(60, vec![egui::Event::PointerMoved(pos2(300.0, y))]);
            assert!(!b.shell.vis_of(Slot::Dock).hidden, "{edge:?}");
            b.s.get().cfg.mode = Show::Fixed;
            b.images(30, vec![egui::Event::PointerMoved(pos2(800.0, 450.0))]);
        }
    }
    /// Îlots flottants : décollés du bord, séparés, vivants sous la souris, et parfaitement immobiles ensuite.
    #[test]
    fn ilots_flottants() {
        let mut b = Banc::au_calme();
        {
            let mut d = b.s.get();
            d.cfg.wear(Style::Pro);
            d.stats.effort = Some([4, 6]);
        }
        b.images(120, vec![]);
        let at = [Slot::Dock, Slot::Pill, Slot::Status].map(|i| b.shell.seen(i));
        assert!(
            at.iter()
                .all(|r| r.bottom() < b.shell.high - 6.0 && r.left() > 6.0)
        );
        assert!(at[0].right() + 12.0 < at[1].left() && at[1].right() + 12.0 < at[2].left());
        assert!(b.shell.strips().is_empty());
        assert!(b.shell.pieces.status.x_of("effort").is_some());
        let m = b.icone("a");
        let zoom = |b: &Banc| {
            b.shell
                .pieces
                .dock
                .anim
                .values()
                .map(|a| a.zoom.x)
                .fold(0.0, f32::max)
        };
        let mut top = 0.0f32;
        b.image(vec![egui::Event::PointerMoved(m)]);
        for _ in 0..60 {
            b.image(vec![]);
            top = top.max(zoom(&b));
        }
        // Elle dépasse à peine sa taille, puis s'y pose.
        assert!((101.0..125.0).contains(&top), "{top}");
        assert!((zoom(&b) - 100.0).abs() < 3.0, "{}", zoom(&b));
        assert!(b.shell.body[Slot::Dock].breath.x > 0.9);
        b.images(120, vec![egui::Event::PointerGone]);
        assert!(zoom(&b) == 0.0 && b.shell.body[Slot::Dock].breath.x == 0.0);
        assert!(b.next > 0.5, "la barre se rendort");
    }
    /// En deux barres, l'aperçu d'un bouton du haut sort du haut, et s'efface seul quand la souris s'en va.
    #[test]
    fn apercu_du_bon_bord() {
        let mut b = Banc::new();
        b.s.get().cfg.wear(Style::Mac);
        b.images(60, vec![]);
        let top = b.shell.seen(Slot::Status).center();
        for (at, low) in [(b.icone("a"), true), (top, false), (b.icone("a"), true)] {
            b.images(60, vec![egui::Event::PointerMoved(at)]);
            assert!(
                b.shell.peek.on() && b.shell.peek.low == low,
                "aperçu en bas : {low}"
            );
        }
        b.images(60, vec![egui::Event::PointerMoved(top)]);
        b.laisse(120, vec![egui::Event::PointerGone]);
        assert!(!b.shell.peek.visible());
    }
    /// Barre rappelée par le bord : l'îlot sous la souris arrive avant les autres, et tout finit en place, au repos.
    #[test]
    fn la_barre_sort_depuis_la_souris() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.mode = Show::Dodge;
            for w in &mut d.windows {
                w.low = true
            }
        }
        b.laisse(90, vec![]);
        assert!(b.shell.vis[Band::Main].hidden);
        b.image(vec![egui::Event::PointerMoved(pos2(1590.0, 899.0))]);
        let (mut near, mut apps) = (0, 0);
        for n in 1..90 {
            b.image(vec![]);
            let top = |i: Slot| b.shell.body[i].rect.rect().bottom();
            if near == 0 && top(Slot::Status) > 20.0 {
                near = n
            }
            if apps == 0 && top(Slot::Dock) > 20.0 {
                apps = n
            }
        }
        assert!(
            near > 0 && near + 2 < apps,
            "boutons {near}, applications {apps}"
        );
        assert!(
            b.shell
                .body
                .0
                .iter()
                .all(|x| x.rect.done() && x.near.is_none())
        );
        // Endormie entre deux images, elle arrive quand même jusqu'au bout.
        b.laisse(120, vec![egui::Event::PointerMoved(pos2(800.0, 300.0))]);
        assert!(b.shell.vis[Band::Main].hidden);
        b.laisse(90, vec![egui::Event::PointerMoved(pos2(1590.0, 899.0))]);
        assert!(
            [Slot::Dock, Slot::Status]
                .iter()
                .all(|i| b.shell.body[*i].rect.done() && b.shell.body[*i].rect.rect().top() == Y)
        );
    }
    /// Souris lancée contre le bas de l'écran : le clic atteint l'icône au-dessus.
    #[test]
    fn clic_au_bord_de_l_ecran() {
        for (style, name, _) in Style::ALL {
            let mut b = Banc::new();
            b.s.get().cfg.wear(style);
            b.images(60, vec![]);
            let m = pos2(b.icone("a").x, 899.0);
            assert!(b.shell.regions().iter().any(|r| r.contains(m)));
            assert!(b.shell.item_at(m).is_some_and(|i| i.key == "a"));
            let click = |pressed| egui::Event::PointerButton {
                pos: m,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            b.images(3, vec![egui::Event::PointerMoved(m)]);
            b.images(2, vec![click(true)]);
            b.images(2, vec![click(false)]);
            assert_eq!(b.shell.open, Open::App, "{name}");
        }
    }
    /// La lumière du clic s'éteint d'elle-même, puis plus rien ne bouge.
    #[test]
    fn lumiere_puis_repos() {
        let mut b = Banc::new();
        let m = b.icone("a");
        let click = |pressed| egui::Event::PointerButton {
            pos: m,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        b.images(3, vec![egui::Event::PointerMoved(m), click(true)]);
        assert!(!b.image(vec![click(false)]).is_empty());
        b.images(200, vec![egui::Event::PointerGone]);
        for _ in 0..20 {
            assert!(b.image(vec![]).is_empty())
        }
    }
    /// Un Focus compte en minutes, sans réveil entre deux ; à la fin, une phrase dit ce qui attendait.
    #[test]
    fn focus_protege() {
        let mut b = Banc::au_calme();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        let focus = |secs| Timer {
            end: Local::now() + chrono::Duration::seconds(secs),
            total: 1500,
            focus: true,
        };
        assert_eq!(pill::left_text(&focus(1500), Local::now()), "25 min");
        assert_eq!(pill::left_text(&focus(30), Local::now()), "1 min");
        b.s.get().notifs.clear();
        b.s.get().store.timer = Some(focus(1470));
        b.images(60, vec![]);
        assert!(b.shell.v.calm && b.next > 5.0, "réveil dans {} s", b.next);
        let calm = || {
            rx.try_iter().filter_map(|a| {
                if let Action::Calm(x) = a {
                    Some(x)
                } else {
                    None
                }
            })
        };
        assert_eq!(calm().collect::<Vec<_>>(), [true]);
        for n in ["Un", "Deux"] {
            b.s.get().notifs.insert(0, avis(n, "", ""))
        }
        b.images(30, vec![]);
        assert!(!b.shell.pieces.pill.alert());
        b.s.get().store.timer = Some(focus(0));
        b.images(20, vec![]);
        assert_eq!(calm().collect::<Vec<_>>(), [false]);
        let say = b.shell.pieces.pill.trip().say().unwrap().words.clone();
        assert_eq!(say, "Focus terminé : 2 notifications");
    }
    /// Pendant une prise, l'encoche le dit ; un autre regard sur l'écran passe avant.
    #[test]
    fn prise_en_cours() {
        let mut b = Banc::au_calme();
        b.s.get().rolling = vec!["/v/prise.mkv".into()];
        b.s.get().status.seen_by = vec!["obs".into()];
        b.s.get().low = Some(4);
        b.images(5, vec![]);
        let live = |b: &Banc| b.shell.v.live().map(|l| l.1).unwrap_or_default();
        assert!(b.shell.v.calm && live(&b) == "Prise en cours");
        assert_eq!(b.shell.v.alert, Some((pill::DISK, 4.0)));
        b.s.get().status.seen_by.push("discord".into());
        b.images(5, vec![]);
        assert!(live(&b).starts_with("Écran partagé"));
        b.s.get().rolling.clear();
        b.images(5, vec![]);
        assert!(!b.shell.v.calm && b.shell.v.alert.is_none());
    }
    #[test]
    fn micro_et_camera_dans_la_pilule() {
        let mut b = Banc::new();
        let w = |b: &Banc| b.shell.body[Slot::Pill].rect.rect().width();
        let rest = w(&b);
        b.s.get().status.mic_by = vec!["Discord".into()];
        b.images(60, vec![]);
        let heard = w(&b);
        assert!(heard > rest + 60.0);
        b.s.get().status.mic_muted = true;
        b.images(90, vec![]);
        // Coupé, il reste là pour être rouvert, et aucun message ne passe par-dessus.
        assert!(!b.shell.pieces.pill.alert() && w(&b) > rest + 60.0);
        let muted = w(&b);
        b.s.get().status.cam_by = vec!["pipewire".into()];
        b.images(60, vec![]);
        assert!(
            (w(&b) - muted - 42.0).abs() < 1.0,
            "la caméra se réduit à son icône à côté du micro"
        );
        b.s.get().status.mic_by.clear();
        b.images(60, vec![]);
        assert!(w(&b) > rest + 60.0, "seule, elle se dit en mots");
    }
    /// Monter un son coupé le rétablit, d'où qu'on le règle ; le baisser le laisse coupé.
    #[test]
    fn monter_un_son_coupe_le_retablit() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        {
            let mut d = b.s.get();
            (d.status.muted, d.status.vol) = (true, 0.4);
        }
        b.images(30, vec![]);
        let at = b.shell.body[Slot::Pill].rect.rect().center();
        let roll = |b: &mut Banc, y: f32| {
            let e = egui::Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, y),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: MouseWheelSource::Unknown,
            };
            b.images(1, vec![egui::Event::PointerMoved(at), e]);
            b.images(20, vec![egui::Event::PointerMoved(at)]);
            let mutes = rx.try_iter().filter(|a| matches!(a, Action::Mute)).count();
            (mutes, b.s.get().status.muted)
        };
        assert_eq!(roll(&mut b, -40.0), (0, true));
        assert_eq!(roll(&mut b, 80.0), (1, false));
    }
    /// Un clic sur le micro le coupe, un second le rouvre. Rien ne s'ouvre et rien ne bouge sous la souris.
    #[test]
    fn micro_sous_le_doigt() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        b.s.get().status.mic_by = vec!["Discord".into()];
        b.images(60, vec![]);
        let r = b.shell.seen(Slot::Pill);
        let find = |b: &mut Banc| {
            let mut x = r.left() + 6.0;
            while x < r.right() {
                b.images(2, vec![egui::Event::PointerMoved(pos2(x, r.center().y))]);
                b.shell.hover_since = None; // la recherche ne s'attarde nulle part
                if b.shell.pieces.pill.on_mic() {
                    return Some(pos2(x + 20.0, r.center().y));
                }
                x += 6.0
            }
            None
        };
        let m = find(&mut b).expect("le micro se vise");
        for off in [true, false] {
            b.clic(m);
            assert_eq!(
                b.s.get().status.mic_muted,
                !off,
                "le système n'a rien confirmé"
            );
            b.s.get().status.mic_muted = off;
            assert_eq!(
                rx.try_iter()
                    .filter(|a| matches!(a, Action::MicMute))
                    .count(),
                1
            );
            assert_eq!(b.shell.open, Open::None);
            b.images(20, vec![]);
            assert!(b.shell.pieces.pill.on_mic(), "toujours sous la souris");
        }
    }
    /// Alt et un chiffre collent la ligne du même numéro. Alt Gr, lui, écrit : il ne choisit rien.
    #[test]
    fn copie_par_son_chiffre() {
        let essai = |key: Key, modifiers: Modifiers| {
            let mut b = Banc::new();
            let (tx, rx) = std::sync::mpsc::channel();
            *b.s.tx.lock().unwrap() = Some(tx);
            b.s.get().clips = (1..=12)
                .map(|n| ClipEntry::from(format!("n{n}").as_str()))
                .collect();
            b.shell.set_open(Open::Clip);
            b.images(30, vec![]);
            b.images(
                4,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
            );
            rx.try_iter().find_map(|a| match a {
                Action::Copy(t) | Action::Paste(ClipEntry::Text(t), _) => Some(t),
                _ => None,
            })
        };
        assert_eq!(essai(Key::Num3, Modifiers::ALT).as_deref(), Some("n3"));
        assert_eq!(essai(Key::Num9, Modifiers::ALT).as_deref(), Some("n9"));
        for m in [Modifiers::NONE, Modifiers::ALT | Modifiers::CTRL] {
            assert_eq!(essai(Key::Num3, m), None, "{m:?}")
        }
    }
    /// « Ouvrir » sur une adresse seule, au clavier. Sur un autre texte, la touche ne fait rien.
    #[test]
    fn copie_qui_s_ouvre() {
        for (text, want) in [
            ("https://a.fr/x ", Some("https://a.fr/x")),
            ("voir https://a.fr", None),
        ] {
            let mut b = Banc::new();
            let (tx, rx) = std::sync::mpsc::channel();
            *b.s.tx.lock().unwrap() = Some(tx);
            b.s.get().clips = [ClipEntry::from(text)].into();
            b.shell.set_open(Open::Clip);
            b.images(30, vec![]);
            b.images(
                2,
                vec![egui::Event::Key {
                    key: Key::O,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                }],
            );
            let got = rx.try_iter().find_map(|a| match a {
                Action::Url(u) => Some(u),
                _ => None,
            });
            assert_eq!(got.as_deref(), want);
            assert_eq!(b.shell.open == Open::None, want.is_some());
        }
    }
    /// Tirer une copie emporte son fichier. Une main qui tremble de cinq points colle comme avant.
    #[test]
    fn copie_a_tirer() {
        for (far, out) in [(5.0, false), (30.0, true)] {
            let mut b = Banc::new();
            let (tx, rx) = std::sync::mpsc::channel();
            *b.s.tx.lock().unwrap() = Some(tx);
            let f = std::path::PathBuf::from("/tmp/a.pdf");
            b.s.get().clips = [ClipEntry::Files(vec![f.clone()])].into();
            b.shell.set_open(Open::Clip);
            b.images(60, vec![]);
            let r = b.shell.seen(Slot::Pill);
            let m = pos2(r.center().x, r.top() + 76.0);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            b.images(3, vec![egui::Event::PointerMoved(m)]);
            b.images(2, vec![button(m, true)]);
            let to = m + vec2(far, 0.0);
            b.images(3, vec![egui::Event::PointerMoved(to)]);
            let took = std::mem::take(&mut b.s.get().drag.out);
            assert_eq!(took, if out { vec![f] } else { vec![] }, "{far}");
            b.images(4, vec![button(to, false)]);
            let clicked = rx
                .try_iter()
                .any(|a| matches!(a, Action::CopyFiles(_) | Action::Paste(..)));
            assert_eq!(clicked, !out, "{far}");
        }
    }
    #[test]
    fn jeu_steam_sous_son_lanceur() {
        let a = crate::sys::parse_desktop("Wuthering Waves", "[Desktop Entry]\nType=Application\nName=Wuthering Waves\nExec=steam steam://rungameid/3513350\nIcon=steam_icon_3513350\n", "fr").unwrap();
        let v = [a];
        assert!(find_app(&v, "steam_app_3513350").is_some());
        for w in [
            "steam_app_351335",
            "steam_app_0",
            "steam_app_default",
            "steam_app_",
        ] {
            assert!(find_app(&v, w).is_none(), "{w}")
        }
    }
    #[test]
    fn apercu_ferme_avec_son_application() {
        let mut b = Banc::new();
        b.survole("b");
        assert!(b.shell.peek.on());
        // La souris est passée sur l'aperçu, d'où l'on ferme la fenêtre.
        let c = b.shell.on(b.shell.peek.area().unwrap(), true).center();
        b.images(20, vec![egui::Event::PointerMoved(c)]);
        assert!(b.shell.peek.on());
        b.s.get().windows.retain(|w| w.id != "b");
        b.images(30, vec![]);
        assert!(!b.shell.peek.visible());
    }
    /// Encoche vivante dégorgée : au repos, l'encoche est discrète ; les statuts permanents (Wi-Fi, Bluetooth, Son,
    /// Batterie, Heure) vivent indépendamment à droite et ouvrent chacun leur mini-panneau dédié.
    #[test]
    fn encoche_vivante_et_statuts_a_droite() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.wear(Style::Mac);
            d.cfg.welcomed = true;
            d.status = Status {
                vol: 0.6,
                wifi: Some(true),
                net_name: "Maison".into(),
                bt: Some(true),
                battery: Some((0.75, false)),
                ..Default::default()
            };
        }
        // Laisse passer le flash initial de changement de volume/statut, puis vérifie le repos.
        b.shell.pieces.pill = Default::default();
        b.images(60, vec![]);
        assert!(b.shell.v.cfg.clock_in_status());
        // Au repos, l'encoche est minimaliste (72 px), sans heure ni contrôles permanents.
        let rest_w = b.shell.body[Slot::Pill].rect.rect().width();
        assert!(rest_w <= 73.0, "encoche au repos : {rest_w}");
        // Chaque statut permanent est présent à droite avec sa position propre.
        for key in ["reseau", "bluetooth", "batterie", "son", "heure"] {
            assert!(
                b.shell.pieces.status.x_of(key).is_some(),
                "statut manquant à droite : {key}"
            );
        }
        // Une activité vivante (minuteur, musique) fait grandir l'encoche ; à son arrêt, elle redevient calme.
        b.s.get().store.timer = Some(Timer {
            end: Local::now() + chrono::Duration::minutes(5),
            total: 300,
            focus: false,
        });
        b.images(60, vec![]);
        assert!(b.shell.body[Slot::Pill].rect.rect().width() > rest_w + 10.0);
        b.s.get().media = Some(Media {
            player: "spotify".into(),
            track_id: String::new(),
            title: "Clair de Lune".into(),
            artist: "Debussy".into(),
            playing: true,
            len: 300.0,
            ..Default::default()
        });
        b.images(60, vec![]);
        assert!(b.shell.body[Slot::Pill].rect.rect().width() > rest_w + 60.0);
        {
            let mut d = b.s.get();
            d.store.timer = None;
            d.media = None;
        }
        b.images(60, vec![]);
        assert!((b.shell.body[Slot::Pill].rect.rect().width() - rest_w).abs() < 1.0);
        // Chaque mini-panneau dédié s'ouvre et s'ancre sans erreur.
        for o in [Open::Net, Open::Bluetooth, Open::Sound] {
            b.shell.set_open(o);
            b.images(40, vec![]);
            assert_eq!(b.shell.open, o);
        }
    }
    /// L'assistant des agendas reste là pendant qu'on est sur le site, prend ce qu'on copie, et se referme proprement.
    #[test]
    fn relier_un_agenda() {
        let mut b = Banc::new();
        b.s.get().feeds.clear();
        b.shell
            .obey(Ask::Link(link::Way::Read(crate::agendas::Guide::Google)));
        b.images(60, vec![]);
        assert!(b.s.get().link.want.is_some());
        // On passe au navigateur : une autre fenêtre devient active, et l'on y clique.
        for w in &mut b.s.get().windows {
            w.active = w.id == "b"
        }
        b.images(10, vec![]);
        assert_eq!(b.shell.open, Open::Link);
        let url = "https://calendar.google.com/calendar/ical/a%40b/private-0/basic.ics";
        b.s.copied(ClipEntry::Text(url.into()));
        for _ in 0..200 {
            if !b.s.get().link.busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10))
        }
        b.images(40, vec![]);
        assert!(b.s.get().link.done.is_some() && b.s.get().feeds.len() == 1);
        assert_eq!(b.shell.open, Open::Link);
        // Fermé : plus rien n'est attendu, et une copie redevient une copie.
        b.shell.obey(Ask::Link(link::Way::Other));
        b.images(10, vec![]);
        let esc = |pressed| egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for left in [Open::Link, Open::None] {
            b.images(4, vec![esc(true)]);
            b.images(4, vec![esc(false)]);
            assert_eq!(b.shell.open, left);
            assert!(b.s.get().link.want.is_none());
        }
    }
    /// Lâché sur l'encoche, un agenda s'ajoute d'un clic ; lâché sur l'assistant, sans même un clic.
    #[test]
    fn deposer_un_agenda() {
        let mut b = Banc::new();
        b.s.get().feeds.clear();
        let f = std::env::temp_dir().join(format!("lucarne-dépôt-{}.ics", std::process::id()));
        std::fs::write(
            &f,
            "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Club\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();
        let until = |b: &mut Banc, ok: &dyn Fn(&Data) -> bool| {
            for _ in 0..200 {
                b.images(2, vec![]);
                if ok(&b.s.get()) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            panic!("rien ne vient")
        };
        b.s.get().drag.land(vec![f.clone()], None);
        until(&mut b, &|d| d.shelf.dates);
        assert_eq!(b.shell.open, Open::Shelf);
        assert_eq!(b.s.get().shelf.jobs(), [crate::shelf::Job::Agenda]);
        crate::shelf::start(&b.s, crate::shelf::Job::Agenda);
        until(&mut b, &|d| d.shelf.out.is_some());
        assert!(
            matches!(&b.s.get().shelf.out, Some(crate::shelf::Out::Done(s)) if s.contains("Club"))
        );
        assert_eq!(b.s.get().feeds.len(), 1);
        b.s.get().feeds.clear();
        b.shell.obey(Ask::Link(link::Way::Pick));
        b.images(40, vec![]);
        b.s.get().drag.land(vec![f.clone()], None);
        until(&mut b, &|d| d.link.done.is_some());
        assert!(b.shell.open == Open::Link && b.s.get().feeds.len() == 1);
        let _ = std::fs::remove_file(f);
    }
    /// Un rendez-vous en ligne ne part qu'après une question ; un agenda en lecture seule dit pourquoi il refuse.
    #[test]
    fn supprimer_en_ligne() {
        let mut b = Banc::new();
        let day = Local::now().date_naive();
        let e = |t: &str, locked| Event {
            title: t.into(),
            at: hours::at(day, 12.0),
            hue: Some(250),
            locked,
            href: "https://exemple.org/1.ics".into(),
            ..Default::default()
        };
        for (e, gone) in [(e("Dentiste", false), true), (e("Férié", true), false)] {
            crate::agendas::erase(&b.s, &e, false);
            assert_eq!(!std::mem::take(&mut b.s.get().store.gone).is_empty(), gone);
            b.s.get().toast = None;
            b.s.get().agenda = Arc::new(vec![e]);
            b.shell.day(day);
            b.images(60, vec![]);
            let r = b.shell.body[Slot::Pill].rect.rect();
            // La corbeille, ou le cadenas, au bout de la première ligne.
            let at = pos2(
                r.right() - 16.0 - 4.0 - 14.0,
                r.top() + 60.0 + hours::tall(1.0) + 12.0 + 34.0 + 14.0,
            );
            b.clic(at);
            b.images(20, vec![]);
            // Il s'efface tout de suite, et le message propose de le remettre ; en lecture seule, la ligne s'explique.
            assert_eq!(b.s.get().store.gone.len(), gone as usize);
            assert_eq!(b.s.undo(), gone);
            assert!(b.s.get().store.gone.is_empty() && b.s.get().agenda.len() == 1);
            // Une question posée se referme avant le mois.
            b.shell.pieces.hub.back();
            assert_eq!(b.shell.pieces.hub.month.is_some(), !gone);
            b.s.get().toast = None;
            b.shell.set_open(Open::None);
            b.images(60, vec![]);
        }
    }
    /// « Toujours visible » ne s'efface que devant un plein écran (jeu ou vidéo).
    #[test]
    fn toujours_visible_sauf_plein_ecran() {
        let mut b = Banc::new();
        b.s.get().cfg.wear(Style::Pro);
        assert_eq!(b.s.get().cfg.mode, Show::Fixed);
        // Une fenêtre normale qui touche les bords ne cache pas la barre par défaut.
        b.s.get().windows = vec![Win {
            id: "1".into(),
            title: "Navigateur".into(),
            top: true,
            low: true,
            fullscreen: false,
            ..Default::default()
        }];
        b.images(30, vec![]);
        assert!(!b.shell.vis_of(Slot::Dock).hidden && !b.shell.vis_of(Slot::Pill).hidden);
        assert!(b.shell.reserves().0);
        // En plein écran, la barre et l'encoche s'effacent et rendent toute la place.
        b.s.get().windows[0].fullscreen = true;
        b.images(30, vec![]);
        assert!(b.shell.vis_of(Slot::Dock).hidden && b.shell.vis_of(Slot::Pill).hidden);
        assert_eq!(b.shell.reserves(), (false, false));
    }
    /// Toujours là ou effacée : la place réservée en bas et en haut suit dès l'image du réglage, dans tous les sens.
    #[test]
    fn place_reservee_suit_le_reglage() {
        let mut b = Banc::new();
        b.s.get().cfg.wear(Style::Mac);
        b.images(30, vec![]);
        assert_eq!(b.shell.reserves(), (true, true));
        let all = [Show::Fixed, Show::Dodge];
        for low in all {
            for top in all {
                {
                    let mut d = b.s.get();
                    (d.cfg.mode, d.cfg.pill_mode) = (low, top);
                }
                b.images(1, vec![]);
                assert_eq!(
                    b.shell.reserves(),
                    (low == Show::Fixed, top == Show::Fixed),
                    "{low:?} {top:?}"
                );
                b.s.get().windows[0].fullscreen = true;
                b.images(1, vec![]);
                assert_eq!(b.shell.reserves(), (false, false));
                b.s.get().windows[0].fullscreen = false;
                b.images(1, vec![]);
            }
        }
        // Tout cacher rend aussi la place.
        {
            let mut d = b.s.get();
            (d.cfg.mode, d.cfg.pill_mode, d.zen) = (Show::Fixed, Show::Fixed, true);
        }
        b.images(1, vec![]);
        assert_eq!(b.shell.reserves(), (false, false));
    }
    /// Huit fenêtres sur un petit écran : le menu de l'application tient dedans et défile, au lieu de cacher ses boutons.
    #[test]
    fn menu_d_application_sur_petit_ecran() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            let w = d.windows[0].clone();
            d.windows = (0..8)
                .map(|i| Win {
                    id: format!("f{i}"),
                    ..w.clone()
                })
                .collect();
        }
        b.images(20, vec![]);
        let key = b.shell.v.dock().into_iter().find(|i| i.wins.len() == 8);
        let key = key.unwrap().key;
        let high = |b: &mut Banc, h: f32| {
            b.size.y = h;
            b.shell.set_open(Open::None);
            b.images(40, vec![]);
            b.shell.obey(Ask::App(key.clone()));
            b.images(60, vec![]);
            let r = b.shell.seen(Slot::Dock).union(b.shell.seen(Slot::Bubble));
            assert!(r.top() >= 0.0 && r.bottom() <= h, "{r:?} dans {h}");
            r.height()
        };
        let (tall, small) = (high(&mut b, 900.0), high(&mut b, 420.0));
        assert!(small > 200.0 && small < tall - 60.0, "{small} {tall}");
    }
    /// Menu clic droit (BarMenu) et entrées riches (images/fichiers) du presse-papiers.
    #[test]
    fn menu_clic_droit_et_presse_papiers_riche() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
        b.shell.obey(Ask::BarMenu(Slot::Pill));
        b.images(20, vec![]);
        assert_eq!(b.shell.open, Open::BarMenu);
        let img = ClipEntry::Image {
            path: std::path::PathBuf::from("/tmp/capture.png"),
            w: 1920,
            h: 1080,
        };
        let files = ClipEntry::Files(vec![std::path::PathBuf::from("/tmp/photo.webp")]);
        assert!(img.thumb_path().is_some() && files.thumb_path().is_some());
        b.s.get().clips = [img, files, ClipEntry::from("#3b82f6")].into();
        b.shell.set_open(Open::Clip);
        b.images(20, vec![]);
        assert_eq!(b.shell.pieces.clip.copies("webp", &b.s).len(), 1);
        assert_eq!(b.shell.pieces.clip.copies("1920", &b.s).len(), 1);
    }
    /// Un rendez-vous avec visio propose « Rejoindre » de -5 à +10 min (y compris en Focus), et le garde dans la Journée.
    #[test]
    fn rejoindre_une_visio() {
        let mut b = Banc::au_calme();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        let now = Local::now();
        b.shell.clock_override = Some(now);
        let url = "https://meet.google.com/abc-defg-hij?pwd=SecretMotDePasse";
        let set_ev = |b: &mut Banc, mins: i64, join: Option<&str>| {
            b.s.get().agenda = Arc::new(vec![Event {
                title: "Point".into(),
                at: now + chrono::Duration::minutes(mins),
                end: Some(now + chrono::Duration::minutes(mins + 45)),
                hue: Some(250),
                join: join.map(str::to_owned),
                ..Default::default()
            }]);
            b.images(40, vec![]);
        };
        let urls = || {
            rx.try_iter()
                .filter_map(|a| match a {
                    Action::Url(u) => Some(u),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let has_text = |b: &Banc, needle: &str| b.texts.iter().any(|t| t.0.contains(needle));
        let find_cell = |b: &mut Banc| {
            let r = b.shell.seen(Slot::Pill);
            let mut x = r.left() + 6.0;
            while x < r.right() {
                b.images(2, vec![egui::Event::PointerMoved(pos2(x, r.center().y))]);
                b.shell.hover_since = None;
                if b.shell.pieces.pill.on_soon() {
                    return Some(pos2(x + 12.0, r.center().y));
                }
                x += 6.0;
            }
            None
        };

        // 15 min avant : l'heure s'affiche, pas « Rejoindre » ; un clic ouvre la Journée.
        set_ev(&mut b, 15, Some(url));
        assert!(!has_text(&b, "Rejoindre") && !has_text(&b, "SecretMotDePasse"));
        let p = find_cell(&mut b).unwrap();
        b.clic(p);
        b.images(5, vec![]);
        assert!(urls().is_empty() && b.shell.open == Open::Hub);
        b.shell.set_open(Open::None);
        b.images(40, vec![]);

        // 4 min avant : « Rejoindre » apparaît avec le décompte, le survol n'ouvre pas la Journée, un clic ouvre le lien.
        set_ev(&mut b, 4, Some(url));
        assert!(
            has_text(&b, "Rejoindre")
                && has_text(&b, "dans 4 min")
                && !has_text(&b, "SecretMotDePasse")
        );
        // Avec la musique, l'encoche se serre : « Rejoindre » reste entier dans le verre, ou le rendez-vous s'efface.
        b.s.get().media = Some(Media {
            title: "Un titre assez long pour remplir l'encoche".into(),
            artist: "Artiste".into(),
            playing: true,
            ..Default::default()
        });
        b.images(40, vec![]);
        let pill = b.shell.seen(Slot::Pill);
        if let Some(at) = b.texts.iter().find(|t| t.0 == "Rejoindre").map(|t| t.1) {
            assert!(
                pill.expand(1.0).contains(at),
                "« Rejoindre » n'est pas rogné : {at:?} hors de {pill:?}"
            );
        }
        b.s.get().media = None;
        b.images(20, vec![]);
        let p = find_cell(&mut b).unwrap();
        b.images(30, vec![egui::Event::PointerMoved(p)]);
        assert_eq!(b.shell.open, Open::None);
        b.clic(p);
        assert_eq!(urls(), [url]);
        assert_eq!(b.shell.open, Open::None);

        // Sortie du pointeur : le compartiment visé est oublié.
        b.images(2, vec![egui::Event::PointerGone]);
        assert!(!b.shell.pieces.pill.on_soon());

        // Relâchement + sortie du pointeur dans la même image : le clic ne perd pas le compartiment.
        b.images(4, vec![egui::Event::PointerMoved(p)]);
        b.images(
            2,
            vec![egui::Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        b.images(
            2,
            vec![
                egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::PointerGone,
            ],
        );
        assert_eq!(urls(), [url]);
        assert_eq!(b.shell.open, Open::None);

        // Pendant un Focus (`calm`) : « Rejoindre » reste affiché et ouvre le lien.
        b.s.get().store.timer = Some(Timer {
            end: now + chrono::Duration::minutes(20),
            total: 1200,
            focus: true,
        });
        b.images(20, vec![]);
        assert!(b.shell.v.calm && has_text(&b, "Rejoindre"));
        let p = find_cell(&mut b).unwrap();
        b.images(30, vec![egui::Event::PointerMoved(p)]);
        assert_eq!(b.shell.open, Open::None);
        b.clic(p);
        assert_eq!(urls(), [url]);
        assert_eq!(b.shell.open, Open::None);
        b.s.get().store.timer = None;
        b.images(40, vec![]);

        // En mode Mac (encoche soudée avec marge haute au-dessus de la bande) : le survol et le clic restent sur « Rejoindre ».
        b.s.get().cfg.style = Style::Mac;
        b.images(40, vec![]);
        let r = b.shell.seen(Slot::Pill);
        let p = find_cell(&mut b).unwrap();
        let top = pos2(p.x, r.top() + 2.0);
        b.images(30, vec![egui::Event::PointerMoved(top)]);
        assert!(b.shell.notched() && b.shell.pieces.pill.on_soon());
        assert_eq!(b.shell.open, Open::None);
        b.clic(top);
        assert_eq!(urls(), [url]);
        assert_eq!(b.shell.open, Open::None);
        b.s.get().cfg.style = Style::Lucarne;
        b.images(40, vec![egui::Event::PointerGone]);

        // 8 min après le début : encore « Rejoindre » ; 11 min après : parti de l'encoche.
        set_ev(&mut b, -8, Some(url));
        assert!(has_text(&b, "Rejoindre"));
        set_ev(&mut b, -11, Some(url));
        assert!(b.shell.v.soon(now).is_none() && !has_text(&b, "Rejoindre"));

        // Sans lien : rien ne change (parti après 5 min).
        set_ev(&mut b, 4, None);
        assert!(!has_text(&b, "Rejoindre"));
        set_ev(&mut b, -8, None);
        assert!(b.shell.v.soon(now).is_none());

        // Dans la Journée ce jour-là : « Rejoindre » reste présent et cliquable même 25 min après le début.
        set_ev(&mut b, -25, Some(url));
        b.shell.day(now.date_naive());
        b.images(60, vec![]);
        assert!(!has_text(&b, "SecretMotDePasse"));
        let at = b
            .texts
            .iter()
            .find(|t| t.0 == "Rejoindre")
            .map(|t| t.1)
            .expect("Rejoindre dans la Journée");
        b.clic(at);
        assert_eq!(urls(), [url]);
    }
    /// « Épingler » se montre sur l'annonce d'une capture, dans l'étagère et sur une image du presse-papiers.
    #[test]
    fn epingler_aux_entrees() {
        let mut b = Banc::au_calme();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
        let img = std::path::PathBuf::from("/tmp/lucarne-capture-test.png");
        let pinned = || {
            rx.try_iter()
                .filter_map(|a| match a {
                    Action::Pin(p) => Some(p),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        // 1. Annonce d'une capture dans la pilule.
        b.s.get().got = Some(Arc::new(crate::grab::Got::sample(&[
            "/tmp/lucarne-capture-test.png",
        ])));
        b.images(20, vec![]);
        let at = b
            .texts
            .iter()
            .find(|t| t.0 == "Épingler")
            .map(|t| t.1)
            .expect("Épingler dans l'annonce");
        b.clic(at);
        assert_eq!(pinned().as_slice(), std::slice::from_ref(&img));
        assert!(b.s.get().pin_from.is_some(), "l'image naît du bouton");
        b.s.get().pin_from = None;

        // Capture pendant Krita : Épingler passe devant, Retoucher reste à côté.
        let shot_path = std::path::PathBuf::from("/tmp/Screenshot_lucarne.png");
        let mut shot = crate::grab::Got::sample(&["/tmp/Screenshot_lucarne.png"]);
        shot.n = 2;
        shot.pin = true;
        b.s.get().got = Some(Arc::new(shot));
        b.images(20, vec![]);
        assert!(
            b.texts.iter().any(|t| t.0 == "Épingler") && b.texts.iter().any(|t| t.0 == "Retoucher"),
            "Épingler devant, Retoucher à côté"
        );
        let at = b
            .texts
            .iter()
            .find(|t| t.0 == "Épingler")
            .map(|t| t.1)
            .expect("Épingler en premier");
        b.clic(at);
        assert_eq!(pinned().as_slice(), std::slice::from_ref(&shot_path));
        b.s.get().pin_from = None;

        // 2. Étagère de l'encoche.
        crate::shelf::put(&b.s, &mut b.s.get(), vec![img.clone()], None);
        b.shell.set_open(Open::Shelf);
        b.images(40, vec![]);
        let at = b
            .texts
            .iter()
            .find(|t| t.0 == "Épingler")
            .map(|t| t.1)
            .expect("Épingler dans l'étagère");
        b.clic(at);
        assert_eq!(pinned().as_slice(), std::slice::from_ref(&img));
        assert!(
            b.s.get().pin_from.is_some(),
            "l'image naît du bouton Épingler"
        );
        b.s.get().pin_from = None;

        // 3. Presse-papiers (Open::Clip) au survol d'une image copiée.
        b.s.get().clips = [ClipEntry::Image {
            path: img.clone(),
            w: 400,
            h: 300,
        }]
        .into();
        b.shell.set_open(Open::Clip);
        b.images(40, vec![]);
        let row_pos = b
            .texts
            .iter()
            .find(|t| t.0 == "Image copiée")
            .map(|t| t.1)
            .unwrap();
        b.images(10, vec![egui::Event::PointerMoved(row_pos)]);
        let at = b
            .texts
            .iter()
            .find(|t| t.0 == "Épingler")
            .map(|t| t.1)
            .expect("Épingler dans le presse-papiers");
        b.clic(at);
        assert_eq!(pinned().as_slice(), std::slice::from_ref(&img));
        assert!(b.s.get().pin_from.is_some(), "l'image naît du bouton");
        b.s.get().pin_from = None;

        // 4. Recherche (Open::Search) sur une image copiée, au clavier.
        b.shell.set_open(Open::Search);
        b.images(30, vec![]);
        b.shell.pieces.search.fill("400".into());
        b.images(10, vec![]);
        assert!(
            b.texts.iter().any(|t| t.0 == "Épingler"),
            "Épingler dans la recherche"
        );
        let enter = |pressed| egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        b.images(4, vec![enter(true)]);
        b.images(4, vec![enter(false)]);
        assert_eq!(pinned().as_slice(), std::slice::from_ref(&img));
        assert!(
            b.s.get().pin_from.is_some(),
            "Entrée fait naître l'image de la ligne, sans la souris"
        );
    }
}
