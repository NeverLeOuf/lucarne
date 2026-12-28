//! Brancher un agent sur Lucarne, et le débrancher : quelques lignes dans ses propres réglages, sans toucher au reste.
use crate::state::data_dir;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

type Fields = Map<String, Value>;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Claude,
    Codex,
    Agy,
}
impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Claude, Kind::Codex, Kind::Agy];
    pub fn id(self) -> &'static str {
        match self {
            Kind::Claude => "claude",
            Kind::Codex => "codex",
            Kind::Agy => "agy",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Claude => "Claude Code",
            Kind::Codex => "Codex",
            Kind::Agy => "Antigravity",
        }
    }
    pub fn of(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }
    /// Son dossier : s'il existe, l'agent a déjà servi sur ce PC.
    fn home(self) -> PathBuf {
        let home = dirs::home_dir().unwrap_or_default();
        let own = |k: &str, d: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map_or_else(|| home.join(d), PathBuf::from)
        };
        match self {
            Kind::Claude => own("CLAUDE_CONFIG_DIR", ".claude"),
            Kind::Codex => own("CODEX_HOME", ".codex"),
            Kind::Agy => home.join(".gemini/antigravity-cli"),
        }
    }
    /// Où il lit ses hooks.
    fn hooks(self) -> PathBuf {
        match self {
            Kind::Claude => self.home().join("settings.json"),
            Kind::Codex => self.home().join("hooks.json"),
            Kind::Agy => dirs::home_dir()
                .unwrap_or_default()
                .join(".gemini/config/hooks.json"),
        }
    }
    /// Où il lit sa ligne d'état, la seule à connaître ses quotas. Codex les note dans son journal.
    fn line(self) -> Option<PathBuf> {
        (self != Kind::Codex).then(|| self.home().join("settings.json"))
    }
    /// Les moments qui comptent, et un filtre.
    fn events(self) -> Vec<(&'static str, &'static str)> {
        let mut v = match self {
            Kind::Agy => vec![("PreInvocation", ""), ("Stop", "")],
            _ => vec![
                ("UserPromptSubmit", ""),
                ("PermissionRequest", ""),
                ("PostToolUse", ""),
                ("Stop", ""),
                ("SessionEnd", ""),
            ],
        };
        match self {
            Kind::Claude => {
                v.push(("StopFailure", ""));
                v.push((
                    "Notification",
                    "elicitation_dialog|elicitation_url_dialog|quota_auto_resume_fired",
                ));
                if new_claude() {
                    v.push(("Interrupt", ""))
                }
            }
            Kind::Codex => v.push(("Interrupt", "")),
            Kind::Agy => {}
        }
        v
    }
}
/// « Interrupt » date de Claude Code 2.1.335. Une version plus ancienne, ou inconnue, n'en entend pas parler.
fn new_claude() -> bool {
    if cfg!(test) {
        return true;
    }
    commands("claude").into_iter().any(|mut c| {
        c.arg("--version")
            .output()
            .is_ok_and(|o| recent(&String::from_utf8_lossy(&o.stdout)))
    })
}
/// Un outil en ligne de commande, là où il peut être : la session n'a pas toujours `~/.local/bin` dans son chemin.
fn commands(id: &str) -> [std::process::Command; 2] {
    let local = dirs::home_dir()
        .unwrap_or_default()
        .join(".local/bin")
        .join(id);
    [PathBuf::from(id), local].map(|p| {
        let mut c = std::process::Command::new(p);
        c.stdin(std::process::Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // sans console
        c
    })
}
fn recent(v: &str) -> bool {
    let n: Vec<u32> = v
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .split('.')
        .filter_map(|x| x.parse().ok())
        .collect();
    n.len() == 3 && n >= vec![2, 1, 335]
}

/// Où en est un agent.
#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub kind: Kind,
    pub found: bool,
    pub on: bool,
}
pub fn all() -> Vec<Link> {
    Kind::ALL
        .into_iter()
        .map(|kind| Link {
            kind,
            found: kind.home().is_dir(),
            on: read(&kind.hooks()).is_ok_and(|m| old_exe(&m, kind).is_some()),
        })
        .collect()
}

// ---------- hooks ----------
/// Le chemin de Lucarne dans une commande à nous ; rien si elle vient d'ailleurs.
fn ours(h: &Value, k: Kind) -> Option<PathBuf> {
    let c = h["command"].as_str()?;
    let exe = if h["args"] == json!(["agent", k.id()]) {
        c
    } else {
        c.strip_suffix(&format!(" agent {}", k.id()))?
            .trim_matches('"')
    };
    exe.to_lowercase().contains("lucarne").then(|| exe.into())
}
fn handler(k: Kind, exe: &Path, event: &str) -> Value {
    let exe = exe.to_string_lossy();
    // PowerShell prendrait un chemin entre guillemets pour du texte : sous Windows, Claude Code lance le programme lui-même.
    let mut h = if cfg!(windows) && k == Kind::Claude {
        json!({"type": "command", "command": exe, "args": ["agent", k.id()], "timeout": 10})
    } else {
        json!({"type": "command", "command": format!("\"{exe}\" agent {}", k.id()), "timeout": 10})
    };
    if k == Kind::Codex && matches!(event, "SessionEnd" | "Interrupt") {
        h["timeout"] = 3.into()
    }
    // Un accord demandé dans T3 Code peut se donner d'ici : le hook attend la réponse, sans retenir T3 Code.
    if k == Kind::Claude && event == "PermissionRequest" {
        h["timeout"] = super::ask::PATIENCE.into()
    }
    // Après chaque outil : l'agent n'a pas à nous attendre.
    if k == Kind::Claude && event == "PostToolUse" {
        h["async"] = true.into()
    }
    h
}
fn old_exe(m: &Fields, k: Kind) -> Option<PathBuf> {
    let groups = |v: &Value| -> Vec<Value> { v.as_array().cloned().unwrap_or_default() };
    if k == Kind::Agy {
        return groups(&m.get("lucarne")?["Stop"])
            .iter()
            .find_map(|h| ours(h, k));
    }
    m.get("hooks")?
        .as_object()?
        .values()
        .flat_map(groups)
        .flat_map(|g| groups(&g["hooks"]))
        .find_map(|h| ours(&h, k))
}
/// Pose ou retire nos hooks ; ceux des autres gardent leur place.
fn edit(m: &mut Fields, k: Kind, exe: Option<&Path>) -> Result<(), String> {
    if k == Kind::Agy {
        m.shift_remove("lucarne");
        if let Some(exe) = exe {
            let e: Fields = k
                .events()
                .into_iter()
                .map(|(e, _)| (e.to_owned(), json!([handler(k, exe, e)])))
                .collect();
            m.insert("lucarne".into(), e.into());
        }
        return Ok(());
    }
    let odd = || "Ses hooks sont écrits d'une façon que Lucarne ne connaît pas".to_owned();
    let hooks = m
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(odd)?;
    for g in hooks.values_mut() {
        let g = g.as_array_mut().ok_or_else(odd)?;
        g.retain_mut(|g| {
            let Some(h) = g["hooks"].as_array_mut() else {
                return true;
            };
            let n = h.len();
            h.retain(|h| ours(h, k).is_none());
            h.len() == n || !h.is_empty()
        });
    }
    hooks.retain(|_, g| g.as_array().is_none_or(|g| !g.is_empty()));
    for (e, only) in exe.map_or(vec![], |_| k.events()) {
        let Some(exe) = exe else { break };
        let mut g = json!({"hooks": [handler(k, exe, e)]});
        if !only.is_empty() {
            g["matcher"] = only.into()
        }
        if let Some(l) = hooks.entry(e).or_insert_with(|| json!([])).as_array_mut() {
            l.push(g)
        }
    }
    if hooks.is_empty() {
        m.shift_remove("hooks");
    }
    Ok(())
}
pub fn set(k: Kind, on: bool) -> Result<(), String> {
    let p = k.hooks();
    let was = read(&p)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut m = was.clone();
    if on || old_exe(&m, k).is_some() {
        edit(&mut m, k, on.then_some(exe.as_path()))?
    }
    if m == was { Ok(()) } else { write(&p, &m) }
}
/// Au lancement : Lucarne a pu changer de place, ou apprendre un nouveau moment.
pub fn refresh() {
    tidy();
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    for k in Kind::ALL {
        let Some(old) = read(&k.hooks()).ok().and_then(|m| old_exe(&m, k)) else {
            continue;
        };
        // Une autre Lucarne, encore là, garde la main : une version d'essai ne détourne rien.
        if old != exe && old.exists() {
            continue;
        }
        let _ = set(k, true);
    }
}

// ---------- ce que Lucarne posait avant ----------
/// Jusqu'à la 0.23, Lucarne lisait les quotas dans la ligne d'état des agents et leur prêtait ses propres outils.
/// Chaque fichier retrouve ce qu'il avait avant ; ce qui vient de quelqu'un d'autre n'est pas touché.
fn tidy() {
    for k in Kind::ALL {
        let _ = line_back(k);
    }
    let home = dirs::home_dir().unwrap_or_default();
    let p = home.join(".gemini/config/mcp_config.json");
    if let Ok(mut m) = read(&p)
        && untool(&mut m)
    {
        let _ = write(&p, &m);
    }
    // Claude Code tient lui-même ce fichier-là : c'est à lui qu'on demande.
    if read(&home.join(".claude.json")).is_ok_and(|mut m| untool(&mut m)) {
        commands("claude").into_iter().any(|mut c| {
            c.args(["mcp", "remove", "--scope", "user", "lucarne"])
                .output()
                .is_ok()
        });
    }
}
/// Retire nos outils. Faux : il n'y en avait pas.
fn untool(m: &mut Fields) -> bool {
    let Some(x) = m.get_mut("mcpServers").and_then(Value::as_object_mut) else {
        return false;
    };
    let ours = x.get("lucarne").is_some_and(|l| {
        l["args"] == json!(["mcp"])
            && l["command"]
                .as_str()
                .is_some_and(|c| c.to_lowercase().contains("lucarne"))
    });
    if ours {
        x.shift_remove("lucarne");
    }
    ours
}
fn our_line(c: &str, k: Kind) -> bool {
    c.ends_with(&format!(" agent line {}", k.id())) && c.to_lowercase().contains("lucarne")
}
fn kept_path() -> PathBuf {
    data_dir().join("agents-lignes.json")
}
/// Remet la ligne d'état d'avant, ou aucune. Changée à la main entre-temps, elle n'est plus à nous.
fn unline(m: &mut Fields, k: Kind, kept: &mut Fields) {
    let mine = m
        .get("statusLine")
        .and_then(|l| l["command"].as_str())
        .is_some_and(|c| our_line(c, k));
    if !mine {
        return;
    }
    match kept.shift_remove(k.id()) {
        Some(l) => m.insert("statusLine".into(), l),
        None => m.shift_remove("statusLine"),
    };
}
fn line_back(k: Kind) -> Result<(), String> {
    let Some(p) = k.line() else { return Ok(()) };
    let (was, mut kept) = (read(&p)?, read(&kept_path())?);
    let mut m = was.clone();
    unline(&mut m, k, &mut kept);
    if m != was {
        // Elle n'est oubliée qu'une fois remise.
        write(&p, &m)?;
        crate::state::save_private(&kept_path(), &kept)
    }
    Ok(())
}

// ---------- fichiers des autres ----------
fn read(p: &Path) -> Result<Fields, String> {
    let bad = || format!("{} est illisible : rien n'a été changé", p.display());
    match std::fs::read(p) {
        Ok(b) if b.iter().all(u8::is_ascii_whitespace) => Ok(Fields::new()),
        Ok(b) => serde_json::from_slice(&b).map_err(|_| bad()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Fields::new()),
        Err(_) => Err(bad()),
    }
}
/// Garde une copie de l'original la première fois, ses droits, et le lien s'il en est un.
fn write(p: &Path, m: &Fields) -> Result<(), String> {
    let e = |e: std::io::Error| format!("{} : {e}", p.display());
    let p = &std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(e)?
    }
    let copy = p.with_extension("json.avant-lucarne");
    if p.exists() && !copy.exists() {
        std::fs::copy(p, copy).map_err(e)?;
    }
    let tmp = p.with_extension(format!("lucarne{}", std::process::id()));
    let mut b = serde_json::to_vec_pretty(m).map_err(|e| e.to_string())?;
    b.push(b'\n');
    std::fs::write(&tmp, b)
        .and_then(|_| {
            if let Ok(x) = std::fs::metadata(p) {
                std::fs::set_permissions(&tmp, x.permissions())?
            }
            std::fs::rename(&tmp, p)
        })
        .map_err(|x| {
            let _ = std::fs::remove_file(&tmp);
            e(x)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn obj(v: Value) -> Fields {
        v.as_object().unwrap().clone()
    }
    /// Ce que les versions d'avant avaient posé s'en va, et rien d'autre.
    #[test]
    fn anciens_ajouts_retires() {
        let old = json!({"type": "command", "command": "\"/x/lucarne\" agent line claude"});
        let mine = json!({"type": "command", "command": "ma-ligne.sh", "padding": 2});
        let mut m = obj(json!({"a": 1, "statusLine": old}));
        unline(&mut m, Kind::Claude, &mut Fields::new());
        assert_eq!(m, obj(json!({"a": 1})));
        let mut m = obj(json!({"statusLine": old}));
        let mut kept = obj(json!({"claude": mine}));
        unline(&mut m, Kind::Claude, &mut kept);
        assert!(m["statusLine"] == mine && kept.is_empty());
        unline(&mut m, Kind::Claude, &mut kept);
        assert_eq!(m["statusLine"], mine, "celle de quelqu'un d'autre reste");
        let mut m = obj(
            json!({"mcpServers": {"autre": {"command": "x"}, "lucarne": {"command": "/x/lucarne", "args": ["mcp"]}}}),
        );
        assert!(untool(&mut m) && !untool(&mut m));
        assert_eq!(m, obj(json!({"mcpServers": {"autre": {"command": "x"}}})));
        let far = json!({"projects": {"/home/x/lucarne": {}}, "mcpServers": {"lucarne": {"command": "ailleurs"}}});
        assert!(!untool(&mut obj(far)));
    }
    #[test]
    fn aller_retour() {
        let exe = Path::new("/home/moi/mes applis/lucarne");
        for (k, v) in [
            (
                Kind::Claude,
                json!({"zed": 1, "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "son.sh"}]}]}, "model": "opus"}),
            ),
            (Kind::Claude, json!({})),
            (Kind::Codex, json!({"description": "à moi"})),
            (Kind::Agy, json!({"autre": {"Stop": []}})),
        ] {
            let was = obj(v);
            let mut m = was.clone();
            edit(&mut m, k, Some(exe)).unwrap();
            assert_eq!(old_exe(&m, k).as_deref(), Some(exe), "{k:?}");
            let once = m.clone();
            edit(&mut m, k, Some(exe)).unwrap();
            assert_eq!(m, once, "deux fois ne double rien");
            edit(&mut m, k, None).unwrap();
            assert_eq!(
                serde_json::to_string(&m).unwrap(),
                serde_json::to_string(&was).unwrap()
            );
            assert_eq!(old_exe(&m, k), None);
        }
        let mut odd = obj(json!({"hooks": []}));
        assert!(edit(&mut odd, Kind::Claude, Some(exe)).is_err());
    }
    #[test]
    fn fichier_abime_laisse_tel_quel() {
        let d = std::env::temp_dir().join(format!("lucarne liens {}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("settings.json");
        std::fs::write(&p, "{ // note\n}").unwrap();
        assert!(read(&p).is_err());
        std::fs::write(&p, "{\"b\":1,\"a\":2}").unwrap();
        let mut m = read(&p).unwrap();
        m.insert("c".into(), 3.into());
        write(&p, &m).unwrap();
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.find("\"b\"") < s.find("\"a\"") && s.contains("\"c\""));
        assert_eq!(
            std::fs::read_to_string(d.join("settings.json.avant-lucarne")).unwrap(),
            "{\"b\":1,\"a\":2}"
        );
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn versions() {
        assert!(recent("2.1.358 (Claude Code)") && recent("2.2.0") && recent("3.0.1"));
        assert!(!recent("2.1.334") && !recent("") && !recent("claude"));
    }
}
