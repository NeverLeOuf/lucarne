//! Ce qu'est une pièce : un îlot ou un panneau qui garde son état chez lui, dans son fichier.
//!
//! Elle regarde la barre à travers `Look`, dessine avec `Cx`, et demande le reste par `Ask` : elle ne touche jamais à `Shell`,
//! qui exécute ces demandes une fois le dessin fini.
use super::*;
use crate::query::Intent;

/// Un îlot, toujours à l'écran quand la barre l'est.
pub(super) trait Island {
    /// Écrit ce qu'il lui faudrait dans la demande commune ; `place::solve` partage.
    fn want(&mut self, _: &Painter, _: &Look, _: &mut place::Want) {}
    /// Ce qu'il a obtenu.
    fn got(&mut self, _: &place::Plan) {}
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx);
}
/// Un panneau, qui naît d'un îlot.
pub(super) trait Panel {
    fn size(&self, cx: &Look) -> Vec2;
    /// Il s'ouvre : c'est ici qu'il repart à neuf.
    fn open(&mut self, _: &mut Cx) {}
    /// Échap : recule d'un pas dans le panneau. Faux s'il n'y avait rien à quitter, il se ferme alors.
    fn back(&mut self) -> bool {
        false
    }
    /// Il est refermé depuis un moment : il rend ce qui pèse. `open` doit savoir repartir d'ici.
    fn shut(&mut self) {}
    /// L'îlot d'où il sort cette fois, si ce n'est pas celui de la liste.
    fn from(&self) -> Option<Slot> {
        None
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx);
}

/// D'où sort un panneau. La pilule se transforme ; une bulle sort sous un îlot, et la barre reste utilisable.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Anchor {
    Pill,
    Under(Slot),
    /// Au milieu de l'écran : il ne bouge pas quand on change la barre depuis lui.
    Center,
}
use Anchor::*;

macro_rules! panels {
    ($($open:ident $field:ident: $piece:ty, $from:expr;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Open { None, $($open),* }
        impl Open {
            pub(super) fn from(self) -> Option<Anchor> { match self { Open::None => None, $(Open::$open => Some($from)),* } }
            #[cfg(all(test, target_os = "linux"))]
            pub(super) const ALL: &[Open] = &[$(Open::$open),*];
            /// L'îlot qui le porte.
            pub(super) fn slot(self) -> Option<Slot> { self.from().map(|a| if a == Pill { Slot::Pill } else { Slot::Bubble }) }
        }
        /// Toutes les pièces, chacune avec son état.
        #[derive(Default)]
        pub(super) struct Pieces { pub dock: dock::Dock, pub meters: meters::Meters, pub status: status::Status, pub pill: pill::Pill, $(pub $field: $piece),* }
        impl Pieces {
            pub fn panel(&self, o: Open) -> Option<&dyn Panel> { match o { Open::None => None, $(Open::$open => Some(&self.$field)),* } }
            /// Plus rien d'ouvert : chaque panneau rend ce qu'il gardait.
            pub fn shut(&mut self) { $(self.$field.shut();)* }
            pub fn panel_mut(&mut self, o: Open) -> Option<&mut dyn Panel> { match o { Open::None => None, $(Open::$open => Some(&mut self.$field)),* } }
        }
    };
}
// Ajouter un panneau : son fichier, et une ligne ici.
panels! {
    Search search: search::Search, Pill;
    Switch switch: switch::Switch, Pill;
    Clip clip: clip::Clip, Pill;
    Hub hub: hub::Hub, Pill;
    Calendar calendar: calendar::Calendar, Pill;
    Music music: music::Music, Pill;
    Guide guide: guide::Guide, Pill;
    Layout arrange: arrange::Arrange, Pill;
    Codes codes: vault::Codes, Pill;
    Shelf shelf: shelf::Shelf, Pill;
    Card headset: headset::Card, Pill;
    Quick quick: quick::Quick, Under(Slot::Status);
    Net net: net::Net, Under(Slot::Status);
    Bluetooth bluetooth: bluetooth::Bluetooth, Under(Slot::Status);
    Power power: power::Power, Under(Slot::Status);
    Sound sound: sound::Sound, Under(Slot::Status);
    Ai ai: ai_panel::AiPanel, Under(Slot::Status);
    Screen screen: screen::Screen, Under(Slot::Status);
    BarMenu bar_menu: bar_menu::BarMenu, Under(Slot::Pill);
    Tray tray: tray::TrayMenu, Under(Slot::Status);
    Monitor monitor: monitor::Monitor, Under(Slot::Meters);
    App app: app::AppMenu, Under(Slot::Dock);
    Desks desks: desks::Desks, Under(Slot::Dock);
    Launcher launcher: launcher::Launcher, Under(Slot::Dock);
    Phone phone: phone::Phone, Pill;
    Prefs prefs: prefs::Prefs, Center;
    Studio studio: studio::Studio, Center;
    Welcome welcome: welcome::Welcome, Pill;
    Agents agents: agents::Agents, Pill;
}
impl Pieces {
    /// La bulle n'a rien à elle : elle montre un panneau.
    pub fn island(&mut self, i: Slot) -> Option<&mut dyn Island> {
        Some(match i {
            Slot::Dock => &mut self.dock,
            Slot::Meters => &mut self.meters,
            Slot::Status => &mut self.status,
            Slot::Pill => &mut self.pill,
            Slot::Bubble => return None,
        })
    }
}

/// Un code pendant un partage d'écran : il se copie toujours d'un clic.
pub(super) const HIDDEN: &str = "••• •••";

/// Ce qu'une pièce demande à la barre, exécuté dans l'ordre une fois son dessin fini.
pub(super) enum Ask {
    Open(Open),
    Toggle(Open),
    Hub(usize), // l'encoche sur un onglet, sans attendre la souris ; une seconde fois la referme
    Page(usize), // l'encoche sur un onglet, et elle suit la souris
    Day(NaiveDate), // le calendrier sur un jour
    Settings(&'static str), // les réglages à une page
    App(String), // le menu d'une application de la barre
    Ai(Slot),   // mini-panneau IA ancré sous le widget cliqué
    Screen(Slot), // mini-panneau Temps d'écran ancré sous le widget cliqué
    BarMenu(Slot), // menu clic droit sur un îlot ou la pilule
    EditWidgets(bool), // mode réorganisation directe sur la barre
    DragWidget(Option<(Module, Pos2)>), // glisser-déposer d'un widget sur la barre
    MoveWidget(Module, Side, Option<Module>), // déplace un widget sur un côté ou avant un voisin
    CycleWidget(Side, Module, i32), // molette Smart Stack : fait tourner la carte active d'un emplacement
    Front,                          // celui de l'application au premier plan
    Menu(String),                   // celui d'une icône de notification
    Fill(String),                   // la recherche, déjà remplie
    Name(String),                   // une copie à garder sous un nom
    Key(char),                      // une fonction du guide
    Try(char),                      // la même, à l'essai : on revient au guide ensuite
    Learn(Tip),
    Welcomed,
    Setup, // les étapes de l'accueil remises à plus tard
}

/// La barre à cet instant, en dehors des pièces.
#[derive(Clone, Copy)]
pub(super) struct Scene {
    pub t: Theme,
    pub open: Open,
    pub now: f64,
    pub clock: DateTime<Local>,
    pub width: f32, // de l'écran, comme `high`
    pub high: f32,
    pub band: f32,                   // la plus haute des deux bandes de la barre
    pub brim: f32,                   // bas du verre : les pieds de panneau s'y tiennent
    pub veil: f32,                   // rien de la ligne d'onglets ne se montre à gauche d'ici
    pub hub: bool,                   // le panneau central sort de la pilule
    pub tray: usize,                 // icônes de notification qui tiennent
    pub lead: bool,                  // les ordres sont pour cette barre
    pub held: bool,                  // Alt ou Meta tenue
    pub touring: bool,               // une fonction du guide est à l'essai
    pub notched: bool,               // encoche soudée au bord
    pub edit_widgets: bool,          // mode édition directe des widgets sur la barre
    pub drag_widget: Option<Module>, // widget en cours de glissement sur la barre
    pub low: [bool; 5],              // îlots du bord bas
    pub shut: [bool; 5],             // îlots sans panneau
}
/// Ce qu'une pièce peut lire.
#[derive(Clone, Copy)]
pub(super) struct Look<'a> {
    pub s: &'a S,
    pub v: &'a View,
    pub scene: Scene,
}
impl std::ops::Deref for Look<'_> {
    type Target = Scene;
    fn deref(&self) -> &Scene {
        &self.scene
    }
}
impl Look<'_> {
    pub fn low(&self, i: Slot) -> bool {
        self.low[i as usize]
    }
    /// En bas, une zone cliquable descend jusqu'au bord de l'écran : la souris lancée contre lui tombe juste.
    /// En haut, non : ce bord appartient aux onglets des navigateurs.
    pub fn reach(&self, r: Rect, i: Slot) -> Rect {
        if i != Slot::Bubble && self.low(i) && self.shut[i as usize] {
            r.with_max_y(r.bottom().max(self.high))
        } else {
            r
        }
    }
    pub fn tray_items(&self) -> &[Tray] {
        if self.v.cfg.tray {
            &self.v.tray[..self.v.tray.len().min(self.tray)]
        } else {
            &[]
        }
    }
    pub fn tray_width(&self) -> f32 {
        place::tray_width(self.tray_items().len())
    }
    /// Un fichier familier : dossier ou non, None s'il a disparu. Pas encore regardé, il est supposé là.
    pub fn known(&self, p: &std::path::Path) -> Option<bool> {
        self.s
            .get()
            .known
            .get(p)
            .copied()
            .unwrap_or(Some(p.extension().is_none()))
    }
    pub fn is_dir(&self, p: &std::path::Path) -> bool {
        self.known(p) == Some(true)
    }
    /// Ce qui part, de 0 (encore là) à 1 (parti). Rien d'autre ne commence tant qu'il n'a pas presque fini.
    pub fn leaving(&self, ui: &Ui, since: f64) -> f32 {
        let k = if pace().kind == Motion::Off {
            1.0
        } else {
            ((self.now - since) as f32 * pace().speed / LEAVE).clamp(0.0, 1.0)
        };
        if k < 1.0 {
            ui.ctx().request_repaint()
        }
        k
    }
    /// Tirer une ligne emporte ses fichiers vers une autre application. Le clic simple garde son sens.
    pub fn carry(&self, ui: &Ui, resp: &Response, files: &[std::path::PathBuf]) {
        let far = ui.input(|i| {
            i.pointer.primary_down()
                && i.pointer
                    .press_origin()
                    .zip(i.pointer.latest_pos())
                    .is_some_and(|(a, b)| resp.interact_rect.contains(a) && a.distance(b) > 8.0)
        });
        // Passé le seuil d'un clic, egui ne dit plus sur quoi on appuie : seul le point d'appui compte.
        if far && !files.is_empty() {
            let mut d = self.s.get();
            if !d.drag.mine {
                d.drag.out = files.to_vec()
            }
        }
    }
    pub fn chip(&self, ui: &Ui, mut r: Rect, s: &str, id: &str) -> bool {
        let (resp, h) = tap(ui, &mut r, id);
        rr(
            ui.painter(),
            r,
            R_CTRL,
            self.t.raised.lerp_to_gamma(self.t.line, h),
        );
        text(
            ui.painter(),
            r.center(),
            Align2::CENTER_CENTER,
            s,
            semi(12.0),
            self.t.text,
        );
        resp.clicked()
    }
    pub fn set_streams(&self, ids: Vec<String>, vol: Option<f32>, mute: Option<bool>) {
        // Moins d'un point d'écart : rien à envoyer au système.
        let shift = vol.is_some_and(|v| {
            self.v
                .streams
                .iter()
                .any(|s| ids.contains(&s.id) && (s.vol * 100.0).round() != (v * 100.0).round())
        });
        let mut d = self.s.get();
        for s in d.streams.iter_mut().filter(|s| ids.contains(&s.id)) {
            if let Some(v) = vol {
                s.vol = v
            }
            if let Some(m) = mute {
                s.muted = m
            }
        }
        drop(d);
        if let Some(v) = vol.filter(|_| shift) {
            self.s.act(Action::StreamVolume(ids.clone(), v))
        }
        if let Some(m) = mute {
            self.s.act(Action::StreamMute(ids, m))
        }
    }
    pub fn pin(&self, id: &str) {
        let mut on = false;
        self.s.set(|c| {
            on = !c.pinned.iter().any(|p| p == id);
            if on {
                c.pinned.push(id.into())
            } else {
                c.pinned.retain(|p| p != id)
            }
        });
        self.s.toast(if on {
            "Épinglée à la barre"
        } else {
            "Retirée de la barre"
        });
    }
    pub fn apply(&self, i: Intent) {
        apply(self.s, i)
    }
}

/// De quoi dessiner et demander. Ce qui est prêté ici revient à la barre après le dessin.
pub(super) struct Cx<'a> {
    pub look: Look<'a>,
    pub img: &'a mut Images,
    pub peek: &'a mut extras::Peek,
    pub beat: &'a mut pill::Beat,
    pub wave: (f64, Vec2), // début de l'arrivée des cartes, et d'où elles viennent
    pub typing: bool,      // un champ de l'encoche a le clavier
    pub asks: Vec<Ask>,
}
impl<'a> std::ops::Deref for Cx<'a> {
    type Target = Look<'a>;
    fn deref(&self) -> &Look<'a> {
        &self.look
    }
}
impl Cx<'_> {
    pub fn ask(&mut self, a: Ask) {
        self.asks.push(a)
    }
    pub fn go(&mut self, o: Open) {
        self.ask(Ask::Open(o))
    }
    pub fn toggle(&mut self, o: Open) {
        self.ask(Ask::Toggle(o))
    }
    pub fn key(&mut self, c: char) {
        self.ask(Ask::Key(c))
    }
    pub fn learn(&mut self, t: Tip) {
        self.ask(Ask::Learn(t))
    }
    /// Arrivée en cascade : la n-ième carte part un peu après la précédente.
    pub fn rise(&self, ui: &mut Ui, base: f32, r: Rect, n: usize) -> (Rect, Painter) {
        let pace = pace();
        let k = if pace.kind == Motion::Off {
            1.0
        } else {
            (((self.now - self.wave.0) as f32 * pace.speed - n as f32 * 0.022) / 0.30)
                .clamp(0.0, 1.0)
        };
        let e = ease(k);
        if k < 1.0 {
            ui.ctx().request_repaint()
        }
        ui.set_opacity(base * e);
        (
            if pace.kind == Motion::Calm {
                r
            } else {
                r.translate(self.wave.1 * (1.0 - e))
            },
            ui.painter().clone(),
        )
    }
}

/// Petit titre d'une zone.
pub(super) fn title(p: &Painter, pos: Pos2, s: &str, t: &Theme) {
    text(p, pos, Align2::LEFT_CENTER, s, semi(12.0), t.dim);
}
/// Une touche du panneau, prise avant tout le monde.
pub(super) fn pressed(ui: &Ui, k: Key) -> bool {
    ui.is_enabled() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, k))
}
/// Note une intention écrite : minuteur, rendez-vous, tâche.
pub(super) fn apply(s: &S, i: Intent) {
    {
        let mut d = s.get();
        match &i {
            Intent::Timer { secs, focus } => {
                d.store.timer = Some(Timer {
                    end: Local::now() + chrono::Duration::seconds(*secs as i64),
                    total: *secs,
                    focus: *focus,
                })
            }
            Intent::Event { title, at } => {
                d.store.events.push(Event {
                    title: title.clone(),
                    at: *at,
                    ..Default::default()
                });
                d.store.events.sort_by_key(|e| e.at)
            }
            Intent::Todo(t) => d.store.todos.insert(
                0,
                Todo {
                    text: t.clone(),
                    done: false,
                },
            ),
            Intent::Value(_) => {}
        }
    }
    match i {
        Intent::Value(v) => {
            s.act(Action::Copy(v.replace('\u{202f}', "")));
            s.toast("Résultat copié")
        }
        Intent::Event { title, .. } => {
            s.save_store();
            s.toast(format!("« {title} » ajouté"))
        }
        Intent::Todo(_) => {
            s.save_store();
            s.toast("Tâche ajoutée")
        }
        _ => s.save_store(),
    }
}
