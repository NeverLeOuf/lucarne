//! La barre : des îlots, une pilule au centre, et des panneaux qui naissent des îlots.
// La barre : ses pièces, leur place, ce qu'elles voient.
mod extras;
mod piece;
mod place;
mod tips;
mod view;
// Les îlots.
mod dock;
mod meters;
mod pill;
mod status;
// Les panneaux.
mod agents;
mod ai_panel;
mod app;
mod arrange;
mod bar_menu;
mod bluetooth;
mod calendar;
mod clip;
mod desks;
pub(crate) mod guide;
mod headset;
mod hours;
mod hub;
mod launcher;
mod link;
mod monitor;
mod music;
mod net;
mod note;
mod phone;
mod picker;
mod power;
mod prefs;
mod quick;
mod rdv;
mod screen;
pub(crate) mod search;
mod setup;
mod shelf;
mod sound;
mod studio;
mod switch;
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
pub(crate) use extras::EAR;
use extras::notch;
pub use piece::Open;
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};
use {
    picker::Picker,
    piece::{Anchor, Ask, Cx, Island, Look, Panel, Pieces, Scene, pressed, title},
    sound::Outs,
};

pub const HEIGHT: f32 = 720.0;
pub const BAR: f32 = 48.0;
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

/// Ce que montre l'îlot de gauche : le nom de l'application au premier plan, un widget modulaire, ou une mesure.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Word {
    Front,
    Studio(Module),
    Meter(Meter),
}

/// Instantané de l'état partagé, pris une fois par image.
#[derive(Default)]
pub(crate) struct View {
    veil: bool, // l'écran est partagé : ce qui est privé se cache
    cfg: Config,
    st: Status,
    desktop: bool,
    blur: bool,
    windows: Vec<Win>,
    tray: Vec<Tray>,
    menu: Option<(String, Vec<MenuItem>)>,
    badges: std::collections::HashMap<String, Badge>,
    desks: Vec<(String, String, bool)>,
    streams: Vec<Stream>,
    outputs: Vec<(String, String, bool)>,
    headsets: Option<Arc<Vec<crate::headset::Headset>>>,
    heard: Option<Media>, // tel que reçu ; `media` en est la version lisible
    media: Option<Media>,
    media_pos: (f64, Option<Instant>),
    lyric: Option<(String, f64)>,
    lyrics: Arc<Vec<(f64, String)>>,
    lyric_state: u8,
    notifs: Vec<Notif>,
    notif_seq: u64,
    vault: Arc<crate::vault::Vault>,
    mail: Arc<crate::mail::MailState>,
    wanted: crate::vault::Wanted, // le code que la fenêtre active demande
    asked: String,                // son titre, tel qu'il a été jugé
    caught: Option<(String, Instant)>, // un lien pour le coffre vient d'être copié : son site, et quand
    weather: Option<Weather>,
    weather_err: Option<String>,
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
    mcp: Arc<crate::mcp::Mcp>,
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
    ram: Vec<f32>,
    down: Vec<f32>,
    up: Vec<f32>,
    gpu: Option<f32>,
    uptime: u64,
    day: Arc<crate::screen::Day>,
    alert: Option<(&'static str, f32)>,
    front: String, // dernière fenêtre active
}

pub struct Shell {
    pub(crate) s: S,
    worn: crate::fonts::Worn,
    seen: Open, // le panneau de l'image d'avant
    img: Images,
    pub(crate) t: Theme,
    from: Theme,
    to: Theme,
    fade: f32,
    pub(crate) v: View,
    pub open: Open,
    body: Slots<Body>,
    first: bool,
    hover_since: Option<f64>,
    visited: bool, // la souris est venue dans le panneau : la voir repartir peut le fermer
    shut: bool, // panneau fermé sous la souris : elle doit s'éloigner avant de le rouvrir au survol
    leave_since: Option<f64>,
    pieces: Pieces,
    typing: bool, // un champ de l'encoche a le clavier
    high: f32,    // hauteur de l'écran
    clock: DateTime<Local>,
    #[cfg(test)]
    clock_override: Option<DateTime<Local>>,
    pub super_held: bool,
    /// Plusieurs barres : laquelle, sur quel écran, et si les ordres sont pour elle.
    pub id: usize,
    pub screen: String,
    pub lead: bool,
    held_until: f64,
    active: Option<String>,
    focus_seen: bool,
    pub quit: bool,
    /// La barre est appelée par le curseur alors qu'une fenêtre la recouvre.
    vis: Bands,
    lid: f32,  // place prise au-dessus du contenu par un message, barre en bas
    brim: f32, // bas du verre à cet instant : les pieds de panneau s'y tiennent
    veil: f32, // rien de la ligne d'onglets ne se montre à gauche d'ici
    left: Option<(Open, f64)>, // panneau quitté pour un autre, et quand
    peek: extras::Peek,
    tips: tips::Tips,
    now: f64,
    back: Open,       // panneau qui offre un retour
    trail: Vec<Open>, // par où il est passé : l'encoche, le guide
    tour: f64, // essai en cours depuis le guide : l'encoche propose d'y revenir jusqu'à cet instant
    trying: bool,
    squeezed: Vec<String>,
    wave: (f64, Vec2), // début de l'arrivée des cartes, et d'où elles viennent
    width: f32,
    want: u8,
    glass: crate::glass::Glass,
    pub full: Option<Rect>, // l'écran entier, quand la fenêtre n'en couvre qu'une bande
    pub panes: Vec<(Rect, f32)>, // verres de cette image : le compositeur floute derrière
    by_key: bool,           // panneau central ouvert au clavier : il attend la souris ou Échap
    beat: pill::Beat,       // les barres de musique, à la hauteur où on les voit
    heard: bool,            // elles se montrent : le son est écouté
    was: (Open, usize),     // panneau et onglet de l'image précédente
    fallen: Open,           // panneau tombé sur une erreur : il se referme sans être redessiné
    edit_widgets: bool,     // mode réorganisation directe des widgets sur la barre
    drag_widget: Option<(Module, Pos2)>, // widget en cours de glissement direct sur la barre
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
        let mut worn = crate::fonts::Worn::default();
        worn.follow(ctx, &s.get().font());
        let t = Self::target(&s);
        t.apply(ctx);
        Shell {
            worn,
            seen: Open::None,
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
            super_held: false,
            held_until: 0.0,
            active: None,
            focus_seen: false,
            quit: false,
            vis: Default::default(),
            lid: 0.0,
            brim: 0.0,
            veil: f32::NEG_INFINITY,
            left: None,
            peek: Default::default(),
            tips: Default::default(),
            now: 0.0,
            back: Open::None,
            trail: vec![],
            tour: 0.0,
            trying: false,
            squeezed: vec![],
            wave: (-9.0, Vec2::ZERO),
            width: 1280.0,
            want: 0,
            panes: vec![],
            glass: Default::default(),
            full: None,
            by_key: false,
            beat: Default::default(),
            heard: false,
            was: (Open::None, 0),
            fallen: Open::None,
            edit_widgets: false,
            drag_widget: None,
            busy_at: None,
        }
    }
    pub(crate) fn target(s: &S) -> Theme {
        let t = crate::tools::theme(s);
        let d = s.get();
        if !d.cfg.frost {
            return t;
        }
        // Le verre liquide apporte lui-même son fond : sans flou du bureau aussi, il peut rester clair.
        let k = Self::density(&d.cfg, d.blur || d.wall.is_some(), t.dark);
        t.frost_over(k, d.wall.as_ref().map_or(0.5, |w| w.luma))
    }
    /// Toujours assez dense pour lire dessus ; sans flou derrière, le fond devient presque plein.
    fn density(c: &Config, blur: bool, dark: bool) -> f32 {
        let k = if dark { 0.45 } else { 0.54 }
            + if dark { 0.47 } else { 0.38 } * c.tint.clamp(0.0, 1.0);
        if blur { k } else { k.max(0.95) }
    }
    /// Fond d'un îlot ou d'un panneau, dans la matière choisie.
    #[allow(clippy::too_many_arguments)]
    fn plate(
        &mut self,
        p: &Painter,
        n: usize,
        r: Rect,
        to: Rect,
        radius: f32,
        skin: &Theme,
        lift: f32,
    ) {
        if !self.v.cfg.frost {
            return island(p, r, radius, skin, lift);
        }
        let c = self.clear(p.ctx(), n, to);
        if p.opacity() > 0.3 && c < 1.0 {
            self.panes.push((r, radius.min(r.height() / 2.0)))
        }
        if !self.glass.ready() {
            return island(p, r, radius, skin, lift);
        }
        shade(p, r, radius, skin.dark, lift, c);
        self.glass.paint(p, r, radius, self.whole(p.ctx()), c);
        crate::glass::tint(p, r, radius, self.dense(skin.bg, c));
        rim(
            p,
            r,
            CornerRadius::same(radius.min(r.height() / 2.0) as u8),
            skin.dark,
        );
    }
    fn whole(&self, ctx: &Context) -> Rect {
        self.full.unwrap_or_else(|| ctx.viewport_rect())
    }
    /// Sans flou du bureau, une fenêtre passée dessous se lirait à travers la teinte.
    fn dense(&self, bg: Color32, clear: f32) -> Color32 {
        if self.v.blur {
            bg
        } else {
            bg.lerp_to_gamma(crate::tools::theme(&self.s).bg, 1.0 - clear)
        }
    }
    /// 1 : rien que le fond d'écran derrière `r`, que le verre peut dessiner ; 0 : une fenêtre, au bureau de la flouter.
    fn clear(&self, ctx: &Context, n: usize, r: Rect) -> f32 {
        if !self.glass.ready() {
            return 0.0;
        }
        let (o, z) = (self.whole(ctx).min, self.v.cfg.zoom());
        let over = self.v.windows.iter().filter(|w| self.here(w)).any(|w| {
            w.area.is_some_and(|[x, y, w, h]| {
                Rect::from_min_size(
                    o + vec2(x as f32, y as f32) / z,
                    vec2(w as f32, h as f32) / z,
                )
                .intersects(r)
            })
        });
        fade(ctx, Id::unique(("verre", n)), !over, 0.25)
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
        for (g, i) in [(Band::Main, Slot::Dock), (Band::Top, Slot::Pill)] {
            if (self.vis[g].hidden
                && (!self.v.edge_kwin || self.staged(g).is_some())
                && self.v.cfg.edge != Edge::Never)
                || self.vis[g].summoned
            {
                v.push(self.on(
                    Rect::from_min_size(Pos2::ZERO, vec2(16000.0, 3.0)),
                    self.low(i),
                ))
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
    /// Îlot d'où sort la bulle d'un panneau ; la pilule quand les boutons sont rangés dedans.
    fn anchor(&self, o: Open) -> Slot {
        let from = self
            .pieces
            .panel(o)
            .and_then(|p| p.from())
            .or(if let Some(Anchor::Under(i)) = o.from() {
                Some(i)
            } else {
                None
            })
            .unwrap_or(Slot::Status);
        if from == Slot::Status && self.v.cfg.status_in_pill() {
            Slot::Pill
        } else {
            from
        }
    }
    /// Groupe de présence d'un bord.
    fn side(&self, low: bool) -> Band {
        if self.v.cfg.split && !low {
            Band::Top
        } else {
            Band::Main
        }
    }
    fn vis_of(&self, i: Slot) -> &Vis {
        &self.vis[self.side(self.low(i))]
    }
    /// Hauteur des îlots d'un bord : seule la barre des tâches peut être épaisse.
    fn row_h(&self, low: bool) -> f32 {
        if self.side(low) == Band::Top {
            H
        } else {
            self.v.bar_h()
        }
    }
    /// Bande occupée par les îlots d'un bord, marges comprises.
    fn band(&self, low: bool) -> f32 {
        self.row_h(low) + 12.0
    }
    /// Fonds continus : bandeau supérieur continu (verre dépoli subtil, dock bas flottant), ou barre pleine sur les deux bords.
    fn strips(&self) -> Vec<(Rect, bool)> {
        let c = &self.v.cfg;
        if !c.solid && !c.top_bar_continuous() {
            return vec![];
        }
        let mut out = vec![];
        if c.solid {
            let top = if c.status_top() {
                Some(Slot::Status)
            } else if c.side_top() {
                Some(Slot::Meters)
            } else {
                None
            };
            for i in std::iter::once(Slot::Dock).chain(top) {
                let (low, y) = (self.low(i), self.body[i].rect.rect().top() - Y);
                if y > -self.band(low) {
                    out.push((
                        Rect::from_min_size(pos2(0.0, y), vec2(self.width, self.band(low))),
                        low,
                    ));
                }
            }
            return out;
        }
        // Bandeau supérieur continu « glanceable » : intègre l'encoche vivante et les widgets gauche/droite sans coupure.
        let anchor = if c.status_top() {
            Slot::Status
        } else if c.side_top() {
            Slot::Meters
        } else {
            Slot::Pill
        };
        let y = if anchor == Slot::Pill {
            self.body[Slot::Pill].rect.rect().top()
        } else {
            self.body[anchor].rect.rect().top() - Y
        };
        if y > -self.band(false) {
            out.push((
                Rect::from_min_size(pos2(0.0, y), vec2(self.width, self.band(false))),
                false,
            ));
        }
        out
    }
    /// D'où sort la bulle d'un panneau.
    fn pop_x(&self, o: Open) -> f32 {
        match o {
            Open::App => {
                let r = self.body[Slot::Dock].rect.rect();
                self.pieces
                    .dock
                    .middle(&self.pieces.app.key, &self.v)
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
            Open::Tray if self.pieces.tray.app.is_some() => {
                self.body[Slot::Meters].rect.rect().left() + 150.0
            }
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
            Open::Power => self
                .pieces
                .status
                .x_of("batterie")
                .unwrap_or_else(|| self.body[self.anchor(o)].rect.rect().center().x),
            Open::Ai => self
                .pieces
                .status
                .x_of_module(Module::Ai)
                .or_else(|| self.pieces.meters.x_of_module(Module::Ai))
                .unwrap_or_else(|| self.body[self.anchor(o)].rect.rect().center().x),
            Open::Screen => self
                .pieces
                .status
                .x_of_module(Module::ScreenTime)
                .or_else(|| self.pieces.meters.x_of_module(Module::ScreenTime))
                .unwrap_or_else(|| self.body[self.anchor(o)].rect.rect().center().x),
            _ => self.body[self.anchor(o)].rect.rect().center().x,
        }
    }
    fn modal(&self) -> bool {
        let free = match self.open {
            Open::None | Open::Hub | Open::Welcome | Open::Shelf | Open::Card | Open::Link => true,
            Open::Phone => self.pieces.phone.auto,
            _ => false,
        };
        !free || self.by_key
    }
    /// Vrai tant qu'un panneau est ouvert ou se referme (hôte Windows : fenêtre agrandie).
    pub fn expanded(&self) -> bool {
        self.open != Open::None
            || self.body.0.iter().any(|b| !b.rect.done())
            || self.pieces.pill.tall
            || self.peek.visible()
    }
    /// Une fenêtre plein écran (jeu ou vidéo) couvre cet écran : même en mode Toujours visible, la barre s'efface.
    fn fullscreen_here(&self) -> bool {
        !self.v.desktop && self.v.windows.iter().any(|w| self.here(w) && w.fullscreen)
    }
    /// Les bords où une barre toujours visible réserve sa place, les fenêtres s'arrêtent dessous : celui de la barre principale,
    /// puis le haut de l'écran quand il a la sienne. Cachée (plein écran, tout cacher), elle rend la place.
    /// Quelque chose de privé est à l'écran. Windows ne dit pas qui filme : la barre sort alors de toutes les captures.
    #[cfg(windows)]
    pub fn private(&self) -> bool {
        self.v.cfg.discreet
            && (matches!(self.open, Open::Codes | Open::Phone | Open::Net)
                || self.open == Open::Hub && self.pieces.hub.tab == 4
                || self.pieces.pill.private())
    }
    pub fn reserves(&self) -> (bool, bool) {
        if self.v.zen || self.fullscreen_here() {
            return (false, false);
        }
        let c = &self.v.cfg;
        (c.mode == Show::Fixed, c.split && c.pill_mode == Show::Fixed)
    }
    /// La pilule prend la forme d'une encoche soudée au bord.
    pub fn notched(&self) -> bool {
        self.v.cfg.notch && !self.v.cfg.fused()
    }
    pub fn keyboard(&self) -> bool {
        self.modal() || (matches!(self.open, Open::Hub | Open::Welcome | Open::Link) && self.typing)
    }

    pub fn set_open(&mut self, o: Open) {
        if o == self.open {
            return;
        }
        if o != Open::None {
            // On revient là d'où l'on vient : le guide garde sous lui l'encoche qui l'a ouvert.
            match self.open {
                _ if o == Open::Hub => self.trail.clear(),
                Open::Hub => self.trail = vec![Open::Hub],
                Open::Guide => self.trail.push(Open::Guide),
                _ if o == Open::Music => self.trail = vec![Open::Hub],
                _ => self.trail.clear(),
            }
            self.back = if self.trail.is_empty() { Open::None } else { o };
        }
        if o == Open::Guide || (o == Open::None && self.open == Open::Guide && !self.trying) {
            self.tour = 0.0
        }
        self.open = o;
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
        if let Some(i) = o.slot() {
            // La recherche, le presse-papiers et les fenêtres repartent de zéro : ce qu'ils montraient n'existe déjà plus.
            let was = self.body[i].shown;
            self.left = (was != Open::None
                && was != o
                && self.body[i].prog > 0.3
                && !matches!(o, Open::Search | Open::Switch | Open::Clip))
            .then_some((was, self.now));
            self.body[i].shown = o;
            self.wave = (self.now + 0.02, vec2(0.0, 16.0));
        }
        self.lend(|p, cx| {
            if let Some(p) = p.panel_mut(o) {
                p.open(cx)
            }
        });
        self.s.get().look(self.id, |l| l.1 = o == Open::Quick);
        self.s.poke();
    }
    fn set_tab(&mut self, i: usize) {
        self.lend(|p, cx| p.hub.turn(i, cx))
    }
    /// Les mesures du PC, là où l'utilisateur les a rangées.
    fn monitor(&mut self) {
        if !self.v.cfg.info_in_pill() {
            self.toggle(Open::Monitor)
        } else {
            self.hub_at(3)
        }
    }
    /// Ouvre le panneau central sur un onglet, sans attendre la souris ; un second appel le referme.
    fn hub_at(&mut self, tab: usize) {
        if self.open == Open::Hub && self.pieces.hub.tab != tab {
            return self.set_tab(tab);
        }
        self.pieces.hub.tab = tab;
        self.toggle(Open::Hub);
        self.by_key = self.open == Open::Hub;
    }
    /// Retour au panneau d'avant : l'encoche, sur l'onglet quitté, ou le guide, sur la fonction essayée.
    fn go_back(&mut self) {
        let (day, mut trail) = (self.pieces.hub.day, std::mem::take(&mut self.trail));
        let to = trail.pop().unwrap_or(Open::Hub);
        self.set_open(to);
        if to == Open::Hub {
            (self.by_key, self.pieces.hub.day) = (true, day)
        }
        self.back = if trail.is_empty() { Open::None } else { to };
        self.trail = trail;
    }
    /// Une fonction du guide est à l'essai, guide refermé.
    fn touring(&self) -> bool {
        self.open == Open::None && self.now < self.tour
    }
    fn has_back(&self, o: Open) -> bool {
        o != Open::None && self.back == o
    }
    fn toggle(&mut self, o: Open) {
        self.set_open(if self.open == o { Open::None } else { o })
    }

    /// Îlot dont un panneau est ouvert.
    fn opened(&self) -> Option<Slot> {
        self.open.slot()
    }

    /// Ce que la barre montre d'elle-même à ses pièces.
    fn see(&self) -> Look<'_> {
        Look {
            s: &self.s,
            v: &self.v,
            scene: self.scene(),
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
            tray: self.pieces.status.tray,
            lead: self.lead,
            held: self.super_held,
            touring: self.touring(),
            notched: self.notched(),
            edit_widgets: self.edit_widgets,
            drag_widget: self.drag_widget.map(|(m, _)| m),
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
    fn obey(&mut self, a: Ask) {
        match a {
            Ask::Open(o) => self.set_open(o),
            Ask::Toggle(o) => self.toggle(o),
            Ask::Hub(tab) | Ask::Page(tab) => self.hub_at(tab),
            Ask::BarMenu(slot) => {
                if self.open == Open::BarMenu && self.pieces.bar_menu.anchor == slot {
                    self.set_open(Open::None);
                } else {
                    self.set_open(Open::None);
                    self.pieces.bar_menu.anchor = slot;
                    self.set_open(Open::BarMenu);
                }
            }
            Ask::Ai(slot) => {
                if self.open == Open::Ai && self.pieces.ai.anchor == slot {
                    self.set_open(Open::None);
                } else {
                    self.set_open(Open::None);
                    self.pieces.ai.anchor = slot;
                    self.set_open(Open::Ai);
                }
            }
            Ask::Screen(slot) => {
                if self.open == Open::Screen && self.pieces.screen.anchor == slot {
                    self.set_open(Open::None);
                } else {
                    self.set_open(Open::None);
                    self.pieces.screen.anchor = slot;
                    self.set_open(Open::Screen);
                }
            }
            Ask::EditWidgets(on) => {
                self.edit_widgets = on;
                if !on {
                    self.drag_widget = None;
                }
            }
            Ask::DragWidget(d) => self.drag_widget = d,
            Ask::MoveWidget(wid, side, before) => {
                self.s.set(|c| {
                    c.arrange(|c| {
                        c.studio_sides.insert(wid, side);
                        c.studio.retain(|x| *x != wid);
                        if let Some(target) = before
                            && let Some(pos) = c.studio.iter().position(|x| *x == target)
                        {
                            c.studio.insert(pos, wid);
                        } else {
                            c.studio.push(wid);
                        }
                    })
                });
            }
            Ask::CycleWidget(side, wid, dir) => {
                const STACK: [Module; 5] = [
                    Module::Media,
                    Module::Perf,
                    Module::Weather,
                    Module::Ai,
                    Module::ScreenTime,
                ];
                self.s.set(|c| {
                    let cur = STACK.iter().position(|m| *m == wid).unwrap_or(0);
                    let step = if dir >= 0 { 1usize } else { STACK.len() - 1 };
                    // Cherche la prochaine carte Smart Stack libre (ni à gauche ni à droite) pour ne jamais voler un widget de l'autre côté.
                    let pick = (1..STACK.len())
                        .map(|k| STACK[(cur + k * step) % STACK.len()])
                        .find(|cand| !c.studio.contains(cand));
                    if let Some(next) = pick {
                        c.studio_sides.insert(next, side);
                        if let Some(slot) = c.studio.iter_mut().find(|x| **x == wid) {
                            *slot = next;
                        }
                    } else {
                        // Toutes les cartes sont déjà affichées dans la barre : on fait tourner l'ordre de ce côté sans jamais supprimer de widget.
                        let positions: Vec<usize> = c
                            .studio
                            .iter()
                            .enumerate()
                            .filter(|(_, m)| c.module_side(**m) == side)
                            .map(|(i, _)| i)
                            .collect();
                        if positions.len() > 1 {
                            let mut mods: Vec<Module> =
                                positions.iter().map(|&i| c.studio[i]).collect();
                            if dir >= 0 {
                                mods.rotate_left(1);
                            } else {
                                mods.rotate_right(1);
                            }
                            for (pos, m) in positions.into_iter().zip(mods) {
                                c.studio[pos] = m;
                            }
                        }
                    }
                });
            }
            Ask::Day(d) => {
                self.set_open(Open::Calendar);
                self.pieces.calendar.day = Some(d)
            }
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
                self.pieces.app.key = key;
                self.set_open(Open::App)
            }
            Ask::Front => self.open_front(),
            Ask::Menu(id) => self.open_menu(&id),
            Ask::Fill(q) => {
                self.set_open(Open::Search);
                self.pieces.search.fill(q)
            }
            Ask::Name(copy) => {
                self.set_open(Open::Search);
                self.pieces.search.name(&copy)
            }
            Ask::Key(c) => self.guide_do(c),
            Ask::Try(c) => self.guide_try(c),
            Ask::Learn(t) => self.learn(t),
            Ask::Welcomed => self.welcome_end(),
            Ask::Setup => self.setup_again(),
        }
    }
    fn snapshot(&mut self) {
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
        v.alert = d.stats.alert;
        set_pace(d.cfg.pace(d.still));
        let turned = v.cfg != d.cfg || v.zen != d.zen;
        if v.cfg != d.cfg {
            v.cfg = d.cfg.clone()
        }
        if v.st != d.status {
            v.st = d.status.clone()
        }
        v.desktop = d.desktop;
        v.blur = d.blur;
        if v.windows != d.windows {
            v.windows = d.windows.clone()
        }
        // KDE prend toute écoute pour celle d'un micro. Quand c'est la nôtre, et que personne n'ouvre le micro, son icône mentirait.
        let ours = |t: &Tray| t.mic && d.status.mic_by.is_empty() && self.s.meter.busy();
        if !v.tray.iter().eq(d.tray.iter().filter(|t| !ours(t))) {
            v.tray = d.tray.iter().filter(|t| !ours(t)).cloned().collect()
        }
        if v.menu != d.menu {
            v.menu = d.menu.clone()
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
                let (a, t) = clean_song(&m.artist, &m.title);
                if !t.is_empty() {
                    (m.artist, m.title) = (a, t)
                }
            }
        }
        v.media_pos = d.media_pos;
        let pos = d.media_pos.0 + d.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let i = d.lyrics.partition_point(|l| l.0 <= pos);
        (v.lyrics, v.lyric_state) = (d.lyrics.clone(), d.lyric_state);
        v.lyric = (i > 0).then(|| {
            (
                d.lyrics[i - 1].1.clone(),
                d.lyrics.get(i).map_or(5.0, |n| n.0 - pos),
            )
        });
        v.veil = d.veiled();
        if v.notif_seq != d.notif_seq || v.notifs.len() != d.notifs.len() {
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
            .filter(|_| d.cfg.vault)
            .map_or("", |w| &w.title);
        let mut unlock = turned && d.cfg.vault;
        if turned || v.asked != title || !Arc::ptr_eq(&v.vault, &d.vault) {
            unlock |= v.asked != title && crate::vault::login_page(title);
            if v.asked != title {
                v.asked = title.to_owned()
            }
            v.vault = d.vault.clone();
            v.wanted = v.vault.wanted(title)
        }
        v.caught = d.caught.as_ref().map(|c| (c.site.clone(), c.at));
        if !Arc::ptr_eq(&v.mail, &d.mail) {
            v.mail = d.mail.clone();
        }
        follow(&mut v.weather, &d.weather);
        follow(&mut v.weather_err, &d.weather_err);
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
        if !Arc::ptr_eq(&v.mcp, &d.mcp) {
            v.mcp = d.mcp.clone()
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
            (&mut v.ram, &d.stats.ram),
            (&mut v.down, &d.stats.down),
            (&mut v.up, &d.stats.up),
        ] {
            if !to.iter().eq(q) {
                to.clear();
                to.extend(q)
            }
        }
        (v.gpu, v.uptime) = (d.stats.gpu, d.stats.uptime);
        if !Arc::ptr_eq(&v.day, &d.screen) {
            v.day = d.screen.clone();
        }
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
            } else if matches!(self.open, Open::Link | Open::Prefs | Open::Calendar)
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
        // Trouvé fermé au lancement : peut-être ouvert depuis. On regarde sans rien demander.
        if unlock && self.lead {
            crate::vault::open(&self.s, false)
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
        if let Some(id) = ask {
            self.open_menu(&id)
        }
        for c in cmds {
            match c {
                Cmd::Search => self.toggle(Open::Search),
                Cmd::Launcher => self.toggle(Open::Launcher),
                Cmd::Clip => self.toggle(Open::Clip),
                Cmd::Hub => {
                    self.toggle(Open::Hub);
                    self.by_key = self.open == Open::Hub
                }
                Cmd::Quick => self.toggle(Open::Quick),
                Cmd::Calendar => self.toggle(Open::Calendar),
                Cmd::Monitor => self.monitor(),
                Cmd::Switch if self.open == Open::Switch => self.pieces.switch.pick.sel += 1,
                Cmd::Switch => {
                    self.set_open(Open::Switch);
                    (self.pieces.switch.pick.sel, self.pieces.switch.held) = (1, self.super_held);
                    self.held_until = self.now + 0.5
                }
                Cmd::Close => self.set_open(Open::None),
                Cmd::Quit => self.quit = true,
                Cmd::Prefs => self.toggle(Open::Prefs),
                Cmd::Sound => self.toggle(Open::Sound),
                Cmd::Music => self.toggle(Open::Music),
                Cmd::Guide => self.toggle(Open::Guide),
                Cmd::Desks => self.toggle(Open::Desks),
                Cmd::Agents => self.toggle(Open::Agents),
                Cmd::Stir => {}
                Cmd::Codes => self.toggle(Open::Codes),
                // Descendu tout seul, il prend le clavier au lieu de se refermer.
                Cmd::Phone if self.open == Open::Phone && self.pieces.phone.auto => {
                    self.pieces.phone.auto = false
                }
                Cmd::Phone => self.toggle(Open::Phone),
                Cmd::Link => self.toggle(Open::Link),
                Cmd::Studio => self.toggle(Open::Studio),
                Cmd::Send(v) => {
                    self.set_open(Open::Phone);
                    self.pieces.phone.give(v)
                }
                Cmd::Do(c) => self.guide_do(c),
                Cmd::App(n) => {
                    if let Some(it) = self.v.dock(self.v.cfg.labels).get(n - 1).cloned() {
                        self.lend(|p, cx| p.dock.activate(&it, cx))
                    }
                }
            }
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
        if calls && self.lead && !self.v.zen && self.open == Open::None {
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
        let wall = self.s.get().wall.clone();
        self.glass.sync(&ctx, &wall);
        self.panes.clear();
        // Sous Wayland, la touche tenue ne nous est connue qu'une fois le clavier reçu, juste après l'ouverture.
        if self.open == Open::Switch && self.super_held && self.now < self.held_until {
            self.pieces.switch.held = true
        }
        // Le panneau où l'on essayait une police s'est fermé : la sienne revient.
        let was = std::mem::replace(&mut self.seen, self.open);
        if was != self.open && matches!(was, Open::Prefs | Open::Search) {
            self.s.get().font_try = None;
            crate::fonts::forget()
        }
        {
            let d = self.s.get();
            crate::haptic::follow(&d);
            let (f, end) = (d.font(), d.font_try.as_ref().and_then(|t| t.1));
            drop(d);
            self.worn.follow(&ctx, &f);
            if let Some(t) = end.and_then(|t| t.checked_duration_since(Instant::now())) {
                ctx.request_repaint_after(t + std::time::Duration::from_millis(20))
            }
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
            if self.modal()
                && act.is_some()
                && !matches!(self.open, Open::Search | Open::Launcher | Open::App)
            {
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
            if self.edit_widgets {
                self.edit_widgets = false;
                self.drag_widget = None;
            } else if self.open == Open::Welcome {
                self.welcome_end()
            } else if self.has_back(self.open) {
                self.go_back()
            } else {
                self.set_open(Open::None)
            }
        }

        // Places au repos.
        let p = root.painter().clone();
        let (hb, split) = (self.v.bar_h(), self.v.cfg.split);
        self.width = screen.width();
        self.high = screen.height();
        self.headset_tick(&ctx);
        self.pieces.pill.update(
            &self.v,
            now,
            &ctx,
            self.open != Open::None,
            !self.vis_of(Slot::Pill).hidden,
        );
        let pw = self.lend(|pieces, cx| pieces.pill.width(&p, cx));
        let plan = self.plan(&p);
        let (ww, sw) = (plan.meters.w, plan.buttons.w);
        let mk = |x: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, Y), vec2(w, h));
        let mut closed = Slots([Rect::NOTHING; 5]);
        closed[Slot::Dock] = mk(plan.apps.x, plan.apps.w, hb);
        closed[Slot::Meters] = mk(plan.meters.x, ww, self.row_h(self.low(Slot::Meters)));
        closed[Slot::Status] = mk(plan.buttons.x, sw, self.row_h(self.low(Slot::Status)));
        closed[Slot::Pill] = mk((screen.width() - pw) / 2.0, pw, H);
        // Une bulle naît au ras de la barre, sous l'élément qui l'appelle.
        let pop = if self.opened() == Some(Slot::Bubble) {
            self.open
        } else {
            self.body[Slot::Bubble].shown
        };
        let under = Y + self.row_h(self.low(Slot::Bubble));
        closed[Slot::Bubble] =
            Rect::from_center_size(pos2(self.pop_x(pop), under + 6.0), vec2(70.0, 8.0));
        let nh = self.notched();
        if nh {
            closed[Slot::Pill] = Rect::from_min_max(
                pos2(closed[Slot::Pill].left(), 0.0),
                pos2(closed[Slot::Pill].right(), Y + H),
            )
        }

        self.visibility(&ctx, Band::Main);
        if split {
            self.visibility(&ctx, Band::Top)
        } else {
            self.vis[Band::Top] = self.vis[Band::Main]
        }
        // Les îlots glissent hors de l'écran ; une alerte peut laisser la pilule seule.
        let keep = !self.v.zen && (self.v.cfg.peek && self.pieces.pill.alert() || self.touring());
        let leaves = Slot::ALL.map(|i| self.vis_of(i).hidden && !(i == Slot::Pill && keep));
        for (r, away) in closed.0.iter_mut().zip(leaves) {
            if away {
                *r = r.translate(vec2(0.0, -(Y + r.height().max(hb) + 14.0)))
            }
        }
        // Devant un navigateur, l'alerte flotte sous les onglets et l'adresse au lieu de les couvrir.
        if self.vis_of(Slot::Pill).hidden && keep && self.over_tabs(self.low(Slot::Pill)) {
            closed[Slot::Pill] = mk((screen.width() - pw) / 2.0, pw, H)
                .translate(vec2(0.0, 96.0 / self.v.cfg.zoom()))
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
        let mouse = ctx
            .input(|i| i.pointer.latest_pos())
            .map_or(screen.center().x, |m| m.x);
        for (i, away) in Slot::ALL.into_iter().zip(leaves) {
            let opened = self.opened() == Some(i);
            let gone = i != Slot::Bubble && away;
            // La barre sort depuis la souris : l'îlot le plus proche part d'abord, et avec le plus d'élan.
            if self.body[i].gone
                && !gone
                && !self.v.cfg.solid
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
            else if i == Slot::Bubble && opened && self.body[Slot::Bubble].prog == 0.0 {
                self.body[Slot::Bubble].rect = SpringRect::new(closed[Slot::Bubble])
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

        self.welcome_tick();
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
            let mut bg = self.t.bg;
            if self.v.cfg.frost {
                let c = self.clear(&ctx, 6 + low as usize, r);
                if c < 1.0 {
                    self.panes.push((r, 0.0))
                }
                // Seul le bord tourné vers l'écran a une tranche : les autres sont dehors.
                self.glass.paint(
                    &root.painter().with_clip_rect(r),
                    if low {
                        r.with_max_y(r.bottom() + 40.0)
                    } else {
                        r.with_min_y(r.top() - 40.0)
                    }
                    .expand2(vec2(40.0, 0.0)),
                    0.0,
                    self.whole(&ctx),
                    c,
                );
                if self.glass.ready() {
                    bg = self.dense(bg, c)
                }
            }
            root.painter().rect_filled(
                r,
                0.0,
                if self.v.cfg.frost {
                    bg
                } else {
                    bg.gamma_multiply(self.v.cfg.opacity.clamp(0.3, 1.0))
                },
            );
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
        // Glisser-déposer direct d'un widget sur la barre : fantôme visuel et dépôt Gauche/Droite.
        if let Some((wid, mut pos)) = self.drag_widget {
            if let Some(m) = ctx.input(|i| i.pointer.latest_pos()) {
                pos = m;
                self.drag_widget = Some((wid, pos));
            }
            if ctx.input(|i| i.pointer.any_down()) {
                let p = root.painter();
                let ghost = Rect::from_center_size(pos, vec2(120.0, 32.0));
                rr(p, ghost, R_CTRL, self.t.fill);
                text(
                    p,
                    ghost.center(),
                    Align2::CENTER_CENTER,
                    wid.title(),
                    semi(12.0),
                    self.t.on_accent,
                );
                ctx.request_repaint();
            } else {
                let side = if pos.x < self.width / 2.0 {
                    Side::Left
                } else {
                    Side::Right
                };
                let peers = if side == Side::Left {
                    &self.pieces.meters.studio_pos
                } else {
                    &self.pieces.status.studio_pos
                };
                let before = peers
                    .iter()
                    .filter(|(m, _)| *m != wid)
                    .find(|(_, cx)| *cx > pos.x)
                    .map(|(m, _)| *m);
                self.obey(Ask::MoveWidget(wid, side, before));
                self.drag_widget = None;
                ctx.request_repaint();
            }
        }
        let dock = std::mem::take(&mut self.pieces.dock.items);
        self.img.guest = true;
        self.peek_ui(root, &dock);
        self.img.guest = false;
        self.pieces.dock.items = dock;
        // Les mesures ne tournent vraiment que si quelqu'un les regarde.
        let want =
            if self.open == Open::Monitor || (self.open == Open::Hub && self.pieces.hub.tab == 3) {
                2
            } else if matches!(self.open, Open::Studio | Open::Net | Open::Ai)
                || (self.pieces.meters.shown.iter().any(|w| w.0 != Word::Front)
                    && !self.vis_of(Slot::Meters).hidden)
                || (!self.pieces.status.shown_right.is_empty() && !self.vis_of(Slot::Status).hidden)
            {
                1
            } else {
                0
            };
        if want != self.want {
            self.want = want;
            self.s.get().look(self.id, |l| l.0 = want);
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
        let low = self.low(match g {
            Band::Main => Slot::Dock,
            Band::Top => Slot::Pill,
        });
        let covered = if let Some(hide) = self.staged(g) {
            hide
        } else {
            self.v.zen
                || match if g == Band::Top {
                    self.v.cfg.pill_mode
                } else {
                    self.v.cfg.mode
                } {
                    Show::Fixed => self.fullscreen_here(),
                    Show::Hidden => true,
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
            || (self.v.edge[low as usize] && self.v.cfg.edge != Edge::Never)
            || m.is_some_and(|m| {
                if low {
                    m.y >= ctx.viewport_rect().bottom() - 3.0
                } else {
                    m.y < 3.0
                }
            });
        if !covered {
            // Une seule ligne pour tout : elle reste là pendant l'accueil, pousser contre le bord suffit à apprendre le geste.
            if edge && !self.v.cfg.split && self.welcoming() {
                self.pushed()
            }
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
            let split = self.v.cfg.split;
            // Chaque bord ne retient que ce qui en sort : ses îlots, sa bulle, son aperçu.
            let mine = |i: Slot| !split || self.side(self.low(i)) == g;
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
            if t - st >= self.v.cfg.delay as f64 {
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
            self.visited = true
        } else {
            self.shut = false
        }
        match self.open {
            Open::None
                if self.v.cfg.hub_hover
                    && over
                    && !self.shut
                    && !ctx.input(|i| i.pointer.any_down())
                    && !self.v.drag.over
                    && self.pieces.pill.hoverable()
                    && !self.pieces.pill.cell.is_some_and(pill::Cell::direct) =>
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
                if !over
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
            && !self.v.cfg.solid
            && !in_strip
            && !(i == Slot::Pill && (self.notched() || self.v.cfg.fused()))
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
        if !x.done() || !y.done() {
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
        if !self.v.cfg.frost {
            skin.bg = skin
                .bg
                .gamma_multiply(lerp(self.v.cfg.opacity.clamp(0.3, 1.0)..=1.0, k))
        }
        // Un panneau porte du texte : son fond est plus dense que celui de la barre.
        else {
            skin.bg = skin
                .bg
                .lerp_to_gamma(crate::tools::theme(&self.s).bg, 0.35 * k)
        }
        // Sur une barre pleine, l'encoche fermée n'a pas de fond à elle ; il vient quand elle s'ouvre.
        let fused = i == Slot::Pill
            && self.v.cfg.fused()
            && self.strips().iter().any(|s| s.1 == self.low(Slot::Pill));
        if fused && k < 0.02 {
        } else if i == Slot::Pill && self.notched() && self.body[Slot::Pill].rect.rect().top() < 1.5
        {
            // Plus sombre que les îlots : elle prolonge le bord de l'écran.
            let shadow = Color32::from_black_alpha(if self.t.dark { 110 } else { 50 });
            let c = if self.v.cfg.frost {
                // Le flou déborde de l'écran : les deux coins du bord restent droits.
                let (low, out) = (self.low(Slot::Pill), radius.min(r.height() / 2.0));
                let body = if low {
                    r.with_max_y(r.bottom() + radius)
                } else {
                    r.with_min_y(r.top() - radius)
                };
                let clear = self.clear(
                    &ctx,
                    i as usize,
                    if self.opened() == Some(Slot::Pill) {
                        self.on(target, low)
                    } else {
                        r
                    },
                );
                if clear < 1.0 {
                    self.panes.push((body, out))
                }
                if self.glass.ready() {
                    let (p, screen) = (root.painter(), self.whole(&ctx));
                    extras::notch_shape(p, r, radius, Color32::TRANSPARENT, shadow, low);
                    self.glass.paint(p, body, out, screen, clear);
                    self.glass.ears(p, r, screen, clear, low);
                    extras::notch_rim(p, r, out, self.t.dark, low);
                }
                self.dense(skin.bg, clear)
            } else if self.t.dark {
                self.t.bg.lerp_to_gamma(Color32::BLACK, 0.55 * (1.0 - k))
            } else {
                self.t.bg
            };
            extras::notch_shape(
                root.painter(),
                r,
                radius,
                c,
                if self.v.cfg.frost && self.glass.ready() {
                    Color32::TRANSPARENT
                } else {
                    shadow
                },
                self.low(Slot::Pill),
            );
        } else if !(self.strips().iter().any(|s| s.1 == self.low(i)) && neighbour) {
            let mut p = root.painter().with_clip_rect(shown);
            if i == Slot::Bubble || fused {
                p.set_opacity((k * 5.0).min(1.0))
            } else if fade_side < 1.0 {
                p.set_opacity(fade_side)
            }
            // Un panneau qui s'ouvre regarde déjà ce qu'il recouvrira.
            let to = if self.opened() == Some(i) {
                self.on(target, self.low(i))
            } else {
                r
            };
            self.plate(&p, i as usize, r, to, radius, &skin, k)
        }
        let clip = r.shrink(1.0).intersect(shown);
        // Contenu fermé : s'efface dès que l'îlot grandit.
        // L'heure qui part vers son coin passe sur la date : celle-ci lui laisse la place aussitôt.
        let a = (1.0
            - k * if self.body[i].shown == Open::Hub {
                6.0
            } else {
                3.0
            })
        .clamp(0.0, 1.0)
            * fade_side;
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
        let b = ((k - 0.25) / 0.6).clamp(0.0, 1.0);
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
                .filter(|l| l.0.slot() == Some(i) && self.open == what)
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
                    if old == Open::Hub && !self.v.cfg.clock_in_status() {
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
            self.veil = if what == Open::Hub && lit && k < 1.0 {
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
            if what == Open::Hub && !self.v.cfg.clock_in_status() {
                self.draw_hinge(root, r, clip, k, if lit { 1.0 } else { b })
            }
        } else if k > 0.0
            && self.body[i].shown == Open::Hub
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
        s.opacity_factor = alpha
            * if pace().kind == Motion::Calm {
                (2.0 * k - 1.0).abs()
            } else {
                1.0
            };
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
        let (at, size) = if pace().kind == Motion::Calm && k < 1.0 {
            (if k < 0.5 { from } else { to }, k.round())
        } else {
            (from + (to - from) * k, k)
        };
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
            let i = what.slot().unwrap_or(Slot::Pill);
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
            if self.see().chip(
                u,
                Rect::from_min_size(full.min + vec2(16.0, 12.0), vec2(92.0, 28.0)),
                if self.trail.last() == Some(&Open::Guide) {
                    "‹  Guide"
                } else {
                    "‹  Encoche"
                },
                "retour",
            ) {
                self.go_back()
            }
            full.min.y += BACK;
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
                if self.has_back(o) { BACK } else { 0.0 } + self.tip_h(o),
            )
    }

    // ---------- applications ----------

    // ---------- menu d'une application ----------

    // ---------- widgets ----------
    /// Demande sa part à chaque îlot, partage, puis dit à chacun ce qu'il a obtenu.
    fn plan(&mut self, p: &Painter) -> place::Plan {
        let c = &self.v.cfg;
        let row = place::Row {
            width: self.width,
            split: c.split,
            center: c.center,
            meters_top: c.side_top(),
            buttons_top: c.status_top(),
        };
        let (want, plan) = self.lend(|pieces, cx| {
            let mut want = place::Want::default();
            for i in Slot::FIXED {
                if let Some(x) = pieces.island(i) {
                    x.want(p, cx, &mut want)
                }
            }
            let plan = place::solve(row, &want);
            for i in Slot::FIXED {
                if let Some(x) = pieces.island(i) {
                    x.got(&plan)
                }
            }
            (want, plan)
        });
        self.tell_squeezed(want.titled > 0 && plan.title.is_none());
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
    /// Dit aux réglages ce qui est allumé mais n'a pas trouvé sa place.
    fn tell_squeezed(&mut self, titles: bool) {
        if !self.lead {
            return;
        }
        let mut v: Vec<String> = vec![];
        if titles {
            v.push("titres des fenêtres".into())
        }
        if self.v.front_name().is_some()
            && !self.pieces.meters.shown.iter().any(|w| w.0 == Word::Front)
        {
            v.push("nom de l'application".into())
        }
        // Une mesure absente parce que le PC ne la donne pas n'est pas une question de place.
        if !self.v.cfg.info_in_pill() {
            v.extend(
                WIDGETS
                    .iter()
                    .filter(|w| self.pieces.meters.lost.contains(&w.0))
                    .map(|w| w.1.to_lowercase()),
            )
        }
        if v != self.squeezed {
            self.s.get().squeezed = v.clone();
            self.squeezed = v
        }
    }

    // ---------- îlot d'état ----------
}

impl View {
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
    titled: bool,
    w: f32,
}
impl DockItem {
    fn id(&self) -> String {
        if self.titled {
            format!("{}#{}", self.key, self.wins.first().map_or("", |w| &w.id))
        } else {
            self.key.clone()
        }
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
                    hints: false,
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
                (d.stats.cpu, d.stats.ram, d.stats.down) =
                    ([0.5].into(), [0.5].into(), [1e6].into());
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
            for layout in 0..4 {
                for status in [Place::Bar, Place::Pill] {
                    for info in [Info::Auto, Info::Pill, Info::Bar, Info::Top] {
                        for solid in [false, true] {
                            let mut c = Config {
                                solid,
                                status,
                                notch: true,
                                labels: info != Info::Pill,
                                app_menu: info != Info::Top,
                                ..Default::default()
                            };
                            c.set_layout(layout);
                            c.info = info;
                            let ctx = format!(
                                "largeur {w}, disposition {layout}, boutons {:?}, mesures {info:?}, pleine {solid}",
                                c.status
                            );
                            let sh = run(c, size, Open::None);
                            places += &format!("{w} {layout} {status:?} {info:?} {solid}");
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
                            if solid {
                                continue;
                            }
                            // Chaque bulle s'ouvre du côté de son bouton, sans sortir de l'écran ; les réglages, au centre.
                            for o in [Open::Quick, Open::Sound, Open::Prefs, Open::Monitor] {
                                let mut c = sh.v.cfg.clone();
                                c.solid = false;
                                let sh = run(c, size, o);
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
        fn new(motion: Moves) -> Film {
            let (ctx, s) = (Context::default(), Shared::demo());
            s.get().cfg = Config {
                welcomed: true,
                hints: false,
                hub_hover: true,
                status: Place::Pill,
                motion,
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
        let mut f = Film::new(Moves::Lively);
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
                c[0].1.distance(at) < 80.0,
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
        for to in 0..7 {
            let mut f = Film::new(Moves::Lively);
            f.sh.hub_at(0);
            for _ in 0..60 {
                f.next();
            }
            if to == 0 {
                f.sh.set_open(Open::Calendar)
            } else {
                f.sh.set_tab(to % 6)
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
        let mut f = Film::new(Moves::Lively);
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
        let mut f = Film::new(Moves::Off);
        for act in 0..4 {
            match act {
                0 => f.sh.hub_at(0),
                1 => f.sh.set_tab(1),
                2 => f.sh.set_open(Open::Calendar),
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
    /// Une barre complète, sans écran. Chaque image rend les zones que l'hôte montrerait au compositeur.
    struct Banc {
        ctx: Context,
        s: S,
        shell: Shell,
        n: u32,
        last: Vec<ClippedPrimitive>,
        next: f32,
    }
    impl Banc {
        fn new() -> Banc {
            let (ctx, s) = (Context::default(), Shared::demo());
            {
                let mut d = s.get();
                d.cfg = Config {
                    welcomed: true,
                    hints: false,
                    hub_hover: false,
                    ..Config::plain()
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
                next: 0.0,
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
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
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
            pos2(
                r.left() + self.shell.pieces.dock.anim[key].x.x + self.shell.v.unit() / 2.0,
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
        use crate::agents::{Agent, Agents, From, News, Phase};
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
            from: From::Agent(a.id.clone()),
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
        // Le raccourci ouvre la recherche du premier coup, puis l'accueil revient, le geste coché.
        b.s.get().cmds.push(Cmd::Search);
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Search);
        b.s.get().cmds.push(Cmd::Close);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Welcome && b.shell.pieces.welcome.found);
        // Au clic aussi, pour la journée puis la recherche.
        for (y, o) in [(120.0, Open::Hub), (168.0, Open::Search)] {
            let r = b.shell.seen(Slot::Pill);
            clic(&mut b, r.left_top() + vec2(200.0, y));
            b.images(30, vec![]);
            assert_eq!(b.shell.open, o);
            b.s.get().cmds.push(Cmd::Close);
            b.images(60, vec![]);
        }
        assert!(b.shell.open == Open::Welcome && b.shell.pieces.welcome.day);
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
    /// La suite de l'accueil : remise à plus tard, elle revient une fois, le lendemain ; écartée, jamais.
    #[test]
    fn configuration_en_une_passe() {
        use crate::config::{Answer, Step};
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            (d.cfg.vault, d.cfg.share, d.cfg.mcp) = (false, false, false);
            (d.feeds, d.ai, d.share, d.agents) = Default::default();
            d.cfg.city.clear();
            d.cfg.setup.clear();
        }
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
            b.images(30, vec![]);
        };
        let open = |b: &mut Banc| {
            b.shell.pieces.welcome = welcome::Welcome::resume(Step::ALL.to_vec());
            b.shell.set_open(Open::Welcome);
            b.images(60, vec![]);
        };
        let of = |b: &Banc, s| b.s.get().cfg.setup.get(&s).copied();
        let foot = |b: &Banc, x: f32| b.shell.seen(Slot::Pill).right_bottom() - vec2(x, 42.0);
        open(&mut b);
        // On écrit sa ville, Entrée : la météo est réglée et l'étape suivante arrive.
        let r = b.shell.seen(Slot::Pill);
        clic(&mut b, r.left_top() + vec2(240.0, 120.0));
        assert!(b.shell.keyboard(), "le champ prend le clavier");
        b.images(4, vec![egui::Event::Text("Lyon".into())]);
        b.image(vec![egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        b.images(30, vec![]);
        assert_eq!(of(&b, Step::Day), Some(Answer::Done));
        assert!(b.s.get().cfg.weather && b.s.get().cfg.city == "Lyon");
        // Téléphone : plus tard. IA : « Configurer plus tard » passe tout le reste.
        let m = foot(&b, 170.0);
        clic(&mut b, m);
        assert!(matches!(of(&b, Step::Phone), Some(Answer::Later(_))));
        let r = b.shell.seen(Slot::Pill);
        clic(&mut b, r.right_top() + vec2(-70.0, 40.0));
        b.images(40, vec![]);
        assert!(matches!(of(&b, Step::Ai), Some(Answer::Later(_))));
        assert_eq!(b.shell.open, Open::None);
        // Pas avant un jour ; ensuite une seule fois.
        b.images(1300, vec![]);
        assert!(matches!(of(&b, Step::Phone), Some(Answer::Later(_))));
        b.s.set(|c| {
            c.answer(Step::Ai, Answer::Never);
            c.setup.insert(Step::Phone, Answer::Later(0));
        });
        b.images(60, vec![]);
        assert_eq!(of(&b, Step::Phone), Some(Answer::Reminded));
        let r = b.shell.seen(Slot::Pill);
        clic(&mut b, r.center());
        assert_eq!(b.shell.open, Open::Welcome);
        assert_eq!(b.shell.pieces.welcome.setup.plan, [Step::Phone]);
    }
    /// Les six onglets tiennent toujours, avec cent notifications et la date devant.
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
            assert!((v[5].right() - bar.right()).abs() < 0.1);
            for (i, q) in v.iter().enumerate() {
                let w = width(&p, hub::TABS[i], semi(13.0))
                    + if i == 4 { hub::chip(&p, &count) } else { 0.0 };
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
        assert_eq!(
            long.height() - short.height(),
            40.0,
            "la ligne s'est dépliée"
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
        b.s.get().cfg.hints = true;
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
    /// Le verre dessine le fond d'écran là où rien n'est derrière ; ailleurs, il rend la main au flou du bureau.
    #[test]
    fn verre_liquide_et_fenetres() {
        let mut b = Banc::new();
        b.s.get().blur = true;
        b.images(30, vec![]);
        let centre = b.shell.body[Slot::Pill].rect.rect();
        let sous = |b: &Banc| b.shell.panes.iter().any(|p| p.0.intersects(centre));
        assert!(sous(&b), "sans image de fond, le flou du bureau");
        b.s.get().wall = Some(crate::glass::Wall::test());
        b.images(40, vec![]);
        assert!(
            b.shell.panes.is_empty(),
            "rien derrière : aucun flou demandé au bureau"
        );
        b.s.get().windows[0].area = Some([600, 0, 400, 500]);
        b.images(40, vec![]);
        assert!(
            sous(&b) && !b.shell.panes.iter().any(|p| p.0.right() < 550.0),
            "flou sous l'îlot couvert seulement : {:?}",
            b.shell.panes
        );
        // Un panneau ouvert sur une fenêtre plus basse la recouvre dès le départ.
        {
            let mut d = b.s.get();
            d.windows[0].area = Some([600, 120, 400, 500]);
            d.cfg.hub_hover = false
        }
        b.images(40, vec![]);
        assert!(b.shell.panes.is_empty());
        b.shell.set_open(Open::Hub);
        b.images(20, vec![]);
        assert!(sous(&b));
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
        let date = b.s.get().cfg.show_date;
        tape(&mut b, "/date");
        touche(&mut b, Key::Enter);
        assert!(
            b.s.get().cfg.show_date != date && b.shell.open == Open::Search,
            "un interrupteur bascule et la liste reste"
        );
        touche(&mut b, Key::Enter);
        assert_eq!(
            b.s.get().cfg.show_date,
            date,
            "Entrée encore : retour en arrière"
        );
        // Un choix : on entre, on essaie, Échap ramène à la liste puis ferme.
        b.shell.set_open(Open::None);
        b.images(30, vec![]);
        b.s.get().cmds.push(Cmd::Search);
        b.images(40, vec![]);
        tape(&mut b, "/disposition");
        touche(&mut b, Key::Enter);
        for want in [1, 3, 2] {
            touche(&mut b, Key::ArrowDown);
            touche(&mut b, Key::Enter);
            assert!(b.s.get().cfg.layout() == want && b.shell.open == Open::Search)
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
        tape(&mut b, "animations calmes");
        touche(&mut b, Key::Enter);
        assert!(b.s.get().cfg.motion == crate::config::Moves::Calm);
    }
    /// Les mots se lisent à travers le verre, dans chaque thème, sur un fond d'écran tout noir comme tout blanc.
    #[test]
    fn verre_lisible() {
        use crate::theme::{PALETTES, ratio};
        let mut worst = std::collections::BTreeMap::<String, (f32, String)>::new();
        for tint in [0.0f32, 0.2, 0.45, 0.8, 1.0] {
            for p in &PALETTES {
                for dark in [true, false] {
                    for grey in [0u8, 30, 60, 90, 128, 160, 190, 225, 255] {
                        let c = Config {
                            tint,
                            ..Default::default()
                        };
                        let g = Theme::from_palette(p, dark)
                            .frost_over(Shell::density(&c, true, dark), grey as f32 / 255.0);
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
                                .entry(format!("{what} {tint}"))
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
        for layout in 0..4 {
            let mut b = Banc::new();
            b.s.get().cfg.set_layout(layout);
            b.images(60, vec![]);
            b.survole("a");
            assert!(b.shell.peek.on(), "disposition {layout} : l'aperçu s'ouvre");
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
                    assert!(wiped, "disposition {layout} : {shown:?} hors de {told:?}")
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
        // « Ne m'intéresse pas » : plus un mot.
        let mut b = Banc::new();
        b.s.get().share = Default::default();
        b.s.set(|c| {
            c.answer(crate::config::Step::Phone, crate::config::Answer::Never);
        });
        {
            let mut d = b.s.get();
            (d.drag.over, d.drag.pos) = (true, Some(pos2(800.0, 20.0)));
            d.drag.kind = crate::shelf::Kind::File;
        }
        b.images(90, vec![]);
        assert!(b.shell.pieces.shelf.aims.is_empty());
    }
    /// L'onglet Outils mène au téléphone, et l'allume.
    #[test]
    fn telephone_depuis_les_outils() {
        let mut b = Banc::new();
        b.s.get().share = Default::default();
        b.s.get().cfg.share = false;
        b.shell.hub_at(2);
        b.images(60, vec![]);
        let m = b.shell.seen(Slot::Pill).center_bottom() - vec2(0.0, 40.0);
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
        // Coupées dans les réglages, animations coupées, en pause : plus d'écoute.
        b.s.set(|c| c.rhythm = false);
        b.images(3, vec![]);
        assert!(!b.s.meter.wanted());
        b.s.set(|c| (c.rhythm, c.motion) = (true, Moves::Off));
        b.images(3, vec![]);
        assert!(!b.s.meter.wanted());
        b.s.set(|c| c.motion = Moves::Lively);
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
        b.s.get().cfg.hub_hover = true;
        b.laisse(60, vec![]);
        b.laisse(60, vec![egui::Event::PointerMoved(pos2(800.0, 30.0))]);
        assert!(b.shell.open == Open::Hub && b.shell.body[Slot::Pill].rect.done());
        b.laisse(60, vec![egui::Event::PointerGone]);
        assert!(
            b.shell.open == Open::None && b.shell.body[Slot::Pill].prog == 0.0,
            "le centre reste à l'écran"
        );
    }
    /// La souris arrive : l'encoche répond tout de suite, puis un seul clic lance un minuteur.
    #[test]
    fn encoche_au_survol() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg = Config {
                welcomed: true,
                hints: false,
                ..Config::default()
            };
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
            Open::Guide,
            Open::Calendar,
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
        b.shell.set_open(Open::Calendar);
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
    /// On lit, on essaie, on revient au même endroit, sans repasser par les menus.
    #[test]
    fn essayer_depuis_le_guide() {
        let mut b = Banc::new();
        let key = |k| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        b.shell.hub_at(5);
        b.images(5, vec![]);
        b.shell.set_open(Open::Guide);
        b.images(60, vec![]);
        // Un panneau essayé porte un retour au guide, et le guide garde le sien vers l'encoche.
        b.images(60, vec![key(Key::S)]);
        assert!(b.shell.open == Open::Sound && b.shell.has_back(Open::Sound));
        b.images(60, vec![key(Key::Escape)]);
        assert!(
            b.shell.open == Open::Guide
                && guide::KEYS[b.shell.pieces.guide.sel].0 == 'S'
                && b.s.get().cfg.tried == "S"
        );
        // Un simple interrupteur s'essaie sur place, et se défait de même.
        b.images(30, vec![key(Key::Z)]);
        assert!(b.shell.open == Open::Guide);
        b.images(30, vec![key(Key::K)]);
        assert!(b.shell.open == Open::Guide && b.s.get().store.timer.is_some());
        b.images(30, vec![key(Key::K)]);
        assert!(b.s.get().store.timer.is_none());
        // Un essai qui prend l'écran laisse un retour dans l'encoche, même barre cachée.
        b.shell.pieces.guide.sel = 0;
        b.images(60, vec![key(Key::V)]);
        b.shell.set_open(Open::None);
        {
            let mut d = b.s.get();
            (d.cfg.mode, d.cfg.pill_mode) = (Show::Hidden, Show::Hidden);
        }
        b.images(400, vec![]);
        assert!(
            b.shell.touring() && b.shell.body[Slot::Pill].rect.rect().bottom() > 10.0,
            "le retour reste à portée"
        );
        b.shell.set_open(Open::Guide);
        b.images(60, vec![]);
        assert!(guide::KEYS[b.shell.pieces.guide.sel].0 == 'V');
        // Quitté pour de bon, il ne laisse rien derrière lui.
        b.s.get().toast = None;
        b.shell.set_open(Open::None);
        b.images(200, vec![]);
        assert!(!b.shell.touring() && b.shell.body[Slot::Pill].rect.rect().bottom() < 1.0);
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
        b.shell.set_open(Open::Quick);
        b.images(60, vec![]);
        assert!(
            b.shell.open == Open::Quick && b.shell.body[Slot::Bubble].prog == 1.0,
            "les autres s'ouvrent toujours"
        );
        // Un autre panneau prend sa place pendant qu'il est encore à l'écran : celui qui s'en va retombe, sans plus de dégâts.
        ON.set("");
        b.shell.set_open(Open::Quick);
        b.images(60, vec![]);
        ON.set("Quick");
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
    /// Une page demande un code : l'encoche le propose, un clic le copie sans trace, et il s'en va.
    #[test]
    fn code_propose_a_la_connexion() {
        let mut b = Banc::new();
        let (tx, rx) = std::sync::mpsc::channel();
        *b.s.tx.lock().unwrap() = Some(tx);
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
        assert!(!b.shell.pieces.pill.alert(), "réglage éteint");
        b.s.get().cfg.vault = true;
        page(&mut b, "Boîte de réception");
        assert!(!b.shell.pieces.pill.alert());
        page(&mut b, "Sign in to GitHub");
        assert!(b.shell.pieces.pill.alert() && b.shell.open == Open::None);
        let click = |b: &mut Banc| {
            let c = b.shell.body[Slot::Pill].rect.rect().center();
            let press = |pressed| egui::Event::PointerButton {
                pos: c,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            b.images(1, vec![egui::Event::PointerMoved(c)]);
            b.images(1, vec![press(true)]);
            b.images(1, vec![press(false)]);
            b.images(30, vec![])
        };
        click(&mut b);
        let sent: Vec<Action> = rx.try_iter().collect();
        assert!(
            matches!(&sent[..], [Action::Secret(c)] if c.show().len() == 6),
            "{sent:?}"
        );
        b.s.get().toast = None;
        b.images(60, vec![]);
        assert!(!b.shell.pieces.pill.alert(), "une fois copié, il s'en va");
        // Deux comptes sur le même site : le coffre s'ouvre sur eux.
        page(&mut b, "Connexion : comptes Google");
        assert!(b.shell.pieces.pill.alert());
        click(&mut b);
        assert!(b.shell.open == Open::Codes);
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        b.images(5, vec![key(Key::ArrowDown, true)]);
        b.images(5, vec![key(Key::Enter, true)]);
        assert!(matches!(rx.try_iter().last(), Some(Action::Secret(_))));
        assert!(b.shell.open == Open::None);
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
            (d.cfg.welcomed, d.cfg.tray) = (true, true);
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
    /// Un réglage allumé qui n'a pas trouvé sa place est signalé, et seulement lui.
    #[test]
    fn manque_de_place_signale() {
        let mut b = Banc::new();
        assert!(b.s.get().squeezed.is_empty());
        {
            let mut d = b.s.get();
            d.cfg.info = Info::Bar;
            (d.stats.cpu, d.stats.ram) = ([0.5].into(), [0.5].into());
            d.windows = (0..12)
                .map(|i| Win {
                    id: i.to_string(),
                    title: "Fenêtre".into(),
                    app: i.to_string(),
                    ..Default::default()
                })
                .collect();
        }
        b.images(60, vec![]);
        assert!(
            !b.s.get().squeezed.is_empty(),
            "douze applications ne laissent pas de place aux mesures"
        );
        b.s.get().cfg.info = Info::Pill;
        b.images(60, vec![]);
        assert!(b.s.get().squeezed.is_empty());
    }
    #[test]
    fn une_bulle_fait_venir_sa_barre() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.preset(0);
            (d.cfg.mode, d.cfg.pill_mode) = (Show::Hidden, Show::Hidden);
        }
        b.images(60, vec![]);
        assert!(b.shell.vis[Band::Main].hidden, "rien à l'écran au repos");
        b.shell.set_open(Open::Quick);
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
        for i in 0..4 {
            {
                b.s.get().cfg.choose(i);
            }
            b.images(120, vec![]);
            assert!(b.shell.open == Open::Prefs);
            let (r, screen) = (b.shell.body[Slot::Bubble].rect.rect(), b.shell.width);
            assert!(
                (r.center().x - screen / 2.0).abs() < 1.0
                    && (r.center().y - b.shell.high / 2.0).abs() < 1.0,
                "préréglage {i} : {r:?}"
            );
            if let Some(o) = seen {
                assert!(
                    (o.min - r.min).length() < 1.0 && (o.max - r.max).length() < 1.0,
                    "préréglage {i} : {o:?} puis {r:?}"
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
            d.cfg.choose(crate::config::PRO);
            d.cfg.set_top_pinned(false);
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
        b.shell.hub_at(2);
        b.images(60, vec![]);
        let r = b.shell.seen(Slot::Pill);
        let at = pos2(r.right() - 220.0, r.top() + 112.0);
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
        assert!(d.cfg.discreet && !d.veiled());
        assert!(d.seen_by(vec!["obs".into()]) && d.veiled());
        d.unveil = true;
        assert!(!d.seen_by(vec!["obs".into()]) && !d.veiled());
        d.seen_by(vec!["obs".into(), "discord".into()]);
        assert!(d.veiled(), "un nouveau venu remet le masque");
        d.unveil = true;
        d.seen_by(vec![]);
        assert!(!d.veiled() && !d.unveil);
        d.cfg.discreet = false;
        d.seen_by(vec!["obs".into()]);
        assert!(!d.veiled());
    }
    /// Échap ferme pour de bon : la souris restée sur l'encoche ne la rouvre pas, un vrai retour si.
    #[test]
    fn echap_ne_rouvre_pas_au_survol() {
        let mut b = Banc::new();
        b.s.get().cfg.hub_hover = true;
        b.images(40, vec![]);
        let at = b.shell.seen(Slot::Pill).center();
        let on = || vec![egui::Event::PointerMoved(at)];
        b.shell.set_open(Open::Calendar);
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
    fn smart_stack_molette_fait_tourner_les_cartes() {
        let mut b = Banc::new();
        b.s.get().cfg.choose(crate::config::FLUID);
        b.s.get().cfg.studio = vec![Module::Media, Module::Weather];
        b.images(15, vec![]);
        assert_eq!(b.shell.v.cfg.studio_on(Side::Left), vec![Module::Media]);
        b.shell.now = 1.0;
        b.shell.obey(Ask::CycleWidget(Side::Left, Module::Media, 1));
        b.images(5, vec![]);
        assert_eq!(
            b.shell.v.cfg.studio_on(Side::Left),
            vec![Module::Perf],
            "un coup de molette sur Média bascule l'emplacement sur Performances"
        );
        // Un deuxième coup de molette saute Météo (déjà à droite) pour passer à IA sans jamais vider le côté droit.
        b.shell.now = 2.0;
        b.shell.obey(Ask::CycleWidget(Side::Left, Module::Perf, 1));
        b.images(5, vec![]);
        assert_eq!(b.shell.v.cfg.studio_on(Side::Left), vec![Module::Ai]);
        assert_eq!(
            b.shell.v.cfg.studio_on(Side::Right),
            vec![Module::Weather],
            "faire tourner la pile de gauche ne vole jamais le widget de droite"
        );
        // Sur Productivité Pro (5 widgets déjà posés), la molette fait tourner sans jamais réduire le nombre de widgets.
        b.s.get().cfg.choose(crate::config::PRO);
        b.images(10, vec![]);
        let before_n = b.shell.v.cfg.studio.len();
        b.shell.now = 3.0;
        b.shell.obey(Ask::CycleWidget(Side::Left, Module::Media, 1));
        b.images(5, vec![]);
        assert_eq!(b.shell.v.cfg.studio.len(), before_n);
        assert_eq!(
            b.shell.v.cfg.studio_on(Side::Right).len(),
            3,
            "les 3 widgets de droite restent intacts"
        );
        // Bandeau supérieur continu sur Façon Mac, mais dock bas toujours flottant.
        b.s.get().cfg.choose(crate::config::MAC);
        b.images(5, vec![]);
        assert!(b.shell.v.cfg.top_bar_continuous());
        assert_eq!(b.shell.strips().len(), 1);
        assert!(
            !b.shell.strips()[0].1,
            "seul le bandeau supérieur est continu"
        );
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
    #[test]
    fn touche_tenue_connue_apres_l_ouverture() {
        let mut b = Banc::new();
        b.s.get().cmds.push(Cmd::Switch);
        b.images(3, vec![]);
        assert!(b.shell.open == Open::Switch && !b.shell.pieces.switch.held);
        b.shell.super_held = true;
        b.images(2, vec![]);
        b.shell.super_held = false;
        b.images(2, vec![]);
        assert!(
            b.shell.open == Open::None,
            "relâcher la touche valide le choix"
        );
    }
    /// Le nom de l'application est en haut à gauche en deux barres : son étiquette sort du haut, elle aussi.
    #[test]
    fn etiquette_du_menu_du_bon_bord() {
        let mut b = Banc::new();
        {
            let mut d = b.s.get();
            d.cfg.set_layout(3);
            d.cfg.app_menu = true;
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
    /// En deux barres, l'aperçu d'un bouton du haut sort du haut, et s'efface seul quand la souris s'en va.
    #[test]
    fn apercu_du_bon_bord() {
        let mut b = Banc::new();
        b.s.get().cfg.set_layout(3);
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
            d.cfg.set_layout(1);
            d.cfg.mode = Show::Dodge;
            d.cfg.edge = Edge::Wide;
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
    /// Souris lancée contre le bas de l'écran : le clic atteint l'icône au-dessus. En haut, le bord reste libre.
    #[test]
    fn clic_au_bord_de_l_ecran() {
        for (layout, low) in [(1, true), (2, true), (0, false)] {
            let mut b = Banc::new();
            b.s.get().cfg.set_layout(layout);
            b.images(60, vec![]);
            let m = pos2(b.icone("a").x, if low { 899.0 } else { 1.0 });
            assert_eq!(b.shell.regions().iter().any(|r| r.contains(m)), low);
            assert_eq!(b.shell.item_at(m).is_some_and(|i| i.key == "a"), low);
            let click = |pressed| egui::Event::PointerButton {
                pos: m,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            b.images(3, vec![egui::Event::PointerMoved(m)]);
            b.images(2, vec![click(true)]);
            b.images(2, vec![click(false)]);
            assert_eq!(b.shell.open == Open::App, low, "disposition {layout}");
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
        b.images(240, vec![]);
        // Le message « Micro coupé » passe, puis plus rien : personne n'écoute.
        std::thread::sleep(std::time::Duration::from_millis(2300));
        b.images(90, vec![]);
        assert!((w(&b) - rest).abs() < 1.0);
        b.s.get().status.cam_by = vec!["pipewire".into()];
        b.images(60, vec![]);
        assert!(w(&b) > rest + 60.0);
    }
    /// Un assistant lit : la pilule s'élargit pour le dire, puis reprend sa taille sans qu'on la réveille.
    #[test]
    fn lecture_d_un_assistant_dans_la_pilule() {
        let mut b = Banc::new();
        let w = |b: &Banc| b.shell.body[Slot::Pill].rect.rect().width();
        let rest = w(&b);
        (b.s.get().cfg.mcp, b.s.get().cfg.mcp_allow) = (true, vec![Reach::Files, Reach::Clip]);
        let ask = |b: &Banc, tool: &str| {
            crate::mcp::answer(
                &b.s,
                &format!(r#"{{"who":"claude-code","tool":"{tool}","args":{{}}}}"#),
            )
        };
        // Refusé ou sans réponse : rien n'a été lu, rien ne se montre.
        ask(&b, "notes");
        b.images(60, vec![]);
        assert!((w(&b) - rest).abs() < 1.0);
        b.s.get().clips = ["bonjour"].map(ClipEntry::from).into();
        ask(&b, "presse_papiers");
        b.images(60, vec![]);
        assert!(w(&b) > rest + 100.0 && b.shell.pieces.pill.alert());
        std::thread::sleep(std::time::Duration::from_millis(6100));
        b.images(90, vec![]);
        assert!((w(&b) - rest).abs() < 1.0 && !b.shell.pieces.pill.alert());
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
        let c = b.shell.peek.area().unwrap().center();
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
            d.cfg.choose(crate::config::MAC);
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
            art: String::new(),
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
        for o in [Open::Net, Open::Bluetooth, Open::Power, Open::Sound] {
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
            b.shell.set_open(Open::Calendar);
            b.images(60, vec![]);
            let r = b.shell.body[Slot::Pill].rect.rect();
            // La corbeille, ou le cadenas, au bout de la première ligne.
            let weeks = {
                let (lead, n) = month_days(day.year(), day.month());
                (lead + n).div_ceil(7) as f32
            };
            let at = pos2(
                r.right() - 30.0,
                r.top() + 84.0 + 38.0 * weeks + 36.0 + 16.0,
            );
            b.clic(at);
            b.images(20, vec![]);
            // Il s'efface tout de suite, et le message propose de le remettre ; en lecture seule, la ligne s'explique.
            assert_eq!(b.s.get().store.gone.len(), gone as usize);
            assert_eq!(b.s.undo(), gone);
            assert!(b.s.get().store.gone.is_empty() && b.s.get().agenda.len() == 1);
            assert_eq!(b.shell.pieces.calendar.back(), !gone);
            b.s.get().toast = None;
            b.shell.set_open(Open::None);
            b.images(60, vec![]);
        }
    }
    /// Widget Studio : ouverture, activation des îlots modulaires, rendu sans chevauchement et réorganisation.
    #[test]
    fn widget_studio_ilots_modulaires() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
        b.s.get().stats.gpu = Some(0.32);
        b.s.get().media = Some(Media {
            title: "Clair de lune".into(),
            playing: true,
            ..Default::default()
        });
        b.shell.set_open(Open::Studio);
        b.images(40, vec![]);
        assert_eq!(b.shell.open, Open::Studio);
        b.s.set(studio::apply_modular);
        b.images(40, vec![]);
        assert!(b.shell.v.cfg.studio.len() >= 3 && b.shell.v.cfg.side_top());
        // Tous les 6 modules se rendent proprement dans l'îlot de gauche sans chevaucher l'encoche.
        b.s.set(|c| c.studio = Module::ALL.to_vec());
        b.shell.set_open(Open::None);
        b.images(60, vec![]);
        let left = b.shell.seen(Slot::Meters);
        let pill = b.shell.seen(Slot::Pill);
        let right = b.shell.seen(Slot::Status);
        assert!(left.width() > 40.0);
        assert!(!left.shrink(0.5).intersects(pill.shrink(0.5)));
        assert!(!pill.shrink(0.5).intersects(right.shrink(0.5)));
    }
    /// Par défaut la barre est toujours visible, et ne s'efface que devant un plein écran (jeu ou vidéo).
    #[test]
    fn toujours_visible_sauf_plein_ecran() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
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
    /// Toujours, Auto, Cachée : la place réservée en bas et en haut suit dès l'image du réglage, dans tous les sens.
    #[test]
    fn place_reservee_suit_le_reglage() {
        let mut b = Banc::new();
        b.s.get().cfg.choose(crate::config::PRO);
        b.images(30, vec![]);
        assert_eq!(b.shell.reserves(), (true, true));
        let all = [Show::Fixed, Show::Dodge, Show::Hidden];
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
        // Tout cacher rend aussi la place ; une seule barre n'a qu'un bord.
        {
            let mut d = b.s.get();
            (d.cfg.mode, d.cfg.pill_mode, d.zen) = (Show::Fixed, Show::Fixed, true);
        }
        b.images(1, vec![]);
        assert_eq!(b.shell.reserves(), (false, false));
        {
            let mut d = b.s.get();
            d.zen = false;
            d.cfg.set_layout(2);
        }
        b.images(1, vec![]);
        assert_eq!(b.shell.reserves(), (true, false));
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
    /// Répartition Gauche/Droite adaptative, réorganisation directe sur la barre et mini-panneau IA.
    #[test]
    fn repartition_widgets_edition_et_panneau_ia() {
        let mut b = Banc::new();
        b.s.get().cfg.welcomed = true;
        b.s.set(|c| {
            studio::apply_modular(c);
            c.studio = Module::ALL.to_vec();
        });
        b.images(60, vec![]);
        // Média à gauche, Perf/Météo/IA/etc. répartis à droite sans chevauchement avec l'encoche.
        assert_eq!(b.shell.v.cfg.studio_on(Side::Left), vec![Module::Media]);
        assert!(b.shell.v.cfg.studio_on(Side::Right).contains(&Module::Perf));
        assert!(!b.shell.pieces.status.shown_right.is_empty());
        let left = b.shell.seen(Slot::Meters);
        let pill = b.shell.seen(Slot::Pill);
        let right = b.shell.seen(Slot::Status);
        assert!(!left.shrink(0.5).intersects(pill.shrink(0.5)));
        assert!(!pill.shrink(0.5).intersects(right.shrink(0.5)));
        // Mode édition directe + déplacement d'un widget vers la gauche.
        b.shell.obey(Ask::EditWidgets(true));
        b.images(10, vec![]);
        assert!(b.shell.edit_widgets);
        b.shell
            .obey(Ask::MoveWidget(Module::Perf, Side::Left, None));
        b.images(10, vec![]);
        assert!(b.shell.v.cfg.studio_on(Side::Left).contains(&Module::Perf));
        b.shell.obey(Ask::EditWidgets(false));
        // Ouverture du mini-panneau ✨ IA à 2 onglets.
        b.shell.obey(Ask::Ai(Slot::Status));
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Ai);
        // Ouverture du mini-panneau Temps d'écran par catégorie.
        b.shell.obey(Ask::Screen(Slot::Status));
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Screen);
    }
}
