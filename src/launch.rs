//! Ce que la recherche sait faire au-delà des noms : liens web, textes prêts à coller, symboles, alias.
use crate::{
    index::{fold, fuzzy},
    state::Store,
};
use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};

/// Un mot-clé et l'adresse qu'il ouvre ; `{q}` y reçoit la recherche.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub key: String,
    pub name: String,
    pub url: String,
}
/// Un mot-clé et le texte qu'il copie.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Snip {
    pub key: String,
    pub body: String,
}

const LINKS: [(&str, &str, &str); 9] = [
    ("g", "Google", "https://www.google.com/search?q={q}"),
    ("d", "DuckDuckGo", "https://duckduckgo.com/?q={q}"),
    (
        "yt",
        "YouTube",
        "https://www.youtube.com/results?search_query={q}",
    ),
    (
        "w",
        "Wikipédia",
        "https://fr.wikipedia.org/w/index.php?search={q}",
    ),
    (
        "maps",
        "Google Maps",
        "https://www.google.com/maps/search/{q}",
    ),
    (
        "tr",
        "DeepL, vers le français",
        "https://www.deepl.com/translator#auto/fr/{q}",
    ),
    ("gh", "GitHub", "https://github.com/search?q={q}"),
    (
        "lbc",
        "Leboncoin",
        "https://www.leboncoin.fr/recherche?text={q}",
    ),
    ("amz", "Amazon", "https://www.amazon.fr/s?k={q}"),
];
/// Les liens de l'utilisateur d'abord ; à mot-clé égal, ils remplacent ceux d'origine.
pub fn links(own: &[Link]) -> Vec<Link> {
    let mut v = own.to_vec();
    v.extend(
        LINKS
            .iter()
            .filter(|l| !own.iter().any(|o| o.key == l.0))
            .map(|l| Link {
                key: l.0.into(),
                name: l.1.into(),
                url: l.2.into(),
            }),
    );
    v
}
/// Celui qui sert quand rien d'autre ne répond.
pub fn engine(links: &[Link], key: &str) -> Option<Link> {
    links
        .iter()
        .find(|l| l.key == key && l.url.contains("{q}"))
        .or_else(|| links.iter().find(|l| l.key == "g" && l.url.contains("{q}")))
        .or_else(|| links.iter().find(|l| l.url.contains("{q}")))
        .cloned()
}
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
impl Link {
    pub fn to(&self, q: &str) -> String {
        self.url.replace("{q}", &encode(q.trim()))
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
    Web(Link, String),
    NewLink(Link),
    NewText(Snip),
    Volume(f32),
    Light(f32),
    Shell(String),
}
/// Un mot-clé en tête décide de tout le reste de la ligne.
pub fn ask(q: &str, links: &[Link], clip: Option<&str>) -> Option<Ask> {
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
    let (key, body) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(a, b)| (a, b.trim()));
    let pct = || {
        rest.trim_end_matches(['%', ' '])
            .parse::<f32>()
            .ok()
            .filter(|n| (0.0..=100.0).contains(n))
            .map(|n| n / 100.0)
    };
    match head.as_str() {
        "lien" => {
            let u = if body.contains("{q}") || body.contains("://") {
                if body.contains("://") {
                    body.to_owned()
                } else {
                    format!("https://{body}")
                }
            } else {
                url(body)?
            };
            let ok = (u.starts_with("https://") || u.starts_with("http://"))
                && !u.contains(char::is_whitespace);
            let host = u
                .split("://")
                .nth(1)?
                .split(['/', '?'])
                .next()?
                .trim_start_matches("www.")
                .to_owned();
            ok.then(|| {
                Ask::NewLink(Link {
                    key: fold(key),
                    name: host,
                    url: u,
                })
            })
        }
        "texte" => {
            let b = if body.is_empty() { clip? } else { body };
            (!b.trim().is_empty()).then(|| {
                Ask::NewText(Snip {
                    key: fold(key),
                    body: b.into(),
                })
            })
        }
        "volume" => pct().map(Ask::Volume),
        "luminosite" => pct().map(Ask::Light),
        h => links
            .iter()
            .find(|l| l.key == long(h) && l.url.contains("{q}"))
            .map(|l| Ask::Web(l.clone(), rest.into())),
    }
}

/// Remplace {date}, {jour}, {heure} et {copie} dans un texte gardé.
pub fn expand(body: &str, now: DateTime<Local>, clip: &str) -> String {
    let day = crate::services::DAYS[now.weekday().num_days_from_monday() as usize];
    // {copie} en dernier : ce qui a été copié n'est pas relu comme un modèle.
    body.replace("{date}", &now.format("%d/%m/%Y").to_string())
        .replace("{jour}", day)
        .replace("{heure}", &now.format("%H:%M").to_string())
        .replace("{copie}", clip)
}

impl Store {
    /// Retient ce qui a été choisi pour cette frappe : la prochaine fois, ce sera devant.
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
    pub fn alias_of(&self, key: &str) -> Option<&str> {
        self.aliases
            .iter()
            .find(|a| a.1 == key)
            .map(|a| a.0.as_str())
    }
    /// Un alias par élément, un élément par alias.
    pub fn set_alias(&mut self, alias: &str, key: &str) {
        self.aliases.retain(|_, k| k != key);
        let a = fold(alias.trim());
        if !a.is_empty() {
            self.aliases.insert(a, key.into());
        }
    }
    /// Renvoie vrai si l'élément vient d'entrer dans les favoris.
    pub fn toggle_fav(&mut self, key: &str) -> bool {
        let had = self.favs.iter().any(|f| f == key);
        if had {
            self.favs.retain(|f| f != key)
        } else {
            self.favs.push(key.into())
        }
        !had
    }
    /// Cette possibilité est connue : inutile de la proposer encore. Vrai si c'est nouveau.
    pub fn know(&mut self, id: &str) -> bool {
        let new = !self.known.iter().any(|k| k == id);
        if new {
            self.known.push(id.into())
        }
        new
    }
    /// Oublie tout ce qui tenait à un élément supprimé.
    pub fn drop_key(&mut self, key: &str) {
        self.favs.retain(|f| f != key);
        self.aliases.retain(|_, k| k != key);
        self.picks.retain(|_, k| k != key);
        self.usage.remove(key);
        self.recent.retain(|r| r.0 != key);
    }
}

/// Ce qu'un clavier AZERTY cache, avec des mots pour le retrouver.
pub const SYMBOLS: [(&str, &str); 58] = [
    ("É", "e accent aigu majuscule"),
    ("È", "e accent grave majuscule"),
    ("Ê", "e circonflexe majuscule"),
    ("À", "a accent grave majuscule"),
    ("Ç", "c cédille majuscule"),
    ("Ù", "u accent grave majuscule"),
    ("Ô", "o circonflexe majuscule"),
    ("Î", "i circonflexe majuscule"),
    ("œ", "oe collés"),
    ("Œ", "oe collés majuscule"),
    ("æ", "ae collés"),
    ("ñ", "n tilde espagnol"),
    ("ß", "eszett allemand"),
    ("«", "guillemet français ouvrant"),
    ("»", "guillemet français fermant"),
    ("“", "guillemet anglais ouvrant"),
    ("”", "guillemet anglais fermant"),
    ("’", "apostrophe courbe"),
    ("…", "points de suspension"),
    ("–", "tiret moyen demi-cadratin"),
    ("—", "tiret long cadratin"),
    ("·", "point médian"),
    ("•", "puce liste"),
    ("€", "euro monnaie"),
    ("£", "livre monnaie"),
    ("$", "dollar monnaie"),
    ("¥", "yen monnaie"),
    ("¢", "centime monnaie"),
    ("₿", "bitcoin monnaie"),
    ("→", "flèche droite"),
    ("←", "flèche gauche"),
    ("↑", "flèche haut"),
    ("↓", "flèche bas"),
    ("↔", "flèche double"),
    ("↗", "flèche diagonale"),
    ("×", "multiplié fois"),
    ("÷", "divisé"),
    ("±", "plus ou moins"),
    ("≈", "environ égal"),
    ("≠", "différent pas égal"),
    ("≤", "inférieur ou égal"),
    ("≥", "supérieur ou égal"),
    ("∞", "infini"),
    ("√", "racine carrée"),
    ("π", "pi"),
    ("∑", "somme sigma"),
    ("µ", "micro mu"),
    ("Ω", "oméga ohm"),
    ("°", "degré"),
    ("²", "carré exposant deux"),
    ("³", "cube exposant trois"),
    ("½", "un demi fraction"),
    ("‰", "pour mille"),
    ("©", "copyright"),
    ("®", "marque déposée"),
    ("™", "trademark marque"),
    ("§", "paragraphe section"),
    ("✓", "coche valider"),
];
/// Tous les mots tapés doivent se retrouver dans la description.
pub fn symbols(q: &str) -> Vec<(&'static str, &'static str)> {
    let q = fold(q);
    SYMBOLS
        .iter()
        .filter(|s| {
            s.0 == q
                || q.split_whitespace()
                    .all(|w| fold(s.1).split_whitespace().any(|x| x.starts_with(w)))
        })
        .copied()
        .collect()
}

/// Émojis et mots français (CLDR), dans l'ordre habituel : émoji, nom, autres mots, le tout replié.
static EMOJIS: std::sync::LazyLock<Vec<(&str, &str, String, String)>> =
    std::sync::LazyLock::new(|| {
        include_str!("../assets/emojis-fr.tsv")
            .lines()
            .filter_map(|l| {
                let mut p = l.split('\t');
                let (c, n, m) = (p.next()?, p.next()?, p.next().unwrap_or(""));
                Some((c, n, fold(n), fold(m)))
            })
            .collect()
    });
/// Les plus parlants d'abord : le nom exact, puis un mot du nom, puis un mot voisin.
pub fn emojis(q: &str) -> Vec<(&'static str, &'static str)> {
    let q = fold(q);
    let has = |s: &str, w: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .any(|x| x.starts_with(w))
    };
    let mut v: Vec<(u8, _)> = EMOJIS
        .iter()
        .filter_map(|e| {
            // « cœur » tout court désigne l'organe : ce n'est pas celui qu'on cherche.
            if q == "coeur" && ["❤️", "🫀"].contains(&e.0) {
                return Some((if e.0 == "❤️" { 0 } else { 3 }, e));
            }
            if e.0 == q || e.2 == q {
                return Some((0, e));
            }
            if q.split_whitespace().all(|w| has(&e.2, w)) {
                return Some((if e.2.starts_with(&q) { 1 } else { 2 }, e));
            }
            q.split_whitespace()
                .all(|w| has(&e.2, w) || has(&e.3, w))
                .then_some((3, e))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| (x.1.0, x.1.1)).collect()
}
/// Le nom d'un signe déjà choisi.
pub fn sign_name(c: &str) -> Option<&'static str> {
    SYMBOLS
        .iter()
        .find(|s| s.0 == c)
        .map(|s| s.1)
        .or_else(|| EMOJIS.iter().find(|e| e.0 == c).map(|e| e.1))
}

/// Une chose que la recherche sait faire. `ask` se place dans le champ quand on la choisit : on voit le résultat aussitôt.
#[derive(Debug)]
pub struct Skill {
    pub id: &'static str,
    pub group: &'static str,
    pub what: &'static str,
    pub more: &'static str,
    pub ask: &'static str,
    pub glyph: &'static str,
    pub linux: bool,
}
const fn skill(
    id: &'static str,
    group: &'static str,
    what: &'static str,
    more: &'static str,
    ask: &'static str,
    glyph: &'static str,
) -> Skill {
    Skill {
        id,
        group,
        what,
        more,
        ask,
        glyph,
        linux: false,
    }
}
/// Dans l'ordre où on les propose : les plus utiles au quotidien d'abord.
pub const SKILLS: [Skill; 20] = {
    use crate::icons as ic;
    [
        skill(
            "web",
            "Web",
            "Chercher sur le web d'ici",
            "google internet navigateur youtube wikipedia maps",
            "google météo demain",
            ic::GLOBE,
        ),
        skill(
            "calc",
            "Calculer",
            "Calculer et convertir",
            "conversion pourcentage miles kilo unité",
            "18% de 240",
            ic::CALCULATOR,
        ),
        skill(
            "clip",
            "Copier",
            "Retrouver ce que tu as copié",
            "presse-papiers historique coller",
            "Presse-papiers",
            ic::CLIPBOARD_TEXT,
        ),
        skill(
            "timer",
            "Organiser",
            "Lancer un minuteur",
            "chrono alarme compte à rebours focus",
            "minuteur 10 min",
            ic::TIMER,
        ),
        skill(
            "tune",
            "Aller plus loin",
            "Régler la barre sans la souris",
            "réglages thème disposition densité animations commande palette piloter",
            "/",
            ic::SLIDERS_HORIZONTAL,
        ),
        Skill {
            linux: true,
            ..skill(
                "win",
                "Fenêtres et son",
                "Ranger la fenêtre sans la souris",
                "moitié gauche droite écran tuile",
                "Fenêtre à gauche",
                ic::COLUMNS,
            )
        },
        skill(
            "event",
            "Organiser",
            "Noter un rendez-vous en une ligne",
            "agenda calendrier événement réunion",
            "Dentiste mardi 14h",
            ic::CALENDAR_PLUS,
        ),
        skill(
            "emoji",
            "Copier",
            "Trouver un émoji ou un symbole",
            "smiley accent majuscule flèche caractère",
            ":coeur",
            ic::TEXT_AA,
        ),
        skill(
            "text",
            "Copier",
            "Ne plus retaper ton adresse",
            "texte modèle snippet signature garder",
            "texte adr 12 rue des Lilas",
            ic::QUOTES,
        ),
        skill(
            "actions",
            "Aller plus loin",
            "Voir tout ce qu'un résultat permet",
            "ctrl+k alias favori épingler chemin",
            "Fichiers",
            ic::LIST,
        ),
        skill(
            "yt",
            "Web",
            "Chercher sur YouTube",
            "vidéo musique clip",
            "youtube lofi",
            ic::PLAY,
        ),
        skill(
            "volume",
            "Fenêtres et son",
            "Régler le son au clavier",
            "volume luminosité pourcent",
            "volume 40",
            ic::SPEAKER_HIGH,
        ),
        skill(
            "todo",
            "Organiser",
            "Ajouter une tâche",
            "todo liste à faire rappel",
            "todo Acheter du pain",
            ic::CHECK_CIRCLE,
        ),
        skill(
            "map",
            "Web",
            "Trouver un lieu sur la carte",
            "maps adresse itinéraire",
            "maps gare de Lille",
            ic::MAP_PIN,
        ),
        skill(
            "tr",
            "Web",
            "Traduire en français",
            "traduction deepl anglais",
            "traduire how are you",
            ic::CHAT_CIRCLE,
        ),
        skill(
            "date",
            "Calculer",
            "Calculer une date",
            "jours semaines mois avant depuis",
            "dans 45 jours",
            ic::CALENDAR_BLANK,
        ),
        skill(
            "link",
            "Web",
            "Créer ton raccourci web",
            "lien site favori marque-page",
            "lien mdn developer.mozilla.org",
            ic::LINK,
        ),
        skill(
            "focus",
            "Organiser",
            "Se concentrer 25 minutes",
            "pomodoro travail minuteur",
            "focus 25",
            ic::TARGET,
        ),
        skill(
            "sound",
            "Fenêtres et son",
            "Couper le son",
            "muet silence volume",
            "Couper le son",
            ic::SPEAKER_X,
        ),
        Skill {
            linux: true,
            ..skill(
                "shell",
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
/// Une pilule de la recherche vide : quelques mots, ce qu'il faut taper, et la fin de la phrase. Sans rien à taper, elle montre l'endroit.
#[derive(Debug)]
pub struct Spark {
    pub id: &'static str,
    pub glyph: &'static str,
    pub before: &'static str,
    pub ask: &'static str,
    pub after: &'static str,
}
const fn spark(
    id: &'static str,
    glyph: &'static str,
    before: &'static str,
    ask: &'static str,
    after: &'static str,
) -> Spark {
    Spark {
        id,
        glyph,
        before,
        ask,
        after,
    }
}
pub const SPARKS: [Spark; 12] = {
    use crate::icons as ic;
    [
        spark(
            "calc",
            ic::CALCULATOR,
            "Tape",
            "= 245 * 19%",
            "pour calculer",
        ),
        spark("timer", ic::TIMER, "Tape", "timer 10m", ""),
        spark("stash", ic::TRAY, "Glisse un fichier sur l'encoche", "", ""),
        spark("money", ic::CURRENCY_EUR, "Tape", "50 € en USD", ""),
        spark(
            "clip",
            ic::CLIPBOARD_TEXT,
            "Retrouve ce que tu as copié",
            "",
            "",
        ),
        spark("web", ic::GLOBE, "Tape", "google météo demain", ""),
        spark("emoji", ic::TEXT_AA, "Tape", ":coeur", "pour un émoji"),
        spark("event", ic::CALENDAR_PLUS, "Tape", "Dentiste mardi 14h", ""),
        spark("volume", ic::SPEAKER_HIGH, "Tape", "volume 40", ""),
        spark("todo", ic::CHECK_CIRCLE, "Tape", "todo Acheter du pain", ""),
        spark(
            "tune",
            ic::SLIDERS_HORIZONTAL,
            "Tape",
            "/",
            "pour régler la barre",
        ),
        spark("tr", ic::CHAT_CIRCLE, "Tape", "traduire how are you", ""),
    ]
};
/// Dans l'ordre où elles passent : ce qu'on n'a jamais essayé d'abord, le reste ensuite.
pub fn sparks(known: &[String]) -> Vec<&'static Spark> {
    let mut v: Vec<&Spark> = SPARKS.iter().collect();
    v.sort_by_key(|s| known.iter().any(|k| k == s.id));
    v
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
    use chrono::TimeZone;
    #[test]
    fn mots_cles() {
        let l = links(&[]);
        let web = |q: &str| match ask(q, &l, None) {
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
        for q in ["g", "g ", "gimp 3", "", " "] {
            assert_eq!(ask(q, &l, None), None, "{q}")
        }
        assert_eq!(ask("volume 40 %", &l, None), Some(Ask::Volume(0.4)));
        assert_eq!(ask("Luminosité 60", &l, None), Some(Ask::Light(0.6)));
        assert_eq!(ask("volume 300", &l, None), None);
        assert_eq!(ask("> ls -l", &l, None), Some(Ask::Shell("ls -l".into())));
        assert_eq!(ask(">", &l, None), None);
    }
    #[test]
    fn creer_liens_et_textes() {
        let new = |q: &str| ask(q, &[], Some("copié\navant"));
        assert_eq!(
            new("lien MDN developer.mozilla.org"),
            Some(Ask::NewLink(Link {
                key: "mdn".into(),
                name: "developer.mozilla.org".into(),
                url: "https://developer.mozilla.org".into()
            }))
        );
        assert!(
            matches!(new("lien s https://www.site.fr/?s={q}"), Some(Ask::NewLink(l)) if l.name == "site.fr" && l.to("a b") == "https://www.site.fr/?s=a%20b")
        );
        for q in [
            "lien x",
            "lien x bonjour",
            "lien x file:///etc/passwd",
            "lien x javascript:{q}://",
            "lien x http",
        ] {
            assert_eq!(new(q), None, "{q}")
        }
        assert_eq!(
            new("texte sig Bien à toi, Léa"),
            Some(Ask::NewText(Snip {
                key: "sig".into(),
                body: "Bien à toi, Léa".into()
            }))
        );
        assert_eq!(
            new("texte sig"),
            Some(Ask::NewText(Snip {
                key: "sig".into(),
                body: "copié\navant".into()
            }))
        );
        assert_eq!(ask("texte sig", &[], None), None);
        // Un lien personnel remplace celui d'origine, et le moteur choisi survit à sa disparition.
        let own = links(&[Link {
            key: "g".into(),
            name: "Moi".into(),
            url: "https://moi.fr/{q}".into(),
        }]);
        assert_eq!(own.iter().filter(|l| l.key == "g").count(), 1);
        assert_eq!(engine(&own, "disparu").unwrap().name, "Moi");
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
    fn modeles() {
        let now = Local.with_ymd_and_hms(2026, 12, 24, 9, 5, 0).unwrap();
        assert_eq!(
            expand("{jour} {date} {heure} : {copie}", now, "{date}"),
            "jeudi 24/12/2026 09:05 : {date}"
        );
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
        s.set_alias("FF", "app:firefox");
        s.set_alias("nav", "app:firefox");
        assert_eq!(
            (s.aliases.len(), s.alias_of("app:firefox")),
            (1, Some("nav"))
        );
        assert!(s.toggle_fav("app:firefox") && !s.toggle_fav("app:firefox"));
        for i in 0..2000 {
            s.learn(&i.to_string(), "x")
        }
        assert!(s.picks.len() <= 401);
        s.drop_key("app:firefox");
        assert!(s.aliases.is_empty());
    }
    #[test]
    fn emojis_en_francais() {
        assert_eq!(
            (emojis("coeur rouge")[0].0, emojis("cœur")[0].0),
            ("❤️", "❤️")
        );
        assert!(
            emojis("mdr").iter().any(|e| e.0 == "😂")
                && emojis("chat").iter().take(3).any(|e| e.0 == "🐈")
        );
        assert!(emojis("").len() > 1800 && emojis("zzzz").is_empty());
        assert_eq!(
            (sign_name("😂").is_some(), sign_name("→"), sign_name("zz")),
            (true, Some("flèche droite"), None)
        );
    }
    #[test]
    fn suggestions() {
        let ids = |k: &[&str]| {
            sparks(&k.iter().map(|k| k.to_string()).collect::<Vec<_>>())
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&[])[..3], ["calc", "timer", "stash"]);
        assert_eq!(ids(&["calc", "stash"])[..2], ["timer", "money"]);
        assert_eq!(
            ids(&["calc"]).last(),
            Some(&"calc"),
            "déjà essayée, elle passe en dernier sans disparaître"
        );
        for s in SPARKS.iter().filter(|s| !s.ask.is_empty()) {
            assert!(
                ask(s.ask, &links(&[]), None).is_some()
                    || crate::query::parse(s.ask, Local::now()).is_some()
                    || crate::query::money(s.ask).is_some()
                    || s.ask.starts_with([':', '/']),
                "{}",
                s.ask
            );
        }
        // Chaque exemple proposé doit vraiment donner quelque chose.
        let l = links(&[]);
        for s in &SKILLS {
            let ok = ask(s.ask, &l, None).is_some()
                || crate::query::parse(s.ask, Local::now()).is_some()
                || s.ask.starts_with(':')
                || ["clip", "win", "actions", "sound", "tune"].contains(&s.id);
            assert!(ok, "{}", s.ask);
        }
    }
    #[test]
    fn symboles() {
        assert_eq!(symbols("fleche dr")[0].0, "→");
        assert_eq!(symbols("e maj aigu")[0].0, "É");
        assert!(symbols("zzz").is_empty() && symbols("").len() == SYMBOLS.len());
    }
}
