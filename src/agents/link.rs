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
    pub quotas: Option<bool>, // rien : pas de réglage à part
}
pub fn all() -> Vec<Link> {
    Kind::ALL
        .into_iter()
        .map(|kind| Link {
            kind,
            found: kind.home().is_dir(),
            on: read(&kind.hooks()).is_ok_and(|m| old_exe(&m, kind).is_some()),
            quotas: kind.line().map(|p| {
                read(&p).is_ok_and(|m| {
                    m.get("statusLine")
                        .and_then(|l| l["command"].as_str())
                        .is_some_and(|c| our_line(c, kind))
                })
            }),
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
        if old != exe && all().iter().any(|l| l.kind == k && l.quotas == Some(true)) {
            let _ = set_line(k, true);
        }
    }
}

// ---------- ligne d'état ----------
fn our_line(c: &str, k: Kind) -> bool {
    c.ends_with(&format!(" agent line {}", k.id())) && c.to_lowercase().contains("lucarne")
}
fn kept_path() -> PathBuf {
    data_dir().join("agents-lignes.json")
}
/// La commande que l'utilisateur avait mise avant la nôtre.
pub fn before(k: Kind) -> Option<String> {
    read(&kept_path()).ok()?.get(k.id())?["command"]
        .as_str()
        .map(String::from)
}
fn edit_line(m: &mut Fields, k: Kind, exe: Option<&str>, kept: &mut Fields) {
    let old = m.get("statusLine").cloned();
    let mine = old
        .as_ref()
        .and_then(|l| l["command"].as_str())
        .is_some_and(|c| our_line(c, k));
    match exe {
        Some(exe) => {
            // Déjà la nôtre : celle d'avant est gardée depuis longtemps.
            if !mine {
                match &old {
                    Some(l) => kept.insert(k.id().into(), l.clone()),
                    None => kept.shift_remove(k.id()),
                };
            }
            let mut l = old.filter(Value::is_object).unwrap_or_else(|| json!({}));
            l["type"] = "command".into();
            l["command"] = format!("{exe} agent line {}", k.id()).into();
            // Sans ligne à elle, Antigravity garde la sienne au-dessus de la nôtre, qui est vide.
            if k == Kind::Agy && !kept.contains_key(k.id()) {
                l["stack_with_default"] = true.into()
            }
            m.insert("statusLine".into(), l);
        }
        None if mine => {
            match kept.shift_remove(k.id()) {
                Some(l) => m.insert("statusLine".into(), l),
                None => m.shift_remove("statusLine"),
            };
        }
        None => {}
    }
}
pub fn set_line(k: Kind, on: bool) -> Result<(), String> {
    let Some(p) = k.line() else { return Ok(()) };
    let (was, mut kept) = (read(&p)?, read(&kept_path())?);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy();
    let exe = if cfg!(windows) {
        // Bash ou PowerShell, selon le PC : seul un chemin sans espace se lit pareil dans les deux.
        if on && exe.contains(' ') {
            return Err(
                "Impossible ici : le dossier de Lucarne contient une espace dans son nom".into(),
            );
        }
        exe.replace('\\', "/")
    } else {
        format!("\"{exe}\"")
    };
    let mut m = was.clone();
    edit_line(&mut m, k, on.then_some(exe.as_str()), &mut kept);
    if m == was {
        return Ok(());
    }
    // Celle d'avant est à l'abri avant d'être remplacée ; au retour, elle n'est oubliée qu'une fois remise.
    if on {
        crate::state::save_private(&kept_path(), &kept)
    }
    write(&p, &m)?;
    if !on {
        crate::state::save_private(&kept_path(), &kept)
    }
    Ok(())
}

// ---------- outils de Lucarne ----------
/// Donne à cet assistant les outils de Lucarne. Claude Code s'en charge lui-même ; Antigravity lit un fichier.
pub fn tools(k: Kind) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy();
    match k {
        Kind::Agy => {
            let p = dirs::home_dir()
                .unwrap_or_default()
                .join(".gemini/config/mcp_config.json");
            let mut m = read(&p)?;
            serve(&mut m, &exe)?;
            write(&p, &m)
        }
        _ => {
            let args = [
                "mcp", "add", "--scope", "user", "lucarne", "--", &exe, "mcp",
            ];
            let r = commands(k.id())
                .into_iter()
                .find_map(|mut c| c.args(args).output().ok())
                .ok_or_else(|| format!("{} ne se lance pas", k.name()))?;
            if r.status.success() {
                Ok(())
            } else {
                Err(format!("{} a refusé", k.name()))
            }
        }
    }
}
/// Cet outil connaît-il déjà Lucarne ? Son nom ailleurs dans le fichier, un dossier de projet par exemple, ne compte pas.
pub fn served(p: &Path) -> bool {
    read(p).is_ok_and(|m| knows(&m))
}
fn knows(m: &Fields) -> bool {
    m.get("mcpServers").and_then(|x| x.get("lucarne")).is_some()
}
fn serve(m: &mut Fields, exe: &str) -> Result<(), String> {
    m.entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("Son fichier est écrit d'une façon que Lucarne ne connaît pas")?
        .insert("lucarne".into(), json!({"command": exe, "args": ["mcp"]}));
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
    /// Branché puis débranché, le fichier revient mot pour mot, dans le même ordre.
    #[test]
    fn outils_sans_toucher_aux_autres() {
        let mut m: Fields =
            serde_json::from_str(r#"{"a":1,"mcpServers":{"autre":{"command":"x"}}}"#).unwrap();
        let far = json!({"projects": {"/home/x/lucarne": {}}});
        assert!(!knows(far.as_object().unwrap()) && !knows(&m));
        serve(&mut m, "/bin/lucarne").unwrap();
        assert!(knows(&m));
        assert!(m["a"] == 1 && m["mcpServers"]["autre"]["command"] == "x");
        assert_eq!(m["mcpServers"]["lucarne"]["args"][0], "mcp");
        let mut odd: Fields = serde_json::from_str(r#"{"mcpServers":3}"#).unwrap();
        assert!(serve(&mut odd, "x").is_err());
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
    fn ligne_d_avant_rendue() {
        let mine = json!({"type": "command", "command": "ma-ligne.sh", "padding": 2});
        for was in [obj(json!({"statusLine": mine})), obj(json!({"a": 1}))] {
            let (mut m, mut kept) = (was.clone(), Fields::new());
            for _ in 0..2 {
                edit_line(&mut m, Kind::Claude, Some("\"/x/lucarne\""), &mut kept);
                assert_eq!(
                    m["statusLine"]["command"],
                    "\"/x/lucarne\" agent line claude"
                );
            }
            assert_eq!(kept.contains_key("claude"), was.contains_key("statusLine"));
            edit_line(&mut m, Kind::Claude, None, &mut kept);
            assert_eq!((m, kept.len()), (was, 0));
        }
        // Changée à la main entre-temps : elle n'est plus à nous, on n'y touche pas.
        let mut m = obj(json!({"statusLine": mine}));
        edit_line(&mut m, Kind::Claude, None, &mut Fields::new());
        assert_eq!(m["statusLine"], mine);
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
