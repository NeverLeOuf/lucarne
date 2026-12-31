//! Ce qu'on peut taper dans la recherche : calculs, conversions, minuteurs, rendez-vous, tâches.
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike};

#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Value(String),
    Timer {
        secs: u64,
        focus: bool,
    },
    Event {
        title: String,
        at: DateTime<Local>,
        end: Option<DateTime<Local>>, // dite, elle aussi
    },
    Todo(String),
}

pub fn parse(q: &str, now: DateTime<Local>) -> Option<Intent> {
    let q = q.trim();
    let low = q.to_lowercase();
    for p in ["todo ", "tâche ", "tache ", "+ "] {
        if low.starts_with(p) {
            let t = q.get(p.len()..)?.trim();
            return (!t.is_empty()).then(|| Intent::Todo(t.into()));
        }
    }
    for (p, focus) in [("minuteur", false), ("timer", false), ("focus", true)] {
        if let Some(rest) = low.strip_prefix(p)
            && (rest.is_empty() || rest.starts_with(' '))
        {
            let secs = if rest.trim().is_empty() {
                focus.then_some(25 * 60)?
            } else {
                duration(rest)?
            };
            return Some(Intent::Timer { secs, focus });
        }
    }
    let low = low.trim_start_matches(['=', ' ']).to_owned();
    if let Some(v) = convert(&low)
        .or_else(|| sum(&low))
        .or_else(|| dates(&low, now.date_naive()))
    {
        return Some(Intent::Value(v));
    }
    event(q, now)
}

/// « 10 min », « 1h30 », « 90s », « 25 » (minutes par défaut).
pub fn duration(s: &str) -> Option<u64> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let (mut total, mut num, mut unit) = (0f64, String::new(), String::new());
    let mut flush = |num: &mut String, unit: &mut String| -> Option<()> {
        if num.is_empty() {
            return unit.is_empty().then_some(());
        }
        let n: f64 = num.replace(',', ".").parse().ok()?;
        let u = match unit.as_str() {
            "" => 60.0,
            "h" | "heure" | "heures" | "hour" | "hours" => 3600.0,
            "m" | "mn" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "s" | "sec" | "secs" | "seconde" | "secondes" | "seconds" => 1.0,
            _ => return None,
        };
        total += n * u;
        num.clear();
        unit.clear();
        Some(())
    };
    for c in s.chars() {
        if c.is_ascii_digit() || c == ',' || c == '.' {
            if !unit.is_empty() {
                flush(&mut num, &mut unit)?
            }
            num.push(c);
        } else {
            unit.push(c);
        }
    }
    flush(&mut num, &mut unit)?;
    (1.0..=86400.0 * 2.0)
        .contains(&total)
        .then_some(total as u64)
}

// ---------- calcul ----------
struct P<'a> {
    s: &'a [u8],
    i: usize,
    depth: u32,
}
impl P<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i) == Some(&b' ') {
            self.i += 1
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        let k = self.s.get(self.i) == Some(&c);
        if k {
            self.i += 1
        }
        k
    }
    fn word(&mut self, w: &str) -> bool {
        self.ws();
        let k = self.s[self.i..].starts_with(w.as_bytes())
            && !self
                .s
                .get(self.i + w.len())
                .is_some_and(|c| c.is_ascii_alphabetic());
        if k {
            self.i += w.len()
        }
        k
    }
    fn sum(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let (mut a, _) = self.prod()?;
        loop {
            let sg = if self.eat(b'+') {
                1.0
            } else if self.eat(b'-') {
                -1.0
            } else {
                break;
            };
            let (b, pct) = self.prod()?;
            // « 240 + 18% » ajoute 18 % de 240, comme sur une calculatrice.
            a += sg * if pct { a * b } else { b };
        }
        self.depth -= 1;
        Some(a)
    }
    fn prod(&mut self) -> Option<(f64, bool)> {
        let (mut a, mut pct) = self.unary()?;
        loop {
            if self.eat(b'*') || (pct && (self.word("de") || self.word("of"))) {
                a *= self.unary()?.0
            } else if self.eat(b'/') {
                a /= self.unary()?.0
            } else if self.word("mod") {
                a %= self.unary()?.0
            } else {
                break;
            }
            pct = false;
        }
        Some((a, pct))
    }
    fn unary(&mut self) -> Option<(f64, bool)> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let r = if self.eat(b'-') {
            let (a, p) = self.unary()?;
            (-a, p)
        } else {
            self.pow()?
        };
        self.depth -= 1;
        Some(r)
    }
    fn pow(&mut self) -> Option<(f64, bool)> {
        let mut a = self.atom()?;
        if self.eat(b'^') {
            a = a.powf(self.unary()?.0)
        }
        while self.eat(b'!') {
            if a < 0.0 || a > 170.0 || a.fract() != 0.0 {
                return None;
            }
            a = (1..=a as u32).map(f64::from).product();
        }
        let pct = self.eat(b'%');
        Some((if pct { a / 100.0 } else { a }, pct))
    }
    fn atom(&mut self) -> Option<f64> {
        self.ws();
        if self.eat(b'(') {
            let v = self.sum()?;
            return self.eat(b')').then_some(v);
        }
        let st = self.i;
        while self
            .s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
        {
            self.i += 1
        }
        if self.i > st {
            return std::str::from_utf8(&self.s[st..self.i]).ok()?.parse().ok();
        }
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1
        }
        // « sin sin sin… » collé par mégarde : la pile aussi a une fin.
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let v = match &self.s[st..self.i] {
            b"pi" => std::f64::consts::PI,
            b"e" => std::f64::consts::E,
            b"sqrt" | b"racine" => self.atom()?.sqrt(),
            b"sin" => self.atom()?.sin(),
            b"cos" => self.atom()?.cos(),
            b"tan" => self.atom()?.tan(),
            b"ln" => self.atom()?.ln(),
            b"log" => self.atom()?.log10(),
            b"abs" => self.atom()?.abs(),
            b"round" | b"arrondi" => self.atom()?.round(),
            _ => return None,
        };
        self.depth -= 1;
        Some(v)
    }
}

pub fn calc(s: &str) -> Option<f64> {
    let s = s
        .to_lowercase()
        .replace(['×', '·'], "*")
        .replace(['÷', ':'], "/")
        .replace('−', "-")
        .replace("**", "^")
        .replace(',', ".")
        .replace('√', "sqrt ")
        .replace('π', "pi")
        .replace(['\u{a0}', '\u{202f}'], "");
    let mut p = P {
        s: s.as_bytes(),
        i: 0,
        depth: 0,
    };
    let v = p.sum()?;
    p.ws();
    (p.i == p.s.len() && v.is_finite()).then_some(v)
}
/// Un calcul posé sur une ligne, déjà écrit comme on le lit.
pub fn sum(s: &str) -> Option<String> {
    let s = s.trim_end_matches([' ', '=']);
    // Un nombre seul n'est pas un calcul.
    let has_op = s.chars().skip(1).any(|c| "+-*/^%×÷!(√:".contains(c)) || s.contains("mod");
    if !has_op || !s.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    calc(s).map(fmt)
}

/// Format français : espace fine pour les milliers, virgule décimale.
pub fn fmt(v: f64) -> String {
    if v != 0.0 && (v.abs() >= 1e15 || v.abs() < 1e-6) {
        return format!("{v:.6e}").replace('.', ",");
    }
    let s = format!("{:.8}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (int, dec) = s.split_once('.').unwrap_or((s, ""));
    let (neg, int) = int.strip_prefix('-').map_or(("", int), |i| ("-", i));
    let mut o = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            o.push('\u{202f}')
        }
        o.push(c);
    }
    let r = if dec.is_empty() {
        format!("{neg}{o}")
    } else {
        format!("{neg}{o},{dec}")
    };
    if r == "-0" { "0".into() } else { r }
}

// ---------- conversions ----------
fn unit(u: &str) -> Option<(u8, f64)> {
    Some(match u {
        "mm" => (0, 0.001),
        "cm" => (0, 0.01),
        "m" => (0, 1.0),
        "km" => (0, 1000.0),
        "in" | "po" | "pouce" | "pouces" | "inch" => (0, 0.0254),
        "ft" | "pied" | "pieds" => (0, 0.3048),
        "yd" => (0, 0.9144),
        "mi" | "mile" | "miles" => (0, 1609.344),
        "mg" => (1, 1e-6),
        "g" => (1, 0.001),
        "kg" => (1, 1.0),
        "t" | "tonne" | "tonnes" => (1, 1000.0),
        "lb" | "lbs" | "livre" | "livres" => (1, 0.453_592_37),
        "oz" => (1, 0.028_349_523_125),
        "ml" => (2, 0.001),
        "cl" => (2, 0.01),
        "l" | "litre" | "litres" => (2, 1.0),
        "gal" | "gallon" | "gallons" => (2, 3.785_411_784),
        "o" | "octets" => (3, 1.0),
        "ko" | "kb" => (3, 1e3),
        "mo" | "mb" => (3, 1e6),
        "go" | "gb" => (3, 1e9),
        "to" | "tb" => (3, 1e12),
        "kio" | "kib" => (3, 1024.0),
        "mio" | "mib" => (3, 1048576.0),
        "gio" | "gib" => (3, 1073741824.0),
        "tio" | "tib" => (3, 1099511627776.0),
        "km/h" | "kmh" => (4, 1.0 / 3.6),
        "m/s" => (4, 1.0),
        "mph" => (4, 0.44704),
        "kn" | "noeuds" | "nœuds" => (4, 0.514_444_444),
        "s" | "sec" => (5, 1.0),
        "min" => (5, 60.0),
        "h" | "heures" => (5, 3600.0),
        "j" | "jours" => (5, 86400.0),
        "semaines" => (5, 604800.0),
        _ => return None,
    })
}
pub fn convert(q: &str) -> Option<String> {
    let w = q.replace('°', "");
    let (left, to) = [" en ", " to ", " vers ", " -> "]
        .iter()
        .find_map(|s| w.split_once(s))?;
    let to = to.trim();
    let left = left.trim();
    let cut = left.find(|c: char| c.is_alphabetic())?;
    let (n, from) = (left[..cut].trim(), left[cut..].trim());
    let n = if n.is_empty() { 1.0 } else { calc(n)? };
    let temp = |u: &str| match u {
        "c" | "celsius" => Some(0),
        "f" | "fahrenheit" => Some(1),
        "k" | "kelvin" => Some(2),
        _ => None,
    };
    if let (Some(a), Some(b)) = (temp(from), temp(to)) {
        let c = match a {
            0 => n,
            1 => (n - 32.0) / 1.8,
            _ => n - 273.15,
        };
        let r = match b {
            0 => c,
            1 => c * 1.8 + 32.0,
            _ => c + 273.15,
        };
        return Some(format!(
            "{} {}",
            fmt((r * 100.0).round() / 100.0),
            ["°C", "°F", "K"][b]
        ));
    }
    let ((ka, a), (kb, b)) = (unit(from)?, unit(to)?);
    if ka != kb {
        return None;
    }
    let v = n * a / b;
    let v = if v.abs() >= 1.0 {
        (v * 1e4).round() / 1e4
    } else {
        v
    };
    Some(format!("{} {to}", fmt(v)))
}

// ---------- monnaies ----------
/// Code, puis tout ce qu'on écrit à sa place.
const MONEY: [(&str, &[&str]); 21] = [
    ("EUR", &["€", "euro", "euros"]),
    ("USD", &["$", "dollar", "dollars"]),
    ("GBP", &["£", "livre sterling", "livres sterling"]),
    ("CHF", &["franc suisse", "francs suisses"]),
    ("JPY", &["¥", "yen", "yens"]),
    ("CAD", &["dollar canadien", "dollars canadiens"]),
    ("AUD", &["dollar australien", "dollars australiens"]),
    ("CNY", &["yuan", "yuans"]),
    ("SEK", &[]),
    ("NOK", &[]),
    ("DKK", &[]),
    ("PLN", &["zloty", "zlotys"]),
    ("CZK", &[]),
    ("HUF", &[]),
    ("RON", &[]),
    ("TRY", &[]),
    ("BRL", &[]),
    ("INR", &["roupie", "roupies"]),
    ("KRW", &[]),
    ("MXN", &[]),
    ("THB", &["baht", "bahts"]),
];
/// « 50 € en USD », « $20 to eur », « 50 USD » : la somme, d'où, vers où. Sans destination, l'euro, ou le dollar depuis l'euro.
pub fn money(q: &str) -> Option<(f64, &'static str, &'static str)> {
    let low = q.to_lowercase();
    let code = |w: &str| {
        MONEY
            .iter()
            .find(|m| m.0.eq_ignore_ascii_case(w) || m.1.contains(&w))
            .map(|m| m.0)
    };
    if let Some((left, to)) = [" en ", " to ", " vers ", " -> "]
        .iter()
        .find_map(|s| low.split_once(s))
    {
        let (n, from) = amount(left.trim(), code)?;
        let to = code(to.trim())?;
        (from != to).then_some((n, from, to))
    } else {
        let (n, from) = amount(low.trim(), code)?;
        let to = if from == "EUR" { "USD" } else { "EUR" };
        Some((n, from, to))
    }
}
/// La monnaie s'écrit avant ou après la somme. Sans chiffre, une unité.
fn amount(left: &str, code: impl Fn(&str) -> Option<&'static str>) -> Option<(f64, &'static str)> {
    let digit = |c: char| c.is_ascii_digit();
    let (n, from) = match (left.find(digit), left.rfind(digit)) {
        (Some(a), Some(b)) => {
            if a > 0 {
                (&left[a..], &left[..a])
            } else {
                left.split_at(b + 1)
            }
        }
        _ => ("1", left),
    };
    Some((
        calc(&n.replace(char::is_whitespace, ""))?,
        code(from.trim())?,
    ))
}
/// Une somme, à deux décimales : « 53,50 USD ».
pub fn cash(v: f64, code: &str) -> String {
    let s = fmt((v * 100.0).round() / 100.0);
    format!(
        "{s}{} {code}",
        if s.split_once(',').is_some_and(|x| x.1.len() == 1) {
            "0"
        } else {
            ""
        }
    )
}

// ---------- dates ----------
/// « dans 45 jours », « il y a 3 semaines », « jours avant 14/07 ».
fn dates(q: &str, today: NaiveDate) -> Option<String> {
    use crate::services::{DAYS, MONTHS};
    let (rest, sign) = if let Some(r) = q.strip_prefix("dans ") {
        (r, 1)
    } else if let Some(r) = q.strip_prefix("il y a ") {
        (r, -1)
    } else {
        let r = [
            "jours avant ",
            "jours jusqu'au ",
            "jours jusqu’au ",
            "jours depuis ",
        ]
        .iter()
        .find_map(|p| q.strip_prefix(p))?;
        let r = r.trim().trim_start_matches("le ");
        let mut d = day(r, today)?;
        // « depuis 14/07 » vise la dernière fois, pas la prochaine.
        if q.starts_with("jours depuis") && d > today && r.split('/').count() == 2 {
            d = d.with_year(d.year() - 1)?
        }
        let n = (d - today).num_days().abs();
        return Some(format!(
            "{} jour{}",
            fmt(n as f64),
            if n > 1 { "s" } else { "" }
        ));
    };
    let (n, unit) = rest.trim().split_once(' ')?;
    let n: i64 = n.parse().ok().filter(|n| (0..=40_000).contains(n))?;
    let d = match unit.trim() {
        "jour" | "jours" | "j" => today + Duration::days(sign * n),
        "semaine" | "semaines" => today + Duration::weeks(sign * n),
        u @ ("mois" | "an" | "ans") => {
            let m = chrono::Months::new(n as u32 * if u == "mois" { 1 } else { 12 });
            if sign > 0 {
                today.checked_add_months(m)?
            } else {
                today.checked_sub_months(m)?
            }
        }
        _ => return None,
    };
    Some(format!(
        "{} {} {} {}",
        DAYS[d.weekday().num_days_from_monday() as usize],
        d.day(),
        MONTHS[d.month0() as usize],
        d.year()
    ))
}

// ---------- rendez-vous ----------
pub(crate) fn time(w: &str) -> Option<NaiveTime> {
    let (w, pm) = if let Some(x) = w.strip_suffix("pm") {
        (x, Some(true))
    } else if let Some(x) = w.strip_suffix("am") {
        (x, Some(false))
    } else {
        (w, None)
    };
    let (h, m) = if let Some(x) = w.split_once('h').or_else(|| w.split_once(':')) {
        x
    } else if pm.is_some() {
        (w, "")
    } else {
        return None;
    };
    // « 3:1 » est un score, « 16:9 » un format d'image.
    if w.contains(':') && m.len() != 2 {
        return None;
    }
    let mut h: u32 = h.parse().ok()?;
    let m: u32 = if m.is_empty() { 0 } else { m.parse().ok()? };
    if let Some(pm) = pm {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if pm { 12 } else { 0 };
    }
    NaiveTime::from_hms_opt(h, m, 0)
}
/// Des jours qui se comptent depuis aujourd'hui.
const NEAR: [&str; 6] = [
    "aujourd'hui",
    "today",
    "demain",
    "tomorrow",
    "après-demain",
    "apres-demain",
];
fn day(w: &str, today: NaiveDate) -> Option<NaiveDate> {
    match w {
        "aujourd'hui" | "today" => return Some(today),
        "demain" | "tomorrow" => return Some(today + Duration::days(1)),
        "après-demain" | "apres-demain" => return Some(today + Duration::days(2)),
        _ => {}
    }
    const D: [&[&str]; 7] = [
        &["lun", "lundi", "mon", "monday"],
        &["mar", "mardi", "tue", "tuesday"],
        &["mer", "mercredi", "wed", "wednesday"],
        &["jeu", "jeudi", "thu", "thursday"],
        &["ven", "vendredi", "fri", "friday"],
        &["sam", "samedi", "sat", "saturday"],
        &["dim", "dimanche", "sun", "sunday"],
    ];
    if let Some(i) = D.iter().position(|d| d.contains(&w.trim_end_matches('.'))) {
        let delta = (i as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7);
        return Some(today + Duration::days(delta));
    }
    let mut p = w.split('/');
    let (d, m) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    if let Some(y) = p.next() {
        let y: i32 = y.parse().ok()?;
        return NaiveDate::from_ymd_opt(if y < 100 { 2000 + y } else { y }, m, d);
    }
    let x = NaiveDate::from_ymd_opt(today.year(), m, d)?;
    if x < today {
        NaiveDate::from_ymd_opt(today.year() + 1, m, d)
    } else {
        Some(x)
    }
}
/// Ce qu'une phrase dit d'un rendez-vous, avant de savoir sur quel jour il tombe.
pub struct Said {
    pub title: String,
    pub day: Option<NaiveDate>,
    weekly: bool, // un jour de la semaine : passé, c'est celui d'après
    from: Option<NaiveTime>,
    to: Option<NaiveTime>,
    lasts: Option<u64>,
    soon: Option<u64>,
}
fn event(q: &str, now: DateTime<Local>) -> Option<Intent> {
    said(q, now)?.place(now, now.date_naive(), false)
}
pub fn said(q: &str, now: DateTime<Local>) -> Option<Said> {
    let words: Vec<&str> = q.split_whitespace().collect();
    let low: Vec<String> = words
        .iter()
        .map(|w| w.to_lowercase().replace('’', "'"))
        .collect();
    let is = |i: usize, v: &[&str]| low.get(i).is_some_and(|w| v.contains(&w.as_str()));
    let was = |i: usize, v: &[&str]| i > 0 && is(i - 1, v);
    // Une durée, sur un mot ou plusieurs : « 2h », « 20 min », « 1 h 30 ». Et combien de mots elle prend.
    let long = |i: usize| {
        (1..=4).rev().filter(|n| i + n <= low.len()).find_map(|n| {
            let s = low[i..i + n].concat();
            let named = s.contains(|c: char| c.is_alphabetic());
            duration(&s).filter(|_| named).map(|d| (d, n))
        })
    };
    let hour = |w: &str| {
        if w == "midi" {
            NaiveTime::from_hms_opt(12, 0, 0)
        } else {
            time(w)
        }
    };
    // « Réviser 2h » dure deux heures, et « le repas de midi » n'est pas un rendez-vous.
    let begins = |i: usize, dated: bool| {
        let x = hour(&low[i])?;
        let range = is(i + 1, &["à", "a", "-", "–", "jusqu'à", "jusqu'a"])
            && low.get(i + 2).is_some_and(|w| hour(w).is_some());
        let sure = range || dated || was(i, &["à", "a", "at", "vers", "dès"]);
        let vague = if low[i] == "midi" {
            was(i, &["de", "du", "le", "avant", "après"])
        } else {
            low[i].contains('h') && x.hour() < 5
        };
        (sure || !vague).then_some(x)
    };
    // « mer », « sam » ou « jeu » sont aussi des mots : un jour abrégé tient à l'heure qui le suit, ou finit la phrase.
    let weekday = |i: usize| {
        let w = low[i].as_str();
        if w.len() > 3 || w.contains('/') {
            return true;
        }
        let name = i > 0 && words[i] == "Sam";
        let next = low.get(i + 1).is_none_or(|n| {
            n.starts_with(|c: char| c.is_ascii_digit())
                || ["à", "a", "de", "at", "midi", "prochain"].contains(&n.as_str())
        });
        next && !name && !was(i, &["la", "le", "en", "un", "ce"])
    };
    let mut o = Said {
        title: String::new(),
        day: None,
        weekly: false,
        from: None,
        to: None,
        lasts: None,
        soon: None,
    };
    let today = now.date_naive();
    let mut title: Vec<&str> = vec![];
    // Le petit mot qui amène une heure ou une date part avec elle ; ailleurs, il est au titre.
    let lead = |title: &mut Vec<&str>, i: usize, v: &[&str]| {
        if was(i, v) && title.last() == Some(&words[i - 1]) {
            title.pop();
        }
    };
    const AT: [&str; 4] = ["à", "a", "at", "vers"];
    let mut i = 0;
    let mut dated = false; // le mot d'avant était une date
    while i < words.len() {
        let l = low[i].as_str();
        let just = std::mem::take(&mut dated);
        // « 14h-16h », d'un seul tenant.
        let pair = l
            .split_once(['-', '–'])
            .and_then(|(a, b)| Some((hour(a)?, hour(b)?)));
        if let Some((a, b)) = pair.filter(|_| o.from.is_none()) {
            lead(&mut title, i, &["à", "a", "at", "vers", "de"]);
            (o.from, o.to) = (Some(a), Some(b))
        } else if o.from.is_none()
            && let Some(x) = begins(i, just)
        {
            if is(i + 1, &["à", "a", "-", "–"]) {
                lead(&mut title, i, &["de"])
            }
            lead(&mut title, i, &AT);
            o.from = Some(x)
        } else if o.from.is_some()
            && o.to.is_none()
            && is(i, &["à", "a", "-", "–", "jusqu'à", "jusqu'a"])
            && let Some(x) = low.get(i + 1).and_then(|w| hour(w))
        {
            o.to = Some(x);
            i += 1
        } else if o.lasts.is_none()
            && l == "pendant"
            && let Some((x, n)) = long(i + 1)
        {
            o.lasts = Some(x);
            i += n
        } else if o.soon.is_none()
            && l == "dans"
            && let Some((x, n)) = long(i + 1)
        {
            o.soon = Some(x);
            i += n
        } else if (o.day.is_none() || o.weekly)
            && let Some(m) = low
                .get(i + 1)
                .and_then(|w| crate::services::MONTHS.iter().position(|m| m == w))
            && let Ok(n) = l.trim_end_matches("er").parse::<u32>()
            && let Some(x) = day(&format!("{n}/{}", m + 1), today)
        {
            // « lundi 12 janvier » : la date dit tout.
            lead(&mut title, i, &["le"]);
            (o.day, o.weekly, dated) = (Some(x), false, true);
            i += 1
        } else if (o.day.is_none() || o.weekly && l.contains('/'))
            && let Some(x) = day(l, today).filter(|_| weekday(i))
        {
            lead(&mut title, i, &["le"]);
            o.weekly = !l.contains('/') && !NEAR.contains(&l);
            (o.day, dated) = (Some(x), true);
            i += is(i + 1, &["prochain", "prochaine"]) as usize
        } else {
            title.push(words[i])
        }
        i += 1
    }
    o.title = title.join(" ");
    (!title.is_empty()).then_some(o)
}
impl Said {
    /// Un jour peut-être, mais pas d'heure.
    pub fn timeless(&self) -> bool {
        self.from.is_none() && self.soon.is_none()
    }
    /// Le rendez-vous, sur le jour écrit, ou `free` sans jour écrit. `still` : il existe déjà, son jour ne glisse pas.
    pub fn place(self, now: DateTime<Local>, free: NaiveDate, still: bool) -> Option<Intent> {
        let title = self.title;
        let last = |at: DateTime<Local>| self.lasts.map(|s| at + Duration::seconds(s as i64));
        if let (Some(s), None, None) = (self.soon, self.from, self.day) {
            let at = now + Duration::seconds(s as i64);
            return Some(Intent::Event {
                title,
                at,
                end: last(at),
            });
        }
        let t = self.from?;
        let mut date = self.day.unwrap_or(free);
        // L'heure est passée aujourd'hui : demain, ou la semaine prochaine si l'on a nommé le jour.
        if date == now.date_naive() && date.and_time(t) <= now.naive_local() {
            if self.weekly {
                date += Duration::days(7)
            } else if self.day.is_none() && !still {
                date += Duration::days(1)
            }
        }
        let on = |d: NaiveDate, t| Local.from_local_datetime(&d.and_time(t)).earliest();
        let at = on(date, t)?;
        let end = match self.to {
            // Une fin avant le début : c'est le lendemain.
            Some(u) if u <= t => on(date + Duration::days(1), u),
            Some(u) => on(date, u),
            None => last(at),
        };
        Some(Intent::Event { title, at, end })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap()
    } // un jeudi
    fn val(s: &str) -> Option<String> {
        match parse(s, now()) {
            Some(Intent::Value(v)) => Some(v),
            _ => None,
        }
    }
    #[test]
    fn monnaies() {
        assert_eq!(money("50 € en USD"), Some((50.0, "EUR", "USD")));
        assert_eq!(money("$1 250,5 to eur"), Some((1250.5, "USD", "EUR")));
        assert_eq!(
            money("12,5€ en livres sterling"),
            Some((12.5, "EUR", "GBP"))
        );
        assert_eq!(money("dollar en euros"), Some((1.0, "USD", "EUR")));
        assert_eq!(money("50 USD"), Some((50.0, "USD", "EUR")));
        assert_eq!(money("$40"), Some((40.0, "USD", "EUR")));
        assert_eq!(money("12 €"), Some((12.0, "EUR", "USD")));
        for q in [
            "50 € en €",
            "10 km en miles",
            "50 € en route",
            "€ 5 5 $ en usd",
            "en usd",
            "40",
            "",
        ] {
            assert_eq!(money(q), None, "{q}")
        }
        assert_eq!(
            (cash(53.475, "USD"), cash(1069.5, "USD"), cash(50.0, "USD")),
            (
                "53,48 USD".into(),
                "1\u{202f}069,50 USD".into(),
                "50 USD".into()
            )
        );
    }
    #[test]
    fn signe_egal() {
        assert!(
            matches!(parse("= 245 * 19%", Local::now()), Some(Intent::Value(v)) if v == "46,55")
        );
        assert!(matches!(
            parse("timer 10m", Local::now()),
            Some(Intent::Timer {
                secs: 600,
                focus: false
            })
        ));
    }
    #[test]
    fn texte_enorme_sans_plantage() {
        for w in ["sin ", "(", "-", "2^", "abs(", "é"] {
            assert_eq!(calc(&w.repeat(100_000)), None)
        }
    }
    #[test]
    fn calculs() {
        for (q, r) in [
            ("18% de 240", "43,2"),
            ("18% of 240", "43,2"),
            ("240 + 10%", "264"),
            ("2+3*4", "14"),
            ("-2^2", "-4"),
            ("2^3^2", "512"),
            ("(1,5+1)*2", "5"),
            ("1000000/2", "500\u{202f}000"),
            ("5!", "120"),
            ("sqrt(16)+1", "5"),
            ("0,1+0,2", "0,3"),
        ] {
            assert_eq!(val(q).as_deref(), Some(r), "{q}");
        }
        for q in [
            "firefox",
            "2024",
            "1/0",
            "c++",
            "a-b",
            "(((",
            "rapport-2024",
        ] {
            assert_eq!(val(q), None, "{q}")
        }
        assert_eq!(calc(&"(".repeat(5000)), None);
    }
    #[test]
    fn conversions() {
        assert_eq!(val("10 km en miles").as_deref(), Some("6,2137 miles"));
        assert_eq!(val("72 f en c").as_deref(), Some("22,22 °C"));
        assert_eq!(val("5 kg en km"), None);
    }
    #[test]
    fn calcul_de_dates() {
        assert_eq!(
            val("dans 45 jours").as_deref(),
            Some("dimanche 7 février 2027")
        );
        assert_eq!(
            val("dans 1 mois").as_deref(),
            Some("dimanche 24 janvier 2027")
        );
        assert_eq!(
            val("il y a 2 semaines").as_deref(),
            Some("jeudi 10 décembre 2026")
        );
        assert_eq!(val("jours avant 31/12").as_deref(), Some("7 jours"));
        assert_eq!(val("jours depuis 23/12").as_deref(), Some("1 jour"));
        for q in ["dans 3", "dans la rue", "dans 99999999 ans", "jours avant"] {
            assert_eq!(val(q), None, "{q}")
        }
    }
    #[test]
    fn minuteurs() {
        let t = |s, f| Some(Intent::Timer { secs: s, focus: f });
        assert_eq!(parse("timer 10 min", now()), t(600, false));
        assert_eq!(parse("minuteur 1h30", now()), t(5400, false));
        assert_eq!(parse("focus 25", now()), t(1500, true));
        assert_eq!(parse("focus", now()), t(1500, true));
        assert_eq!(parse("timer 90s", now()), t(90, false));
        assert_eq!(parse("timer zzz", now()), None);
    }
    #[test]
    fn agenda() {
        let e = |q: &str| match parse(q, now()) {
            Some(Intent::Event { title, at, end }) => format!(
                "{title}|{}{}",
                at.format("%m-%d %H:%M"),
                end.map_or(String::new(), |e| e.format(">%H:%M").to_string())
            ),
            x => format!("{x:?}"),
        };
        assert_eq!(e("Gym Fri 7am"), "Gym|12-25 07:00");
        assert_eq!(e("Gym ven 7h"), "Gym|12-25 07:00");
        assert_eq!(e("Dentiste 12/01 à 14h30"), "Dentiste|01-12 14:30");
        assert_eq!(e("Appeler Léa 9h"), "Appeler Léa|12-25 09:00"); // déjà passé -> demain
        assert_eq!(e("Réunion jeudi 18:15"), "Réunion|12-24 18:15");
        assert_eq!(e("Réunion jeudi 9h"), "Réunion|12-31 09:00");
        assert_eq!(parse("rapport", now()), None);
        // La fin, comme on la dit.
        for q in [
            "Réunion demain 14h-16h",
            "Réunion demain de 14h à 16h",
            "Réunion demain 14h - 16h",
            "Réunion 14h jusqu'à 16h demain",
            "Réunion demain 14h pendant 2h",
            "Réunion demain à 14h pendant 1 h 60 min",
        ] {
            assert_eq!(e(q), "Réunion|12-25 14:00>16:00", "{q}")
        }
        assert_eq!(e("Fête demain 22h-2h"), "Fête|12-25 22:00>02:00");
        assert_eq!(e("Déjeuner midi"), "Déjeuner|12-24 12:00");
        assert_eq!(e("Galette le 12 janvier 16h"), "Galette|01-12 16:00");
        assert_eq!(e("Point lundi prochain 9h"), "Point|12-28 09:00");
        assert_eq!(e("Appeler Léa dans 20 min"), "Appeler Léa|12-24 10:20");
        assert_eq!(e("Partir dans 2 heures"), "Partir|12-24 12:00");
        // Des mots qui y ressemblent restent dans le titre.
        assert_eq!(e("Retour de Lyon à 18h"), "Retour de Lyon|12-24 18:00");
        assert_eq!(e("Vol 12 janvier 6h"), "Vol|01-12 06:00");
        assert_eq!(parse("Ranger les 3 cartons dans la cave", now()), None);
        // Les petits mots du titre y restent ; ceux qui amènent l'heure ou la date partent avec elle.
        assert_eq!(
            e("Rendre le livre à Paul demain à 14h"),
            "Rendre le livre à Paul|12-25 14:00"
        );
        assert_eq!(
            e("Paul a un examen vers 11h"),
            "Paul a un examen|12-24 11:00"
        );
        assert_eq!(
            e("Dentiste le 12/01 à 14h à Lyon"),
            "Dentiste à Lyon|01-12 14:00"
        );
        assert_eq!(e("Point mardi 12 janvier 9h"), "Point|01-12 09:00");
        assert_eq!(e("Aller à la mer demain 14h"), "Aller à la mer|12-25 14:00");
        assert_eq!(e("Appeler Sam demain 14h"), "Appeler Sam|12-25 14:00");
        assert_eq!(e("Taxi à 4h30"), "Taxi|12-25 04:30");
        assert_eq!(e("Taxi demain 4h"), "Taxi|12-25 04:00");
        // Une durée n'est pas une heure.
        for q in [
            "Préparer 1h de cours",
            "Réviser 2h",
            "Réviser 2h demain",
            "Préparer le repas de midi",
            "Appeler avant midi",
            "Aller dans le Midi",
        ] {
            assert_eq!(parse(q, now()), None, "{q}")
        }
    }
    #[test]
    fn taches() {
        assert_eq!(
            parse("todo Acheter du pain", now()),
            Some(Intent::Todo("Acheter du pain".into()))
        );
    }
}
