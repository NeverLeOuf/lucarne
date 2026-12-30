//! Le premier lancement : une petite carte sortie de l'encoche. On salue, un geste à essayer, un bouton.
//! L'accueil ne prend ni le clavier ni les clics d'à côté : on essaie pour de vrai pendant qu'il est là, et il attend.
use super::*;
use std::sync::Mutex;

const SIZE: Vec2 = vec2(560.0, 288.0);
const PAD: f32 = 24.0;
/// Là où lâcher le fichier.
const ZONE: f32 = 112.0;
/// La rangée « Remplacer la barre », tant que celle du système est encore là.
const OFFER: f32 = 60.0;

#[derive(Default)]
pub(super) struct Welcome {
    name: Option<Arc<Mutex<String>>>, // lu à part, sur le disque
    pub kept: bool,                   // un fichier a été déposé
    offer: bool,                      // ouvert à côté de la barre du système
    manual: bool,                     // case du démarrage décochée
    pinned: bool,                     // premières applications déjà choisies
}

/// Une application par usage, dans l'ordre où on les cherche ; six au plus.
fn classics(apps: &[App]) -> Vec<String> {
    const USES: [&[&str]; 6] = [
        &[
            "firefox",
            "google chrome",
            "chrome",
            "brave",
            "vivaldi",
            "zen browser",
            "microsoft edge",
            "opera",
            "chromium",
        ],
        &[
            "dolphin",
            "nautilus",
            "nemo",
            "thunar",
            "explorateur de fichiers",
            "file explorer",
        ],
        // Écrire du code, puis des images, du son et de la vidéo.
        &[
            "visual studio code",
            "code",
            "vscodium",
            "cursor",
            "zed",
            "kate",
        ],
        &[
            "blender",
            "figma",
            "krita",
            "adobe photoshop",
            "photoshop",
            "affinity designer 2",
            "gimp",
            "inkscape",
            "ableton live",
            "fl studio",
            "reaper",
            "ardour",
        ],
        &[
            "davinci resolve",
            "adobe premiere pro",
            "kdenlive",
            "obs studio",
            "obs",
        ],
        &["spotify", "deezer", "elisa", "vlc"],
    ];
    // Le nom entier : « Firefox » oui, « Firefox en navigation privée » ou « Steam Tinker » non.
    let is = |a: &App, w: &str| {
        a.name.to_lowercase() == w
            || a.id
                .trim_end_matches(".desktop")
                .rsplit('.')
                .next()
                .is_some_and(|i| i.eq_ignore_ascii_case(w))
    };
    USES.iter()
        .filter_map(|u| u.iter().find_map(|w| apps.iter().find(|a| is(a, w))))
        .map(|a| a.id.clone())
        .collect()
}

/// Lucarne est posée à côté de la barre du système, et saurait la remplacer.
pub fn beside(c: &Config) -> bool {
    let able = !cfg!(target_os = "linux")
        || std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
    !c.hide_taskbar && (able || cfg!(test))
}
impl Panel for Welcome {
    fn size(&self, cx: &Look) -> Vec2 {
        let offer = if self.offer { OFFER } else { 0.0 };
        vec2(SIZE.x.min(cx.width - 2.0 * M), SIZE.y + offer)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let name = self.name.as_ref().map_or_else(String::new, |f| {
            f.lock().unwrap_or_else(|e| e.into_inner()).clone()
        });
        let hello = if (5..18).contains(&cx.clock.hour()) {
            "Bonjour"
        } else {
            "Bonsoir"
        };
        let hello = format!("{hello} {name}");
        let x = r.left() + PAD;
        text_clip(
            &p,
            pos2(x, r.top() + 40.0),
            Align2::LEFT_CENTER,
            hello.trim_end(),
            display(28.0),
            t.text,
            r.width() - 2.0 * PAD,
        );
        text(
            &p,
            pos2(x, r.top() + 70.0),
            Align2::LEFT_CENTER,
            "Lucarne est prête. Un seul geste pour la comprendre.",
            regular(13.0),
            t.dim,
        );
        // Le geste : l'aimant descend dès qu'on approche, puis l'accueil revient dire que c'est là.
        let zone = Rect::from_min_size(pos2(x, r.top() + 96.0), vec2(r.width() - 2.0 * PAD, ZONE));
        let k = fade(ui.ctx(), ui.scope_id().with("gardé"), self.kept, 0.24);
        let (g, say, sub) = if self.kept {
            (
                ic::CHECK,
                "C'est arrivé, et c'est gardé",
                "Tu le retrouves dans l'encoche, d'un clic, pour l'envoyer ou le déposer ailleurs",
            )
        } else {
            (
                ic::TRAY,
                "Glisse un fichier jusqu'ici",
                "Depuis ton bureau ou un dossier : l'encoche s'ouvre et le garde sous la main",
            )
        };
        shelf::well(&p, zone, k, g, say, sub, &t);
        // Pied compris, tout se compte depuis le bas.
        let y = r.bottom() - PAD - 18.0;
        let right = r.right() - PAD;
        if self.offer {
            let on = cx.v.cfg.hide_taskbar;
            let mid = y - 18.0 - 12.0 - 24.0;
            let (say, sub, go) = if on {
                (
                    "Lucarne a pris la place",
                    "Ta barre habituelle revient d'un clic.",
                    "Remettre l'autre",
                )
            } else {
                (
                    "Ta barre habituelle n'a pas bougé",
                    "Si Lucarne te plaît, elle prend sa place d'un clic.",
                    "Remplacer la barre",
                )
            };
            let w = width(&p, "Remplacer la barre", semi(13.0)) + 32.0;
            let b = Rect::from_min_size(pos2(right - w, mid - 18.0), vec2(w, 36.0));
            for (dy, s, f, c) in [
                (-9.0, say, semi(13.0), t.text),
                (10.0, sub, regular(12.0), t.dim),
            ] {
                text_clip(
                    &p,
                    pos2(x, mid + dy),
                    Align2::LEFT_CENTER,
                    s,
                    f,
                    c,
                    b.left() - x - 16.0,
                );
            }
            if cx.chip(ui, b, go, "remplacer") {
                cx.s.set(|c| c.hide_taskbar = !on)
            }
        }
        // Le pied : une case déjà cochée, une porte vers les styles, un seul bouton.
        let say = "Ouvrir avec mon PC";
        let c = Rect::from_min_size(
            pos2(x - 12.0, y - 18.0),
            vec2(width(&p, say, regular(13.0)) + 56.0, 36.0),
        );
        let (resp, h) = hot(ui, c, "démarrage");
        if resp.clicked() {
            self.manual = !self.manual
        }
        let k = fade(ui.ctx(), resp.id.with("coché"), !self.manual, 0.16);
        let m = Rect::from_center_size(pos2(c.left() + 22.0, y), Vec2::splat(20.0));
        rr(&p, m, R_CTRL, t.raised.lerp_to_gamma(t.fill, k));
        p.rect_stroke(
            m,
            CornerRadius::same(R_CTRL as u8),
            Stroke::new(1.0, t.dim.gamma_multiply(1.0 - k)),
            StrokeKind::Inside,
        );
        text(
            &p,
            m.center(),
            Align2::CENTER_CENTER,
            ic::CHECK,
            icon(12.0),
            t.on_accent.gamma_multiply(k),
        );
        text(
            &p,
            pos2(c.left() + 44.0, y),
            Align2::LEFT_CENTER,
            say,
            regular(13.0),
            t.dim.lerp_to_gamma(t.text, h),
        );
        let mut go =
            Rect::from_min_size(pos2(r.right() - PAD - 128.0, y - 18.0), vec2(128.0, 36.0));
        let style = "Choisir un autre style";
        let w = width(&p, style, regular(13.0)) + 24.0;
        let c = Rect::from_min_size(pos2(go.left() - 8.0 - w, y - 18.0), vec2(w, 36.0));
        let (resp, h) = hot(ui, c, "styles");
        text(
            &p,
            c.center(),
            Align2::CENTER_CENTER,
            style,
            regular(13.0),
            t.dim.lerp_to_gamma(t.text, h),
        );
        if resp.clicked() {
            cx.go(Open::Prefs)
        }
        let (resp, h) = tap(ui, &mut go, "commencer");
        rr(&p, go, R_CTRL, t.fill.lerp_to_gamma(t.text, h * 0.15));
        text(
            &p,
            go.center(),
            Align2::CENTER_CENTER,
            "Commencer",
            semi(13.0),
            t.on_accent,
        );
        if resp.clicked() {
            let (s, want) = (cx.s.clone(), !self.manual);
            spawn("démarrage", move || {
                if crate::sys::autostart(None).unwrap_or(false) != want
                    && let Err(e) = crate::sys::autostart(Some(want))
                {
                    s.toast(format!("Lancement au démarrage impossible : {e}"))
                }
            });
            cx.ask(Ask::Welcomed)
        }
    }
}
/// Quand il vient et quand il s'en va.
impl Shell {
    /// L'accueil n'est pas terminé : il revient dès que rien d'autre n'est ouvert.
    pub(super) fn welcoming(&self) -> bool {
        self.lead && !self.v.cfg.welcomed
    }
    pub(super) fn welcome_tick(&mut self, ctx: &Context) {
        if !self.welcoming() {
            return self.whisper();
        }
        // La barre a fini d'entrer en scène. Un jeu, une vidéo ou « Masquer tout » passent avant l'accueil.
        if self.now < 1.0 {
            // Sans ce rendez-vous, un bureau où rien ne bouge n'en reparle qu'à la minute suivante.
            ctx.request_repaint_after_secs((1.0 - self.now) as f32 + 0.01);
            return;
        }
        if self.v.zen || self.fullscreen_here() {
            if self.open == Open::Welcome {
                self.set_open(Open::None)
            }
            return;
        }
        // Redemandé depuis les réglages : on repart du début, à leur place.
        let fresh = self.pieces.welcome.name.is_none();
        if fresh {
            let slot: Arc<Mutex<String>> = Default::default();
            // Revu plus tard, l'accueil ne touche pas aux applications choisies entre-temps, même s'il n'y en a aucune.
            self.tips = Default::default();
            self.pieces.welcome = Welcome {
                name: Some(slot.clone()),
                offer: beside(&self.v.cfg),
                pinned: self.v.cfg.welcomed || self.open == Open::Prefs,
                ..Default::default()
            };
            let s = self.s.clone();
            spawn("accueil", move || {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = crate::sys::first_name();
                s.update(|_| true)
            });
        }
        self.first_pins();
        self.pieces.welcome.kept |= self.open == Open::Shelf && !self.v.shelf.is_empty();
        if self.open == Open::None || (fresh && self.open == Open::Prefs) {
            self.set_open(Open::Welcome)
        }
    }
    /// Une barre neuve n'arrive pas vide : le navigateur, les fichiers et les grands classiques, s'ils sont installés.
    fn first_pins(&mut self) {
        let c = &self.v.cfg;
        if !c.pinned.is_empty()
            || self.v.apps.is_empty()
            || std::mem::replace(&mut self.pieces.welcome.pinned, true)
        {
            return;
        }
        let v = classics(&self.v.apps);
        if !v.is_empty() {
            self.s.set(|c| {
                if c.pinned.is_empty() {
                    c.pinned = v
                }
            })
        }
    }
    /// Pour les captures : un mini-panneau ouvert, sans passer par son icône.
    #[cfg(target_os = "linux")]
    pub(crate) fn pose(&mut self, name: &str, arg: &str) {
        match name {
            "net" => self.set_open(Open::Net),
            "bluetooth" => self.set_open(Open::Bluetooth),
            "menu" => self.set_open(Open::BarMenu),
            "relier" => return self.lend(|p, cx| p.link.demo(arg, cx)),
            _ => return,
        }
        if arg == "qr" {
            self.pieces.net.demo()
        }
    }
    /// Pour les captures : l'accueil ouvert d'emblée. « fait » : le geste accompli ; « seule » : la barre du système déjà remplacée.
    #[cfg(target_os = "linux")]
    pub(crate) fn welcome_at(&mut self, arg: &str) {
        self.pieces.welcome = Welcome {
            kept: arg == "fait",
            offer: arg != "seule",
            name: Some(Arc::new(Mutex::new("Camille".into()))),
            ..Default::default()
        };
        self.set_open(Open::Welcome);
    }
    pub(super) fn welcome_end(&mut self) {
        (self.pieces.welcome, self.tips) = Default::default();
        self.v.cfg.welcomed = true;
        self.s.set(|c| c.welcomed = true);
        self.set_open(Open::None);
    }
    /// Pendant l'accueil, la barre reste sous les yeux même si une fenêtre la touche.
    pub(super) fn staged(&self) -> Option<bool> {
        if !self.welcoming()
            || self.v.zen
            || self.fullscreen_here()
            || self.pieces.welcome.name.is_none()
        {
            return None;
        }
        Some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn premieres_applications() {
        let app = |id: &str, name: &str| App {
            id: id.into(),
            name: name.into(),
            hint: String::new(),
            exec: id.into(),
            icon: String::new(),
            class: String::new(),
            terminal: false,
            acts: vec![],
        };
        let v = [
            app("steam-tinker", "Steam Tinker"),
            app("org.kde.dolphin", "Dolphin"),
            app("chromium", "Chromium"),
            app("firefox.desktop", "Firefox"),
            app("com.spotify.Client", "Spotify"),
            app("C:/x/Steam.lnk", "Steam"),
            app("org.kde.krita", "Krita"),
            app("com.obsproject.Studio", "OBS Studio"),
        ];
        assert_eq!(
            classics(&v),
            [
                "firefox.desktop",
                "org.kde.dolphin",
                "org.kde.krita",
                "com.obsproject.Studio",
                "com.spotify.Client"
            ]
        );
        assert!(classics(&[]).is_empty());
    }
}
