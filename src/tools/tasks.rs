//! Moniteur : applications et processus, détail de chaque ressource, ce qui ralentit le PC, démarrage.
use super::{
    Tool,
    mesures::{self, *},
    theme,
};
use crate::{
    icons as ic,
    index::fold,
    services::{Images, spawn},
    state::*,
    sys::probe::{self, Startup},
    theme::Theme,
    theme::*,
    ui::*,
};
use egui::{Key as Key2, *};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering::Relaxed},
    time::Instant,
};

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Name,
    Pid,
    Cpu,
    Mem,
    Disk,
    Gpu,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum View {
    Apps,
    Procs,
    Boot,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Key {
    App(Arc<str>),
    Proc(u32, u64),
    /** Les programmes de fond qui ne font rien. */
    Quiet,
}
#[derive(Clone)]
struct Row {
    key: Key,
    depth: u8,
    open: Option<bool>,
    icon: String,
    class: Class,
    name: String,
    note: String,
    pid: u32,
    start: u64,
    sum: Sum,
}
/// « :8080 » ou un chemin : on cherche qui s'en sert plutôt qu'un nom.
type Found = Arc<Mutex<(String, Option<HashSet<u32>>)>>;
/// Un processus et l'heure de son départ : un numéro réutilisé entre-temps ne sera pas visé à sa place.
type Target = (u32, u64);

pub struct Tasks {
    s: S,
    img: Images,
    live: Arc<Mutex<Live>>,
    tap: Arc<Tap>,
    q: String,
    col: Col,
    desc: bool,
    view: View,
    tree: bool,
    long: bool,
    focus: Option<Kind>,
    sel: Option<Key>,
    open: HashSet<Key>,
    rows: Vec<Row>,
    stale: bool,
    seen: u64,
    found: Found,
    held: Option<Option<HashSet<u32>>>, // ce que la liste montrée avait retenu d'un port ou d'un fichier
    over: bool,
    jump: bool,
    msg: Option<(String, Instant)>,
    confirm: Option<(Vec<Target>, String, bool)>,
    asked: Option<(Vec<Target>, String, Instant)>,
    paused: HashSet<u32>,
    boot: Vec<Startup>,
}

fn pct(v: f32) -> String {
    format!("{v:.1} %").replace('.', ",")
}
fn rate(v: f32) -> String {
    format!("{}/s", human(v as u64))
}
fn chosen(k: Kind, s: &Sample) -> &[(Arc<Owner>, f32)] {
    match k {
        Kind::Cpu => &s.top[0],
        Kind::Ram => &s.top[1],
        Kind::Gpu => &s.top[2],
        Kind::Disk => &s.top[3],
        Kind::Net => &[],
    }
}
fn amount(k: Kind, v: f32) -> String {
    match k {
        Kind::Cpu => pct(v),
        Kind::Gpu => pct(v * 100.0),
        Kind::Ram => human(v as u64),
        _ => rate(v),
    }
}
/// Une ou deux courbes par ressource.
fn values(k: Kind, s: &Sample) -> [f32; 2] {
    match k {
        Kind::Cpu => [s.cpu, 0.0],
        Kind::Ram => [s.ram, 0.0],
        Kind::Gpu => [s.gpu, 0.0],
        Kind::Disk => [s.read, s.write],
        Kind::Net => [s.down, s.up],
    }
}
fn headline(k: Kind, s: &Sample) -> String {
    match k {
        Kind::Net => format!("{} reçus, {} envoyés", rate(s.down), rate(s.up)),
        Kind::Disk => format!("{} lus, {} écrits", rate(s.read), rate(s.write)),
        _ => format!("{:.0} %", values(k, s)[0] * 100.0),
    }
}
const KINDS: [(Kind, &str, &str); 5] = [
    (Kind::Cpu, "Processeur", ic::CPU),
    (Kind::Ram, "Mémoire", ic::MEMORY),
    (Kind::Gpu, "Graphique", ic::GRAPHICS_CARD),
    (Kind::Disk, "Disque", ic::HARD_DRIVE),
    (Kind::Net, "Réseau", ic::NETWORK),
];

/// Courbe d'une ressource sur la durée choisie ; renvoie le relevé sous la souris.
fn graph<'a>(
    p: &Painter,
    g: Rect,
    l: &'a Live,
    k: Kind,
    span: f32,
    hover: Option<Pos2>,
    t: &Theme,
) -> Option<&'a Sample> {
    let end = l.hist.back()?.t;
    let age = |s: &Sample| end.duration_since(s.t).as_secs_f32();
    let part: Vec<&Sample> = l.hist.iter().skip_while(|s| age(s) > span).collect();
    let two = matches!(k, Kind::Disk | Kind::Net);
    let mx = if two {
        part.iter()
            .map(|s| {
                let v = values(k, s);
                v[0].max(v[1])
            })
            .fold(if k == Kind::Disk { 1e6 } else { 64e3 }, f32::max)
            * 1.12
    } else {
        1.0
    };
    let at = |s: &Sample, i: usize| {
        pos2(
            g.right() - g.width() * age(s) / span,
            lerp(g.bottom()..=g.top(), (values(k, s)[i] / mx).clamp(0.0, 1.0)),
        )
    };
    curve(
        p,
        &part.iter().map(|s| at(s, 0)).collect::<Vec<_>>(),
        g.bottom(),
        t.fill,
    );
    if two {
        curve(
            p,
            &part.iter().map(|s| at(s, 1)).collect::<Vec<_>>(),
            g.bottom(),
            t.second,
        )
    }
    let m = hover?;
    let s = part.into_iter().min_by(|a, b| {
        (at(a, 0).x - m.x)
            .abs()
            .total_cmp(&(at(b, 0).x - m.x).abs())
    })?;
    let q = at(s, 0);
    if m.x < q.x - 12.0 {
        return None;
    }
    p.vline(q.x, g.y_range(), Stroke::new(1.0, t.dim));
    p.circle_filled(q, 3.5, t.text);
    if two {
        p.circle_filled(at(s, 1), 3.5, t.second);
    }
    Some(s)
}

impl Tasks {
    pub fn new(ctx: &Context, s: &S, arg: &str) -> Tasks {
        let (live, tap) = (
            Arc::new(Mutex::new(Live::default())),
            Arc::new(Tap::default()),
        );
        let (page, focus) = match arg.strip_prefix("demo").map(|a| a.trim_start_matches('-')) {
            Some(a) => (a, KINDS.iter().find(|k| fold(k.1) == a).map(|k| k.0)),
            None => match Page::parse(arg) {
                Some(Page::One(k)) => ("", Some(k)),
                _ => ("", None),
            },
        };
        if arg.starts_with("demo") {
            mesures::demo(&mut live.lock().unwrap_or_else(|e| e.into_inner()))
        } else {
            let (l, tp, c) = (live.clone(), tap.clone(), ctx.clone());
            tap.seen();
            spawn("mesures", move || mesures::run(&l, &tp, &c));
        }
        let q = if arg.starts_with("demo") || Page::parse(arg).is_some() {
            ""
        } else {
            arg
        };
        // Un port ou un fichier désigne des processus précis.
        let view = if page == "processus" || q.starts_with([':', '/']) || Path::new(q).is_absolute()
        {
            View::Procs
        } else {
            View::Apps
        };
        let mut t = Tasks {
            s: s.clone(),
            img: Images::new(ctx),
            live,
            tap,
            q: q.into(),
            col: Col::Cpu,
            desc: true,
            view,
            tree: false,
            long: false,
            focus,
            sel: None,
            open: HashSet::new(),
            rows: vec![],
            stale: true,
            seen: 0,
            found: Default::default(),
            held: None,
            over: false,
            jump: false,
            msg: None,
            confirm: None,
            asked: None,
            paused: HashSet::new(),
            boot: vec![],
        };
        if page == "choix" {
            t.sel = Some(Key::App("app:firefox".into()));
            t.open.insert(Key::App("app:firefox".into()));
        }
        t
    }
    fn say(&mut self, m: impl Into<String>) {
        self.msg = Some((m.into(), Instant::now()))
    }

    // ---------- actions ----------
    /// Le processus qui occupe ce numéro est-il toujours celui qu'on a montré ?
    fn alive(v: &[Target]) -> (Option<sysinfo::System>, Vec<Target>) {
        use sysinfo::*;
        let Ok(mut sy) = System::new() else {
            return (None, vec![]);
        };
        let ids: Vec<Pid> = v.iter().map(|p| Pid::from_u32(p.0)).collect();
        sy.refresh_processes(ProcessesToUpdate::Some(&ids), true);
        let v = v
            .iter()
            .copied()
            .filter(|p| {
                sy.process(Pid::from_u32(p.0))
                    .is_some_and(|q| q.start_time() == p.1 && q.status() != ProcessStatus::Zombie)
            })
            .collect();
        (Some(sy), v)
    }
    fn end(&mut self, l: &Live, v: Vec<Target>, name: String, force: bool) {
        use sysinfo::*;
        let (sy, live) = Self::alive(&v);
        // Windows n'a pas de demande polie pour un processus, seulement pour une fenêtre : on la ferme comme le ferait sa croix,
        // et elle propose d'enregistrer. Sans fenêtre, il ne reste que la force : la personne le décide.
        #[cfg(windows)]
        if !force && !live.is_empty() {
            let ids: Vec<u32> = live.iter().map(|p| p.0).collect();
            if crate::sys::close_windows(&ids) {
                // En pause, il ne pourrait pas répondre.
                for p in ids {
                    probe::pause(p, false);
                    self.paused.remove(&p);
                }
                self.say(format!("« {name} » est prié de quitter"));
                self.asked = Some((live, name, Instant::now()))
            } else {
                self.confirm = Some((live, name, true))
            }
            return;
        }
        // Poliment, on ne s'adresse qu'aux têtes : elles ferment elles-mêmes leurs enfants et enregistrent ce qu'elles doivent.
        let ids: HashSet<u32> = live.iter().map(|p| p.0).collect();
        let head = |p: &&Target| {
            force
                || !l
                    .procs
                    .iter()
                    .any(|x| x.pid == p.0 && x.ppid != x.pid && ids.contains(&x.ppid))
        };
        let ok = live
            .iter()
            .filter(head)
            .filter_map(|p| sy.as_ref()?.process(Pid::from_u32(p.0)))
            .filter(|p| {
                if force {
                    p.kill()
                } else {
                    let r = p.kill_with(Signal::Term).unwrap_or_else(|| p.kill());
                    probe::pause(p.pid().as_u32(), false);
                    r
                }
            })
            .count();
        self.say(if live.is_empty() {
            format!("« {name} » est déjà fermé")
        } else if ok == 0 {
            format!("Refusé : « {name} » appartient au système")
        } else if force {
            format!("« {name} » a été arrêté de force")
        } else {
            format!("« {name} » est prié de quitter")
        });
        self.asked = (ok > 0 && !force).then(|| (live, name, Instant::now()));
    }
    fn freeze(&mut self, row: &Row, v: &[Target]) {
        if probe::vital(&row.name) {
            self.say(format!(
                "« {} » fait tourner le bureau : le mettre en pause figerait l'écran",
                row.name
            ));
            return;
        }
        let on = !self.is_paused(row);
        let (_, live) = Self::alive(v);
        let ok = live.iter().filter(|p| probe::pause(p.0, on)).count();
        for i in live {
            if on {
                self.paused.insert(i.0);
            } else {
                self.paused.remove(&i.0);
            }
        }
        self.say(if ok == 0 {
            "Refusé par le système".into()
        } else if on {
            format!(
                "« {} » est en pause : plus de processeur, la mémoire reste occupée",
                row.name
            )
        } else {
            format!("« {} » a repris", row.name)
        });
    }
    fn is_paused(&self, r: &Row) -> bool {
        r.sum.paused || (cfg!(windows) && self.paused.contains(&r.pid))
    }
    /// Tout ce que vise une ligne : une application entière, ou un seul processus.
    fn targets(&self, l: &Live, r: &Row, hits: Option<&HashSet<u32>>) -> Vec<Target> {
        match &r.key {
            Key::App(k) => l
                .procs
                .iter()
                .filter(|p| p.owner.key == *k && self.keep(p, hits, &fold(self.q.trim())))
                .map(|p| (p.pid, p.start))
                .collect(),
            Key::Proc(p, s) => vec![(*p, *s)],
            Key::Quiet => vec![],
        }
    }

    // ---------- liste ----------
    /// Une recherche de port ou de fichier part en tâche de fond ; None tant qu'elle n'a pas répondu.
    fn special(&self, ctx: &Context) -> Option<Option<HashSet<u32>>> {
        let q = self.q.trim();
        let port = q.strip_prefix(':').and_then(|p| p.parse::<u16>().ok());
        if port.is_none() && !Path::new(q).is_absolute() {
            return None;
        }
        let mut f = self.found.lock().unwrap_or_else(|e| e.into_inner());
        if f.0 != q {
            *f = (q.to_owned(), None);
            let (out, q, c) = (self.found.clone(), q.to_owned(), ctx.clone());
            spawn("qui", move || {
                let r: HashSet<u32> = match port {
                    Some(p) => probe::port_users(p).into_iter().collect(),
                    None => probe::users_of(Path::new(&q))
                        .into_iter()
                        .map(|x| x.0)
                        .collect(),
                };
                let mut f = out.lock().unwrap_or_else(|e| e.into_inner());
                if f.0 == q {
                    f.1 = Some(r)
                }
                c.request_repaint();
            });
        }
        Some(f.1.clone())
    }
    fn keep(&self, p: &Proc, hits: Option<&HashSet<u32>>, q: &str) -> bool {
        match hits {
            Some(h) => h.contains(&p.pid),
            None if q.is_empty() => !kernel(p),
            None => matches(p, q),
        }
    }
    fn order(&self, a: &Row, b: &Row) -> std::cmp::Ordering {
        let (x, y) = (&a.sum, &b.sum);
        let o = match self.col {
            Col::Name => b.name.to_lowercase().cmp(&a.name.to_lowercase()),
            Col::Pid => a.pid.cmp(&b.pid),
            Col::Cpu => x.cpu.total_cmp(&y.cpu),
            Col::Mem => x.mem().cmp(&y.mem()),
            Col::Disk => x.disk.cmp(&y.disk),
            Col::Gpu => x.gpu.total_cmp(&y.gpu),
        }
        .then(x.mem().cmp(&y.mem()))
        .then(b.pid.cmp(&a.pid));
        if self.desc { o.reverse() } else { o }
    }
    fn proc_row(p: &Proc, depth: u8) -> Row {
        let mut sum = Sum::default();
        sum.add(p);
        Row {
            key: Key::Proc(p.pid, p.start),
            depth,
            open: None,
            icon: p.owner.icon.clone(),
            class: p.owner.class,
            name: p.name.to_string(),
            note: p.cmd.to_string(),
            pid: p.pid,
            start: p.start,
            sum,
        }
    }
    fn build(&self, all: &[Proc], hits: Option<&HashSet<u32>>) -> Vec<Row> {
        let q = fold(self.q.trim());
        let list = || all.iter().filter(|p| self.keep(p, hits, &q));
        if self.view == View::Procs {
            if self.tree {
                return self.branches(
                    all,
                    &|p| self.keep(p, hits, &q),
                    q.is_empty() && hits.is_none(),
                );
            }
            let mut v: Vec<Row> = list().map(|p| Self::proc_row(p, 0)).collect();
            v.sort_by(|a, b| self.order(a, b));
            return v;
        }
        let mut kids: HashMap<&str, Vec<&Proc>> = HashMap::new();
        for p in list() {
            kids.entry(&p.owner.key).or_default().push(p)
        }
        let mut v: Vec<Row> = sums(list())
            .into_values()
            .map(|(o, sum)| {
                // La tête : le plus ancien de ses processus.
                let head = kids[&*o.key]
                    .iter()
                    .min_by_key(|p| (p.start, p.pid))
                    .unwrap();
                let key = Key::App(o.key.clone());
                let note = if o.class == Class::App {
                    String::new()
                } else {
                    about(&o.name)
                        .unwrap_or(if o.class == Class::System {
                            "Système"
                        } else {
                            "En arrière-plan"
                        })
                        .to_owned()
                };
                Row {
                    depth: 0,
                    open: (sum.count > 1).then(|| self.open.contains(&key)),
                    key,
                    icon: o.icon.clone(),
                    class: o.class,
                    name: o.name.clone(),
                    note,
                    pid: head.pid,
                    start: head.start,
                    sum,
                }
            })
            .collect();
        v.sort_by(|a, b| self.order(a, b));
        // Des dizaines de rouages qui ne font rien cacheraient l'essentiel : une seule ligne, à déplier.
        let calm = |r: &Row| {
            r.class != Class::App
                && r.sum.cpu < 0.5
                && r.sum.mem() < 150 << 20
                && r.sum.disk < 100_000
                && r.sum.gpu < 0.01
                && !r.sum.paused
        };
        let (quiet, mut v): (Vec<Row>, Vec<Row>) = if q.is_empty() && hits.is_none() {
            v.into_iter().partition(calm)
        } else {
            (vec![], v)
        };
        if quiet.len() > 1 {
            let mut sum = Sum::default();
            for r in &quiet {
                sum.cpu += r.sum.cpu;
                sum.private += r.sum.mem();
                sum.disk += r.sum.disk;
                sum.gpu += r.sum.gpu;
                sum.count += r.sum.count
            }
            let open = self.open.contains(&Key::Quiet);
            v.push(Row {
                key: Key::Quiet,
                depth: 0,
                open: Some(open),
                icon: String::new(),
                class: Class::System,
                name: format!("{} programmes discrets", quiet.len()),
                note: "Système et arrière-plan, presque au repos".into(),
                pid: 0,
                start: 0,
                sum,
            });
            if open {
                v.extend(quiet.into_iter().map(|r| Row { depth: 1, ..r }))
            }
        } else {
            v.extend(quiet)
        }
        // Sous une application dépliée, ses processus.
        let mut out = Vec::with_capacity(v.len());
        for r in v {
            let sub = if r.open == Some(true)
                && let Key::App(k) = &r.key
            {
                kids.remove(&**k)
            } else {
                None
            };
            let d = r.depth + 1;
            out.push(r);
            if let Some(s) = sub {
                let mut s: Vec<Row> = s
                    .into_iter()
                    .map(|p| Row {
                        icon: String::new(),
                        ..Self::proc_row(p, d)
                    })
                    .collect();
                s.sort_by(|a, b| self.order(a, b));
                out.extend(s)
            }
        }
        out
    }
    /// Parents et enfants ; chaque branche est classée d'après ce qu'elle consomme en tout.
    fn branches(&self, all: &[Proc], ok: &dyn Fn(&Proc) -> bool, whole: bool) -> Vec<Row> {
        let by: HashMap<u32, &Proc> = all.iter().map(|p| (p.pid, p)).collect();
        let mut keep: HashSet<u32> = HashSet::new();
        for p in all.iter().filter(|p| ok(p)) {
            let mut i = p.pid;
            while let Some(p) = by.get(&i) {
                if !keep.insert(i) {
                    break;
                }
                i = p.ppid
            }
        }
        let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
        for i in &keep {
            let p = by[i];
            kids.entry(if by.contains_key(&p.ppid) && p.ppid != p.pid {
                p.ppid
            } else {
                0
            })
            .or_default()
            .push(*i)
        }
        fn total(
            i: u32,
            by: &HashMap<u32, &Proc>,
            kids: &HashMap<u32, Vec<u32>>,
            out: &mut HashMap<u32, Row>,
            d: u8,
        ) -> Sum {
            let mut r = Tasks::proc_row(by[&i], 0);
            if d < 60 {
                for k in kids.get(&i).into_iter().flatten() {
                    let c = total(*k, by, kids, out, d + 1);
                    r.sum.cpu += c.cpu;
                    r.sum.private += c.private;
                    r.sum.shared = r.sum.shared.max(c.shared);
                    r.sum.disk += c.disk;
                    r.sum.gpu += c.gpu;
                    r.sum.count += c.count
                }
            }
            let s = r.sum.clone();
            out.insert(i, r);
            s
        }
        let mut tot = HashMap::new();
        for r in kids.get(&0).cloned().unwrap_or_default() {
            total(r, &by, &kids, &mut tot, 0);
        }
        let mut out = vec![];
        let sorted = |v: &[u32]| {
            let mut v: Vec<u32> = v.iter().copied().filter(|i| tot.contains_key(i)).collect();
            v.sort_by(|a, b| self.order(&tot[b], &tot[a]));
            v
        };
        // Pile inversée : le premier de chaque fratrie sort en premier.
        let mut st: Vec<(u32, u8)> = sorted(kids.get(&0).map_or(&[], |v| v))
            .into_iter()
            .map(|i| (i, 0))
            .collect();
        while let Some((i, d)) = st.pop() {
            let sub = kids.get(&i);
            // Ici, on retient ce qui est replié : un arbre s'ouvre en entier.
            let shut = whole && self.open.contains(&tot[&i].key);
            let mut r = if shut {
                tot[&i].clone()
            } else {
                Self::proc_row(by[&i], 0)
            };
            (r.depth, r.open) = (d, sub.map(|_| !shut));
            out.push(r);
            if !shut && let Some(s) = sub {
                st.extend(sorted(s).into_iter().map(|i| (i, d.saturating_add(1))))
            }
        }
        out
    }
    /// Refait la liste. Sous la souris, les lignes gardent leur place : on ne clique pas à côté.
    fn refresh(&mut self, l: &Live, hits: Option<&HashSet<u32>>) {
        let new = self.build(&l.procs, hits);
        let steady = self.over && !self.stale && !(self.view == View::Procs && self.tree);
        if steady {
            let place: HashMap<&Key, usize> = self
                .rows
                .iter()
                .enumerate()
                .map(|(i, r)| (&r.key, i))
                .collect();
            // On déplace des blocs entiers : une application et ses processus.
            let mut blocks: Vec<Vec<Row>> = vec![];
            for r in new {
                if r.depth == 0 || blocks.is_empty() {
                    blocks.push(vec![r])
                } else {
                    blocks.last_mut().unwrap().push(r)
                }
            }
            for b in &mut blocks {
                b[1..].sort_by_key(|r| place.get(&r.key).copied().unwrap_or(usize::MAX))
            }
            blocks.sort_by_key(|b| {
                if b[0].key == Key::Quiet {
                    usize::MAX
                } else {
                    place.get(&b[0].key).copied().unwrap_or(usize::MAX - 1)
                }
            });
            self.rows = blocks.into_iter().flatten().collect();
        } else {
            self.rows = new
        }
        (self.stale, self.seen) = (false, l.seq);
    }
    /// Un clic sur la barre : le détail d'une ressource, ou ce qui ralentit le PC.
    fn show(&mut self, p: Page) {
        self.focus = match p {
            Page::One(k) => Some(k),
            Page::All => None,
        };
        if p == Page::All {
            (self.view, self.stale) = (View::Apps, true);
            self.q.clear()
        }
    }
    fn go(&mut self, key: Arc<str>) {
        (self.view, self.focus, self.sel, self.jump, self.stale) =
            (View::Apps, None, Some(Key::App(key)), true, true);
        self.q.clear();
        self.open.insert(Key::Quiet);
    }

    // ---------- dessin ----------
    fn cards(&mut self, ui: &mut Ui, l: &Live, t: &Theme) {
        let Some(s) = l.hist.back() else {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), Sense::hover());
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Mesure en cours…",
                regular(13.0),
                t.dim,
            );
            return;
        };
        let cs: Vec<(Kind, &str, String, String)> = KINDS
            .iter()
            .filter(|k| k.0 != Kind::Gpu || l.gpu.is_some())
            .map(|&(k, n, _)| {
                let deg = |x: Option<f32>| x.map_or(String::new(), |x| format!("{x:.0} °C"));
                let (big, sub) = match k {
                    Kind::Cpu => (format!("{:.0} %", s.cpu * 100.0), deg(l.temp)),
                    Kind::Ram => (format!("{:.0} %", s.ram * 100.0), human(l.used)),
                    Kind::Gpu => (
                        format!("{:.0} %", s.gpu * 100.0),
                        deg(l.gpu.as_ref().and_then(|g| g.temp)),
                    ),
                    Kind::Disk => (rate(s.read + s.write), String::new()),
                    Kind::Net => (rate(s.down), format!("envoi {}", rate(s.up))),
                };
                (k, n, big, sub)
            })
            .collect();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), Sense::hover());
        let n = cs.len() as f32;
        let cw = (r.width() - 8.0 * (n - 1.0)) / n;
        for (i, (k, name, big, sub)) in cs.into_iter().enumerate() {
            let q = Rect::from_min_size(
                r.min + vec2(i as f32 * (cw + 8.0), 0.0),
                vec2(cw, r.height()),
            );
            let (resp, h) = hot(ui, q, ("carte", i));
            let on = self.focus == Some(k);
            let p = ui.painter().with_clip_rect(q);
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.5 * h));
            if i > 0 {
                vrule(
                    ui.painter(),
                    q.left() - 4.0,
                    Rangef::new(q.top() + 12.0, q.bottom() - 12.0),
                    t,
                )
            }
            gleam(
                &p,
                pos2(q.center().x, q.bottom() - 2.0),
                34.0,
                26.0,
                t,
                fade(ui.ctx(), resp.id.with("on"), on, 0.16),
            );
            // Carte étroite : le signe remplace le nom, que l'infobulle donne.
            let slim = cw < 120.0;
            let pad = if slim { 8.0 } else { 14.0 };
            let a = if slim {
                text(
                    &p,
                    q.min + vec2(pad + 7.0, 19.0),
                    Align2::CENTER_CENTER,
                    KINDS.iter().find(|x| x.0 == k).map_or("", |x| x.2),
                    icon(18.0),
                    t.dim,
                )
            } else {
                text(
                    &p,
                    q.min + vec2(pad, 19.0),
                    Align2::LEFT_CENTER,
                    name,
                    semi(12.0),
                    t.dim,
                )
            };
            text_clip(
                &p,
                q.min + vec2(pad, 43.0),
                Align2::LEFT_CENTER,
                &big,
                if slim { semi(13.0) } else { display(20.0) },
                t.text,
                cw - 2.0 * pad,
            );
            if width(&p, &sub, regular(12.0)) < q.right() - a.right() - 24.0 {
                text_clip(
                    &p,
                    pos2(q.right() - 14.0, q.top() + 19.0),
                    Align2::RIGHT_CENTER,
                    &sub,
                    regular(12.0),
                    t.dim,
                    q.right() - a.right() - 24.0,
                );
            }
            let g = Rect::from_min_max(q.min + vec2(14.0, 64.0), q.max - vec2(14.0, 12.0));
            let at = graph(
                &p,
                g,
                l,
                k,
                if self.long { KEEP } else { 60.0 },
                resp.hover_pos(),
                t,
            );
            if resp.clicked() {
                self.focus = if on { None } else { Some(k) }
            }
            // Survol : ce qui se passait à cet instant, et à cause de qui.
            resp.on_hover_ui_at_pointer(|ui| {
                ui.set_width(230.0);
                if slim {
                    ui.label(RichText::new(name).font(semi(13.0)));
                }
                if let Some(s) = at {
                    self.instant(ui, k, s, t)
                }
                ui.label(
                    RichText::new(if on {
                        "Clic : revenir à la liste"
                    } else {
                        "Clic : tout le détail"
                    })
                    .font(regular(12.0))
                    .color(t.dim),
                );
            });
        }
    }
    fn instant(&self, ui: &mut Ui, k: Kind, s: &Sample, t: &Theme) {
        ui.label(
            RichText::new(format!("{}   {}", s.at.format("%H:%M:%S"), headline(k, s)))
                .font(semi(13.0)),
        );
        for (o, v) in chosen(k, s).iter().take(4) {
            let (r, _) = ui.allocate_exact_size(vec2(230.0, 18.0), Sense::hover());
            let a = text(
                ui.painter(),
                r.right_center(),
                Align2::RIGHT_CENTER,
                amount(k, *v),
                semi(12.0),
                t.dim,
            );
            text_clip(
                ui.painter(),
                r.left_center(),
                Align2::LEFT_CENTER,
                &o.name,
                regular(12.0),
                t.text,
                a.left() - r.left() - 10.0,
            );
        }
    }
    /// Une phrase : ce qui ralentit le PC, ou que tout va bien.
    fn verdict(&mut self, ui: &mut Ui, l: &Live, t: &Theme) {
        let v = verdict(l);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let c = if v.level == 2 { t.warn } else { t.accent };
        if v.level == 2 {
            rr(ui.painter(), r, R_CARD, t.warn.gamma_multiply(0.16))
        } else {
            hrule(ui.painter(), r.x_range(), r.top(), t)
        }
        let g = match (v.level, v.kind) {
            (0, _) | (_, None) => ic::CHECK_CIRCLE,
            (_, Some(k)) => KINDS.iter().find(|x| x.0 == k).map_or(ic::INFO, |x| x.2),
        };
        text(
            ui.painter(),
            pos2(r.left() + 22.0, r.center().y),
            Align2::CENTER_CENTER,
            g,
            icon_fill(18.0),
            c,
        );
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(r.shrink2(vec2(4.0, 4.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        if let Some(a) = v.app {
            if button(&mut u, "", "Montrer", false, t).clicked() {
                self.go(a)
            }
        } else if v.level > 0
            && let Some(k) = v.kind
            && button(&mut u, "", "Détail", false, t).clicked()
        {
            self.focus = Some(k)
        }
        let mut taken = 0.0;
        if v.level == 0 && l.up_time > 0 {
            let q = u.available_rect_before_wrap();
            if q.width() > 480.0 {
                taken = 160.0;
                text(
                    u.painter(),
                    q.right_center() - vec2(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    format!("allumé depuis {}", span(l.up_time)),
                    regular(12.0),
                    t.dim,
                );
            }
        }
        let room = u.available_rect_before_wrap().right() - r.left() - 60.0 - taken;
        text_clip(
            ui.painter(),
            pos2(r.left() + 42.0, r.center().y),
            Align2::LEFT_CENTER,
            &v.text,
            semi(13.0),
            t.text,
            room.max(80.0),
        );
    }

    /// Tout ce qu'on sait d'une ressource : grande courbe, chiffres, et qui s'en sert.
    fn detail(&mut self, ui: &mut Ui, l: &Live, k: Kind, t: &Theme) {
        let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(r.min, vec2(r.width(), 36.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        if button(&mut u, ic::CARET_LEFT, "Retour à la liste", false, t).clicked() {
            self.focus = None
        }
        let name = KINDS.iter().find(|x| x.0 == k).map_or("", |x| x.1);
        let sub = match k {
            Kind::Cpu => l.brand.clone(),
            Kind::Net => l.links.first().map_or(String::new(), |l| l.name.clone()),
            _ => String::new(),
        };
        u.add_space(8.0);
        u.label(RichText::new(name).font(semi(15.0)).color(t.text));
        u.add(Label::new(RichText::new(sub).font(regular(12.0)).color(t.dim)).truncate());
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(r.min, vec2(r.width(), 36.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        self.durations(&mut u, t);

        let Some(now) = l.hist.back() else { return };
        let top = r.top() + 46.0;
        let who = k != Kind::Net;
        let wide = r.width() > 640.0;
        let side = if who && wide { 270.0 } else { 0.0 };
        let right = r.right() - if side > 0.0 { side + 10.0 } else { 0.0 };
        // Grande courbe
        let c = Rect::from_min_max(
            pos2(r.left(), top),
            pos2(right, top + ((r.bottom() - top) * 0.46).clamp(110.0, 240.0)),
        );
        rr(ui.painter(), c, R_CARD, t.surface);
        let g = Rect::from_min_max(c.min + vec2(14.0, 38.0), c.max - vec2(14.0, 14.0));
        for f in [0.0, 0.5, 1.0] {
            ui.painter().hline(
                g.x_range(),
                lerp(g.top()..=g.bottom(), f),
                Stroke::new(1.0, t.line.gamma_multiply(0.6)),
            );
        }
        let resp = ui.interact(c, ui.scope_id().with("grande"), Sense::hover());
        let at = graph(
            ui.painter(),
            g,
            l,
            k,
            if self.long { KEEP } else { 60.0 },
            resp.hover_pos(),
            t,
        );
        let s = at.unwrap_or(now);
        text_clip(
            ui.painter(),
            c.min + vec2(14.0, 20.0),
            Align2::LEFT_CENTER,
            &headline(k, s),
            semi(13.0),
            t.text,
            c.width() - 110.0,
        );
        text(
            ui.painter(),
            pos2(c.right() - 14.0, c.top() + 20.0),
            Align2::RIGHT_CENTER,
            if at.is_some() {
                s.at.format("%H:%M:%S").to_string()
            } else {
                "maintenant".into()
            },
            regular(12.0),
            t.dim,
        );

        // Qui s'en sert, à l'instant montré
        if side > 0.0 {
            let q = Rect::from_min_max(pos2(right + 10.0, top), r.max);
            rr(ui.painter(), q, R_CARD, t.surface);
            text(
                ui.painter(),
                q.min + vec2(14.0, 20.0),
                Align2::LEFT_CENTER,
                "Qui s'en sert",
                semi(12.0),
                t.dim,
            );
            let list = chosen(k, s);
            if list.is_empty() {
                text(
                    ui.painter(),
                    q.min + vec2(14.0, 50.0),
                    Align2::LEFT_CENTER,
                    "Personne en ce moment",
                    regular(13.0),
                    t.dim,
                );
            }
            let mx = list.first().map_or(1.0, |x| x.1.max(1e-6));
            for (i, (o, v)) in list.iter().enumerate() {
                let b = Rect::from_min_size(
                    q.min + vec2(6.0, 36.0 + i as f32 * 46.0),
                    vec2(q.width() - 12.0, 42.0),
                );
                if b.bottom() > q.bottom() {
                    break;
                }
                let (resp, h) = hot(ui, b, ("qui", i));
                let p = ui.painter().clone();
                rr(&p, b, R_CTRL, t.raised.gamma_multiply(h * 0.7));
                self.icon(
                    &p,
                    pos2(b.left() + 20.0, b.top() + 17.0),
                    &o.icon,
                    &o.name,
                    o.class,
                    t,
                );
                let a = text(
                    &p,
                    pos2(b.right() - 8.0, b.top() + 15.0),
                    Align2::RIGHT_CENTER,
                    amount(k, *v),
                    semi(12.0),
                    t.text,
                );
                text_clip(
                    &p,
                    pos2(b.left() + 38.0, b.top() + 15.0),
                    Align2::LEFT_CENTER,
                    &o.name,
                    regular(13.0),
                    t.text,
                    a.left() - b.left() - 46.0,
                );
                let j = Rect::from_min_max(
                    pos2(b.left() + 38.0, b.top() + 29.0),
                    pos2(b.right() - 8.0, b.top() + 33.0),
                );
                rr(&p, j, FULL, t.raised);
                rr(
                    &p,
                    j.with_max_x(j.left() + (j.width() * v / mx).max(4.0)),
                    FULL,
                    t.fill,
                );
                if resp.on_hover_text("Montrer dans la liste").clicked() {
                    self.go(o.key.clone())
                }
            }
        }

        // Chiffres
        let q = Rect::from_min_max(pos2(r.left(), c.bottom() + 10.0), pos2(right, r.bottom()));
        if q.height() < 40.0 {
            return;
        }
        rr(ui.painter(), q, R_CARD, t.surface);
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(q.shrink2(vec2(14.0, 10.0)))
                .id_salt("chiffres"),
        );
        u.set_clip_rect(q.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| self.facts(ui, l, k, t));
    }
    fn facts(&self, ui: &mut Ui, l: &Live, k: Kind, t: &Theme) {
        let w = ui.available_width();
        let pairs = |ui: &mut Ui, v: &[(&str, String)]| {
            let v: Vec<_> = v.iter().filter(|x| !x.1.is_empty()).collect();
            let n = ((w / 150.0) as usize).clamp(1, 4);
            for line in v.chunks(n) {
                let (r, _) = ui.allocate_exact_size(vec2(w, 42.0), Sense::hover());
                for (i, (a, b)) in line.iter().enumerate() {
                    let x = r.left() + i as f32 * w / n as f32;
                    text_clip(
                        ui.painter(),
                        pos2(x, r.top() + 10.0),
                        Align2::LEFT_CENTER,
                        a,
                        regular(12.0),
                        t.dim,
                        w / n as f32 - 10.0,
                    );
                    text_clip(
                        ui.painter(),
                        pos2(x, r.top() + 28.0),
                        Align2::LEFT_CENTER,
                        b,
                        semi(13.0),
                        t.text,
                        w / n as f32 - 10.0,
                    );
                }
            }
        };
        let bar = |ui: &mut Ui, h: f32, parts: &[(f32, Color32)]| {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            rr(ui.painter(), r, h / 2.0, t.raised);
            // De la plus longue à la plus courte : chaque teinte garde ses bouts ronds.
            let mut sum: f32 = parts.iter().map(|p| p.0).sum();
            for (f, c) in parts.iter().rev() {
                rr(
                    ui.painter(),
                    r.with_max_x(r.left() + (r.width() * sum.clamp(0.0, 1.0)).max(h)),
                    h / 2.0,
                    *c,
                );
                sum -= f
            }
        };
        let deg = |x: Option<f32>| x.map_or(String::new(), |x| format!("{x:.0} °C"));
        let wait = |i: usize| {
            l.press.map_or(String::new(), |p| {
                if p[i] < 0.01 {
                    "aucune".into()
                } else {
                    format!("{:.0} % du temps", p[i] * 100.0)
                }
            })
        };
        match k {
            Kind::Cpu => {
                pairs(
                    ui,
                    &[
                        ("Température", deg(l.temp)),
                        (
                            "Fréquence",
                            if l.mhz > 0 {
                                format!("{:.1} GHz", l.mhz as f32 / 1000.0).replace('.', ",")
                            } else {
                                String::new()
                            },
                        ),
                        (
                            "Cœurs",
                            if l.physical > 0 {
                                format!("{}, {} fils", l.physical, l.cores.len())
                            } else {
                                l.cores.len().to_string()
                            },
                        ),
                        ("Attente des programmes", wait(0)),
                        ("Processus", l.procs.len().to_string()),
                        ("Allumé depuis", span(l.up_time)),
                    ],
                );
                ui.label(
                    RichText::new("Chaque fil du processeur")
                        .font(regular(12.0))
                        .color(t.dim),
                );
                let n = l.cores.len().max(1);
                let per = n.min(((w + 4.0) / 24.0) as usize).max(1);
                let per = if n > per {
                    n.div_ceil(n.div_ceil(per))
                } else {
                    per
                };
                for (j, line) in l.cores.chunks(per).enumerate() {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
                    let cw = (w + 4.0) / per as f32;
                    for (i, c) in line.iter().enumerate() {
                        let q = Rect::from_min_size(
                            pos2(r.left() + i as f32 * cw, r.top()),
                            vec2(cw - 4.0, 34.0),
                        );
                        let c =
                            glide(ui.ctx(), Id::unique(("coeur", j, i)), *c, 0.4).clamp(0.0, 1.0);
                        rr(ui.painter(), q, R_CTRL, t.raised);
                        ui.painter()
                            .with_clip_rect(q.with_min_y(q.bottom() - q.height() * c.max(0.05)))
                            .rect_filled(q, R_CTRL, t.fill.gamma_multiply(0.45 + 0.55 * c));
                    }
                }
            }
            Kind::Ram => {
                let cache = l.total.saturating_sub(l.used + l.free);
                let f = |v: u64| v as f32 / l.total.max(1) as f32;
                bar(
                    ui,
                    14.0,
                    &[(f(l.used), t.fill), (f(cache), t.fill.gamma_multiply(0.35))],
                );
                ui.add_space(4.0);
                pairs(
                    ui,
                    &[
                        ("Utilisée", human(l.used)),
                        ("Cache, rendue au besoin", human(cache)),
                        ("Libre", human(l.free)),
                        ("Total", human(l.total)),
                        (
                            if l.zram {
                                "Compressée (zram)"
                            } else {
                                "Échangée sur le disque"
                            },
                            if l.swap.1 > 0 {
                                format!("{} sur {}", human(l.swap.0), human(l.swap.1))
                            } else {
                                "désactivé".into()
                            },
                        ),
                        ("Attente des programmes", wait(1)),
                    ],
                );
                ui.add(Label::new(RichText::new("Une mémoire bien remplie est normale : le système garde en cache ce qui a déjà servi, et le rend dès qu'un programme en a besoin.").font(regular(12.0)).color(t.dim)).wrap());
            }
            Kind::Gpu => {
                if let Some(g) = &l.gpu {
                    if g.total > 0 {
                        bar(ui, 14.0, &[(g.mem as f32 / g.total as f32, t.fill)]);
                        ui.add_space(4.0)
                    }
                    pairs(
                        ui,
                        &[
                            (
                                "Mémoire de la carte",
                                if g.total > 0 {
                                    format!("{} sur {}", human(g.mem), human(g.total))
                                } else if g.mem > 0 {
                                    human(g.mem)
                                } else {
                                    String::new()
                                },
                            ),
                            ("Température", deg(g.temp)),
                        ],
                    );
                }
            }
            Kind::Disk => {
                for v in &l.vols {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
                    let full = v.total - v.used < (v.total / 20).min(10 << 30);
                    let a = text(
                        ui.painter(),
                        r.right_center(),
                        Align2::RIGHT_CENTER,
                        format!("{} libres sur {}", human(v.total - v.used), human(v.total)),
                        regular(12.0),
                        if full { t.warn } else { t.dim },
                    );
                    let b = text_clip(
                        ui.painter(),
                        r.left_center(),
                        Align2::LEFT_CENTER,
                        &v.mount,
                        semi(13.0),
                        t.text,
                        a.left() - r.left() - 12.0,
                    );
                    text_clip(
                        ui.painter(),
                        pos2(b.right() + 10.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &format!("{}   lit {}, écrit {}", v.fs, rate(v.read), rate(v.write)),
                        regular(12.0),
                        t.dim,
                        a.left() - b.right() - 24.0,
                    );
                    bar(
                        ui,
                        8.0,
                        &[(
                            v.used as f32 / v.total.max(1) as f32,
                            if full { t.warn } else { t.fill },
                        )],
                    );
                    ui.add_space(8.0);
                }
                pairs(ui, &[("Attente des programmes", wait(2))]);
            }
            Kind::Net => {
                for n in l.links.iter().filter(|n| n.total.0 + n.total.1 > 0) {
                    ui.label(
                        RichText::new(if n.real {
                            n.name.clone()
                        } else {
                            format!("{} (virtuel)", n.name)
                        })
                        .font(semi(13.0))
                        .color(t.text),
                    );
                    pairs(
                        ui,
                        &[
                            ("Adresse", n.ip.clone()),
                            (
                                "Reçoit, envoie",
                                format!("{}, {}", rate(n.down), rate(n.up)),
                            ),
                            ("Reçu depuis l'allumage", human(n.total.0)),
                            ("Envoyé", human(n.total.1)),
                        ],
                    );
                }
                ui.label(
                    RichText::new("Le système ne dit pas quelle application utilise le réseau.")
                        .font(regular(12.0))
                        .color(t.dim),
                );
            }
        }
    }
    fn durations(&mut self, u: &mut Ui, t: &Theme) {
        if let Some(i) = segments(u, t, &[("1 min", !self.long), ("10 min", self.long)], false) {
            self.long = i == 1
        }
    }

    /// Icône de l'application, ou un signe selon sa nature.
    fn icon(&mut self, p: &Painter, c: Pos2, name: &str, app: &str, class: Class, t: &Theme) {
        let r = Rect::from_center_size(c, Vec2::splat(22.0));
        if matches!(class, Class::App) {
            return crate::shell::app_icon(p, r, &mut self.img, &format!("icon:{name}"), app, t);
        }
        match if name.is_empty() {
            None
        } else {
            self.img.get(&format!("icon:{name}"), 48)
        } {
            Some(i) => {
                p.image(
                    i.id(),
                    r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                text(
                    p,
                    c,
                    Align2::CENTER_CENTER,
                    match class {
                        Class::Back => ic::MOON,
                        _ => ic::GEAR_SIX,
                    },
                    icon(18.0),
                    t.dim,
                );
            }
        }
    }

    fn startup(&mut self, ui: &mut Ui, t: &Theme) {
        let mut flip = None;
        ui.label(
            RichText::new(
                "Ce qui se lance à l'ouverture de session. Couper une ligne ne désinstalle rien.",
            )
            .font(regular(12.0))
            .color(t.dim),
        );
        ui.add_space(4.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if self.boot.is_empty() {
                ui.label(RichText::new("Rien ne se lance tout seul.").color(t.dim));
            }
            for (i, e) in self.boot.iter().enumerate() {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 52.0), Sense::hover());
                rr(ui.painter(), r, R_CARD, t.surface);
                text_clip(
                    ui.painter(),
                    r.min + vec2(16.0, 18.0),
                    Align2::LEFT_CENTER,
                    &e.name,
                    semi(13.0),
                    if e.on { t.text } else { t.dim },
                    r.width() - 100.0,
                );
                text_clip(
                    ui.painter(),
                    r.min + vec2(16.0, 36.0),
                    Align2::LEFT_CENTER,
                    &e.cmd,
                    regular(12.0),
                    t.dim,
                    r.width() - 100.0,
                );
                let mut u = ui.new_child(
                    UiBuilder::new()
                        .max_rect(Rect::from_min_size(
                            pos2(r.right() - 58.0, r.center().y - 12.0),
                            vec2(42.0, 24.0),
                        ))
                        .id_salt(i),
                );
                let mut on = e.on;
                if toggle(&mut u, &mut on, t).changed() {
                    flip = Some((e.clone(), on))
                }
            }
        });
        if let Some((e, on)) = flip {
            if let Err(x) = probe::set_startup(&e, on) {
                self.say(x)
            }
            self.boot = probe::startup();
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, l: &Live, t: &Theme) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(r)
                .layout(Layout::left_to_right(Align::Center)),
        );
        if let Some(i) = segments(
            &mut u,
            t,
            &[
                ("Applications", self.view == View::Apps),
                ("Processus", self.view == View::Procs),
                ("Démarrage", self.view == View::Boot),
            ],
            false,
        ) {
            (self.view, self.sel, self.stale) =
                ([View::Apps, View::Procs, View::Boot][i], None, true);
            self.open.clear();
            if i == 2 {
                self.boot = probe::startup()
            }
        }
        let left = u.min_rect().right() + 10.0;
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(r.with_min_x(left))
                .layout(Layout::right_to_left(Align::Center)),
        );
        if w > 720.0 {
            self.durations(&mut u, t)
        }
        if self.view == View::Procs {
            let held = self.tap.hold.load(Relaxed);
            if button(&mut u, if held { ic::PLAY } else { ic::PAUSE }, "", held, t)
                .on_hover_text(if held {
                    "Reprendre la liste"
                } else {
                    "Figer la liste"
                })
                .clicked()
            {
                self.tap.hold.store(!held, Relaxed)
            }
            if button(&mut u, ic::SORT_ASCENDING, "", self.tree, t)
                .on_hover_text("Qui a lancé qui, en arbre")
                .clicked()
            {
                self.tree ^= true;
                self.open.clear();
                self.stale = true
            }
        }
        if self.view != View::Boot {
            let q = u.available_rect_before_wrap();
            let sr = q
                .with_max_x(q.right() - 4.0)
                .with_min_x(q.left().max(q.right() - 264.0));
            if sr.width() > 70.0 {
                rr(ui.painter(), sr, R_CTRL, t.surface);
                text(
                    ui.painter(),
                    pos2(sr.left() + 18.0, sr.center().y),
                    Align2::CENTER_CENTER,
                    ic::MAGNIFYING_GLASS,
                    icon(14.0),
                    t.dim,
                );
                let f = ui.put(
                    Rect::from_min_max(sr.min + vec2(32.0, 4.0), sr.max - vec2(34.0, 4.0)),
                    TextEdit::singleline(&mut self.q)
                        .id(Id::unique("filtre"))
                        .frame(Frame::NONE)
                        .font(regular(13.0))
                        .align(Align2::LEFT_CENTER)
                        .hint_text(RichText::new("Chercher une application").color(t.dim)),
                );
                if f.changed() {
                    self.stale = true
                }
                f.clone().on_hover_text(
                    "Ou « :8080 » : qui occupe ce port. Ou un chemin : qui utilise ce fichier",
                );
                if !self.q.is_empty()
                    && icon_btn(
                        ui,
                        pos2(sr.right() - 18.0, sr.center().y),
                        12.0,
                        ic::X,
                        t,
                        "vider",
                    )
                    .clicked()
                {
                    self.q.clear();
                    self.stale = true
                }
                if ui.input(|i| i.modifiers.command && i.key_pressed(Key2::F)) {
                    f.request_focus()
                }
            }
        }
        // Une demande restée sans effet : proposer d'aller plus loin, sans le faire tout seul.
        if let Some((v, name, at)) = &self.asked
            && at.elapsed().as_secs_f32() > 4.0
        {
            let left: Vec<Target> = v
                .iter()
                .copied()
                .filter(|p| l.procs.iter().any(|x| (x.pid, x.start) == *p))
                .collect();
            if left.is_empty() {
                self.asked = None
            } else {
                let name = name.clone();
                ui.add_space(4.0);
                let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
                rr(ui.painter(), r, R_CARD, t.warn.gamma_multiply(0.16));
                text_clip(
                    ui.painter(),
                    pos2(r.left() + 16.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &format!(
                        "« {name} » n'a pas encore quitté. Il attend peut-être une réponse de ta part."
                    ),
                    regular(13.0),
                    t.text,
                    w - 240.0,
                );
                let mut u = ui.new_child(
                    UiBuilder::new()
                        .max_rect(r.shrink(4.0))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if button(&mut u, "", "Forcer…", true, t).clicked() {
                    self.confirm = Some((left, name, true));
                    self.asked = None
                } else if button(&mut u, "", "Laisser", false, t).clicked() {
                    self.asked = None
                }
            }
        }
        if let Some((m, at)) = &self.msg
            && at.elapsed().as_secs() < 5
        {
            ui.add_space(4.0);
            ui.label(RichText::new(m).color(t.accent).font(regular(12.0)));
        }
    }

    fn keys(&mut self, ui: &Ui) {
        // Une recherche en cours, même sans résultat : Échap l'efface d'abord.
        if self.confirm.is_none()
            && !self.q.is_empty()
            && self.sel.is_none()
            && self.focus.is_none()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key2::Escape))
        {
            self.q.clear();
            self.stale = true
        }
        if ui.ctx().egui_wants_keyboard_input() || self.confirm.is_some() || self.rows.is_empty() {
            return;
        }
        let hit = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let at = self
            .sel
            .as_ref()
            .and_then(|s| self.rows.iter().position(|r| r.key == *s));
        let step = hit(Key2::ArrowDown) as i32 - hit(Key2::ArrowUp) as i32;
        if step != 0 {
            let i = at.map_or(0, |i| {
                (i as i32 + step).clamp(0, self.rows.len() as i32 - 1) as usize
            });
            (self.sel, self.jump) = (Some(self.rows[i].key.clone()), true);
        }
        if let Some(r) = at.map(|i| self.rows[i].clone())
            && let Some(open) = r.open
            && (hit(Key2::Enter)
                || (open && hit(Key2::ArrowLeft))
                || (!open && hit(Key2::ArrowRight)))
        {
            self.flip(r.key)
        }
        if hit(Key2::Escape) {
            if self.sel.is_some() {
                self.sel = None
            } else if self.focus.is_some() {
                self.focus = None
            } else {
                self.q.clear();
                self.stale = true
            }
        }
    }
    fn flip(&mut self, k: Key) {
        if !self.open.remove(&k) {
            self.open.insert(k);
        }
        self.stale = true
    }

    fn act(&mut self, l: &Live, r: &Row, hits: Option<&HashSet<u32>>, what: &str, ctx: &Context) {
        let v = self.targets(l, r, hits);
        if v.is_empty() {
            return;
        }
        match what {
            "end" => {
                if v.iter().any(|p| {
                    l.procs
                        .iter()
                        .any(|x| x.pid == p.0 && probe::vital(&x.name))
                }) {
                    self.confirm = Some((v, r.name.clone(), false))
                } else {
                    self.end(l, v, r.name.clone(), false)
                }
            }
            "force" => self.confirm = Some((v, r.name.clone(), true)),
            "pause" => self.freeze(r, &v),
            "where" => match probe::exe(r.pid) {
                Some(e) => {
                    if let Err(e) = crate::sys::reveal(&e) {
                        self.say(e)
                    }
                }
                None => self.say("Emplacement protégé par le système"),
            },
            "copy" => {
                if let Some(p) = l
                    .procs
                    .iter()
                    .find(|p| (p.pid, p.start) == (r.pid, r.start))
                {
                    ctx.copy_text(p.cmd.to_string());
                    self.say("Commande copiée")
                }
            }
            "procs" => {
                (self.q, self.view, self.sel, self.stale) =
                    (r.name.clone(), View::Procs, None, true);
                self.open.clear()
            }
            _ => {}
        }
    }

    fn list(&mut self, ui: &mut Ui, l: &Live, t: &Theme) {
        let hits = self.special(ui.ctx());
        // La liste n'est refaite que si quelque chose a changé, pas à chaque mouvement de souris.
        if self.stale || self.seen != l.seq || hits != self.held {
            self.refresh(l, hits.clone().map(|h| h.unwrap_or_default()).as_ref());
            self.held = hits.clone()
        }
        self.keys(ui);
        if self.stale {
            self.refresh(l, hits.clone().map(|h| h.unwrap_or_default()).as_ref())
        }
        let hits_ref = hits.as_ref().map(|h| h.clone().unwrap_or_default());
        let picked = self
            .sel
            .as_ref()
            .and_then(|s| self.rows.iter().find(|r| r.key == *s))
            .filter(|r| r.key != Key::Quiet)
            .cloned();
        let area = ui.available_rect_before_wrap();
        let sheet = if picked.is_some() {
            area.with_max_y(area.bottom() - 62.0)
        } else {
            area
        };
        rr(ui.painter(), sheet, R_CARD, t.surface);
        let area = sheet.shrink2(vec2(6.0, 6.0));
        // Les colonnes de droite s'effacent une à une quand la place manque.
        let all = [
            (
                "Processeur",
                Col::Cpu,
                100.0,
                "Part de tout le processeur : 100 % quand chaque cœur est occupé",
                true,
            ),
            (
                "Mémoire",
                Col::Mem,
                90.0,
                "Mémoire vive ; ce que ses processus partagent n'est compté qu'une fois",
                true,
            ),
            (
                "Graphique",
                Col::Gpu,
                90.0,
                "Part de la carte graphique",
                l.gpu.is_some() && area.width() > 560.0,
            ),
            (
                "Disque",
                Col::Disk,
                96.0,
                "Lu et écrit chaque seconde",
                area.width() > 460.0,
            ),
            (
                "PID",
                Col::Pid,
                70.0,
                "Numéro du processus",
                self.view == View::Procs && area.width() > 700.0,
            ),
        ];
        let mut cols: Vec<(f32, &str, Col, f32, &str)> = vec![];
        let mut x = area.right() - 12.0;
        for (n, c, w, tip, on) in all.into_iter().rev().filter(|c| c.4) {
            let _ = on;
            cols.push((x, n, c, w, tip));
            x -= w
        }
        let name_end = x;
        let arrow = |ui: &Ui, x: f32, y: f32, desc: bool| {
            text(
                ui.painter(),
                pos2(x, y),
                Align2::CENTER_CENTER,
                if desc { ic::CARET_DOWN } else { ic::CARET_UP },
                icon(12.0),
                t.accent,
            );
        };
        let mut sort = None;
        {
            let (resp, h) = hot(
                ui,
                Rect::from_min_size(pos2(area.left() + 6.0, area.top()), vec2(80.0, 24.0)),
                "Nom",
            );
            let a = text(
                ui.painter(),
                pos2(area.left() + 14.0, area.top() + 12.0),
                Align2::LEFT_CENTER,
                "Nom",
                semi(12.0),
                t.dim.lerp_to_gamma(t.text, h),
            );
            if self.col == Col::Name {
                arrow(ui, a.right() + 9.0, a.center().y, self.desc)
            }
            if resp.clicked() {
                sort = Some(Col::Name)
            }
        }
        for &(x, n, c, w, tip) in &cols {
            let (resp, h) = hot(
                ui,
                Rect::from_min_max(
                    pos2(x - w + 4.0, area.top()),
                    pos2(x + 6.0, area.top() + 24.0),
                ),
                n,
            );
            let a = text(
                ui.painter(),
                pos2(x, area.top() + 12.0),
                Align2::RIGHT_CENTER,
                n,
                semi(12.0),
                t.dim
                    .lerp_to_gamma(t.text, h.max((self.col == c) as u8 as f32)),
            );
            if self.col == c {
                arrow(ui, a.left() - 8.0, a.center().y, self.desc)
            }
            if resp.on_hover_text(tip).clicked() {
                sort = Some(c)
            }
        }
        if let Some(c) = sort {
            if self.col == c {
                self.desc ^= true
            } else {
                self.col = c;
                self.desc = true
            }
            self.stale = true
        }

        let view = Rect::from_min_max(area.min + vec2(0.0, 28.0), area.max);
        if self.rows.is_empty() {
            let m = match &hits {
                _ if l.seq == 0 => "",
                Some(None) => "Recherche…",
                Some(Some(_)) if self.q.trim().starts_with(':') => {
                    "Aucun de tes programmes n'écoute sur ce port"
                }
                Some(Some(_)) => "Aucun de tes programmes ne tient ce fichier",
                None => "Rien ne correspond",
            };
            text(
                ui.painter(),
                view.center(),
                Align2::CENTER_CENTER,
                m,
                regular(13.0),
                t.dim,
            );
        }
        self.over = ui.rect_contains_pointer(view);
        const H: f32 = 36.0;
        let mut u = ui.new_child(UiBuilder::new().max_rect(view));
        u.spacing_mut().item_spacing.y = 0.0;
        let mut sa = ScrollArea::vertical()
            .auto_shrink(false)
            .id_salt((self.view == View::Apps, "liste"));
        if std::mem::take(&mut self.jump)
            && let Some(i) = self
                .sel
                .as_ref()
                .and_then(|s| self.rows.iter().position(|r| r.key == *s))
        {
            // Juste assez pour voir la ligne : la liste ne saute pas si elle est déjà là.
            let (y, id) = (i as f32 * H, Id::unique("defilement"));
            let (from, h) = (
                ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0),
                view.height(),
            );
            if y < from {
                sa = sa.vertical_scroll_offset(y)
            } else if y + H > from + h {
                sa = sa.vertical_scroll_offset(y + H - h)
            }
        }
        let rows = std::mem::take(&mut self.rows);
        let mut todo: Option<(Row, &'static str)> = None;
        let total = l.total.max(1) as f32;
        let out = sa.show_rows(&mut u, H, rows.len(), |ui, range| {
            for p in &rows[range] {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover());
                let r = r.shrink2(vec2(0.0, 1.0));
                let resp = ui.interact(r, ui.scope_id().with(&p.key), Sense::click());
                let y = r.center().y;
                let on = self.sel.as_ref() == Some(&p.key);
                rr(
                    ui.painter(),
                    r,
                    R_CTRL,
                    if on {
                        t.fill.gamma_multiply(0.22)
                    } else if resp.hovered() {
                        t.raised.gamma_multiply(0.7)
                    } else {
                        Color32::TRANSPARENT
                    },
                );
                let mut x = r.left() + 6.0 + p.depth.min(12) as f32 * 18.0;
                if let Some(open) = p.open {
                    let (c, h) = hot(
                        ui,
                        Rect::from_center_size(pos2(x + 9.0, y), vec2(24.0, 30.0)),
                        ("pli", &p.key),
                    );
                    text(
                        ui.painter(),
                        pos2(x + 9.0, y),
                        Align2::CENTER_CENTER,
                        if open {
                            ic::CARET_DOWN
                        } else {
                            ic::CARET_RIGHT
                        },
                        icon(12.0),
                        t.dim.lerp_to_gamma(t.text, h),
                    );
                    if c.clicked() {
                        todo = Some((p.clone(), "flip"))
                    }
                }
                x += 20.0;
                let g = ui.painter().clone();
                let child = matches!(p.key, Key::Proc(..)) && self.view == View::Apps;
                if child {
                    x += 14.0
                } else {
                    self.icon(&g, pos2(x + 11.0, y), &p.icon, &p.name, p.class, t);
                    x += 32.0
                }
                let paused = self.is_paused(p);
                if paused {
                    text(
                        &g,
                        pos2(x + 6.0, y),
                        Align2::CENTER_CENTER,
                        ic::PAUSE,
                        icon(12.0),
                        t.warn,
                    );
                    x += 18.0
                }
                let a = text_clip(
                    &g,
                    pos2(x, y),
                    Align2::LEFT_CENTER,
                    &p.name,
                    if child { regular(13.0) } else { semi(13.0) },
                    if paused || child || p.key == Key::Quiet {
                        t.dim
                    } else {
                        t.text
                    },
                    (name_end - x - 10.0).clamp(20.0, 280.0),
                );
                let note = if paused { "en pause" } else { p.note.as_str() };
                let room = name_end - a.right() - 24.0;
                if room > 40.0 && !note.is_empty() {
                    text_clip(
                        &g,
                        pos2(a.right() + 10.0, y),
                        Align2::LEFT_CENTER,
                        note,
                        regular(12.0),
                        t.dim,
                        room,
                    );
                }
                for &(x, _, c, w, _) in &cols {
                    // Un fond d'autant plus marqué que la part est grande : le coupable saute aux yeux.
                    let (s, share, live) = match c {
                        Col::Cpu => (pct(p.sum.cpu), p.sum.cpu / 50.0, p.sum.cpu >= 0.05),
                        Col::Mem => (human(p.sum.mem()), p.sum.mem() as f32 / total * 2.0, true),
                        Col::Disk => (
                            if p.sum.disk > 0 {
                                rate(p.sum.disk as f32)
                            } else {
                                "–".into()
                            },
                            p.sum.disk as f32 / 1e8,
                            p.sum.disk > 0,
                        ),
                        Col::Gpu => (
                            if p.sum.gpu >= 0.001 {
                                pct(p.sum.gpu * 100.0)
                            } else {
                                "–".into()
                            },
                            p.sum.gpu,
                            p.sum.gpu >= 0.001,
                        ),
                        _ => (p.pid.to_string(), 0.0, false),
                    };
                    if share > 0.04 && p.key != Key::Quiet {
                        rr(
                            &g,
                            Rect::from_min_max(
                                pos2(x - w + 10.0, r.top() + 4.0),
                                pos2(x + 6.0, r.bottom() - 4.0),
                            ),
                            R_CTRL,
                            t.fill.gamma_multiply(0.06 + 0.34 * share.min(1.0)),
                        )
                    }
                    text(
                        &g,
                        pos2(x, y),
                        Align2::RIGHT_CENTER,
                        s,
                        if c == self.col {
                            semi(12.0)
                        } else {
                            regular(12.0)
                        },
                        if live { t.text } else { t.dim },
                    );
                }
                if resp.clicked() {
                    if p.key == Key::Quiet {
                        todo = Some((p.clone(), "flip"))
                    } else {
                        self.sel = if on { None } else { Some(p.key.clone()) }
                    }
                }
                if resp.double_clicked() && p.open.is_some() && p.key != Key::Quiet {
                    todo = Some((p.clone(), "flip"))
                }
                if p.key == Key::Quiet {
                    continue;
                }
                if resp.secondary_clicked() {
                    self.sel = Some(p.key.clone())
                }
                resp.context_menu(|ui| {
                    ui.set_min_width(210.0);
                    let mut it = |ui: &mut Ui, g: &str, s: &str, id: &'static str| {
                        if ui
                            .add(Button::new(format!("{g}   {s}")).frame(false))
                            .clicked()
                        {
                            todo = Some((p.clone(), id));
                            ui.close()
                        }
                    };
                    it(ui, ic::X_CIRCLE, "Terminer", "end");
                    it(ui, ic::LIGHTNING, "Forcer à quitter…", "force");
                    if paused {
                        it(ui, ic::PLAY, "Reprendre", "pause")
                    } else {
                        it(ui, ic::PAUSE, "Mettre en pause", "pause")
                    }
                    ui.separator();
                    it(ui, ic::FOLDER_OPEN, "Ouvrir son emplacement", "where");
                    it(ui, ic::COPY, "Copier la commande", "copy");
                    if matches!(p.key, Key::App(_)) {
                        it(ui, ic::LIST, "Voir ses processus", "procs")
                    }
                });
            }
        });
        self.rows = rows;
        ui.data_mut(|d| d.insert_temp(Id::unique("defilement"), out.state.unclamped_offset().y));

        // Actions sur la ligne choisie
        if let Some(p) = &picked {
            let r = Rect::from_min_max(
                pos2(sheet.left(), sheet.bottom() + 8.0),
                pos2(sheet.right(), sheet.bottom() + 62.0),
            );
            rr(ui.painter(), r, R_CARD, t.surface);
            let mut u = ui.new_child(
                UiBuilder::new()
                    .max_rect(r.shrink2(vec2(10.0, 8.0)))
                    .layout(Layout::right_to_left(Align::Center)),
            );
            let words = r.width() > 760.0;
            let paused = self.is_paused(p);
            let tip = |r: Response, s: &str| if words { r } else { r.on_hover_text(s) };
            let label = |s: &'static str| if words { s } else { "" };
            let del = ui.input(|i| i.key_pressed(Key2::Delete))
                && !ui.ctx().egui_wants_keyboard_input()
                && self.confirm.is_none();
            if button(&mut u, ic::X_CIRCLE, "Terminer", true, t).clicked() || del {
                todo = Some((p.clone(), "end"))
            }
            let pause = if paused {
                "Reprendre"
            } else {
                "Mettre en pause"
            };
            if tip(
                button(
                    &mut u,
                    if paused { ic::PLAY } else { ic::PAUSE },
                    label(pause),
                    false,
                    t,
                ),
                pause,
            )
            .clicked()
            {
                todo = Some((p.clone(), "pause"))
            }
            if tip(
                button(&mut u, ic::FOLDER_OPEN, label("Emplacement"), false, t),
                "Emplacement",
            )
            .clicked()
            {
                todo = Some((p.clone(), "where"))
            }
            let room = u.available_rect_before_wrap().right() - r.left() - 70.0;
            self.icon(
                ui.painter(),
                pos2(r.left() + 26.0, r.center().y),
                &p.icon,
                &p.name,
                p.class,
                t,
            );
            text_clip(
                ui.painter(),
                pos2(r.left() + 48.0, r.top() + 18.0),
                Align2::LEFT_CENTER,
                &p.name,
                semi(13.0),
                t.text,
                room,
            );
            let age = (chrono::Local::now().timestamp().max(0) as u64).saturating_sub(p.start);
            let what = if let Key::App(_) = p.key
                && p.sum.count > 1
            {
                format!("{} processus, ", p.sum.count)
            } else {
                format!("PID {}, ", p.pid)
            };
            text_clip(
                ui.painter(),
                pos2(r.left() + 48.0, r.top() + 36.0),
                Align2::LEFT_CENTER,
                &format!(
                    "{what}lancé il y a {}{}",
                    span(age),
                    about(&p.name).map_or(String::new(), |a| format!(". {a}"))
                ),
                regular(12.0),
                t.dim,
                room,
            );
        }
        if let Some((r, a)) = todo {
            if a == "flip" {
                self.flip(r.key)
            } else {
                self.act(l, &r, hits_ref.as_ref(), a, ui.ctx())
            }
        }
    }
}

impl Tool for Tasks {
    fn close(&mut self) {
        self.tap.end()
    }
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        self.tap.seen();
        let page = self
            .tap
            .page
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(p) = page {
            self.show(p)
        }
        self.tap.freq.store(self.focus == Some(Kind::Cpu), Relaxed);
        self.img.poll(ui.ctx());
        let live = self.live.clone();
        let l = live.lock().unwrap_or_else(|e| e.into_inner());
        CentralPanel::default().frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(16))).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            self.cards(ui, &l, &t);
            if let Some(k) = self.focus {
                if ui.input(|i| i.key_pressed(Key2::Escape)) { self.focus = None }
                self.detail(ui, &l, k, &t)
            } else {
                self.verdict(ui, &l, &t);
                self.toolbar(ui, &l, &t);
                if self.view == View::Boot { self.startup(ui, &t) } else { self.list(ui, &l, &t) }
            }
            if let Some((v, n, force)) = self.confirm.clone() {
                let vital = probe::vital(&n) || v.iter().any(|p| l.procs.iter().any(|x| x.pid == p.0 && probe::vital(&x.name)));
                let m = Modal::new(Id::unique("forcer")).show(ui, |ui| {
                    ui.set_width(340.0);
                    ui.label(RichText::new(format!("{} « {n} » ?", if force { "Forcer à quitter" } else { "Terminer" })).font(semi(15.0)));
                    if vital { ui.label(RichText::new("Ce programme fait tourner le bureau. L'arrêter peut fermer la session et tout ce qui est ouvert.").color(t.warn)); }
                    ui.label(RichText::new(format!("{} processus concerné(s). Ce qui n'est pas enregistré sera perdu.", v.len())).color(t.dim));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| (button(ui, "", if force { "Forcer à quitter" } else { "Terminer" }, true, &t).clicked(), button(ui, "", "Annuler", false, &t).clicked())).inner
                });
                if m.inner.0 || m.inner.1 || m.should_close() { self.confirm = None }
                // Après : elle peut avoir à redemander.
                if m.inner.0 { self.end(&l, v, n, force) }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tasks(view: View) -> Tasks {
        let mut t = Tasks::new(&Context::default(), &Shared::demo(), "");
        t.close();
        t.view = view;
        t
    }
    fn p(pid: u32, ppid: u32, name: &str, cpu: f32) -> Proc {
        Proc {
            pid,
            ppid,
            name: name.into(),
            cpu,
            owner: Arc::new(Owner {
                key: format!("app:{name}").into(),
                name: name.into(),
                class: Class::App,
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    #[test]
    fn arbre_et_repli() {
        let mut t = tasks(View::Procs);
        t.tree = true;
        let all = [
            p(1, 0, "init", 0.0),
            p(12, 1, "calme", 5.0),
            p(3, 1, "parent", 0.0),
            p(4, 3, "gourmand", 50.0),
            p(5, 5, "boucle", 1.0),
        ];
        let show = |t: &Tasks| {
            t.build(&all, None)
                .iter()
                .map(|p| (p.pid, p.depth, p.sum.cpu as u32))
                .collect::<Vec<_>>()
        };
        // La branche la plus chargée passe devant, même si son sommet ne fait rien.
        assert_eq!(
            show(&t),
            [(1, 0, 0), (3, 1, 0), (4, 2, 50), (12, 1, 5), (5, 0, 1)]
        );
        t.open.insert(Key::Proc(3, 0));
        assert_eq!(show(&t), [(1, 0, 0), (3, 1, 50), (12, 1, 5), (5, 0, 1)]);
        t.q = "gourm".into();
        assert_eq!(show(&t).iter().map(|x| x.0).collect::<Vec<_>>(), [1, 3, 4]);
    }
    #[test]
    fn applications_et_ports() {
        let mut t = tasks(View::Apps);
        let all = [p(1, 0, "a", 1.0), p(12, 0, "a", 2.0), p(3, 0, "b", 1.0)];
        assert_eq!(
            t.build(&all, None)
                .iter()
                .map(|p| (p.sum.count, p.sum.cpu as u32))
                .collect::<Vec<_>>(),
            [(2, 3), (1, 1)]
        );
        assert_eq!(t.build(&all, Some(&[3].into())).len(), 1);
        assert!(t.build(&all, Some(&HashSet::new())).is_empty());
        t.open.insert(Key::App("app:a".into()));
        assert_eq!(
            t.build(&all, None)
                .iter()
                .map(|p| p.pid)
                .collect::<Vec<_>>(),
            [1, 12, 1, 3]
        );
    }
    /// Les rouages au repos tiennent sur une ligne, mais une recherche les retrouve et un gourmand en sort.
    #[test]
    fn discrets_replies() {
        let mut t = tasks(View::Apps);
        let mut l = Live::default();
        demo(&mut l);
        let names = |t: &Tasks, l: &Live| {
            t.build(&l.procs, None)
                .into_iter()
                .map(|r| r.name)
                .collect::<Vec<_>>()
        };
        let v = names(&t, &l);
        assert_eq!(v[0], "Hollow Knight");
        assert!(
            v.last().unwrap().ends_with("programmes discrets")
                && !v.iter().any(|n| n == "sddm")
                && v.iter().any(|n| n == "Dolphin"),
            "{v:?}"
        );
        l.procs.iter_mut().find(|p| &*p.name == "sddm").unwrap().cpu = 9.0;
        assert_eq!(names(&t, &l)[1], "sddm");
        t.q = "ssh".into();
        assert_eq!(names(&t, &l), ["ssh-agent"]);
    }
    /// Sous la souris, une ligne ne change pas de place, même si les chiffres bougent.
    #[test]
    fn liste_stable_sous_la_souris() {
        let mut t = tasks(View::Apps);
        let mut l = Live {
            procs: vec![p(1, 0, "a", 9.0), p(7, 0, "b", 5.0)],
            seq: 1,
            ..Default::default()
        };
        t.refresh(&l, None);
        l.procs = vec![p(1, 0, "a", 1.0), p(7, 0, "b", 5.0), p(3, 0, "c", 50.0)];
        t.over = true;
        t.refresh(&l, None);
        assert_eq!(t.rows.iter().map(|r| r.pid).collect::<Vec<_>>(), [1, 7, 3]);
        t.over = false;
        t.refresh(&l, None);
        assert_eq!(t.rows.iter().map(|r| r.pid).collect::<Vec<_>>(), [3, 7, 1]);
    }
    /// Terminer s'adresse à la tête d'un groupe, ses enfants suivent ; un numéro réutilisé n'est jamais visé.
    #[cfg(target_os = "linux")]
    #[test]
    fn terminer_la_tete() {
        // Des processus créés pour l'occasion, jamais de vrais.
        let mut c = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let mut sy = sysinfo::System::new().unwrap();
        sy.refresh_processes(
            sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(c.id())]),
            true,
        );
        let start = sy
            .process(sysinfo::Pid::from_u32(c.id()))
            .unwrap()
            .start_time();
        let mut t = tasks(View::Apps);
        t.end(
            &Live::default(),
            vec![(c.id(), start + 7)],
            "x".into(),
            true,
        );
        assert!(
            c.try_wait().unwrap().is_none() && t.msg.as_ref().unwrap().0.contains("déjà fermé")
        );
        t.end(&Live::default(), vec![(c.id(), start)], "x".into(), false);
        assert!(!c.wait().unwrap().success() && t.asked.is_some());
    }
    /// Aucune page ne plante, du plus petit format au plus grand, avec ou sans mesures.
    #[test]
    fn toutes_les_pages() {
        for size in [vec2(360.0, 420.0), vec2(980.0, 700.0)] {
            for arg in [
                "demo",
                "demo-choix",
                "demo-processus",
                "demo-processeur",
                "demo-memoire",
                "demo-graphique",
                "demo-disque",
                "demo-reseau",
            ] {
                let ctx = Context::default();
                crate::fonts::wear_now(&ctx, Default::default());
                let mut t = Tasks::new(&ctx, &Shared::demo(), arg);
                assert!(arg.len() < 16 || t.focus.is_some() || t.view == View::Procs);
                for i in 0..4 {
                    if i == 3 {
                        *t.live.lock().unwrap_or_else(|e| e.into_inner()) = Live::default();
                        t.stale = true
                    }
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        events: vec![egui::Event::PointerMoved(pos2(
                            200.0,
                            80.0 + i as f32 * 150.0,
                        ))],
                        ..Default::default()
                    };
                    let mut o = ctx.run_ui(raw, |ui| t.ui(ui));
                    o.textures_delta.clear();
                }
            }
        }
    }
}
