//! Mini-panneau ✨ IA : deux onglets simples (Agents & Quotas locaux sans clé API, et Assistant Texte guidé).
use super::*;
use crate::agents::link::{self as hook, Kind};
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
    ollama_models: Vec<String>,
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

const LINKED: &str = "Relié";
/// Ollama devient l'assistant, avec un modèle qu'il a déjà : sans modèle, il ne répondrait pas.
fn ollama(s: &S, probe: &LocalProbe) -> bool {
    let Some(model) = probe.ollama_models.first() else {
        s.act(Action::Url("https://ollama.com/library".into()));
        s.toast("Ollama n'a pas encore de modèle : choisis-en un sur son site");
        return false;
    };
    ai::set(
        s,
        Ai {
            who: Who::Ollama,
            model: model.clone(),
            ..Default::default()
        },
    );
    s.toast(format!("Ollama répond maintenant, avec {model}"));
    true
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
            LINKED.into()
        } else if claude_ok {
            "Détecté".into()
        } else {
            "Non installé".into()
        },
        detail: if claude_mcp {
            "Relié à Lucarne · aucune clé requise".into()
        } else if claude_ok {
            "Installé · un clic pour le relier à Lucarne".into()
        } else {
            "Outil Claude Code sur ton PC (sans clé API)".into()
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
            LINKED.into()
        } else if agy_ok {
            "Détecté".into()
        } else {
            "Non détecté".into()
        },
        detail: if agy_mcp {
            "Relié à Lucarne · prêt à répondre".into()
        } else if agy_ok {
            "Installé · un clic pour le relier à Lucarne".into()
        } else {
            "Pas encore installé sur ce PC".into()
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
        .and_then(|v| {
            let all = v["models"].as_array()?;
            let name = |m: &serde_json::Value| m["name"].as_str().map(String::from);
            Some(all.iter().filter_map(name).collect::<Vec<_>>())
        });
    let ollama_up = ollama_models.is_some();
    let ollama_models = ollama_models.unwrap_or_default();
    let ollama_count = ollama_models.len();
    agents.push(LocalAgent {
        name: "Ollama (local)",
        status: if ollama_up {
            format!(
                "{ollama_count} modèle{}",
                if ollama_count > 1 { "s" } else { "" }
            )
        } else if has_bin("ollama") {
            "Arrêté".into()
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
        ollama_models,
        ollama_up,
    }
}

/// Session IA détectée dans un onglet de navigateur ouvert (zéro réseau, 0 % CPU au repos).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WebAi {
    pub service: &'static str,
    pub tab_title: String,
    pub win_id: String,
    pub active: bool,
}

fn is_browser(w: &Win) -> bool {
    const BROWSERS: [&str; 17] = [
        "firefox",
        "chrome",
        "chromium",
        "brave",
        "edge",
        "msedge",
        "vivaldi",
        "opera",
        "zen",
        "librewolf",
        "arc",
        "epiphany",
        "floorp",
        "waterfox",
        "helium",
        "comet",
        "dia",
    ];
    let app = w.app.to_ascii_lowercase();
    let title = w.title.to_ascii_lowercase();
    BROWSERS
        .iter()
        .any(|b| app.contains(b) || title.contains(b))
}

fn web_service(title: &str) -> Option<&'static str> {
    let low = title.to_ascii_lowercase();
    if low.contains("claude.ai")
        || low.contains(" - claude")
        || low.contains(" — claude")
        || low.contains("claude —")
        || low.contains("claude |")
        || low.starts_with("claude - ")
        || low == "claude"
    {
        return Some("Claude Web");
    }
    if low.contains("chatgpt.com") || low.contains("chatgpt") || low.contains("openai chat") {
        return Some("ChatGPT");
    }
    if low.contains("perplexity.ai") || low.contains("perplexity") {
        return Some("Perplexity");
    }
    if low.contains("gemini.google.com")
        || low.contains("google gemini")
        || low.contains("aistudio.google.com")
        || low.contains("google ai studio")
        || low.contains(" - gemini")
        || low.contains(" — gemini")
        || low.contains("gemini —")
        || low.starts_with("gemini")
        || (low.contains("google")
            && (low.contains("mode ia")
                || low.contains("ai mode")
                || low.contains("search labs")
                || low.contains("google ai")))
    {
        return Some("Gemini Web");
    }
    None
}

/// Détecte les sessions IA ouvertes dans les fenêtres de navigateur.
pub(super) fn detect_web_ai(windows: &[Win]) -> Vec<WebAi> {
    let mut found: Vec<WebAi> = windows
        .iter()
        .filter(|w| !w.title.is_empty() && is_browser(w))
        .filter_map(|w| {
            let service = web_service(&w.title)?;
            let tab_title = w
                .title
                .split(['—', '|'])
                .next()
                .unwrap_or(&w.title)
                .trim()
                .to_owned();
            Some(WebAi {
                service,
                tab_title,
                win_id: w.id.clone(),
                active: w.active,
            })
        })
        .collect();
    found.sort_by_key(|x| !x.active);
    found
}

impl AiPanel {
    /// Cherche ce qui est installé, sans faire attendre l'interface.
    fn look(&mut self, cx: &Cx) {
        let slot = Arc::new(Mutex::new(LocalProbe::default()));
        self.probe = slot.clone();
        let s = cx.s.clone();
        spawn("agents-locaux", move || {
            let res = detect_local();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = res;
            s.wake();
        });
    }
    /// Relie un assistant à Lucarne pour de bon ; s'il refuse, la commande est prête à coller.
    fn join(&self, k: Kind, cx: &Cx) {
        let (s, slot) = (cx.s.clone(), self.probe.clone());
        cx.s.toast(format!("Connexion à {}…", k.name()));
        spawn("relier-ia", move || match hook::tools(k) {
            Ok(()) => {
                s.set(|c| c.mcp = true);
                let res = detect_local();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = res;
                s.toast(format!(
                    "{} est relié : ouvre une nouvelle conversation",
                    k.name()
                ))
            }
            Err(e) if k == Kind::Claude => {
                s.act(Action::Copy(crate::mcp::claude_command()));
                s.toast(format!("{e}. Commande copiée : colle-la dans ton terminal"))
            }
            Err(e) => s.toast(e),
        });
    }
}
impl Panel for AiPanel {
    fn size(&self, cx: &Look) -> Vec2 {
        let extra = if self.tab == 0 {
            let q =
                cx.v.agents
                    .quotas
                    .iter()
                    .filter(|q| q.alive(cx.clock))
                    .take(2)
                    .count();
            let web = detect_web_ai(&cx.v.windows).len().min(3);
            let qh = if q > 0 { 24.0 + q as f32 * 40.0 } else { 0.0 };
            let wh = if web > 0 {
                24.0 + web as f32 * 40.0
            } else {
                0.0
            };
            qh + wh
        } else {
            0.0
        };
        vec2(404.0, (420.0 + extra).min(cx.high - 2.0 * cx.band - BACK))
    }
    fn from(&self) -> Option<Slot> {
        Some(self.anchor)
    }
    fn open(&mut self, cx: &mut Cx) {
        self.key_input.clear();
        self.key_for = None;
        self.look(cx)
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
            format!("Assistants reliés · {}", ai_cfg.who.name())
        } else if cx.v.cfg.mcp {
            "Partage local avec les assistants actif".into()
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
        y: f32,
        bottom: f32,
        probe: &LocalProbe,
        cx: &mut Cx,
    ) {
        let t = cx.t;
        let fy = bottom - 32.0;
        let scroll_r = Rect::from_min_max(pos2(l, y), pos2(l + w, (fy - 10.0).max(y + 40.0)));
        let mut go_tab: Option<usize> = None;
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(scroll_r)
                .id_salt("ia-agents-scroll"),
        );
        u.spacing_mut().item_spacing.y = 4.0;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                let quotas: Vec<_> =
                    cx.v.agents
                        .quotas
                        .iter()
                        .filter(|q| q.alive(cx.clock))
                        .take(2)
                        .cloned()
                        .collect();
                if !quotas.is_empty() {
                    let (hdr, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                    title(
                        ui.painter(),
                        pos2(hdr.left(), hdr.center().y),
                        "Quotas en direct",
                        &t,
                    );
                    for (i, qt) in quotas.iter().enumerate() {
                        let (row, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
                        let (resp, h) = hot(ui, row, ("ia-quota-row", i));
                        let p = ui.painter();
                        rr(p, row, R_CTRL, t.surface.lerp_to_gamma(t.raised, 0.7 * h));
                        ring(
                            p,
                            pos2(row.left() + 18.0, row.center().y),
                            8.0,
                            qt.used / 100.0,
                            2.5,
                            agents::heat(qt, &t),
                            t.raised,
                        );
                        let pct = text(
                            p,
                            pos2(row.right() - 12.0, row.center().y),
                            Align2::RIGHT_CENTER,
                            format!("Reste {:.0} %", (100.0 - qt.used).max(0.0)),
                            semi(12.0),
                            if qt.used >= crate::agents::Quota::HIGH {
                                t.warn
                            } else {
                                t.text
                            },
                        );
                        let room = (pct.left() - (row.left() + 34.0) - 8.0).max(40.0);
                        text_clip(
                            p,
                            pos2(row.left() + 34.0, row.center().y),
                            Align2::LEFT_CENTER,
                            &format!("{} · {}", qt.who, qt.name),
                            semi(12.0),
                            t.text,
                            room,
                        );
                        if resp.clicked() {
                            cx.go(Open::Agents);
                        }
                    }
                    ui.add_space(4.0);
                }
                let web_sessions = detect_web_ai(&cx.v.windows);
                if !web_sessions.is_empty() {
                    let (hdr, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                    title(
                        ui.painter(),
                        pos2(hdr.left(), hdr.center().y),
                        "Dans ton navigateur",
                        &t,
                    );
                    for (i, wai) in web_sessions.iter().take(3).enumerate() {
                        let (row, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
                        let (resp, h) = hot(ui, row, ("ia-web-row", i));
                        let p = ui.painter();
                        rr(p, row, R_CTRL, t.surface.lerp_to_gamma(t.raised, 0.7 * h));
                        text(
                            p,
                            pos2(row.left() + 18.0, row.center().y),
                            Align2::CENTER_CENTER,
                            ic::GLOBE,
                            icon(14.0),
                            if wai.active { t.accent } else { t.dim },
                        );
                        let tag = if wai.active { "Actif" } else { "Ouvrir" };
                        let st_r = text(
                            p,
                            pos2(row.right() - 12.0, row.center().y),
                            Align2::RIGHT_CENTER,
                            tag,
                            semi(12.0),
                            if wai.active { t.accent } else { t.dim },
                        );
                        let room = (st_r.left() - (row.left() + 34.0) - 8.0).max(40.0);
                        let line = if wai.tab_title.eq_ignore_ascii_case(wai.service) {
                            wai.service.to_owned()
                        } else {
                            format!("{} · {}", wai.service, wai.tab_title)
                        };
                        text_clip(
                            p,
                            pos2(row.left() + 34.0, row.center().y),
                            Align2::LEFT_CENTER,
                            &line,
                            semi(12.0),
                            t.text,
                            room,
                        );
                        if resp.clicked() {
                            cx.s.act(Action::Focus(wai.win_id.clone()));
                            cx.go(Open::None);
                        }
                    }
                    ui.add_space(4.0);
                }
                if !probe.ready {
                    let (box_r, _) = ui.allocate_exact_size(vec2(w, 80.0), Sense::hover());
                    text(
                        ui.painter(),
                        box_r.center(),
                        Align2::CENTER_CENTER,
                        "Détection des agents locaux…",
                        regular(13.0),
                        t.dim,
                    );
                } else {
                    for (idx, ag) in probe.agents.iter().enumerate() {
                        let (mut card, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
                        let (resp, h) = tap(ui, &mut card, ("ia-local-card", idx));
                        let p = ui.painter();
                        rr(p, card, R_CARD, t.surface.lerp_to_gamma(t.raised, 0.75 * h));
                        p.circle_filled(
                            pos2(card.left() + 16.0, card.center().y),
                            4.0,
                            if ag.active { t.accent } else { t.dim },
                        );
                        let action_lbl = if h > 0.35 {
                            match idx {
                                0 | 1 if ag.status == LINKED => LINKED,
                                0 | 1 if ag.active => "Relier",
                                0 | 1 => "Installer",
                                _ if probe.ollama_up => "Utiliser",
                                _ => "Installer",
                            }
                        } else {
                            ag.status.as_str()
                        };
                        let st_r = text(
                            p,
                            pos2(card.right() - 12.0, card.center().y),
                            Align2::RIGHT_CENTER,
                            action_lbl,
                            semi(12.0),
                            if ag.active || h > 0.35 {
                                t.accent
                            } else {
                                t.dim
                            },
                        );
                        let room = (st_r.left() - (card.left() + 30.0) - 10.0).max(60.0);
                        text_clip(
                            p,
                            pos2(card.left() + 30.0, card.center().y - 8.0),
                            Align2::LEFT_CENTER,
                            ag.name,
                            semi(13.0),
                            t.text,
                            room,
                        );
                        text_clip(
                            p,
                            pos2(card.left() + 30.0, card.center().y + 10.0),
                            Align2::LEFT_CENTER,
                            &ag.detail,
                            regular(12.0),
                            t.dim,
                            room,
                        );
                        if resp.clicked() {
                            match idx {
                                0 | 1 if ag.status == LINKED => {
                                    cx.s.set(|c| c.mcp = true);
                                    cx.s.toast(format!("{} est déjà relié à Lucarne", ag.name))
                                }
                                0 | 1 if !ag.active => {
                                    cx.s.act(Action::Url(
                                        [
                                            "https://claude.com/claude-code",
                                            "https://antigravity.google",
                                        ][idx]
                                            .into(),
                                    ));
                                    cx.go(Open::None)
                                }
                                0 => self.join(Kind::Claude, cx),
                                1 => self.join(Kind::Agy, cx),
                                _ if probe.ollama_up => {
                                    if ollama(cx.s, probe) {
                                        go_tab = Some(1)
                                    }
                                }
                                _ => {
                                    cx.s.act(Action::Url("https://ollama.com".into()));
                                    cx.go(Open::None);
                                }
                            }
                        }
                    }
                    ui.add_space(4.0);
                    let (sep_r, _) = ui.allocate_exact_size(vec2(w, 4.0), Sense::hover());
                    hrule(
                        ui.painter(),
                        Rangef::new(sep_r.left(), sep_r.right()),
                        sep_r.center().y,
                        &t,
                    );
                    // Bascule directe du partage local avec les assistants IA
                    let mcp = cx.v.cfg.mcp;
                    let (mut row, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
                    let (resp, h) = tap(ui, &mut row, "ia-mcp-bascule");
                    let p = ui.painter();
                    rr(p, row, R_CARD, t.raised.gamma_multiply(0.55 * h));
                    text_clip(
                        p,
                        pos2(row.left() + 12.0, row.center().y - 8.0),
                        Align2::LEFT_CENTER,
                        "Partager avec mes assistants IA",
                        semi(13.0),
                        t.text,
                        w - 68.0,
                    );
                    let allowed = cx.v.cfg.mcp_allow.len();
                    let sub = if mcp {
                        format!(
                            "Actif · {allowed} autorisation{} · {} demande{}",
                            if allowed > 1 { "s" } else { "" },
                            cx.v.mcp.log.len(),
                            if cx.v.mcp.log.len() > 1 { "s" } else { "" }
                        )
                    } else {
                        "Autorise Claude Code ou Antigravity à lire la barre".into()
                    };
                    text_clip(
                        p,
                        pos2(row.left() + 12.0, row.center().y + 10.0),
                        Align2::LEFT_CENTER,
                        &sub,
                        regular(12.0),
                        t.dim,
                        w - 68.0,
                    );
                    let k = fade(ui.ctx(), resp.id.with("on"), mcp, 0.16);
                    switch(
                        p,
                        Rect::from_center_size(
                            pos2(row.right() - 28.0, row.center().y),
                            vec2(42.0, 24.0),
                        ),
                        k,
                        &t,
                    );
                    if resp.clicked() {
                        cx.s.set(|c| c.mcp = !mcp);
                    }
                }
            });
        if let Some(tab) = go_tab {
            self.tab = tab;
        }

        // Actions rapides en pied de panneau (ancrées, jamais chevauchées)
        let cw = (w - 8.0) / 2.0;
        if !cx.v.agents.list.is_empty()
            || !cx.v.agents.quotas.is_empty()
            || !cx.v.agents.checks.is_empty()
        {
            if cx.chip(
                ui,
                Rect::from_min_size(pos2(l, fy), vec2(cw, 32.0)),
                "Agents et builds",
                "ia-voir-agents",
            ) {
                cx.go(Open::Agents);
            }
        } else if cx.chip(
            ui,
            Rect::from_min_size(pos2(l, fy), vec2(cw, 32.0)),
            "Copier config Claude",
            "ia-copy-mcp",
        ) {
            cx.s.act(Action::Copy(crate::mcp::claude_command()));
            cx.s.toast("Commande copiée");
        }
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l + cw + 8.0, fy), vec2(cw, 32.0)),
            "Choisir les accès",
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
                        probe.ollama_models.len(),
                        if probe.ollama_models.len() > 1 {
                            "s"
                        } else {
                            ""
                        }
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
                if who == Who::Ollama && probe.ollama_up {
                    ollama(cx.s, probe);
                } else if who == Who::Ollama {
                    cx.s.act(Action::Url("https://ollama.com/download".into()));
                    cx.s.toast("Installe Ollama et lance-le, puis reviens ici")
                } else {
                    ai::set(
                        cx.s,
                        Ai {
                            who,
                            ..Default::default()
                        },
                    )
                }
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
                || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if save && self.key_input.trim().is_empty() {
                e.request_focus();
                cx.typing = true;
                cx.s.toast("Colle d'abord ta clé dans le champ")
            } else if save {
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
        if let Some(url) = ai_cfg.who.keys().filter(|_| ai_cfg.key.is_empty()) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn win(id: &str, app: &str, title: &str, active: bool) -> Win {
        Win {
            id: id.into(),
            app: app.into(),
            title: title.into(),
            active,
            ..Default::default()
        }
    }

    #[test]
    fn detecte_ia_navigateur() {
        let wins = vec![
            win("1", "firefox.desktop", "Wikipédia — Mozilla Firefox", false),
            win(
                "2",
                "firefox.desktop",
                "Mon projet — Claude — Mozilla Firefox",
                false,
            ),
            win("3", "google-chrome", "ChatGPT - Google Chrome", true),
            win("4", "brave-browser", "Google Gemini — Brave", false),
            win("5", "vivaldi", "Perplexity — Recherche — Vivaldi", false),
            win("6", "org.kde.konsole", "claude — Konsole", false),
        ];
        let got = detect_web_ai(&wins);
        assert_eq!(got.len(), 4, "{got:?}");
        // La fenêtre active passe en premier.
        assert_eq!(got[0].service, "ChatGPT");
        assert!(got[0].active);
        let services: Vec<&str> = got.iter().map(|w| w.service).collect();
        assert!(services.contains(&"Claude Web"));
        assert!(services.contains(&"Gemini Web"));
        assert!(services.contains(&"Perplexity"));
    }
}
