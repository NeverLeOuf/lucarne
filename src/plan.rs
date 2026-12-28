//! Copier, c'est planifier : une phrase copiée qui dit un jour et une heure devient un rendez-vous, si on le veut.
//! Tout se lit sur place. Au moindre doute, Lucarne se tait : une proposition de trop lasse plus qu'une de moins.
use crate::query::{Intent, said};
use chrono::{DateTime, Duration, Local};

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub title: String,
    pub at: DateTime<Local>,
    pub end: Option<DateTime<Local>>,
}
/// Une date qui raconte ce qui a eu lieu, ou l'âge d'un fichier : rien à prévoir.
const PAST: [&str; 14] = [
    "version",
    "build",
    "commit",
    "mis à jour",
    "mise à jour",
    "modifié",
    "publié",
    "posté",
    "envoyé",
    "reçu le",
    "updated",
    "posted",
    "sent",
    "créé",
];
/// Le rendez-vous dont parle ce texte, s'il n'y en a qu'un et que le jour et l'heure sont écrits.
pub fn read(text: &str, now: DateTime<Local>) -> Option<Plan> {
    if text.len() > 600
        || text.contains("://")
        || text.contains(['{', '}', '<', '>', '|', '=', '\\', '`', '\t', ';'])
    {
        return None;
    }
    let low = text.to_lowercase();
    if PAST.iter().any(|w| low.contains(w)) {
        return None;
    }
    let mut l = text
        .split(['\n', '!', '?'])
        .flat_map(|x| x.split(". "))
        .filter_map(|x| line(x, now));
    let one = l.next()?;
    l.next().is_none().then_some(one)
}
fn line(s: &str, now: DateTime<Local>) -> Option<Plan> {
    let s = s.trim().trim_end_matches(['.', ',', ':', '…']);
    let words = s.split_whitespace().count();
    if !(3..=24).contains(&words) {
        return None;
    }
    let x = said(&s.replace(',', " "), now)?;
    if x.timeless() || x.day? < now.date_naive() {
        return None;
    }
    let Intent::Event { title, at, end } = x.place(now, now.date_naive(), true)? else {
        return None;
    };
    let title = name(&title);
    let letters = title.chars().filter(|c| c.is_alphabetic()).count();
    let digits = title.chars().filter(char::is_ascii_digit).count();
    let soon = at > now && at < now + Duration::days(370);
    (soon && letters >= 3 && digits * 2 < letters).then_some(Plan { title, at, end })
}
/// « chez le dentiste » se note « Dentiste ».
fn name(t: &str) -> String {
    let mut t = t.trim_matches(|c: char| c.is_whitespace() || "-–:•*\"«»()".contains(c));
    let low = t.to_lowercase();
    for p in ["rendez-vous chez ", "rdv chez ", "chez "] {
        if low.starts_with(p) {
            t = t.get(p.len()..).unwrap_or(t);
            for a in ["le ", "la ", "l'", "l’"] {
                t = t.strip_prefix(a).unwrap_or(t)
            }
            break;
        }
    }
    let mut c = t.chars();
    let mut o: String = c
        .next()
        .map(|x| x.to_uppercase().to_string())
        .unwrap_or_default();
    o.extend(c);
    if o.chars().count() > 80 {
        o = o.chars().take(79).collect::<String>().trim_end().to_owned() + "…"
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn phrases_copiees() {
        // Un jeudi.
        let now = Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap();
        let of = |s: &str| read(s, now).map(|p| (p.title, p.at.format("%d/%m %H:%M").to_string()));
        let is = |s: &str, t: &str, at: &str| assert_eq!(of(s), Some((t.into(), at.into())), "{s}");
        is("jeudi 15h chez le dentiste", "Dentiste", "24/12 15:00");
        is("Dentiste demain à 16h30.", "Dentiste", "25/12 16:30");
        is(
            "Salut ! On dîne samedi à 20h chez Paul ? Dis-moi",
            "On dîne chez Paul",
            "26/12 20:00",
        );
        is(
            "Réunion budget le 12 janvier à 9h",
            "Réunion budget",
            "12/01 09:00",
        );
        for s in [
            "Acheter du pain",
            "Dentiste demain",
            "Réunion à 15h",
            "Sport hier 18h",
            "Lundi sport à 18h\nmardi piscine à 19h",
            "[24/12 15:30:12] error: connection reset",
            "https://exemple.fr/agenda demain 15h",
            "let t = demain(15h);",
            "Version 12/3 14:30",
            "24/12 16h",
            "Mail envoyé demain 18h",
            "Le train est parti le 03/02/2024 à 14h",
        ] {
            assert_eq!(of(s), None, "{s}")
        }
    }
}
