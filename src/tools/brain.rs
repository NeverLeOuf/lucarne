//! Le choix d'une IA, dans les réglages : un service, une clé qui reste sur ce PC, un modèle pris dans sa liste.
use super::settings::{card, choice, line};
use crate::{
    ai::{self, Ai, Who},
    icons as ic,
    state::*,
    theme::Theme,
    ui::*,
};
use egui::*;
use std::sync::{Arc, Mutex};

type Answer = Arc<Mutex<Option<Result<Vec<String>, String>>>>;
#[derive(Default)]
pub(super) struct Brain {
    asked: Option<Ai>, // pour qui la liste a été demandée
    wait: Option<Answer>,
    models: Vec<String>,
    err: Option<String>,
    find: String,
}
impl Brain {
    /// Demande la liste des modèles, à part : le service peut mettre des secondes à répondre.
    fn look(&mut self, s: &S, a: &Ai) {
        let slot = Answer::default();
        let who = Ai {
            model: String::new(),
            ..a.clone()
        };
        (self.asked, self.wait, self.err) = (Some(who.clone()), Some(slot.clone()), None);
        self.models.clear();
        let s = s.clone();
        crate::services::spawn("modeles", move || {
            let r = ai::models(&who);
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            s.wake();
        });
    }
    pub fn card(&mut self, s: &S, ui: &mut Ui, t: &Theme) {
        let was = s.get().ai.clone();
        let mut a = (*was).clone();
        let done = self
            .wait
            .as_ref()
            .and_then(|w| w.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(r) = done {
            self.wait = None;
            match r {
                Ok(v) => self.models = v,
                Err(e) => self.err = Some(e),
            }
            // Un seul modèle sur ce PC : inutile de le demander.
            if a.who == Who::Ollama
                && a.model.is_empty()
                && let [m] = &self.models[..]
            {
                a.model = m.clone()
            }
        }
        if self.wait.is_some() {
            ui.ctx().request_repaint_after_secs(0.1)
        }
        card(ui, t, "Intelligence artificielle", |ui| {
            let say = match a.who {
                Who::None => {
                    "Facultative. Elle résume et traduit ce que tu déposes sur l'encoche. Coupée, rien ne part de ce PC."
                }
                Who::Ollama => "Tourne sur ce PC : tes textes n'en sortent pas.",
                _ if a.here() => "Tourne sur ce PC : tes textes n'en sortent pas.",
                _ => {
                    "Un texte lui est envoyé seulement quand tu cliques sur Résumer ou Traduire. Ce service peut le garder un temps et le facturer sur ton compte."
                }
            };
            line(ui, t, "Service", say, |ui| {
                let o: Vec<(&str, bool)> = Who::ALL.iter().map(|w| (w.1, w.0 == a.who)).collect();
                // La clé d'un service ne part jamais chez un autre.
                if let Some(i) = choice(ui, t, &o)
                    && Who::ALL[i].0 != a.who
                {
                    a = Ai {
                        who: Who::ALL[i].0,
                        ..Default::default()
                    };
                    *self = Default::default()
                }
            });
            if a.who == Who::None {
                return;
            }
            let field = |ui: &mut Ui, v: &mut String, hint: &str, secret: bool| {
                ui.add(
                    TextEdit::singleline(v)
                        .password(secret)
                        .desired_width(260.0)
                        .margin(Margin::symmetric(8, 8))
                        .background_color(t.raised)
                        .hint_text(hint),
                );
            };
            if a.who == Who::Other {
                line(
                    ui,
                    t,
                    "Adresse",
                    "Celle que donne le service, souvent terminée par /v1.",
                    |ui| field(ui, &mut a.url, "https://…/v1", false),
                )
            }
            if a.who.keyed() {
                line(
                    ui,
                    t,
                    "Clé",
                    "Gardée sur ce PC, dans un fichier que toi seul peux lire.",
                    |ui| {
                        field(ui, &mut a.key, "Colle ta clé ici", true);
                        if a.key.is_empty()
                            && let Some(u) = a.who.keys()
                            && button(ui, "", "En créer une", false, t).clicked()
                        {
                            s.act(Action::Url(u.into()))
                        }
                    },
                );
            }
            let can = match a.who {
                Who::Ollama => true,
                Who::Other => !a.url.is_empty(),
                _ => !a.key.is_empty(),
            };
            if !can {
                return;
            }
            let same = self
                .asked
                .as_ref()
                .is_some_and(|x| (x.who, &x.key, &x.url) == (a.who, &a.key, &a.url));
            // Ollama est à côté : on regarde sans attendre un clic. Une fois, pas en boucle s'il est éteint.
            if a.who == Who::Ollama && self.asked.is_none() {
                self.look(s, &a)
            }
            let now = if a.model.is_empty() {
                if a.who == Who::Claude {
                    "Claude Opus 5.6".into()
                } else {
                    "Aucun, à choisir".into()
                }
            } else {
                a.model.clone()
            };
            let say = if self.wait.is_some() {
                "Lecture de la liste…".into()
            } else if let (true, Some(e)) = (same, &self.err) {
                e.clone()
            } else {
                now
            };
            line(ui, t, "Modèle", &say, |ui| {
                if self.wait.is_none()
                    && button(
                        ui,
                        ic::LIST,
                        if same && !self.models.is_empty() {
                            "Relire"
                        } else {
                            "Choisir"
                        },
                        false,
                        t,
                    )
                    .clicked()
                {
                    self.look(s, &a)
                }
            });
            if !same || self.models.is_empty() {
                return;
            }
            if self.models.len() > 8 {
                field(ui, &mut self.find, "Chercher un modèle", false)
            }
            let q = self.find.to_lowercase();
            ScrollArea::vertical()
                .id_salt("modeles")
                .max_height(200.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.horizontal_wrapped(|ui| {
                        for m in self.models.iter().filter(|m| m.to_lowercase().contains(&q)) {
                            if pick(ui, "", m, *m == a.model, t).clicked() {
                                a.model = if *m == a.model && a.who == Who::Claude {
                                    String::new()
                                } else {
                                    m.clone()
                                }
                            }
                        }
                    });
                });
        });
        if a != *was {
            ai::set(s, a)
        }
    }
}
