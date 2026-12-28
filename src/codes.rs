//! Les codes de connexion reçus par notification : les trouver, et savoir où aller quand l'aperçu ne les montre pas.

/// Ce qui annonce un code à usage unique, sans doute possible.
const LOGIN: &[&str] = &[
    "connexion",
    "connecter",
    "vérif",
    "verif",
    "confirm",
    "sécurité",
    "securite",
    "security",
    "sign in",
    "sign-in",
    "signin",
    "log in",
    "log-in",
    "login",
    "authent",
    "usage unique",
    "one-time",
    "one time",
    "otp",
    "2fa",
    "passcode",
    "votre code",
    "ton code",
    "your code",
    "is your",
    "code d'accès",
    "access code",
];
/// Des « codes » qui n'ouvrent aucune porte.
const OTHER: &[&str] = &[
    "code promo",
    "promo code",
    "code postal",
    "code barre",
    "code-barre",
    "qr code",
    "code qr",
    "code de réduction",
    "discount",
    "coupon",
    "code source",
    "source code",
    "code review",
    "code d'erreur",
    "error code",
    "code erreur",
    "exit code",
    "code de la route",
    "code couleur",
    "code avantage",
    "bon d'achat",
    "carte cadeau",
    "gift card",
    "parrainage",
    "referral",
];
/// Des programmes dont le nom contient « code » : ils n'en envoient pas.
const NAMED: [&str; 6] = [
    "t3 code",
    "claude code",
    "vs code",
    "visual studio code",
    "qwen code",
    "kilo code",
];
/// Le texte à juger : en minuscules, sans ces programmes.
fn plain(text: &str) -> String {
    let mut low = text.to_lowercase().replace('’', "'");
    for n in NAMED {
        low = low.replace(n, " ")
    }
    low
}
/// Un mot entier : « otp » n'est pas dans « footprint ».
fn word(low: &str, w: &str) -> bool {
    low.split(|c: char| !c.is_alphanumeric()).any(|x| x == w)
}
fn named(low: &str) -> bool {
    ["code", "codes", "otp", "passcode", "2fa"]
        .iter()
        .any(|w| word(low, w))
}
fn about_login(low: &str) -> bool {
    LOGIN.iter().any(|k| low.contains(k)) && !OTHER.iter().any(|k| low.contains(k))
}
/// Repère un code à usage unique : des chiffres (« 482 913 »), ou lettres et chiffres (« K7X-Q2P »).
pub fn find(text: &str) -> Option<String> {
    let low = plain(text);
    let (named, login) = (named(&low), about_login(&low));
    if !(named || low.contains("vérification") || low.contains("verification"))
        || OTHER.iter().any(|k| low.contains(k))
    {
        return None;
    }
    if let Some(m) = login.then(|| mixed(text)).flatten() {
        return Some(m);
    }
    digits(text, |before, n| {
        // « Code : 1234 » le dit tout net. Sinon il faut qu'on parle de connexion, et que ce ne soit ni une année ni un petit nombre.
        let b = plain(before);
        let b = b.trim_end_matches([' ', ':', '=', '\n', '-']);
        let b = ["est", "is"]
            .iter()
            .find_map(|w| b.strip_suffix(w))
            .unwrap_or(b)
            .trim_end();
        let said = ["code", "otp", "passcode"].iter().any(|w| {
            b.strip_suffix(w)
                .is_some_and(|r| !r.ends_with(char::is_alphanumeric))
        });
        let year = n.len() == 4 && (n.starts_with("19") || n.starts_with("20"));
        said || login && !year && (named || n.len() >= 6)
    })
}
/// Le premier nombre de 4 à 8 chiffres que `ok` accepte, d'après ce qui le précède.
fn digits(text: &str, ok: impl Fn(&str, &str) -> bool) -> Option<String> {
    let ch: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < ch.len() {
        if !ch[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let st = i;
        let mut digits = String::new();
        while i < ch.len()
            && (ch[i].is_ascii_digit()
                || ((ch[i] == ' ' || ch[i] == '-')
                    && digits.len() == 3
                    && ch.get(i + 1).is_some_and(|c| c.is_ascii_digit())))
        {
            if ch[i].is_ascii_digit() {
                digits.push(ch[i])
            }
            i += 1;
        }
        let before = st.checked_sub(1).map(|j| ch[j]);
        let glued = before.is_some_and(|c| c.is_alphanumeric() || "+.,/€$#".contains(c))
            || ch
                .get(i)
                .is_some_and(|c| c.is_alphabetic() || "€$%/".contains(*c))
            || (ch.get(i) == Some(&'-') && ch.get(i + 1).is_some_and(|c| c.is_alphanumeric()));
        if (4..=8).contains(&digits.len())
            && !glued
            && ok(&ch[..st].iter().collect::<String>(), &digits)
        {
            return Some(digits);
        }
    }
    None
}
/// Majuscules et chiffres mêlés, d'un bloc ou par groupes ; « G-123456 », qui porte la marque du site, n'en est pas. Le tiret fait partie de ce qu'on recopie.
fn mixed(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '#' || c == '/'))
        .find(|w| {
            let n = w.chars().filter(|c| *c != '-').count();
            let all = |f: fn(&char) -> bool| w.chars().any(|c| f(&c));
            (5..=12).contains(&n)
                && w.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
                && all(char::is_ascii_digit)
                && all(char::is_ascii_uppercase)
                && w.split('-').all(|g| (2..=8).contains(&g.len()))
                && !model(w)
        })
        .map(str::to_owned)
}

/// Un nom suivi d'un numéro : « FIDO2 », « WIN11 », « COVID-19 ».
fn model(w: &str) -> bool {
    w.trim_start_matches(|c: char| c.is_ascii_uppercase() || c == '-')
        .chars()
        .all(|c| c.is_ascii_digit())
}

/// La boîte où se trouve le message : une page, ou une application.
#[derive(Clone, Debug, PartialEq)]
pub enum Mail {
    Web(&'static str, &'static str), // ce que dit le titre de sa fenêtre, et son adresse
    App(String),
}
/// Le mail annoncé contient un code que l'aperçu ne montre pas : où aller le lire. `from` : l'application qui prévient.
pub fn mail(from: &str, text: &str) -> Option<Mail> {
    const WEB: [(&str, &str, &str); 6] = [
        ("mail.google.com", "Gmail", "https://mail.google.com/"),
        ("icloud.com", "iCloud", "https://www.icloud.com/mail"),
        (
            "outlook.live.com",
            "Outlook",
            "https://outlook.live.com/mail/",
        ),
        (
            "outlook.office.com",
            "Outlook",
            "https://outlook.office.com/mail/",
        ),
        ("mail.proton.me", "Proton Mail", "https://mail.proton.me/"),
        ("mail.yahoo.com", "Yahoo", "https://mail.yahoo.com/"),
    ];
    const APPS: [&str; 7] = [
        "thunderbird",
        "betterbird",
        "kmail",
        "geary",
        "evolution",
        "mailspring",
        "outlook",
    ];
    let low = plain(text);
    if !named(&low) || !about_login(&low) {
        return None;
    }
    // Un navigateur écrit l'adresse du site sur la première ligne, ou la donne pour nom.
    let from = from.to_lowercase();
    let head = [
        &from,
        " ",
        low.lines().next().unwrap_or_default(),
        " ",
        low.lines().nth(1).unwrap_or_default(),
    ]
    .concat();
    WEB.iter()
        .find(|w| {
            head.split_whitespace()
                .any(|x| x == w.0 || x.strip_prefix("www.") == Some(w.0))
        })
        .map(|w| Mail::Web(w.1, w.2))
        .or_else(|| {
            APPS.iter()
                .find(|a| from.contains(**a))
                .map(|a| Mail::App((*a).to_owned()))
        })
}
/// Montre la boîte : sa fenêtre si elle est là, sinon l'application ou la page.
pub fn open(s: &crate::state::S, m: &Mail) {
    use crate::state::Action;
    let a = {
        let d = s.get();
        let win = d.windows.iter().find(|w| match m {
            Mail::Web(t, _) => w.title.contains(t),
            Mail::App(a) => w.app.to_lowercase().contains(a.as_str()),
        });
        match (win, m) {
            (Some(w), _) => Some(Action::Focus(w.id.clone())),
            (_, Mail::Web(_, u)) => Some(Action::Url((*u).into())),
            (_, Mail::App(a)) => d
                .apps
                .iter()
                .find(|x| x.id.to_lowercase().contains(a.as_str()))
                .map(|x| Action::Launch(Box::new(x.clone()))),
        }
    };
    match a {
        Some(a) => s.act(a),
        None => s.toast("Ouvre ta boîte mail : le code y est"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes() {
        for (t, c) in [
            ("Votre code est 482913.", "482913"),
            ("G-123456 is your verification code", "123456"),
            ("Code : 123 456", "123456"),
            ("Votre code de connexion : K7X-Q2P", "K7X-Q2P"),
            ("Your Notion login code is QX4R9T", "QX4R9T"),
            ("Steam Guard\nVoici ton code d'accès : 7KQ2M", "7KQ2M"),
            (
                "Confirm your sign-in code: AB12-CD34-EF56.",
                "AB12-CD34-EF56",
            ),
            ("K7X-123456 est ton code de connexion", "K7X-123456"),
            (
                "GitHub — Connexion 2FA (FIDO2)\nVotre code de vérification est 482913",
                "482913",
            ),
            (
                "Google — Alerte sur WIN11\nUtilisez ce code de vérification : 839201",
                "839201",
            ),
            ("Your OTP is 2026", "2026"),
            ("4821 is your Uber code", "4821"),
            ("Vérification Signal : 482-913", "482913"),
        ] {
            assert_eq!(find(t).as_deref(), Some(c), "{t}")
        }
        for t in [
            "Rendez-vous en 2026",
            "code promo : 1500€ offerts",
            "aucun code ici",
            "Code promo NOEL25 : -20 %",
            "Ton code postal 59000 est confirmé",
            "error code 50012, please log in",
            "Votre commande AB12345 est partie",
            "Nouveau code dans la PR AB12C",
            "Votre code arrive, UTF-8 et COVID ne comptent pas",
            "Activez la vérification FIDO2 sur votre compte",
            "Notification 2FA : votre appareil IPHONE16 s'est connecté",
            "Votre code de sécurité : alerte COVID-19",
            "T3 Code — Session 2026 terminée",
            "Claude Code : 1420 lignes modifiées",
            "T3 Code sur le port 3773",
            "Vérification du disque terminée : 4096 secteurs vérifiés",
            "Code de parrainage : gagnez 1000 points",
            "Carbon footprint: 2026 report",
        ] {
            assert_eq!(find(t), None, "{t}")
        }
    }
    #[test]
    fn boite_a_ouvrir() {
        let t = "Notion\nmail.google.com\nVotre code de connexion";
        assert!(matches!(mail("Helium", t), Some(Mail::Web("Gmail", _))));
        assert_eq!(
            mail("Thunderbird", "Notion\nYour login code"),
            Some(Mail::App("thunderbird".into()))
        );
        assert_eq!(mail("Thunderbird", "Maman\nTu rentres quand ?"), None);
        let pr = "GitHub\n[lucarne] PR #42: confirm T3 Code login flow";
        assert_eq!(mail("Thunderbird", pr), None);
        assert_eq!(
            mail("Discord", "Votre code de connexion"),
            None,
            "pas un mail"
        );
        // Un site au nom trompeur n'est pas la boîte.
        assert_eq!(
            mail(
                "Helium",
                "x\nmail.google.com.exemple.fr\nton code de connexion"
            ),
            None
        );
    }
}
