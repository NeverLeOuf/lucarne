//! Fichiers : deux volets, onglets, aperçu, tailles de dossiers, annulation. Rien de bloquant.
use super::{Job, JobRef, Tool, ops::{self, Prog, Undo}, theme};
use crate::{icons as ic, index::{Index, Kind}, services::*, state::*, theme::{Theme, *}, ui::*};
use egui::*;
use std::{collections::{BTreeSet, HashMap, HashSet}, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}}, time::{Instant, SystemTime}};

#[derive(Clone, Debug)]
struct Entry { path: PathBuf, name: String, key: String, dir: bool, size: u64, at: Option<SystemTime> }
#[derive(Clone, Copy, PartialEq)]
enum Sort { Name, Size, Date }

struct Tab { dir: PathBuf, back: Vec<PathBuf>, fwd: Vec<PathBuf>, q: String, sel: BTreeSet<usize>, anchor: usize, scroll_to: bool }
impl Tab { fn new(d: PathBuf) -> Tab { Tab { dir: d, back: vec![], fwd: vec![], q: String::new(), sel: BTreeSet::new(), anchor: 0, scroll_to: false } } }

type Listing = Arc<Mutex<Option<(PathBuf, Result<Vec<Arc<Entry>>, String>)>>>;
/// Ce que les deux volets partagent.
#[derive(Default)]
struct Common { clip: Mutex<(Vec<PathBuf>, bool)>, undo: Mutex<Vec<Undo>>, sizes: Mutex<HashMap<PathBuf, (u64, Instant)>>, index: Mutex<Arc<Index>> }
/// Fichiers en cours de glisser-déposer.
struct Drag(Vec<PathBuf>);
struct Bulk { src: Vec<PathBuf>, find: String, rep: String, tpl: String, start: usize, out: Vec<(PathBuf, String)>, bad: Option<(usize, &'static str)>, fresh: bool }
impl Bulk {
    fn refresh(&mut self) {
        let w = (self.start + self.src.len()).to_string().len();
        self.out = self.src.iter().enumerate().map(|(i, p)| (p.clone(), ops::pattern(p, &self.find, &self.rep, &self.tpl, self.start + i, w))).collect();
        self.bad = ops::check(&self.out);
    }
}

struct Pane {
    n: usize, active: bool, pair: bool, sh: Arc<Common>, nav: Arc<AtomicU64>, resort: Arc<AtomicBool>, bulk: Option<Bulk>, want: Option<&'static str>,
    s: S, ctx: Context, img: Images, tabs: Vec<Tab>, cur: usize,
    list: Vec<Arc<Entry>>, raw: Vec<Arc<Entry>>, err: Option<String>, loaded: Option<PathBuf>, stamp: Option<SystemTime>, checked: Instant, incoming: Listing,
    select: Option<PathBuf>, grid: bool, hidden: bool, sort: Sort, desc: bool,
    rename: Option<(PathBuf, String, bool)>, edit_path: Option<String>,
    jobs: Vec<JobRef>, msg: Option<(String, Instant, bool)>, last_q: String, focus_q: bool, drives: Vec<(String, PathBuf, u64, u64)>,
}

fn entry(path: PathBuf, name: String) -> Arc<Entry> {
    let m = std::fs::metadata(&path).ok(); // suit les liens
    Arc::new(Entry { key: crate::index::fold(&name), name, dir: m.as_ref().is_some_and(|m| m.is_dir()), size: m.as_ref().map_or(0, |m| m.len()), at: m.and_then(|m| m.modified().ok()), path })
}
fn read(dir: &Path) -> Result<Vec<Arc<Entry>>, String> {
    use rayon::prelude::*;
    let v: Vec<_> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().collect();
    Ok(v.into_par_iter().map(|e| entry(e.path(), e.file_name().to_string_lossy().into_owned())).collect())
}
/// Tri naturel : « img2 » avant « img10 ».
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let n = |i: &mut std::iter::Peekable<std::str::Chars>| { let mut s = String::new(); while let Some(c) = i.peek().filter(|c| c.is_ascii_digit()) { s.push(*c); i.next(); } s.trim_start_matches('0').to_owned() };
                let (m, n) = (n(&mut x), n(&mut y));
                let o = m.len().cmp(&n.len()).then(m.cmp(&n));
                if o.is_ne() { return o }
            }
            (Some(c), Some(d)) => {
                if c != d { return c.cmp(&d) }
                x.next(); y.next();
            }
        }
    }
}
fn when(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let d: chrono::DateTime<chrono::Local> = t.into();
    let n = chrono::Local::now();
    if d.date_naive() == n.date_naive() { d.format("aujourd'hui %H:%M").to_string() } else { d.format("%d/%m/%Y %H:%M").to_string() }
}
fn is_image(p: &Path) -> bool { kind_icon(p, false) == ic::FILE_IMAGE }

impl Pane {
    fn new(ctx: &Context, s: &S, arg: &str, n: usize, sh: &Arc<Common>) -> Pane {
        let p = if arg.is_empty() { dirs::home_dir().unwrap_or_default() } else { PathBuf::from(arg) };
        let p = std::path::absolute(&p).unwrap_or(p);
        let (dir, select) = if p.is_dir() { (p, None) } else { (p.parent().map(Path::to_owned).unwrap_or_else(|| "/".into()), Some(p)) };
        let grid = s.get().cfg.files_grid;
        let mut f = Pane { n, active: true, pair: false, sh: sh.clone(), nav: Default::default(), resort: Default::default(), bulk: None, want: None, s: s.clone(), ctx: ctx.clone(), img: Images::new(ctx), tabs: vec![Tab::new(dir)], cur: 0, list: vec![], raw: vec![], err: None, loaded: None, stamp: None, checked: Instant::now(), incoming: Default::default(), select, grid, hidden: false, sort: Sort::Name, desc: false, rename: None, edit_path: None, jobs: vec![], msg: None, last_q: String::new(), focus_q: false, drives: drives() };
        f.load();
        f
    }
    fn dir(&self) -> PathBuf { self.tabs[self.cur].dir.clone() }
    fn load(&mut self) {
        self.nav.fetch_add(1, Relaxed); // arrête le calcul des tailles du dossier précédent
        let (d, slot, c) = (self.dir(), self.incoming.clone(), self.ctx.clone());
        self.stamp = std::fs::metadata(&d).and_then(|m| m.modified()).ok();
        // Lecture en tâche de fond : un disque lent ne fige jamais la fenêtre.
        spawn("lecture", move || { let r = read(&d); *slot.lock().unwrap() = Some((d, r)); c.request_repaint(); });
    }
    fn go(&mut self, d: PathBuf) {
        let t = &mut self.tabs[self.cur];
        if t.dir == d { return }
        let old = std::mem::replace(&mut t.dir, d);
        t.back.push(old.clone());
        t.fwd.clear();
        t.q.clear();
        t.sel.clear();
        if self.tabs[self.cur].dir.as_path() == old.parent().unwrap_or(Path::new("")) { self.select = Some(old) }
        self.load();
    }
    fn hist(&mut self, back: bool) {
        let t = &mut self.tabs[self.cur];
        let Some(d) = (if back { t.back.pop() } else { t.fwd.pop() }) else { return };
        let old = std::mem::replace(&mut t.dir, d);
        if back { t.fwd.push(old) } else { t.back.push(old) }
        t.q.clear();
        t.sel.clear();
        self.load();
    }
    fn open(&mut self, e: &Entry, tab: bool) {
        if e.dir {
            if tab { self.tabs.insert(self.cur + 1, Tab::new(e.path.clone())); self.cur += 1; self.load() } else { self.go(e.path.clone()) }
        } else {
            let r = if is_image(&e.path) { tool(&["photos".into(), e.path.to_string_lossy().into_owned()]) } else { crate::sys::open(&e.path) };
            if let Err(e) = r { self.say(e, true) }
        }
    }
    fn say(&mut self, m: impl Into<String>, bad: bool) { self.msg = Some((m.into(), Instant::now(), bad)) }
    fn refresh(&mut self) {
        let (tab, q) = (&self.tabs[self.cur], self.tabs[self.cur].q.trim().to_owned());
        let keep: HashSet<PathBuf> = tab.sel.iter().filter_map(|i| self.list.get(*i)).map(|e| e.path.clone()).chain(self.select.clone()).collect();
        self.list = if q.is_empty() {
            use rayon::prelude::*;
            let mut v: Vec<Arc<Entry>> = self.raw.iter().filter(|e| self.hidden || !e.name.starts_with('.')).cloned().collect();
            let sizes = if self.sort == Sort::Size { self.sh.sizes.lock().unwrap().clone() } else { HashMap::new() };
            let size = |e: &Entry| if e.dir { sizes.get(&e.path).map_or(0, |s| s.0) } else { e.size };
            v.par_sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| {
                let o = match self.sort { Sort::Name => natural(&a.key, &b.key).then_with(|| a.name.cmp(&b.name)), Sort::Size => size(a).cmp(&size(b)), Sort::Date => a.at.cmp(&b.at) };
                if self.desc { o.reverse() } else { o }
            }));
            v
        } else {
            // Le dossier affiché d'abord, puis ses sous-dossiers grâce à l'index.
            let f = crate::index::fold(&q);
            let mut v: Vec<Arc<Entry>> = self.raw.iter().filter(|e| e.key.contains(&f)).cloned().collect();
            let have: HashSet<PathBuf> = v.iter().map(|e| e.path.clone()).collect();
            let ix = self.sh.index.lock().unwrap().clone();
            for h in ix.search(&q, Kind::All, Some(&tab.dir), 400, &|_| 0) {
                if !have.contains(&h.path) && h.path.symlink_metadata().is_ok() { v.push(entry(h.path, h.name)) }
            }
            v
        };
        let t = &mut self.tabs[self.cur];
        t.sel = self.list.iter().enumerate().filter(|(_, e)| keep.contains(&e.path)).map(|(i, _)| i).collect();
        if self.select.take().is_some() && let Some(i) = t.sel.first() { t.anchor = *i; t.scroll_to = true }
        self.last_q = q;
    }
    fn chosen(&self) -> Vec<PathBuf> { self.tabs[self.cur].sel.iter().filter_map(|i| self.list.get(*i)).map(|e| e.path.clone()).collect() }
    /// Lance une opération en tâche de fond. Elle rend de quoi l'annuler, et ses erreurs éventuelles.
    fn job(&mut self, label: String, f: impl FnOnce(&Prog) -> (Option<Undo>, Vec<String>) + Send + 'static) {
        let prog = Arc::new(Prog::default());
        let j: JobRef = Arc::new(Mutex::new(Job { label, prog: prog.clone(), ..Default::default() }));
        self.jobs.push(j.clone());
        let (c, sh) = (self.ctx.clone(), self.sh.clone());
        spawn("operation", move || {
            let (u, e) = f(&prog);
            if let Some(u) = u { let mut l = sh.undo.lock().unwrap(); l.push(u); if l.len() > 50 { l.remove(0); } }
            let mut j = j.lock().unwrap();
            j.done = true;
            j.error = (!e.is_empty()).then(|| e.join(" ; "));
            c.request_repaint();
        });
    }
    fn paste(&mut self) {
        let (src, mv) = { let mut c = self.sh.clip.lock().unwrap(); if c.1 { std::mem::take(&mut *c) } else { c.clone() } };
        self.bring(src, mv, self.dir());
    }
    fn bring(&mut self, src: Vec<PathBuf>, mv: bool, d: PathBuf) {
        if src.is_empty() { return }
        self.job(format!("{} de {} élément(s)", if mv { "Déplacement" } else { "Copie" }, src.len()), move |g| {
            // Un déplacement sur le même disque est instantané : rien à mesurer.
            if !mv || src.iter().any(|p| !crate::sys::probe::same_disk(p, &d)) { g.total.store(src.iter().map(|p| ops::weight(p, &|| g.cancel.load(Relaxed))).sum(), Relaxed) }
            let (mut made, mut errs) = (vec![], vec![]);
            for p in &src {
                if g.cancel.load(Relaxed) { break }
                match ops::transfer(p, &d, mv, g) { Ok(to) => if to != *p { made.push((p.clone(), to)) }, Err(e) => errs.push(e) }
            }
            let u = (!made.is_empty()).then(|| if mv { Undo::Moved(made) } else { Undo::Made(made.into_iter().map(|m| m.1).collect()) });
            (u, errs)
        });
    }
    /// Dépose ce qui a été glissé. Même disque : déplace ; autre disque ou Ctrl : copie, comme l'Explorateur.
    fn drop_on(&mut self, d: &Drag, to: PathBuf) {
        let copy = self.ctx.input(|i| i.modifiers.command);
        let v: Vec<PathBuf> = d.0.iter().filter(|p| **p != to && (copy || p.parent() != Some(&to))).cloned().collect();
        let mv = !copy && v.iter().all(|p| crate::sys::probe::same_disk(p, &to));
        self.bring(v, mv, to);
    }
    fn trash(&mut self) {
        let v = self.chosen();
        if v.is_empty() { return }
        self.job(format!("{} élément(s) vers la corbeille", v.len()), move |_| {
            let at = chrono::Utc::now().timestamp();
            let r = trash::delete_all(&v);
            // Même après un échec partiel, ce qui est parti doit pouvoir revenir.
            let gone: Vec<PathBuf> = v.into_iter().filter(|p| p.symlink_metadata().is_err()).collect();
            ((!gone.is_empty()).then_some(Undo::Trashed(gone, at)), r.err().map(|e| e.to_string()).into_iter().collect())
        });
    }
    fn undo(&mut self) {
        let Some(u) = self.sh.undo.lock().unwrap().pop() else { self.say("Rien à annuler", false); return };
        self.say(u.label(), false);
        self.job("Annulation".into(), move |g| (None, u.run(g).err().into_iter().collect()));
    }
    fn archive(&mut self, extract: bool) {
        let (v, d) = (self.chosen(), self.dir());
        if v.is_empty() { return }
        self.job(if extract { "Extraction" } else { "Compression" }.into(), move |g| {
            let (mut made, mut errs) = (vec![], vec![]);
            if extract { for p in &v { match ops::extract(p, g) { Ok(p) => made.push(p), Err(e) => errs.push(e) } } }
            else { match ops::compress(&v, &d, g) { Ok(p) => made.push(p), Err(e) => errs.push(e) } }
            ((!made.is_empty()).then_some(Undo::Made(made)), errs)
        });
    }
    /// Calcule la taille des dossiers affichés, un par un, sans gêner le reste.
    fn measure(&mut self) {
        if !self.s.get().cfg.files_sizes { return }
        let dirs: Vec<PathBuf> = { let c = self.sh.sizes.lock().unwrap(); self.raw.iter().filter(|e| e.dir && c.get(&e.path).is_none_or(|s| s.1.elapsed().as_secs() > 60)).map(|e| e.path.clone()).collect() };
        if dirs.is_empty() { return }
        let (sh, nav, me, c, rs) = (self.sh.clone(), self.nav.clone(), self.nav.load(Relaxed), self.ctx.clone(), self.resort.clone());
        spawn("tailles", move || {
            static POOL: std::sync::OnceLock<Option<rayon::ThreadPool>> = std::sync::OnceLock::new();
            let Some(pool) = POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(4).build().ok()) else { return };
            let stop = || nav.load(Relaxed) != me;
            for d in dirs {
                let n = pool.install(|| ops::weight(&d, &stop));
                if stop() { return }
                let mut m = sh.sizes.lock().unwrap();
                if m.len() > 20_000 { m.clear() }
                m.insert(d, (n, Instant::now()));
                drop(m);
                c.request_repaint_after_secs(0.08);
            }
            rs.store(true, Relaxed);
            c.request_repaint();
        });
    }
    fn new_dir(&mut self) {
        let p = ops::free_name(&self.dir(), "Nouveau dossier");
        match std::fs::create_dir(&p) {
            Ok(()) => { self.sh.undo.lock().unwrap().push(Undo::Made(vec![p.clone()])); self.select = Some(p.clone()); self.rename = Some((p, "Nouveau dossier".into(), true)); self.load() }
            Err(e) => self.say(e.to_string(), true),
        }
    }

    fn keys(&mut self, ui: &Ui, cols: usize) {
        if self.bulk.is_some() { return }
        if self.rename.is_some() || ui.ctx().egui_wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(Key::Escape)) && self.rename.is_none() { self.tabs[self.cur].q.clear(); ui.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) }) }
            return;
        }
        let (n, c) = (self.list.len(), cols as i32);
        let (mut mv, mut act) = (0i32, None);
        ui.input(|i| {
            let k = |k| i.key_pressed(k);
            let (ctrl, alt, shift) = (i.modifiers.command, i.modifiers.alt, i.modifiers.shift);
            if alt { if k(Key::ArrowLeft) { act = Some("back") } if k(Key::ArrowRight) { act = Some("fwd") } if k(Key::ArrowUp) { act = Some("up") } return }
            if k(Key::ArrowDown) { mv = c } if k(Key::ArrowUp) { mv = -c }
            if cols > 1 { if k(Key::ArrowRight) { mv = 1 } if k(Key::ArrowLeft) { mv = -1 } }
            if k(Key::PageDown) { mv = 12 * c } if k(Key::PageUp) { mv = -12 * c }
            if k(Key::Home) { mv = -(n as i32) } if k(Key::End) { mv = n as i32 }
            if k(Key::Enter) { act = Some("open") } if k(Key::Backspace) { act = Some("up") } if k(Key::F2) { act = Some("rename") } if k(Key::Delete) { act = Some("trash") } if k(Key::F5) { act = Some("reload") } if k(Key::Space) && !ctrl { act = Some("preview") }
            if ctrl { if k(Key::Z) { act = Some("undo") } if k(Key::D) { act = Some("dual") } if k(Key::Tab) { act = Some(if shift { "prev-tab" } else { "next-tab" }) } if k(Key::A) { act = Some("all") } if k(Key::T) { act = Some("tab") } if k(Key::W) { act = Some("close") } if k(Key::F) { act = Some("find") } if k(Key::L) { act = Some("path") } if k(Key::H) { act = Some("hidden") } if shift && k(Key::N) { act = Some("mkdir") } }
            for e in &i.events { match e { egui::Event::Copy => act = Some("copy"), egui::Event::Cut => act = Some("cut"), egui::Event::Paste(_) => act = Some("paste"), egui::Event::Text(t) if !ctrl && t.trim().len() == t.len() => { act = Some("type") } _ => {} } }
            // Le collage de fichiers ne passe pas par le texte du presse-papiers.
            if ctrl && k(Key::V) { act = Some("paste") }
        });
        if mv != 0 && n > 0 {
            let shift = ui.input(|i| i.modifiers.shift);
            let t = &mut self.tabs[self.cur];
            let from = if t.sel.is_empty() { -1 } else { t.anchor as i32 };
            let to = if from < 0 { 0 } else { (from + mv).clamp(0, n as i32 - 1) } as usize;
            if !shift { t.sel.clear() }
            t.sel.insert(to);
            t.anchor = to;
            t.scroll_to = true;
        }
        match act {
            Some("type") => { let x: String = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect()); self.tabs[self.cur].q.push_str(&x); self.focus_q = true }
            Some(a) => self.act(a, ui.ctx()),
            None => {}
        }
    }
    fn act(&mut self, a: &str, ctx: &Context) {
        match a {
            "back" => self.hist(true),
            "fwd" => self.hist(false),
            "up" => if let Some(p) = self.dir().parent() { self.go(p.into()) },
            "open" => { let v: Vec<Arc<Entry>> = self.tabs[self.cur].sel.iter().filter_map(|i| self.list.get(*i)).take(12).cloned().collect(); let many = v.len() > 1; for e in &v { self.open(e, many) } }
            "undo" => self.undo(),
            "preview" | "dual" => self.want = Some(if a == "dual" { "dual" } else { "preview" }),
            "next-tab" | "prev-tab" => { let n = self.tabs.len(); self.cur = if a == "next-tab" { self.cur + 1 } else { self.cur + n - 1 } % n; self.load() }
            "extract" => self.archive(true),
            "zip" => self.archive(false),
            "users" => if let Some(p) = self.chosen().first() && let Err(e) = tool(&["tasks".into(), p.to_string_lossy().into_owned()]) { self.say(e, true) },
            "rename" if self.tabs[self.cur].sel.len() > 1 => { let mut b = Bulk { src: self.chosen(), find: String::new(), rep: String::new(), tpl: "{nom}".into(), start: 1, out: vec![], bad: None, fresh: true }; b.refresh(); self.bulk = Some(b) }
            "rename" => if let [p] = &self.chosen()[..] { self.rename = Some((p.clone(), p.file_name().unwrap_or_default().to_string_lossy().into_owned(), true)) },
            "trash" => self.trash(),
            "reload" => self.load(),
            "all" => self.tabs[self.cur].sel = (0..self.list.len()).collect(),
            "tab" => { self.tabs.insert(self.cur + 1, Tab::new(self.dir())); self.cur += 1; self.load() }
            "close" => self.close_tab(self.cur, ctx),
            "find" => self.focus_q = true,
            "path" => self.edit_path = Some(self.dir().to_string_lossy().into_owned()),
            "hidden" => { self.hidden ^= true; self.refresh() }
            "mkdir" => self.new_dir(),
            "copy" | "cut" => { let v = self.chosen(); if !v.is_empty() {
                // Les chemins vont aussi dans le presse-papiers : collables ailleurs, et « Coller » arrive jusqu'à nous.
                ctx.copy_text(v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"));
                self.say(format!("{} élément(s) prêt(s) à coller", v.len()), false); *self.sh.clip.lock().unwrap() = (v, a == "cut") } }
            "paste" => self.paste(),
            "path-copy" => { let v: Vec<String> = self.chosen().iter().map(|p| p.display().to_string()).collect(); ctx.copy_text(v.join("\n")) }
            "term" => if let Err(e) = crate::sys::terminal(&self.dir()) { self.say(e, true) },
            _ => {}
        }
    }
    fn close_tab(&mut self, i: usize, ctx: &Context) {
        if self.tabs.len() == 1 { ctx.send_viewport_cmd(ViewportCommand::Close); return }
        self.tabs.remove(i);
        if self.cur > i || self.cur >= self.tabs.len() { self.cur = self.cur.saturating_sub(1) }
        self.load();
    }
    fn menu(&mut self, resp: &Response, on_item: bool) {
        let mut a = None;
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            let mut it = |ui: &mut Ui, g: &str, s: &str, id: &'static str, on: bool| { if ui.add_enabled(on, Button::new(format!("{g}   {s}")).frame(false)).clicked() { a = Some(id); ui.close() } };
            if on_item {
                it(ui, ic::ARROW_SQUARE_OUT, "Ouvrir", "open", true);
                ui.separator();
                it(ui, ic::SCISSORS, "Couper", "cut", true);
                it(ui, ic::COPY, "Copier", "copy", true);
                it(ui, ic::PENCIL_SIMPLE, if self.tabs[self.cur].sel.len() > 1 { "Renommer en lot…" } else { "Renommer" }, "rename", true);
                it(ui, ic::LINK, "Copier le chemin", "path-copy", true);
                ui.separator();
                let zip = self.tabs[self.cur].sel.iter().filter_map(|i| self.list.get(*i)).all(|e| !e.dir && kind_icon(&e.path, false) == ic::FILE_ZIP);
                if zip { it(ui, ic::FILE_ZIP, "Extraire ici", "extract", true) } else { it(ui, ic::FILE_ZIP, "Compresser en ZIP", "zip", true) }
                it(ui, ic::LOCK, "Qui l'utilise ?", "users", self.tabs[self.cur].sel.len() == 1);
                ui.separator();
                it(ui, ic::TRASH, "Mettre à la corbeille", "trash", true);
            } else {
                it(ui, ic::FOLDER_PLUS, "Nouveau dossier", "mkdir", true);
                it(ui, ic::CLIPBOARD, "Coller", "paste", !self.sh.clip.lock().unwrap().0.is_empty());
                it(ui, ic::ARROW_COUNTER_CLOCKWISE, "Annuler", "undo", !self.sh.undo.lock().unwrap().is_empty());
                it(ui, ic::TERMINAL_WINDOW, "Ouvrir un terminal ici", "term", true);
                it(ui, ic::EYE, if self.hidden { "Masquer les fichiers cachés" } else { "Afficher les fichiers cachés" }, "hidden", true);
            }
        });
        if let Some(a) = a { self.act(a, &resp.ctx.clone()) }
    }

    fn sidebar(&mut self, ui: &mut Ui, t: &Theme) {
        let cur = self.dir();
        let mut go = None;
        let mut dropped = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut row = |ui: &mut Ui, g: &str, name: &str, p: &Path, bar: Option<f32>| {
            let h = if bar.is_some() { 42.0 } else { 32.0 };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
            let on = ui.ctx().animate_bool_with_time(resp.id.with("on"), cur == p, 0.15);
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.1);
            rr(ui.painter(), r, 10.0, if resp.dnd_hover_payload::<Drag>().is_some() { t.accent.gamma_multiply(0.35) } else { t.raised.gamma_multiply(on.max(hv * 0.6)) });
            if let Some(d) = resp.dnd_release_payload::<Drag>() { dropped = Some((d, p.to_owned())) }
            let y = if bar.is_some() { r.top() + 15.0 } else { r.center().y };
            text(ui.painter(), pos2(r.left() + 18.0, y), Align2::CENTER_CENTER, g, if on > 0.5 { icon_fill(18.0) } else { icon(18.0) }, t.accent);
            text_clip(ui.painter(), pos2(r.left() + 36.0, y), Align2::LEFT_CENTER, name, if on > 0.5 { semi(13.0) } else { regular(13.0) }, t.text, r.width() - 44.0);
            if let Some(f) = bar {
                let b = Rect::from_min_size(pos2(r.left() + 36.0, r.top() + 30.0), vec2(r.width() - 48.0, 4.0));
                rr(ui.painter(), b, 2.0, t.raised);
                rr(ui.painter(), b.with_max_x(lerp(b.left()..=b.right(), f)), 2.0, if f > 0.92 { t.warn } else { t.accent });
            }
            if resp.clicked() { go = Some((p.to_owned(), false)) }
            if resp.middle_clicked() { go = Some((p.to_owned(), true)) }
        };
        let places = [(ic::HOUSE, "Dossier personnel", dirs::home_dir()), (ic::DESKTOP, "Bureau", dirs::desktop_dir()), (ic::DOWNLOAD_SIMPLE, "Téléchargements", dirs::download_dir()), (ic::FILE_TEXT, "Documents", dirs::document_dir()), (ic::IMAGES, "Images", dirs::picture_dir()), (ic::MUSIC_NOTES, "Musique", dirs::audio_dir()), (ic::VIDEO_CAMERA, "Vidéos", dirs::video_dir())];
        for (g, n, p) in &places { if let Some(p) = p && p.is_dir() { row(ui, g, n, p, None) } }
        ui.add_space(12.0);
        if !self.drives.is_empty() { ui.label(RichText::new("  Disques").font(semi(12.0)).color(t.dim)); }
        for (n, p, u, tot) in &self.drives { row(ui, ic::HARD_DRIVE, n, p, Some(*u as f32 / (*tot).max(1) as f32)) }
        if let Some((d, p)) = dropped { self.drop_on(&d, p) }
        if let Some((p, tab)) = go { if tab { self.tabs.push(Tab::new(p)); self.cur = self.tabs.len() - 1; self.load() } else { self.go(p) } }
    }

    fn header(&mut self, ui: &mut Ui, t: &Theme) {
        // Onglets
        if self.tabs.len() > 1 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = ((ui.available_width() - 8.0) / self.tabs.len() as f32 - 4.0).clamp(60.0, 200.0);
                let (mut close, mut pick, mut dropped) = (None, None, None);
                for i in 0..self.tabs.len() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                    let on = ui.ctx().animate_bool_with_time(resp.id, i == self.cur, 0.15);
                    rr(ui.painter(), r, 10.0, t.surface.gamma_multiply(if resp.hovered() { 1.0 } else { 0.5 }).lerp_to_gamma(t.raised, on));
                    let n = self.tabs[i].dir.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned());
                    text_clip(ui.painter(), pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, &n, semi(12.0), t.dim.lerp_to_gamma(t.text, on), w - 42.0);
                    let x = icon_btn(ui, pos2(r.right() - 16.0, r.center().y), 11.0, ic::X, t, ("x", i));
                    if resp.dnd_hover_payload::<Drag>().is_some() { ui.painter().rect_stroke(r, 10.0, Stroke::new(1.5, t.accent), StrokeKind::Inside); }
                    if let Some(d) = resp.dnd_release_payload::<Drag>() { dropped = Some((d, self.tabs[i].dir.clone())) }
                    if x.clicked() || resp.middle_clicked() { close = Some(i) } else if resp.clicked() { pick = Some(i) }
                }
                if let Some((d, p)) = dropped { self.drop_on(&d, p) }
                if let Some(i) = pick { self.cur = i; self.load() }
                if let Some(i) = close { let c = ui.ctx().clone(); self.close_tab(i, &c) }
            });
            ui.add_space(4.0);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let y = r.center().y;
        let (b, f, up) = (icon_btn(ui, pos2(r.left() + 16.0, y), 17.0, ic::ARROW_LEFT, t, "b"), icon_btn(ui, pos2(r.left() + 50.0, y), 17.0, ic::ARROW_RIGHT, t, "f"), icon_btn(ui, pos2(r.left() + 84.0, y), 17.0, ic::ARROW_UP, t, "u"));
        let c = ui.ctx().clone();
        if b.clicked() { self.act("back", &c) } if f.clicked() { self.act("fwd", &c) } if up.clicked() { self.act("up", &c) }
        let small = r.width() < 700.0;
        let tools = r.right() - if small { 106.0 } else { 178.0 };
        let sr = Rect::from_min_max(pos2(tools - if small { 130.0 } else { 230.0 }, r.top()), pos2(tools - 8.0, r.bottom()));
        let pr = Rect::from_min_max(pos2(r.left() + 108.0, r.top()), pos2(sr.left() - 8.0, r.bottom()));
        rr(ui.painter(), pr, 10.0, t.surface);
        // Deux volets : un trait sous le chemin dit lequel reçoit le clavier.
        if self.pair { let k = ui.ctx().animate_bool_with_time(Id::unique(("actif", self.n)), self.active, 0.15); rr(ui.painter(), Rect::from_center_size(pr.center_bottom() + vec2(0.0, 3.0), vec2(pr.width() * k, 2.0)), 1.0, t.accent.gamma_multiply(k)) }
        rr(ui.painter(), sr, 10.0, t.surface);
        // Chemin : fil d'Ariane, ou saisie après clic (Ctrl+L)
        if let Some(mut p) = self.edit_path.take() {
            let id = Id::unique(("chemin", self.n));
            let first = !ui.memory(|m| m.has_focus(id));
            let e = ui.put(pr.shrink2(vec2(12.0, 4.0)), TextEdit::singleline(&mut p).id(id).frame(Frame::NONE).font(regular(13.0)).align(Align2::LEFT_CENTER));
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                let q = PathBuf::from(p.trim().strip_prefix("~").map_or(p.trim().to_owned(), |x| format!("{}{x}", dirs::home_dir().unwrap_or_default().display())));
                if q.is_dir() { self.go(q) } else { self.say("Dossier introuvable", true) }
            } else if !e.lost_focus() && !ui.input(|i| i.key_pressed(Key::Escape)) { if first { e.request_focus() } self.edit_path = Some(p) }
        } else {
            let bg = ui.interact(pr, ui.scope_id().with("fil"), Sense::click());
            if bg.clicked() { self.act("path", &c) }
            let d = self.dir();
            let home = dirs::home_dir().unwrap_or_default();
            let mut parts: Vec<(String, PathBuf)> = vec![];
            for a in d.ancestors() {
                if a == home { parts.push(("Dossier personnel".into(), a.into())); break }
                parts.push((a.file_name().map_or(a.display().to_string(), |n| n.to_string_lossy().into_owned()), a.into()));
            }
            // Les derniers dossiers d'abord : on coupe à gauche si la place manque.
            let (mut x, mut show) = (0.0, vec![]);
            for (n, p) in parts { let w = width(ui.painter(), &n, semi(13.0)).min(220.0) + 26.0; if x + w > pr.width() - 10.0 && !show.is_empty() { break } x += w; show.push((n, p, w)) }
            let mut x = pr.left() + 6.0;
            let last = show.len() - 1;
            let mut go = None;
            for (i, (n, p, w)) in show.into_iter().rev().enumerate() {
                let q = Rect::from_min_size(pos2(x, pr.top() + 5.0), vec2(w - 10.0, 28.0));
                let (resp, h) = hot(ui, q, ("fil", i));
                rr(ui.painter(), q, 10.0, t.raised.gamma_multiply(h));
                text_clip(ui.painter(), q.left_center() + vec2(7.0, 0.0), Align2::LEFT_CENTER, &n, semi(13.0), if i == last { t.text } else { t.dim }, w - 20.0);
                if i < last { text(ui.painter(), pos2(q.right() + 5.0, y), Align2::CENTER_CENTER, ic::CARET_RIGHT, icon(12.0), t.dim); }
                if resp.clicked() { go = Some(p) }
                x += w;
            }
            if let Some(p) = go { self.go(p) }
        }
        text(ui.painter(), pos2(sr.left() + 18.0, y), Align2::CENTER_CENTER, ic::MAGNIFYING_GLASS, icon(14.0), t.dim);
        let id = Id::unique(("filtre", self.n));
        ui.put(Rect::from_min_max(pos2(sr.left() + 32.0, sr.top() + 4.0), sr.max - vec2(8.0, 4.0)), TextEdit::singleline(&mut self.tabs[self.cur].q).id(id).frame(Frame::NONE).font(regular(13.0)).align(Align2::LEFT_CENTER).hint_text(RichText::new("Chercher ici").color(t.dim)));
        if self.focus_q {
            self.focus_q = false;
            ui.memory_mut(|m| m.request_focus(id));
            // Curseur en fin de texte : la première lettre vient d'être ajoutée.
            let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(text::CCursorRange::one(text::CCursor::new(self.tabs[self.cur].q.chars().count()))));
            TextEdit::store_state(ui.ctx(), id, st);
        }
        let mut acts = vec![(if self.grid { ic::LIST } else { ic::SQUARES_FOUR }, "grid"), (ic::COLUMNS, "dual"), (ic::SIDEBAR_SIMPLE, "preview")];
        if !small { acts.splice(1..1, [(ic::FOLDER_PLUS, "mkdir"), (ic::TERMINAL_WINDOW, "term")]); }
        for (i, (g, a)) in acts.into_iter().enumerate() {
            let x = icon_btn(ui, pos2(tools + 16.0 + 36.0 * i as f32, y), 18.0, g, t, a).on_hover_text(match a { "grid" => "Liste ou grille", "mkdir" => "Nouveau dossier (Ctrl+Maj+N)", "term" => "Terminal ici", "dual" => "Deux volets (Ctrl+D)", _ => "Aperçu (Espace)" });
            if x.clicked() { if a == "grid" { self.grid ^= true; self.want = Some("grid") } else { self.act(a, &c) } }
        }
    }

    fn click(&mut self, ui: &Ui, resp: &Response, i: usize) {
        let m = ui.input(|i| i.modifiers);
        let t = &mut self.tabs[self.cur];
        if resp.clicked() {
            if m.shift { let (a, b) = (t.anchor.min(i), t.anchor.max(i)); t.sel = (a..=b).collect() }
            else if m.command { if !t.sel.remove(&i) { t.sel.insert(i); } t.anchor = i }
            else { t.sel = [i].into(); t.anchor = i }
        }
        if resp.secondary_clicked() && !t.sel.contains(&i) { t.sel = [i].into(); t.anchor = i }
        if (resp.double_clicked() || resp.middle_clicked()) && let Some(e) = self.list.get(i).cloned() { self.open(&e, resp.middle_clicked()) }
    }
    fn label(&mut self, ui: &mut Ui, r: Rect, e: &Entry, t: &Theme, center: bool, sub: bool) {
        if let Some((p, name, fresh)) = &mut self.rename && *p == e.path {
            let id = Id::unique(("renommer", self.n));
            let resp = ui.put(r, TextEdit::singleline(name).id(id).font(regular(13.0)).margin(Margin::symmetric(4, 2)));
            if *fresh {
                *fresh = false;
                resp.request_focus();
                // Sélectionne le nom sans l'extension.
                let end = if e.dir { name.chars().count() } else { name.rfind('.').filter(|i| *i > 0).map_or(name.chars().count(), |i| name[..i].chars().count()) };
                let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                st.cursor.set_char_range(Some(text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(end))));
                TextEdit::store_state(ui.ctx(), id, st);
            } else if resp.lost_focus() {
                let (p, name) = (p.clone(), name.clone());
                self.rename = None;
                if !ui.input(|i| i.key_pressed(Key::Escape)) { match ops::rename(&p, &name) { Ok(n) => { if n != p { self.sh.undo.lock().unwrap().push(Undo::Moved(vec![(p, n.clone())])) } self.select = Some(n); self.load() } Err(e) => self.say(e, true) } }
            }
            return;
        }
        if center { text_clip(ui.painter(), r.center(), Align2::CENTER_CENTER, &e.name, regular(12.0), t.text, r.width()); }
        else if sub {
            let d = e.path.parent().and_then(|p| p.strip_prefix(&self.tabs[self.cur].dir).ok()).map(|p| p.display().to_string()).unwrap_or_default();
            let a = text_clip(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &e.name, regular(13.0), t.text, r.width() * 0.6);
            text_clip(ui.painter(), pos2(a.right() + 10.0, r.center().y), Align2::LEFT_CENTER, &d, regular(12.0), t.dim, r.right() - a.right() - 14.0);
        } else { text_clip(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &e.name, regular(13.0), t.text, r.width()); }
    }
    fn body(&mut self, ui: &mut Ui, t: &Theme) {
        let full = ui.available_rect_before_wrap();
        let area = full.with_max_y(full.bottom() - 30.0);
        let bg = ui.interact(area, ui.scope_id().with("fond"), Sense::click());
        if bg.clicked() { self.tabs[self.cur].sel.clear() }
        self.menu(&bg, false);
        let wide = area.width() > 560.0;
        let (cd, cs) = (if wide { 260.0 } else { 90.0 }, 90.0);
        let cols = if self.grid { ((area.width() - 8.0) / 124.0).floor().max(1.0) as usize } else { 1 };
        if self.active { self.keys(ui, cols) }
        let rh = if self.grid { 128.0 } else { 34.0 };
        let top = if self.grid { area.top() } else {
            // En-têtes de tri
            let mut x = [(area.left() + 44.0, "Nom", Sort::Name), (area.right() - cd, "Modifié", Sort::Date), (area.right() - cs, "Taille", Sort::Size)].into_iter().filter(|c| wide || c.2 != Sort::Date);
            for (x, n, k) in &mut x {
                let r = Rect::from_min_size(pos2(x - 8.0, area.top()), vec2(84.0, 26.0));
                let (resp, h) = hot(ui, r, n);
                let a = text(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, n, semi(12.0), t.dim.lerp_to_gamma(t.text, h.max((self.sort == k) as u8 as f32)));
                if self.sort == k { text(ui.painter(), pos2(a.right() + 10.0, r.center().y), Align2::CENTER_CENTER, if self.desc { ic::CARET_DOWN } else { ic::CARET_UP }, icon(12.0), t.accent); }
                if resp.clicked() { if self.sort == k { self.desc ^= true } else { self.sort = k; self.desc = k != Sort::Name } self.refresh() }
            }
            area.top() + 28.0
        };
        let view = Rect::from_min_max(pos2(area.left(), top), area.max);
        let rows = self.list.len().div_ceil(cols);
        let searching = !self.last_q.is_empty();
        if let Some(e) = &self.err { text(ui.painter(), view.center(), Align2::CENTER_CENTER, format!("Impossible de lire ce dossier : {e}"), regular(13.0), t.dim); }
        else if self.list.is_empty() && self.loaded.is_some() {
            text(ui.painter(), view.center() - vec2(0.0, 24.0), Align2::CENTER_CENTER, if searching { ic::MAGNIFYING_GLASS } else { ic::FOLDER_OPEN }, icon(44.0), t.line);
            text(ui.painter(), view.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, if searching { "Rien trouvé ici" } else { "Dossier vide" }, regular(13.0), t.dim);
        }
        let mut u = ui.new_child(UiBuilder::new().max_rect(view).id_salt("vue"));
        let mut sa = ScrollArea::vertical().id_salt((self.cur, &self.tabs[self.cur].dir)).auto_shrink(false);
        if std::mem::take(&mut self.tabs[self.cur].scroll_to) {
            let y = (self.tabs[self.cur].anchor / cols) as f32 * rh;
            let off = u.ctx().data(|d| d.get_temp::<f32>(Id::unique(("defil", self.n)))).unwrap_or(0.0);
            if y < off { sa = sa.vertical_scroll_offset(y) } else if y + rh > off + view.height() { sa = sa.vertical_scroll_offset(y + rh - view.height()) }
        }
        let cut = { let c = self.sh.clip.lock().unwrap(); if c.1 { c.0.iter().cloned().collect() } else { HashSet::new() } };
        let sizes = self.sh.clone();
        let mut dropped = None;
        // Seules les lignes visibles sont construites : un dossier de 100 000 fichiers reste fluide.
        let out = sa.show_viewport(&mut u, |ui, vp| {
            ui.set_height(rows as f32 * rh);
            ui.set_width(ui.available_width());
            let o = ui.max_rect().min;
            let (a, b) = ((vp.top() / rh).floor().max(0.0) as usize, ((vp.bottom() / rh).ceil() as usize).min(rows));
            for i in a * cols..(b * cols).min(self.list.len()) {
                let Some(e) = self.list.get(i).cloned() else { break };
                let on = self.tabs[self.cur].sel.contains(&i);
                let cut = cut.contains(&e.path);
                if self.grid {
                    let cw = view.width() / cols as f32;
                    let r = Rect::from_min_size(o + vec2((i % cols) as f32 * cw + 3.0, (i / cols) as f32 * rh + 3.0), vec2(cw - 6.0, rh - 6.0));
                    let resp = ui.interact(r, ui.scope_id().with(&e.path), Sense::click_and_drag());
                    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
                    let on = on || self.drag_row(&resp, i, &e, &mut dropped);
                    rr(ui.painter(), r, 14.0, if on { t.accent.gamma_multiply(0.22) } else { t.surface.gamma_multiply(h) });
                    let c = pos2(r.center().x, r.top() + 48.0);
                    let tex = (!e.dir && is_image(&e.path)).then(|| self.img.get(&format!("file:{}", e.path.display()), 192)).flatten();
                    if let Some(x) = tex { let s = x.resolution_vec2(); let k = (78.0 / s.y).min((r.width() - 16.0) / s.x).min(1.5); cover(ui.painter(), Rect::from_center_size(c, s * k), 10.0, &x, if cut { 0.4 } else { 1.0 }) }
                    else { text(ui.painter(), c, Align2::CENTER_CENTER, kind_icon(&e.path, e.dir), if e.dir { icon_fill(56.0) } else { icon(44.0) }, if e.dir { t.accent } else { t.dim }.gamma_multiply(if cut { 0.4 } else { 1.0 })); }
                    self.label(ui, Rect::from_min_size(pos2(r.left() + 6.0, r.bottom() - 28.0), vec2(r.width() - 12.0, 24.0)), &e, t, true, false);
                    self.click(ui, &resp, i);
                    self.menu(&resp, true);
                } else {
                    let r = Rect::from_min_size(o + vec2(0.0, i as f32 * rh), vec2(view.width() - 4.0, rh - 2.0));
                    let resp = ui.interact(r, ui.scope_id().with(&e.path), Sense::click_and_drag());
                    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.08);
                    let on = on || self.drag_row(&resp, i, &e, &mut dropped);
                    rr(ui.painter(), r, 10.0, if on { t.accent.gamma_multiply(0.22) } else { t.surface.gamma_multiply(h) });
                    text(ui.painter(), pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, kind_icon(&e.path, e.dir), if e.dir { icon_fill(18.0) } else { icon(18.0) }, if e.dir { t.accent } else { t.dim }.gamma_multiply(if cut { 0.4 } else { 1.0 }));
                    self.label(ui, Rect::from_min_max(pos2(r.left() + 44.0, r.top()), pos2(area.right() - cd - 16.0, r.bottom())), &e, t, false, searching);
                    if wide { text(ui.painter(), pos2(area.right() - cd, r.center().y), Align2::LEFT_CENTER, when(e.at), regular(12.0), t.dim); }
                    let size = if e.dir { sizes.sizes.lock().unwrap().get(&e.path).map(|s| s.0) } else { Some(e.size) };
                    if let Some(n) = size { text(ui.painter(), pos2(area.right() - cs, r.center().y), Align2::LEFT_CENTER, human(n), regular(12.0), t.dim); }
                    self.click(ui, &resp, i);
                    self.menu(&resp, true);
                }
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique(("defil", self.n)), out.state.clamped_offset().y));
        // Déposé sur un dossier, ou dans le vide : le dossier affiché.
        let over = ui.input(|i| i.pointer.interact_pos()).is_some_and(|m| view.contains(m)) && DragAndDrop::has_payload_of_type::<Drag>(ui.ctx());
        if let Some((d, p)) = dropped { self.drop_on(&d, p) }
        else if over && ui.input(|i| i.pointer.any_released()) { if let Some(d) = DragAndDrop::take_payload::<Drag>(ui.ctx()) { let to = self.dir(); self.drop_on(&d, to) } }
        else if over && DragAndDrop::payload::<Drag>(ui.ctx()).is_some_and(|d| d.0.iter().any(|p| p.parent() != Some(&self.tabs[self.cur].dir))) { ui.painter().rect_stroke(view, 12.0, Stroke::new(1.5, t.accent), StrokeKind::Inside); }
        // Barre d'état
        let y = full.bottom() - 13.0;
        let sel = &self.tabs[self.cur].sel;
        let size: u64 = { let c = self.sh.sizes.lock().unwrap(); sel.iter().filter_map(|i| self.list.get(*i)).map(|e| if e.dir { c.get(&e.path).map_or(0, |s| s.0) } else { e.size }).sum() };
        let mut s = format!("{} élément{}", self.list.len(), if self.list.len() > 1 { "s" } else { "" });
        if !sel.is_empty() { s += &format!("   ·   {} sélectionné{}{}", sel.len(), if sel.len() > 1 { "s" } else { "" }, if size > 0 { format!(" ({})", human(size)) } else { String::new() }) }
        text(ui.painter(), pos2(full.left() + 8.0, y), Align2::LEFT_CENTER, s, regular(12.0), t.dim);
        let run = self.jobs.iter().find_map(|j| { let j = j.lock().unwrap(); (!j.done).then(|| (j.label.clone(), j.prog.clone(), j.at)) });
        if let Some((l, g, at)) = run {
            // Les opérations brèves ne font pas clignoter une barre.
            if at.elapsed().as_secs_f32() > 0.25 {
                let (done, tot) = (g.done.load(Relaxed), g.total.load(Relaxed));
                if icon_btn(ui, pos2(full.right() - 12.0, y), 12.0, ic::X, t, "stop").on_hover_text("Arrêter").clicked() { g.cancel.store(true, Relaxed) }
                let b = Rect::from_min_size(pos2(full.right() - 150.0, y - 3.0), vec2(120.0, 6.0));
                rr(ui.painter(), b, 3.0, t.raised);
                let f = if tot > 0 { (done as f32 / tot as f32).min(1.0) } else { 0.0 };
                rr(ui.painter(), b.with_max_x(lerp(b.left()..=b.right(), f)), 3.0, t.accent);
                let rate = if tot > 0 { format!("{l}   {:.0} %   {}/s", f * 100.0, human((done as f32 / at.elapsed().as_secs_f32()) as u64)) } else { format!("{l}…") };
                text(ui.painter(), pos2(b.left() - 10.0, y), Align2::RIGHT_CENTER, rate, semi(12.0), t.accent);
            }
            ui.ctx().request_repaint_after_secs(0.1);
        }
        else if let Some((m, at, bad)) = &self.msg {
            let life = if *bad { 8.0 } else { 3.0 };
            if at.elapsed().as_secs_f32() < life { text_clip(ui.painter(), pos2(full.right() - 8.0, y), Align2::RIGHT_CENTER, m, semi(12.0), if *bad { t.warn } else { t.accent }, full.width() * 0.6); ui.ctx().request_repaint_after_secs(1.0) }
        }
    }
}

impl Pane {
    /// Départ et arrivée d'un glisser. Vrai si la ligne est une cible survolée.
    fn drag_row(&mut self, resp: &Response, i: usize, e: &Entry, out: &mut Option<(Arc<Drag>, PathBuf)>) -> bool {
        if resp.drag_started_by(PointerButton::Primary) {
            if !self.tabs[self.cur].sel.contains(&i) { self.tabs[self.cur].sel = [i].into(); self.tabs[self.cur].anchor = i }
            resp.dnd_set_drag_payload(Drag(self.chosen()));
        }
        if !e.dir { return false }
        if let Some(d) = resp.dnd_release_payload::<Drag>() { *out = Some((d, e.path.clone())) }
        resp.dnd_hover_payload::<Drag>().is_some_and(|d| !d.0.contains(&e.path))
    }
    fn bulk_ui(&mut self, ui: &Ui, t: &Theme) {
        let Some(b) = &mut self.bulk else { return };
        let m = Modal::new(Id::unique("lot")).show(ui, |ui| {
            ui.set_width(620.0);
            ui.label(RichText::new(format!("Renommer {} éléments", b.src.len())).font(semi(15.0)));
            ui.add_space(6.0);
            let mut ch = false;
            let field = |ui: &mut Ui, l: &str, v: &mut String, w: f32| { ui.vertical(|ui| { ui.label(RichText::new(l).font(regular(12.0)).color(t.dim)); ui.add(TextEdit::singleline(v).desired_width(w).margin(Margin::symmetric(10, 8)).background_color(t.raised)) }).inner };
            ui.horizontal(|ui| {
                let r = field(ui, "Rechercher", &mut b.find, 150.0);
                if std::mem::take(&mut b.fresh) { r.request_focus() }
                ch |= r.changed() | field(ui, "Remplacer par", &mut b.rep, 150.0).changed() | field(ui, "Modèle", &mut b.tpl, 190.0).changed();
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Insérer").font(regular(12.0)).color(t.dim));
                for k in ["{nom}", "{n}", "{date}"] { if button(ui, "", k, false, t).clicked() { b.tpl += k; ch = true } }
                ui.label(RichText::new("Compter à partir de").font(regular(12.0)).color(t.dim));
                ch |= ui.add(DragValue::new(&mut b.start).range(0..=99_999)).changed();
            });
            if ch { b.refresh() }
            ui.add_space(6.0);
            ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show_rows(ui, 24.0, b.out.len(), |ui, rows| for i in rows {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                let old = b.out[i].0.file_name().unwrap_or_default().to_string_lossy();
                let bad = b.bad.filter(|x| x.0 == i);
                text_clip(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &old, regular(12.0), t.dim, r.width() / 2.0 - 24.0);
                text(ui.painter(), pos2(r.center().x - 8.0, r.center().y), Align2::CENTER_CENTER, ic::ARROW_RIGHT, icon(12.0), t.dim);
                text_clip(ui.painter(), pos2(r.center().x + 8.0, r.center().y), Align2::LEFT_CENTER, &bad.map_or(b.out[i].1.clone(), |x| format!("{} : {}", b.out[i].1, x.1)), semi(12.0), if bad.is_some() { t.warn } else if b.out[i].1 == old { t.dim } else { t.text }, r.width() / 2.0 - 12.0);
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = ui.add_enabled_ui(b.bad.is_none(), |ui| button(ui, "", "Renommer", true, t).clicked()).inner || (b.bad.is_none() && ui.input(|i| i.key_pressed(Key::Enter)));
                if let Some((i, w)) = b.bad { ui.label(RichText::new(format!("Ligne {} : {w}", i + 1)).color(t.warn)); }
                (ok, button(ui, "", "Annuler", false, t).clicked())
            }).inner
        });
        if m.inner.0 {
            let v = std::mem::take(&mut b.out);
            self.bulk = None;
            match ops::rename_many(&v) { Ok(d) => { self.say(format!("{} élément(s) renommé(s). Ctrl+Z pour revenir.", d.len()), false); if !d.is_empty() { self.sh.undo.lock().unwrap().push(Undo::Moved(d)) } self.load() } Err(e) => self.say(e, true) }
        } else if m.inner.1 || m.should_close() { self.bulk = None }
    }
}

fn drives() -> Vec<(String, PathBuf, u64, u64)> {
    let mut seen = BTreeSet::new();
    let Ok(d) = sysinfo::Disks::new_with_refreshed_list() else { return vec![] };
    let mut v: Vec<_> = d.iter().filter(|d| d.total_space() > 2_000_000_000 && !d.mount_point().starts_with("/boot")).map(|d| {
        let m = d.mount_point().to_owned();
        let n = if m == Path::new("/") { "Système".into() } else { m.file_name().map_or(m.display().to_string(), |n| n.to_string_lossy().into_owned()) };
        (d.name().to_owned(), n, m, d.total_space() - d.available_space(), d.total_space())
    }).collect();
    // Un même volume monté plusieurs fois (sous-volumes btrfs) n'apparaît qu'une fois.
    v.sort_by_key(|d| d.2.as_os_str().len());
    v.into_iter().filter(|d| cfg!(windows) || seen.insert(d.0.clone())).map(|d| (d.1, d.2, d.3, d.4)).collect()
}

impl Pane {
    /// Reçoit ce que les tâches de fond ont produit.
    fn sync(&mut self) {
        let c = self.ctx.clone();
        self.img.poll(&c);
        let got = self.incoming.lock().unwrap().take();
        if let Some((d, r)) = got && d == self.dir() {
            match r { Ok(v) => { self.raw = v; self.err = None } Err(e) => { self.raw.clear(); self.err = Some(e) } }
            self.loaded = Some(d);
            self.refresh();
            self.measure();
        }
        if self.resort.swap(false, Relaxed) && self.sort == Sort::Size { self.refresh() }
        if self.tabs[self.cur].q.trim() != self.last_q { self.tabs[self.cur].sel.clear(); self.refresh() }
        let mut fin = false;
        let mut errs = vec![];
        self.jobs.retain(|j| { let j = j.lock().unwrap(); fin |= j.done; errs.extend(j.error.clone()); !j.done });
        if fin { self.load() }
        for e in errs { self.say(e, true) }
        // Surveillance légère du dossier affiché.
        if self.checked.elapsed().as_secs_f32() > 1.0 {
            self.checked = Instant::now();
            if std::fs::metadata(self.dir()).and_then(|m| m.modified()).ok() != self.stamp { self.load() }
        }
        c.request_repaint_after_secs(1.1);
    }
}

/// Aperçu du fichier choisi, lu en tâche de fond.
#[derive(Default, Clone)]
struct Look { path: PathBuf, text: String, kids: Vec<(String, bool)>, count: usize }
fn look(p: &Path) -> Look {
    let mut l = Look { path: p.into(), ..Default::default() };
    if p.is_dir() {
        let mut v: Vec<(String, bool)> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.file_type().is_ok_and(|t| t.is_dir()))).collect();
        l.count = v.len();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| natural(&crate::index::fold(&a.0), &crate::index::fold(&b.0))));
        v.truncate(40);
        l.kids = v;
    } else if p.is_file() && !is_image(p) {
        use std::io::Read;
        let mut b = vec![];
        if let Ok(f) = std::fs::File::open(p) { let _ = f.take(24_000).read_to_end(&mut b); }
        // Du texte, ou rien : un binaire affiché en vrac n'apprend rien.
        let end = match std::str::from_utf8(&b) { Ok(_) => b.len(), Err(e) if e.error_len().is_none() => e.valid_up_to(), _ => 0 };
        b.truncate(end);
        if !b.contains(&0) { l.text = String::from_utf8(b).unwrap_or_default().replace('\t', "    ") }
    }
    l
}

pub struct Files { s: S, sh: Arc<Common>, panes: Vec<Pane>, cur: usize, keep: bool, look: Look, asked: PathBuf, got: Arc<Mutex<Option<Look>>> }
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Session { panes: Vec<(Vec<PathBuf>, usize)>, cur: usize }
fn session() -> PathBuf { data_dir().join("onglets.json") }

impl Files {
    pub fn new(ctx: &Context, s: &S, arg: &str) -> Files {
        let sh: Arc<Common> = Default::default();
        let (ix, roots, c) = (sh.clone(), s.get().cfg.roots(), ctx.clone());
        spawn("index", move || { let i = Index::build(&roots); *ix.index.lock().unwrap() = Arc::new(i); c.request_repaint(); });
        let mut panes = vec![];
        let mut cur = 0;
        // Sans dossier demandé, on retrouve les onglets de la dernière fois.
        if arg.is_empty() && let Ok(l) = std::fs::read(session()).map_err(|_| ()).and_then(|b| serde_json::from_slice::<Session>(&b).map_err(|_| ())) {
            for (dirs, at) in l.panes.into_iter().take(2) {
                let dirs: Vec<PathBuf> = dirs.into_iter().filter(|d| d.is_dir()).take(40).collect();
                let Some(d) = dirs.get(at).or(dirs.first()) else { continue };
                let mut p = Pane::new(ctx, s, &d.to_string_lossy(), panes.len(), &sh);
                p.cur = at.min(dirs.len() - 1);
                p.tabs = dirs.into_iter().map(Tab::new).collect();
                panes.push(p);
            }
            cur = l.cur.min(panes.len().saturating_sub(1));
        }
        if panes.is_empty() { panes.push(Pane::new(ctx, s, arg, 0, &sh)) }
        Files { s: s.clone(), sh, panes, cur, keep: arg.is_empty(), look: Look::default(), asked: PathBuf::new(), got: Default::default() }
    }
    fn pref(&self, f: impl FnOnce(&mut Config)) { let c = { let mut d = self.s.get(); f(&mut d.cfg); d.cfg.clone() }; save_config(&c) }
    fn preview(&mut self, ui: &mut Ui, t: &Theme) {
        let p = &mut self.panes[self.cur];
        let sel = &p.tabs[p.cur].sel;
        let e = if sel.len() == 1 { sel.first().and_then(|i| p.list.get(*i)).cloned() } else { None };
        let r = ui.available_rect_before_wrap();
        rr(ui.painter(), r, 14.0, t.surface);
        let Some(e) = e else { text(ui.painter(), r.center(), Align2::CENTER_CENTER, if sel.is_empty() { "Choisis un fichier".to_owned() } else { format!("{} éléments", sel.len()) }, regular(13.0), t.dim); return };
        if self.asked != e.path {
            self.asked = e.path.clone();
            let (g, c, q) = (self.got.clone(), ui.ctx().clone(), e.path.clone());
            spawn("apercu", move || { let l = look(&q); *g.lock().unwrap() = Some(l); c.request_repaint(); });
        }
        if let Some(l) = self.got.lock().unwrap().take() && l.path == self.asked { self.look = l }
        let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink(14.0)));
        u.set_clip_rect(r);
        ScrollArea::vertical().id_salt(&e.path).auto_shrink(false).show(&mut u, |ui| {
            let w = ui.available_width();
            let tex = is_image(&e.path).then(|| p.img.get(&format!("file:{}", e.path.display()), 720)).flatten();
            let h = tex.as_ref().map_or(96.0, |x| { let s = x.resolution_vec2(); (w * s.y / s.x).min(340.0) });
            let (q, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            match &tex { Some(x) => { let s = x.resolution_vec2(); let k = (q.width() / s.x).min(q.height() / s.y); cover(ui.painter(), Rect::from_center_size(q.center(), s * k), 10.0, x, 1.0) } None => { text(ui.painter(), q.center(), Align2::CENTER_CENTER, kind_icon(&e.path, e.dir), if e.dir { icon_fill(56.0) } else { icon(56.0) }, if e.dir { t.accent } else { t.dim }); } }
            ui.add_space(8.0);
            ui.add(Label::new(RichText::new(&e.name).font(semi(15.0))).wrap());
            let size = if e.dir { self.sh.sizes.lock().unwrap().get(&e.path).map(|s| s.0) } else { Some(e.size) };
            let mut facts = vec![];
            if let Some(n) = size { facts.push(human(n)) }
            let ready = self.look.path == e.path;
            if e.dir && ready { facts.push(format!("{} élément(s)", self.look.count)) }
            if let Some(x) = &tex && x.resolution_vec2().max_elem() < 700.0 { let s = x.resolution_vec2(); facts.push(format!("{} × {}", s.x, s.y)) }
            ui.label(RichText::new(facts.join("   ·   ")).font(regular(12.0)).color(t.dim));
            ui.label(RichText::new(when(e.at)).font(regular(12.0)).color(t.dim));
            if !ready { return }
            ui.add_space(8.0);
            if !self.look.text.is_empty() { ui.add(Label::new(RichText::new(&self.look.text).font(FontId::monospace(11.5)).color(t.text)).wrap().selectable(true)); }
            for (n, d) in &self.look.kids { ui.label(RichText::new(format!("{}  {n}", if *d { ic::FOLDER } else { ic::FILE })).font(regular(12.0)).color(if *d { t.text } else { t.dim })); }
        });
    }
}

impl Tool for Files {
    fn close(&mut self) {
        // Une fenêtre ouverte sur un dossier précis ne remplace pas la session habituelle.
        if self.keep { save(&session(), &Session { panes: self.panes.iter().map(|p| (p.tabs.iter().map(|t| t.dir.clone()).collect(), p.cur)).collect(), cur: self.cur }) }
        for p in &self.panes { p.nav.fetch_add(1, Relaxed); }
    }
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        let c = ui.ctx().clone();
        for p in &mut self.panes { p.sync() }
        self.cur = self.cur.min(self.panes.len() - 1);
        let drop: Vec<PathBuf> = c.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if c.input(|i| i.key_pressed(Key::F6)) { self.cur = (self.cur + 1) % self.panes.len() }
        let act = &mut self.panes[self.cur];
        if !drop.is_empty() { let d = act.dir(); act.bring(drop, false, d) }
        if c.input(|i| i.pointer.button_pressed(PointerButton::Extra1)) { act.hist(true) }
        if c.input(|i| i.pointer.button_pressed(PointerButton::Extra2)) { act.hist(false) }
        Panel::left("lieux").exact_size(212.0).resizable(false).show_separator_line(false).frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(10))).show(ui, |ui| { ScrollArea::vertical().show(ui, |ui| act.sidebar(ui, &t)); });
        if self.s.get().cfg.files_preview { Panel::right("apercu").exact_size(300.0).resizable(false).show_separator_line(false).frame(Frame::NONE.fill(t.bg).inner_margin(Margin { left: 0, right: 12, top: 10, bottom: 10 })).show(ui, |ui| self.preview(ui, &t)); }
        CentralPanel::default().frame(Frame::NONE.fill(t.bg).inner_margin(Margin { left: 4, right: 12, top: 10, bottom: 6 })).show(ui, |ui| {
            let full = ui.available_rect_before_wrap();
            let n = self.panes.len();
            let w = (full.width() - 16.0 * (n - 1) as f32) / n as f32;
            if let Some(m) = c.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()) && n > 1 && full.contains(m) && c.layer_id_at(m).is_none_or(|l| l.order == Order::Background) { self.cur = if m.x > full.center().x { 1 } else { 0 } }
            for i in 0..n {
                let r = Rect::from_min_size(pos2(full.left() + i as f32 * (w + 16.0), full.top()), vec2(w, full.height()));
                let mut u = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("volet", i)));
                u.set_clip_rect(r.expand(3.0));
                (self.panes[i].active, self.panes[i].pair) = (i == self.cur, n > 1);
                self.panes[i].header(&mut u, &t);
                u.add_space(6.0);
                self.panes[i].body(&mut u, &t);
                self.panes[i].bulk_ui(ui, &t);
            }
        });
        // Étiquette qui suit le curseur pendant un glisser.
        if let Some(d) = DragAndDrop::payload::<Drag>(&c) && let Some(m) = c.input(|i| i.pointer.interact_pos()) {
            let l = format!("{} {}", if c.input(|i| i.modifiers.command) { "Copier" } else { "Déposer" }, if let [p] = &d.0[..] { p.file_name().unwrap_or_default().to_string_lossy().chars().take(40).collect() } else { format!("{} éléments", d.0.len()) });
            let p = c.layer_painter(LayerId::new(Order::Tooltip, Id::unique("glisse")));
            let w = width(&p, &l, semi(12.0)) + 24.0;
            let r = Rect::from_min_size(m + vec2(14.0, 10.0), vec2(w, 30.0));
            rr(&p, r, 10.0, t.accent);
            text(&p, r.center(), Align2::CENTER_CENTER, l, semi(12.0), t.on_accent);
            c.request_repaint();
        }
        match self.panes[self.cur].want.take() {
            Some("dual") => {
                if self.panes.len() > 1 { let p = &self.panes[1 - self.cur]; if p.jobs.is_empty() { self.panes.remove(1 - self.cur); self.panes[0].n = 0; self.cur = 0 } else { self.panes[self.cur].say("L'autre volet travaille encore", true) } }
                else { let d = self.panes[0].dir(); let mut p = Pane::new(&c, &self.s, &d.to_string_lossy(), 1, &self.sh); p.grid = self.panes[0].grid; self.panes.push(p); self.cur = 1 }
            }
            Some("preview") => self.pref(|c| c.files_preview ^= true),
            Some("grid") => { let g = self.panes[self.cur].grid; self.pref(|c| c.files_grid = g) }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tri_naturel() {
        let mut v = ["img10", "Img2", "été", "eta", "img1", "img01"];
        v.sort_by(|a, b| natural(&crate::index::fold(a), &crate::index::fold(b)));
        assert_eq!(v, ["eta", "été", "img01", "img1", "Img2", "img10"]);
    }
}
