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
    since: DateTime<Local>,                                   // arrivé là-bas
    here: String,                                             // la fenêtre devant à l'instant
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
                (self.to, self.left, self.since) = (w.id.clone(), None, Local::now())
            }
        }
        if self.here != w.id {
            let was = std::mem::replace(&mut self.here, w.id.clone());
            // Revenu là-bas par ses propres moyens : on ramènera d'où l'on vient cette fois.
            if w.id == self.to && self.left.is_none() && !was.is_empty() {
                (self.from, self.since) = (was, Local::now())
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
fn known<'a>(v: &'a View, app: &str) -> Option<&'a App> {
    (v.apps.iter()).find(|a| a.id.eq_ignore_ascii_case(app) || a.name.eq_ignore_ascii_case(app))
}
/// La fenêtre de l'application qui a envoyé ce message.
fn sender<'a>(v: &'a View, n: &crate::state::Notif) -> Option<&'a Win> {
    let app = n.app.as_str();
    // D'un terminal, on sait laquelle.
    if let Some(l) = n.link.as_ref().filter(|l| !l.win.is_empty()) {
        return v.windows.iter().find(|w| w.id == l.win);
    }
    if app.is_empty() {
        return None;
    }
    let known = known(v, app);
    v.windows.iter().find(|w| {
        w.app.eq_ignore_ascii_case(app)
            || known.is_some_and(|k| find_app(&v.apps, &w.app).is_some_and(|a| a.id == k.id))
    })
}
enum Goal {
    Agent(String),
    Mail(crate::codes::Mail),
    Win(String, Option<Origin>),
}
impl Shell {
    fn awaits(&self) -> Option<(DateTime<Local>, Goal)> {
        let v = &self.v;
        let agent = self.pieces.pill.seen.next(v);
        let lately = Local::now() - chrono::Duration::minutes(LATELY);
        let note = v.notifs.iter().take_while(|n| n.at > lately).find_map(|n| {
            if let Some(m) = &n.mail {
                return (n.at > self.way.last("mail")).then(|| (n.at, Goal::Mail(m.clone())));
            }
            if n.link.as_ref().is_some_and(|l| l.done) {
                return None;
            }
            let w = sender(v, n)?;
            // Le navigateur devant ne montre pas forcément le bon onglet : seul le trajet compte.
            let news = match n.link.as_ref().filter(|l| !l.site.is_empty()) {
                Some(_) => n.at > self.way.last("onglet"),
                None => !w.active && n.at > self.way.last(&w.app),
            };
            news.then(|| (n.at, Goal::Win(w.id.clone(), n.link.clone())))
        });
        match (agent, note) {
            // Une question bloque quelqu'un : elle passe devant. Sinon, le plus récent.
            (Some(a), Some((at, g))) if a.phase != Phase::Waits && at > a.since => Some((at, g)),
            (Some(a), _) => Some((a.since, Goal::Agent(a.id.clone()))),
            (_, n) => n,
        }
    }
    /// Un clic sur une notification mène à qui l'a envoyée : sa fenêtre et son onglet, ou l'application qu'on rouvre.
    /// `list` : on vient de la liste, où l'on lit déjà ce qu'on sait d'elle.
    pub(super) fn reply(&mut self, n: &crate::state::Notif, list: bool) {
        let v = &self.v;
        let alive = |l: &&Origin| l.id != 0 && l.click && !l.done;
        let to = if let Some(w) = sender(v, n) {
            Some(match &n.link {
                Some(l) => Action::Visit(w.id.clone(), l.clone()),
                None => Action::Focus(w.id.clone()),
            })
        } else if let Some(l) = n.link.as_ref().filter(alive) {
            Some(Action::Visit(String::new(), l.clone()))
        } else {
            known(v, &n.app).map(|a| Action::Launch(Box::new(a.clone())))
        };
        let Some(to) = to else {
            // Un script, un service : personne à aller voir. Le message, lui, se lit et se copie.
            if list {
                self.s.act(Action::Copy(if n.body.trim().is_empty() {
                    n.title.clone()
                } else {
                    n.body.clone()
                }));
                self.s.toast("Aucune fenêtre à ouvrir : message copié")
            } else {
                self.obey(Ask::Hub(hub::NOTIFS))
            }
            return;
        };
        let front = self.v.front.clone();
        if !matches!(&to, Action::Focus(id) | Action::Visit(id, _) if *id == front) {
            self.way.leave(&front)
        }
        self.s.act(to);
        self.set_open(Open::None)
    }
    /// La touche. Arrivé là-bas, elle ramène ; sinon elle mène à ce qui attend, ou refait le dernier trajet.
    pub(super) fn swing(&mut self) {
        // Une demande se lit dans l'encoche même : le retour, c'est la refermer.
        if self.open == Open::Agents {
            return self.set_open(Open::None);
        }
        let there = |id: &str| !id.is_empty() && self.v.windows.iter().any(|w| w.id == id);
        let front = self.v.front.clone();
        let next = self.awaits();
        // Arrivé depuis, du neuf passe avant le retour.
        let fresh = next.as_ref().is_some_and(|n| n.0 > self.way.since);
        if !fresh && front == self.way.to && there(&self.way.from) {
            let from = self.way.from.clone();
            self.set_open(Open::None);
            return self.s.act(Action::Focus(from));
        }
        if let Some((_, g)) = next {
            // Pour un agent, c'est `go` qui dit si l'on part vraiment : une demande se lit sur place.
            if let Goal::Agent(id) = g {
                return self.lend(|p, cx| p.pill.seen.go(&id, cx));
            }
            // D'un onglet à l'autre, on ne quitte pas sa fenêtre : la prochaine qui passe devant n'est pas l'arrivée.
            if !matches!(&g, Goal::Win(id, _) if *id == front) {
                self.way.leave(&front);
            }
            match g {
                Goal::Agent(_) => {}
                Goal::Mail(m) => {
                    self.way.read.insert("mail".into(), Local::now());
                    crate::codes::open(&self.s, &m)
                }
                Goal::Win(id, None) => self.s.act(Action::Focus(id)),
                Goal::Win(id, Some(l)) => {
                    if !l.site.is_empty() {
                        self.way.read.insert("onglet".into(), Local::now());
                    }
                    self.s.act(Action::Visit(id, l))
                }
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
