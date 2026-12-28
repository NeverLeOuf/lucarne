//! L'aller-retour : une touche mène à ce qui attend dans l'encoche, la même ramène à la fenêtre qu'on avait quittée.
use super::*;
use crate::agents::Phase;

/// Le temps qu'a la fenêtre demandée pour venir devant : une page qui s'ouvre est plus lente qu'une fenêtre.
const ARRIVE: Duration = Duration::from_secs(6);
/// Un message plus vieux n'appelle plus personne.
const LATELY: i64 = 15;

#[derive(Default)]
pub(super) struct Way {
    from: String,
    to: String, // vide tant qu'on n'y est pas
    left: Option<Instant>,
    read: std::collections::HashMap<String, DateTime<Local>>, // application → dernière fois qu'on l'a regardée
    was: (String, u64),
}
impl Way {
    /// On part de là.
    pub fn leave(&mut self, front: &str) {
        (self.from, self.to, self.left) = (front.into(), String::new(), Some(Instant::now()))
    }
    pub fn look(&mut self, v: &View) {
        let Some(w) = v.windows.iter().find(|w| w.active) else {
            return;
        };
        if let Some(t) = self.left {
            if t.elapsed() > ARRIVE {
                self.left = None
            } else if w.id != self.from {
                (self.to, self.left) = (w.id.clone(), None)
            }
        }
        // Une application regardée a dit ce qu'elle avait à dire.
        let now = (w.id.clone(), v.notif_seq);
        if self.was != now || v.notifs.first().is_some_and(|n| n.at > self.last(&w.app)) {
            self.read.insert(w.app.clone(), Local::now());
            self.was = now
        }
    }
    fn last(&self, app: &str) -> DateTime<Local> {
        self.read.get(app).copied().unwrap_or_default()
    }
}
/// La fenêtre de l'application qui a envoyé ce message.
fn sender<'a>(v: &'a View, app: &str) -> Option<&'a Win> {
    if app.is_empty() {
        return None;
    }
    let known = v
        .apps
        .iter()
        .find(|a| a.id.eq_ignore_ascii_case(app) || a.name.eq_ignore_ascii_case(app));
    v.windows.iter().find(|w| {
        w.app.eq_ignore_ascii_case(app)
            || known.is_some_and(|k| find_app(&v.apps, &w.app).is_some_and(|a| a.id == k.id))
    })
}
enum Goal {
    Agent(String),
    Mail(crate::codes::Mail),
    Win(String),
}
impl Shell {
    fn awaits(&self) -> Option<Goal> {
        let v = &self.v;
        let agent = self.pieces.pill.seen.next(v);
        let lately = Local::now() - chrono::Duration::minutes(LATELY);
        let note = v.notifs.iter().take_while(|n| n.at > lately).find_map(|n| {
            if let Some(m) = &n.mail {
                return (n.at > self.way.last("mail")).then(|| (n.at, Goal::Mail(m.clone())));
            }
            let w = sender(v, &n.app)?;
            (!w.active && n.at > self.way.last(&w.app)).then(|| (n.at, Goal::Win(w.id.clone())))
        });
        match (agent, note) {
            // Une question bloque quelqu'un : elle passe devant. Sinon, le plus récent.
            (Some(a), Some((at, g))) if a.phase != Phase::Waits && at > a.since => Some(g),
            (Some(a), _) => Some(Goal::Agent(a.id.clone())),
            (_, n) => n.map(|n| n.1),
        }
    }
    /// La touche. Arrivé là-bas, elle ramène ; sinon elle mène à ce qui attend, ou refait le dernier trajet.
    pub(super) fn swing(&mut self) {
        // Une demande se lit dans l'encoche même : le retour, c'est la refermer.
        if self.open == Open::Agents {
            return self.set_open(Open::None);
        }
        let there = |id: &str| !id.is_empty() && self.v.windows.iter().any(|w| w.id == id);
        let front = self.v.front.clone();
        if front == self.way.to && there(&self.way.from) {
            let from = self.way.from.clone();
            self.set_open(Open::None);
            return self.s.act(Action::Focus(from));
        }
        if let Some(g) = self.awaits() {
            self.way.leave(&front);
            match g {
                Goal::Agent(id) => return self.lend(|p, cx| p.pill.seen.go(&id, cx)),
                Goal::Mail(m) => {
                    self.way.read.insert("mail".into(), Local::now());
                    crate::codes::open(&self.s, &m)
                }
                Goal::Win(id) => self.s.act(Action::Focus(id)),
            }
            self.pieces.pill.heard();
            return self.set_open(Open::None);
        }
        if self.way.to != front && there(&self.way.to) {
            (self.way.from, self.way.left) = (front, None);
            let to = self.way.to.clone();
            self.set_open(Open::None);
            return self.s.act(Action::Focus(to));
        }
        self.s.toast("Rien ne t'attend pour l'instant")
    }
}
