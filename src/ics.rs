//! Lecture du format iCal (RFC 5545) : ce qu'il faut pour afficher un agenda, répétitions comprises.
use crate::state::Event;
use chrono::{
    DateTime, Datelike, Days, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
    Weekday,
};
use chrono_tz::Tz;
use std::collections::{HashMap, HashSet};

pub struct Cal {
    pub name: String,
    pub events: Vec<Event>,
}
/// Garde-fou : un agenda raisonnable en a mille fois moins.
const MOST: usize = 5000;

/// Recolle les lignes pliées. Sur les octets : le pli peut tomber au milieu d'une lettre accentuée.
pub fn unfold(b: &[u8]) -> String {
    let mut o: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let n = if b[i..].starts_with(b"\r\n") {
            2
        } else if b[i] == b'\n' {
            1
        } else {
            0
        };
        if n > 0 && matches!(b.get(i + n), Some(b' ' | b'\t')) {
            i += n + 1;
            continue;
        }
        if n > 0 {
            o.push(b'\n');
            i += n
        } else {
            o.push(b[i]);
            i += 1
        }
    }
    String::from_utf8(o).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Nom, paramètres, valeur. Un paramètre entre guillemets peut contenir « : » et « ; ».
fn split(l: &str) -> Option<(&str, &str, &str)> {
    let mut quoted = false;
    let colon = l
        .char_indices()
        .find(|(_, c)| {
            if *c == '"' {
                quoted = !quoted
            }
            *c == ':' && !quoted
        })?
        .0;
    let (head, val) = (&l[..colon], &l[colon + 1..]);
    let (name, par) = head.split_once(';').unwrap_or((head, ""));
    Some((name, par, val))
}
fn param<'a>(p: &'a str, k: &str) -> Option<&'a str> {
    p.split(';')
        .find_map(|x| x.split_once('=').filter(|(n, _)| n.eq_ignore_ascii_case(k)))
        .map(|(_, v)| v.trim_matches('"'))
}
/// Un paramètre, entre guillemets si sa ponctuation couperait la ligne.
fn quoted(v: &str) -> String {
    if v.contains([':', ';', ',']) {
        format!("\"{v}\"")
    } else {
        v.into()
    }
}
fn clean(s: &str) -> String {
    let (mut o, mut it) = (String::new(), s.chars());
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n' | 'N') => o.push(' '),
                Some(c) => o.push(c),
                None => {}
            },
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o.trim().to_owned()
}

/// Fuseau d'une heure ; rien : celui de l'ordinateur.
type Zone = Option<Tz>;
#[derive(Clone, Copy, Debug, PartialEq)]
struct Time {
    at: NaiveDateTime,
    zone: Zone,
    date: bool,
}
fn local<T: TimeZone>(z: &T, n: NaiveDateTime) -> Option<DateTime<Utc>> {
    // Une heure sautée au passage à l'heure d'été : la suivante.
    z.from_local_datetime(&n)
        .earliest()
        .or_else(|| {
            z.from_local_datetime(&n.checked_add_signed(Duration::hours(1))?)
                .earliest()
        })
        .map(|d| d.with_timezone(&Utc))
}
impl Time {
    fn utc(&self) -> Option<DateTime<Utc>> {
        match self.zone {
            Some(z) => local(&z, self.at),
            None => local(&Local, self.at),
        }
    }
    fn with(self, at: NaiveDateTime) -> Time {
        Time { at, ..self }
    }
}
fn seen_from(u: DateTime<Utc>, z: Zone) -> NaiveDateTime {
    match z {
        Some(z) => u.with_timezone(&z).naive_local(),
        None => u.with_timezone(&Local).naive_local(),
    }
}

/// Outlook nomme les fuseaux à sa façon.
fn zone(n: &str) -> Zone {
    const WIN: [(&str, Tz); 34] = [
        ("Romance Standard Time", Tz::Europe__Paris),
        ("W. Europe Standard Time", Tz::Europe__Berlin),
        ("Central Europe Standard Time", Tz::Europe__Budapest),
        ("Central European Standard Time", Tz::Europe__Warsaw),
        ("GMT Standard Time", Tz::Europe__London),
        ("Greenwich Standard Time", Tz::Atlantic__Reykjavik),
        ("UTC", Tz::UTC),
        ("E. Europe Standard Time", Tz::Europe__Chisinau),
        ("FLE Standard Time", Tz::Europe__Kiev),
        ("GTB Standard Time", Tz::Europe__Bucharest),
        ("Turkey Standard Time", Tz::Europe__Istanbul),
        ("Russian Standard Time", Tz::Europe__Moscow),
        ("Israel Standard Time", Tz::Asia__Jerusalem),
        ("Morocco Standard Time", Tz::Africa__Casablanca),
        ("W. Central Africa Standard Time", Tz::Africa__Lagos),
        ("South Africa Standard Time", Tz::Africa__Johannesburg),
        ("Arabian Standard Time", Tz::Asia__Dubai),
        ("Arab Standard Time", Tz::Asia__Riyadh),
        ("India Standard Time", Tz::Asia__Kolkata),
        ("SE Asia Standard Time", Tz::Asia__Bangkok),
        ("China Standard Time", Tz::Asia__Shanghai),
        ("Singapore Standard Time", Tz::Asia__Singapore),
        ("Tokyo Standard Time", Tz::Asia__Tokyo),
        ("Korea Standard Time", Tz::Asia__Seoul),
        ("AUS Eastern Standard Time", Tz::Australia__Sydney),
        ("New Zealand Standard Time", Tz::Pacific__Auckland),
        ("Eastern Standard Time", Tz::America__New_York),
        ("Central Standard Time", Tz::America__Chicago),
        ("Mountain Standard Time", Tz::America__Denver),
        ("US Mountain Standard Time", Tz::America__Phoenix),
        ("Pacific Standard Time", Tz::America__Los_Angeles),
        ("Atlantic Standard Time", Tz::America__Halifax),
        ("E. South America Standard Time", Tz::America__Sao_Paulo),
        ("SA Eastern Standard Time", Tz::America__Cayenne),
    ];
    // Certains agendas préfixent le nom : « /exemple.org/Europe/Paris ».
    let tail = |k: usize| {
        let v: Vec<&str> = n.rsplitn(k + 1, '/').take(k).collect();
        v.into_iter().rev().collect::<Vec<_>>().join("/")
    };
    n.parse()
        .ok()
        .or_else(|| WIN.iter().find(|w| w.0 == n).map(|w| w.1))
        .or_else(|| tail(2).parse().ok())
        .or_else(|| tail(3).parse().ok())
}
fn time(par: &str, v: &str) -> Option<Time> {
    let v = v.trim();
    let day = NaiveDate::parse_from_str(v.get(..8)?, "%Y%m%d")
        .ok()
        .filter(|d| (1..=9000).contains(&d.year()))?;
    if v.len() == 8 {
        return Some(Time {
            at: day.and_time(NaiveTime::MIN),
            zone: None,
            date: true,
        });
    }
    let h = v.get(8..)?.strip_prefix('T')?;
    let n = |a: usize| h.get(a..a + 2).and_then(|x| x.parse::<u32>().ok());
    let at = day.and_hms_opt(n(0)?, n(2)?, n(4).unwrap_or(0).min(59))?;
    Some(Time {
        at,
        zone: if h.ends_with('Z') {
            Some(Tz::UTC)
        } else {
            param(par, "TZID").and_then(zone)
        },
        date: false,
    })
}
/// « P1DT2H30M », « P2W ».
fn span(v: &str) -> Option<Duration> {
    let (mut s, mut n, mut hours) = (0i64, 0i64, false);
    for c in v.trim().trim_start_matches('+').strip_prefix('P')?.chars() {
        match c {
            '0'..='9' => {
                n = n
                    .checked_mul(10)?
                    .checked_add(c as i64 - 48)
                    .filter(|n| *n < 100_000_000)?;
                continue;
            }
            'T' => hours = true,
            'W' => s += n * 604_800,
            'D' => s += n * 86_400,
            'H' => s += n * 3600,
            'M' if hours => s += n * 60,
            'S' => s += n,
            _ => return None,
        }
        if s > 1 << 40 {
            return None;
        }
        n = 0;
    }
    // Au-delà d'un siècle, ce n'est plus une durée : l'ajouter à une date ferait tomber la barre.
    (s <= 36_525 * 86_400).then(|| Duration::seconds(s))
}

// ---------- répétitions ----------
#[derive(Default)]
struct Rule {
    freq: u8,
    step: u32,
    count: Option<u32>,
    until: Option<Time>,
    month: Vec<i32>,
    mday: Vec<i32>,
    day: Vec<(i32, Weekday)>,
    pos: Vec<i32>,
    wkst: Option<Weekday>,
}
fn weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}
impl Rule {
    /// Rien pour ce qu'on ne sait pas répéter : le premier rendez-vous s'affiche quand même.
    fn parse(v: &str) -> Option<Rule> {
        let mut r = Rule {
            step: 1,
            ..Default::default()
        };
        let nums = |v: &str| {
            v.split(',')
                .map(|x| {
                    x.trim()
                        .parse::<i32>()
                        .ok()
                        .filter(|n| n.abs() <= 366 && *n != 0)
                })
                .collect::<Option<Vec<_>>>()
        };
        for (k, v) in v.trim().split(';').filter_map(|x| x.split_once('=')) {
            match k {
                "FREQ" => {
                    r.freq = match v {
                        "DAILY" => 1,
                        "WEEKLY" => 2,
                        "MONTHLY" => 3,
                        "YEARLY" => 4,
                        _ => return None,
                    }
                }
                "INTERVAL" => r.step = v.parse().ok().filter(|n| (1..=10_000).contains(n))?,
                "COUNT" => r.count = Some(v.parse().ok()?),
                "UNTIL" => r.until = Some(time("", v)?),
                "BYMONTH" => r.month = nums(v)?,
                "BYMONTHDAY" => r.mday = nums(v)?,
                "BYSETPOS" => r.pos = nums(v)?,
                "WKST" => r.wkst = weekday(v),
                "BYDAY" => {
                    r.day = v
                        .split(',')
                        .map(|x| {
                            let x = x.trim();
                            let i = x.len().checked_sub(2)?;
                            let n = x.get(..i)?;
                            Some((
                                if n.is_empty() {
                                    0
                                } else {
                                    n.parse().ok().filter(|n| (-53..=53).contains(n))?
                                },
                                weekday(x.get(i..)?)?,
                            ))
                        })
                        .collect::<Option<_>>()?
                }
                "BYYEARDAY" | "BYWEEKNO" => return None,
                _ => {}
            }
        }
        (r.freq > 0).then_some(r)
    }
    /// Jours de `a` à `b` exclu qui conviennent ; « 2e mardi » se compte dans cet intervalle.
    fn days(&self, a: NaiveDate, b: NaiveDate, out: &mut Vec<NaiveDate>) {
        for d in a.iter_days().take_while(|d| *d < b) {
            let len = i32::try_from(crate::shell::month_days(d.year(), d.month()).1).unwrap_or(31);
            let md = d.day() as i32;
            if !self.mday.is_empty() && !self.mday.iter().any(|n| *n == md || len + 1 + *n == md) {
                continue;
            }
            let (i, j) = ((d - a).num_days() as i32 / 7 + 1, (b - d).num_days() as i32);
            if !self.day.is_empty()
                && !self
                    .day
                    .iter()
                    .any(|(n, w)| *w == d.weekday() && (*n == 0 || *n == i || -*n == (j + 6) / 7))
            {
                continue;
            }
            out.push(d);
        }
    }
    /// Dates de la série jusqu'à `to` ; celles d'avant `from` peuvent manquer si rien n'oblige à les compter.
    fn dates(
        &self,
        start: NaiveDateTime,
        from: NaiveDate,
        to: NaiveDate,
        until: Option<NaiveDateTime>,
    ) -> Vec<NaiveDateTime> {
        let (d0, step) = (start.date(), self.step as i64);
        let first = |y: i32, m0: i32| {
            NaiveDate::from_ymd_opt(y + m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1, 1)
        };
        let week =
            d0 - Duration::days(d0.weekday().days_since(self.wkst.unwrap_or(Weekday::Mon)) as i64);
        let skip = if self.count.is_some() {
            0
        } else {
            ((from - d0).num_days() / (step * [1, 7, 31, 366][self.freq as usize - 1]) - 1).max(0)
        };
        let (mut out, mut n, mut set) = (vec![], 0, vec![]);
        for k in skip..skip + 50_000 {
            set.clear();
            let k = k * step;
            let begin = match self.freq {
                1 => d0.checked_add_signed(Duration::days(k)),
                2 => week.checked_add_signed(Duration::days(7 * k)),
                3 => first(d0.year(), d0.month0() as i32 + k as i32),
                _ => first(d0.year() + k as i32, 0),
            };
            let Some(a) = begin.filter(|a| *a <= to) else {
                break;
            };
            let month_ok =
                |d: &NaiveDate| self.month.is_empty() || self.month.contains(&(d.month() as i32));
            match self.freq {
                1 => self.days(a, a + Days::new(1), &mut set),
                2 => set.extend((0..7).map(|i| a + Days::new(i)).filter(|d| {
                    if self.day.is_empty() {
                        d.weekday() == d0.weekday()
                    } else {
                        self.day.iter().any(|x| x.1 == d.weekday())
                    }
                })),
                3 | 4 => {
                    let plain = self.day.is_empty() && self.mday.is_empty();
                    // Sans mois précisé, « 20e lundi » se compte dans l'année.
                    if self.freq == 4
                        && self.month.is_empty()
                        && !self.day.is_empty()
                        && self.mday.is_empty()
                    {
                        if let Some(b) = first(a.year() + 1, 0) {
                            self.days(a, b, &mut set)
                        }
                    } else {
                        for m in 0..if self.freq == 3 { 1 } else { 12 } {
                            let (Some(a), Some(b)) = (
                                first(a.year(), a.month0() as i32 + m),
                                first(a.year(), a.month0() as i32 + m + 1),
                            ) else {
                                continue;
                            };
                            if !month_ok(&a)
                                || (self.freq == 4
                                    && plain
                                    && self.month.is_empty()
                                    && a.month() != d0.month())
                            {
                                continue;
                            }
                            // Pas de 31 février : ce mois-là est sauté.
                            if plain {
                                set.extend(a.with_day(d0.day()))
                            } else {
                                self.days(a, b, &mut set)
                            }
                        }
                    }
                }
                _ => {}
            }
            set.retain(month_ok);
            if !self.pos.is_empty() {
                let len = set.len() as i32;
                let mut i = 0;
                set.retain(|_| {
                    i += 1;
                    self.pos.iter().any(|p| *p == i || len + 1 + *p == i)
                });
            }
            for d in &set {
                let at = d.and_time(start.time());
                if at < start {
                    continue;
                }
                if until.is_some_and(|u| at > u) || self.count.is_some_and(|c| n >= c) || *d > to {
                    return out;
                }
                n += 1;
                if *d >= from {
                    out.push(at)
                }
            }
        }
        out
    }
}

// ---------- agenda ----------
#[derive(Default)]
struct Raw {
    uid: String,
    title: String,
    start: Option<Time>,
    end: Option<Time>,
    span: Option<Duration>,
    rules: Vec<String>,
    more: Vec<Time>,
    less: Vec<Time>,
    instead: Option<Time>,
    off: bool,
    declined: Vec<String>,
    guests: bool,
    conf: Option<String>,
    url: Option<String>,
    place: Option<String>,
    desc: Option<String>,
}

fn sub_of(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|p| p.ends_with('.') && p.len() > 1)
}
/// Outlook et Microsoft 365 enveloppent le vrai lien : on le retrouve avant de juger l'adresse.
fn unwrap_outlook(tok: &str) -> Option<String> {
    let rest = tok.get(8..).filter(|_| {
        tok.get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    })?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    if host != "safelinks.protection.outlook.com"
        && !host.ends_with(".safelinks.protection.outlook.com")
    {
        return None;
    }
    let query = tok.split_once('?')?.1.split('#').next().unwrap_or("");
    for pair in query.split('&') {
        let pair = pair.strip_prefix("amp;").unwrap_or(pair);
        let Some(raw) = pair
            .strip_prefix("url=")
            .or_else(|| pair.strip_prefix("URL="))
        else {
            continue;
        };
        let decoded = percent_decode(raw)?;
        if decoded
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        {
            return Some(decoded);
        }
    }
    None
}
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}
fn valid_visio(tok: &str) -> Option<String> {
    let owned = unwrap_outlook(tok);
    let tok = owned.as_deref().unwrap_or(tok);
    let tok = tok.trim_end_matches(['.', ':', '!', '?']);
    let rest = tok.get(8..).filter(|_| {
        tok.get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    })?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let auth = &rest[..end];
    if auth.is_empty() || auth.contains(['@', '\\']) {
        return None;
    }
    let host = match auth.split_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return None,
        None => auth,
    };
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return None;
    }
    let h = host.to_ascii_lowercase();
    let ok = h == "meet.google.com"
        || h == "meet.jit.si"
        || sub_of(&h, "zoom.us")
        || sub_of(&h, "teams.microsoft.com")
        || sub_of(&h, "teams.live.com");
    let has_path = rest
        .get(end..)
        .is_some_and(|p| p.starts_with('/') && p.len() > 1);
    (ok && has_path).then(|| format!("https://{rest}"))
}
/// Premier lien https de visio reconnu dans un champ ICS (après déséchappement).
fn visio_url(raw: &str) -> Option<String> {
    let (mut s, mut it) = (String::with_capacity(raw.len()), raw.chars());
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n' | 'N') => s.push(' '),
                Some(c @ ('\\' | ',' | ';')) => s.push(c),
                Some(c) => {
                    s.push('\\');
                    s.push(c);
                }
                None => s.push('\\'),
            },
            c if c.is_control() => s.push(' '),
            c => s.push(c),
        }
    }
    s.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '<' | '>' | '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';'
            )
    })
    .find_map(valid_visio)
}

/// Rendez-vous entre deux jours, triés, à l'heure de l'ordinateur.
pub fn read(text: &str, from: NaiveDate, to: NaiveDate) -> Cal {
    read_as(text, from, to, None)
}
/// Le même, quand on connaît l'adresse de la personne : les invitations qu'elle a refusées n'apparaissent pas.
pub fn read_as(text: &str, from: NaiveDate, to: NaiveDate, me: Option<&str>) -> Cal {
    let unfolded;
    let text = if text.contains("\n ") || text.contains("\n\t") {
        unfolded = unfold(text.as_bytes());
        unfolded.as_str()
    } else {
        text
    };
    let (mut name, mut raws, mut cur, mut depth) = (String::new(), vec![], None::<Raw>, 0);
    for l in text.lines() {
        let Some((k, par, v)) = split(l) else {
            continue;
        };
        let k = k.to_ascii_uppercase();
        match (&mut cur, k.as_str()) {
            (None, "BEGIN") if v.trim() == "VEVENT" => (cur, depth) = (Some(Raw::default()), 0),
            (None, "X-WR-CALNAME") => name = clean(v),
            (None, _) => {}
            // Une alarme a ses propres champs : à ne pas confondre avec ceux du rendez-vous.
            (_, "BEGIN") => depth += 1,
            (_, "END") if depth > 0 => depth -= 1,
            (c, "END") => raws.extend(c.take()),
            _ if depth > 0 => {}
            (Some(r), k) => {
                let list = || v.split(',').filter_map(|x| time(par, x.split('/').next()?));
                match k {
                    "UID" => r.uid = v.trim().into(),
                    "SUMMARY" => r.title = clean(v),
                    "DTSTART" => r.start = time(par, v),
                    "DTEND" => r.end = time(par, v),
                    "DURATION" => r.span = span(v),
                    "RRULE" => r.rules.push(v.into()),
                    "RDATE" => r.more.extend(list()),
                    "EXDATE" => r.less.extend(list()),
                    "RECURRENCE-ID" => r.instead = time(par, v),
                    "STATUS" => r.off = v.trim() == "CANCELLED",
                    "ATTENDEE" => {
                        r.guests = true;
                        if param(par, "PARTSTAT") == Some("DECLINED") {
                            r.declined.push(v.trim().to_ascii_lowercase())
                        }
                    }
                    "X-GOOGLE-CONFERENCE" if r.conf.is_none() => r.conf = visio_url(v),
                    "URL" if r.url.is_none() => r.url = visio_url(v),
                    "LOCATION" if r.place.is_none() => r.place = visio_url(v),
                    "DESCRIPTION" if r.desc.is_none() => r.desc = visio_url(v),
                    _ => {}
                }
            }
        }
    }
    // Une occurrence déplacée ou annulée remplace celle de la série.
    let mut moved: HashMap<&str, HashSet<DateTime<Utc>>> = HashMap::new();
    for r in &raws {
        if let Some(u) = r.instead.and_then(|t| t.utc()) {
            moved.entry(&r.uid).or_default().insert(u);
        }
    }
    // L'agenda principal de Google porte l'adresse de son propriétaire : elle dit quelles invitations il a refusées.
    let me = format!("mailto:{}", me.unwrap_or(&name).to_ascii_lowercase());
    let mut events = vec![];
    for r in &raws {
        let Some(start) = r.start.filter(|_| !r.off && !r.declined.contains(&me)) else {
            continue;
        };
        let long = r
            .span
            .or_else(|| {
                Some(if start.date {
                    r.end?.at - start.at
                } else {
                    r.end?.utc()? - start.utc()?
                })
            })
            .unwrap_or(if start.date {
                Duration::days(1)
            } else {
                Duration::zero()
            })
            .max(Duration::zero());
        // Commencé avant la période, il peut encore durer.
        let early = from
            .checked_sub_signed(long.min(Duration::days(400)))
            .unwrap_or(from)
            - Duration::days(1);
        let mut at: Vec<Time> = vec![];
        let rules: Vec<Rule> = if r.instead.is_some() {
            vec![]
        } else {
            r.rules.iter().filter_map(|x| Rule::parse(x)).collect()
        };
        if rules.is_empty() {
            at.push(start)
        }
        for q in rules {
            let until = match q.until {
                Some(u) if u.date => Some(u.at + Duration::seconds(86_399)),
                Some(u) if u.zone.is_some() && !start.date => {
                    u.utc().map(|u| seen_from(u, start.zone))
                }
                u => u.map(|u| u.at),
            };
            at.extend(
                q.dates(start.at, early, to, until)
                    .into_iter()
                    .map(|d| start.with(d)),
            );
        }
        at.extend(r.more.iter().copied());
        let less: HashSet<_> = r.less.iter().filter_map(Time::utc).collect();
        let gone = moved.get(r.uid.as_str()).filter(|_| r.instead.is_none());
        let mut seen = HashSet::new();
        for t in at {
            if t.at.date() < early || t.at.date() > to {
                continue;
            }
            let Some(u) = t.utc() else { continue };
            if !seen.insert(u)
                || less.contains(&u)
                || gone.is_some_and(|g| g.contains(&u))
                || (!start.date && r.less.iter().any(|x| x.date && x.at.date() == t.at.date()))
            {
                continue;
            }
            // Une journée entière se compte en jours, même quand l'heure change.
            let end = if start.date {
                t.at.checked_add_signed(long).and_then(|e| t.with(e).utc())
            } else {
                u.checked_add_signed(long)
            };
            let (at, end) = (
                u.with_timezone(&Local),
                end.map(|e| e.with_timezone(&Local))
                    .filter(|_| long > Duration::zero()),
            );
            if end.unwrap_or(at).date_naive() < from {
                continue;
            }
            events.push(Event {
                title: if r.title.is_empty() {
                    "(Sans titre)".into()
                } else {
                    r.title.clone()
                },
                at,
                end,
                all_day: start.date,
                series: r.instead.is_some() || !r.rules.is_empty() || !r.more.is_empty(),
                guests: r.guests,
                join: r
                    .conf
                    .clone()
                    .or_else(|| r.url.clone())
                    .or_else(|| r.place.clone())
                    .or_else(|| r.desc.clone()),
                ..Default::default()
            });
        }
        if events.len() > MOST * 4 {
            break;
        }
    }
    events.sort_by_key(|e| e.at);
    // Trop de monde : les plus proches d'abord, le passé s'en va en premier.
    if events.len() > MOST {
        let past = events
            .partition_point(|e| e.at < Local::now())
            .min(events.len() - MOST);
        events.drain(..past);
        events.truncate(MOST)
    }
    Cal { name, events }
}

// ---------- écriture ----------
const STAMP: &str = "%Y%m%dT%H%M%SZ";
/// Une ligne ne dépasse pas 75 octets ; la suite commence par une espace.
fn fold(l: &str, o: &mut String) {
    let mut n = 0;
    for c in l.chars() {
        if n + c.len_utf8() > 74 {
            o.push_str("\r\n ");
            n = 1
        }
        o.push(c);
        n += c.len_utf8()
    }
    o.push_str("\r\n")
}
/// Un nouveau rendez-vous, prêt à partir.
pub fn write(uid: &str, title: &str, at: DateTime<Local>, end: DateTime<Local>) -> String {
    let name = escaped(title);
    let u = |d: DateTime<Local>| d.with_timezone(&Utc).format(STAMP);
    let mut o = String::new();
    for l in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//Lucarne//Lucarne//FR",
        "BEGIN:VEVENT",
        &format!("UID:{uid}"),
        &format!("DTSTAMP:{}", Utc::now().format(STAMP)),
        &format!("DTSTART:{}", u(at)),
        &format!("DTEND:{}", u(end)),
        &format!("SUMMARY:{name}"),
        "END:VEVENT",
        "END:VCALENDAR",
    ] {
        fold(l, &mut o)
    }
    o
}
/// Un texte tel qu'un agenda l'écrit.
fn escaped(title: &str) -> String {
    let mut name = String::new();
    for c in title.trim().chars() {
        match c {
            '\\' | ';' | ',' => name.extend(['\\', c]),
            '\n' => name.push_str("\\n"),
            c if c.is_control() => {}
            c => name.push(c),
        }
    }
    name
}
/// Une ligne, le numéro du rendez-vous où elle est, et sa profondeur dedans.
type Row<'a> = (usize, i32, &'a str);
/// Toutes les lignes, et combien de rendez-vous elles portent.
fn rows(text: &str) -> (Vec<Row<'_>>, usize) {
    let (mut rows, mut n, mut inside, mut depth) = (vec![], 0usize, false, 0);
    for l in text.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
        let u = l.to_ascii_uppercase();
        if !inside && u == "BEGIN:VEVENT" {
            (inside, depth) = (true, 0);
            n += 1;
            rows.push((n, 0, l));
            continue;
        }
        if inside && u.starts_with("BEGIN:") {
            depth += 1
        }
        rows.push((if inside { n } else { 0 }, depth, l));
        if inside && u.starts_with("END:") {
            if depth == 0 {
                inside = false
            } else {
                depth -= 1
            }
        }
    }
    (rows, n)
}
/// Du début à la fin. Une journée entière finit au matin du lendemain.
#[derive(Clone, Copy)]
pub struct When {
    pub from: DateTime<Local>,
    pub to: DateTime<Local>,
    pub all_day: bool,
}
/// Le même rendez-vous, avec un autre nom, et d'autres heures si `when` en donne. Le reste (lieu, rappels, invités) ne bouge pas.
/// Une erreur pour ce qui se répète : en changer une partie se fait sur le site.
pub fn rewrite(text: &str, title: &str, when: Option<When>) -> Result<String, ()> {
    let (rows, n) = rows(text);
    let has = |k: &str| {
        rows.iter()
            .filter(|r| r.0 == 1 && r.1 == 0)
            .filter_map(|r| split(r.2))
            .find(|x| x.0.eq_ignore_ascii_case(k))
    };
    if n != 1
        || ["RRULE", "RDATE", "RECURRENCE-ID"]
            .iter()
            .any(|k| has(k).is_some())
    {
        return Err(());
    }
    let (_, par, v) = has("DTSTART").ok_or(())?;
    let start = time(par, v).ok_or(())?;
    // Le fuseau d'origine reste, quand on le connaît.
    let name = param(par, "TZID").filter(|_| start.zone.is_some());
    let whole = when.is_some_and(|w| w.all_day);
    let stamp = |k: &str, d: DateTime<Local>| match (name, start.zone) {
        _ if whole => format!("{k};VALUE=DATE:{}", d.format("%Y%m%d")),
        (Some(z), Some(tz)) => format!(
            "{k};TZID={}:{}",
            quoted(z),
            d.with_timezone(&tz).format("%Y%m%dT%H%M%S")
        ),
        _ => format!("{k}:{}", d.with_timezone(&Utc).format(STAMP)),
    };
    let turn: u32 = has("SEQUENCE")
        .and_then(|x| x.2.trim().parse().ok())
        .unwrap_or(0);
    let now = Utc::now().format(STAMP);
    let mut new = vec![
        format!("SUMMARY:{}", escaped(title)),
        format!("DTSTAMP:{now}"),
        format!("LAST-MODIFIED:{now}"),
        format!("SEQUENCE:{}", turn.saturating_add(1)),
    ];
    if let Some(w) = when {
        new.extend([stamp("DTSTART", w.from), stamp("DTEND", w.to)])
    }
    let mut old = vec!["SUMMARY", "DTSTAMP", "LAST-MODIFIED", "SEQUENCE"];
    if when.is_some() {
        old.extend(["DTSTART", "DTEND", "DURATION"])
    }
    let mut o = String::new();
    for (i, d, l) in rows {
        let mine = (i, d) == (1, 0);
        if mine && split(l).is_some_and(|x| old.iter().any(|k| x.0.eq_ignore_ascii_case(k))) {
            continue;
        }
        if mine && l.eq_ignore_ascii_case("END:VEVENT") {
            new.iter().for_each(|x| fold(x, &mut o))
        }
        fold(l, &mut o)
    }
    Ok(o)
}
/// La même série, sans la fois qui commence à `at`. Rien : il n'en reste plus une seule, tout le fichier peut partir.
/// Une erreur si cette fois n'y est pas : mieux vaut ne toucher à rien.
pub fn without(text: &str, at: DateTime<Local>) -> Result<Option<String>, ()> {
    let at = at.with_timezone(&Utc);
    let (rows, n) = rows(text);
    let field = |i: usize, k: &str| {
        rows.iter()
            .filter(|r| r.0 == i && r.1 == 0)
            .find_map(|r| split(r.2).filter(|x| x.0.eq_ignore_ascii_case(k)))
    };
    let when = |i: usize, k: &str| field(i, k).and_then(|(_, p, v)| time(p, v));
    // Déplacée, cette fois porte la date qu'elle avait dans la série.
    let moved = (1..=n).find(|i| {
        field(*i, "RECURRENCE-ID").is_some()
            && field(*i, "STATUS").is_none_or(|x| !x.2.trim().eq_ignore_ascii_case("CANCELLED"))
            && when(*i, "DTSTART").and_then(|t| t.utc()) == Some(at)
    });
    // « Celui-ci et les suivants » : le retirer emporterait toutes les fois d'après.
    if moved.is_some_and(|i| {
        field(i, "RRULE").is_some()
            || field(i, "RDATE").is_some()
            || field(i, "RECURRENCE-ID").is_some_and(|x| param(x.1, "RANGE").is_some())
    }) {
        return Err(());
    }
    let slot = match moved {
        Some(i) => when(i, "RECURRENCE-ID").and_then(|t| t.utc()).ok_or(())?,
        None => at,
    };
    let main = (1..=n).find(|i| field(*i, "RECURRENCE-ID").is_none());
    let mut skip = None;
    if let Some(m) = main {
        let (_, par, _) = field(m, "DTSTART").ok_or(())?;
        let start = when(m, "DTSTART").ok_or(())?;
        let seen = seen_from(slot, start.zone);
        // L'écriture suit celle du début : même fuseau, ou même journée entière.
        skip = Some((
            m,
            if start.date {
                format!("EXDATE;VALUE=DATE:{}", seen.format("%Y%m%d"))
            } else if start.zone == Some(Tz::UTC) {
                format!("EXDATE:{}Z", seen.format("%Y%m%dT%H%M%S"))
            } else if let Some(z) = param(par, "TZID") {
                // Un fuseau qu'on ne connaît pas : l'heure écrite serait fausse.
                if start.zone.is_none() {
                    return Err(());
                }
                format!("EXDATE;TZID={}:{}", quoted(z), seen.format("%Y%m%dT%H%M%S"))
            } else {
                format!("EXDATE:{}", seen.format("%Y%m%dT%H%M%S"))
            },
        ))
    } else if moved.is_none() {
        return Err(());
    }
    if main.is_none() && n < 2 {
        return Ok(None);
    }
    let mut o = String::new();
    for (i, d, l) in &rows {
        if moved.is_some() && Some(*i) == moved {
            continue;
        }
        if let Some((m, x)) = &skip
            && (i, *d) == (m, 0)
            && l.eq_ignore_ascii_case("END:VEVENT")
        {
            fold(x, &mut o)
        }
        fold(l, &mut o)
    }
    Ok(Some(o))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, j: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, j).unwrap()
    }
    /// Rendez-vous de 2026, en heure universelle : l'essai donne le même résultat partout.
    fn utc(body: &str) -> Vec<String> {
        let t = format!(
            "BEGIN:VCALENDAR\r\nX-WR-CALNAME:moi@exemple.fr\r\n{}END:VCALENDAR\r\n",
            body.trim_start().replace('\n', "\r\n")
        );
        read(&unfold(t.as_bytes()), d(2026, 1, 1), d(2026, 12, 31))
            .events
            .iter()
            .map(|e| {
                format!(
                    "{} {}",
                    e.at.with_timezone(&Utc).format("%m-%d %H:%M"),
                    e.title
                )
            })
            .collect()
    }
    fn rule(start: &str, rule: &str) -> Vec<String> {
        let start: NaiveDateTime = NaiveDateTime::parse_from_str(start, "%Y%m%dT%H%M%S").unwrap();
        Rule::parse(rule)
            .unwrap()
            .dates(start, d(2026, 1, 1), d(2027, 12, 31), None)
            .iter()
            .take(5)
            .map(|x| x.format("%y%m%d").to_string())
            .collect()
    }
    #[test]
    fn heure_d_ete_et_exceptions() {
        // 9 h à Paris : 8 h universelles l'hiver, 7 h l'été. Le 30 mars est supprimé, le 6 avril déplacé.
        let v = utc(
            "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=Europe/Paris:20260316T090000\nDTEND;TZID=Europe/Paris:20260316T100000\nRRULE:FREQ=WEEKLY;UNTIL=20260413T070000Z\nEXDATE;TZID=Europe/Paris:20260330T090000\nSUMMARY:Point\\, équi\n pe\nBEGIN:VALARM\nSUMMARY:Non\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID;TZID=Europe/Paris:20260406T090000\nDTSTART;TZID=Europe/Paris:20260407T140000\nSUMMARY:Déplacé\nEND:VEVENT\n",
        );
        assert_eq!(
            v,
            [
                "03-16 08:00 Point, équipe",
                "03-23 08:00 Point, équipe",
                "04-07 12:00 Déplacé",
                "04-13 07:00 Point, équipe"
            ]
        );
    }
    /// Un agenda vient d'internet : des nombres absurdes ne font pas tomber la barre.
    #[test]
    fn valeurs_absurdes() {
        assert_eq!(span(&format!("P{}", "99999999W".repeat(200))), None);
        assert_eq!(span("P1DT2H30M"), Some(Duration::minutes(1590)));
        assert!(Rule::parse("FREQ=MONTHLY;BYDAY=-2147483648MO").is_none());
        assert!(Rule::parse("FREQ=MONTHLY;BYDAY=-1MO").is_some());
    }
    /// Changer l'heure ou le nom garde tout le reste, et le fuseau d'origine.
    #[test]
    fn modifier() {
        let one = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSEQUENCE:2\r\nDTSTART;TZID=Europe/Paris:20260601T100000\r\nDURATION:PT1H\r\nSUMMARY:Point\r\nLOCATION:Lyon\r\nBEGIN:VALARM\r\nTRIGGER:-PT10M\r\nSUMMARY:Rappel\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let at = |h| {
            Utc.with_ymd_and_hms(2026, 6, 2, h, 0, 0)
                .unwrap()
                .with_timezone(&Local)
        };
        let t = rewrite(
            one,
            "Point, équipe",
            Some(When {
                from: at(12),
                to: at(14),
                all_day: false,
            }),
        )
        .unwrap();
        for x in [
            "DTSTART;TZID=Europe/Paris:20260602T140000",
            "DTEND;TZID=Europe/Paris:20260602T160000",
            "SUMMARY:Point\\, équipe",
            "SUMMARY:Rappel",
            "LOCATION:Lyon",
            "SEQUENCE:3",
        ] {
            assert!(t.contains(x), "{x} dans {t}")
        }
        assert!(!t.contains("DURATION") && t.matches("DTSTART").count() == 1);
        // Une journée entière s'écrit sans heure ni fuseau, et le redevient.
        let day = |d| Local.with_ymd_and_hms(2026, 6, d, 0, 0, 0).unwrap();
        let whole = When {
            from: day(4),
            to: day(6),
            all_day: true,
        };
        let t = rewrite(one, "Pont", Some(whole)).unwrap();
        assert!(
            t.contains("DTSTART;VALUE=DATE:20260604") && t.contains("DTEND;VALUE=DATE:20260606")
        );
        let odd = one.replace("TZID=Europe/Paris", "TZID=\"/x:1/Europe/Paris\"");
        let t = rewrite(
            &odd,
            "Point",
            Some(When {
                from: at(12),
                to: at(14),
                all_day: false,
            }),
        )
        .unwrap();
        assert!(!t.contains("TZID=/x:1"), "{t}");
        // Seulement le nom : les heures ne bougent pas d'un signe.
        let t = rewrite(one, "Autre", None).unwrap();
        assert!(
            t.contains("DTSTART;TZID=Europe/Paris:20260601T100000") && t.contains("DURATION:PT1H")
        );
        assert!(rewrite(&one.replace("SEQUENCE:2", "RRULE:FREQ=DAILY"), "x", None).is_err());
    }
    /// Quand on n'est pas sûr de n'enlever qu'une fois, on ne touche à rien.
    #[test]
    fn retrait_risque() {
        let at = |h| {
            Utc.with_ymd_and_hms(2026, 6, 2, h, 0, 0)
                .unwrap()
                .with_timezone(&Local)
        };
        let cal = |zone: &str, more: &str| {
            format!(
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART{zone}\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n{more}END:VCALENDAR\r\n"
            )
        };
        let next = "BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;RANGE=THISANDFUTURE:20260602T080000Z\r\nDTSTART:20260602T100000Z\r\nEND:VEVENT\r\n";
        assert!(without(&cal(":20260601T080000Z", next), at(10)).is_err());
        assert!(without(&cal(";TZID=Chez moi:20260601T080000", ""), at(8)).is_err());
        let ok = without(&cal(":20260601T080000Z", ""), at(8))
            .unwrap()
            .unwrap();
        assert!(ok.contains("EXDATE:20260602T080000Z"));
    }
    #[test]
    fn annules_et_refuses() {
        let v = utc(
            "BEGIN:VEVENT\nUID:a\nDTSTART:20260501T080000Z\nSTATUS:CANCELLED\nSUMMARY:Annulé\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nDTSTART:20260502T080000Z\nATTENDEE;CN=\"A: B\";PARTSTAT=DECLINED:mailto:moi@exemple.fr\nSUMMARY:Refusé\nEND:VEVENT\nBEGIN:VEVENT\nUID:c\nDTSTART:20260503T080000Z\nATTENDEE;PARTSTAT=DECLINED:mailto:autre@exemple.fr\nEND:VEVENT\n",
        );
        assert_eq!(v, ["05-03 08:00 (Sans titre)"]);
        // Fuseaux d'Outlook, et heure qui n'existe pas la nuit du changement.
        assert_eq!(
            utc(
                "BEGIN:VEVENT\nDTSTART;TZID=Romance Standard Time:20260701T090000\nSUMMARY:x\nEND:VEVENT\n"
            ),
            ["07-01 07:00 x"]
        );
        assert_eq!(
            utc(
                "BEGIN:VEVENT\nDTSTART;TZID=/a.org/Europe/Paris:20260329T023000\nSUMMARY:x\nEND:VEVENT\n"
            ),
            ["03-29 01:30 x"]
        );
    }
    #[test]
    fn ecrire_puis_relire() {
        let at = Local.with_ymd_and_hms(2026, 7, 14, 16, 30, 0).unwrap();
        let name = "Dîner ; chez Léa, « à 20 h » \\ ".to_string() + &"é".repeat(90);
        let t = write("u1", &name, at, at + Duration::hours(1));
        assert!(t.lines().all(|l| l.len() <= 75), "{t}");
        let v = read(&unfold(t.as_bytes()), d(2026, 1, 1), d(2026, 12, 31)).events;
        assert_eq!((v[0].title.as_str(), v[0].at), (name.trim(), at));
        assert_eq!(v[0].end, Some(at + Duration::hours(1)));
        assert!(!v[0].series);
        // Un titre ne peut pas glisser une ligne de plus dans le fichier.
        let t = write("u1", "a\r\nATTENDEE:mailto:x@y.fr", at, at);
        assert!(!t.contains("\nATTENDEE"));
    }
    #[test]
    fn retirer_une_seule_fois() {
        let t = unfold(b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID=Europe/Paris:20260316T090000\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\nSUMMARY:Point\r\nBEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Europe/Paris:20260406T090000\r\nDTSTART;TZID=Europe/Paris:20260407T140000\r\nSUMMARY:Bouge\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        let all = |t: &str| read(&unfold(t.as_bytes()), d(2026, 1, 1), d(2026, 12, 31)).events;
        let v = all(&t);
        assert!(v.len() == 4 && v.iter().all(|e| e.series));
        // Après le passage à l'heure d'été : la bonne heure, dans le fuseau d'origine.
        let u = without(&t, v[2].at).unwrap().unwrap();
        assert!(u.contains("EXDATE;TZID=Europe/Paris:20260330T090000") && u.contains("TRIGGER"));
        assert_eq!(all(&u).len(), 3);
        // La fois déplacée s'en va, et ne revient pas à sa première date.
        assert_eq!(v[3].title, "Bouge");
        let u = without(&t, v[3].at).unwrap().unwrap();
        assert!(all(&u).len() == 3 && all(&u).iter().all(|e| e.title == "Point"));
        // Invité à une seule fois d'une série : il n'y a plus rien après elle.
        let one = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20260406T090000Z\nDTSTART:20260406T090000Z\nEND:VEVENT\nEND:VCALENDAR";
        assert_eq!(without(one, all(one)[0].at), Ok(None));
        assert!(without(one, v[0].at).is_err());
        let day = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART;VALUE=DATE:20260714\nRRULE:FREQ=DAILY;COUNT=3\nEND:VEVENT\nEND:VCALENDAR";
        let u = without(day, all(day)[1].at).unwrap().unwrap();
        assert!(u.contains("EXDATE;VALUE=DATE:20260715") && all(&u).len() == 2);
    }
    #[test]
    fn journees_entieres() {
        let t = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART;VALUE=DATE:20251230\nDTEND;VALUE=DATE:20260103\nSUMMARY:Ski\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART;VALUE=DATE:20200714\nRRULE:FREQ=YEARLY\nEND:VEVENT\nEND:VCALENDAR";
        let v = read(t, d(2026, 1, 1), d(2026, 12, 31)).events;
        assert!(
            v.len() == 2
                && v[0].all_day
                && v[0].span() == (d(2025, 12, 30), d(2026, 1, 2))
                && v[0].on(d(2026, 1, 2))
                && !v[0].on(d(2026, 1, 3))
        );
        assert_eq!(v[1].span(), (d(2026, 7, 14), d(2026, 7, 14)));
    }
    #[test]
    fn repetitions() {
        assert_eq!(
            rule("20250131T090000", "FREQ=MONTHLY"),
            ["260131", "260331", "260531", "260731", "260831"]
        );
        assert_eq!(
            rule(
                "20260105T090000",
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH;WKST=MO"
            ),
            ["260105", "260108", "260119", "260122", "260202"]
        );
        assert_eq!(
            rule("20260113T090000", "FREQ=MONTHLY;BYDAY=2TU"),
            ["260113", "260210", "260310", "260414", "260512"]
        );
        assert_eq!(
            rule(
                "20260130T090000",
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1"
            ),
            ["260130", "260227", "260331", "260430", "260529"]
        );
        assert_eq!(rule("20240229T090000", "FREQ=YEARLY"), Vec::<String>::new());
        assert_eq!(
            rule("20251230T090000", "FREQ=DAILY;COUNT=4"),
            ["260101", "260102"]
        );
        for bad in [
            "FREQ=SECONDLY",
            "FREQ=DAILY;INTERVAL=0",
            "FREQ=YEARLY;BYWEEKNO=3",
            "INTERVAL=2",
        ] {
            assert!(Rule::parse(bad).is_none(), "{bad}")
        }
    }
    /// La barre s'arrête net si un service plante : aucun agenda, même abîmé, ne doit y arriver.
    #[test]
    fn agendas_abimes() {
        let good = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:é\r\nDTSTART;TZID=Europe/Paris:20260316T090000\r\nDURATION:P1DT2H\r\nRRULE:FREQ=MONTHLY;INTERVAL=1;COUNT=30;BYDAY=-1FR,2MO;BYMONTHDAY=-1,13;BYSETPOS=1\r\nEXDATE:20260401\r\nRDATE;VALUE=PERIOD:20260501T000000Z/PT1H\r\nSUMMARY:à\\\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".as_bytes();
        let bits: [&[u8]; 14] = [
            b"9",
            b"-",
            b"99999999",
            b"\xc3",
            b"0001",
            b"T",
            b";",
            b":",
            b"\r\n ",
            b"=",
            b"YEARLY",
            b"\"",
            "é".as_bytes(),
            b"",
        ];
        let mut x = 7u64;
        let mut n = |m: usize| {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (x >> 33) as usize % m
        };
        for _ in 0..20_000 {
            let mut b = good.to_vec();
            for _ in 0..1 + n(4) {
                let (i, l) = (n(b.len()), n(6));
                let e = (i + l).min(b.len());
                b.splice(i..e, bits[n(bits.len())].iter().copied());
            }
            read(&unfold(&b), d(2026, 1, 1), d(2027, 2, 1));
        }
        for s in [
            "DTSTART:00010101T000000Z",
            "DTSTART:90001231T235959Z",
            "DTSTART;VALUE=DATE:90001231",
        ] {
            for r in ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"] {
                for e in ["", ";COUNT=4000000000", ";INTERVAL=10000"] {
                    utc(&format!(
                        "BEGIN:VEVENT\n{s}\nDURATION:P99999999W\nRRULE:FREQ={r}{e}\nEND:VEVENT\n"
                    ));
                }
            }
        }
    }
    #[test]
    fn liens_de_visio() {
        let one = |props: &str| {
            let t = format!(
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260601T100000Z\r\nSUMMARY:Point\r\n{props}END:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            read(&t, d(2026, 6, 1), d(2026, 6, 2))
                .events
                .into_iter()
                .next()
                .unwrap()
                .join
        };
        assert_eq!(
            one("X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij\r\n").as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
        assert_eq!(
            one("URL:https://us02web.zoom.us/j/123456?pwd=AbC\r\n").as_deref(),
            Some("https://us02web.zoom.us/j/123456?pwd=AbC")
        );
        assert_eq!(
            one("LOCATION:https://zoom.us/j/999\r\n").as_deref(),
            Some("https://zoom.us/j/999")
        );
        assert_eq!(
            one("DESCRIPTION:Salle <https://teams.microsoft.com/l/meetup-join/19%3am/0>\r\n")
                .as_deref(),
            Some("https://teams.microsoft.com/l/meetup-join/19%3am/0")
        );
        assert_eq!(
            one("LOCATION:https://teams.live.com/meet/9384759\r\n").as_deref(),
            Some("https://teams.live.com/meet/9384759")
        );
        assert_eq!(
            one("DESCRIPTION:Lien https://meet.jit.si/MaSalle.\r\n").as_deref(),
            Some("https://meet.jit.si/MaSalle")
        );
        // Outlook enveloppe le vrai lien : Meet, Teams, Zoom.
        assert_eq!(
            one("DESCRIPTION:https://safelinks.protection.outlook.com/?url=https%3A%2F%2Fmeet.google.com%2Fabc-defg-hij&data=05\r\n")
                .as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
        assert_eq!(
            one("LOCATION:https://eur.safelinks.protection.outlook.com/?url=https%3A%2F%2Fteams.microsoft.com%2Fl%2Fmeetup-join%2F19%253am%2F0\r\n")
                .as_deref(),
            Some("https://teams.microsoft.com/l/meetup-join/19%3am/0")
        );
        assert_eq!(
            one("URL:https://nam.safelinks.protection.outlook.com/?url=https%3A%2F%2Fus02web.zoom.us%2Fj%2F123456%3Fpwd%3DAbC\r\n")
                .as_deref(),
            Some("https://us02web.zoom.us/j/123456?pwd=AbC")
        );
        assert_eq!(
            one(
                "DESCRIPTION:https://safelinks.protection.outlook.com/?url=https%3A%2F%2Fexemple.fr%2Faide\r\n"
            ),
            None
        );
        // Lignes repliées et échappements (\n, \,, \;), lien précédé d'un autre site.
        assert_eq!(
            one("DESCRIPTION:Doc https://exemple.fr/aide\\nVisio : https://us04web.\r\n zoom.us/j/42\\, code 7\\;fin\r\n").as_deref(),
            Some("https://us04web.zoom.us/j/42")
        );
        // Priorité à X-GOOGLE-CONFERENCE sur DESCRIPTION, et une alarme ne compte pas.
        assert_eq!(
            one("X-GOOGLE-CONFERENCE:https://meet.google.com/bon-lien-ici\r\nDESCRIPTION:https://meet.jit.si/autre\r\n").as_deref(),
            Some("https://meet.google.com/bon-lien-ici")
        );
        assert_eq!(
            one("BEGIN:VALARM\r\nDESCRIPTION:https://zoom.us/j/111\r\nEND:VALARM\r\n"),
            None
        );
        assert_eq!(one("LOCATION:Salle B\r\n"), None);
        // Faux hôtes et autres protocoles refusés.
        for bad in [
            "https://zoom.us.exemple.com/j/123",
            "https://faux-zoom.us/j/123",
            "https://zoom.us@exemple.com/j/123",
            "https://exemple.com/?next=https://zoom.us/j/123",
            "https://exemple.com\\.zoom.us/j/123",
            "https://meet.google.com.evil.com/abc-defg-hij",
            "https://teams.microsoft.com.evil.com/l/1",
            "https://meet.jit.si.evil.com/salle",
            "http://zoom.us/j/123",
            "ftp://meet.jit.si/salle",
            "zoommtg://zoom.us/join?confno=123",
            "javascript:alert(1)",
            "https://zoom.us",
        ] {
            assert_eq!(one(&format!("DESCRIPTION:{bad}\r\n")), None, "{bad}");
        }
    }
}
