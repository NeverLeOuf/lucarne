//! T3 Code, l'application qui pilote plusieurs agents à la fois, dans une fenêtre ou un onglet de navigateur.
//! Les agents qu'elle lance préviennent par leurs « hooks », comme dans un terminal. Pour ceux qui n'en ont pas,
//! elle dit elle-même au système qu'elle travaille : Lucarne l'entend, sans rien sonder ni lire de ses conversations.
use super::*;

pub const NAME: &str = "T3 Code";
/// L'agent qui parle a-t-il été lancé par T3 Code ?
pub fn hosts(up: &[(u32, String, u64)]) -> bool {
    std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("T3CODE_"))
        || up.iter().any(|p| p.1.trim_end_matches(".exe") == "t3")
}
/// Sa fenêtre : l'application, ou le navigateur où son onglet est devant. Celle du bon projet d'abord.
pub fn window<'a>(folder: &str, wins: &'a [Win]) -> Option<&'a Win> {
    let mine = |w: &&Win| {
        let app = w.app.to_lowercase();
        w.title.contains(NAME) || app.contains("t3code") || app.contains("t3-code")
    };
    wins.iter()
        .filter(mine)
        .find(|w| on(folder, w))
        .or_else(|| wins.iter().find(mine))
}
/// Le titre commence par le projet ouvert : « projet / discussion - T3 Code ».
pub fn on(folder: &str, w: &Win) -> bool {
    folder.is_empty() || w.title.to_lowercase().contains(&folder.to_lowercase())
}
/// Son adresse sur ce PC, si elle répond.
pub fn address() -> Option<String> {
    let p = dirs::home_dir()?.join(".t3/userdata/server-runtime.json");
    let o = local(&peek::<Value>(&p)?)?;
    let at = o.trim_start_matches("http://").parse().ok()?;
    std::net::TcpStream::connect_timeout(&at, Duration::from_millis(500)).ok()?;
    Some(o)
}
/// Toujours ce PC : l'adresse écrite dans le fichier ne peut mener ailleurs.
fn local(v: &Value) -> Option<String> {
    let port = u16::try_from(v["port"].as_u64()?).ok().filter(|p| *p > 0)?;
    Some(format!("http://127.0.0.1:{port}"))
}

/// Depuis quand elle dit travailler, en secondes ; 0 : elle se repose.
static BUSY: AtomicU64 = AtomicU64::new(0);
pub fn busy() -> Option<DateTime<Local>> {
    let t = BUSY.load(SeqCst);
    (t > 0).then(|| DateTime::from_timestamp(t as i64, 0).map(|d| d.with_timezone(&Local)))?
}
/// Le temps qu'un agent se présente lui-même.
pub const POLITE: Span = Span::seconds(5);
/// T3 Code en personne, quand elle travaille avec un agent qui ne dit rien. `me` : ce qu'on en savait.
pub fn stand_in(
    me: Option<Agent>,
    busy: Option<DateTime<Local>>,
    list: &[Agent],
    now: DateTime<Local>,
) -> Option<Agent> {
    let agent = |phase, since| Agent {
        id: "t3".into(),
        who: NAME.into(),
        place: PathBuf::new(),
        phase,
        note: String::new(),
        since,
        at: now,
        pid: None,
        pids: vec![],
        tab: None,
        t3: true,
    };
    // Un agent qui parle pour lui-même suffit : jamais deux annonces pour un seul travail.
    let spoken = |from: DateTime<Local>| {
        list.iter().any(|a| {
            a.t3 && (a.at >= from - POLITE || matches!(a.phase, Phase::Works | Phase::Waits))
        })
    };
    match (busy, me) {
        (Some(from), _) if spoken(from) || now - from < POLITE => None,
        (Some(from), _) => Some(agent(Phase::Works, from)),
        (None, Some(m)) if m.phase == Phase::Works => {
            (!spoken(m.since)).then(|| agent(Phase::Done, now))
        }
        (None, m) => m.filter(|m| now - m.since < Span::minutes(10)),
    }
}

/// Écoute le système : T3 Code retient la veille tant que ses agents travaillent.
#[cfg(target_os = "linux")]
pub fn follow(s: &S) {
    loop {
        if let Err(e) = listen(s) {
            eprintln!("T3 Code : {e}")
        }
        set(s, false);
        std::thread::sleep(Duration::from_secs(60))
    }
}
#[cfg(target_os = "linux")]
fn set(s: &S, on: bool) {
    let was = BUSY.load(SeqCst) > 0;
    if was != on {
        let now = Local::now().timestamp().max(1) as u64;
        BUSY.store(if on { now } else { 0 }, SeqCst);
        stir(s)
    }
}
#[cfg(target_os = "linux")]
fn listen(s: &S) -> zbus::Result<()> {
    use zbus::blocking::{MessageIterator, connection, fdo::DBusProxy};
    const TO: &str = "org.freedesktop.login1";
    const AT: &str = "/org/freedesktop/login1";
    // Deux liaisons : ce qui change pendant une lecture attend son tour.
    let (c, ask) = (
        connection::Builder::system()?.build()?,
        connection::Builder::system()?.build()?,
    );
    let news = MessageIterator::from(&c);
    DBusProxy::new(&c)?.add_match_rule(
        "type='signal',sender='org.freedesktop.login1',path='/org/freedesktop/login1',\
         interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'"
            .try_into()?,
    )?;
    let read = || -> zbus::Result<bool> {
        let m = ask.call_method(
            Some(TO),
            AT,
            Some("org.freedesktop.login1.Manager"),
            "ListInhibitors",
            &(),
        )?;
        let l: Vec<(String, String, String, String, u32, u32)> = m.body().deserialize()?;
        Ok(l.iter().any(|x| x.1 == NAME))
    };
    set(s, read()?);
    for m in news {
        if m?
            .header()
            .member()
            .is_none_or(|m| m != "PropertiesChanged")
        {
            continue;
        }
        let on = read()?;
        if !on && BUSY.load(SeqCst) > 0 {
            // D'un agent au suivant, elle lâche un instant : ce n'est pas fini.
            std::thread::sleep(Duration::from_secs(2));
        }
        set(s, if on { true } else { read()? });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(title: &str, app: &str) -> Win {
        Win {
            id: title.into(),
            title: title.into(),
            app: app.into(),
            ..Default::default()
        }
    }
    #[test]
    fn fenetre_de_t3() {
        let wins = [
            win("~/lucarne: npx t3@latest", "Alacritty"),
            win("autre / Essai - T3 Code (Beta) – Helium", "helium"),
            win("lucarne / Barre - T3 Code (Beta) – Helium", "helium"),
        ];
        let t = |f: &str, w| window(f, w).map(|w: &Win| w.title.clone());
        assert_eq!(t("lucarne", &wins).as_deref(), Some(&*wins[2].title));
        assert_eq!(t("inconnu", &wins).as_deref(), Some(&*wins[1].title));
        assert_eq!(t("lucarne", &wins[..1]), None, "pas son terminal");
    }
    #[test]
    fn adresse_locale() {
        let v = serde_json::json!({"port": 3773, "origin": "http://ailleurs.example"});
        assert_eq!(local(&v).as_deref(), Some("http://127.0.0.1:3773"));
        assert_eq!(local(&serde_json::json!({"port": 99999})), None);
    }
    #[test]
    fn t3_parle_pour_les_muets() {
        let t0 = Local::now();
        let at = |s| t0 + Span::seconds(s);
        assert_eq!(
            stand_in(None, Some(t0), &[], at(1)),
            None,
            "laisse l'agent se présenter"
        );
        let me = stand_in(None, Some(t0), &[], at(6)).unwrap();
        assert_eq!((me.phase, me.since), (Phase::Works, t0));
        let end = stand_in(Some(me.clone()), None, &[], at(60)).unwrap();
        assert_eq!((end.phase, end.since), (Phase::Done, at(60)));
        assert_eq!(
            stand_in(Some(end.clone()), None, &[], at(70)),
            Some(end.clone())
        );
        assert_eq!(stand_in(Some(end), None, &[], at(700)), None);
        // Un agent qui prévient lui-même, même juste après la fin : pas de doublon.
        let own = Agent {
            id: "claude:1".into(),
            phase: Phase::Done,
            at: at(58),
            ..me.clone()
        };
        assert_eq!(
            stand_in(None, Some(t0), std::slice::from_ref(&own), at(59)),
            None
        );
        assert_eq!(
            stand_in(Some(me), None, std::slice::from_ref(&own), at(60)),
            None
        );
        // Celui d'hier, fini et toujours ouvert, ne compte pas.
        let old = Agent {
            at: at(-900),
            ..own
        };
        assert!(stand_in(None, Some(t0), &[old], at(10)).is_some());
    }
}
