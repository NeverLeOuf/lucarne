//! Ce que la recherche sait faire au-delà des noms : liens web, volume, terminal, et ce qu'elle retient de tes choix.
use crate::{
    index::{fold, fuzzy},
    state::Store,
};

/// Un mot-clé et l'adresse qu'il ouvre ; `{q}` y reçoit la recherche.
#[derive(Debug, PartialEq)]
pub struct Link {
    pub key: &'static str,
    pub name: &'static str,
    url: &'static str,
}
const fn link(key: &'static str, name: &'static str, url: &'static str) -> Link {
    Link { key, name, url }
}
/// Le premier sert quand rien d'autre ne répond.
pub static LINKS: [Link; 9] = [
    link("g", "Google", "https://www.google.com/search?q={q}"),
    link("d", "DuckDuckGo", "https://duckduckgo.com/?q={q}"),
    link(
        "yt",
        "YouTube",
        "https://www.youtube.com/results?search_query={q}",
    ),
    link(
        "w",
        "Wikipédia",
        "https://fr.wikipedia.org/w/index.php?search={q}",
    ),
    link(
        "maps",
        "Google Maps",
        "https://www.google.com/maps/search/{q}",
    ),
    link(
        "tr",
        "DeepL, vers le français",
        "https://www.deepl.com/translator#auto/fr/{q}",
    ),
    link("gh", "GitHub", "https://github.com/search?q={q}"),
    link(
        "lbc",
        "Leboncoin",
        "https://www.leboncoin.fr/recherche?text={q}",
    ),
    link("amz", "Amazon", "https://www.amazon.fr/s?k={q}"),
];
impl Link {
    pub fn to(&self, q: &str) -> String {
        self.url.replace("{q}", &crate::caldav::percent(q.trim()))
    }
}

/// Une adresse tapée telle quelle. « rapport.pdf » n'en est pas une.
pub fn url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    let low = q.to_lowercase();
    if let Some(r) = low
        .strip_prefix("https://")
        .or_else(|| low.strip_prefix("http://"))
    {
        return (!r.is_empty()).then(|| q.into());
    }
    if low.contains(['@', '\\']) || low.contains("://") {
        return None;
    }
    let host = low.split(['/', '?', '#']).next()?;
    let host = host.split(':').next()?;
    let (name, tld) = host.rsplit_once('.')?;
    const TLD: [&str; 24] = [
        "fr", "com", "org", "net", "io", "dev", "app", "eu", "be", "ch", "ca", "uk", "de", "es",
        "it", "gg", "tv", "me", "ai", "co", "info", "gouv", "xyz", "lu",
    ];
    (TLD.contains(&tld)
        && name
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '-')))
    .then(|| format!("https://{q}"))
}

/// Le mot entier marche aussi bien que son raccourci : on commence par lui, on finit par l'autre.
pub fn long(word: &str) -> &str {
    match word {
        "google" => "g",
        "duckduckgo" => "d",
        "youtube" => "yt",
        "wikipedia" => "w",
        "traduire" => "tr",
        "github" => "gh",
        "leboncoin" => "lbc",
        "amazon" => "amz",
        w => w,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Web(&'static Link, String),
    Volume(f32),
    Light(f32),
    Shell(String),
}
/// Un mot-clé en tête décide de tout le reste de la ligne.
pub fn ask(q: &str) -> Option<Ask> {
    let q = q.trim();
    if let Some(c) = q.strip_prefix('>') {
        let c = c.trim();
        return (!c.is_empty()).then(|| Ask::Shell(c.into()));
    }
    let (head, rest) = q
        .split_once(char::is_whitespace)
        .map_or((q, ""), |(a, b)| (a, b.trim()));
    if rest.is_empty() {
        return None;
    }
    let head = fold(head);
    let pct = || {
        rest.trim_end_matches(['%', ' '])
            .parse::<f32>()
            .ok()
            .filter(|n| (0.0..=100.0).contains(n))
            .map(|n| n / 100.0)
    };
    match head.as_str() {
        "volume" => pct().map(Ask::Volume),
        "luminosite" => pct().map(Ask::Light),
        h => LINKS
            .iter()
            .find(|l| l.key == long(h))
            .map(|l| Ask::Web(l, rest.into())),
    }
}

impl Store {
    /// Retient ce qui a été choisi pour cette frappe : la prochaine fois, ce sera devant.
    /// Garde les dernières actions lancées, pour les reproposer sans rien taper. Une application n'en est pas une.
    pub fn done(&mut self, key: &str) {
        if ["cmd:", "knob:", "tool:"]
            .iter()
            .any(|k| key.starts_with(k))
        {
            self.did.retain(|k| k != key);
            self.did.insert(0, key.into());
            self.did.truncate(8)
        }
    }
    pub fn learn(&mut self, q: &str, key: &str) {
        let q = fold(q.trim());
        if q.is_empty() || q.len() > 24 {
            return;
        }
        if self.picks.len() > 400 {
            let mut n = 0;
            self.picks.retain(|_, _| {
                n += 1;
                n % 2 == 0
            })
        }
        self.picks.insert(q, key.into());
    }
    pub fn learned(&self, q: &str, key: &str) -> i32 {
        let q = fold(q.trim());
        if q.is_empty() {
            return 0;
        }
        if self.picks.get(&q).is_some_and(|k| k == key) {
            return 400;
        }
        if self
            .picks
            .iter()
            .any(|(p, k)| k == key && p.starts_with(&q))
        {
            120
        } else {
            0
        }
    }
}

/// Une chose que la recherche sait faire. `ask` se place dans le champ quand on la choisit : on voit le résultat aussitôt.
#[derive(Debug)]
pub struct Skill {
    pub group: &'static str,
    pub what: &'static str,
    pub more: &'static str,
    pub ask: &'static str,
    pub glyph: &'static str,
    pub linux: bool,
}
const fn skill(
    group: &'static str,
    what: &'static str,
    more: &'static str,
    ask: &'static str,
    glyph: &'static str,
) -> Skill {
    Skill {
        group,
        what,
        more,
        ask,
        glyph,
        linux: false,
    }
}
/// Dans l'ordre où on les propose : les plus utiles au quotidien d'abord.
pub const SKILLS: [Skill; 18] = {
    use crate::icons as ic;
    [
        skill(
            "Web",
            "Chercher sur le web d'ici",
            "google internet navigateur youtube wikipedia maps",
            "google météo demain",
            ic::GLOBE,
        ),
        skill(
            "Calculer",
            "Calculer et convertir",
            "conversion pourcentage miles kilo unité",
            "18% de 240",
            ic::CALCULATOR,
        ),
        skill(
            "Copier",
            "Retrouver ce que tu as copié",
            "presse-papiers historique coller",
            "Presse-papiers",
            ic::CLIPBOARD_TEXT,
        ),
        skill(
            "Copier",
            "Agir sur ce que tu viens de copier",
            "agenda itinéraire adresse colis suivi colissimo chronopost mondial relay dhl ups amazon iphone",
            "Presse-papiers",
            ic::MAP_PIN,
        ),
        skill(
            "Organiser",
            "Lancer un minuteur",
            "chrono alarme compte à rebours focus",
            "minuteur 10 min",
            ic::TIMER,
        ),
        skill(
            "Aller plus loin",
            "Régler la barre sans la souris",
            "réglages thème disposition densité animations commande palette piloter",
            "/",
            ic::SLIDERS_HORIZONTAL,
        ),
        Skill {
            linux: true,
            ..skill(
                "Fenêtres et son",
                "Ranger la fenêtre sans la souris",
                "moitié gauche droite écran tuile",
                "Fenêtre à gauche",
                ic::COLUMNS,
            )
        },
        skill(
            "Organiser",
            "Noter un rendez-vous en une ligne",
            "agenda calendrier événement réunion",
            "Dentiste mardi 14h",
            ic::CALENDAR_PLUS,
        ),
        skill(
            "Web",
            "Chercher sur YouTube",
            "vidéo musique clip",
            "youtube lofi",
            ic::PLAY,
        ),
        skill(
            "Fenêtres et son",
            "Régler le son au clavier",
            "volume luminosité économie performance pourcent",
            "volume 40",
            ic::SPEAKER_HIGH,
        ),
        Skill {
            linux: true,
            ..skill(
                "Fenêtres et son",
                "Voir et changer l'énergie",
                "alimentation énergie performance équilibré économie profil",
                "énergie",
                ic::GAUGE,
            )
        },
        skill(
            "Organiser",
            "Ajouter une tâche",
            "todo liste à faire rappel",
            "tâche Acheter du pain",
            ic::CHECK_CIRCLE,
        ),
        skill(
            "Web",
            "Trouver un lieu sur la carte",
            "maps adresse itinéraire",
            "maps gare de Lille",
            ic::MAP_PIN,
        ),
        skill(
            "Web",
            "Traduire en français",
            "traduction deepl anglais",
            "traduire how are you",
            ic::CHAT_CIRCLE,
        ),
        skill(
            "Calculer",
            "Calculer une date",
            "jours semaines mois avant depuis",
            "dans 45 jours",
            ic::CALENDAR_BLANK,
        ),
        skill(
            "Organiser",
            "Se concentrer 25 minutes",
            "pomodoro travail minuteur",
            "focus 25",
            ic::TARGET,
        ),
        skill(
            "Fenêtres et son",
            "Couper le son",
            "muet silence volume",
            "Couper le son",
            ic::SPEAKER_X,
        ),
        Skill {
            linux: true,
            ..skill(
                "Aller plus loin",
                "Lancer une commande de terminal",
                "console shell bash",
                "> htop",
                ic::TERMINAL_WINDOW,
            )
        },
    ]
};
pub fn skills() -> impl Iterator<Item = &'static Skill> {
    SKILLS
        .iter()
        .filter(|s| cfg!(target_os = "linux") || !s.linux)
}
/// Une phrase courte, sans mot-clé imposé, vers une action déjà là.
#[derive(Clone, Debug, PartialEq)]
pub enum Plain {
    Mic,
    Perf,
    Shot,
    Remind(String),
}
pub fn plain(q: &str) -> Option<Plain> {
    let f = fold(q.trim());
    match f.as_str() {
        "coupe le micro" | "couper le micro" | "coupe micro" | "mute le micro" => Some(Plain::Mic),
        "perf" | "performance" | "mode jeu" | "mode performance" => Some(Plain::Perf),
        "derniere capture" | "la derniere capture" => Some(Plain::Shot),
        _ => {
            let rest = [
                "rappelle-moi de ",
                "rappelle moi de ",
                "rappelle-moi ",
                "rappelle moi ",
            ]
            .iter()
            .find_map(|p| f.strip_prefix(p))
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
            Some(Plain::Remind(rest.into()))
        }
    }
}
/// Correspondance d'une commande : son nom, sinon un de ses autres mots.
pub fn command(name: &str, more: &str, q: &str) -> Option<i32> {
    fuzzy(name, q).or_else(|| {
        (q.len() > 2)
            .then(|| fuzzy(more, q))
            .flatten()
            .filter(|s| *s > 150)
            .map(|s| s - 60)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;
    #[test]
    fn mots_cles() {
        let web = |q: &str| match ask(q) {
            Some(Ask::Web(l, r)) => Some(l.to(&r)),
            _ => None,
        };
        assert_eq!(
            web("g chat & été").as_deref(),
            Some("https://www.google.com/search?q=chat%20%26%20%C3%A9t%C3%A9")
        );
        assert_eq!(
            web("YT lofi").as_deref(),
            Some("https://www.youtube.com/results?search_query=lofi")
        );
        assert_eq!(web("Traduire good morning"), web("tr good morning"));
        for q in ["g", "g ", "gimp 3", "", " ", ">", "volume 300"] {
            assert_eq!(ask(q), None, "{q}")
        }
        assert_eq!(ask("volume 40 %"), Some(Ask::Volume(0.4)));
        assert_eq!(ask("Luminosité 60"), Some(Ask::Light(0.6)));
        assert_eq!(ask("> ls -l"), Some(Ask::Shell("ls -l".into())));
    }
    #[test]
    fn phrases_courtes() {
        assert_eq!(plain("coupe le micro"), Some(Plain::Mic));
        assert_eq!(plain("Perf"), Some(Plain::Perf));
        assert_eq!(plain("mode jeu"), Some(Plain::Perf));
        assert_eq!(plain("dernière capture"), Some(Plain::Shot));
        assert_eq!(
            plain("rappelle-moi dentiste mardi 14h"),
            Some(Plain::Remind("dentiste mardi 14h".into()))
        );
        assert_eq!(plain("discord"), None);
        assert_eq!(plain("rappelle-moi"), None);
    }
    #[test]
    fn adresses() {
        assert_eq!(url("github.com/a").as_deref(), Some("https://github.com/a"));
        assert_eq!(
            url("http://localhost:80").as_deref(),
            Some("http://localhost:80")
        );
        for q in [
            "rapport.pdf",
            "main.rs",
            "1.5",
            "bonjour",
            "a b.fr",
            ".fr",
            "moi@site.fr",
            "https://",
            "file:///x.fr",
        ] {
            assert_eq!(url(q), None, "{q}")
        }
    }
    #[test]
    fn memoire() {
        let mut s = Store::default();
        s.learn("Fi", "app:firefox");
        assert!(
            s.learned("fi", "app:firefox") > s.learned("f", "app:firefox")
                && s.learned("f", "app:firefox") > 0
        );
        assert_eq!(
            s.learned("fire", "app:firefox") + s.learned("", "app:firefox"),
            0
        );
        for i in 0..2000 {
            s.learn(&i.to_string(), "x")
        }
        assert!(s.picks.len() <= 401);
    }
    /// Chaque exemple proposé donne vraiment quelque chose.
    #[test]
    fn exemples() {
        for s in &SKILLS {
            let ok = ask(s.ask).is_some()
                || crate::query::parse(s.ask, Local::now()).is_some()
                || [
                    "Presse-papiers",
                    "Fenêtre à gauche",
                    "Couper le son",
                    "/",
                    "énergie",
                ]
                .contains(&s.ask);
            assert!(ok, "{}", s.ask);
        }
    }
}
