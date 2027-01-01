//! Le pont par QR code : un téléphone échange des fichiers avec ce PC depuis son navigateur, sans application.
//! Il n'existe que le temps du QR à l'écran : la seule adresse du réseau local, un port libre, un jeton dans l'adresse.
//! Lâché, ou cinq minutes sans visite, il ferme tout : aucun port, aucun fil, aucun réveil.
use super::localsend::{Part, list, mime, near, nets};
use super::*;
use crate::qr::Qr;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream, UdpSocket},
    sync::{Condvar, Mutex, MutexGuard},
    time::Duration,
};

const PAGE: &str = include_str!("pont.html");
const IDLE: Duration = Duration::from_secs(300);
/// Le plus long silence d'une connexion ouverte, et d'un lot entre deux fichiers.
const SILENCE: Duration = Duration::from_secs(30);
/// Ce qu'on laisse libre sur le disque, quoi qu'on reçoive.
const MARGIN: u64 = 256 << 20;
/// Un lot, et les connexions ouvertes à la fois.
const LOT: usize = 500;
const VISITS: usize = 8;

#[derive(Clone)]
pub enum State {
    Starting,
    Ready {
        qr: Arc<Qr>,
        /// Un pare-feu garde la porte fermée : ce qui l'ouvrirait.
        shut: Option<String>,
    },
    Expired,
    Failed(String),
}

/// La poignée du pont : la lâcher ferme tout.
pub struct Pont(Arc<Hub>);

struct Hub {
    s: S,
    token: String,
    dir: PathBuf,
    idle: Duration,
    off: AtomicBool,
    /// La demande de mot de passe du pare-feu est à l'écran.
    asking: AtomicBool,
    m: Mutex<Inner>,
    bell: Condvar,
}
struct Inner {
    state: State,
    /// Ce qui se télécharge en ce moment, et tout ce qui a été proposé : un lien garde son numéro.
    offered: Vec<PathBuf>,
    catalog: Vec<PathBuf>,
    at: Option<SocketAddr>,
    /// Une seconde prise sur l'écoute, pour la fermer d'ailleurs.
    door: Option<TcpListener>,
    last: Instant,
    visits: Vec<(u64, TcpStream)>,
    lots: HashMap<String, Lot>,
    /// Un appareil est venu : le chemin est ouvert.
    seen: bool,
}
struct Lot {
    job: u64,
    n: usize,
    files: Vec<PathBuf>,
    flow: Arc<Flow>,
    busy: bool,
    last: Instant,
}

impl Pont {
    /// Ouvre le pont en arrière-plan ; `state` dit où il en est.
    pub fn open(s: &S, files: Vec<PathBuf>) -> Pont {
        let dir = dirs::download_dir().or_else(dirs::home_dir);
        let hub = Hub::new(s, dir.clone().unwrap_or_default(), IDLE, files);
        let h = hub.clone();
        // Les essais de l'interface n'ouvrent aucune porte sur le vrai réseau.
        if !cfg!(test) {
            crate::services::spawn("pont", move || {
                let r = match (dir, lan()) {
                    (None, _) => Err("Dossier Téléchargements introuvable".to_owned()),
                    (_, None) => Err("Connecte ce PC au Wi-Fi de la maison".to_owned()),
                    (Some(d), Some(ip)) => {
                        sweep(&d);
                        let shut = crate::sys::phone::bridge_shut();
                        let fenced = crate::sys::phone::fenced();
                        Hub::serve(&h, ip, fenced, shut)
                    }
                };
                if let Err(e) = r {
                    h.lock().state = State::Failed(e);
                    h.s.wake()
                }
            });
        }
        Pont(hub)
    }
    pub fn state(&self) -> State {
        self.0.lock().state.clone()
    }
    /// Un téléphone est déjà venu.
    pub fn seen(&self) -> bool {
        self.0.lock().seen
    }
    /// Ce que la page propose de télécharger.
    pub fn offer(&self, files: Vec<PathBuf>) {
        self.0.lock().offered = files
    }
    /// Le mot de passe est demandé : le panneau reste, sans quoi il partirait avec le pont.
    pub fn asking(&self) -> bool {
        self.0.asking.load(Relaxed)
    }
    #[cfg(test)]
    pub fn pretend_asking(&self, on: bool) {
        self.0.asking.store(on, Relaxed)
    }
    /// Avec la demande de mot de passe du système.
    pub fn unlock(&self, how: String) {
        let h = self.0.clone();
        if h.asking.swap(true, Relaxed) {
            return;
        }
        crate::services::spawn("pare-feu", move || {
            match crate::sys::phone::unlock_bridge(&how) {
                Ok(()) => {
                    if let State::Ready { shut, .. } = &mut h.lock().state {
                        *shut = None
                    }
                }
                Err(e) => h.s.toast(e),
            }
            h.asking.store(false, Relaxed);
            h.s.wake()
        });
    }
}
impl Drop for Pont {
    fn drop(&mut self) {
        self.0.close()
    }
}

impl Hub {
    fn new(s: &S, dir: PathBuf, idle: Duration, files: Vec<PathBuf>) -> Arc<Hub> {
        Arc::new(Hub {
            s: s.clone(),
            token: secret(16),
            dir,
            idle,
            off: AtomicBool::new(false),
            asking: AtomicBool::new(false),
            bell: Condvar::new(),
            m: Mutex::new(Inner {
                state: State::Starting,
                offered: files,
                catalog: vec![],
                at: None,
                door: None,
                last: Instant::now(),
                visits: vec![],
                lots: HashMap::new(),
                seen: false,
            }),
        })
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Écoute sur `ip` seule, publie l'adresse, puis répond jusqu'à la fermeture.
    fn serve(
        h: &Arc<Hub>,
        ip: Ipv4Addr,
        fenced: Option<(u16, u16)>,
        shut: Option<String>,
    ) -> Result<(), String> {
        let tcp = bind(ip, fenced).map_err(|_| "Aucun port libre sur ce PC".to_owned())?;
        let at = tcp.local_addr().map_err(|e| e.to_string())?;
        let door = tcp.try_clone().map_err(|e| e.to_string())?;
        let url = format!("http://{at}/{}", h.token);
        let qr = crate::qr::encode(&url).ok_or("Adresse trop longue pour un QR code")?;
        {
            let mut m = h.lock();
            if h.off.load(Relaxed) {
                return Ok(());
            }
            (m.at, m.door) = (Some(at), Some(door));
            m.last = Instant::now();
            m.state = State::Ready {
                qr: Arc::new(qr),
                shut,
            };
        }
        h.s.wake();
        let w = h.clone();
        crate::services::spawn("pont-veille", move || w.watch());
        let mut n = 0u64;
        loop {
            let c = tcp.accept();
            if h.off.load(Relaxed) {
                return Ok(());
            }
            let Ok((c, from)) = c else {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            if !near(from.ip(), &nets()) {
                continue;
            }
            n += 1;
            {
                let mut m = h.lock();
                let Ok(twin) = c.try_clone() else { continue };
                if h.off.load(Relaxed) || m.visits.len() >= VISITS {
                    continue;
                }
                m.visits.push((n, twin));
            }
            let (h, id) = (h.clone(), n);
            crate::services::spawn("pont-visite", move || {
                let _ = crate::guard::catch(|| h.visit(c));
                h.lock().visits.retain(|v| v.0 != id);
                h.bell.notify_all();
                h.s.wake()
            });
        }
    }
    /// Dort jusqu'à la prochaine échéance : cinq minutes sans visite, ou un lot abandonné.
    /// Le pont fermé, c'est elle qui range les lots restés en route : la fermeture ne touche pas à l'état commun.
    fn watch(&self) {
        let mut m = self.lock();
        loop {
            let off = self.off.load(Relaxed);
            let lost: Vec<String> = m
                .lots
                .iter()
                .filter(|(_, l)| {
                    off || !l.busy && (l.flow.stopped() || l.last.elapsed() >= SILENCE)
                })
                .map(|(k, _)| k.clone())
                .collect();
            let lost: Vec<Lot> = lost.iter().filter_map(|k| m.lots.remove(k)).collect();
            if !lost.is_empty() {
                drop(m);
                for l in lost {
                    let to = if off || l.flow.stopped() {
                        Stage::Stopped
                    } else {
                        Stage::Failed("L'envoi a été coupé".into())
                    };
                    stage(&self.s, l.job, to)
                }
                self.s.wake();
                m = self.lock();
                continue;
            }
            if off {
                return;
            }
            let quiet = m.visits.is_empty();
            if quiet && m.lots.is_empty() && m.last.elapsed() >= self.idle {
                m.state = State::Expired;
                drop(m);
                self.close();
                self.s.wake();
                return;
            }
            let idle = if quiet {
                self.idle.saturating_sub(m.last.elapsed())
            } else {
                self.idle
            };
            let wait = m
                .lots
                .values()
                .filter(|l| !l.busy)
                .map(|l| SILENCE.saturating_sub(l.last.elapsed()))
                .chain([idle])
                .min()
                .unwrap_or(idle)
                .max(Duration::from_millis(20));
            m = self
                .bell
                .wait_timeout(m, wait)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    /// Arrêt net : plus d'écoute, les connexions coupées, les envois en cours arrêtés.
    fn close(&self) {
        let mut m = self.lock();
        if self.off.swap(true, Relaxed) {
            return;
        }
        for (_, c) in m.visits.drain(..) {
            cut(&c)
        }
        for l in m.lots.values() {
            l.flow.stop.store(true, Relaxed)
        }
        let (door, at) = (m.door.take(), m.at.take());
        drop(m);
        self.bell.notify_all();
        // Rend le port. Linux ferme l'écoute d'un coup, réseau coupé ou non ; Windows demande qu'on la réveille,
        // hors du fil qui ferme : c'est souvent celui de l'interface.
        let Some(door) = door else { return };
        let shut = socket2::SockRef::from(&door).shutdown(Shutdown::Both);
        drop(door);
        if let Some(at) = at
            && (cfg!(windows) || shut.is_err())
        {
            crate::services::spawn("pont-fin", move || {
                let _ = TcpStream::connect_timeout(&at, Duration::from_millis(500));
            });
        }
    }
    fn visit(&self, mut c: TcpStream) -> io::Result<()> {
        c.set_write_timeout(Some(SILENCE))?;
        let req = Request::read(&mut c)?;
        let (path, query) = req
            .target
            .split_once('?')
            .unwrap_or((req.target.as_str(), ""));
        let mut parts = path.split('/').skip(1);
        // Sans le jeton, il n'y a rien ici, et la visite ne compte pas.
        if !parts.next().is_some_and(|t| same(t, &self.token)) {
            return plain(&mut c, 404, "");
        }
        {
            let mut m = self.lock();
            (m.seen, m.last) = (true, Instant::now());
        }
        // Venu d'ailleurs que ce PC : le pare-feu laisse passer.
        if c.peer_addr()
            .is_ok_and(|p| c.local_addr().is_ok_and(|l| p.ip() != l.ip()))
            && let State::Ready { shut, .. } = &mut self.lock().state
        {
            *shut = None
        }
        c.set_read_timeout(Some(SILENCE))?;
        let rest: Vec<&str> = parts.collect();
        let r = match (req.method.as_str(), &rest[..]) {
            ("GET", [] | [""]) => self.page(&mut c, &req.agent),
            ("GET", ["inter.ttf"]) => send(&mut c, "200 OK", "font/ttf", "", crate::fonts::INTER),
            ("GET", ["f", i]) => self.give(&mut c, i, &req.agent, false),
            ("GET", ["v", i]) => self.give(&mut c, i, &req.agent, true),
            ("GET", ["tout.zip"]) => self.bundle(&mut c, &req.agent),
            ("POST", ["envoi"]) => self.take(&mut c, query, &req),
            _ => plain(&mut c, 404, ""),
        };
        self.lock().last = Instant::now();
        r
    }
    /// Ce qui se télécharge maintenant, dossiers dépliés, avec le numéro de chacun.
    fn shelf(&self) -> Vec<(usize, PathBuf, String, u64)> {
        let offered = self.lock().offered.clone();
        let files = list(&offered);
        let mut m = self.lock();
        files
            .into_iter()
            .map(|(p, name, size)| {
                let i = m.catalog.iter().position(|c| *c == p).unwrap_or_else(|| {
                    m.catalog.push(p.clone());
                    m.catalog.len() - 1
                });
                (i, p, name, size)
            })
            .collect()
    }
    fn page(&self, c: &mut TcpStream, agent: &str) -> io::Result<()> {
        let base = format!("/{}", self.token);
        let files = self.shelf();
        let mut out = String::new();
        if !files.is_empty() {
            out.push_str("<section><h2>À récupérer</h2>");
            let one = files.len() == 1;
            let mut seen = 0;
            for (i, p, name, size) in files.iter().take(50) {
                let shows = mime(&p.to_string_lossy()).starts_with("image/") && seen < 6;
                if shows {
                    seen += 1;
                    out.push_str(&format!(
                        "<img src=\"{base}/v/{i}\" alt=\"{}\" loading=\"lazy\">",
                        escape(name)
                    ))
                }
                out.push_str(&format!(
                    "<div class=\"row\"><div class=\"what\"><b>{}</b><small>{}</small></div>\
                     <a class=\"btn{}\" href=\"{base}/f/{i}\" download>Télécharger</a></div>",
                    escape(name),
                    crate::ui::human(*size),
                    if one { " main" } else { "" }
                ))
            }
            if seen > 0 {
                out.push_str(
                    "<p class=\"hint\">Appui long sur une image pour l'ajouter à tes photos.</p>",
                )
            }
            if !one {
                let total: u64 = files.iter().map(|f| f.3).sum();
                out.push_str(&format!(
                    "<a class=\"btn main wide\" href=\"{base}/tout.zip\" download>Tout télécharger ({} fichiers, {})</a>",
                    files.len(),
                    crate::ui::human(total)
                ))
            }
            out.push_str("</section>")
        }
        let device = device(agent);
        let from = match device {
            "iPhone" => "depuis l'iPhone",
            "iPad" => "depuis l'iPad",
            _ => "depuis ce téléphone",
        };
        let html = PAGE
            .replace("{{BASE}}", &base)
            .replace(
                "{{FREE}}",
                &free_space(&self.dir).saturating_sub(MARGIN).to_string(),
            )
            .replace("{{FROM}}", from)
            .replace("{{PC}}", &escape(super::pc_name()))
            // En dernier : un nom de fichier ne doit rien remplacer.
            .replace("{{FILES}}", &out);
        send(c, "200 OK", "text/html; charset=utf-8", "", html.as_bytes())
    }
    /// Un fichier vers le téléphone. `inline` : l'aperçu d'une image, sans rien noter.
    fn give(&self, c: &mut TcpStream, i: &str, agent: &str, inline: bool) -> io::Result<()> {
        let wanted = i.parse::<usize>().ok();
        let Some((_, path, name, size)) = self.shelf().into_iter().find(|f| Some(f.0) == wanted)
        else {
            return plain(c, 404, "Ce fichier n'est plus proposé.");
        };
        let mut f = std::fs::File::open(&path)?;
        let short = name.rsplit('/').next().unwrap_or(&name);
        let kind = mime(short);
        let how = if inline && kind.starts_with("image/") && kind != "image/svg+xml" {
            "inline"
        } else {
            "attachment"
        };
        let disposition = format!(
            "Content-Disposition: {how}; filename*=UTF-8''{}\r\n",
            encode(short)
        );
        head(c, "200 OK", kind, &disposition, Some(size))?;
        if inline {
            return io::copy(&mut f.take(size), c).map(drop);
        }
        let (id, flow) = self.job(true, agent, 1, size, vec![path]);
        let r = pour(&self.s, &mut f, c, size, &flow);
        match &r {
            Ok(()) => stage(&self.s, id, Stage::Done),
            // Annulé sur le téléphone : il le sait, le PC n'a rien à en dire.
            Err(_) => change(&self.s, |x| x.jobs.retain(|j| j.id != id)),
        }
        r
    }
    /// Tout le lot en une archive, écrite à mesure.
    fn bundle(&self, c: &mut TcpStream, agent: &str) -> io::Result<()> {
        let files = self.shelf();
        if files.is_empty() {
            return plain(c, 404, "Ces fichiers ne sont plus proposés.");
        }
        let total = files.iter().map(|f| f.3).sum();
        head(
            c,
            "200 OK",
            "application/zip",
            "Content-Disposition: attachment; filename=\"Lucarne.zip\"\r\n",
            None,
        )?;
        let paths = files.iter().map(|f| f.1.clone()).collect();
        let (id, flow) = self.job(true, agent, files.len(), total, paths);
        let r = (|| -> io::Result<()> {
            let mut z = zip::ZipWriter::new_stream(&mut *c);
            let mut names = std::collections::HashSet::new();
            for (_, path, name, size) in &files {
                let mut unique = name.clone();
                let mut n = 2;
                while !names.insert(unique.clone()) {
                    unique = format!("{n} - {name}");
                    n += 1
                }
                let o = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
                    .large_file(*size >= u32::MAX as u64);
                z.start_file(unique, o).map_err(io::Error::other)?;
                pour(
                    &self.s,
                    &mut std::fs::File::open(path)?,
                    &mut z,
                    *size,
                    &flow,
                )?
            }
            z.finish().map_err(io::Error::other)?;
            Ok(())
        })();
        match &r {
            Ok(()) => stage(&self.s, id, Stage::Done),
            Err(_) => change(&self.s, |x| x.jobs.retain(|j| j.id != id)),
        }
        r
    }
    /// Une ligne dans le panneau, comme pour les autres envois.
    fn job(
        &self,
        out: bool,
        agent: &str,
        count: usize,
        size: u64,
        files: Vec<PathBuf>,
    ) -> (u64, Arc<Flow>) {
        let (id, flow) = (next(), Arc::<Flow>::default());
        begin(
            &self.s,
            Job {
                id,
                out,
                who: device(agent).into(),
                files,
                text: None,
                count,
                size,
                stage: Stage::Going,
                flow: flow.clone(),
            },
        );
        (id, flow)
    }
    /// Un fichier venu du téléphone : à côté d'abord, sous son nom une fois complet, puis dans la main.
    fn take(&self, c: &mut TcpStream, query: &str, req: &Request) -> io::Result<()> {
        let get = |k: &str| {
            query
                .split('&')
                .find_map(|p| p.strip_prefix(k)?.strip_prefix('='))
        };
        let num = |k: &str| get(k).and_then(|v| v.parse::<u64>().ok());
        let (Some(lot), Some(n), Some(total), Some(name), Some(size)) = (
            get("lot").filter(|l| {
                (1..=32).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric())
            }),
            num("n").filter(|n| (1..=LOT as u64).contains(n)),
            num("total"),
            get("nom"),
            req.length,
        ) else {
            return refuse(c, 400, size_of_rest(req));
        };
        let first = !self.lock().lots.contains_key(lot);
        if !fits(size, total, first, free_space(&self.dir)) {
            return refuse(c, 413, size_of_rest(req));
        }
        // Le seul nom du fichier : un téléphone ne choisit aucun dossier.
        let name = decode(name);
        let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
        let to = inside(&self.dir, name);
        let known = {
            let mut m = self.lock();
            m.lots.get_mut(lot).map(|l| {
                let free = !l.busy && !l.flow.stopped();
                l.busy |= free;
                free.then(|| (l.job, l.flow.clone()))
            })
        };
        let (job, flow) = match known {
            Some(Some(x)) => x,
            Some(None) => return refuse(c, 409, size_of_rest(req)),
            None => {
                let (job, flow) = self.job(false, &req.agent, n as usize, total, vec![]);
                let mut m = self.lock();
                if self.off.load(Relaxed) {
                    drop(m);
                    stage(&self.s, job, Stage::Stopped);
                    return Ok(());
                }
                m.lots.insert(
                    lot.to_owned(),
                    Lot {
                        job,
                        n: n as usize,
                        files: vec![],
                        flow: flow.clone(),
                        busy: true,
                        last: Instant::now(),
                    },
                );
                (job, flow)
            }
        };
        if req.expects {
            c.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        match self.save(c, &req.start, &to, size, &flow) {
            Ok(path) => {
                change(&self.s, |x| {
                    if let Some(j) = x.jobs.iter_mut().find(|j| j.id == job) {
                        j.files.push(path.clone())
                    }
                });
                let (hand, done) = {
                    let mut m = self.lock();
                    let Some(l) = m.lots.get_mut(lot) else {
                        return plain(c, 409, "");
                    };
                    l.files.push(path);
                    (l.busy, l.last) = (false, Instant::now());
                    let x = (l.files.clone(), l.files.len() >= l.n);
                    if x.1 {
                        m.lots.remove(lot);
                    }
                    x
                };
                crate::grab::offer(&self.s, hand);
                if done {
                    stage(&self.s, job, Stage::Done)
                }
                self.bell.notify_all();
                plain(c, 200, "ok")
            }
            Err(e) => {
                let stopped = flow.stopped() || self.off.load(Relaxed);
                if self.lock().lots.remove(lot).is_some() {
                    let to = if stopped {
                        Stage::Stopped
                    } else {
                        eprintln!("lucarne : réception de {} : {e}", clean(name, 120));
                        Stage::Failed("L'envoi a été coupé".into())
                    };
                    stage(&self.s, job, to)
                }
                plain(c, if stopped { 409 } else { 500 }, "")
            }
        }
    }
    /// Jamais de fichier partiel : il porte un nom provisoire et caché tant qu'il manque un octet.
    fn save(
        &self,
        c: &mut TcpStream,
        start: &[u8],
        to: &Path,
        size: u64,
        flow: &Arc<Flow>,
    ) -> io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let part = Part(self.dir.join(format!(".lucarne-qr-{}.part", secret(8))));
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part.0)?;
        let mut from = start.chain(&mut *c);
        pour(&self.s, &mut from, &mut f, size, flow)?;
        drop(f);
        settle(&part.0, to)
    }
}

/// Recopie exactement `size` octets, en comptant, et s'arrête si on le demande.
fn pour(
    s: &S,
    from: &mut impl Read,
    to: &mut impl Write,
    size: u64,
    flow: &Flow,
) -> io::Result<()> {
    let (mut b, mut left, mut told) = (vec![0; 64 << 10], size, Instant::now());
    while left > 0 {
        if flow.stopped() {
            return Err(io::Error::other("arrêté"));
        }
        let max = (b.len() as u64).min(left) as usize;
        let k = match from.read(&mut b[..max]) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&b[..k])?;
        left -= k as u64;
        flow.done.fetch_add(k as u64, Relaxed);
        if told.elapsed() > Duration::from_millis(100) {
            told = Instant::now();
            s.wake()
        }
    }
    Ok(())
}

struct Request {
    method: String,
    target: String,
    agent: String,
    length: Option<u64>,
    expects: bool,
    /// Le début du corps, arrivé avec l'en-tête.
    start: Vec<u8>,
}
impl Request {
    fn read(c: &mut TcpStream) -> io::Result<Request> {
        let t = Instant::now();
        let (mut all, mut b) = (Vec::new(), [0; 2048]);
        let end = loop {
            if let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            // Dix secondes pour tout l'en-tête : au compte-gouttes, personne ne garde une place.
            let left = Duration::from_secs(10).saturating_sub(t.elapsed());
            if left.is_zero() || all.len() > 16 << 10 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            c.set_read_timeout(Some(left))?;
            match c.read(&mut b)? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                k => all.extend_from_slice(&b[..k]),
            }
        };
        let head = String::from_utf8_lossy(&all[..end]).into_owned();
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or_default().split(' ');
        let (method, target) = (
            first.next().unwrap_or_default().to_owned(),
            first.next().unwrap_or_default().to_owned(),
        );
        let (mut agent, mut length, mut expects) = (String::new(), None, false);
        for l in lines {
            let Some((k, v)) = l.split_once(':') else {
                continue;
            };
            let v = v.trim();
            match k.to_ascii_lowercase().as_str() {
                "user-agent" => agent = v.into(),
                "content-length" => length = v.parse().ok(),
                "expect" => expects = v.eq_ignore_ascii_case("100-continue"),
                _ => {}
            }
        }
        Ok(Request {
            method,
            target,
            agent,
            length,
            expects,
            start: all.split_off(end + 4),
        })
    }
}
/// Ce qui reste à lire d'un corps qu'on refuse.
fn size_of_rest(r: &Request) -> u64 {
    r.length.unwrap_or(0).saturating_sub(r.start.len() as u64)
}
fn head(
    c: &mut TcpStream,
    status: &str,
    kind: &str,
    extra: &str,
    size: Option<u64>,
) -> io::Result<()> {
    let size = size.map_or(String::new(), |n| format!("Content-Length: {n}\r\n"));
    let h = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{size}{extra}Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; img-src 'self'; font-src 'self'; \
         style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'\r\n\
         Connection: close\r\n\r\n"
    );
    c.write_all(h.as_bytes())
}
fn send(c: &mut TcpStream, status: &str, kind: &str, extra: &str, body: &[u8]) -> io::Result<()> {
    head(c, status, kind, extra, Some(body.len() as u64))?;
    c.write_all(body)
}
fn plain(c: &mut TcpStream, code: u16, body: &str) -> io::Result<()> {
    let status = match code {
        200 => "200 OK",
        400 => "400 Bad Request",
        404 => "404 Not Found",
        409 => "409 Conflict",
        413 => "413 Content Too Large",
        _ => "500 Internal Server Error",
    };
    send(c, status, "text/plain; charset=utf-8", "", body.as_bytes())
}
/// Dit non, puis laisse un peu le téléphone finir de parler : fermé trop vite, il ne lirait pas la réponse.
fn refuse(c: &mut TcpStream, code: u16, rest: u64) -> io::Result<()> {
    plain(c, code, "")?;
    let _ = c.shutdown(Shutdown::Write);
    c.set_read_timeout(Some(Duration::from_secs(2)))?;
    io::copy(&mut c.take(rest.min(32 << 20)), &mut io::sink()).map(drop)
}
/// Coupe une visite. Sous Windows, couper ne réveille pas une lecture déjà en attente (le fichier à moitié reçu
/// resterait) : il faut aussi l'annuler, et après la coupure pour qu'aucune autre ne reparte.
fn cut(c: &TcpStream) {
    let _ = c.shutdown(Shutdown::Both);
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        use windows::Win32::{Foundation::HANDLE, System::IO::CancelIoEx};
        // Rien en attente répond aussi par une erreur : rien à en faire.
        let _ = unsafe { CancelIoEx(HANDLE(c.as_raw_socket() as usize as *mut _), None) };
    }
}
fn secret(n: usize) -> String {
    let mut b = vec![0; n];
    // Sans hasard, pas de jeton : le pont reste alors introuvable.
    if aws_lc_rs::rand::fill(&mut b).is_err() {
        return String::new();
    }
    b.iter().map(|b| format!("{b:02x}")).collect()
}
/// Comparé sans dire, par le temps pris, combien de lettres étaient justes.
fn same(a: &str, b: &str) -> bool {
    !b.is_empty()
        && a.len() == b.len()
        && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}
fn device(agent: &str) -> &'static str {
    if agent.contains("iPhone") {
        "iPhone"
    } else if agent.contains("iPad") {
        "iPad"
    } else if agent.contains("Android") {
        "Android"
    } else {
        "Téléphone"
    }
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('{', "&#123;")
}
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match hex {
            Some(x) => {
                out.push(x);
                i += 3
            }
            None => {
                out.push(b[i]);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// La place libre là où vont les fichiers ; inconnue, le disque dira lui-même qu'il est plein.
fn free_space(dir: &Path) -> u64 {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    sysinfo::Disks::new_with_refreshed_list()
        .iter()
        .flat_map(|d| d.iter())
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map_or(u64::MAX, |d| d.available_space())
}
/// Les restes d'une réception coupée par un arrêt brutal.
fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > Duration::from_secs(3600)));
        let name = e.file_name().to_string_lossy().into_owned();
        if old && name.starts_with(".lucarne-qr-") && name.ends_with(".part") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
/// Y a-t-il la place ? Le lot entier se juge à son premier fichier ; ensuite, ce qui est écrit est déjà compté.
fn fits(size: u64, total: u64, first: bool, free: u64) -> bool {
    size.max(if first { total } else { 0 }) <= free.saturating_sub(MARGIN)
}
/// Une carte réseau de la maison, pas un tunnel ni un réseau de machines virtuelles.
fn real(name: &str) -> bool {
    const VIRTUAL: [&str; 13] = [
        "lo",
        "docker",
        "br-",
        "veth",
        "virbr",
        "tun",
        "tap",
        "wg",
        "tailscale",
        "zt",
        "vmnet",
        "vboxnet",
        "ppp",
    ];
    !VIRTUAL.iter().any(|v| name.starts_with(v))
        && !["vEthernet", "VirtualBox", "VMware", "Loopback"]
            .iter()
            .any(|v| name.contains(v))
}
/// L'adresse de ce PC sur le réseau local : celle par où il sort, sinon la première qui convient.
fn lan() -> Option<Ipv4Addr> {
    // Aucun paquet ne part : on demande seulement au système quel chemin il prendrait.
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|k| {
            k.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
            k.local_addr()
        })
        .ok()
        .and_then(|a| match a.ip() {
            std::net::IpAddr::V4(a) => Some(a),
            _ => None,
        });
    let mut home: Vec<Ipv4Addr> = sysinfo::Networks::new_with_refreshed_list()
        .iter()
        .flat_map(|n| n.iter())
        .filter(|(name, _)| real(&name.to_string_lossy()))
        .flat_map(|(_, d)| d.ip_networks())
        .filter_map(|n| match n.addr {
            std::net::IpAddr::V4(a) if a.is_private() => Some(a),
            _ => None,
        })
        .collect();
    home.sort();
    pick(route, &home)
}
fn pick(route: Option<Ipv4Addr>, home: &[Ipv4Addr]) -> Option<Ipv4Addr> {
    route
        .filter(|r| home.contains(r))
        .or_else(|| home.first().copied())
}
/// Un port libre ; dans la plage autorisable quand un pare-feu veille, pour n'avoir à l'ouvrir qu'une fois.
fn bind(ip: Ipv4Addr, fenced: Option<(u16, u16)>) -> io::Result<TcpListener> {
    let Some((from, to)) = fenced else {
        return TcpListener::bind(SocketAddrV4::new(ip, 0));
    };
    let span = to - from + 1;
    let mut b = [0; 2];
    let _ = aws_lc_rs::rand::fill(&mut b);
    let start = u16::from_le_bytes(b) % span;
    let mut last = io::Error::from(io::ErrorKind::AddrInUse);
    for i in 0..span {
        match TcpListener::bind(SocketAddrV4::new(ip, from + (start + i) % span)) {
            Ok(l) => return Ok(l),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(test)]
#[path = "pont_tests.rs"]
mod tests;
