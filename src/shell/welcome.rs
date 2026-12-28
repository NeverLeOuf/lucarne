//! Le premier lancement : une petite carte sortie de l'encoche. On salue, deux gestes à essayer, un bouton.
//! L'accueil ne prend ni le clavier ni les clics d'à côté : on essaie pour de vrai pendant qu'il est là, et il attend.
use super::*;
use std::sync::Mutex;

const SIZE: Vec2 = vec2(560.0, 272.0);
pub(super) const PAD: f32 = 24.0;
/// Ligne d'un geste.
pub(super) const LINE: f32 = 48.0;

/// Lu à part : KDE peut mettre des secondes à dire le raccourci de la recherche.
#[derive(Default, Clone)]
struct Facts {
    name: String,
    key: Option<String>,
}
#[derive(Default)]
pub(super) struct Welcome {
    facts: Option<Arc<Mutex<Facts>>>,
    pub day: bool,                  // la journée s'est ouverte
    pub found: bool,                // la recherche ou le lanceur a servi
    manual: bool,                   // case du démarrage décochée
    pinned: bool,                   // premières applications déjà choisies
    pub setup: super::setup::Setup, // la suite, une fois « Commencer » pressé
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
        &["thunderbird", "outlook", "kmail"],
        &["spotify", "deezer", "elisa", "vlc"],
        &["discord", "whatsapp", "telegram"],
        &["steam"],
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

impl Panel for Welcome {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(SIZE.x.min(cx.width - 2.0 * M), SIZE.y)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        if !self.setup.plan.is_empty() {
            return self.draw_setup(ui, r, cx);
        }
        let t = cx.t;
        let p = ui.painter().clone();
        let facts = self.facts.as_ref().map_or_else(Facts::default, |f| {
            f.lock().unwrap_or_else(|e| e.into_inner()).clone()
        });
        let hello = if (5..18).contains(&cx.clock.hour()) {
            "Bonjour"
        } else {
            "Bonsoir"
        };
        let hello = format!("{hello} {}", facts.name);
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
            "Lucarne est prête. Deux gestes suffisent.",
            regular(13.0),
            t.dim,
        );
        // Deux gestes, cochés dès qu'on les a faits, d'ici ou d'ailleurs.
        let key_of = facts.key.unwrap_or_default();
        let rows = [
            (self.day, "Ta journée s'ouvre depuis l'encoche", ""),
            (
                self.found,
                "Cherche, calcule et lance, d'un seul champ",
                key_of.as_str(),
            ),
        ];
        for (i, (done, say, keys)) in rows.into_iter().enumerate() {
            if self.gesture(ui, r, i, done, say, keys, "Essayer", cx) {
                if i == 0 {
                    cx.ask(Ask::Hub(0))
                } else {
                    cx.go(Open::Search)
                }
            }
        }
        // Le pied : une case déjà cochée, une porte vers les styles, un seul bouton.
        let y = r.bottom() - PAD - 18.0;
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
            // La suite, s'il reste quelque chose à demander.
            let plan = super::setup::pending(&cx.s.get(), false);
            if plan.is_empty() {
                cx.ask(Ask::Welcomed)
            } else {
                self.setup = super::setup::Setup::new(plan);
                cx.wave = (cx.now, vec2(32.0, 0.0))
            }
        }
    }
}
impl Welcome {
    /// Une ligne à essayer : un rond qui se coche, une phrase, et les touches ou le mot qui l'ouvrent. Vrai quand on la presse.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gesture(
        &self,
        ui: &Ui,
        r: Rect,
        i: usize,
        done: bool,
        say: &str,
        keys: &str,
        go: &str,
        cx: &Cx,
    ) -> bool {
        let t = cx.t;
        let p = ui.painter().clone();
        let mut b = Rect::from_min_size(
            pos2(r.left() + PAD - 12.0, r.top() + 96.0 + LINE * i as f32),
            vec2(r.width() - 2.0 * PAD + 24.0, LINE),
        );
        let (resp, h) = tap(ui, &mut b, ("geste", i));
        rr(&p, b, R_CTRL, t.raised.gamma_multiply(0.6 * h));
        tick(ui, pos2(b.left() + 22.0, b.center().y), done, i, &t);
        text(
            &p,
            pos2(b.left() + 44.0, b.center().y),
            Align2::LEFT_CENTER,
            say,
            semi(13.0),
            t.text,
        );
        let mut right = b.right() - 12.0;
        for k in keys
            .split('+')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .rev()
        {
            let w = (width(&p, k, semi(12.0)) + 12.0).max(22.0);
            key(&p, right - w, b.center().y, k, &t);
            right -= w + 4.0;
        }
        if keys.is_empty() {
            text(
                &p,
                pos2(right, b.center().y),
                Align2::RIGHT_CENTER,
                go,
                regular(13.0),
                t.dim.lerp_to_gamma(t.text, h),
            );
        }
        resp.clicked()
    }
    /// Reprise des seules étapes remises à plus tard.
    pub(super) fn resume(plan: Vec<crate::config::Step>) -> Welcome {
        Welcome {
            facts: Some(Default::default()),
            pinned: true,
            setup: super::setup::Setup::new(plan),
            ..Default::default()
        }
    }
}
/// Rond vide, puis coché dès que le geste est fait.
pub(super) fn tick(ui: &Ui, c: Pos2, done: bool, i: usize, t: &Theme) {
    let k = fade(ui.ctx(), ui.scope_id().with(("fait", i)), done, 0.2);
    let p = ui.painter();
    p.circle_stroke(c, 9.5, Stroke::new(1.0, t.dim.gamma_multiply(1.0 - k)));
    p.circle_filled(c, 10.0 * k, t.fill);
    text(
        p,
        c,
        Align2::CENTER_CENTER,
        ic::CHECK,
        icon(12.0),
        t.on_accent.gamma_multiply(k),
    );
}
/// Quand il vient et quand il s'en va.
impl Shell {
    /// L'accueil n'est pas terminé : il revient dès que rien d'autre n'est ouvert.
    pub(super) fn welcoming(&self) -> bool {
        self.lead && (!self.v.cfg.welcomed || !self.pieces.welcome.setup.plan.is_empty())
    }
    pub(super) fn welcome_tick(&mut self) {
        if !self.welcoming() {
            self.remind();
            return self.whisper();
        }
        // La barre a fini d'entrer en scène. Un jeu, une vidéo ou « Masquer tout » passent avant l'accueil.
        if self.now < 1.0 {
            return;
        }
        if self.v.zen || self.fullscreen_here() {
            if self.open == Open::Welcome {
                self.set_open(Open::None)
            }
            return;
        }
        // Redemandé depuis les réglages : on repart du début, à leur place.
        let fresh = self.pieces.welcome.facts.is_none();
        if fresh {
            let slot: Arc<Mutex<Facts>> = Default::default();
            // Revu plus tard, l'accueil ne touche pas aux applications choisies entre-temps, même s'il n'y en a aucune.
            self.tips = Default::default();
            self.pieces.welcome = Welcome {
                facts: Some(slot.clone()),
                pinned: self.v.cfg.base.is_some() || self.open == Open::Prefs,
                ..Default::default()
            };
            let s = self.s.clone();
            spawn("accueil", move || {
                let tell = |f: &dyn Fn(&mut Facts)| {
                    f(&mut slot.lock().unwrap_or_else(|e| e.into_inner()));
                    s.update(|_| true);
                };
                let name = crate::sys::first_name();
                tell(&|f| f.name = name.clone());
                let key = crate::sys::search_key();
                tell(&|f| f.key = Some(key.clone()));
            });
        }
        self.first_pins();
        self.pieces.welcome.day |= self.open == Open::Hub;
        self.pieces.welcome.found |= matches!(self.open, Open::Search | Open::Launcher);
        if self.open == Open::None || (fresh && self.open == Open::Prefs) {
            self.set_open(Open::Welcome)
        }
    }
    /// Une barre neuve n'arrive pas vide : le navigateur, les fichiers et les grands classiques, s'ils sont installés.
    fn first_pins(&mut self) {
        let c = &self.v.cfg;
        if c.expert
            || !c.pinned.is_empty()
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
            "relier" => return self.lend(|p, cx| p.link.demo(arg, cx)),
            _ => return,
        }
        if arg == "qr" {
            self.pieces.net.demo()
        }
    }
    /// Pour les captures : l'accueil ouvert d'emblée. « fait » : les deux gestes accomplis ; « 1 » à « 3 » : une étape de la suite.
    #[cfg(target_os = "linux")]
    pub(crate) fn welcome_at(&mut self, arg: &str) {
        let done = arg == "fait";
        self.pieces.welcome = Welcome {
            day: done,
            found: done,
            facts: Some(Arc::new(Mutex::new(Facts {
                name: "Camille".into(),
                key: Some("Alt+Espace".into()),
            }))),
            ..Default::default()
        };
        if let Some(i) = arg.parse::<usize>().ok().filter(|i| (1..=3).contains(i)) {
            use crate::agents::link::Kind;
            let m = &mut self.pieces.welcome.setup;
            (m.plan, m.at) = (crate::config::Step::ALL.to_vec(), i - 1);
            m.found = Some(Arc::new(Mutex::new(Some(vec![Kind::Claude, Kind::Agy]))));
        }
        self.set_open(Open::Welcome);
    }
    pub(super) fn welcome_end(&mut self) {
        // Quitté en route, d'un clic ou d'Échap : les étapes qui restent reviendront demain, une fois.
        let m = &self.pieces.welcome.setup;
        let (left, now) = (
            m.plan.iter().skip(m.at).copied().collect::<Vec<_>>(),
            self.clock.timestamp(),
        );
        let later = |c: &mut Config| {
            left.iter()
                .for_each(|s| c.answer(*s, crate::config::Answer::Later(now)))
        };
        later(&mut self.v.cfg);
        self.s.set(later);
        (self.pieces.welcome, self.tips) = Default::default();
        self.v.cfg.welcomed = true;
        self.s.set(|c| c.welcomed = true);
        self.set_open(Open::None);
    }
    /// Pendant l'accueil, la barre reste sous les yeux même si une fenêtre la touche. « Minimaliste » se montre tel qu'il est : caché.
    pub(super) fn staged(&self, g: Band) -> Option<bool> {
        if !self.welcoming()
            || self.v.zen
            || self.fullscreen_here()
            || self.pieces.welcome.facts.is_none()
        {
            return None;
        }
        let shy = match g {
            Band::Main => self.v.cfg.mode,
            Band::Top => self.v.cfg.pill_mode,
        } == Show::Hidden;
        (!shy).then_some(false)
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
        ];
        assert_eq!(
            classics(&v),
            [
                "firefox.desktop",
                "org.kde.dolphin",
                "com.spotify.Client",
                "C:/x/Steam.lnk"
            ]
        );
        assert!(classics(&[]).is_empty());
    }
}
