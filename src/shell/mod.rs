//! La barre : des îlots, une pilule au centre, et des panneaux qui naissent des îlots.
mod extras;
pub(crate) use extras::EAR;
pub(crate) mod guide;
mod panels;
mod pill;
mod place;
pub(crate) mod search;
mod welcome;
use crate::{guard::{self, Retry}, icons as ic, services::*, state::*, theme::*, ui::*};
pub(crate) use crate::{state::Event, theme::Theme};
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};
use egui::*;
use std::{collections::HashSet, sync::Arc, time::{Duration, Instant}};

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
enum Band { Main, Top }
#[derive(Default)]
struct Bands([Vis; 2]);
impl std::ops::Index<Band> for Bands { type Output = Vis; fn index(&self, b: Band) -> &Vis { &self.0[b as usize] } }
impl std::ops::IndexMut<Band> for Bands { fn index_mut(&mut self, b: Band) -> &mut Vis { &mut self.0[b as usize] } }
/// Une valeur par îlot.
struct Slots<T>([T; 5]);
impl<T> std::ops::Index<Slot> for Slots<T> { type Output = T; fn index(&self, s: Slot) -> &T { &self.0[s as usize] } }
impl<T> std::ops::IndexMut<Slot> for Slots<T> { fn index_mut(&mut self, s: Slot) -> &mut T { &mut self.0[s as usize] } }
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
    fn new() -> Body { Body { rect: SpringRect::new(Rect::from_center_size(Pos2::ZERO, vec2(1.0, 1.0))), shown: Open::None, prog: 0.0, low: false, set: false, gone: false, due: 0.0, near: None, lift: [Spring::new(0.0); 2], falls: Retry::new(), back: 0.0 } }
}

/// Présence d'un bord : caché, appelé, et depuis quand.
#[derive(Clone, Copy, Default)]
struct Vis { summoned: bool, hidden: bool, edge_since: Option<f64>, away_since: Option<f64>, grace: f64 }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Open { None, Search, Switch, Clip, Hub, Quick, Calendar, Monitor, Prefs, App, Tray, Sound, Music, Guide, Layout, Desks, Welcome }
impl Open {
    /// D'où il s'ouvre. La pilule se transforme ; une bulle sort de la barre, qui reste utilisable.
    fn slot(self) -> Option<Slot> {
        match self {
            Open::None => None,
            Open::Monitor | Open::Quick | Open::Prefs | Open::Tray | Open::Sound | Open::App | Open::Desks | Open::Welcome => Some(Slot::Bubble),
            Open::Search | Open::Switch | Open::Clip | Open::Hub | Open::Calendar | Open::Music | Open::Guide | Open::Layout => Some(Slot::Pill),
        }
    }
}

/// Ce que montre l'îlot de gauche : le nom de l'application au premier plan, ou une mesure.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Word { Front, Meter(Meter) }

/// Instantané de l'état partagé, pris une fois par image.
#[derive(Default)]
pub(crate) struct View {
    cfg: Config,
    st: Status,
    desktop: bool, blur: bool, windows: Vec<Win>,
    tray: Vec<Tray>,
    menu: Option<(String, Vec<MenuItem>)>,
    badges: std::collections::HashMap<String, Badge>,
    desks: Vec<(String, String, bool)>,
    streams: Vec<Stream>,
    outputs: Vec<(String, String, bool)>,
    media: Option<Media>,
    media_pos: (f64, Option<Instant>),
    lyric: Option<(String, f64)>,
    lyrics: Arc<Vec<(f64, String)>>,
    lyric_state: u8,
    notifs: Vec<Notif>,
    notif_seq: u64,
    weather: Option<Weather>,
    weather_err: Option<String>,
    apps: Arc<Vec<App>>,
    todos: Vec<Todo>,
    events: Vec<Event>, // les siens et ceux des agendas en ligne
    mine: Vec<Event>,
    agenda: Arc<Vec<Event>>,
    busy_days: HashSet<NaiveDate>,
    stash: Vec<std::path::PathBuf>,
    timer: Option<Timer>,
    toast: Option<(String, Instant)>,
    drag: bool,
    drag_pos: Option<Pos2>,
    awake: bool,
    quiet: bool,
    edge: [bool; 2],
    zen: bool,
    edge_hit: [bool; 2],
    edge_held: [bool; 2],
    edge_kwin: bool,
    cpu: Vec<f32>,
    ram: Vec<f32>,
    down: Vec<f32>,
    up: Vec<f32>,
    alert: Option<(&'static str, f32)>,
}

pub struct Shell {
    pub(crate) s: S,
    pub(crate) hunt: Latest<Vec<crate::index::Hit>>, // recherche de fichiers, à part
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
    leave_since: Option<f64>,
    pub(crate) pill: pill::PillState,
    pub(crate) search: search::SearchState,
    pub(crate) cal: panels::CalState,
    pub(crate) todo_input: String,
    pub super_held: bool,
    /// Plusieurs barres : laquelle, sur quel écran, et si les ordres sont pour elle.
    pub id: usize,
    pub screen: String,
    pub lead: bool,
    pub(crate) held_open: bool,
    held_until: f64,
    active: Option<String>,
    focus_seen: bool,
    pub quit: bool,
    prefs: Option<crate::tools::Prefs>,
    /// La barre est appelée par le curseur alors qu'une fenêtre la recouvre.
    vis: Bands,
    app_key: String,
    /// Volume réglé à la molette sur une icône : anneau montré un instant.
    vol_ring: Option<(String, f64)>,
    outs: bool,
    anim: std::collections::HashMap<String, extras::Anim>,
    gen_: u64,
    brim: f32,                      // bas du verre à cet instant : les pieds de panneau s'y tiennent
    hinge: Vec2,                    // l'heure dans la pilule, depuis le milieu de son bord
    veil: f32,                      // rien de la ligne d'onglets ne se montre à gauche d'ici
    left: Option<(Open, f64)>,      // panneau quitté pour un autre, et quand
    left_tab: Option<(usize, f64, f32)>, // onglet quitté, quand, et de quel côté il sort
    glide: Option<SpringRect>,
    pub(crate) peek: extras::Peek,
    hello: welcome::Hello, // l'accueil et les astuces
    now: f64,
    menu_id: String,
    menu_app: Option<Tray>, // le menu montré est celui d'une application, pas d'une icône de notification
    front: String,          // dernière fenêtre active
    menu_path: Vec<i32>,
    shown_w: Vec<(Word, f32)>,
    sound_sel: i32,
    hub_tab: usize,
    back: Open, // panneau qui offre un retour
    trail: Vec<Open>, // par où il est passé : l'encoche, le guide
    guide_sel: usize,
    tour: f64, // essai en cours depuis le guide : l'encoche propose d'y revenir jusqu'à cet instant
    trying: bool,
    squeezed: Vec<String>,
    lost: Vec<Meter>, // mesures sans place dans la barre
    wave: f64,        // début de l'arrivée des cartes
    wave_from: Vec2,  // d'où elles arrivent
    day_sel: Option<NaiveDate>,
    ticked: Option<(String, f64)>,
    recents: Arc<std::sync::Mutex<Vec<std::path::PathBuf>>>,
    drag_app: Option<(String, f64)>,
    spin: f32,
    width: f32,
    want: u8,
    glass: crate::glass::Glass,
    pub full: Option<Rect>, // l'écran entier, quand la fenêtre n'en couvre qu'une bande
    pub panes: Vec<(Rect, f32)>, // verres de cette image : le compositeur floute derrière
    tray_max: usize,   // icônes de notification qui tiennent à côté de l'encoche
    by_key: bool, // panneau central ouvert au clavier : il attend la souris ou Échap
    dial: f32,
    lyric_at: Option<Spring>,
    was: (Open, usize), // panneau et onglet de l'image précédente
    fallen: Open,       // panneau tombé sur une erreur : il se referme sans être redessiné
    gauged: Vec<Meter>, // mesures qui ont la place pour leur courbe ou leur anneau
}

impl Drop for Shell {
    /// Son écran a été débranché : plus personne n'y regarde les mesures.
    fn drop(&mut self) { self.s.get().look(self.id, |l| *l = Default::default()) }
}
impl Shell {
    pub fn new(ctx: &Context, s: S) -> Shell {
        install_fonts(ctx);
        let t = Self::target(&s);
        t.apply(ctx);
        Shell {
            img: Images::new(ctx), hunt: Latest::new(ctx), s, t, from: t, to: t, fade: 1.0, v: View::default(), open: Open::None, body: Slots(std::array::from_fn(|_| Body::new())),
            first: true, hover_since: None, leave_since: None, pill: Default::default(), search: Default::default(), cal: Default::default(), todo_input: String::new(),
            id: 0, screen: String::new(), lead: true, super_held: false, held_open: false, held_until: 0.0, active: None, focus_seen: false, quit: false, prefs: None, vis: Default::default(), app_key: String::new(), vol_ring: None, outs: false,
            anim: Default::default(), gen_: 0, brim: 0.0, veil: f32::NEG_INFINITY, hinge: vec2(0.0, H / 2.0), left: None, left_tab: None, glide: None, peek: Default::default(), hello: Default::default(), now: 0.0, menu_id: String::new(), menu_app: None, front: String::new(), menu_path: vec![], shown_w: vec![], sound_sel: 0, hub_tab: 0, back: Open::None, trail: vec![], guide_sel: 0, tour: 0.0, trying: false, squeezed: vec![], lost: vec![], wave: -9.0, wave_from: Vec2::ZERO, day_sel: None, ticked: None, recents: Default::default(), drag_app: None, spin: 0.0, width: 1280.0, want: 0, panes: vec![], glass: Default::default(), full: None, tray_max: 10, by_key: false, dial: 0.0, lyric_at: None,
            was: (Open::None, 0), fallen: Open::None, gauged: vec![],
        }
    }
    pub(crate) fn target(s: &S) -> Theme {
        let t = crate::tools::theme(s);
        let d = s.get();
        if !d.cfg.frost { return t }
        // Le verre liquide apporte lui-même son fond : sans flou du bureau aussi, il peut rester clair.
        let k = Self::density(&d.cfg, d.blur || d.wall.is_some(), t.dark);
        t.frost_over(k, d.wall.as_ref().map_or(0.5, |w| w.luma))
    }
    /// Toujours assez dense pour lire dessus ; sans flou derrière, le fond devient presque plein.
    fn density(c: &Config, blur: bool, dark: bool) -> f32 { let k = if dark { 0.45 } else { 0.54 } + if dark { 0.47 } else { 0.38 } * c.tint.clamp(0.0, 1.0); if blur { k } else { k.max(0.95) } }
    /// Fond d'un îlot ou d'un panneau, dans la matière choisie.
    fn plate(&mut self, p: &Painter, n: usize, r: Rect, to: Rect, radius: f32, skin: &Theme, lift: f32) {
        if !self.v.cfg.frost { return island(p, r, radius, skin, lift) }
        let c = self.clear(p.ctx(), n, to);
        if p.opacity() > 0.3 && c < 1.0 { self.panes.push((r, radius.min(r.height() / 2.0))) }
        if !self.glass.ready() { return island(p, r, radius, skin, lift) }
        shade(p, r, radius, skin.dark, lift, c);
        self.glass.paint(p, r, radius, self.whole(p.ctx()), c);
        crate::glass::tint(p, r, radius, self.dense(skin.bg, c));
        rim(p, r, CornerRadius::same(radius.min(r.height() / 2.0) as u8), skin.dark);
    }
    fn whole(&self, ctx: &Context) -> Rect { self.full.unwrap_or_else(|| ctx.viewport_rect()) }
    /// Sans flou du bureau, une fenêtre passée dessous se lirait à travers la teinte.
    fn dense(&self, bg: Color32, clear: f32) -> Color32 { if self.v.blur { bg } else { bg.lerp_to_gamma(crate::tools::theme(&self.s).bg, 1.0 - clear) } }
    /// 1 : rien que le fond d'écran derrière `r`, que le verre peut dessiner ; 0 : une fenêtre, au bureau de la flouter.
    fn clear(&self, ctx: &Context, n: usize, r: Rect) -> f32 {
        if !self.glass.ready() { return 0.0 }
        let (o, z) = (self.whole(ctx).min, self.v.cfg.zoom());
        let over = self.v.windows.iter().filter(|w| self.here(w)).any(|w| w.area.is_some_and(|[x, y, w, h]| Rect::from_min_size(o + vec2(x as f32, y as f32) / z, vec2(w as f32, h as f32) / z).intersects(r)));
        fade(ctx, Id::unique(("verre", n)), !over, 0.25)
    }
    /// Contours visibles : sous Windows, le reste de la fenêtre laisse passer les clics.
    pub fn islands(&self) -> Vec<(Rect, f32)> {
        let mut v: Vec<(Rect, f32)> = Slot::ALL.into_iter().map(|i| (self.seen(i), lerp(24.0..=R_PANEL, self.body[i].prog))).collect();
        v.extend(self.peek.painted().map(|r| (self.on(r, self.peek.low), 18.0)));
        v.extend(self.strips().into_iter().map(|(r, low)| (self.on(r, low), 0.0)));
        v.retain(|r| r.0.width() > 2.0 && r.0.height() > 9.0 && r.0.bottom() > 0.0 && r.0.top() < self.pill.screen_h);
        v
    }
    #[cfg(target_os = "linux")]
    /// Zones qui reçoivent la souris ; plein écran quand un panneau attend un clic extérieur.
    pub fn regions(&self) -> Vec<Rect> {
        if self.modal() { return vec![Rect::from_min_size(Pos2::ZERO, vec2(16000.0, 16000.0))] }
        let mut v: Vec<Rect> = Slot::ALL.into_iter().filter(|i| *i != Slot::Bubble || self.body[Slot::Bubble].prog > 0.0).map(|i| (i, self.seen(i))).filter(|(_, r)| r.bottom() > 0.0 && r.top() < self.pill.screen_h).map(|(i, r)| self.reach(r, i)).collect();
        if let Some(r) = self.peek.area() { v.push(self.on(r.with_min_y(self.band(self.peek.low) - 6.0), self.peek.low)) }
        // Barre cachée : deux pixels au bord suffisent à la rappeler.
        // KWin s'en charge s'il le peut : aucun clic volé aux onglets d'un navigateur.
        for (g, i) in [(Band::Main, Slot::Dock), (Band::Top, Slot::Pill)] {
            if (self.vis[g].hidden && (!self.v.edge_kwin || self.staged(g).is_some()) && self.v.cfg.edge != Edge::Never) || self.vis[g].summoned { v.push(self.on(Rect::from_min_size(Pos2::ZERO, vec2(16000.0, 2.0)), self.low(i))) }
        }
        v.extend(self.strips().into_iter().map(|(r, low)| self.on(r, low)));
        v
    }
    /// Bord d'un îlot. Une bulle sort du même bord que l'îlot qui l'appelle.
    fn low(&self, i: Slot) -> bool { self.v.cfg.low(if i == Slot::Bubble { self.anchor(if self.opened() == Some(i) { self.open } else { self.body[Slot::Bubble].shown }) } else { i }) }
    /// En bas, une zone cliquable descend jusqu'au bord de l'écran : la souris lancée contre lui tombe juste.
    /// En haut, non : ce bord appartient aux onglets des navigateurs.
    fn reach(&self, r: Rect, i: Slot) -> Rect { if i != Slot::Bubble && self.low(i) && self.body[i].prog == 0.0 { r.with_max_y(r.bottom().max(self.pill.screen_h)) } else { r } }
    /// Îlot d'où sort la bulle d'un panneau ; la pilule quand les boutons sont rangés dedans.
    fn anchor(&self, o: Open) -> Slot { match o { Open::App | Open::Desks => Slot::Dock, Open::Monitor => Slot::Meters, Open::Tray if self.menu_app.is_some() => Slot::Meters, _ if self.v.cfg.status_in_pill() => Slot::Pill, _ => Slot::Status } }
    /// Groupe de présence d'un bord.
    fn side(&self, low: bool) -> Band { if self.v.cfg.split && !low { Band::Top } else { Band::Main } }
    fn vis_of(&self, i: Slot) -> &Vis { &self.vis[self.side(self.low(i))] }
    fn bar_h(&self) -> f32 { self.v.cfg.bar_h() }
    /// Hauteur des îlots d'un bord : seule la barre des tâches peut être épaisse.
    fn row_h(&self, low: bool) -> f32 { if self.side(low) == Band::Top { H } else { self.bar_h() } }
    /// Bande occupée par les îlots d'un bord, marges comprises.
    fn band(&self, low: bool) -> f32 { self.row_h(low) + 12.0 }
    /// Côté d'une case d'application.
    fn unit(&self) -> f32 { if self.bar_h() > 40.0 { 46.0 } else { 34.0 } }
    /// Fonds continus, un par bord garni, si les îlots sont réunis en barre pleine. Ils suivent leur glissement.
    fn strips(&self) -> Vec<(Rect, bool)> {
        let c = &self.v.cfg;
        if !c.solid { return vec![] }
        let top = if c.status_top() { Some(Slot::Status) } else if c.side_top() { Some(Slot::Meters) } else { None };
        std::iter::once(Slot::Dock).chain(top).filter_map(|i| {
            let (low, y) = (self.low(i), self.body[i].rect.rect().top() - Y);
            (y > -self.band(low)).then(|| (Rect::from_min_size(pos2(0.0, y), vec2(self.width, self.band(low))), low))
        }).collect()
    }
    /// D'où sort la bulle d'un panneau.
    fn pop_x(&self, o: Open) -> f32 {
        match o {
            Open::App => self.anim.iter().find(|a| a.0.split('/').next() == Some(self.app_key.as_str()) || a.0.starts_with(&self.app_key)).map_or(self.body[Slot::Dock].rect.rect().center().x, |a| self.body[Slot::Dock].rect.rect().left() + a.1.x.x + self.unit() / 2.0),
            // Au-dessus des points, à droite des icônes.
            Open::Desks => { let r = self.body[Slot::Dock].rect.rect(); if self.v.desks.len() > 1 { r.right() - self.desks_width() / 2.0 } else { r.center().x } }
            Open::Tray if self.menu_app.is_some() => self.body[Slot::Meters].rect.rect().left() + 150.0,
            _ => self.body[self.anchor(o)].rect.rect().center().x,
        }
    }
    fn modal(&self) -> bool { !matches!(self.open, Open::None | Open::Hub | Open::Welcome) || self.by_key }
    /// Vrai tant qu'un panneau est ouvert ou se referme (hôte Windows : fenêtre agrandie).
    pub fn expanded(&self) -> bool { self.open != Open::None || self.body.0.iter().any(|b| !b.rect.done()) || self.pill.tall || self.peek.visible() }
    /// Barre toujours visible : elle réserve sa place, les fenêtres s'arrêtent dessous.
    pub fn fixed(&self) -> bool { self.v.cfg.mode == Show::Fixed }
    /// La pilule prend la forme d'une encoche soudée au bord.
    pub fn notched(&self) -> bool { self.v.cfg.notch && !self.v.cfg.fused() }
    pub fn keyboard(&self) -> bool { self.modal() || (self.open == Open::Hub && self.pill.typing) }

    pub fn set_open(&mut self, o: Open) {
        if o == self.open { return }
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
        if o == Open::Guide || (o == Open::None && self.open == Open::Guide && !self.trying) { self.tour = 0.0 }
        self.open = o;
        if o != Open::None { self.fallen = Open::None }
        self.by_key = false;
        self.focus_seen = false;
        self.leave_since = None;
        self.hover_since = None;
        self.pill.typing = false;
        if o != Open::None { self.greet(o) }
        if let Some(i) = o.slot() {
            // La recherche, le presse-papiers et les fenêtres repartent de zéro : ce qu'ils montraient n'existe déjà plus.
            let was = self.body[i].shown;
            self.left = (was != Open::None && was != o && self.body[i].prog > 0.3 && !matches!(o, Open::Search | Open::Switch | Open::Clip)).then_some((was, self.now));
            self.body[i].shown = o; (self.wave, self.wave_from) = (self.now + 0.02, vec2(0.0, 16.0));
        }
        match o {
            Open::Search | Open::Switch | Open::Clip => {
                self.search.reset();
                if o == Open::Search {
                    { let mut d = self.s.get(); d.store.opens = d.store.opens.wrapping_add(1); }
                    let s = self.s.clone();
                    spawn("index", move || reindex(&s));
                    let s = self.s.clone();
                    spawn("fichiers", move || peek(&s));
                }
            }
            Open::Calendar => { self.cal = Default::default(); crate::agendas::look(&self.s) }
            Open::Hub => { self.day_sel = None; crate::agendas::look(&self.s); let s = self.s.clone(); spawn("fichiers", move || peek(&s)) }
            Open::App => {
                // Lus à part : un gros historique ou un disque réseau muet ne figent rien. Un nouveau panneau, un nouveau casier.
                self.recents = Default::default();
                if let Some(a) = self.app_item().and_then(|i| i.app) {
                    let (s, slot) = (self.s.clone(), self.recents.clone());
                    spawn("recents", move || { let v = crate::sys::recents(&a); if !v.is_empty() { *slot.lock().unwrap() = v; s.update(|_| true) } });
                }
            }
            Open::Sound => self.sound_sel = 0,
            Open::Music => self.lyric_at = None,
            Open::Prefs => self.prefs = Some(crate::tools::Prefs::new(&self.s)),
            _ => {}
        }
        self.s.get().look(self.id, |l| l.1 = o == Open::Quick);
        self.s.poke();
    }
    /// Arrivée en cascade : la n-ième carte part un peu après la précédente.
    fn rise(&self, ui: &mut Ui, base: f32, r: Rect, n: usize) -> (Rect, Painter) {
        let pace = pace();
        let k = if pace.kind == Motion::Off { 1.0 } else { (((self.now - self.wave) as f32 * pace.speed - n as f32 * 0.022) / 0.30).clamp(0.0, 1.0) };
        let e = ease(k);
        if k < 1.0 { ui.ctx().request_repaint() }
        ui.set_opacity(base * e);
        (if pace.kind == Motion::Calm { r } else { r.translate(self.wave_from * (1.0 - e)) }, ui.painter().clone())
    }
    /// Ce qui part, de 0 (encore là) à 1 (parti). Rien d'autre ne commence tant qu'il n'a pas presque fini.
    fn leaving(&self, ui: &Ui, since: f64) -> f32 {
        let k = if pace().kind == Motion::Off { 1.0 } else { ((self.now - since) as f32 * pace().speed / LEAVE).clamp(0.0, 1.0) };
        if k < 1.0 { ui.ctx().request_repaint() }
        k
    }
    fn set_tab(&mut self, i: usize) {
        if i == self.hub_tab || i > 5 { return }
        let side = if i > self.hub_tab { 1.0 } else { -1.0 };
        self.left_tab = Some((self.hub_tab, self.now, side));
        (self.wave, self.wave_from) = (self.now + 0.07, vec2(32.0 * side, 0.0));
        self.hub_tab = i;
        // Le champ de saisie appartient à l'onglet quitté.
        self.pill.typing = false;
    }
    /// Les mesures du PC, là où l'utilisateur les a rangées.
    fn monitor(&mut self) {
        if !self.v.cfg.info_in_pill() { self.toggle(Open::Monitor) } else { self.hub_at(3) }
    }
    /// Ouvre le panneau central sur un onglet, sans attendre la souris ; un second appel le referme.
    fn hub_at(&mut self, tab: usize) {
        if self.open == Open::Hub && self.hub_tab != tab { return self.set_tab(tab) }
        self.hub_tab = tab;
        self.toggle(Open::Hub);
        self.by_key = self.open == Open::Hub;
    }
    /// Retour au panneau d'avant : l'encoche, sur l'onglet quitté, ou le guide, sur la fonction essayée.
    fn go_back(&mut self) {
        let (day, mut trail) = (self.day_sel, std::mem::take(&mut self.trail));
        let to = trail.pop().unwrap_or(Open::Hub);
        self.set_open(to);
        if to == Open::Hub { (self.by_key, self.day_sel) = (true, day) }
        self.back = if trail.is_empty() { Open::None } else { to };
        self.trail = trail;
    }
    /// Une fonction du guide est à l'essai, guide refermé.
    fn touring(&self) -> bool { self.open == Open::None && self.now < self.tour }
    fn has_back(&self, o: Open) -> bool { o != Open::None && self.back == o }
    fn toggle(&mut self, o: Open) { self.set_open(if self.open == o { Open::None } else { o }) }

    /// Îlot dont un panneau est ouvert.
    fn opened(&self) -> Option<Slot> { self.open.slot() }

    fn snapshot(&mut self) {
        let mut d = self.s.get();
        // Déposé sur une icône : ouvrir avec cette application.
        if self.lead && !d.drops.is_empty() && let Some(m) = d.drop_pos.take() && let Some(a) = self.app_at(m) {
            self.s.act(Action::Launch(Box::new(a.with_files(&std::mem::take(&mut d.drops)))));
        }
        let v = &mut self.v;
        v.alert = d.stats.alert;
        set_pace(d.cfg.pace(d.still));
        let turned = v.cfg != d.cfg || v.zen != d.zen;
        if v.cfg != d.cfg { v.cfg = d.cfg.clone() }
        if v.st != d.status { v.st = d.status.clone() }
        v.desktop = d.desktop;
        v.blur = d.blur;
        if v.windows != d.windows { v.windows = d.windows.clone() }
        if v.tray != d.tray { v.tray = d.tray.clone() }
        if v.menu != d.menu { v.menu = d.menu.clone() }
        if v.badges != d.badges { v.badges = d.badges.clone() }
        let cur = |v: &[(String, String, bool)]| v.iter().find(|x| x.2).map(|x| x.0.clone());
        let moved = !v.desks.is_empty() && cur(&v.desks) != cur(&d.desks) && d.desks.len() > 1;
        if v.desks != d.desks { v.desks = d.desks.clone() }
        if v.streams != d.streams { v.streams = d.streams.clone() }
        if v.outputs != d.outputs { v.outputs = d.outputs.clone() }
        v.media = d.media.clone();
        // « Artiste - Titre (Official Video) » → un titre lisible.
        if let Some(m) = &mut v.media { let (a, t) = clean_song(&m.artist, &m.title); if !t.is_empty() { (m.artist, m.title) = (a, t) } }
        v.media_pos = d.media_pos;
        let pos = d.media_pos.0 + d.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let i = d.lyrics.partition_point(|l| l.0 <= pos);
        (v.lyrics, v.lyric_state) = (d.lyrics.clone(), d.lyric_state);
        v.lyric = (i > 0).then(|| (d.lyrics[i - 1].1.clone(), d.lyrics.get(i).map_or(5.0, |n| n.0 - pos)));
        if v.notif_seq != d.notif_seq || v.notifs.len() != d.notifs.len() { v.notifs = d.notifs.clone() }
        v.notif_seq = d.notif_seq;
        v.weather = d.weather.clone();
        v.weather_err = d.weather_err.clone();
        v.apps = d.apps.clone();
        v.todos = d.store.todos.clone();
        // Réunis seulement quand l'un des deux change, pas à chaque image.
        if v.mine != d.store.events || !Arc::ptr_eq(&v.agenda, &d.agenda) {
            (v.mine, v.agenda) = (d.store.events.clone(), d.agenda.clone());
            v.events = v.mine.iter().chain(v.agenda.iter()).cloned().collect();
            v.events.sort_by_key(|e| e.at);
            v.busy_days = v.events.iter().flat_map(|e| { let (a, b) = e.span(); a.iter_days().take_while(move |d| *d <= b).take(400) }).collect();
        }
        v.stash = d.store.stash.clone();
        v.timer = d.store.timer.clone();
        v.toast = d.toast.clone();
        (v.drag, v.drag_pos, v.awake, v.quiet) = (d.drag_over && self.lead, d.drag_pos.filter(|_| self.lead), d.awake, d.quiet);
        v.edge = d.edge;
        v.edge_held = [0, 1].map(|i| d.edge_held[i].as_ref().is_some_and(|n| self.screen.is_empty() || *n == self.screen));
        (v.edge_hit, v.edge_kwin, v.zen) = ([0, 1].map(|i| d.edge_hit[i].take_if(|n| self.screen.is_empty() || *n == self.screen).is_some()), d.edge_kwin, d.zen);
        let f = |q: &std::collections::VecDeque<f32>| q.iter().copied().collect::<Vec<_>>();
        (v.cpu, v.ram, v.down, v.up) = (f(&d.stats.cpu), f(&d.stats.ram), f(&d.stats.down), f(&d.stats.up));
        // Un raccourci ou un fichier déposé ne concerne qu'une barre.
        let (drops, cmds, ask) = if self.lead { (std::mem::take(&mut d.drops), std::mem::take(&mut d.cmds), d.ask_menu.take()) } else { Default::default() };
        if !drops.is_empty() {
            for p in drops { if !d.store.stash.contains(&p) { d.store.stash.insert(0, p) } }
            d.store.stash.truncate(24);
            v.stash = d.store.stash.clone();
        }
        let saved = v.stash.len();
        drop(d);
        if turned { self.s.poke() }
        if moved && let Some(i) = self.v.desks.iter().position(|x| x.2) { let s = self.desk_label(i); self.pill.note(ic::DESKTOP, s) }
        if saved != self.pill.stash_n {
            if self.pill.stash_n != usize::MAX { self.s.save_store() }
            self.pill.stash_n = saved;
        }
        self.track_front();
        if let Some(id) = ask { self.open_menu(&id) }
        for c in cmds {
            match c {
                Cmd::Search => if !self.first_power() { self.toggle(Open::Search) },
                Cmd::Clip => self.toggle(Open::Clip),
                Cmd::Hub => { self.toggle(Open::Hub); self.by_key = self.open == Open::Hub }
                Cmd::Quick => self.toggle(Open::Quick),
                Cmd::Calendar => self.toggle(Open::Calendar),
                Cmd::Monitor => self.monitor(),
                Cmd::Switch if self.open == Open::Switch => self.search.step(1),
                Cmd::Switch => { self.set_open(Open::Switch); self.search.sel = 1; self.held_open = self.super_held; self.held_until = self.now + 0.5 }
                Cmd::Close => self.set_open(Open::None),
                Cmd::Quit => self.quit = true,
                Cmd::Prefs => self.toggle(Open::Prefs),
                Cmd::Sound => self.toggle(Open::Sound),
                Cmd::Music => self.toggle(Open::Music),
                Cmd::Guide => self.toggle(Open::Guide),
                Cmd::Desks => self.toggle(Open::Desks),
                Cmd::Do(c) => self.guide_do(c),
                Cmd::App(n) => if let Some(it) = self.dock(self.v.cfg.labels).get(n - 1).cloned() { self.activate(&it) },
            }
        }
    }

    pub fn ui(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.now = ctx.input(|i| i.time);
        self.img.poll(&ctx);
        self.snapshot();
        let wall = self.s.get().wall.clone();
        self.glass.sync(&ctx, &wall);
        self.panes.clear();
        // Sous Wayland, la touche tenue ne nous est connue qu'une fois le clavier reçu, juste après l'ouverture.
        if self.open == Open::Switch && self.super_held && self.now < self.held_until { self.held_open = true }
        let tgt = Self::target(&self.s);
        if tgt != self.to { self.from = self.t; self.to = tgt; self.fade = 0.0 }
        if self.fade < 1.0 {
            self.fade = if pace().kind == Motion::Off { 1.0 } else { (self.fade + dt * pace().speed / if self.from.dark == self.to.dark { 0.6 } else { 1.0 }).min(1.0) };
            self.t = self.from.lerp(&self.to, self.fade * self.fade * (3.0 - 2.0 * self.fade));
            self.t.apply(&ctx);
            ctx.request_repaint();
        }
        let now = Local::now();
        let screen = ctx.viewport_rect();
        let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !dropped.is_empty() { self.s.get().drops.extend(dropped); ctx.request_repaint() }
        self.v.drag |= hovering;

        // Fermetures : Échap, perte de focus, clic à côté, autre fenêtre activée.
        let act = self.v.windows.iter().find(|w| w.active).map(|w| w.id.clone());
        if act != self.active {
            if self.modal() && act.is_some() && !matches!(self.open, Open::Search | Open::App) { self.set_open(Open::None) }
            self.active = act;
        }
        let focused = ctx.input(|i| i.focused);
        if focused { self.focus_seen = true }
        if self.keyboard() && self.focus_seen && !focused { self.set_open(Open::None) }
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !(self.open == Open::Search && self.search.back()) {
            if self.open == Open::Tray && self.menu_path.pop().is_some() {} else if self.open == Open::Welcome { self.welcome_end() } else if self.has_back(self.open) { self.go_back() } else { self.set_open(Open::None) }
        }

        // Places au repos.
        let p = root.painter().clone();
        let (hb, split) = (self.bar_h(), self.v.cfg.split);
        self.width = screen.width();
        self.pill.screen_h = screen.height();
        self.pill.update(&self.v, now, &ctx, self.open != Open::None, !self.vis_of(Slot::Pill).hidden);
        let pw = self.pill_width(&p, now);
        let (plan, dock) = self.plan(&p);
        let (ww, sw) = (plan.meters.w, plan.buttons.w);
        let mk = |x: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, Y), vec2(w, h));
        let mut closed = Slots([Rect::NOTHING; 5]);
        closed[Slot::Dock] = mk(plan.apps.x, plan.apps.w, hb);
        closed[Slot::Meters] = mk(plan.meters.x, ww, self.row_h(self.low(Slot::Meters)));
        closed[Slot::Status] = mk(plan.buttons.x, sw, self.row_h(self.low(Slot::Status)));
        closed[Slot::Pill] = mk((screen.width() - pw) / 2.0, pw, H);
        // Une bulle naît au ras de la barre, sous l'élément qui l'appelle.
        let pop = if self.opened() == Some(Slot::Bubble) { self.open } else { self.body[Slot::Bubble].shown };
        let under = Y + self.row_h(self.low(Slot::Bubble));
        closed[Slot::Bubble] = Rect::from_center_size(pos2(self.pop_x(pop), under + 6.0), vec2(70.0, 8.0));
        let nh = self.notched();
        if nh { closed[Slot::Pill] = Rect::from_min_max(pos2(closed[Slot::Pill].left(), 0.0), pos2(closed[Slot::Pill].right(), Y + H)) }

        self.visibility(&ctx, Band::Main);
        if split { self.visibility(&ctx, Band::Top) } else { self.vis[Band::Top] = self.vis[Band::Main] }
        // Les îlots glissent hors de l'écran ; une alerte peut laisser la pilule seule.
        let keep = !self.v.zen && (self.v.cfg.peek && self.pill.alert() || self.touring());
        let leaves = Slot::ALL.map(|i| self.vis_of(i).hidden && !(i == Slot::Pill && keep));
        for (r, away) in closed.0.iter_mut().zip(leaves) { if away { *r = r.translate(vec2(0.0, -(Y + r.height().max(hb) + 14.0))) } }
        // Devant un navigateur, l'alerte flotte sous les onglets et l'adresse au lieu de les couvrir.
        if self.vis_of(Slot::Pill).hidden && keep && self.over_tabs(self.low(Slot::Pill)) { closed[Slot::Pill] = mk((screen.width() - pw) / 2.0, pw, H).translate(vec2(0.0, 96.0 / self.v.cfg.zoom())) }
        let mut targets = Slots(closed.0);
        // Dès que la souris arrive, l'encoche s'étire vers elle : on sent qu'elle va s'ouvrir.
        if self.hover_since.is_some() && self.open == Open::None && pace().kind != Motion::Off { let r = &mut targets[Slot::Pill]; *r = Rect::from_min_max(r.min - vec2(9.0, 0.0), r.max + vec2(9.0, 5.0)) }
        if let Some(i) = self.opened() {
            let bubble = i == Slot::Bubble;
            let sz = self.panel_size(self.open);
            let x = if bubble { (self.pop_x(self.open) - sz.x / 2.0).clamp(M, (screen.right() - M - sz.x).max(M)) } else { (screen.width() - sz.x) / 2.0 };
            targets[i] = Rect::from_min_size(pos2(x, if bubble { under + 8.0 } else if nh { 0.0 } else { Y }), sz);
            // Les réglages restent au centre de l'écran : ils ne bougent pas quand on change la barre depuis eux.
            if matches!(self.open, Open::Prefs | Open::Welcome) { targets[i] = Rect::from_center_size(screen.center(), sz) }
        }
        let mouse = ctx.input(|i| i.pointer.latest_pos()).map_or(screen.center().x, |m| m.x);
        for (i, away) in Slot::ALL.into_iter().zip(leaves) {
            let opened = self.opened() == Some(i);
            let gone = i != Slot::Bubble && away;
            // La barre sort depuis la souris : l'îlot le plus proche part d'abord, et avec le plus d'élan.
            if self.body[i].gone && !gone && !self.v.cfg.solid && pace().kind == Motion::Lively && self.opened().unwrap_or(Slot::Pill) != i {
                let far = (targets[i].left() - mouse).max(mouse - targets[i].right()).max(0.0);
                (self.body[i].due, self.body[i].near) = (self.now + (far as f64 / 8000.0).min(0.12), Some((1.0 - far / 500.0).max(0.0)));
            }
            if gone || opened { self.body[i].near = None }
            self.body[i].gone = gone;
            if self.body[i].near.is_some() && self.now < self.body[i].due { ctx.request_repaint_after_secs((self.body[i].due - self.now) as f32); continue }
            if self.first { self.body[i].rect = SpringRect::new(targets[i]) }
            // Un îlot qui change de bord entre par le nouveau au lieu d'y apparaître d'un coup.
            else if i != Slot::Bubble && self.body[i].low != self.low(i) { self.body[i].rect = SpringRect::new(closed[i].translate(vec2(0.0, -(closed[i].bottom() + 14.0)))) }
            // Une bulle naît sous le bouton pressé, pas là où la précédente s'est refermée.
            else if i == Slot::Bubble && opened && self.body[Slot::Bubble].prog == 0.0 { self.body[Slot::Bubble].rect = SpringRect::new(closed[Slot::Bubble]) }
            self.body[i].low = self.low(i);
            self.body[i].rect.to(targets[i]);
            match self.body[i].near {
                // Soudée au bord, l'encoche ne rebondit pas : on verrait le jour derrière.
                Some(n) => { self.body[i].rect.step_with(dt, (19.0 + 6.0 * n, if i == Slot::Pill && nh { 0.95 } else { 0.90 - 0.36 * n })); if self.body[i].rect.done() { self.body[i].near = None } }
                None => self.body[i].rect.step(dt),
            }
            if !self.body[i].rect.done() { ctx.request_repaint() }
            let h = self.body[i].rect.rect().height();
            let full = if opened { targets[i].height() } else { self.panel_size(self.body[i].shown).y };
            let base = closed[i].height();
            self.body[i].prog = if self.body[i].shown == Open::None { 0.0 } else { ((h - base) / (full - base).max(1.0)).clamp(0.0, 1.0) };
            // Une fois ouvert, il l'est : changer de taille ou de contenu n'est pas s'ouvrir à nouveau.
            let b = &mut self.body[i];
            b.set = opened && (b.set || b.prog > 0.97);
            if b.set { b.prog = 1.0 }
            if self.body[i].prog == 0.0 && !opened { self.body[i].shown = Open::None }
        }
        self.first = false;

        self.welcome_tick();
        self.hover_logic(&ctx, now);
        // L'îlot ouvert passe au-dessus des autres.
        let mut order = Slot::ALL;
        order.sort_by(|a, b| self.body[*a].prog.total_cmp(&self.body[*b].prog));
        for (r, low) in self.strips() {
            let r = self.on(r, low);
            let mut bg = self.t.bg;
            if self.v.cfg.frost {
                let c = self.clear(&ctx, 6 + low as usize, r);
                if c < 1.0 { self.panes.push((r, 0.0)) }
                // Seul le bord tourné vers l'écran a une tranche : les autres sont dehors.
                self.glass.paint(&root.painter().with_clip_rect(r), if low { r.with_max_y(r.bottom() + 40.0) } else { r.with_min_y(r.top() - 40.0) }.expand2(vec2(40.0, 0.0)), 0.0, self.whole(&ctx), c);
                if self.glass.ready() { bg = self.dense(bg, c) }
            }
            root.painter().rect_filled(r, 0.0, if self.v.cfg.frost { bg } else { bg.gamma_multiply(self.v.cfg.opacity.clamp(0.3, 1.0)) });
            root.painter().hline(r.x_range(), if low { r.top() } else { r.bottom() }, Stroke::new(1.0, self.t.line));
        }
        for i in order {
            if (i == Slot::Meters && ww < 1.0) || (i == Slot::Status && sw < 1.0) || (i == Slot::Bubble && self.opened() != Some(i) && self.body[Slot::Bubble].prog < 0.02) || self.body[i].rect.rect().bottom() < -8.0 { continue }
            self.draw_island(root, i, targets[i], &dock, now);
        }
        self.peek_ui(root, &dock);
        // Les mesures ne tournent vraiment que si quelqu'un les regarde.
        let want = if self.open == Open::Monitor || (self.open == Open::Hub && self.hub_tab == 3) { 2 } else if self.shown_w.iter().any(|w| w.0 != Word::Front) && !self.vis_of(Slot::Meters).hidden { 1 } else { 0 };
        if want != self.want { self.want = want; self.s.get().look(self.id, |l| l.0 = want); self.s.poke() }
        // Clic à côté d'un panneau.
        if self.modal() && ctx.input(|i| i.pointer.any_pressed()) && let Some(m) = ctx.input(|i| i.pointer.interact_pos()) && let Some(o) = self.opened()
            && !self.on(targets[o], self.low(o)).contains(m) && !Slot::FIXED.iter().any(|i| self.reach(self.on(closed[*i], self.low(*i)), *i).contains(m)) {
            self.set_open(Open::None);
            ctx.request_repaint();
        }
        // Un panneau qui se ferme ou change de page emporte la lumière du bouton pressé.
        if (self.was.0 != Open::None && self.was.0 != self.open) || self.was.1 != self.hub_tab { drop_glow(&ctx) }
        self.was = (self.open, self.hub_tab);
        draw_glow(root, &self.t);
        let ms = 60_000 - (now.second() * 1000 + now.timestamp_subsec_millis()) as u64 % 60_000;
        ctx.request_repaint_after(std::time::Duration::from_millis(ms + 20));
    }

    /// Place sur l'écran de ce qui se compte depuis un bord.
    fn on(&self, r: Rect, low: bool) -> Rect { place::on_screen(r, low, self.pill.screen_h) }
    /// Où l'on voit un îlot en ce moment.
    fn seen(&self, i: Slot) -> Rect { self.on(self.body[i].rect.rect(), self.low(i)) }

    /// Décide si la barre se montre : jamais devant une application, sauf appel du curseur au bord.
    fn visibility(&mut self, ctx: &Context, g: Band) {
        let low = self.low(match g { Band::Main => Slot::Dock, Band::Top => Slot::Pill });
        let covered = if let Some(hide) = self.staged(g) { hide } else { self.v.zen || match if g == Band::Top { self.v.cfg.pill_mode } else { self.v.cfg.mode } {
            Show::Fixed => false,
            Show::Hidden => true,
            Show::Dodge => !self.v.desktop && self.v.windows.iter().any(|w| self.here(w) && if low { w.low } else { w.top }),
        } };
        let t = ctx.input(|i| i.time);
        let m = ctx.input(|i| i.pointer.hover_pos());
        let mut v = self.vis[g];
        let was = v.summoned;
        if self.v.edge_hit[low as usize] && covered && !v.summoned { v.summoned = true; v.grace = t + 0.9; v.away_since = None }
        let edge = self.v.edge_held[low as usize] || (self.v.edge[low as usize] && self.v.cfg.edge != Edge::Never) || m.is_some_and(|m| if low { m.y >= ctx.viewport_rect().bottom() - 2.0 } else { m.y < 2.0 });
        if !covered {
            // Une seule ligne pour tout : elle reste là pendant l'accueil, pousser contre le bord suffit à apprendre le geste.
            if edge && !self.v.cfg.split && self.welcoming() { self.pushed() }
            self.vis[g] = Vis::default();
            return;
        }
        if v.summoned && !was { self.pushed() }
        // Une bulle appelée au clavier fait venir la barre d'où elle sort : jamais de panneau suspendu dans le vide.
        if self.opened() == Some(Slot::Bubble) && !matches!(self.open, Open::Prefs | Open::Welcome) && self.side(self.low(Slot::Bubble)) == g { v.summoned = true }
        if v.summoned {
            let split = self.v.cfg.split;
            // Chaque bord ne retient que ce qui en sort : ses îlots, sa bulle, son aperçu.
            let mine = |i: Slot| !split || self.side(self.low(i)) == g;
            let on = t < v.grace || edge || (self.side(self.peek.low) == g && self.peek.on()) || self.opened().is_some_and(mine) || ctx.input(|i| i.pointer.any_down())
                || m.is_some_and(|m| Slot::ALL.into_iter().any(|i| mine(i) && (i != Slot::Bubble || self.body[Slot::Bubble].prog > 0.0) && self.on(self.body[i].rect.rect(), low).expand(6.0).contains(m)) || self.strips().iter().any(|s| s.1 == low && self.on(s.0, low).contains(m)));
            if on { v.away_since = None } else {
                let st = *v.away_since.get_or_insert(t);
                if t - st > if self.over_tabs(low) { 0.22 } else { 0.45 } { v.summoned = false; v.away_since = None } else { ctx.request_repaint_after_secs(0.05) }
            }
        } else if edge {
            let st = *v.edge_since.get_or_insert(t);
            if t - st >= self.v.cfg.delay as f64 { v.summoned = true; v.edge_since = None; self.pushed() } else { ctx.request_repaint_after_secs(0.02) }
        } else { v.edge_since = None }
        if v.summoned && t < v.grace { ctx.request_repaint_after_secs((v.grace - t) as f32 + 0.02) }
        v.hidden = !v.summoned;
        self.vis[g] = v;
    }
    /// La fenêtre sous la barre a ses propres onglets ou boutons contre le bord.
    fn over_tabs(&self, low: bool) -> bool { !low && !self.v.desktop && self.v.windows.iter().find(|w| w.top && self.here(w)).is_some_and(|w| w.bare) }
    fn here(&self, w: &Win) -> bool { self.screen.is_empty() || w.out.is_empty() || w.out == self.screen }

    fn hover_logic(&mut self, ctx: &Context, _now: DateTime<Local>) {
        let t = ctx.input(|i| i.time);
        let over = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|m| self.reach(self.seen(Slot::Pill).expand(4.0), Slot::Pill).contains(m));
        if over { self.by_key = false }
        match self.open {
            Open::None | Open::Welcome if self.v.cfg.hub_hover && over && !self.v.drag && self.pill.hoverable() && self.pill.cell != Some(pill::Cell::Guide) => {
                let st = *self.hover_since.get_or_insert(t);
                if t - st > 0.32 { if let Some(c) = self.pill.cell { self.hub_tab = c.tab() } self.set_open(Open::Hub); ctx.request_repaint() }
                else { ctx.request_repaint_after_secs((0.33 - (t - st) as f32).max(0.0)) }
            }
            // Un texte commencé retient le panneau ; un champ vide ne le retient qu'un moment.
            Open::Hub if !over && !self.by_key && !(self.pill.typing && !self.todo_input.is_empty()) && !ctx.input(|i| i.pointer.any_down()) => {
                let st = *self.leave_since.get_or_insert(t);
                let wait = if self.pill.typing { 3.0 } else { 0.35 };
                if t - st > wait { self.set_open(Open::None); ctx.request_repaint() }
                else { ctx.request_repaint_after_secs((wait - (t - st)) as f32 + 0.01) }
            }
            _ => { self.hover_since = None; self.leave_since = None }
        }
    }

    /// Un îlot fermé se penche à peine vers la souris, et se repose quand on appuie. Ce qui est soudé au bord ne bouge pas.
    fn lean(&mut self, ctx: &Context, i: Slot, r: Rect) -> Vec2 {
        let free = i != Slot::Bubble && !self.v.cfg.solid && !(i == Slot::Pill && (self.notched() || self.v.cfg.fused())) && self.open == Open::None && self.body[i].rect.done() && pace().kind == Motion::Lively;
        let (at, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        // Jugé sur la place de repos, sans quoi l'îlot fuirait la souris posée sur son bord.
        let to = at.filter(|m| free && !down && r.contains(*m)).map_or(Vec2::ZERO, |m| { let d = (m - r.center()) / r.size() * 2.0; vec2(d.x * 3.0, d.y * 2.0) });
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let [x, y] = &mut self.body[i].lift;
        (x.to, y.to) = (to.x, to.y);
        let v = vec2(x.step(dt, 18.0, 0.7), y.step(dt, 18.0, 0.7));
        if !x.done() || !y.done() { ctx.request_repaint() }
        v
    }

    fn draw_island(&mut self, root: &mut Ui, i: Slot, target: Rect, dock: &[DockItem], now: DateTime<Local>) {
        let ctx = root.ctx().clone();
        // Tombé sur une erreur : il laisse sa place vide un moment. Un panneau peut encore en sortir.
        if self.body[i].prog == 0.0 && self.now < self.body[i].back { return }
        let (r, k) = (self.seen(i), self.body[i].prog);
        let r = r.translate(self.lean(&ctx, i, r) * (1.0 - k));
        let radius = lerp(24.0..=R_PANEL, k);
        // Le panneau central recouvre un îlot voisin : celui-ci s'arrête à son bord, rien ne transparaît sous le verre.
        let mut shown = Rect::EVERYTHING;
        let neighbour = !matches!(i, Slot::Bubble | Slot::Pill);
        if neighbour && self.body[Slot::Pill].prog > 0.0 && self.low(Slot::Pill) == self.low(i) {
            let c = self.seen(Slot::Pill);
            if r.center().x < c.center().x { shown.max.x = c.left() } else { shown.min.x = c.right() }
        }
        let mut skin = self.t;
        if !self.v.cfg.frost { skin.bg = skin.bg.gamma_multiply(lerp(self.v.cfg.opacity.clamp(0.3, 1.0)..=1.0, k)) }
        // Un panneau porte du texte : son fond est plus dense que celui de la barre.
        else { skin.bg = skin.bg.lerp_to_gamma(crate::tools::theme(&self.s).bg, 0.35 * k) }
        // Sur une barre pleine, l'encoche fermée n'a pas de fond à elle ; il vient quand elle s'ouvre.
        let fused = i == Slot::Pill && self.v.cfg.fused() && self.strips().iter().any(|s| s.1 == self.low(Slot::Pill));
        if fused && k < 0.02 {}
        else if i == Slot::Pill && self.notched() && self.body[Slot::Pill].rect.rect().top() < 1.5 {
            // Plus sombre que les îlots : elle prolonge le bord de l'écran.
            let shadow = Color32::from_black_alpha(if self.t.dark { 110 } else { 50 });
            let c = if self.v.cfg.frost {
                // Le flou déborde de l'écran : les deux coins du bord restent droits.
                let (low, out) = (self.low(Slot::Pill), radius.min(r.height() / 2.0));
                let body = if low { r.with_max_y(r.bottom() + radius) } else { r.with_min_y(r.top() - radius) };
                let clear = self.clear(&ctx, i as usize, if self.opened() == Some(Slot::Pill) { self.on(target, low) } else { r });
                if clear < 1.0 { self.panes.push((body, out)) }
                if self.glass.ready() {
                    let (p, screen) = (root.painter(), self.whole(&ctx));
                    extras::notch_shape(p, r, radius, Color32::TRANSPARENT, shadow, low);
                    self.glass.paint(p, body, out, screen, clear);
                    self.glass.ears(p, r, screen, clear, low);
                    extras::notch_rim(p, r, out, self.t.dark, low);
                }
                self.dense(skin.bg, clear)
            } else if self.t.dark { self.t.bg.lerp_to_gamma(Color32::BLACK, 0.55 * (1.0 - k)) } else { self.t.bg };
            extras::notch_shape(root.painter(), r, radius, c, if self.v.cfg.frost && self.glass.ready() { Color32::TRANSPARENT } else { shadow }, self.low(Slot::Pill));
        } else if !(self.v.cfg.solid && neighbour) {
            let mut p = root.painter().with_clip_rect(shown);
            if i == Slot::Bubble || fused { p.set_opacity((k * 5.0).min(1.0)) }
            // Un panneau qui s'ouvre regarde déjà ce qu'il recouvrira.
            let to = if self.opened() == Some(i) { self.on(target, self.low(i)) } else { r };
            self.plate(&p, i as usize, r, to, radius, &skin, k)
        }
        let clip = r.shrink(1.0).intersect(shown);
        // Contenu fermé : s'efface dès que l'îlot grandit.
        // L'heure qui part vers son coin passe sur la date : celle-ci lui laisse la place aussitôt.
        let a = (1.0 - k * if self.body[i].shown == Open::Hub { 6.0 } else { 3.0 }).clamp(0.0, 1.0);
        if a > 0.0 {
            let mut u = root.new_child(UiBuilder::new().max_rect(r).id_salt(("ilot", i)));
            u.set_clip_rect(self.reach(clip, i));
            u.set_opacity(a);
            let drawn = guard::catch(|| { #[cfg(test)] guard::trap::here(&format!("{i:?}")); match i {
                Slot::Dock => self.draw_dock(&mut u, r, dock),
                Slot::Meters => self.draw_widgets(&mut u, r),
                Slot::Status => self.draw_status(&mut u, r),
                Slot::Bubble => {}
                // Le verre grandit, la ligne reste où elle est : elle s'efface sur place au lieu de tomber avec lui.
                Slot::Pill => { let h = 2.0 * self.hinge.y; self.draw_pill(&mut u, if k == 0.0 { r } else if self.low(i) { r.with_min_y(r.bottom() - h) } else { r.with_max_y(r.top() + h) }, now) }
            } });
            if drawn.is_none() { self.island_fell(&ctx, i) }
        }
        // Panneau : posé à sa taille finale, révélé par la découpe de l'îlot.
        let b = ((k - 0.25) / 0.6).clamp(0.0, 1.0);
        if b > 0.0 && self.body[i].shown != Open::None && self.body[i].shown != self.fallen {
            let what = self.body[i].shown;
            let mut full = if self.open == what { target } else { Rect::from_min_size(self.body[i].rect.rect().min, self.panel_size(what)) };
            if self.open != what { full = Rect::from_center_size(pos2(self.body[i].rect.rect().center().x, full.center().y), full.size()) }
            // Arrivé, il se tient aux bords du verre pendant que celui-ci change de taille : ni saut ni vide.
            let live = |full: Rect| if self.body[i].set { full.translate(vec2(0.0, r.top() - full.top())) } else { full };
            let full = live(self.on(full, self.low(i)));
            let brim = if self.body[i].set { r.bottom() } else { full.bottom() };
            let mut b = b;
            if let Some((old, at)) = self.left.filter(|l| l.0.slot() == Some(i) && self.open == what) {
                let out = self.leaving(root, at);
                if out < 1.0 {
                    let size = self.panel_size(old);
                    let was = Rect::from_min_size(pos2(r.center().x - size.x / 2.0, r.top()), size);
                    let mut u = root.new_child(UiBuilder::new().max_rect(was).id_salt(("sortie", i)));
                    u.set_clip_rect(clip);
                    u.set_opacity(b * (1.0 - out).powi(2));
                    u.disable();
                    let (wave, typing) = (std::mem::replace(&mut self.wave, -9.0), self.pill.typing);
                    // Celui qui s'en va peut être celui qui vient de tomber : il part alors sans fondu.
                    if guard::catch(|| self.panel(&mut u, old, was, r.bottom(), clip, now)).is_none() { self.left = None }
                    (self.wave, self.pill.typing) = (wave, typing);
                    if old == Open::Hub { self.draw_hinge(root, was, clip, 1.0, b * (1.0 - out)) }
                } else { self.left = None }
                b *= ((self.now - at) as f32 * pace().speed / 0.16 - 0.35).clamp(0.0, 1.0).max((pace().kind == Motion::Off) as u8 as f32);
            }
            let mut u = root.new_child(UiBuilder::new().max_rect(full).id_salt(("panneau", i)));
            u.set_clip_rect(clip);
            u.set_opacity(b);
            if self.open != what { u.disable() }
            let lit = self.left.is_none() && self.pill.idle();
            // Les onglets se découvrent derrière l'heure, à mesure qu'elle va vers son coin : rien ne se lit dessous.
            self.veil = if what == Open::Hub && lit && k < 1.0 { let (at, size, _) = self.hinge_at(root.painter(), r, k); at.x + size.x / 2.0 + 12.0 } else { f32::NEG_INFINITY };
            if guard::catch(|| self.panel(&mut u, what, full, brim, clip, now)).is_none() { self.panel_fell(what) }
            // Partie de la pilule, l'heure reste allumée tout le long ; venue d'ailleurs, elle arrive avec le reste.
            if what == Open::Hub { self.draw_hinge(root, r, clip, k, if lit { 1.0 } else { b }) }
        } else if k > 0.0 && self.body[i].shown == Open::Hub && self.pill.idle() { self.draw_hinge(root, r, clip, k, 1.0) }
    }
    /// L'heure est la charnière de l'encoche : la même, de la pilule jusqu'au coin du panneau, sans jamais s'éteindre.
    fn draw_hinge(&self, root: &Ui, r: Rect, clip: Rect, k: f32, alpha: f32) {
        let p = root.painter().with_clip_rect(clip);
        let (at, size, g) = self.hinge_at(&p, r, k);
        let zoom = size.y / g.size().y;
        let mut s = epaint::TextShape::new(Pos2::ZERO, g, self.t.text);
        if zoom < 1.0 { s.transform(emath::TSTransform::from_scaling(zoom)) }
        s.pos = at - size / 2.0;
        s.opacity_factor = alpha * if pace().kind == Motion::Calm { (2.0 * k - 1.0).abs() } else { 1.0 };
        p.add(s);
    }
    /// Son milieu, sa taille et son texte à ce point du trajet.
    fn hinge_at(&self, p: &Painter, r: Rect, k: f32) -> (Pos2, Vec2, std::sync::Arc<Galley>) {
        let from = pos2(r.center().x + self.hinge.x, if self.low(Slot::Pill) { r.bottom() - self.hinge.y } else { r.top() + self.hinge.y });
        let g = p.layout_no_wrap(Local::now().format("%H:%M").to_string(), display(20.0), self.t.text);
        let to = pos2(r.left() + 16.0 + g.size().x / 2.0, r.top() + 34.0);
        let (at, size) = if pace().kind == Motion::Calm && k < 1.0 { (if k < 0.5 { from } else { to }, k.round()) } else { (from + (to - from) * k, k) };
        (at, g.size() * lerp(13.0 / 20.0..=1.0, size), g)
    }
    /// Contenu d'un panneau. `brim` : bas du verre à cet instant.
    fn panel(&mut self, u: &mut Ui, what: Open, mut full: Rect, brim: f32, clip: Rect, now: DateTime<Local>) {
        self.brim = brim;
        if self.has_back(what) {
            if self.chip(u, Rect::from_min_size(full.min + vec2(16.0, 12.0), vec2(92.0, 28.0)), if self.trail.last() == Some(&Open::Guide) { "‹  Guide" } else { "‹  Encoche" }, "retour") { self.go_back() }
            full.min.y += BACK;
        }
        if self.tip_h(what) > 0.0 {
            full.max.y -= welcome::TIP;
            self.brim -= welcome::TIP;
            self.tip_ui(u, Rect::from_min_size(pos2(full.left(), self.brim), vec2(full.width(), welcome::TIP)));
            u.set_clip_rect(clip.with_max_y(clip.max.y.min(self.brim)));
        }
        #[cfg(test)]
        guard::trap::here(&format!("{what:?}"));
        match what {
            Open::Search => self.search_ui(u, full, now),
            Open::Switch => self.switch_ui(u, full),
            Open::Clip => self.clip_ui(u, full),
            Open::Hub => self.hub_ui(u, full, now),
            Open::Quick => self.quick_ui(u, full),
            Open::Prefs => if let Some(p) = &mut self.prefs {
                let mut c = u.new_child(UiBuilder::new().max_rect(full.shrink2(vec2(18.0, 16.0))));
                c.set_clip_rect(clip);
                p.body(&mut c, true);
            },
            Open::Calendar => self.calendar_ui(u, full, now),
            Open::Monitor => self.monitor_ui(u, full),
            Open::App => self.app_ui(u, full),
            Open::Tray => self.tray_ui(u, full),
            Open::Desks => self.desks_ui(u, full),
            Open::Sound => self.sound_ui(u, full),
            Open::Music => self.music_ui(u, full),
            Open::Guide => self.guide_ui(u, full),
            Open::Layout => self.layout_ui(u, full),
            Open::Welcome => self.welcome_ui(u, full),
            Open::None => {}
        }
    }
    /// Trois erreurs de suite : l'îlot reste éteint jusqu'au prochain lancement, les autres continuent.
    fn island_fell(&mut self, ctx: &Context, i: Slot) {
        let (now, b) = (self.now, &mut self.body[i]);
        let wait = b.falls.fell();
        b.back = if b.falls.fails() < 3 { now + wait.as_secs_f64() } else { f64::INFINITY };
        ctx.request_repaint_after(wait);
    }
    /// Le panneau se referme ; rouvert, il repart à neuf.
    fn panel_fell(&mut self, what: Open) {
        if self.open == what { self.set_open(Open::None) }
        self.fallen = what;
        self.s.toast("Ce panneau a eu un souci, il s'est refermé");
    }

    fn panel_size(&self, o: Open) -> Vec2 { self.inner_size(o) + vec2(0.0, if self.has_back(o) { BACK } else { 0.0 } + self.tip_h(o)) }
    fn inner_size(&self, o: Open) -> Vec2 {
        match o {
            Open::Search => vec2(680.0, self.search.height()),
            Open::Switch => self.switch_size(),
            Open::Clip => self.clip_size(),
            Open::Hub => self.hub_size(),
            Open::App => self.app_size(),
            Open::Tray => self.tray_size(),
            Open::Desks => self.desks_size(),
            Open::Sound => self.sound_size(),
            Open::Music => self.music_size(),
            Open::Guide => self.guide_size(),
            Open::Layout => vec2(800.0, 314.0),
            Open::Welcome => self.welcome_size(),
            Open::Quick => vec2(372.0, 326.0 + self.mixer_height() + if self.v.st.brightness.is_some() { 52.0 } else { 0.0 } + if self.v.st.battery.is_some() { 26.0 } else { 0.0 }),
            Open::Calendar => vec2(344.0, 486.0),
            Open::Prefs => vec2(560.0, 640.0f32.min(self.pill.screen_h - 2.0 * (self.band(true).max(self.band(false)) + 8.0) - BACK)),
            Open::Monitor => vec2(440.0, 520.0),
            Open::None => vec2(10.0, H),
        }
    }

    fn date_label(&self, now: DateTime<Local>) -> String {
        format!("{} {}", day_short(now.weekday()), now.day())
    }

    /// Case de la barre sous un point.
    fn item_at(&self, m: Pos2) -> Option<DockItem> {
        let r = self.reach(self.seen(Slot::Dock), Slot::Dock);
        if !r.contains(m) { return None }
        self.dock(self.v.cfg.labels).into_iter().find(|i| self.anim.get(&i.id()).is_some_and(|a| (a.x.x..a.x.x + a.w.x).contains(&(m.x - r.left()))))
    }
    fn app_at(&self, m: Pos2) -> Option<App> { self.item_at(m).and_then(|i| i.app) }

    // ---------- applications ----------
    /// `split` : un élément par fenêtre, avec son titre, au lieu d'un par application.
    fn dock(&self, split: bool) -> Vec<DockItem> {
        let new = |app: Option<App>, key: String, name: String| DockItem { app, key, name, wins: vec![], titled: false, w: self.unit() };
        let mut v: Vec<DockItem> = self.v.cfg.pinned.iter().filter_map(|id| self.v.apps.iter().find(|a| a.id == *id)).map(|a| new(Some(a.clone()), a.id.clone(), a.name.clone())).collect();
        // Ordre stable : les fenêtres arrivent triées par empilement.
        let mut wins: Vec<&Win> = self.v.windows.iter().collect();
        wins.sort_by(|a, b| a.app.cmp(&b.app).then(a.id.cmp(&b.id)));
        for w in wins {
            let app = find_app(&self.v.apps, &w.app);
            let key = app.map_or(w.app.clone(), |a| a.id.clone());
            let last = v.iter().rposition(|i| i.key == key);
            if let Some(i) = last && (!split || v[i].wins.is_empty()) { v[i].wins.push(w.clone()); v[i].titled = split; continue }
            let mut it = new(app.cloned(), key, app.map_or_else(|| w.title.clone(), |a| a.name.clone()));
            it.wins.push(w.clone());
            it.titled = split;
            v.insert(last.map_or(v.len(), |i| i + 1), it);
        }
        v.truncate(if split { 20 } else { 14 });
        v
    }
    /// Le son d'une application vient de ses processus ; à défaut, du même nom.
    fn sound(&self, it: &DockItem) -> Vec<&Stream> {
        let v: Vec<&Stream> = self.v.streams.iter().filter(|s| it.wins.iter().any(|w| s.from(w))).collect();
        if !v.is_empty() { return v }
        self.v.streams.iter().filter(|s| !it.wins.is_empty() && s.name.eq_ignore_ascii_case(&it.name)).collect()
    }
    fn set_streams(&self, ids: Vec<String>, vol: Option<f32>, mute: Option<bool>) {
        // Moins d'un point d'écart : rien à envoyer au système.
        let shift = vol.is_some_and(|v| self.v.streams.iter().any(|s| ids.contains(&s.id) && (s.vol * 100.0).round() != (v * 100.0).round()));
        let mut d = self.s.get();
        for s in d.streams.iter_mut().filter(|s| ids.contains(&s.id)) { if let Some(v) = vol { s.vol = v } if let Some(m) = mute { s.muted = m } }
        drop(d);
        if let Some(v) = vol.filter(|_| shift) { self.s.act(Action::StreamVolume(ids.clone(), v)) }
        if let Some(m) = mute { self.s.act(Action::StreamMute(ids, m)) }
    }
    fn draw_dock(&mut self, ui: &mut Ui, r: Rect, dock: &[DockItem]) {
        let (u, hb) = (self.unit(), self.bar_h());
        let z = u / 34.0;
        let c = pos2(r.left() + hb / 2.0, r.center().y);
        let (resp, h) = hot(ui, self.reach(Rect::from_center_size(c, vec2(hb - 4.0, hb)), Slot::Dock), "loupe");
        ui.painter().circle_filled(c, hb / 2.0 - 4.0 + h, self.t.accent.gamma_multiply(0.16 + 0.2 * h));
        text(ui.painter(), c, Align2::CENTER_CENTER, ic::MAGNIFYING_GLASS, icon(16.0 + h), self.t.accent);
        if resp.hovered() { self.peek.hover = Some(("loupe".into(), "Rechercher\nApplications, fichiers, calculs · Alt+Espace".into(), c.x)) }
        if resp.clicked() { self.peek.dismiss(); self.toggle(Open::Search) }
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.05)));
        let mut left = hb;
        let centers: Vec<(String, f32)> = dock.iter().scan(r.left() + left, |x, d| { let c = *x + d.w / 2.0; *x += d.w; Some((d.key.clone(), c)) }).collect();
        // Ressorts : une icône qui arrive grandit, celles qui la suivent s'écartent.
        self.gen_ += 1;
        let cold = self.anim.is_empty();
        let mouse = ui.input(|i| i.pointer.hover_pos()).filter(|m| self.reach(r, Slot::Dock).contains(*m) && self.open == Open::None);
        let mut moving = false;
        let mut place = vec![];
        for it in dock {
            let a = self.anim.entry(it.id()).or_insert_with(|| extras::Anim { x: Spring::new(left), w: Spring::new(it.w), s: Spring::new(if cold { 100.0 } else { 0.0 }), near: 0.0, jump: None, seen: 0 });
            (a.x.to, a.w.to, a.s.to, a.seen) = (left, it.w, 100.0, self.gen_);
            left += it.w;
            a.x.step(dt, 22.0, 0.82);
            a.w.step(dt, 22.0, 0.95);
            a.s.step(dt, 20.0, 0.62);
            // Loupe douce : l'icône sous la souris grossit, ses voisines un peu.
            let near = mouse.map_or(0.0, |m| { let d = ((m.x - r.left() - a.x.x - u / 2.0) / (58.0 * z)).abs().min(1.0); (1.0 - d * d).powi(2) });
            a.near += (near - a.near) * (1.0 - (-dt * 18.0).exp());
            if a.near < 0.004 { a.near = near }
            if !a.x.done() || !a.w.done() || !a.s.done() || (a.near - near).abs() > 0.01 { moving = true }
            // Lancement : l'icône rebondit jusqu'à ce que la fenêtre arrive.
            let (mut dy, mut squash) = (0.0, 0.0);
            if pace().kind == Motion::Off { a.jump = None }
            if let Some(t0) = a.jump {
                let k = (now - t0) as f32;
                if (!it.wins.is_empty() && (k * 1.8).fract() < 0.1) || k > 5.0 { a.jump = None; a.s.x = 94.0; moving = true } else {
                    // Elle s'aplatit un peu en touchant la barre, puis repart.
                    let f = (k * 1.8).fract();
                    dy = -(f * std::f32::consts::PI).sin() * 8.0;
                    if pace().kind == Motion::Lively { squash = (1.0 - f.min(1.0 - f) / 0.16).max(0.0) }
                    moving = true
                }
            }
            place.push((a.x.x, a.w.x, (a.s.x / 100.0).max(0.0), a.near, dy, squash));
        }
        // Un fichier tenu sur une icône fait venir sa fenêtre, pour l'y déposer.
        let over = self.v.drag_pos.filter(|_| self.v.drag).and_then(|m| self.item_at(m));
        match over {
            Some(i) => {
                if self.drag_app.as_ref().is_none_or(|d| d.0 != i.id()) { self.drag_app = Some((i.id(), now)) }
                let t0 = self.drag_app.as_ref().map_or(now, |d| d.1);
                if now - t0 > 0.7 { if let Some(w) = i.wins.first().filter(|w| !w.active && t0 > 0.0) { self.s.act(Action::Focus(w.id.clone())) } if let Some(d) = &mut self.drag_app { d.1 = f64::MAX } }
                else { ui.ctx().request_repaint_after_secs(0.1) }
            }
            None => self.drag_app = None,
        }
        let g = self.gen_;
        self.anim.retain(|_, a| a.seen == g);
        if moving { ui.ctx().request_repaint() }
        // Une seule surbrillance, qui glisse d'une fenêtre à l'autre.
        let act = dock.iter().position(|d| d.wins.iter().any(|w| w.active));
        let k = fade(ui.ctx(), ui.scope_id().with("actif"), act.is_some(), 0.15);
        if let Some(i) = act {
            let to = Rect::from_min_size(pos2(place[i].0, 0.0), vec2(place[i].1, 1.0));
            let s = self.glide.get_or_insert_with(|| SpringRect::new(to));
            s.to(to);
            s.step(dt);
            if !s.done() { ui.ctx().request_repaint() }
        }
        if let Some(s) = &self.glide && k > 0.0 {
            let q = s.rect();
            let cell = Rect::from_min_size(pos2(r.left() + q.left(), r.top()), vec2(q.width(), r.height()));
            rr(ui.painter(), cell.shrink2(vec2(2.0, 3.0)), R_CTRL, self.t.raised.gamma_multiply(0.8 * k));
            gleam(ui.painter(), pos2(cell.left() + u / 2.0, r.bottom() - 3.5), 14.0, 18.0, &self.t, k);
        }
        for (n, it) in dock.iter().enumerate() {
            let (x, w, grow, near, dy, squash) = place[n];
            let cell = Rect::from_min_size(pos2(r.left() + x, r.top()), vec2(w, hb));
            let c = pos2(cell.left() + u / 2.0, r.center().y);
            let id = ui.scope_id().with(("app", it.id()));
            let resp = ui.interact(self.reach(cell, Slot::Dock), id, Sense::click_and_drag());
            let h = fade(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
            let press = fade(ui.ctx(), id.with("p"), resp.is_pointer_button_down_on(), 0.07);
            let active = act == Some(n);
            let ak = fade(ui.ctx(), id.with("a"), active, 0.18);
            let p = ui.painter();
            if !active { rr(p, cell.shrink2(vec2(2.0, 3.0)), R_CTRL, self.t.raised.gamma_multiply(0.6 * h)); }
            if self.drag_app.as_ref().is_some_and(|d| d.0 == it.id()) { p.rect_stroke(cell.shrink2(vec2(1.0, 2.0)), CornerRadius::same(R_CTRL as u8), Stroke::new(2.0, self.t.accent), StrokeKind::Inside); }
            let s = (21.0 * z + 5.0 * near) * grow * (1.0 - 0.14 * press);
            let at = c + vec2(0.0, dy - 1.0);
            let flat = vec2(s * (1.0 + 0.08 * squash), s * (1.0 - 0.12 * squash));
            app_icon(p, Rect::from_center_size(at + vec2(0.0, (s - flat.y) / 2.0), flat), &mut self.img, &it.icon_key(), &it.name, &self.t);
            if w > u + 26.0 && let Some(x) = it.wins.first() { text_clip(p, pos2(c.x + u / 2.0, c.y), Align2::LEFT_CENTER, &x.title, semi(12.0), self.t.dim.lerp_to_gamma(self.t.text, h.max(ak)), w - u - 8.0); }
            // Un point par fenêtre, trois au plus.
            if !it.wins.is_empty() && !active {
                let m = it.wins.len().min(3);
                for j in 0..m { p.circle_filled(pos2(c.x + (j as f32 - (m - 1) as f32 / 2.0) * 5.0, r.bottom() - 4.0), 1.7, self.t.dim); }
            }
            let b = self.badge(it).cloned().unwrap_or_default();
            if b.show_progress {
                let q = Rect::from_center_size(pos2(c.x, r.bottom() - 4.0), vec2(24.0, 3.0));
                rr(p, q, FULL, self.t.bg);
                // `max` d'abord : une application peut envoyer un chiffre invalide, que `clamp` laisserait passer.
                rr(p, q.with_max_x(lerp(q.left()..=q.right(), b.progress.max(0.0).min(1.0))), FULL, self.t.fill);
            }
            // Son de l'application : pastille, molette pour le volume, Ctrl + clic du milieu pour couper.
            let (ids, vol, muted, live) = { let v = self.sound(it); (v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), v.iter().map(|s| s.vol).fold(0.0, f32::max), !v.is_empty() && v.iter().all(|s| s.muted), v.iter().any(|s| s.live)) };
            if b.show_count && b.count > 0 {
                let s = if b.count > 99 { "99+".into() } else { b.count.to_string() };
                let q = Rect::from_center_size(c + vec2(9.0, -9.0) * z, vec2((width(p, &s, semi(10.0)) + 8.0).max(15.0), 15.0));
                rr(p, q.expand(1.5), R_CTRL, self.t.bg);
                rr(p, q, R_CTRL, self.t.fill);
                text(p, q.center(), Align2::CENTER_CENTER, s, semi(10.0), self.t.on_accent);
            } else if live || muted {
                let q = c + vec2(9.0, -9.0) * z;
                p.circle_filled(q, 7.0, self.t.bg);
                text(p, q, Align2::CENTER_CENTER, if muted { ic::SPEAKER_X } else { ic::SPEAKER_HIGH }, icon(12.0), if muted { self.t.warn } else { self.t.accent });
            }
            if !active && (b.urgent || it.wins.iter().any(|w| w.urgent)) {
                p.circle_filled(c + vec2(-10.0, -9.0) * z, 5.0, self.t.bg);
                p.circle_filled(c + vec2(-10.0, -9.0) * z, 3.5, self.t.warn);
            }
            let d = ui.input(|i| i.smooth_scroll_delta().y);
            if resp.hovered() && d != 0.0 && !ids.is_empty() {
                self.set_streams(ids.clone(), Some((vol + d / 500.0).clamp(0.0, 1.0)), None);
                self.vol_ring = Some((it.key.clone(), now));
            }
            // Sans son à régler, la molette passe d'une fenêtre à l'autre.
            if resp.hovered() && d != 0.0 && ids.is_empty() && it.wins.len() > 1 {
                self.spin += d;
                if self.spin.abs() > 40.0 {
                    let n = it.wins.len();
                    let i = it.wins.iter().position(|w| w.active).map_or(0, |i| if self.spin < 0.0 { (i + 1) % n } else { (i + n - 1) % n });
                    self.spin = 0.0;
                    self.s.act(Action::Focus(it.wins[i].id.clone()));
                }
            }
            if let Some((k, at)) = &self.vol_ring && *k == it.key && now - at < 1.2 {
                let p = ui.painter();
                p.circle_filled(c, 16.0 * z, self.t.bg);
                ring(p, c, 13.5 * z, vol, 3.0, self.t.accent, self.t.raised);
                text(p, c, Align2::CENTER_CENTER, format!("{:.0}", vol * 100.0), semi(10.0), self.t.text);
                ui.ctx().request_repaint_after_secs(0.2);
            }
            if resp.hovered() && !resp.dragged() { self.peek.hover = Some((it.id(), format!("{}{}\n{}", it.name, self.app_key_label(n + 1), if it.wins.is_empty() { "Clic : ouvrir · Clic droit : options" } else if ids.is_empty() { if it.wins.len() > 1 { "Molette : changer de fenêtre · Clic droit : options" } else { "Clic droit : options" } } else { "Molette : volume · Clic droit : options" }), c.x)) }
            if resp.clicked() { glow(ui, &resp, cell.shrink2(vec2(2.0, 3.0)), 10.0); self.peek.dismiss(); if self.open == Open::App { self.set_open(Open::None) } self.activate(it) }
            if resp.middle_clicked() {
                self.peek.dismiss();
                if ui.input(|i| i.modifiers.command) && !ids.is_empty() { self.set_streams(ids, None, Some(!muted)) }
                else if self.v.cfg.middle_close && !it.wins.is_empty() { let w = it.wins.iter().find(|w| w.active).unwrap_or(&it.wins[0]); self.s.act(Action::CloseWin(w.id.clone())) }
                else if let Some(a) = &it.app { self.s.act(Action::Launch(Box::new(a.clone()))) }
            }
            if resp.secondary_clicked() { self.set_open(Open::None); self.app_key = it.key.clone(); self.set_open(Open::App) }
            // Glisser une icône épinglée la range à sa nouvelle place.
            if resp.dragged_by(PointerButton::Primary) && self.v.cfg.pinned.contains(&it.key) && let Some(m) = resp.interact_pointer_pos() {
                self.peek.dismiss();
                let near = centers.iter().filter(|x| self.v.cfg.pinned.contains(&x.0)).min_by(|a, b| (a.1 - m.x).abs().total_cmp(&(b.1 - m.x).abs())).map(|x| x.0.clone());
                if let Some(to) = near.filter(|k| *k != it.key) {
                    self.s.set(|c| {
                        let v = &mut c.pinned;
                        if let (Some(a), Some(b)) = (v.iter().position(|k| *k == it.key), v.iter().position(|k| *k == to)) { let k = v.remove(a); v.insert(b, k) }
                    });
                }
            }
        }
        self.draw_desks(ui, r.right(), r.center().y);
    }

    // ---------- menu d'une application ----------
    fn app_item(&self) -> Option<DockItem> { self.dock(false).into_iter().find(|i| i.key == self.app_key) }
    fn app_size(&self) -> Vec2 {
        let i = self.app_item();
        let n = i.as_ref().map_or(0, |i| i.wins.len().min(8)) as f32;
        let snap = if n > 0.0 && cfg!(target_os = "linux") { 78.0 + if self.v.desks.len() > 1 { 44.0 } else { 0.0 } } else { 0.0 };
        let list = |n: usize| if n > 0 { 28.0 + n as f32 * 34.0 } else { 0.0 };
        let acts = i.as_ref().and_then(|i| i.app.as_ref()).map_or(0, |a| a.acts.len().min(5));
        vec2(360.0, 58.0 + n * 40.0 + snap + if i.as_ref().is_some_and(|i| !self.sound(i).is_empty()) { 50.0 } else { 0.0 } + list(acts) + list(self.recents.lock().unwrap().len()) + if i.as_ref().is_some_and(|i| i.app.is_some() || i.wins.len() > 1) { 52.0 } else { 6.0 })
    }
    fn app_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let Some(it) = self.app_item() else { if self.open == Open::App { self.set_open(Open::None) } return };
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 14.0, r.width() - 28.0);
        app_icon(&p, Rect::from_center_size(r.min + vec2(32.0, 31.0), Vec2::splat(30.0)), &mut self.img, &it.icon_key(), &it.name, &t);
        text_clip(&p, r.min + vec2(56.0, 31.0), Align2::LEFT_CENTER, &it.name, semi(15.0), t.text, w - 50.0);
        let mut y = r.top() + 58.0;
        let (base, mut row) = (ui.opacity(), 0);
        for x in it.wins.iter().take(8) {
            let (q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l, y), vec2(w, 36.0)), row);
            row += 1;
            let (resp, h) = hot(ui, q.with_max_x(q.right() - 36.0), ("fen", &x.id));
            rr(&p, q, R_CTRL, t.surface.lerp_to_gamma(t.raised, h));
            if x.active { rr(&p, Rect::from_min_size(q.min + vec2(5.0, 10.0), vec2(3.0, 16.0)), FULL, t.accent) }
            text_clip(&p, pos2(q.left() + 16.0, q.center().y), Align2::LEFT_CENTER, &x.title, regular(13.0), t.text, w - 60.0);
            if icon_btn(ui, pos2(q.right() - 18.0, q.center().y), 12.0, ic::X, &t, ("fermer", &x.id)).clicked() { self.s.act(Action::CloseWin(x.id.clone())) }
            if resp.clicked() { self.s.act(Action::Focus(x.id.clone())); self.set_open(Open::None) }
            y += 40.0;
        }
        // Ranger la fenêtre sans chercher le raccourci.
        if let Some(x) = it.wins.iter().find(|w| w.active).or(it.wins.first()).filter(|_| cfg!(target_os = "linux")) {
            let acts = [(ic::ARROW_LEFT, "Gauche", "Window Quick Tile Left"), (ic::CORNERS_OUT, "Agrandir", "Window Maximize"), (ic::ARROW_RIGHT, "Droite", "Window Quick Tile Right"), (ic::ARROW_LINE_UP, "Devant", "Window Above Other Windows")];
            let bw = (w + 10.0) / acts.len() as f32 - 10.0;
            for (i, (g, name, act)) in acts.into_iter().enumerate() {
                let (mut q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l + i as f32 * (bw + 10.0), y + 6.0), vec2(bw, 58.0)), row + i);
                let (resp, h) = tap(ui, &mut q, ("ranger", i));
                rr(&p, q, R_CARD, t.surface.lerp_to_gamma(t.raised, h));
                text(&p, q.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, g, icon(18.0), t.text);
                text(&p, q.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, name, regular(12.0), t.dim);
                if resp.clicked() { self.set_open(Open::None); self.s.act(Action::Focus(x.id.clone())); self.s.act(Action::Kwin(act)) }
            }
            row += 3;
            y += 78.0;
            if self.v.desks.len() > 1 { self.send_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 32.0)), x); y += 44.0 }
        }
        let (ids, vol, muted) = { let v = self.sound(&it); (v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), v.iter().map(|s| s.vol).fold(0.0, f32::max), v.iter().all(|s| s.muted)) };
        if !ids.is_empty() { self.stream_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 40.0)), ids, vol, muted, "app"); y += 50.0 }
        // Actions de l'application, puis ses derniers fichiers.
        let acts: Vec<(String, App)> = it.app.iter().flat_map(|a| a.acts.iter().take(5).map(|(n, e)| (n.clone(), App { exec: e.clone(), ..a.clone() }))).collect();
        let files: Vec<(String, App)> = it.app.iter().flat_map(|a| self.recents.lock().unwrap().iter().map(|f| (f.file_name().unwrap_or_default().to_string_lossy().into_owned(), a.with_files(std::slice::from_ref(f)))).collect::<Vec<_>>()).collect();
        for (title, list, g) in [("Actions", acts, ic::ARROW_SQUARE_OUT), ("Récents", files, ic::FILE_TEXT)] {
            if list.is_empty() { continue }
            let (q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l, y), vec2(w, 28.0)), row);
            text(&p, pos2(q.left() + 6.0, q.center().y), Align2::LEFT_CENTER, title, semi(12.0), t.dim);
            y += 28.0;
            for (i, (name, a)) in list.into_iter().enumerate() {
                row += 1;
                let (q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l, y), vec2(w, 32.0)), row);
                let (resp, h) = hot(ui, q, (title, i));
                rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
                text(&p, pos2(q.left() + 18.0, q.center().y), Align2::CENTER_CENTER, g, icon(14.0), t.accent);
                text_clip(&p, pos2(q.left() + 36.0 + 3.0 * h, q.center().y), Align2::LEFT_CENTER, &name, regular(13.0), t.text, w - 50.0);
                if resp.clicked() { self.s.act(Action::Launch(Box::new(a))); self.set_open(Open::None) }
                y += 34.0;
            }
        }
        ui.set_opacity(base);
        let pinned = self.v.cfg.pinned.contains(&it.key);
        let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(l, y + 4.0), vec2(w, 34.0))).layout(Layout::left_to_right(Align::Center)));
        u.spacing_mut().item_spacing.x = 8.0;
        if let Some(a) = &it.app {
            if button(&mut u, ic::PLUS, if it.wins.is_empty() { "Ouvrir" } else { "Nouvelle" }, false, &t).clicked() { self.s.act(Action::Launch(Box::new(a.clone()))); self.set_open(Open::None) }
            if button(&mut u, ic::PUSH_PIN, if pinned { "Retirer" } else { "Épingler" }, pinned, &t).clicked() { self.pin(&a.id.clone()); if it.wins.is_empty() { self.set_open(Open::None) } }
        }
        if it.wins.len() > 1 && button(&mut u, ic::X, "Tout fermer", false, &t).clicked() { for w in &it.wins { self.s.act(Action::CloseWin(w.id.clone())) } self.set_open(Open::None) }
    }
    /// Curseur de volume d'une application, avec son bouton muet.
    fn stream_row(&mut self, ui: &mut Ui, r: Rect, ids: Vec<String>, vol: f32, muted: bool, id: &str) {
        let t = self.t;
        if let Some(v) = slider(ui, r.with_max_x(r.right() - r.height() - 8.0), vol.min(1.0), vol_icon(vol, muted), &t, id) { self.set_streams(ids.clone(), Some(v), None) }
        let m = Rect::from_min_size(pos2(r.right() - r.height(), r.top()), Vec2::splat(r.height()));
        let (resp, h) = hot(ui, m, (id, "muet"));
        rr(ui.painter(), m, R_CARD, if muted { t.fill } else { t.surface.lerp_to_gamma(t.raised, h) });
        text(ui.painter(), m.center(), Align2::CENTER_CENTER, ic::SPEAKER_X, icon(18.0), if muted { t.on_accent } else { t.text });
        if resp.clicked() { self.set_streams(ids, None, Some(!muted)) }
    }
    /// Une ligne par application, même si elle ouvre plusieurs flux.
    fn mixer(&self) -> Vec<(String, Vec<String>, f32, bool)> {
        let mut v: Vec<(String, Vec<String>, f32, bool)> = vec![];
        for s in &self.v.streams {
            if let Some(x) = v.iter_mut().find(|x| x.0 == s.name) { x.1.push(s.id.clone()); x.2 = x.2.max(s.vol); x.3 &= s.muted } else { v.push((s.name.clone(), vec![s.id.clone()], s.vol, s.muted)) }
        }
        v.truncate(5);
        v
    }
    fn mixer_height(&self) -> f32 {
        let o = self.v.outputs.len().min(7) as f32;
        self.mixer().len() as f32 * 36.0 + if self.mixer().is_empty() { 0.0 } else { 8.0 } + if o > 1.0 { 42.0 + if self.outs { o * 34.0 } else { 0.0 } } else { 0.0 }
    }
    /// Choix de la sortie ; renvoie la position suivante.
    fn output_ui(&mut self, ui: &mut Ui, l: f32, w: f32, mut y: f32) -> f32 {
        let t = self.t;
        let p = ui.painter().clone();
        if self.v.outputs.len() > 1 {
            let q = Rect::from_min_size(pos2(l, y - 4.0), vec2(w, 32.0)).translate(vec2(0.0, 4.0));
            let (resp, h) = hot(ui, q, "sortie");
            rr(&p, q, R_CTRL, t.raised.gamma_multiply(0.45 + 0.45 * h));
            text(&p, pos2(q.left() + 18.0, q.center().y), Align2::CENTER_CENTER, ic::HEADPHONES, icon(14.0), t.accent);
            let cur = self.v.outputs.iter().find(|o| o.2).map_or("Choisir une sortie", |o| o.1.as_str());
            text_clip(&p, pos2(q.left() + 36.0, q.center().y), Align2::LEFT_CENTER, cur, semi(12.0), t.text, w - 70.0);
            text(&p, pos2(q.right() - 18.0, q.center().y), Align2::CENTER_CENTER, if self.outs { ic::CARET_UP } else { ic::CARET_DOWN }, icon(12.0), t.dim);
            if resp.clicked() { self.outs ^= true }
            y += 42.0;
            if self.outs { for (id, name, on) in self.v.outputs.clone().into_iter().take(7) {
                let q = Rect::from_min_size(pos2(l + 8.0, y), vec2(w - 8.0, 32.0));
                let (resp, h) = hot(ui, q, ("sortie", &id));
                rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
                if on { text(&p, pos2(q.left() + 14.0, q.center().y), Align2::CENTER_CENTER, ic::CHECK, icon(14.0), t.accent); }
                text_clip(&p, pos2(q.left() + 28.0, q.center().y), Align2::LEFT_CENTER, &name, regular(12.0), t.text, w - 50.0);
                if resp.clicked() { self.s.act(Action::Output(id)); self.outs = false }
                y += 34.0;
            } }
            y += 4.0;
        }
        y
    }
    fn sound_icon(&self, name: &str) -> String { format!("icon:{}", self.v.apps.iter().find(|a| a.name.eq_ignore_ascii_case(name) || a.id.eq_ignore_ascii_case(name)).or_else(|| find_app(&self.v.apps, name)).map_or(name, |a| &a.icon)) }
    fn mixer_ui(&mut self, ui: &mut Ui, l: f32, w: f32, mut y: f32) {
        let t = self.t;
        let p = ui.painter().clone();
        y = self.output_ui(ui, l, w, y);
        for (name, ids, vol, muted) in self.mixer() {
            // Une ligne légère par application : le volume général doit rester ce qu'on voit d'abord.
            let c = y + 16.0;
            let key = self.sound_icon(&name);
            app_icon(&p, Rect::from_center_size(pos2(l + 15.0, c), Vec2::splat(22.0)), &mut self.img, &key, &name, &t);
            text_clip(&p, pos2(l + 36.0, c), Align2::LEFT_CENTER, &name, regular(13.0), if muted { t.dim } else { t.text }, 92.0);
            if let Some(v) = fader(ui, Rect::from_min_max(pos2(l + 142.0, c - 14.0), pos2(l + w - 46.0, c + 14.0)), vol.min(1.0), muted, &t, &name) { self.set_streams(ids.clone(), Some(v), None) }
            if icon_btn(ui, pos2(l + w - 18.0, c), 18.0, if muted { ic::SPEAKER_X } else { vol_icon(vol, false) }, &t, (&name, "muet")).on_hover_text(if muted { "Remettre le son" } else { "Couper le son" }).clicked() { self.set_streams(ids, None, Some(!muted)) }
            y += 36.0;
        }
    }
    pub(crate) fn pin(&mut self, id: &str) {
        let mut on = false;
        self.s.set(|c| {
            on = !c.pinned.iter().any(|p| p == id);
            if on { c.pinned.push(id.into()) } else { c.pinned.retain(|p| p != id) }
        });
        self.s.toast(if on { "Épinglée à la barre" } else { "Retirée de la barre" });
    }

    // ---------- widgets ----------
    fn widget(&self, name: Meter) -> Option<(&'static str, String, f32)> {
        let pct = |v: &[f32]| v.last().map(|x| (format!("{:.0} %", x * 100.0), 40.0));
        Some(match name {
            Meter::Cpu => { let (s, w) = pct(&self.v.cpu)?; (ic::CPU, s, w) }
            Meter::Ram => { let (s, w) = pct(&self.v.ram)?; (ic::MEMORY, s, w) }
            Meter::Net => (ic::ARROW_DOWN, format!("{}/s", human(*self.v.down.last()? as u64)), 62.0),
            Meter::Up => (ic::ARROW_UP, format!("{}/s", human(*self.v.up.last()? as u64)), 62.0),
            Meter::Temp => (ic::THERMOMETER, format!("{:.0} °C", self.s.get().stats.temp?), 42.0),
            Meter::Disk => { let d = self.s.get(); let x = d.stats.disks.first()?; (ic::HARD_DRIVE, human(x.2 - x.1), 48.0) }
            Meter::Weather => { let w = self.v.weather.as_ref()?; (sky(w.code, w.day).0, format!("{:.0}°", w.temp), 28.0) }
            Meter::Todo => (ic::CHECK_CIRCLE, self.v.todos.iter().filter(|t| !t.done).count().to_string(), 14.0),
            Meter::Event => { let e = self.v.events.iter().filter(|e| !e.all_day && e.at > Local::now()).min_by_key(|e| e.at)?; (ic::CALENDAR_BLANK, format!("{} {}", e.at.format("%H:%M"), e.title.chars().take(10).collect::<String>()), 110.0) }
            Meter::Uptime => { let u = self.s.get().stats.uptime; (ic::HOURGLASS, format!("{} h {:02}", u / 3600, u / 60 % 60), 60.0) }
        })
    }
    /// Mot affiché à la place d'une icône trop obscure, et explication au survol.
    fn widget_text(name: Meter) -> (&'static str, &'static str) {
        match name {
            Meter::Cpu => ("CPU", "Processeur utilisé"), Meter::Ram => ("RAM", "Mémoire utilisée"), Meter::Net => ("", "Vitesse de réception"), Meter::Up => ("", "Vitesse d'envoi"),
            Meter::Temp => ("", "Température du processeur"), Meter::Disk => ("Libre", "Place libre sur le disque"), Meter::Weather => ("", "Météo"), Meter::Todo => ("À faire", "Tâches en attente"),
            Meter::Event => ("", "Prochain rendez-vous"), Meter::Uptime => ("Allumé", "Durée depuis l'allumage"),
        }
    }
    fn widget_w(&self, p: &Painter, name: Meter) -> Option<f32> {
        let (_, s, _) = self.widget(name)?;
        let k = Self::widget_text(name).0;
        // Chiffres comptés à la même largeur, deux au moins : rien ne danse, les écarts restent égaux.
        let s = s.replace(|c: char| c.is_ascii_digit(), "0");
        let s = if name != Meter::Todo && s.starts_with("0 ") { format!("0{s}") } else { s };
        Some(width(p, &s, semi(12.0)) + if k.is_empty() { 22.0 } else { width(p, k, regular(12.0)) + 5.0 } + 16.0)
    }
    /// Place d'une petite jauge entre le mot et le chiffre.
    fn gauge_w(name: Meter) -> f32 { match name { Meter::Cpu => 34.0, Meter::Ram | Meter::Disk => 20.0, _ => 0.0 } }
    fn draw_gauge(&self, p: &Painter, name: Meter, at: Pos2, c: Color32) {
        let full = match name {
            Meter::Cpu => return sparkline(p, Rect::from_min_size(at - vec2(0.0, 7.0), vec2(28.0, 14.0)), &self.v.cpu[self.v.cpu.len().saturating_sub(20)..], c),
            Meter::Ram => self.v.ram.last().copied(),
            Meter::Disk => self.s.get().stats.disks.first().map(|d| d.1 as f32 / d.2.max(1) as f32),
            _ => None,
        };
        if let Some(f) = full { ring(p, at + vec2(7.0, 0.0), 6.0, f, 2.5, c, self.t.raised) }
    }
    /// Dit aux réglages ce qui est allumé mais n'a pas trouvé sa place.
    fn tell_squeezed(&mut self, titles: bool) {
        if !self.lead { return }
        let mut v: Vec<String> = vec![];
        if titles { v.push("titres des fenêtres".into()) }
        if self.front_name().is_some() && !self.shown_w.iter().any(|w| w.0 == Word::Front) { v.push("nom de l'application".into()) }
        // Une mesure absente parce que le PC ne la donne pas n'est pas une question de place.
        if !self.v.cfg.info_in_pill() { v.extend(WIDGETS.iter().filter(|w| self.lost.contains(&w.0)).map(|w| w.1.to_lowercase())) }
        if v != self.squeezed { self.s.get().squeezed = v.clone(); self.squeezed = v }
    }
    /// Demande sa part à chaque îlot, puis note ce qu'il a obtenu. Rend aussi les applications, à leur largeur.
    fn plan(&mut self, p: &Painter) -> (place::Plan, Vec<DockItem>) {
        let c = &self.v.cfg;
        let mut dock = if c.show_apps { self.dock(c.labels) } else { vec![] };
        let mut words: Vec<(Word, f32, f32)> = self.front_name().map(|n| (Word::Front, width(p, &n, semi(13.0)).min(160.0) + 18.0, 0.0)).into_iter().collect();
        if !c.info_in_pill() { words.extend(c.widgets.iter().filter_map(|n| Some((Word::Meter(*n), self.widget_w(p, *n)?, if c.gauges { Self::gauge_w(*n) } else { 0.0 })))) }
        let row = place::Row { width: self.width, split: c.split, center: c.center, meters_top: c.side_top(), buttons_top: c.status_top() };
        let want = place::Want {
            icons: dock.len(), titled: dock.iter().filter(|d| d.titled).count(), unit: self.unit(), ends: self.bar_h(), desks: self.desks_width(),
            words: words.iter().map(|w| (w.1, w.2)).collect(),
            buttons: (!c.status_in_pill()).then(|| self.status_zones().iter().map(|z| z.4).sum()),
            tray: if c.tray { self.v.tray.len() } else { 0 },
        };
        let plan = place::solve(row, &want);
        for d in dock.iter_mut().filter(|d| d.titled) { match plan.title { Some(w) => d.w = w, None => d.titled = false } }
        self.tray_max = plan.tray;
        self.shown_w.clear();
        self.lost.clear();
        self.gauged.clear();
        for ((word, w, g), kept) in words.into_iter().zip(&plan.words) {
            match (word, kept) {
                (_, Some(gauge)) => {
                    self.shown_w.push((word, if *gauge { w + g } else { w }));
                    if *gauge && let Word::Meter(n) = word { self.gauged.push(n) }
                }
                (Word::Meter(n), None) => self.lost.push(n),
                (Word::Front, None) => {}
            }
        }
        self.tell_squeezed(want.titled > 0 && plan.title.is_none());
        (plan, dock)
    }
    fn draw_widgets(&mut self, ui: &mut Ui, r: Rect) {
        let (resp, h) = hot(ui, self.reach(r, Slot::Meters), "widgets");
        let mut x = r.left() + 16.0;
        let m = ui.input(|i| i.pointer.hover_pos());
        for (word, w) in self.shown_w.clone() {
            let Word::Meter(name) = word else {
                let q = Rect::from_min_size(pos2(x - 8.0, r.top()), vec2(w, r.height()));
                let (b, h) = hot(ui, self.reach(q, Slot::Meters), "menu-application");
                rr(ui.painter(), q.shrink2(vec2(1.0, 4.0)), R_CTRL, self.t.raised.gamma_multiply(h));
                let s = self.front_name().unwrap_or_default();
                text_clip(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, &s, semi(13.0), self.t.text, w - 16.0);
                if b.hovered() { self.peek.hover = Some(("widget menu".into(), format!("{s}\nClic : ses menus"), q.center().x)) }
                if b.clicked() { glow(ui, &b, q.shrink2(vec2(1.0, 4.0)), 10.0); self.peek.dismiss(); self.open_front() }
                x += w;
                continue;
            };
            let Some((g, s, _)) = self.widget(name) else { continue };
            let (k, tip) = Self::widget_text(name);
            let high = matches!(name, Meter::Cpu | Meter::Ram) && s.trim_end_matches(" %").parse::<f32>().is_ok_and(|v| v > 88.0);
            let y = r.center().y;
            let at = if k.is_empty() { text(ui.painter(), pos2(x + 8.0, y), Align2::CENTER_CENTER, g, icon(18.0), if high { self.t.warn } else { self.t.accent }); x + 20.0 } else { text(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, k, regular(12.0), self.t.dim).right() + 5.0 };
            let at = if self.gauged.contains(&name) { self.draw_gauge(ui.painter(), name, pos2(at + 1.0, y), if high { self.t.warn } else { self.t.accent }); at + Self::gauge_w(name) } else { at };
            text(ui.painter(), pos2(at, y), Align2::LEFT_CENTER, s, semi(12.0), if high { self.t.warn } else { self.t.dim.lerp_to_gamma(self.t.text, 0.7 + 0.3 * h) });
            if resp.hovered() && m.is_some_and(|m| m.x >= x - 8.0 && m.x < x + w - 8.0) { self.peek.hover = Some((format!("widget {name:?}"), format!("{tip}\nClic : tout voir"), x + w / 2.0 - 8.0)) }
            x += w;
        }
        if resp.clicked() && self.shown_w.iter().any(|w| w.0 != Word::Front) { self.peek.dismiss(); self.toggle(Open::Monitor) }
    }

    // ---------- îlot d'état ----------
    /// Icône et mots de l'état du réseau.
    fn net(&self) -> (&'static str, String) {
        let s = &self.v.st;
        match s.wifi {
            Some(false) if s.net_name.is_empty() => (ic::WIFI_SLASH, "Wi-Fi désactivé".into()),
            Some(true) => (ic::WIFI_HIGH, if s.net_name.is_empty() { "Wi-Fi non connecté".into() } else { format!("Wi-Fi : {}", s.net_name) }),
            _ if s.net_name.is_empty() => (ic::WIFI_SLASH, "Hors ligne".into()),
            _ => (ic::NETWORK, format!("Réseau : {}", s.net_name)),
        }
    }
    /// Zones de l'îlot : (nom, icône, texte, explication, largeur). Les états passagers (micro coupé, silence,
    /// éveil) s'ajoutent aux boutons choisis tant qu'ils durent.
    fn status_zones(&self) -> Vec<(&'static str, &'static str, String, String, f32)> {
        let s = &self.v.st;
        let on = |n: Btn| self.v.cfg.buttons.iter().any(|b| *b == n);
        let mut v = vec![];
        if on(Btn::Files) { v.push(("fichiers", ic::FOLDER, String::new(), "Fichiers\nClic : ouvrir l'explorateur".into(), 30.0)) }
        if on(Btn::Tools) { v.push(("outils", ic::SQUARES_FOUR, String::new(), "Outils\nMinuteur, fichiers gardés, capture, copies".into(), 30.0)) }
        if on(Btn::Net) { let (g, net) = self.net(); v.push(("rapide", g, String::new(), format!("{net}\nClic : réseau, Bluetooth, éteindre"), 30.0)) }
        if on(Btn::Bluetooth) { if let Some((n, _)) = &s.bt_dev { v.push(("rapide", ic::HEADPHONES, String::new(), format!("{n}\nClic : panneau rapide"), 28.0)) } else if s.bt == Some(true) { v.push(("rapide", ic::BLUETOOTH, String::new(), "Bluetooth activé\nClic : panneau rapide".into(), 28.0)) } }
        if self.v.awake { v.push(("rapide", ic::COFFEE, String::new(), "Le PC reste éveillé\nClic : panneau rapide".into(), 28.0)) }
        if s.mic_muted { v.push(("rapide", ic::MICROPHONE_SLASH, String::new(), "Micro coupé\nClic : panneau rapide".into(), 28.0)) }
        if on(Btn::Battery) && let Some((b, ch)) = s.battery { v.push(("rapide", if ch { ic::BATTERY_CHARGING } else if b > 0.5 { ic::BATTERY_HIGH } else { ic::BATTERY_LOW }, format!("{:.0} %", b * 100.0), if ch { "Batterie en charge" } else { "Batterie" }.into(), 66.0)) }
        if on(Btn::Sound) { v.push(("son", vol_icon(s.vol, s.muted), if s.muted { "Coupé".into() } else { format!("{:.0} %", s.vol * 100.0) }, "Son\nClic : volume de chaque application · Molette : régler".into(), if s.muted { 74.0 } else { 68.0 })) }
        if on(Btn::Notifs) || self.v.quiet {
            let n = self.v.notifs.len();
            let say = if self.v.quiet { "Silence : notifications en attente".into() } else if n > 1 { format!("{n} notifications") } else if n == 1 { "1 notification".into() } else { "Aucune notification".to_owned() };
            v.push(("notifs", if self.v.quiet { ic::BELL_SLASH } else { ic::BELL }, if n > 0 { n.min(99).to_string() } else { String::new() }, format!("{say}\nClic : les voir"), if n > 9 { 50.0 } else if n > 0 { 43.0 } else { 30.0 }));
        }
        if on(Btn::Guide) { v.push(("guide", "?", String::new(), format!("Tous les raccourcis\n{}", self.s.get().guide_key), 30.0)) }
        if on(Btn::Prefs) { v.push(("reglages", ic::GEAR_SIX, String::new(), "Réglages\nTaille, couleurs, contenu de la barre".into(), 30.0)) }
        v
    }
    fn draw_status(&mut self, ui: &mut Ui, r: Rect) {
        let tw = self.tray_width();
        if tw > 0.0 { self.draw_tray(ui, r) }
        let mut x = r.left() + tw + 8.0;
        for (i, (what, g, s, tip, w)) in self.status_zones().into_iter().enumerate() {
            let q = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            let (resp, h) = hot(ui, self.reach(q, Slot::Status), ("etat", i));
            if resp.clicked() { glow(ui, &resp, q.shrink2(vec2(1.0, 4.0)), 10.0) }
            rr(ui.painter(), q.shrink2(vec2(1.0, 4.0)), R_CTRL, self.t.raised.gamma_multiply(h));
            let warn = (what == "son" && self.v.st.muted) || g == ic::MICROPHONE_SLASH || g == ic::BATTERY_LOW;
            let c = if warn { self.t.warn } else { self.t.dim.lerp_to_gamma(self.t.text, 0.75 + 0.25 * h) };
            let cx = if s.is_empty() { q.center().x } else { x + 15.0 };
            if g == "?" { ui.painter().circle_stroke(q.center(), 8.5, Stroke::new(1.4, c)); text(ui.painter(), q.center(), Align2::CENTER_CENTER, "?", semi(12.0), c); }
            else { text(ui.painter(), pos2(cx, q.center().y), Align2::CENTER_CENTER, g, icon(18.0), c); }
            if !s.is_empty() { text(ui.painter(), pos2(x + 28.0, q.center().y), Align2::LEFT_CENTER, s, semi(12.0), c); }
            if resp.hovered() { self.peek.hover = Some((format!("etat {i}"), tip, q.center().x)) }
            if resp.clicked() { self.peek.dismiss(); match what { "fichiers" => self.s.act(Action::Tool(vec!["files".into()])), "outils" => self.hub_at(2), "notifs" => self.hub_at(4), "son" => self.toggle(Open::Sound), "guide" => self.toggle(Open::Guide), "reglages" => self.toggle(Open::Prefs), _ => self.toggle(Open::Quick) } }
            // Molette : volume.
            let d = ui.input(|i| i.smooth_scroll_delta().y);
            if what == "son" && resp.hovered() && d != 0.0 {
                let v = (self.v.st.vol + d / 900.0).clamp(0.0, 1.0);
                self.s.get().status.vol = v;
                self.s.act(Action::Volume(v));
                self.learn(Tip::Quick);
            }
            x += w;
        }
    }
}

#[derive(Clone)]
pub(crate) struct DockItem { app: Option<App>, key: String, name: String, wins: Vec<Win>, titled: bool, w: f32 }
impl DockItem {
    fn id(&self) -> String { if self.titled { format!("{}#{}", self.key, self.wins.first().map_or("", |w| &w.id)) } else { self.key.clone() } }
    fn icon_key(&self) -> String { if let Some(w) = self.wins.first() { w.icon_key(self.app.as_ref()) } else { format!("icon:{}", self.app.as_ref().map_or(&self.key, |a| &a.icon)) } }
}

pub(crate) fn find_app<'a>(apps: &'a [App], w: &str) -> Option<&'a App> {
    if w.is_empty() { return None }
    let l = w.to_lowercase();
    // Un jeu Steam : son lanceur porte le même numéro que sa fenêtre.
    if let Some(n) = l.strip_prefix("steam_app_") && let Some(a) = apps.iter().find(|a| a.exec.split("rungameid/").nth(1).is_some_and(|x| x.split(|c: char| !c.is_ascii_digit()).next() == Some(n))) { return Some(a) }
    // Identifiants Windows du type « {GUID}\\dossier\\app.exe ».
    if let Some(f) = l.rsplit('\\').next().filter(|f| f.ends_with(".exe")) && let Some(a) = apps.iter().find(|a| a.id.to_lowercase().ends_with(f)) { return Some(a) }
    apps.iter().find(|a| a.id.eq_ignore_ascii_case(w) || a.class.eq_ignore_ascii_case(w) || a.exec.eq_ignore_ascii_case(w))
        .or_else(|| apps.iter().find(|a| a.id.to_lowercase().rsplit('.').next() == Some(&l)))
        .or_else(|| { let f = std::path::Path::new(&l).file_stem()?.to_str()?.to_owned(); apps.iter().find(|a| a.name.to_lowercase() == f) })
}

/// Icône d'application, ou pastille avec l'initiale en attendant.
pub(crate) fn app_icon(p: &Painter, r: Rect, img: &mut Images, key: &str, name: &str, t: &Theme) {
    // Nos propres outils : le glyphe suffit.
    let base = key.split('\u{1f}').next().unwrap_or(key);
    let own = base.rsplit("lucarne-").next().filter(|_| base.contains("lucarne-")).and_then(|k| search::TOOLS.iter().find(|t| t.0 == k));
    if let Some(o) = own {
        rr(p, r, r.width() * 0.3, t.fill);
        text(p, r.center(), Align2::CENTER_CENTER, o.3, icon_fill(r.height() * 0.62), t.on_accent);
    } else if let Some(x) = img.get(key, 96) {
        p.image(x.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        rr(p, r, r.width() * 0.3, t.accent.gamma_multiply(0.25));
        let c = name.chars().next().unwrap_or('?').to_uppercase().to_string();
        text(p, r.center(), Align2::CENTER_CENTER, c, semi(r.height() * 0.5), t.accent);
    }
}
pub(crate) fn vol_icon(v: f32, muted: bool) -> &'static str {
    if muted { ic::SPEAKER_X } else if v <= 0.01 { ic::SPEAKER_NONE } else if v < 0.5 { ic::SPEAKER_LOW } else { ic::SPEAKER_HIGH }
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
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}
pub(crate) fn month_days(y: i32, m: u32) -> (u32, u32) {
    let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or_default();
    let next = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { NaiveDate::from_ymd_opt(y, m + 1, 1) }.unwrap_or_default();
    (first.weekday().num_days_from_monday(), (next - first).num_days() as u32)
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
                d.cfg = Config { welcomed: true, hints: false, ..c };
                d.status = Status { vol: 0.5, wifi: Some(true), battery: Some((0.5, false)), brightness: Some(0.5), bt: Some(true), mic_muted: true, ..Default::default() };
                d.windows = (0..9).map(|i| Win { id: i.to_string(), title: format!("Fenêtre {i}"), app: format!("app{i}"), ..Default::default() }).collect();
                d.tray = (0..12).map(|i| Tray { id: i.to_string(), name: "x".into(), ..Default::default() }).collect();
                (d.stats.cpu, d.stats.ram, d.stats.down) = ([0.5].into(), [0.5].into(), [1e6].into());
                d.desktop = true;
            }
            let mut sh = Shell::new(&ctx, s);
            for f in 0..60 {
                if f == 1 { sh.set_open(open) }
                let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(f as f64 / 30.0), focused: true, ..Default::default() };
                ctx.run_ui(raw, |ui| sh.ui(ui)).textures_delta.clear();
            }
            sh
        };
        let mut places = String::new();
        for w in [1066.0, 1600.0] {
            let size = vec2(w, 800.0);
            let screen = Rect::from_min_size(Pos2::ZERO, size).expand(0.5);
            for layout in 0..4 { for status in [Place::Bar, Place::Pill] { for info in [Info::Auto, Info::Pill, Info::Bar, Info::Top] { for solid in [false, true] {
                let mut c = Config { solid, status, notch: true, labels: info != Info::Pill, app_menu: info != Info::Top, ..Default::default() };
                c.set_layout(layout);
                c.info = info;
                let ctx = format!("largeur {w}, disposition {layout}, boutons {:?}, mesures {info:?}, pleine {solid}", c.status);
                let sh = run(c, size, Open::None);
                places += &format!("{w} {layout} {status:?} {info:?} {solid}");
                // La largeur de l'encoche dépend de l'heure qu'il est : seuls son centre et sa hauteur comptent.
                for i in Slot::FIXED { let r = sh.seen(i); places += &if i == Slot::Pill { format!(" {:.1}/{:.1}/{:.1}", r.center().x, r.top(), r.height()) } else { format!(" {:.1}/{:.1}/{:.1}/{:.1}", r.left(), r.top(), r.width(), r.height()) } }
                places += "\n";
                let v: Vec<Rect> = Slot::FIXED.into_iter().map(|i| sh.seen(i)).filter(|r| r.width() > 2.0).collect();
                for (i, a) in v.iter().enumerate() {
                    assert!(screen.contains_rect(*a), "{a:?} sort de l'écran : {ctx}");
                    for b in &v[i + 1..] { assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{a:?} et {b:?} se chevauchent : {ctx}") }
                }
                if solid { continue }
                // Chaque bulle s'ouvre du côté de son bouton, sans sortir de l'écran ; les réglages, au centre.
                for o in [Open::Quick, Open::Sound, Open::Prefs, Open::Monitor] {
                    let mut c = sh.v.cfg.clone();
                    c.solid = false;
                    let sh = run(c, size, o);
                    let r = sh.seen(Slot::Bubble);
                    places += &format!("{o:?} {:.1}/{:.1}/{:.1}/{:.1}\n", r.left(), r.top(), r.width(), r.height());
                    assert!(screen.contains_rect(r) && r.height() > 100.0, "{o:?} {r:?} : {ctx}");
                    if o == Open::Prefs { assert!((r.center() - screen.center()).length() < 1.0, "réglages hors du centre : {ctx}"); continue }
                    assert_eq!(r.center().y > 400.0, sh.low(sh.anchor(o)), "{o:?} du mauvais côté : {ctx}");
                }
            } } } }
        }
        // Places relevées avant la découpe en îlots nommés. Un écart voulu : relancer avec LUCARNE_PLACES=1 et relire la différence.
        let kept = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shell/places.txt");
        if std::env::var_os("LUCARNE_PLACES").is_some() { std::fs::write(kept, &places).unwrap() }
        let old = std::fs::read_to_string(kept).unwrap();
        let split = |s: &str| s.split([' ', '/']).map(String::from).collect::<Vec<_>>();
        assert_eq!(old.lines().count(), places.lines().count());
        for (a, b) in old.lines().zip(places.lines()) {
            let same = split(a).iter().zip(&split(b)).all(|(a, b)| a == b || matches!((a.parse::<f32>(), b.parse::<f32>()), (Ok(a), Ok(b)) if (a - b).abs() <= 0.5));
            assert!(same, "avant : {a}\naprès : {b}");
        }
    }
    #[test]
    fn durees() { assert_eq!((hms(59), hms(3661)), ("00:59".into(), "1:01:01".into())) }
}
/// Arrêts sur image : ce qu'on lit à chaque instant d'un mouvement.
#[cfg(test)]
mod mouvement {
    use super::*;
    struct Film { ctx: Context, sh: Shell, n: u32 }
    /// Un texte à l'écran : ses mots, son milieu, son opacité.
    type Seen = (String, Pos2, f32);
    fn read(shape: &Shape, v: &mut Vec<Seen>) {
        match shape {
            Shape::Vec(l) => l.iter().for_each(|s| read(s, v)),
            Shape::Text(t) => {
                let a = t.galley.rows.iter().flat_map(|r| &r.visuals.mesh.vertices).map(|x| if x.color == Color32::PLACEHOLDER { t.fallback_color.a() } else { x.color.a() }).max().unwrap_or(0);
                let a = t.override_text_color.map_or(a, |c| c.a()) as f32 / 255.0 * t.opacity_factor;
                if a > 0.02 { v.push((t.galley.text().into(), t.visual_bounding_rect().center(), a)) }
            }
            _ => {}
        }
    }
    impl Film {
        fn new(motion: Moves) -> Film {
            let (ctx, s) = (Context::default(), Shared::demo());
            s.get().cfg = Config { welcomed: true, hints: false, hub_hover: true, motion, ..Config::default() };
            s.get().store.todos = vec![Todo { text: "Relire le devis".into(), done: false }];
            let mut f = Film { sh: Shell::new(&ctx, s), ctx, n: 0 };
            for _ in 0..30 { f.next(); }
            f
        }
        fn next(&mut self) -> Vec<Seen> {
            self.n += 1;
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))), time: Some(self.n as f64 / 60.0), focused: true, ..Default::default() };
            let mut o = self.ctx.run_ui(raw, |ui| self.sh.ui(ui));
            o.textures_delta.clear();
            let mut v = vec![];
            for s in &o.shapes { read(&s.shape, &mut v) }
            v
        }
    }
    fn clock(v: &[Seen]) -> Vec<&Seen> { v.iter().filter(|t| t.0.len() == 5 && t.0.as_bytes()[2] == b':').collect() }

    /// De la pilule au coin du panneau et retour, on lit toujours l'heure, une seule fois, et elle ne saute pas.
    #[test]
    fn heure_charniere() {
        let mut f = Film::new(Moves::Lively);
        let mut at = clock(&f.next())[0].1;
        for step in 0..120 {
            if step == 1 { f.sh.hub_at(0) }
            if step == 60 { f.sh.set_open(Open::None) }
            let v = f.next();
            let c = clock(&v);
            assert!(c.len() == 1 && c[0].2 > 0.8, "image {step} : {c:?}");
            assert!(c[0].1.distance(at) < 80.0, "image {step} : de {at:?} à {:?}", c[0].1);
            at = c[0].1;
            if step == 59 { assert!(at.x < 600.0 && at.y > 20.0, "arrivée en {at:?}") }
        }
        assert!((at.x - 800.0).abs() < 120.0);
    }
    /// D'un onglet ou d'un panneau à l'autre, le verre n'est jamais vide plus de trois images.
    #[test]
    fn jamais_vide() {
        for to in 0..7 {
            let mut f = Film::new(Moves::Lively);
            f.sh.hub_at(0);
            for _ in 0..60 { f.next(); }
            if to == 0 { f.sh.set_open(Open::Calendar) } else { f.sh.set_tab(to % 6) }
            let mut void = 0;
            for step in 0..40 {
                let v = f.next();
                let glass = f.sh.seen(Slot::Pill);
                let best = v.iter().filter(|t| glass.contains(t.1) && t.1.y > glass.top() + 60.0).map(|t| t.2).fold(0.0, f32::max);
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
            let (a, b) = (of(clock(&v).first()), v.iter().find(|t| t.0.starts_with("Copié")).map_or(0.0, |t| t.2));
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
            match act { 0 => f.sh.hub_at(0), 1 => f.sh.set_tab(1), 2 => f.sh.set_open(Open::Calendar), _ => f.sh.set_open(Open::None) }
            f.next();
            let a = f.next();
            for _ in 0..30 { f.next(); }
            let b = f.next();
            assert_eq!(a.len(), b.len(), "étape {act}");
            for (a, b) in a.iter().zip(&b) { assert!(a.1.distance(b.1) < 0.5 && (a.2 - b.2).abs() < 0.02, "étape {act} : {a:?} puis {b:?}") }
        }
    }
}
#[cfg(all(test, target_os = "linux"))]
mod essais {
    use super::*;
    /// Une barre complète, sans écran. Chaque image rend les zones que l'hôte montrerait au compositeur.
    struct Banc { ctx: Context, s: S, shell: Shell, n: u32, last: Vec<ClippedPrimitive>, next: f32 }
    impl Banc {
        fn new() -> Banc {
            let (ctx, s) = (Context::default(), Shared::demo());
            {
                let mut d = s.get();
                d.cfg = Config { welcomed: true, hints: false, hub_hover: false, ..Config::plain() };
                d.windows = ["a", "b"].map(|n| Win { id: n.into(), title: format!("Fenêtre {n}"), app: n.into(), ..Default::default() }).to_vec();
            }
            let shell = Shell::new(&ctx, s.clone());
            let mut b = Banc { ctx, s, shell, n: 0, last: vec![], next: 0.0 };
            b.images(30, vec![]);
            b
        }
        /// La barre se réveille à chaque minute pour l'heure : un essai de repos ne doit pas tomber dessus.
        fn au_calme() -> Banc {
            let s = Local::now().second() as u64;
            if s >= 55 { std::thread::sleep(std::time::Duration::from_secs(60 - s)) }
            Banc::new()
        }
        fn image(&mut self, events: Vec<egui::Event>) -> Vec<Rect> {
            self.n += 1;
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))), time: Some(self.n as f64 / 60.0), focused: true, events, ..Default::default() };
            let shell = &mut self.shell;
            let mut out = self.ctx.run_ui(raw, |ui| shell.ui(ui));
            self.next = out.viewport_output.values().map(|v| v.repaint_delay.as_secs_f32()).fold(f32::MAX, f32::min);
            let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
            let d = crate::sys::damage::damage(&self.last, &prims, &out.textures_delta);
            self.last = prims;
            out.textures_delta.clear(); // aucun peintre ici pour les recevoir
            d
        }
        fn images(&mut self, n: usize, first: Vec<egui::Event>) { let mut e = Some(first); for _ in 0..n { self.image(e.take().unwrap_or_default()); } }
        /// Laisse passer `n` soixantièmes de seconde en ne dessinant que quand la barre l'a demandé, comme l'hôte.
        fn laisse(&mut self, n: u32, first: Vec<egui::Event>) {
            self.image(first);
            let (end, mut due) = (self.n + n, self.n as f32 + self.next * 60.0);
            while self.n < end { if self.n as f32 + 1.0 >= due { self.image(vec![]); due = self.n as f32 + self.next * 60.0 } else { self.n += 1 } }
        }
        fn icone(&self, key: &str) -> Pos2 { let r = self.shell.seen(Slot::Dock); pos2(r.left() + self.shell.anim[key].x.x + self.shell.unit() / 2.0, r.center().y) }
        fn survole(&mut self, key: &str) { let m = self.icone(key); self.images(40, vec![egui::Event::PointerMoved(m)]); }
    }
    /// Le premier lancement, geste par geste, sans jamais prendre l'écran en otage.
    #[test]
    fn accueil_du_premier_lancement() {
        let mut b = Banc::new();
        { let mut d = b.s.get(); d.cfg = Config::default(); d.windows.iter_mut().for_each(|w| (w.top, w.low) = (true, true)); }
        b.images(100, vec![]);
        assert_eq!(b.shell.open, Open::Welcome);
        assert!(!b.shell.modal() && !b.shell.keyboard(), "on continue à se servir de son PC");
        assert!(b.shell.seen(Slot::Dock).bottom() <= 900.0, "la barre se montre malgré les fenêtres");
        let clic = |b: &mut Banc, m: Pos2| for pressed in [true, false] { b.image(vec![egui::Event::PointerMoved(m), egui::Event::PointerButton { pos: m, button: PointerButton::Primary, pressed, modifiers: Default::default() }]); };
        let r = b.shell.seen(Slot::Bubble);
        assert!((r.center() - pos2(800.0, 450.0)).length() < 1.0);
        // La deuxième carte : l'effet est immédiat, l'accueil reste.
        clic(&mut b, pos2(r.center().x, r.top() + 150.0));
        b.images(30, vec![]);
        assert!(b.s.get().cfg.is_preset(crate::config::PRO) && b.shell.open == Open::Welcome);
        let suite = |b: &mut Banc| { let r = b.shell.seen(Slot::Bubble); clic(b, pos2(r.right() - 60.0, r.bottom() - 38.0)); b.images(60, vec![]) };
        suite(&mut b);
        // Le raccourci pressé se fête sur place ; la deuxième fois, il ouvre la recherche, puis l'accueil revient.
        b.s.get().cmds.push(Cmd::Search);
        b.images(90, vec![]);
        assert!(b.shell.open == Open::Welcome && b.shell.hello.won.is_some());
        b.s.get().cmds.push(Cmd::Search);
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Search);
        b.s.get().cmds.push(Cmd::Close);
        b.images(60, vec![]);
        assert_eq!(b.shell.open, Open::Welcome);
        // Trois idées, qui font ce qu'elles disent.
        let idee = |b: &mut Banc, i: f32| { let r = b.shell.seen(Slot::Bubble); clic(b, pos2(r.left() + 28.0 + (i + 0.5) * r.width() / 3.4, r.top() + 260.0)) };
        idee(&mut b, 0.0);
        assert!(b.s.get().store.timer.as_ref().is_some_and(|t| t.total == 300 && !t.focus));
        idee(&mut b, 1.0);
        b.images(30, vec![]);
        assert_eq!(b.shell.open, Open::Search);
        b.s.get().cmds.push(Cmd::Close);
        b.images(60, vec![]);
        // La fenêtre ouverte a le temps d'être vue.
        idee(&mut b, 2.0);
        b.images(300, vec![]);
        assert_eq!(b.shell.open, Open::None);
        b.images(700, vec![]);
        assert!(b.shell.open == Open::Welcome && b.shell.hello.tried == [true; 3]);
        // « Passer », en haut à droite, le ferme pour de bon.
        let r = b.shell.seen(Slot::Bubble);
        clic(&mut b, pos2(r.right() - 54.0, r.top() + 36.0));
        b.images(60, vec![]);
        assert!(b.shell.open == Open::None && b.s.get().cfg.welcomed);
        // Redemandé depuis les réglages, il les remplace.
        b.shell.set_open(Open::Prefs);
        b.images(10, vec![]);
        b.s.set(|c| c.welcomed = false);
        b.images(10, vec![]);
        assert_eq!(b.shell.open, Open::Welcome);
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
        b.images(20, vec![egui::Event::PointerMoved(tall.min + vec2(340.0, 30.0)), egui::Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, -80.0), phase: TouchPhase::Move, source: MouseWheelSource::Unknown, modifiers: Default::default() }]);
        assert!(b.shell.hub_tab == 1 && b.s.get().cfg.learned.get(&Tip::Hub) == Some(&Tip::DONE));
        b.shell.set_open(Open::None);
        b.images(60, vec![egui::Event::PointerMoved(pos2(800.0, 800.0))]);
        b.shell.hub_at(0);
        b.images(60, vec![]);
        assert_eq!(b.shell.seen(Slot::Pill).height(), tall.height() - welcome::TIP);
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
        assert!(b.shell.panes.is_empty(), "rien derrière : aucun flou demandé au bureau");
        b.s.get().windows[0].area = Some([600, 0, 400, 500]);
        b.images(40, vec![]);
        assert!(sous(&b) && !b.shell.panes.iter().any(|p| p.0.right() < 550.0), "flou sous l'îlot couvert seulement : {:?}", b.shell.panes);
        // Un panneau ouvert sur une fenêtre plus basse la recouvre dès le départ.
        { let mut d = b.s.get(); d.windows[0].area = Some([600, 120, 400, 500]); d.cfg.hub_hover = false }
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
        let touche = |b: &mut Banc, key: Key| b.images(4, vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
        b.s.get().cmds.push(Cmd::Search);
        b.images(40, vec![]);
        let date = b.s.get().cfg.show_date;
        tape(&mut b, "/date");
        touche(&mut b, Key::Enter);
        assert!(b.s.get().cfg.show_date != date && b.shell.open == Open::Search, "un interrupteur bascule et la liste reste");
        touche(&mut b, Key::Enter);
        assert_eq!(b.s.get().cfg.show_date, date, "Entrée encore : retour en arrière");
        // Un choix : on entre, on essaie, Échap ramène à la liste puis ferme.
        b.shell.set_open(Open::None);
        b.images(30, vec![]);
        b.s.get().cmds.push(Cmd::Search);
        b.images(40, vec![]);
        tape(&mut b, "/disposition");
        touche(&mut b, Key::Enter);
        for want in [1, 3, 2] { touche(&mut b, Key::ArrowDown); touche(&mut b, Key::Enter); assert!(b.s.get().cfg.layout() == want && b.shell.open == Open::Search) }
        touche(&mut b, Key::Escape);
        assert!(b.shell.open == Open::Search, "Échap revient d'abord à la liste");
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
        for tint in [0.0f32, 0.2, 0.45, 0.8, 1.0] { for p in &PALETTES { for dark in [true, false] { for grey in [0u8, 30, 60, 90, 128, 160, 190, 225, 255] {
            let c = Config { tint, ..Default::default() };
            let g = Theme::from_palette(p, dark).frost_over(Shell::density(&c, true, dark), grey as f32 / 255.0);
            // Le haut de l'îlot, là où la teinte est la plus légère sous les mots.
            let over = |grey: u8| Color32::from_gray(grey).blend(g.bg.gamma_multiply(0.94));
            let bg = over(grey);
            for (what, v, min) in [("texte au pire endroit", ratio(g.text, over(if dark { 255 } else { 0 })), 4.5), ("texte", ratio(g.text, bg), 4.5), ("second", ratio(g.dim, bg), 4.5), ("signe", ratio(g.accent, bg), 3.0)] {
                let w = worst.entry(format!("{what} {tint}")).or_insert((99.0, String::new()));
                if v / min < w.0 { *w = (v / min, format!("{} sombre={dark} fond={grey} : {v:.2}", p.name)) }
            }
        } } } }
        for (k, v) in &worst { println!("{k} {v:?}") }
        assert!(worst.values().all(|w| w.0 >= 1.0), "{worst:#?}");
    }
    /// L'îlot se penche vers la souris, puis revient et se rendort.
    #[test]
    fn ilot_se_penche() {
        let mut b = Banc::au_calme();
        let r = b.shell.body[Slot::Status].rect.rect();
        b.images(40, vec![egui::Event::PointerMoved(pos2(r.right() - 4.0, r.center().y))]);
        assert!((1.0..=3.0).contains(&b.shell.body[Slot::Status].lift[0].x), "{}", b.shell.body[Slot::Status].lift[0].x);
        b.images(60, vec![egui::Event::PointerGone]);
        assert!(b.shell.body.0.iter().flat_map(|x| &x.lift).all(|s| s.x == 0.0) && b.next > 0.5, "la barre se rendort");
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
                if b.shell.peek.visible() && !b.shell.peek.on() { faded += 1 }
                // La dernière image, celle où il n'est plus peint, doit bien effacer toute sa place.
                if was && !b.shell.peek.visible() { wiped = told.iter().any(|t| t.expand(1.0).contains_rect(shown)); assert!(wiped, "disposition {layout} : {shown:?} hors de {told:?}") }
            }
            assert!(faded > 2 && wiped && b.shell.peek.painted().is_none());
        }
    }
    /// Ouvrir l'historique après de très longues copies ne met en page que ce qui se voit, et suit chaque ajout.
    #[test]
    fn copies_tres_longues() {
        let mut b = Banc::new();
        b.s.get().clips = ["Été", "deux"].map(String::from).into();
        let a = b.shell.copies("");
        assert!(a.len() == 2 && Arc::ptr_eq(&a, &b.shell.copies("")));
        assert_eq!(*b.shell.copies("ete"), ["Été"]);
        b.s.get().clips.push_front("ete\n".repeat(200_000));
        assert_eq!(b.shell.copies("ete").len(), 2);
        // Au plafond, une copie de plus ne change pas le nombre.
        { let mut d = b.s.get(); d.clips.push_front("neuf".into()); d.clips.truncate(3) }
        assert_eq!(b.shell.copies("")[0], "neuf");
        b.s.get().clips.clear();
        assert!(b.shell.copies("").is_empty());
        let ctx = Context::default();
        let mut o = ctx.run_ui(RawInput::default(), |ui| { text_clip(ui.painter(), pos2(0.0, 20.0), Align2::LEFT_CENTER, &"ete\n".repeat(200_000), regular(13.0), Color32::WHITE, 200.0); });
        o.textures_delta.clear();
        let laid = o.shapes.iter().find_map(|x| if let Shape::Text(t) = &x.shape { Some(t.galley.clone()) } else { None }).unwrap();
        assert!(laid.text().len() < 300 && laid.elided && laid.size().x <= 200.0);
    }
    #[test]
    fn au_repos_rien_ne_bouge() {
        let mut b = Banc::au_calme();
        b.images(120, vec![]);
        for _ in 0..30 { assert!(b.image(vec![]).is_empty()); }
        assert!(b.next > 0.5, "la barre se réveille dans {} s", b.next);
    }
    #[test]
    fn le_centre_s_ouvre_et_se_referme_seul() {
        let mut b = Banc::new();
        b.s.get().cfg.hub_hover = true;
        b.laisse(60, vec![]);
        b.laisse(60, vec![egui::Event::PointerMoved(pos2(800.0, 30.0))]);
        assert!(b.shell.open == Open::Hub && b.shell.body[Slot::Pill].rect.done());
        b.laisse(60, vec![egui::Event::PointerGone]);
        assert!(b.shell.open == Open::None && b.shell.body[Slot::Pill].prog == 0.0, "le centre reste à l'écran");
    }
    /// La souris arrive : l'encoche répond tout de suite, puis un seul clic lance un minuteur.
    #[test]
    fn encoche_au_survol() {
        let mut b = Banc::new();
        { let mut d = b.s.get(); d.cfg = Config { welcomed: true, hints: false, ..Config::default() }; d.windows.clear(); }
        b.images(60, vec![]);
        let calme = b.shell.seen(Slot::Pill);
        b.images(12, vec![egui::Event::PointerMoved(calme.center())]);
        assert!(b.shell.open == Open::None && b.shell.seen(Slot::Pill).width() > calme.width() + 4.0);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Hub && b.shell.hub_tab == 0);
        let r = b.shell.seen(Slot::Pill);
        let m = pos2(r.right() - 14.0 - 4.0 * 94.0 + 50.0, r.bottom() - 33.0);
        for pressed in [true, false] { b.image(vec![egui::Event::PointerMoved(m), egui::Event::PointerButton { pos: m, button: PointerButton::Primary, pressed, modifiers: Default::default() }]) ; }
        assert!(b.s.get().store.timer.as_ref().is_some_and(|t| t.total == 300));
        b.images(90, vec![egui::Event::PointerMoved(pos2(5.0, 700.0))]);
        assert!(b.shell.open == Open::None);
    }
    #[test]
    fn champ_vide_rend_le_clavier() {
        let mut b = Banc::new();
        b.shell.set_open(Open::Hub);
        b.images(60, vec![egui::Event::PointerMoved(pos2(800.0, 30.0))]);
        b.shell.pill.typing = true;
        b.shell.set_tab(1);
        assert!(!b.shell.keyboard(), "changer d'onglet rend le clavier");
        // Champ cliqué, rien d'écrit, souris partie : le panneau finit par se refermer.
        b.shell.pill.typing = true;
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
        { let mut d = b.s.get(); d.desks = (0..3).map(|i| (format!("d{i}"), format!("Bureau {}", i + 1), i == 0)).collect(); d.windows[0].desks = vec!["d1".into()]; }
        b.images(60, vec![]);
        b.shell.set_open(Open::Desks);
        b.images(60, vec![]);
        let r = b.shell.seen(Slot::Bubble);
        assert!(r.height() > 200.0 && Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0)).contains_rect(r), "{r:?}");
        let mut clic = |b: &mut Banc, m: Pos2| { for pressed in [true, false] { b.image(vec![egui::Event::PointerMoved(m), egui::Event::PointerButton { pos: m, button: PointerButton::Primary, pressed, modifiers: Default::default() }]); } b.images(5, vec![]); rx.try_iter().filter(|a| !matches!(a, Action::Shots(_))).collect::<Vec<_>>() };
        let row = |i: f32| r.top() + 68.0 + i * 40.0;
        assert!(matches!(&clic(&mut b, pos2(r.right() - 50.0, row(1.0)))[..], [Action::DeskDrop(d)] if d == "d1"), "supprimer le deuxième");
        assert!(matches!(&clic(&mut b, pos2(r.left() + 60.0, row(2.0)))[..], [Action::Desktop(d)] if d == "d2"), "aller sur le troisième");
        // Automatiques : le vide de droite reviendrait aussitôt, il ne se propose pas à la suppression.
        b.s.get().cfg.desks_auto = true;
        b.images(5, vec![]);
        assert!(matches!(&clic(&mut b, pos2(r.right() - 50.0, row(2.0)))[..], [Action::Desktop(d)] if d == "d2"));
    }
    #[test]
    fn retour_a_l_encoche() {
        let mut b = Banc::new();
        for o in [Open::Music, Open::Prefs, Open::Sound, Open::Guide, Open::Calendar] {
            b.shell.set_open(Open::None);
            b.shell.hub_at(1);
            b.images(5, vec![]);
            b.shell.set_open(o);
            b.images(60, vec![]);
            assert!(b.shell.open == o && b.shell.has_back(o), "{o:?} offre un retour");
            b.shell.go_back();
            b.images(60, vec![]);
            assert!(b.shell.open == Open::Hub && b.shell.hub_tab == 1, "retour à l'onglet quitté");
        }
        // Ouvert d'ailleurs, un panneau n'a pas de retour ; la musique mène toujours à l'encoche.
        b.shell.set_open(Open::None);
        b.shell.set_open(Open::Prefs);
        assert!(!b.shell.has_back(Open::Prefs));
        b.shell.set_open(Open::None);
        b.shell.set_open(Open::Music);
        assert!(b.shell.has_back(Open::Music));
    }
    /// On lit, on essaie, on revient au même endroit, sans repasser par les menus.
    #[test]
    fn essayer_depuis_le_guide() {
        let mut b = Banc::new();
        let key = |k| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        b.shell.hub_at(5);
        b.images(5, vec![]);
        b.shell.set_open(Open::Guide);
        b.images(60, vec![]);
        // Un panneau essayé porte un retour au guide, et le guide garde le sien vers l'encoche.
        b.images(60, vec![key(Key::S)]);
        assert!(b.shell.open == Open::Sound && b.shell.has_back(Open::Sound));
        b.images(60, vec![key(Key::Escape)]);
        assert!(b.shell.open == Open::Guide && guide::KEYS[b.shell.guide_sel].0 == 'S' && b.s.get().cfg.tried == "S");
        // Un simple interrupteur s'essaie sur place, et se défait de même.
        b.images(30, vec![key(Key::Z)]);
        assert!(b.shell.open == Open::Guide);
        b.images(30, vec![key(Key::K)]);
        assert!(b.shell.open == Open::Guide && b.s.get().store.timer.is_some());
        b.images(30, vec![key(Key::K)]);
        assert!(b.s.get().store.timer.is_none());
        // Un essai qui prend l'écran laisse un retour dans l'encoche, même barre cachée.
        b.shell.guide_sel = 0;
        b.images(60, vec![key(Key::V)]);
        b.shell.set_open(Open::None);
        b.s.get().cfg.preset(0);
        b.images(400, vec![]);
        assert!(b.shell.touring() && b.shell.body[Slot::Pill].rect.rect().bottom() > 10.0, "le retour reste à portée");
        b.shell.set_open(Open::Guide);
        b.images(60, vec![]);
        assert!(guide::KEYS[b.shell.guide_sel].0 == 'V');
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
        assert!(b.shell.open == Open::None && b.shell.body[Slot::Bubble].prog == 0.0, "le panneau se referme");
        assert!(b.s.get().toast.as_ref().is_some_and(|t| t.0.contains("souci")));
        b.shell.set_open(Open::Quick);
        b.images(60, vec![]);
        assert!(b.shell.open == Open::Quick && b.shell.body[Slot::Bubble].prog == 1.0, "les autres s'ouvrent toujours");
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
        assert!(b.shell.open == Open::Sound && b.shell.body[Slot::Bubble].prog == 1.0, "réparé, il revient");
        b.shell.set_open(Open::None);
        b.images(60, vec![]);
        // Un îlot s'efface, revient deux secondes plus tard, et reste éteint à la troisième erreur de suite.
        ON.set("Status");
        b.image(vec![]);
        assert!(b.shell.body[Slot::Status].back > b.shell.now && b.shell.body[Slot::Dock].back == 0.0);
        ON.set("");
        b.images(130, vec![]);
        assert!(b.shell.body[Slot::Status].back < b.shell.now && b.shell.body[Slot::Status].falls.fails() == 1);
        ON.set("Status");
        for _ in 0..2 { b.shell.body[Slot::Status].back = 0.0; b.image(vec![]); }
        assert_eq!(b.shell.body[Slot::Status].back, f64::INFINITY);
        ON.set("");
    }
    /// Un réglage allumé qui n'a pas trouvé sa place est signalé, et seulement lui.
    #[test]
    fn manque_de_place_signale() {
        let mut b = Banc::new();
        assert!(b.s.get().squeezed.is_empty());
        { let mut d = b.s.get(); d.cfg.info = Info::Bar; (d.stats.cpu, d.stats.ram) = ([0.5].into(), [0.5].into()); d.windows = (0..12).map(|i| Win { id: i.to_string(), title: "Fenêtre".into(), app: i.to_string(), ..Default::default() }).collect(); }
        b.images(60, vec![]);
        assert!(!b.s.get().squeezed.is_empty(), "douze applications ne laissent pas de place aux mesures");
        b.s.get().cfg.info = Info::Pill;
        b.images(60, vec![]);
        assert!(b.s.get().squeezed.is_empty());
    }
    #[test]
    fn une_bulle_fait_venir_sa_barre() {
        let mut b = Banc::new();
        b.s.get().cfg.preset(0);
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
            { b.s.get().cfg.choose(i); }
            b.images(120, vec![]);
            assert!(b.shell.open == Open::Prefs);
            let (r, screen) = (b.shell.body[Slot::Bubble].rect.rect(), b.shell.width);
            assert!((r.center().x - screen / 2.0).abs() < 1.0 && (r.center().y - b.shell.pill.screen_h / 2.0).abs() < 1.0, "préréglage {i} : {r:?}");
            if let Some(o) = seen { assert!((o.min - r.min).length() < 1.0 && (o.max - r.max).length() < 1.0, "préréglage {i} : {o:?} puis {r:?}") }
            seen = Some(r);
        }
    }
    #[test]
    fn la_barre_reste_tant_que_la_souris_est_au_bord() {
        let mut b = Banc::new();
        { let mut d = b.s.get(); (d.windows[0].top, d.windows[0].low) = (true, true); }
        b.images(10, vec![]);
        assert!(b.shell.vis[Band::Main].hidden);
        let low = b.shell.low(Slot::Dock) as usize;
        { let mut d = b.s.get(); (d.edge_hit[low], d.edge_held[low]) = (Some(String::new()), Some(String::new())); }
        b.images(300, vec![]);
        assert!(!b.shell.vis[Band::Main].hidden, "souris immobile au bord");
        b.s.get().edge_held[low] = None;
        b.images(300, vec![]);
        assert!(b.shell.vis[Band::Main].hidden, "souris partie");
    }
    #[test]
    fn chaque_ecran_sa_barre() {
        let mut b = Banc::new();
        b.shell.screen = "DP-1".into();
        // Une fenêtre de l'autre écran ne cache pas cette barre, une d'ici si.
        { let mut d = b.s.get(); (d.windows[0].top, d.windows[0].low, d.windows[0].out) = (true, true, "HDMI-1".into()); }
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
        assert!(s.get().want == 1 && !s.get().want_net, "un écran débranché ne compte plus");
    }
    #[test]
    fn touche_tenue_connue_apres_l_ouverture() {
        let mut b = Banc::new();
        b.s.get().cmds.push(Cmd::Switch);
        b.images(3, vec![]);
        assert!(b.shell.open == Open::Switch && !b.shell.held_open);
        b.shell.super_held = true;
        b.images(2, vec![]);
        b.shell.super_held = false;
        b.images(2, vec![]);
        assert!(b.shell.open == Open::None, "relâcher la touche valide le choix");
    }
    /// Le nom de l'application est en haut à gauche en deux barres : son étiquette sort du haut, elle aussi.
    #[test]
    fn etiquette_du_menu_du_bon_bord() {
        let mut b = Banc::new();
        { let mut d = b.s.get(); d.cfg.set_layout(3); d.cfg.app_menu = true; d.windows[0].active = true; }
        b.images(60, vec![]);
        assert_eq!(b.shell.shown_w.first().map(|w| w.0), Some(Word::Front));
        let r = b.shell.seen(Slot::Meters);
        b.images(60, vec![egui::Event::PointerMoved(pos2(r.left() + 24.0, r.center().y))]);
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
            assert!(b.shell.peek.on() && b.shell.peek.low == low, "aperçu en bas : {low}");
        }
        b.images(60, vec![egui::Event::PointerMoved(top)]);
        b.laisse(120, vec![egui::Event::PointerGone]);
        assert!(!b.shell.peek.visible());
    }
    /// Barre rappelée par le bord : l'îlot sous la souris arrive avant les autres, et tout finit en place, au repos.
    #[test]
    fn la_barre_sort_depuis_la_souris() {
        let mut b = Banc::new();
        { let mut d = b.s.get(); d.cfg.set_layout(1); d.cfg.edge = Edge::Wide; for w in &mut d.windows { w.low = true } }
        b.laisse(90, vec![]);
        assert!(b.shell.vis[Band::Main].hidden);
        b.image(vec![egui::Event::PointerMoved(pos2(1590.0, 899.0))]);
        let (mut near, mut apps) = (0, 0);
        for n in 1..90 {
            b.image(vec![]);
            let top = |i: Slot| b.shell.body[i].rect.rect().bottom();
            if near == 0 && top(Slot::Status) > 20.0 { near = n }
            if apps == 0 && top(Slot::Dock) > 20.0 { apps = n }
        }
        assert!(near > 0 && near + 2 < apps, "boutons {near}, applications {apps}");
        assert!(b.shell.body.0.iter().all(|x| x.rect.done() && x.near.is_none()));
        // Endormie entre deux images, elle arrive quand même jusqu'au bout.
        b.laisse(120, vec![egui::Event::PointerMoved(pos2(800.0, 300.0))]);
        assert!(b.shell.vis[Band::Main].hidden);
        b.laisse(90, vec![egui::Event::PointerMoved(pos2(1590.0, 899.0))]);
        assert!([Slot::Dock, Slot::Status].iter().all(|i| b.shell.body[*i].rect.done() && b.shell.body[*i].rect.rect().top() == Y));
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
            let click = |pressed| egui::Event::PointerButton { pos: m, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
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
        let click = |pressed| egui::Event::PointerButton { pos: m, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        b.images(3, vec![egui::Event::PointerMoved(m), click(true)]);
        assert!(!b.image(vec![click(false)]).is_empty());
        b.images(200, vec![egui::Event::PointerGone]);
        for _ in 0..20 { assert!(b.image(vec![]).is_empty()) }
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
    #[test]
    fn jeu_steam_sous_son_lanceur() {
        let a = crate::sys::parse_desktop("Wuthering Waves", "[Desktop Entry]\nType=Application\nName=Wuthering Waves\nExec=steam steam://rungameid/3513350\nIcon=steam_icon_3513350\n", "fr").unwrap();
        let v = [a];
        assert!(find_app(&v, "steam_app_3513350").is_some());
        for w in ["steam_app_351335", "steam_app_0", "steam_app_default", "steam_app_"] { assert!(find_app(&v, w).is_none(), "{w}") }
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
}
