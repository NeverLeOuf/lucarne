//! Les agents de code (Claude Code, Codex, Antigravity) et les builds GitHub : qui travaille, qui attend, qui a fini.
//! L'agent prévient lui-même : son « hook » lance `lucarne agent …`, qui pose un petit fichier d'état, puis sonne la barre.
//! Rien n'est sondé tant qu'aucun agent ne tourne, et aucun texte échangé avec l'agent n'est gardé.
pub mod github;
pub mod link;
use crate::state::*;
use chrono::{DateTime, Duration as Span, Local};
use link::Kind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Works,
    Waits,
    Done,
    /// Interrompu par l'utilisateur : rien à annoncer.
    Rests,
}
/// Un agent, tel que son fichier d'état le décrit.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Agent {
    pub id: String,
    pub who: String,
    pub place: PathBuf, // dossier où il travaille
    pub phase: Phase,
    pub note: String,           // ce qu'il attend, en mots
    pub since: DateTime<Local>, // début de la phase
    pub at: DateTime<Local>,    // dernier signe de vie
    /// Le programme de l'agent et l'heure de son lancement : un numéro peut resservir.
    pub pid: Option<(u32, u64)>,
    pub pids: Vec<u32>, // lui, puis ses parents : l'un d'eux possède la fenêtre
    pub tab: Option<[String; 3]>, // onglet de Konsole : service, fenêtre, session
}
impl Agent {
    /// Le nom du dossier, assez pour reconnaître le projet.
    pub fn folder(&self) -> String {
        self.place
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned())
    }
    /// Nom court, pour l'encoche.
    pub fn short(&self) -> &str {
        self.who.split(' ').next().unwrap_or_default()
    }
    /// Sa fenêtre : celle du parent le plus proche. Un terminal en ouvre souvent plusieurs, le titre départage.
    pub fn window<'a>(&self, wins: &'a [Win]) -> Option<&'a Win> {
        let pid = self
            .pids
            .iter()
            .find(|p| wins.iter().any(|w| w.pid == **p))?;
        let mine = || wins.iter().filter(|w| w.pid == *pid);
        let named = |s: &str| {
            let s = s.to_lowercase();
            (!s.is_empty())
                .then(|| mine().find(|w| w.title.to_lowercase().contains(&s)))
                .flatten()
        };
        named(&self.folder())
            .or_else(|| named(self.short()))
            .or_else(|| mine().next())
    }
    /// Il garde le PC éveillé : au travail, ou en attente depuis peu. Sans nouvelles depuis trois heures, il est oublié.
    fn busy(&self, now: DateTime<Local>) -> bool {
        match self.phase {
            Phase::Works => now - self.at < LOST,
            Phase::Waits => now - self.since < Span::minutes(15),
            _ => false,
        }
    }
}
const LOST: Span = Span::hours(3);

/// Une limite d'usage de l'abonnement.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Quota {
    pub who: String,
    pub name: String,
    pub used: f32,    // 0 à 100
    pub minutes: i64, // durée de la période ; 0 : inconnue
    pub resets: Option<DateTime<Local>>,
    pub at: DateTime<Local>,
}
impl Quota {
    /// À partir d'ici, l'encoche en parle.
    pub const HIGH: f32 = 80.0;
    pub fn alive(&self, now: DateTime<Local>) -> bool {
        self.resets.is_none_or(|r| r > now) && now - self.at < Span::days(8)
    }
    /// Au rythme actuel, l'instant où il sera épuisé, si c'est avant qu'il se renouvelle.
    pub fn empty_at(&self) -> Option<DateTime<Local>> {
        let (resets, all) = (self.resets?, self.minutes as f64 * 60.0);
        let gone = all - (resets - self.at).num_seconds() as f64;
        // Trop tôt dans la période, un rythme ne veut rien dire.
        if all <= 0.0 || gone < all * 0.1 || self.used < 1.0 || self.used >= 100.0 {
            return None;
        }
        let left = (100.0 - self.used as f64) * gone / self.used as f64;
        let end = self.at + Span::seconds(left as i64);
        (end < resets).then_some(end)
    }
}
/// Ce qui vient de se passer, à annoncer une fois.
#[derive(Clone, PartialEq, Debug)]
pub struct News {
    pub title: String,
    pub body: String,
    pub phase: Phase,
    pub from: From,
}
#[derive(Clone, PartialEq, Debug)]
pub enum From {
    Agent(String),
    Web(String),
}
/// Tout le sujet, remplacé en entier à chaque changement.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Agents {
    pub list: Vec<Agent>,
    pub quotas: Vec<Quota>,
    pub checks: Vec<github::Check>,
    pub trouble: Option<String>, // GitHub ne répond pas
    pub awake: bool,             // le PC est tenu éveillé pour un agent
    pub news: Option<News>,
    pub seq: u64,
}
impl Agents {
    /// Une annonce, sauf en silence.
    fn tell(&mut self, n: News, quiet: bool) {
        if !quiet {
            (self.news, self.seq) = (Some(n), self.seq + 1)
        }
    }
    /// Les quotas proches de la fin, le plus entamé d'abord.
    pub fn high(&self, now: DateTime<Local>) -> Vec<&Quota> {
        let mut v: Vec<_> = self
            .quotas
            .iter()
            .filter(|q| q.used >= Quota::HIGH && q.alive(now))
            .collect();
        v.sort_by(|a, b| b.used.total_cmp(&a.used));
        v
    }
}
/// Modifie le sujet, et ne réveille l'interface que s'il a changé.
fn change(s: &S, f: impl FnOnce(&mut Agents, &Data)) {
    s.update(|d| {
        let mut a = (*d.agents).clone();
        f(&mut a, d);
        let c = a != *d.agents;
        if c {
            d.agents = Arc::new(a)
        }
        c
    })
}

// ---------- la sonnette ----------
static STIR: AtomicU64 = AtomicU64::new(0);
/// Un fichier d'état vient de changer : les services le relisent.
pub fn stir(s: &S) {
    STIR.fetch_add(1, SeqCst);
    // Le verrou garantit qu'un service sur le point de s'endormir a vu le nouveau compte.
    drop(s.get());
    s.poke();
}

// ---------- les fichiers d'état ----------
/// En mémoire sous Linux (/run/user), effacé à la fermeture de session.
fn dir() -> PathBuf {
    dirs::runtime_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("lucarne/agents")
}
fn hash(s: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}
fn agent_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("agent-{}.json", hash(id)))
}
/// Contrairement à `load`, un fichier illisible est simplement ignoré.
fn peek<T: serde::de::DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}
fn read(dir: &Path) -> (Vec<(PathBuf, Agent)>, Vec<Quota>) {
    let (mut list, mut quotas) = (vec![], vec![]);
    for p in std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
    {
        let n = p.file_name().unwrap_or_default().to_string_lossy();
        if n.starts_with("agent-") {
            list.extend(peek::<Agent>(&p).map(|a| (p.clone(), a)))
        } else if n.starts_with("quota-") {
            quotas.extend(peek::<Vec<Quota>>(&p).unwrap_or_default())
        }
    }
    list.sort_by(|a, b| (a.1.since, &a.1.id).cmp(&(b.1.since, &b.1.id)));
    quotas.sort_by(|a, b| (&a.who, a.minutes, &a.name).cmp(&(&b.who, b.minutes, &b.name)));
    (list, quotas)
}

// ---------- le service ----------
/// Suit les agents. Dort tant qu'aucun ne tourne ; la sonnette le réveille.
pub fn run(s: &S) {
    link::refresh();
    let mut first = true;
    let mut held = None;
    let mut procs = Procs::default();
    loop {
        let seen = STIR.load(SeqCst);
        let now = Local::now();
        let (found, quotas) = read(&dir());
        let mut list = vec![];
        for (p, a) in found {
            // Terminal fermé, agent tué : personne ne le dira à sa place.
            let dead = a.pid.is_some_and(|(p, born)| procs.born(p) != Some(born));
            if dead || now - a.at > Span::hours(24) {
                let _ = std::fs::remove_file(p);
            } else {
                list.push(a)
            }
        }
        let want = s.get().cfg.agents_awake && list.iter().any(|a| a.busy(now));
        if held != Some(want) && (held.is_some() || want) {
            // Refusé par le système : nouvel essai au prochain passage.
            held = Some(crate::sys::stay(want) && want)
        }
        let (busy, any) = (list.iter().any(|a| a.busy(now)), !list.is_empty());
        change(s, |a, d| {
            for x in &list {
                if let Some(n) = news(&a.list, x, &d.windows).filter(|_| !first) {
                    a.tell(n, d.quiet)
                }
            }
            (a.list, a.quotas, a.awake) = (list, quotas, held == Some(true));
        });
        first = false;
        // Un agent au travail : un coup d'œil de temps en temps, au cas où il disparaîtrait sans prévenir.
        let nap = match (busy, any) {
            (true, _) => 15,
            (_, true) => 60,
            _ => 600,
        };
        let on = s.get().cfg.agents_awake;
        s.pause(Duration::from_secs(nap), |d| {
            STIR.load(SeqCst) != seen || d.cfg.agents_awake != on
        });
    }
}
/// Ce qu'il faut dire d'un agent, s'il vient de changer et que sa fenêtre n'est pas déjà sous les yeux.
fn news(old: &[Agent], a: &Agent, wins: &[Win]) -> Option<News> {
    let was = old.iter().find(|o| o.id == a.id);
    let fresh = was.is_none_or(|o| (o.phase, o.since) != (a.phase, a.since));
    if !fresh || a.window(wins).is_some_and(|w| w.active) {
        return None;
    }
    let title = match a.phase {
        Phase::Waits => format!("{} t'attend", a.who),
        Phase::Done => format!("{} a terminé", a.who),
        _ => return None,
    };
    Some(News {
        title,
        body: if a.note.is_empty() {
            a.folder()
        } else {
            a.note.clone()
        },
        phase: a.phase,
        from: From::Agent(a.id.clone()),
    })
}
/// Va à la fenêtre de l'agent, et à son onglet quand on sait le faire. Faux si elle est introuvable.
pub fn show(s: &S, a: &Agent, wins: &[Win]) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(t) = a.tab.clone() {
        crate::services::spawn("onglet", move || crate::sys::konsole_tab(&t))
    }
    let w = a.window(wins).map(|w| w.id.clone());
    let ok = w.is_some();
    if let Some(id) = w {
        s.act(Action::Focus(id))
    }
    ok
}

// ---------- les processus ----------
#[derive(Default)]
struct Procs(Option<sysinfo::System>);
impl Procs {
    fn get(&mut self, pid: u32) -> Option<&sysinfo::Process> {
        use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
        if self.0.is_none() {
            self.0 = System::new().ok()
        }
        let (y, pid) = (self.0.as_mut()?, Pid::from_u32(pid));
        y.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().without_tasks(),
        );
        y.process(pid)
    }
    fn born(&mut self, pid: u32) -> Option<u64> {
        self.get(pid).map(|p| p.start_time())
    }
    /// Nos parents, du plus proche au plus lointain : numéro, nom, heure de lancement.
    fn parents(&mut self) -> Vec<(u32, String, u64)> {
        let mut v: Vec<(u32, String, u64)> = vec![];
        let mut at = self.get(std::process::id()).and_then(|p| p.parent());
        while let Some(pid) = at.map(|p| p.as_u32()).filter(|p| *p > 1 && v.len() < 24) {
            if v.iter().any(|x| x.0 == pid) {
                break;
            }
            let Some(p) = self.get(pid) else { break };
            at = p.parent();
            v.push((
                pid,
                p.name().to_string_lossy().to_lowercase(),
                p.start_time(),
            ));
        }
        v
    }
}
/// L'interpréteur que l'agent lance pour ses hooks : il ne vit qu'un instant, ce n'est pas l'agent.
fn shell(name: &str) -> bool {
    [
        "sh",
        "bash",
        "dash",
        "zsh",
        "fish",
        "env",
        "cmd",
        "powershell",
        "pwsh",
        "lucarne",
    ]
    .contains(&name.trim_end_matches(".exe"))
}

// ---------- « lucarne agent … », lancé par l'agent ----------
pub const HELP: &str = "lucarne agent claude|codex|agy   reçoit un hook, en JSON sur l'entrée
lucarne agent start|wait|done|end <nom> [note]
                                 suit n'importe quel autre programme
lucarne agent link claude|codex|agy
                                 branche un agent, comme dans Réglages, Données
lucarne agent unlink             les débranche tous";

/// Un hook ne doit jamais gêner l'agent : quoi qu'il arrive, il réussit et se tait.
pub fn command(a: &[String]) -> Result<(), String> {
    let arg = |i: usize| a.get(i).map_or("", String::as_str);
    if let Some(k) = Kind::of(arg(0)) {
        let mut stop = false;
        if let Some(v) = stdin().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            stop = v["hookEventName"] == "Stop";
            hook(k, &v)
        }
        // Codex et Antigravity attendent une réponse, même vide.
        match k {
            Kind::Claude => {}
            Kind::Codex => say("{}"),
            Kind::Agy if stop => say("{\"decision\":\"stop\"}"),
            Kind::Agy => say("{}"),
        }
        return Ok(());
    }
    let phase = match arg(0) {
        "line" => {
            if let Some(k) = Kind::of(arg(1)) {
                line(k)
            }
            return Ok(());
        }
        "link" => {
            let k = Kind::of(arg(1)).ok_or("à préciser : claude, codex ou agy")?;
            return link::set(k, true);
        }
        "unlink" => {
            for k in Kind::ALL {
                link::set(k, false)?;
                link::set_line(k, false)?
            }
            return Ok(());
        }
        "start" => Some(Phase::Works),
        "wait" => Some(Phase::Waits),
        "done" => Some(Phase::Done),
        "end" => None,
        _ => return Err(format!("à préciser\n{HELP}")),
    };
    let name = arg(1);
    if name.is_empty() {
        return Err(format!("il manque un nom\n{HELP}"));
    }
    let place = std::env::current_dir().unwrap_or_default();
    let id = format!("autre:{name}:{}", place.display());
    note(&dir(), &id, name, place, phase, arg(2), Local::now(), false);
    Ok(())
}
fn stdin() -> Option<Vec<u8>> {
    let mut b = vec![];
    std::io::stdin().read_to_end(&mut b).ok()?;
    Some(b)
}
/// Contrairement à `println!`, ne tombe pas si plus personne n'écoute.
fn say(s: &str) {
    let _ = writeln!(std::io::stdout(), "{s}");
}
/// Ce qu'un évènement dit de l'agent. `Err(())` : rien. `Ok(None)` : il est parti.
fn step(k: Kind, v: &Value) -> Result<Option<(Phase, String)>, ()> {
    let t = |x: &str| v[x].as_str().unwrap_or_default();
    let name = [t("hook_event_name"), t("hookEventName")].concat();
    let is = |p: Phase, n: &str| Ok(Some((p, n.to_owned())));
    match name.as_str() {
        "UserPromptSubmit" | "PostToolUse" | "PreInvocation" => is(Phase::Works, ""),
        "PermissionRequest" => match t("tool_name") {
            "AskUserQuestion" => is(Phase::Waits, "Une question pour toi"),
            "ExitPlanMode" => is(Phase::Waits, "Un plan à valider"),
            "" => is(Phase::Waits, "Demande ton accord"),
            x => is(Phase::Waits, &format!("Demande ton accord : {x}")),
        },
        "Notification" => match t("notification_type") {
            "permission_prompt" => is(Phase::Waits, "Demande ton accord"),
            "elicitation_dialog" | "elicitation_url_dialog" => {
                is(Phase::Waits, "Une question pour toi")
            }
            "quota_auto_resume_fired" => is(Phase::Works, ""),
            _ => Err(()),
        },
        // Un sous-agent court encore : la réponse n'est pas finie. Un serveur laissé ouvert, lui, ne compte pas.
        "Stop"
            if v["background_tasks"].as_array().is_some_and(|b| {
                b.iter()
                    .any(|x| !matches!(x["type"].as_str(), Some("shell" | "monitor") | None))
            }) || (k == Kind::Agy && v["fullyIdle"] == false) =>
        {
            is(Phase::Works, "Continue en arrière-plan")
        }
        "Stop" => is(Phase::Done, ""),
        "StopFailure" => is(
            Phase::Waits,
            match t("error") {
                "rate_limit" => "Limite d'usage atteinte",
                "authentication_failed" => "Connexion à refaire",
                _ => "Arrêté par une erreur",
            },
        ),
        "Interrupt" => is(Phase::Rests, ""),
        "SessionEnd" => Ok(None),
        _ => Err(()),
    }
}
fn hook(k: Kind, v: &Value) {
    let start = Local::now();
    let Some(id) = v["session_id"]
        .as_str()
        .or(v["conversationId"].as_str())
        .filter(|i| !i.is_empty())
    else {
        return;
    };
    if k == Kind::Codex
        && v["hook_event_name"] == "Stop"
        && let Some(p) = v["transcript_path"].as_str()
        && let Some(q) = tail(Path::new(p)).and_then(|t| codex_quotas(&t, start))
    {
        keep(&dir(), k, q)
    }
    let Ok(what) = step(k, v) else { return };
    let place = v["cwd"]
        .as_str()
        .or(v["workspacePaths"][0].as_str())
        .unwrap_or_default();
    let (phase, say) = what.map_or((None, String::new()), |(p, n)| (Some(p), n));
    // Un outil qui finit confirme seulement que l'agent travaille : il ne rouvre pas une réponse terminée.
    let echo = v["hook_event_name"] == "PostToolUse";
    let id = format!("{}:{id}", k.id());
    note(
        &dir(),
        &id,
        k.name(),
        place.into(),
        phase,
        &say,
        start,
        echo,
    );
}
/// Écrit l'état d'un agent, et sonne la barre si quelque chose a changé.
#[allow(clippy::too_many_arguments)]
fn note(
    dir: &Path,
    id: &str,
    who: &str,
    place: PathBuf,
    phase: Option<Phase>,
    note: &str,
    at: DateTime<Local>,
    echo: bool,
) {
    let p = agent_file(dir, id);
    let old: Option<Agent> = peek(&p);
    let Some(phase) = phase else {
        if old.is_some() {
            let _ = std::fs::remove_file(p);
            ring();
        }
        return;
    };
    if let Some(o) = &old {
        // Deux hooks lancés ensemble peuvent finir dans le désordre : le plus récent a raison.
        if o.at > at || (echo && matches!(o.phase, Phase::Done | Phase::Rests)) {
            return;
        }
        // Un outil après l'autre : un signe de vie par minute suffit.
        if o.phase == phase && o.note == note && at - o.at < Span::minutes(1) {
            // Une nouvelle réponse, même très courte, s'annonce.
            if phase != Phase::Done {
                return;
            }
        }
    }
    let same = old
        .as_ref()
        .filter(|o| o.phase == phase && o.note == note && phase != Phase::Done);
    let up = Procs::default().parents();
    // Suivi à la main, le programme qui appelle n'est pas forcément celui qui travaille.
    let own = up.iter().position(|x| !shell(&x.1)).unwrap_or(0);
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let a = Agent {
        id: id.into(),
        who: who.into(),
        place,
        phase,
        note: note.into(),
        since: same.map_or(at, |o| o.since),
        at,
        pid: up
            .get(own)
            .filter(|_| !id.starts_with("autre:"))
            .map(|x| (x.0, x.2)),
        pids: up.iter().skip(own).map(|x| x.0).collect(),
        tab: env("KONSOLE_DBUS_SERVICE")
            .zip(env("KONSOLE_DBUS_WINDOW"))
            .zip(env("KONSOLE_DBUS_SESSION"))
            .map(|((a, b), c)| [a, b, c]),
    };
    let quiet = same.is_some();
    save_private(&p, &a);
    if !quiet {
        ring()
    }
}
/// La barre relit les états tout de suite. Fermée, elle les lira en s'ouvrant.
pub fn ring() {
    if !cfg!(test) {
        crate::sys::send("stir");
    }
}

// ---------- quotas ----------
fn quota(
    k: Kind,
    name: String,
    used: f64,
    minutes: i64,
    resets: Option<i64>,
    at: DateTime<Local>,
) -> Quota {
    Quota {
        who: k.name().into(),
        name,
        used: used.clamp(0.0, 100.0) as f32,
        minutes,
        resets: resets
            .and_then(|r| DateTime::from_timestamp(r, 0))
            .map(|r| r.with_timezone(&Local)),
        at,
    }
}
fn span(minutes: i64) -> String {
    match minutes {
        10080 => "Semaine".into(),
        1440 => "Jour".into(),
        m if m > 0 && m % 1440 == 0 => format!("{} jours", m / 1440),
        m if m > 0 && m % 60 == 0 => format!("{} heures", m / 60),
        _ => "Usage".into(),
    }
}
/// Ce que Claude Code donne à sa ligne d'état : <https://code.claude.com/docs/en/statusline>.
fn claude_quotas(v: &Value, at: DateTime<Local>) -> Vec<Quota> {
    [("five_hour", 300), ("seven_day", 10080)]
        .into_iter()
        .filter_map(|(k, m)| {
            let w = &v["rate_limits"][k];
            Some(quota(
                Kind::Claude,
                span(m),
                w["used_percentage"].as_f64()?,
                m,
                w["resets_at"].as_i64(),
                at,
            ))
        })
        .collect()
}
/// La même chose pour Antigravity : ce qu'il reste, par famille de modèles.
fn agy_quotas(v: &Value, at: DateTime<Local>) -> Vec<Quota> {
    v["quota"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, q)| q["disabled"] != true)
        .filter_map(|(n, q)| {
            let left = q["remaining_fraction"].as_f64()?;
            let resets = q["reset_in_seconds"].as_i64().map(|s| at.timestamp() + s);
            Some(quota(
                Kind::Agy,
                n.clone(),
                (1.0 - left) * 100.0,
                0,
                resets,
                at,
            ))
        })
        .collect()
}
/// Codex note ses limites dans le journal de la session, à chaque réponse : la dernière fait foi.
fn codex_quotas(log: &str, at: DateTime<Local>) -> Option<Vec<Quota>> {
    log.lines()
        .rev()
        .filter(|l| l.contains("\"rate_limits\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find_map(|v| {
            let r = &v["payload"]["rate_limits"];
            // Certains modèles ont leur propre limite ; celle de l'abonnement s'appelle « codex ».
            if r["limit_id"].as_str().is_some_and(|i| i != "codex") {
                return None;
            }
            let q: Vec<Quota> = ["primary", "secondary"]
                .into_iter()
                .filter_map(|w| {
                    let w = &r[w];
                    let m = w["window_minutes"].as_i64().unwrap_or(0);
                    Some(quota(
                        Kind::Codex,
                        span(m),
                        w["used_percent"].as_f64()?,
                        m,
                        w["resets_at"].as_i64(),
                        at,
                    ))
                })
                .collect();
            (!q.is_empty()).then_some(q)
        })
}
/// La fin d'un journal, qui peut peser des dizaines de mégaoctets.
fn tail(p: &Path) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(1 << 20))).ok()?;
    let mut b = vec![];
    f.take(1 << 20).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}
fn keep(dir: &Path, k: Kind, q: Vec<Quota>) {
    if q.is_empty() {
        return;
    }
    let p = dir.join(format!("quota-{}.json", k.id()));
    let old: Vec<Quota> = peek(&p).unwrap_or_default();
    let key = |v: &[Quota]| {
        v.iter()
            .map(|q| (q.name.clone(), q.used.round() as i32, q.resets))
            .collect::<Vec<_>>()
    };
    if key(&old) != key(&q) {
        save_private(&p, &q);
        ring()
    }
}
/// La ligne d'état de l'agent passe par ici : Lucarne y lit les quotas, puis laisse parler celle d'avant.
fn line(k: Kind) {
    let Some(b) = stdin() else { return };
    let v: Value = serde_json::from_slice(&b).unwrap_or_default();
    let now = Local::now();
    let q = match k {
        Kind::Claude => claude_quotas(&v, now),
        Kind::Agy => agy_quotas(&v, now),
        Kind::Codex => vec![],
    };
    let words: Vec<String> = q
        .iter()
        .map(|q| format!("{} : {:.0} %", q.name, q.used))
        .collect();
    keep(&dir(), k, q);
    if let Some(c) = link::before(k) {
        let mut p = if cfg!(windows) {
            let mut p = std::process::Command::new("powershell");
            p.args(["-NoProfile", "-Command", &c]);
            p
        } else {
            let mut p = std::process::Command::new("sh");
            p.args(["-c", &c]);
            p
        };
        if let Ok(mut c) = p.stdin(std::process::Stdio::piped()).spawn() {
            if let Some(mut i) = c.stdin.take() {
                let _ = i.write_all(&b);
            }
            let _ = c.wait();
        }
    } else if k == Kind::Claude {
        say(&words.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn agent(id: &str, phase: Phase) -> Agent {
        let now = Local::now();
        Agent {
            id: id.into(),
            who: "Claude Code".into(),
            place: "/home/moi/lucarne".into(),
            phase,
            note: String::new(),
            since: now,
            at: now,
            pid: None,
            pids: vec![30, 20, 10],
            tab: None,
        }
    }
    #[test]
    fn evenements() {
        let of = |k, v: Value| step(k, &v).map(|x| x.map(|x| x.0));
        let ev = |n: &str| json!({ "hook_event_name": n });
        for (n, want) in [
            ("UserPromptSubmit", Ok(Some(Phase::Works))),
            ("PermissionRequest", Ok(Some(Phase::Waits))),
            ("PostToolUse", Ok(Some(Phase::Works))),
            ("Stop", Ok(Some(Phase::Done))),
            ("StopFailure", Ok(Some(Phase::Waits))),
            ("Interrupt", Ok(Some(Phase::Rests))),
            ("SessionEnd", Ok(None)),
            ("Inconnu", Err(())),
        ] {
            assert_eq!(of(Kind::Claude, ev(n)), want, "{n}")
        }
        let back = |t: &str| json!({"hook_event_name": "Stop", "background_tasks": [{"type": t, "status": "running"}]});
        assert_eq!(
            of(Kind::Claude, back("subagent")),
            Ok(Some(Phase::Works)),
            "un sous-agent court encore"
        );
        assert_eq!(
            of(Kind::Claude, back("shell")),
            Ok(Some(Phase::Done)),
            "un serveur laissé ouvert ne compte pas"
        );
        assert_eq!(
            of(
                Kind::Agy,
                json!({"hookEventName": "Stop", "fullyIdle": false})
            ),
            Ok(Some(Phase::Works))
        );
        // Prévenir une minute après la fin n'apprend rien.
        assert_eq!(
            of(
                Kind::Claude,
                json!({"hook_event_name": "Notification", "notification_type": "idle_prompt"})
            ),
            Err(())
        );
    }
    #[test]
    fn etats_sur_le_disque() {
        let d = std::env::temp_dir().join(format!("lucarne agents {}", std::process::id()));
        let t0 = Local::now();
        let put = |phase, n: &str, s: i64, echo| {
            note(
                &d,
                "claude:a",
                "Claude Code",
                "/x/projet".into(),
                phase,
                n,
                t0 + Span::seconds(s),
                echo,
            );
            read(&d).0.first().map(|x| (x.1.phase, x.1.since))
        };
        let at = |s| t0 + Span::seconds(s);
        assert_eq!(
            put(Some(Phase::Works), "", 0, false),
            Some((Phase::Works, t0))
        );
        // Même phase plus tard : le début ne bouge pas.
        assert_eq!(
            put(Some(Phase::Works), "", 90, true),
            Some((Phase::Works, t0))
        );
        assert_eq!(
            put(Some(Phase::Waits), "x", 100, false),
            Some((Phase::Waits, at(100)))
        );
        // Un hook plus ancien qui finit après ne revient pas en arrière.
        assert_eq!(
            put(Some(Phase::Works), "", 99, true),
            Some((Phase::Waits, at(100)))
        );
        assert_eq!(
            put(Some(Phase::Done), "", 110, false),
            Some((Phase::Done, at(110)))
        );
        assert_eq!(
            put(Some(Phase::Works), "", 111, true),
            Some((Phase::Done, at(110))),
            "un outil en retard ne rouvre rien"
        );
        assert_eq!(
            put(Some(Phase::Done), "", 120, false),
            Some((Phase::Done, at(120))),
            "une réponse très courte s'annonce aussi"
        );
        assert_eq!(put(None, "", 130, false), None);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn annonces() {
        let win = |pid, title: &str, active| Win {
            id: title.into(),
            title: title.into(),
            pid,
            active,
            ..Default::default()
        };
        let (works, waits) = (agent("a", Phase::Works), agent("a", Phase::Waits));
        assert_eq!(news(&[], &works, &[]), None);
        let n = news(std::slice::from_ref(&works), &waits, &[]).unwrap();
        assert_eq!(
            (n.title.as_str(), n.body.as_str()),
            ("Claude Code t'attend", "lucarne")
        );
        assert_eq!(news(std::slice::from_ref(&waits), &waits, &[]), None);
        assert_eq!(
            news(&[works], &waits, &[win(10, "term", true)]),
            None,
            "déjà sous les yeux"
        );
        // Le parent le plus proche d'abord, puis le titre.
        let wins = [
            win(10, "bureau", false),
            win(20, "autre", false),
            win(20, "~/lucarne", false),
        ];
        assert_eq!(waits.window(&wins).unwrap().title, "~/lucarne");
        assert_eq!(waits.window(&[win(99, "x", false)]), None);
    }
    #[test]
    fn eveil_borne() {
        let now = Local::now();
        let mut a = agent("a", Phase::Works);
        assert!(a.busy(now));
        a.at = now - LOST;
        assert!(!a.busy(now), "sans nouvelles, le PC peut dormir");
        let mut a = agent("a", Phase::Waits);
        assert!(a.busy(now));
        a.since = now - Span::minutes(16);
        assert!(!a.busy(now) && !agent("a", Phase::Done).busy(now));
    }
    #[test]
    fn quotas() {
        let now = Local::now();
        let end = now.timestamp() + 3600;
        let v = json!({"rate_limits": {"five_hour": {"used_percentage": 88.4, "resets_at": end}}});
        let q = claude_quotas(&v, now);
        assert_eq!((q.len(), q[0].name.as_str()), (1, "5 heures"));
        // Quatre heures pour 88 % : la fin arrive avant l'heure qui reste.
        let e = q[0].empty_at().unwrap();
        assert!(e > now && e.timestamp() < end);
        assert!(q[0].alive(now) && !q[0].alive(now + Span::hours(2)));
        assert!(claude_quotas(&json!({}), now).is_empty());
        let log = format!(
            "{}\n{}\n{}\ncoupé \"rate_limits\"",
            json!({"payload": {"type": "token_count", "rate_limits": {"primary": {"used_percent": 10.0, "window_minutes": 300, "resets_at": end}}}}),
            json!({"payload": {"type": "token_count", "rate_limits": {"limit_id": "codex", "primary": {"used_percent": 41.0, "window_minutes": 300, "resets_at": end}, "secondary": {"used_percent": 12.0, "window_minutes": 10080, "resets_at": end}}}}),
            json!({"payload": {"type": "token_count", "rate_limits": {"limit_id": "codex_autre", "primary": {"used_percent": 99.0, "window_minutes": 300}}}}),
        );
        let q = codex_quotas(&log, now).unwrap();
        assert_eq!(
            q.iter()
                .map(|q| (q.name.as_str(), q.used))
                .collect::<Vec<_>>(),
            [("5 heures", 41.0), ("Semaine", 12.0)]
        );
        let q = agy_quotas(
            &json!({"quota": {"gemini": {"remaining_fraction": 0.25, "reset_in_seconds": 60}, "x": {"remaining_fraction": 1, "disabled": true}}}),
            now,
        );
        assert_eq!((q.len(), q[0].used), (1, 75.0));
    }
}
