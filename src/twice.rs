//! Copier deux fois de suite, c'est demander : un lien veut son QR code, un calcul son résultat, un texte sa note.
//! Ce module dit seulement ce que c'est ; l'encoche répond, et rien n'est gardé sans un clic.
use crate::{query, services::spawn, state::*};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Deux copies rapprochées, mais pas une touche gardée enfoncée (elle se répète après une demi-seconde), ni une application
/// qui pose sa copie en deux temps.
const PAIR: std::ops::RangeInclusive<u128> = 90..=480;

#[derive(Clone, Debug, PartialEq)]
pub enum Twice {
    Link(String, Arc<crate::qr::Qr>),
    /// La question courte, la réponse, et ce qui se copie.
    Sum {
        ask: String,
        say: String,
        copy: String,
    },
    Text(String),
}
#[derive(Debug, PartialEq)]
enum Is {
    Link,
    Sum { ask: String, say: String },
    Cash(f64, &'static str),
    Text,
}

/// Deux fois la même chose, dans le bon délai.
pub fn paired(old: Option<&ClipEntry>, last: Option<Instant>, new: &ClipEntry) -> bool {
    new.as_text().is_some()
        && old == Some(new)
        && last.is_some_and(|t| PAIR.contains(&t.elapsed().as_millis()))
}
/// `dated` : un rendez-vous s'y lit déjà, l'encoche le propose et cela suffit.
pub fn ask(s: &S, t: String, dated: bool) {
    let t = t.trim().to_owned();
    let put = |s: &S, x: Twice| {
        s.update(|d| {
            d.twice = Some((x, Instant::now()));
            true
        })
    };
    match read(&t) {
        Is::Link => match crate::qr::encode(&t) {
            Some(q) => put(s, Twice::Link(t, Arc::new(q))),
            None => put(s, Twice::Text(t)), // trop long pour un QR code lisible
        },
        Is::Sum { ask, say } => put(
            s,
            Twice::Sum {
                ask,
                copy: bare(&say),
                say,
            },
        ),
        Is::Cash(n, from) => {
            let rev = s.get().rates.rev;
            crate::services::rates(s);
            let s = s.clone();
            spawn("somme", move || {
                s.pause(Duration::from_secs(6), |d| {
                    !d.rates.per.is_empty() || d.rates.rev != rev
                });
                let eur = s.get().rates.convert(n, from, "EUR");
                match eur {
                    Some(v) => put(
                        &s,
                        Twice::Sum {
                            ask: query::cash(n, from),
                            say: query::cash(v, "EUR").replace("EUR", "€"),
                            copy: bare(&query::cash(v, "EUR").replace(" EUR", "")),
                        },
                    ),
                    None => s.toast("Pas de cours des monnaies sans connexion"),
                }
            })
        }
        Is::Text if !dated => put(s, Twice::Text(t)),
        Is::Text => {}
    }
}
/// Une réponse se colle dans un tableur : sans les espaces qui la rendent lisible.
fn bare(s: &str) -> String {
    s.replace('\u{202f}', "")
}
fn read(t: &str) -> Is {
    if t.lines().count() == 1 {
        let low = t.to_lowercase();
        if (low.starts_with("https://") || low.starts_with("http://"))
            && !t.contains(char::is_whitespace)
            && t.len() > 10
        {
            return Is::Link;
        }
        if t.chars().count() > 80 {
            return Is::Text;
        }
        if let Some((n, from)) = cash(&low) {
            return Is::Cash(n, from);
        }
        return measure(&low)
            .or_else(|| sum(t))
            .map_or(Is::Text, |(ask, say)| Is::Sum { ask, say });
    }
    column(t).map_or(Is::Text, |(ask, say)| Is::Sum { ask, say })
}
/// Un nombre comme on l'écrit ici ou ailleurs : « 1 299,50 », « 1,299.50 », « 1.299,50 ». Un téléphone, une version ou une
/// adresse n'en sont pas : les milliers vont par trois, et rien ne commence par un zéro de trop.
fn number(s: &str, english: bool) -> Option<f64> {
    let s = s.trim();
    let body = s.strip_prefix(['-', '−']).unwrap_or(s);
    let (c, p) = (body.rfind(','), body.rfind('.'));
    let many = |x: char| body.matches(x).count() > 1;
    // Le signe des décimales, s'il y en a un.
    let point = match (c, p) {
        (Some(c), Some(p)) => Some(c.max(p)),
        (Some(_), _) if many(',') => None,
        (_, Some(_)) if many('.') => None,
        // Une virgule seule suivie de trois chiffres sépare les milliers dans un prix en dollars.
        (Some(c), _) if english && body.len() - c == 4 && !body.starts_with("0,") => None,
        (c, p) => c.or(p),
    };
    let (int, dec) = point.map_or((body, ""), |k| (&body[..k], &body[k + 1..]));
    let groups: Vec<&str> = int
        .split(|c: char| c.is_whitespace() || matches!(c, '\'' | '’' | ',' | '.'))
        .collect();
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    let first = groups[0];
    if first.is_empty()
        || groups.len() > 1 && first.len() > 3
        || first.len() > 1 && first.starts_with('0')
        || groups[1..].iter().any(|g| g.len() != 3)
        || !groups.iter().all(|g| digits(g))
        || !digits(dec)
        || point.is_some() && dec.is_empty()
    {
        return None;
    }
    let n: f64 = format!("{}.{dec}0", groups.concat()).parse().ok()?;
    Some(if body.len() < s.len() { -n } else { n })
}
/// Un prix dans une autre monnaie : « $49.99 », « 1 200 USD », « 30 dollars ».
fn cash(t: &str) -> Option<(f64, &'static str)> {
    let digit = |c: char| c.is_ascii_digit();
    let (a, b) = (t.find(digit)?, t.rfind(digit)?);
    let n = number(&t[a..=b], true)?;
    let unit = match (t[..a].trim(), t[b + 1..].trim()) {
        (u, "") | ("", u) if !u.is_empty() => u,
        _ => return None,
    };
    let unit = unit
        .strip_prefix("us")
        .filter(|u| *u == "$")
        .unwrap_or(unit);
    let (_, from, _) = query::money(&format!("1 {unit} en eur"))?;
    Some((n, from))
}
/// Une mesure d'ailleurs, dite dans les nôtres : « 5 miles », « 75 °F ».
fn measure(t: &str) -> Option<(String, String)> {
    const HOME: [(&[&str], &str); 8] = [
        (&["mi", "mile", "miles"], "km"),
        (&["ft", "feet", "foot"], "m"),
        (&["in", "inch", "inches"], "cm"),
        (&["yd", "yard", "yards"], "m"),
        (&["lb", "lbs", "pound", "pounds"], "kg"),
        (&["oz"], "g"),
        (&["mph"], "km/h"),
        (&["°f", "f", "fahrenheit"], "c"),
    ];
    let at = t.rfind(|c: char| c.is_ascii_digit())? + 1;
    let (n, u) = (number(&t[..at], true)?, t[at..].trim());
    // « 5f » ou « 3in » collés sont plus souvent autre chose qu'une mesure.
    if matches!(u, "f" | "in") && !t[at..].starts_with(' ') {
        return None;
    }
    let (names, to) = HOME.iter().find(|h| h.0.contains(&u))?;
    let from = match names[0] {
        "°f" => "f",
        x => x,
    };
    let r = query::convert(&format!("{n} {from} en {to}"))?;
    Some((t.replace("°f", "°F"), r))
}
/// Un calcul écrit sur une ligne, en euros ou non. Une date, un numéro de téléphone ou une version n'en sont pas.
fn sum(t: &str) -> Option<(String, String)> {
    let euro = t.contains('€');
    let q = t.replace('€', " ").replace('−', "-");
    let q = q.trim_end_matches([' ', '=']).trim();
    if q.starts_with('+') || q.contains(':') || q.contains("0x") {
        return None;
    }
    // Sans espaces, « 2026-12-28 » ou « 06/12/25 » se lisent comme des dates.
    let tight = |c: char| {
        q.char_indices()
            .filter(|(_, x)| *x == c)
            .any(|(i, _)| !q[..i].ends_with(' ') && q[..i].ends_with(|x: char| x.is_ascii_digit()))
    };
    if (tight('-') || tight('/')) && !q.contains(['+', '*', '×', '(']) {
        return None;
    }
    // Que des chiffres et des signes : une phrase avec un tiret reste une phrase.
    if q.contains(|c: char| c.is_alphabetic() && c != 'x') {
        return None;
    }
    let r = query::sum(&q.replace('x', "*"))?;
    Some((q.to_owned(), if euro { format!("{r} €") } else { r }))
}
/// Des nombres les uns sous les autres, ou une ligne de tableur : leur somme.
fn column(t: &str) -> Option<(String, String)> {
    let v: Option<Vec<f64>> = t
        .split(['\n', '\t'])
        .map(|x| x.replace('€', "").trim().to_owned())
        .filter(|x| !x.is_empty())
        .map(|x| number(&x, false))
        .collect();
    let v = v.filter(|v| (2..=5000).contains(&v.len()))?;
    let r = query::fmt((v.iter().sum::<f64>() * 1e6).round() / 1e6);
    let euro = t.contains('€');
    Some((
        format!("Total de {} nombres", v.len()),
        if euro { format!("{r} €") } else { r },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn say(t: &str) -> String {
        match read(t) {
            Is::Link => "lien".into(),
            Is::Sum { say, .. } => bare(&say),
            Is::Cash(n, c) => format!("{n} {c}"),
            Is::Text => "texte".into(),
        }
    }
    #[test]
    fn ce_que_c_est() {
        for (t, want) in [
            ("https://example.org/a?b=c", "lien"),
            ("https://example.org et puis", "texte"),
            ("12*3+4", "40"),
            ("12,50 € + 3,20 €", "15,7 €"),
            ("(18 + 24) × 1,2 =", "50,4"),
            ("$49.99", "49.99 USD"),
            ("$1,299.00", "1299 USD"),
            ("$1,299", "1299 USD"),
            ("1 200 USD", "1200 USD"),
            ("30 dollars", "30 USD"),
            ("£20", "20 GBP"),
            ("49,99 €", "texte"),
            ("5 miles", "8,0467 km"),
            ("12,5\n13\n4", "29,5"),
            ("1 200 €\t300 €", "texte"), // une seule ligne : pas une colonne
            ("1 200 €\n300 €\n", "1500 €"),
            // Rien de tout cela n'est un calcul.
            ("2026-12-28", "texte"),
            ("06/12/2025", "texte"),
            ("+33 6 12 34 56 78", "texte"),
            ("01-02-03-04-05", "texte"),
            ("06 12 34 56 78", "texte"),
            ("1.2.3", "texte"),
            ("16:9", "texte"),
            ("14/07", "texte"),
            ("0x10", "texte"),
            ("2026−12−28", "texte"),
            ("06 12 34 56 78\n07 12 34 56 78", "texte"),
            ("06.12.34.56.78\n07.12.34.56.78", "texte"),
            ("192.168.1.1\n192.168.1.2", "texte"),
            ("1.2.3\n1.2.4", "texte"),
            ("0,5 miles", "0,804672 km"),
            ("0,125 miles", "0,201168 km"),
            ("1.299,50\n0,50", "1300"),
            ("12 / 4", "3"),
            ("mot-clé", "texte"),
            ("42", "texte"),
            ("fais 3 - 2 choses", "texte"),
            ("", "texte"),
        ] {
            assert_eq!(say(t), want, "{t}")
        }
        assert!(say("75 °F").starts_with("23,8"), "{}", say("75 °F"));
    }
    #[test]
    fn deux_fois_de_suite() {
        let (a, b): (ClipEntry, ClipEntry) = ("a".into(), "b".into());
        let ago = |ms| Instant::now().checked_sub(Duration::from_millis(ms));
        assert!(paired(Some(&a), ago(250), &a));
        assert!(!paired(Some(&a), ago(250), &b), "autre chose");
        assert!(!paired(Some(&a), ago(20), &a), "la même copie, redite");
        assert!(!paired(Some(&a), ago(900), &a), "deux copies ordinaires");
        assert!(!paired(None, None, &a));
    }
}
