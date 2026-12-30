//! Les agendas : un compte relié (iCloud, Google), qu'on lit et modifie ; un lien iCal, qu'on lit seulement ; un fichier importé.
//! Un lien vaut un mot de passe : il vit dans son propre fichier et n'apparaît jamais dans un message. Celui d'un compte est au
//! trousseau du système.
use crate::{
    caldav::{Client, Fault, Who},
    ics,
    services::spawn,
    state::*,
    sys::keyring,
};
use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io::Read as _,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(15 * 60);
/// Calendrier ouvert : relu s'il a plus de cinq minutes.
const STALE: Duration = Duration::from_secs(5 * 60);
const HUES: [u16; 6] = [250, 150, 55, 320, 20, 200];

/// Un compte relié. Son secret est au trousseau.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Account {
    pub who: Who,
    pub user: String,
}
impl Account {
    fn id(&self) -> String {
        // Chez Google, deux sortes de secrets : l'un ne doit pas prendre la place de l'autre.
        let kind = if self.who == Who::GoogleKey {
            " mdp"
        } else {
            ""
        };
        format!("{}{kind} {}", self.who.name(), self.user)
    }
}
/// Le tiroir du trousseau où vont ces secrets.
const SAFE: &str = "agenda";
/// Devant le nom d'un fichier importé, là où les autres ont une adresse.
const FILE: &str = "fichier:";
/// Durée d'un rendez-vous dont on n'a dit que le début.
pub const LONG: i64 = 60;

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
pub struct Feed {
    pub name: String,
    pub url: String,
    pub on: bool,
    pub hue: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
    #[serde(default)]
    pub write: bool, // le compte permet d'y écrire
    #[serde(default)]
    pub main: bool, // les nouveaux rendez-vous y vont
}
impl Feed {
    /// Ce qu'on y change change vraiment là-bas.
    pub fn writes(&self) -> bool {
        self.write && self.account.is_some()
    }
    pub fn file(&self) -> bool {
        self.url.starts_with(FILE)
    }
    /// D'où il vient.
    pub fn from(&self) -> &'static str {
        self.account
            .as_ref()
            .map_or_else(|| source(&self.url), |a| a.who.name())
    }
    /// La page où modifier à la main ce que Lucarne ne peut que lire.
    pub fn page(&self, day: NaiveDate) -> Option<String> {
        match self.from() {
            "Google" => Some(format!(
                "https://calendar.google.com/calendar/u/0/r/day/{}",
                day.format("%Y/%-m/%-d")
            )),
            "iCloud" => Some("https://www.icloud.com/calendar".into()),
            "Outlook" => Some("https://outlook.live.com/calendar".into()),
            _ => None,
        }
    }
    /// Son nom, ou à défaut d'où il vient.
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            self.from()
        } else {
            &self.name
        }
    }
    pub fn key(&self) -> u64 {
        hash(&self.url)
    }
}
/// Le service derrière une adresse, tel qu'on l'appelle.
pub fn source(url: &str) -> &'static str {
    if url.starts_with(FILE) {
        return "Fichier importé";
    }
    let host = url
        .split("://")
        .nth(1)
        .and_then(|u| u.split(['/', ':']).next())
        .unwrap_or_default();
    [
        ("google.com", "Google"),
        ("icloud.com", "iCloud"),
        ("office365.com", "Outlook"),
        ("live.com", "Outlook"),
    ]
    .into_iter()
    .find(|(h, _)| host == *h || host.strip_suffix(h).is_some_and(|x| x.ends_with('.')))
    .map_or("Agenda", |x| x.1)
}
/// Les deux agendas que presque tout le monde a : où trouver leur adresse.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Guide {
    Google,
    Apple,
}
impl Guide {
    /// La page où l'adresse se trouve : la liste des agendas est à gauche.
    pub fn url(self) -> &'static str {
        match self {
            Guide::Google => "https://calendar.google.com/calendar/u/0/r",
            Guide::Apple => "https://www.icloud.com/calendar",
        }
    }
    /// Le chemin, puis quoi faire de ce qu'on a copié.
    pub fn steps(self) -> [&'static str; 2] {
        match self {
            Guide::Google => [
                "À gauche, passe la souris sur ton agenda → ⋮ → Paramètres et partage → tout en bas, copie l'Adresse secrète au format iCal.",
                "Reviens la coller ici. Ne la donne à personne : elle ouvre ton agenda sans mot de passe.",
            ],
            Guide::Apple => [
                "À gauche, passe la souris sur le nom de ton calendrier (ex. Personnel) pour faire apparaître l'icône de partage à droite → coche Calendrier public → Copier le lien.",
                "Reviens le coller ici. Qui a ce lien peut lire ce calendrier.",
            ],
        }
    }
}
/// La page où créer le mot de passe réservé à Lucarne.
pub fn key_page(who: Who) -> &'static str {
    match who {
        Who::Apple => "https://account.apple.com/account/manage",
        Who::Google | Who::GoogleKey => "https://myaccount.google.com/apppasswords",
    }
}

/// Un rendez-vous écrit ici, en route vers son agenda.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Send {
    pub to: u64,
    pub uid: String,
}
/// Une suppression en route. `once` : cette fois-là seulement, pas toute la série.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Gone {
    pub feed: u64,
    pub href: String,
    pub title: String,
    pub once: Option<DateTime<Local>>,
    pub quiet: bool, // annulé avant d'être sûr qu'il soit parti : réessayé sans rien dire
    #[serde(skip, default = "Instant::now")]
    pub hold: Instant, // pas avant : le temps de changer d'avis
}
/// Un changement en route : le nom, et l'heure si elle bouge.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Edit {
    pub feed: u64,
    pub href: String,
    pub was: Event,
    pub title: String,
    pub at: DateTime<Local>,
    pub end: Option<DateTime<Local>>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(skip, default = "Instant::now")]
    pub hold: Instant,
}
/// Ce que devient un rendez-vous.
#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub title: String,
    pub at: DateTime<Local>,
    pub end: Option<DateTime<Local>>,
    pub all_day: bool,
}
impl New {
    /// Quand il tombe, comme on le dit.
    pub fn when(&self, now: DateTime<Local>) -> String {
        if self.all_day {
            format!("{}, journée", the_day(self.at, now))
        } else {
            when(self.at, self.end, now)
        }
    }
}
impl Edit {
    fn of(&self, feed: u64, e: &Event) -> bool {
        self.feed == feed && self.href == e.href
    }
    /// Le rendez-vous tel qu'il sera.
    fn on(&self, e: &Event) -> Event {
        Event {
            title: self.title.clone(),
            at: self.at,
            end: self.end,
            all_day: self.all_day,
            ..e.clone()
        }
    }
}
/// Ce que fait « Annuler », dans l'agenda.
#[derive(Clone)]
pub enum Back {
    Added(Event),
    Erased(Vec<Event>, Option<Gone>), // toutes les fois d'une série
    Swapped(Box<(Event, Event)>),     // avant, après : il n'est que dans Lucarne
    Edited(u64, String),
}
impl Gone {
    fn hits(&self, feed: u64, e: &Event) -> bool {
        self.feed == feed && self.href == e.href && self.once.is_none_or(|a| a == e.at)
    }
}
/// Ce que l'assistant attend de voir copié. Rien d'autre n'est regardé, et rien ne l'est quand il est fermé.
#[derive(Clone, PartialEq)]
pub enum Want {
    Key(Who, String), // le mot de passe pour application de ce compte
    Address,          // l'adresse d'un agenda
}
/// Où en est l'assistant qui relie un agenda.
#[derive(Clone, Default)]
pub struct Link {
    pub busy: bool,
    pub err: Option<String>,
    pub done: Option<Done>,
    pub want: Option<(Want, Instant)>,
    pub turn: u64, // change à chaque essai : un vieil essai n'a plus rien à dire
}
impl Link {
    /// Un essai commence. En cas de refus, un autre mot de passe copié est essayé à son tour : ce qu'on attend reste attendu.
    fn begin(&mut self) -> u64 {
        *self = Link {
            busy: true,
            turn: self.turn + 1,
            want: self.want.take(),
            ..Default::default()
        };
        self.turn
    }
}
/// Ce qui vient d'arriver : une phrase, et les agendas en question.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Done {
    pub say: String,
    pub feeds: Vec<u64>,
}
/// Au-delà, la personne est passée à autre chose.
const WANT: Duration = Duration::from_secs(20 * 60);

/// Où en est la lecture d'un agenda.
#[derive(Clone, Default)]
pub struct Read {
    pub at: Option<DateTime<Local>>,
    pub err: Option<String>,
    pub busy: bool,
}
/// Derniers rendez-vous lus, pour les montrer dès le lancement et sans connexion.
#[derive(Serialize, Deserialize)]
struct Kept {
    key: u64,
    at: DateTime<Local>,
    events: Vec<Event>,
}

fn feeds_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_default()
        .join("lucarne/agendas.json")
}
fn kept_path() -> PathBuf {
    data_dir().join("agendas-lus.json")
}
pub fn load_feeds() -> Vec<Feed> {
    load(&feeds_path())
}
fn hash(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Une couleur que les autres n'ont pas.
fn fresh_hue(v: &[Feed]) -> u16 {
    HUES.into_iter()
        .find(|h| v.iter().all(|f| f.hue != *h))
        .unwrap_or(HUES[v.len() % HUES.len()])
}
/// La couleur suivante de la palette.
pub fn next_hue(h: u16) -> u16 {
    let i = HUES.iter().position(|x| *x == h).map_or(0, |i| i + 1);
    HUES[i % HUES.len()]
}
/// Vérifie une adresse collée, et dit quoi faire quand ce n'est pas la bonne.
pub fn check(raw: &str) -> Result<String, String> {
    let u = raw.trim();
    let low = u.to_ascii_lowercase();
    let u = if low.starts_with("webcal://") {
        format!("https://{}", &u[9..])
    } else if low.starts_with("webcals://") {
        format!("https://{}", &u[10..])
    } else {
        u.to_owned()
    };
    if u.contains(char::is_whitespace)
        || !u.to_ascii_lowercase().starts_with("https://")
        || u.len() < 12
    {
        return Err("Il faut une adresse qui commence par https:// ou webcal://".into());
    }
    if u.contains("calendar.google.com") && !u.contains("/ical/") {
        return Err("C'est l'adresse de la page. Descends tout en bas, jusqu'à l'« Adresse secrète au format iCal »".into());
    }
    if u.contains("calendar.google.com") && u.contains("/public/") {
        return Err("C'est l'adresse publique, qui ne marche pas pour un agenda privé. Copie l'« Adresse secrète », juste en dessous".into());
    }
    if source(&u) == "iCloud" && !u.contains("/published/") {
        return Err("C'est l'adresse de la page. Il faut le lien du « Calendrier public », qui commence par webcal://".into());
    }
    Ok(u)
}
pub fn add(s: &S, raw: &str) -> Result<Done, String> {
    // L'adresse n'a rien à faire dans l'historique du presse-papiers, même refusée.
    unclip(s, raw);
    let url = check(raw)?;
    // Lu une fois avant d'être annoncé : un lien qui ne mène à rien se dit tout de suite. Les essais ne sortent pas du PC.
    let name = if cfg!(test) || s.get().feeds.iter().any(|f| f.url == url) {
        String::new()
    } else {
        refresh(&agent(), &url, &mut Live::new(0, 0, true, true))
            .map_err(|e| match e.split_once(", nouvel essai") {
                Some((e, _)) => format!("{e}. Vérifie ta connexion, puis copie le lien à nouveau"),
                None => e.replace(
                    "Réinitialisée, peut-être : colle la nouvelle",
                    "Copie-la à nouveau sur le site",
                ),
            })?
            .unwrap_or_default()
    };
    let mut d = s.get();
    if d.feeds.iter().any(|f| f.url == url) {
        return Err("Cet agenda est déjà là".into());
    }
    let hue = fresh_hue(&d.feeds);
    let f = Feed {
        name,
        url,
        on: true,
        hue,
        ..Default::default()
    };
    let done = Done {
        say: format!("Agenda {} ajouté", f.from()).replace("Agenda Agenda", "Agenda"),
        feeds: vec![f.key()],
    };
    d.feeds.push(f);
    drop(d);
    changed(s);
    wipe(raw);
    Ok(done)
}
/// Retire un secret de l'historique du presse-papiers.
fn unclip(s: &S, t: &str) {
    s.get()
        .clips
        .retain(|c| c.as_text().is_none_or(|x| x.trim() != t.trim()))
}
/// Il a servi : le presse-papiers du système l'oublie aussi, sauf si autre chose y a été copié depuis.
fn wipe(t: &str) {
    if !cfg!(test) {
        crate::vault::forget(t.trim())
    }
}
/// Commence à attendre une copie, ou cesse.
pub fn wait_for(s: &S, w: Option<Want>) {
    let mut d = s.get();
    d.link.err = None;
    d.link.want = w.map(|w| (w, Instant::now()))
}
/// L'assistant est ouvert, et attend justement ce texte : il se sert, et la copie n'entre pas dans l'historique.
pub fn catch(s: &S, d: &mut Data, t: &str) -> bool {
    let Some((want, _)) = d.link.want.clone().filter(|w| w.1.elapsed() < WANT) else {
        return false;
    };
    let text = zeroize::Zeroizing::new(t.trim().to_owned());
    if d.link.busy {
        // Une connexion est déjà en route : ce texte ne sert pas, mais il reste un secret.
        let ours = match want {
            Want::Key(..) => app_key(&text).is_some(),
            Want::Address => address(&text),
        };
        if ours {
            d.toast = Some((
                "Connexion en cours : si elle échoue, copie-le de nouveau".into(),
                Instant::now(),
            ))
        }
        return ours;
    }
    match want {
        Want::Key(who, user) if app_key(&text).is_some() => {
            let s = s.clone();
            d.link.busy = true;
            spawn("agenda", move || {
                if let Err(e) = connect(&s, who, &user, &text) {
                    settle(&s, Err(e))
                }
            });
            true
        }
        Want::Address if address(&text) => {
            let s = s.clone();
            d.link.busy = true;
            spawn("agenda", move || settle(&s, add(&s, &text)));
            true
        }
        _ => false,
    }
}
/// Une adresse d'agenda, ou la page d'où elle vient : de quoi dire ce qui ne va pas.
fn address(t: &str) -> bool {
    let low = t.to_ascii_lowercase();
    !t.contains(char::is_whitespace)
        && (low.starts_with("webcal")
            || low.starts_with("https://")
                && (low.contains("calendar.google.com/")
                    || low.contains("icloud.com/")
                    || low.split('?').next().is_some_and(|p| p.ends_with(".ics"))))
}
/// L'assistant a sa réponse. Fermé entre-temps, c'est l'encoche qui la donne.
fn settle(s: &S, r: Result<Done, String>) {
    s.update(|d| {
        d.link.busy = false;
        match r {
            Ok(x) => {
                d.toast = Some((x.say.clone(), Instant::now()));
                (d.link.done, d.link.err, d.link.want) = (Some(x), None, None)
            }
            Err(e) => {
                d.toast = Some((e.clone(), Instant::now()));
                d.link.err = Some(e)
            }
        }
        true
    })
}
/// Ajoute l'adresse tapée ou collée dans l'assistant.
pub fn add_now(s: &S, raw: String) {
    let raw = zeroize::Zeroizing::new(raw);
    s.get().link.busy = true;
    let s = s.clone();
    spawn("agenda", move || settle(&s, add(&s, &raw)))
}
/// Importe à part, et le dit dans l'assistant ou dans l'encoche.
pub fn import_now(s: &S, files: Vec<PathBuf>) {
    s.get().link.busy = true;
    let s = s.clone();
    spawn("agenda", move || {
        let r = crate::guard::catch(|| import(&s, &files))
            .unwrap_or_else(|| Err("Ce fichier a posé un souci".into()));
        settle(&s, r)
    })
}
/// Fait choisir un fichier, puis l'importe.
pub fn browse(s: &S) {
    let s = s.clone();
    spawn("agenda", move || {
        match crate::sys::pick_file("Choisir un agenda (.ics ou .zip)") {
            Ok(Some(f)) => import_now(&s, vec![f]),
            Ok(None) => {}
            Err(e) => settle(&s, Err(e)),
        }
    })
}
/// D'après leur nom seulement : ces fichiers ont l'air d'agendas.
pub fn likely(v: &[PathBuf]) -> bool {
    !v.is_empty() && v.iter().all(|f| is_ics(f) || ext(f) == "zip")
}
/// Écrit la liste telle qu'elle est maintenant. L'un après l'autre : le dernier passé écrit toujours la plus récente.
fn store(s: &S) {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock();
    let v = s.get().feeds.clone();
    save(&feeds_path(), &v);
}
/// La liste a changé : l'enregistre, hors du fil de l'interface, et réveille la lecture.
pub fn changed(s: &S) {
    s.get().feeds_rev += 1;
    if !cfg!(test) {
        let s = s.clone();
        spawn("agenda", move || store(&s))
    }
    s.poke();
}
/// L'agenda où vont les nouveaux rendez-vous. Rien : ils restent dans Lucarne.
pub fn target(v: &[Feed]) -> Option<&Feed> {
    v.iter().find(|f| f.main && f.on && f.writes())
}
/// Choisit cet agenda ; rien : Lucarne.
pub fn aim(s: &S, url: Option<&str>) {
    for f in &mut s.get().feeds {
        f.main = Some(f.url.as_str()) == url
    }
    changed(s)
}
fn fresh_uid() -> String {
    let mut b = [0u8; 16];
    if aws_lc_rs::rand::fill(&mut b).is_err() {
        b = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
            .to_le_bytes()
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// Note un rendez-vous, et dit où il va. Il se voit tout de suite, et part vers son agenda dès que possible.
/// À appeler avant `save_store` et `poke`.
pub fn book(
    d: &mut Data,
    title: &str,
    at: DateTime<Local>,
    end: Option<DateTime<Local>>,
) -> (String, Event) {
    let to = target(&d.feeds).map(|f| (f.key(), f.label().to_owned()));
    let e = Event {
        title: title.into(),
        at,
        end,
        send: to.as_ref().map(|t| Send {
            to: t.0,
            uid: fresh_uid(),
        }),
        ..Default::default()
    };
    d.store.events.push(e.clone());
    d.store.events.sort_by_key(|e| e.at);
    let say = match to {
        Some((_, name)) => {
            d.feeds_out += 1;
            format!("« {title} » ajouté dans {name}")
        }
        // Relié en lecture seule : ne pas laisser croire que c'est parti là-bas.
        None if !d.feeds.is_empty() => format!("« {title} » ajouté, dans Lucarne seulement"),
        None => format!("« {title} » ajouté"),
    };
    (say, e)
}
/// Google relié en lecture seule, et ce rendez-vous n'existe que dans Lucarne : un clic peut l'y mettre.
pub fn offers(d: &Data, e: &Event) -> bool {
    e.feed == 0
        && e.send.is_none()
        && target(&d.feeds).is_none()
        && d.feeds
            .iter()
            .any(|f| f.on && !f.writes() && f.from() == "Google")
}
/// La page de Google où ce rendez-vous est déjà écrit : il ne reste qu'à enregistrer.
fn filled(e: &Event) -> String {
    let dates = if e.all_day {
        let (a, b) = e.span();
        let b = b + chrono::Duration::days(1);
        format!("{}/{}", a.format("%Y%m%d"), b.format("%Y%m%d"))
    } else {
        let end = e.end.unwrap_or(e.at + chrono::Duration::minutes(LONG));
        let z = |t: DateTime<Local>| t.to_utc().format("%Y%m%dT%H%M%SZ").to_string();
        format!("{}/{}", z(e.at), z(end))
    };
    format!(
        "https://calendar.google.com/calendar/render?action=TEMPLATE&text={}&dates={dates}",
        crate::caldav::percent(&e.title)
    )
}
/// Ouvre cette page. La copie de Lucarne reste jusqu'à ce que le rendez-vous revienne par le lien : rien ne se perd si l'on renonce.
pub fn hand(s: &S, e: &Event) {
    if let Some(x) = s
        .get()
        .store
        .events
        .iter_mut()
        .find(|x| (x.at, &x.title) == (e.at, &e.title))
    {
        x.handed = true
    }
    s.save_soon();
    s.act(Action::Url(filled(e)))
}
/// Supprime un rendez-vous, là où il est. `all` : toute la série.
pub fn erase(s: &S, e: &Event, all: bool) {
    if e.locked {
        return;
    }
    if e.href.is_empty() {
        let sent = take_back(s, e, Instant::now() + REGRET);
        s.save_soon();
        if sent.is_some() {
            s.poke()
        }
        let b = Back::Erased(vec![e.clone()], sent);
        return s.offer(
            format!("« {} » supprimé", e.title),
            crate::state::Back::Agenda(b),
        );
    }
    let g = Gone {
        feed: e.feed,
        href: e.href.clone(),
        title: e.title.clone(),
        once: (e.series && !all).then_some(e.at),
        quiet: false,
        hold: Instant::now() + REGRET,
    };
    let mut off = vec![];
    s.update(|d| {
        // Il s'efface aussitôt ; il reviendrait si le serveur refusait.
        let keep;
        (off, keep) = d.agenda.iter().cloned().partition(|x| g.hits(x.feed, x));
        d.agenda = Arc::new(keep);
        d.store.gone.push(g.clone());
        d.feeds_out += 1;
        true
    });
    s.save_soon();
    s.poke();
    s.offer(
        format!("« {} » supprimé", e.title),
        crate::state::Back::Agenda(Back::Erased(off, Some(g))),
    )
}
/// Retire un rendez-vous écrit ici. Peut-être déjà arrivé là-bas, si la réponse s'est perdue : il y est repris aussi, après `hold`.
fn take_back(s: &S, e: &Event, hold: Instant) -> Option<Gone> {
    let mut d = s.get();
    let twin = |o: &Event| (o.at, &o.title, &o.send) == (e.at, &e.title, &e.send);
    if let Some(i) = d.store.events.iter().position(twin) {
        d.store.events.remove(i);
    }
    let g = e.send.as_ref().and_then(|x| {
        let f = d.feeds.iter().find(|f| f.key() == x.to)?;
        Some(Gone {
            feed: x.to,
            href: crate::caldav::place(&f.url, &x.uid),
            title: e.title.clone(),
            once: None,
            quiet: true,
            hold,
        })
    });
    if let Some(g) = &g {
        // Tout juste arrivé : il se voyait déjà comme venant de là-bas.
        d.agenda = Arc::new(
            d.agenda
                .iter()
                .filter(|x| !g.hits(x.feed, x))
                .cloned()
                .collect(),
        )
    }
    d.store.gone.extend(g.clone());
    d.feeds_out += g.is_some() as u64;
    g
}
/// Change un rendez-vous, là où il est. Sans fin dite, il garde sa durée.
pub fn edit(s: &S, e: &Event, new: New) {
    let said = new.when(Local::now());
    let New {
        title,
        at,
        end,
        all_day,
    } = new;
    let kept = e.end.filter(|_| !e.all_day).map(|x| at + (x - e.at));
    let same = at == e.at && all_day == e.all_day && end.is_none_or(|x| Some(x) == e.end);
    let end = if same { e.end } else { end.or(kept) };
    if e.locked || same && title == e.title {
        return;
    }
    let say = if same {
        format!("Renommé « {title} »")
    } else {
        format!("« {title} » {said}")
    };
    let back = if !e.href.is_empty() {
        let x = Edit {
            feed: e.feed,
            href: e.href.clone(),
            was: e.clone(),
            title,
            at,
            end,
            all_day,
            hold: Instant::now() + REGRET,
        };
        s.update(|d| {
            // Encore en route : c'est depuis le début que l'on compte.
            let old = d.store.edits.iter().position(|o| o.of(e.feed, e));
            let was = old.map(|i| d.store.edits.remove(i).was);
            d.agenda = Arc::new(
                d.agenda
                    .iter()
                    .map(|o| if x.of(o.feed, o) { x.on(o) } else { o.clone() })
                    .collect(),
            );
            d.store.edits.push(Edit {
                was: was.unwrap_or_else(|| x.was.clone()),
                ..x
            });
            d.feeds_out += 1;
            true
        });
        Back::Edited(e.feed, e.href.clone())
    } else if e.send.is_some() {
        // Il est peut-être déjà parti : l'ancien est repris, un nouveau le remplace.
        take_back(s, e, Instant::now());
        let (_, new) = book(&mut s.get(), &title, at, end);
        Back::Swapped(Box::new((e.clone(), new)))
    } else {
        let new = Event {
            title,
            at,
            end,
            all_day,
            ..e.clone()
        };
        let mut d = s.get();
        if let Some(x) = d.store.events.iter_mut().find(|x| *x == e) {
            *x = new.clone()
        }
        d.store.events.sort_by_key(|e| e.at);
        Back::Swapped(Box::new((e.clone(), new)))
    };
    s.save_soon();
    s.poke();
    s.offer(say, crate::state::Back::Agenda(back))
}
/// Revient sur un ajout, une suppression ou un changement.
pub fn undo(s: &S, b: Back) {
    match b {
        Back::Added(e) => {
            take_back(s, &e, Instant::now());
        }
        Back::Erased(off, g) => {
            let mut d = s.get();
            d.store.gone.retain(|x| Some(x) != g.as_ref());
            let (here, there): (Vec<_>, Vec<_>) = off.into_iter().partition(|e| e.href.is_empty());
            d.store.events.extend(here);
            d.store.events.sort_by_key(|e| e.at);
            let mut v = d.agenda.to_vec();
            v.extend(there);
            v.sort_by_key(|e| e.at);
            d.agenda = Arc::new(v);
            d.feeds_out += 1
        }
        Back::Swapped(x) => {
            let (old, new) = *x;
            if new.send.is_some() {
                take_back(s, &new, Instant::now());
                book(&mut s.get(), &old.title, old.at, old.end);
            } else if let Some(x) = s.get().store.events.iter_mut().find(|x| **x == new) {
                *x = old
            }
        }
        Back::Edited(feed, href) => {
            let mut d = s.get();
            let at = |x: &Edit| x.feed == feed && x.href == href;
            if let Some(i) = d.store.edits.iter().position(at) {
                let x = d.store.edits.remove(i);
                d.agenda = Arc::new(
                    d.agenda
                        .iter()
                        .map(|o| {
                            if x.of(o.feed, o) {
                                x.was.clone()
                            } else {
                                o.clone()
                            }
                        })
                        .collect(),
                )
            }
        }
    }
    s.poke()
}
/// « demain, 16:00 – 17:00 », « mar. 29, 16:00 », « 12 janvier, 9:00 ».
pub fn when(at: DateTime<Local>, end: Option<DateTime<Local>>, now: DateTime<Local>) -> String {
    let to = end.map_or(String::new(), |e| format!(" – {}", e.format("%H:%M")));
    format!("{}, {}{to}", the_day(at, now), at.format("%H:%M"))
}
fn the_day(at: DateTime<Local>, now: DateTime<Local>) -> String {
    use chrono::Datelike;
    let (d, today) = (at.date_naive(), now.date_naive());
    match (d - today).num_days() {
        0 => "aujourd'hui".into(),
        1 => "demain".into(),
        2..7 => format!("{} {}", crate::services::day_short(d.weekday()), d.day()),
        _ => format!(
            "{} {}",
            d.day(),
            crate::services::MONTHS[d.month0() as usize]
        ),
    }
}
/// Retire un agenda de Lucarne. Rien ne change chez Apple ou Google.
pub fn remove(s: &S, url: &str) {
    let last = {
        let mut d = s.get();
        let Some(i) = d.feeds.iter().position(|f| f.url == url) else {
            return;
        };
        let f = d.feeds.remove(i);
        // Les nouveaux rendez-vous allaient là : un autre agenda du même compte prend le relais.
        if f.main
            && let Some(x) = d
                .feeds
                .iter_mut()
                .find(|x| x.on && x.writes() && x.account == f.account)
        {
            x.main = true
        }
        let last = f
            .account
            .filter(|a| d.feeds.iter().all(|x| x.account.as_ref() != Some(a)));
        // Ferme l'accès resté ouvert, sans couper une connexion en cours.
        if last.is_some() && !d.link.busy {
            d.link.turn += 1
        }
        last
    };
    changed(s);
    if let Some(a) = last {
        forget(a)
    }
}
/// Déconnecte un compte, et oublie son mot de passe.
pub fn leave(s: &S, a: &Account) {
    {
        let mut d = s.get();
        d.feeds.retain(|f| f.account.as_ref() != Some(a));
        d.link = Link {
            turn: d.link.turn + 1,
            ..Default::default()
        };
    }
    changed(s);
    forget(a.clone());
    s.toast(format!(
        "{} déconnecté. Tes rendez-vous restent chez {}",
        a.who.name(),
        if a.who == Who::Apple {
            "Apple"
        } else {
            "Google"
        }
    ))
}
fn forget(a: Account) {
    if !cfg!(test) {
        spawn("agenda", move || {
            let _ = keyring::remove_secret(SAFE, &a.id());
        })
    }
}
/// Un mot de passe pour application, d'Apple ou de Google : seize lettres, d'habitude en quatre groupes. Le vrai mot de passe, lui, ne part pas.
fn app_key(raw: &str) -> Option<zeroize::Zeroizing<String>> {
    let k: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let k = zeroize::Zeroizing::new(k);
    let n = k.bytes().filter(u8::is_ascii_lowercase).count();
    let dashes = k.bytes().filter(|b| *b == b'-').count();
    (n == 16 && k.len() == n + dashes && (dashes == 0 || dashes == 3)).then_some(k)
}
/// Relie un compte : tous ses agendas arrivent d'un coup. Par le navigateur de Google, `user` et `key` ne servent pas.
pub fn connect(s: &S, who: Who, user: &str, key: &str) -> Result<(), String> {
    // « Lea@… » et « lea@… » sont le même compte.
    let user = user.trim().to_lowercase();
    // Il n'a rien à faire dans l'historique du presse-papiers, même refusé.
    unclip(s, key);
    let raw = zeroize::Zeroizing::new(key.trim().to_owned());
    let mut secret = zeroize::Zeroizing::new(String::new());
    if who != Who::Google {
        if !user
            .split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && b.contains('.'))
            || user.contains([':', ' '])
        {
            return Err(match who {
                Who::Apple => "Écris l'adresse e-mail de ton compte Apple",
                _ => "Écris ton adresse Gmail",
            }
            .into());
        }
        secret = app_key(key).ok_or_else(|| {
            let (n, like) = match who {
                Who::Apple => ("Apple", "abcd-efgh-ijkl-mnop"),
                _ => ("Google", "abcd efgh ijkl mnop"),
            };
            format!("Ce n'est pas un mot de passe pour application : {n} en donne un de 16 lettres, comme {like}")
        })?;
    }
    let turn = s.get().link.begin();
    let s = s.clone();
    spawn("agenda", move || {
        let live = || s.get().link.turn == turn;
        let r = crate::guard::catch(|| {
            let (user, secret) = match who {
                Who::Apple | Who::GoogleKey => (user, secret),
                Who::Google => crate::google::login(|| !live())?,
            };
            let say = |f: Fault| f.say(who);
            let c = Client::new(who, &user, &secret).map_err(say)?;
            let v = c.discover(who, &user).map_err(say)?;
            if v.is_empty() {
                return Err("Aucun agenda sur ce compte".to_owned());
            }
            let a = Account { who, user };
            if live() {
                keyring::put_secret(
                    SAFE,
                    &a.id(),
                    &format!("Lucarne : {} ({})", who.name(), a.user),
                    &secret,
                )?;
            }
            Ok((a, v))
        })
        .unwrap_or_else(|| Err("La connexion a eu un souci, réessaie".into()));
        // Annulé entre-temps : rien à ajouter.
        if !live() {
            if let Ok((a, _)) = r
                && s.get().feeds.iter().all(|f| f.account.as_ref() != Some(&a))
            {
                forget(a)
            }
            return;
        }
        match r {
            Ok((a, v)) => {
                let done = joined(&s, &a, v);
                changed(&s);
                settle(&s, Ok(done));
                if !raw.is_empty() {
                    wipe(&raw)
                }
            }
            Err(e) => settle(&s, Err(e)),
        }
    });
    Ok(())
}
/// Renonce à une connexion en cours.
pub fn cancel(s: &S) {
    let mut d = s.get();
    d.link = Link {
        turn: d.link.turn + 1,
        ..Default::default()
    }
}
/// Ajoute les agendas d'un compte ; ceux qu'on avait déjà gardent leur nom et leur couleur. Dit ce qui est prêt.
fn joined(s: &S, a: &Account, v: Vec<crate::caldav::Found>) -> Done {
    let mut d = s.get();
    // Un nouveau secret vient d'être rangé : l'ancien accès ne sert plus, et ce qui attendait repart.
    d.link.turn += 1;
    let feeds = v.iter().map(|x| hash(&x.url)).collect();
    for x in v {
        if let Some(f) = d.feeds.iter_mut().find(|f| f.url == x.url) {
            (f.write, f.account) = (x.write, Some(a.clone()));
            continue;
        }
        let hue = fresh_hue(&d.feeds);
        d.feeds.push(Feed {
            name: x.name,
            url: x.url,
            on: true,
            hue,
            account: Some(a.clone()),
            write: x.write,
            main: false,
        })
    }
    if target(&d.feeds).is_none() {
        d.feeds.iter_mut().for_each(|f| f.main = false);
        if let Some(f) = d
            .feeds
            .iter_mut()
            .find(|f| f.on && f.writes() && f.account.as_ref() == Some(a))
        {
            f.main = true
        }
    }
    Done {
        say: format!("{} est relié", a.who.name()),
        feeds,
    }
}

// ---------- fichiers ----------
const HEAVY: u64 = 32 << 20;
fn files_dir() -> PathBuf {
    // Les essais n'écrivent pas chez la personne qui les lance.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("lucarne-agendas-{}", std::process::id()));
    }
    data_dir().join("agendas")
}
fn ext(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}
fn is_ics(p: &Path) -> bool {
    ["ics", "ical", "ifb"].contains(&ext(p).as_str())
}
/// Ce qui ressemble à un agenda, sans l'ouvrir. Une archive : seulement si elle en contient (lit le disque).
pub fn calendar(p: &Path) -> bool {
    is_ics(p)
        || ext(p) == "zip"
            && std::fs::File::open(p)
                .ok()
                .and_then(|f| zip::ZipArchive::new(f).ok())
                .is_some_and(|z| {
                    z.file_names().take(5000).flatten().any(|n| {
                        let n = Path::new(&*n);
                        is_ics(n) && !n.starts_with("__MACOSX")
                    })
                })
}
/// Un agenda trouvé dans un fichier : son nom à défaut de mieux, et son contenu.
type Raw = (String, Vec<u8>);
fn unpack(p: &Path, out: &mut Vec<Raw>) -> Result<(), String> {
    let f = std::fs::File::open(p).map_err(|_| "Fichier illisible")?;
    let stem = |p: &Path| {
        p.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let read = |r: &mut dyn std::io::Read| {
        let mut b = vec![];
        r.take(HEAVY + 1)
            .read_to_end(&mut b)
            .map_err(|_| "Fichier illisible")?;
        if b.len() as u64 > HEAVY {
            return Err("Agenda trop gros (plus de 32 Mo)");
        }
        Ok(b)
    };
    if ext(p) != "zip" {
        out.push((stem(p), read(&mut &f)?));
        return Ok(());
    }
    let mut z = zip::ZipArchive::new(f).map_err(|_| "Archive illisible")?;
    let mut sum = 0;
    for i in 0..z.len().min(5000) {
        // Un mot de passe sur l'archive, une entrée abîmée : les autres comptent quand même.
        let Ok(mut e) = z.by_index(i) else { continue };
        let Ok(name) = e.name().map(|n| PathBuf::from(&*n)) else {
            continue;
        };
        if !e.is_file() || !is_ics(&name) || name.starts_with("__MACOSX") {
            continue;
        }
        let b = read(&mut e)?;
        sum += b.len() as u64;
        if sum > 4 * HEAVY || out.len() >= 40 {
            return Err("Il y a trop d'agendas dans cette archive".into());
        }
        out.push((stem(&name), b))
    }
    Ok(())
}
/// Importe des `.ics`, ou un `.zip` qui en contient, et dit ce qui a été fait. Lit et écrit le disque.
pub fn import(s: &S, files: &[PathBuf]) -> Result<Done, String> {
    import_to(s, files, &files_dir())
}
fn import_to(s: &S, files: &[PathBuf], dir: &Path) -> Result<Done, String> {
    let mut raw = vec![];
    for f in files {
        unpack(f, &mut raw)?;
        if raw.len() > 40 || raw.iter().map(|r| r.1.len() as u64).sum::<u64>() > 4 * HEAVY {
            return Err("Il y a trop d'agendas d'un coup : dépose-les en plusieurs fois".into());
        }
    }
    if raw.is_empty() {
        return Err("Aucun agenda dans cette archive".into());
    }
    let today = Local::now().date_naive();
    let (mut seen, mut names, mut count, mut feeds) = (HashMap::new(), vec![], 0, vec![]);
    for (stem, b) in raw {
        let text = ics::unfold(&b);
        if !is_calendar(&text) {
            return Err(format!("« {stem} » n'est pas un agenda"));
        }
        let (from, to) = window(today);
        let c = ics::read(&text, from, to);
        let name = if c.name.is_empty() { stem } else { c.name };
        // Deux agendas du même nom dans une archive restent deux agendas.
        let nth = seen.entry(name.to_lowercase()).or_insert(0);
        *nth += 1;
        let id = format!("{:016x}", hash(&format!("{} {nth}", name.to_lowercase())));
        let file = format!("{id}-{:016x}.ics", {
            let mut h = DefaultHasher::new();
            b.hash(&mut h);
            h.finish()
        });
        let url = format!("{FILE}{file}");
        count += c.events.iter().filter(|e| e.ahead(Local::now())).count();
        feeds.push(hash(&url));
        if s.get().feeds.iter().any(|f| f.url == url) {
            continue;
        }
        keep(dir, &file, &b)?;
        let mut d = s.get();
        let head = format!("{FILE}{id}-");
        if let Some(f) = d.feeds.iter_mut().find(|f| f.url.starts_with(&head)) {
            f.url = url
        } else {
            let hue = fresh_hue(&d.feeds);
            d.feeds.push(Feed {
                name: name.clone(),
                url,
                on: true,
                hue,
                ..Default::default()
            })
        }
        names.push(name)
    }
    if names.is_empty() {
        let say = if feeds.len() > 1 {
            "Ces agendas sont déjà dans Lucarne, et à jour"
        } else {
            "Cet agenda est déjà dans Lucarne, et à jour"
        };
        return Ok(Done {
            say: say.into(),
            feeds,
        });
    }
    changed(s);
    let what = match names.as_slice() {
        [one] => format!("« {one} » est dans ta journée"),
        v => format!("{} agendas sont dans ta journée", v.len()),
    };
    let say = match count {
        0 => format!("{what}. Rien à venir dedans"),
        1 => format!("{what} : un rendez-vous à venir"),
        n => format!("{what} : {n} rendez-vous à venir"),
    };
    Ok(Done { say, feeds })
}
/// Garde une copie, que les autres comptes du PC ne lisent pas.
fn keep(dir: &Path, file: &str, b: &[u8]) -> Result<(), String> {
    const BAD: &str = "Impossible de garder ce fichier";
    std::fs::create_dir_all(dir).map_err(|_| BAD)?;
    let tmp = dir.join(format!("{file}.tmp{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let done = o
        .open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, b))
        .and_then(|_| std::fs::rename(&tmp, dir.join(file)));
    done.map_err(|_| {
        let _ = std::fs::remove_file(&tmp);
        BAD.into()
    })
}
/// Un nom que nous avons donné, et rien d'autre : pas de chemin vers ailleurs.
fn ours(url: &str) -> Option<&str> {
    let n = url.strip_prefix(FILE)?;
    let id = n.strip_suffix(".ics")?;
    (id.len() == 33 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then_some(n)
}
/// Les copies dont plus aucun agenda ne se sert.
fn sweep(dir: &Path, feeds: &[Feed]) {
    let used: HashSet<&str> = feeds.iter().filter_map(|f| ours(&f.url)).collect();
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name();
        let old = f
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|a| a > Duration::from_secs(60));
        if old && !name.to_str().is_some_and(|n| used.contains(n)) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Le calendrier vient de s'ouvrir.
pub fn look(s: &S) {
    {
        let mut d = s.get();
        if d.feeds.is_empty() {
            return;
        }
        d.feeds_look = Some(Instant::now())
    }
    s.poke();
}

struct Live {
    key: u64,
    hue: u16,
    on: bool,
    lock: bool,
    next: Instant,
    last: Option<Instant>,
    fails: u32,
    print: u64,
    day: NaiveDate,
    etag: String,
    since: String,
    at: Option<DateTime<Local>>,
    events: Vec<Event>,
}
impl Live {
    fn new(key: u64, hue: u16, on: bool, lock: bool) -> Live {
        Live {
            key,
            hue,
            on,
            lock,
            next: Instant::now(),
            last: None,
            fails: 0,
            print: 0,
            day: NaiveDate::MIN,
            etag: String::new(),
            since: String::new(),
            at: None,
            events: vec![],
        }
    }
    /// À relire bientôt : le serveur vient de changer, et peut avoir rangé les choses à sa façon.
    fn soon(&mut self) {
        self.etag.clear();
        self.next = Instant::now() + Duration::from_secs(10)
    }
    fn due(&self, look: Option<Instant>) -> bool {
        self.on
            && (self.next <= Instant::now()
                || look.is_some_and(|l| self.last.is_some_and(|t| l > t && t.elapsed() > STALE)))
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(40)))
        .https_only(!cfg!(test))
        .user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}
/// Dort tant qu'aucun agenda n'est ajouté ; ensuite, une lecture tous les quarts d'heure.
pub fn run(s: &S) {
    let mut live: Vec<Live> = vec![];
    let mut kept: Vec<Kept> = if s.get().feeds.is_empty() {
        vec![]
    } else {
        load(&kept_path())
    };
    let mut out = Outbox::default();
    let mut tidy = u64::MAX;
    let ag = agent();
    loop {
        let (feeds, rev, look, posted, turn) = {
            let d = s.get();
            (
                d.feeds.clone(),
                d.feeds_rev,
                d.feeds_look,
                d.feeds_out,
                d.link.turn,
            )
        };
        if std::mem::replace(&mut tidy, rev) != rev {
            sweep(&files_dir(), &feeds);
            // La liste vient de changer, un compte vient peut-être d'être relié : ce qui échouait mérite un nouvel essai.
            for l in live.iter_mut().filter(|l| l.fails > 0) {
                l.next = Instant::now()
            }
        }
        if out.turn != turn {
            (out.turn, out.next) = (turn, Instant::now());
            out.doors.clear()
        }
        let before = live.len();
        live.retain(|l| feeds.iter().any(|f| f.key() == l.key));
        let (mut show, mut write) = (live.len() != before, live.len() != before);
        for f in &feeds {
            let key = f.key();
            if let Some(l) = live.iter_mut().find(|l| l.key == key) {
                if (l.on, l.hue, l.lock) != (f.on, f.hue, !f.writes()) {
                    (l.on, l.hue, l.lock, show) = (f.on, f.hue, !f.writes(), true)
                }
                continue;
            }
            let old = kept
                .iter()
                .position(|k| k.key == key)
                .map(|i| kept.swap_remove(i));
            show = true;
            let at = old.as_ref().map(|k| k.at);
            s.get().feed_reads.insert(
                key,
                Read {
                    at,
                    ..Default::default()
                },
            );
            live.push(Live {
                at,
                events: old.map(|k| k.events).unwrap_or_default(),
                ..Live::new(key, f.hue, f.on, !f.writes())
            });
        }
        kept = vec![];
        if show {
            publish(s, &live)
        }
        // Ce que la personne vient de faire passe avant toute lecture.
        if out.run(s, &feeds, posted, &mut live) {
            (show, write) = (true, true);
            publish(s, &live)
        }
        let mut read = false;
        for f in &feeds {
            let Some(l) = live
                .iter_mut()
                .find(|l| l.key == f.key())
                .filter(|l| l.due(look))
            else {
                continue;
            };
            read = true;
            s.update(|d| {
                d.feed_reads.entry(l.key).or_default().busy = true;
                true
            });
            let r = match &f.account {
                Some(a) => out.door(a).and_then(|c| {
                    let r = pull(&c, a, &f.url, l);
                    if r == Err(Fault::Password) {
                        out.doors.remove(a);
                    }
                    r.map_err(|e| e.say(a.who))
                }),
                None if f.file() => open_copy(&files_dir(), &f.url, l),
                None => refresh(&ag, &f.url, l),
            };
            l.last = Some(Instant::now());
            // En cas d'échec : une minute, puis deux, quatre… jamais plus d'une demi-heure.
            l.fails = if r.is_err() { l.fails + 1 } else { 0 };
            l.next = Instant::now()
                + if l.fails > 0 {
                    Duration::from_secs(60 << (l.fails - 1).min(5)).min(Duration::from_secs(1800))
                } else if f.file() {
                    // Un fichier ne change pas ; seul le jour avance.
                    Duration::from_secs(6 * 3600)
                } else {
                    EVERY
                };
            let (mut named, mut err) = (None, None);
            match r {
                Ok(new) => {
                    l.at = Some(Local::now());
                    if let Some(name) = new {
                        (write, show) = (true, true);
                        named = Some(name)
                    }
                }
                Err(e) => err = Some(e),
            }
            let mut renamed = false;
            s.update(|d| {
                // Retiré pendant la lecture : plus rien à en dire.
                if let Some(x) = d.feeds.iter_mut().find(|x| x.url == f.url)
                    && let Some(n) = named.filter(|n| !n.is_empty() && x.name.is_empty())
                {
                    x.name = n;
                    renamed = true
                }
                d.feed_reads.insert(
                    l.key,
                    Read {
                        at: l.at,
                        err,
                        busy: false,
                    },
                );
                true
            });
            if renamed {
                store(s)
            }
        }
        if read && show {
            publish(s, &live)
        }
        if write {
            let v: Vec<Kept> = live
                .iter()
                .filter_map(|l| {
                    Some(Kept {
                        key: l.key,
                        at: l.at?,
                        events: l.events.clone(),
                    })
                })
                .collect();
            save(&kept_path(), &v);
        }
        if read {
            crate::services::tidy()
        }
        let nap = live
            .iter()
            .filter(|l| l.on)
            .map(|l| l.next.saturating_duration_since(Instant::now()))
            .chain(
                out.waits
                    .then(|| out.next.saturating_duration_since(Instant::now())),
            )
            .chain(
                out.held
                    .map(|h| h.saturating_duration_since(Instant::now())),
            )
            .min()
            .unwrap_or(Duration::from_secs(86_400));
        s.pause(nap, |d| {
            d.feeds_rev != rev
                || d.feeds_out != posted
                || d.link.turn != turn
                || live.iter().any(|l| l.due(d.feeds_look))
        });
    }
}

/// Ce qui part vers les comptes, et les accès déjà ouverts.
struct Outbox {
    doors: HashMap<Account, (Instant, Arc<Client>)>,
    turn: u64,
    seen: u64,
    waits: bool,
    held: Option<Instant>, // ce qui attend la fin du délai pour changer d'avis
    next: Instant,
    fails: u32,
}
impl Default for Outbox {
    fn default() -> Self {
        Outbox {
            doors: HashMap::new(),
            turn: 0,
            seen: 0,
            waits: false,
            held: None,
            next: Instant::now(),
            fails: 0,
        }
    }
}
impl Outbox {
    /// L'accès à un compte. Le trousseau n'est lu qu'une fois ; celui de Google se renouvelle avant la fin de son heure.
    fn door(&mut self, a: &Account) -> Result<Arc<Client>, String> {
        let fresh =
            |t: &Instant| a.who != Who::Google || t.elapsed() < Duration::from_secs(50 * 60);
        if !self.doors.get(a).is_some_and(|d| fresh(&d.0)) {
            let key = keyring::get_secret(SAFE, &a.id())?.ok_or_else(|| {
                format!(
                    "Mot de passe absent du trousseau : reconnecte {}",
                    a.who.name()
                )
            })?;
            let c = Client::new(a.who, &a.user, &key).map_err(|f| f.say(a.who))?;
            self.doors.insert(a.clone(), (Instant::now(), Arc::new(c)));
        }
        self.doors
            .get(a)
            .map(|d| d.1.clone())
            .ok_or_else(|| "Connexion impossible".into())
    }
    /// Envoie ce qui attend. Vrai : ce qu'on montre a changé.
    fn run(&mut self, s: &S, feeds: &[Feed], posted: u64, live: &mut [Live]) -> bool {
        // Demandé à l'instant : la personne attend une réponse. Sinon, c'est un nouvel essai, qui se tait.
        let new = self.seen != posted;
        let now = Instant::now();
        let ripe = self.held.is_some_and(|h| h <= now);
        let (waiting, gone, edits) = {
            let d = s.get();
            let w: Vec<Event> = d
                .store
                .events
                .iter()
                .filter(|e| e.send.is_some())
                .cloned()
                .collect();
            let held = |h: Instant| h > now;
            self.held = d
                .store
                .gone
                .iter()
                .map(|g| g.hold)
                .chain(d.store.edits.iter().map(|e| e.hold))
                .filter(|h| held(*h))
                .min();
            let gone: Vec<Gone> = d
                .store
                .gone
                .iter()
                .filter(|g| !held(g.hold))
                .cloned()
                .collect();
            let edits: Vec<Edit> = d
                .store
                .edits
                .iter()
                .filter(|e| !held(e.hold))
                // Supprimé depuis : le changement attend de savoir si la suppression tient.
                .filter(|e| {
                    let off = |g: &Gone| g.feed == e.feed && g.href == e.href;
                    !d.store.gone.iter().any(off)
                })
                .cloned()
                .collect();
            (w, gone, edits)
        };
        if waiting.is_empty() && gone.is_empty() && edits.is_empty() {
            (self.waits, self.seen) = (false, posted);
            s.get().feeds_late = false;
            return false;
        }
        if !new && !ripe && self.next > now {
            return false;
        }
        self.seen = posted;
        let (mut show, mut later) = (false, false);
        for e in &waiting {
            let Some(to) = &e.send else { continue };
            // Rend le rendez-vous à Lucarne, sans l'envoyer.
            let stay = || {
                if let Some(x) = s
                    .get()
                    .store
                    .events
                    .iter_mut()
                    .find(|x| x.send.as_ref() == Some(to))
                {
                    x.send = None
                }
                s.save_store();
                s.wake()
            };
            let feed = feeds.iter().find(|f| f.key() == to.to && f.writes());
            let Some((f, a)) = feed.and_then(|f| Some((f, f.account.as_ref()?))) else {
                stay();
                continue;
            };
            let end = e.end.unwrap_or(e.at + chrono::Duration::minutes(LONG));
            let c = match self.door(a) {
                Ok(c) => c,
                Err(m) => {
                    later = true;
                    if new {
                        s.toast(format!("« {} » attend. {m}", e.title))
                    }
                    continue;
                }
            };
            match c.create(&f.url, &to.uid, &ics::write(&to.uid, &e.title, e.at, end)) {
                Ok(href) => {
                    let still = {
                        let mut d = s.get();
                        let n = d.store.events.len();
                        d.store.events.retain(|x| x.send.as_ref() != Some(to));
                        d.store.events.len() < n
                    };
                    s.save_store();
                    if !still {
                        // Supprimé pendant qu'il partait : `erase` a demandé à le reprendre là-bas.
                        continue;
                    }
                    if let Some(l) = live.iter_mut().find(|l| l.key == to.to) {
                        l.events.push(Event {
                            title: e.title.clone(),
                            at: e.at,
                            end: Some(end),
                            href,
                            ..Default::default()
                        });
                        l.soon()
                    }
                    show = true
                }
                Err(x) if x.passing() || x == Fault::Password => {
                    later = true;
                    if x == Fault::Password {
                        self.doors.remove(a);
                    }
                    if new {
                        s.toast(format!(
                            "« {} » partira plus tard : {}",
                            e.title,
                            x.say(a.who)
                        ))
                    }
                }
                Err(x) => {
                    stay();
                    s.toast(format!(
                        "{}. « {} » reste dans Lucarne",
                        x.say(a.who),
                        e.title
                    ))
                }
            }
        }
        for g in &gone {
            let feed = feeds.iter().find(|f| f.key() == g.feed);
            let r = match feed.and_then(|f| f.account.as_ref()) {
                Some(a) => {
                    let r = match self.door(a) {
                        Ok(c) => c.delete(&g.href, g.once).map_err(|x| {
                            // Refusé pour le mot de passe : la demande attend le nouveau, comme une création.
                            let key = x == Fault::Password;
                            if key {
                                self.doors.remove(a);
                            }
                            (key || x.passing(), x.say(a.who))
                        }),
                        Err(m) => Err((true, m)),
                    };
                    if let Err((true, m)) = &r {
                        later = true;
                        if !g.quiet && self.fails == 0 {
                            s.toast(format!("« {} » sera supprimé plus tard : {m}", g.title))
                        }
                        continue;
                    }
                    r.map_err(|x| x.1)
                }
                None => Ok(()),
            };
            if let Some(l) = live.iter_mut().find(|l| l.key == g.feed) {
                if r.is_ok() {
                    l.events.retain(|e| !g.hits(g.feed, e))
                }
                l.soon()
            }
            {
                let mut d = s.get();
                d.store.gone.retain(|x| x != g);
                if r.is_ok() && g.once.is_none() {
                    let off = |x: &Edit| x.feed == g.feed && x.href == g.href;
                    d.store.edits.retain(|x| !off(x))
                }
            }
            s.save_store();
            if let Err(m) = r {
                s.toast(format!("« {} » n'est pas supprimé : {m}", g.title))
            }
            show = true
        }
        for x in &edits {
            let feed = feeds.iter().find(|f| f.key() == x.feed);
            let r = match feed.and_then(|f| f.account.as_ref()) {
                Some(a) => match self.door(a) {
                    Ok(c) => {
                        let same = (x.at, x.end, x.all_day) == (x.was.at, x.was.end, x.was.all_day);
                        // Le lendemain, et non 24 heures après : un jour de changement d'heure en compte 23 ou 25.
                        let next = x.at.checked_add_days(chrono::Days::new(1));
                        let to = x.end.or(next.filter(|_| x.all_day));
                        let when = ics::When {
                            from: x.at,
                            to: to.unwrap_or(x.at + chrono::Duration::minutes(LONG)),
                            all_day: x.all_day,
                        };
                        c.change(&x.href, &x.title, (!same).then_some(when))
                            .map_err(|f| {
                                let key = f == Fault::Password;
                                if key {
                                    self.doors.remove(a);
                                }
                                (key || f.passing(), f.say(a.who))
                            })
                    }
                    Err(m) => Err((true, m)),
                },
                None => Ok(()),
            };
            if let Err((true, m)) = &r {
                later = true;
                if self.fails == 0 {
                    s.toast(format!("« {} » changera plus tard : {m}", x.title))
                }
                continue;
            }
            if let Some(l) = live.iter_mut().find(|l| l.key == x.feed) {
                if r.is_ok() {
                    for e in l.events.iter_mut().filter(|e| x.of(x.feed, e)) {
                        *e = x.on(e)
                    }
                }
                l.soon()
            }
            s.get().store.edits.retain(|e| e != x);
            s.save_store();
            if let Err((_, m)) = r {
                s.toast(format!("« {} » n'a pas changé : {m}", x.was.title))
            }
            show = true
        }
        self.fails = if later { self.fails + 1 } else { 0 };
        self.waits = later;
        s.update(|d| std::mem::replace(&mut d.feeds_late, later) != later);
        self.next = Instant::now() + Duration::from_secs(30 << self.fails.min(6));
        show
    }
}

/// Réunit les agendas actifs. Un rendez-vous présent dans deux agendas n'apparaît qu'une fois.
fn publish(s: &S, live: &[Live]) {
    let (gone, edits, sent) = {
        let d = s.get();
        let v: Vec<(u64, String)> = d
            .store
            .events
            .iter()
            .filter_map(|e| e.send.as_ref())
            .map(|x| (x.to, format!("/{}.ics", x.uid)))
            .collect();
        (d.store.gone.clone(), d.store.edits.clone(), v)
    };
    let mut v: Vec<Event> = live
        .iter()
        .filter(|l| l.on)
        .flat_map(|l| {
            l.events
                .iter()
                .filter(|e| !gone.iter().any(|g| g.hits(l.key, e)))
                // Arrivé là-bas sans qu'on l'ait su : la copie qui attend le montre déjà.
                .filter(|e| !sent.iter().any(|x| x.0 == l.key && e.href.ends_with(&x.1)))
                .map(|e| Event {
                    hue: Some(l.hue),
                    feed: l.key,
                    locked: l.lock,
                    // Un changement en route se voit déjà.
                    ..edits
                        .iter()
                        .find(|x| x.of(l.key, e))
                        .map_or_else(|| e.clone(), |x| x.on(e))
                })
        })
        .collect();
    // Le même rendez-vous, recopié d'un agenda à l'autre : une majuscule ou une espace n'en fait pas un second.
    let same = |e: &Event| (e.at, e.title.trim().to_lowercase(), e.end);
    // Celui qu'on peut modifier l'emporte sur sa copie en lecture seule, sans perdre le lien de visio.
    v.sort_by_cached_key(|e| (same(e), e.locked, e.join.is_none()));
    v.dedup_by(|b, a| {
        if same(a) == same(b) {
            if a.join.is_none() {
                a.join = b.join.take();
            }
            true
        } else {
            false
        }
    });
    // Enregistré chez Google, et revenu par son lien : la copie d'ici a fait son temps.
    let came = {
        let mut d = s.get();
        let n = d.store.events.len();
        d.store.events.retain(|e| {
            !e.handed
                || !v
                    .iter()
                    .any(|x| x.at == e.at && x.title.trim() == e.title.trim())
        });
        d.store.events.len() < n
    };
    if came {
        s.save_store();
    }
    s.update(|d| {
        let c = *d.agenda != v;
        if c {
            d.agenda = Arc::new(v)
        }
        c
    });
}

/// Rien si l'agenda n'a pas bougé ; sinon le remplace et rend son nom.
fn refresh(ag: &ureq::Agent, url: &str, l: &mut Live) -> Result<Option<String>, String> {
    let today = Local::now().date_naive();
    let mut q = ag.get(url);
    // Une fois par jour, tout est relu : les répétitions avancent avec le calendrier.
    if l.day == today {
        if !l.etag.is_empty() {
            q = q.header("If-None-Match", &l.etag)
        }
        if !l.since.is_empty() {
            q = q.header("If-Modified-Since", &l.since)
        }
    }
    let mut r = q.call().map_err(say)?;
    if r.status() == 304 {
        return Ok(None);
    }
    let head = |k: &str| {
        r.headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned()
    };
    let (etag, since) = (head("etag"), head("last-modified"));
    let body = r
        .body_mut()
        .with_config()
        .limit(32 << 20)
        .read_to_vec()
        .map_err(say)?;
    let text = ics::unfold(&body);
    drop(body);
    if !is_calendar(&text) {
        return Err("Cette adresse ne mène pas à un agenda".into());
    }
    // Google date chaque réponse de l'instant : ces lignes ne comptent pas.
    let mut h = DefaultHasher::new();
    text.lines()
        .filter(|x| !x.starts_with("DTSTAMP"))
        .for_each(|x| x.hash(&mut h));
    let print = h.finish();
    let same = l.day == today && l.print == print;
    (l.etag, l.since, l.print, l.day) = (etag, since, print, today);
    if same {
        return Ok(None);
    }
    let (from, to) = window(today);
    let c = ics::read(&text, from, to);
    l.events = c.events;
    Ok(Some(c.name))
}
/// Ce qu'on garde : deux mois passés, treize à venir.
fn window(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    (
        today - chrono::Duration::days(62),
        today + chrono::Duration::days(400),
    )
}
fn is_calendar(text: &str) -> bool {
    const HEAD: &str = "BEGIN:VCALENDAR";
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .get(..HEAD.len())
        .is_some_and(|x| x.eq_ignore_ascii_case(HEAD))
}
/// Relit un fichier importé : la période qu'on montre avance avec les jours.
fn open_copy(dir: &Path, url: &str, l: &mut Live) -> Result<Option<String>, String> {
    let today = Local::now().date_naive();
    if l.day == today {
        return Ok(None);
    }
    let b = ours(url)
        .and_then(|n| std::fs::read(dir.join(n)).ok())
        .ok_or("Le fichier importé a disparu : dépose-le à nouveau")?;
    let (from, to) = window(today);
    let c = ics::read(&ics::unfold(&b), from, to);
    (l.events, l.day) = (c.events, today);
    Ok(Some(c.name))
}
/// Relit l'agenda d'un compte, si quelque chose y a bougé.
fn pull(c: &Client, a: &Account, url: &str, l: &mut Live) -> Result<Option<String>, Fault> {
    let today = Local::now().date_naive();
    let mark = c.mark(url)?;
    if l.day == today && !mark.is_empty() && l.etag == mark {
        return Ok(None);
    }
    let (from, to) = window(today);
    let mut v = vec![];
    for (href, text) in c.list(url, from, to)? {
        let one = ics::read_as(&ics::unfold(text.as_bytes()), from, to, Some(&a.user));
        v.extend(one.events.into_iter().map(|e| Event {
            href: href.clone(),
            ..e
        }));
        if v.len() > 20_000 {
            break;
        }
    }
    v.sort_by_key(|e| e.at);
    (l.events, l.day, l.etag) = (v, today, mark);
    // Son nom est venu avec la liste des agendas.
    Ok(Some(String::new()))
}

/// Le message d'origine peut contenir l'adresse secrète : on ne le montre jamais.
fn say(e: ureq::Error) -> String {
    use ureq::Error::*;
    match e {
        StatusCode(401 | 403 | 404 | 410) => {
            "Adresse refusée. Réinitialisée, peut-être : colle la nouvelle".into()
        }
        StatusCode(n) => format!("Le serveur répond par une erreur {n}, nouvel essai bientôt"),
        BodyExceedsLimit(_) => "Agenda trop gros (plus de 32 Mo)".into(),
        Io(_) | Timeout(_) | HostNotFound | ConnectionFailed => {
            "Pas de réponse, nouvel essai bientôt".into()
        }
        _ => "Lecture impossible, nouvel essai bientôt".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    #[test]
    fn adresses() {
        assert_eq!(
            check(" webcal://p01-caldav.icloud.com/published/2/x \n").unwrap(),
            "https://p01-caldav.icloud.com/published/2/x"
        );
        for u in [
            "webcal://a.fr/x.ics",
            "WebCal://a.fr/x.ics",
            "webcals://a.fr/x.ics",
        ] {
            assert_eq!(check(u).unwrap(), "https://a.fr/x.ics")
        }
        assert!(check("fichier:0123456789abcdef-0123456789abcdef.ics").is_err());
        assert!(
            check("https://www.icloud.com/calendar/")
                .unwrap_err()
                .contains("public")
        );
        assert_eq!(source("https://p01-caldav.icloud.com/x"), "iCloud");
        assert_eq!(source("https://calendar.google.com/x"), "Google");
        assert_eq!(source("https://pasgoogle.com/x"), "Agenda");
        assert!(
            check("https://calendar.google.com/calendar/ical/a%40b/private-0/basic.ics").is_ok()
        );
        assert!(
            check("https://calendar.google.com/calendar/embed?src=a")
                .unwrap_err()
                .contains("secrète")
        );
        for bad in [
            "",
            "https://",
            "http://exemple.fr/a.ics",
            "file:///etc/passwd",
            "https://a.fr/x y",
        ] {
            assert!(check(bad).is_err(), "{bad}")
        }
    }
    /// Un faux serveur : même agenda redaté, puis 304, puis erreur. Rien n'est relu pour rien, rien ne se perd.
    #[test]
    fn lecture_econome() {
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/secret-abc/basic.ics", srv.local_addr().unwrap());
        let day = Local::now().format("%Y%m%d");
        let cal = move |stamp: u32| {
            format!(
                "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Perso\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTAMP:2026010{stamp}T000000Z\r\nDTSTART;VALUE=DATE:{day}\r\nSUMMARY:Essai\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            )
        };
        let h = std::thread::spawn(move || {
            let mut asked = vec![];
            for i in 0..5 {
                let (mut c, _) = srv.accept().unwrap();
                let mut b = [0; 4096];
                let n = c.read(&mut b).unwrap();
                asked.push(String::from_utf8_lossy(&b[..n]).to_ascii_lowercase());
                let (st, body) = match i {
                    0 | 1 => ("200 OK", cal(i + 1)),
                    2 => ("304 Not Modified", String::new()),
                    3 => ("404 Not Found", String::new()),
                    _ => ("200 OK", "<html>".into()),
                };
                write!(c, "HTTP/1.1 {st}\r\nETag: \"v{i}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            asked
        });
        let ag: ureq::Agent = ureq::Agent::config_builder().proxy(None).build().into();
        let mut l = Live {
            key: 0,
            hue: 0,
            on: true,
            lock: true,
            next: Instant::now(),
            last: None,
            fails: 0,
            print: 0,
            day: NaiveDate::MIN,
            etag: String::new(),
            since: String::new(),
            at: None,
            events: vec![],
        };
        assert_eq!(
            refresh(&ag, &url, &mut l).unwrap().as_deref(),
            Some("Perso")
        );
        assert!(l.events.len() == 1 && l.events[0].all_day);
        assert!(
            refresh(&ag, &url, &mut l).unwrap().is_none(),
            "seule la date de la réponse a changé"
        );
        assert!(refresh(&ag, &url, &mut l).unwrap().is_none(), "304");
        for _ in 0..2 {
            let e = refresh(&ag, &url, &mut l).unwrap_err();
            assert!(!e.contains("secret-abc") && !e.contains("127.0"), "{e}")
        }
        assert_eq!(l.events.len(), 1, "un échec ne vide pas l'agenda");
        let asked = h.join().unwrap();
        assert!(
            !asked[0].contains("if-none-match")
                && asked[1].contains("if-none-match: \"v0\"")
                && asked[2].contains("if-none-match: \"v1\"")
        );
    }
    #[test]
    fn une_seule_fois() {
        let s = Shared::demo();
        let e = Event {
            title: "Réunion".into(),
            at: Local::now(),
            ..Default::default()
        };
        let l = |key, on| Live {
            key,
            hue: key as u16,
            on,
            lock: true,
            next: Instant::now(),
            last: None,
            fails: 0,
            print: 0,
            day: NaiveDate::MIN,
            etag: String::new(),
            since: String::new(),
            at: None,
            events: vec![Event {
                title: if key == 1 { "Réunion" } else { "réunion " }.into(),
                ..e.clone()
            }],
        };
        publish(&s, &[l(1, true), l(2, true)]);
        assert_eq!(s.get().agenda.len(), 1);
        publish(&s, &[l(1, false), l(2, true)]);
        assert_eq!(s.get().agenda[0].hue, Some(2));
        publish(&s, &[l(1, false)]);
        assert!(s.get().agenda.is_empty());

        // Doublon : la copie modifiable l'emporte, tout en gardant le lien de visio de la copie en lecture seule.
        let mut ro = l(1, true);
        ro.lock = true;
        ro.events[0].join = Some("https://meet.google.com/abc-defg-hij".into());
        let mut rw = l(2, true);
        rw.lock = false;
        rw.events[0].join = None;
        publish(&s, &[ro, rw]);
        assert_eq!(s.get().agenda.len(), 1);
        assert!(!s.get().agenda[0].locked);
        assert_eq!(
            s.get().agenda[0].join.as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
    }

    fn ics(name: &str, title: &str) -> String {
        let day = Local::now().format("%Y%m%d");
        format!(
            "BEGIN:VCALENDAR\r\n{name}BEGIN:VEVENT\r\nUID:1\r\nDTSTART;VALUE=DATE:{day}\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }
    #[test]
    fn importer_un_fichier() {
        let dir = std::env::temp_dir().join(format!("lucarne-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let keep = dir.join("gardés");
        let s = Shared::demo();
        s.get().feeds.clear();
        let one = dir.join("Vacances.ics");
        std::fs::write(&one, ics("", "Ski")).unwrap();
        let go = |f: &Path| import_to(&s, &[f.to_owned()], &keep).map(|d| d.say);
        assert_eq!(
            go(&one).unwrap(),
            "« Vacances » est dans ta journée : un rendez-vous à venir"
        );
        assert!(go(&one).unwrap().contains("déjà"));
        // Le même agenda, exporté plus tard : il se met à jour, et garde sa couleur.
        s.get().feeds[0].hue = 20;
        std::fs::write(&one, ics("", "Luge")).unwrap();
        go(&one).unwrap();
        let f = s.get().feeds.clone();
        assert!(f.len() == 1 && f[0].hue == 20 && f[0].from() == "Fichier importé");
        assert!(!f[0].writes() && ours(&f[0].url).is_some());
        let mut l = live(1);
        open_copy(&keep, &f[0].url, &mut l).unwrap();
        assert_eq!(l.events[0].title, "Luge");
        // Une archive comme celle de Google : des dossiers, d'autres fichiers, un chemin piégé, deux fois le même nom.
        let z = dir.join("export.ZIP");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (n, b) in [
            ("Takeout/lisez-moi.txt", "bonjour".to_owned()),
            (
                "Takeout/Agenda/perso.ics",
                ics("X-WR-CALNAME:Perso\r\n", "a"),
            ),
            ("../../perso.ics", ics("X-WR-CALNAME:Perso\r\n", "b")),
            ("__MACOSX/._perso.ics", "x".into()),
        ] {
            w.start_file(n, o).unwrap();
            w.write_all(b.as_bytes()).unwrap()
        }
        w.finish().unwrap();
        assert!(calendar(&z) && calendar(&one) && !calendar(Path::new("a.txt")));
        assert!(go(&z).unwrap().starts_with("2 agendas"));
        assert_eq!(s.get().feeds.len(), 3);
        assert_eq!(std::fs::read_dir(&keep).unwrap().count(), 4);
        assert!(!dir.join("perso.ics").exists());
        // Rien d'utile dedans, ou pas un agenda : on le dit.
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        w.start_file("a.txt", o).unwrap();
        w.finish().unwrap();
        assert!(!calendar(&z) && go(&z).unwrap_err().contains("Aucun agenda"));
        std::fs::write(&one, "<html>").unwrap();
        assert!(go(&one).unwrap_err().contains("n'est pas un agenda"));
        assert!(go(&dir.join("absent.ics")).is_err());
        for u in [
            "fichier:../../x.ics",
            "fichier:/etc/passwd",
            "fichier:a.ics",
            "https://a.fr",
        ] {
            assert!(ours(u).is_none(), "{u}")
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    fn hour_of(e: &Event) -> New {
        New {
            title: e.title.clone(),
            at: e.at,
            end: e.end,
            all_day: e.all_day,
        }
    }
    fn live(key: u64) -> Live {
        Live::new(key, 1, true, false)
    }
    /// La réponse du serveur s'est perdue : pas de doublon à l'écran, et le supprimer le reprend aussi là-bas.
    #[test]
    fn annuler_un_envoi() {
        let s = Shared::demo();
        let a = Account {
            who: Who::Apple,
            user: "lea@icloud.com".into(),
        };
        let f = Feed {
            url: "https://p1-caldav.icloud.com/1/perso/".into(),
            on: true,
            write: true,
            main: true,
            account: Some(a),
            ..Default::default()
        };
        {
            let mut d = s.get();
            d.feeds = vec![f.clone()];
            d.store.events.clear();
            for _ in 0..2 {
                book(
                    &mut d,
                    "Dentiste",
                    Local::now() + chrono::Duration::hours(2),
                    None,
                );
            }
        }
        let e = s.get().store.events[0].clone();
        let href = crate::caldav::place(&f.url, &e.send.as_ref().unwrap().uid);
        let far = |s: &S| {
            let mut l = live(f.key());
            l.events = vec![Event {
                title: "Dentiste".into(),
                at: e.at,
                href: href.clone(),
                ..Default::default()
            }];
            publish(s, &[l]);
            s.get().agenda.len()
        };
        assert_eq!(far(&s), 0, "la copie qui attend le montre déjà");
        erase(&s, &e, false);
        {
            let d = s.get();
            let g = &d.store.gone;
            assert!(g.len() == 1 && g[0].href == href && g[0].quiet);
        }
        assert_eq!(far(&s), 0, "supprimé : il ne revient pas");
        s.get().store.gone.clear();
        assert_eq!(far(&s), 1);
    }
    /// Un rendez-vous gardé dans Lucarne : changer l'heure garde la durée, et tout s'annule.
    #[test]
    fn changer_ici() {
        let s = Shared::demo();
        let at = Local::now() + chrono::Duration::days(1);
        let h = chrono::Duration::hours;
        let e = Event {
            title: "Sport".into(),
            at,
            end: Some(at + h(2)),
            ..Default::default()
        };
        s.get().store.events = vec![e.clone()];
        let new = |title: &str, at, end| New {
            title: title.into(),
            at,
            end,
            all_day: false,
        };
        edit(&s, &e, new("Sport", at + h(3), None));
        let x = s.get().store.events[0].clone();
        assert!(x.at == at + h(3) && x.end == Some(at + h(5)));
        assert!(s.undo() && s.get().store.events == [e.clone()]);
        erase(&s, &e, false);
        assert!(s.get().store.events.is_empty());
        assert!(s.undo() && s.get().store.events == [e]);
        assert!(!s.undo(), "une seule fois");
        // Toute une série revient d'un coup.
        let one = |d| Event {
            title: "Point".into(),
            at: at + chrono::Duration::weeks(d),
            href: "https://exemple.org/s.ics".into(),
            series: true,
            ..Default::default()
        };
        s.get().agenda = Arc::new((0..4).map(one).collect());
        erase(&s, &one(1), true);
        assert!(s.get().agenda.is_empty());
        assert!(s.undo() && s.get().agenda.len() == 4 && s.get().store.gone.is_empty());
        erase(&s, &one(1), false);
        assert!(
            s.get().agenda.len() == 3
                && s.undo()
                && *s.get().agenda == (0..4).map(one).collect::<Vec<_>>()
        );
    }
    /// Google en lecture seule : la page s'ouvre remplie, et la copie d'ici s'efface quand le rendez-vous revient.
    #[test]
    fn confier_a_google() {
        use chrono::TimeZone;
        let s = Shared::demo();
        let at = Local.with_ymd_and_hms(2027, 1, 12, 14, 30, 0).unwrap();
        let e = Event {
            title: "Dentiste & co".into(),
            at,
            ..Default::default()
        };
        let u = filled(&e);
        let z = |h| {
            (at + chrono::Duration::hours(h))
                .to_utc()
                .format("%Y%m%dT%H%M%SZ")
                .to_string()
        };
        assert!(u.contains("text=Dentiste%20%26%20co&dates="), "{u}");
        assert!(u.ends_with(&format!("{}/{}", z(0), z(1))), "{u}");
        let mut google = Feed {
            url: "https://calendar.google.com/calendar/ical/a/private-b/basic.ics".into(),
            on: true,
            ..Default::default()
        };
        {
            let mut d = s.get();
            d.feeds = vec![google.clone()];
            assert!(offers(&d, &e));
            google.on = false;
            d.feeds = vec![google];
            assert!(!offers(&d, &e));
            // Une copie qu'on n'a pas confiée à Google reste, même jumelle.
            d.store.events = vec![
                e.clone(),
                Event {
                    handed: true,
                    ..e.clone()
                },
            ];
        }
        let mut l = live(7);
        publish(&s, &[]);
        assert_eq!(
            s.get().store.events.len(),
            2,
            "pas encore revenu : rien ne s'efface"
        );
        l.events = vec![Event {
            end: Some(at + chrono::Duration::hours(2)),
            ..e.clone()
        }];
        publish(&s, &[l]);
        let d = s.get();
        assert!(d.store.events.len() == 1 && !d.store.events[0].handed);
    }
    #[test]
    fn mot_de_passe_d_apple() {
        for ok in [
            "abcd-efgh-ijkl-mnop",
            " abcd-efgh-ijkl-mnop\n",
            "abcdefghijklmnop",
            "abcd efgh\u{a0}ijkl mnop",
        ] {
            assert!(app_key(ok).is_some(), "{ok}")
        }
        for no in [
            "",
            "MonVraiMotDePasse1!",
            "abcd-efgh-ijkl",
            "abcd-efgh-ijkl-mno1",
            "-abcdefghijklmnop",
        ] {
            assert!(app_key(no).is_none(), "{no}")
        }
        let s = Shared::demo();
        assert!(connect(&s, Who::Apple, "lea", "abcd-efgh-ijkl-mnop").is_err());
        // Même refusé, il sort de l'historique du presse-papiers.
        s.get().clips = ["vrai mot de passe".into(), "autre".into()].into();
        assert!(connect(&s, Who::Apple, "lea@icloud.com", "vrai mot de passe").is_err());
        assert!(!s.get().link.busy, "rien n'est parti");
        assert_eq!(s.get().clips, [ClipEntry::from("autre")]);
        // Un refus d'Apple n'arrête pas l'écoute : la copie suivante sera essayée.
        wait_for(&s, Some(Want::Key(Who::Apple, "lea@icloud.com".into())));
        // Copié pendant qu'une connexion est en route, un mot de passe n'entre pas davantage dans l'historique.
        s.get().link.busy = true;
        s.copied(ClipEntry::Text("abcd-efgh-ijkl-mnop".into()));
        assert_eq!(s.get().clips, [ClipEntry::from("autre")]);
        s.get().link.busy = false;
        s.get().link.begin();
        assert!(matches!(
            s.get().link.want,
            Some((Want::Key(Who::Apple, _), _))
        ));
    }
    #[test]
    fn copier_suffit() {
        const SECRET: &str = "https://calendar.google.com/calendar/ical/a%40b/private-0/basic.ics";
        let s = Shared::demo();
        s.get().feeds.clear();
        s.get().clips.clear();
        // Assistant fermé : une copie reste une copie.
        s.copied(ClipEntry::Text(SECRET.into()));
        assert!(s.get().feeds.is_empty() && s.get().clips.len() == 1);
        s.get().clips.clear();
        let done = |s: &S| {
            for _ in 0..200 {
                std::thread::sleep(Duration::from_millis(10));
                if !s.get().link.busy {
                    return;
                }
            }
            panic!("pas de réponse")
        };
        wait_for(&s, Some(Want::Address));
        s.copied(ClipEntry::Text("une phrase sans rapport".into()));
        assert!(!s.get().link.busy && s.get().clips.len() == 1);
        // L'adresse de la page, puis la publique : on dit quoi copier à la place, et on attend toujours.
        for (bad, say) in [
            (
                "https://calendar.google.com/calendar/u/0/r/settings",
                "tout en bas",
            ),
            (
                "https://calendar.google.com/calendar/ical/a/public/basic.ics",
                "publique",
            ),
        ] {
            s.copied(ClipEntry::Text(bad.into()));
            done(&s);
            assert!(s.get().link.err.as_ref().unwrap().contains(say), "{bad}");
            assert!(s.get().link.want.is_some());
        }
        s.copied(ClipEntry::Text(SECRET.into()));
        done(&s);
        let d = s.get();
        assert_eq!(d.link.done.as_ref().unwrap().say, "Agenda Google ajouté");
        assert!(d.feeds.len() == 1 && d.link.want.is_none() && d.link.err.is_none());
        assert_eq!(
            d.clips.len(),
            1,
            "l'adresse secrète n'entre pas dans l'historique"
        );
    }
    fn found(n: &str, write: bool) -> crate::caldav::Found {
        crate::caldav::Found {
            name: n.into(),
            url: format!("https://p1-caldav.icloud.com/1/{n}/"),
            write,
        }
    }
    #[test]
    fn relier_puis_quitter() {
        let s = Shared::demo();
        s.get().feeds.clear();
        s.get().store.events.clear();
        let a = Account {
            who: Who::Apple,
            user: "lea@icloud.com".into(),
        };
        // Sans compte, un rendez-vous reste ici, et la barre ne prétend rien d'autre.
        assert_eq!(
            book(&mut s.get(), "A", Local::now(), None).0,
            "« A » ajouté"
        );
        let say = joined(
            &s,
            &a,
            vec![
                found("Fériés", false),
                found("Perso", true),
                found("Pro", true),
            ],
        );
        assert!(
            say.feeds.len() == 3 && say.say == "iCloud est relié",
            "{say:?}"
        );
        assert_eq!(
            book(&mut s.get(), "B", Local::now(), None).0,
            "« B » ajouté dans Perso"
        );
        assert!(
            s.get()
                .store
                .events
                .iter()
                .any(|e| e.title == "B" && e.send.is_some())
        );
        // Relié une seconde fois : rien en double, et les choix restent.
        s.get().feeds[1].name = "Moi".into();
        joined(&s, &a, vec![found("Perso", true), found("Pro", true)]);
        assert!(s.get().feeds.len() == 3 && s.get().feeds[1].name == "Moi");
        // L'agenda où ça allait s'en va : l'autre du même compte prend le relais.
        remove(&s, &found("Perso", true).url);
        assert_eq!(target(&s.get().feeds).unwrap().name, "Pro");
        leave(&s, &a);
        assert!(s.get().feeds.is_empty());
        // Ce qui attendait encore reste dans Lucarne.
        let mut o = Outbox::default();
        o.run(&s, &[], 1, &mut []);
        assert!(s.get().store.events.iter().all(|e| e.send.is_none()) && !o.waits);
        assert_eq!(s.get().store.events.len(), 2);
    }
    /// Contre un vrai serveur jetable : `packaging/essai-agenda.sh cargo test`.
    /// Un mot de passe refusé : le rendez-vous reste à envoyer, et on le dit. Il n'est ni perdu, ni rendu à Lucarne seule.
    #[test]
    fn refus_sans_perte() {
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/essai/perso/", srv.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            let (mut c, _) = srv.accept().unwrap();
            crate::caldav::heard(&mut c);
            write!(
                c,
                "HTTP/1.1 401 Non\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap()
        });
        let s = Shared::demo();
        let a = Account {
            who: Who::Apple,
            user: "essai".into(),
        };
        let f = Feed {
            url,
            on: true,
            account: Some(a.clone()),
            write: true,
            main: true,
            ..Default::default()
        };
        {
            let mut d = s.get();
            d.store.events.clear();
            (d.toast, d.feeds) = (None, vec![f.clone()]);
            book(
                &mut d,
                "Piscine",
                Local::now() + chrono::Duration::hours(3),
                None,
            );
        }
        let mut o = Outbox::default();
        o.doors
            .insert(a.clone(), (Instant::now(), Arc::new(Client::essai("faux"))));
        let mut l = [live(f.key())];
        o.run(&s, &[f], 1, &mut l);
        t.join().unwrap();
        let d = s.get();
        assert!(d.store.events.len() == 1 && d.store.events[0].send.is_some());
        assert!(o.waits, "il repartira");
        assert!(o.doors.is_empty(), "avec le nouveau mot de passe");
        assert!(d.toast.as_ref().is_some_and(|t| t.0.contains("Piscine")));
    }
    /// Mot de passe changé chez Apple : une suppression ou un changement demandés entre-temps attendent aussi.
    #[test]
    fn refus_garde_tout() {
        for edit in [false, true] {
            let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/essai/perso/", srv.local_addr().unwrap());
            let href = format!("{url}a.ics");
            let t = std::thread::spawn(move || {
                let (mut c, _) = srv.accept().unwrap();
                crate::caldav::heard(&mut c);
                write!(
                    c,
                    "HTTP/1.1 401 Non\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap()
            });
            let s = Shared::demo();
            let a = Account {
                who: Who::Apple,
                user: "essai".into(),
            };
            let f = Feed {
                url,
                on: true,
                account: Some(a.clone()),
                write: true,
                ..Default::default()
            };
            let was = Event {
                title: "Piscine".into(),
                at: Local::now() + chrono::Duration::hours(3),
                href: href.clone(),
                ..Default::default()
            };
            {
                let mut d = s.get();
                d.store.events.clear();
                (d.store.gone, d.store.edits) = (vec![], vec![]);
                (d.toast, d.feeds) = (None, vec![f.clone()]);
                let hold = Instant::now();
                if edit {
                    d.store.edits.push(Edit {
                        feed: f.key(),
                        href,
                        title: "Piscine à deux".into(),
                        at: was.at,
                        end: None,
                        all_day: false,
                        was,
                        hold,
                    })
                } else {
                    d.store.gone.push(Gone {
                        feed: f.key(),
                        href,
                        title: was.title,
                        once: None,
                        quiet: false,
                        hold,
                    })
                }
            }
            let mut o = Outbox::default();
            o.doors
                .insert(a.clone(), (Instant::now(), Arc::new(Client::essai("faux"))));
            let mut l = [live(f.key())];
            o.run(&s, &[f], 1, &mut l);
            t.join().unwrap();
            let d = s.get();
            assert_eq!(d.store.gone.len() + d.store.edits.len(), 1, "{edit}");
            assert!(o.waits && o.doors.is_empty(), "{edit} : il repartira");
            let said = d.toast.as_ref().map_or("", |t| t.0.as_str());
            assert!(said.contains("plus tard"), "{edit} : {said}");
        }
    }
    #[test]
    #[ignore = "demande un serveur jetable : packaging/essai-agenda.sh"]
    fn de_la_barre_au_serveur() {
        let door = std::env::var("LUCARNE_AGENDA").unwrap();
        let _seul = crate::caldav::ESSAI
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let s = Shared::demo();
        s.get().store.events.clear();
        let a = Account {
            who: Who::Apple,
            user: "essai".into(),
        };
        let url = format!("{door}essai/perso/");
        let f = Feed {
            name: "Perso".into(),
            url: url.clone(),
            on: true,
            account: Some(a.clone()),
            write: true,
            main: true,
            ..Default::default()
        };
        s.get().feeds = vec![f.clone()];
        let mut o = Outbox::default();
        o.doors.insert(
            a.clone(),
            (Instant::now(), Arc::new(Client::essai("secret"))),
        );
        let mut l = [live(f.key())];
        let at = Local::now() + chrono::Duration::hours(3);
        book(&mut s.get(), "Piscine", at, None);
        let feeds = [f.clone()];
        assert!(o.run(&s, &feeds, 1, &mut l));
        publish(&s, &l);
        assert!(s.get().store.events.is_empty() && s.get().agenda.len() == 1);
        // Relu du serveur : le même, et on peut le supprimer.
        pull(&o.doors[&a].1, &a, &url, &mut l[0]).unwrap();
        publish(&s, &l);
        let e = s.get().agenda[0].clone();
        assert!(e.title == "Piscine" && !e.locked && !e.href.is_empty());
        // Changé, puis annulé : rien ne part. Changé pour de bon : le serveur suit.
        let (to, end) = (
            at + chrono::Duration::hours(1),
            at + chrono::Duration::hours(3),
        );
        let new = New {
            title: "Natation".into(),
            at: to,
            end: Some(end),
            all_day: false,
        };
        edit(&s, &e, new.clone());
        assert!(s.get().agenda[0].title == "Natation" && s.undo());
        assert!(s.get().agenda[0] == e && s.get().store.edits.is_empty());
        edit(&s, &e, new.clone());
        o.run(&s, &feeds, 2, &mut l);
        assert!(
            o.held.is_some() && !s.get().store.edits.is_empty(),
            "le délai"
        );
        s.get().store.edits[0].hold = Instant::now();
        o.run(&s, &feeds, 3, &mut l);
        assert!(s.get().store.edits.is_empty());
        pull(&o.doors[&a].1, &a, &url, &mut l[0]).unwrap();
        publish(&s, &l);
        let e = s.get().agenda[0].clone();
        assert!(e.title == "Natation" && e.end.unwrap() - e.at == chrono::Duration::hours(2));
        // En journée entière, puis de nouveau à une heure.
        let hour = hour_of(&e);
        let day = (e.at.date_naive() + chrono::Days::new(1))
            .and_time(chrono::NaiveTime::MIN)
            .and_local_timezone(Local)
            .unwrap();
        let whole = New {
            title: e.title.clone(),
            at: day,
            end: None,
            all_day: true,
        };
        let mut e = e;
        for (turn, x) in [(4, whole), (5, hour)] {
            edit(&s, &e, x.clone());
            s.get().store.edits[0].hold = Instant::now();
            o.run(&s, &feeds, turn, &mut l);
            pull(&o.doors[&a].1, &a, &url, &mut l[0]).unwrap();
            publish(&s, &l);
            e = s.get().agenda[0].clone();
            assert!(e.all_day == x.all_day && e.at == x.at, "{e:?}");
        }
        // Ajouté, arrivé, puis annulé : il disparaît tout de suite, ici et là-bas.
        s.get().store.gone.clear();
        let (_, add) = book(&mut s.get(), "Yoga", at, None);
        s.offer("", crate::state::Back::Agenda(Back::Added(add)));
        o.run(&s, &feeds, 6, &mut l);
        publish(&s, &l);
        assert!(s.get().agenda.len() == 2 && s.undo() && s.get().agenda.len() == 1);
        o.run(&s, &feeds, 7, &mut l);
        assert!(s.get().store.gone.is_empty());
        pull(&o.doors[&a].1, &a, &url, &mut l[0]).unwrap();
        assert_eq!(l[0].events.len(), 1);
        // Changé puis aussitôt supprimé : le changement attend, et s'efface avec lui.
        edit(
            &s,
            &e,
            New {
                title: "Plongée".into(),
                ..hour_of(&e)
            },
        );
        s.get().store.edits[0].hold = Instant::now();
        let e2 = s.get().agenda[0].clone();
        erase(&s, &e2, false);
        o.run(&s, &feeds, 8, &mut l);
        assert!(
            !s.get().store.edits.is_empty(),
            "rien ne part avant de savoir"
        );
        assert!(s.undo() && s.get().store.gone.is_empty());
        o.run(&s, &feeds, 9, &mut l);
        assert!(s.get().store.edits.is_empty());
        pull(&o.doors[&a].1, &a, &url, &mut l[0]).unwrap();
        publish(&s, &l);
        let e = s.get().agenda[0].clone();
        assert_eq!(e.title, "Plongée");
        // Supprimé, annulé, supprimé.
        erase(&s, &e, false);
        assert!(s.get().agenda.is_empty(), "il disparaît tout de suite");
        assert!(s.undo() && s.get().agenda.len() == 1 && s.get().store.gone.is_empty());
        erase(&s, &e, false);
        s.get().store.gone[0].hold = Instant::now();
        o.run(&s, &feeds, 10, &mut l);
        assert!(s.get().store.gone.is_empty());
        pull(&o.doors[&a].1, &a, &url, &mut l[0]).unwrap();
        assert!(l[0].events.is_empty(), "et vraiment, là-bas aussi");
        // Mauvais mot de passe : rien ne se perd, il attend, et on le dit.
        o.doors
            .insert(a.clone(), (Instant::now(), Arc::new(Client::essai("faux"))));
        book(&mut s.get(), "Cinéma", at, None);
        o.run(&s, &feeds, 11, &mut l);
        assert!(o.waits && s.get().store.events[0].send.is_some());
        assert!(s.get().toast.as_ref().unwrap().0.contains("Cinéma"));
    }
}
