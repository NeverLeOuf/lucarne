//! Les agents de code (Claude Code, Codex, Antigravity) : qui travaille, qui attend, qui a fini.
//! L'agent prévient lui-même : son « hook » lance `lucarne agent …`, qui pose un petit fichier d'état, puis sonne la barre.
//! Rien n'est sondé tant qu'aucun agent ne tourne, et aucun texte échangé avec l'agent n'est gardé.
pub mod ask;
pub mod link;
pub mod t3;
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
    #[serde(default)]
    pub t3: bool, // lancé par T3 Code : sa fenêtre est la sienne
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
        if self.t3 {
            return t3::window(&self.folder(), wins);
        }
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
    /// Sa réponse est déjà sous les yeux. Dans T3 Code, seulement si c'est bien son projet qui est ouvert.
    pub fn watched(&self, wins: &[Win]) -> bool {
        self.window(wins)
            .is_some_and(|w| w.active && (!self.t3 || t3::on(&self.folder(), w)))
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

/// Ce qui vient de se passer, à annoncer une fois.
#[derive(Clone, PartialEq, Debug)]
pub struct News {
    pub title: String,
    pub body: String,
    pub phase: Phase,
    pub from: String, // l'agent qui parle
}
/// Tout le sujet, remplacé en entier à chaque changement.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Agents {
    pub list: Vec<Agent>,
    pub asks: Vec<ask::Ask>, // accords demandés, auxquels on peut répondre d'ici
    pub awake: bool,         // le PC est tenu éveillé pour un agent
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
fn read(dir: &Path) -> Vec<(PathBuf, Agent)> {
    let mut list = vec![];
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
        }
    }
    list.sort_by(|a, b| (a.1.since, &a.1.id).cmp(&(b.1.since, &b.1.id)));
    list
}

// ---------- le service ----------
/// Suit les agents. Dort tant qu'aucun ne tourne ; la sonnette le réveille.
pub fn run(s: &S) {
    link::refresh();
    let mut first = true;
    let mut held = None;
    let mut procs = Procs::default();
    #[cfg(target_os = "linux")]
    {
        let s2 = s.clone();
        crate::guard::service("t3", move || t3::follow(&s2));
    }
    // T3 Code au travail, et si la personne a choisi de suivre ses agents.
    let (mut me, mut follows) = (None, None);
    loop {
        let seen = STIR.load(SeqCst);
        let now = Local::now();
        let found = read(&dir());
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
        let t3 = t3::busy();
        if t3.is_none() {
            follows = None
        }
        let t3 = t3.filter(|_| *follows.get_or_insert_with(|| link::all().iter().any(|l| l.on)));
        me = t3::stand_in(me, t3, &list, now);
        list.extend(me.clone());
        let polite = t3.is_some_and(|t| now - t < t3::POLITE);
        let want = s.get().cfg.agents_awake && list.iter().any(|a| a.busy(now));
        if held != Some(want) && (held.is_some() || want) {
            // Refusé par le système : nouvel essai au prochain passage.
            held = Some(crate::sys::stay(want) && want)
        }
        let (busy, any) = (list.iter().any(|a| a.busy(now)), !list.is_empty());
        let wins = s.get().windows.clone();
        let asks = ask::pending(&dir(), &mut procs, &wins);
        let open = !asks.is_empty();
        let mut told = false;
        change(s, |a, d| {
            let seq = a.seq;
            for x in &list {
                if let Some(n) = news(&a.list, x, &d.windows).filter(|_| !first) {
                    a.tell(n, d.quiet || d.calm())
                }
            }
            (a.list, a.asks, a.awake) = (list, asks, held == Some(true));
            told = a.seq != seq
        });
        if told && !s.get().immersed() {
            crate::haptic::play(crate::haptic::Cue::Notice)
        }
        first = false;
        // Un agent au travail : un coup d'œil de temps en temps, au cas où il disparaîtrait sans prévenir.
        let nap = match (busy, any) {
            // Une demande est ouverte : la voir se fermer aussitôt, si T3 Code passe devant ou si le hook s'en va.
            _ if open => 1,
            _ if polite => 2,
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
    if !fresh || a.watched(wins) {
        return None;
    }
    let title = match a.phase {
        Phase::Waits if a.t3 => match a.note.as_str() {
            n if n.starts_with("Une question") => "Une question dans T3 Code".into(),
            n if n.starts_with("Demande") || n.starts_with("Un plan") => {
                "En attente de validation".into()
            }
            _ => format!("{} t'attend dans T3 Code", a.short()),
        },
        // Personne n'a dit si c'est fini ou si une question attend : les deux se lisent au même endroit.
        Phase::Done if a.id == "t3" => "À toi dans T3 Code".into(),
        Phase::Done if a.t3 => "Livrable prêt dans T3 Code".into(),
        Phase::Waits => format!("{} t'attend", a.who),
        Phase::Done => format!("{} a terminé", a.who),
        _ => return None,
    };
    Some(News {
        title,
        body: if a.t3 {
            // Plusieurs agents y travaillent côte à côte : dire lequel, et où.
            [a.short(), &a.folder()]
                .into_iter()
                .filter(|x| !x.is_empty() && a.id != "t3")
                .collect::<Vec<_>>()
                .join(" · ")
        } else if a.note.is_empty() {
            a.folder()
        } else {
            a.note.clone()
        },
        phase: a.phase,
        from: a.id.clone(),
    })
}
/// Va à la fenêtre de l'agent, et à son onglet quand on sait le faire. Faux si elle est introuvable.
pub fn show(s: &S, a: &Agent, wins: &[Win]) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(t) = a.tab.clone() {
        crate::services::spawn("onglet", move || crate::sys::konsole_tab(&t))
    }
    let w = a.window(wins).map(|w| w.id.clone());
    if let Some(id) = w {
        s.act(Action::Focus(id));
        return true;
    }
    if a.t3 {
        // Son onglet est derrière un autre. On ne rouvre jamais rien : une seconde page ferait doublon.
        let (s, wins) = (s.clone(), wins.to_vec());
        crate::services::spawn("t3-devant", move || match t3::behind(&wins) {
            Some(id) => {
                s.act(Action::Focus(id));
                #[cfg(target_os = "linux")]
                if crate::sys::tab(t3::NAME, "") {
                    return;
                }
                s.toast("T3 Code est ici, dans un autre onglet")
            }
            None => s.toast("T3 Code n'est ouvert dans aucune fenêtre"),
        })
    }
    a.t3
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
    /// Un programme, puis tout ce qui l'a lancé.
    fn above(&mut self, pid: u32) -> Vec<u32> {
        let mut v = vec![pid];
        while let Some(p) = v.last().and_then(|p| self.get(*p)?.parent()) {
            let p = p.as_u32();
            if p <= 1 || v.contains(&p) || v.len() > 24 {
                break;
            }
            v.push(p)
        }
        v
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
                                 branche un agent, comme dans les réglages
lucarne agent unlink             les débranche tous";

/// Un hook ne doit jamais gêner l'agent : quoi qu'il arrive, il réussit et se tait.
pub fn command(a: &[String]) -> Result<(), String> {
    let arg = |i: usize| a.get(i).map_or("", String::as_str);
    if let Some(k) = Kind::of(arg(0)) {
        let mut stop = false;
        if let Some(v) = stdin().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            stop = v["hookEventName"] == "Stop";
            if let Some(yes) = hook(k, &v) {
                say(&ask::decision(yes));
                return Ok(());
            }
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
        // Sa ligne d'état passait par ici jusqu'à la 0.23 : une session encore ouverte peut l'appeler une dernière fois.
        "line" => return Ok(()),
        "link" => {
            let k = Kind::of(arg(1)).ok_or("à préciser : claude, codex ou agy")?;
            return link::set(k, true);
        }
        "unlink" => {
            for k in Kind::ALL {
                link::set(k, false)?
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
/// Une réponse, si l'évènement en demandait une et qu'elle est venue de la barre.
fn hook(k: Kind, v: &Value) -> Option<bool> {
    let start = Local::now();
    let id = v["session_id"]
        .as_str()
        .or(v["conversationId"].as_str())
        .filter(|i| !i.is_empty())?;
    let Ok(what) = step(k, v) else { return None };
    let place = v["cwd"]
        .as_str()
        .or(v["workspacePaths"][0].as_str())
        .unwrap_or_default();
    let (phase, say) = what.map_or((None, String::new()), |(p, n)| (Some(p), n));
    // Un outil qui finit confirme seulement que l'agent travaille : il ne rouvre pas une réponse terminée.
    let echo = v["hook_event_name"] == "PostToolUse";
    let id = format!("{}:{id}", k.id());
    if echo && ask::another(&dir(), &id, v) {
        return None;
    }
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
    let asks = k == Kind::Claude && v["hook_event_name"] == "PermissionRequest";
    asks.then(|| ask::wait(&dir(), &id, v)).flatten()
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
            let _ = ring();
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
            // Une nouvelle réponse, même très courte, s'annonce ; une nouvelle question se date.
            if !matches!(phase, Phase::Done | Phase::Waits) {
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
    let t3 = t3::hosts(&up);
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
            .map(|((a, b), c)| [a, b, c])
            .filter(|_| !t3),
        t3,
    };
    let quiet = same.is_some();
    save(&p, &a);
    if !quiet {
        ring();
    }
}
/// La barre relit les états tout de suite. Fermée, elle les lira en s'ouvrant.
/// Faux si elle n'est pas là.
pub fn ring() -> bool {
    !cfg!(test) && crate::sys::send("stir")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    pub(super) fn agent(id: &str, phase: Phase) -> Agent {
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
            t3: false,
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
            read(&d).first().map(|x| (x.1.phase, x.1.since))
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
        // Dans T3 Code : ce qui est prêt, qui et où ; rien si ce projet est déjà ouvert devant soi.
        let mut t3 = Agent {
            t3: true,
            ..agent("b", Phase::Done)
        };
        let page = |t: &str| {
            [win(
                5,
                &format!("{t} / Essai - T3 Code (Beta) – Helium"),
                true,
            )]
        };
        let n = news(&[], &t3, &page("autre")).unwrap();
        assert_eq!(
            (n.title.as_str(), n.body.as_str()),
            ("Livrable prêt dans T3 Code", "Claude · lucarne")
        );
        assert_eq!(news(&[], &t3, &page("lucarne")), None);
        (t3.phase, t3.note) = (Phase::Waits, "Demande ton accord : Bash".into());
        assert_eq!(
            news(&[], &t3, &[]).unwrap().title,
            "En attente de validation"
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
}
