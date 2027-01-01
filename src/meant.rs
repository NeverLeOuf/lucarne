//! Copier, c'est agir : une date devient un rendez-vous, une adresse un itinéraire, un colis son suivi.
//! Une couleur `#RRGGBB` se montre, un port local s'ouvre dans le navigateur.
//! Tout se lit sur place. Au moindre doute, Lucarne se tait : une proposition de trop lasse plus qu'une de moins.
use crate::plan::{self, Plan};
use chrono::{DateTime, Local};

#[derive(Clone, Debug, PartialEq)]
pub enum Meant {
    Agenda(Plan),
    Route { place: String },
    Parcel { who: &'static str, code: String },
    Color { hex: String, rgb: String },
    Local { shown: String, url: String },
}

impl Meant {
    /// Le mot du bouton, sans jargon.
    pub fn act(&self) -> &'static str {
        match self {
            Self::Agenda(_) => "Ajouter à l'agenda",
            Self::Route { .. } => "Itinéraire",
            Self::Parcel { .. } => "Suivre le colis",
            Self::Color { .. } => "Copier le RGB",
            Self::Local { .. } => "Ouvrir dans le navigateur",
        }
    }
    pub fn glyph(&self) -> &'static str {
        match self {
            Self::Agenda(_) => crate::icons::CALENDAR_PLUS,
            Self::Route { .. } => crate::icons::MAP_PIN,
            Self::Parcel { .. } => crate::icons::DOWNLOAD_SIMPLE,
            Self::Color { .. } => crate::icons::PALETTE,
            Self::Local { .. } => crate::icons::GLOBE,
        }
    }
    /// Ce qui se lit à gauche, et le détail à côté s'il y en a un.
    pub fn face(&self, now: DateTime<Local>) -> (String, String) {
        match self {
            Self::Agenda(p) => (p.title.clone(), crate::agendas::when(p.at, p.end, now)),
            Self::Route { place } => (place.clone(), String::new()),
            Self::Parcel { who, code } => (code.clone(), (*who).into()),
            Self::Color { hex, rgb } => (hex.clone(), rgb.clone()),
            Self::Local { shown, .. } => (shown.clone(), String::new()),
        }
    }
    /// La page à ouvrir, seulement pour un itinéraire ou un colis. L'agenda se note ici.
    pub fn url(&self) -> Option<String> {
        match self {
            Self::Agenda(_) => None,
            Self::Route { place } => Some(format!(
                "https://www.google.com/maps/dir/?api=1&destination={}",
                crate::caldav::percent(place)
            )),
            Self::Parcel { who, code } => Some(track(who, code)),
            Self::Color { .. } => None,
            Self::Local { url, .. } => Some(url.clone()),
        }
    }
    pub fn rgb(&self) -> Option<&str> {
        match self {
            Self::Color { rgb, .. } => Some(rgb),
            _ => None,
        }
    }
}

/// Ce que ce texte propose, s'il n'y a qu'une lecture sûre. La date passe d'abord : un rendez-vous déjà là.
pub fn read(text: &str, now: DateTime<Local>) -> Option<Meant> {
    let t = text.trim();
    if t.is_empty() || t.len() > 600 {
        return None;
    }
    if let Some(c) = color(t) {
        return Some(c);
    }
    if let Some(l) = local(t) {
        return Some(l);
    }
    if let Some(p) = plan::read(t, now) {
        return Some(Meant::Agenda(p));
    }
    if t.contains("://") {
        return None;
    }
    parcel(t).or_else(|| route(t))
}
/// `#RRGGBB` seulement : six chiffres, rien d'autre.
fn color(t: &str) -> Option<Meant> {
    let h = t.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    let (r, g, b) = ((n >> 16) as u8, (n >> 8) as u8, n as u8);
    Some(Meant::Color {
        hex: format!("#{:02X}{:02X}{:02X}", r, g, b),
        rgb: format!("rgb({r}, {g}, {b})"),
    })
}
/// `localhost:3000` ou `127.0.0.1:3000`, avec ou sans `http://`.
fn local(t: &str) -> Option<Meant> {
    let (scheme, rest) = if let Some(r) = t.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = t.strip_prefix("http://") {
        ("http", r)
    } else {
        ("http", t)
    };
    let (hostport, path) = rest
        .split_once('/')
        .map(|(h, p)| (h, format!("/{p}")))
        .unwrap_or((rest, String::new()));
    let (host, port) = hostport.rsplit_once(':')?;
    if !host.eq_ignore_ascii_case("localhost") && host != "127.0.0.1" {
        return None;
    }
    let port: u16 = port.parse().ok().filter(|p| *p > 0)?;
    Some(Meant::Local {
        shown: format!("{host}:{port}"),
        url: format!("{scheme}://{host}:{port}{path}"),
    })
}

fn track(who: &str, code: &str) -> String {
    let c = crate::caldav::percent(code);
    match who {
        "Chronopost" => {
            format!("https://www.chronopost.fr/tracking-no-cms/suivi-page?listeNumerosLT={c}")
        }
        "Mondial Relay" => {
            format!("https://www.mondialrelay.fr/suivi-de-colis/?numeroExpedition={c}")
        }
        "DHL" => format!("https://www.dhl.com/fr-fr/home/tracking.html?tracking-id={c}&submit=1"),
        "UPS" => format!("https://www.ups.com/track?tracknum={c}"),
        "Amazon" => format!("https://track.amazon.fr/tracking/{c}"),
        _ => format!("https://www.laposte.fr/outils/suivre-vos-envois?code={c}"),
    }
}

const WAYS: &[&str] = &[
    "rue",
    "avenue",
    "av",
    "boulevard",
    "bd",
    "chemin",
    "allée",
    "allee",
    "impasse",
    "place",
    "route",
    "quai",
    "cours",
    "square",
    "villa",
    "passage",
    "chaussée",
    "chaussee",
    "résidence",
    "residence",
];
const CARRIERS: &[(&str, &str)] = &[
    ("colissimo", "Colissimo"),
    ("la poste", "Colissimo"),
    ("laposte", "Colissimo"),
    ("chronopost", "Chronopost"),
    ("mondial relay", "Mondial Relay"),
    ("mondialrelay", "Mondial Relay"),
    ("dhl", "DHL"),
    ("ups", "UPS"),
    ("amazon", "Amazon"),
];

fn parcel(text: &str) -> Option<Meant> {
    let low = text.to_lowercase().replace('’', "'");
    let named = CARRIERS
        .iter()
        .find(|(k, _)| low.contains(k))
        .map(|(_, who)| *who);
    let tokens = tokens(text);
    let whole = compact(text);
    let only = tokens.len() == 1 || (tokens.len() <= 4 && whole.len() >= 8 && whole.len() <= 22);
    let mut hit: Option<(&'static str, String)> = None;
    let consider = |code: &str, named: Option<&'static str>| -> Option<(&'static str, String)> {
        let who = named.or_else(|| guess(code, only))?;
        fits(who, code, named.is_some() || only).then(|| (who, code.to_owned()))
    };
    if only && let Some(x) = consider(&whole, named) {
        hit = Some(x);
    }
    for tok in &tokens {
        if let Some(x) = consider(tok, named) {
            if hit.as_ref().is_some_and(|h| h.1 != x.1) {
                return None;
            }
            hit = Some(x);
        }
    }
    let (who, code) = hit?;
    Some(Meant::Parcel { who, code })
}

fn guess(code: &str, only: bool) -> Option<&'static str> {
    if ups(code) {
        Some("UPS")
    } else if amazon(code) {
        Some("Amazon")
    } else if s10(code) {
        Some(if code.ends_with("FR") && chrono_s10(code) {
            "Chronopost"
        } else {
            "Colissimo"
        })
    } else if only && poste(code) {
        Some("Colissimo")
    } else {
        None
    }
}

fn fits(who: &str, code: &str, open: bool) -> bool {
    match who {
        "UPS" => ups(code),
        "Amazon" => amazon(code),
        "DHL" => {
            digits(code, 10, 11) || (code.starts_with("JD") && (10..=22).contains(&code.len()))
        }
        "Mondial Relay" => digits(code, 8, 12),
        "Chronopost" => s10(code) || poste(code) || digits(code, 13, 15),
        "Colissimo" => s10(code) || poste(code) || (open && digits(code, 13, 15)),
        _ => false,
    }
}

fn ups(c: &str) -> bool {
    c.len() == 18 && c.starts_with("1Z") && c.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn amazon(c: &str) -> bool {
    matches!(c.get(..3), Some("TBA" | "TBC" | "TBM"))
        && c.len() == 15
        && c.as_bytes()[3..].iter().all(u8::is_ascii_digit)
}
fn s10(c: &str) -> bool {
    c.len() == 13
        && c.as_bytes()[..2].iter().all(u8::is_ascii_alphabetic)
        && c.as_bytes()[2..11].iter().all(u8::is_ascii_digit)
        && c.as_bytes()[11..].iter().all(u8::is_ascii_alphabetic)
}
fn chrono_s10(c: &str) -> bool {
    matches!(&c[..2], "XY" | "XZ" | "XW" | "XV")
}
fn poste(c: &str) -> bool {
    // Colissimo France : un chiffre, une lettre, onze chiffres. Ex. 6A12345678901.
    c.len() == 13
        && c.as_bytes()[0].is_ascii_digit()
        && c.as_bytes()[1].is_ascii_alphabetic()
        && c.as_bytes()[2..].iter().all(u8::is_ascii_digit)
}
fn digits(c: &str, a: usize, b: usize) -> bool {
    (a..=b).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_digit())
}

fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() >= 8)
        .map(|w| w.to_ascii_uppercase())
        .collect()
}
fn compact(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn route(text: &str) -> Option<Meant> {
    if text.len() < 12 || text.len() > 220 || text.lines().count() > 6 {
        return None;
    }
    if text.contains(['@', '{', '}', '<', '>', '|', '=', '\\', '`', ';']) {
        return None;
    }
    let flat = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['\u{00a0}', ','], " ");
    let low = flat.to_lowercase().replace('’', "'");
    let words: Vec<&str> = low.split_whitespace().collect();
    if !(3..=18).contains(&words.len()) {
        return None;
    }
    let way = words.iter().any(|w| WAYS.contains(w));
    if !way {
        return None;
    }
    let cp = words.iter().copied().find(|w| postal(w))?;
    let city = words
        .iter()
        .skip_while(|w| **w != cp)
        .nth(1)
        .is_some_and(|w| w.chars().any(|c| c.is_alphabetic()) && w.len() >= 2);
    if !city {
        return None;
    }
    let numbered = words.iter().any(|w| {
        let n = w.trim_end_matches(|c: char| c.is_alphabetic());
        (1..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
    });
    let square = words
        .iter()
        .any(|w| matches!(*w, "place" | "cours" | "square"));
    if !numbered && !square {
        return None;
    }
    Some(Meant::Route { place: clip(&flat) })
}

fn postal(w: &str) -> bool {
    if w.len() != 5 || !w.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let n: u32 = w.parse().unwrap_or(0);
    (1000..=95999).contains(&n) || (97000..=98999).contains(&n)
}

fn clip(s: &str) -> String {
    let mut t: String = s.chars().take(80).collect();
    if s.chars().count() > 80 {
        t = t.trim_end().to_owned() + "…";
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap()
    }
    fn of(s: &str) -> Option<Meant> {
        read(s, now())
    }

    #[test]
    fn une_date_reste_un_rendez_vous() {
        assert!(matches!(
            of("jeudi 15h chez le dentiste"),
            Some(Meant::Agenda(_))
        ));
    }

    #[test]
    fn une_adresse_francaise() {
        let r = of("12 rue de la Paix 75002 Paris").unwrap();
        assert_eq!(
            r,
            Meant::Route {
                place: "12 rue de la Paix 75002 Paris".into()
            }
        );
        assert_eq!(r.act(), "Itinéraire");
        assert!(
            r.url()
                .unwrap()
                .starts_with("https://www.google.com/maps/dir/?api=1&destination=")
        );
        assert!(matches!(
            of("12 rue de la Paix\n75002 Paris"),
            Some(Meant::Route { .. })
        ));
        assert!(matches!(
            of("Place de la République 75011 Paris"),
            Some(Meant::Route { .. })
        ));
    }

    #[test]
    fn une_couleur_et_un_port_local() {
        let c = of("#0a0B0c").unwrap();
        assert_eq!(c.act(), "Copier le RGB");
        assert_eq!(c.rgb(), Some("rgb(10, 11, 12)"));
        assert!(of("#fff").is_none());
        let l = of("localhost:3000").unwrap();
        assert_eq!(l.act(), "Ouvrir dans le navigateur");
        assert_eq!(l.url().as_deref(), Some("http://localhost:3000"));
        assert_eq!(
            of("127.0.0.1:8080/app").unwrap().url().as_deref(),
            Some("http://127.0.0.1:8080/app")
        );
        assert!(of("example.com:3000").is_none());
    }

    #[test]
    fn un_numero_de_colis() {
        let ups = of("1Z999AA10123456784").unwrap();
        assert_eq!(
            ups,
            Meant::Parcel {
                who: "UPS",
                code: "1Z999AA10123456784".into()
            }
        );
        assert_eq!(ups.act(), "Suivre le colis");
        assert!(matches!(
            of("6A12345678901"),
            Some(Meant::Parcel {
                who: "Colissimo",
                ..
            })
        ));
        assert!(matches!(
            of("Votre colis Chronopost XY123456789FR est en route"),
            Some(Meant::Parcel {
                who: "Chronopost",
                ..
            })
        ));
        assert!(matches!(
            of("Mondial Relay 12345678"),
            Some(Meant::Parcel {
                who: "Mondial Relay",
                ..
            })
        ));
        assert!(matches!(
            of("DHL 1234567890"),
            Some(Meant::Parcel { who: "DHL", .. })
        ));
        assert!(matches!(
            of("TBA123456789012"),
            Some(Meant::Parcel { who: "Amazon", .. })
        ));
        assert!(matches!(
            of("CB123456789FR"),
            Some(Meant::Parcel {
                who: "Colissimo",
                ..
            })
        ));
    }

    #[test]
    fn au_moindre_doute_rien() {
        for s in [
            "bonjour",
            "Paris",
            "75002",
            "12 rue de la Paix",
            "https://exemple.fr/12 rue de la Paix 75002 Paris",
            "0612345678",
            "1234567890",
            "12345678",
            "un texte sans rien",
            "acheter du pain 75002",
            "Mail envoyé demain 18h",
        ] {
            assert_eq!(of(s), None, "{s}");
        }
    }
}
