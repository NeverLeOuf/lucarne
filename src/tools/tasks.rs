//! Moniteur : processus, dix minutes d'historique, coupables des pics, démarrage.
use super::{Tool, theme};
use crate::{icons as ic, index::fold, services::{spawn, tool}, state::*, sys::probe::{self, GpuUse, Startup}, theme::*, theme::Theme, ui::*};
use egui::*;
use std::{collections::{HashMap, HashSet, VecDeque}, path::Path, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};

const KEEP: usize = 600; // dix minutes, une mesure par seconde

#[derive(Clone, Default)]
struct Proc { pid: u32, ppid: u32, name: String, cmd: String, cpu: f32, mem: u64, disk: u64, gpu: f32, paused: bool, count: u32, depth: u8, kids: bool }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind { Cpu, Ram, Gpu, Disk, Net }
/// Une seconde de mesures, avec les programmes les plus gourmands à cet instant.
struct Sample { at: chrono::DateTime<chrono::Local>, cpu: f32, ram: f32, gpu: f32, disk: f32, down: f32, up: f32, top: [Vec<(String, f32)>; 4] }
#[derive(Default)]
struct Live { seq: u64, procs: Vec<Proc>, hist: VecDeque<Sample>, cores: Vec<f32>, used: u64, total: u64, swap: u64, up_time: u64, brand: String, temp: Option<f32>, gpu: Option<GpuUse> }
#[derive(Clone, Copy, PartialEq)]
enum Col { Name, Pid, Cpu, Mem, Disk, Gpu }
#[derive(Clone, Copy, PartialEq)]
enum View { Groups, Tree, All }
/// « :8080 » ou un chemin : on cherche qui s'en sert plutôt qu'un nom.
type Found = Arc<Mutex<(String, Option<HashSet<u32>>)>>;

pub struct Tasks {
    s: S, live: Arc<Mutex<Live>>, stop: Arc<AtomicBool>, hold: Arc<AtomicBool>, q: String, col: Col, desc: bool, view: View, long: bool,
    sel: Option<u32>, closed: HashSet<u32>, rows: Vec<Proc>, stale: bool, seen: u64, found: Found,
    msg: Option<(String, Instant)>, confirm: Option<(Vec<u32>, String, bool)>, paused: HashSet<u32>, boot: Option<Vec<Startup>>,
}

fn top(m: &HashMap<&str, [f32; 4]>, k: usize) -> Vec<(String, f32)> {
    let mut v: Vec<(&str, f32)> = m.iter().map(|(n, x)| (*n, x[k])).filter(|x| x.1 > 0.0).collect();
    let n = v.len().min(4);
    if n == 0 { return vec![] }
    if v.len() > 4 { v.select_nth_unstable_by(4, |a, b| b.1.total_cmp(&a.1)); }
    v.truncate(4);
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.into_iter().map(|(n, x)| (n.to_owned(), x)).collect()
}

fn measure(l: &Mutex<Live>, st: &AtomicBool, hold: &AtomicBool, c: &Context) {
    use sysinfo::*;
    let (Ok(mut sy), Ok(mut nets)) = (System::new(), Networks::new_with_refreshed_list()) else { return };
    let mut disks = Disks::new_with_refreshed_list().ok();
    let mut comps = Components::new_with_refreshed_list().ok();
    let mut gpu = probe::Gpu::default();
    let mut last = Instant::now();
    let mut n = 0u32;
    while !st.load(Relaxed) {
        sy.refresh_cpu_usage();
        sy.refresh_memory();
        nets.refresh(true);
        sy.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory().with_disk_usage().with_cmd(UpdateKind::OnlyIfNotSet).without_tasks());
        if let Some(d) = &mut disks { d.refresh_specifics(false, DiskRefreshKind::nothing().with_io_usage()) }
        if n % 3 == 0 && let Some(c) = &mut comps { c.refresh(false) }
        let g = gpu.read();
        let dt = last.elapsed().as_secs_f32().max(0.2);
        last = Instant::now();
        let cpus = sy.cpus().len().max(1) as f32;
        let first = n == 0;
        let procs: Vec<Proc> = sy.processes().values().map(|p| {
            let (d, pid) = (p.disk_usage(), p.pid().as_u32());
            Proc { pid, ppid: p.parent().map_or(0, |p| p.as_u32()), name: p.name().to_string_lossy().into_owned(), cmd: p.cmd().iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>().join(" "), cpu: p.cpu_usage() / cpus, mem: p.memory(), disk: if first { 0 } else { ((d.read_bytes + d.written_bytes) as f32 / dt) as u64 }, gpu: g.as_ref().and_then(|g| g.per.get(&pid)).copied().unwrap_or(0.0), paused: p.status() == ProcessStatus::Stop, count: 1, ..Default::default() }
        }).collect();
        let (rx, tx) = nets.iter().filter(|(k, _)| !k.to_string_lossy().starts_with("lo")).fold((0, 0), |a, (_, d)| (a.0 + d.received(), a.1 + d.transmitted()));
        // Un volume monté plusieurs fois ne compte qu'une fois.
        let mut seen = HashSet::new();
        let io: u64 = disks.iter().flat_map(|d| d.iter()).filter(|d| cfg!(windows) || seen.insert(d.name().to_owned())).map(|d| { let u = d.usage(); u.read_bytes + u.written_bytes }).sum();
        let mut by: HashMap<&str, [f32; 4]> = HashMap::new();
        for p in &procs { let e = by.entry(&p.name).or_default(); e[0] += p.cpu; e[1] += p.mem as f32; e[2] += p.gpu; e[3] += p.disk as f32 }
        let s = Sample { at: chrono::Local::now(), cpu: sy.global_cpu_usage() / 100.0, ram: sy.used_memory() as f32 / sy.total_memory().max(1) as f32, gpu: g.as_ref().map_or(0.0, |g| g.busy), disk: if first { 0.0 } else { io as f32 / dt }, down: if first { 0.0 } else { rx as f32 / dt }, up: if first { 0.0 } else { tx as f32 / dt }, top: [0, 1, 2, 3].map(|k| top(&by, k)) };
        drop(by);
        {
            let mut g2 = l.lock().unwrap();
            // La toute première lecture ne connaît pas encore les pourcentages.
            if !first { g2.hist.push_back(s); if g2.hist.len() > KEEP { g2.hist.pop_front(); } }
            if !hold.load(Relaxed) { g2.procs = procs; g2.seq += 1 }
            g2.cores = sy.cpus().iter().map(|c| c.usage() / 100.0).collect();
            (g2.used, g2.total, g2.swap, g2.gpu) = (sy.used_memory(), sy.total_memory(), sy.used_swap(), g);
            g2.up_time = System::uptime().unwrap_or(0);
            g2.temp = comps.as_ref().and_then(|c| c.iter().find(|c| { let l = c.label().to_lowercase(); ["tctl", "package", "tdie", "cpu"].iter().any(|k| l.contains(k)) }).and_then(|c| c.temperature())).filter(|t| t.is_finite() && *t > 0.0);
            if g2.brand.is_empty() { g2.brand = sy.cpus().first().map(|c| c.brand().trim().to_owned()).unwrap_or_default() }
        }
        c.request_repaint();
        std::thread::sleep(Duration::from_millis(if first { 250 } else { 1000 }));
        n = n.wrapping_add(1);
    }
}

impl Tasks {
    pub fn new(ctx: &Context, s: &S, arg: &str) -> Tasks {
        let (live, stop, hold) = (Arc::new(Mutex::new(Live::default())), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (l, st, h, c) = (live.clone(), stop.clone(), hold.clone(), ctx.clone());
        spawn("mesures", move || measure(&l, &st, &h, &c));
        Tasks { s: s.clone(), live, stop, hold, q: arg.into(), col: Col::Cpu, desc: true, view: View::Groups, long: false, sel: None, closed: HashSet::new(), rows: vec![], stale: true, seen: 0, found: Default::default(), msg: None, confirm: None, paused: HashSet::new(), boot: None }
    }
    fn say(&mut self, m: impl Into<String>) { self.msg = Some((m.into(), Instant::now())) }
    fn end(&mut self, pids: Vec<u32>, force: bool) {
        use sysinfo::*;
        let Ok(mut sy) = System::new() else { return };
        let ids: Vec<Pid> = pids.into_iter().map(Pid::from_u32).collect();
        sy.refresh_processes(ProcessesToUpdate::Some(&ids), true);
        let ok = ids.iter().filter_map(|p| sy.process(*p)).filter(|p| if force { p.kill() } else { let r = p.kill_with(Signal::Term).unwrap_or_else(|| p.kill()); probe::pause(p.pid().as_u32(), false); r }).count();
        self.say(if ok > 0 { format!("{ok} processus {}", if force { "forcé(s) à quitter" } else { "prié(s) de quitter" }) } else { "Refusé : processus protégé ou déjà terminé".into() });
    }
    fn freeze(&mut self, p: &Proc, pids: Vec<u32>) {
        if probe::vital(&p.name) { self.say(format!("« {} » fait tourner le bureau : le mettre en pause figerait l'écran", p.name)); return }
        let on = !self.is_paused(p);
        let ok = pids.iter().filter(|p| probe::pause(**p, on)).count();
        for i in pids { if on { self.paused.insert(i); } else { self.paused.remove(&i); } }
        self.say(if ok == 0 { "Refusé par le système".into() } else if on { format!("« {} » est en pause : plus de processeur, la mémoire reste occupée", p.name) } else { format!("« {} » a repris", p.name) });
    }
    fn is_paused(&self, p: &Proc) -> bool { p.paused || (cfg!(windows) && self.paused.contains(&p.pid)) }

    /// Une recherche de port ou de fichier part en tâche de fond ; None tant qu'elle n'a pas répondu.
    fn special(&self, ctx: &Context) -> Option<Option<HashSet<u32>>> {
        let q = self.q.trim();
        let port = q.strip_prefix(':').and_then(|p| p.parse::<u16>().ok());
        if port.is_none() && !Path::new(q).is_absolute() { return None }
        let mut f = self.found.lock().unwrap();
        if f.0 != q {
            *f = (q.to_owned(), None);
            let (out, q, c) = (self.found.clone(), q.to_owned(), ctx.clone());
            spawn("qui", move || {
                let r: HashSet<u32> = match port { Some(p) => probe::port_users(p).into_iter().collect(), None => probe::users_of(Path::new(&q)).into_iter().map(|x| x.0).collect() };
                let mut f = out.lock().unwrap();
                if f.0 == q { f.1 = Some(r) }
                c.request_repaint();
            });
        }
        Some(f.1.clone())
    }
    fn order(&self, a: &Proc, b: &Proc) -> std::cmp::Ordering {
        let o = match self.col { Col::Name => b.name.to_lowercase().cmp(&a.name.to_lowercase()), Col::Pid => a.pid.cmp(&b.pid), Col::Cpu => a.cpu.total_cmp(&b.cpu), Col::Mem => a.mem.cmp(&b.mem), Col::Disk => a.disk.cmp(&b.disk), Col::Gpu => a.gpu.total_cmp(&b.gpu) }.then(a.mem.cmp(&b.mem)).then(b.pid.cmp(&a.pid));
        if self.desc { o.reverse() } else { o }
    }
    fn build(&self, all: &[Proc], hits: Option<&HashSet<u32>>) -> Vec<Proc> {
        let q = fold(self.q.trim());
        // Sous Linux, les fils du noyau noieraient les vrais programmes : visibles seulement si on les cherche.
        let kernel = |p: &Proc| cfg!(target_os = "linux") && (p.pid == 2 || p.ppid == 2);
        let ok = |p: &Proc| match hits { None if q.is_empty() => !kernel(p), Some(h) => h.contains(&p.pid), None => q.is_empty() || fold(&p.name).contains(&q) || fold(&p.cmd).contains(&q) || p.pid.to_string() == q };
        if self.view == View::Tree { return self.tree(all, &ok, q.is_empty() && hits.is_none()) }
        let mut v: Vec<Proc> = all.iter().filter(|p| ok(p)).cloned().collect();
        if self.view == View::Groups {
            let mut m: HashMap<String, Proc> = HashMap::new();
            for p in v { m.entry(p.name.clone()).and_modify(|e| { e.cpu += p.cpu; e.mem += p.mem; e.disk += p.disk; e.gpu += p.gpu; e.count += 1; e.paused &= p.paused; e.pid = e.pid.min(p.pid) }).or_insert(p); }
            v = m.into_values().collect();
        }
        v.sort_by(|a, b| self.order(a, b));
        v
    }
    /// Parents et enfants ; chaque branche est classée d'après ce qu'elle consomme en tout.
    fn tree(&self, all: &[Proc], ok: &dyn Fn(&Proc) -> bool, whole: bool) -> Vec<Proc> {
        let by: HashMap<u32, &Proc> = all.iter().map(|p| (p.pid, p)).collect();
        let mut keep: HashSet<u32> = HashSet::new();
        for p in all.iter().filter(|p| ok(p)) { let mut i = p.pid; while let Some(p) = by.get(&i) { if !keep.insert(i) { break } i = p.ppid } }
        let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
        for i in &keep { let p = by[i]; kids.entry(if by.contains_key(&p.ppid) && p.ppid != p.pid { p.ppid } else { 0 }).or_default().push(*i) }
        fn sum(i: u32, by: &HashMap<u32, &Proc>, kids: &HashMap<u32, Vec<u32>>, out: &mut HashMap<u32, Proc>, d: u8) -> Proc {
            let mut t = by[&i].clone();
            if d < 60 { for k in kids.get(&i).into_iter().flatten() { let c = sum(*k, by, kids, out, d + 1); t.cpu += c.cpu; t.mem += c.mem; t.disk += c.disk; t.gpu += c.gpu; t.count += c.count } }
            out.insert(i, t.clone());
            t
        }
        let mut tot = HashMap::new();
        for r in kids.get(&0).cloned().unwrap_or_default() { sum(r, &by, &kids, &mut tot, 0); }
        let mut out = vec![];
        let sorted = |v: &[u32]| { let mut v: Vec<u32> = v.iter().copied().filter(|i| tot.contains_key(i)).collect(); v.sort_by(|a, b| self.order(&tot[b], &tot[a])); v };
        // Pile inversée : le premier de chaque fratrie sort en premier.
        let mut st: Vec<(u32, u8)> = sorted(kids.get(&0).map_or(&[], |v| v)).into_iter().map(|i| (i, 0)).collect();
        while let Some((i, d)) = st.pop() {
            let shut = whole && self.closed.contains(&i);
            let sub = kids.get(&i);
            // Une branche repliée montre le total de ce qu'elle cache.
            out.push(Proc { depth: d, kids: sub.is_some(), count: if shut { tot[&i].count } else { 1 }, ..if shut { tot[&i].clone() } else { by[&i].clone() } });
            if !shut && let Some(s) = sub { st.extend(sorted(s).into_iter().map(|i| (i, d.saturating_add(1)))) }
        }
        out
    }

    fn cards(&mut self, ui: &mut Ui, l: &Live, t: &Theme) {
        let last = |f: fn(&Sample) -> f32| l.hist.back().map_or(0.0, f);
        let rate = |v: f32| format!("{}/s", human(v as u64));
        let mut cs: Vec<(Kind, &str, String, String)> = vec![
            (Kind::Cpu, "Processeur", format!("{:.0} %", last(|s| s.cpu) * 100.0), l.temp.map_or_else(|| l.brand.clone(), |x| format!("{x:.0} °C"))),
            (Kind::Ram, "Mémoire", format!("{:.0} %", last(|s| s.ram) * 100.0), if l.swap > 200_000_000 { format!("{} + {} échangés", human(l.used), human(l.swap)) } else { format!("{} sur {}", human(l.used), human(l.total)) }),
        ];
        if let Some(g) = &l.gpu { cs.push((Kind::Gpu, "Graphique", format!("{:.0} %", g.busy * 100.0), if g.total > 0 { format!("{} sur {}", human(g.mem), human(g.total)) } else { human(g.mem) })) }
        cs.push((Kind::Disk, "Disque", rate(last(|s| s.disk)), String::new()));
        cs.push((Kind::Net, "Réseau", rate(last(|s| s.down)), format!("envoi {}", rate(last(|s| s.up)))));
        let span = if self.long { KEEP } else { 60 };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), Sense::hover());
        let n = cs.len() as f32;
        let cw = (r.width() - 8.0 * (n - 1.0)) / n;
        for (i, (k, name, big, sub)) in cs.into_iter().enumerate() {
            let q = Rect::from_min_size(r.min + vec2(i as f32 * (cw + 8.0), 0.0), vec2(cw, r.height()));
            let resp = ui.interact(q, ui.scope_id().with(("carte", i)), Sense::click());
            let p = ui.painter();
            rr(p, q, 14.0, t.surface);
            let a = text(p, q.min + vec2(14.0, 19.0), Align2::LEFT_CENTER, name, semi(12.0), t.dim);
            text(p, q.min + vec2(14.0, 43.0), Align2::LEFT_CENTER, big, display(20.0), t.text);
            text_clip(p, pos2(q.right() - 14.0, q.top() + 19.0), Align2::RIGHT_CENTER, &sub, regular(12.0), t.dim, q.right() - a.right() - 24.0);
            let g = Rect::from_min_max(q.min + vec2(14.0, 62.0), q.max - vec2(14.0, 12.0));
            let from = l.hist.len().saturating_sub(span);
            let part = || l.hist.iter().skip(from);
            let val = |s: &Sample| match k { Kind::Cpu => s.cpu, Kind::Ram => s.ram, Kind::Gpu => s.gpu, Kind::Disk => s.disk, Kind::Net => s.down };
            let mx = match k { Kind::Disk => part().map(|s| s.disk).fold(1_000_000.0, f32::max), Kind::Net => part().map(|s| s.down.max(s.up)).fold(64_000.0, f32::max), _ => 1.0 };
            // Le temps garde la même échelle dès l'ouverture : la courbe entre par la droite.
            let len = part().count();
            let gx = g.with_min_x(g.right() - g.width() * (len.max(2) - 1) as f32 / (span - 1) as f32);
            sparkline(p, gx, &part().map(|s| val(s) / mx).collect::<Vec<_>>(), t.accent);
            if k == Kind::Net { sparkline(p, gx, &part().map(|s| s.up / mx).collect::<Vec<_>>(), t.second) }
            // Survol : ce qui se passait à cet instant, et à cause de qui.
            let Some(m) = resp.hover_pos().filter(|m| len > 1 && m.x >= gx.left() - 4.0) else { continue };
            let at = from + (((m.x - gx.left()) / gx.width()).clamp(0.0, 1.0) * (len - 1) as f32).round() as usize;
            let s = &l.hist[at];
            let x = lerp(gx.left()..=gx.right(), (at - from) as f32 / (len - 1) as f32);
            p.vline(x, g.y_range(), Stroke::new(1.0, t.dim));
            p.circle_filled(pos2(x, lerp(g.bottom()..=g.top(), (val(s) / mx).clamp(0.0, 1.0))), 3.5, t.text);
            let who: &[(String, f32)] = match k { Kind::Cpu => &s.top[0], Kind::Ram => &s.top[1], Kind::Gpu => &s.top[2], Kind::Disk => &s.top[3], Kind::Net => &[] };
            let show = |v: f32| match k { Kind::Cpu | Kind::Gpu => format!("{:.1} %", v * if k == Kind::Cpu { 1.0 } else { 100.0 }).replace('.', ","), Kind::Ram => human(v as u64), _ => rate(v) };
            let head = match k { Kind::Net => format!("{} reçus, {} envoyés", rate(s.down), rate(s.up)), Kind::Disk => rate(s.disk), _ => format!("{:.0} %", val(s) * 100.0) };
            if resp.clicked() && let Some(w) = who.first() { self.q = w.0.clone(); self.stale = true }
            resp.on_hover_ui_at_pointer(|ui| {
                ui.set_width(210.0);
                ui.label(RichText::new(format!("{}   {head}", s.at.format("%H:%M:%S"))).font(semi(13.0)));
                for (n, v) in who { let (r, _) = ui.allocate_exact_size(vec2(210.0, 18.0), Sense::hover()); let a = text(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, show(*v), semi(12.0), t.dim); text_clip(ui.painter(), r.left_center(), Align2::LEFT_CENTER, n, regular(12.0), t.text, a.left() - r.left() - 10.0); }
                if !who.is_empty() { ui.label(RichText::new("Clic : ne montrer que le premier").font(regular(12.0)).color(t.dim)); }
            });
        }
    }

    fn startup(&mut self, ui: &mut Ui, t: &Theme) {
        let Some(list) = &self.boot else { return };
        let mut flip = None;
        ui.label(RichText::new("Ce qui se lance à l'ouverture de session. Couper une ligne ne désinstalle rien.").font(regular(12.0)).color(t.dim));
        ui.add_space(4.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if list.is_empty() { ui.label(RichText::new("Rien ne se lance tout seul.").color(t.dim)); }
            for (i, e) in list.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 52.0), Sense::hover());
                rr(ui.painter(), r, 14.0, t.surface);
                text_clip(ui.painter(), r.min + vec2(16.0, 18.0), Align2::LEFT_CENTER, &e.name, semi(13.0), if e.on { t.text } else { t.dim }, r.width() - 100.0);
                text_clip(ui.painter(), r.min + vec2(16.0, 36.0), Align2::LEFT_CENTER, &e.cmd, regular(12.0), t.dim, r.width() - 100.0);
                let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.right() - 58.0, r.center().y - 12.0), vec2(42.0, 24.0))).id_salt(i));
                let mut on = e.on;
                if toggle(&mut u, &mut on, t).changed() { flip = Some((e.clone(), on)) }
            }
        });
        if let Some((e, on)) = flip {
            if let Err(x) = probe::set_startup(&e, on) { self.say(x) }
            self.boot = Some(probe::startup());
        }
    }
}

impl Tool for Tasks {
    fn close(&mut self) { self.stop.store(true, Relaxed) }
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        let live = self.live.clone();
        let l = live.lock().unwrap();
        CentralPanel::default().frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(14))).show(ui, |ui| {
            let w = ui.available_width();
            self.cards(ui, &l, &t);
            ui.add_space(4.0);
            // Un bâtonnet par cœur
            let (r, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
            let n = l.cores.len().max(1) as f32;
            for (i, c) in l.cores.iter().enumerate() {
                let q = Rect::from_min_size(pos2(r.left() + i as f32 * (w + 4.0) / n, r.top()), vec2((w + 4.0) / n - 4.0, 14.0));
                let c = ui.ctx().animate_value_with_time(Id::unique(("coeur", i)), *c, 0.4);
                rr(ui.painter(), q, 5.0, t.surface);
                rr(ui.painter(), q.with_max_x(q.left() + q.width() * c.clamp(0.06, 1.0)), 5.0, t.accent.gamma_multiply(0.25 + 0.75 * c));
            }
            ui.add_space(6.0);
            // Outils
            let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
            let sr = Rect::from_min_size(r.min, vec2(300.0, 36.0));
            rr(ui.painter(), sr, 10.0, t.surface);
            text(ui.painter(), pos2(sr.left() + 18.0, sr.center().y), Align2::CENTER_CENTER, ic::MAGNIFYING_GLASS, icon(14.0), t.dim);
            let f = ui.put(Rect::from_min_max(sr.min + vec2(32.0, 4.0), sr.max - vec2(34.0, 4.0)), TextEdit::singleline(&mut self.q).id(Id::unique("filtre")).frame(Frame::NONE).font(regular(13.0)).align(Align2::LEFT_CENTER).hint_text(RichText::new("Nom, PID, :port ou /fichier").color(t.dim)));
            if f.changed() { self.stale = true; self.boot = None }
            if !self.q.is_empty() && icon_btn(ui, pos2(sr.right() - 18.0, sr.center().y), 12.0, ic::X, &t, "vider").clicked() { self.q.clear(); self.stale = true }
            if ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) { f.request_focus() }
            let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(sr.right() + 12.0, r.top() + 2.0), r.max)).layout(Layout::right_to_left(Align::Center)));
            if button(&mut u, ic::POWER, "Démarrage", self.boot.is_some(), &t).clicked() { self.boot = if self.boot.is_some() { None } else { Some(probe::startup()) } }
            if button(&mut u, "", if self.long { "10 min" } else { "1 min" }, false, &t).on_hover_text("Durée des courbes").clicked() { self.long ^= true }
            if self.boot.is_none() {
                let held = self.hold.load(Relaxed);
                if button(&mut u, if held { ic::PLAY } else { ic::PAUSE }, "", held, &t).on_hover_text(if held { "Reprendre la liste" } else { "Figer la liste" }).clicked() { self.hold.store(!held, Relaxed) }
                let (g, n, next) = match self.view { View::Groups => (ic::STACK, "Par programme", View::Tree), View::Tree => (ic::SORT_ASCENDING, "En arbre", View::All), View::All => (ic::LIST, "Un par un", View::Groups) };
                if button(&mut u, g, n, false, &t).on_hover_text("Changer la présentation").clicked() { self.view = next; self.sel = None; self.stale = true }
            }
            if let Some((m, at)) = &self.msg && at.elapsed().as_secs() < 6 { u.add(Label::new(RichText::new(m).color(t.accent).font(regular(12.0))).truncate()); }
            else { u.add(Label::new(RichText::new(format!("{} processus, allumé depuis {} h {:02}", l.procs.len(), l.up_time / 3600, l.up_time / 60 % 60)).color(t.dim).font(regular(12.0))).truncate()); }
            ui.add_space(4.0);
            if self.boot.is_some() { self.startup(ui, &t); return }

            let hits = self.special(ui.ctx());
            // La liste n'est refaite que si quelque chose a changé, pas à chaque mouvement de souris.
            if self.stale || self.seen != l.seq || hits.is_some() { self.rows = self.build(&l.procs, hits.clone().map(|h| h.unwrap_or_default()).as_ref()); self.stale = false; self.seen = l.seq }
            let chosen = self.sel.and_then(|s| self.rows.iter().find(|p| p.pid == s)).cloned();
            let area = ui.available_rect_before_wrap();
            let area = if chosen.is_some() { area.with_max_y(area.bottom() - 46.0) } else { area };
            let gpu = l.gpu.is_some();
            let e = if gpu { 90.0 } else { 0.0 };
            let mut cols = vec![(area.left() + 14.0, "Nom", Col::Name), (area.right() - 390.0 - e, "PID", Col::Pid), (area.right() - 300.0 - e, "Processeur", Col::Cpu), (area.right() - 190.0 - e, "Mémoire", Col::Mem), (area.right() - 90.0 - e, "Disque", Col::Disk)];
            if gpu { cols.push((area.right() - 90.0, "Graphique", Col::Gpu)) }
            for &(x, n, c) in &cols {
                let r = Rect::from_min_size(pos2(x - 8.0, area.top()), vec2(94.0, 24.0));
                let (resp, h) = hot(ui, r, n);
                let a = text(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, n, semi(12.0), t.dim.lerp_to_gamma(t.text, h.max((self.col == c) as u8 as f32)));
                if self.col == c { text(ui.painter(), pos2(a.right() + 9.0, r.center().y), Align2::CENTER_CENTER, if self.desc { ic::CARET_DOWN } else { ic::CARET_UP }, icon(12.0), t.accent); }
                if resp.clicked() { if self.col == c { self.desc ^= true } else { self.col = c; self.desc = true } self.stale = true }
            }
            let view = Rect::from_min_max(area.min + vec2(0.0, 28.0), area.max);
            if self.rows.is_empty() {
                let m = match &hits { Some(None) => "Recherche…", Some(Some(_)) if self.q.trim().starts_with(':') => "Aucun de tes programmes n'écoute sur ce port", Some(Some(_)) => "Aucun de tes programmes ne tient ce fichier", None => "Aucun processus ne correspond" };
                text(ui.painter(), view.center(), Align2::CENTER_CENTER, m, regular(13.0), t.dim);
            }
            let mut u = ui.new_child(UiBuilder::new().max_rect(view));
            u.spacing_mut().item_spacing.y = 0.0;
            let mut fold_it = None;
            ScrollArea::vertical().auto_shrink(false).show_rows(&mut u, 30.0, self.rows.len(), |ui, rows| {
                for p in &self.rows[rows] {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    let r = r.shrink2(vec2(0.0, 1.0));
                    let resp = ui.interact(r, ui.scope_id().with(p.pid), Sense::click());
                    let y = r.center().y;
                    rr(ui.painter(), r, 10.0, if self.sel == Some(p.pid) { t.accent.gamma_multiply(0.22) } else if resp.hovered() { t.surface } else { Color32::TRANSPARENT });
                    let mut x = cols[0].0 + p.depth.min(12) as f32 * 16.0;
                    if self.view == View::Tree {
                        if p.kids { let (c, h) = hot(ui, Rect::from_center_size(pos2(x + 3.0, y), vec2(20.0, 24.0)), ("pli", p.pid)); text(ui.painter(), pos2(x + 3.0, y), Align2::CENTER_CENTER, if self.closed.contains(&p.pid) { ic::CARET_RIGHT } else { ic::CARET_DOWN }, icon(12.0), t.dim.lerp_to_gamma(t.text, h)); if c.clicked() { fold_it = Some(p.pid) } }
                        x += 16.0;
                    }
                    let g = ui.painter();
                    let paused = self.is_paused(p);
                    if paused { text(g, pos2(x + 6.0, y), Align2::CENTER_CENTER, ic::PAUSE, icon(12.0), t.warn); x += 18.0 }
                    let a = text_clip(g, pos2(x, y), Align2::LEFT_CENTER, &p.name, semi(13.0), if paused { t.dim } else { t.text }, (cols[1].0 - x - 20.0).clamp(20.0, 220.0));
                    let extra = if p.count > 1 { format!("× {}", p.count) } else { p.cmd.clone() };
                    let room = cols[1].0 - a.right() - 26.0;
                    if room > 24.0 { text_clip(g, pos2(a.right() + 10.0, y), Align2::LEFT_CENTER, &extra, regular(12.0), t.dim, room); }
                    text(g, pos2(cols[1].0, y), Align2::LEFT_CENTER, p.pid, regular(12.0), t.dim);
                    text(g, pos2(cols[2].0, y), Align2::LEFT_CENTER, format!("{:.1} %", p.cpu).replace('.', ","), semi(12.0), if p.cpu > 20.0 { t.warn } else if p.cpu > 0.05 { t.text } else { t.dim });
                    text(g, pos2(cols[3].0, y), Align2::LEFT_CENTER, human(p.mem), regular(12.0), t.text);
                    text(g, pos2(cols[4].0, y), Align2::LEFT_CENTER, if p.disk > 0 { format!("{}/s", human(p.disk)) } else { "–".into() }, regular(12.0), t.dim);
                    if gpu { text(g, pos2(cols[5].0, y), Align2::LEFT_CENTER, if p.gpu >= 0.001 { format!("{:.1} %", p.gpu * 100.0).replace('.', ",") } else { "–".into() }, regular(12.0), if p.gpu >= 0.001 { t.text } else { t.dim }); }
                    if resp.clicked() { self.sel = if self.sel == Some(p.pid) { None } else { Some(p.pid) } }
                }
            });
            if let Some(p) = fold_it { if !self.closed.remove(&p) { self.closed.insert(p); } self.stale = true }

            // Actions sur la ligne choisie
            if let Some(p) = &chosen {
                // Un groupe vise tous ses membres affichés, une branche repliée seulement son sommet.
                let pids: Vec<u32> = if self.view == View::Groups { let q = fold(self.q.trim()); l.procs.iter().filter(|x| x.name == p.name && match &hits { Some(h) => h.as_ref().is_some_and(|h| h.contains(&x.pid)), None => q.is_empty() || fold(&x.name).contains(&q) || fold(&x.cmd).contains(&q) || x.pid.to_string() == q }).map(|x| x.pid).collect() } else { vec![p.pid] };
                let r = Rect::from_min_max(pos2(area.left(), area.bottom() + 8.0), pos2(area.right(), area.bottom() + 46.0));
                rr(ui.painter(), r, 14.0, t.surface);
                text_clip(ui.painter(), pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, &p.name, semi(13.0), t.text, 200.0);
                let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(4.0, 3.0))).layout(Layout::right_to_left(Align::Center)));
                let vital = probe::vital(&p.name);
                if button(&mut u, ic::X_CIRCLE, "Terminer", true, &t).clicked() || (ui.input(|i| i.key_pressed(Key::Delete)) && !ui.ctx().egui_wants_keyboard_input()) { if vital { self.confirm = Some((pids.clone(), p.name.clone(), false)) } else { self.end(pids.clone(), false) } }
                if button(&mut u, "", "Forcer…", false, &t).clicked() { self.confirm = Some((pids.clone(), p.name.clone(), true)) }
                let paused = self.is_paused(p);
                if button(&mut u, if paused { ic::PLAY } else { ic::PAUSE }, if paused { "Reprendre" } else { "Mettre en pause" }, false, &t).clicked() { self.freeze(p, pids) }
                if button(&mut u, ic::FOLDER_OPEN, "Emplacement", false, &t).clicked() { match probe::exe(p.pid) { Some(e) => if let Err(e) = tool(&["files".into(), e.to_string_lossy().into_owned()]) { self.say(e) }, None => self.say("Emplacement protégé par le système") } }
            }
            if let Some((v, n, force)) = self.confirm.clone() {
                let m = Modal::new(Id::unique("forcer")).show(ui, |ui| {
                    ui.set_width(340.0);
                    ui.label(RichText::new(format!("{} « {n} » ?", if force { "Forcer à quitter" } else { "Terminer" })).font(semi(15.0)));
                    if probe::vital(&n) { ui.label(RichText::new("Ce programme fait tourner le bureau. L'arrêter peut fermer la session et tout ce qui est ouvert.").color(t.warn)); }
                    ui.label(RichText::new(format!("{} processus concerné(s). Ce qui n'est pas enregistré sera perdu.", v.len())).color(t.dim));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| (button(ui, "", if force { "Forcer à quitter" } else { "Terminer" }, true, &t).clicked(), button(ui, "", "Annuler", false, &t).clicked())).inner
                });
                if m.inner.0 { self.end(v, force) }
                if m.inner.0 || m.inner.1 || m.should_close() { self.confirm = None }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tasks(view: View) -> Tasks { let mut t = Tasks::new(&Context::default(), &Shared::demo(), ""); t.close(); t.view = view; t }
    fn p(pid: u32, ppid: u32, name: &str, cpu: f32) -> Proc { Proc { pid, ppid, name: name.into(), cpu, count: 1, ..Default::default() } }
    #[test]
    fn arbre_et_repli() {
        let mut t = tasks(View::Tree);
        let all = [p(1, 0, "init", 0.0), p(12, 1, "calme", 5.0), p(3, 1, "parent", 0.0), p(4, 3, "gourmand", 50.0), p(5, 5, "boucle", 1.0)];
        let show = |t: &Tasks| t.build(&all, None).iter().map(|p| (p.pid, p.depth, p.cpu as u32)).collect::<Vec<_>>();
        // La branche la plus chargée passe devant, même si son sommet ne fait rien.
        assert_eq!(show(&t), [(1, 0, 0), (3, 1, 0), (4, 2, 50), (12, 1, 5), (5, 0, 1)]);
        t.closed.insert(3);
        assert_eq!(show(&t), [(1, 0, 0), (3, 1, 50), (12, 1, 5), (5, 0, 1)]);
        t.q = "gourm".into();
        assert_eq!(show(&t).iter().map(|x| x.0).collect::<Vec<_>>(), [1, 3, 4]);
    }
    #[test]
    fn groupes_et_ports() {
        let t = tasks(View::Groups);
        let all = [p(1, 0, "a", 1.0), p(12, 0, "a", 2.0), p(3, 0, "b", 1.0)];
        assert_eq!(t.build(&all, None).iter().map(|p| (p.count, p.cpu as u32)).collect::<Vec<_>>(), [(2, 3), (1, 1)]);
        assert_eq!(t.build(&all, Some(&[3].into())).len(), 1);
        assert!(t.build(&all, Some(&HashSet::new())).is_empty());
    }
}
