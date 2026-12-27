//! Le premier lancement, en trois étapes, puis les astuces qui s'effacent une fois comprises.
//! L'accueil ne prend ni le clavier ni les clics d'à côté : on essaie pour de vrai pendant qu'il est là, et il attend.
use super::*;
use crate::config::{BARE, FLUID, PRESETS, PRO, Tip};
use std::sync::Mutex;

/// Hauteur d'une astuce, au pied d'un panneau.
pub(super) const TIP: f32 = 40.0;
const SIZE: Vec2 = vec2(700.0, 440.0);
/// Rechercher, encoche, bord : les trois gestes à essayer.
const FIND: usize = 0;
const NOTCH: usize = 1;
const EDGE: usize = 2;

/// Raccourci de la recherche et lancement au démarrage, lus à part : KDE peut mettre des secondes à répondre.
type Facts = Arc<Mutex<Option<(String, bool)>>>;
#[derive(Default)]
pub(super) struct Hello {
    step: usize,
    done: [bool; 3],
    facts: Option<Facts>,
    pub tip: Option<Tip>, // astuce au pied du panneau ouvert
    told: Option<f64>,    // dernière astuce dite par l'encoche
    said: [bool; 2],      // déjà dites depuis le lancement : le bord, l'encoche
    pinned: bool,         // premières applications déjà choisies
    hid: bool,            // la barre était cachée à l'image d'avant
}

fn words(t: Tip) -> &'static str {
    match t {
        Tip::Search => "Tape aussi un calcul, « 10 km en miles », ou le nom d'un fichier.",
        Tip::Clip => "Entrée recopie la ligne choisie. Il ne reste qu'à coller où tu veux.",
        Tip::Hub => "Fais tourner la molette sur les onglets pour passer de l'un à l'autre.",
        Tip::Quick => "La molette sur l'icône du son règle le volume, sans rien ouvrir.",
        Tip::Edge => "Pousse la souris contre le bas de l'écran pour revoir la barre",
        Tip::Pill => "Passe la souris ici : journée, musique, minuteur",
    }
}

/// Une application par usage, dans l'ordre où on les cherche ; six au plus.
fn classics(apps: &[App]) -> Vec<String> {
    const USES: [&[&str]; 6] = [
        &["firefox", "google chrome", "chrome", "brave", "vivaldi", "zen browser", "microsoft edge", "opera", "chromium"],
        &["dolphin", "nautilus", "nemo", "thunar", "explorateur de fichiers", "file explorer"],
        &["thunderbird", "outlook", "kmail"],
        &["spotify", "deezer", "elisa", "vlc"],
        &["discord", "whatsapp", "telegram"],
        &["steam"],
    ];
    // Le nom entier : « Firefox » oui, « Firefox en navigation privée » ou « Steam Tinker » non.
    let is = |a: &App, w: &str| a.name.to_lowercase() == w || a.id.trim_end_matches(".desktop").rsplit('.').next().is_some_and(|i| i.eq_ignore_ascii_case(w));
    USES.iter().filter_map(|u| u.iter().find_map(|w| apps.iter().find(|a| is(a, w)))).map(|a| a.id.clone()).collect()
}

impl Shell {
    /// L'accueil n'est pas terminé : il revient dès que rien d'autre n'est ouvert.
    pub(super) fn welcoming(&self) -> bool { self.lead && !self.v.cfg.welcomed }
    pub(super) fn welcome_tick(&mut self) {
        if !self.welcoming() { return self.whisper() }
        if self.now < 1.2 { return }
        // Redemandé depuis les réglages : on repart du début, à leur place.
        let fresh = self.hello.facts.is_none();
        if fresh {
            let slot: Facts = Default::default();
            // Revu plus tard, l'accueil ne touche pas aux applications choisies entre-temps, même s'il n'y en a aucune.
            self.hello = Hello { facts: Some(slot.clone()), pinned: self.v.cfg.base.is_some() || self.open == Open::Prefs, ..Default::default() };
            let s = self.s.clone();
            spawn("accueil", move || { let v = (crate::sys::search_key(), crate::sys::autostart(None).unwrap_or(false)); *slot.lock().unwrap() = Some(v); s.update(|_| true) });
        }
        self.first_pins();
        if self.open == Open::None || (fresh && self.open == Open::Prefs) { self.set_open(Open::Welcome) }
    }
    /// Une barre neuve n'arrive pas vide : le navigateur, les fichiers et les grands classiques, s'ils sont installés.
    fn first_pins(&mut self) {
        let c = &self.v.cfg;
        if c.expert || !c.pinned.is_empty() || self.v.apps.is_empty() || std::mem::replace(&mut self.hello.pinned, true) { return }
        let v = classics(&self.v.apps);
        if !v.is_empty() { self.s.set(|c| if c.pinned.is_empty() { c.pinned = v }) }
    }
    /// Pour les captures : l'accueil ouvert d'emblée sur une étape.
    #[cfg(target_os = "linux")]
    pub(crate) fn welcome_at(&mut self, step: usize) {
        self.hello = Hello { step, facts: Some(Arc::new(Mutex::new(Some(("Alt+Espace".into(), false))))), ..Default::default() };
        self.set_open(Open::Welcome);
    }
    pub(super) fn welcome_end(&mut self) {
        self.hello = Hello::default();
        self.v.cfg.welcomed = true;
        self.s.set(|c| c.welcomed = true);
        self.set_open(Open::None);
    }
    /// Ce que l'accueil impose à une barre : la montrer, ou la cacher le temps d'essayer de la rappeler. Rien : elle fait comme d'habitude.
    pub(super) fn staged(&self, g: Band) -> Option<bool> {
        if !self.welcoming() || self.v.zen || self.hello.facts.is_none() { return None }
        let (split, hidden) = (self.v.cfg.split, self.v.cfg.mode == Show::Hidden);
        match (self.hello.step, g) {
            (1, Band::Main) if split && !self.hello.done[EDGE] => Some(true),
            (1, Band::Top) if split => Some(false),
            _ if hidden => None,
            _ => Some(false),
        }
    }
    /// La souris a poussé contre le bord.
    pub(super) fn pushed(&mut self) { if self.welcoming() && self.hello.step == 1 { self.hello.done[EDGE] = true } self.learn(Tip::Edge) }
    /// Un panneau s'ouvre : le geste est acquis, et ce panneau a peut-être quelque chose à apprendre.
    pub(super) fn greet(&mut self, o: Open) {
        self.hello.tip = None;
        match o { Open::Search => self.hello.done[FIND] = true, Open::Hub => { self.hello.done[NOTCH] = true; self.learn(Tip::Pill) } _ => {} }
        let tip = match o { Open::Search => Tip::Search, Open::Clip => Tip::Clip, Open::Hub => Tip::Hub, Open::Quick => Tip::Quick, _ => return };
        // Pendant l'accueil, une seule chose à la fois.
        let due = !self.welcoming() && { let c = &self.s.get().cfg; c.tip_due(tip) } && !(o == Open::Clip && self.s.get().clips.is_empty());
        if due { self.hello.tip = Some(tip); self.s.set(|c| c.tip_seen(tip)) }
    }
    pub(super) fn learn(&mut self, t: Tip) { if self.v.cfg.learned.get(&t) != Some(&Tip::DONE) { self.v.cfg.tip_done(t); self.s.set(|c| c.tip_done(t)) } }
    /// Hors de tout panneau, l'encoche souffle un mot au bon moment : jamais deux de suite, une fois chacun par lancement.
    fn whisper(&mut self) {
        let hid = self.vis[Band::Main].hidden;
        let left = hid && !std::mem::replace(&mut self.hello.hid, hid);
        if !self.lead || self.open != Open::None || self.v.zen || self.hello.told.is_some_and(|t| self.now - t < 30.0) { return }
        let c = &self.v.cfg;
        let (i, tip) = if left && !self.hello.said[0] && c.edge != Edge::Never && c.low_main() && c.tip_due(Tip::Edge) { (0, Tip::Edge) }
            else if self.now > 20.0 && !self.hello.said[1] && c.hub_hover && !self.vis_of(Slot::Pill).hidden && c.tip_due(Tip::Pill) { (1, Tip::Pill) } else { return };
        (self.hello.said[i], self.hello.told) = (true, Some(self.now));
        self.s.set(|c| c.tip_seen(tip));
        self.s.toast(words(tip));
    }

    // ---------- astuce au pied d'un panneau ----------
    pub(super) fn tip_h(&self, o: Open) -> f32 { if self.hello.tip.is_some() && o == self.open || self.hello.tip.is_some() && self.open == Open::None { TIP } else { 0.0 } }
    pub(super) fn tip_ui(&mut self, ui: &Ui, r: Rect) {
        let (Some(tip), t) = (self.hello.tip, self.t) else { return };
        let p = ui.painter();
        // Comprise, elle le dit, et ne reviendra plus.
        let ok = self.v.cfg.learned.get(&tip) == Some(&Tip::DONE);
        hrule(p, Rangef::new(r.left() + 1.0, r.right() - 1.0), r.top(), &t);
        text(p, pos2(r.left() + 26.0, r.center().y), Align2::CENTER_CENTER, if ok { ic::CHECK } else { ic::SPARKLE }, icon(14.0), t.accent);
        text_clip(p, pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, words(tip), regular(12.0), if ok { t.dim } else { t.text }, r.width() - 90.0);
        if icon_btn(ui, pos2(r.right() - 26.0, r.center().y), 12.0, ic::X, &t, "astuce comprise").clicked() { self.learn(tip); self.hello.tip = None }
    }

    // ---------- accueil ----------
    pub(super) fn welcome_size(&self) -> Vec2 { vec2(SIZE.x.min(self.width - 2.0 * M), SIZE.y) }
    pub(super) fn welcome_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        let q = r.shrink2(vec2(28.0, 0.0));
        let facts = self.hello.facts.as_ref().and_then(|f| f.lock().unwrap().clone());
        let (title, sub) = match self.hello.step {
            0 => ("Bienvenue. Quel style te ressemble ?", "Un clic l'essaie tout de suite, sur ton écran. Tu pourras en changer quand tu veux."),
            1 => ("Trois gestes suffisent", "Essaie-les pour de vrai, ou clique une carte pour la voir faire."),
            _ => ("C'est prêt", "Tu sais déjà l'essentiel. Lucarne te soufflera le reste au bon moment."),
        };
        text(&p, pos2(q.left(), r.top() + 38.0), Align2::LEFT_CENTER, title, display(20.0), t.text);
        text(&p, pos2(q.left(), r.top() + 64.0), Align2::LEFT_CENTER, sub, regular(13.0), t.dim);
        let (skip, h) = hot(ui, Rect::from_center_size(pos2(q.right() - 26.0, r.top() + 36.0), vec2(72.0, 30.0)), "passer");
        text(&p, pos2(q.right() - 26.0, r.top() + 36.0), Align2::CENTER_CENTER, "Passer", semi(13.0), t.dim.lerp_to_gamma(t.text, h));
        let b = Rect::from_min_max(pos2(q.left(), r.top() + 90.0), pos2(q.right(), r.bottom() - 74.0));
        let base = ui.opacity();
        match self.hello.step { 0 => self.styles(ui, b, base), 1 => self.gestures(ui, b, base, facts.as_ref().map_or("", |f| &f.0)), _ => self.recap(ui, b, base, facts.as_ref().map_or(("", false), |f| (&f.0, f.1))) }
        ui.set_opacity(base);
        // Où l'on en est : trois points, le nôtre s'étire.
        let y = r.bottom() - 38.0;
        let mut x = q.left();
        for i in 0..3 {
            let k = ui.ctx().animate_bool_with_time(ui.scope_id().with(("étape", i)), i == self.hello.step, 0.2);
            let w = 7.0 + 15.0 * k;
            rr(&p, Rect::from_min_size(pos2(x, y - 3.5), vec2(w, 7.0)), 3.5, t.raised.lerp_to_gamma(t.fill, k));
            x += w + 6.0;
        }
        let mut right = q.right();
        let mut at = |ui: &Ui, s: &str| { let w = width(ui.painter(), s, semi(13.0)) + 36.0; right -= w; let c = Rect::from_min_size(pos2(right, y - 18.0), vec2(w, 36.0)); right -= 10.0; c };
        if skip.clicked() { return self.welcome_end() }
        if self.hello.step < 2 {
            let c = at(ui, "Continuer");
            if self.big(ui, c, "Continuer", true) { self.welcome_step(self.hello.step + 1) }
        } else if facts.as_ref().is_some_and(|f| f.1) {
            let c = at(ui, "Commencer");
            if self.big(ui, c, "Commencer", true) { return self.welcome_end() }
        } else {
            let (yes, no) = ("Lancer avec l'ordinateur", "Pas cette fois");
            let (a, b) = (at(ui, yes), at(ui, no));
            if self.big(ui, a, yes, true) {
                let s = self.s.clone();
                spawn("démarrage", move || s.toast(match crate::sys::autostart(Some(true)) { Ok(_) => "Lucarne s'ouvrira avec ta session".into(), Err(e) => format!("Lancement au démarrage impossible : {e}") }));
                return self.welcome_end();
            }
            if self.big(ui, b, no, false) { return self.welcome_end() }
        }
        if self.hello.step > 0 { let c = at(ui, "Retour"); if self.big(ui, c, "Retour", false) { self.welcome_step(self.hello.step - 1) } }
    }
    fn welcome_step(&mut self, i: usize) {
        (self.wave, self.wave_from) = (self.now, vec2(if i > self.hello.step { 34.0 } else { -34.0 }, 0.0));
        self.hello.step = i;
        if i == 1 { self.hello.done = [false; 3] }
        self.s.poke();
    }
    fn big(&self, ui: &Ui, mut r: Rect, s: &str, main: bool) -> bool {
        let t = &self.t;
        let (resp, h) = tap(ui, &mut r, ("accueil", s));
        rr(ui.painter(), r, 10.0, if main { t.fill.lerp_to_gamma(t.text, h * 0.15) } else { t.raised.gamma_multiply(0.55 + 0.45 * h) });
        text(ui.painter(), r.center(), Align2::CENTER_CENTER, s, semi(13.0), if main { t.on_accent } else { t.text });
        resp.clicked()
    }
    /// La `i`-ème de trois colonnes.
    fn third(b: Rect, i: usize, h: f32) -> Rect { let w = (b.width() - 28.0) / 3.0; Rect::from_min_size(pos2(b.left() + i as f32 * (w + 14.0), b.top()), vec2(w, h)) }

    fn styles(&mut self, ui: &mut Ui, b: Rect, base: f32) {
        let t = self.t;
        // Les dessins sont pleins, même sur le verre : une fenêtre translucide n'y ressemblerait à rien.
        let art = crate::tools::theme(&self.s);
        let now = self.v.cfg.preset_now();
        let mut seen = now;
        // Trois suffisent ici ; la quatrième attend dans les réglages.
        for (i, (id, name, promise, _)) in PRESETS.into_iter().filter(|p| [FLUID, PRO, BARE].contains(&p.0)).enumerate() {
            let (mut c, p) = self.rise(ui, base, Self::third(b, i, 232.0), i);
            let (resp, h) = tap(ui, &mut c, ("style", id));
            let on = now == Some(id);
            rr(&p, c, 14.0, t.raised.gamma_multiply(0.35 + 0.4 * h.max(on as u8 as f32)));
            let s = Rect::from_min_size(c.min + vec2(10.0, 10.0), vec2(c.width() - 20.0, 142.0));
            crate::tools::preset_art(&p, s, &art, id);
            if on { p.rect_stroke(c, CornerRadius::same(14), Stroke::new(2.0, t.fill), StrokeKind::Inside); }
            text(&p, pos2(c.center().x, c.bottom() - 52.0), Align2::CENTER_CENTER, name, semi(15.0), t.text);
            text(&p, pos2(c.center().x, c.bottom() - 28.0), Align2::CENTER_CENTER, promise, regular(12.0), t.dim);
            if id == FLUID {
                let w = width(&p, "Conseillé", semi(10.0)) + 14.0;
                let g = Rect::from_min_size(s.min + vec2(6.0, 6.0), vec2(w, 18.0));
                rr(&p, g, 9.0, t.fill);
                text(&p, g.center(), Align2::CENTER_CENTER, "Conseillé", semi(10.0), t.on_accent);
            }
            if resp.hovered() { seen = Some(id) }
            if resp.clicked() && !on { self.s.set(|c| c.choose(id)) }
        }
        ui.set_opacity(base);
        let say = seen.and_then(|i| PRESETS.iter().find(|p| p.0 == i)).map_or("Ta barre à toi. Clique un style pour l'essayer, les réglages te la rendront.", |p| p.3);
        let g = ui.painter().layout(say.into(), regular(13.0), t.dim, b.width());
        ui.painter().galley(pos2(b.left(), b.top() + 248.0), g, t.dim);
    }

    fn gestures(&mut self, ui: &mut Ui, b: Rect, base: f32, key: &str) {
        let t = self.t;
        let art = crate::tools::theme(&self.s);
        let still = pace().kind == Motion::Off;
        // Chaque dessin rejoue son geste, à trente images par seconde, et seulement ici.
        let k = if still { 0.8 } else { ui.ctx().request_repaint_after_secs(0.033); ((self.now / 3.6).fract()) as f32 };
        let low = self.v.cfg.low_main();
        let all = [
            (if key.is_empty() { "La loupe" } else { key }, "Tout trouver", "Une application, un fichier, un calcul : tape, Entrée ouvre."),
            ("Souris sur l'encoche", "Ta journée", "Musique, minuteur, rendez-vous et notifications se déplient."),
            (if low { "Souris tout en bas" } else { "Souris tout en haut" }, "Rappeler la barre", "Elle s'efface devant tes fenêtres. Pousse contre le bord, elle revient."),
        ];
        for (i, (how, name, say)) in all.into_iter().enumerate() {
            let (mut c, p) = self.rise(ui, base, Self::third(b, i, 262.0), i);
            let (resp, h) = tap(ui, &mut c, ("geste", i));
            let ok = ui.ctx().animate_bool_with_time(resp.id.with("fait"), self.hello.done[i], 0.25);
            rr(&p, c, 14.0, t.raised.gamma_multiply(0.35 + 0.4 * h));
            let s = Rect::from_min_size(c.min + vec2(10.0, 10.0), vec2(c.width() - 20.0, 108.0));
            match i { FIND => Self::art_find(&p, s, &art, k), _ => Self::art_mouse(&p, s, &art, k, i == NOTCH || !low, i == NOTCH) }
            // Geste réussi : une coche dans le coin, comme dans le guide.
            if ok > 0.0 {
                let at = s.right_top() + vec2(-14.0, 14.0);
                p.circle_filled(at, 11.0 * ok, t.fill);
                text(&p, at, Align2::CENTER_CENTER, ic::CHECK, icon(12.0), t.on_accent.gamma_multiply(ok));
            }
            let w = width(&p, how, semi(12.0)) + 16.0;
            let g = Rect::from_center_size(pos2(c.center().x, s.bottom() + 24.0), vec2(w, 24.0));
            rr(&p, g.translate(vec2(0.0, 1.5)), 7.0, t.line);
            rr(&p, g, 7.0, t.raised);
            text(&p, g.center(), Align2::CENTER_CENTER, how, semi(12.0), t.text);
            text(&p, pos2(c.center().x, s.bottom() + 56.0), Align2::CENTER_CENTER, name, semi(15.0), t.text);
            let mut job = text::LayoutJob::simple(say.into(), regular(12.0), t.dim, c.width() - 24.0);
            job.halign = Align::Center;
            let g = p.layout_job(job);
            p.galley(pos2(c.center().x, s.bottom() + 74.0), g, t.dim);
            if resp.clicked() {
                match i {
                    FIND => self.set_open(Open::Search),
                    NOTCH => self.hub_at(0),
                    _ => { let now = self.now; let v = &mut self.vis[Band::Main]; (v.summoned, v.grace, v.away_since) = (true, now + 2.5, None); self.hello.done[EDGE] = true }
                }
            }
        }
        ui.set_opacity(base);
    }
    /// Un champ où l'on tape, et sa réponse.
    fn art_find(p: &Painter, s: Rect, t: &Theme, k: f32) {
        crate::tools::backdrop(p, s, t);
        let f = Rect::from_center_size(s.center(), vec2(s.width() - 24.0, 64.0));
        p.add(epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.dark { 90 } else { 40 }) }.as_shape(f, CornerRadius::same(12)));
        rr(p, f, 12.0, t.bg);
        text(p, f.min + vec2(18.0, 18.0), Align2::CENTER_CENTER, ic::MAGNIFYING_GLASS, icon(14.0), t.accent);
        let q = "10 km en miles";
        let n = ((k / 0.45).min(1.0) * q.len() as f32) as usize;
        let e = text(p, f.min + vec2(32.0, 18.0), Align2::LEFT_CENTER, &q[..n], semi(12.0), t.text);
        if k < 0.5 { p.vline(e.right() + 1.5, Rangef::new(f.top() + 12.0, f.top() + 24.0), Stroke::new(1.0, t.fill)); }
        let a = ((k - 0.5) / 0.08).clamp(0.0, 1.0);
        let l = Rect::from_min_max(f.min + vec2(6.0, 34.0), f.max - vec2(6.0, 6.0));
        rr(p, l, 8.0, t.raised.gamma_multiply(0.8 * a));
        text(p, pos2(l.left() + 12.0, l.center().y), Align2::CENTER_CENTER, ic::EQUALS, icon(12.0), t.accent.gamma_multiply(a));
        text(p, pos2(l.left() + 26.0, l.center().y), Align2::LEFT_CENTER, "6,21 miles", semi(12.0), t.text.gamma_multiply(a));
    }
    /// Une souris va au bord, l'encoche se déplie ou la barre arrive.
    fn art_mouse(p: &Painter, s: Rect, t: &Theme, k: f32, top: bool, notch: bool) {
        crate::tools::backdrop(p, s, t);
        let ease = |a: f32, b: f32| { let x = ((k - a) / (b - a)).clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
        let go = ease(0.05, 0.32) - ease(0.86, 0.98);
        let open = ease(0.34, 0.44) - ease(0.84, 0.92);
        let q = p.with_clip_rect(s.intersect(p.clip_rect()));
        let win = Rect::from_center_size(s.center(), s.size() * vec2(0.62, 0.5));
        if !notch { rr(&q, win, 6.0, t.surface); for (i, w) in [0.4, 0.75, 0.6].into_iter().enumerate() { rr(&q, Rect::from_min_size(win.min + vec2(8.0, 11.0 + i as f32 * 12.0), vec2(win.width() * w, 3.0)), 1.5, t.line) } }
        if notch {
            let f = Rect::from_min_size(pos2(0.0, s.top()), lerp(vec2(46.0, 12.0)..=vec2(116.0, 56.0), open));
            let f = f.translate(vec2(s.center().x - f.width() / 2.0, 0.0));
            q.rect_filled(f, CornerRadius { nw: 0, ne: 0, sw: 9, se: 9 }, Color32::from_black_alpha(225));
            rr(&q, Rect::from_center_size(pos2(f.center().x, s.top() + 6.0), vec2(18.0, 2.5)), 1.5, Color32::from_white_alpha(210).gamma_multiply(1.0 - open));
            let w = |a: f32| Color32::from_white_alpha(a as u8).gamma_multiply(open);
            rr(&q, Rect::from_min_size(f.min + vec2(12.0, 14.0), vec2(28.0, 28.0)), 7.0, t.fill.gamma_multiply(open));
            text(&q, f.min + vec2(26.0, 28.0), Align2::CENTER_CENTER, ic::MUSIC_NOTES, icon(14.0), t.on_accent.gamma_multiply(open));
            for (i, l) in [46.0, 32.0, 54.0].into_iter().enumerate() { rr(&q, Rect::from_min_size(f.min + vec2(48.0, 17.0 + i as f32 * 9.0), vec2(l, 3.0)), 1.5, w(if i == 0 { 220.0 } else { 120.0 })) }
        } else {
            let y = if top { s.top() - 12.0 + 26.0 * open } else { s.bottom() + 12.0 - 26.0 * open };
            let f = Rect::from_center_size(pos2(s.center().x, y), vec2(92.0, 20.0));
            rr(&q, f, 10.0, if t.dark { Color32::from_black_alpha(190) } else { Color32::from_white_alpha(235) });
            for (i, c) in [t.fill, t.second, t.warn, t.accent, t.dim].into_iter().enumerate() { rr(&q, Rect::from_center_size(pos2(f.center().x + (i as f32 - 2.0) * 15.0, y), Vec2::splat(10.0)), 3.5, c) }
        }
        // La flèche, claire et cernée : visible sur tous les fonds.
        let from = s.center() + vec2(26.0, if top { 34.0 } else { -14.0 });
        let to = pos2(s.center().x + if notch { 4.0 } else { 10.0 }, if top { s.top() + 5.0 } else { s.bottom() - 11.0 });
        let m = from + (to - from) * go;
        let v = [vec2(0.0, 0.0), vec2(0.0, 13.0), vec2(3.4, 9.8), vec2(9.0, 9.2)].map(|d| m + d);
        for tri in [[v[0], v[1], v[2]], [v[0], v[2], v[3]]] { q.add(Shape::convex_polygon(tri.to_vec(), Color32::WHITE, Stroke::NONE)); }
        q.add(Shape::closed_line(v.to_vec(), Stroke::new(1.0, Color32::from_black_alpha(170))));
    }

    fn recap(&mut self, ui: &mut Ui, b: Rect, base: f32, (key, auto): (&str, bool)) {
        let t = self.t;
        let all = [
            (ic::MAGNIFYING_GLASS, "Tout trouver", if key.is_empty() { "La loupe de la barre".to_owned() } else { key.into() }),
            (ic::GEAR_SIX, "Changer de style, de thème ou de taille", "Clic droit sur l'encoche".into()),
            (ic::POWER, "Lancer Lucarne avec l'ordinateur", if auto { "C'est déjà réglé" } else { "Conseillé : la barre t'attend à chaque démarrage" }.into()),
        ];
        for (i, (g, what, how)) in all.into_iter().enumerate() {
            let (c, p) = self.rise(ui, base, Rect::from_min_size(b.min + vec2(0.0, 8.0 + i as f32 * 82.0), vec2(b.width(), 70.0)), i);
            if i > 0 { hrule(&p, c.x_range(), c.top() - 6.0, &t) }
            p.circle_filled(pos2(c.left() + 24.0, c.center().y), 22.0, t.fill.gamma_multiply(if t.dark { 0.22 } else { 0.16 }));
            text(&p, pos2(c.left() + 24.0, c.center().y), Align2::CENTER_CENTER, g, icon(22.0), t.accent);
            text(&p, pos2(c.left() + 64.0, c.center().y - 11.0), Align2::LEFT_CENTER, what, semi(15.0), t.text);
            text(&p, pos2(c.left() + 64.0, c.center().y + 12.0), Align2::LEFT_CENTER, how, regular(13.0), t.dim);
        }
        ui.set_opacity(base);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn premieres_applications() {
        let app = |id: &str, name: &str| App { id: id.into(), name: name.into(), hint: String::new(), exec: id.into(), icon: String::new(), class: String::new(), terminal: false, acts: vec![] };
        let v = [app("steam-tinker", "Steam Tinker"), app("org.kde.dolphin", "Dolphin"), app("chromium", "Chromium"), app("firefox.desktop", "Firefox"), app("com.spotify.Client", "Spotify"), app("C:/x/Steam.lnk", "Steam")];
        assert_eq!(classics(&v), ["firefox.desktop", "org.kde.dolphin", "com.spotify.Client", "C:/x/Steam.lnk"]);
        assert!(classics(&[]).is_empty());
    }
}
