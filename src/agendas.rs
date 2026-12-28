//! Agendas en ligne, en lecture seule : une adresse iCal par agenda (Google, iCloud, Outlook, Nextcloud…).
//! L'adresse vaut un mot de passe : elle vit dans son propre fichier et n'apparaît jamais dans un message.
use crate::{ics, state::*};
use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(15 * 60);
/// Calendrier ouvert : relu s'il a plus de cinq minutes.
const STALE: Duration = Duration::from_secs(5 * 60);
const HUES: [u16; 6] = [250, 150, 55, 320, 20, 200];

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Feed {
    pub name: String,
    pub url: String,
    pub on: bool,
    pub hue: u16,
}
impl Feed {
    /// Son nom, ou à défaut d'où il vient.
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            source(&self.url)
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
#[derive(Clone, Copy, PartialEq)]
pub enum Guide {
    Google,
    Apple,
}
impl Guide {
    pub const ALL: [Guide; 2] = [Guide::Google, Guide::Apple];
    pub fn name(self) -> &'static str {
        match self {
            Guide::Google => "Google Calendar",
            Guide::Apple => "Apple iCloud",
        }
    }
    /// La page où l'adresse se trouve, sans détour par l'accueil du site.
    pub fn url(self) -> &'static str {
        match self {
            Guide::Google => "https://calendar.google.com/calendar/u/0/r/settings",
            Guide::Apple => "https://www.icloud.com/calendar",
        }
    }
    /// Le chemin, puis quoi faire de ce qu'on a copié.
    pub fn steps(self) -> [&'static str; 2] {
        match self {
            Guide::Google => [
                "Paramètres → Ton agenda → Adresse secrète au format iCal",
                "Copie-la, puis colle-la ici. Elle vaut un mot de passe.",
            ],
            Guide::Apple => [
                "Bouton à droite du calendrier → Calendrier public → Copier le lien",
                "Colle-le ici. Qui a ce lien peut lire ce calendrier.",
            ],
        }
    }
}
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
        return Err("C'est l'adresse de la page. Il faut l'« Adresse secrète au format iCal », qui finit par .ics".into());
    }
    if source(&u) == "iCloud" && !u.contains("/published/") {
        return Err("C'est l'adresse de la page. Il faut le lien du « Calendrier public », qui commence par webcal://".into());
    }
    Ok(u)
}
pub fn add(s: &S, raw: &str) -> Result<(), String> {
    let url = check(raw)?;
    let mut d = s.get();
    if d.feeds.iter().any(|f| f.url == url) {
        return Err("Cet agenda est déjà là".into());
    }
    // L'adresse n'a rien à faire dans l'historique du presse-papiers.
    d.clips
        .retain(|c| c.as_text().is_none_or(|t| t.trim() != raw.trim()));
    let hue = HUES
        .into_iter()
        .find(|h| d.feeds.iter().all(|f| f.hue != *h))
        .unwrap_or(HUES[d.feeds.len() % HUES.len()]);
    d.feeds.push(Feed {
        name: String::new(),
        url,
        on: true,
        hue,
    });
    drop(d);
    changed(s);
    Ok(())
}
/// La liste a changé : l'enregistre et réveille la lecture.
pub fn changed(s: &S) {
    let feeds = {
        let mut d = s.get();
        d.feeds_rev += 1;
        d.feeds.clone()
    };
    save_private(&feeds_path(), &feeds);
    s.poke();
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
    fn due(&self, look: Option<Instant>) -> bool {
        self.on
            && (self.next <= Instant::now()
                || look.is_some_and(|l| self.last.is_some_and(|t| l > t && t.elapsed() > STALE)))
    }
}

/// Dort tant qu'aucun agenda n'est ajouté ; ensuite, une lecture tous les quarts d'heure.
pub fn run(s: &S) {
    let mut live: Vec<Live> = vec![];
    let mut kept: Vec<Kept> = if s.get().feeds.is_empty() {
        vec![]
    } else {
        load(&kept_path())
    };
    let ag: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(40)))
        .https_only(!cfg!(test))
        .user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    loop {
        let (feeds, rev, look) = {
            let d = s.get();
            (d.feeds.clone(), d.feeds_rev, d.feeds_look)
        };
        let before = live.len();
        live.retain(|l| feeds.iter().any(|f| f.key() == l.key));
        let (mut show, mut write) = (live.len() != before, live.len() != before);
        for f in &feeds {
            let key = f.key();
            if let Some(l) = live.iter_mut().find(|l| l.key == key) {
                if (l.on, l.hue) != (f.on, f.hue) {
                    (l.on, l.hue, show) = (f.on, f.hue, true)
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
                key,
                hue: f.hue,
                on: f.on,
                next: Instant::now(),
                last: None,
                fails: 0,
                print: 0,
                day: NaiveDate::MIN,
                etag: String::new(),
                since: String::new(),
                at,
                events: old.map(|k| k.events).unwrap_or_default(),
            });
        }
        kept = vec![];
        if show {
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
            let r = refresh(&ag, &f.url, l);
            l.last = Some(Instant::now());
            // En cas d'échec : une minute, puis deux, quatre… jamais plus d'une demi-heure.
            l.fails = if r.is_err() { l.fails + 1 } else { 0 };
            l.next = Instant::now()
                + if l.fails > 0 {
                    Duration::from_secs(60 << (l.fails - 1).min(5)).min(Duration::from_secs(1800))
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
                let v = s.get().feeds.clone();
                save_private(&feeds_path(), &v)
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
            save_private(&kept_path(), &v);
        }
        if read {
            crate::services::tidy()
        }
        let nap = live
            .iter()
            .filter(|l| l.on)
            .map(|l| l.next.saturating_duration_since(Instant::now()))
            .min()
            .unwrap_or(Duration::from_secs(86_400));
        s.pause(nap, |d| {
            d.feeds_rev != rev || live.iter().any(|l| l.due(d.feeds_look))
        });
    }
}

/// Réunit les agendas actifs. Un rendez-vous présent dans deux agendas n'apparaît qu'une fois.
fn publish(s: &S, live: &[Live]) {
    let mut v: Vec<Event> = live
        .iter()
        .filter(|l| l.on)
        .flat_map(|l| {
            l.events.iter().map(|e| Event {
                hue: Some(l.hue),
                ..e.clone()
            })
        })
        .collect();
    // Le même rendez-vous, recopié d'un agenda à l'autre : une majuscule ou une espace n'en fait pas un second.
    let same = |e: &Event| (e.at, e.title.trim().to_lowercase(), e.end);
    v.sort_by_cached_key(same);
    v.dedup_by_key(|e| same(e));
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
    if !text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_uppercase_prefix("BEGIN:VCALENDAR")
    {
        return Err("Cette adresse ne mène pas à un agenda iCal".into());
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
    let c = ics::read(
        &text,
        today - chrono::Duration::days(62),
        today + chrono::Duration::days(400),
    );
    l.events = c.events;
    Ok(Some(c.name))
}
trait Prefix {
    fn to_ascii_uppercase_prefix(&self, p: &str) -> bool;
}
impl Prefix for str {
    fn to_ascii_uppercase_prefix(&self, p: &str) -> bool {
        self.get(..p.len())
            .is_some_and(|x| x.eq_ignore_ascii_case(p))
    }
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
    use std::io::{Read as _, Write as _};
    #[test]
    fn adresses() {
        assert_eq!(
            check(" webcal://p01-caldav.icloud.com/published/2/x \n").unwrap(),
            "https://p01-caldav.icloud.com/published/2/x"
        );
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
    }
}
