//! La pilule : l'heure la plupart du temps, puis ce qui se passe maintenant.
use super::*;
use crate::agents::News;
use crate::grab::{self, Got};
use crate::twice::Twice;
use crate::vault::Hush;

/// Un rappel laisse le temps de le lire et d'y aller.
/// Ce que dure une notification à l'écran, et le temps qu'elle peut attendre qu'il se libère.
const HOLD: f32 = 7.0;
/// Quittée des yeux, une annonce reste au moins ce temps-là.
const LEAVE: f32 = 1.5;
const LATE: f32 = 180.0;
/// Une annonce d'agent reste un peu plus : elle demande souvent un geste.
const NEWS: f32 = 8.0;
/// Une phrase copiée peut devenir un rendez-vous : proposé ce temps-là, puis oublié.
const PLAN: f32 = 10.0;
/// Une copie faite deux fois, ou un fichier fini : le temps de s'en servir.
const TWICE: f32 = 10.0;
/// « Garder en note » s'efface vite : l'encoche doit rester ouvrable.
const JOT_HOLD: f32 = 4.0;
const GRAB: f32 = 10.0;
/// Celle d'un téléchargement : le survol n'ouvre pas le panneau pendant ce temps, elle reste donc courte.
const DOWNLOAD: f32 = 15.0;
const JOT: &str = "Garder en note";
const COPY_IT: &str = "Copier";
const READ_IT: &str = "Ouvrir le mail";
const IN_MAIL: &str = "Code par mail";
const UNDO: &str = "Annuler";
#[derive(Clone, Debug, PartialEq)]
enum Mode {
    Time,
    Notif,
    Toast(String, bool), // `true` : un clic l'annule
    Volume,
    Light,
    Flash(&'static str, String),
    Headset(String, Option<u8>),
    Done(bool),
    Agent(Box<News>),
    Key(String),  // un lien pour le coffre vient d'être copié
    Back(String), // ce qui s'est passé pendant une absence
    Twice(Box<Twice>),
    Got(Arc<Got>),
    Plan(Box<crate::meant::Meant>), // une copie comprise : agenda, itinéraire ou colis
}
/// Compartiments de l'encoche : activités vivantes en priorité ; l'heure reste ici seulement si elle n'est pas à droite.
#[derive(Clone, Copy, Debug, PartialEq, Hash)]
pub(crate) enum Cell {
    Quiet,
    Clock,
    Media,
    Timer,
    Soon,
    Alert,
    Controls,
    Live,
    Mic,
    Phone,
    Agent,
}
/// Le micro écouté : ce qu'un clic y fera, écrit à la place de son nom sous la souris.
fn mic_verb(off: bool) -> &'static str {
    if off { "Rouvrir" } else { "Couper" }
}
/// La caméra et le micro servent presque toujours ensemble : le micro porte le nom, la caméra se réduit à son icône.
/// Un écran partagé, lui, se dit toujours en toutes lettres.
fn live_words(v: &View) -> Option<String> {
    let (_, s) = v.live()?;
    match v.mic() {
        None => Some(s),
        Some(_) if v.st.seen_by.is_empty() && !v.take => Some(String::new()),
        Some(_) if v.take => Some(s),
        Some(_) => Some("Écran partagé".into()),
    }
}
impl Cell {
    /// Onglet du panneau central qui détaille ce compartiment.
    pub fn tab(self) -> usize {
        match self {
            Cell::Quiet | Cell::Clock | Cell::Soon | Cell::Media | Cell::Timer => hub::DAY,
            _ => hub::CONTROLS,
        }
    }
}
/// La bulle du volume : la longueur de la jauge, puis le chiffre écrit à côté.
fn levels(ctx: &Context, light: bool, v: f32, mute: bool) -> (f32, f32) {
    let to = if mute { 0.0 } else { v };
    let bar = glide(ctx, Id::unique(("osd", light)), to, 0.1);
    // Son coupé, le chiffre dit toujours le niveau qu'on retrouvera.
    let number = glide(ctx, Id::unique(("osd chiffre", light)), v, 0.1);
    (bar, number)
}
/// Un contenu sort, puis l'autre entre : jamais deux textes l'un sur l'autre.
const SWAP: f32 = 0.30;
const OUT: f32 = 0.09;
/// Un lien copié pour le coffre se propose une demi-minute ; le presse-papiers et le coffre le gardent un peu plus.
const CATCH: f32 = 30.0;
/// Largeur maximale de la pilule.
pub(super) const WIDE: f32 = 440.0;

/// Ce qui entoure l'encoche au moment où elle choisit quoi dire.
pub(super) struct Around {
    pub away: bool,   // un jeu, un film, ou la session est verrouillée
    pub busy: bool,   // un panneau est ouvert
    pub seen: bool,   // la barre est à l'écran
    pub blind: bool,  // un panneau ou un plein écran tient sa place
    pub read: bool,   // la liste des notifications est sous les yeux
    pub agents: bool, // celle des agents
}
pub(super) struct Pill {
    mode: Mode,
    prev: Option<Mode>,
    mix: Spring,
    left: f32, // ce que le contenu qui part avait déjà perdu quand il s'est mis à partir
    notif_seq: u64,
    notif_at: Option<Instant>,
    notif_due: Option<Instant>, // arrivée pendant qu'on ne pouvait pas la voir : elle attend son tour, depuis quand
    osd: bool,                  // Lucarne répond aux touches de volume à la place du bureau
    vol: Option<(f32, bool)>,
    vol_at: Option<Instant>,
    light: Option<f32>,
    light_at: Option<Instant>,
    mic: Option<bool>,
    plug: Option<bool>,
    flash: Option<(Instant, &'static str, String)>,
    swipe: f32,
    dev: Option<Option<String>>,
    dev_at: Option<(Instant, String, Option<u8>)>,
    done: Option<(Instant, bool)>,
    news: (u64, Option<Instant>), // dernière annonce d'un agent, et quand
    news_due: Option<Instant>,    // elle attend son tour, comme une notification
    pub seen: agents::Seen,
    pub stash_n: usize,
    pub cell: Option<Cell>,
    here: Vec<Cell>, // compartiments déjà montrés : un nouveau se glisse parmi eux
    pub hinge: Vec2, // l'heure dans la pilule, depuis le milieu de son bord
    trip: away::Away,
    paired: Option<Instant>,     // la double copie déjà traitée
    got: (u64, Option<Instant>), // le dernier téléchargement, et quand il s'est montré
    got_due: Option<Instant>,    // il attend son tour
    got_pin: Option<Rect>,       // zone cliquable « Épingler » sur l'annonce d'une image
    got_thumb: Option<Rect>,     // la miniature : un clic l'épingle
    got_drop: Option<Rect>,      // × : vider la main
    act_hit: Option<Rect>,       // le mot d'action : le reste de l'encoche s'ouvre
    held: bool,                  // il est au bout de la souris
    dated: Option<Instant>,      // la proposition de rendez-vous déjà traitée
    over: Option<Instant>,       // la dernière image où la souris était sur l'annonce
}
impl Default for Pill {
    fn default() -> Self {
        Self {
            mode: Mode::Time,
            prev: None,
            mix: Spring::new(100.0),
            left: 0.0,
            notif_seq: 0,
            notif_at: None,
            notif_due: None,
            osd: false,
            vol: None,
            vol_at: None,
            light: None,
            light_at: None,
            mic: None,
            plug: None,
            flash: None,
            swipe: 0.0,
            dev: None,
            dev_at: None,
            done: None,
            news: (0, None),
            news_due: None,
            seen: Default::default(),
            stash_n: usize::MAX,
            cell: None,
            here: vec![],
            hinge: vec2(0.0, H / 2.0),
            trip: Default::default(),
            paired: None,
            got: (0, None),
            got_due: None,
            got_pin: None,
            got_thumb: None,
            got_drop: None,
            act_hit: None,
            held: false,
            dated: None,
            over: None,
        }
    }
}
impl Pill {
    /// Elle montre un code ou un message, pas l'heure.
    #[cfg(windows)]
    pub fn private(&self) -> bool {
        matches!(
            self.mode,
            Mode::Notif | Mode::Key(_) | Mode::Twice(_) | Mode::Got(_)
        )
    }
    /// Mérite d'apparaître même quand la barre est cachée.
    pub fn alert(&self) -> bool {
        self.loud()
            || matches!(
                self.mode,
                Mode::Notif
                    | Mode::Done(_)
                    | Mode::Toast(..)
                    | Mode::Headset(..)
                    | Mode::Agent(_)
                    | Mode::Key(_)
                    | Mode::Back(_)
                    | Mode::Plan(_)
                    | Mode::Twice(_)
                    | Mode::Got(_)
            )
    }
    /// Le volume, quand le bureau ne le montre plus : même devant un plein écran, c'est la réponse à un geste.
    pub fn loud(&self) -> bool {
        self.osd && self.mode == Mode::Volume
    }
    /// L'heure est là, et rien ne la remplace.
    pub fn idle(&self) -> bool {
        self.mode == Mode::Time && self.prev.is_none()
    }
    /// Une annonce se lit et se clique : la souris qui s'y pose n'ouvre pas le panneau par-dessus.
    pub fn hoverable(&self) -> bool {
        !matches!(
            self.mode,
            Mode::Notif
                | Mode::Done(_)
                | Mode::Agent(_)
                | Mode::Key(_)
                | Mode::Back(_)
                | Mode::Plan(_)
                | Mode::Twice(_)
                | Mode::Got(_)
                | Mode::Toast(_, true)
        )
    }

    #[cfg(test)]
    pub fn trip(&mut self) -> &mut away::Away {
        &mut self.trip
    }
    /// L'annonce est là depuis `s` secondes.
    #[cfg(test)]
    pub fn age(&mut self, s: f32) {
        if let Some(t) = &mut self.notif_at {
            *t -= Duration::from_secs_f32(s)
        }
    }
    /// Un clic sur le compartiment visé agit directement : le survol n'ouvre pas le panneau central par-dessus.
    pub fn direct(&self, v: &View, now: DateTime<Local>) -> bool {
        match self.cell {
            Some(Cell::Agent | Cell::Mic) => true,
            Some(Cell::Soon) => v.join_soon(now).is_some(),
            _ => false,
        }
    }
    #[cfg(test)]
    pub fn on_mic(&self) -> bool {
        self.cell == Some(Cell::Mic)
    }
    #[cfg(test)]
    pub fn shows_file(&self) -> bool {
        matches!(self.mode, Mode::Got(_))
    }
    /// L'annonce du fichier date d'il y a `secs` secondes de plus.
    #[cfg(test)]
    pub fn age_file(&mut self, secs: u64) {
        self.got.1 = self.got.1.map(|t| t - Duration::from_secs(secs))
    }
    #[cfg(test)]
    pub fn on_soon(&self) -> bool {
        self.cell == Some(Cell::Soon)
    }
    #[cfg(test)]
    pub fn hush(&mut self) {
        (self.notif_at, self.notif_due, self.flash, self.vol_at) = (None, None, None, None);
        self.news_due = None;
        (self.news.1, self.dev_at, self.done) = (None, None, None)
    }
    /// On est allé voir le message.
    pub fn heard(&mut self) {
        (self.notif_at, self.notif_due) = (None, None)
    }
    pub fn update(
        &mut self,
        v: &View,
        now: DateTime<Local>,
        ctx: &Context,
        Around {
            busy,
            seen,
            away,
            blind,
            read,
            agents: listed,
        }: Around,
    ) {
        self.osd = cfg!(target_os = "linux") && v.cfg.hide_taskbar;
        // Sous la souris, le temps d'une annonce ne passe pas : on finit de lire. Elle garde un instant une fois quittée.
        if let Some(t) = self.over {
            let (now, code) = (Instant::now(), v.notifs.first().is_some_and(|n| n.lasts()));
            let life = if code { 30.0 } else { HOLD };
            for (at, life) in [(&mut self.notif_at, life), (&mut self.news.1, NEWS)] {
                if let Some(at) = at {
                    let least = now.checked_sub(Duration::from_secs_f32(life - LEAVE));
                    *at = (*at + t.elapsed()).max(least.unwrap_or(*at)).min(now)
                }
            }
            self.over = Some(now)
        }
        let fresh = |t: Option<Instant>, s: f32| t.filter(|t| t.elapsed().as_secs_f32() < s);
        if v.notif_seq != self.notif_seq {
            self.notif_seq = v.notif_seq;
            self.notif_at = Some(Instant::now());
            self.notif_due = None
        }
        // La réponse à un geste passe devant : ce qui arrive au même moment attend qu'elle ait fini.
        let twice = v
            .twice
            .as_ref()
            .filter(|t| {
                let hold = if matches!(t.0, Twice::Text(_)) {
                    JOT_HOLD
                } else {
                    TWICE
                };
                fresh(Some(t.1), hold).is_some() && self.paired != Some(t.1)
            })
            .filter(|t| !matches!(t.0, Twice::Link(..)))
            .map(|t| t.0.clone());
        let hall = blind;
        let blind = blind || twice.is_some();
        // Le temps qu'elle reste ne compte que si on peut la voir.
        if read {
            (self.notif_at, self.notif_due) = (None, None)
        } else if blind && fresh(self.notif_at, HOLD).is_some() {
            self.notif_due = self.notif_at.take()
        } else if !blind && let Some(t) = self.notif_due.take() {
            self.notif_at = (t.elapsed().as_secs_f32() < LATE).then(Instant::now)
        }
        let vol = (v.st.vol, v.st.muted);
        if self.vol.is_some_and(|x| x != vol) && !busy {
            self.vol_at = Some(Instant::now())
        }
        // La toute première lecture n'est pas un changement.
        if self.vol.is_some() || vol != (0.0, false) {
            self.vol = Some(vol)
        }
        if self.light.is_some() && self.light != v.st.brightness && !busy {
            self.light_at = Some(Instant::now())
        }
        self.light = v.st.brightness;
        // Une application l'écoute : son compartiment dit déjà qu'il change.
        let shown = seen && !blind && v.mic().is_some() && self.here.contains(&Cell::Mic);
        if self.mic.is_some_and(|m| m != v.st.mic_muted) && !busy && !shown {
            self.flash = Some(if v.st.mic_muted {
                (Instant::now(), ic::MICROPHONE_SLASH, "Micro coupé".into())
            } else {
                (Instant::now(), ic::MICROPHONE, "Micro ouvert".into())
            })
        }
        self.mic = Some(v.st.mic_muted);
        if let Some((b, ch)) = v.st.battery {
            if self.plug.is_some_and(|p| p != ch) {
                self.flash = Some((
                    Instant::now(),
                    if ch {
                        ic::BATTERY_CHARGING
                    } else {
                        ic::BATTERY_HIGH
                    },
                    format!(
                        "{}  {:.0} %",
                        if ch { "En charge" } else { "Sur batterie" },
                        b * 100.0
                    ),
                ))
            }
            self.plug = Some(ch);
        }
        let dev = v.st.bt_dev.as_ref().map(|d| d.0.clone());
        if self.dev.is_some()
            && self.dev.as_ref() != Some(&dev)
            && let Some((n, b)) = &v.st.bt_dev
            // Un casque a sa carte (src/shell/headset.rs) ; reste ici la souris ou la manette.
            && !v.headsets.iter().any(|h| h.iter().any(|h| h.name == *n))
        {
            self.dev_at = Some((Instant::now(), n.clone(), *b))
        }
        self.dev = Some(dev);
        if v.agents.seq != self.news.0 {
            (self.news, self.news_due) = ((v.agents.seq, Some(Instant::now())), None)
        }
        self.seen.look(v);
        match self.trip.follow(away, hall && !read, v, &self.seen, now) {
            away::Then::Nothing => {}
            away::Then::Alone if read => {}
            // Un code vient d'arriver : le recopier presse plus que le bilan.
            away::Then::Told
                if !read
                    && v.notifs.first().is_some_and(|n| {
                        (n.code.is_some() || n.mail.is_some())
                            && now - n.at < chrono::Duration::minutes(5)
                    }) =>
            {
                self.trip.done();
                (self.notif_at, self.notif_due) = (Some(Instant::now()), None)
            }
            away::Then::Alone => (self.notif_at, self.notif_due) = (Some(Instant::now()), None),
            // Le bilan remplace les annonces une à une.
            away::Then::Told => {
                (self.notif_at, self.notif_due) = (None, None);
                (self.news.1, self.news_due) = (None, None);
            }
        }
        // Un code demandé, ou le mail qui le porte, reste là le temps de s'en servir.
        let code = v.notifs.first().is_some_and(|n| n.lasts());
        let soon = v.soon(now).is_some();
        let noted = fresh(self.notif_at, if code { 30.0 } else { HOLD }).is_some();
        // Une annonce d'agent attend elle aussi son tour, et tombe s'il a repris ou si sa fenêtre a été regardée.
        let holds = v.agents.news.as_ref().is_some_and(|n| {
            let mut l = v.agents.list.iter();
            l.any(|a| a.id == n.from && a.phase == n.phase && !self.seen.has(a))
        });
        if listed || !holds {
            (self.news.1, self.news_due) = (None, None)
        } else if (blind || noted) && fresh(self.news.1, NEWS).is_some() {
            self.news_due = self.news.1.take()
        } else if !(blind || noted)
            && let Some(t) = self.news_due.take()
        {
            self.news.1 = (t.elapsed().as_secs_f32() < LATE).then(Instant::now)
        }
        if let Some(g) = v.got.as_ref().filter(|g| g.n != self.got.0) {
            (self.got, self.got_due, self.held) = ((g.n, Some(Instant::now())), None, false)
        }
        let told = v.agents.news.is_some() && fresh(self.news.1, NEWS).is_some();
        let told = told || self.trip.say().is_some();
        let grab = match &v.got {
            Some(g) if g.download => DOWNLOAD,
            _ => GRAB,
        };
        if (blind || noted || told) && fresh(self.got.1, grab).is_some() {
            self.got_due = self.got.1.take()
        } else if !(blind || noted || told)
            && let Some(t) = self.got_due.take()
        {
            self.got.1 = (t.elapsed().as_secs_f32() < LATE).then(Instant::now)
        }
        // Emporté : une fois lâché, il n'a plus rien à proposer.
        if matches!(self.mode, Mode::Got(_)) && v.drag.mine {
            self.held = true
        } else if std::mem::take(&mut self.held) {
            self.got.1 = None
        }
        let got = v.got.as_ref().filter(|g| {
            g.busy && self.got.1.is_some() || self.held || fresh(self.got.1, grab).is_some()
        });
        let m = if let Some(x) = twice {
            Mode::Twice(Box::new(x))
        } else if noted {
            Mode::Notif
        } else if let Some(n) = v
            .agents
            .news
            .as_ref()
            .filter(|_| fresh(self.news.1, NEWS).is_some())
        {
            Mode::Agent(Box::new(n.clone()))
        } else if let Some(s) = self.trip.say() {
            Mode::Back(s.words.clone())
        } else if let Some((s, undo)) = v.said() {
            Mode::Toast(s.into(), undo)
        } else if let Some(g) = got {
            Mode::Got(g.clone())
        } else if let Some((s, _)) = v
            .caught
            .as_ref()
            .filter(|c| c.1.elapsed().as_secs_f32() < CATCH)
        {
            Mode::Key(s.clone())
        } else if let Some((p, _)) = (v.plan.as_ref())
            .filter(|p| p.1.elapsed().as_secs_f32() < PLAN && self.dated != Some(p.1))
        {
            Mode::Plan(Box::new(p.clone()))
        } else if let Some((_, f)) = self.done.filter(|d| d.0.elapsed().as_secs_f32() < 60.0) {
            Mode::Done(f)
        } else if fresh(self.vol_at, 1.4).is_some() {
            Mode::Volume
        } else if fresh(self.light_at, 1.4).is_some() {
            Mode::Light
        } else if let Some((_, g, s)) = self
            .flash
            .as_ref()
            .filter(|f| f.0.elapsed().as_secs_f32() < 2.2)
        {
            Mode::Flash(g, s.clone())
        } else if let Some((_, n, b)) = self
            .dev_at
            .as_ref()
            .filter(|d| d.0.elapsed().as_secs_f32() < 4.0)
        {
            // Sa batterie arrive souvent un instant après lui.
            let now = v
                .headsets
                .iter()
                .flat_map(|h| h.iter())
                .find(|h| h.name == *n)
                .and_then(|h| h.left());
            Mode::Headset(n.clone(), now.or(*b))
        } else {
            Mode::Time
        };
        if m != self.mode {
            self.turn(m)
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        if !self.mix.rest(dt, 4.7 / SWAP, 1.0, 5.0, 100.0) {
            ctx.request_repaint()
        } else {
            self.prev = None
        }
        // Réveils : au plus une image par seconde quand un contenu avance.
        let next = match &self.mode {
            // Hors de l'écran, seul l'instant où il se termine compte.
            Mode::Time if v.timer.is_some() && !seen => v
                .timer
                .as_ref()
                .map(|t| ((t.end - now).num_milliseconds() as f32 / 1000.0).max(0.05)),
            // Un Focus compte en minutes : rien ne bouge au coin de l'œil.
            Mode::Time if v.timer.as_ref().is_some_and(|t| t.focus) => v
                .timer
                .as_ref()
                .map(|t| ((t.end - now).num_milliseconds() as f32 / 1000.0).max(0.0) % 60.0 + 0.05),
            Mode::Time if v.timer.is_some() => {
                Some(1.0 - now.timestamp_subsec_millis() as f32 / 1000.0 + 0.01)
            }
            Mode::Time if seen && v.share.live().is_some_and(|x| x.1.is_some()) => Some(0.5),
            Mode::Time if soon => Some(20.0),
            Mode::Time => None,
            Mode::Key(_) | Mode::Plan(_) | Mode::Back(_) => Some(1.0),
            _ => Some(0.25),
        };
        if let Some(n) = next {
            ctx.request_repaint_after_secs(n)
        }
        if self.mode == Mode::Time && seen && self.seen.say(v).is_some_and(|s| s.beats()) {
            agents::beat_next(ctx)
        }
    }
    /// Opacité et décalage vertical : du contenu qui part, puis de celui qui arrive.
    fn looks(&self) -> [(f32, f32); 2] {
        const FAR: f32 = 8.0;
        let k = (self.mix.x / 100.0).clamp(0.0, 1.0);
        let out = (k * SWAP / OUT).min(1.0);
        let e = ease((k * SWAP - OUT) / (SWAP - OUT));
        // Il repart de la hauteur où il était, et finit toujours au même endroit.
        let gone = (out - self.left) / (1.0 - self.left).max(0.001);
        let up = FAR * (self.left - (1.0 + self.left) * gone);
        [(1.0 - out, up), (e, FAR * (1.0 - e))]
    }
    /// Change de contenu.
    fn turn(&mut self, m: Mode) {
        let k = (self.mix.x / 100.0).clamp(0.0, 1.0);
        // Rien n'est encore entré : l'ancien finit de partir, seul celui qu'on attend change.
        if !self.mix.done() && k * SWAP <= OUT {
            self.mode = m;
            return;
        }
        // Le contenu qui arrive devient celui qui part, à l'opacité qu'il avait déjà.
        self.prev = Some(std::mem::replace(&mut self.mode, m));
        // Au repos `k` vaut 1 : il est entier, et s'efface depuis là.
        let shown = ease((k * SWAP - OUT) / (SWAP - OUT));
        self.left = 1.0 - shown;
        self.mix.x = (self.left * OUT / SWAP).clamp(0.0, 1.0) * 100.0;
        self.mix.v = 0.0;
        self.mix.to = 100.0;
    }
    pub fn note(&mut self, g: &'static str, s: String) {
        self.flash = Some((Instant::now(), g, s))
    }
    /// Un casque arrive alors que sa carte ne peut pas s'ouvrir.
    pub fn plug(&mut self, name: String, left: Option<u8>) {
        self.dev_at = Some((Instant::now(), name, left))
    }
    pub fn finish(&mut self, focus: bool) {
        // La fin du Focus et ce qui l'attendait se lisent d'un seul coup.
        if focus && self.trip.say().is_some() {
            return self.trip.after("Focus terminé");
        }
        self.done = Some((Instant::now(), focus))
    }
    pub fn width(&mut self, p: &Painter, cx: &Look) -> f32 {
        let now = cx.clock;
        // Fin du minuteur : détectée ici car la pilule en a besoin tout de suite.
        if cx.lead
            && let Some(t) = &cx.v.timer
            && t.end <= now
        {
            self.finish(t.focus);
            cx.s.get().store.timer = None;
            cx.s.save_soon();
            crate::haptic::play(crate::haptic::Cue::Done);
            p.ctx().request_repaint();
        }
        let w = |s: &str| width(p, s, semi(13.0));
        (match &self.mode {
            Mode::Time => cells(p, cx, &self.seen).iter().map(|c| c.1).sum(),
            Mode::Notif => {
                let n = cx.v.notifs.first();
                if n.is_some_and(|n| n.code.is_some()) || cx.v.veil {
                    300.0
                } else if n.is_some_and(|n| n.mail.is_some()) {
                    n.map_or(0.0, |n| width(p, &n.title, regular(13.0)))
                        .min(150.0)
                        + w(IN_MAIL)
                        + w(READ_IT)
                        + 82.0
                } else {
                    n.map_or(0.0, |n| {
                        w(&n.title)
                            + 12.0
                            + width(
                                p,
                                &n.body.chars().take(60).collect::<String>(),
                                regular(13.0),
                            )
                    }) + 60.0
                }
            }
            Mode::Toast(s, true) => w(s) + 58.0 + w(UNDO) + 16.0,
            Mode::Toast(s, _) | Mode::Back(s) => w(s) + 58.0,
            Mode::Plan(x) => {
                let (title, detail) = x.face(cx.clock);
                w(&title).min(170.0) + width(p, &detail, regular(12.0)) + w(x.act()) + 86.0
            }
            Mode::Twice(x) => match &**x {
                Twice::Sum { ask, say, .. } => {
                    width(p, ask, regular(13.0)).min(150.0)
                        + w("  =  ")
                        + w(say)
                        + w(COPY_IT)
                        + 90.0
                }
                Twice::Text(s) => w(&line(s)).min(200.0) + w(JOT) + 78.0,
                Twice::Link(..) => 0.0,
            },
            Mode::Got(g) => {
                let pin = if !cx.v.veil && !g.busy && g.image().is_some() {
                    w(side(g)) + 24.0
                } else {
                    0.0
                };
                w(&g.name()).min(if g.files.len() > 1 { 280.0 } else { 220.0 })
                    + w(todo(g))
                    + pin
                    + 32.0
                    + 86.0
            }
            Mode::Volume | Mode::Light => 220.0,
            Mode::Flash(_, s) => w(s) + 58.0,
            Mode::Headset(n, _) => w(n) + 110.0,
            Mode::Done(_) => 220.0,
            Mode::Agent(n) => {
                w(&n.title)
                    + 12.0
                    + width(p, &n.body, regular(13.0)).min(180.0)
                    + 60.0
                    + key_room(p, cx)
            }
            Mode::Key(s) => w(s) + width(p, KEEP, semi(12.0)) + 74.0,
        })
        .clamp(72.0, WIDE)
    }
}

impl Island for Pill {
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        // Alignement vertical strict avec les îlots latéraux : quand l'encoche est soudée au bord haut (42 px),
        // son contenu vit dans les 36 px du bas (même ligne centrale y = 24 px que gauche et droite).
        let band = if cx.notched && r.height() > cx.v.cfg.pill_row().1 {
            r.with_min_y(r.bottom() - cx.v.cfg.pill_row().1)
        } else {
            r
        };
        let id = ui.scope_id().with("pilule");
        let hit = cx.reach(r, Slot::Pill);
        let resp = ui.interact(hit, id, Sense::click());
        let ptr = ui.input(|i| i.pointer.hover_pos()).or_else(|| {
            resp.clicked()
                .then(|| resp.interact_pointer_pos())
                .flatten()
        });
        let [(gone, up), (e, down)] = self.looks();
        let base = ui.opacity();
        if let Some(m) = self.prev.clone()
            && gone > 0.0
        {
            ui.set_opacity(base * gone);
            self.show(ui, band.translate(vec2(0.0, up)), (hit, ptr), &m, cx);
        }
        ui.set_opacity(base * e);
        self.got_pin = None;
        self.got_thumb = None;
        self.got_drop = None;
        self.act_hit = None;
        self.show(
            ui,
            band.translate(vec2(0.0, down)),
            (hit, ptr),
            &self.mode.clone(),
            cx,
        );
        ui.set_opacity(base);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand)
        }
        let reads = resp.hovered() && matches!(self.mode, Mode::Notif | Mode::Agent(_));
        self.over = reads.then(Instant::now);
        // Coupée à la largeur de l'encoche : la suite se lit juste dessous.
        if reads
            && self.mode == Mode::Notif
            && let Some(n) = cx.v.notifs.first().filter(|n| !cx.v.veil && !n.lasts())
            && width(ui.painter(), &n.title, semi(13.0))
                + width(ui.painter(), &n.body, regular(13.0))
                > r.width() - 60.0
        {
            cx.peek.tip = Some(Whole::under(format!("{}\n{}", n.title, n.body), r))
        }
        if let Mode::Got(g) = &self.mode {
            cx.carry(ui, &resp, &g.files);
            // Tant qu'on le regarde, il reste.
            if resp.hovered() && self.got.1.is_some() {
                self.got.1 = Some(Instant::now())
            }
        }
        let lit = fade(
            ui.ctx(),
            id.with("lueur"),
            resp.hovered() && cx.open == Open::None,
            0.14,
        );
        if lit > 0.0 {
            let low = cx.low(Slot::Pill);
            gleam(
                ui.painter(),
                pos2(
                    r.center().x,
                    if low { r.top() + 2.5 } else { r.bottom() - 2.5 },
                ),
                26.0 + 14.0 * lit,
                if low { -16.0 } else { 16.0 },
                &cx.t,
                lit,
            )
        }
        if resp.clicked() {
            let on_act = resp.interact_pointer_pos().is_some_and(|pt| {
                self.act_hit.is_some_and(|q| q.contains(pt))
                    || self.got_pin.is_some_and(|q| q.contains(pt))
                    || self.got_thumb.is_some_and(|q| q.contains(pt))
                    || self.got_drop.is_some_and(|q| q.contains(pt))
            });
            // Hors du mot d'action, l'encoche s'ouvre : une annonce ne la retient pas.
            if !on_act
                && matches!(
                    self.mode,
                    Mode::Toast(..) | Mode::Twice(_) | Mode::Got(_) | Mode::Plan(_) | Mode::Key(_)
                )
            {
                self.dismiss(cx);
                cx.ask(Ask::Hub(hub::DAY));
            } else {
                match self.mode.clone() {
                    Mode::Notif => {
                        if let Some(c) = cx.v.notifs.first().and_then(|n| n.code.clone()) {
                            cx.s.act(Action::Secret(Hush::new(c)));
                            cx.s.toast("Code copié");
                        } else if let Some(m) = cx.v.notifs.first().and_then(|n| n.mail.clone()) {
                            crate::codes::open(cx.s, &m)
                        } else if cx.v.veil {
                            cx.ask(Ask::Hub(hub::NOTIFS))
                        } else if let Some(n) = cx.v.notifs.first() {
                            cx.ask(Ask::Reply(Box::new(n.clone()), false))
                        }
                        self.notif_at = None;
                    }
                    Mode::Toast(_, true) => {
                        cx.s.undo();
                    }
                    Mode::Done(_) => self.done = None,
                    Mode::Back(_) => {
                        let goal = self.trip.say().map(|s| s.goal.clone());
                        self.trip.done();
                        match goal {
                            Some(away::Goal::Agent(id)) => self.seen.go(&id, cx),
                            Some(away::Goal::Agents) => cx.go(Open::Agents),
                            Some(away::Goal::Notifs) => cx.ask(Ask::Hub(hub::NOTIFS)),
                            _ => cx.ask(Ask::Hub(hub::DAY)),
                        }
                    }
                    Mode::Twice(x) => {
                        self.paired = cx.v.twice.as_ref().map(|t| t.1);
                        match *x {
                            Twice::Sum { copy, .. } => {
                                cx.s.act(Action::Copy(copy));
                                cx.s.toast("Résultat copié")
                            }
                            Twice::Text(s) => {
                                let s = s.trim_end().replace("\r\n", "\n");
                                let had = {
                                    let mut d = cx.s.get();
                                    let v = d.store.notes.as_deref().unwrap_or_default();
                                    let had = v.iter().any(|n| n.trim_end() == s);
                                    d.store.jot(&s);
                                    had
                                };
                                if had {
                                    cx.s.toast("Déjà dans tes notes")
                                } else {
                                    cx.s.offer("Gardé dans tes notes", Back::Noted(s));
                                    cx.s.save_soon()
                                }
                            }
                            Twice::Link(..) => {}
                        }
                    }
                    Mode::Got(g) if g.busy => {}
                    Mode::Got(g) => {
                        let drop_hit = resp
                            .interact_pointer_pos()
                            .is_some_and(|pt| self.got_drop.is_some_and(|q| q.contains(pt)));
                        if drop_hit {
                            self.got.1 = None;
                            cx.s.update(|d| {
                                d.got = None;
                                true
                            });
                        } else {
                            let pin_hit = resp.interact_pointer_pos().is_some_and(|pt| {
                                self.got_pin.is_some_and(|q| q.contains(pt))
                                    || self.got_thumb.is_some_and(|q| q.contains(pt))
                            });
                            let pin_now = g.pin && g.act == grab::Do::Edit;
                            if pin_hit && let Some(f) = g.image() {
                                self.got.1 = None;
                                if pin_now {
                                    crate::shelf::put(cx.s, &mut cx.s.get(), g.files.clone(), None);
                                    cx.go(Open::Shelf)
                                } else {
                                    if let Some(q) = self.got_pin.or(self.got_thumb) {
                                        crate::pin::pin_here(
                                            cx.s,
                                            q,
                                            crate::config::UI_SCALE,
                                            cx.screen,
                                        );
                                    }
                                    cx.s.act(Action::Pin(f.clone()));
                                }
                            } else if pin_now && let Some(f) = g.image() {
                                self.got.1 = None;
                                if let Some(q) = self.got_pin.or(self.got_thumb) {
                                    crate::pin::pin_here(
                                        cx.s,
                                        q,
                                        crate::config::UI_SCALE,
                                        cx.screen,
                                    );
                                }
                                cx.s.act(Action::Pin(f.clone()));
                            } else {
                                match (g.act, g.files.first()) {
                                    (grab::Do::Extract, _) => grab::extract(cx.s, &g),
                                    // La réserve montre l'image avec ce qu'on peut en faire : flouter, alléger, copier le texte.
                                    (grab::Do::Edit, _) => {
                                        self.got.1 = None;
                                        crate::shelf::put(
                                            cx.s,
                                            &mut cx.s.get(),
                                            g.files.clone(),
                                            None,
                                        );
                                        cx.go(Open::Shelf)
                                    }
                                    (grab::Do::Show, _) if g.files.len() > 1 => {
                                        self.got.1 = None;
                                        cx.s.act(Action::CopyFiles(g.files.clone()));
                                    }
                                    (a, Some(f)) => {
                                        self.got.1 = None;
                                        cx.s.act(if a == grab::Do::Open {
                                            Action::Open(f.clone())
                                        } else {
                                            Action::Reveal(f.clone())
                                        })
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    Mode::Plan(_) => {
                        if let Some((m, at)) = cx.v.plan.clone() {
                            self.dated = Some(at);
                            match m {
                                crate::meant::Meant::Agenda(p) => {
                                    cx.apply(crate::query::Intent::Event {
                                        title: p.title,
                                        at: p.at,
                                        end: p.end,
                                    })
                                }
                                other => {
                                    if let Some(rgb) = other.rgb() {
                                        cx.s.act(Action::Copy(rgb.to_owned()));
                                        cx.s.toast("RGB copié");
                                    } else if let Some(u) = other.url() {
                                        cx.s.act(Action::Url(u))
                                    }
                                }
                            }
                        }
                    }
                    Mode::Agent(n) => {
                        self.news.1 = None;
                        self.seen.go(&n.from, cx)
                    }
                    Mode::Key(_) => crate::vault::accept(cx.s),
                    _ => match self.cell {
                        Some(Cell::Agent) => match self.seen.say(cx.v).and_then(|s| s.one) {
                            Some(id) => self.seen.go(&id, cx),
                            None => cx.go(Open::Agents),
                        },
                        Some(Cell::Soon) if cx.v.join_soon(cx.clock).is_some() => {
                            if let Some((_, url)) = cx.v.join_soon(cx.clock) {
                                cx.s.act(Action::Url(url.to_owned()))
                            }
                        }
                        Some(Cell::Media) => cx.go(Open::Music),
                        Some(Cell::Phone) => cx.go(Open::Phone),
                        Some(Cell::Alert) => cx.ask(Ask::Hub(hub::CONTROLS)),
                        Some(Cell::Timer) => cx.ask(Ask::Hub(hub::DAY)),
                        Some(Cell::Mic) => {
                            // Rien d'anticipé : « Micro coupé » ne s'écrit qu'une fois le micro vraiment coupé.
                            cx.s.act(Action::MicMute)
                        }
                        Some(Cell::Controls | Cell::Live) => cx.ask(Ask::Hub(hub::CONTROLS)),
                        _ => cx.ask(Ask::Hub(hub::DAY)),
                    },
                }
            }
        }
        // Gestes : molette pour le volume, glissement latéral pour changer de titre, clic du milieu pour la pause.
        if resp.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta());
            if d.y != 0.0 && d.x.abs() < d.y.abs() {
                let v = felt(cx.v.st.vol, cx.v.st.vol + d.y / 900.0);
                cx.volume(ui, v);
            }
            if cx.v.media.is_some() && d.x.abs() > d.y.abs() {
                self.swipe += d.x;
                if self.swipe.abs() > 70.0 {
                    let (back, on) = cx.v.skips();
                    let (can, what) = if self.swipe < 0.0 {
                        (on, "Next")
                    } else {
                        (back, "Previous")
                    };
                    if can {
                        cx.s.act(Action::Media(what))
                    }
                    self.swipe = 0.0
                }
            } else if d.x == 0.0 {
                self.swipe *= 0.9
            }
        }
        // Sur une annonce, il la range ; la musique, elle, ne se touche que quand rien ne la couvre.
        if resp.middle_clicked() {
            if self.mode != Mode::Time {
                self.dismiss(cx)
            } else if cx.v.media.is_some() {
                cx.s.act(Action::Media("PlayPause"))
            }
        }
        if resp.secondary_clicked() {
            cx.ask(Ask::BarMenu(Slot::Pill))
        }
    }
}
impl Pill {
    /// Range ce qui se montre, sans y répondre. Une notification reste dans sa liste.
    fn dismiss(&mut self, cx: &Look) {
        match &self.mode {
            Mode::Time => {}
            Mode::Notif => self.notif_at = None,
            Mode::Agent(_) => self.news.1 = None,
            Mode::Toast(..) => cx.s.get().toast = None,
            Mode::Back(_) => self.trip.done(),
            Mode::Twice(_) => self.paired = cx.v.twice.as_ref().map(|t| t.1),
            Mode::Got(_) => self.got.1 = None,
            Mode::Plan(_) => self.dated = cx.v.plan.as_ref().map(|p| p.1),
            Mode::Key(_) => cx.s.get().caught = None,
            Mode::Done(_) => self.done = None,
            Mode::Volume => self.vol_at = None,
            Mode::Light => self.light_at = None,
            Mode::Flash(..) => self.flash = None,
            Mode::Headset(..) => self.dev_at = None,
        }
        self.over = None
    }
    fn show(&mut self, ui: &mut Ui, r: Rect, reach: (Rect, Option<Pos2>), m: &Mode, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let y = r.center().y;
        let lead = pos2(r.left() + 20.0, y);
        let ico = |g: &str, c: Color32| {
            text(&p, lead, Align2::CENTER_CENTER, g, icon_fill(18.0), c);
        };
        let tx = r.left() + 38.0;
        let room = r.right() - 16.0 - tx;
        match m {
            Mode::Time => self.draw_cells(ui, r, reach, cx),
            Mode::Notif => {
                let Some(n) = cx.v.notifs.first() else { return };
                if !cx.v.veil {
                    cx.s.unbubble(false, |m| m.at == n.at && m.title == n.title)
                }
                if let Some(c) = &n.code {
                    let left = 1.0
                        - self
                            .notif_at
                            .map_or(1.0, |t| t.elapsed().as_secs_f32() / 30.0);
                    ring(&p, lead, 8.0, left, 2.5, t.fill, t.raised);
                    text(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        if cx.v.veil { piece::HIDDEN } else { c },
                        display(15.0),
                        t.text,
                    );
                    text(
                        &p,
                        pos2(r.right() - 16.0, y),
                        Align2::RIGHT_CENTER,
                        "Cliquer pour copier",
                        regular(12.0),
                        t.dim,
                    );
                } else if cx.v.veil {
                    ico(ic::EYE_SLASH, t.accent);
                    text_clip(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        "Notification, masquée au partage",
                        semi(13.0),
                        t.text,
                        room,
                    );
                } else if n.mail.is_some() {
                    ico(ic::KEY, t.accent);
                    let b = text(
                        &p,
                        pos2(r.right() - 16.0, y),
                        Align2::RIGHT_CENTER,
                        READ_IT,
                        semi(13.0),
                        t.accent,
                    );
                    let a = text(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        IN_MAIL,
                        semi(13.0),
                        t.text,
                    );
                    text_clip(
                        &p,
                        pos2(a.right() + 8.0, y),
                        Align2::LEFT_CENTER,
                        &n.title,
                        regular(13.0),
                        t.dim,
                        b.left() - 24.0 - a.right(),
                    );
                } else {
                    ico(ic::BELL, t.accent);
                    let w = text_clip(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        &n.title,
                        semi(13.0),
                        t.text,
                        room,
                    );
                    if room - w.width() > 40.0 {
                        text_clip(
                            &p,
                            pos2(w.right() + 8.0, y),
                            Align2::LEFT_CENTER,
                            &n.body,
                            regular(13.0),
                            t.dim,
                            room - w.width() - 8.0,
                        );
                    }
                }
            }
            Mode::Toast(s, true) => {
                ico(ic::CHECK, t.accent);
                let u = text(
                    &p,
                    pos2(r.right() - 16.0, y),
                    Align2::RIGHT_CENTER,
                    UNDO,
                    semi(13.0),
                    t.accent,
                );
                self.act_hit = Some(aim(u));
                text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    s,
                    semi(13.0),
                    t.text,
                    room - u.width() - 16.0,
                );
            }
            Mode::Plan(x) => {
                if let crate::meant::Meant::Color { hex, .. } = &**x
                    && let Some(c) = swatch(hex)
                {
                    let at = pos2(r.left() + 22.0, y);
                    p.circle_filled(at, 9.0, t.line);
                    p.circle_filled(at, 8.0, c);
                } else {
                    ico(x.glyph(), t.accent);
                }
                let (title, detail) = x.face(cx.clock);
                let b = text(
                    &p,
                    pos2(r.right() - 16.0, y),
                    Align2::RIGHT_CENTER,
                    x.act(),
                    semi(13.0),
                    t.accent,
                );
                self.act_hit = Some(aim(b));
                let at = width(&p, &detail, regular(12.0));
                let shown = if cx.v.veil {
                    piece::HIDDEN
                } else {
                    title.as_str()
                };
                let a = text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    shown,
                    semi(13.0),
                    t.text,
                    b.left() - 24.0 - tx - at,
                );
                if !detail.is_empty() {
                    text(
                        &p,
                        pos2(a.right() + 8.0, y),
                        Align2::LEFT_CENTER,
                        &detail,
                        regular(12.0),
                        t.dim,
                    );
                }
            }
            Mode::Twice(x) => {
                let (g, act) = match &**x {
                    Twice::Sum { .. } => (ic::CALCULATOR, COPY_IT),
                    _ => (ic::FILE_TEXT, JOT),
                };
                ico(g, t.accent);
                let at = pos2(r.right() - 16.0, y);
                let b = text(&p, at, Align2::RIGHT_CENTER, act, semi(13.0), t.accent);
                self.act_hit = Some(aim(b));
                let (at, room) = (pos2(tx, y), b.left() - 16.0 - tx);
                let c = Align2::LEFT_CENTER;
                match &**x {
                    _ if cx.v.veil => {
                        text(&p, at, c, piece::HIDDEN, semi(13.0), t.text);
                    }
                    Twice::Sum { ask, say, .. } => {
                        // La réponse se lit toujours en entier ; la question se coupe.
                        let ask = format!("{ask} =");
                        let left = room - width(&p, say, semi(13.0)) - 8.0;
                        let a = text_clip(&p, at, c, &ask, regular(13.0), t.dim, left);
                        text(&p, pos2(a.right() + 8.0, y), c, say, semi(13.0), t.text);
                    }
                    Twice::Text(s) | Twice::Link(s, _) => {
                        text_clip(&p, at, c, &line(s), semi(13.0), t.text, room);
                    }
                }
            }
            Mode::Got(g) => {
                let thumb = (!cx.v.veil)
                    .then(|| g.image())
                    .flatten()
                    .and_then(|f| cx.img.get(&format!("file:{}", f.to_string_lossy()), 64));
                if let Some(img) = thumb {
                    let q = Rect::from_center_size(lead, vec2(22.0, 22.0));
                    cover(&p, q, R_CTRL, &img, ui.opacity());
                    self.got_thumb = Some(q.expand(4.0));
                } else {
                    ico(
                        match &g.files[..] {
                            _ if cx.v.veil => ic::DOWNLOAD_SIMPLE,
                            [f] => kind_icon(f, g.dir),
                            _ => ic::DOWNLOAD_SIMPLE,
                        },
                        t.accent,
                    );
                }
                let b = text(
                    &p,
                    pos2(r.right() - 16.0, y),
                    Align2::RIGHT_CENTER,
                    todo(g),
                    semi(13.0),
                    if g.busy { t.dim } else { t.accent },
                );
                if !g.busy {
                    self.act_hit = Some(aim(b));
                }
                let mut right_edge = b.left();
                if !cx.v.veil && !g.busy && g.image().is_some() {
                    let chip = side(g);
                    let pw = width(&p, chip, semi(12.0)) + 16.0;
                    let pin_r =
                        Rect::from_min_size(pos2(b.left() - 12.0 - pw, y - 12.0), vec2(pw, 24.0));
                    let over = ui
                        .input(|i| i.pointer.hover_pos())
                        .is_some_and(|m| pin_r.contains(m));
                    let h = fade(ui.ctx(), ui.scope_id().with("got-pin"), over, 0.12);
                    rr(&p, pin_r, FULL, t.surface.lerp_to_gamma(t.raised, h));
                    text(
                        &p,
                        pin_r.center(),
                        Align2::CENTER_CENTER,
                        chip,
                        semi(12.0),
                        t.text.lerp_to_gamma(t.accent, h),
                    );
                    self.got_pin = Some(pin_r);
                    right_edge = pin_r.left();
                }
                if !g.busy {
                    let drop_r =
                        Rect::from_center_size(pos2(right_edge - 20.0, y), vec2(32.0, 32.0));
                    let over = ui
                        .input(|i| i.pointer.hover_pos())
                        .is_some_and(|m| drop_r.contains(m));
                    let h = fade(ui.ctx(), ui.scope_id().with("got-drop"), over, 0.12);
                    text(
                        &p,
                        drop_r.center(),
                        Align2::CENTER_CENTER,
                        "×",
                        semi(13.0),
                        t.dim.lerp_to_gamma(t.text, h),
                    );
                    self.got_drop = Some(drop_r);
                    right_edge = drop_r.left();
                }
                let name = if cx.v.veil {
                    if g.files.len() > 1 {
                        format!("{} fichiers sont prêts", g.files.len())
                    } else {
                        "Un fichier est prêt".to_owned()
                    }
                } else {
                    g.name()
                };
                let room = right_edge - 16.0 - tx;
                text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    &name,
                    semi(13.0),
                    t.text,
                    room,
                );
            }
            Mode::Toast(s, _) | Mode::Back(s) => {
                ico(
                    if matches!(m, Mode::Back(_)) {
                        ic::BELL
                    } else {
                        ic::INFO
                    },
                    t.accent,
                );
                text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    s,
                    semi(13.0),
                    t.text,
                    room,
                );
            }
            Mode::Flash(g, s) => {
                ico(g, t.accent);
                text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    s,
                    semi(13.0),
                    t.text,
                    room,
                );
            }
            Mode::Volume | Mode::Light => {
                let light = *m == Mode::Light;
                let (v, mute) = if light {
                    (cx.v.st.brightness.unwrap_or(0.0), false)
                } else {
                    (cx.v.st.vol, cx.v.st.muted)
                };
                ico(if light { ic::SUN } else { vol_icon(v, mute) }, t.accent);
                let bar = Rect::from_min_max(pos2(tx, y - 3.0), pos2(r.right() - 46.0, y + 3.0));
                rr(&p, bar, FULL, t.raised);
                let (v2, shown) = levels(ui.ctx(), light, v, mute);
                rr(
                    &p,
                    bar.with_max_x(lerp(bar.left()..=bar.right(), v2.min(1.0))),
                    FULL,
                    t.fill,
                );
                text(
                    &p,
                    pos2(r.right() - 16.0, y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}", shown * 100.0),
                    semi(12.0),
                    t.text,
                );
            }
            Mode::Headset(n, b) => {
                ico(ic::HEADPHONES, t.accent);
                text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    n,
                    semi(13.0),
                    t.text,
                    room - 50.0,
                );
                text(
                    &p,
                    pos2(r.right() - 16.0, y),
                    Align2::RIGHT_CENTER,
                    b.map_or("connecté".into(), |b| format!("{b} %")),
                    semi(12.0),
                    t.accent,
                );
            }
            Mode::Agent(n) => {
                let (g, c) = agents::glyph(n, &t);
                ico(g, c);
                // La touche s'apprend là où elle sert.
                let mut room = room;
                if key_room(&p, cx) > 0.0 {
                    let at = pos2(r.right() - 16.0, y);
                    let k = &cx.v.go_key;
                    text(&p, at, Align2::RIGHT_CENTER, k, regular(12.0), t.dim);
                    room -= key_room(&p, cx)
                }
                let w = text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    &n.title,
                    semi(13.0),
                    t.text,
                    room,
                );
                if room - w.width() > 40.0 {
                    text_clip(
                        &p,
                        pos2(w.right() + 8.0, y),
                        Align2::LEFT_CENTER,
                        &n.body,
                        regular(13.0),
                        t.dim,
                        room - w.width() - 8.0,
                    );
                }
            }
            Mode::Key(s) => {
                ico(ic::KEY, t.accent);
                let b = text(
                    &p,
                    pos2(r.right() - 16.0, y),
                    Align2::RIGHT_CENTER,
                    KEEP,
                    semi(12.0),
                    t.accent,
                );
                self.act_hit = Some(aim(b));
                text_clip(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    s,
                    semi(13.0),
                    t.text,
                    b.left() - tx - 12.0,
                );
            }
            Mode::Done(f) => {
                ico(ic::BELL, t.accent);
                text(
                    &p,
                    pos2(tx, y),
                    Align2::LEFT_CENTER,
                    if *f {
                        "Session terminée, bravo !"
                    } else {
                        "Minuteur terminé"
                    },
                    semi(13.0),
                    t.text,
                );
            }
        }
    }
    fn draw_cells(&mut self, ui: &mut Ui, r: Rect, (hit, ptr): (Rect, Option<Pos2>), cx: &mut Cx) {
        let now = cx.clock;
        let t = cx.t;
        let p = ui.painter().clone();
        let y = r.center().y;
        let cells = cells(&p, cx, &self.seen);
        let mouse = ptr.filter(|m| hit.contains(*m));
        self.cell = None;
        let mut x = r.center().x - cells.iter().map(|c| c.1).sum::<f32>() / 2.0;
        // Un compartiment arrive ou s'en va : les autres glissent jusqu'à leur nouvelle place, l'heure comprise.
        let was = std::mem::replace(&mut self.here, cells.iter().map(|c| c.0).collect());
        let base = ui.opacity();
        for (n, (c, w)) in cells.into_iter().enumerate() {
            let (at, seen) = (
                ui.scope_id().with(("place", c)),
                ui.scope_id().with(("là", c)),
            );
            let new = !was.contains(&c);
            let left = glide_px(ui.ctx(), at, x - r.center().x, if new { 0.0 } else { 0.24 });
            if new {
                glide(ui.ctx(), seen, if was.is_empty() { 1.0 } else { 0.0 }, 0.0);
            }
            ui.set_opacity(base * fade(ui.ctx(), seen, true, 0.24));
            let p = ui.painter().clone();
            let q = Rect::from_min_size(pos2(r.center().x + left, r.top()), vec2(w, r.height()));
            x += w;
            let over = mouse.is_some_and(|m| q.x_range().contains(m.x));
            if over {
                self.cell = Some(c)
            }
            let h = fade(ui.ctx(), ui.scope_id().with(("case", c)), over, 0.12);
            rr(&p, q.shrink(4.0), FULL, t.raised.gamma_multiply(h * 0.7));
            if n > 0 {
                sep(&p, q.left(), y, &t)
            }
            let lead = pos2(q.left() + 21.0, y);
            let (tx, right) = (q.left() + 38.0, q.right() - 16.0);
            match c {
                Cell::Quiet => {
                    // Encoche vivante au repos : discrète, aucune surcharge permanente.
                    rr(
                        &p,
                        Rect::from_center_size(q.center(), vec2(24.0 + 8.0 * h, 4.0)),
                        FULL,
                        t.dim.gamma_multiply(0.55).lerp_to_gamma(t.accent, h),
                    );
                }
                Cell::Clock => {
                    // Le panneau s'ouvre : c'est `draw_hinge` qui porte l'heure, d'ici jusqu'à son coin.
                    let gone = cx.hub && self.idle();
                    let a = text(
                        &p,
                        pos2(right, y),
                        Align2::RIGHT_CENTER,
                        now.format("%H:%M"),
                        semi(13.0),
                        if gone { Color32::TRANSPARENT } else { t.text },
                    );
                    if !gone {
                        self.hinge = vec2(
                            a.center().x - r.center().x,
                            if cx.low(Slot::Pill) {
                                r.bottom() - y
                            } else {
                                y - r.top()
                            },
                        )
                    }
                    // Serrée, l'encoche ne garde que l'heure.
                    if w > HOUR {
                        text(
                            &p,
                            pos2(a.left() - 8.0, y),
                            Align2::RIGHT_CENTER,
                            date_label(now),
                            regular(13.0),
                            t.dim,
                        );
                    }
                }
                Cell::Timer => {
                    let Some(tm) = &cx.v.timer else { continue };
                    let left = (tm.end - now).num_milliseconds() as f32 / 1000.0;
                    ring(
                        &p,
                        lead,
                        8.0,
                        left / tm.total.max(1) as f32,
                        2.5,
                        t.fill,
                        t.raised,
                    );
                    text(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        left_text(tm, now),
                        semi(13.0),
                        t.text,
                    );
                }
                Cell::Controls => {
                    let muted = cx.v.st.muted;
                    for (x, g, warn) in [
                        (-13.0, cx.v.net().0, false),
                        (13.0, vol_icon(cx.v.st.vol, muted), muted),
                    ] {
                        text(
                            &p,
                            pos2(q.center().x + x, y),
                            Align2::CENTER_CENTER,
                            g,
                            icon(18.0),
                            if warn {
                                t.warn
                            } else {
                                t.dim.lerp_to_gamma(t.text, 0.6 + 0.4 * h)
                            },
                        );
                    }
                }
                Cell::Live => {
                    let Some((g, _)) = cx.v.live() else { continue };
                    let s = live_words(cx.v).unwrap_or_default();
                    text(&p, lead, Align2::CENTER_CENTER, g, icon_fill(18.0), t.warn);
                    text_clip(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        &s,
                        semi(13.0),
                        t.text,
                        right - tx + 1.0,
                    );
                }
                Cell::Mic => {
                    let Some((s, off)) = cx.v.mic() else { continue };
                    let (g, hue) = if off {
                        (ic::MICROPHONE_SLASH, t.dim)
                    } else {
                        (ic::MICROPHONE, t.warn)
                    };
                    text(&p, lead, Align2::CENTER_CENTER, g, icon_fill(18.0), hue);
                    // Sous la souris, le verbe : on sait ce que fera le clic avant de cliquer.
                    for (s, k, c) in [
                        (s.as_str(), 1.0 - h, if off { t.dim } else { t.text }),
                        (mic_verb(off), h, t.accent),
                    ] {
                        if k > 0.01 {
                            text_clip(
                                &p,
                                pos2(tx, y),
                                Align2::LEFT_CENTER,
                                s,
                                semi(13.0),
                                c.gamma_multiply(k),
                                right - tx + 1.0,
                            );
                        }
                    }
                }
                Cell::Agent => {
                    let Some(s) = self.seen.say(cx.v) else {
                        continue;
                    };
                    agents::pulse(&p, lead, s.phase, &t);
                    text(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        &s.words,
                        semi(13.0),
                        t.text,
                    );
                }
                Cell::Phone => {
                    let Some((who, part)) = cx.v.share.live() else {
                        continue;
                    };
                    text(
                        &p,
                        lead,
                        Align2::CENTER_CENTER,
                        ic::DEVICE_MOBILE,
                        icon_fill(18.0),
                        t.accent,
                    );
                    let end = match part {
                        Some(k) => {
                            let k = format!("{:.0} %", k * 100.0);
                            let at = pos2(right, y);
                            text(&p, at, Align2::RIGHT_CENTER, k, regular(13.0), t.dim);
                            right - width(&p, "100 %", regular(13.0)) - 8.0
                        }
                        None => right,
                    };
                    text_clip(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        who,
                        semi(13.0),
                        t.text,
                        end - tx + 1.0,
                    );
                }
                Cell::Alert => {
                    let Some(a) = cx.v.alert else { continue };
                    text(
                        &p,
                        lead,
                        Align2::CENTER_CENTER,
                        if a.0 == DISK {
                            ic::HARD_DRIVE
                        } else {
                            ic::GAUGE
                        },
                        icon_fill(18.0),
                        t.warn,
                    );
                    text(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        alert_text(a),
                        semi(13.0),
                        t.text,
                    );
                }
                Cell::Soon => {
                    let Some((e, s)) = cx.v.soon(now) else {
                        continue;
                    };
                    let join = cx.v.join_soon(now).is_some();
                    text(
                        &p,
                        lead,
                        Align2::CENTER_CENTER,
                        ic::CALENDAR_BLANK,
                        icon_fill(18.0),
                        t.accent,
                    );
                    let when = soon_text(s);
                    let b = if join {
                        let go = text(
                            &p,
                            pos2(right, y),
                            Align2::RIGHT_CENTER,
                            "Rejoindre",
                            semi(13.0),
                            t.accent,
                        );
                        text(
                            &p,
                            pos2(go.left() - 8.0, y),
                            Align2::RIGHT_CENTER,
                            &when,
                            regular(13.0),
                            t.dim,
                        )
                    } else {
                        text(
                            &p,
                            pos2(right, y),
                            Align2::RIGHT_CENTER,
                            when,
                            regular(13.0),
                            t.dim,
                        )
                    };
                    text_clip(
                        &p,
                        pos2(tx, y),
                        Align2::LEFT_CENTER,
                        &e.title,
                        semi(13.0),
                        t.text,
                        b.left() - tx - 7.0,
                    );
                }
                Cell::Media => {
                    let (a, b) = cx.v.media_line();
                    let (art, valid_len, live) =
                        cx.v.media
                            .as_ref()
                            .map(|m| (m.art.clone(), m.valid_len(), cx.v.live))
                            .unwrap_or_default();
                    let pos = cx.v.media_at();
                    // Couleur tirée de la pochette.
                    let hue = cx.img.tint(&art).map_or(t.accent, |c| vivid(c, t.dark));
                    let lead = pos2(q.left() + 23.0, y);
                    let tx = q.left() + 42.0;
                    let badge = live && right - 30.0 - tx > 88.0;
                    // Trop petite pour deux couleurs, et elle s'arrête au filet : l'heure reste sur un fond neuf.
                    if let Some([h, _]) = cx.img.hues(&art) {
                        let h = vivid(h, t.dark);
                        glow(
                            &p,
                            lead + vec2(8.0, 0.0),
                            vec2(31.0, 28.0),
                            h,
                            (0.55 + 0.45 * cx.beat.glow) * soft(h, &t),
                        )
                    }
                    if let Some(x) = cx.img.get(&art, 256) {
                        cover(
                            &p,
                            Rect::from_center_size(lead, Vec2::splat(18.0)),
                            FULL,
                            &x,
                            1.0,
                        )
                    } else {
                        text(
                            &p,
                            lead,
                            Align2::CENTER_CENTER,
                            ic::MUSIC_NOTE,
                            icon_fill(12.0),
                            hue,
                        );
                    }
                    if let Some(len) = valid_len {
                        ring(
                            &p,
                            lead,
                            11.0,
                            (pos / len).clamp(0.0, 1.0) as f32,
                            2.0,
                            hue,
                            t.raised,
                        )
                    } else if live && !badge {
                        let dot = lead + vec2(8.0, -7.0);
                        p.circle_filled(dot, 4.5, t.surface);
                        p.circle_filled(dot, 3.0, LIVE);
                    }
                    // Un direct finit par son badge, qui dit aussi s'il se joue ; un morceau, par ses barres.
                    let end = if badge {
                        let on = cx.v.media.as_ref().is_some_and(|m| m.playing);
                        live_badge(&p, pos2(right, y), Align2::RIGHT_CENTER, &t, on).left()
                    } else {
                        cx.music_bars(&p, pos2(right - 9.0, y), 14.0, hue);
                        right - 18.0
                    };
                    let room = end - 12.0 - tx;
                    if room > 20.0 {
                        if let Some(n) = cx.v.next_line(0.0) {
                            p.ctx().request_repaint_after_secs(n)
                        }
                        let w = text_clip(
                            &p,
                            pos2(tx, y),
                            Align2::LEFT_CENTER,
                            &a,
                            semi(13.0),
                            t.text,
                            room + 1.0,
                        );
                        if !b.is_empty() && room - w.width() > 30.0 {
                            text_clip(
                                &p,
                                pos2(w.right() + 8.0, y),
                                Align2::LEFT_CENTER,
                                &b,
                                regular(13.0),
                                t.dim,
                                room - w.width() - 7.0,
                            );
                        }
                    }
                }
            }
        }
        ui.set_opacity(base);
    }
}
fn swatch(hex: &str) -> Option<Color32> {
    let h = hex.strip_prefix('#')?;
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}
/// Ce que fait le clic quand un lien de double authentification vient d'être copié.
const KEEP: &str = "Ajouter au coffre";
/// La place de la touche, à droite d'une annonce.
fn key_room(p: &Painter, cx: &Look) -> f32 {
    match cx.v.go_key.as_str() {
        "" => 0.0,
        k => width(p, k, regular(12.0)) + 16.0,
    }
}
/// Un texte copié, sur une ligne.
fn line(s: &str) -> String {
    s.split_whitespace()
        .take(12)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect()
}
/// Le mot d'action reste une cible d'au moins 32 px, sans prendre toute l'encoche.
fn aim(r: Rect) -> Rect {
    let pad = ((32.0 - r.height()) / 2.0).max(4.0);
    r.expand2(vec2(6.0, pad))
}
fn todo(g: &Got) -> &'static str {
    match g.act {
        _ if g.busy => "Extraction…",
        _ if g.pin && g.act == grab::Do::Edit => "Épingler",
        grab::Do::Extract => "Extraire",
        grab::Do::Open if g.dir => "Ouvrir le dossier",
        grab::Do::Open => "Ouvrir",
        grab::Do::Edit => "Retoucher",
        grab::Do::Show if g.files.len() > 1 => "Copier",
        grab::Do::Show => "Voir le dossier",
    }
}
/// Le geste secondaire, à côté de l'action principale.
fn side(g: &Got) -> &'static str {
    if g.pin && g.act == grab::Do::Edit {
        "Retoucher"
    } else {
        "Épingler"
    }
}
fn date_label(now: DateTime<Local>) -> String {
    format!("{} {}", day_short(now.weekday()), now.day())
}
fn soon_text(s: i64) -> String {
    if s > 60 {
        format!("dans {} min", s / 60)
    } else if s > -60 {
        "maintenant".into()
    } else {
        format!("depuis {} min", -s / 60)
    }
}
/// Ce qui reste d'un minuteur : à la seconde s'il va sonner, à la minute si l'on se concentre.
pub(super) fn left_text(t: &Timer, now: DateTime<Local>) -> String {
    let s = ((t.end - now).num_milliseconds().max(0) + 999) / 1000;
    if t.focus {
        format!("{} min", (s + 59) / 60)
    } else {
        hms(s)
    }
}
/// La place manque pour l'enregistrement en cours.
pub(super) const DISK: &str = "Disque";
fn alert_text(a: (&str, f32)) -> String {
    if a.0 == DISK {
        return match a.1 as u64 {
            0 => "Disque presque plein".into(),
            n => format!("Reste {n} Go"),
        };
    }
    format!(
        "{} {:.0} {}",
        a.0,
        a.1,
        if a.0 == "Mémoire" { "%" } else { "°C" }
    )
}
/// Trop de choses pour l'encoche : ce qui se retrouve ailleurs s'en va.
fn squeeze(v: &mut Vec<(Cell, f32)>, room: f32) {
    if v.iter().map(|c| c.1).sum::<f32>() > room {
        v.retain(|x| x.0 != Cell::Controls)
    }
}
/// L'heure sans sa date.
const HOUR: f32 = 72.0;
/// L'encoche ne dépasse jamais sa place : la date part d'abord, puis ce qui se retrouve dans la Journée ou les Contrôles.
/// Une alerte et une demande d'agent restent.
fn trim(v: &mut Vec<(Cell, f32)>, room: f32) {
    let over = |v: &[(Cell, f32)]| v.iter().map(|c| c.1).sum::<f32>() > room;
    if over(v)
        && let Some(c) = v.iter_mut().find(|c| c.0 == Cell::Clock)
    {
        c.1 = HOUR
    }
    for gone in [
        Cell::Soon,
        Cell::Media,
        Cell::Live,
        Cell::Phone,
        Cell::Mic,
        Cell::Timer,
        Cell::Clock,
    ] {
        if over(v) && v.len() > 1 {
            v.retain(|c| c.0 != gone)
        }
    }
}
/// Compartiments présents et leur largeur ; le plus long se serre pour que tout tienne.
/// Quand l'heure vit à droite, l'encoche centrale reste réservée aux activités vivantes et temporaires.
fn cells(p: &Painter, cx: &Look, seen: &agents::Seen) -> Vec<(Cell, f32)> {
    let now = cx.clock;
    let c = &cx.v.cfg;
    let mut v = vec![];
    if !c.clock_in_status() {
        let date = width(p, &date_label(now), regular(13.0)) + 8.0;
        v.push((Cell::Clock, date + width(p, "00:00", semi(13.0)) + 32.0));
    }
    if let Some(t) = &cx.v.timer {
        v.push((
            Cell::Timer,
            12.0 + 18.0
                + 8.0
                + width(
                    p,
                    &left_text(t, now).replace(|c: char| c.is_ascii_digit(), "0"),
                    semi(13.0),
                )
                + 16.0,
        ))
    }
    if let Some((e, s)) = cx.v.soon(now) {
        let when = width(p, &soon_text(s), regular(13.0));
        let w = if cx.v.join_soon(now).is_some() {
            when + 8.0 + width(p, "Rejoindre", semi(13.0))
        } else {
            when
        };
        v.push((
            Cell::Soon,
            12.0 + 18.0 + 8.0 + width(p, &e.title, semi(13.0)).min(110.0) + 8.0 + w + 16.0,
        ))
    }
    if let Some(a) = cx.v.alert {
        v.push((
            Cell::Alert,
            12.0 + 18.0 + 8.0 + width(p, &alert_text(a), semi(13.0)) + 16.0,
        ))
    }
    if let Some(s) = live_words(cx.v) {
        v.push((
            Cell::Live,
            if s.is_empty() {
                42.0
            } else {
                12.0 + 18.0 + 8.0 + width(p, &s, semi(13.0)).min(130.0) + 16.0
            },
        ))
    }
    if let Some((s, off)) = cx.v.mic() {
        let w = width(p, &s, semi(13.0)).max(width(p, mic_verb(off), semi(13.0)));
        v.push((Cell::Mic, 12.0 + 18.0 + 8.0 + w.min(150.0) + 16.0))
    }
    let agent = seen.say(cx.v);
    if let Some(s) = &agent {
        v.push((
            Cell::Agent,
            12.0 + 18.0 + 8.0 + width(p, &s.words, semi(13.0)) + 16.0,
        ))
    }
    // Un envoi en route, ou une demande qui attend.
    if let Some((who, part)) = cx.v.share.live() {
        v.push((
            Cell::Phone,
            12.0 + 18.0
                + 8.0
                + width(p, who, semi(13.0)).min(130.0)
                + part.map_or(0.0, |_| width(p, "100 %", regular(13.0)) + 8.0)
                + 16.0,
        ))
    }
    let playing = cx.v.media.as_ref().is_some_and(|m| m.playing);
    let all = cx.v.room.unwrap_or(f32::INFINITY);
    let wide = all.min(WIDE);
    squeeze(&mut v, if playing { wide - 78.0 } else { wide });
    if playing {
        let (a, b) = cx.v.media_line();
        let want = 12.0
            + 22.0
            + 8.0
            + width(p, &a, semi(13.0))
            + if b.is_empty() {
                0.0
            } else {
                width(p, &b, regular(13.0)) + 8.0
            }
            + 12.0
            + 18.0
            + 16.0;
        let room = wide - v.iter().map(|c| c.1).sum::<f32>();
        let at = if v.first().is_some_and(|x| x.0 == Cell::Clock) {
            1
        } else {
            0
        };
        // Trop serré pour un titre : la pochette et les barres suffisent.
        v.insert(
            at,
            (
                Cell::Media,
                if room < 190.0 { 78.0 } else { want.min(room) },
            ),
        );
    }
    trim(&mut v, wide);
    if v.is_empty() {
        v.push((Cell::Quiet, 72.0));
    }
    v
}

/// Hauteur des barres quand rien ne les mesure : un dessin immobile, qui se lit encore comme de la musique.
const POSED: crate::spectrum::Levels = [0.45, 0.8, 0.6, 0.95, 0.5];
/// Les barres telles qu'on les voit : elles montent d'un coup et retombent doucement, d'une mesure à l'autre.
pub(super) struct Beat {
    pub x: crate::spectrum::Levels,
    glow: f32,
    frame: u64,
    pub heard: bool,
}
impl Default for Beat {
    fn default() -> Self {
        Beat {
            x: POSED,
            glow: 0.5,
            frame: u64::MAX,
            heard: false,
        }
    }
}
impl Beat {
    /// Une image de plus. Les barres et la lueur peuvent se dessiner plusieurs fois : elles n'avancent qu'une.
    fn step(&mut self, ctx: &Context, cx: &Look) {
        let on = pace().kind != Motion::Off && cx.v.media.as_ref().is_some_and(|m| m.playing);
        self.heard |= on;
        if std::mem::replace(&mut self.frame, ctx.cumulative_frame_nr())
            == ctx.cumulative_frame_nr()
        {
            return;
        }
        let live = cx.s.meter.levels().filter(|_| on);
        let to = live.unwrap_or(POSED);
        // La lueur suit surtout les graves, plus lentement : elle respire, elle ne clignote pas.
        let glow = live.map_or(0.5, |l| {
            0.6 * l[0] + 0.4 * l.iter().sum::<f32>() / l.len() as f32
        });
        if pace().kind == Motion::Off {
            (self.x, self.glow) = (to, glow);
            return;
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let near = |x: &mut f32, to: f32, secs: f32| {
            *x += (to - *x) * (1.0 - (-dt / secs).exp());
            if (to - *x).abs() < 0.005 {
                *x = to
            }
            *x != to
        };
        let mut moves = false;
        for (x, to) in self.x.iter_mut().zip(to) {
            moves |= near(x, to, if to > *x { 0.03 } else { 0.14 })
        }
        let secs = if glow > self.glow { 0.10 } else { 0.35 };
        moves |= near(&mut self.glow, glow, secs);
        // Trente images par seconde tant que ça bouge. Dans le silence, c'est l'écoute qui réveillera la barre.
        if moves || live.is_some_and(|l| l.iter().any(|x| *x > 0.0)) {
            ctx.request_repaint_after_secs(0.033)
        }
    }
}
impl Cx<'_> {
    /// Barres de musique : ce qu'on entend, des graves aux aigus.
    pub fn music_bars(&mut self, p: &Painter, c: Pos2, h: f32, col: Color32) {
        self.beat.step(p.ctx(), &self.look);
        for (i, k) in self.beat.x.iter().enumerate() {
            rr(
                p,
                Rect::from_center_size(
                    pos2(c.x + (i as f32 - 2.0) * 4.0, c.y),
                    vec2(2.4, (h * k).clamp(3.0, h)),
                ),
                FULL,
                col,
            )
        }
    }
}
/// La force d'une lueur : assez pour se voir, pas au point de gêner la lecture des mots posés dessus, même les plus discrets.
pub(super) fn soft(h: Color32, t: &Theme) -> f32 {
    let on = |a: f32| t.bg.to_opaque().blend(h.gamma_multiply(a));
    let mut a = if t.dark { 0.42 } else { 0.32 };
    while a > 0.02 && (ratio(t.text, on(a)) < 5.0 || ratio(t.dim, on(a)) < 3.4) {
        a -= 0.02
    }
    a
}
/// Une tache de lumière sans bord : pleine au centre, éteinte au contour.
pub(super) fn glow(p: &Painter, c: Pos2, half: Vec2, col: Color32, a: f32) {
    const SIDES: u32 = 40;
    const RINGS: u32 = 6;
    let mut m = Mesh::default();
    m.colored_vertex(c, col.gamma_multiply(a));
    for r in 1..=RINGS {
        let d = r as f32 / RINGS as f32;
        for s in 0..SIDES {
            m.colored_vertex(
                c + Vec2::angled(s as f32 / SIDES as f32 * std::f32::consts::TAU) * half * d,
                col.gamma_multiply(a * (1.0 - d * d).powi(2)),
            );
            let (i, j) = (
                1 + (r - 1) * SIDES + s,
                1 + (r - 1) * SIDES + (s + 1) % SIDES,
            );
            if r == 1 {
                m.add_triangle(0, i, j)
            } else {
                m.add_triangle(i - SIDES, i, j);
                m.add_triangle(i - SIDES, j, j - SIDES)
            }
        }
    }
    p.add(m);
}
/// Assez clair sur fond sombre, assez foncé sur fond clair.
pub(super) fn vivid(c: Color32, dark: bool) -> Color32 {
    // D'abord monter la lumière sans perdre la teinte.
    let c = if dark {
        let k = 255.0 / c.r().max(c.g()).max(c.b()).max(1) as f32;
        Color32::from_rgb(
            (c.r() as f32 * k) as u8,
            (c.g() as f32 * k) as u8,
            (c.b() as f32 * k) as u8,
        )
    } else {
        c
    };
    let y = 0.3 * c.r() as f32 + 0.59 * c.g() as f32 + 0.11 * c.b() as f32;
    if dark && y < 150.0 {
        c.lerp_to_gamma(Color32::WHITE, (150.0 - y) / (255.0 - y))
    } else if !dark && y > 110.0 {
        c.lerp_to_gamma(Color32::BLACK, (y - 110.0) / y)
    } else {
        c
    }
}

#[cfg(test)]
mod serre {
    use super::*;
    #[test]
    fn l_encoche_ne_deborde_pas() {
        let all = [
            (Cell::Clock, 120.0),
            (Cell::Agent, 170.0),
            (Cell::Controls, 72.0),
        ];
        let what = |room| {
            let mut v = all.to_vec();
            squeeze(&mut v, room);
            assert!(v.iter().map(|c| c.1).sum::<f32>() <= room);
            v
        };
        assert_eq!(what(370.0).len(), 3, "tout tient : rien ne bouge");
        assert_eq!(what(300.0).len(), 2, "l'agent passe avant réseau et son");
        let all = [
            (Cell::Clock, 121.0),
            (Cell::Media, 78.0),
            (Cell::Timer, 105.0),
            (Cell::Soon, 180.0),
            (Cell::Agent, 170.0),
        ];
        for room in 170..700 {
            let mut v = all.to_vec();
            trim(&mut v, room as f32);
            assert!(v.iter().map(|c| c.1).sum::<f32>() <= room as f32, "{room}");
            assert!(v.iter().any(|c| c.0 == Cell::Agent), "{room}");
        }
        // Décompte + « Rejoindre » à côté de l'heure et de la musique : ça dépasse 440, « Rejoindre » resterait rogné.
        let mut wide = vec![
            (Cell::Clock, 121.0),
            (Cell::Media, 78.0),
            (Cell::Soon, 312.0),
        ];
        assert!(wide.iter().map(|c| c.1).sum::<f32>() > WIDE);
        trim(&mut wide, WIDE);
        assert!(
            wide.iter().map(|c| c.1).sum::<f32>() <= WIDE,
            "« Rejoindre » tient dans l'encoche"
        );
    }
}

#[cfg(test)]
mod passage {
    use super::*;

    fn run(p: &mut Pill, secs: f32) {
        for _ in 0..(secs * 360.0).round() as usize {
            p.mix.rest(1.0 / 360.0, 4.7 / SWAP, 1.0, 5.0, 100.0);
        }
    }
    /// Opacité à laquelle un contenu est dessiné.
    fn seen(p: &Pill, m: &Mode) -> f32 {
        let [(gone, _), (e, _)] = p.looks();
        if p.mode == *m {
            e
        } else if p.prev.as_ref() == Some(m) {
            gone
        } else {
            0.0
        }
    }
    #[test]
    fn au_repos_lancien_contenu_sefface_sans_disparaitre_dun_coup() {
        let mut p = Pill::default();
        p.turn(Mode::Volume);
        let left = seen(&p, &Mode::Time);
        assert!(left > 0.99, "ancien contenu à {left}");
    }
    #[test]
    fn interrompu_pendant_la_sortie_rien_ne_saute() {
        let mut p = Pill::default();
        p.turn(Mode::Volume);
        run(&mut p, 0.03);
        let before = seen(&p, &Mode::Time);
        p.turn(Mode::Light);
        let after = seen(&p, &Mode::Time);
        assert!((before - after).abs() < 0.01, "{before} puis {after}");
    }
    /// Décalage vertical d'un contenu.
    fn at(p: &Pill, m: &Mode) -> f32 {
        let [(_, up), (_, down)] = p.looks();
        if p.mode == *m { down } else { up }
    }
    #[test]
    fn interrompu_pendant_lentree_rien_ne_change_de_place() {
        let mut p = Pill::default();
        p.turn(Mode::Volume);
        run(&mut p, 0.1);
        let before = at(&p, &Mode::Volume);
        p.turn(Mode::Light);
        let after = at(&p, &Mode::Volume);
        assert!((before - after).abs() < 0.5, "{before} px puis {after} px");
    }
    #[test]
    fn son_coupe_la_jauge_se_vide_et_le_chiffre_reste() {
        let ctx = Context::default();
        let mut time = 0.0;
        let mut draw = |mute: bool| {
            time += 1.0 / 60.0;
            let mut got = (0.0, 0.0);
            let input = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| got = levels(ui.ctx(), false, 0.6, mute));
            out.textures_delta.clear();
            got
        };
        draw(false);
        for _ in 0..60 {
            let (_, number) = draw(true);
            assert!((number - 0.6).abs() < 0.005, "son coupé : {number}");
        }
        assert_eq!(draw(true).0, 0.0);
        for _ in 0..60 {
            let (_, number) = draw(false);
            assert!((number - 0.6).abs() < 0.005, "son rétabli : {number}");
        }
        assert!((draw(false).0 - 0.6).abs() < 0.005);
    }
    #[test]
    fn le_passage_cesse_de_redessiner_en_trois_dixiemes() {
        let mut p = Pill::default();
        p.turn(Mode::Volume);
        let mut n = 0;
        while !p.mix.done() && n < 1000 {
            run(&mut p, 1.0 / 360.0);
            n += 1;
        }
        println!("images à 360 Hz : {n}");
        assert!(n <= 111, "{n} images");
    }
}
