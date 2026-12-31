//! Au retour d'un jeu, d'un film ou d'une session verrouillée : ce qui s'est passé, en une phrase. Rien à dire, rien à montrer.
use super::*;
use crate::agents::Phase;

/// Moins longue, une absence ne mérite pas de bilan : chaque annonce se montre d'elle-même.
const LONG: Duration = Duration::from_secs(60);
/// Pour rappeler un rendez-vous, il faut être parti vraiment.
const VERY: Duration = Duration::from_secs(300);
/// Ce que le bilan reste à l'écran.
const STAY: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Goal {
    Agent(String),
    Agents,
    Day,
    Notifs,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sum {
    pub words: String,
    pub goal: Goal,
}
#[derive(Default)]
pub(super) struct Away {
    left: Option<DateTime<Local>>, // le dernier verrouillage déjà raconté
    gone: Option<(Instant, DateTime<Local>)>,
    back: Option<(Instant, Sum)>,
    kept: bool, // une prise ou un Focus a tu des annonces : même court, il se raconte
}
/// Ce que l'encoche doit faire de ce qui attendait.
#[derive(PartialEq, Debug)]
pub(super) enum Then {
    Nothing,
    Told,  // le bilan a tout dit
    Alone, // une seule notification : elle parle mieux que son compte
}
impl Away {
    /// `away` : personne ne regarde. Une prise ou un Focus se raconte comme une absence, une fois fini. `blind` : quelque chose tient encore la place de l'encoche.
    pub fn follow(
        &mut self,
        away: bool,
        blind: bool,
        v: &View,
        seen: &agents::Seen,
        now: DateTime<Local>,
    ) -> Then {
        self.kept |= v.calm;
        if away || v.calm {
            self.back = None;
            self.gone.get_or_insert((Instant::now(), now));
            return Then::Nothing;
        }
        // Écran verrouillé, le bureau ne demande plus d'image : la barre n'a rien vu passer, mais le système l'a noté.
        if let Some((from, Some(to))) = v.left
            && self.left != Some(from)
        {
            self.left = Some(from);
            if self.gone.is_none() && now - to < chrono::Duration::seconds(60) {
                self.gone = Some((Instant::now(), from))
            }
        }
        // Le bilan attend que sa place se libère.
        if blind {
            return Then::Nothing;
        }
        let Some((t, from)) = self.gone.take() else {
            return Then::Nothing;
        };
        // L'horloge du programme s'arrête quand le PC dort, pas celle du mur.
        let gone = (now - from).to_std().unwrap_or_default().max(t.elapsed());
        let kept = std::mem::take(&mut self.kept);
        if gone < LONG && !kept || v.quiet {
            return Then::Nothing;
        }
        self.settle(sum(v, seen, from, now, gone >= VERY))
    }
    fn settle(&mut self, s: Option<Sum>) -> Then {
        match s {
            None => Then::Nothing,
            Some(s) if s.words.is_empty() => Then::Alone,
            Some(s) => {
                self.back = Some((Instant::now(), s));
                Then::Told
            }
        }
    }
    pub fn say(&self) -> Option<&Sum> {
        self.back
            .as_ref()
            .filter(|b| b.0.elapsed() < STAY)
            .map(|b| &b.1)
    }
    /// Le bilan suit une fin qu'on attendait : « Focus terminé : 2 notifications ».
    pub fn after(&mut self, what: &str) {
        if let Some((_, s)) = &mut self.back {
            let mut c = s.words.chars();
            if let Some(a) = c.next() {
                s.words = format!("{what} : {}{}", a.to_lowercase(), c.as_str())
            }
        }
    }
    pub fn done(&mut self) {
        self.back = None
    }
    #[cfg(test)]
    pub fn long_ago(&mut self) {
        if let Some(g) = &mut self.gone {
            g.0 -= LONG;
            g.1 -= chrono::Duration::seconds(60)
        }
    }
}
/// Le bilan depuis `from`. Des mots vides : une notification seule, à montrer telle quelle.
fn sum(
    v: &View,
    seen: &agents::Seen,
    from: DateTime<Local>,
    now: DateTime<Local>,
    long: bool,
) -> Option<Sum> {
    let of = |p: Phase| -> Vec<&crate::agents::Agent> {
        let l = v.agents.list.iter();
        l.filter(|a| a.phase == p && a.since >= from && !seen.has(a))
            .collect()
    };
    let (waits, done) = (of(Phase::Waits), of(Phase::Done));
    let notes = v.notifs.iter().filter(|n| n.at >= from).count();
    let next = v
        .events
        .iter()
        .filter(|e| !e.all_day && long)
        .map(|e| (e.at - now).num_seconds())
        .find(|s| (1..=3600).contains(s))
        .map(|s| (s / 60).max(1));
    let mut say: Vec<String> = vec![];
    match waits[..] {
        [] => {}
        [a] => say.push(format!("{} t'attend", a.short())),
        _ => say.push(format!("{} agents t'attendent", waits.len())),
    }
    let meet = next.map(|m| format!("rendez-vous dans {m} min"));
    // Imminent, il passe avant ce qui peut se lire plus tard.
    let near = next.is_some_and(|m| m <= 15);
    if near {
        say.extend(meet.clone())
    }
    match done.len() {
        0 => {}
        1 => say.push("1 livrable prêt".into()),
        n => say.push(format!("{n} livrables prêts")),
    }
    match notes {
        0 => {}
        1 => say.push("1 notification".into()),
        n => say.push(format!("{n} notifications")),
    }
    if let Some(g) = v.got.as_ref().filter(|g| g.held() && !g.busy) {
        say.push(match g.files.len() {
            1 => format!("{} est arrivé", g.name()),
            n => format!("{n} fichiers arrivés"),
        });
    }
    if v.share.offer.is_some() {
        say.push("un fichier attend ton oui".into());
    }
    if !near {
        say.extend(meet)
    }
    if say.is_empty() {
        return None;
    }
    let one = |l: &[&crate::agents::Agent]| match l {
        [a] => Goal::Agent(a.id.clone()),
        _ => Goal::Agents,
    };
    let goal = if !waits.is_empty() {
        one(&waits)
    } else if near {
        Goal::Day
    } else if !done.is_empty() {
        one(&done)
    } else if notes > 0 {
        Goal::Notifs
    } else {
        Goal::Day
    };
    if say.len() == 1 && notes == 1 {
        say.clear()
    }
    // Trois choses se lisent d'un coup d'œil ; la suite est derrière le clic.
    say.truncate(3);
    let mut words = say.join(", ");
    if let Some(c) = words.chars().next() {
        words.replace_range(..c.len_utf8(), &c.to_uppercase().to_string())
    }
    Some(Sum { words, goal })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bilan() {
        let now = Local::now();
        let ago = |m| now - chrono::Duration::minutes(m);
        let agent = |id: &str, phase, m| crate::agents::Agent {
            id: id.into(),
            who: "Claude Code".into(),
            place: "/x/p".into(),
            phase,
            note: String::new(),
            since: ago(m),
            at: ago(m),
            pid: None,
            pids: vec![],
            tab: None,
            t3: false,
        };
        let note = |m| Notif {
            title: "x".into(),
            body: String::new(),
            at: ago(m),
            code: None,
            mail: None,
            app: String::new(),
            link: None,
        };
        let mut v = View::default();
        let seen = agents::Seen::default();
        let go = |v: &View, long| sum(v, &seen, ago(10), now, long).map(|s| (s.words, s.goal));
        assert_eq!(go(&v, true), None, "rien à dire, rien à montrer");
        v.got = Some(Arc::new(crate::grab::Got::sample(&["/tmp/photo.png"])));
        assert_eq!(
            go(&v, true).map(|s| s.0),
            Some("Photo.png est arrivé".into())
        );
        v.got = None;
        // Seule, une notification se montre elle-même ; celle d'avant le départ ne compte pas.
        v.notifs = vec![note(3), note(30)];
        assert_eq!(go(&v, true), Some((String::new(), Goal::Notifs)));
        v.agents = Arc::new(crate::agents::Agents {
            list: vec![
                agent("a", Phase::Done, 5),
                agent("b", Phase::Done, 4),
                agent("c", Phase::Done, 20),
            ],
            ..Default::default()
        });
        v.events = vec![Event {
            title: "Dentiste".into(),
            at: now + chrono::Duration::seconds(40 * 60 + 30),
            ..Default::default()
        }];
        let s = "2 livrables prêts, 1 notification";
        assert_eq!(go(&v, false), Some((s.into(), Goal::Agents)));
        assert_eq!(
            go(&v, true),
            Some((format!("{s}, rendez-vous dans 40 min"), Goal::Agents))
        );
        // Tout près, le rendez-vous passe devant ; une question passe avant tout.
        v.events[0].at = now + chrono::Duration::seconds(5 * 60 + 30);
        let (w, g) = go(&v, true).unwrap();
        assert!(
            w.starts_with("Rendez-vous dans 5 min, 2 livr") && g == Goal::Day,
            "{w}"
        );
        v.agents = Arc::new(crate::agents::Agents {
            list: vec![agent("a", Phase::Waits, 5)],
            ..Default::default()
        });
        let (w, g) = go(&v, true).unwrap();
        assert!(
            w.starts_with("Claude t'attend, rendez-vous") && g == Goal::Agent("a".into()),
            "{w}"
        );
    }
}
