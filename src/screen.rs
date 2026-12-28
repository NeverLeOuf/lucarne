//! Temps d'écran : quelle application est devant, et combien de temps, aujourd'hui. Rien ne quitte l'ordinateur, et hier est oublié.
//!
//! Compté seulement quand le widget est posé. Le fil dort entre deux changements de fenêtre, une minute au plus.
use crate::{
    config::Module,
    shell::find_app,
    state::{Data, S, data_dir, load, save_private},
};
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// Formate une durée en secondes : « 2 h 05 » ou « 12 min ».
pub fn spent(secs: u32) -> String {
    let mins = secs / 60;
    if mins >= 60 {
        format!("{} h {:02}", mins / 60, mins % 60)
    } else {
        format!("{mins} min")
    }
}

/// À quoi sert une application.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    #[serde(rename = "web")]
    Web,
    #[serde(rename = "messages")]
    Talk,
    #[serde(rename = "travail")]
    Work,
    #[serde(rename = "code")]
    Code,
    #[serde(rename = "media")]
    Media,
    #[serde(rename = "jeux")]
    Games,
    #[serde(rename = "autre")]
    Other,
}
impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Web,
        Kind::Talk,
        Kind::Work,
        Kind::Code,
        Kind::Media,
        Kind::Games,
        Kind::Other,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Kind::Web => "Internet",
            Kind::Talk => "Messages",
            Kind::Work => "Travail et création",
            Kind::Code => "Développement",
            Kind::Media => "Musique et vidéo",
            Kind::Games => "Jeux",
            Kind::Other => "Autres",
        }
    }
    /// D'après ce que l'application dit d'elle-même (« Network;WebBrowser; »), du plus précis au plus vague.
    fn declared(cats: &str) -> Option<Kind> {
        let has = |v: &[&str]| cats.split(';').any(|c| v.contains(&c));
        Some(if has(&["WebBrowser"]) {
            Kind::Web
        } else if has(&["Game", "Emulator"]) {
            Kind::Games
        } else if has(&[
            "InstantMessaging",
            "Email",
            "Chat",
            "Telephony",
            "VideoConference",
            "IRCClient",
        ]) {
            Kind::Talk
        } else if has(&["Development", "IDE", "TerminalEmulator"]) {
            Kind::Code
        } else if has(&["AudioVideo", "Audio", "Video", "Player", "Music"]) {
            Kind::Media
        } else if has(&["Office", "Graphics", "Education", "Science"]) {
            Kind::Work
        } else {
            return None;
        })
    }
    /// D'après son nom ou son emplacement : le seul indice sous Windows.
    fn guessed(app: &str) -> Kind {
        let low = app.to_lowercase();
        if [
            "steamapps",
            "steam_app_",
            "xboxgames",
            "epic games",
            "gog galaxy",
        ]
        .iter()
        .any(|w| low.contains(w))
        {
            return Kind::Games;
        }
        // Le dernier morceau : « org.mozilla.firefox.desktop », « C:\…\firefox.exe ».
        let name = low.trim_end_matches(".desktop").trim_end_matches(".exe");
        let name = name.rsplit(['\\', '/']).next().unwrap_or(name);
        const KNOWN: [(Kind, &[&str]); 6] = [
            (
                Kind::Web,
                &[
                    "firefox",
                    "chrome",
                    "chromium",
                    "msedge",
                    "edge",
                    "brave",
                    "vivaldi",
                    "opera",
                    "zen",
                    "librewolf",
                    "arc",
                ],
            ),
            (
                Kind::Talk,
                &[
                    "discord",
                    "vesktop",
                    "telegram",
                    "whatsapp",
                    "signal",
                    "slack",
                    "teams",
                    "ms-teams",
                    "thunderbird",
                    "outlook",
                    "olk",
                    "zoom",
                    "element",
                    "skype",
                ],
            ),
            (
                Kind::Work,
                &[
                    "winword",
                    "excel",
                    "powerpnt",
                    "onenote",
                    "notion",
                    "obsidian",
                    "acrobat",
                    "acrord32",
                    "soffice",
                    "photoshop",
                    "illustrator",
                    "gimp",
                    "krita",
                    "inkscape",
                    "blender",
                    "figma",
                    "canva",
                ],
            ),
            (
                Kind::Code,
                &[
                    "code",
                    "codium",
                    "cursor",
                    "devenv",
                    "windowsterminal",
                    "powershell",
                    "cmd",
                    "konsole",
                    "kitty",
                    "alacritty",
                    "idea64",
                    "pycharm64",
                    "rustrover64",
                    "zed",
                    "antigravity",
                    "claude",
                ],
            ),
            (
                Kind::Media,
                &[
                    "spotify",
                    "deezer",
                    "vlc",
                    "mpv",
                    "elisa",
                    "haruna",
                    "plex",
                    "netflix",
                    "itunes",
                    "applemusic",
                    "stremio",
                ],
            ),
            (
                Kind::Games,
                &[
                    "steam",
                    "epicgameslauncher",
                    "heroic",
                    "lutris",
                    "minecraft",
                    "javaw",
                    "roblox",
                    "robloxplayerbeta",
                ],
            ),
        ];
        let word = |w: &str| name == w || name.split(['.', '-', '_', ' ']).any(|p| p == w);
        KNOWN
            .into_iter()
            .find(|(_, v)| v.iter().any(|w| word(w)))
            .map_or(Kind::Other, |(k, _)| k)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Spent {
    pub name: String,
    pub kind: Kind,
    pub secs: u32,
}
/// Une journée, et rien qu'une.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Day {
    pub date: NaiveDate,
    pub apps: Vec<Spent>,
}
impl Day {
    pub fn total(&self) -> u32 {
        self.apps.iter().map(|a| a.secs).sum()
    }
    /// Une ligne par catégorie, la plus longue d'abord, avec l'application qui y pèse le plus.
    pub fn kinds(&self) -> Vec<(Kind, u32, &str)> {
        let mut v: Vec<_> = Kind::ALL
            .into_iter()
            .filter_map(|k| {
                let all = self.apps.iter().filter(|a| a.kind == k);
                let top = all.clone().max_by_key(|a| a.secs)?;
                Some((k, all.map(|a| a.secs).sum::<u32>(), top.name.as_str()))
            })
            .filter(|x| x.1 >= 60)
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v
    }
    fn add(&mut self, today: NaiveDate, name: &str, kind: Kind, secs: u32) {
        if self.date != today {
            *self = Day {
                date: today,
                apps: vec![],
            }
        }
        match self.apps.iter_mut().find(|a| a.name == name) {
            Some(a) => a.secs += secs,
            None if secs > 0 => self.apps.push(Spent {
                name: name.into(),
                kind,
                secs,
            }),
            None => {}
        }
    }
    /// Parti sans qu'on le sache aussitôt : l'attente ne compte pas.
    fn take(&mut self, name: &str, secs: u32) {
        if let Some(a) = self.apps.iter_mut().find(|a| a.name == name) {
            a.secs = a.secs.saturating_sub(secs)
        }
    }
}

/// Sans clavier ni souris depuis ce temps-là, on n'est plus devant l'écran. Une vidéo en cours retient ce délai.
pub const AWAY: Duration = Duration::from_secs(180);
/// Un réveil plus tardif que prévu : l'ordinateur dormait.
const SLEPT: Duration = Duration::from_secs(90);

fn path() -> PathBuf {
    data_dir().join("ecran.json")
}
fn on(d: &Data) -> bool {
    d.cfg.studio.contains(&Module::ScreenTime)
}
fn front(d: &Data) -> Option<&str> {
    d.windows
        .iter()
        .find(|w| w.active)
        .map(|w| w.app.as_str())
        .filter(|a| !a.is_empty())
}
/// Nom et catégorie d'une fenêtre.
fn who(s: &S, app: &str) -> (String, Kind) {
    let known = find_app(&s.get().apps, app).cloned();
    let id = known.as_ref().map_or(app, |a| a.id.as_str());
    let kind = crate::sys::categories(id)
        .as_deref()
        .and_then(Kind::declared)
        .unwrap_or_else(|| Kind::guessed(id));
    let name = known.map_or_else(
        || {
            let f = app.rsplit(['\\', '/']).next().unwrap_or(app);
            f.trim_end_matches(".exe").to_owned()
        },
        |a| a.name,
    );
    (name, kind)
}

pub fn run(s: &S) {
    loop {
        if !on(&s.get()) {
            s.pause(Duration::from_secs(3600), on);
            continue;
        }
        crate::sys::watch_away(s);
        let mut day: Day = load(&path());
        if day.date != Local::now().date_naive() {
            day = Day::default()
        }
        s.update(|d| {
            d.screen = Arc::new(day.clone());
            true
        });
        count(s, &mut day);
        save_private(&path(), &day);
    }
}
/// Jusqu'à ce que le widget s'en aille.
fn count(s: &S, day: &mut Day) {
    let mut names: HashMap<String, (String, Kind)> = HashMap::new();
    let (mut saved, mut said) = (Instant::now(), u32::MAX);
    // Le reste de seconde passe à la mesure suivante : beaucoup de changements ne font pas perdre de temps.
    let mut rest = Duration::ZERO;
    loop {
        let (app, away) = {
            let d = s.get();
            if !on(&d) {
                return;
            }
            (front(&d).map(String::from), d.away)
        };
        let t = Instant::now();
        s.pause(Duration::from_secs(60), |d| {
            front(d) != app.as_deref() || d.away != away || !on(d)
        });
        let spent = t.elapsed();
        if let Some(app) = app.filter(|_| !away && spent < SLEPT) {
            if !names.contains_key(&app) {
                let w = who(s, &app);
                names.insert(app.clone(), w);
            }
            if let Some((name, kind)) = names.get(&app) {
                rest += spent;
                day.add(
                    Local::now().date_naive(),
                    name,
                    *kind,
                    rest.as_secs() as u32,
                );
                rest = Duration::from_nanos(rest.subsec_nanos() as u64);
                if s.get().away {
                    day.take(name, AWAY.as_secs() as u32)
                }
            }
        }
        let minutes = day.total() / 60;
        if minutes != said {
            said = minutes;
            s.update(|d| {
                d.screen = Arc::new(day.clone());
                true
            })
        }
        if saved.elapsed() > Duration::from_secs(240) {
            saved = Instant::now();
            save_private(&path(), &*day);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories() {
        for (c, k) in [
            ("Network;WebBrowser;", Some(Kind::Web)),
            ("Qt;KDE;Network;InstantMessaging;", Some(Kind::Talk)),
            ("AudioVideo;Audio;Player;", Some(Kind::Media)),
            ("Utility;", None),
        ] {
            assert_eq!(Kind::declared(c), k, "{c}")
        }
        for (a, k) in [
            (r"C:\Program Files\Mozilla Firefox\firefox.exe", Kind::Web),
            (r"D:\Steam\steamapps\common\Hades\Hades.exe", Kind::Games),
            ("org.telegram.desktop.desktop", Kind::Talk),
            ("steam_app_3513350", Kind::Games),
            (r"C:\Windows\explorer.exe", Kind::Other),
        ] {
            assert_eq!(Kind::guessed(a), k, "{a}")
        }
    }
    #[test]
    fn une_journee() {
        let d = |n| NaiveDate::from_ymd_opt(2026, 12, n).unwrap();
        let mut j = Day::default();
        j.add(d(27), "Firefox", Kind::Web, 600);
        j.add(d(27), "Firefox", Kind::Web, 300);
        j.add(d(27), "Chrome", Kind::Web, 100);
        j.add(d(27), "Kate", Kind::Code, 1200);
        j.add(d(27), "Horloge", Kind::Other, 20);
        assert_eq!(j.total(), 2220);
        assert_eq!(spent(2220), "37 min");
        assert_eq!(spent(3900), "1 h 05");
        // La plus longue d'abord ; moins d'une minute ne se montre pas.
        assert_eq!(
            j.kinds(),
            [(Kind::Code, 1200, "Kate"), (Kind::Web, 1000, "Firefox")]
        );
        j.take("Kate", 180);
        assert_eq!(j.total(), 2040);
        // Minuit : la veille est oubliée.
        j.add(d(28), "Kate", Kind::Code, 5);
        assert!(j.date == d(28) && j.total() == 5);
    }
}
