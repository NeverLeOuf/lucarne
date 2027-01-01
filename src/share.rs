//! Partage avec le téléphone : ce qui est à portée, ce qui arrive, ce qui part.
//! Deux chemins : LocalSend, que Lucarne parle elle-même, et KDE Connect, à qui elle s'adresse sous Linux.
//! Éteint, rien n'écoute sur le réseau. Allumé, rien n'est écrit sur ce PC sans un oui.
mod localsend;
mod pont;
mod wire;
pub use pont::{Pont, State as PontState};

use crate::state::*;
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Phone,
    Computer,
}
/// Le téléphone associé, même s'il n'est pas à portée. Pas de Handoff ni d'iMessage : KDE Connect seulement.
#[derive(Clone, PartialEq, Debug)]
pub struct Handset {
    pub id: String,
    pub name: String,
    pub near: bool,
    pub charge: Option<u8>,
    pub charging: bool,
}
impl Handset {
    pub fn line(&self) -> String {
        match (self.near, self.charge) {
            (true, Some(n)) if self.charging => format!("{} · {} % en charge", self.name, n),
            (true, Some(n)) => format!("{} · {} %", self.name, n),
            (true, None) => format!("{} · à portée", self.name),
            (false, _) => format!("{} · absent", self.name),
        }
    }
}
/// Un appareil à portée.
#[derive(Clone, PartialEq, Debug)]
pub struct Peer {
    pub id: String, // empreinte de son certificat, ou identifiant de KDE Connect
    pub name: String,
    pub kind: Kind,
    pub way: Way,
    seen: Instant,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    LocalSend(SocketAddr),
    #[cfg_attr(windows, allow(dead_code))]
    Kde,
}
#[derive(Clone, Default, PartialEq, Debug)]
pub enum Net {
    #[default]
    Off,
    On(u16), // le port qui écoute
    Broken(String),
}
/// Quelqu'un veut envoyer quelque chose : rien ne s'écrit avant la réponse.
#[derive(Clone, Debug)]
pub struct Offer {
    pub id: u64,
    pub who: String,
    pub kind: Kind,
    pub names: Vec<String>,
    pub size: u64,
    pub text: Option<String>, // un message ou un lien, sans fichier
    said: Option<bool>,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Stage {
    Asking, // en face, on n'a pas encore dit oui
    Going,
    Done,
    Stopped,
    Failed(String),
}
impl Stage {
    pub fn live(&self) -> bool {
        matches!(self, Stage::Asking | Stage::Going)
    }
}
/// Ce qui bouge pendant un envoi : lu à chaque image sans passer par l'état commun.
#[derive(Default, Debug)]
pub struct Flow {
    done: AtomicU64,
    stop: AtomicBool,
}
impl Flow {
    pub fn done(&self) -> u64 {
        self.done.load(Relaxed)
    }
    fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
}
/// Un envoi, dans un sens ou dans l'autre.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub out: bool, // part de ce PC
    pub who: String,
    pub files: Vec<PathBuf>, // reçus et bien arrivés, ou envoyés
    pub text: Option<String>,
    pub count: usize,
    pub size: u64,
    pub stage: Stage,
    pub flow: Arc<Flow>,
}
#[derive(Clone, Default)]
pub struct Share {
    pub net: Net,
    pub peers: Vec<Peer>,
    pub handset: Option<Handset>,
    pub offer: Option<Offer>,
    pub jobs: Vec<Job>,       // le plus récent d'abord
    pub shut: Option<String>, // un pare-feu nous cache : ce qui l'ouvrirait
    looked: Option<Instant>,
}

impl Share {
    /// Ce qui est en route, ou attend une réponse : qui, quoi, et la part faite.
    pub fn live(&self) -> Option<(&str, Option<f32>)> {
        if let Some(o) = &self.offer {
            return Some((&o.who, None));
        }
        let j = self.jobs.iter().find(|j| j.stage.live())?;
        let part = (j.stage == Stage::Going && j.size > 0)
            .then(|| (j.flow.done() as f32 / j.size as f32).min(1.0));
        Some((&j.who, part))
    }
}
/// Change le partage : l'état est remplacé en entier, l'interface compare un pointeur.
fn change<R>(s: &S, f: impl FnOnce(&mut Share) -> R) -> R {
    let r = f(Arc::make_mut(&mut s.get().share));
    s.poke();
    s.wake();
    r
}
fn next() -> u64 {
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Relaxed)
}
fn begin(s: &S, j: Job) {
    change(s, |x| {
        x.jobs.insert(0, j);
        // Un envoi en cours ne disparaît pas sous les plus récents.
        let mut n = 0;
        x.jobs.retain(|j| {
            n += 1;
            n <= 8 || j.stage.live()
        })
    })
}
fn stage(s: &S, id: u64, to: Stage) {
    let got = (to == Stage::Done).then(|| {
        let d = s.get();
        let j = d.share.jobs.iter().find(|j| j.id == id && !j.out);
        j.map(|j| j.files.clone()).unwrap_or_default()
    });
    if let Some(f) = got.filter(|f| !f.is_empty()) {
        crate::shelf::arrived(s, f)
    }
    change(s, |x| {
        if let Some(j) = x.jobs.iter_mut().find(|j| j.id == id && j.stage.live()) {
            j.stage = to
        }
    })
}
/// Note un appareil, ou qu'il est toujours là.
fn met(s: &S, p: Peer) {
    let known = s.get().share.peers.iter().any(|q| {
        *q == Peer {
            seen: q.seen,
            ..p.clone()
        }
    });
    let put = |x: &mut Share| {
        match x.peers.iter_mut().find(|q| q.id == p.id) {
            Some(q) => *q = p,
            None => x.peers.push(p),
        }
        x.peers.truncate(40)
    };
    // Toujours là, sans rien de neuf : personne n'est réveillé pour ça.
    if known {
        put(Arc::make_mut(&mut s.get().share))
    } else {
        change(s, put)
    }
}
/// Un nom venu du réseau, montrable tel quel.
fn clean(s: &str, max: usize) -> String {
    let v: String = s
        .chars()
        // Ni saut de ligne, ni signe qui retourne le sens de lecture.
        .filter(|c| !c.is_control() && !matches!(c, '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(max)
        .collect();
    let v = v.trim();
    if v.is_empty() {
        "Appareil sans nom".into()
    } else {
        v.into()
    }
}

/// De quoi montrer le panneau sans téléphone : « demande », « lien », « envoi », ou des appareils à portée.
#[cfg(target_os = "linux")]
pub fn demo(what: &str) -> Share {
    let peer = |name: &str, kind, way| Peer {
        id: name.into(),
        name: name.into(),
        kind,
        way,
        seen: Instant::now(),
    };
    let at = SocketAddr::from(([192, 168, 1, 20], 53317));
    let offer = |names: &[&str], size, text: Option<&str>| Offer {
        id: 1,
        who: "iPhone de Zoé".into(),
        kind: Kind::Phone,
        names: names.iter().map(|n| n.to_string()).collect(),
        size,
        text: text.map(str::to_owned),
        said: None,
    };
    let job = |id, out, file: &str, size, done, stage| Job {
        id,
        out,
        who: "iPhone de Zoé".into(),
        files: vec![file.into()],
        text: None,
        count: 1,
        size,
        stage,
        flow: Arc::new(Flow {
            done: AtomicU64::new(done),
            stop: false.into(),
        }),
    };
    let mut x = Share::default();
    if what == "eteint" {
        return x;
    }
    x.net = Net::On(53317);
    match what {
        "seul" => {}
        "demande" => {
            let v = ["Plage.jpg", "Marché.jpg", "Vue du port.mov", "Recette.pdf"];
            x.offer = Some(offer(&v, 48_300_000, None))
        }
        "lien" => {
            x.offer = Some(offer(
                &["lien.txt"],
                40,
                Some("https://fr.wikipedia.org/wiki/Lucarne"),
            ))
        }
        _ => {
            x.peers = vec![
                peer("iPhone de Zoé", Kind::Phone, Way::LocalSend(at)),
                peer("Pixel de Sam", Kind::Phone, Way::Kde),
                peer("MacBook du salon", Kind::Computer, Way::LocalSend(at)),
            ]
        }
    }
    if what == "recu" {
        let f = std::env::temp_dir().join("Plage.jpg");
        x.jobs = vec![job(
            1,
            false,
            &f.to_string_lossy(),
            3_200_000,
            3_200_000,
            Stage::Done,
        )]
    }
    if matches!(what, "envoi" | "transfert") {
        x.jobs = vec![
            job(
                2,
                true,
                "/tmp/Vacances.mov",
                84_000_000,
                51_000_000,
                Stage::Going,
            ),
            job(
                1,
                false,
                "/tmp/Plage.jpg",
                3_200_000,
                3_200_000,
                Stage::Done,
            ),
        ];
        x.jobs.truncate(if what == "envoi" { 2 } else { 1 })
    }
    x
}

/// Répond à la demande en cours.
pub fn answer(s: &S, id: u64, yes: bool) {
    change(s, |x| {
        if let Some(o) = x.offer.as_mut().filter(|o| o.id == id) {
            o.said = Some(yes)
        }
    })
}
/// On regarde la liste des appareils : c'est le moment de demander qui est là.
pub fn look(s: &S) {
    if s.get().cfg.share {
        change(s, |x| x.looked = Some(Instant::now()))
    }
}
/// Ouvre le pare-feu au réseau local, avec la demande de mot de passe du système.
pub fn unlock(s: &S) {
    let Some(how) = s.get().share.shut.clone() else {
        return;
    };
    let s = s.clone();
    crate::services::spawn("pare-feu", move || match crate::sys::phone::unlock(&how) {
        Ok(()) => {
            change(&s, |x| x.shut = None);
            look(&s)
        }
        Err(e) => s.toast(e),
    });
}
/// Renonce à un envoi, dans un sens ou dans l'autre.
pub fn stop(s: &S, id: u64) {
    if let Some(j) = s.get().share.jobs.iter().find(|j| j.id == id) {
        j.flow.stop.store(true, Relaxed)
    }
    s.poke();
}
/// Envoie des fichiers ou des dossiers à un appareil.
pub fn send(s: &S, to: &str, paths: Vec<PathBuf>) {
    let Some(p) = s.get().share.peers.iter().find(|p| p.id == to).cloned() else {
        s.toast("Cet appareil n'est plus à portée");
        return;
    };
    let s = s.clone();
    crate::services::spawn("envoi", move || {
        let id = next();
        let r = crate::guard::catch(|| match p.way {
            Way::LocalSend(at) => localsend::send(&s, id, &p, at, &paths),
            Way::Kde => kde(&s, id, &p, paths),
        });
        match r {
            Some(Ok(())) => stage(&s, id, Stage::Done),
            Some(Err(e)) => stage(&s, id, e),
            None => stage(&s, id, Stage::Failed("L'envoi a eu un souci".into())),
        }
    });
}
fn kde(s: &S, id: u64, p: &Peer, paths: Vec<PathBuf>) -> Result<(), Stage> {
    begin(
        s,
        Job {
            id,
            out: true,
            who: p.name.clone(),
            count: paths.len(),
            files: paths.clone(),
            text: None,
            size: 0,
            stage: Stage::Going,
            flow: Default::default(),
        },
    );
    // KDE Connect n'envoie pas les dossiers, et ne le dit pas.
    if paths.iter().any(|p| p.is_dir()) {
        return Err(Stage::Failed(
            "KDE Connect n'envoie pas les dossiers".into(),
        ));
    }
    crate::sys::phone::send(&p.id, &paths).map_err(Stage::Failed)
}

/// Les appareils que KDE Connect tient à portée.
#[cfg_attr(windows, allow(dead_code))]
pub fn kde_peers(s: &S, now: &[(String, String, Kind)]) {
    let list = |x: &Share| -> Vec<(String, String, Kind)> {
        x.peers
            .iter()
            .filter(|p| p.way == Way::Kde)
            .map(|p| (p.id.clone(), p.name.clone(), p.kind))
            .collect()
    };
    let now: Vec<_> = now
        .iter()
        .map(|(id, name, kind)| (id.clone(), clean(name, 40), *kind))
        .collect();
    if list(&s.get().share) == now {
        return;
    }
    change(s, |x| {
        x.peers.retain(|p| p.way != Way::Kde);
        x.peers.extend(now.into_iter().map(|(id, name, kind)| Peer {
            id,
            name,
            kind,
            way: Way::Kde,
            seen: Instant::now(),
        }))
    })
}
/// KDE Connect vient de recevoir quelque chose : un fichier déjà rangé, ou un lien qu'il a déjà ouvert.
#[cfg_attr(windows, allow(dead_code))]
pub fn kde_got(s: &S, who: &str, url: &str) {
    let file = crate::sys::desk::from_uri(url);
    let size = file.as_ref().and_then(|p| std::fs::metadata(p).ok());
    if let Some(f) = &file {
        crate::shelf::arrived(s, vec![f.clone()])
    }
    begin(
        s,
        Job {
            id: next(),
            out: false,
            who: clean(who, 40),
            text: file.is_none().then(|| url.to_owned()),
            files: file.into_iter().collect(),
            count: 1,
            size: size.map_or(0, |m| m.len()),
            stage: Stage::Done,
            flow: Default::default(),
        },
    )
}

/// Le partage, tant qu'il est allumé. Éteint, il dort.
pub fn run(s: &S) {
    loop {
        s.pause(std::time::Duration::from_secs(3600), |d| d.cfg.share);
        if s.get().cfg.share {
            localsend::serve(s, &identity(), &localsend::PORTS);
            change(s, |x| *x = Share::default())
        }
    }
}
/// Le nom sous lequel les téléphones voient ce PC.
pub fn pc_name() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        clean(
            &sysinfo::System::host_name().unwrap_or_else(|_| "PC".into()),
            40,
        )
    })
}
fn identity() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_default()
        .join("lucarne/partage.json")
}

/// Où écrire un fichier reçu : jamais hors du dossier, jamais sous un nom que le système comprendrait autrement.
fn inside(dir: &Path, name: &str) -> PathBuf {
    let mut p = dir.to_owned();
    let mut any = false;
    for part in name
        .split(['/', '\\'])
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let part: String = part
            .chars()
            .map(|c| {
                if c.is_control() || "<>:\"|?*".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        // Un point en tête cacherait le fichier ; en queue, Windows l'efface.
        let part = part.trim_matches(|c: char| c == '.' || c.is_whitespace());
        if part.is_empty() {
            continue;
        }
        const ODD: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];
        let stem = part.split('.').next().unwrap_or_default().to_lowercase();
        let odd = ODD.contains(&stem.trim_end_matches(|c: char| c.is_ascii_digit()));
        let part = clipped(part);
        p.push(if odd { format!("_{part}") } else { part });
        any = true
    }
    if !any {
        p.push("Fichier reçu")
    }
    p
}
/// Un nom que tous les disques acceptent (255 octets, et un accent en prend deux), sans perdre ce qui dit son type.
fn clipped(s: &str) -> String {
    const MOST: usize = 200;
    if s.len() <= MOST {
        return s.into();
    }
    let ext = s
        .rfind('.')
        .map(|i| &s[i..])
        .filter(|e| e.len() <= 16)
        .unwrap_or_default();
    let mut n = MOST - ext.len();
    while !s.is_char_boundary(n) {
        n -= 1
    }
    format!("{}{ext}", s[..n].trim_end())
}
/// Réserve un nom libre à côté de ceux déjà pris : « photo (2).jpg ».
fn free(p: &Path) -> std::io::Result<PathBuf> {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut to = p.to_owned();
    for n in 2..10_000 {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&to)
        {
            Err(e) if to.exists() || e.kind() == std::io::ErrorKind::AlreadyExists => {
                to = p.with_file_name(format!("{stem} ({n}){ext}"))
            }
            r => return r.map(|_| to),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Un fichier reçu en entier prend son nom, sans rien écraser.
fn settle(part: &Path, to: &Path) -> std::io::Result<PathBuf> {
    let to = free(to)?;
    crate::grab::ours(&to);
    if let Err(e) = std::fs::rename(part, &to) {
        let _ = std::fs::remove_file(&to);
        return Err(e);
    }
    // Windows prévient avant d'ouvrir un programme venu d'ailleurs, si on le lui dit.
    #[cfg(windows)]
    {
        let mut z = to.clone().into_os_string();
        z.push(":Zone.Identifier");
        let _ = std::fs::write(z, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nom_trop_long() {
        let p = inside(Path::new("/r"), &format!("{}.jpeg", "é".repeat(300)));
        let n = p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(n.len() <= 200 && n.ends_with("é.jpeg"), "{n}");
        let p = inside(Path::new("/r"), &"é".repeat(300));
        assert!(p.file_name().unwrap().len() <= 200);
    }
    #[test]
    fn jamais_hors_du_dossier() {
        let d = Path::new("/r");
        for (name, want) in [
            ("photo.jpg", "/r/photo.jpg"),
            ("../../etc/passwd", "/r/etc/passwd"),
            ("/etc/passwd", "/r/etc/passwd"),
            ("..\\..\\a.exe", "/r/a.exe"),
            ("C:\\Windows\\x", "/r/C_/Windows/x"),
            ("Vacances/plage.jpg", "/r/Vacances/plage.jpg"),
            (".bashrc", "/r/bashrc"),
            ("NUL.txt", "/r/_NUL.txt"),
            ("com1", "/r/_com1"),
            ("a\0b\n.txt", "/r/a_b_.txt"),
            ("..", "/r/Fichier reçu"),
            ("", "/r/Fichier reçu"),
        ] {
            assert_eq!(inside(d, name), Path::new(want), "{name:?}")
        }
    }
    #[test]
    fn noms_propres() {
        assert_eq!(clean(" iPhone de\u{202e} Zoé\n", 40), "iPhone de Zoé");
        assert_eq!(clean("\n\t", 40), "Appareil sans nom");
        assert_eq!(clean(&"é".repeat(99), 40).chars().count(), 40);
    }
}
