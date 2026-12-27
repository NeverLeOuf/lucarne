//! Le fournisseur d'IA choisi : Claude, OpenAI, Ollama sur ce PC, ou tout service qui parle la langue d'OpenAI.
//! Facultatif et éteint d'origine. La clé vit dans son propre fichier, et n'apparaît ni dans les réglages ni dans un message.
use crate::state::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Who {
    #[default]
    None,
    Claude,
    Gemini,
    OpenAi,
    Ollama,
    Other,
}
impl Who {
    pub const ALL: [(Who, &'static str); 6] = [
        (Who::None, "Aucune"),
        (Who::Claude, "Claude"),
        (Who::Gemini, "Gemini"),
        (Who::OpenAi, "OpenAI"),
        (Who::Ollama, "Ollama"),
        (Who::Other, "Autre"),
    ];
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|x| x.0 == self).map_or("", |x| x.1)
    }
    /// Ollama tourne sur ce PC : rien à payer, donc pas de clé.
    pub fn keyed(self) -> bool {
        !matches!(self, Who::None | Who::Ollama)
    }
    /// Où créer une clé.
    pub fn keys(self) -> Option<&'static str> {
        match self {
            Who::Claude => Some("https://platform.claude.com/settings/keys"),
            Who::Gemini => Some("https://aistudio.google.com/apikey"),
            Who::OpenAi => Some("https://platform.openai.com/api-keys"),
            _ => None,
        }
    }
}
/// Ce qui est choisi. `Debug` n'est pas dérivé : la clé finirait dans un message.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Ai {
    pub who: Who,
    pub key: String,
    pub model: String,
    pub url: String,
}
impl Ai {
    pub fn ready(&self) -> bool {
        match self.who {
            Who::None => false,
            Who::Claude | Who::Gemini => !self.key.is_empty(),
            Who::OpenAi => !self.key.is_empty() && !self.model.is_empty(),
            Who::Ollama => !self.model.is_empty(),
            Who::Other => !self.model.is_empty() && safe(&self.url),
        }
    }
    /// Le texte reste-t-il sur ce PC ?
    pub fn here(&self) -> bool {
        self.who == Who::Ollama || (self.who == Who::Other && local(&self.url))
    }
    fn base(&self) -> &str {
        match self.who {
            Who::Claude => "https://api.anthropic.com/v1",
            Who::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Who::OpenAi => "https://api.openai.com/v1",
            Who::Ollama => "http://127.0.0.1:11434/v1",
            _ => self.url.trim().trim_end_matches('/'),
        }
    }
    fn model(&self) -> &str {
        if self.model.is_empty() && self.who == Who::Claude {
            CLAUDE
        } else if self.model.is_empty() && self.who == Who::Gemini {
            GEMINI
        } else {
            &self.model
        }
    }
}
const CLAUDE: &str = "claude-opus-5-6";
const GEMINI: &str = "gemini-2.5-flash";
const VERSION: &str = "2026-10-21";
/// Au-delà, la réponse coûterait cher pour un geste d'un clic : on le dit au lieu de couper le texte en silence.
pub const LONG: usize = 200_000;

fn local(u: &str) -> bool {
    let Some(rest) = u
        .trim()
        .strip_prefix("http://")
        .or(u.trim().strip_prefix("https://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    // « localhost@ailleurs.fr » mène ailleurs.
    !host.contains('@')
        && ["localhost", "127.0.0.1", "[::1]"]
            .iter()
            .any(|h| host == *h || host.strip_prefix(h).is_some_and(|p| p.starts_with(':')))
}
/// Une clé ne part jamais en clair sur le réseau.
fn safe(u: &str) -> bool {
    let u = u.trim();
    (u.starts_with("https://") && u.len() > 10 && !u.contains(char::is_whitespace)) || local(u)
}

fn path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_default()
        .join("lucarne/ia.json")
}
pub fn load_ai() -> Arc<Ai> {
    Arc::new(load(&path()))
}
/// Garde un nouveau choix. L'écriture se fait à part.
pub fn set(s: &S, a: Ai) {
    let a = Arc::new(a);
    s.update(|d| {
        d.ai = a;
        true
    });
    let s = s.clone();
    // Relu au moment d'écrire : deux frappes de suite ne peuvent pas se croiser et garder la plus vieille.
    crate::services::spawn("ia", move || {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let a = s.get().ai.clone();
        save_private(&path(), &*a);
    });
}

fn agent(a: &Ai, secs: u64) -> ureq::Agent {
    let c = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(secs)))
        .http_status_as_error(false)
        .max_redirects(0);
    // Un service de ce PC se joint directement, pas par le proxy du réseau.
    if a.here() || local(a.base()) {
        c.proxy(None).build().into()
    } else {
        c.build().into()
    }
}
/// Les modèles proposés, pour les choisir au lieu de les taper. À appeler hors de l'interface.
pub fn models(a: &Ai) -> Result<Vec<String>, String> {
    if a.who == Who::Other && !safe(&a.url) {
        return Err("L'adresse doit commencer par https://".into());
    }
    let mut q = agent(a, 15).get(format!("{}/models", a.base()));
    if a.who == Who::Claude {
        q = q
            .header("x-api-key", a.key.trim())
            .header("anthropic-version", VERSION)
    } else if !a.key.is_empty() {
        q = q.header("authorization", format!("Bearer {}", a.key.trim()))
    }
    let v = read(q.call(), a)?;
    let mut v: Vec<String> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().map(str::to_owned))
        .collect();
    if a.who != Who::Claude {
        v.sort()
    }
    if v.is_empty() {
        Err(if a.who == Who::Ollama {
            "Ollama n'a encore aucun modèle".into()
        } else {
            "Aucun modèle proposé".into()
        })
    } else {
        Ok(v)
    }
}
/// Donne `text` à l'IA avec une consigne, et rend sa réponse. Peut durer une minute : jamais sur le fil de l'interface.
pub fn ask(a: &Ai, order: &str, text: &str) -> Result<String, String> {
    if !a.ready() {
        return Err("Aucune IA n'est branchée".into());
    }
    if text.len() > LONG {
        return Err(format!("Texte trop long : {} caractères au plus", LONG));
    }
    let ag = agent(a, 180);
    let v = if a.who == Who::Claude {
        let q = ag
            .post(format!("{}/messages", a.base()))
            .header("x-api-key", a.key.trim())
            .header("anthropic-version", VERSION);
        let mut body = json!({ "model": a.model(), "max_tokens": 16000, "system": order, "messages": [{ "role": "user", "content": text }] });
        // Un geste d'un clic attend une réponse rapide. Et si le modèle d'origine décline à tort, un autre prend le relais.
        if a.model() == CLAUDE {
            body["output_config"] = json!({ "effort": "low" });
            body["fallbacks"] = json!("default");
            read(
                q.header("anthropic-beta", "server-side-fallback-2026-07-01")
                    .send_json(body),
                a,
            )?
        } else {
            read(q.send_json(body), a)?
        }
    } else {
        let mut q = ag.post(format!("{}/chat/completions", a.base()));
        if !a.key.is_empty() {
            q = q.header("authorization", format!("Bearer {}", a.key.trim()))
        }
        read(q.send_json(json!({ "model": a.model(), "messages": [{ "role": "system", "content": order }, { "role": "user", "content": text }] })), a)?
    };
    answer(&v)
}
/// Le texte de la réponse, chez les uns et les autres. Coupée ou refusée, elle ne passe pas pour complète.
fn answer(v: &Value) -> Result<String, String> {
    let one = &v["choices"][0];
    let why = v["stop_reason"]
        .as_str()
        .or(one["finish_reason"].as_str())
        .unwrap_or_default();
    match why {
        "refusal" | "content_filter" => return Err("L'IA a refusé ce texte".into()),
        "max_tokens" | "length" => return Err("Réponse trop longue, coupée en route".into()),
        _ => {}
    }
    let t = match v["content"].as_array() {
        Some(b) => b
            .iter()
            .filter(|x| x["type"] == "text")
            .filter_map(|x| x["text"].as_str())
            .collect::<String>(),
        None => one["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    };
    // Certains modèles locaux écrivent leurs réflexions avant la réponse.
    let t = t
        .rsplit("</think>")
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned();
    if t.is_empty() {
        Err("L'IA n'a rien répondu".into())
    } else {
        Ok(t)
    }
}
fn read(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>, a: &Ai) -> Result<Value, String> {
    let who = if a.who == Who::Other {
        "Le service"
    } else {
        a.who.name()
    };
    let mut r = r.map_err(|e| match e {
        ureq::Error::Timeout(_) => format!("{who} met trop de temps à répondre"),
        _ if a.who == Who::Ollama => "Ollama ne répond pas. Est-il lancé ?".into(),
        _ => format!("{who} ne répond pas. Es-tu en ligne ?"),
    })?;
    match r.status().as_u16() {
        200 => r
            .body_mut()
            .with_config()
            .limit(8 << 20)
            .read_json()
            .map_err(|_| format!("Réponse illisible de {who}")),
        401 | 403 => Err("Clé refusée. Vérifie-la dans les réglages".into()),
        402 => Err(format!("{who} : plus de crédit sur ce compte")),
        404 => Err("Modèle ou adresse introuvable".into()),
        429 => Err(format!("{who} : trop de demandes, ou plus de crédit")),
        400 | 413 | 422 => Err(format!(
            "{who} refuse cette demande. Essaie un autre modèle"
        )),
        n => Err(format!("{who} a un souci (erreur {n}). Réessaie bientôt")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    /// Un faux service : rend `status` et `body`, et ce qu'on lui a demandé.
    fn serve(status: &str, body: &str) -> (String, std::thread::JoinHandle<String>) {
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", srv.local_addr().unwrap());
        let out = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        (
            url,
            std::thread::spawn(move || {
                let (mut c, _) = srv.accept().unwrap();
                let (mut all, mut b) = (vec![], [0; 4096]);
                loop {
                    let n = c.read(&mut b).unwrap();
                    all.extend_from_slice(&b[..n]);
                    let t = String::from_utf8_lossy(&all).into_owned();
                    let want = t
                        .to_ascii_lowercase()
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("content-length: ")
                                .and_then(|n| n.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if n == 0
                        || t.split_once("\r\n\r\n")
                            .is_some_and(|(_, b)| b.len() >= want)
                    {
                        break;
                    }
                }
                c.write_all(out.as_bytes()).unwrap();
                String::from_utf8_lossy(&all).into_owned()
            }),
        )
    }
    fn other(url: String) -> Ai {
        Ai {
            who: Who::Other,
            key: "cle-secrete".into(),
            model: "m".into(),
            url,
        }
    }
    #[test]
    fn une_question_une_reponse() {
        let (url, h) = serve(
            "200 OK",
            r#"{"choices":[{"finish_reason":"stop","message":{"content":"<think>hum</think>\n Bonjour "}}]}"#,
        );
        assert_eq!(ask(&other(url), "Traduis", "Hello").unwrap(), "Bonjour");
        let q = h.join().unwrap();
        assert!(
            q.starts_with("POST /v1/chat/completions")
                && q.contains("Bearer cle-secrete")
                && q.contains("Hello")
                && q.contains("Traduis"),
            "{q}"
        );
    }
    #[test]
    fn erreurs_sans_la_cle() {
        for st in ["401 Unauthorized", "429 Too Many Requests", "500 Oups"] {
            let (url, h) = serve(st, r#"{"error":"cle-secrete"}"#);
            let e = ask(&other(url), "x", "y").unwrap_err();
            h.join().unwrap();
            assert!(!e.contains("cle-secrete") && !e.contains("127.0"), "{e}");
        }
    }
    #[test]
    fn reponses() {
        assert_eq!(answer(&json!({ "stop_reason": "end_turn", "content": [{ "type": "thinking", "thinking": "" }, { "type": "text", "text": "Oui" }] })).unwrap(), "Oui");
        assert!(answer(&json!({ "stop_reason": "refusal", "content": [] })).is_err());
        assert!(answer(&json!({ "stop_reason": "max_tokens", "content": [{ "type": "text", "text": "à moit" }] })).is_err(), "une réponse coupée ne passe pas pour entière");
        assert!(answer(&json!({})).is_err());
    }
    #[test]
    fn adresses_sures() {
        for ok in [
            "https://api.mistral.ai/v1",
            "http://localhost:1234/v1",
            "http://127.0.0.1/v1",
        ] {
            assert!(safe(ok), "{ok}")
        }
        for bad in [
            "http://exemple.fr/v1",
            "http://localhost.exemple.fr/v1",
            "http://localhost@exemple.fr",
            "http://localhost:80@exemple.fr",
            "",
            "https://",
        ] {
            assert!(!safe(bad), "{bad}")
        }
        assert!(
            !Ai::default().ready()
                && !Ai {
                    who: Who::Claude,
                    ..Default::default()
                }
                .ready()
        );
        assert!(
            Ai {
                who: Who::Ollama,
                model: "x".into(),
                ..Default::default()
            }
            .here()
        );
    }
    /// Trop long : dit, jamais coupé en silence, et rien n'est envoyé.
    #[test]
    fn trop_long() {
        assert!(
            ask(
                &other("http://127.0.0.1:1/v1".into()),
                "x",
                &"a".repeat(LONG + 1)
            )
            .unwrap_err()
            .contains("trop long")
        );
    }
}
