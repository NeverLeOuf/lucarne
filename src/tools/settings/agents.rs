//! La carte « Agents IA » : brancher un agent, voir ses quotas, suivre un dépôt GitHub.
use super::*;
use crate::agents::{
    github,
    link::{self, Kind, Link},
    ring,
};

/// Ce que disent les réglages des agents, lus à part : ils sont sur le disque.
#[derive(Default)]
pub(super) struct State {
    links: Vec<Link>,
    token: bool,
    told: Option<(String, bool)>,
}
#[derive(Default)]
pub(super) struct Card {
    state: Arc<Mutex<State>>,
    asked: bool,
    repo: String,
    odd: bool, // ce qui est écrit n'est pas un dépôt
    token: String,
}
impl Card {
    /// Fait un travail sur le disque, puis relit où en sont les agents.
    fn job(&self, s: &S, f: impl FnOnce() -> Result<Option<String>, String> + Send + 'static) {
        let (state, s) = (self.state.clone(), s.clone());
        crate::services::spawn("agents-lien", move || {
            let told = match f() {
                Ok(m) => m.map(|m| (m, false)),
                Err(e) => Some((e, true)),
            };
            let new = State {
                links: link::all(),
                token: github::has_token(),
                told,
            };
            *state.lock().unwrap_or_else(|e| e.into_inner()) = new;
            s.update(|_| true);
        });
    }
    pub fn show(&mut self, ui: &mut Ui, t: &Theme, s: &S, c: &mut Config) {
        if !std::mem::replace(&mut self.asked, true) {
            self.job(s, || Ok(None))
        }
        let (links, token, told) = {
            let g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (g.links.clone(), g.token, g.told.clone())
        };
        let trouble = s.get().agents.trouble.clone();
        card(ui, t, "Agents IA", |ui| {
            note(
                ui,
                t,
                "L'encoche dit quand un agent travaille, a fini ou t'attend. Tout reste sur ce PC, et tes échanges avec lui ne sont jamais gardés.",
            );
            if let Some((m, bad)) = &told {
                ui.label(RichText::new(m).color(if *bad { t.warn } else { t.accent }));
            }
            if !links.is_empty() && links.iter().all(|l| !l.found) {
                line(
                    ui,
                    t,
                    "Aucun agent trouvé",
                    "Claude Code, Codex et Antigravity apparaissent ici une fois installés et lancés.",
                    |_| {},
                )
            }
            for l in links.iter().filter(|l| l.found || l.on) {
                self.link(ui, t, s, l)
            }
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
        card(ui, t, "GitHub", |ui| {
            note(
                ui,
                t,
                "Les pull requests ouvertes et les builds des dépôts que tu ajoutes. Lucarne demande alors leur état à GitHub, et rien d'autre ne part.",
            );
            if let Some(e) = trouble {
                ui.label(RichText::new(e).color(t.warn));
            }
            for r in c.github.clone() {
                line(ui, t, &r, "", |ui| {
                    if button(ui, ic::TRASH, "", false, t)
                        .on_hover_text("Ne plus suivre")
                        .clicked()
                    {
                        c.github.retain(|x| *x != r)
                    }
                })
            }
            if let Some(raw) = field(
                ui,
                t,
                &mut self.repo,
                "propriétaire/dépôt, ou son adresse",
                false,
            ) {
                match github::repo(&raw) {
                    Some(r) => {
                        if !c.github.contains(&r) {
                            c.github.push(r)
                        }
                        self.repo.clear();
                        self.odd = false
                    }
                    None => self.odd = true,
                }
            }
            if self.odd {
                ui.label(
                    RichText::new("Écris-le comme « propriétaire/dépôt », ou colle son adresse.")
                        .color(t.warn),
                );
            }
            if c.github.is_empty() && !token {
                return;
            }
            if token {
                line(
                    ui,
                    t,
                    "Jeton GitHub",
                    "Enregistré dans son propre fichier, que les autres comptes du PC ne peuvent pas lire.",
                    |ui| {
                        if button(ui, "", "Oublier", false, t).clicked() {
                            self.job(s, || {
                                github::set_token("");
                                ring();
                                Ok(None)
                            })
                        }
                    },
                )
            } else {
                note(
                    ui,
                    t,
                    "Pour un dépôt privé, ou des nouvelles chaque minute : Lucarne se sert du compte de l'outil gh s'il est connecté, sinon d'un jeton à coller ici (lecture seule des pull requests et d'Actions).",
                );
                if let Some(k) = field(ui, t, &mut self.token, "Jeton GitHub", true) {
                    self.token.clear();
                    // Il n'a rien à faire dans l'historique du presse-papiers.
                    s.get()
                        .clips
                        .retain(|x| x.as_text().is_none_or(|x| x.trim() != k));
                    self.job(s, move || {
                        github::set_token(&k);
                        ring();
                        Ok(None)
                    })
                }
            }
        });
    }
    fn link(&self, ui: &mut Ui, t: &Theme, s: &S, l: &Link) {
        let k = l.kind;
        line(
            ui,
            t,
            k.name(),
            match (k, l.on) {
                (_, false) => {
                    "Ajoute quelques lignes à ses réglages, retirées dès que tu coupes ici."
                }
                (Kind::Codex, _) => {
                    "Branché. Codex demande ton accord une fois : tape /hooks dedans, puis accepte ceux de Lucarne."
                }
                (Kind::Agy, _) => {
                    "Branché. Il ne dit pas quand il attend un accord, seulement quand il travaille et quand il a fini."
                }
                _ => "Branché. Les sessions déjà ouvertes sont à relancer.",
            },
            |ui| {
                let mut on = l.on;
                if toggle(ui, &mut on, t).changed() {
                    self.job(s, move || {
                        link::set(k, on)?;
                        if !on {
                            link::set_line(k, false)?
                        }
                        Ok(None)
                    })
                }
            },
        );
        if let Some(q) = l.quotas.filter(|q| l.on || *q) {
            line(
                ui,
                t,
                &format!(
                    "Quotas {}",
                    if k == Kind::Agy {
                        "d'Antigravity"
                    } else {
                        "de Claude Code"
                    }
                ),
                "Passe par sa ligne d'état, la seule à les connaître. La tienne reste affichée si tu en as une.",
                |ui| {
                    let mut on = q;
                    if toggle(ui, &mut on, t).changed() {
                        self.job(s, move || link::set_line(k, on).map(|_| None))
                    }
                },
            )
        }
    }
}
fn note(ui: &mut Ui, t: &Theme, s: &str) {
    ui.add(Label::new(RichText::new(s).font(regular(12.0)).color(t.dim)).wrap());
}
/// Un champ et son bouton ; rend le texte quand on valide.
fn field(ui: &mut Ui, t: &Theme, v: &mut String, hint: &str, secret: bool) -> Option<String> {
    ui.horizontal(|ui| {
        let e = ui.add(
            TextEdit::singleline(v)
                .password(secret)
                .desired_width(300.0)
                .margin(Margin::symmetric(8, 8))
                .background_color(t.raised)
                .hint_text(hint),
        );
        let go = button(ui, ic::PLUS, "Ajouter", false, t).clicked()
            || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
        Some(v.trim().to_owned()).filter(|v| go && !v.is_empty())
    })
    .inner
}
