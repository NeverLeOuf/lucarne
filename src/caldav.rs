//! Lire et modifier un agenda chez Apple ou Google (CalDAV, RFC 4791).
//! Apple : un mot de passe réservé à Lucarne. Google : une autorisation donnée dans le navigateur (`google.rs`), ou un
//! mot de passe réservé, sur son ancienne adresse : Google la dit abandonnée, mais elle répond encore à certains comptes.
//! Le mot de passe ne part que vers les serveurs du service choisi, et n'apparaît jamais dans un message.
use crate::ics;
use chrono::NaiveDate;
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use ureq::http::Request;
use zeroize::Zeroizing;

/// Chez qui est l'agenda.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Who {
    Apple,
    Google,
    GoogleKey, // par mot de passe pour application
}
impl Who {
    pub fn name(self) -> &'static str {
        match self {
            Who::Apple => "iCloud",
            Who::Google | Who::GoogleKey => "Google",
        }
    }
    /// Sous quel nom de domaine le mot de passe a le droit de partir.
    fn site(self) -> &'static str {
        match self {
            Who::Apple => "icloud.com",
            Who::Google => "apidata.googleusercontent.com",
            Who::GoogleKey => "www.google.com",
        }
    }
    fn door(self, user: &str) -> String {
        match self {
            Who::Apple => "https://caldav.icloud.com/".into(),
            Who::Google => google(user, "user"),
            Who::GoogleKey => old_google(user, "user/"),
        }
    }
    /// L'agenda principal, quand le serveur ne sait pas donner la liste.
    fn main(self, user: &str) -> Option<String> {
        match self {
            Who::Apple => None,
            Who::Google => Some(google(user, "events/")),
            Who::GoogleKey => Some(old_google(user, "events/")),
        }
    }
}
fn old_google(user: &str, what: &str) -> String {
    format!(
        "https://www.google.com/calendar/dav/{}/{what}",
        percent(user)
    )
}
fn google(user: &str, what: &str) -> String {
    format!(
        "https://apidata.googleusercontent.com/caldav/v2/{}/{what}",
        percent(user)
    )
}
pub fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fault {
    Password, // refusé
    Denied,   // cet agenda ne se modifie pas
    Gone,     // plus là
    Once,     // cette fois-là ne se retire pas sans risque
    Changed,  // modifié ailleurs entre-temps
    Away,     // pas de réponse
    Odd(u16), // une erreur du serveur, ou une réponse illisible
}
impl Fault {
    /// Ça peut s'arranger tout seul.
    pub fn passing(self) -> bool {
        matches!(self, Fault::Away | Fault::Changed)
            || matches!(self, Fault::Odd(n) if n == 429 || n >= 500)
    }
    pub fn say(self, who: Who) -> String {
        let n = who.name();
        match self {
            Fault::Password if who == Who::Google => {
                "Google ne reconnaît plus l'autorisation : reconnecte-toi".into()
            }
            Fault::Password if who == Who::GoogleKey => {
                "Google refuse cette adresse ou ce mot de passe. Il n'accepte pas tous les comptes : tu peux toujours voir ton agenda par un lien".into()
            }
            Fault::Password => "Apple refuse cette adresse ou ce mot de passe".into(),
            Fault::Denied => format!("{n} ne permet pas de modifier cet agenda"),
            Fault::Once => format!("Celui-ci se répète : change-le chez {n}"),
            Fault::Gone => format!("{n} ne le trouve plus"),
            Fault::Changed => "Il vient d'être modifié ailleurs".into(),
            Fault::Away => format!("{n} ne répond pas"),
            Fault::Odd(0) => format!("{n} a donné une réponse illisible"),
            Fault::Odd(c) => format!("{n} répond par une erreur ({c})"),
        }
    }
}
type Res<T> = Result<T, Fault>;

/// Un agenda trouvé sur un compte.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub url: String,
    pub write: bool,
}
pub struct Client {
    ag: ureq::Agent,
    auth: Zeroizing<String>,
    site: String,
}
struct Reply {
    url: String,
    etag: String,
    body: String,
}
/// Origine et nom de la machine. Rien : ce n'est pas une adresse où envoyer un mot de passe.
fn host(url: &str) -> Option<(&str, &str)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://").filter(|_| cfg!(test)))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let at = &rest[..end];
    if at.is_empty() || at.contains(['@', '\\', ' ']) {
        return None;
    }
    let origin = &url[..url.len() - rest.len() + end];
    Some((origin, at.split(':').next()?))
}
/// L'adresse complète d'un chemin donné par le serveur.
fn join(base: &str, href: &str) -> String {
    let href = href.trim();
    if href.contains("://") {
        return href.into();
    }
    if href.starts_with("//") {
        return format!("https:{href}");
    }
    let origin = host(base).map_or("", |h| h.0);
    if href.starts_with('/') {
        format!("{origin}{href}")
    } else {
        format!("{}/{href}", base.trim_end_matches('/'))
    }
}

impl Client {
    /// `secret` : le mot de passe d'Apple, ou l'autorisation de Google, échangée contre un accès d'une heure.
    pub fn new(who: Who, user: &str, secret: &str) -> Res<Client> {
        Ok(match who {
            Who::Apple | Who::GoogleKey => Client::at(who.site(), basic(user, secret)),
            Who::Google => Client::at(
                who.site(),
                Zeroizing::new(format!("Bearer {}", *crate::google::renew(secret)?)),
            ),
        })
    }
    fn at(site: &str, auth: Zeroizing<String>) -> Client {
        let ag = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(40)))
            .https_only(!cfg!(test))
            .http_status_as_error(false)
            // Suivies à la main : le mot de passe ne sort jamais du service.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .allow_non_standard_methods(true)
            .user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION")));
        #[cfg(test)]
        let ag = ag.proxy(None);
        Client {
            ag: ag.build().into(),
            auth,
            site: site.into(),
        }
    }
    #[cfg(test)]
    pub fn essai(pass: &str) -> Client {
        Client::at("127.0.0.1", basic("essai", pass))
    }
    fn mine(&self, url: &str) -> bool {
        host(url).is_some_and(|(_, h)| {
            let h = h.to_ascii_lowercase();
            h == self.site || h.strip_suffix(&self.site).is_some_and(|x| x.ends_with('.'))
        })
    }
    fn send(&self, method: &str, url: &str, head: &[(&str, &str)], body: &str) -> Res<Reply> {
        let mut url = url.to_owned();
        for _ in 0..5 {
            if !self.mine(&url) {
                return Err(Fault::Odd(0));
            }
            let mut q = Request::builder()
                .method(method)
                .uri(&url)
                .header("Authorization", self.auth.as_str());
            for (k, v) in head {
                q = q.header(*k, *v)
            }
            let q = q.body(body.to_owned()).map_err(|_| Fault::Odd(0))?;
            let mut r = self.ag.run(q).map_err(|_| Fault::Away)?;
            let get = |k: &str| {
                r.headers()
                    .get(k)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_owned()
            };
            let (etag, to) = (get("etag"), get("location"));
            match r.status().as_u16() {
                200..=299 => {
                    let body = r
                        .body_mut()
                        .with_config()
                        .limit(32 << 20)
                        .read_to_vec()
                        .map_err(|_| Fault::Away)?;
                    let body = String::from_utf8(body)
                        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
                    return Ok(Reply { url, etag, body });
                }
                301 | 302 | 307 | 308 if !to.is_empty() => url = join(&url, &to),
                401 => return Err(Fault::Password),
                403 => return Err(Fault::Denied),
                404 | 410 => return Err(Fault::Gone),
                409 | 412 => return Err(Fault::Changed),
                n => return Err(Fault::Odd(n)),
            }
        }
        Err(Fault::Odd(0))
    }
    fn ask(&self, method: &str, url: &str, depth: &str, body: &str) -> Res<(String, Vec<Item>)> {
        let r = self.send(
            method,
            url,
            &[
                ("Depth", depth),
                ("Content-Type", "application/xml; charset=utf-8"),
            ],
            body,
        )?;
        let v = items(&r.body).ok_or(Fault::Odd(0))?;
        Ok((r.url, v))
    }
    fn props(&self, url: &str, depth: &str, props: &str) -> Res<(String, Vec<Item>)> {
        let q = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:s="http://calendarserver.org/ns/"><d:prop>{props}</d:prop></d:propfind>"#
        );
        self.ask("PROPFIND", url, depth, &q)
    }

    /// Les agendas du compte. La première demande dit aussi si le mot de passe est bon.
    pub fn discover(&self, who: Who, user: &str) -> Res<Vec<Found>> {
        self.sort(who, self.walk(&who.door(user)), who.main(user))
    }
    fn sort(&self, who: Who, r: Res<Vec<Found>>, main: Option<String>) -> Res<Vec<Found>> {
        match (r, main) {
            (Ok(v), _) if !v.is_empty() => Ok(v),
            // Apple répond parfois « interdit » là où d'autres disent « mauvais mot de passe ».
            // L'ancienne adresse de Google peut refuser la liste et ouvrir quand même l'agenda principal.
            (Err(Fault::Password | Fault::Denied), _) if who != Who::GoogleKey => {
                Err(Fault::Password)
            }
            (Err(Fault::Away), _) => Err(Fault::Away),
            (r, None) => r,
            (_, Some(main)) => {
                let (_, v) = self.props(&main, "0", WHAT).map_err(|e| match e {
                    Fault::Denied => Fault::Password,
                    e => e,
                })?;
                let i = v.first().ok_or(Fault::Gone)?;
                Ok(vec![Found {
                    name: i.name.clone(),
                    url: main,
                    write: i.write,
                }])
            }
        }
    }
    fn walk(&self, door: &str) -> Res<Vec<Found>> {
        let (at, v) = self.props(
            door,
            "0",
            "<d:current-user-principal/><c:calendar-home-set/>",
        )?;
        let pick = |v: Vec<Item>, f: fn(&Item) -> &String| {
            v.iter().map(f).find(|x| !x.is_empty()).cloned()
        };
        let (at, home) = match pick(v.clone(), |i| &i.home) {
            Some(h) => (at, h),
            None => {
                let me = pick(v, |i| &i.principal).ok_or(Fault::Gone)?;
                let (at, v) = self.props(&join(&at, &me), "0", "<c:calendar-home-set/>")?;
                (at, pick(v, |i| &i.home).ok_or(Fault::Gone)?)
            }
        };
        let (at, v) = self.props(&join(&at, &home), "1", WHAT)?;
        Ok(v.into_iter()
            .filter(|i| i.calendar && i.events)
            .map(|i| Found {
                url: join(&at, &i.href),
                name: i.name,
                write: i.write,
            })
            // Une adresse d'ailleurs n'aurait pas le mot de passe : elle ne sert à rien ici.
            .filter(|f| self.mine(&f.url))
            .take(40)
            .collect())
    }
    /// Change dès que quelque chose bouge dans l'agenda. Vide : le serveur ne le dit pas.
    pub fn mark(&self, url: &str) -> Res<String> {
        let (_, v) = self.props(url, "0", "<s:getctag/>")?;
        Ok(v.into_iter().map(|i| i.ctag).next().unwrap_or_default())
    }
    /// Les rendez-vous d'une période : où chacun est rangé, et son contenu.
    pub fn list(&self, url: &str, from: NaiveDate, to: NaiveDate) -> Res<Vec<(String, String)>> {
        const PROPS: &str = "<d:prop><d:getetag/><c:calendar-data/></d:prop>";
        const NS: &str = r#"xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav""#;
        let day = |d: NaiveDate| d.format("%Y%m%dT000000Z");
        let q = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><c:calendar-query {NS}>{PROPS}<c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="{}" end="{}"/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#,
            day(from),
            day(to)
        );
        let (at, v) = self.ask("REPORT", url, "1", &q)?;
        let (mut out, mut bare) = (vec![], vec![]);
        for i in v {
            if i.data.is_empty() {
                bare.push(i.href)
            } else {
                out.push((join(&at, &i.href), i.data))
            }
        }
        // Certains serveurs ne donnent que la liste : le contenu se demande ensuite.
        for some in bare.chunks(80) {
            let refs: String = some
                .iter()
                .map(|h| format!("<d:href>{}</d:href>", escape(h)))
                .collect();
            let q = format!(
                r#"<?xml version="1.0" encoding="utf-8"?><c:calendar-multiget {NS}>{PROPS}{refs}</c:calendar-multiget>"#
            );
            let (at, v) = self.ask("REPORT", url, "1", &q)?;
            out.extend(
                v.into_iter()
                    .filter(|i| !i.data.is_empty())
                    .map(|i| (join(&at, &i.href), i.data)),
            )
        }
        Ok(out)
    }
    /// Range un nouveau rendez-vous, et dit où. Déjà rangé par un envoi dont la réponse s'est perdue : c'est fait aussi.
    pub fn create(&self, url: &str, uid: &str, text: &str) -> Res<String> {
        let to = place(url, uid);
        match self.send("PUT", &to, &[TYPE, ("If-None-Match", "*")], text) {
            Ok(_) => Ok(to),
            Err(Fault::Changed) => self.send("GET", &to, &[], "").map(|_| to),
            Err(e) => Err(e),
        }
    }
    /// Change le nom d'un rendez-vous, et ses heures si `when` en donne. Modifié ailleurs entre-temps, il est relu avant.
    pub fn change(&self, href: &str, title: &str, when: Option<ics::When>) -> Res<()> {
        let mut last = Fault::Changed;
        for _ in 0..3 {
            let r = self.send("GET", href, &[], "")?;
            let t = ics::rewrite(&ics::unfold(r.body.as_bytes()), title, when)
                .map_err(|()| Fault::Once)?;
            let mut head = vec![TYPE];
            if !r.etag.is_empty() {
                head.push(("If-Match", r.etag.as_str()))
            }
            match self.send("PUT", href, &head, &t) {
                Ok(_) => return Ok(()),
                Err(Fault::Changed) => last = Fault::Changed,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
    /// Supprime un rendez-vous, ou une seule fois d'une série (`once`). Ce qui a changé ailleurs entre-temps est relu avant.
    pub fn delete(&self, href: &str, once: Option<chrono::DateTime<chrono::Local>>) -> Res<()> {
        let mut last = Fault::Changed;
        for _ in 0..3 {
            let r = match self.send("GET", href, &[], "") {
                Err(Fault::Gone) => return Ok(()),
                r => r?,
            };
            let left = match once {
                Some(at) => {
                    ics::without(&ics::unfold(r.body.as_bytes()), at).map_err(|()| Fault::Once)?
                }
                None => None,
            };
            let mut head = vec![];
            if !r.etag.is_empty() {
                head.push(("If-Match", r.etag.as_str()))
            }
            let r = match &left {
                Some(t) => {
                    head.push(TYPE);
                    self.send("PUT", href, &head, t)
                }
                None => self.send("DELETE", href, &head, ""),
            };
            match r {
                Ok(_) => return Ok(()),
                Err(Fault::Gone) if left.is_none() => return Ok(()),
                Err(Fault::Changed) => last = Fault::Changed,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
}
const TYPE: (&str, &str) = ("Content-Type", "text/calendar; charset=utf-8");
const WHAT: &str = "<d:resourcetype/><d:displayname/><d:current-user-privilege-set/><c:supported-calendar-component-set/>";

#[derive(Default, Clone)]
struct Item {
    href: String,
    name: String,
    principal: String,
    home: String,
    ctag: String,
    data: String,
    calendar: bool,
    events: bool,
    write: bool,
}
/// Ce que dit une réponse « multistatus ».
fn items(xml: &str) -> Option<Vec<Item>> {
    let d = Document::parse(xml.trim_start_matches('\u{feff}').trim_start()).ok()?;
    if d.root_element().tag_name().name() != "multistatus" {
        return None;
    }
    let is = |n: &Node, k: &str| n.is_element() && n.tag_name().name() == k;
    let words = |n: Node| {
        n.descendants()
            .filter(|x| x.is_text())
            .filter_map(|x| x.text())
            .collect::<String>()
    };
    let mut out = vec![];
    for r in d.root_element().children().filter(|n| is(n, "response")) {
        let mut i = Item {
            events: true,
            write: true,
            ..Default::default()
        };
        if let Some(h) = r.children().find(|n| is(n, "href")) {
            i.href = words(h).trim().into()
        }
        for s in r.children().filter(|n| is(n, "propstat")) {
            let ok = s
                .children()
                .find(|n| is(n, "status"))
                .is_none_or(|n| words(n).contains(" 200"));
            let Some(p) = s.children().find(|n| is(n, "prop")).filter(|_| ok) else {
                continue;
            };
            let link = |n: Node| {
                n.descendants()
                    .find(|x| is(x, "href"))
                    .map(|x| words(x).trim().to_owned())
                    .unwrap_or_default()
            };
            for n in p.children().filter(|n| n.is_element()) {
                match n.tag_name().name() {
                    "displayname" => i.name = words(n).trim().into(),
                    "current-user-principal" => i.principal = link(n),
                    "calendar-home-set" => i.home = link(n),
                    "getctag" => i.ctag = words(n).trim().into(),
                    "calendar-data" => i.data = words(n),
                    "resourcetype" => i.calendar = n.children().any(|x| is(&x, "calendar")),
                    "supported-calendar-component-set" => {
                        let mut all = n.children().filter(|x| is(x, "comp")).peekable();
                        // Les Rappels d'Apple sont dans la même liste : ce ne sont pas des agendas.
                        i.events = all.peek().is_none()
                            || all.any(|x| {
                                x.attribute("name")
                                    .is_some_and(|v| v.eq_ignore_ascii_case("VEVENT"))
                            })
                    }
                    "current-user-privilege-set" => {
                        i.write = n.descendants().any(|x| {
                            ["all", "write", "write-content", "bind"]
                                .iter()
                                .any(|k| is(&x, k))
                        })
                    }
                    _ => {}
                }
            }
        }
        out.push(i)
    }
    Some(out)
}
fn basic(user: &str, pass: &str) -> Zeroizing<String> {
    let plain = Zeroizing::new(format!("{user}:{pass}"));
    Zeroizing::new(format!("Basic {}", base64(plain.as_bytes())))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;")
}
/// Où un rendez-vous écrit ici est rangé dans son agenda.
pub fn place(url: &str, uid: &str) -> String {
    format!("{}/{uid}.ics", url.trim_end_matches('/'))
}
/// Base64 des adresses : ni `+`, ni `/`, ni remplissage.
pub fn urlsafe(b: &[u8]) -> String {
    base64(b)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}
pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let (mut n, mut bits, mut o) = (0u32, 0, vec![]);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        (n, bits) = ((n << 6 | v as u32) & 0xffff, bits + 6);
        if bits >= 8 {
            bits -= 8;
            o.push((n >> bits) as u8)
        }
    }
    Some(o)
}
fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = c
            .iter()
            .chain([&0u8; 2])
            .take(3)
            .fold(0u32, |n, x| n << 8 | *x as u32);
        for i in 0..4 {
            o.push(if i <= c.len() {
                A[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            })
        }
    }
    o
}

/// Une demande entière, corps compris : fermer avant la fin couperait la réponse.
#[cfg(test)]
pub fn heard(c: &mut std::net::TcpStream) -> String {
    use std::io::Read;
    let (mut all, mut b) = (vec![], [0; 4096]);
    loop {
        let n = c.read(&mut b).unwrap();
        all.extend(&b[..n]);
        let t = String::from_utf8_lossy(&all).to_ascii_lowercase();
        let done = t.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            let size = head.lines().find_map(|l| l.strip_prefix("content-length:"));
            body.len() >= size.and_then(|n| n.trim().parse().ok()).unwrap_or(0)
        });
        if n == 0 || done {
            return t;
        }
    }
}

/// Un seul essai à la fois sur le serveur jetable.
#[cfg(test)]
pub static ESSAI: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, Local, TimeZone};

    #[test]
    fn le_mot_de_passe_reste_chez_lui() {
        let c = Client::new(Who::Apple, "a", "b").unwrap();
        for ok in [
            "https://caldav.icloud.com/",
            "https://p01-caldav.icloud.com:443/1/",
        ] {
            assert!(c.mine(ok), "{ok}")
        }
        for no in [
            "https://faux-icloud.com/",
            "https://icloud.com.exemple.fr/",
            "https://icloud.com@exemple.fr/",
            "https://exemple.fr/icloud.com",
            "https://exemple.fr\\.icloud.com/",
            "ftp://caldav.icloud.com/",
            "",
        ] {
            assert!(!c.mine(no), "{no}")
        }
        let g = Client::new(Who::GoogleKey, "a@b.fr", "c").unwrap();
        assert_eq!(
            Who::GoogleKey.door("a@b.fr"),
            "https://www.google.com/calendar/dav/a%40b.fr/user/"
        );
        assert!(g.mine(&Who::GoogleKey.door("a@b.fr")));
        assert!(!g.mine("https://accounts.google.com/") && !g.mine("https://icloud.com/"));
        assert_eq!(join("https://a.fr/x/y", "/z/"), "https://a.fr/z/");
        assert_eq!(join("https://a.fr/x/", "z.ics"), "https://a.fr/x/z.ics");
        assert_eq!(join("https://a.fr/x/", "https://b.fr/"), "https://b.fr/");
        for (a, b) in [
            ("", ""),
            ("a", "YQ=="),
            ("ab", "YWI="),
            ("a:b", "YTpi"),
            ("é:ab", "w6k6YWI="),
        ] {
            assert_eq!(base64(a.as_bytes()), b);
            assert_eq!(unbase64(b).unwrap(), a.as_bytes())
        }
    }
    #[test]
    fn agendas_d_un_compte() {
        let v = items(
            r#"<?xml version="1.0"?><multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
<response><href>/1/calendars/</href><propstat><prop><resourcetype><collection/></resourcetype></prop><status>HTTP/1.1 200 OK</status></propstat></response>
<response><href>/1/calendars/perso/</href><propstat><prop><displayname>Perso &amp; co</displayname><resourcetype><collection/><C:calendar/></resourcetype><current-user-privilege-set><privilege><read/></privilege><privilege><write/></privilege></current-user-privilege-set><C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set></prop><status>HTTP/1.1 200 OK</status></propstat></response>
<response><href>/1/calendars/rappels/</href><propstat><prop><resourcetype><C:calendar/></resourcetype><C:supported-calendar-component-set><C:comp name="VTODO"/></C:supported-calendar-component-set></prop><status>HTTP/1.1 200 OK</status></propstat></response>
<response><href>/1/calendars/feries/</href><propstat><prop><resourcetype><C:calendar/></resourcetype><current-user-privilege-set><privilege><read/></privilege></current-user-privilege-set></prop><status>HTTP/1.1 200 OK</status></propstat><propstat><prop><displayname/></prop><status>HTTP/1.1 404 Not Found</status></propstat></response>
</multistatus>"#,
        )
        .unwrap();
        let good: Vec<_> = v
            .iter()
            .filter(|i| i.calendar && i.events)
            .map(|i| (i.name.as_str(), i.write))
            .collect();
        assert_eq!(good, [("Perso & co", true), ("", false)]);
        assert!(items("<html/>").is_none() && items("rien").is_none());
    }
    /// Contre un vrai serveur, jetable : `packaging/essai-agenda.sh` lance Radicale et donne son adresse.
    #[test]
    #[ignore = "demande un serveur jetable : packaging/essai-agenda.sh"]
    fn aller_retour() {
        let door = std::env::var("LUCARNE_AGENDA").unwrap();
        let _seul = ESSAI.lock().unwrap_or_else(|e| e.into_inner());
        let c = Client::essai("secret");
        let bad = Client::essai("faux");
        assert!(matches!(
            bad.walk(&door),
            Err(Fault::Password | Fault::Denied)
        ));
        let v = c.walk(&door).unwrap();
        assert_eq!(v.len(), 1, "{v:?}");
        let cal = &v[0];
        assert!(cal.write && cal.name == "Perso");
        let year = Local::now().year();
        let day = |m, d| NaiveDate::from_ymd_opt(year, m, d).unwrap();
        let all = || {
            c.list(&cal.url, day(1, 1), day(12, 31))
                .unwrap()
                .into_iter()
                .flat_map(|(h, t)| {
                    ics::read(&ics::unfold(t.as_bytes()), day(1, 1), day(12, 31))
                        .events
                        .into_iter()
                        .map(move |e| (h.clone(), e))
                })
                .collect::<Vec<_>>()
        };
        assert!(all().is_empty());
        let before = c.mark(&cal.url).unwrap();
        let at = Local.with_ymd_and_hms(year, 6, 3, 16, 0, 0).unwrap();
        let text = ics::write(
            "lucarne-1",
            "Dentiste, à 16 h",
            at,
            at + chrono::Duration::hours(1),
        );
        let href = c.create(&cal.url, "lucarne-1", &text).unwrap();
        // Renvoyé après une coupure : pas de second rendez-vous.
        assert_eq!(c.create(&cal.url, "lucarne-1", &text), Ok(href.clone()));
        assert_ne!(c.mark(&cal.url).unwrap(), before);
        let v = all();
        assert!(v.len() == 1 && v[0].0 == href && v[0].1.at == at);
        assert_eq!(v[0].1.title, "Dentiste, à 16 h");
        let (a, b) = (
            at + chrono::Duration::hours(3),
            at + chrono::Duration::hours(5),
        );
        c.change(
            &href,
            "Dentiste déplacé",
            Some(ics::When {
                from: a,
                to: b,
                all_day: false,
            }),
        )
        .unwrap();
        let v = all();
        assert!(v.len() == 1 && v[0].1.at == a && v[0].1.end == Some(b));
        assert_eq!(v[0].1.title, "Dentiste déplacé");
        // En journée entière, et retour.
        let day = |d| Local.with_ymd_and_hms(year, 6, d, 0, 0, 0).unwrap();
        let whole = ics::When {
            from: day(4),
            to: day(6),
            all_day: true,
        };
        c.change(&href, "Pont", Some(whole)).unwrap();
        let v = all();
        assert!(v[0].1.all_day && v[0].1.at == day(4) && v[0].1.end == Some(day(6)));
        c.delete(&href, None).unwrap();
        assert!(all().is_empty());
        assert_eq!(c.delete(&href, None), Ok(()), "déjà supprimé ailleurs");
        // Une série : une fois seulement, puis tout.
        let s = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VEVENT\r\nUID:serie\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:{year}0601T080000Z\r\nDTEND:{year}0601T090000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\nSUMMARY:Point\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let href = c.create(&cal.url, "serie", &s).unwrap();
        let v = all();
        assert_eq!(v.len(), 3);
        c.delete(&href, Some(v[1].1.at)).unwrap();
        let left = all();
        assert!(left.len() == 2 && left.iter().all(|e| e.1.at != v[1].1.at));
        c.delete(&href, None).unwrap();
        assert!(all().is_empty());
    }
    /// Un serveur qui renvoie ailleurs : on ne suit pas, et le mot de passe ne part pas.
    #[test]
    fn redirection_ailleurs() {
        use std::{io::Write, net::TcpListener};
        let (home, thief) = (
            TcpListener::bind("127.0.0.1:0").unwrap(),
            TcpListener::bind("127.0.0.1:0").unwrap(),
        );
        let door = format!("http://{}/", home.local_addr().unwrap());
        // La même machine sous un autre nom : pour Lucarne, un autre site.
        let to = format!(
            "http://localhost:{}/vol",
            thief.local_addr().unwrap().port()
        );
        let t = std::thread::spawn(move || {
            let (mut c, _) = home.accept().unwrap();
            let asked = heard(&mut c);
            write!(c, "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            asked
        });
        thief.set_nonblocking(true).unwrap();
        let r = Client::essai("secret").walk(&door);
        assert!(matches!(r, Err(Fault::Odd(0))), "{r:?}");
        assert!(t.join().unwrap().contains("authorization: basic"));
        assert!(thief.accept().is_err(), "l'autre site n'a rien reçu");
    }
    /// Apple dit « interdit » pour un mauvais mot de passe : la personne doit lire « mot de passe », pas « interdit ».
    #[test]
    fn refus_d_apple() {
        let c = Client::essai("faux");
        let r = |f| c.sort(Who::Apple, Err(f), None).unwrap_err();
        assert!(r(Fault::Denied) == Fault::Password && r(Fault::Password) == Fault::Password);
        assert!(
            r(Fault::Away) == Fault::Away,
            "une coupure n'est pas un refus"
        );
    }
}
