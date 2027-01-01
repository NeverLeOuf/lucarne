//! État partagé entre les services (threads) et l'interface.
pub use crate::config::*;
use crate::{index::Index, theme::Seed};
use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Instant,
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Todo {
    pub text: String,
    pub done: bool,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub title: String,
    pub at: DateTime<Local>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<DateTime<Local>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
    #[serde(skip)]
    pub hue: Option<u16>, // teinte de l'agenda en ligne d'où il vient ; rien : écrit dans Lucarne
    #[serde(skip)]
    pub feed: u64, // cet agenda
    #[serde(skip)]
    pub locked: bool, // cet agenda ne fait que se lire
    /// Où il est rangé sur le serveur, s'il peut y être modifié.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub href: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub series: bool, // une fois parmi d'autres
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guests: bool, // d'autres personnes y sont invitées
    /// Écrit ici, et pas encore arrivé dans l'agenda en ligne où il va.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<crate::agendas::Send>,
    /// Ouvert chez Google pour y être enregistré : cette copie s'efface quand il en revient.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub handed: bool,
    /// Lien de visio extrait de l'agenda, jamais affiché tel quel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
}
impl Event {
    /// Premier et dernier jour. Une fin à minuit pile ne déborde pas sur le lendemain.
    pub fn span(&self) -> (NaiveDate, NaiveDate) {
        let a = self.at.date_naive();
        (
            a,
            self.end
                .map_or(a, |e| (e - chrono::Duration::seconds(1)).date_naive())
                .max(a),
        )
    }
    pub fn on(&self, d: NaiveDate) -> bool {
        let (a, b) = self.span();
        a <= d && d <= b
    }
    /// Encore d'actualité : pas fini, ou commencé depuis moins de cinq minutes.
    pub fn ahead(&self, now: DateTime<Local>) -> bool {
        self.end.is_some_and(|e| e > now) || self.at > now - chrono::Duration::minutes(5)
    }
    /// Lien de visio prêt à rejoindre : de 5 min avant à 10 min après le début.
    pub fn join_now(&self, now: DateTime<Local>) -> Option<&str> {
        let url = self.join.as_deref().filter(|u| u.starts_with("https://"))?;
        let s = (self.at - now).num_seconds();
        (!self.all_day && (-600..=300).contains(&s)).then_some(url)
    }
    /// Heure de début, vue d'un jour donné.
    pub fn hour(&self, d: NaiveDate) -> String {
        if self.all_day {
            "journée".into()
        } else if self.at.date_naive() < d {
            "suite".into()
        } else {
            self.at.format("%H:%M").to_string()
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Timer {
    pub end: DateTime<Local>,
    pub total: u64,
    pub focus: bool,
}

/// Cours des monnaies, pour un euro. Lus seulement quand on convertit une somme.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Rates {
    pub day: String,
    pub per: HashMap<String, f64>,
    #[serde(skip)]
    pub rev: usize, // change à chaque réponse, bonne ou mauvaise
    #[serde(skip)]
    pub bad: bool,
    #[serde(skip)]
    pub asked: Option<Instant>,
}
impl Rates {
    pub fn convert(&self, n: f64, from: &str, to: &str) -> Option<f64> {
        let per = |c: &str| {
            if c == "EUR" {
                Some(1.0)
            } else {
                self.per.get(c).copied().filter(|v| *v > 0.0)
            }
        };
        Some(n / per(from)? * per(to)?)
    }
}

/// Données personnelles persistées (locales, jamais envoyées).
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Store {
    pub todos: Vec<Todo>,
    pub events: Vec<Event>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<crate::agendas::Gone>, // suppressions en route vers leur serveur
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<crate::agendas::Edit>, // changements en route, eux aussi
    pub stash: Vec<PathBuf>,
    pub timer: Option<Timer>,
    pub usage: HashMap<String, u32>,
    pub recent: Vec<(String, i64)>, // « app:… », « file:… », et quand ; le dernier devant
    #[serde(skip_serializing)]
    note: Option<String>, // avant la 0.26, une seule note : elle devient la première des suivantes
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<String>>, // les notes de la Journée, la plus récente devant
    pub did: Vec<String>, // les dernières actions lancées depuis la palette, la plus récente d'abord
    pub picks: HashMap<String, String>, // début de frappe -> dernier élément choisi
}
/// De quoi revenir sur ce qui vient d'être fait.
#[derive(Clone)]
pub enum Back {
    Todo(String),        // cochée
    Added(String),       // une tâche notée
    Note(usize, String), // une note supprimée, et sa place
    Noted(String),       // une note gardée
    Clips(Vec<ClipEntry>),
    Notifs(Vec<Notif>),
    Stash(Vec<PathBuf>),
    Agenda(crate::agendas::Back),
}
/// Le temps de changer d'avis. Rien ne part vers un serveur avant.
pub const REGRET: std::time::Duration = std::time::Duration::from_secs(7);
impl Data {
    /// La session se verrouille ou se rouvre. Vrai si cela change quelque chose.
    pub fn lock(&mut self, on: bool) -> bool {
        let was = std::mem::replace(&mut self.locked, on);
        match (was, on) {
            (false, true) => self.left = Some((Local::now(), None)),
            (true, false) => {
                if let Some(l) = &mut self.left {
                    l.1 = Some(Local::now())
                }
            }
            _ => {}
        }
        was != on
    }
    /// La fenêtre où l'on est couvre tout l'écran, jeu ou film : rien ne doit s'y inviter, pas même un son.
    pub fn immersed(&self) -> bool {
        self.windows.iter().any(|w| w.active && w.fullscreen)
    }
    /// Le message affiché propose de revenir en arrière.
    pub fn undoable(&self) -> bool {
        self.regrets() && self.back.as_ref().is_some_and(|b| b.0.elapsed() < REGRET)
    }
    /// Le dernier message parle de ce qui peut s'annuler.
    pub fn regrets(&self) -> bool {
        let told = self.toast.as_ref().map(|t| t.1);
        told.is_some() && told == self.back.as_ref().map(|b| b.0)
    }
}
/// Ce que garde la réserve de l'encoche.
pub const STASH: usize = 24;
impl Store {
    /// Retrouvé après coup : ce qui a été ajouté en attendant passe devant.
    fn join(mut self, new: Store) -> Store {
        fn front<T>(old: &mut Vec<T>, new: Vec<T>) {
            old.splice(0..0, new);
        }
        front(&mut self.todos, new.todos);
        front(&mut self.events, new.events);
        front(&mut self.gone, new.gone);
        front(&mut self.edits, new.edits);
        front(&mut self.stash, new.stash);
        self.stash.truncate(STASH);
        front(&mut self.recent, new.recent);
        front(&mut self.did, new.did);
        if let Some(n) = new.notes {
            front(self.notes.get_or_insert_default(), n)
        }
        self.timer = new.timer.or(self.timer);
        for (k, n) in new.usage {
            *self.usage.entry(k).or_default() += n
        }
        self.picks.extend(new.picks);
        self
    }
    fn with_notes(mut self, old: &Path) -> Store {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Doc {
            path: Option<PathBuf>,
            text: String,
            dirty: bool,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Notes {
            docs: Vec<Doc>,
        }
        if self.notes.is_some() {
            return self;
        }
        let v = if let Some(n) = self.note.take() {
            vec![n]
        } else if let Ok(b) = std::fs::read(old)
            && let Ok(n) = serde_json::from_slice::<Notes>(&b)
        {
            // Un vrai fichier déjà enregistré est à sa place : seuls les brouillons viennent.
            n.docs
                .into_iter()
                .filter(|d| d.path.is_none() || d.dirty)
                .map(|d| d.text)
                .collect()
        } else {
            return self;
        };
        self.notes = Some(v.into_iter().filter(|t| !t.trim().is_empty()).collect());
        self
    }
    /// Garde un texte dans une note à lui, la première. Déjà là, il revient devant.
    pub fn jot(&mut self, s: &str) {
        let s = s.trim_end().replace("\r\n", "\n");
        if s.trim().is_empty() {
            return;
        }
        let v = self.notes.get_or_insert_default();
        v.retain(|n| n.trim_end() != s);
        v.insert(0, s)
    }
    /// Garde un fichier dans la réserve, le plus récent devant.
    pub fn keep(&mut self, f: PathBuf) {
        if !self.stash.contains(&f) {
            self.stash.insert(0, f)
        }
        self.stash.truncate(STASH);
    }
    /// Vient de s'ouvrir : le lanceur le montre dans ses récents.
    pub fn opened(&mut self, key: String, at: i64) {
        self.recent.retain(|r| r.0 != key);
        self.recent.insert(0, (key, at));
        self.recent.truncate(40);
    }
    pub fn used(&mut self, key: &str) {
        *self.usage.entry(key.into()).or_default() += 1;
        if self.usage.len() > 2000 {
            self.usage.retain(|_, n| {
                *n /= 2;
                *n > 0
            });
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Win {
    pub id: String,
    pub title: String,
    pub app: String, // identifiant d'application (Linux) ou chemin de l'exécutable (Windows)
    pub active: bool,
    pub pid: u32,
    pub top: bool,              // recouvre la bande de la barre, en haut
    pub low: bool,              // idem en bas
    pub urgent: bool,           // demande l'attention
    pub desks: Vec<String>,     // bureaux virtuels où elle se trouve ; vide : partout
    pub out: String,            // écran où elle se trouve ; vide : inconnu
    pub bare: bool,             // sans barre de titre : ses onglets ou boutons touchent le bord
    pub fullscreen: bool,       // jeu ou vidéo plein écran : même la barre fixe s'efface
    pub area: Option<[i32; 4]>, // sa place sur l'écran (gauche, haut, largeur, hauteur) ; rien si on ne la voit pas
}
impl Win {
    /// Logo à dessiner : celui de l'application, sinon celui que porte la fenêtre.
    pub fn icon_key(&self, app: Option<&App>) -> String {
        format!(
            "icon:{}\u{1f}{}\u{1f}{}\u{1f}{}",
            app.map_or(&self.app, |a| &a.icon),
            self.id,
            self.pid,
            self.app
        )
    }
}
/// Icône de la zone de notification.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tray {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub alert: bool,
    pub menu: String,
    pub only_menu: bool,
    pub mic: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItem {
    pub id: i32,
    pub label: String,
    pub on: Option<bool>,
    pub enabled: bool,
    pub sep: bool,
    pub more: bool,
    pub sub: Vec<MenuItem>,
}
/// Ce qu'une application affiche sur son icône.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Badge {
    pub count: i64,
    pub progress: f32,
    pub show_count: bool,
    pub show_progress: bool,
    pub urgent: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub player: String,
    pub track_id: String, // mpris:trackid (Linux) pour SetPosition absolu
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub len: f64,
    pub art: String,   // URL ou chemin
    pub url: String,   // ce qui est joué, si le lecteur le dit
    pub no_prev: bool, // le lecteur le dit lui-même : rien avant, ou rien après
    pub no_next: bool,
    pub no_seek: bool, // ni choisir où l'on en est
}
/// Un mot chanté, avec le début et la fin en secondes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricWord {
    pub at: f64,
    pub end: f64,
    pub text: String,
}
/// Une ligne de paroles. Les mots sont vides quand seule la ligne est datée.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricLine {
    pub at: f64,
    pub text: String,
    pub words: Vec<LyricWord>,
}
impl Media {
    /// Plus de 24 h : un compteur qui déborde, pas une durée.
    pub const MAX_VOD_SECS: f64 = 86_400.0;

    /// Un vrai direct, et seulement s'il y a une raison de le croire. Bien des lecteurs ne disent pas la durée d'un film :
    /// son absence ne prouve rien.
    pub fn is_live(&self) -> bool {
        if self.valid_len().is_some() {
            return false;
        }
        let from = [&self.url, &self.player].map(|x| x.to_lowercase());
        let title = self.title.to_lowercase();
        const SITES: [&str; 6] = [
            "twitch.tv/",
            "kick.com/",
            "youtube.com/live/",
            "radio.garden",
            "/icecast",
            "shoutcast",
        ];
        const PLAYERS: [&str; 4] = ["twitch", "streamlink", "shortwave", "radio"];
        SITES.iter().any(|x| from[0].contains(x))
            || PLAYERS.iter().any(|x| from[1].contains(x))
            || title.ends_with(" - twitch")
            || live_word(&self.title)
            // « Live » est aussi le nom d'un groupe.
            || self.artist != "Live" && live_word(&self.artist)
            // Dans un navigateur, « Radio Nova » est une radio ; dans un lecteur de films, « Radio Days » n'en est pas une.
            || gecko(&self.player).is_some()
                && [title, self.artist.to_lowercase()].iter().any(|s| {
                    s.split(|c: char| !c.is_alphanumeric()).any(|w| w == "radio")
                })
    }
    /// Le navigateur ne dit pas toujours ce qu'il joue : sa fenêtre, si. Twitch y écrit son nom.
    pub fn on_air(&self, windows: &[Win]) -> bool {
        self.is_live()
            || self.valid_len().is_none()
                && gecko(&self.player).is_some_and(|k| {
                    windows.iter().any(|w| {
                        gecko(&w.app) == Some(k) && w.title.to_lowercase().contains(" - twitch")
                    })
                })
    }

    /// Un navigateur (Chromium et ses cousins) annonce une durée sans fin : c'est un flux, donc un direct, même si aucune
    /// fenêtre ne le nomme. Un lecteur de films bâti sur Chromium porte le même nom ; sa fenêtre, non.
    pub fn endless(&self, windows: &[Win]) -> bool {
        let pid = self.player.rsplit_once(".instance").map(|x| x.1);
        self.len > 1e12
            && pid.is_some_and(|p| {
                windows
                    .iter()
                    .any(|w| gecko(&w.app) == Some(false) && w.pid.to_string() == p)
            })
    }
    /// Une fenêtre du navigateur montre ce direct sur Twitch : elle sera bientôt sur un autre onglet, autant s'en souvenir.
    pub fn on_twitch(&self, windows: &[Win]) -> bool {
        let k = gecko(&self.player);
        self.valid_len().is_none()
            && k.is_some()
            && windows.iter().filter(|w| gecko(&w.app) == k).any(|w| {
                let t = w.title.to_lowercase();
                t.contains(" - twitch")
                    && [&self.artist, &self.title]
                        .iter()
                        .any(|x| !x.trim().is_empty() && t.contains(&x.to_lowercase()))
            })
    }
    /// Toujours le même direct, même si son titre vient de changer.
    pub fn same_live(&self, was: &Media) -> bool {
        self.valid_len().is_none()
            && self.player == was.player
            && (self.title == was.title || !self.artist.is_empty() && self.artist == was.artist)
    }

    /// Durée exploitable en secondes pour une barre de progression, `None` quand le lecteur ne la dit pas.
    pub fn valid_len(&self) -> Option<f64> {
        (self.len.is_finite() && self.len > 0.0 && self.len <= Self::MAX_VOD_SECS)
            .then_some(self.len)
    }
}
pub const STUCK: &str = "Rouvre l'onglet du direct : il repartira tout seul";
/// Lecture ou pause, telle que demandée d'un clic. Un direct qui reprend dit « lecture », retombe en pause le temps de se
/// reconnecter, puis repart : montrer ces à-coups ferait cliquer une seconde fois, et l'arrêterait pour de bon.
#[derive(Clone, Debug)]
pub struct Wish {
    of: Media, // ce qui devait jouer : une autre vidéo n'hérite pas de la demande
    pub play: bool,
    pub at: Instant,
    held: Option<Instant>, // depuis quand le lecteur obéit
    again: bool,           // déjà redemandé
}
impl Wish {
    const HELD: std::time::Duration = std::time::Duration::from_millis(1200);
    const AGAIN: std::time::Duration = std::time::Duration::from_secs(4);
    const GIVE_UP: std::time::Duration = std::time::Duration::from_secs(9);
    pub const TICK: std::time::Duration = std::time::Duration::from_millis(300);
}
/// « France 24 – LIVE » : « France 24 ». Un titre qui ne dit rien d'autre reste entier.
pub fn without_live(title: &str) -> &str {
    let says = |s: &str| {
        let s = s
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        ["live", "direct", "en direct", "twitch"].contains(&s.as_str())
    };
    let mut t = title.trim();
    for sep in [" - ", " – ", " — ", " | ", " : "] {
        if let Some((a, b)) = t.rsplit_once(sep)
            && says(b)
            && !a.trim().is_empty()
        {
            t = a.trim()
        }
        if let Some((a, b)) = t.split_once(sep)
            && says(a)
            && !b.trim().is_empty()
        {
            t = b.trim()
        }
    }
    t
}
/// Un navigateur ? Et de la famille de Firefox (vrai), ou de Chrome (faux) ?
fn gecko(app: &str) -> Option<bool> {
    let app = app.to_lowercase();
    let has = |v: &[&str]| v.iter().any(|x| app.contains(x));
    // Sous Windows, Firefox s'annonce par ce numéro.
    if has(&["firefox", "librewolf", "floorp", "zen", "308046b0af4a39cb"]) {
        Some(true)
    } else {
        has(&["chrom", "helium", "brave", "edge", "vivaldi", "opera"]).then_some(false)
    }
}
/// « LIVE », « [Live] », « En direct : … » : le mot annonce un direct. « Live Free or Die Hard » ou « Contact direct » non.
fn live_word(s: &str) -> bool {
    let low = s.to_lowercase();
    if s.contains('🔴')
        || ["livestream", "live stream"]
            .iter()
            .any(|x| low.contains(x))
    {
        return true;
    }
    let shout = s.chars().any(char::is_lowercase);
    let words: Vec<&str> = s.split_whitespace().collect();
    let edge = |w: Option<&&str>| w.is_none_or(|w| !w.chars().any(char::is_alphanumeric));
    words.iter().enumerate().any(|(i, w)| {
        let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
        let b = bare.to_lowercase();
        if b != "live" && b != "direct" {
            return false;
        }
        // « En direct de Lyon », mais ni « En direction de Lyon » ni « Lien direct ».
        if b == "direct"
            && i.checked_sub(1)
                .and_then(|i| words.get(i))
                .is_some_and(|w| {
                    w.trim_matches(|c: char| !c.is_alphanumeric())
                        .to_lowercase()
                        == "en"
                })
        {
            return true;
        }
        // Mis à part par des crochets, une ponctuation, ou crié au milieu d'un titre écrit normalement.
        let open = w.starts_with(|c: char| !c.is_alphanumeric())
            || edge(i.checked_sub(1).and_then(|i| words.get(i)));
        let shut = w.ends_with(|c: char| !c.is_alphanumeric()) || edge(words.get(i + 1));
        open && shut || shout && bare == b.to_uppercase()
    })
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub vol: f32,
    pub muted: bool,
    pub mic_muted: bool,
    pub wifi: Option<bool>,
    pub net_name: String,
    pub bt: Option<bool>,
    pub bt_dev: Option<(String, Option<u8>)>,
    pub battery: Option<(f32, bool)>,
    pub brightness: Option<f32>,
    pub pace: Option<Pace>,
    pub mic_by: Vec<String>,  // applications qui écoutent le micro
    pub cam_by: Vec<String>,  // et qui regardent par la caméra
    pub seen_by: Vec<String>, // et qui reçoivent l'écran : partage, enregistrement
    pub bt_off: bool,         // la puce Bluetooth est là, mais son service est arrêté
    pub night: Option<Night>,
}
/// Profil d'énergie du PC, choisi tout seul selon le contexte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Eco,
    Balance,
    Perf,
}
impl Pace {
    #[cfg_attr(windows, allow(dead_code))]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "power-saver" => Some(Self::Eco),
            "balanced" => Some(Self::Balance),
            "performance" => Some(Self::Perf),
            _ => None,
        }
    }
    #[cfg_attr(windows, allow(dead_code))]
    pub fn id(self) -> &'static str {
        match self {
            Self::Eco => "power-saver",
            Self::Balance => "balanced",
            Self::Perf => "performance",
        }
    }
    /// Le mot montré : Équilibré, Performance, Économie.
    pub fn said(self) -> &'static str {
        match self {
            Self::Eco => "Économie",
            Self::Balance => "Équilibré",
            Self::Perf => "Performance",
        }
    }
    /// Équilibré, puis Performance, puis Économie, puis on recommence.
    pub fn next(self) -> Self {
        match self {
            Self::Balance => Self::Perf,
            Self::Perf => Self::Eco,
            Self::Eco => Self::Balance,
        }
    }
}
/// Couleurs chaudes du soir, telles que KWin les annonce. `next` : prochain changement, en secondes ; 0 : aucun.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Night {
    pub on: bool,
    pub paused: bool,
    pub day: bool,
    pub next: i64,
}
/// Une application qui joue du son.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    pub id: String,
    pub name: String,
    pub exe: String,
    pub pids: Vec<u32>, // le processus et ses parents : le son vient souvent d'un processus auxiliaire
    pub vol: f32,
    pub muted: bool,
    pub live: bool,
}
impl Stream {
    pub fn from(&self, w: &Win) -> bool {
        (w.pid != 0 && self.pids.contains(&w.pid))
            || (!self.exe.is_empty() && self.exe.eq_ignore_ascii_case(&w.app))
    }
}
/// Une entrée dans l'historique du presse-papiers : texte, image copiée ou fichiers.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipEntry {
    Text(String),
    #[cfg_attr(windows, allow(dead_code))]
    Image {
        path: PathBuf,
        w: u32,
        h: u32,
    },
    Files(Vec<PathBuf>),
}
impl ClipEntry {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            ClipEntry::Text(t) => Some(t),
            _ => None,
        }
    }
    pub fn search_text(&self) -> String {
        match self {
            ClipEntry::Text(t) => t.clone(),
            ClipEntry::Image { w, h, .. } => format!("image {w}x{h} capture photo"),
            ClipEntry::Files(v) => v
                .iter()
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
    pub fn thumb_path(&self) -> Option<PathBuf> {
        match self {
            ClipEntry::Image { path, .. } => Some(path.clone()),
            ClipEntry::Files(v) => v.first().filter(|f| crate::shelf::previewable(f)).cloned(),
            ClipEntry::Text(t) => {
                let s = t.trim();
                if s.contains('\n') || s.len() > 512 {
                    return None;
                }
                let p = s
                    .strip_prefix("file://")
                    .map(|u| PathBuf::from(crate::services::unescape(u)))
                    .unwrap_or_else(|| PathBuf::from(s));
                // « \\serveur\image.png » : le regarder suffirait à donner son mot de passe Windows à ce serveur.
                let far = p.to_string_lossy();
                let far = far.len() > 1 && far.chars().take(2).all(|c| c == '/' || c == '\\');
                (!far && p.is_absolute() && crate::shelf::previewable(&p)).then_some(p)
            }
        }
    }
}
impl From<String> for ClipEntry {
    fn from(s: String) -> Self {
        ClipEntry::Text(s)
    }
}
impl From<&str> for ClipEntry {
    fn from(s: &str) -> Self {
        ClipEntry::Text(s.to_owned())
    }
}

#[derive(PartialEq, Clone, Debug)]
pub struct Notif {
    pub title: String,
    pub body: String,
    pub at: DateTime<Local>,
    pub code: Option<String>,
    pub app: String,                      // qui l'envoie
    pub mail: Option<crate::codes::Mail>, // elle annonce un code sans le montrer : où le lire
    pub link: Option<Origin>,
}
impl Notif {
    /// Un code demandé, ou le mail qui le porte : elle reste le temps de s'en servir.
    pub fn lasts(&self) -> bool {
        self.code.is_some() || self.mail.is_some()
    }
    /// La bulle que le bureau garde à l'écran. `asked` : la personne la range ; sinon une bulle cliquable ou à boutons reste pour garder l'action de l'application.
    fn bubble(&self, asked: bool) -> Option<u32> {
        self.link
            .as_ref()
            .filter(|l| l.id != 0 && l.stays && (asked || (!l.buttons && !l.click)))
            .map(|l| l.id)
    }
}
/// Ce que le bureau sait d'une notification affichée : de quoi la cliquer à la place de la personne.
#[derive(PartialEq, Clone, Debug, Default)]
pub struct Origin {
    pub call: u64,                // l'appel qui l'a posée : son numéro arrive ensuite
    pub id: u32, // 0 : le bureau ne l'a pas encore numérotée, ou l'application l'a oubliée
    pub click: bool, // un clic mène quelque part
    pub site: String, // celui de l'onglet qui l'envoie, si c'est un navigateur
    pub done: bool, // déjà cliquée ou refermée
    pub stays: bool, // sa bulle ne s'en va pas toute seule
    pub buttons: bool, // d'autres choix que le clic : Lucarne ne les montre pas
    pub win: String, // la fenêtre exacte, quand c'est Lucarne qui parle d'un terminal
    pub tab: Option<[String; 3]>, // son onglet de Konsole : service, fenêtre, session
}
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub hint: String,
    pub exec: String,
    pub icon: String,
    pub class: String,
    pub terminal: bool,
    pub acts: Vec<(String, String)>, // actions propres à l'application : nom, commande
}
impl App {
    /// La même application, avec des fichiers à ouvrir.
    pub fn with_files(&self, f: &[PathBuf]) -> App {
        let mut a = self.clone();
        for f in f {
            a.exec += &format!(
                " \"{}\"",
                f.to_string_lossy()
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('%', "%%")
            )
        }
        a
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weather {
    pub place: String,
    pub temp: f32,
    pub code: u32,
    pub day: bool,
    pub days: Vec<(String, u32, f32, f32)>,
}
impl Weather {
    /// Prévision d'un des jours qui viennent.
    pub fn on(&self, d: NaiveDate) -> Option<&(String, u32, f32, f32)> {
        let name = crate::services::day_short(chrono::Datelike::weekday(&d));
        self.days.iter().find(|x| x.0 == name)
    }
}

#[derive(Default)]
pub struct Stats {
    pub cpu: VecDeque<f32>,
    pub down: VecDeque<f32>,
    pub up: VecDeque<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    pub disks: Vec<(String, u64, u64)>,
    pub temp: Option<f32>,
    pub top: Vec<(String, f32, u64)>,
    pub effort: Option<[u8; 2]>, // processeur et mémoire en seizièmes : ne bouge que si cela se voit
    pub alert: Option<(&'static str, f32)>, // seulement quand il y a un vrai problème
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Search,
    Launcher, // la grille d'applications, sur la touche Super
    Clip,
    Hub,
    Quick,
    Calendar,
    Monitor,
    Close,
    Quit,
    Prefs,
    Sound,
    Music,
    Desks,
    Codes,
    Scanned, // un QR code lu à l'écran laisse une suite : la page des codes revient
    Phone,
    Link, // l'assistant qui relie un agenda
    Guide,
    Agents,
    Go,                 // vers ce qui attend dans l'encoche, puis retour
    Stir,               // un agent IA a changé d'état : ne concerne que son service
    Send(Vec<PathBuf>), // le panneau Téléphone, avec ces fichiers
    Do(char),           // un raccourci, par sa lettre
    App(usize),         // n-ième icône de la barre
}
impl Cmd {
    pub const ALL: [(&'static str, Cmd); 20] = [
        ("search", Cmd::Search),
        ("launcher", Cmd::Launcher),
        ("clip", Cmd::Clip),
        ("hub", Cmd::Hub),
        ("quick", Cmd::Quick),
        ("calendar", Cmd::Calendar),
        ("monitor", Cmd::Monitor),
        ("close", Cmd::Close),
        ("quit", Cmd::Quit),
        ("prefs", Cmd::Prefs),
        ("sound", Cmd::Sound),
        ("music", Cmd::Music),
        ("guide", Cmd::Guide),
        ("desks", Cmd::Desks),
        ("agents", Cmd::Agents),
        ("go", Cmd::Go),
        ("stir", Cmd::Stir),
        ("codes", Cmd::Codes),
        ("phone", Cmd::Phone),
        ("agenda", Cmd::Link),
    ];
    pub fn parse(s: &str) -> Option<Cmd> {
        if let Some(c) = s.strip_prefix("do-").and_then(|c| c.chars().next()) {
            return Some(Cmd::Do(c.to_ascii_uppercase()));
        }
        if let Some(n) = s
            .strip_prefix("app")
            .and_then(|n| n.parse().ok())
            .filter(|n| (1..=9).contains(n))
        {
            return Some(Cmd::App(n));
        }
        Self::ALL
            .iter()
            .find(|(n, _)| *n == s)
            .map(|(_, c)| c.clone())
    }
}

/// Une application ou un fichier qui vient de servir.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub key: String, // « app:… » ou « file:… »
    pub name: String,
    pub at: DateTime<Local>,
    pub path: Option<PathBuf>, // rien pour une application
    pub dir: bool,
}

/// Actions exécutées hors du thread d'interface.
#[derive(Clone, Debug)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Action {
    Volume(f32),
    Mute,
    MicMute,
    Media(&'static str), // PlayPause | Next | Previous
    Seek(f64),           // secondes
    Awake(bool),         // ni veille ni verrouillage automatiques
    Quiet(bool),         // ne pas déranger
    Calm(bool),          // les bulles du bureau attendent la fin d'une prise ou d'un Focus
    Unbubble(Vec<u32>),  // les bulles du bureau que Lucarne remplace
    Wifi(bool),
    Bluetooth(bool),
    Brightness(f32),
    Focus(String),
    Visit(String, Origin), // la fenêtre, et ce qui y mène au bon endroit
    CloseWin(String),
    Minimize(String),
    StreamVolume(Vec<String>, f32),
    StreamMute(Vec<String>, bool),
    Output(String),
    Launch(Box<App>),
    Open(PathBuf),
    Reveal(PathBuf),
    Url(String), // http(s) seulement, dans le navigateur
    Trash(PathBuf),
    Terminal(PathBuf), // dans ce dossier
    Save,              // écrit les données personnelles
    Tool(Vec<String>),
    Monitor(crate::tools::mesures::Page), // le Moniteur, à cette page
    Copy(String),
    Note(String), // devient un brouillon de Notes
    CopyImage(PathBuf),
    Pin(PathBuf),
    Secret(crate::vault::Hush), // copie qui ne laisse pas de trace
    CopyFiles(Vec<PathBuf>),
    Paste(ClipEntry, String), // copie, puis colle dans cette fenêtre
    Lock,
    Suspend,
    Screenshot,
    Tray(String, &'static str), // Activate | SecondaryActivate | ContextMenu
    TrayScroll(String, i32),
    TrayMenu(String, String),
    TrayPick(String, String, i32),
    Desktop(String),
    DeskNew,
    DeskDrop(String),         // ses fenêtres passent sur le bureau voisin
    DeskGather,               // toutes les fenêtres ici, un seul bureau
    DeskMove(String, String), // fenêtre, bureau
    Fresh,                    // va sur un bureau vide
    Shots(Vec<String>),
    Kwin(&'static str),  // action de KWin
    Power(&'static str), // promptShutDown | promptReboot | promptLogout ; reboot | shutdown sous Windows, sans rien demander
    NightLight,
    SystemSettings(&'static str),
    Pace(Pace),
}

#[derive(Default)]
pub struct Data {
    pub cfg: Config,
    pub store: Store,
    pub feeds: Vec<crate::agendas::Feed>, // agendas en ligne
    pub feeds_rev: u64,                   // change avec la liste
    pub feeds_look: Option<Instant>,      // dernière ouverture du calendrier
    pub feed_reads: HashMap<u64, crate::agendas::Read>,
    pub feeds_out: u64, // change quand un rendez-vous est à envoyer ou à supprimer
    pub feeds_late: bool, // l'envoi a échoué, il recommencera
    pub link: crate::agendas::Link, // où en est la connexion d'un compte
    pub agenda: Arc<Vec<Event>>, // ce qu'ils contiennent, réuni et trié
    pub seed: Seed,
    pub prefers_dark: Option<bool>,
    pub still: bool,                    // le système demande de couper les animations
    pub zen: bool,                      // tout est caché jusqu'à nouvel ordre
    pub screens: Vec<String>,           // écrans qui portent une barre
    pub edge_hit: [Option<String>; 2], // écran où l'on pousse, haut, bas — KWin : on pousse contre le bord
    pub edge_held: [Option<String>; 2], // écran dont la souris touche encore ce bord — KWin
    pub edge_kwin: bool,               // KWin surveille le bord à notre place, sans prendre de clic
    pub edge: [bool; 2],               // haut, bas : curseur collé au bord (Windows)
    pub windows: Vec<Win>,
    pub desktop: bool, // « Afficher le bureau » est actif : les fenêtres existent mais ne se voient plus
    pub tray: Vec<Tray>,
    pub titles: Vec<(i32, String)>, // les menus de la fenêtre au premier plan, dans l'ordre
    pub app_menus: HashMap<String, (String, String)>, // fenêtre → où lire son menu
    pub menu: Option<(String, Vec<MenuItem>)>, // menu demandé, une fois reçu
    pub badges: HashMap<String, Badge>,
    pub desks: Vec<(String, String, bool)>, // identifiant, nom, en cours
    pub shots: HashMap<String, (u64, Arc<egui::ColorImage>)>,
    pub shooting: bool,
    pub app_keys: HashMap<usize, String>, // raccourci réellement obtenu pour chaque icône
    pub ask_menu: Option<String>,         // icône sans action directe : ouvrir son menu
    pub media: Option<Media>,
    pub aired: Option<Media>, // le dernier direct reconnu
    pub twitch: bool,         // et c'est Twitch, dans un navigateur
    pub wish: Option<Wish>,
    pub waking: bool, // la lecture demandée se fait attendre
    pub media_pos: (f64, Option<Instant>),
    pub lyrics: Arc<Vec<LyricLine>>,
    pub lyric_state: u8, // 1 recherche, 2 introuvables, 3 pas de réponse
    pub status: Status,
    pub streams: Vec<Stream>,
    pub outputs: Vec<(String, String, bool)>, // identifiant, nom, en cours
    pub headsets: Option<Arc<Vec<crate::headset::Headset>>>, // casques Bluetooth connectés ; rien tant que le système n'a pas répondu
    pub stats: Stats,
    pub want: u8, // qui regarde les mesures : 0 personne, 1 la barre, 2 un panneau détaillé
    pub blur: bool, // le compositeur sait flouter ce qu'il y a derrière
    pub looks: HashMap<usize, (u8, bool)>, // la même chose, barre par barre
    pub want_net: bool, // les contrôles sont ouverts
    pub weather: Option<Weather>,
    pub weather_err: Option<String>,
    pub rates: Rates,
    pub notifs: Vec<Notif>,
    pub notif_seq: u64,
    pub vault: Arc<crate::vault::Vault>, // codes à 6 chiffres
    pub clips: VecDeque<ClipEntry>,
    pub caught: Option<crate::vault::Caught>, // lien de double authentification copié, proposé au coffre
    pub share: Arc<crate::share::Share>,      // échanges avec le téléphone
    pub plan: Option<(crate::meant::Meant, Instant)>, // ce que la dernière copie propose : agenda, itinéraire, colis
    pub twice: Option<(crate::twice::Twice, Instant)>, // copié deux fois de suite : ce que l'encoche en fait
    pub last_copy: Option<Instant>,
    pub got: Option<Arc<crate::grab::Got>>, // ce qui vient de finir de se télécharger
    pub can_paste: bool,                    // le bureau laisse appuyer sur « coller »
    pub notif_no: bool,                     // Windows refuse de laisser lire les notifications
    pub go_key: String,                     // la touche obtenue pour aller à ce qui attend
    pub locked: bool,                       // la session est verrouillée
    pub left: Option<(DateTime<Local>, Option<DateTime<Local>>)>, // dernier verrouillage : début, fin
    pub mirror: Option<Option<String>>, // l'écran de l'iPhone : absent, éteint ou allumé
    pub floor: f32, // hauteur de la barre des tâches restée en place (Windows), en points : on se pose au-dessus
    pub unveil: bool, // « Montrer quand même », jusqu'à la fin de ce partage
    pub picked_color: Option<(u8, u8, u8)>, // dernière couleur capturée via /couleur
    pub own_copy: Option<String>,
    /// Texte surligné à la souris, lu à l'ouverture d'Alt+Espace.
    pub picked: Option<String>,
    pub apps: Arc<Vec<App>>,
    pub index: Arc<Index>,
    pub index_at: Option<Instant>,
    pub index_used: Option<Instant>, // dernière recherche : sans elle, l'index finit par retourner sur le disque
    pub known: Arc<HashMap<PathBuf, Option<bool>>>, // fichiers familiers : dossier ou non, None s'il a disparu
    pub cmds: Vec<Cmd>,
    pub drag: crate::shelf::Drag,
    pub shelf: Arc<crate::shelf::Shelf>, // le dernier dépôt, et ce qu'on en fait
    pub awake: bool,
    pub quiet: bool,
    /// Vidéos et sons qu'un logiciel est en train d'écrire, et ce qui reste sur leur disque quand il en reste peu, en Go.
    pub rolling: Vec<PathBuf>,
    pub low: Option<u64>,
    pub agents: Arc<crate::agents::Agents>,
    pub toast: Option<(String, Instant)>,
    pub back: Option<(Instant, Back)>, // ce que le dernier message permet d'annuler
    pub pins: Vec<crate::pin::Pin>,
    pub pins_rev: u64,
    /// D'où part la prochaine image épinglée, en points d'écran.
    pub pin_from: Option<[f32; 4]>,
    /// Écran d'où l'on a épinglé.
    pub pin_on: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub update: crate::update::Update,
}

impl Data {
    /// Le bouton lecture : dit ce qu'il faut demander au lecteur, et le montre tout de suite.
    pub fn press(&mut self, now: Instant) -> Option<(String, &'static str)> {
        let m = self.media.as_mut()?;
        m.playing = !m.playing;
        self.wish = Some(Wish {
            of: m.clone(),
            play: m.playing,
            at: now,
            held: None,
            again: false,
        });
        self.waking = false;
        Some((m.player.clone(), if m.playing { "Play" } else { "Pause" }))
    }
    /// Ce que ce lecteur doit montrer tant que la demande n'a pas pris. Rend l'ordre à répéter, s'il s'est perdu.
    pub fn wished(&mut self, m: &mut Media, now: Instant) -> Option<&'static str> {
        let w = self.wish.as_mut().filter(|w| w.of.player == m.player)?;
        let age = now.saturating_duration_since(w.at);
        // Un direct change de titre, pas de chaîne. Tout le reste est une autre vidéo, ou une vieille histoire.
        let same = w.of.title == m.title || !m.artist.is_empty() && w.of.artist == m.artist;
        if !same || age > Wish::GIVE_UP * 2 {
            (self.wish, self.waking) = (None, false);
            return None;
        }
        if m.playing == w.play {
            self.waking = false;
            let held = *w.held.get_or_insert(now);
            if now.saturating_duration_since(held) >= Wish::HELD {
                self.wish = None
            }
            return None;
        }
        w.held = None;
        if age >= Wish::GIVE_UP {
            if w.play {
                // Un direct qui retombe toujours en pause attend son onglet, comme Twitch : on s'en souvient.
                let live = self.aired.as_ref().is_some_and(|a| m.same_live(a));
                self.twitch |= live;
                let say = if live {
                    STUCK
                } else {
                    "La lecture n'a pas repris. Relance-la depuis sa fenêtre."
                };
                self.toast = Some((say.into(), now))
            }
            (self.wish, self.waking) = (None, false);
            return None;
        }
        m.playing = w.play;
        self.waking = w.play && age >= Wish::TICK;
        let again = age >= Wish::AGAIN && !std::mem::replace(&mut w.again, age >= Wish::AGAIN);
        again.then_some(if w.play { "Play" } else { "Pause" })
    }
    /// Une demande est en cours : le lecteur se relit plus souvent.
    pub fn waiting(&self) -> bool {
        self.wish
            .as_ref()
            .is_some_and(|w| w.at.elapsed() < Wish::GIVE_UP + Wish::HELD)
    }
    /// Un direct reconnu le reste quand son onglet passe derrière un autre.
    pub fn air(&mut self) {
        let Some(m) = &self.media else {
            self.waking = false;
            return;
        };
        self.waking &= (self.wish.as_ref()).is_some_and(|w| w.of.player == m.player);
        let same = self.aired.as_ref().is_some_and(|a| m.same_live(a));
        let twitch = m.on_twitch(&self.windows);
        if twitch || m.is_live() || m.endless(&self.windows) {
            self.twitch = twitch || same && self.twitch;
            if self.aired.as_ref() != Some(m) {
                self.aired = Some(m.clone())
            }
        } else if !same {
            (self.aired, self.twitch) = (None, false)
        }
    }
    pub fn live(&self) -> bool {
        self.media.as_ref().is_some_and(|m| {
            m.on_air(&self.windows) || self.aired.as_ref().is_some_and(|a| m.same_live(a))
        })
    }
    /// Twitch se remet lui-même en pause tant que son onglet est derrière un autre : aucun ordre ne le relance, mais il
    /// repart seul dès qu'on le revoit.
    pub fn stuck(&self) -> bool {
        self.twitch
            && self.live()
            && self.media.as_ref().is_some_and(|m| {
                let k = gecko(&m.player);
                !m.playing
                    && k.is_some()
                    && !self
                        .windows
                        .iter()
                        .any(|w| gecko(&w.app) == k && w.title.to_lowercase().contains(" - twitch"))
            })
    }
    /// Le morceau dont chercher les paroles : elles sont voulues, et ce n'est pas un direct.
    pub fn sung(&self) -> Option<&Media> {
        self.media
            .as_ref()
            .filter(|_| self.cfg.lyrics && !self.live())
    }
    /// Une barre dit ce qu'elle montre ; on mesure pour la plus curieuse.
    pub fn look(&mut self, id: usize, f: impl FnOnce(&mut (u8, bool))) {
        f(self.looks.entry(id).or_default());
        self.looks.retain(|_, l| *l != (0, false));
        self.want = self.looks.values().map(|l| l.0).max().unwrap_or(0);
        self.want_net = self.looks.values().any(|l| l.1);
    }
}

pub struct Shared {
    data: Mutex<Data>,
    pub wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
    pub tx: Mutex<Option<std::sync::mpsc::Sender<Action>>>,
    cv: std::sync::Condvar,
    file: Option<Arc<File>>,           // config.json ; rien dans les essais
    pub meter: crate::spectrum::Meter, // le son mesuré, lu par les barres de musique
}
pub type S = Arc<Shared>;

impl Data {
    /// Un film ou un son s'écrit pendant qu'un micro, une caméra ou l'écran est pris : quelqu'un s'enregistre.
    pub fn take(&self) -> bool {
        let s = &self.status;
        !self.rolling.is_empty()
            && !(s.mic_by.is_empty() && s.cam_by.is_empty() && s.seen_by.is_empty())
    }
    /// Une prise ou un Focus : ce qui arrive attend la fin.
    pub fn calm(&self) -> bool {
        let t = self.store.timer.as_ref();
        self.take() || t.is_some_and(|t| t.focus && t.end > Local::now())
    }
    /// L'écran est vu par d'autres : codes, notifications et notes se cachent, sauf si on vient de dire non.
    pub fn veiled(&self) -> bool {
        !self.unveil && !self.status.seen_by.is_empty()
    }
    /// Ceux qui voient l'écran. « Montrer quand même » ne vaut que pour eux : un nouveau venu remet le masque.
    #[cfg(any(target_os = "linux", windows, test))]
    pub fn seen_by(&mut self, v: Vec<String>) -> bool {
        self.unveil &= !v.is_empty() && v.iter().all(|x| self.status.seen_by.contains(x));
        let new = self.status.seen_by != v;
        self.status.seen_by = v;
        new
    }
}
impl Shared {
    pub fn new() -> S {
        let file = File::open(crate::config::path());
        let d = Data {
            cfg: file.first(),
            // Illisible : l'ancien bloc-notes attend aussi, sans quoi ses notes reviendraient en double.
            store: fetch::<Store>(&store_path())
                .map(|s| s.with_notes(&data_dir().join("notes.json")))
                .unwrap_or_default(),
            feeds: crate::agendas::load_feeds(),
            prefers_dark: None,
            ..Default::default()
        };
        Arc::new(Shared {
            data: Mutex::new(d),
            wake: OnceLock::new(),
            tx: Mutex::new(None),
            cv: Default::default(),
            file: Some(file),
            meter: Default::default(),
        })
    }
    #[cfg(any(test, target_os = "linux"))]
    pub fn demo() -> S {
        Arc::new(Shared {
            data: Mutex::new(Data::default()),
            wake: OnceLock::new(),
            tx: Mutex::new(None),
            cv: Default::default(),
            file: None,
            meter: Default::default(),
        })
    }
    pub fn get(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Tire du sommeil les services qui attendent un changement.
    pub fn poke(&self) {
        self.cv.notify_all()
    }
    /// Dort au plus `d`, ou jusqu'à ce que `until` soit vrai après un `poke`.
    pub fn pause(&self, d: std::time::Duration, until: impl Fn(&Data) -> bool) {
        let _ = self.cv.wait_timeout_while(self.get(), d, |x| !until(x));
    }
    /// Cache tout, ou remontre tout. KWin et la barre l'apprennent aussitôt.
    pub fn hush(&self, on: bool) {
        self.update(|d| std::mem::replace(&mut d.zen, on) != on);
        self.poke()
    }
    pub fn wake(&self) {
        if let Some(w) = self.wake.get() {
            w();
        }
    }
    /// Modifie l'état, et ne réveille l'interface que si `f` signale un changement.
    pub fn update(&self, f: impl FnOnce(&mut Data) -> bool) {
        let changed = f(&mut self.get());
        if changed {
            self.wake();
        }
    }
    /// Un fichier choisi dans Dolphin ou tapé : l'encoche le prend comme un dépôt.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn hold(self: &Arc<Self>, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        if files.iter().any(|p| !p.exists()) {
            self.toast("Ce fichier n'est plus là");
            return;
        }
        let one = files.clone();
        self.update(|d| {
            crate::shelf::put(self, d, one, None);
            std::sync::Arc::make_mut(&mut d.shelf).call = true;
            true
        });
        if files.len() == 1 && crate::grab::archive(&files[0]) {
            crate::grab::offer(self, files);
        }
        self.poke();
    }
    /// Un ordre venu d'un raccourci ou d'une autre Lucarne.
    pub fn order(self: &Arc<Self>, c: Cmd) {
        if c == Cmd::Stir {
            return crate::agents::stir(self);
        }
        self.update(|d| {
            d.cmds.push(c);
            true
        })
    }
    /// Une copie faite n'importe où entre dans l'historique, sauf une clé de connexion.
    pub fn copied(self: &Arc<Self>, c: ClipEntry) {
        let mut twice = None;
        let mut caught = false;
        let paths = c.clone();
        self.update(|d| {
            if let ClipEntry::Text(t) = &c
                && (crate::vault::catch(self, d, t) || crate::agendas::catch(self, d, t))
            {
                caught = true;
                return true;
            }
            // Ce que Lucarne copie elle-même n'est pas une demande, et ce qui est déjà noté n'est plus à noter.
            // Le même chemin sert une copie du PC et celle que KDE Connect pose depuis le téléphone.
            d.plan = c
                .as_text()
                .filter(|t| d.own_copy.as_deref() != Some(t))
                .and_then(|t| crate::meant::read(t, Local::now()))
                .filter(|m| match m {
                    crate::meant::Meant::Agenda(p) => {
                        let mut all = d.store.events.iter().chain(d.agenda.iter());
                        !all.any(|e| !e.all_day && e.at == p.at)
                    }
                    _ => true,
                })
                .map(|m| (m, Instant::now()));
            // Ce que Lucarne vient de poser elle-même n'est pas une demande.
            let ours = c
                .as_text()
                .is_some_and(|t| d.own_copy.as_deref() == Some(t));
            if !ours && crate::twice::paired(d.clips.front(), d.last_copy, &c) {
                twice = c.as_text().map(|t| (t.to_owned(), d.plan.is_some()));
                // Une troisième copie ne redemande pas.
                d.last_copy = None
            } else {
                d.last_copy = Some(Instant::now())
            }
            d.clips.retain(|x| *x != c);
            d.clips.push_front(c);
            d.clips.truncate(60);
            true
        });
        if let Some((t, dated)) = twice {
            crate::twice::ask(self, t, dated)
        }
        // Un chemin copié, c'est déjà le fichier : il passe dans la main, prêt à glisser.
        if !caught {
            self.take_paths(&paths);
        }
    }
    /// Les fichiers d'une copie, s'ils sont encore là. Un chemin réseau ou un lot déjà en main ne change rien.
    /// Un dossier seul propose de l'ouvrir.
    fn take_paths(self: &Arc<Self>, c: &ClipEntry) {
        let ours = c
            .as_text()
            .is_some_and(|t| self.get().own_copy.as_deref() == Some(t));
        if ours {
            return;
        }
        let files = crate::grab::from_clip(c);
        if files.is_empty() {
            let Some(dir) = crate::grab::folder_in(c) else {
                return;
            };
            let held = self.get().got.clone();
            if held
                .as_ref()
                .is_some_and(|g| crate::grab::already(g, std::slice::from_ref(&dir)))
            {
                return;
            }
            self.update(|d| {
                d.plan = None;
                true
            });
            crate::grab::offer_dir(self, dir);
            return;
        }
        let held = self.get().got.clone();
        if held
            .as_ref()
            .is_some_and(|g| crate::grab::already(g, &files))
        {
            return;
        }
        self.update(|d| {
            d.plan = None;
            true
        });
        crate::grab::offer(self, files);
    }
    /// Lucarne montre ces notifications, ou la personne les range : leur bulle ne reste pas à l'écran en double.
    pub fn unbubble(&self, asked: bool, which: impl Fn(&Notif) -> bool) {
        let mut v = vec![];
        for n in self.get().notifs.iter_mut().filter(|n| which(n)) {
            if let (Some(id), Some(l)) = (n.bubble(asked), n.link.as_mut()) {
                l.id = 0;
                v.push(id)
            }
        }
        if !v.is_empty() {
            self.act(Action::Unbubble(v))
        }
    }
    pub fn act(&self, a: Action) {
        if let Action::Volume(v) = a {
            crate::haptic::turn(v)
        }
        if let Some(tx) = self.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(a);
        }
    }
    pub fn toast(&self, s: impl Into<String>) {
        let s = s.into();
        self.update(|d| {
            d.toast = Some((s, Instant::now()));
            true
        });
    }
    /// Épingle une image (quatre au plus ; la cinquième remplace la plus ancienne).
    pub fn pin(self: &Arc<Self>, p: crate::pin::Pin) {
        let replaced = {
            let mut d = self.get();
            let replaced = d.pins.len() >= crate::pin::MAX_PINS;
            while d.pins.len() >= crate::pin::MAX_PINS {
                d.pins.remove(0);
            }
            d.pins.push(p);
            d.pins_rev = d.pins_rev.wrapping_add(1);
            replaced
        };
        self.wake();
        if replaced {
            self.toast("4 images épinglées au plus : la plus ancienne a été remplacée");
        }
    }
    /// Retire une image épinglée sans rien écrire sur le disque.
    pub fn unpin(self: &Arc<Self>, id: u64) {
        self.update(|d| {
            let n = d.pins.len();
            d.pins.retain(|p| p.id != id);
            if d.pins.len() != n {
                d.pins_rev = d.pins_rev.wrapping_add(1);
                true
            } else {
                false
            }
        });
    }
    /// Dit ce qui vient d'être fait, et laisse quelques secondes pour revenir dessus.
    pub fn offer(&self, s: impl Into<String>, b: Back) {
        let s = s.into();
        self.update(|d| {
            let now = Instant::now();
            (d.toast, d.back) = (Some((s, now)), Some((now, b)));
            true
        });
    }
    /// Revient sur la dernière chose faite, si le message qui le propose est encore là.
    pub fn undo(self: &Arc<Self>) -> bool {
        let b = {
            let mut d = self.get();
            if !d.undoable() {
                return false;
            }
            d.toast = None;
            d.back.take()
        };
        let Some((_, b)) = b else { return false };
        match b {
            Back::Todo(t) => {
                let mut d = self.get();
                if let Some(x) = d.store.todos.iter_mut().find(|x| x.done && x.text == t) {
                    x.done = false
                }
            }
            Back::Added(t) => {
                let mut d = self.get();
                if let Some(i) = d.store.todos.iter().position(|x| !x.done && x.text == t) {
                    d.store.todos.remove(i);
                }
            }
            Back::Note(i, t) => {
                let mut d = self.get();
                let v = d.store.notes.get_or_insert_default();
                v.insert(i.min(v.len()), t)
            }
            Back::Noted(t) => {
                if let Some(v) = &mut self.get().store.notes {
                    v.retain(|n| *n != t)
                }
            }
            Back::Clips(v) => {
                let mut d = self.get();
                // Ce qui a été copié depuis reste devant.
                let new: Vec<_> = d.clips.iter().filter(|c| !v.contains(c)).cloned().collect();
                d.clips = new.into_iter().chain(v).take(60).collect()
            }
            Back::Notifs(v) => {
                let mut d = self.get();
                let new: Vec<_> = d
                    .notifs
                    .iter()
                    .filter(|c| !v.contains(c))
                    .cloned()
                    .collect();
                d.notifs = new.into_iter().chain(v).collect()
            }
            Back::Stash(v) => {
                let mut d = self.get();
                let new: Vec<_> = d
                    .store
                    .stash
                    .iter()
                    .filter(|c| !v.contains(c))
                    .cloned()
                    .collect();
                d.store.stash = new.into_iter().chain(v).take(STASH).collect()
            }
            Back::Agenda(b) => crate::agendas::undo(self, b),
        }
        self.save_soon();
        self.toast("C'est annulé");
        true
    }
    /// Change des réglages. Seuls ceux qui bougent partent vers le fichier, écrit à part : rien n'attend le disque ici.
    pub fn set(&self, f: impl FnOnce(&mut Config)) {
        let mut d = self.get();
        let mut c = d.cfg.clone();
        f(&mut c);
        if c == d.cfg {
            return;
        }
        if c.roots != d.cfg.roots {
            d.index_at = None
        }
        if let Some(x) = &self.file {
            x.push(&d.cfg, &c)
        }
        #[cfg(windows)]
        if d.cfg.hide_taskbar != c.hide_taskbar {
            crate::sys::hurry()
        }
        d.cfg = c;
        // Un service peut attendre ce réglage pour commencer ou s'arrêter.
        self.poke()
    }
    /// Reprend ce qu'un autre programme de Lucarne a écrit. Faux : le fichier a bougé entre-temps, à relire.
    pub fn reread(&self) -> bool {
        let Some(x) = &self.file else { return true };
        let (turn, new) = x.read();
        let mut done = true;
        self.update(|d| {
            let Some(c) = x.merge(turn, new) else {
                done = false;
                return false;
            };
            #[cfg(windows)]
            if d.cfg.hide_taskbar != c.hide_taskbar {
                crate::sys::hurry()
            }
            if d.cfg == c {
                return false;
            }
            if d.cfg.roots != c.roots {
                d.index_at = None
            }
            d.cfg = c;
            self.poke();
            true
        });
        done
    }
    pub fn config_mtime(&self) -> Option<std::time::SystemTime> {
        self.file.as_ref()?.mtime()
    }
    /// Avant de quitter : ce qui attendait d'être écrit l'est.
    pub fn flush(&self) {
        let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let late = LATE.swap(false, std::sync::atomic::Ordering::SeqCst);
        drop(turn);
        if late {
            self.save_store();
        }
        if let Some(x) = &self.file {
            x.last();
        }
    }
    /// La même chose au milieu d'une panne : le fil qui tombe tient peut-être l'état, alors un autre s'en charge et on
    /// ne l'attend pas longtemps.
    pub fn rescue(self: &Arc<Self>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let s = self.clone();
        let go = std::thread::Builder::new().spawn(move || {
            s.flush();
            let _ = tx.send(());
        });
        if go.is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(1));
        }
    }
    pub fn save_store(&self) -> bool {
        // Une démonstration ou un essai ne touche jamais aux vraies données.
        if self.file.is_none() {
            return true;
        }
        // Chacun son tour, et la copie se prend à son tour : une vieille n'écrase jamais une plus récente.
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        LATE.store(false, std::sync::atomic::Ordering::SeqCst);
        let s = self.get().store.clone();
        let done = save(&store_path(), &s);
        // Une fois suffit : chaque frappe échouerait de la même façon. Un fichier illisible a déjà son message.
        if !LOST.swap(!done, std::sync::atomic::Ordering::SeqCst) && !done && !shut(&store_path()) {
            self.toast(
                "Tes derniers changements ne s'enregistrent pas : ton disque est peut-être plein",
            )
        }
        done
    }
    /// La même chose, sans que l'écran attende le disque.
    pub fn save_soon(self: &Arc<Self>) {
        // Déjà demandée : elle emportera aussi ce changement-ci.
        if self.file.is_none() || LATE.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let s = self.clone();
        crate::services::spawn("garder", move || {
            use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
            static AGAIN: AtomicBool = AtomicBool::new(false);
            if s.save_store() || AGAIN.swap(true, SeqCst) {
                return;
            }
            // Le disque se videra peut-être : un seul fil réessaie, sans attendre le prochain changement.
            while LOST.load(SeqCst) {
                std::thread::sleep(std::time::Duration::from_secs(30));
                s.save_store();
            }
            AGAIN.store(false, SeqCst)
        })
    }
    /// Les notes, tâches et rendez-vous n'ont pas pu être lus au lancement : on le dit, et on réessaie jusqu'à les retrouver.
    /// Rien ne s'écrit entre-temps.
    pub fn recover(self: &Arc<Self>) {
        let p = store_path();
        if self.file.is_none() || !shut(&p) {
            return;
        }
        let s = self.clone();
        crate::services::spawn("retrouver", move || {
            let mut nap = 3;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(nap));
                if let Some(old) = fetch::<Store>(&p) {
                    s.update(|d| {
                        let new = std::mem::take(&mut d.store);
                        d.store = old.with_notes(&data_dir().join("notes.json")).join(new);
                        true
                    });
                    s.save_soon();
                    return s.toast("Tes notes et tes tâches sont revenues");
                }
                if nap == 3 {
                    s.toast("Tes notes sont illisibles pour l'instant : rien n'est effacé, Lucarne réessaie")
                }
                nap = (nap * 2).min(60)
            }
        })
    }
}
/// La dernière écriture des notes a échoué.
static LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TURN: Mutex<()> = Mutex::new(());
static LATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn store_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_default()
        .join("lucarne/store.json")
}
pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join("lucarne")
}
/// Les fichiers qui existent mais n'ont pas pu être lus (droits, disque pas prêt) : les écrire effacerait ce qu'ils portent.
static SHUT: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
fn shut(p: &Path) -> bool {
    let l = SHUT.lock().unwrap_or_else(|e| e.into_inner());
    l.iter().any(|x| x == p)
}
pub fn load<T: Default + serde::de::DeserializeOwned>(p: &Path) -> T {
    fetch(p).unwrap_or_default()
}
/// Le contenu du fichier, ou un neuf s'il n'y en a pas. Rien s'il est là sans se laisser lire : il ne sera pas écrasé.
fn fetch<T: Default + serde::de::DeserializeOwned>(p: &Path) -> Option<T> {
    let r = match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).or_else(|e| {
            // Abîmé : mis de côté sous un nom libre, une copie d'avant ne se perd pas non plus.
            let to = (0..)
                .map(|i| match i {
                    0 => p.with_extension("json.bak"),
                    i => p.with_extension(format!("json.bak{i}")),
                })
                .find(|f| !f.exists())
                .unwrap_or_else(|| p.with_extension("json.bak"));
            eprintln!(
                "lucarne : {} illisible ({e}), gardé dans {}",
                p.display(),
                to.display()
            );
            std::fs::rename(p, to).map(|_| T::default())
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    };
    let mut l = SHUT.lock().unwrap_or_else(|e| e.into_inner());
    l.retain(|x| x != p);
    r.inspect_err(|e| {
        eprintln!("lucarne : {} ne se lit pas ({e})", p.display());
        l.push(p.into())
    })
    .ok()
}
/// La date d'un fichier. Rien si elle sort du calendrier : un disque abîmé en donne de folles.
pub fn dated(t: std::time::SystemTime) -> Option<DateTime<Local>> {
    let (s, n) = match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => (i64::try_from(d.as_secs()).ok()?, d.subsec_nanos()),
        Err(e) => (-i64::try_from(e.duration().as_secs()).ok()?, 0),
    };
    // Une marge d'un jour : l'heure d'ici peut dépasser la dernière que l'on sache écrire.
    DateTime::from_timestamp(s.checked_add(86_400)?, 0)?;
    DateTime::from_timestamp(s.checked_sub(86_400)?, 0)?;
    Some(DateTime::from_timestamp(s, n)?.with_timezone(&Local))
}
/// Écriture atomique : fichier temporaire puis renommage. Son nom n'appartient qu'à cette écriture : deux à la fois ne se
/// volent pas leur brouillon. Notes, réglages ou adresses : les autres comptes de l'ordinateur n'ont rien à y lire.
pub fn save<T: Serialize>(p: &Path, v: &T) -> bool {
    if shut(p) {
        return false;
    }
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let tmp = p.with_extension(format!(
        "tmp{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    // Un brouillon laissé par un plantage, sous le même numéro, laisse la place.
    let _ = (
        p.parent().map(std::fs::create_dir_all),
        std::fs::remove_file(&tmp),
    );
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    // Fermé aux autres dès sa création : le secret n'est jamais lisible, même un instant.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let done = serde_json::to_vec_pretty(v)
        .map_err(std::io::Error::from)
        .and_then(|b| std::io::Write::write_all(&mut o.open(&tmp)?, &b))
        .and_then(|_| std::fs::rename(&tmp, p));
    if let Err(e) = &done {
        let _ = std::fs::remove_file(&tmp);
        eprintln!("lucarne : écriture impossible de {} ({e})", p.display());
    }
    done.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn ecrit_pour_soi_seul() {
        use std::os::unix::fs::PermissionsExt;
        let f = std::env::temp_dir().join(format!("lucarne-prive-{}.json", std::process::id()));
        std::fs::write(&f, "{}").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(save(&f, &1));
        let mode = std::fs::metadata(&f).unwrap().permissions().mode();
        let _ = std::fs::remove_file(f);
        assert_eq!(mode & 0o777, 0o600);
    }
    #[test]
    fn dates_folles() {
        use std::time::{Duration, UNIX_EPOCH};
        assert!(dated(UNIX_EPOCH + Duration::from_secs(1_700_000_000)).is_some());
        assert!(dated(UNIX_EPOCH - Duration::from_secs(86_400)).is_some());
        for s in [9_000_000_000_000, i64::MAX as u64] {
            if let Some(t) = UNIX_EPOCH.checked_add(Duration::from_secs(s)) {
                assert!(dated(t).is_none(), "{s}")
            }
        }
    }
    /// Un chemin copié vers un autre ordinateur n'est jamais ouvert de lui-même.
    #[test]
    fn jamais_un_chemin_d_ailleurs() {
        let on = |s: &str| ClipEntry::from(s).thumb_path().is_some();
        let here = if cfg!(windows) {
            "C:\\x\\a.png"
        } else {
            "/x/a.png"
        };
        assert!(on(here));
        for s in [
            "\\\\serveur\\p\\a.png",
            "//serveur/p/a.png",
            "file:////serveur/p/a.png",
            "\\/serveur/p/a.png",
        ] {
            assert!(!on(s), "{s}")
        }
    }
    /// Les brouillons de l'ancien bloc-notes deviennent des notes, une fois ; les vrais fichiers restent des fichiers.
    #[test]
    fn notes_reprises() {
        let f = std::env::temp_dir().join(format!("lucarne-notes-{}.json", std::process::id()));
        let old = r#"{"docs":[{"path":null,"text":"Courses\n- lait"},{"path":"/a.txt","text":"déjà rangé"},{"path":"/b.txt","text":"pas enregistré","dirty":true},{"text":"  "}],"cur":0}"#;
        assert!(std::fs::write(&f, old).is_ok());
        let has = |s: &Store, want: &[&str]| s.notes.as_deref().unwrap_or_default() == want;
        let mut s = Store::default().with_notes(&f);
        assert!(has(&s, &["Courses\n- lait", "pas enregistré"]));
        // Ce qu'on y envoie fait sa propre note, sans grossir une autre ni se répéter.
        for x in ["Une idée\n", "Une", "Une idée", "  "] {
            s.jot(x)
        }
        assert!(has(
            &s,
            &["Une idée", "Une", "Courses\n- lait", "pas enregistré"]
        ));
        // Tout supprimé, rien ne revient, même après un redémarrage.
        s.notes = Some(vec![]);
        let b = serde_json::to_vec(&s).unwrap_or_default();
        let s = serde_json::from_slice::<Store>(&b).unwrap_or_default();
        assert!(has(&s.with_notes(&f), &[]));
        // La note unique d'avant devient la première, et l'ancien bloc-notes ne s'y ajoute pas.
        let one = serde_json::from_str::<Store>(r#"{"note":"A\n\nB"}"#).unwrap_or_default();
        assert!(has(&one.with_notes(&f), &["A\n\nB"]));
        assert_eq!(std::fs::read_to_string(&f).ok().as_deref(), Some(old));
        let _ = std::fs::remove_file(f);
    }
    /// Un fichier qui existe sans se laisser lire n'est jamais écrasé, et revient avec ce qui a été ajouté entre-temps.
    #[test]
    fn notes_illisibles_jamais_ecrasees() {
        let d = std::env::temp_dir().join(format!("lucarne-illisible-{}", std::process::id()));
        let f = d.join("store.json");
        // Un dossier à sa place : illisible même pour un essai lancé en administrateur.
        assert!(std::fs::create_dir_all(&f).is_ok());
        assert!(fetch::<Store>(&f).is_none() && shut(&f));
        assert!(!save(&f, &Store::default()), "rien ne s'écrit par-dessus");
        let _ = std::fs::remove_dir(&f);
        let old = r#"{"todos":[{"text":"pain","done":false}],"notes":["A"]}"#;
        assert!(std::fs::write(&f, old).is_ok());
        assert!(!save(&f, &Store::default()), "pas avant de l'avoir relu");
        let mut new = Store::default();
        new.jot("B");
        let s = fetch::<Store>(&f).unwrap_or_default().join(new);
        assert_eq!(s.notes.as_deref(), Some(&["B".into(), "A".into()][..]));
        assert_eq!(s.todos.len(), 1);
        assert!(!shut(&f) && save(&f, &s));
        // Deux fichiers abîmés de suite : le second ne remplace pas la copie du premier.
        for x in ["{un", "{deux"] {
            assert!(std::fs::write(&f, x).is_ok());
            assert!(fetch::<Store>(&f).is_some());
        }
        let bak = |n: &str| std::fs::read_to_string(d.join(n)).unwrap_or_default();
        assert_eq!(
            (bak("store.json.bak"), bak("store.json.bak1")),
            ("{un".into(), "{deux".into())
        );
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn detection_media_live() {
        let with_len = |len: f64| Media {
            title: "Flux".into(),
            len,
            ..Default::default()
        };
        // Un film dont le lecteur tait la durée n'est pas un direct, et n'a pas de barre pour autant.
        for len in [
            0.0,
            -10.0,
            f64::NAN,
            f64::INFINITY,
            i64::MAX as f64 / 1e6,
            86_401.0,
        ] {
            assert!(!with_len(len).is_live() && with_len(len).valid_len().is_none());
        }
        let said = |title: &str, player: &str, url: &str, len: f64| {
            Media {
                title: title.into(),
                player: player.into(),
                url: url.into(),
                len,
                ..Default::default()
            }
            .is_live()
        };
        for t in [
            "🔴 Lofi",
            "France 24 – LIVE",
            "Match [Live]",
            "Lancement Ariane - En direct",
            "DIRECT : la cérémonie",
            "lofi hip hop radio - beats",
            "Live | Assemblée",
            "En direct de Lyon",
        ] {
            assert!(said(t, "chromium", "", 0.0), "{t}");
            assert!(
                !said(t, "chromium", "", 300.0),
                "{t} : une durée, donc pas un direct"
            );
        }
        for t in [
            "Live Free or Die Hard",
            "Contact direct",
            "Dune",
            "They Live",
            "Alive",
            "Le Directeur",
            "LIVE FREE OR DIE HARD",
            "Radio Days",
            "En direction de Paris",
            "Lien direct",
        ] {
            assert!(!said(t, "nuvio", "", 0.0), "{t}")
        }
        assert!(said(
            "Partie du soir",
            "firefox",
            "https://www.twitch.tv/quelquun",
            0.0
        ));
        assert!(said(
            "Partie du soir - Twitch",
            "chromium",
            "",
            f64::INFINITY
        ));
        assert!(said(
            "FIP",
            "org.mpris.MediaPlayer2.de.haeckerfelix.Shortwave",
            "",
            0.0
        ));
        assert_eq!(with_len(215.0).valid_len(), Some(215.0));
        for (t, want) in [
            ("France 24 – LIVE", "France 24"),
            ("Partie du soir - Twitch", "Partie du soir"),
            ("DIRECT : la cérémonie", "la cérémonie"),
            ("🔴 LIVE - Lofi", "Lofi"),
            ("LIVE", "LIVE"),
            ("Orphée - Acte 2", "Orphée - Acte 2"),
        ] {
            assert_eq!(without_live(t), want)
        }
        let by = |artist: &str, player: &str| Media {
            title: "Nocturne".into(),
            artist: artist.into(),
            player: player.into(),
            ..Default::default()
        };
        assert!(!by("Live", "chromium").is_live() && !by("Radiohead", "chromium").is_live());
        assert!(by("Radio Nova", "firefox").is_live());
        // Seule la fenêtre dit Twitch, et seulement celle du navigateur qui joue.
        let win = |app: &str, title: &str| Win {
            app: app.into(),
            title: title.into(),
            ..Default::default()
        };
        let twitch = [win("firefox", "quelquun - Twitch — Mozilla Firefox")];
        assert!(by("", "firefox").on_air(&twitch));
        assert!(!by("", "nuvio").on_air(&twitch) && !by("", "chromium").on_air(&twitch));
        assert!(!by("", "firefox").on_air(&[win("firefox", "Nuvio — Mozilla Firefox")]));
    }
    /// Sans demande explicite, une bulle cliquable ou à boutons reste pour garder l'action de l'application.
    #[test]
    fn bulle_gardee_si_action() {
        let notif = |id: u32, stays: bool, click: bool, buttons: bool| Notif {
            title: "Alerte".into(),
            body: String::new(),
            at: Local::now(),
            code: None,
            app: "App".into(),
            mail: None,
            link: Some(Origin {
                id,
                stays,
                click,
                buttons,
                ..Default::default()
            }),
        };
        assert_eq!(notif(1, true, false, false).bubble(false), Some(1));
        assert_eq!(notif(2, true, true, false).bubble(false), None);
        assert_eq!(notif(2, true, true, false).bubble(true), Some(2));
        assert_eq!(notif(3, true, false, true).bubble(false), None);
        assert_eq!(notif(3, true, false, true).bubble(true), Some(3));
        assert_eq!(notif(4, false, false, false).bubble(false), None);
        assert_eq!(notif(0, true, false, false).bubble(true), None);
    }
}
