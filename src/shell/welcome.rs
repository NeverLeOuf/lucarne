//! Le premier lancement, en trois étapes.
//! L'accueil ne prend ni le clavier ni les clics d'à côté : on essaie pour de vrai pendant qu'il est là, et il attend.
use super::*;
use crate::config::{FLUID, MAC, PRESETS, PRO};
use std::sync::Mutex;

const SIZE: Vec2 = vec2(796.0, 496.0);
/// Temps laissé à une fenêtre qu'on vient d'ouvrir depuis l'accueil, avant qu'il ne revienne au centre.
const AWAY: f64 = 15.0;

/// Raccourci de la recherche, lu à part : KDE peut mettre des secondes à répondre.
type Facts = Arc<Mutex<Option<String>>>;
#[derive(Default)]
pub(super) struct Welcome {
    step: usize,
    pub won: Option<f64>, // le raccourci essayé, et quand
    pop: Option<Spring>,  // le ressort des touches
    pub tried: [bool; 3], // suggestions déjà cliquées
    away: f64,            // l'accueil s'efface jusque-là
    manual: bool,         // case du démarrage décochée
    facts: Option<Facts>,
    pinned: bool, // premières applications déjà choisies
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
        let t = cx.t;
        let p = ui.painter().clone();
        let q = r.shrink2(vec2(28.0, 0.0));
        let facts = self
            .facts
            .as_ref()
            .and_then(|f| f.lock().unwrap_or_else(|e| e.into_inner()).clone());
        let (title, sub) = match (self.step, self.won) {
            (0, _) => (
                "Bienvenue ! Choisis ton style",
                "Un clic, et ton écran change.",
            ),
            (1, None) => (
                "Ton premier super-pouvoir",
                if facts.as_ref().is_some_and(|k| k.is_empty()) {
                    "Une seule loupe pour tout trouver, tout calculer, tout lancer."
                } else {
                    "Appuie sur ces touches, où que tu sois."
                },
            ),
            (1, _) => (
                "Bien joué !",
                "Tu peux tout demander ici. Essaie, d'un clic :",
            ),
            _ => (
                "Tout est prêt",
                "Lucarne te soufflera le reste au bon moment.",
            ),
        };
        text(
            &p,
            pos2(q.left(), r.top() + 38.0),
            Align2::LEFT_CENTER,
            title,
            display(20.0),
            t.text,
        );
        text(
            &p,
            pos2(q.left(), r.top() + 64.0),
            Align2::LEFT_CENTER,
            sub,
            regular(13.0),
            t.dim,
        );
        let last = self.step == 2;
        if !last {
            let c =
                Rect::from_center_size(pos2(q.right() - 26.0, r.top() + 36.0), vec2(72.0, 30.0));
            let (skip, h) = hot(ui, c, "passer");
            text(
                &p,
                c.center(),
                Align2::CENTER_CENTER,
                "Passer",
                semi(13.0),
                t.dim.lerp_to_gamma(t.text, h),
            );
            if skip.clicked() {
                return cx.ask(Ask::Welcomed);
            }
        }
        let b = Rect::from_min_max(
            pos2(q.left(), r.top() + 90.0),
            pos2(q.right(), r.bottom() - 74.0),
        );
        let base = ui.opacity();
        match self.step {
            0 => Self::styles(ui, b, base, cx),
            1 => self.power(ui, b, base, facts.as_deref().unwrap_or(""), cx),
            _ => {
                if self.anchor(ui, b, base, cx) {
                    ui.set_opacity(base);
                    return cx.ask(Ask::Welcomed);
                }
            }
        }
        ui.set_opacity(base);
        // Où l'on en est : trois points, le nôtre s'étire. Un clic y ramène.
        let y = r.bottom() - 38.0;
        let mut x = q.left();
        for i in 0..3 {
            let k = fade(
                ui.ctx(),
                ui.scope_id().with(("étape", i)),
                i == self.step,
                0.2,
            );
            let w = 7.0 + 15.0 * k;
            let c = Rect::from_min_size(pos2(x, y - 3.5), vec2(w, 7.0));
            let (resp, h) = hot(ui, c.expand2(vec2(3.0, 12.0)), ("point", i));
            rr(
                &p,
                c,
                FULL,
                t.raised
                    .lerp_to_gamma(t.dim, 0.6 * h)
                    .lerp_to_gamma(t.fill, k),
            );
            if resp.clicked() && i != self.step {
                self.go(i, cx)
            }
            x += w + 6.0;
        }
        if !last {
            // Avant d'avoir essayé, avancer reste possible mais n'est pas ce qu'on propose.
            let main = self.step == 0 || self.won.is_some();
            let w = width(&p, "Continuer", semi(13.0)) + 36.0;
            if big(
                ui,
                Rect::from_min_size(pos2(q.right() - w, y - 18.0), vec2(w, 36.0)),
                "Continuer",
                main,
                cx,
            ) {
                self.go(self.step + 1, cx)
            }
        }
    }
}
impl Welcome {
    /// Le raccourci de la recherche, pressé sur l'écran qui y invite : on fête d'abord, la recherche s'ouvrira la fois d'après.
    pub fn win(&mut self, cx: &mut Cx) -> bool {
        if self.step != 1 || self.won.is_some() {
            return false;
        }
        self.won = Some(cx.now);
        let mut p = Spring::new(0.0);
        p.to = 100.0;
        self.pop = Some(p);
        cx.wave = (cx.now + 0.12, vec2(0.0, 22.0));
        cx.s.poke();
        true
    }
    fn go(&mut self, i: usize, cx: &mut Cx) {
        cx.wave = (cx.now, vec2(if i > self.step { 34.0 } else { -34.0 }, 0.0));
        self.step = i;
        cx.s.poke();
    }
    /// La `i`-ème de quatre colonnes (pour les 4 styles de barre).
    fn fourth(b: Rect, i: usize, h: f32) -> Rect {
        let w = (b.width() - 36.0) / 4.0;
        Rect::from_min_size(pos2(b.left() + i as f32 * (w + 12.0), b.top()), vec2(w, h))
    }
    /// La `i`-ème de trois colonnes.
    fn third(b: Rect, i: usize, h: f32) -> Rect {
        let w = (b.width() - 32.0) / 3.0;
        Rect::from_min_size(pos2(b.left() + i as f32 * (w + 16.0), b.top()), vec2(w, h))
    }
    fn styles(ui: &mut Ui, b: Rect, base: f32, cx: &mut Cx) {
        let t = cx.t;
        // Les dessins sont pleins, même sur le verre : une fenêtre translucide n'y ressemblerait à rien.
        let art = crate::tools::theme(cx.s);
        let now = cx.v.cfg.preset_now();
        let mut seen = now;
        for (i, (id, name, promise, _)) in PRESETS.into_iter().enumerate() {
            let (mut c, p) = cx.rise(ui, base, Self::fourth(b, i, 220.0), i);
            let (resp, h) = tap(ui, &mut c, ("style", id));
            let on = now == Some(id);
            rr(
                &p,
                c,
                R_CARD,
                t.raised.gamma_multiply(0.35 + 0.4 * h.max(on as u8 as f32)),
            );
            let s = Rect::from_min_size(c.min + vec2(8.0, 8.0), vec2(c.width() - 16.0, 130.0));
            crate::tools::preset_art(&p, s, &art, id);
            if on {
                p.rect_stroke(
                    c,
                    CornerRadius::same(R_CARD as u8),
                    Stroke::new(2.0, t.fill),
                    StrokeKind::Inside,
                );
            }
            let g = match id {
                FLUID => ic::SPARKLE,
                MAC => ic::DESKTOP,
                PRO => ic::LIGHTNING,
                _ => ic::FEATHER,
            };
            let max_w = (c.width() - 40.0).max(40.0);
            let w = width(&p, name, semi(13.0)).min(max_w);
            let total = 22.0 + w;
            let x0 = c.center().x - total / 2.0;
            text(
                &p,
                pos2(x0 + 9.0, c.bottom() - 48.0),
                Align2::CENTER_CENTER,
                g,
                icon_fill(18.0),
                t.accent,
            );
            text_clip(
                &p,
                pos2(x0 + 22.0, c.bottom() - 48.0),
                Align2::LEFT_CENTER,
                name,
                semi(13.0),
                t.text,
                max_w,
            );
            text_clip(
                &p,
                pos2(c.center().x, c.bottom() - 26.0),
                Align2::CENTER_CENTER,
                promise,
                regular(12.0),
                t.dim,
                c.width() - 16.0,
            );
            if id == FLUID {
                let w = width(&p, "Recommandé", semi(10.0)) + 16.0;
                let g = Rect::from_min_size(s.min + vec2(6.0, 6.0), vec2(w, 18.0));
                rr(&p, g, FULL, t.fill);
                text(
                    &p,
                    g.center(),
                    Align2::CENTER_CENTER,
                    "Recommandé",
                    semi(10.0),
                    t.on_accent,
                );
            }
            if resp.hovered() {
                seen = Some(id)
            }
            if resp.clicked() && !on {
                cx.s.set(|c| c.choose(id))
            }
        }
        ui.set_opacity(base);
        let p = ui.painter().clone();
        let say = seen.and_then(|i| PRESETS.iter().find(|p| p.0 == i)).map_or(
            "Ta barre à toi. Clique un style pour l'essayer, les réglages te la rendront.",
            |p| p.3,
        );
        let g = p.layout(say.into(), regular(13.0), t.dim, b.width());
        p.galley(pos2(b.left(), b.top() + 230.0), g, t.dim);

        // Ligne directe « zéro trifouillage » : visibilité barre du haut + accès Widget Studio.
        let row_y = b.top() + 278.0;
        let studio_w = 224.0;
        let vis_w = (b.width() - studio_w - 12.0).max(200.0);
        let top_keep = cx.v.cfg.top_pinned();
        let mut vis_r = Rect::from_min_size(pos2(b.left(), row_y), vec2(vis_w, 44.0));
        let (vis_resp, vis_h) = tap(ui, &mut vis_r, "accueil-barre-haut");
        rr(
            &p,
            vis_r,
            R_CARD,
            t.raised.gamma_multiply(0.32 + 0.35 * vis_h),
        );
        let vis_k = fade(ui.ctx(), vis_resp.id.with("on"), top_keep, 0.16);
        switch(
            &p,
            Rect::from_center_size(
                pos2(vis_r.right() - 28.0, vis_r.center().y),
                vec2(40.0, 22.0),
            ),
            vis_k,
            &t,
        );
        let txt_w = (vis_r.width() - 72.0).max(80.0);
        text_clip(
            &p,
            pos2(vis_r.left() + 14.0, vis_r.center().y - 8.0),
            Align2::LEFT_CENTER,
            "Garder la barre du haut visible",
            semi(13.0),
            t.text,
            txt_w,
        );
        text_clip(
            &p,
            pos2(vis_r.left() + 14.0, vis_r.center().y + 9.0),
            Align2::LEFT_CENTER,
            if top_keep {
                "Toujours visible (s'efface en plein écran)"
            } else {
                "Auto : touche le bord haut (gauche, centre ou droite)"
            },
            regular(12.0),
            t.dim,
            txt_w,
        );
        if vis_resp.clicked() {
            cx.s.set(|c| c.set_top_pinned(!top_keep));
        }

        let mut st_r = Rect::from_min_size(pos2(b.right() - studio_w, row_y), vec2(studio_w, 44.0));
        let (st_resp, st_h) = tap(ui, &mut st_r, "accueil-widget-studio");
        rr(
            &p,
            st_r,
            R_CARD,
            t.raised.gamma_multiply(0.45 + 0.45 * st_h),
        );
        text(
            &p,
            pos2(st_r.left() + 22.0, st_r.center().y),
            Align2::CENTER_CENTER,
            ic::SQUARES_FOUR,
            icon(18.0),
            t.accent,
        );
        text_clip(
            &p,
            pos2(st_r.left() + 38.0, st_r.center().y - 8.0),
            Align2::LEFT_CENTER,
            "Widget Studio",
            semi(13.0),
            t.text,
            st_r.width() - 48.0,
        );
        text_clip(
            &p,
            pos2(st_r.left() + 38.0, st_r.center().y + 9.0),
            Align2::LEFT_CENTER,
            "Organiser les modules",
            regular(12.0),
            t.dim,
            st_r.width() - 48.0,
        );
        if st_resp.clicked() {
            cx.go(Open::Studio);
        }
    }
    /// Les touches à presser, en grand. Pressées, elles bondissent, s'allument, et trois idées arrivent.
    fn power(&mut self, ui: &mut Ui, b: Rect, base: f32, key: &str, cx: &mut Cx) {
        let t = cx.t;
        let won = self.won.map(|w| (cx.now - w) as f32);
        let k = match (&mut self.pop, won) {
            (_, None) => 0.0,
            (Some(s), _) => {
                let k = s.step(ui.input(|i| i.stable_dt).min(0.05), 17.0, 0.5) / 100.0;
                if !s.done() {
                    ui.ctx().request_repaint()
                }
                k
            }
            _ => 1.0,
        };
        let p = ui.painter().clone();
        // Avant : une respiration lente, qui invite. Après : elles montent et laissent la place.
        let calm = pace().kind != Motion::Lively;
        let breath = if won.is_some() || calm {
            0.0
        } else {
            ui.ctx().request_repaint_after_secs(0.033);
            (cx.now as f32 * 2.4).sin() * 0.5 + 0.5
        };
        let y = lerp(b.top() + 84.0..=b.top() + 30.0, k);
        let size = lerp(1.0..=0.62, k);
        let names: Vec<&str> = if key.is_empty() {
            vec![]
        } else {
            key.split('+')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        };
        let (h, gap) = (72.0 * size, 14.0 * size);
        let font = |s: f32| FontId::new(20.0 * s, semi(20.0).family);
        let ws: Vec<f32> = if names.is_empty() {
            vec![h]
        } else {
            names
                .iter()
                .map(|n| (width(&p, n, font(1.0)) + 56.0).max(84.0) * size)
                .collect()
        };
        let total = ws.iter().sum::<f32>() + gap * (ws.len() - 1) as f32;
        let lit = won.map_or(0.0, |_| k.clamp(0.0, 1.0));
        // La lueur part des touches, s'élargit et s'éteint ; il en reste le trait de lumière.
        if let Some(a) = won.filter(|a| *a < 0.9 && !calm) {
            let e = 1.0 - (1.0 - a / 0.9).powi(3);
            for (d, w) in [(0.0, 3.0), (18.0, 2.0)] {
                p.rect_stroke(
                    Rect::from_center_size(pos2(b.center().x, y), vec2(total, h))
                        .expand(e * 70.0 - d * e),
                    CornerRadius::same((18.0 + 50.0 * e) as u8),
                    Stroke::new(w, t.fill.gamma_multiply((1.0 - e) * 0.55)),
                    StrokeKind::Outside,
                );
            }
            ui.ctx().request_repaint();
        }
        gleam(
            &p,
            pos2(b.center().x, y + h / 2.0 + 12.0),
            total * (0.45 + 0.35 * lit),
            26.0 + 44.0 * lit,
            &t,
            (0.25 + 0.3 * breath).max(lit),
        );
        let mut x = b.center().x - total / 2.0;
        for (i, w) in ws.iter().enumerate() {
            let c = Rect::from_min_size(pos2(x, y - h / 2.0 + 3.0 * breath), vec2(*w, h));
            rr(
                &p,
                c.translate(vec2(0.0, (5.0 - 3.0 * breath) * size)),
                16.0 * size,
                t.line,
            );
            rr(
                &p,
                c,
                16.0 * size,
                crate::tools::theme(cx.s).raised.lerp_to_gamma(t.fill, lit),
            );
            let ink = t.text.lerp_to_gamma(t.on_accent, lit);
            match names.get(i) {
                Some(n) => text(&p, c.center(), Align2::CENTER_CENTER, n, font(size), ink),
                None => text(
                    &p,
                    c.center(),
                    Align2::CENTER_CENTER,
                    ic::MAGNIFYING_GLASS,
                    icon(28.0),
                    ink,
                ),
            };
            x += w + gap;
        }
        if won.is_none() {
            let (w, y) = (
                width(&p, "Essayer d'un clic", semi(13.0)) + 44.0,
                b.top() + 196.0,
            );
            if !names.is_empty() {
                text(
                    &p,
                    pos2(b.center().x, y - 34.0),
                    Align2::CENTER_CENTER,
                    "ou",
                    regular(13.0),
                    t.dim,
                );
            }
            if big(
                ui,
                Rect::from_center_size(pos2(b.center().x, y), vec2(w, 40.0)),
                "Essayer d'un clic",
                true,
                cx,
            ) {
                self.win(cx);
            }
            return;
        }
        let gone = self.tried[0] && cx.v.timer.is_none();
        let ideas = [
            (
                ic::TIMER,
                "Lancer un minuteur 5 min",
                if gone {
                    "C'est fini. Un clic le relance"
                } else if self.tried[0] {
                    "C'est parti : regarde l'encoche"
                } else {
                    "Il s'affiche dans l'encoche"
                },
            ),
            (
                ic::CURRENCY_EUR,
                "Convertir 50 € en USD",
                "Au cours du jour",
            ),
            (
                ic::FOLDER,
                "Explorer mes fichiers",
                "Documents, images, musique",
            ),
        ];
        for (i, (g, what, how)) in ideas.into_iter().enumerate() {
            let (mut c, p) = cx.rise(
                ui,
                base,
                Self::third(b.with_min_y(b.top() + 92.0), i, 168.0),
                i * 3,
            );
            let (resp, h) = tap(ui, &mut c, ("idée", i));
            let ok = fade(ui.ctx(), resp.id.with("fait"), self.tried[i], 0.25);
            rr(&p, c, R_CARD, t.raised.gamma_multiply(0.4 + 0.45 * h));
            let m = pos2(c.center().x, c.top() + 52.0);
            p.circle_filled(
                m,
                28.0 + 2.0 * h,
                t.fill.gamma_multiply(if t.dark { 0.22 } else { 0.16 }),
            );
            text(&p, m, Align2::CENTER_CENTER, g, icon_fill(28.0), t.accent);
            if ok > 0.0 {
                let at = m + vec2(22.0, -20.0);
                p.circle_filled(at, 10.0 * ok, t.fill);
                text(
                    &p,
                    at,
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(12.0),
                    t.on_accent.gamma_multiply(ok),
                );
            }
            text(
                &p,
                pos2(c.center().x, c.top() + 108.0),
                Align2::CENTER_CENTER,
                what,
                semi(13.0),
                t.text,
            );
            text(
                &p,
                pos2(c.center().x, c.top() + 131.0),
                Align2::CENTER_CENTER,
                how,
                regular(12.0),
                t.dim,
            );
            if resp.clicked() {
                self.tried[i] = true;
                match i {
                    0 => {
                        if cx.v.timer.is_none() {
                            cx.apply(crate::query::Intent::Timer {
                                secs: 300,
                                focus: false,
                            })
                        }
                    }
                    1 => cx.ask(Ask::Fill("50 € en USD".into())),
                    _ => {
                        cx.s.act(Action::Tool(vec!["files".into()]));
                        cx.go(Open::None);
                        self.away = cx.now + AWAY;
                        ui.ctx().request_repaint_after_secs(AWAY as f32 + 0.05)
                    }
                }
            }
        }
        ui.set_opacity(base);
    }
    /// Une case déjà cochée, un seul bouton. Vrai quand on l'a pressé.
    fn anchor(&mut self, ui: &mut Ui, b: Rect, base: f32, cx: &mut Cx) -> bool {
        let t = cx.t;
        let (c, p) = cx.rise(
            ui,
            base,
            Rect::from_center_size(pos2(b.center().x, b.top() + 46.0), Vec2::splat(76.0)),
            0,
        );
        p.circle_filled(
            c.center(),
            38.0,
            t.fill.gamma_multiply(if t.dark { 0.22 } else { 0.16 }),
        );
        text(
            &p,
            c.center(),
            Align2::CENTER_CENTER,
            ic::SPARKLE,
            icon_fill(44.0),
            t.accent,
        );
        let say = "Démarrer Lucarne avec mon PC";
        let (mut c, p) = cx.rise(
            ui,
            base,
            Rect::from_center_size(
                pos2(b.center().x, b.top() + 126.0),
                vec2(width(ui.painter(), say, semi(15.0)) + 74.0, 44.0),
            ),
            3,
        );
        let (resp, h) = tap(ui, &mut c, "démarrage");
        if resp.clicked() {
            self.manual = !self.manual
        }
        let k = fade(ui.ctx(), resp.id.with("coché"), !self.manual, 0.16);
        rr(&p, c, R_CARD, t.raised.gamma_multiply(0.6 * h));
        let m = Rect::from_center_size(pos2(c.left() + 26.0, c.center().y), Vec2::splat(24.0));
        rr(&p, m, R_CTRL, t.raised.lerp_to_gamma(t.fill, k));
        if k < 1.0 {
            p.rect_stroke(
                m,
                CornerRadius::same(R_CTRL as u8),
                Stroke::new(1.5, t.dim.gamma_multiply(1.0 - k)),
                StrokeKind::Inside,
            );
        }
        text(
            &p,
            m.center(),
            Align2::CENTER_CENTER,
            ic::CHECK,
            icon(14.0),
            t.on_accent.gamma_multiply(k),
        );
        text(
            &p,
            pos2(c.left() + 50.0, c.center().y),
            Align2::LEFT_CENTER,
            say,
            semi(15.0),
            t.text,
        );
        let (mut c, p) = cx.rise(
            ui,
            base,
            Rect::from_center_size(pos2(b.center().x, b.top() + 206.0), vec2(220.0, 52.0)),
            6,
        );
        let (resp, h) = tap(ui, &mut c, "c'est parti");
        rr(&p, c, R_CARD, t.fill.lerp_to_gamma(t.text, h * 0.15));
        text(
            &p,
            c.center(),
            Align2::CENTER_CENTER,
            "C'est parti",
            semi(15.0),
            t.on_accent,
        );
        if !resp.clicked() {
            return false;
        }
        let (s, want) = (cx.s.clone(), !self.manual);
        spawn("démarrage", move || {
            if crate::sys::autostart(None).unwrap_or(false) != want
                && let Err(e) = crate::sys::autostart(Some(want))
            {
                s.toast(format!("Lancement au démarrage impossible : {e}"))
            }
        });
        true
    }
}
fn big(ui: &Ui, mut r: Rect, s: &str, main: bool, cx: &Look) -> bool {
    let t = &cx.t;
    let (resp, h) = tap(ui, &mut r, ("accueil", s));
    rr(
        ui.painter(),
        r,
        R_CTRL,
        if main {
            t.fill.lerp_to_gamma(t.text, h * 0.15)
        } else {
            t.raised.gamma_multiply(0.55 + 0.45 * h)
        },
    );
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        s,
        semi(13.0),
        if main { t.on_accent } else { t.text },
    );
    resp.clicked()
}

/// Quand il vient et quand il s'en va.
impl Shell {
    /// L'accueil n'est pas terminé : il revient dès que rien d'autre n'est ouvert.
    pub(super) fn welcoming(&self) -> bool {
        self.lead && !self.v.cfg.welcomed
    }
    pub(super) fn welcome_tick(&mut self) {
        if !self.welcoming() {
            return self.whisper();
        }
        if self.now < 1.2 {
            return;
        }
        // Redemandé depuis les réglages : on repart du début, à leur place.
        let fresh = self.pieces.welcome.facts.is_none();
        if fresh {
            let slot: Facts = Default::default();
            // Revu plus tard, l'accueil ne touche pas aux applications choisies entre-temps, même s'il n'y en a aucune.
            self.tips = Default::default();
            self.pieces.welcome = Welcome {
                facts: Some(slot.clone()),
                pinned: self.v.cfg.base.is_some() || self.open == Open::Prefs,
                ..Default::default()
            };
            let s = self.s.clone();
            spawn("accueil", move || {
                let v = crate::sys::search_key();
                *slot.lock().unwrap() = Some(v);
                s.update(|_| true)
            });
        }
        self.first_pins();
        if self.now < self.pieces.welcome.away {
            return;
        }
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
    /// Pour les captures : l'accueil ouvert d'emblée sur une étape.
    #[cfg(target_os = "linux")]
    pub(crate) fn welcome_at(&mut self, step: usize, won: bool) {
        self.pieces.welcome = Welcome {
            step,
            won: won.then_some(0.0),
            facts: Some(Arc::new(Mutex::new(Some("Alt+Espace".into())))),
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
    /// Pendant l'accueil, la barre reste sous les yeux même si une fenêtre la touche. « Minimaliste » se montre tel qu'il est : caché,
    /// sauf quand un minuteur vient d'être lancé dans l'encoche.
    pub(super) fn staged(&self, g: Band) -> Option<bool> {
        if !self.welcoming() || self.v.zen || self.pieces.welcome.facts.is_none() {
            return None;
        }
        let shy = match g {
            Band::Main => self.v.cfg.mode,
            Band::Top => self.v.cfg.pill_mode,
        } == Show::Hidden;
        (!shy
            || self.pieces.welcome.tried[0]
                && self.v.timer.is_some()
                && g == self.side(self.low(Slot::Pill)))
        .then_some(false)
    }
    pub(super) fn first_power(&mut self) -> bool {
        self.open == Open::Welcome && self.lend(|p, cx| p.welcome.win(cx))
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
