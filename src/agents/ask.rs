//! Répondre à un agent depuis l'encoche. Quand Claude Code demande un accord dans T3 Code, il interroge à la fois T3 Code et
//! notre hook : la première réponse vaut, l'autre demande se referme. Sans réponse d'ici, rien ne change pour lui.
use super::*;

/// Une demande en attente, posée par le hook qui la porte et qui vit tant qu'elle dure.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Ask {
    pub from: String, // l'agent
    pub tool: String,
    pub text: String, // tout ce qu'il veut faire, tel quel
    pub at: DateTime<Local>,
    pub pid: u32,
    born: u64,
}
/// Moins que la patience accordée au hook : il se retire de lui-même, sans être coupé.
const WAIT: Duration = Duration::from_secs(9 * 60);
pub const PATIENCE: u32 = 600; // secondes
const ROWS: usize = 9;
const COLS: usize = 56;

fn ask_file(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("ask-{pid}.json"))
}
fn reply_file(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("reply-{pid}.json"))
}
/// Ce que l'outil va faire, en entier : la commande d'abord, puis chaque option qui la change.
fn whole(v: &Value) -> String {
    let i = &v["tool_input"];
    let shell = matches!(v["tool_name"].as_str(), Some("Bash" | "PowerShell"));
    let mut o = i["command"].as_str().unwrap_or_default().to_owned();
    for (k, x) in i.as_object().into_iter().flatten() {
        // Ce qu'une commande dit d'elle-même n'engage à rien : seul compte ce qui sera exécuté.
        let skip = match k.as_str() {
            "command" => x.is_string(),
            "description" | "timeout" => shell,
            _ => false,
        };
        if skip {
            continue;
        }
        if !o.is_empty() {
            o.push('\n')
        }
        o += &match x.as_str() {
            Some(s) => format!("{k} : {s}"),
            _ => format!("{k} : {x}"),
        }
    }
    o
}
/// Une question ou un plan se lit et se répond dans T3 Code, pas par oui ou non.
fn plain(tool: &str) -> bool {
    !tool.is_empty() && !matches!(tool, "AskUserQuestion" | "ExitPlanMode")
}
/// La réponse à une demande précise : un numéro de processus peut resservir, pas l'instant de la demande.
#[derive(Serialize, Deserialize)]
struct Reply {
    at: DateTime<Local>,
    yes: bool,
}
/// Une autre demande de cet agent attend, et ce hook parle d'un autre outil : il ne la referme pas.
pub(super) fn another(dir: &Path, id: &str, v: &Value) -> bool {
    let (tool, text) = (v["tool_name"].as_str().unwrap_or_default(), whole(v));
    let mut l = files(dir).filter_map(|p| peek::<Ask>(&p));
    l.any(|a| a.from == id && (a.tool != tool || a.text != text))
}
fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let l = std::fs::read_dir(dir).into_iter().flatten().flatten();
    l.map(|e| e.path()).filter(|p| {
        let n = p.file_name().unwrap_or_default().to_string_lossy();
        n.starts_with("ask-") && n.ends_with(".json")
    })
}
/// L'agent tourne dans un vrai terminal, où il pose lui-même la question : le faire attendre figerait ce terminal.
fn in_terminal(a: &Agent) -> bool {
    cfg!(target_os = "linux")
        && a.pid
            .and_then(|p| std::fs::read_link(format!("/proc/{}/fd/0", p.0)).ok())
            .is_some_and(|l| l.starts_with("/dev/pts") || l.starts_with("/dev/tty"))
}
/// Côté hook : attend une réponse de la barre. Rien si elle n'est pas là, ou si l'agent est passé à autre chose.
pub fn wait(dir: &Path, id: &str, v: &Value) -> Option<bool> {
    let tool = v["tool_name"].as_str().unwrap_or_default();
    let agent = agent_file(dir, id);
    if !plain(tool) || !peek::<Agent>(&agent).is_some_and(|a| a.t3 && !in_terminal(&a)) {
        return None;
    }
    let pid = std::process::id();
    let (p, reply) = (ask_file(dir, pid), reply_file(dir, pid));
    let _ = std::fs::remove_file(&reply);
    let at = Local::now();
    save_private(
        &p,
        &Ask {
            from: id.into(),
            tool: tool.into(),
            text: whole(v),
            at,
            pid,
            born: Procs::default().born(pid).unwrap_or(0),
        },
    );
    let mut said = None;
    if ring() {
        let now = std::time::Instant::now;
        let (end, mut there) = (now() + WAIT, now());
        while now() < end {
            // Un fichier retiré : la barre laisse T3 Code s'en charger. Une réponse arrivée trop tard ne compte pas.
            if !p.exists() || !peek::<Agent>(&agent).is_some_and(|a| a.phase == Phase::Waits) {
                break;
            }
            said = peek::<Reply>(&reply).filter(|r| r.at == at).map(|r| r.yes);
            if said.is_some() {
                break;
            }
            // Barre fermée ou relancée : plus personne pour répondre d'ici.
            if there.elapsed() > Duration::from_secs(5) {
                if !ring() {
                    break;
                }
                there = now()
            }
            std::thread::sleep(Duration::from_millis(200))
        }
    }
    let _ = (std::fs::remove_file(&p), std::fs::remove_file(&reply));
    ring();
    said
}
/// La réponse, dans les mots de Claude Code.
pub fn decision(yes: bool) -> String {
    let d = if yes {
        serde_json::json!({"behavior": "allow"})
    } else {
        serde_json::json!({"behavior": "deny", "message": "La personne a refusé depuis Lucarne."})
    };
    serde_json::json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": d}})
        .to_string()
}

/// Côté barre : les demandes encore portées par leur hook, la plus ancienne d'abord.
pub(super) fn pending(dir: &Path, procs: &mut Procs, wins: &[Win]) -> Vec<Ask> {
    // T3 Code est devant : c'est là qu'on répond. Deux cartes pour une question, et l'une finirait par mentir.
    let there = wins
        .iter()
        .any(|w| w.active && t3::window("", std::slice::from_ref(w)).is_some());
    let mut v = vec![];
    for p in files(dir) {
        let Some(a) = peek::<Ask>(&p) else { continue };
        // L'état de l'agent est relu après sa demande : une liste d'avant la dirait déjà close.
        let alive = procs.born(a.pid) == Some(a.born)
            && peek::<Agent>(&agent_file(dir, &a.from)).is_some_and(|x| x.phase == Phase::Waits);
        if alive && !there {
            v.push(a)
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
    v.sort_by_key(|a| (a.at, a.pid));
    v
}
pub fn answer(s: &S, a: &Ask, yes: bool) {
    let (s, a) = (s.clone(), a.clone());
    crate::services::spawn("reponse", move || {
        let (d, pid) = (dir(), a.pid);
        // La même demande, portée par le même hook : jamais une autre qui aurait pris sa place.
        if peek::<Ask>(&ask_file(&d, pid)).as_ref() == Some(&a)
            && Procs::default().born(pid) == Some(a.born)
        {
            save_private(&reply_file(&d, pid), &Reply { at: a.at, yes });
            s.toast(if yes {
                "Accord envoyé à Claude"
            } else {
                "Refus envoyé à Claude"
            })
        } else {
            s.toast("Déjà répondu dans T3 Code")
        }
        // Une réponse que plus personne ne lit ne reste pas là.
        std::thread::sleep(Duration::from_secs(2));
        let _ = std::fs::remove_file(reply_file(&d, pid));
        stir(&s)
    })
}
impl Ask {
    /// Pour les images de démonstration.
    #[cfg(any(test, target_os = "linux"))]
    pub fn sample() -> Ask {
        Ask {
            from: "Claude Code".into(),
            tool: "Bash".into(),
            text: "cargo build --release && ./install.sh".into(),
            at: Local::now(),
            pid: 0,
            born: 0,
        }
    }
    /// Ce qu'il demande, en mots.
    pub fn title(&self) -> String {
        match self.tool.as_str() {
            "Bash" | "PowerShell" => "Claude veut lancer cette commande".into(),
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
                "Claude veut modifier ce fichier".into()
            }
            "WebFetch" => "Claude veut ouvrir cette page".into(),
            x => format!("Claude veut utiliser {x}"),
        }
    }
    /// Les lignes à montrer. Rien si tout ne tient pas : on n'approuve pas ce qu'on ne peut pas lire.
    pub fn rows(&self) -> Option<Vec<String>> {
        let mut v = vec![];
        for l in self.text.split('\n') {
            let c: Vec<char> = l.chars().flat_map(seen).collect();
            if c.is_empty() {
                v.push(String::new())
            }
            // Une ligne coupée ici le montre : elle ne passe pas pour deux commandes.
            let n = c.chunks(COLS - 1).len();
            v.extend(c.chunks(COLS - 1).enumerate().map(|(i, x)| {
                let mut l: String = x.iter().collect();
                if i + 1 < n {
                    l.push('↩')
                }
                l
            }));
            if v.len() > ROWS {
                return None;
            }
        }
        (!self.text.trim().is_empty()).then_some(v)
    }
}
/// Un caractère qui se cache ou retourne le texte se montre par son numéro : la commande lue est celle qui sera lancée.
fn seen(c: char) -> Vec<char> {
    let odd = c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{2800}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{e0000}'..='\u{e0fff}');
    if odd {
        format!("⟨{:x}⟩", c as u32).chars().collect()
    } else {
        vec![c]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn ask(text: &str) -> Ask {
        Ask {
            from: "claude:a".into(),
            tool: "Bash".into(),
            text: text.into(),
            at: Local::now(),
            pid: std::process::id(),
            born: Procs::default().born(std::process::id()).unwrap(),
        }
    }
    #[test]
    fn tout_se_lit_ou_rien_ne_s_approuve() {
        let v = json!({"tool_input": {"command": "rm x", "description": "Affiche la date", "dangerouslyDisableSandbox": true}});
        assert!(
            whole(&v).contains("Affiche la date"),
            "outil inconnu : tout se montre"
        );
        let mut v = v;
        v["tool_name"] = "Bash".into();
        assert_eq!(whole(&v), "rm x\ndangerouslyDisableSandbox : true");
        let v = json!({"tool_name": "mcp__x", "tool_input": {"command": ["rm", "/"]}});
        assert_eq!(whole(&v), "command : [\"rm\",\"/\"]");
        assert_eq!(ask("a\r\nb").rows().unwrap(), ["a⟨d⟩", "b"]);
        assert_eq!(ask("ls\n\npwd").rows().unwrap(), ["ls", "", "pwd"]);
        assert_eq!(ask("a\u{202e}b\r").rows().unwrap(), ["a⟨202e⟩b⟨d⟩"]);
        assert_eq!(
            ask(&"x".repeat(COLS + 1)).rows().unwrap()[0].chars().last(),
            Some('↩')
        );
        assert!(ask(&"x\n".repeat(ROWS + 1)).rows().is_none());
        assert!(ask(" ").rows().is_none());
        assert!(!plain("AskUserQuestion") && !plain("") && plain("Bash"));
    }
    #[test]
    fn demandes_vivantes() {
        let d = std::env::temp_dir().join(format!("lucarne demandes {}", std::process::id()));
        let me = ask("ls");
        let mut a = super::super::tests::agent("claude:a", Phase::Waits);
        let mut procs = Procs::default();
        let put = || save_private(&ask_file(&d, me.pid), &me);
        save_private(&agent_file(&d, &a.id), &a);
        put();
        assert_eq!(pending(&d, &mut procs, &[]).len(), 1);
        // Un outil d'avant qui finit en retard ne referme pas la demande ; le sien, oui.
        let done = |c: &str| json!({"tool_name": "Bash", "tool_input": {"command": c}});
        assert!(another(&d, "claude:a", &done("pwd")) && !another(&d, "claude:a", &done("ls")));
        assert!(!another(&d, "claude:b", &done("pwd")));
        // T3 Code passe devant : la carte se retire, et le hook avec elle.
        let w = Win {
            title: "x - T3 Code (Beta)".into(),
            active: true,
            ..Default::default()
        };
        assert!(pending(&d, &mut procs, &[w]).is_empty());
        assert!(!ask_file(&d, me.pid).exists());
        // L'agent a repris : plus rien à demander.
        put();
        a.phase = Phase::Works;
        save_private(&agent_file(&d, &a.id), &a);
        assert!(pending(&d, &mut procs, &[]).is_empty());
        let _ = std::fs::remove_dir_all(d);
        assert!(decision(true).contains("\"behavior\":\"allow\""));
        assert!(decision(false).contains("\"behavior\":\"deny\""));
    }
}
