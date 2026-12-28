//! Les outils : une fenêtre chacun, même binaire, même thème que la barre.
mod brain;
mod calc;
mod files;
pub mod mesures;
pub mod notes;
mod ops;
mod photos;
mod settings;
mod tasks;
mod typo;
use crate::{state::*, theme::*};
use std::sync::Arc;

pub use settings::{LAYOUTS, Settings as Prefs, layout_tiles};
pub trait Tool {
    fn ui(&mut self, ui: &mut egui::Ui);
    /// Appelé à la fermeture de la fenêtre.
    fn close(&mut self) {}
    /// Avant chaque image : ce que le clavier et la souris ont fait.
    fn input(&mut self, _: &egui::Context, _: &mut egui::RawInput) {}
}

pub fn make(name: &str, arg: &str, ctx: &egui::Context, s: &S) -> Option<Box<dyn Tool>> {
    Some(match name {
        "files" => Box::new(files::Files::new(ctx, s, arg)),
        "tasks" => Box::new(tasks::Tasks::new(ctx, s, arg)),
        "notes" => Box::new(notes::Notes::new(ctx, s, arg)),
        "calc" => Box::new(calc::Calc::new(s)),
        "photos" => Box::new(photos::Photos::new(ctx, s, arg)),
        "settings" => Box::new(settings::Settings::at(s, arg)),
        _ => return None,
    })
}

pub fn theme(s: &S) -> Theme {
    let d = s.get();
    let dark = match d.cfg.theme {
        Shade::Dark => true,
        Shade::Light => false,
        Shade::Auto => d.prefers_dark.unwrap_or(true),
    };
    let hue = d.cfg.accent.hue();
    if let Some(p) = d.cfg.palette.palette() {
        let t = Theme::from_palette(p, dark);
        return hue.map_or(t, |h| t.accented(h));
    }
    let mut seed = d.seed;
    if let Some(h) = hue {
        seed.accent_h = h;
        seed.accent_c = seed.accent_c.max(0.12)
    }
    Theme::from_seed(seed, dark)
}

pub const TITLES: [(&str, &str); 6] = [
    ("files", "Fichiers"),
    ("tasks", "Moniteur"),
    ("notes", "Notes"),
    ("calc", "Calculatrice"),
    ("photos", "Photos"),
    ("settings", "Réglages de Lucarne"),
];
pub fn icon() -> egui::IconData {
    let i =
        crate::services::svg(include_bytes!("../../assets/lucarne.svg"), 128).unwrap_or_default();
    egui::IconData {
        width: i.resolution()[0] as u32,
        height: i.resolution()[1] as u32,
        rgba: i
            .pixels()
            .iter()
            .flat_map(|p| p.to_srgba_unmultiplied())
            .collect(),
    }
}

struct Win {
    tool: Box<dyn Tool>,
    remake: Box<dyn Fn() -> Option<Box<dyn Tool>>>,
    falls: crate::guard::Retry,
    s: S,
    t: Theme,
    z: f32,
    worn: crate::fonts::Worn,
    #[cfg(windows)]
    private: bool, // des notes : jamais dans un partage d'écran
    paste: crate::services::Paste,
}
impl eframe::App for Win {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let t = theme(&self.s);
        if t != self.t {
            self.t = t;
            t.apply(ui.ctx())
        }
        // Seulement quand le réglage change : Ctrl + et Ctrl - restent libres dans chaque fenêtre.
        let z = self.s.get().cfg.zoom();
        if z != self.z {
            self.z = z;
            ui.ctx().set_zoom_factor(z)
        }
        {
            let d = self.s.get();
            crate::ui::set_pace(d.cfg.pace(d.still));
            crate::haptic::follow(&d);
            let f = d.font();
            drop(d);
            self.worn.follow(ui.ctx(), &f)
        }
        #[cfg(windows)]
        crate::sys::shield(_frame, self.private && self.s.get().cfg.discreet);
        if crate::guard::catch(|| self.tool.ui(ui)).is_none() {
            self.fell(ui.ctx())
        }
        crate::services::copied(ui.ctx());
        crate::ui::draw_glow(ui, &self.t);
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        self.t.bg.to_normalized_gamma_f32()
    }
    fn raw_input_hook(&mut self, c: &egui::Context, i: &mut egui::RawInput) {
        self.tool.input(c, i);
        self.paste.keys(c, i)
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.tool.close();
        self.s.flush()
    }
}
impl Win {
    /// L'outil est tombé : il garde ce qu'il peut (notes, onglets), puis repart à neuf dans la même fenêtre. Trop de fois de suite, elle se ferme.
    fn fell(&mut self, c: &egui::Context) {
        crate::guard::catch(|| self.tool.close());
        self.falls.fell();
        let new = (self.falls.fails() < 4)
            .then(|| crate::guard::catch(&self.remake).flatten())
            .flatten();
        match new {
            Some(t) => self.tool = t,
            None => {
                self.s.flush();
                std::process::exit(1)
            }
        }
        c.request_repaint();
    }
}

pub fn run(name: &str, arg: &str) -> Result<(), String> {
    let title = TITLES
        .iter()
        .find(|t| t.0 == name)
        .ok_or(format!("commande inconnue : {name}"))?
        .1;
    let size = match name {
        "files" => [1080.0, 700.0],
        "tasks" => [980.0, 700.0],
        "notes" => [900.0, 640.0],
        "calc" => [380.0, 600.0],
        "photos" => [1100.0, 760.0],
        _ => [720.0, 720.0],
    };
    crate::guard::install(|| {});
    let s = Shared::new();
    let z = s.get().cfg.zoom();
    let size = [(size[0] * z).min(1500.0), (size[1] * z).min(920.0)];
    // Bonne palette dès la première image.
    let look = s.clone();
    if let Some(seed) = crate::sys::cached_seed() {
        s.get().seed = seed
    }
    s.get().prefers_dark = crate::sys::prefers_dark();
    s.get().still = crate::sys::still();
    let opt = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(size)
            .with_min_inner_size([360.0, 420.0])
            .with_app_id(format!("lucarne-{name}"))
            .with_icon(icon())
            .with_drag_and_drop(true),
        // Copier et coller passent par `Paste` : rien n'attend l'application d'en face.
        clipboard_shortcuts: false,
        ..Default::default()
    };
    let (name, arg) = (name.to_owned(), arg.to_owned());
    eframe::run_native(
        title,
        opt,
        Box::new(move |cc| {
            let mut worn = crate::fonts::Worn::default();
            worn.follow(&cc.egui_ctx, &look.get().font());
            let ctx = cc.egui_ctx.clone();
            let _ = look.wake.set(Box::new(move || ctx.request_repaint()));
            let l = look.clone();
            crate::guard::service("look", move || crate::services::look(&l, false));
            if matches!(&*name, "files" | "photos") {
                crate::services::spawn("vignettes", || crate::services::trim_thumbs(100 << 20))
            }
            #[cfg(windows)]
            let private = name == "notes";
            #[cfg(target_os = "linux")]
            if name == "notes" {
                let l = look.clone();
                crate::guard::service("ecran-vu", move || crate::sys::cast_loop(&l))
            }
            let t = theme(&look);
            t.apply(&cc.egui_ctx);
            let (c, l) = (cc.egui_ctx.clone(), look.clone());
            let remake = Box::new(move || make(&name, &arg, &c, &l));
            let tool = remake().ok_or("outil inconnu")?;
            Ok(Box::new(Win {
                tool,
                remake,
                falls: crate::guard::Retry::new(),
                s: look,
                t,
                z: 0.0,
                worn,
                #[cfg(windows)]
                private,
                paste: Default::default(),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}

/// Une erreur du disque, dite pour qu'on sache quoi faire.
pub fn plain(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::PermissionDenied => "accès refusé, tu n'as pas les droits ici",
        K::NotFound => "introuvable, déplacé ou supprimé entre-temps",
        K::StorageFull => "le disque est plein, libère de la place",
        K::ReadOnlyFilesystem => "ce disque est en lecture seule",
        K::AlreadyExists => "ce nom est déjà pris",
        K::ResourceBusy => "encore utilisé par une autre application",
        _ => return e.to_string(),
    }
    .into()
}
/// « 1 élément », « 3 éléments ».
pub fn elems(n: usize) -> String {
    format!("{n} élément{}", if n > 1 { "s" } else { "" })
}

/// Une tâche longue (copie, déplacement…) suivie par l'interface.
pub struct Job {
    pub label: String,
    pub said: String, // à dire une fois fini
    pub back: bool,   // cela s'annule
    pub done: bool,
    pub error: Option<String>,
    pub prog: Arc<ops::Prog>,
    pub at: std::time::Instant,
}
impl Default for Job {
    fn default() -> Self {
        Job {
            label: String::new(),
            said: String::new(),
            back: false,
            done: false,
            error: None,
            prog: Default::default(),
            at: std::time::Instant::now(),
        }
    }
}
pub type JobRef = Arc<std::sync::Mutex<Job>>;
