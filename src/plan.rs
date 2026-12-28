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
/// Des mots entiers qui racontent ce qui a eu lieu, l'âge d'un fichier ou un horaire : rien à prévoir.
const PAST: [&str; 32] = [
    "version",
    "build",
    "commit",
    "modifié",
    "modifiée",
    "publié",
    "publiée",
    "posté",
    "postée",
    "envoyé",
    "envoyée",
    "updated",
    "posted",
    "sent",
    "créé",
    "créée",
    "error",
    "erreur",
    "warn",
    "warning",
    "info",
    "debug",
    "météo",
    "ferme",
    "fermé",
    "ouvre",
    "offre",
    "valable",
    "dure",
    "durée",
    "battu",
    "score",
];
const SAID: [&str; 5] = [
    "mis à jour",
    "mise à jour",
    "reçu le",
    "jusqu'au",
    "jusqu'à",
];
/// Des jours abrégés qui sont aussi des mots de tous les jours.
const SHORT: [&str; 7] = ["jeu", "mer", "mar", "mon", "sam", "sat", "sun"];
/// Le rendez-vous dont parle ce texte, s'il n'y en a qu'un et que le jour et l'heure sont écrits.
pub fn read(text: &str, now: DateTime<Local>) -> Option<Plan> {
    if text.len() > 600
        || text.contains("://")
        || text.contains(['{', '}', '<', '>', '|', '=', '\\', '`', '\t', ';'])
    {
        return None;
    }
    let low = text.to_lowercase().replace('’', "'");
    let mut words = low.split(|c: char| !c.is_alphanumeric());
    if words.any(|w| PAST.contains(&w)) || SAID.iter().any(|w| low.contains(w)) {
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
    let low = s.to_lowercase().replace(',', " ");
    let w: Vec<&str> = low.split_whitespace().collect();
    if !(3..=24).contains(&w.len()) {
        return None;
    }
    let hour = |i: usize| w.get(i).is_some_and(|x| crate::query::time(x).is_some());
    for i in 0..w.len() {
        // « Vue sur mer à 16h » : un mot, pas un jour. « rdv sam 15h » : bien un jour.
        if SHORT.contains(&w[i]) && !hour(i + 1) {
            return None;
        }
        // « 6h de pluie » dure ; « 3h de l'après-midi » est une heure.
        let of = w
            .get(i + 1)
            .is_some_and(|x| *x == "de" || x.starts_with("d'"));
        if hour(i) && of && !w.get(i + 2).is_some_and(|x| x.starts_with("l'")) {
            return None;
        }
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
        is("Rdv coiffeur sam 15h", "Rdv coiffeur", "26/12 15:00");
        is(
            "Présentation client demain à 15h",
            "Présentation client",
            "25/12 15:00",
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
            "Sortie du jeu à 18h",
            "Vue sur mer à 16h",
            "Sam à 15h au café",
            "Regarde mon 1er essai à 15h",
            "He sat at 14:30 in the park",
            "Paris a battu Lyon 3:1 samedi",
            "Écran 16:9 livré demain",
            "Il annonce 6h de pluie demain",
            "J'ai 8h de route samedi",
            "La vidéo dure 12:30 aujourd'hui",
            "25/12 14:30 error: connection reset",
            "Le magasin ferme samedi à 19h",
            "Offre valable jusqu'au 31/12 à 23h59",
        ] {
            assert_eq!(of(s), None, "{s}")
        }
    }
}
