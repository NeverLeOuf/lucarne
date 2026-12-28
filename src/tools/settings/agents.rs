//! La carte « Agents IA » : un interrupteur, et l'encoche dit quand l'un d'eux travaille, a fini ou t'attend.
use super::*;
use crate::agents::link::{self, Kind, Link};

/// Ce que disent les réglages des agents, lus à part : ils sont sur le disque.
#[derive(Default)]
struct State {
    links: Option<Vec<Link>>,
    fault: Option<String>,
}
#[derive(Default)]
pub(super) struct Card {
    state: Arc<Mutex<State>>,
    asked: bool,
}
impl Card {
    /// Fait un travail sur le disque, puis relit où en sont les agents.
    fn job(&self, s: &S, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let (state, s) = (self.state.clone(), s.clone());
        crate::services::spawn("agents-lien", move || {
            let fault = f().err();
            let new = State {
                links: Some(if cfg!(test) { vec![] } else { link::all() }),
                fault,
            };
            *state.lock().unwrap_or_else(|e| e.into_inner()) = new;
            s.update(|_| true);
        });
    }
    pub fn show(&mut self, ui: &mut Ui, t: &Theme, s: &S, c: &mut Config) {
        if !std::mem::replace(&mut self.asked, true) {
            self.job(s, || Ok(()))
        }
        let (links, fault) = {
            let g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (g.links.clone(), g.fault.clone())
        };
        let here: Vec<Link> = links
            .iter()
            .flatten()
            .filter(|l| l.found || l.on)
            .cloned()
            .collect();
        card(ui, t, "Agents IA", |ui| {
            if let Some(m) = &fault {
                ui.label(RichText::new(m).color(t.warn));
            }
            if here.is_empty() {
                let say = if links.is_none() {
                    "Je regarde ce qui est installé…"
                } else {
                    "Claude Code ou Antigravity apparaissent ici une fois installés et lancés."
                };
                return line(ui, t, "Aucun agent sur ce PC", say, |_| {});
            }
            let who: Vec<_> = here.iter().map(|l| l.kind.name()).collect();
            let was = here.iter().all(|l| l.on);
            line(
                ui,
                t,
                "Suivre mes agents dans l'encoche",
                &format!(
                    "{} : l'encoche dit quand il travaille, a fini ou t'attend, dans un terminal comme dans T3 Code. Rien ne quitte ce PC.",
                    who.join(", ")
                ),
                |ui| {
                    let mut on = was;
                    if toggle(ui, &mut on, t).changed() {
                        let kinds: Vec<Kind> = here.iter().map(|l| l.kind).collect();
                        self.job(s, move || {
                            kinds.into_iter().try_for_each(|k| link::set(k, on))
                        })
                    }
                },
            );
            if !here.iter().any(|l| l.on) {
                return;
            }
            let codex = here.iter().any(|l| l.on && l.kind == Kind::Codex);
            ui.add(
                Label::new(
                    RichText::new(if codex {
                        "Relance les sessions déjà ouvertes. Codex demande ton accord une fois : tape /hooks dedans."
                    } else {
                        "Relance les sessions déjà ouvertes pour qu'elles soient suivies."
                    })
                    .font(regular(12.0))
                    .color(t.dim),
                )
                .wrap(),
            );
            line(
                ui,
                t,
                "Garder le PC éveillé",
                "Pas de veille tant qu'un agent travaille. L'écran peut s'éteindre et se verrouiller.",
                |ui| {
                    toggle(ui, &mut c.agents_awake, t);
                },
            );
        });
    }
}
