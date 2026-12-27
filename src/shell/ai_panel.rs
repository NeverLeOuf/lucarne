//! Mini-panneau ✨ IA : deux onglets simples (Agents & Quotas locaux sans clé API, et Assistant Texte guidé).
use super::*;
use crate::ai::{self, Ai, Who};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
struct LocalAgent {
    name: &'static str,
    status: String,
    detail: String,
    active: bool,
}
#[derive(Clone, Debug, Default)]
struct LocalProbe {
    ready: bool,
    agents: Vec<LocalAgent>,
    ollama_models: usize,
    ollama_up: bool,
}

pub(super) struct AiPanel {
    pub anchor: Slot,
    tab: usize, // 0 = Agents & Quotas locaux, 1 = Assistant Texte
    probe: Arc<Mutex<LocalProbe>>,
    key_input: String,
    key_for: Option<Who>,
}
impl Default for AiPanel {
    fn default() -> Self {
        Self {
            anchor: Slot::Status,
            tab: 0,
            probe: Arc::new(Mutex::new(LocalProbe::default())),
            key_input: String::new(),
            key_for: None,
        }
    }
}

fn has_bin(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| {
            let f = d.join(cmd);
            f.is_file() || d.join(format!("{cmd}.exe")).is_file()
        })
    })
}
fn file_mentions_lucarne(path: &std::path::Path) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .is_some_and(|t| t.to_ascii_lowercase().contains("lucarne"))
}
fn detect_local() -> LocalProbe {
    let home = dirs::home_dir().unwrap_or_default();
    let mut agents = vec![];

    // 1. Claude Code (sans clé API)
    let claude_dir = home.join(".claude");
    let claude_cfg = home.join(".claude.json");
    let claude_ok = has_bin("claude") || claude_dir.is_dir();
    let claude_mcp = file_mentions_lucarne(&claude_cfg);
    agents.push(LocalAgent {
        name: "Claude Code",
        status: if claude_mcp {
            "Connecté (MCP)".into()
        } else if claude_ok {
            "Détecté".into()
        } else {
            "Non installé".into()
        },
        detail: if claude_mcp {
            "Pont Lucarne prêt · aucune clé requise".into()
        } else if claude_ok {
            "Installé · branche-le en 1 clic ci-dessous".into()
        } else {
            "CLI Anthropic locale (sans clé API Lucarne)".into()
        },
        active: claude_ok || claude_mcp,
    });

    // 2. Antigravity / Gemini CLI
    let gemini_dir = home.join(".gemini");
    let agy_mcp = file_mentions_lucarne(&gemini_dir.join("config/mcp_config.json"))
        || file_mentions_lucarne(&gemini_dir.join("antigravity-cli/mcp_config.json"));
    let agy_ok = gemini_dir.is_dir() || has_bin("agy") || has_bin("gemini");
    agents.push(LocalAgent {
        name: "Antigravity",
        status: if agy_mcp {
            "Connecté (MCP)".into()
        } else if agy_ok {
            "Détecté".into()
        } else {
            "Non détecté".into()
        },
        detail: if agy_mcp {
            "Pont Lucarne configuré dans ~/.gemini".into()
        } else if agy_ok {
            "Présent sur ce PC · prêt pour MCP".into()
        } else {
            "Dossier ~/.gemini absent".into()
        },
        active: agy_ok || agy_mcp,
    });

    // 3. Ollama local (gratuit, 100 % hors ligne)
    let ollama_models = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_millis(450)))
        .build()
        .new_agent()
        .get("http://127.0.0.1:11434/api/tags")
        .call()
        .ok()
        .and_then(|mut r| r.body_mut().read_json::<serde_json::Value>().ok())
        .and_then(|v| v["models"].as_array().map(Vec::len));
    let (ollama_up, ollama_count) = match ollama_models {
        Some(n) => (true, n),
        None => (false, 0),
    };
    agents.push(LocalAgent {
        name: "Ollama (local)",
        status: if ollama_up {
            format!(
                "{ollama_count} modèle{}",
                if ollama_count > 1 { "s" } else { "" }
            )
        } else if has_bin("ollama") {
            "Installé (arrêté)".into()
        } else {
            "Non installé".into()
        },
        detail: if ollama_up {
            "Gratuit et 100 % privé sur ce PC".into()
        } else {
            "IA locale gratuite, aucune clé API".into()
        },
        active: ollama_up,
    });

    LocalProbe {
        ready: true,
        agents,
        ollama_models: ollama_count,
        ollama_up,
    }
}

impl Panel for AiPanel {
    fn size(&self, _: &Look) -> Vec2 {
        vec2(396.0, 420.0)
    }
    fn from(&self) -> Option<Slot> {
        Some(self.anchor)
    }
    fn open(&mut self, cx: &mut Cx) {
        self.key_input.clear();
        self.key_for = None;
        let slot = Arc::new(Mutex::new(LocalProbe::default()));
        self.probe = slot.clone();
        let s = cx.s.clone();
        spawn("agents-locaux", move || {
            let res = detect_local();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = res;
            s.wake();
        });
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);

        // En-tête
        let ai_cfg = cx.s.get().ai.clone();
        text(
            &p,
            pos2(l + 14.0, r.top() + 30.0),
            Align2::CENTER_CENTER,
            ic::SPARKLE,
            icon_fill(22.0),
            t.accent,
        );
        text(
            &p,
            pos2(l + 36.0, r.top() + 22.0),
            Align2::LEFT_CENTER,
            "Espace IA",
            semi(15.0),
            t.text,
        );
        let status_txt = if cx.v.cfg.mcp && ai_cfg.ready() {
            format!("MCP actif · {}", ai_cfg.who.name())
        } else if cx.v.cfg.mcp {
            "Agents locaux (MCP) actifs".into()
        } else if ai_cfg.ready() {
            format!("Assistant texte : {}", ai_cfg.who.name())
        } else {
            "Aucune clé requise pour les agents locaux".into()
        };
        text_clip(
            &p,
            pos2(l + 36.0, r.top() + 42.0),
            Align2::LEFT_CENTER,
            &status_txt,
            regular(12.0),
            t.dim,
            w - 40.0,
        );

        // Deux onglets simples
        let tab_y = r.top() + 60.0;
        let tab_r = Rect::from_min_size(pos2(l, tab_y), vec2(w, 32.0));
        rr(&p, tab_r, R_CTRL, t.surface);
        let tw = (w - 4.0) / 2.0;
        for (i, label) in ["Agents & Quotas", "Assistant Texte"]
            .into_iter()
            .enumerate()
        {
            let q = Rect::from_min_size(
                pos2(tab_r.left() + 2.0 + i as f32 * tw, tab_r.top() + 2.0),
                vec2(tw, 28.0),
            );
            let on = self.tab == i;
            let (resp, h) = hot(ui, q, ("ia-onglet", i));
            if on {
                rr(&p, q, R_CTRL, t.fill);
            } else if h > 0.01 {
                rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
            }
            text(
                &p,
                q.center(),
                Align2::CENTER_CENTER,
                label,
                semi(12.0),
                if on { t.on_accent } else { t.text },
            );
            if resp.clicked() {
                self.tab = i;
                cx.typing = false;
            }
        }

        let body_y = tab_y + 44.0;
        let probe = self.probe.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if self.tab == 0 {
            self.draw_agents(ui, l, w, body_y, r.bottom() - 16.0, &probe, cx);
        } else {
            self.draw_assistant(ui, l, w, body_y, r.bottom() - 16.0, &probe, &ai_cfg, cx);
        }
    }
}

impl AiPanel {
    #[allow(clippy::too_many_arguments)]
    fn draw_agents(
        &mut self,
        ui: &mut Ui,
        l: f32,
        w: f32,
        mut y: f32,
        bottom: f32,
        probe: &LocalProbe,
        cx: &mut Cx,
    ) {
        let t = cx.t;
        let p = ui.painter().clone();
        if !probe.ready {
            text(
                &p,
                pos2(l + w / 2.0, y + 48.0),
                Align2::CENTER_CENTER,
                "Détection des agents locaux…",
                regular(13.0),
                t.dim,
            );
            return;
        }
        for (i, ag) in probe.agents.iter().enumerate() {
            let card = Rect::from_min_size(pos2(l, y), vec2(w, 48.0));
            rr(&p, card, R_CARD, t.surface);
            p.circle_filled(
                pos2(card.left() + 16.0, card.center().y),
                4.0,
                if ag.active { t.accent } else { t.dim },
            );
            text(
                &p,
                pos2(card.left() + 30.0, card.center().y - 8.0),
                Align2::LEFT_CENTER,
                ag.name,
                semi(13.0),
                t.text,
            );
            text_clip(
                &p,
                pos2(card.left() + 30.0, card.center().y + 10.0),
                Align2::LEFT_CENTER,
                &ag.detail,
                regular(12.0),
                t.dim,
                w - 136.0,
            );
            text(
                &p,
                pos2(card.right() - 12.0, card.center().y),
                Align2::RIGHT_CENTER,
                &ag.status,
                semi(12.0),
                if ag.active { t.accent } else { t.dim },
            );
            let _ = i;
            y += 56.0;
        }

        hrule(&p, Rangef::new(l, l + w), y, &t);
        y += 8.0;

        // Bascule directe du pont MCP local
        let mcp = cx.v.cfg.mcp;
        let mut row = Rect::from_min_size(pos2(l, y), vec2(w, 48.0));
        let (resp, h) = tap(ui, &mut row, "ia-mcp-bascule");
        rr(&p, row, R_CARD, t.raised.gamma_multiply(0.55 * h));
        text(
            &p,
            pos2(row.left() + 12.0, row.center().y - 8.0),
            Align2::LEFT_CENTER,
            "Pont local MCP Lucarne",
            semi(13.0),
            t.text,
        );
        let allowed = cx.v.cfg.mcp_allow.len();
        let sub = if mcp {
            format!(
                "Actif · {allowed} accès · {} demande{}",
                cx.v.mcp.log.len(),
                if cx.v.mcp.log.len() > 1 { "s" } else { "" }
            )
        } else {
            "Permet à Claude Code / Antigravity de piloter la barre".into()
        };
        text_clip(
            &p,
            pos2(row.left() + 12.0, row.center().y + 10.0),
            Align2::LEFT_CENTER,
            &sub,
            regular(12.0),
            t.dim,
            w - 68.0,
        );
        let k = fade(ui.ctx(), resp.id.with("on"), mcp, 0.16);
        switch(
            &p,
            Rect::from_center_size(pos2(row.right() - 28.0, row.center().y), vec2(42.0, 24.0)),
            k,
            &t,
        );
        if resp.clicked() {
            cx.s.set(|c| c.mcp = !mcp);
        }

        // Actions rapides en pied de panneau
        let fy = bottom - 32.0;
        let cw = (w - 8.0) / 2.0;
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l, fy), vec2(cw, 32.0)),
            "Copier config Claude",
            "ia-copy-mcp",
        ) {
            cx.s.act(Action::Copy(crate::mcp::claude_command()));
            cx.s.toast("Commande MCP copiée");
        }
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l + cw + 8.0, fy), vec2(cw, 32.0)),
            "Permissions MCP",
            "ia-reg-mcp",
        ) {
            cx.ask(Ask::Settings("Données"));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_assistant(
        &mut self,
        ui: &mut Ui,
        l: f32,
        w: f32,
        mut y: f32,
        bottom: f32,
        probe: &LocalProbe,
        ai_cfg: &Ai,
        cx: &mut Cx,
    ) {
        let t = cx.t;
        let p = ui.painter().clone();
        let g = p.layout(
            "Optionnel : sert uniquement à résumer ou traduire un texte déposé dans l'encoche. Tes agents locaux n'en ont pas besoin.".into(),
            regular(12.0),
            t.dim,
            w,
        );
        let gh = g.size().y;
        p.galley(pos2(l, y), g, t.dim);
        y += gh + 12.0;

        let choices: [(Who, &str, String, &'static str); 3] = [
            (
                Who::Ollama,
                "Ollama (Gratuit · Local)",
                if probe.ollama_up {
                    format!(
                        "Prêt sur ce PC · {} modèle{}",
                        probe.ollama_models,
                        if probe.ollama_models > 1 { "s" } else { "" }
                    )
                } else {
                    "Sans clé API · tourne 100 % sur ton ordinateur".into()
                },
                ic::DESKTOP,
            ),
            (
                Who::Claude,
                "Claude (Anthropic)",
                if ai_cfg.who == Who::Claude && !ai_cfg.key.is_empty() {
                    "Clé enregistrée · prêt à résumer / traduire".into()
                } else {
                    "Nécessite une clé API console.anthropic.com".into()
                },
                ic::SPARKLE,
            ),
            (
                Who::Gemini,
                "Gemini (Google)",
                if ai_cfg.who == Who::Gemini && !ai_cfg.key.is_empty() {
                    "Clé enregistrée · prêt à résumer / traduire".into()
                } else {
                    "Nécessite une clé API aistudio.google.com".into()
                },
                ic::LIGHTNING,
            ),
        ];

        for (who, title_s, sub, ico) in choices {
            let on = ai_cfg.who == who;
            let mut card = Rect::from_min_size(pos2(l, y), vec2(w, 48.0));
            let (resp, h) = tap(ui, &mut card, ("ia-choix", who as u8));
            rr(
                &p,
                card,
                R_CARD,
                if on {
                    t.accent.gamma_multiply(0.14)
                } else {
                    t.surface.lerp_to_gamma(t.raised, 0.7 * h)
                },
            );
            if on {
                p.rect_stroke(
                    card,
                    CornerRadius::same(R_CARD as u8),
                    Stroke::new(1.5, t.fill),
                    StrokeKind::Inside,
                );
            }
            text(
                &p,
                pos2(card.left() + 20.0, card.center().y),
                Align2::CENTER_CENTER,
                ico,
                icon_fill(18.0),
                if on { t.accent } else { t.dim },
            );
            text(
                &p,
                pos2(card.left() + 40.0, card.center().y - 8.0),
                Align2::LEFT_CENTER,
                title_s,
                semi(13.0),
                t.text,
            );
            text_clip(
                &p,
                pos2(card.left() + 40.0, card.center().y + 10.0),
                Align2::LEFT_CENTER,
                &sub,
                regular(12.0),
                t.dim,
                w - 72.0,
            );
            if on {
                text(
                    &p,
                    pos2(card.right() - 16.0, card.center().y),
                    Align2::CENTER_CENTER,
                    ic::CHECK_CIRCLE,
                    icon_fill(18.0),
                    t.accent,
                );
            }
            if resp.clicked() && !on {
                ai::set(
                    cx.s,
                    Ai {
                        who,
                        ..Default::default()
                    },
                );
                self.key_input.clear();
                self.key_for = who.keyed().then_some(who);
            }
            y += 56.0;
        }

        // Champ de clé en ligne si Claude ou Gemini est choisi sans clé
        if ai_cfg.who.keyed() && ai_cfg.key.is_empty() {
            if self.key_for != Some(ai_cfg.who) {
                self.key_input.clear();
                self.key_for = Some(ai_cfg.who);
            }
            let field_r = Rect::from_min_size(pos2(l, y), vec2(w - 92.0, 32.0));
            rr(&p, field_r, R_CTRL, t.raised);
            let e = ui.put(
                field_r.shrink2(vec2(8.0, 4.0)),
                TextEdit::singleline(&mut self.key_input)
                    .password(true)
                    .frame(Frame::NONE)
                    .font(regular(12.0))
                    .hint_text(RichText::new("Colle ta clé API ici…").color(t.dim)),
            );
            cx.typing = e.has_focus() || e.clicked();
            let save_r = Rect::from_min_size(pos2(field_r.right() + 8.0, y), vec2(84.0, 32.0));
            let save = cx.chip(ui, save_r, "Valider", "ia-save-key")
                || (e.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if save && !self.key_input.trim().is_empty() {
                let mut next = ai_cfg.clone();
                next.key = self.key_input.trim().to_owned();
                ai::set(cx.s, next);
                self.key_input.clear();
                cx.typing = false;
                cx.s.toast("Clé API enregistrée sur ce PC");
            }
        }

        let fy = bottom - 32.0;
        let cw = (w - 8.0) / 2.0;
        if let Some(url) = ai_cfg.who.keys() {
            if cx.chip(
                ui,
                Rect::from_min_size(pos2(l, fy), vec2(cw, 32.0)),
                "Créer une clé",
                "ia-get-key",
            ) {
                cx.s.act(Action::Url(url.into()));
            }
        } else if ai_cfg.who != Who::None
            && cx.chip(
                ui,
                Rect::from_min_size(pos2(l, fy), vec2(cw, 32.0)),
                "Couper l'assistant",
                "ia-off",
            )
        {
            ai::set(cx.s, Ai::default());
        }
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l + cw + 8.0, fy), vec2(cw, 32.0)),
            "Réglages avancés",
            "ia-all-reg",
        ) {
            cx.ask(Ask::Settings("Données"));
        }
    }
}
