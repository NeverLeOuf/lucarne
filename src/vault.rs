//! Le coffre : les codes à 6 chiffres des connexions en deux étapes.
//! Les clés vivent dans le trousseau du système et, le temps que Lucarne tourne, en mémoire. Jamais dans un fichier de
//! Lucarne, un message, un journal ou l'historique du presse-papiers, et jamais données au serveur MCP.
use crate::{index::fold, state::*, sys::keyring};
use aws_lc_rs::hmac;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

pub mod import;

/// Un texte qu'on ne laisse ni s'écrire dans un journal, ni traîner en mémoire.
#[derive(Clone)]
pub struct Hush(Zeroizing<String>);
impl Hush {
    pub fn new(s: String) -> Hush {
        Hush(Zeroizing::new(s))
    }
    pub fn show(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for Hush {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("…")
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Algo {
    Sha1,
    Sha256,
    Sha512,
}
#[derive(Clone)]
pub struct Account {
    pub id: String,
    pub site: String,
    pub login: String,
    key: Arc<Zeroizing<Vec<u8>>>,
    algo: Algo,
    digits: u32,
    every: u64,
}
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Account(…)")
    }
}
impl Account {
    /// Le code à cet instant, en secondes depuis 1970 (RFC 6238).
    pub fn code(&self, at: u64) -> String {
        let algo = match self.algo {
            Algo::Sha1 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            Algo::Sha256 => hmac::HMAC_SHA256,
            Algo::Sha512 => hmac::HMAC_SHA512,
        };
        let tag = hmac::sign(
            &hmac::Key::new(algo, &self.key),
            &(at / self.every).to_be_bytes(),
        );
        let b = tag.as_ref();
        let o = b.last().map_or(0, |x| (x & 15) as usize);
        let n = b
            .iter()
            .skip(o)
            .take(4)
            .fold(0u32, |n, x| n << 8 | *x as u32)
            & 0x7fff_ffff;
        format!(
            "{:0w$}",
            n % 10u32.pow(self.digits),
            w = self.digits as usize
        )
    }
    /// Part du temps qu'il lui reste, de 1 à 0.
    pub fn left(&self, at: f64) -> f32 {
        let e = self.every as f64;
        (1.0 - at.rem_euclid(e) / e) as f32
    }
    pub fn name(&self) -> String {
        if self.login.is_empty() {
            self.site.clone()
        } else {
            format!("{} ({})", self.site, self.login)
        }
    }
    /// La forme que tous les gestionnaires de codes savent relire, gardée telle quelle dans le trousseau.
    fn uri(&self) -> Zeroizing<String> {
        let mut u = Zeroizing::new(String::with_capacity(512));
        u.push_str("otpauth://totp/");
        u.push_str(&escape(&self.site));
        if !self.login.is_empty() {
            u.push(':');
            u.push_str(&escape(&self.login))
        }
        u.push_str("?secret=");
        base32(&self.key, &mut u);
        let algo = match self.algo {
            Algo::Sha1 => "SHA1",
            Algo::Sha256 => "SHA256",
            Algo::Sha512 => "SHA512",
        };
        u.push_str(&format!(
            "&issuer={}&algorithm={algo}&digits={}&period={}",
            escape(&self.site),
            self.digits,
            self.every
        ));
        u
    }
}
/// « 123 456 » se lit et se recopie mieux que « 123456 ».
pub fn spaced(code: &str) -> String {
    let half = code.len().div_ceil(2);
    match (code.get(..half), code.get(half..)) {
        (Some(a), Some(b)) if code.len() >= 6 => format!("{a} {b}"),
        _ => code.to_owned(),
    }
}
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

// ---------- lire une clé ----------
const TABLE: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
fn base32(b: &[u8], out: &mut String) {
    let (mut acc, mut n) = (0u32, 0);
    for x in b {
        acc = (acc << 8 | *x as u32) & 0xffff;
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(TABLE[(acc >> n) as usize & 31] as char)
        }
    }
    if n > 0 {
        out.push(TABLE[(acc << (5 - n)) as usize & 31] as char)
    }
}
/// Les sites écrivent la clé par groupes, en minuscules parfois : espaces et tirets ne comptent pas.
fn unbase32(s: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut v = Zeroizing::new(Vec::with_capacity(s.len()));
    let (mut acc, mut n) = (0u32, 0);
    for c in s
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '='))
    {
        let x = TABLE
            .iter()
            .position(|t| *t as char == c.to_ascii_uppercase())?;
        acc = (acc << 5 | x as u32) & 0xfff;
        n += 5;
        if n >= 8 {
            n -= 8;
            v.push((acc >> n) as u8)
        }
    }
    Some(v)
}
fn escape(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn unescape(s: &str) -> String {
    let (b, mut v, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        v.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 }
    }
    String::from_utf8_lossy(&v).trim().to_owned()
}
const BAD: &str = "Cette clé est incomplète ou mal copiée";
/// Lit ce que l'on colle : la clé donnée par le site, ou son lien `otpauth://`. Aucun message ne répète ce qui a été collé.
pub fn parse(site: &str, raw: &str) -> Result<Account, String> {
    let raw = raw.trim();
    let low = raw.get(..24).unwrap_or(raw).to_ascii_lowercase();
    if low.starts_with("otpauth-migration:") {
        return Err("Cet export contient plusieurs comptes".into());
    }
    if low.starts_with("otpauth://hotp") {
        return Err("Ce code change à chaque usage, pas avec l'heure : pas encore géré".into());
    }
    let mut a = Account {
        site: site.trim().to_owned(),
        ..blank()
    };
    if low.starts_with("otpauth://totp/") {
        let rest = &raw["otpauth://totp/".len()..];
        let (label, query) = rest.split_once('?').ok_or(BAD)?;
        let label = unescape(label);
        let (who, login) = label
            .split_once(':')
            .map_or(("", label.as_str()), |(a, b)| (a.trim(), b.trim()));
        let mut issuer = who.to_owned();
        a.login = login.to_owned();
        for (k, v) in query.split('&').filter_map(|p| p.split_once('=')) {
            match k.to_ascii_lowercase().as_str() {
                "secret" => a.key = Arc::new(unbase32(&unescape(v)).ok_or(BAD)?),
                "issuer" => issuer = unescape(&v.replace('+', " ")),
                "algorithm" => {
                    a.algo = match v.to_ascii_uppercase().as_str() {
                        "SHA1" => Algo::Sha1,
                        "SHA256" => Algo::Sha256,
                        "SHA512" => Algo::Sha512,
                        _ => return Err("Ce type de clé n'est pas géré".into()),
                    }
                }
                "digits" => {
                    a.digits = v
                        .parse()
                        .ok()
                        .filter(|d| (6..=8).contains(d))
                        .ok_or("Ce type de clé n'est pas géré")?
                }
                "period" => {
                    a.every = v
                        .parse()
                        .ok()
                        .filter(|p| (10..=300).contains(p))
                        .ok_or("Ce type de clé n'est pas géré")?
                }
                _ => {}
            }
        }
        if a.site.is_empty() {
            a.site = if issuer.is_empty() {
                std::mem::take(&mut a.login)
            } else {
                issuer
            }
        }
    } else if low.contains("://") {
        return Err("Il faut la clé donnée par le site, ou un lien otpauth://".into());
    } else {
        a.key = Arc::new(unbase32(raw).ok_or(BAD)?)
    }
    finish(a)
}
fn blank() -> Account {
    Account {
        id: String::new(),
        site: String::new(),
        login: String::new(),
        key: Default::default(),
        algo: Algo::Sha1,
        digits: 6,
        every: 30,
    }
}
/// Dernières vérifications, d'où que vienne le compte.
fn finish(mut a: Account) -> Result<Account, String> {
    // Dix octets : la plus courte des clés que des sites donnent encore.
    if !(10..=256).contains(&a.key.len()) {
        return Err(BAD.into());
    }
    if a.site.is_empty() {
        return Err("Donne le nom du site, pour le reconnaître".into());
    }
    let short = |s: &str| {
        s.trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect()
    };
    (a.site, a.login) = (short(&a.site), short(&a.login));
    Ok(a)
}

// ---------- reconnaître une connexion ----------
/// Le nom des navigateurs finit le titre de leurs fenêtres : « Microsoft Edge » n'est pas une connexion à Microsoft.
const BROWSERS: [&str; 9] = [
    "microsoft edge",
    "google chrome",
    "mozilla firefox",
    "firefox developer edition",
    "brave browser",
    "zen browser",
    "opera gx",
    "chromium",
    "vivaldi",
];
/// La page demande le code lui-même.
const STRONG: [&str; 18] = [
    "2fa",
    "mfa",
    "otp",
    "totp",
    "two factor",
    "2 factor",
    "two step",
    "2 step",
    "multi factor",
    "verification code",
    "security code",
    "authentication code",
    "deux facteurs",
    "deux etapes",
    "2 etapes",
    "double authentification",
    "code de verification",
    "code de securite",
];
/// La page demande de se connecter.
const LOGIN: [&str; 21] = [
    "sign in",
    "signin",
    "log in",
    "login",
    "logon",
    "connexion",
    "se connecter",
    "connecte toi",
    "connectez vous",
    "identification",
    "identifie toi",
    "identifiez vous",
    "authentification",
    "authentication",
    "authenticate",
    "verification",
    "verify",
    "anmelden",
    "anmeldung",
    "iniciar sesion",
    "accedi",
];
/// Les mots d'un titre, séparés et entourés d'une espace : « sign in » s'y cherche sans tomber sur « design inspiration ».
fn words(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}'))
        .collect();
    let mut v = String::from(" ");
    for w in fold(&s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        v.push_str(w);
        v.push(' ')
    }
    v
}
fn has(title: &str, w: &str) -> bool {
    title
        .match_indices(w)
        .any(|(i, _)| title[..i].ends_with(' ') && title[i + w.len()..].starts_with(' '))
}
/// Le nom d'un site sans ce que son adresse a de commun avec les autres : « accounts.google.com » devient « google ».
fn site_words(s: &str) -> String {
    let all = words(s);
    let kept: Vec<&str> = all
        .split_whitespace()
        .filter(|w| {
            ![
                "www", "com", "fr", "net", "org", "io", "eu", "accounts", "account", "login",
                "auth", "https", "http",
            ]
            .contains(w)
        })
        .collect();
    if kept.is_empty() {
        all.trim().to_owned()
    } else {
        kept.join(" ")
    }
}

/// Ce que la fenêtre active demande.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Wanted {
    #[default]
    Nothing,
    One(String),  // le compte à montrer
    Many(String), // plusieurs conviennent, ou aucun à coup sûr : au choix de la personne. Le site, s'il est connu
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Unread,
    Opening,
    Ready,
    Locked,      // le trousseau du système est fermé
    Bad(String), // il ne répond pas
}
#[derive(Clone, Debug, Default)]
pub struct Vault {
    pub state: State,
    pub list: Vec<Account>, // par site
}
impl Vault {
    pub fn get(&self, id: &str) -> Option<&Account> {
        self.list.iter().find(|a| a.id == id)
    }
    pub fn wanted(&self, title: &str) -> Wanted {
        if self.list.is_empty() {
            return Wanted::Nothing;
        }
        let mut t = words(title);
        for b in BROWSERS {
            t = t.replace(&format!(" {b} "), " ")
        }
        let strong = STRONG.iter().any(|w| has(&t, w));
        if !strong && !LOGIN.iter().any(|w| has(&t, w)) {
            return Wanted::Nothing;
        }
        // Le nom le plus long l'emporte : « Google Cloud » avant « Google ».
        let hits: Vec<(usize, &Account)> = self
            .list
            .iter()
            .map(|a| (site_words(&a.site), a))
            .filter(|(w, _)| !w.is_empty() && has(&t, w))
            .map(|(w, a)| (w.len(), a))
            .collect();
        let best = hits.iter().map(|h| h.0).max().unwrap_or(0);
        let mut hits = hits.into_iter().filter(|h| h.0 == best).map(|h| h.1);
        match (hits.next(), hits.next()) {
            (Some(a), None) => Wanted::One(a.id.clone()),
            (Some(a), Some(_)) => Wanted::Many(a.site.clone()),
            _ if strong => Wanted::Many(String::new()),
            _ => Wanted::Nothing,
        }
    }
}
/// Un titre qui parle de connexion, quel que soit le site : de quoi retenter un trousseau trouvé fermé.
pub fn login_page(title: &str) -> bool {
    let t = words(title);
    STRONG.iter().chain(&LOGIN).any(|w| has(&t, w))
}

/// Des comptes inventés, pour les images et les essais.
#[cfg(any(test, target_os = "linux"))]
pub fn demo() -> Vault {
    let one = |site: &str, login: &str, key: &str| {
        Some(Account {
            id: format!("{site} {login}"),
            login: login.into(),
            ..parse(site, key).ok()?
        })
    };
    Vault {
        state: State::Ready,
        list: [
            one("Discord", "zoe", "JBSWY3DPEHPK3PXP"),
            one("GitHub", "zoe-martin", "KRSXG5DSNFXGOIDB"),
            one("Google", "zoe@exemple.fr", "MFRGGZDFMZTWQ2LK"),
            one("Google", "travail@exemple.fr", "NBSWY3DPO5XXE3DE"),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

// ---------- le trousseau ----------
/// Ce que rend le trousseau : identifiant et contenu de chaque compte.
pub type Kept = Vec<(String, Zeroizing<String>)>;
/// Le trousseau peut ouvrir une fenêtre et attendre une réponse : une seule demande à la fois, toujours hors de l'interface.
static TURN: Mutex<()> = Mutex::new(());
fn work(s: &S, f: impl FnOnce(&S) + Send + 'static) {
    let s = s.clone();
    crate::services::spawn("coffre", move || {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        if crate::guard::catch(|| f(&s)).is_none() {
            s.toast("Le coffre a eu un souci")
        }
    })
}
fn change(s: &S, f: impl FnOnce(&mut Vault)) {
    s.update(|d| {
        let mut v = (*d.vault).clone();
        f(&mut v);
        v.list
            .sort_by_cached_key(|a| (fold(&a.site), fold(&a.login), a.id.clone()));
        d.vault = Arc::new(v);
        true
    })
}
/// Lit les comptes. `ask` : le système peut demander d'ouvrir son trousseau ; sinon on n'insiste pas.
pub fn open(s: &S, ask: bool) {
    {
        let mut d = s.get();
        if matches!(d.vault.state, State::Opening | State::Ready) {
            return;
        }
        d.vault = Arc::new(Vault {
            state: State::Opening,
            list: vec![],
        });
    }
    work(s, move |s| read(s, ask))
}
/// Attend un trousseau ouvert, en demandant de l'ouvrir s'il le faut. Jamais depuis l'interface.
fn ready(s: &S) -> Result<(), String> {
    open(s, true);
    let t = Instant::now();
    while s.get().vault.state == State::Opening && t.elapsed() < Duration::from_secs(180) {
        std::thread::sleep(Duration::from_millis(50))
    }
    match &s.get().vault.state {
        State::Ready => Ok(()),
        State::Bad(e) => Err(e.clone()),
        _ => Err("Le trousseau est resté fermé : réessaie, puis réponds à sa fenêtre".into()),
    }
}
fn read(s: &S, ask: bool) {
    // Les essais n'ouvrent jamais le trousseau de la personne qui les lance.
    let r = if cfg!(test) {
        Ok(Some(vec![]))
    } else {
        keyring::all(ask)
    };
    change(s, |v| match r {
        Ok(Some(all)) => {
            v.list = all
                .into_iter()
                .filter_map(|(id, uri)| {
                    Some(Account {
                        id,
                        ..parse("", &uri).ok()?
                    })
                })
                .collect();
            v.state = State::Ready
        }
        Ok(None) => v.state = State::Locked,
        Err(e) => v.state = State::Bad(e),
    })
}
fn fresh_id() -> Result<String, String> {
    let mut b = [0u8; 8];
    aws_lc_rs::rand::fill(&mut b).map_err(|_| "Le système ne répond pas, réessaie")?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}
/// Donne la clé au trousseau. Les essais n'y touchent jamais.
fn store(a: &Account) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    keyring::put(&a.id, &format!("Lucarne : {}", a.name()), &a.uri())
}
/// Range un nouveau compte. Il n'apparaît qu'une fois gardé pour de bon.
pub fn add(s: &S, site: &str, raw: &str) -> Result<(), String> {
    if import::is_group(raw) {
        let haul = import::text(raw)?;
        let (s, raw) = (s.clone(), Hush::new(raw.trim().to_owned()));
        crate::services::spawn("import-2fa", move || {
            let say = import::keep(&s, haul).unwrap_or_else(|e| e);
            forget(raw.show());
            s.toast(say)
        });
        return Ok(());
    }
    let mut a = parse(site, raw)?;
    if s.get().vault.list.iter().any(|b| b.key == a.key) {
        return Err("Cette clé est déjà dans le coffre".into());
    }
    a.id = fresh_id()?;
    // La clé vient d'être copiée du site : elle n'a rien à faire dans l'historique.
    let raw = Hush::new(raw.trim().to_owned());
    s.get()
        .clips
        .retain(|c| c.as_text().is_none_or(|t| t.trim() != raw.show()));
    work(s, move |s| match store(&a) {
        Ok(()) => {
            if !cfg!(test) {
                forget(raw.show())
            }
            s.toast(format!("{} est dans le coffre", a.site));
            change(s, |v| v.list.push(a));
            s.set(|c| c.vault = true)
        }
        Err(e) => s.toast(e),
    });
    Ok(())
}
pub fn remove(s: &S, id: &str) {
    let id = id.to_owned();
    work(s, move |s| match keyring::remove(&id) {
        Ok(()) => change(s, |v| v.list.retain(|a| a.id != id)),
        Err(e) => s.toast(e),
    })
}

// ---------- un lien copié ----------
/// Un lien `otpauth://` copié ou déposé : une clé, donc jamais dans l'historique. Il attend ici un oui, peu de temps.
#[derive(Clone, Debug)]
pub struct Caught {
    link: Hush,
    pub site: String,
    pub at: Instant,
}
/// Passé ce délai, le lien est oublié.
const WAIT: Duration = Duration::from_secs(120);
pub fn is_key(t: &str) -> bool {
    t.trim_start()
        .get(..8)
        .is_some_and(|x| x.eq_ignore_ascii_case("otpauth:") || x.eq_ignore_ascii_case("otpauth-"))
}
/// Met une clé de côté. Faux si ce texte n'en est pas une : il suit alors son chemin habituel.
pub fn catch(s: &S, d: &mut Data, t: &str) -> bool {
    if !is_key(t) {
        return false;
    }
    let one = if import::is_group(t) {
        import::text(t).map(|h| Account {
            site: match h.found.len() {
                1 => h.found[0].site.clone(),
                n => format!("{n} comptes"),
            },
            ..blank()
        })
    } else {
        parse("", t)
    };
    match one {
        // Déjà rangée : rien à proposer.
        Ok(a) if d.vault.list.iter().any(|b| b.key == a.key) => d.caught = None,
        Ok(a) => {
            let at = Instant::now();
            d.caught = Some(Caught {
                link: Hush::new(t.trim().to_owned()),
                site: a.site,
                at,
            });
            let s = s.clone();
            crate::services::spawn("oubli", move || {
                std::thread::sleep(WAIT);
                s.update(|d| {
                    let old = d.caught.as_ref().is_some_and(|c| c.at == at);
                    if old {
                        d.caught = None
                    }
                    old
                })
            })
        }
        Err(e) => d.toast = Some((e, Instant::now())),
    }
    true
}
/// Oui : la clé attendue va dans le coffre.
pub fn accept(s: &S) {
    let Some(c) = s.get().caught.take() else {
        return;
    };
    if let Err(e) = add(s, "", c.link.show()) {
        s.toast(e)
    }
}

// ---------- le presse-papiers ----------
/// Un code sert tout de suite : passé ce délai, il quitte le presse-papiers.
const KEEP: Duration = Duration::from_secs(60);
/// Copie sans laisser de trace dans les historiques, celui de Lucarne et celui du système.
pub fn copy(t: Hush) -> Result<(), String> {
    crate::sys::copy_secret(t.show())?;
    crate::services::spawn("oubli", move || {
        std::thread::sleep(KEEP);
        forget(t.show())
    });
    Ok(())
}
/// Vide le presse-papiers s'il contient encore ce secret. Ce qui a été copié depuis reste.
pub fn forget(t: &str) {
    if crate::sys::paste(Duration::from_millis(800)).is_some_and(|p| p.trim() == t) {
        crate::sys::copy_nothing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn acc(site: &str, login: &str) -> Account {
        Account {
            id: format!("{site}/{login}"),
            login: login.into(),
            ..parse(site, "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP").unwrap()
        }
    }
    /// Les valeurs de la norme, annexe B de la RFC 6238.
    #[test]
    fn codes_de_la_norme() {
        let long = |n: usize| "1234567890".bytes().cycle().take(n).collect::<Vec<u8>>();
        for (algo, n, want) in [
            (Algo::Sha1, 20, ["94287082", "07081804", "65353130"]),
            (Algo::Sha256, 32, ["46119246", "68084774", "77737706"]),
            (Algo::Sha512, 64, ["90693936", "25091201", "47863826"]),
        ] {
            let a = Account {
                key: Arc::new(Zeroizing::new(long(n))),
                algo,
                digits: 8,
                ..acc("x", "")
            };
            for (at, w) in [59, 1111111109, 20000000000].into_iter().zip(want) {
                assert_eq!(a.code(at), w, "{algo:?} à {at}")
            }
        }
        assert_eq!(spaced("012345"), "012 345");
        assert!((acc("x", "").left(45.0) - 0.5).abs() < 1e-6);
    }
    #[test]
    fn cles_collees() {
        let a = parse(" GitHub ", "jbsw y3dp-ehpk 3pxp").unwrap();
        assert_eq!((a.site.as_str(), a.digits, a.every), ("GitHub", 6, 30));
        assert_eq!(&**a.key, b"Hello!\xde\xad\xbe\xef");
        let a = parse(
            "",
            "otpauth://totp/Ma%20Banque:zo%C3%A9%40a.fr?secret=JBSWY3DPEHPK3PXP&issuer=Ma+Banque&algorithm=SHA256&digits=8&period=60",
        )
        .unwrap();
        assert_eq!(
            (a.site.as_str(), a.login.as_str()),
            ("Ma Banque", "zoé@a.fr")
        );
        assert_eq!((a.algo, a.digits, a.every), (Algo::Sha256, 8, 60));
        // Aller et retour par le trousseau.
        let b = parse("", &a.uri()).unwrap();
        assert_eq!((&b.site, &b.login, &b.key), (&a.site, &a.login, &a.key));
        assert_eq!((b.algo, b.digits, b.every), (a.algo, a.digits, a.every));
        for (site, bad) in [
            ("x", "SECRET-0189"),
            ("x", "JBSW"),
            ("x", ""),
            ("", "JBSWY3DPEHPK3PXP"),
            ("x", "https://exemple.fr/JBSWY3DPEHPK3PXP"),
            ("x", "otpauth://hotp/a?secret=JBSWY3DPEHPK3PXP&counter=1"),
            ("x", "otpauth-migration://offline?data=JBSWY3DPEHPK3PXP"),
            ("x", "otpauth://totp/a?secret=JBSWY3DPEHPK3PXP&digits=99"),
            ("x", "otpauth://totp/a?secret=JBSWY3DPEHPK3PXP&period=0"),
            ("x", "otpauth://totp/é%"),
            ("x", "ééééééééééééééééééé"),
        ] {
            let e = parse(site, bad).unwrap_err();
            assert!(!e.contains("JBSW") && !e.contains("0189"), "{e}")
        }
    }
    /// Un lien copié n'entre ni dans l'historique, ni chez un assistant ; un oui le range, une fois.
    #[test]
    fn lien_copie_mis_de_cote() {
        const LINK: &str = "otpauth://totp/GitHub:moi?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        let s = Shared::demo();
        s.copied("bonjour".into());
        s.copied(ClipEntry::Text(format!(" {LINK}\n")));
        {
            let d = s.get();
            assert_eq!(d.clips.len(), 1, "seul « bonjour » est dans l'historique");
            assert_eq!(d.caught.as_ref().map(|c| c.site.as_str()), Some("GitHub"));
            assert!(
                !format!("{:?}", d.caught).contains("JBSW"),
                "ni dans un journal"
            );
        }
        accept(&s);
        for _ in 0..200 {
            if !s.get().vault.list.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        assert_eq!(s.get().vault.list.len(), 1);
        assert!(s.get().caught.is_none());
        s.copied(ClipEntry::Text(LINK.into()));
        assert!(s.get().caught.is_none(), "déjà rangé : rien à proposer");
        // Illisible ou groupé : pas de proposition, mais toujours pas d'historique.
        for bad in [
            "otpauth-migration://offline?data=JBSWY3DP",
            "OTPAUTH://totp/x?secret=1",
        ] {
            s.copied(ClipEntry::Text(bad.into()));
            let d = s.get();
            assert!(d.caught.is_none() && d.clips.len() == 1);
            assert!(!d.toast.as_ref().unwrap().0.contains("JBSW"))
        }
        // Déposé sur l'encoche : même chemin, il ne reste pas sur l'étagère.
        s.get().vault = Default::default();
        crate::shelf::put(&s, &mut s.get(), vec![], Some(LINK.into()));
        assert!(s.get().shelf.is_empty() && s.get().caught.is_some());
        assert!(!is_key("otpaut") && !is_key("ééééé otpauth:"));
    }
    #[test]
    fn toutes_les_longueurs_de_cle() {
        for n in 10..80 {
            let k: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            let mut t = String::new();
            base32(&k, &mut t);
            assert_eq!(**unbase32(&t).unwrap(), *k, "{n}")
        }
    }
    #[test]
    fn rien_ne_s_ecrit_en_clair() {
        let a = parse("GitHub", "JBSWY3DPEHPK3PXP").unwrap();
        let v = Vault {
            state: State::Ready,
            list: vec![a],
        };
        assert!(!format!("{v:?}").contains("Hello"));
        let act = Action::Secret(Hush::new("482913".into()));
        assert!(!format!("{act:?}").contains("482913"));
    }
    #[test]
    fn pages_de_connexion() {
        let v = Vault {
            state: State::Ready,
            list: vec![
                acc("GitHub", "zoe"),
                acc("accounts.google.com", "a"),
                acc("Google Cloud", "b"),
                acc("Microsoft", ""),
                acc("Discord", "un"),
                acc("Discord", "deux"),
            ],
        };
        let one = |site: &str| {
            let a = v.list.iter().find(|a| a.site == site).unwrap();
            Wanted::One(a.id.clone())
        };
        for (title, want) in [
            (
                "Sign in to GitHub · GitHub — Mozilla Firefox",
                one("GitHub"),
            ),
            ("Two-factor authentication · GitHub", one("GitHub")),
            (
                "Connexion : comptes Google - Google Chrome",
                one("accounts.google.com"),
            ),
            ("Google Cloud : connexion", one("Google Cloud")),
            (
                "Sign in to GitHub - Profil 1 - Microsoft\u{200b} Edge",
                one("GitHub"),
            ),
            ("Se connecter à Microsoft - Google Chrome", one("Microsoft")),
            ("Discord | Login", Wanted::Many("Discord".into())),
            (
                "Vérification en deux étapes — Ma banque",
                Wanted::Many(String::new()),
            ),
            // Rien à montrer : pas une connexion, ou pas un site connu.
            (
                "lucarne/README.md · GitHub — Mozilla Firefox",
                Wanted::Nothing,
            ),
            ("Sign in - Exemple - Microsoft Edge", Wanted::Nothing),
            ("GitHub design inspiration", Wanted::Nothing),
            ("", Wanted::Nothing),
        ] {
            assert_eq!(v.wanted(title), want, "{title}")
        }
        assert_eq!(
            Vault::default().wanted("Two-factor · GitHub"),
            Wanted::Nothing
        );
        assert!(login_page("Connexion — X") && !login_page("Boîte de réception"));
    }
}
