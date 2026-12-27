//! LocalSend, protocole 2.2 (https://github.com/localsend/protocol) : on s'annonce en multicast, on se répond en HTTPS.
use super::{wire::*, *};
use serde::{Deserialize, Serialize};
use serde_json::json;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket},
    sync::{Mutex, MutexGuard, OnceLock, atomic::AtomicUsize},
    time::Duration,
};

/// Le port habituel, puis deux autres si LocalSend tourne déjà sur ce PC.
pub const PORTS: [u16; 3] = [CAST, CAST + 1, CAST + 2];
const CAST: u16 = 53317;
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
const API: &str = "/api/localsend/v2/";
/// Sans réponse sur ce PC, la demande est refusée ; sur le téléphone, on attend un peu plus.
const PATIENCE: Duration = Duration::from_secs(120);
/// Plus rien n'arrive depuis ce temps : le téléphone est parti.
const SILENCE: Duration = Duration::from_secs(30);

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Info {
    alias: String,
    #[serde(default)]
    device_type: Option<String>,
    #[serde(default)]
    device_model: Option<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    protocol: Option<String>,
    #[serde(default)]
    download: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    announce: Option<bool>,
}
impl Info {
    fn kind(&self) -> Kind {
        match self.device_type.as_deref() {
            Some("mobile") => Kind::Phone,
            _ => Kind::Computer,
        }
    }
    /// L'appareil qui parle, s'il chiffre : en clair, rien ne dirait à qui l'on envoie.
    fn peer(&self, ip: IpAddr) -> Option<Peer> {
        (self.protocol.as_deref() != Some("http") && self.fingerprint.len() == 64).then(|| Peer {
            id: self.fingerprint.to_ascii_uppercase(),
            name: clean(&self.alias, 40),
            kind: self.kind(),
            way: Way::LocalSend(SocketAddr::new(ip, self.port.unwrap_or(CAST))),
            seen: Instant::now(),
        })
    }
}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    file_name: String,
    size: u64,
    #[serde(default)]
    file_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    metadata: Option<Dates>,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
struct Dates {
    #[serde(default)]
    modified: Option<String>,
}
#[derive(Deserialize, Serialize)]
struct Ask {
    info: Info,
    files: HashMap<String, Item>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Pass {
    session_id: String,
    files: HashMap<String, String>,
}

/// Ce PC sur le réseau.
struct Me {
    id: Identity,
    name: String,
    port: u16,
}
impl Me {
    fn info(&self) -> Info {
        let sys = if cfg!(windows) { "Windows" } else { "Linux" };
        Info {
            alias: self.name.clone(),
            version: "2.1".into(),
            device_model: Some(sys.into()),
            device_type: Some("desktop".into()),
            fingerprint: self.id.print.clone(),
            port: Some(self.port),
            protocol: Some("https".into()),
            download: false,
            announce: None,
        }
    }
    /// Une question à un appareil, et sa réponse.
    fn ask(
        &self,
        at: SocketAddr,
        print: &str,
        path: &str,
        body: &str,
        idle: Duration,
        stop: impl Fn() -> bool + Send + 'static,
    ) -> io::Result<(u16, Vec<u8>)> {
        let mut l = Link::call(&self.id, at, print, Box::new(stop))?;
        l.send(format!("POST {API}{path} HTTP/1.1\r\nHost: {at}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())?;
        l.idle = idle;
        reply(&mut l)
    }
}
fn reply(l: &mut Link) -> io::Result<(u16, Vec<u8>)> {
    let h = l.head()?;
    let code = h.first.split(' ').nth(1).and_then(|c| c.parse().ok());
    Ok((
        code.ok_or(io::ErrorKind::InvalidData)?,
        l.all(h.left, 4 << 20)?,
    ))
}
/// Qui l'on est, pour les envois : connu dès que le partage est allumé.
static ME: OnceLock<Mutex<Option<Arc<Me>>>> = OnceLock::new();
fn me() -> MutexGuard<'static, Option<Arc<Me>>> {
    lock(ME.get_or_init(Default::default))
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------- recevoir ----------
#[derive(PartialEq, Clone, Copy)]
enum At {
    Wait(u8), // essais déjà faits
    Busy(u8),
    Done,
    Bad,
}
struct Slot {
    item: Item,
    token: String,
    at: At,
}
/// Une réception acceptée, ou qui attend sa réponse. Une seule à la fois, comme LocalSend.
struct Session {
    id: String,
    job: u64,
    ip: IpAddr,
    files: HashMap<String, Slot>,
    flow: Arc<Flow>,
    last: Instant,
}
struct Host {
    s: S,
    me: Arc<Me>,
    tls: Arc<rustls::ServerConfig>,
    dir: PathBuf,
    off: Arc<AtomicBool>,
    open: AtomicUsize,
    now: Mutex<Option<Session>>,
    hello: std::sync::mpsc::SyncSender<(Peer, SocketAddr)>,
}
/// La place prise par une réception : rendue quoi qu'il arrive.
struct Claim<'a>(&'a Host, String);
impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut n = lock(&self.0.now);
        if n.as_ref().is_some_and(|x| x.id == self.1) {
            *n = None
        }
    }
}
type Answer = (u16, String);
fn no(code: u16, why: &str) -> Answer {
    (code, json!({ "message": why }).to_string())
}

impl Host {
    fn on<R>(&self, id: &str, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
        lock(&self.now).as_mut().filter(|x| x.id == id).map(f)
    }
    fn talk(&self, tcp: TcpStream, ip: IpAddr) -> io::Result<()> {
        let off = self.off.clone();
        let mut l = Link::accept(self.tls.clone(), tcp, Box::new(move || off.load(Relaxed)))?;
        let h = l.head()?;
        let mut w = h.first.split(' ');
        let (Some(verb), Some(path)) = (w.next(), w.next().and_then(|p| p.strip_prefix(API)))
        else {
            l.reply(404, "{}")?;
            l.close();
            return Ok(());
        };
        let (code, body) = match (verb, path.split('?').next().unwrap_or_default()) {
            ("GET", "info") => (200, self.info()),
            ("POST", "register") => {
                let i: Option<Info> = serde_json::from_slice(&l.all(h.left, 64 << 10)?).ok();
                // Un certificat montré doit être celui annoncé.
                let honest = |i: &Info| {
                    l.who()
                        .is_none_or(|p| p.eq_ignore_ascii_case(&i.fingerprint))
                };
                match i {
                    None => no(400, "Invalid body"),
                    Some(i) => {
                        if let Some(p) = i
                            .peer(ip)
                            .filter(|p| honest(&i) && p.id != self.me.id.print)
                        {
                            met(&self.s, p)
                        }
                        (200, self.info())
                    }
                }
            }
            ("POST", "prepare-upload") => {
                let body = l.all(h.left, 8 << 20)?;
                return self.offered(l, ip, &body);
            }
            ("POST", "upload") => self.upload(&mut l, ip, path, h.left),
            ("POST", "cancel") => {
                let id = param(path, "sessionId");
                if let Some(x) = lock(&self.now)
                    .as_ref()
                    .filter(|x| x.ip == ip && id.is_none_or(|i| i == x.id))
                {
                    x.flow.stop.store(true, Relaxed)
                }
                self.s.poke();
                (200, "{}".into())
            }
            _ => no(404, "Not found"),
        };
        l.reply(code, &body)?;
        l.close();
        Ok(())
    }
    fn info(&self) -> String {
        serde_json::to_string(&self.me.info()).unwrap_or_default()
    }
    /// On nous propose des fichiers. Ce fil vit aussi longtemps que la réception.
    fn offered(&self, mut l: Link, ip: IpAddr, body: &[u8]) -> io::Result<()> {
        let refuse = |mut l: Link, (c, b): Answer| {
            l.reply(c, &b)?;
            l.close();
            Ok(())
        };
        let Some(a) = serde_json::from_slice::<Ask>(body)
            .ok()
            .filter(|a| (1..=5000).contains(&a.files.len()))
        else {
            return refuse(l, no(400, "Invalid body"));
        };
        if l.who()
            .is_some_and(|p| !p.eq_ignore_ascii_case(&a.info.fingerprint))
        {
            return refuse(
                l,
                no(403, "Fingerprint does not match the client certificate"),
            );
        }
        let Ok(id) = secret() else {
            return refuse(l, no(500, "No entropy"));
        };
        let (job, flow) = (next(), Arc::<Flow>::default());
        {
            let mut n = lock(&self.now);
            if n.is_some() {
                drop(n);
                return refuse(l, no(409, "Blocked by another session"));
            }
            *n = Some(Session {
                id: id.clone(),
                job,
                ip,
                files: HashMap::new(),
                flow: flow.clone(),
                last: Instant::now(),
            });
        }
        let _claim = Claim(self, id.clone());
        let who = clean(&a.info.alias, 40);
        let mut items: Vec<Item> = a.files.into_values().collect();
        items.sort_by(|a, b| a.file_name.cmp(&b.file_name));
        let text = match &items[..] {
            [i] if i.file_type.starts_with("text/") && i.size <= 16 << 10 => {
                i.preview.clone().filter(|t| t.len() <= 16 << 10)
            }
            _ => None,
        };
        let size = items.iter().fold(0u64, |n, i| n.saturating_add(i.size));
        let offer = Offer {
            id: job,
            who: who.clone(),
            kind: a.info.kind(),
            names: items.iter().map(|i| clean(&i.file_name, 120)).collect(),
            size,
            text: text.clone(),
            said: None,
        };
        let count = items.len();
        change(&self.s, |x| x.offer = Some(offer));
        let yes = self.wait(&mut l, job, &flow);
        change(&self.s, |x| x.offer.take_if(|o| o.id == job).is_some());
        if !yes {
            return refuse(l, no(403, "Rejected"));
        }
        let mut j = Job {
            id: job,
            out: false,
            who,
            files: vec![],
            text,
            count,
            size,
            stage: Stage::Going,
            flow: flow.clone(),
        };
        if let Some(t) = &j.text {
            keep(&self.s, t);
            j.stage = Stage::Done;
            begin(&self.s, j);
            return refuse(l, (204, String::new()));
        }
        let mut pass = Pass {
            session_id: id.clone(),
            files: HashMap::new(),
        };
        let mut files = HashMap::new();
        for item in items {
            let Ok(token) = secret() else {
                return refuse(l, no(500, "No entropy"));
            };
            pass.files.insert(item.id.clone(), token.clone());
            files.insert(
                item.id.clone(),
                Slot {
                    item,
                    token,
                    at: At::Wait(0),
                },
            );
        }
        self.on(&id, |x| (x.files, x.last) = (files, Instant::now()));
        begin(&self.s, j);
        let told = l.reply(200, &serde_json::to_string(&pass).unwrap_or_default());
        l.close();
        let end = if told.is_err() {
            Stage::Failed("Le téléphone a raccroché".into())
        } else {
            self.follow(&id, &flow)
        };
        // D'abord plus rien n'entre, ensuite on dit que c'est fini.
        drop(_claim);
        stage(&self.s, job, end);
        Ok(())
    }
    /// Attend le oui ou le non ; non aussi si l'autre a renoncé.
    fn wait(&self, l: &mut Link, job: u64, flow: &Flow) -> bool {
        let start = Instant::now();
        while start.elapsed() < PATIENCE && !flow.stopped() && !self.off.load(Relaxed) && !l.gone()
        {
            let said = |d: &Data| {
                d.share
                    .offer
                    .as_ref()
                    .filter(|o| o.id == job)
                    .and_then(|o| o.said)
            };
            self.s.pause(Duration::from_millis(400), |d| {
                said(d).is_some() || flow.stopped()
            });
            if let Some(yes) = said(&self.s.get()) {
                return yes;
            }
        }
        false
    }
    /// Suit une réception jusqu'au bout.
    fn follow(&self, id: &str, flow: &Flow) -> Stage {
        loop {
            self.s.pause(Duration::from_millis(500), |_| flow.stopped());
            if flow.stopped() || self.off.load(Relaxed) {
                return Stage::Stopped;
            }
            let Some((left, bad, busy, last)) = self.on(id, |x| {
                let n = |f: fn(&At) -> bool| x.files.values().filter(|s| f(&s.at)).count();
                (
                    n(|a| matches!(a, At::Wait(_) | At::Busy(_))),
                    n(|a| *a == At::Bad),
                    n(|a| matches!(a, At::Busy(_))),
                    x.last,
                )
            }) else {
                return Stage::Stopped;
            };
            match (left, bad) {
                (0, 0) => return Stage::Done,
                (0, 1) => return Stage::Failed("Un fichier n'est pas arrivé".into()),
                (0, n) => return Stage::Failed(format!("{n} fichiers ne sont pas arrivés")),
                _ if busy == 0 && last.elapsed() > SILENCE => {
                    return Stage::Failed("L'appareil ne répond plus".into());
                }
                _ => {}
            }
        }
    }
    fn upload(&self, l: &mut Link, ip: IpAddr, path: &str, left: Left) -> Answer {
        let (Some(id), Some(file), Some(token)) = (
            param(path, "sessionId"),
            param(path, "fileId"),
            param(path, "token"),
        ) else {
            return no(400, "Missing parameters");
        };
        let got = self.on(&id, |x| {
            let s = x
                .files
                .get_mut(&file)
                .filter(|s| s.token == token && x.ip == ip && !x.flow.stopped())?;
            let At::Wait(n) = s.at else { return None };
            s.at = At::Busy(n);
            Some((s.item.clone(), n, x.flow.clone(), x.job))
        });
        let Some((item, tries, flow, job)) = got.flatten() else {
            return no(403, "Invalid token or IP address");
        };
        let (off, f) = (self.off.clone(), flow.clone());
        l.stop = Box::new(move || off.load(Relaxed) || f.stopped());
        l.idle = SILENCE;
        let count = Count {
            s: self.s.clone(),
            flow,
            mine: 0,
            told: Instant::now(),
        };
        let r = self.write(l, left, &item, &token, count);
        let (at, out) = match &r {
            Ok(_) => (At::Done, (200, String::new())),
            // Abîmé en route : l'autre peut recommencer.
            Err(e) if e.kind() == io::ErrorKind::InvalidData => (
                if tries < 2 {
                    At::Wait(tries + 1)
                } else {
                    At::Bad
                },
                no(422, "Checksum mismatch"),
            ),
            Err(e) => {
                eprintln!(
                    "lucarne : réception de {} : {e}",
                    clean(&item.file_name, 120)
                );
                (At::Bad, no(500, "Could not save the file"))
            }
        };
        if let Ok(p) = r {
            change(&self.s, |x| {
                if let Some(j) = x.jobs.iter_mut().find(|j| j.id == job) {
                    j.files.push(p)
                }
            })
        }
        self.on(&id, |x| {
            if let Some(s) = x.files.get_mut(&file) {
                s.at = at
            }
            x.last = Instant::now()
        });
        out
    }
    /// Écrit à côté, sous un nom provisoire : un fichier n'apparaît sous le sien qu'une fois complet.
    fn write(
        &self,
        l: &mut Link,
        mut left: Left,
        item: &Item,
        token: &str,
        mut count: Count,
    ) -> io::Result<PathBuf> {
        let to = inside(&self.dir, &item.file_name);
        let home = to.parent().unwrap_or(&self.dir);
        std::fs::create_dir_all(home)?;
        let part = Part(home.join(format!(".lucarne-{token}.part")));
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part.0)?;
        let (mut sum, mut b, mut n) = (Sum::new(), vec![0; 64 << 10], 0u64);
        loop {
            let k = l.body(&mut left, &mut b)?;
            if k == 0 {
                break;
            }
            n += k as u64;
            // Plus que promis : ce n'est pas ce qu'on a accepté.
            if n > item.size {
                return Err(io::Error::other("plus long qu'annoncé"));
            }
            f.write_all(&b[..k])?;
            sum.add(&b[..k]);
            count.add(k)
        }
        if n != item.size {
            return Err(io::Error::other("incomplet"));
        }
        if item
            .sha256
            .as_ref()
            .is_some_and(|x| !x.is_empty() && !x.eq_ignore_ascii_case(&sum.end()))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let date = item
            .metadata
            .as_ref()
            .and_then(|m| chrono::DateTime::parse_from_rfc3339(m.modified.as_deref()?).ok());
        if let Some(d) = date {
            let _ = f.set_modified(d.into());
        }
        drop(f);
        let to = free(&to)?;
        if let Err(e) = std::fs::rename(&part.0, &to) {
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
        count.mine = 0;
        Ok(to)
    }
}
/// Un fichier en cours d'écriture, effacé s'il n'aboutit pas.
struct Part(PathBuf);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
/// Compte ce qui passe, et réveille l'interface dix fois par seconde au plus. Lâché avant la fin, il reprend son compte.
struct Count {
    s: S,
    flow: Arc<Flow>,
    mine: u64,
    told: Instant,
}
impl Count {
    fn add(&mut self, n: usize) {
        self.mine += n as u64;
        self.flow.done.fetch_add(n as u64, Relaxed);
        if self.told.elapsed() > Duration::from_millis(100) {
            self.told = Instant::now();
            self.s.wake()
        }
    }
}
impl Drop for Count {
    fn drop(&mut self) {
        self.flow.done.fetch_sub(self.mine, Relaxed);
    }
}

// ---------- être là ----------
/// Les adresses de ce PC, avec la taille de leur réseau.
fn nets() -> Vec<(Ipv4Addr, u8)> {
    let mut v: Vec<(Ipv4Addr, u8)> = sysinfo::Networks::new_with_refreshed_list()
        .iter()
        .flat_map(|n| n.iter())
        .flat_map(|(_, d)| d.ip_networks().to_vec())
        .filter_map(|n| match n.addr {
            IpAddr::V4(a) if !a.is_loopback() => Some((a, n.prefix)),
            _ => None,
        })
        .collect();
    v.sort();
    v.dedup();
    v
}
/// Le réseau de la maison, pas Internet : une adresse privée, ou voisine d'une des nôtres.
fn near(ip: IpAddr, nets: &[(Ipv4Addr, u8)]) -> bool {
    let IpAddr::V4(a) = ip else { return false };
    let same = |(b, n): &(Ipv4Addr, u8)| {
        *n > 0 && (a.to_bits() ^ b.to_bits()).leading_zeros() >= *n as u32
    };
    a.is_loopback() || a.is_private() || a.is_link_local() || nets.iter().any(same)
}
fn ear(nets: &[(Ipv4Addr, u8)]) -> io::Result<UdpSocket> {
    let k = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Partagé avec LocalSend, s'il tourne aussi.
    k.set_reuse_address(true)?;
    #[cfg(unix)]
    k.set_reuse_port(true)?;
    k.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, CAST)).into())?;
    for (a, _) in nets {
        let _ = k.join_multicast_v4(&GROUP, a);
    }
    // Windows ne réveille pas une lecture quand on ferme : elle se réveille seule.
    #[cfg(windows)]
    k.set_read_timeout(Some(Duration::from_secs(3)))?;
    Ok(k.into())
}
/// Dit à tout le réseau qu'on est là ; chacun répond en se présentant. Trois fois, car ces messages se perdent.
fn shout(me: &Me, nets: &[(Ipv4Addr, u8)], off: &AtomicBool) {
    let Ok(m) = serde_json::to_vec(&Info {
        announce: Some(true),
        ..me.info()
    }) else {
        return;
    };
    for ms in [0, 400, 1500] {
        std::thread::sleep(Duration::from_millis(ms));
        if off.load(Relaxed) {
            return;
        }
        for (a, _) in nets {
            let Ok(k) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
                continue;
            };
            if k.set_multicast_if_v4(a).is_ok() && k.set_multicast_ttl_v4(1).is_ok() {
                let _ = k.send_to(&m, &SocketAddr::from((GROUP, CAST)).into());
            }
        }
    }
}
/// Ferme tout en partant, même après une erreur.
struct Close {
    off: Arc<AtomicBool>,
    port: u16,
    ears: Vec<UdpSocket>,
}
impl Close {
    fn deafen(&mut self) {
        for k in self.ears.drain(..) {
            let _ = Socket::from(k).shutdown(std::net::Shutdown::Both);
        }
    }
}
impl Drop for Close {
    fn drop(&mut self) {
        self.off.store(true, Relaxed);
        self.deafen();
        // Réveille l'écoute, qui voit alors qu'elle doit s'arrêter.
        let _ = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_secs(1),
        );
        *me() = None;
    }
}

/// Ouvre la porte : à partir d'ici, on peut nous écrire. Elle se referme quand `Close` disparaît.
fn open(s: &S, id: Identity, ports: &[u16], dir: PathBuf) -> Result<(Arc<Host>, Close), String> {
    let tcp = ports
        .iter()
        .find_map(|p| TcpListener::bind((Ipv4Addr::UNSPECIFIED, *p)).ok());
    let tcp = tcp.ok_or_else(|| format!("Le port {CAST} est déjà pris"))?;
    let port = tcp.local_addr().map_err(|e| e.to_string())?.port();
    let tls = id.server()?;
    let name = clean(
        &sysinfo::System::host_name().unwrap_or_else(|_| "PC".into()),
        40,
    );
    let me = Arc::new(Me { id, name, port });
    let off = Arc::new(AtomicBool::new(false));
    let close = Close {
        off: off.clone(),
        port,
        ears: vec![],
    };
    let (hello, calls) = std::sync::mpsc::sync_channel::<(Peer, SocketAddr)>(16);
    let host = Arc::new(Host {
        s: s.clone(),
        me: me.clone(),
        tls,
        dir,
        off: off.clone(),
        open: AtomicUsize::new(0),
        now: Mutex::new(None),
        hello,
    });
    let h = host.clone();
    crate::services::spawn("partage-porte", move || door(&h, tcp));
    let s = s.clone();
    crate::services::spawn("partage-salut", move || {
        let mut last: HashMap<SocketAddr, Instant> = HashMap::new();
        while let Ok((p, at)) = calls.recv() {
            last.retain(|_, t| t.elapsed() < Duration::from_secs(1));
            if off.load(Relaxed) || last.insert(at, Instant::now()).is_some() {
                continue;
            }
            let (body, o) = (
                serde_json::to_string(&me.info()).unwrap_or_default(),
                off.clone(),
            );
            // Sa réponse prouve qu'il est joignable, et qu'il est bien celui qu'il dit.
            let r = me.ask(
                at,
                &p.id,
                "register",
                &body,
                Duration::from_secs(3),
                move || o.load(Relaxed),
            );
            if r.is_ok_and(|r| r.0 == 200) {
                met(&s, p)
            }
        }
    });
    Ok((host, close))
}
/// Écoute, s'annonce et répond, jusqu'à ce que le partage soit éteint.
pub fn serve(s: &S, identity: &Path, ports: &[u16]) {
    let dir = dirs::download_dir().or_else(dirs::home_dir);
    let r = dir
        .ok_or_else(|| "Dossier Téléchargements introuvable".to_owned())
        .and_then(|d| open(s, Identity::load(identity)?, ports, d));
    let (host, mut close) = match r {
        Ok(x) => x,
        Err(e) => {
            eprintln!("lucarne : partage : {e}");
            change(s, |x| x.net = Net::Broken(e));
            s.pause(Duration::from_secs(60), |d| !d.cfg.share);
            return;
        }
    };
    let (me_, off) = (host.me.clone(), host.off.clone());
    *me() = Some(me_.clone());
    let shut = crate::sys::phone::shut(me_.port);
    change(s, |x| (x.net, x.shut) = (Net::On(me_.port), shut));

    let (mut known, mut looked, mut first) = (vec![], None, true);
    while s.get().cfg.share {
        let now = nets();
        let moved = now != known;
        if moved {
            known = now;
            close.deafen();
            match ear(&known).and_then(|k| Ok((k.try_clone()?, k))) {
                Ok((k, mine)) => {
                    close.ears.push(mine);
                    let h = host.clone();
                    crate::services::spawn("partage-oreille", move || listen(&h, k))
                }
                // Sans elle, le téléphone peut encore nous trouver en essayant chaque adresse.
                Err(e) => eprintln!("lucarne : partage : pas d'annonces ({e})"),
            }
        }
        let want = s.get().share.looked;
        if moved || first || want != looked {
            (looked, first) = (want, false);
            let start = Instant::now();
            shout(&me_, &known, &off);
            s.pause(Duration::from_secs(3), |d| !d.cfg.share);
            // Ceux qui n'ont pas répondu ne sont plus là.
            let gone = |p: &Peer| matches!(p.way, Way::LocalSend(_)) && p.seen < start;
            if s.get().share.peers.iter().any(gone) {
                change(s, |x| x.peers.retain(|p| !gone(p)))
            }
        }
        let net = s.get().status.net_name.clone();
        s.pause(Duration::from_secs(60), |d| {
            !d.cfg.share || d.share.looked != looked || d.status.net_name != net
        });
    }
}
fn door(h: &Arc<Host>, tcp: TcpListener) {
    let mut seen: (Option<Instant>, Vec<(Ipv4Addr, u8)>) = (None, vec![]);
    loop {
        let c = tcp.accept();
        if h.off.load(Relaxed) {
            return;
        }
        // Plus de place pour une liaison de plus : laisser souffler plutôt que tourner à vide.
        let Ok((c, from)) = c else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        if seen.0.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            seen = (Some(Instant::now()), nets())
        }
        if !near(from.ip(), &seen.1) || h.open.load(Relaxed) >= 24 {
            continue;
        }
        h.open.fetch_add(1, Relaxed);
        let h = h.clone();
        crate::services::spawn("partage-visite", move || {
            let _ = crate::guard::catch(|| h.talk(c, from.ip()));
            h.open.fetch_sub(1, Relaxed);
        });
    }
}
fn listen(h: &Host, k: UdpSocket) {
    let (mut b, mut bad) = ([0; 4096], 0);
    while !h.off.load(Relaxed) && bad < 10 {
        let (n, from) = match k.recv_from(&mut b) {
            Ok((0, _)) => return,
            Ok(x) => x,
            Err(e) if [io::ErrorKind::WouldBlock, io::ErrorKind::TimedOut].contains(&e.kind()) => {
                continue;
            }
            Err(_) => {
                bad += 1;
                continue;
            }
        };
        bad = 0;
        let Ok(i) = serde_json::from_slice::<Info>(&b[..n]) else {
            continue;
        };
        let Some(p) = i.peer(from.ip()).filter(|p| p.id != h.me.id.print) else {
            continue;
        };
        if let Way::LocalSend(at) = p.way {
            let _ = h.hello.try_send((p, at));
        }
    }
}

// ---------- envoyer ----------
/// Les fichiers à envoyer, dossiers dépliés : chemin, nom chez l'autre, taille.
fn list(paths: &[PathBuf]) -> Vec<(PathBuf, String, u64)> {
    let mut v = vec![];
    let mut todo: Vec<(PathBuf, String)> = paths
        .iter()
        .rev()
        .map(|p| {
            (
                p.clone(),
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            )
        })
        .collect();
    while let Some((p, name)) = todo.pop() {
        // Un lien dans un dossier peut mener n'importe où, ou tourner en rond.
        let Ok(m) = (if name.contains('/') {
            std::fs::symlink_metadata(&p)
        } else {
            std::fs::metadata(&p)
        }) else {
            continue;
        };
        if m.is_file() {
            v.push((p, name, m.len()))
        } else if m.is_dir() {
            todo.extend(
                std::fs::read_dir(&p)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| {
                        (
                            e.path(),
                            format!("{name}/{}", e.file_name().to_string_lossy()),
                        )
                    }),
            )
        }
        if v.len() > 5000 {
            break;
        }
    }
    v
}
fn mime(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
}
pub fn send(s: &S, job: u64, p: &Peer, at: SocketAddr, paths: &[PathBuf]) -> Result<(), Stage> {
    let me = me()
        .clone()
        .ok_or_else(|| Stage::Failed("Le partage est éteint".into()))?;
    send_as(&me, s, job, p, at, paths)
}
fn send_as(
    me: &Me,
    s: &S,
    job: u64,
    p: &Peer,
    at: SocketAddr,
    paths: &[PathBuf],
) -> Result<(), Stage> {
    let fail = |m: &str| Err(Stage::Failed(m.into()));
    let files = list(paths);
    let flow = Arc::<Flow>::default();
    begin(
        s,
        Job {
            id: job,
            out: true,
            who: p.name.clone(),
            files: paths.to_vec(),
            text: None,
            count: files.len(),
            size: files.iter().map(|f| f.2).sum(),
            stage: Stage::Asking,
            flow: flow.clone(),
        },
    );
    if files.is_empty() {
        return fail("Rien à envoyer");
    }
    if files.len() > 5000 {
        return fail("Trop de fichiers d'un coup : 5000 au plus");
    }
    let items = files.iter().enumerate().map(|(i, (p, name, size))| {
        let date = std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());
        (
            i.to_string(),
            Item {
                id: i.to_string(),
                file_name: name.clone(),
                size: *size,
                file_type: mime(name).into(),
                sha256: None,
                preview: None,
                metadata: Some(Dates { modified: date }),
            },
        )
    });
    let ask = serde_json::to_string(&Ask {
        info: me.info(),
        files: items.collect(),
    })
    .unwrap_or_default();
    let f = flow.clone();
    let lost = |e: io::Error| {
        if flow.stopped() {
            Stage::Stopped
        } else {
            eprintln!("lucarne : envoi : {e}");
            Stage::Failed(format!("{} ne répond pas", p.name))
        }
    };
    // Raccrocher pendant la question suffit à la retirer du téléphone.
    let (code, body) = me
        .ask(at, &p.id, "prepare-upload", &ask, PATIENCE * 2, move || {
            f.stopped()
        })
        .map_err(lost)?;
    let pass: Pass = match code {
        200 => {
            serde_json::from_slice(&body).map_err(|_| Stage::Failed("Réponse illisible".into()))?
        }
        204 => return Ok(()),
        401 => {
            return fail("Cet appareil demande un code PIN, à retirer dans ses réglages LocalSend");
        }
        403 => return Err(Stage::Failed(format!("{} a refusé", p.name))),
        409 => return fail("Cet appareil est occupé par un autre envoi"),
        _ => return fail("Cet appareil a refusé la demande"),
    };
    change(s, |x| {
        if let Some(j) = x.jobs.iter_mut().find(|j| j.id == job) {
            j.stage = Stage::Going;
            // Il a pu ne garder que certains fichiers.
            j.count = pass.files.len();
            j.size = files
                .iter()
                .enumerate()
                .filter(|(i, _)| pass.files.contains_key(&i.to_string()))
                .map(|(_, f)| f.2)
                .sum()
        }
    });
    let mut bad = 0;
    for (i, (path, _, size)) in files.iter().enumerate() {
        let i = i.to_string();
        let Some(token) = pass.files.get(&i) else {
            continue;
        };
        let to = format!(
            "upload?sessionId={}&fileId={i}&token={}",
            quote(&pass.session_id),
            quote(token)
        );
        let count = Count {
            s: s.clone(),
            flow: flow.clone(),
            mine: 0,
            told: Instant::now(),
        };
        match upload(me, at, &p.id, &to, path, *size, count) {
            Ok(200) => {}
            _ if flow.stopped() => {
                let _ = me.ask(
                    at,
                    &p.id,
                    &format!("cancel?sessionId={}", quote(&pass.session_id)),
                    "",
                    Duration::from_secs(3),
                    || false,
                );
                return Err(Stage::Stopped);
            }
            // L'autre a renoncé : inutile d'essayer les suivants.
            Ok(403) => return Err(Stage::Failed(format!("{} a arrêté l'envoi", p.name))),
            Ok(_) => bad += 1,
            Err(e) => {
                eprintln!("lucarne : envoi : {e}");
                bad += 1;
                // Plus personne au bout : les autres fichiers attendraient pour rien.
                if TcpStream::connect_timeout(&at, Duration::from_secs(3)).is_err() {
                    return Err(lost(e));
                }
            }
        }
    }
    match bad {
        0 => Ok(()),
        1 => fail("Un fichier n'est pas parti"),
        n => Err(Stage::Failed(format!("{n} fichiers ne sont pas partis"))),
    }
}
fn upload(
    me: &Me,
    at: SocketAddr,
    print: &str,
    to: &str,
    path: &Path,
    size: u64,
    mut count: Count,
) -> io::Result<u16> {
    let mut f = std::fs::File::open(path)?.take(size);
    let flow = count.flow.clone();
    let mut l = Link::call(&me.id, at, print, Box::new(move || flow.stopped()))?;
    l.idle = SILENCE;
    l.send(format!("POST {API}{to} HTTP/1.1\r\nHost: {at}\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n").as_bytes())?;
    let mut b = vec![0; 64 << 10];
    loop {
        match f.read(&mut b)? {
            0 => break,
            n => {
                l.send(&b[..n])?;
                count.add(n)
            }
        }
    }
    // Raccourci entre-temps : l'autre attendrait la suite.
    if f.limit() > 0 {
        return Err(io::Error::other("fichier modifié pendant l'envoi"));
    }
    let (code, _) = reply(&mut l)?;
    if code == 200 {
        count.mine = 0
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Pc {
        s: S,
        dir: PathBuf,
        host: Arc<Host>,
        _close: Close,
    }
    fn pc(name: &str) -> Pc {
        pc_at(name, 0)
    }
    fn pc_at(name: &str, port: u16) -> Pc {
        let dir =
            std::env::temp_dir().join(format!("lucarne-partage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let s = Shared::demo();
        let (host, _close) =
            open(&s, Identity::new().unwrap(), &[port], dir.join("reçus")).unwrap();
        Pc {
            s,
            dir,
            host,
            _close,
        }
    }
    impl Pc {
        fn peer(&self) -> (Peer, SocketAddr) {
            let at = SocketAddr::from((Ipv4Addr::LOCALHOST, self.host.me.port));
            (self.host.me.info().peer(at.ip()).unwrap(), at)
        }
        /// Répond à la prochaine demande, depuis un autre fil.
        fn says(&self, yes: bool) -> std::thread::JoinHandle<Offer> {
            let s = self.s.clone();
            std::thread::spawn(move || {
                s.pause(Duration::from_secs(10), |d| d.share.offer.is_some());
                let o = s.get().share.offer.clone().expect("une demande");
                answer(&s, o.id, yes);
                o
            })
        }
        fn send(&self, to: &Pc, paths: &[PathBuf]) -> Result<(), Stage> {
            let (p, at) = to.peer();
            send_as(&self.host.me, &self.s, next(), &p, at, paths)
        }
        fn job(&self) -> Job {
            self.s.get().share.jobs[0].clone()
        }
        fn ends(&self) -> Job {
            self.s.pause(Duration::from_secs(10), |d| {
                d.share.jobs.first().is_some_and(|j| !j.stage.live())
            });
            self.job()
        }
        fn put(&self, name: &str, b: &[u8]) -> PathBuf {
            let p = self.dir.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b).unwrap();
            p
        }
        fn ask(&self, to: &Pc, path: &str, body: &str) -> (u16, Vec<u8>) {
            let (p, at) = to.peer();
            self.host
                .me
                .ask(at, &p.id, path, body, Duration::from_secs(10), || false)
                .unwrap()
        }
    }
    impl Drop for Pc {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn aller_simple() {
        let (a, b) = (pc("a1"), pc("b1"));
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let v = [
            a.put("été 1.jpg", &big),
            a.put("Vacances/plage.txt", b"sable"),
            a.put("Vacances/vide", b""),
        ];
        let paths = [v[0].clone(), a.dir.join("Vacances")];
        let said = b.says(true);
        assert_eq!(a.send(&b, &paths), Ok(()));
        let o = said.join().unwrap();
        assert_eq!((o.names.len(), o.size, o.text), (3, 3_000_005, None));
        let j = b.ends();
        assert_eq!(
            (j.stage.clone(), j.files.len(), j.flow.done()),
            (Stage::Done, 3, 3_000_005)
        );
        let got = b.dir.join("reçus");
        assert_eq!(std::fs::read(got.join("été 1.jpg")).unwrap(), big);
        assert_eq!(
            std::fs::read(got.join("Vacances/plage.txt")).unwrap(),
            b"sable"
        );
        assert_eq!(names(&got.join("Vacances")), ["plage.txt", "vide"]);
        assert_eq!(a.job().flow.done(), 3_000_005);
        let date = |p: PathBuf| std::fs::metadata(p).unwrap().modified().unwrap();
        assert!(
            date(v[0].clone())
                .duration_since(date(got.join("été 1.jpg")))
                .unwrap_or_default()
                < Duration::from_millis(5)
        );
        // Le même encore : rien n'est écrasé.
        let said = b.says(true);
        a.send(&b, &v[..1]).unwrap();
        said.join().unwrap();
        b.ends();
        assert_eq!(names(&got), ["Vacances", "été 1 (2).jpg", "été 1.jpg"]);
    }
    #[test]
    fn rien_sans_un_oui() {
        let (a, b) = (pc("a2"), pc("b2"));
        let f = a.put("x.bin", b"abc");
        let said = b.says(false);
        assert!(
            matches!(a.send(&b, std::slice::from_ref(&f)), Err(Stage::Failed(m)) if m.contains("refusé"))
        );
        said.join().unwrap();
        assert!(b.s.get().share.offer.is_none() && b.s.get().share.jobs.is_empty());
        assert!(!b.dir.join("reçus").exists());
        // Un faux laissez-passer n'ouvre rien.
        assert_eq!(
            a.ask(&b, "upload?sessionId=A&fileId=0&token=B", "abc").0,
            403
        );
        // L'autre renonce pendant la question : elle disparaît, et la place est libre.
        let (s, bs) = (a.s.clone(), b.s.clone());
        let quit = std::thread::spawn(move || {
            bs.pause(Duration::from_secs(10), |d| d.share.offer.is_some());
            let id = s.get().share.jobs[0].id;
            stop(&s, id)
        });
        assert_eq!(a.send(&b, &[f]), Err(Stage::Stopped));
        quit.join().unwrap();
        b.s.pause(Duration::from_secs(5), |d| d.share.offer.is_none());
        assert!(b.s.get().share.offer.is_none());
    }
    #[test]
    fn un_autre_a_la_meme_adresse() {
        let (a, b) = (pc("a3"), pc("b3"));
        let (mut p, at) = b.peer();
        p.id = "0".repeat(64);
        let f = a.put("x", b"abc");
        assert!(matches!(
            send_as(&a.host.me, &a.s, next(), &p, at, &[f]),
            Err(Stage::Failed(_))
        ));
        assert!(b.s.get().share.offer.is_none(), "il n'a rien su");
        // Se présenter avec l'empreinte d'un autre ne marche pas non plus.
        let mut i = a.host.me.info();
        i.fingerprint = "F".repeat(64);
        a.ask(&b, "register", &serde_json::to_string(&i).unwrap());
        assert!(b.s.get().share.peers.is_empty());
        a.ask(
            &b,
            "register",
            &serde_json::to_string(&a.host.me.info()).unwrap(),
        );
        assert_eq!(b.s.get().share.peers[0].id, a.host.me.id.print);
    }
    fn offer(a: &Pc, name: &str, size: u64, extra: serde_json::Value) -> String {
        let mut f =
            json!({ "id": "é&1", "fileName": name, "size": size, "fileType": "text/plain" });
        f.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({ "info": a.host.me.info(), "files": { "é&1": f } }).to_string()
    }
    #[test]
    fn message_sans_fichier() {
        let (a, b) = (pc("a4"), pc("b4"));
        let said = b.says(true);
        let r = a.ask(
            &b,
            "prepare-upload",
            &offer(&a, "m.txt", 19, json!({ "preview": "https://exemple.org" })),
        );
        assert_eq!(
            (r.0, said.join().unwrap().text.as_deref()),
            (204, Some("https://exemple.org"))
        );
        assert_eq!(b.job().text.as_deref(), Some("https://exemple.org"));
        assert!(!b.dir.join("reçus").exists());
    }
    /// Abîmé, trop long, trop court, hors du dossier : rien de tout cela ne laisse de trace.
    #[test]
    fn fichiers_douteux() {
        let (a, b) = (pc("a5"), pc("b5"));
        let go = |name: &str, size: u64, extra: serde_json::Value, bodies: &[&str]| -> Vec<u16> {
            let said = b.says(true);
            let (c, r) = a.ask(&b, "prepare-upload", &offer(&a, name, size, extra));
            said.join().unwrap();
            assert_eq!(c, 200);
            // Une seconde demande attend son tour.
            assert_eq!(
                a.ask(&b, "prepare-upload", &offer(&a, name, size, json!({})))
                    .0,
                409
            );
            let p: Pass = serde_json::from_slice(&r).unwrap();
            let to = format!(
                "upload?sessionId={}&fileId={}&token={}",
                p.session_id,
                quote("é&1"),
                p.files["é&1"]
            );
            let v = bodies.iter().map(|x| a.ask(&b, &to, x).0).collect();
            b.ends();
            b.s.pause(Duration::from_secs(5), |_| lock(&b.host.now).is_none());
            v
        };
        let got = b.dir.join("reçus");
        let sum = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert_eq!(
            go("a.txt", 3, json!({ "sha256": sum }), &["abx", "abc", "abc"]),
            [422, 200, 403]
        );
        assert_eq!(go("b.txt", 3, json!({}), &["abcd"]), [500]);
        assert!(matches!(b.job().stage, Stage::Failed(_)));
        assert_eq!(go("c.txt", 3, json!({}), &["ab"]), [500]);
        assert_eq!(
            go(
                "../../d.txt",
                3,
                json!({ "sha256": null, "preview": null }),
                &["abc"]
            ),
            [200]
        );
        assert_eq!(names(&got), ["a.txt", "d.txt"]);
        assert_eq!(names(&b.dir), ["reçus"]);
    }
    #[test]
    fn ferme_vraiment() {
        let a = pc("a6");
        let at = a.peer().1;
        assert!(TcpStream::connect(at).is_ok());
        let Pc { s, host, .. } = &a;
        let _ = (s, host);
        a.host.off.store(true, Relaxed);
        let _ = TcpStream::connect(at);
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            TcpStream::connect(at).is_err(),
            "la porte est encore ouverte"
        );
    }
    #[test]
    fn voisins_seulement() {
        let nets = [(Ipv4Addr::new(130, 1, 2, 3), 24)];
        for (ip, ok) in [
            ("192.168.1.9", true),
            ("10.4.4.4", true),
            ("130.1.2.200", true),
            ("130.1.3.1", false),
            ("8.8.8.8", false),
            ("::1", false),
        ] {
            assert_eq!(near(ip.parse().unwrap(), &nets), ok, "{ip}")
        }
    }
    /// Vers le vrai programme, trouvé tout seul par ses annonces.
    #[test]
    #[ignore = "demande localsend-cli"]
    fn vers_le_vrai_localsend() {
        let cli = std::env::var("LOCALSEND_CLI").unwrap();
        let a = pc("a8");
        let (s, home) = (a.s.clone(), a.dir.join("maison"));
        a.s.get().cfg.share = true;
        let f = a.put("photo.jpg", &vec![9; 3_000_000]);
        let id = a.dir.join("id.json");
        let t = std::thread::spawn(move || serve(&s, &id, &[CAST + 1]));
        let got = home.join("arrivée");
        std::fs::create_dir_all(&got).unwrap();
        let mut c = std::process::Command::new("script")
            .args([
                "-qfec",
                &format!("{cli} --alias Vrai --destination '{}'", got.display()),
                "/dev/null",
            ])
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("TERM", "xterm")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut keys = c.stdin.take().unwrap();
        a.s.pause(Duration::from_secs(20), |d| {
            d.share.peers.iter().any(|p| p.name == "Vrai")
        });
        let p =
            a.s.get()
                .share
                .peers
                .iter()
                .find(|p| p.name == "Vrai")
                .cloned()
                .expect("LocalSend n'a pas été trouvé");
        super::super::send(&a.s, &p.id, vec![f]);
        a.s.pause(Duration::from_secs(10), |d| {
            d.share
                .jobs
                .first()
                .is_some_and(|j| j.stage == Stage::Asking)
        });
        std::thread::sleep(Duration::from_secs(1));
        keys.write_all(b"y").unwrap();
        let end = a.ends().stage;
        keys.write_all(&[3]).unwrap();
        let _ = c.wait();
        assert_eq!(end, Stage::Done);
        assert_eq!(
            std::fs::metadata(got.join("photo.jpg")).unwrap().len(),
            3_000_000
        );
        a.s.set(|c| c.share = false);
        t.join().unwrap();
    }
    /// Contre le vrai programme : `LOCALSEND_CLI=…/localsend-cli cargo test vrai_localsend -- --ignored`.
    #[test]
    #[ignore = "demande localsend-cli"]
    fn vrai_localsend() {
        let cli = std::env::var("LOCALSEND_CLI").unwrap();
        let b = pc_at("b7", CAST);
        let f = b.put("envoi/photo d'été.jpg", &vec![7; 5_000_000]);
        let run = |args: &[&str]| {
            std::process::Command::new(&cli)
                .env("HOME", &b.dir)
                .env("XDG_CONFIG_HOME", b.dir.join("cli"))
                .env("LOCALSEND_PORT", "53399")
                .args(args)
                .output()
                .unwrap()
        };
        let to = "127.0.0.1".to_owned();
        let said = b.says(true);
        let o = run(&["send", "--to", &to, f.to_str().unwrap()]);
        assert!(o.status.success(), "{o:?}");
        said.join().unwrap();
        assert_eq!(
            std::fs::metadata(&b.ends().files[0]).unwrap().len(),
            5_000_000
        );
        let said = b.says(true);
        let o = run(&["send", "--to", &to, "--text", "https://exemple.org"]);
        assert!(o.status.success(), "{o:?}");
        assert_eq!(
            said.join().unwrap().text.as_deref(),
            Some("https://exemple.org")
        );
    }
}
