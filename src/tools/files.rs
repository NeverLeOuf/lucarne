//! Fichiers : deux volets, onglets, aperçu, tailles de dossiers, corbeille, annulation. Rien de bloquant.
mod sheets;
use super::{
    Job, JobRef, Tool, elems,
    ops::{self, Clash, Prog, Undo},
    plain, theme,
};
use crate::{
    errand::Errand,
    icons as ic,
    index::{Index, Kind},
    services::*,
    state::*,
    sys::desk::{self, Clip},
    theme::{Theme, *},
    ui::*,
};
use egui::*;
use sheets::{Bin, Item, Sheet};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Instant, SystemTime},
};

#[derive(Clone, Debug)]
struct Entry {
    path: PathBuf,
    name: String,
    key: String,
    dir: bool,
    size: u64,
    at: Option<SystemTime>,
}

struct Tab {
    dir: PathBuf,
    back: Vec<PathBuf>,
    fwd: Vec<PathBuf>,
    q: String,
    sel: BTreeSet<usize>,
    anchor: usize,
    scroll_to: bool,
}
impl Tab {
    fn new(d: PathBuf) -> Tab {
        Tab {
            dir: d,
            back: vec![],
            fwd: vec![],
            q: String::new(),
            sel: BTreeSet::new(),
            anchor: 0,
            scroll_to: false,
        }
    }
}

/// « déplacé », « déplacés ».
fn past(s: &str, n: usize) -> String {
    format!("{s}{}", if n > 1 { "s" } else { "" })
}
/// Dossier surveillé et sa date à la dernière lecture.
type Eye = Arc<Mutex<(PathBuf, Option<SystemTime>)>>;
/// Trouvés dans les sous-dossiers : où, pour quelle frappe, et quoi.
type Deep = (PathBuf, String, Vec<Arc<Entry>>);
type Listing = Arc<Mutex<Option<(PathBuf, Result<Vec<Arc<Entry>>, String>)>>>;
/// Ce que les deux volets partagent.
#[derive(Default)]
struct Common {
    clip: Mutex<(Vec<PathBuf>, bool)>,
    undo: Mutex<Vec<Undo>>,
    sizes: Mutex<HashMap<PathBuf, (u64, Instant)>>,
    index: Mutex<Option<(Arc<Index>, Instant)>>,
    drives: Mutex<Vec<Drive>>,
    places: Mutex<Vec<Place>>,
    stale: AtomicBool,
}
impl Common {
    /// L'index du disque, lu à la première recherche seulement : ouvrir un dossier ne coûte que ce dossier.
    fn index(&self, roots: &[PathBuf]) -> Arc<Index> {
        let mut g = self.index.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((i, at)) = &*g
            && at.elapsed().as_secs() < 120
        {
            return i.clone();
        }
        // Celui que la barre garde sur disque, remis à jour, plutôt qu'une lecture complète.
        let i = Arc::new(Index::fresh(g.as_ref().map(|x| &*x.0), roots));
        *g = Some((i.clone(), Instant::now()));
        i
    }
}
/// Un disque de la barre latérale. Sans `at`, il est branché mais pas encore ouvert.
#[derive(Clone)]
struct Drive {
    name: String,
    at: Option<PathBuf>,
    used: u64,
    total: u64,
    dev: String,
    out: bool,
}
/// Ce qu'une tâche de fond rapporte au volet qui l'a lancée.
enum News {
    Stale(PathBuf),
    Paste(Clip, PathBuf),
    Made(PathBuf),
    Say(String, bool),
    Go(PathBuf),
    Bin(Result<Vec<Item>, String>),
    #[cfg_attr(windows, allow(dead_code))]
    With(PathBuf, String, Vec<App>, Vec<App>),
}
/// Fichiers en cours de glisser-déposer.
struct Drag(Vec<PathBuf>);
struct Bulk {
    src: Vec<PathBuf>,
    find: String,
    rep: String,
    tpl: String,
    start: usize,
    out: Vec<(PathBuf, String)>,
    bad: Option<(usize, &'static str)>,
    fresh: bool,
}
impl Bulk {
    fn refresh(&mut self) {
        let w = (self.start + self.src.len()).to_string().len();
        self.out = self
            .src
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    p.clone(),
                    ops::pattern(p, &self.find, &self.rep, &self.tpl, self.start + i, w),
                )
            })
            .collect();
        self.bad = ops::check(&self.out);
    }
}

struct Pane {
    n: usize,
    active: bool,
    pair: bool,
    sh: Arc<Common>,
    nav: Arc<AtomicU64>,
    resort: Arc<AtomicBool>,
    bulk: Option<Bulk>,
    want: Option<&'static str>,
    s: S,
    ctx: Context,
    img: Images,
    tabs: Vec<Tab>,
    cur: usize,
    list: Vec<Arc<Entry>>,
    raw: Vec<Arc<Entry>>,
    err: Option<String>,
    loaded: Option<PathBuf>,
    eye: Eye,
    incoming: Listing,
    deep: Latest<Deep>,
    found: Deep,
    news: Arc<Mutex<Vec<News>>>,
    sheet: Option<Sheet>,
    bin: Option<Bin>,
    band: Option<(Pos2, BTreeSet<usize>)>,
    scroll: Option<f32>,
    eject: Option<Drive>,
    select: Option<PathBuf>,
    grid: bool,
    hidden: bool,
    sort: Sort,
    desc: bool,
    rename: Option<(PathBuf, String, bool)>,
    edit_path: Option<String>,
    jobs: Vec<JobRef>,
    msg: Option<(String, Instant, bool)>,
    regret: bool, // ce message parle d'une chose qui s'annule
    last_q: String,
    focus_q: bool,
}

fn entry(path: PathBuf, name: String) -> Arc<Entry> {
    let m = std::fs::metadata(&path).ok(); // suit les liens
    Arc::new(Entry {
        key: crate::index::fold(&name),
        name,
        dir: m.as_ref().is_some_and(|m| m.is_dir()),
        size: m.as_ref().map_or(0, |m| m.len()),
        at: m.and_then(|m| m.modified().ok()),
        path,
    })
}
fn stamp(d: &Path) -> Option<SystemTime> {
    std::fs::metadata(d).and_then(|m| m.modified()).ok()
}
fn read(dir: &Path) -> Result<Vec<Arc<Entry>>, String> {
    use rayon::prelude::*;
    let v: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| plain(&e))?
        .flatten()
        .collect();
    Ok(v.into_par_iter()
        .map(|e| entry(e.path(), e.file_name().to_string_lossy().into_owned()))
        .collect())
}
/// Tri naturel : « img2 » avant « img10 ».
pub(super) fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    // Un nombre sans ses zéros de tête, et où il finit.
    let number = |s: &[u8], mut i: usize| {
        while s.get(i) == Some(&b'0') {
            i += 1
        }
        let from = i;
        while s.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1
        }
        (from, i)
    };
    while let (Some(c), Some(d)) = (x.get(i), y.get(j)) {
        if c.is_ascii_digit() && d.is_ascii_digit() {
            let ((m, e), (n, f)) = (number(x, i), number(y, j));
            let o = (e - m).cmp(&(f - n)).then_with(|| x[m..e].cmp(&y[n..f]));
            if o.is_ne() {
                return o;
            }
            (i, j) = (e, f);
        } else {
            if c != d {
                return c.cmp(d);
            }
            (i, j) = (i + 1, j + 1);
        }
    }
    (x.len() - i)
        .min(1)
        .cmp(&(y.len() - j).min(1))
        .then_with(|| a.cmp(b))
}
fn when(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let d: chrono::DateTime<chrono::Local> = t.into();
    let n = chrono::Local::now();
    use chrono::Datelike;
    const M: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    let m = M[d.month0() as usize];
    match (n.date_naive() - d.date_naive()).num_days() {
        0 => d.format("aujourd'hui, %H:%M").to_string(),
        1 => d.format("hier, %H:%M").to_string(),
        _ if d.year() == n.year() => format!("{} {m}, {}", d.day(), d.format("%H:%M")),
        _ => format!("{} {m} {}", d.day(), d.year()),
    }
}
fn is_image(p: &Path) -> bool {
    kind_icon(p, false) == ic::FILE_IMAGE
}

impl Pane {
    fn new(ctx: &Context, s: &S, arg: &str, n: usize, sh: &Arc<Common>) -> Pane {
        let p = if arg.is_empty() {
            dirs::home_dir().unwrap_or_default()
        } else {
            PathBuf::from(arg)
        };
        let p = std::path::absolute(&p).unwrap_or(p);
        let (dir, select) = if there(&p) != Some(false) {
            (p, None)
        } else {
            (
                p.parent().map(Path::to_owned).unwrap_or_else(|| "/".into()),
                Some(p),
            )
        };
        let (grid, hidden, by) = {
            let c = &s.get().cfg;
            (c.files_grid, c.files_hidden, c.files_sort)
        };
        let mut f = Pane {
            n,
            active: true,
            pair: false,
            sh: sh.clone(),
            nav: Default::default(),
            resort: Default::default(),
            bulk: None,
            want: None,
            s: s.clone(),
            ctx: ctx.clone(),
            img: Images::new(ctx),
            tabs: vec![Tab::new(dir)],
            cur: 0,
            list: vec![],
            raw: vec![],
            err: None,
            loaded: None,
            eye: Default::default(),
            incoming: Default::default(),
            deep: Latest::new(ctx),
            found: Default::default(),
            news: Default::default(),
            sheet: None,
            bin: None,
            band: None,
            scroll: None,
            eject: None,
            select,
            grid,
            hidden,
            sort: by.by,
            desc: by.desc,
            rename: None,
            edit_path: None,
            jobs: vec![],
            msg: None,
            regret: false,
            last_q: String::new(),
            focus_q: false,
        };
        f.load();
        // Un dossier qui change ailleurs se met à jour ici. À part : un disque réseau muet ne fige pas la fenêtre.
        let (eye, news, c) = (Arc::downgrade(&f.eye), f.news.clone(), ctx.clone());
        spawn("veille", move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Some(eye) = eye.upgrade() else { return };
                let (d, at) = eye.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if !d.as_os_str().is_empty() && stamp(&d) != at {
                    news.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(News::Stale(d));
                    c.request_repaint()
                }
            }
        });
        f
    }
    fn dir(&self) -> PathBuf {
        self.tabs[self.cur].dir.clone()
    }
    /// Fait un travail à côté, puis en rend compte au volet.
    /// Confie des fichiers à la barre, et dit ce qu'elle en a fait.
    fn errand(&self, e: Errand) {
        if matches!(&e, Errand::Keep(v) | Errand::Phone(v) if v.is_empty()) {
            return;
        }
        self.later("encoche", move || {
            Some(match crate::errand::ask(e) {
                Ok(t) => News::Say(t, false),
                Err(t) => News::Say(t, true),
            })
        })
    }
    /// Au survol d'un fichier : l'envoyer au téléphone, ou le garder dans l'encoche. Pris dans une sélection, il l'emmène.
    fn quick(&self, ui: &Ui, resp: &Response, i: usize, e: &Entry, right: Pos2, t: &Theme) {
        if !resp.contains_pointer()
            || self.rename.is_some()
            || DragAndDrop::has_any_payload(ui.ctx())
            || ui.input(|i| i.pointer.primary_down() && i.pointer.is_decidedly_dragging())
        {
            return;
        }
        let v = || {
            if self.tabs[self.cur].sel.contains(&i) {
                self.chosen()
            } else {
                vec![e.path.clone()]
            }
        };
        type Make = fn(Vec<PathBuf>) -> Errand;
        let two: [(&str, &str, Make); 2] = [
            (
                ic::TRAY,
                "Mettre dans la réserve de l'encoche",
                Errand::Keep,
            ),
            (
                ic::DEVICE_MOBILE,
                "Envoyer sur mon téléphone",
                Errand::Phone,
            ),
        ];
        for (k, (g, tip, make)) in two.into_iter().enumerate() {
            let c = right - vec2(12.0 + k as f32 * 32.0, 0.0);
            rr(
                ui.painter(),
                Rect::from_center_size(c, Vec2::splat(28.0)),
                FULL,
                t.surface,
            );
            if icon_btn(ui, c, 14.0, g, t, ("encoche", k, &e.path))
                .on_hover_text(tip)
                .clicked()
            {
                self.errand(make(v()))
            }
        }
    }
    fn later(&self, name: &str, f: impl FnOnce() -> Option<News> + Send + 'static) {
        let (n, c) = (self.news.clone(), self.ctx.clone());
        spawn(name, move || {
            if let Some(x) = f() {
                n.lock().unwrap_or_else(|e| e.into_inner()).push(x);
                c.request_repaint()
            }
        });
    }
    fn load(&mut self) {
        self.band = None;
        self.nav.fetch_add(1, Relaxed); // arrête le calcul des tailles du dossier précédent
        let (d, slot, c, eye) = (
            self.dir(),
            self.incoming.clone(),
            self.ctx.clone(),
            self.eye.clone(),
        );
        *eye.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        // Lecture en tâche de fond : un disque lent ne fige jamais la fenêtre.
        spawn("lecture", move || {
            let at = stamp(&d);
            let r = read(&d);
            *eye.lock().unwrap_or_else(|e| e.into_inner()) = (d.clone(), at);
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((d, r));
            c.request_repaint();
        });
    }
    fn go(&mut self, d: PathBuf) {
        self.bin = None;
        let t = &mut self.tabs[self.cur];
        if t.dir == d {
            return;
        }
        let old = std::mem::replace(&mut t.dir, d);
        t.back.push(old.clone());
        t.fwd.clear();
        t.q.clear();
        t.sel.clear();
        if self.tabs[self.cur].dir.as_path() == old.parent().unwrap_or(Path::new("")) {
            self.select = Some(old)
        }
        self.load();
    }
    fn hist(&mut self, back: bool) {
        let t = &mut self.tabs[self.cur];
        let Some(d) = (if back { t.back.pop() } else { t.fwd.pop() }) else {
            return;
        };
        let old = std::mem::replace(&mut t.dir, d);
        if back {
            t.fwd.push(old)
        } else {
            t.back.push(old)
        }
        t.q.clear();
        t.sel.clear();
        self.load();
    }
    fn open(&mut self, e: &Entry, tab: bool) {
        if e.dir {
            if tab {
                self.tabs.insert(self.cur + 1, Tab::new(e.path.clone()));
                self.cur += 1;
                self.load()
            } else {
                self.go(e.path.clone())
            }
        } else {
            // Nos Photos, sauf si une autre application a été choisie pour ce type d'image.
            let r = if is_image(&e.path) && !desk::chose(&e.path) {
                tool(&["photos".into(), e.path.to_string_lossy().into_owned()])
            } else {
                crate::sys::open(&e.path)
            };
            if let Err(e) = r {
                self.say(e, true)
            }
        }
    }
    fn say(&mut self, m: impl Into<String>, bad: bool) {
        self.msg = Some((m.into(), Instant::now(), bad));
        self.regret = false
    }
    fn refresh(&mut self) {
        let q = self.tabs[self.cur].q.trim().to_owned();
        if !q.is_empty() {
            let (sh, roots, d) = (self.sh.clone(), self.s.get().cfg.roots(), self.dir());
            self.deep.ask(move || {
                let hits = sh
                    .index(&roots)
                    .search(&q, Kind::All, Some(&d), 400, &|_| 0);
                // Ceux du dossier affiché sont déjà là, lus à l'instant.
                let v = hits
                    .into_iter()
                    .filter(|h| h.path.parent() != Some(&d) && h.path.symlink_metadata().is_ok())
                    .map(|h| entry(h.path, h.name))
                    .collect();
                (d, q, v)
            });
        }
        self.show();
    }
    /// Range ce qu'on connaît déjà. Ce que donnent les sous-dossiers s'ajoute en arrivant.
    fn show(&mut self) {
        let (tab, q) = (
            &self.tabs[self.cur],
            self.tabs[self.cur].q.trim().to_owned(),
        );
        let keep: HashSet<PathBuf> = tab
            .sel
            .iter()
            .filter_map(|i| self.list.get(*i))
            .map(|e| e.path.clone())
            .chain(self.select.clone())
            .collect();
        self.list = if q.is_empty() {
            use rayon::prelude::*;
            let mut v: Vec<Arc<Entry>> = self
                .raw
                .iter()
                .filter(|e| self.hidden || !e.name.starts_with('.'))
                .cloned()
                .collect();
            let sizes = if self.sort == Sort::Size {
                self.sh
                    .sizes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
            } else {
                HashMap::new()
            };
            let size = |e: &Entry| {
                if e.dir {
                    sizes.get(&e.path).map_or(0, |s| s.0)
                } else {
                    e.size
                }
            };
            v.par_sort_by(|a, b| {
                b.dir.cmp(&a.dir).then_with(|| {
                    let o = match self.sort {
                        Sort::Name => natural(&a.key, &b.key).then_with(|| a.name.cmp(&b.name)),
                        Sort::Size => size(a).cmp(&size(b)),
                        Sort::Date => a.at.cmp(&b.at),
                    };
                    if self.desc { o.reverse() } else { o }
                })
            });
            v
        } else {
            // Le dossier affiché d'abord, puis ses sous-dossiers grâce à l'index.
            let f = crate::index::fold(&q);
            let mut v: Vec<Arc<Entry>> = self
                .raw
                .iter()
                .filter(|e| e.key.contains(&f))
                .cloned()
                .collect();
            // En attendant la réponse, ce qui convient encore de la frappe d'avant.
            let (d, was, more) = &self.found;
            if *d == tab.dir {
                v.extend(
                    more.iter()
                        .filter(|e| *was == q || e.key.contains(&f))
                        .cloned(),
                )
            }
            v
        };
        let t = &mut self.tabs[self.cur];
        t.sel = self
            .list
            .iter()
            .enumerate()
            .filter(|(_, e)| keep.contains(&e.path))
            .map(|(i, _)| i)
            .collect();
        if self.select.take().is_some()
            && let Some(i) = t.sel.first()
        {
            t.anchor = *i;
            t.scroll_to = true
        }
        self.last_q = q;
    }
    fn chosen(&self) -> Vec<PathBuf> {
        self.tabs[self.cur]
            .sel
            .iter()
            .filter_map(|i| self.list.get(*i))
            .map(|e| e.path.clone())
            .collect()
    }
    /// Lance une opération en tâche de fond. Elle rend de quoi l'annuler, et ses erreurs éventuelles.
    fn job(
        &mut self,
        label: String,
        said: String,
        f: impl FnOnce(&Prog) -> (Option<Undo>, Vec<String>) + Send + 'static,
    ) {
        let prog = Arc::new(Prog::default());
        let j: JobRef = Arc::new(Mutex::new(Job {
            label,
            said,
            prog: prog.clone(),
            ..Default::default()
        }));
        self.jobs.push(j.clone());
        let (c, sh) = (self.ctx.clone(), self.sh.clone());
        spawn("operation", move || {
            let (u, e) = f(&prog);
            let back = u.is_some();
            if let Some(u) = u {
                let mut l = sh.undo.lock().unwrap_or_else(|e| e.into_inner());
                l.push(u);
                if l.len() > 50 {
                    l.remove(0);
                }
            }
            let mut j = j.lock().unwrap_or_else(|e| e.into_inner());
            (j.done, j.back) = (true, back);
            j.error = (!e.is_empty()).then(|| e.join(" ; "));
            c.request_repaint();
        });
    }
    /// Ce que le bureau a copié passe d'abord : il peut venir de Dolphin ou d'un navigateur.
    fn paste(&mut self) {
        let (own, d) = (
            self.sh
                .clip
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            self.dir(),
        );
        self.later("coller", move || {
            let c = match desk::clip_get() {
                Clip::Files(v, cut) => {
                    let cut = cut || (own.1 && v == own.0);
                    Clip::Files(v, cut)
                }
                Clip::Unknown => Clip::Files(own.0, own.1),
                c => c,
            };
            if let Clip::Image(b) = &c {
                return Some(match keep_image(&d, b) {
                    Ok(p) => News::Made(p),
                    Err(e) => News::Say(e, true),
                });
            }
            Some(News::Paste(c, d))
        });
    }
    /// Demande quoi faire si des noms sont déjà pris ; sinon commence tout de suite.
    fn bring(&mut self, src: Vec<PathBuf>, mv: bool, d: PathBuf) {
        let n = src.len();
        let src: Vec<PathBuf> = src
            .into_iter()
            .filter(|p| p.symlink_metadata().is_ok())
            .collect();
        if src.is_empty() {
            if n > 0 {
                self.say("Ces fichiers ne sont plus là où ils étaient", true)
            }
            return;
        }
        let taken = ops::clashes(&src, &d);
        if taken.is_empty() {
            self.start(src, mv, d, Clash::Both)
        } else {
            self.sheet = Some(Sheet::Clash { src, mv, d, taken })
        }
    }
    fn start(&mut self, src: Vec<PathBuf>, mv: bool, d: PathBuf, how: Clash) {
        if mv {
            let mut c = self.sh.clip.lock().unwrap_or_else(|e| e.into_inner());
            if c.0 == src {
                *c = Default::default()
            }
        }
        self.job(
            format!(
                "{} de {}",
                if mv { "Déplacement" } else { "Copie" },
                elems(src.len())
            ),
            format!(
                "{} {} ici",
                elems(src.len()),
                past(if mv { "déplacé" } else { "copié" }, src.len())
            ),
            move |g| {
                // Un déplacement sur le même disque est instantané : rien à mesurer.
                if !mv || src.iter().any(|p| !crate::sys::probe::same_disk(p, &d)) {
                    g.total.store(
                        src.iter()
                            .map(|p| ops::weight(p, &|| g.cancel.load(Relaxed)))
                            .sum(),
                        Relaxed,
                    )
                }
                ops::bring(&src, &d, mv, how, &ops::to_bin, g)
            },
        );
    }
    /// Dépose ce qui a été glissé. Même disque : déplace ; autre disque ou Ctrl : copie, comme l'Explorateur.
    fn drop_on(&mut self, d: &Drag, to: PathBuf) {
        let copy = self.ctx.input(|i| i.modifiers.command);
        let v: Vec<PathBuf> =
            d.0.iter()
                .filter(|p| **p != to && (copy || p.parent() != Some(&to)))
                .cloned()
                .collect();
        let mv = !copy && v.iter().all(|p| crate::sys::probe::same_disk(p, &to));
        self.bring(v, mv, to);
    }
    fn trash(&mut self) {
        self.discard(self.chosen())
    }
    fn discard(&mut self, v: Vec<PathBuf>) {
        if v.is_empty() {
            return;
        }
        self.job(
            format!("{} vers la corbeille", elems(v.len())),
            format!("{} à la corbeille", elems(v.len())),
            move |_| {
                let at = chrono::Utc::now().timestamp();
                let r = trash::delete_all(&v);
                // Même après un échec partiel, ce qui est parti doit pouvoir revenir.
                let gone: Vec<PathBuf> = v
                    .into_iter()
                    .filter(|p| p.symlink_metadata().is_err())
                    .collect();
                (
                    (!gone.is_empty()).then_some(Undo::Trashed(gone, at)),
                    r.err().map(|e| e.to_string()).into_iter().collect(),
                )
            },
        );
    }
    fn undo(&mut self) {
        let Some(u) = self.sh.undo.lock().unwrap_or_else(|e| e.into_inner()).pop() else {
            self.say("Rien à annuler", false);
            return;
        };
        self.job("Annulation".into(), u.label().into(), move |g| {
            (None, u.run(g).err().into_iter().collect())
        });
    }
    fn archive(&mut self, extract: bool) {
        let (v, d) = (self.chosen(), self.dir());
        if v.is_empty() {
            return;
        }
        self.job(
            if extract { "Extraction" } else { "Compression" }.into(),
            if extract {
                "Extrait ici"
            } else {
                "Compressé ici"
            }
            .into(),
            move |g| {
                let (mut made, mut errs) = (vec![], vec![]);
                if extract {
                    for p in &v {
                        match ops::extract(p, g) {
                            Ok(p) => made.push(p),
                            Err(e) => errs.push(e),
                        }
                    }
                } else {
                    match ops::compress(&v, &d, g) {
                        Ok(p) => made.push(p),
                        Err(e) => errs.push(e),
                    }
                }
                ((!made.is_empty()).then_some(Undo::Made(made)), errs)
            },
        );
    }
    /// Calcule la taille des dossiers affichés, un par un, sans gêner le reste.
    fn measure(&mut self) {
        if !self.s.get().cfg.files_sizes {
            return;
        }
        let dirs: Vec<PathBuf> = {
            let c = self.sh.sizes.lock().unwrap_or_else(|e| e.into_inner());
            self.raw
                .iter()
                .filter(|e| e.dir && c.get(&e.path).is_none_or(|s| s.1.elapsed().as_secs() > 60))
                .map(|e| e.path.clone())
                .collect()
        };
        if dirs.is_empty() {
            return;
        }
        let (sh, nav, me, c, rs) = (
            self.sh.clone(),
            self.nav.clone(),
            self.nav.load(Relaxed),
            self.ctx.clone(),
            self.resort.clone(),
        );
        spawn("tailles", move || {
            static POOL: std::sync::OnceLock<Option<rayon::ThreadPool>> =
                std::sync::OnceLock::new();
            let Some(pool) =
                POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(4).build().ok())
            else {
                return;
            };
            let stop = || nav.load(Relaxed) != me;
            for d in dirs {
                let n = pool.install(|| ops::weight(&d, &stop));
                if stop() {
                    return;
                }
                let mut m = sh.sizes.lock().unwrap_or_else(|e| e.into_inner());
                if m.len() > 20_000 {
                    m.clear()
                }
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
            Ok(()) => self.made(p, true),
            Err(e) => self.say(plain(&e), true),
        }
    }
    fn new_file(&mut self) {
        let p = ops::free_name(&self.dir(), "Nouveau fichier.txt");
        match std::fs::File::create_new(&p) {
            Ok(_) => self.made(p, true),
            Err(e) => self.say(plain(&e), true),
        }
    }
    /// Un élément vient d'être créé : on peut l'annuler, il est choisi, et son nom prêt à changer.
    fn made(&mut self, p: PathBuf, rename: bool) {
        self.sh
            .undo
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Undo::Made(vec![p.clone()]));
        if rename {
            self.rename = Some((
                p.clone(),
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                true,
            ))
        }
        self.tabs[self.cur].sel.clear();
        self.select = Some(p);
        self.load();
    }

    fn keys(&mut self, ui: &Ui, cols: usize) {
        if self.bulk.is_some() || self.sheet.is_some() || Popup::is_any_open(ui.ctx()) {
            return;
        }
        if self.rename.is_some() || ui.ctx().egui_wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(Key::Escape)) && self.rename.is_none() {
                self.tabs[self.cur].q.clear();
                ui.memory_mut(|m| {
                    if let Some(f) = m.focused() {
                        m.surrender_focus(f)
                    }
                })
            }
            return;
        }
        if self.bin.is_some() {
            return self.bin_keys(ui);
        }
        let (n, c) = (self.list.len(), cols as i32);
        let (mut mv, mut act) = (0i32, None);
        ui.input(|i| {
            // Les touches une par une, avec leurs propres modificateurs : Ctrl peut être relâché avant que l'image soit dessinée.
            for e in &i.events {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } = e
                else {
                    continue;
                };
                let (ctrl, shift, l) = (m.command, m.shift, n as i32);
                if m.alt {
                    act = match key {
                        Key::ArrowLeft => Some("back"),
                        Key::ArrowRight => Some("fwd"),
                        Key::ArrowUp => Some("up"),
                        Key::Enter => Some("props"),
                        _ => act,
                    };
                    continue;
                }
                if ctrl {
                    act = match key {
                        Key::Z => Some("undo"),
                        Key::D => Some("dual"),
                        Key::Tab => Some(if shift { "prev-tab" } else { "next-tab" }),
                        Key::A => Some("all"),
                        Key::T => Some("tab"),
                        Key::W => Some("close"),
                        Key::F => Some("find"),
                        Key::L => Some("path"),
                        Key::H => Some("hidden"),
                        Key::N if shift => Some("mkdir"),
                        Key::E if shift => Some("phone"),
                        Key::R if shift => Some("keep"),
                        _ => act,
                    };
                    if act.is_some() {
                        continue;
                    }
                }
                mv += match key {
                    Key::ArrowDown => c,
                    Key::ArrowUp => -c,
                    Key::ArrowRight if cols > 1 => 1,
                    Key::ArrowLeft if cols > 1 => -1,
                    Key::PageDown => 12 * c,
                    Key::PageUp => -12 * c,
                    Key::Home => -l,
                    Key::End => l,
                    _ => 0,
                };
                act = match key {
                    Key::Enter => Some("open"),
                    Key::Backspace => Some("up"),
                    Key::F2 => Some("rename"),
                    Key::Delete => Some("trash"),
                    Key::F5 => Some("reload"),
                    Key::F1 => Some("help"),
                    Key::F4 => Some("term"),
                    Key::Escape => Some("none"),
                    Key::Space if !ctrl => Some("preview"),
                    _ => act,
                };
            }
            let (ctrl, alt) = (i.modifiers.command, i.modifiers.alt);
            if alt {
                return;
            }
            for e in &i.events {
                match e {
                    egui::Event::Copy => act = Some("copy"),
                    egui::Event::Cut => act = Some("cut"),
                    egui::Event::Paste(_) => act = Some("paste"),
                    egui::Event::Text(t) if !ctrl && t.trim().len() == t.len() => {
                        act = Some("type")
                    }
                    _ => {}
                }
            }
        });
        if mv != 0 && n > 0 {
            let shift = ui.input(|i| i.modifiers.shift);
            let t = &mut self.tabs[self.cur];
            let from = if t.sel.is_empty() {
                -1
            } else {
                t.anchor as i32
            };
            let to = if from < 0 {
                0
            } else {
                (from + mv).clamp(0, n as i32 - 1)
            } as usize;
            if !shift {
                t.sel.clear()
            }
            t.sel.insert(to);
            t.anchor = to;
            t.scroll_to = true;
        }
        match act {
            Some("type") => {
                let x: String = ui.input(|i| {
                    i.events
                        .iter()
                        .filter_map(|e| {
                            if let egui::Event::Text(t) = e {
                                Some(t.as_str())
                            } else {
                                None
                            }
                        })
                        .collect()
                });
                self.tabs[self.cur].q.push_str(&x);
                self.focus_q = true
            }
            Some(a) => self.act(a, ui.ctx()),
            None => {}
        }
    }
    fn act(&mut self, a: &str, ctx: &Context) {
        // Depuis la corbeille, revenir en arrière rend le dossier qu'on regardait.
        if self.bin.is_some() && matches!(a, "back" | "up") {
            self.bin = None;
            return;
        }
        match a {
            "none" => self.tabs[self.cur].sel.clear(),
            "help" => self.sheet = Some(Sheet::Help),
            "props" => {
                let v = self.chosen();
                self.props(if v.is_empty() { vec![self.dir()] } else { v })
            }
            "with" => {
                if let [p] = &self.chosen()[..] {
                    self.with(p.clone())
                }
            }
            "bin" => self.open_bin(),
            "mkfile" => self.new_file(),
            "new-tab" => {
                if let Some(p) = self.chosen().into_iter().find(|p| p.is_dir()) {
                    self.tabs.insert(self.cur + 1, Tab::new(p));
                    self.cur += 1;
                    self.load()
                }
            }
            "double" => {
                let v = self.chosen();
                if let Some(d) = v.first().and_then(|p| p.parent()).map(Path::to_owned) {
                    self.start(v, false, d, Clash::Both)
                }
            }
            #[cfg(unix)]
            "link" => {
                if let [p] = &self.chosen()[..] {
                    let to = ops::free_name(
                        &self.dir(),
                        &format!(
                            "Lien vers {}",
                            p.file_name().unwrap_or_default().to_string_lossy()
                        ),
                    );
                    match std::os::unix::fs::symlink(p, &to) {
                        Ok(()) => self.made(to, true),
                        Err(e) => self.say(e.to_string(), true),
                    }
                }
            }
            "fav" => {
                if let [p] = &self.chosen()[..] {
                    let p = p.clone();
                    pref(&self.s, |c| {
                        if c.files_favs.contains(&p) {
                            c.files_favs.retain(|f| *f != p)
                        } else {
                            c.files_favs.push(p)
                        }
                    })
                }
            }
            "back" => self.hist(true),
            "fwd" => self.hist(false),
            "up" => {
                if let Some(p) = self.dir().parent() {
                    self.go(p.into())
                }
            }
            "open" => {
                let v: Vec<Arc<Entry>> = self.tabs[self.cur]
                    .sel
                    .iter()
                    .filter_map(|i| self.list.get(*i))
                    .take(12)
                    .cloned()
                    .collect();
                let many = v.len() > 1;
                for e in &v {
                    self.open(e, many)
                }
            }
            "undo" => self.undo(),
            "preview" | "dual" => self.want = Some(if a == "dual" { "dual" } else { "preview" }),
            "next-tab" | "prev-tab" => {
                let n = self.tabs.len();
                self.cur = if a == "next-tab" {
                    self.cur + 1
                } else {
                    self.cur + n - 1
                } % n;
                self.load()
            }
            "extract" => self.archive(true),
            "zip" => self.archive(false),
            "phone" => self.errand(Errand::Phone(self.chosen())),
            "keep" => self.errand(Errand::Keep(self.chosen())),
            "users" => {
                if let Some(p) = self.chosen().first()
                    && let Err(e) = tool(&["tasks".into(), p.to_string_lossy().into_owned()])
                {
                    self.say(e, true)
                }
            }
            "rename" if self.tabs[self.cur].sel.len() > 1 => {
                let mut b = Bulk {
                    src: self.chosen(),
                    find: String::new(),
                    rep: String::new(),
                    tpl: "{nom}".into(),
                    start: 1,
                    out: vec![],
                    bad: None,
                    fresh: true,
                };
                b.refresh();
                self.bulk = Some(b)
            }
            "rename" => {
                if let [p] = &self.chosen()[..] {
                    self.rename = Some((
                        p.clone(),
                        p.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        true,
                    ))
                }
            }
            "trash" => self.trash(),
            "reload" => self.load(),
            "all" => self.tabs[self.cur].sel = (0..self.list.len()).collect(),
            "tab" => {
                self.tabs.insert(self.cur + 1, Tab::new(self.dir()));
                self.cur += 1;
                self.load()
            }
            "close" => self.close_tab(self.cur, ctx),
            "find" => self.focus_q = true,
            "path" => self.edit_path = Some(self.dir().to_string_lossy().into_owned()),
            "hidden" => {
                self.hidden ^= true;
                let h = self.hidden;
                pref(&self.s, |c| c.files_hidden = h);
                self.refresh()
            }
            "mkdir" => self.new_dir(),
            "copy" | "cut" => {
                let v = self.chosen();
                if !v.is_empty() {
                    self.say(
                        format!("{} à coller, ici ou ailleurs", elems(v.len())),
                        false,
                    );
                    *self.sh.clip.lock().unwrap_or_else(|e| e.into_inner()) =
                        (v.clone(), a == "cut");
                    let (cut, c) = (a == "cut", ctx.clone());
                    // Sans le presse-papiers du bureau, les chemins au moins restent collables ailleurs.
                    self.later("copier", move || {
                        if !desk::clip_set(&v, cut) {
                            c.copy_text(
                                v.iter()
                                    .map(|p| p.display().to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            )
                        }
                        None
                    });
                }
            }
            "paste" => self.paste(),
            "path-copy" => {
                let v: Vec<String> = self
                    .chosen()
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect();
                ctx.copy_text(v.join("\n"))
            }
            "term" => {
                if let Err(e) = crate::sys::terminal(&self.dir()) {
                    self.say(e, true)
                }
            }
            _ => {}
        }
    }
    fn close_tab(&mut self, i: usize, ctx: &Context) {
        if self.tabs.len() == 1 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.tabs.remove(i);
        if self.cur > i || self.cur >= self.tabs.len() {
            self.cur = self.cur.saturating_sub(1)
        }
        self.load();
    }
    fn menu(&mut self, resp: &Response, on_item: bool) {
        let mut a = None;
        resp.context_menu(|ui| {
            ui.set_min_width(270.0);
            let mut it = |ui: &mut Ui, g: &str, s: &str, k: &str, id: &'static str, on: bool| {
                if ui
                    .add_enabled(
                        on,
                        Button::new(format!("{g}   {s}"))
                            .shortcut_text(k)
                            .frame(false)
                            .min_size(vec2(ui.available_width(), 26.0)),
                    )
                    .clicked()
                {
                    a = Some(id);
                    ui.close()
                }
            };
            if on_item {
                let v: Vec<Arc<Entry>> = self.tabs[self.cur]
                    .sel
                    .iter()
                    .filter_map(|i| self.list.get(*i))
                    .cloned()
                    .collect();
                let (one, dir) = (v.len() == 1, v.iter().any(|e| e.dir));
                it(ui, ic::ARROW_SQUARE_OUT, "Ouvrir", "Entrée", "open", true);
                if one && dir {
                    it(
                        ui,
                        ic::PLUS,
                        "Ouvrir dans un onglet",
                        "Clic du milieu",
                        "new-tab",
                        true,
                    )
                }
                if one {
                    it(ui, ic::APP_WINDOW, "Ouvrir avec…", "", "with", true)
                }
                ui.separator();
                it(
                    ui,
                    ic::DEVICE_MOBILE,
                    "Envoyer sur mon téléphone",
                    "Ctrl+Maj+E",
                    "phone",
                    true,
                );
                it(
                    ui,
                    ic::TRAY,
                    "Mettre dans la réserve de l'encoche",
                    "Ctrl+Maj+R",
                    "keep",
                    true,
                );
                ui.separator();
                it(ui, ic::SCISSORS, "Couper", "Ctrl+X", "cut", true);
                it(ui, ic::COPY, "Copier", "Ctrl+C", "copy", true);
                it(ui, ic::STACK, "Dupliquer", "", "double", true);
                it(
                    ui,
                    ic::PENCIL_SIMPLE,
                    if one {
                        "Renommer"
                    } else {
                        "Renommer en lot…"
                    },
                    "F2",
                    "rename",
                    true,
                );
                it(
                    ui,
                    ic::CLIPBOARD_TEXT,
                    "Copier le chemin",
                    "",
                    "path-copy",
                    true,
                );
                if cfg!(unix) && one {
                    it(ui, ic::LINK, "Créer un lien", "", "link", true)
                }
                if one && dir {
                    let on = self.s.get().cfg.files_favs.contains(&v[0].path);
                    it(
                        ui,
                        if on { ic::PUSH_PIN_SLASH } else { ic::PUSH_PIN },
                        if on {
                            "Retirer des favoris"
                        } else {
                            "Ajouter aux favoris"
                        },
                        "",
                        "fav",
                        true,
                    )
                }
                ui.separator();
                if v.iter()
                    .all(|e| !e.dir && kind_icon(&e.path, false) == ic::FILE_ZIP)
                {
                    it(ui, ic::FILE_ZIP, "Extraire ici", "", "extract", true)
                } else {
                    it(ui, ic::FILE_ZIP, "Compresser en ZIP", "", "zip", true)
                }
                if one {
                    it(ui, ic::LOCK, "Qui l'utilise ?", "", "users", true)
                }
                ui.separator();
                it(
                    ui,
                    ic::TRASH,
                    "Mettre à la corbeille",
                    "Suppr",
                    "trash",
                    true,
                );
                it(
                    ui,
                    ic::LIST_BULLETS,
                    "Propriétés",
                    "Alt+Entrée",
                    "props",
                    true,
                );
            } else {
                it(
                    ui,
                    ic::FOLDER_PLUS,
                    "Nouveau dossier",
                    "Ctrl+Maj+N",
                    "mkdir",
                    true,
                );
                it(
                    ui,
                    ic::FILE_PLUS,
                    "Nouveau fichier texte",
                    "",
                    "mkfile",
                    true,
                );
                it(ui, ic::CLIPBOARD, "Coller", "Ctrl+V", "paste", true);
                it(
                    ui,
                    ic::ARROW_COUNTER_CLOCKWISE,
                    "Annuler",
                    "Ctrl+Z",
                    "undo",
                    !self
                        .sh
                        .undo
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .is_empty(),
                );
                ui.separator();
                it(
                    ui,
                    ic::TERMINAL_WINDOW,
                    "Ouvrir un terminal ici",
                    "F4",
                    "term",
                    true,
                );
                it(
                    ui,
                    ic::EYE,
                    if self.hidden {
                        "Masquer les fichiers cachés"
                    } else {
                        "Afficher les fichiers cachés"
                    },
                    "Ctrl+H",
                    "hidden",
                    true,
                );
                it(
                    ui,
                    ic::LIST_BULLETS,
                    "Propriétés",
                    "Alt+Entrée",
                    "props",
                    true,
                );
            }
        });
        if let Some(a) = a {
            self.act(a, &resp.ctx.clone())
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, t: &Theme) {
        let (cur, bin) = (self.dir(), self.bin.is_some());
        let (mut go, mut dropped) = (None, None);
        ui.spacing_mut().item_spacing.y = 4.0;
        let title = |ui: &mut Ui, s: &str| {
            ui.add_space(16.0);
            ui.label(
                RichText::new(format!("  {s}"))
                    .font(semi(12.0))
                    .color(t.dim),
            );
            ui.add_space(4.0)
        };
        let mut place = |ui: &mut Ui, g: &str, name: &str, p: &Path, bar: Option<f32>, end: f32| {
            let resp = side_row(ui, t, g, name, p, !bin && cur == p, bar, end);
            if let Some(d) = resp.dnd_release_payload::<Drag>() {
                dropped = Some((d, p.to_owned()))
            }
            if resp.clicked() {
                go = Some((p.to_owned(), false))
            }
            if resp.middle_clicked() {
                go = Some((p.to_owned(), true))
            }
            resp
        };
        let places = self
            .sh
            .places
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        for (g, n, p) in &places {
            place(ui, g, n, p, None, 0.0);
        }
        let trash = side_row(
            ui,
            t,
            ic::TRASH,
            "Corbeille",
            Path::new("corbeille"),
            bin,
            None,
            0.0,
        );
        let favs = self.s.get().cfg.files_favs.clone();
        let mut unfav = None;
        if !favs.is_empty() {
            title(ui, "Favoris")
        }
        for p in &favs {
            let n = p.file_name().map_or(p.display().to_string(), |n| {
                n.to_string_lossy().into_owned()
            });
            place(ui, ic::PUSH_PIN, &n, p, None, 0.0)
                .on_hover_text(p.display().to_string())
                .context_menu(|ui| {
                    if ui
                        .button(format!("{}   Retirer des favoris", ic::PUSH_PIN_SLASH))
                        .clicked()
                    {
                        unfav = Some(p.clone());
                        ui.close()
                    }
                });
        }
        let drives = self
            .sh
            .drives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut mount = None;
        if !drives.is_empty() {
            title(ui, "Disques")
        }
        for d in &drives {
            let Some(at) = &d.at else {
                if side_row(
                    ui,
                    t,
                    ic::HARD_DRIVE,
                    &d.name,
                    Path::new(&d.dev),
                    false,
                    None,
                    0.0,
                )
                .on_hover_text("Branché, pas encore ouvert. Clique pour l'ouvrir.")
                .clicked()
                {
                    mount = Some(d.dev.clone())
                }
                continue;
            };
            let r = place(
                ui,
                ic::HARD_DRIVE,
                &d.name,
                at,
                Some(d.used as f32 / d.total.max(1) as f32),
                if d.out { 26.0 } else { 0.0 },
            )
            .on_hover_text(format!(
                "{} libres sur {}",
                human(d.total.saturating_sub(d.used)),
                human(d.total)
            ));
            if d.out
                && icon_btn(
                    ui,
                    pos2(r.rect.right() - 16.0, r.rect.top() + 15.0),
                    12.0,
                    ic::EJECT,
                    t,
                    ("ejecter", &d.dev),
                )
                .on_hover_text("Éjecter")
                .clicked()
            {
                self.eject = Some(d.clone())
            }
        }
        if let Some((d, p)) = dropped {
            self.drop_on(&d, p)
        }
        if let Some(d) = trash.dnd_release_payload::<Drag>() {
            self.discard(d.0.clone())
        }
        if trash.clicked() {
            self.open_bin()
        }
        if let Some(p) = unfav {
            pref(&self.s, |c| c.files_favs.retain(|f| *f != p))
        }
        if let Some(d) = mount {
            self.say("Ouverture du disque…", false);
            self.later("disque", move || {
                Some(match desk::mount(&d) {
                    Ok(p) => News::Go(p),
                    Err(e) => News::Say(e, true),
                })
            });
        }
        if let Some((p, tab)) = go
            && self.eject.is_none()
        {
            if tab {
                self.tabs.push(Tab::new(p));
                self.cur = self.tabs.len() - 1;
                self.bin = None;
                self.load()
            } else {
                self.go(p)
            }
        }
    }

    fn header(&mut self, ui: &mut Ui, t: &Theme) {
        // Onglets
        if self.tabs.len() > 1 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = ((ui.available_width() - 8.0) / self.tabs.len() as f32 - 4.0)
                    .clamp(60.0, 200.0);
                let (mut close, mut pick, mut dropped) = (None, None, None);
                for i in 0..self.tabs.len() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                    let on = fade(ui.ctx(), resp.id, i == self.cur, 0.15);
                    rr(
                        ui.painter(),
                        r,
                        R_CTRL,
                        t.surface
                            .gamma_multiply(if resp.hovered() { 1.0 } else { 0.5 })
                            .lerp_to_gamma(t.raised, on),
                    );
                    let n = self.tabs[i]
                        .dir
                        .file_name()
                        .map_or("/".into(), |n| n.to_string_lossy().into_owned());
                    text_clip(
                        ui.painter(),
                        pos2(r.left() + 12.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &n,
                        semi(12.0),
                        t.dim.lerp_to_gamma(t.text, on),
                        w - 42.0,
                    );
                    let x = icon_btn(
                        ui,
                        pos2(r.right() - 16.0, r.center().y),
                        11.0,
                        ic::X,
                        t,
                        ("x", i),
                    );
                    if resp.dnd_hover_payload::<Drag>().is_some() {
                        ui.painter().rect_stroke(
                            r,
                            R_CTRL,
                            Stroke::new(1.5, t.fill),
                            StrokeKind::Inside,
                        );
                    }
                    if let Some(d) = resp.dnd_release_payload::<Drag>() {
                        dropped = Some((d, self.tabs[i].dir.clone()))
                    }
                    if x.clicked() || resp.middle_clicked() {
                        close = Some(i)
                    } else if resp.clicked() {
                        pick = Some(i)
                    }
                }
                if let Some((d, p)) = dropped {
                    self.drop_on(&d, p)
                }
                if let Some(i) = pick {
                    self.cur = i;
                    self.load()
                }
                if let Some(i) = close {
                    let c = ui.ctx().clone();
                    self.close_tab(i, &c)
                }
            });
            ui.add_space(4.0);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let y = r.center().y;
        let (b, f, up) = (
            icon_btn(ui, pos2(r.left() + 16.0, y), 17.0, ic::ARROW_LEFT, t, "b"),
            icon_btn(ui, pos2(r.left() + 50.0, y), 17.0, ic::ARROW_RIGHT, t, "f"),
            icon_btn(ui, pos2(r.left() + 84.0, y), 17.0, ic::ARROW_UP, t, "u"),
        );
        let c = ui.ctx().clone();
        if b.clicked() {
            self.act("back", &c)
        }
        if f.clicked() {
            self.act("fwd", &c)
        }
        if up.clicked() {
            self.act("up", &c)
        }
        let small = r.width() < 700.0;
        let tools = r.right() - if small { 142.0 } else { 178.0 };
        let sr = Rect::from_min_max(
            pos2(tools - if small { 130.0 } else { 230.0 }, r.top()),
            pos2(tools - 8.0, r.bottom()),
        );
        let pr = Rect::from_min_max(
            pos2(r.left() + 108.0, r.top()),
            pos2(sr.left() - 8.0, r.bottom()),
        );
        rr(ui.painter(), pr, R_CTRL, t.surface);
        // Deux volets : un trait sous le chemin dit lequel reçoit le clavier.
        if self.pair {
            let k = fade(ui.ctx(), Id::unique(("actif", self.n)), self.active, 0.15);
            rr(
                ui.painter(),
                Rect::from_center_size(
                    pr.center_bottom() + vec2(0.0, 3.0),
                    vec2(pr.width() * k, 2.0),
                ),
                FULL,
                t.accent.gamma_multiply(k),
            )
        }
        rr(ui.painter(), sr, R_CTRL, t.surface);
        // Chemin : fil d'Ariane, ou saisie après clic (Ctrl+L)
        if self.bin.is_some() {
            text(
                ui.painter(),
                pos2(pr.left() + 14.0, y),
                Align2::LEFT_CENTER,
                "Corbeille",
                semi(13.0),
                t.text,
            );
        } else if let Some(mut p) = self.edit_path.take() {
            let id = Id::unique(("chemin", self.n));
            let first = !ui.memory(|m| m.has_focus(id));
            let e = ui.put(
                pr.shrink2(vec2(12.0, 4.0)),
                TextEdit::singleline(&mut p)
                    .id(id)
                    .frame(Frame::NONE)
                    .font(regular(13.0))
                    .align(Align2::LEFT_CENTER),
            );
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                let q =
                    PathBuf::from(p.trim().strip_prefix("~").map_or(p.trim().to_owned(), |x| {
                        format!("{}{x}", dirs::home_dir().unwrap_or_default().display())
                    }));
                if q.is_dir() {
                    self.go(q)
                } else {
                    self.say("Dossier introuvable", true)
                }
            } else if !e.lost_focus() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                if first {
                    e.request_focus()
                }
                self.edit_path = Some(p)
            }
        } else {
            let bg = ui.interact(pr, ui.scope_id().with("fil"), Sense::click());
            if bg.clicked() {
                self.act("path", &c)
            }
            let d = self.dir();
            let home = dirs::home_dir().unwrap_or_default();
            let mut parts: Vec<(String, PathBuf)> = vec![];
            for a in d.ancestors() {
                if a == home {
                    parts.push(("Dossier personnel".into(), a.into()));
                    break;
                }
                parts.push((
                    a.file_name().map_or(a.display().to_string(), |n| {
                        n.to_string_lossy().into_owned()
                    }),
                    a.into(),
                ));
            }
            // Les derniers dossiers d'abord : on coupe à gauche si la place manque.
            let (mut x, mut show) = (0.0, vec![]);
            for (n, p) in parts {
                let w = width(ui.painter(), &n, semi(13.0)).min(220.0) + 26.0;
                if x + w > pr.width() - 10.0 && !show.is_empty() {
                    break;
                }
                x += w;
                show.push((n, p, w))
            }
            let mut x = pr.left() + 6.0;
            let last = show.len() - 1;
            let mut go = None;
            for (i, (n, p, w)) in show.into_iter().rev().enumerate() {
                let q = Rect::from_min_size(pos2(x, pr.top() + 5.0), vec2(w - 10.0, 28.0));
                let (resp, h) = hot(ui, q, ("fil", i));
                rr(ui.painter(), q, R_CTRL, t.raised.gamma_multiply(h));
                text_clip(
                    ui.painter(),
                    q.left_center() + vec2(7.0, 0.0),
                    Align2::LEFT_CENTER,
                    &n,
                    semi(13.0),
                    if i == last { t.text } else { t.dim },
                    w - 20.0,
                );
                if i < last {
                    text(
                        ui.painter(),
                        pos2(q.right() + 5.0, y),
                        Align2::CENTER_CENTER,
                        ic::CARET_RIGHT,
                        icon(12.0),
                        t.dim,
                    );
                }
                if resp.clicked() {
                    go = Some(p)
                }
                x += w;
            }
            if let Some(p) = go {
                self.go(p)
            }
        }
        text(
            ui.painter(),
            pos2(sr.left() + 18.0, y),
            Align2::CENTER_CENTER,
            ic::MAGNIFYING_GLASS,
            icon(14.0),
            t.dim,
        );
        let id = Id::unique(("filtre", self.n));
        ui.put(
            Rect::from_min_max(
                pos2(sr.left() + 32.0, sr.top() + 4.0),
                sr.max - vec2(30.0, 4.0),
            ),
            TextEdit::singleline(&mut self.tabs[self.cur].q)
                .id(id)
                .frame(Frame::NONE)
                .font(regular(13.0))
                .align(Align2::LEFT_CENTER)
                .hint_text(RichText::new("Chercher ici").color(t.dim)),
        );
        if !self.tabs[self.cur].q.is_empty()
            && icon_btn(
                ui,
                pos2(sr.right() - 16.0, sr.center().y),
                12.0,
                ic::X,
                t,
                ("vider", self.n),
            )
            .on_hover_text("Effacer la recherche")
            .clicked()
        {
            self.tabs[self.cur].q.clear()
        }
        if self.focus_q {
            self.focus_q = false;
            ui.memory_mut(|m| m.request_focus(id));
            // Curseur en fin de texte : la première lettre vient d'être ajoutée.
            let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor
                .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(
                    self.tabs[self.cur].q.chars().count(),
                ))));
            TextEdit::store_state(ui.ctx(), id, st);
        }
        let mut acts = vec![
            (
                if self.grid {
                    ic::LIST
                } else {
                    ic::SQUARES_FOUR
                },
                "grid",
            ),
            (ic::COLUMNS, "dual"),
            (ic::SIDEBAR_SIMPLE, "preview"),
            (ic::QUESTION, "help"),
        ];
        if !small {
            acts.insert(1, (ic::FOLDER_PLUS, "mkdir"))
        }
        for (i, (g, a)) in acts.into_iter().enumerate() {
            let x = icon_btn(ui, pos2(tools + 16.0 + 36.0 * i as f32, y), 18.0, g, t, a)
                .on_hover_text(match a {
                    "grid" => "Liste ou grille",
                    "mkdir" => "Nouveau dossier (Ctrl+Maj+N)",
                    "help" => "Tout ce qu'on peut faire ici (F1)",
                    "dual" => "Deux volets (Ctrl+D)",
                    _ => "Aperçu (Espace)",
                });
            if x.clicked() {
                if a == "grid" {
                    self.grid ^= true;
                    self.want = Some("grid")
                } else {
                    self.act(a, &c)
                }
            }
        }
    }

    fn click(&mut self, ui: &Ui, resp: &Response, i: usize) {
        let m = ui.input(|i| i.modifiers);
        let t = &mut self.tabs[self.cur];
        if resp.clicked() {
            if m.shift {
                let (a, b) = (t.anchor.min(i), t.anchor.max(i));
                t.sel = (a..=b).collect()
            } else if m.command {
                if !t.sel.remove(&i) {
                    t.sel.insert(i);
                }
                t.anchor = i
            } else {
                t.sel = [i].into();
                t.anchor = i
            }
        }
        if resp.secondary_clicked() && !t.sel.contains(&i) {
            t.sel = [i].into();
            t.anchor = i
        }
        if (resp.double_clicked() || resp.middle_clicked())
            && let Some(e) = self.list.get(i).cloned()
        {
            self.open(&e, resp.middle_clicked())
        }
    }
    fn label(&mut self, ui: &mut Ui, r: Rect, e: &Entry, t: &Theme, center: bool, sub: bool) {
        if let Some((p, name, fresh)) = &mut self.rename
            && *p == e.path
        {
            let id = Id::unique(("renommer", self.n));
            let resp = ui.put(
                r,
                TextEdit::singleline(name)
                    .id(id)
                    .font(regular(13.0))
                    .margin(Margin::symmetric(4, 4))
                    .align(Align2::LEFT_CENTER),
            );
            if *fresh {
                *fresh = false;
                resp.request_focus();
                // Sélectionne le nom sans l'extension.
                let end = if e.dir {
                    name.chars().count()
                } else {
                    name.rfind('.')
                        .filter(|i| *i > 0)
                        .map_or(name.chars().count(), |i| name[..i].chars().count())
                };
                let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                st.cursor.set_char_range(Some(text::CCursorRange::two(
                    text::CCursor::new(0),
                    text::CCursor::new(end),
                )));
                TextEdit::store_state(ui.ctx(), id, st);
            } else if resp.lost_focus() {
                let (p, name) = (p.clone(), name.clone());
                self.rename = None;
                if !ui.input(|i| i.key_pressed(Key::Escape)) {
                    match ops::rename(&p, &name) {
                        Ok(n) => {
                            if n != p {
                                self.sh
                                    .undo
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push(Undo::Moved(vec![(p, n.clone())]))
                            }
                            self.select = Some(n);
                            self.load()
                        }
                        Err(e) => self.say(e, true),
                    }
                }
            }
            return;
        }
        if center {
            text_clip(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                &e.name,
                regular(12.0),
                t.text,
                r.width(),
            );
        } else if sub {
            let d = e
                .path
                .parent()
                .and_then(|p| p.strip_prefix(&self.tabs[self.cur].dir).ok())
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let a = text_clip(
                ui.painter(),
                r.left_center(),
                Align2::LEFT_CENTER,
                &e.name,
                regular(13.0),
                t.text,
                r.width() * 0.6,
            );
            text_clip(
                ui.painter(),
                pos2(a.right() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                &d,
                regular(12.0),
                t.dim,
                r.right() - a.right() - 14.0,
            );
        } else {
            text_clip(
                ui.painter(),
                r.left_center(),
                Align2::LEFT_CENTER,
                &e.name,
                regular(13.0),
                t.text,
                r.width(),
            );
        }
    }
    fn body(&mut self, ui: &mut Ui, t: &Theme) {
        if self.bin.is_some() {
            return self.bin_ui(ui, t);
        }
        let full = ui.available_rect_before_wrap();
        // Le contenu est une feuille posée sur la fenêtre : les lieux restent à côté, sur le fond.
        let sheet = full.with_max_y(full.bottom() - 28.0);
        rr(ui.painter(), sheet, R_CARD, t.surface);
        let area = sheet.shrink2(vec2(8.0, 6.0));
        let bg = ui.interact(area, ui.scope_id().with("fond"), Sense::click_and_drag());
        if bg.clicked() {
            self.tabs[self.cur].sel.clear()
        }
        self.menu(&bg, false);
        let wide = area.width() > 560.0;
        let (cd, cs) = (if wide { 260.0 } else { 90.0 }, 90.0);
        let cols = if self.grid {
            ((area.width() - 8.0) / 124.0).floor().max(1.0) as usize
        } else {
            1
        };
        if self.active {
            self.keys(ui, cols)
        }
        let rh = if self.grid { 128.0 } else { 34.0 };
        let top = if self.grid {
            area.top()
        } else {
            // En-têtes de tri
            let mut x = [
                (area.left() + 44.0, "Nom", Sort::Name),
                (area.right() - cd, "Modifié", Sort::Date),
                (area.right() - cs, "Taille", Sort::Size),
            ]
            .into_iter()
            .filter(|c| wide || c.2 != Sort::Date);
            for (x, n, k) in &mut x {
                let r = Rect::from_min_size(pos2(x - 8.0, area.top()), vec2(84.0, 26.0));
                let (resp, h) = hot(ui, r, n);
                let a = text(
                    ui.painter(),
                    pos2(x, r.center().y),
                    Align2::LEFT_CENTER,
                    n,
                    semi(12.0),
                    t.dim
                        .lerp_to_gamma(t.text, h.max((self.sort == k) as u8 as f32)),
                );
                if self.sort == k {
                    text(
                        ui.painter(),
                        pos2(a.right() + 10.0, r.center().y),
                        Align2::CENTER_CENTER,
                        if self.desc {
                            ic::CARET_DOWN
                        } else {
                            ic::CARET_UP
                        },
                        icon(12.0),
                        t.accent,
                    );
                }
                if resp.clicked() {
                    if self.sort == k {
                        self.desc ^= true
                    } else {
                        self.sort = k;
                        self.desc = k != Sort::Name
                    }
                    let by = SortBy {
                        by: k,
                        desc: self.desc,
                    };
                    pref(&self.s, |c| c.files_sort = by);
                    self.refresh()
                }
            }
            area.top() + 28.0
        };
        let view = Rect::from_min_max(pos2(area.left(), top), area.max);
        let rows = self.list.len().div_ceil(cols);
        let searching = !self.last_q.is_empty();
        if let Some(e) = &self.err {
            text(
                ui.painter(),
                view.center(),
                Align2::CENTER_CENTER,
                format!("Ce dossier ne s'ouvre pas : {e}"),
                regular(13.0),
                t.dim,
            );
        } else if self.list.is_empty() && self.loaded.is_some() {
            text(
                ui.painter(),
                view.center() - vec2(0.0, 24.0),
                Align2::CENTER_CENTER,
                if searching {
                    ic::MAGNIFYING_GLASS
                } else {
                    ic::FOLDER_OPEN
                },
                icon(44.0),
                t.line,
            );
            text(
                ui.painter(),
                view.center() + vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                if searching && self.deep.pending() {
                    "Recherche dans les sous-dossiers…"
                } else if searching {
                    "Rien trouvé ici"
                } else {
                    "Dossier vide"
                },
                regular(13.0),
                t.dim,
            );
        }
        let mut u = ui.new_child(UiBuilder::new().max_rect(view).id_salt("vue"));
        let mut sa = ScrollArea::vertical()
            .id_salt((self.cur, &self.tabs[self.cur].dir))
            .auto_shrink(false);
        if std::mem::take(&mut self.tabs[self.cur].scroll_to) {
            let y = (self.tabs[self.cur].anchor / cols) as f32 * rh;
            let off = u
                .ctx()
                .data(|d| d.get_temp::<f32>(Id::unique(("defil", self.n))))
                .unwrap_or(0.0);
            if y < off {
                sa = sa.vertical_scroll_offset(y)
            } else if y + rh > off + view.height() {
                sa = sa.vertical_scroll_offset(y + rh - view.height())
            }
        }
        if let Some(y) = self.scroll.take() {
            sa = sa.vertical_scroll_offset(y)
        }
        let cut = {
            let c = self.sh.clip.lock().unwrap_or_else(|e| e.into_inner());
            if c.1 {
                c.0.iter().cloned().collect()
            } else {
                HashSet::new()
            }
        };
        let sizes = self.sh.clone();
        let mut dropped = None;
        // Seules les lignes visibles sont construites : un dossier de 100 000 fichiers reste fluide.
        let out = sa.show_viewport(&mut u, |ui, vp| {
            ui.set_height(rows as f32 * rh);
            ui.set_width(ui.available_width());
            let o = ui.max_rect().min;
            let (a, b) = (
                (vp.top() / rh).floor().max(0.0) as usize,
                ((vp.bottom() / rh).ceil() as usize).min(rows),
            );
            for i in a * cols..(b * cols).min(self.list.len()) {
                let Some(e) = self.list.get(i).cloned() else {
                    break;
                };
                let on = self.tabs[self.cur].sel.contains(&i);
                let cut = cut.contains(&e.path);
                if self.grid {
                    let cw = view.width() / cols as f32;
                    let r = Rect::from_min_size(
                        o + vec2((i % cols) as f32 * cw + 3.0, (i / cols) as f32 * rh + 3.0),
                        vec2(cw - 6.0, rh - 6.0),
                    );
                    let resp = ui.interact(r, ui.scope_id().with(&e.path), Sense::click_and_drag());
                    let h = fade(ui.ctx(), resp.id, resp.hovered(), 0.1);
                    let on = on || self.drag_row(&resp, i, &e, r, &mut dropped);
                    rr(
                        ui.painter(),
                        r,
                        R_CTRL,
                        if on {
                            t.fill.gamma_multiply(0.24)
                        } else {
                            t.raised.gamma_multiply(0.7 * h)
                        },
                    );
                    let c = pos2(r.center().x, r.top() + 48.0);
                    let tex = (!e.dir && is_image(&e.path))
                        .then(|| self.img.get(&format!("file:{}", e.path.display()), 192))
                        .flatten();
                    if let Some(x) = tex {
                        let s = x.resolution_vec2();
                        let k = (78.0 / s.y).min((r.width() - 16.0) / s.x).min(1.5);
                        cover(
                            ui.painter(),
                            Rect::from_center_size(c, s * k),
                            R_CTRL,
                            &x,
                            if cut { 0.4 } else { 1.0 },
                        )
                    } else {
                        text(
                            ui.painter(),
                            c,
                            Align2::CENTER_CENTER,
                            kind_icon(&e.path, e.dir),
                            if e.dir { icon_fill(56.0) } else { icon(44.0) },
                            if e.dir { t.fill } else { t.dim }.gamma_multiply(if cut {
                                0.4
                            } else {
                                1.0
                            }),
                        );
                    }
                    self.label(
                        ui,
                        Rect::from_min_size(
                            pos2(r.left() + 6.0, r.bottom() - 28.0),
                            vec2(r.width() - 12.0, 24.0),
                        ),
                        &e,
                        t,
                        true,
                        false,
                    );
                    self.quick(ui, &resp, i, &e, r.right_top() + vec2(-8.0, 20.0), t);
                    self.click(ui, &resp, i);
                    self.menu(&resp, true);
                } else {
                    let r = Rect::from_min_size(
                        o + vec2(0.0, i as f32 * rh),
                        vec2(view.width() - 4.0, rh - 2.0),
                    );
                    let resp = ui.interact(r, ui.scope_id().with(&e.path), Sense::click_and_drag());
                    let h = fade(ui.ctx(), resp.id, resp.hovered(), 0.08);
                    // La ligne se prend par son nom ; à côté, on trace un cadre de sélection.
                    let grip = r.with_max_x(
                        (r.left() + 56.0 + width(ui.painter(), &e.name, regular(13.0)))
                            .min(area.right() - cd - 16.0),
                    );
                    let on = on || self.drag_row(&resp, i, &e, grip, &mut dropped);
                    rr(
                        ui.painter(),
                        r,
                        R_CTRL,
                        if on {
                            t.fill.gamma_multiply(0.24)
                        } else {
                            t.raised.gamma_multiply(0.7 * h)
                        },
                    );
                    text(
                        ui.painter(),
                        pos2(r.left() + 22.0, r.center().y),
                        Align2::CENTER_CENTER,
                        kind_icon(&e.path, e.dir),
                        if e.dir { icon_fill(18.0) } else { icon(18.0) },
                        if e.dir { t.fill } else { t.dim }.gamma_multiply(if cut {
                            0.4
                        } else {
                            1.0
                        }),
                    );
                    self.label(
                        ui,
                        Rect::from_min_max(
                            pos2(r.left() + 44.0, r.top()),
                            pos2(area.right() - cd - 16.0, r.bottom()),
                        ),
                        &e,
                        t,
                        false,
                        searching,
                    );
                    if wide {
                        text(
                            ui.painter(),
                            pos2(area.right() - cd, r.center().y),
                            Align2::LEFT_CENTER,
                            when(e.at),
                            regular(12.0),
                            t.dim,
                        );
                    }
                    let size = if e.dir {
                        sizes
                            .sizes
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .get(&e.path)
                            .map(|s| s.0)
                    } else {
                        Some(e.size)
                    };
                    if let Some(n) = size {
                        text(
                            ui.painter(),
                            pos2(area.right() - cs, r.center().y),
                            Align2::LEFT_CENTER,
                            human(n),
                            regular(12.0),
                            t.dim,
                        );
                    }
                    let side = pos2(area.right() - cd - 16.0, r.center().y);
                    self.quick(ui, &resp, i, &e, side, t);
                    self.click(ui, &resp, i);
                    self.menu(&resp, true);
                }
            }
        });
        let off = out.state.clamped_offset().y;
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::unique(("defil", self.n)), off));
        if bg.drag_started_by(PointerButton::Primary) {
            self.start_band(ui)
        }
        self.draw_band(ui, t, view, off, cols, rh);
        // Déposé sur un dossier, ou dans le vide : le dossier affiché.
        let over = ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|m| view.contains(m))
            && DragAndDrop::has_payload_of_type::<Drag>(ui.ctx());
        if let Some((d, p)) = dropped {
            self.drop_on(&d, p)
        } else if over && ui.input(|i| i.pointer.any_released()) {
            if let Some(d) = DragAndDrop::take_payload::<Drag>(ui.ctx()) {
                let to = self.dir();
                self.drop_on(&d, to)
            }
        } else if over
            && DragAndDrop::payload::<Drag>(ui.ctx()).is_some_and(|d| {
                d.0.iter()
                    .any(|p| p.parent() != Some(&self.tabs[self.cur].dir))
            })
        {
            ui.painter()
                .rect_stroke(view, 12.0, Stroke::new(1.5, t.fill), StrokeKind::Inside);
        }
        // Barre d'état
        let y = full.bottom() - 13.0;
        let sel = &self.tabs[self.cur].sel;
        let size: u64 = {
            let c = self.sh.sizes.lock().unwrap_or_else(|e| e.into_inner());
            sel.iter()
                .filter_map(|i| self.list.get(*i))
                .map(|e| {
                    if e.dir {
                        c.get(&e.path).map_or(0, |s| s.0)
                    } else {
                        e.size
                    }
                })
                .sum()
        };
        let mut s = format!(
            "{} élément{}",
            self.list.len(),
            if self.list.len() > 1 { "s" } else { "" }
        );
        if !sel.is_empty() {
            s += &format!(
                "   ·   {} sélectionné{}{}",
                sel.len(),
                if sel.len() > 1 { "s" } else { "" },
                if size > 0 {
                    format!(" ({})", human(size))
                } else {
                    String::new()
                }
            )
        }
        text(
            ui.painter(),
            pos2(full.left() + 8.0, y),
            Align2::LEFT_CENTER,
            s,
            regular(12.0),
            t.dim,
        );
        self.status(ui, t, full);
    }
    /// À droite en bas : ce qui tourne, sinon le dernier message.
    fn status(&mut self, ui: &mut Ui, t: &Theme, full: Rect) {
        let y = full.bottom() - 13.0;
        let run = self.jobs.iter().find_map(|j| {
            let j = j.lock().unwrap_or_else(|e| e.into_inner());
            (!j.done).then(|| (j.label.clone(), j.prog.clone(), j.at))
        });
        if let Some((l, g, at)) = run {
            // Les opérations brèves ne font pas clignoter une barre.
            if at.elapsed().as_secs_f32() > 0.25 {
                let (done, tot) = (g.done.load(Relaxed), g.total.load(Relaxed));
                if icon_btn(ui, pos2(full.right() - 12.0, y), 12.0, ic::X, t, "stop")
                    .on_hover_text("Arrêter")
                    .clicked()
                {
                    g.cancel.store(true, Relaxed)
                }
                let b = Rect::from_min_size(pos2(full.right() - 150.0, y - 3.0), vec2(120.0, 6.0));
                rr(ui.painter(), b, FULL, t.raised);
                let f = if tot > 0 {
                    (done as f32 / tot as f32).min(1.0)
                } else {
                    0.0
                };
                rr(
                    ui.painter(),
                    b.with_max_x(lerp(b.left()..=b.right(), f)),
                    FULL,
                    t.fill,
                );
                let rate = if tot > 0 {
                    format!(
                        "{l}   {:.0} %   {}/s",
                        f * 100.0,
                        human((done as f32 / at.elapsed().as_secs_f32()) as u64)
                    )
                } else {
                    format!("{l}…")
                };
                text(
                    ui.painter(),
                    pos2(b.left() - 10.0, y),
                    Align2::RIGHT_CENTER,
                    rate,
                    semi(12.0),
                    t.accent,
                );
            }
            ui.ctx().request_repaint_after_secs(0.1);
        } else if let Some((m, at, bad)) = &self.msg {
            let life = if *bad {
                8.0
            } else if self.regret {
                7.0
            } else {
                4.0
            };
            if at.elapsed().as_secs_f32() < life {
                let mut right = full.right() - 8.0;
                let mut undo = false;
                if self.regret {
                    let w = width(ui.painter(), "Annuler", semi(12.0)) + 16.0;
                    let q = Rect::from_min_size(pos2(right - w, y - 11.0), vec2(w, 22.0));
                    let (resp, h) = hot(ui, q, "annuler l'opération");
                    rr(ui.painter(), q, R_CTRL, t.raised.lerp_to_gamma(t.line, h));
                    text(
                        ui.painter(),
                        q.center(),
                        Align2::CENTER_CENTER,
                        "Annuler",
                        semi(12.0),
                        t.text,
                    );
                    undo = resp.on_hover_text("Ctrl+Z").clicked();
                    right = q.left() - 12.0
                }
                text_clip(
                    ui.painter(),
                    pos2(right, y),
                    Align2::RIGHT_CENTER,
                    m,
                    semi(12.0),
                    if *bad { t.warn } else { t.accent },
                    full.width() * 0.6,
                );
                ui.ctx().request_repaint_after_secs(1.0);
                if undo {
                    self.msg = None;
                    self.undo()
                }
            }
        }
    }
}

impl Pane {
    /// Départ et arrivée d'un glisser. Vrai si la ligne est une cible survolée.
    fn drag_row(
        &mut self,
        resp: &Response,
        i: usize,
        e: &Entry,
        grip: Rect,
        out: &mut Option<(Arc<Drag>, PathBuf)>,
    ) -> bool {
        if resp.drag_started_by(PointerButton::Primary) {
            let from = resp
                .ctx
                .input(|i| i.pointer.press_origin())
                .unwrap_or(grip.center());
            if !grip.contains(from) && !self.tabs[self.cur].sel.contains(&i) {
                self.band = Some((from, self.base(&resp.ctx)));
                return false;
            }
            if !self.tabs[self.cur].sel.contains(&i) {
                self.tabs[self.cur].sel = [i].into();
                self.tabs[self.cur].anchor = i
            }
            resp.dnd_set_drag_payload(Drag(self.chosen()));
        }
        if !e.dir {
            return false;
        }
        if let Some(d) = resp.dnd_release_payload::<Drag>() {
            *out = Some((d, e.path.clone()))
        }
        resp.dnd_hover_payload::<Drag>()
            .is_some_and(|d| !d.0.contains(&e.path))
    }
    /// Ctrl ajoute à ce qui est déjà choisi.
    fn base(&self, c: &Context) -> BTreeSet<usize> {
        if c.input(|i| i.modifiers.command) {
            self.tabs[self.cur].sel.clone()
        } else {
            BTreeSet::new()
        }
    }
    fn start_band(&mut self, ui: &Ui) {
        if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
            self.band = Some((p, self.base(ui.ctx())))
        }
    }
    /// Cadre de sélection. Son départ suit le contenu quand la liste défile.
    fn draw_band(&mut self, ui: &Ui, t: &Theme, view: Rect, off: f32, cols: usize, rh: f32) {
        let key = Id::unique(("cadre", self.n));
        let Some((from, base)) = self.band.clone() else {
            ui.data_mut(|d| d.remove::<f32>(key));
            return;
        };
        let (down, at) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
        let (true, Some(at)) = (down, at) else {
            self.band = None;
            ui.data_mut(|d| d.remove::<f32>(key));
            return;
        };
        let top = ui.data_mut(|d| *d.get_temp_mut_or(key, off));
        let r = Rect::from_two_pos(from - vec2(0.0, off - top), at);
        let (a, b) = (
            ((r.top() - view.top() + off) / rh).floor().max(0.0) as usize,
            ((r.bottom() - view.top() + off) / rh).ceil().max(0.0) as usize,
        );
        let cw = view.width() / cols as f32;
        let (l, m) = if cols == 1 {
            (0, 1)
        } else {
            (
                ((r.left() - view.left()) / cw).floor().max(0.0) as usize,
                (((r.right() - view.left()) / cw).ceil().max(0.0) as usize).min(cols),
            )
        };
        let sel = (a..b.min(self.list.len().div_ceil(cols)))
            .flat_map(|y| (l..m).map(move |x| y * cols + x))
            .filter(|i| *i < self.list.len());
        let tab = &mut self.tabs[self.cur];
        tab.sel = base.into_iter().chain(sel).collect();
        if let Some(i) = tab.sel.last() {
            tab.anchor = *i
        }
        let p = ui.painter().with_clip_rect(view);
        p.rect(
            r,
            6.0,
            t.accent.gamma_multiply(0.12),
            Stroke::new(1.0, t.accent.gamma_multiply(0.7)),
            StrokeKind::Inside,
        );
        // Au-delà du bord, la liste défile, d'autant plus vite qu'on s'éloigne.
        let push = (at.y - view.bottom()).max(0.0) + (at.y - view.top()).min(0.0);
        if push != 0.0 {
            self.scroll = Some((off + push * 12.0 * ui.input(|i| i.stable_dt).min(0.05)).max(0.0));
            ui.ctx().request_repaint()
        }
    }
    fn bulk_ui(&mut self, ui: &Ui, t: &Theme) {
        let Some(b) = &mut self.bulk else { return };
        let m = sheets::boxed("lot", t).show(ui, |ui| {
            ui.set_width(620.0);
            ui.label(RichText::new(format!("Renommer {} éléments", b.src.len())).font(semi(15.0)));
            ui.add_space(8.0);
            let mut ch = false;
            let field = |ui: &mut Ui, l: &str, v: &mut String, w: f32| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(l).font(regular(12.0)).color(t.dim));
                    ui.add(
                        TextEdit::singleline(v)
                            .desired_width(w)
                            .margin(Margin::symmetric(8, 8))
                            .background_color(t.raised),
                    )
                })
                .inner
            };
            ui.horizontal(|ui| {
                let r = field(ui, "Rechercher", &mut b.find, 150.0);
                if std::mem::take(&mut b.fresh) {
                    r.request_focus()
                }
                ch |= r.changed()
                    | field(ui, "Remplacer par", &mut b.rep, 150.0).changed()
                    | field(ui, "Modèle", &mut b.tpl, 190.0).changed();
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Insérer").font(regular(12.0)).color(t.dim));
                for k in ["{nom}", "{n}", "{date}"] {
                    if button(ui, "", k, false, t).clicked() {
                        b.tpl += k;
                        ch = true
                    }
                }
                ui.label(
                    RichText::new("Compter à partir de")
                        .font(regular(12.0))
                        .color(t.dim),
                );
                ch |= ui
                    .add(DragValue::new(&mut b.start).range(0..=99_999))
                    .changed();
            });
            if ch {
                b.refresh()
            }
            ui.add_space(8.0);
            ScrollArea::vertical()
                .max_height(260.0)
                .auto_shrink([false, true])
                .show_rows(ui, 24.0, b.out.len(), |ui, rows| {
                    for i in rows {
                        let (r, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                        let old = b.out[i].0.file_name().unwrap_or_default().to_string_lossy();
                        let bad = b.bad.filter(|x| x.0 == i);
                        text_clip(
                            ui.painter(),
                            r.left_center(),
                            Align2::LEFT_CENTER,
                            &old,
                            regular(12.0),
                            t.dim,
                            r.width() / 2.0 - 24.0,
                        );
                        text(
                            ui.painter(),
                            pos2(r.center().x - 8.0, r.center().y),
                            Align2::CENTER_CENTER,
                            ic::ARROW_RIGHT,
                            icon(12.0),
                            t.dim,
                        );
                        text_clip(
                            ui.painter(),
                            pos2(r.center().x + 8.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &bad.map_or(b.out[i].1.clone(), |x| {
                                format!("{} : {}", b.out[i].1, x.1)
                            }),
                            semi(12.0),
                            if bad.is_some() {
                                t.warn
                            } else if b.out[i].1 == old {
                                t.dim
                            } else {
                                t.text
                            },
                            r.width() / 2.0 - 12.0,
                        );
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = ui
                    .add_enabled_ui(b.bad.is_none(), |ui| {
                        button(ui, "", "Renommer", true, t).clicked()
                    })
                    .inner
                    || (b.bad.is_none() && ui.input(|i| i.key_pressed(Key::Enter)));
                if let Some((i, w)) = b.bad {
                    ui.label(RichText::new(format!("Ligne {} : {w}", i + 1)).color(t.warn));
                }
                (ok, button(ui, "", "Annuler", false, t).clicked())
            })
            .inner
        });
        if m.inner.0 {
            let v = std::mem::take(&mut b.out);
            self.bulk = None;
            match ops::rename_many(&v) {
                Ok(d) => {
                    self.say(
                        format!("{} {}", elems(d.len()), past("renommé", d.len())),
                        false,
                    );
                    if !d.is_empty() {
                        self.regret = true;
                        self.sh
                            .undo
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(Undo::Moved(d))
                    }
                    self.load()
                }
                Err(e) => self.say(e, true),
            }
        } else if m.inner.1 || m.should_close() {
            self.bulk = None
        }
    }
}

/// Image copiée, gardée sous un nom daté.
fn keep_image(d: &Path, b: &[u8]) -> Result<PathBuf, String> {
    let p = ops::free_name(
        d,
        &format!(
            "Image {}.png",
            chrono::Local::now().format("%Y-%m-%d %H.%M.%S")
        ),
    );
    std::fs::File::create_new(&p)
        .and_then(|mut f| std::io::Write::write_all(&mut f, b))
        .map_err(|e| e.to_string())?;
    Ok(p)
}
/// Change un réglage et l'enregistre.
fn pref(s: &S, f: impl FnOnce(&mut Config)) {
    s.set(f)
}
/// Une ligne de la barre latérale. `end` : place laissée à droite pour un bouton.
#[allow(clippy::too_many_arguments)]
fn side_row(
    ui: &mut Ui,
    t: &Theme,
    g: &str,
    name: &str,
    p: &Path,
    on: bool,
    bar: Option<f32>,
    end: f32,
) -> Response {
    let h = if bar.is_some() { 42.0 } else { 32.0 };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let resp = ui.interact(r, ui.scope_id().with(("lieu", g, p)), Sense::click());
    let on = fade(ui.ctx(), resp.id.with("on"), on, 0.15);
    let hv = fade(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.1);
    rr(
        ui.painter(),
        r,
        R_CTRL,
        if resp.dnd_hover_payload::<Drag>().is_some() {
            t.fill.gamma_multiply(0.35)
        } else {
            t.raised.gamma_multiply(on.max(hv * 0.6))
        },
    );
    let y = if bar.is_some() {
        r.top() + 15.0
    } else {
        r.center().y
    };
    text(
        ui.painter(),
        pos2(r.left() + 18.0, y),
        Align2::CENTER_CENTER,
        g,
        if on > 0.5 {
            icon_fill(18.0)
        } else {
            icon(18.0)
        },
        t.dim.lerp_to_gamma(t.accent, on),
    );
    text_clip(
        ui.painter(),
        pos2(r.left() + 36.0, y),
        Align2::LEFT_CENTER,
        name,
        if on > 0.5 { semi(13.0) } else { regular(13.0) },
        t.text,
        r.width() - 44.0 - end,
    );
    if let Some(f) = bar {
        let b = Rect::from_min_size(
            pos2(r.left() + 36.0, r.top() + 30.0),
            vec2(r.width() - 48.0, 4.0),
        );
        rr(ui.painter(), b, FULL, t.line);
        rr(
            ui.painter(),
            b.with_max_x(lerp(b.left()..=b.right(), f)),
            FULL,
            if f > 0.92 { t.warn } else { t.fill },
        );
    }
    resp
}

type Place = (&'static str, &'static str, PathBuf);
fn places() -> Vec<Place> {
    [
        (ic::HOUSE, "Dossier personnel", dirs::home_dir()),
        (ic::DESKTOP, "Bureau", dirs::desktop_dir()),
        (ic::DOWNLOAD_SIMPLE, "Téléchargements", dirs::download_dir()),
        (ic::FILE_TEXT, "Documents", dirs::document_dir()),
        (ic::IMAGES, "Images", dirs::picture_dir()),
        (ic::MUSIC_NOTES, "Musique", dirs::audio_dir()),
        (ic::VIDEO_CAMERA, "Vidéos", dirs::video_dir()),
    ]
    .into_iter()
    .filter_map(|(g, n, p)| Some((g, n, p?)))
    .collect()
}
fn drives() -> Vec<Drive> {
    let mut seen = BTreeSet::new();
    let vol = desk::volumes();
    let out = |dev: &str| vol.iter().any(|v| v.dev == dev && v.out);
    let d = sysinfo::Disks::new_with_refreshed_list();
    let d = d.iter().flat_map(|d| d.iter());
    let mut v: Vec<Drive> = d
        .filter(|d| !d.mount_point().starts_with("/boot"))
        .map(|d| {
            let (m, dev) = (
                d.mount_point().to_owned(),
                d.name().to_string_lossy().into_owned(),
            );
            let name = if m == Path::new("/") {
                "Système".into()
            } else {
                m.file_name().map_or(m.display().to_string(), |n| {
                    n.to_string_lossy().into_owned()
                })
            };
            Drive {
                name,
                used: d.total_space() - d.available_space(),
                total: d.total_space(),
                out: out(&dev),
                dev,
                at: Some(m),
            }
        })
        .filter(|d| d.total > 2_000_000_000 || d.out)
        .collect();
    // Un même volume monté plusieurs fois (sous-volumes btrfs) n'apparaît qu'une fois.
    v.sort_by_key(|d| d.at.as_ref().map(|p| p.as_os_str().len()));
    v.retain(|d| cfg!(windows) || seen.insert(d.dev.clone()));
    v.extend(
        vol.into_iter()
            .filter(|x| x.at.is_none() && !seen.contains(&x.dev))
            .map(|x| Drive {
                name: x.name,
                at: None,
                used: 0,
                total: 0,
                dev: x.dev,
                out: x.out,
            }),
    );
    v
}

impl Pane {
    /// Reçoit ce que les tâches de fond ont produit.
    fn sync(&mut self) {
        let c = self.ctx.clone();
        self.img.poll(&c);
        let got = self
            .incoming
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((d, r)) = got
            && d == self.dir()
        {
            match r {
                Ok(v) => {
                    self.raw = v;
                    self.err = None
                }
                Err(e) => {
                    self.raw.clear();
                    self.err = Some(e)
                }
            }
            self.loaded = Some(d);
            self.refresh();
            self.measure();
        }
        if let Some(x) = self.deep.take(std::time::Duration::ZERO)
            && x.0 == self.dir()
            && !self.tabs[self.cur].q.is_empty()
        {
            self.found = x;
            self.show()
        }
        let news = std::mem::take(&mut *self.news.lock().unwrap_or_else(|e| e.into_inner()));
        for n in news {
            self.hear(n)
        }
        if self.resort.swap(false, Relaxed) && self.sort == Sort::Size {
            self.refresh()
        }
        if self.tabs[self.cur].q.trim() != self.last_q {
            self.tabs[self.cur].sel.clear();
            self.refresh()
        }
        let mut fin = false;
        let mut said = None;
        let mut errs = vec![];
        self.jobs.retain(|j| {
            let j = j.lock().unwrap_or_else(|e| e.into_inner());
            fin |= j.done;
            if j.done && j.error.is_none() {
                said = Some(if j.prog.cancel.load(Relaxed) {
                    ("Arrêté".into(), j.back)
                } else {
                    (j.said.clone(), j.back)
                })
            }
            errs.extend(j.error.clone());
            !j.done
        });
        if fin {
            self.load();
            self.sh.stale.store(true, Relaxed);
            if self.bin.is_some() {
                self.open_bin()
            }
        }
        if let Some((m, back)) = said {
            self.say(m, false);
            self.regret = back
        }
        for e in errs {
            self.say(e, true)
        }
        // Au repos, rien à redessiner ; un message s'efface tout seul.
        if self
            .msg
            .as_ref()
            .is_some_and(|m| m.1.elapsed().as_secs() > 10)
        {
            self.msg = None
        }
        if self.msg.is_some() || !self.jobs.is_empty() {
            c.request_repaint_after_secs(1.1)
        }
    }
    fn hear(&mut self, n: News) {
        match n {
            News::Stale(d) => {
                if d == self.dir() {
                    self.load()
                }
            }
            News::Paste(Clip::Files(v, cut), d) if !v.is_empty() => self.bring(v, cut, d),
            News::Paste(..) => self.say("Aucun fichier à coller", false),
            News::Made(p) => self.made(p, false),
            News::Say(m, bad) => self.say(m, bad),
            News::Go(p) => self.go(p),
            News::Bin(r) => {
                if let Some(b) = &mut self.bin {
                    b.got(r)
                }
            }
            News::With(p, m, fit, rest) => {
                if let Some(Sheet::With(w)) = &mut self.sheet
                    && w.path == p
                {
                    w.data = Some((m, fit, rest))
                }
            }
        }
    }
}

/// Aperçu du fichier choisi, lu en tâche de fond.
#[derive(Default, Clone)]
struct Look {
    path: PathBuf,
    text: String,
    kids: Vec<(String, bool)>,
    count: usize,
}
fn look(p: &Path) -> Look {
    let mut l = Look {
        path: p.into(),
        ..Default::default()
    };
    if p.is_dir() {
        let mut v: Vec<(String, bool)> = std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    e.file_type().is_ok_and(|t| t.is_dir()),
                )
            })
            .collect();
        l.count = v.len();
        v.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| natural(&crate::index::fold(&a.0), &crate::index::fold(&b.0)))
        });
        v.truncate(40);
        l.kids = v;
    } else if p.is_file() && !is_image(p) {
        use std::io::Read;
        let mut b = vec![];
        if let Ok(f) = std::fs::File::open(p) {
            let _ = f.take(24_000).read_to_end(&mut b);
        }
        // Du texte, ou rien : un binaire affiché en vrac n'apprend rien.
        let end = match std::str::from_utf8(&b) {
            Ok(_) => b.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => 0,
        };
        b.truncate(end);
        if !b.contains(&0) {
            l.text = String::from_utf8(b)
                .unwrap_or_default()
                .replace('\t', "    ")
        }
    }
    l
}

pub struct Files {
    s: S,
    sh: Arc<Common>,
    panes: Vec<Pane>,
    cur: usize,
    keep: bool,
    look: Look,
    asked: PathBuf,
    got: Arc<Mutex<Option<Look>>>,
    hint: bool,
}
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Session {
    panes: Vec<(Vec<PathBuf>, usize)>,
    cur: usize,
}
fn session() -> PathBuf {
    data_dir().join("onglets.json")
}

impl Files {
    pub fn new(ctx: &Context, s: &S, arg: &str) -> Files {
        let from = desk::from_uri(arg).map(|p| p.to_string_lossy().into_owned());
        let arg = from.as_deref().unwrap_or(arg);
        let sh: Arc<Common> = Default::default();
        *sh.places.lock().unwrap_or_else(|e| e.into_inner()) = places();
        let mut panes = vec![];
        let mut cur = 0;
        // Sans dossier demandé, on retrouve les onglets de la dernière fois.
        if arg.is_empty()
            && let Ok(l) = std::fs::read(session())
                .map_err(|_| ())
                .and_then(|b| serde_json::from_slice::<Session>(&b).map_err(|_| ()))
        {
            for (dirs, at) in l.panes.into_iter().take(2) {
                let dirs: Vec<PathBuf> = dirs
                    .into_iter()
                    .filter(|d| there(d) != Some(false))
                    .take(40)
                    .collect();
                let Some(d) = dirs.get(at).or(dirs.first()) else {
                    continue;
                };
                let mut p = Pane::new(ctx, s, &d.to_string_lossy(), panes.len(), &sh);
                p.cur = at.min(dirs.len() - 1);
                p.tabs = dirs.into_iter().map(Tab::new).collect();
                panes.push(p);
            }
            cur = l.cur.min(panes.len().saturating_sub(1));
        }
        if panes.is_empty() {
            panes.push(Pane::new(ctx, s, arg, 0, &sh))
        }
        let hint = cfg!(target_os = "linux") && {
            let c = &s.get().cfg;
            !c.files_asked && !c.files_default
        };
        let f = Files {
            s: s.clone(),
            sh,
            panes,
            cur,
            keep: arg.is_empty(),
            look: Look::default(),
            asked: PathBuf::new(),
            got: Default::default(),
            hint,
        };
        f.read_drives(ctx);
        // Clé branchée, disque ouvert ou retiré : la liste suit toute seule.
        let (sh, c) = (Arc::downgrade(&f.sh), ctx.clone());
        spawn("disques", move || {
            let mut was = desk::volumes_stamp();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let (Some(sh), n) = (sh.upgrade(), desk::volumes_stamp()) else {
                    return;
                };
                if std::mem::replace(&mut was, n) != n {
                    sh.stale.store(true, Relaxed);
                    c.request_repaint()
                }
            }
        });
        f
    }
    fn read_drives(&self, c: &Context) {
        let (sh, c) = (self.sh.clone(), c.clone());
        spawn("disques", move || {
            let v = drives();
            let mut l = places();
            l.retain(|x| x.2.is_dir());
            *sh.places.lock().unwrap_or_else(|e| e.into_inner()) = l;
            *sh.drives.lock().unwrap_or_else(|e| e.into_inner()) = v;
            c.request_repaint()
        });
    }
    /// Les volets quittent le disque avant qu'on le retire : ouverts dessus, ils l'en empêcheraient.
    fn eject(&mut self, d: Drive) {
        let (Some(at), home) = (d.at, dirs::home_dir().unwrap_or_default()) else {
            return;
        };
        for p in &mut self.panes {
            let here = p.dir().starts_with(&at);
            for t in &mut p.tabs {
                if t.dir.starts_with(&at) {
                    *t = Tab::new(home.clone())
                }
            }
            if here {
                p.load()
            }
        }
        self.asked = PathBuf::new();
        let p = &mut self.panes[self.cur];
        p.say(format!("Éjection de {}…", d.name), false);
        p.later("ejection", move || {
            std::thread::sleep(std::time::Duration::from_millis(300)); // le temps que les lectures en cours s'arrêtent
            Some(match desk::eject(&d.dev) {
                Ok(()) => News::Say(format!("{} peut être débranché", d.name), false),
                Err(e) => News::Say(e, true),
            })
        });
    }
    /// Posée une seule fois : sans cela, les dossiers continuent de s'ouvrir ailleurs et Lucarne reste oubliée.
    fn offer(&mut self, ui: &mut Ui, t: &Theme) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        rr(ui.painter(), r, R_CARD, t.surface);
        text(
            ui.painter(),
            pos2(r.left() + 22.0, r.center().y),
            Align2::CENTER_CENTER,
            ic::FOLDER_OPEN,
            icon(18.0),
            t.accent,
        );
        text_clip(
            ui.painter(),
            pos2(r.left() + 42.0, r.center().y),
            Align2::LEFT_CENTER,
            "Ouvrir tous les dossiers de l'ordinateur ici ?",
            semi(13.0),
            t.text,
            r.width() - 260.0,
        );
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(r.shrink2(vec2(8.0, 7.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        let yes = button(&mut u, "", "Oui", true, t)
            .on_hover_text("Réversible : Réglages, Données, Explorateur par défaut")
            .clicked();
        if yes || button(&mut u, "", "Non merci", false, t).clicked() {
            self.hint = false;
            let r = if yes {
                desk::manager(Some(true))
            } else {
                Ok(false)
            };
            pref(&self.s, |c| {
                (c.files_asked, c.files_default) = (true, r == Ok(true))
            });
            let p = &mut self.panes[self.cur];
            match r {
                Ok(true) => p.say("C'est fait : les dossiers s'ouvriront ici", false),
                Err(e) => p.say(e, true),
                _ => {}
            }
        }
    }
    fn preview(&mut self, ui: &mut Ui, t: &Theme) {
        let p = &mut self.panes[self.cur];
        let sel = &p.tabs[p.cur].sel;
        let e = if sel.len() == 1 {
            sel.first().and_then(|i| p.list.get(*i)).cloned()
        } else {
            None
        };
        let r = ui.available_rect_before_wrap();
        rr(ui.painter(), r, R_CARD, t.surface);
        let Some(e) = e else {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                if sel.is_empty() {
                    "Choisis un fichier".to_owned()
                } else {
                    format!("{} éléments", sel.len())
                },
                regular(13.0),
                t.dim,
            );
            return;
        };
        if self.asked != e.path {
            self.asked = e.path.clone();
            let (g, c, q) = (self.got.clone(), ui.ctx().clone(), e.path.clone());
            spawn("apercu", move || {
                let l = look(&q);
                *g.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
                c.request_repaint();
            });
        }
        if let Some(l) = self.got.lock().unwrap_or_else(|e| e.into_inner()).take()
            && l.path == self.asked
        {
            self.look = l
        }
        let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink(14.0)));
        u.set_clip_rect(r);
        ScrollArea::vertical()
            .id_salt(&e.path)
            .auto_shrink(false)
            .show(&mut u, |ui| {
                let w = ui.available_width();
                let tex = is_image(&e.path)
                    .then(|| p.img.get(&format!("grand:{}", e.path.display()), 720))
                    .flatten();
                let h = tex.as_ref().map_or(96.0, |x| {
                    let s = x.resolution_vec2();
                    (w * s.y / s.x).min(340.0)
                });
                let (q, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                match &tex {
                    Some(x) => {
                        let s = x.resolution_vec2();
                        let k = (q.width() / s.x).min(q.height() / s.y);
                        cover(
                            ui.painter(),
                            Rect::from_center_size(q.center(), s * k),
                            R_CTRL,
                            x,
                            1.0,
                        )
                    }
                    None => {
                        text(
                            ui.painter(),
                            q.center(),
                            Align2::CENTER_CENTER,
                            kind_icon(&e.path, e.dir),
                            if e.dir { icon_fill(56.0) } else { icon(56.0) },
                            if e.dir { t.fill } else { t.dim },
                        );
                    }
                }
                ui.add_space(8.0);
                ui.add(Label::new(RichText::new(&e.name).font(semi(15.0))).wrap());
                let size = if e.dir {
                    self.sh
                        .sizes
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&e.path)
                        .map(|s| s.0)
                } else {
                    Some(e.size)
                };
                let mut facts = vec![];
                if let Some(n) = size {
                    facts.push(human(n))
                }
                let ready = self.look.path == e.path;
                if e.dir && ready {
                    facts.push(elems(self.look.count))
                }
                if let Some(x) = &tex
                    && x.resolution_vec2().max_elem() < 700.0
                {
                    let s = x.resolution_vec2();
                    facts.push(format!("{} × {}", s.x, s.y))
                }
                ui.label(
                    RichText::new(facts.join("   ·   "))
                        .font(regular(12.0))
                        .color(t.dim),
                );
                ui.label(RichText::new(when(e.at)).font(regular(12.0)).color(t.dim));
                if !ready {
                    return;
                }
                ui.add_space(8.0);
                if !self.look.text.is_empty() {
                    ui.add(
                        Label::new(
                            RichText::new(&self.look.text)
                                .font(FontId::monospace(12.0))
                                .color(t.text),
                        )
                        .wrap()
                        .selectable(true),
                    );
                }
                for (n, d) in &self.look.kids {
                    ui.label(
                        RichText::new(format!("{}  {n}", if *d { ic::FOLDER } else { ic::FILE }))
                            .font(regular(12.0))
                            .color(if *d { t.text } else { t.dim }),
                    );
                }
            });
    }
}

impl Tool for Files {
    fn close(&mut self) {
        // Une fenêtre ouverte sur un dossier précis ne remplace pas la session habituelle.
        if self.keep {
            save(
                &session(),
                &Session {
                    panes: self
                        .panes
                        .iter()
                        .map(|p| (p.tabs.iter().map(|t| t.dir.clone()).collect(), p.cur))
                        .collect(),
                    cur: self.cur,
                },
            );
        }
        for p in &mut self.panes {
            p.nav.fetch_add(1, Relaxed);
            p.img.clear_all();
            p.list.clear();
            p.raw.clear();
        }
    }
    fn input(&mut self, c: &Context, raw: &mut RawInput) {
        // Dans un champ, le texte copié ; ailleurs, des fichiers, que le volet lira lui-même.
        if c.egui_wants_keyboard_input() {
            return;
        }
        for e in &mut raw.events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers: m,
                ..
            } = e
            else {
                continue;
            };
            if (*key == Key::V && m.command && !m.alt && !m.shift)
                || *key == Key::Paste
                || (*key == Key::Insert && m.shift)
            {
                *e = egui::Event::Paste(String::new())
            }
        }
    }
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        let c = ui.ctx().clone();
        for p in &mut self.panes {
            p.sync()
        }
        if self.sh.stale.swap(false, Relaxed) {
            self.read_drives(&c)
        }
        self.cur = self.cur.min(self.panes.len() - 1);
        let drop: Vec<PathBuf> = c.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .collect()
        });
        if c.input(|i| i.key_pressed(Key::F6)) {
            self.cur = (self.cur + 1) % self.panes.len()
        }
        let act = &mut self.panes[self.cur];
        if !drop.is_empty() {
            let d = act.dir();
            act.bring(drop, false, d)
        }
        if c.input(|i| i.pointer.button_pressed(PointerButton::Extra1)) {
            act.hist(true)
        }
        if c.input(|i| i.pointer.button_pressed(PointerButton::Extra2)) {
            act.hist(false)
        }
        Panel::left("lieux")
            .exact_size(212.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(8)))
            .show(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| act.sidebar(ui, &t));
            });
        if self.s.get().cfg.files_preview {
            Panel::right("apercu")
                .exact_size(300.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::NONE.fill(t.bg).inner_margin(Margin {
                    left: 0,
                    right: 12,
                    top: 8,
                    bottom: 8,
                }))
                .show(ui, |ui| self.preview(ui, &t));
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg).inner_margin(Margin {
                left: 4,
                right: 12,
                top: 8,
                bottom: 8,
            }))
            .show(ui, |ui| {
                if self.hint {
                    self.offer(ui, &t);
                    ui.add_space(4.0)
                }
                let full = ui.available_rect_before_wrap();
                let n = self.panes.len();
                let w = (full.width() - 16.0 * (n - 1) as f32) / n as f32;
                if let Some(m) = c.input(|i| {
                    i.pointer
                        .any_pressed()
                        .then(|| i.pointer.interact_pos())
                        .flatten()
                }) && n > 1
                    && full.contains(m)
                    && c.layer_id_at(m)
                        .is_none_or(|l| l.order == Order::Background)
                {
                    self.cur = if m.x > full.center().x { 1 } else { 0 }
                }
                for i in 0..n {
                    let r = Rect::from_min_size(
                        pos2(full.left() + i as f32 * (w + 16.0), full.top()),
                        vec2(w, full.height()),
                    );
                    let mut u = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("volet", i)));
                    u.set_clip_rect(r.expand(3.0));
                    (self.panes[i].active, self.panes[i].pair) = (i == self.cur, n > 1);
                    self.panes[i].header(&mut u, &t);
                    u.add_space(8.0);
                    self.panes[i].body(&mut u, &t);
                    self.panes[i].bulk_ui(ui, &t);
                    self.panes[i].sheet_ui(ui, &t);
                }
            });
        // Étiquette qui suit le curseur pendant un glisser.
        if let Some(d) = DragAndDrop::payload::<Drag>(&c)
            && let Some(m) = c.input(|i| i.pointer.interact_pos())
        {
            let l = format!(
                "{} {}",
                if c.input(|i| i.modifiers.command) {
                    "Copier"
                } else {
                    "Déposer"
                },
                if let [p] = &d.0[..] {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .chars()
                        .take(40)
                        .collect()
                } else {
                    format!("{} éléments", d.0.len())
                }
            );
            let p = c.layer_painter(LayerId::new(Order::Tooltip, Id::unique("glisse")));
            let w = width(&p, &l, semi(12.0)) + 24.0;
            let r = Rect::from_min_size(m + vec2(14.0, 10.0), vec2(w, 30.0));
            rr(&p, r, R_CTRL, t.fill);
            text(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                l,
                semi(12.0),
                t.on_accent,
            );
            c.request_repaint();
        }
        if let Some(d) = self.panes[self.cur].eject.take() {
            self.eject(d)
        }
        match self.panes[self.cur].want.take() {
            Some("dual") => {
                if self.panes.len() > 1 {
                    let p = &self.panes[1 - self.cur];
                    if p.jobs.is_empty() {
                        self.panes.remove(1 - self.cur);
                        self.panes[0].n = 0;
                        self.cur = 0
                    } else {
                        self.panes[self.cur].say("L'autre volet travaille encore", true)
                    }
                } else {
                    let d = self.panes[0].dir();
                    let mut p = Pane::new(&c, &self.s, &d.to_string_lossy(), 1, &self.sh);
                    p.grid = self.panes[0].grid;
                    self.panes.push(p);
                    self.cur = 1
                }
            }
            Some("preview") => pref(&self.s, |c| c.files_preview ^= true),
            Some("grid") => {
                let g = self.panes[self.cur].grid;
                pref(&self.s, |c| c.files_grid = g)
            }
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
    /// Une vraie souris et un vrai clavier sur un vrai dossier, sans écran.
    struct Essai {
        f: Files,
        c: Context,
        d: PathBuf,
        n: f64,
    }
    impl Essai {
        fn new(name: &str) -> Essai {
            let d = std::env::temp_dir()
                .join(format!("lucarne-fichiers-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(d.join("a")).unwrap();
            for n in ["b.txt", "c.txt", "d.txt", "e.txt"] {
                std::fs::write(d.join(n), n).unwrap()
            }
            let (c, s) = (Context::default(), Shared::demo());
            crate::fonts::wear_now(&c, &Default::default());
            {
                let g = &mut s.get().cfg;
                g.files_asked = true;
                g.files_sizes = false;
            }
            let mut e = Essai {
                f: Files::new(&c, &s, &d.to_string_lossy()),
                c,
                d,
                n: 0.0,
            };
            e.until(|f| f.panes[0].loaded.is_some());
            e
        }
        fn pas(&mut self, events: Vec<egui::Event>) {
            self.n += 1.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
                time: Some(self.n / 60.0),
                focused: true,
                events,
                ..Default::default()
            };
            let mut o = self.c.clone().run_ui(raw, |ui| self.f.ui(ui));
            o.textures_delta.clear();
        }
        fn until(&mut self, ok: impl Fn(&Files) -> bool) {
            for _ in 0..400 {
                self.pas(vec![]);
                if ok(&self.f) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5))
            }
            panic!("rien ne vient")
        }
        fn drag(&mut self, a: Pos2, b: Pos2) {
            let press = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.pas(vec![egui::Event::PointerMoved(a)]);
            self.pas(vec![press(a, true)]);
            for i in 1..=6 {
                self.pas(vec![egui::Event::PointerMoved(a.lerp(b, i as f32 / 6.0))])
            }
            self.pas(vec![press(b, false)]);
            self.pas(vec![]);
        }
        fn names(&self) -> Vec<String> {
            self.f.panes[0]
                .chosen()
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        }
        /// Le bouton « réserve » : juste avant la colonne des dates.
        fn quick_x(&self) -> f32 {
            1000.0 - 10.0 - 8.0 - 260.0 - 16.0 - 12.0
        }
        /// Milieu vertical de la ligne `i`.
        fn row(&self, i: usize) -> f32 {
            10.0 + 38.0 + 6.0 + 28.0 + 34.0 * i as f32 + 17.0 + 6.0
        }
    }
    impl Drop for Essai {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.d);
        }
    }
    #[test]
    fn cadre_et_glisser() {
        let mut e = Essai::new("cadre");
        let (y1, y3) = (e.row(1), e.row(3));
        // À côté du nom : un cadre, qui choisit ce qu'il touche.
        e.drag(pos2(700.0, y1), pos2(900.0, y3));
        assert_eq!(e.names(), ["b.txt", "c.txt", "d.txt"]);
        // Par le nom : le fichier part dans le dossier.
        let y0 = e.row(0);
        e.drag(pos2(275.0, e.row(4)), pos2(275.0, y0));
        let to = e.d.join("a/e.txt");
        e.until(|_| to.exists());
        assert!(!e.d.join("e.txt").exists());
    }
    /// Au survol, un clic confie le fichier à la barre sans l'ouvrir ni le choisir. Sans barre, c'est dit.
    #[test]
    fn vers_l_encoche_au_survol() {
        let mut e = Essai::new("encoche");
        let y = e.row(2);
        // La réserve, au bout de la colonne du nom.
        let at = pos2(e.quick_x(), y);
        e.pas(vec![egui::Event::PointerMoved(at)]);
        e.pas(vec![]);
        e.drag(at, at);
        e.until(|f| f.panes[0].msg.as_ref().is_some_and(|m| m.2));
        assert!(e.names().is_empty(), "{:?}", e.names());
        // Au clavier, sur ce qui est choisi.
        e.f.panes[0].msg = None;
        e.f.panes[0].tabs[0].sel = [1].into();
        e.pas(vec![egui::Event::Key {
            key: Key::E,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
        }]);
        e.until(|f| f.panes[0].msg.is_some());
    }
    #[test]
    fn cherche_aussi_dans_les_sous_dossiers() {
        let mut e = Essai::new("profond");
        std::fs::write(e.d.join("a/bonjour.txt"), "x").unwrap();
        let d = e.d.clone();
        e.f.panes[0].s.get().cfg.roots = vec![d];
        assert!(
            e.f.sh
                .index
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none(),
            "rien n'est lu tant qu'on ne cherche pas"
        );
        e.pas(vec![egui::Event::Text("b".into())]);
        e.until(|f| {
            f.panes[0]
                .list
                .iter()
                .map(|x| x.name.as_str())
                .eq(["b.txt", "bonjour.txt"])
        });
        // Un dossier qui change ailleurs se remet à jour sans qu'on touche à rien.
        std::fs::write(e.d.join("beau.txt"), "x").unwrap();
        e.until(|f| f.panes[0].list.iter().any(|x| x.name == "beau.txt"));
    }
    #[test]
    fn nom_deja_pris_demande() {
        let mut e = Essai::new("demande");
        std::fs::write(e.d.join("a/b.txt"), "ancien").unwrap();
        let (src, to) = (vec![e.d.join("b.txt")], e.d.join("a"));
        e.f.panes[0].bring(src, true, to);
        for _ in 0..5 {
            e.pas(vec![])
        }
        // Rien ne bouge tant qu'on n'a pas répondu, et Échap renonce.
        assert!(
            matches!(e.f.panes[0].sheet, Some(Sheet::Clash { .. })) && e.f.panes[0].jobs.is_empty()
        );
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        e.pas(vec![key(Key::Escape)]);
        e.pas(vec![]);
        assert!(e.f.panes[0].sheet.is_none() && e.d.join("b.txt").exists());
        assert_eq!(
            std::fs::read_to_string(e.d.join("a/b.txt")).unwrap(),
            "ancien"
        );
    }
}
