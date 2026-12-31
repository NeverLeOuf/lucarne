//! Services communs : statistiques, index, météo, paroles, actions, icônes.
use crate::{index::Index, state::*, sys, theme::Seed};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name(name.into())
        .stack_size(1 << 20)
        .spawn(f);
}

/// Coller sans jamais attendre : le texte est lu à part. L'application qui l'a copié peut être figée ; passé ce délai, on renonce.
pub const PASTE: Duration = Duration::from_millis(800);
#[derive(Default, Clone)]
pub struct Paste(Arc<(Mutex<Vec<String>>, AtomicUsize)>);
impl Paste {
    pub fn ask(&self, wake: impl FnOnce() + Send + 'static) {
        self.with(|| sys::paste(PASTE), wake)
    }
    fn with(
        &self,
        read: impl FnOnce() -> Option<String> + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) {
        // Ctrl+V martelé devant une application figée ne doit pas empiler les threads.
        if self.0.1.fetch_add(1, Relaxed) >= 4 {
            self.0.1.fetch_sub(1, Relaxed);
            return;
        }
        let (me, at) = (self.0.clone(), Instant::now());
        spawn("coller", move || {
            let t = read();
            me.1.fetch_sub(1, Relaxed);
            // Trop tard, le curseur a pu changer de champ.
            let Some(t) = t.filter(|t| !t.is_empty() && at.elapsed() < PASTE * 2) else {
                return;
            };
            me.0.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(t.replace("\r\n", "\n"));
            wake();
        });
    }
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    /// Avant chaque image d'une fenêtre : Ctrl+C, X et V deviennent copier, couper et coller.
    pub fn keys(&self, c: &egui::Context, raw: &mut egui::RawInput) {
        use egui::{Event, Key};
        raw.events.retain_mut(|e| {
            let Event::Key {
                key,
                pressed: true,
                modifiers: m,
                ..
            } = e
            else {
                return true;
            };
            let ctrl = m.command && !m.alt && !m.shift;
            match key {
                Key::C | Key::Insert if ctrl => *e = Event::Copy,
                Key::X if ctrl => *e = Event::Cut,
                Key::Copy => *e = Event::Copy,
                Key::Cut => *e = Event::Cut,
                Key::Delete if m.shift && !m.command && !m.alt && c.text_edit_focused() => {
                    *e = Event::Cut
                }
                Key::V if ctrl => {
                    self.ask_for(c);
                    return false;
                }
                Key::Paste => {
                    self.ask_for(c);
                    return false;
                }
                Key::Insert if m.shift => {
                    self.ask_for(c);
                    return false;
                }
                _ => {}
            }
            true
        });
        raw.events.extend(self.take().into_iter().map(Event::Paste));
    }
    fn ask_for(&self, c: &egui::Context) {
        let c = c.clone();
        self.ask(move || c.request_repaint())
    }
}
/// Ce qui vient d'être copié dans une fenêtre part vers le bureau, pas seulement vers elle-même.
pub fn copied(c: &egui::Context) {
    let t = c.output(|o| {
        o.commands.iter().rev().find_map(|x| {
            if let egui::OutputCommand::CopyText(t) = x {
                Some(t.clone())
            } else {
                None
            }
        })
    });
    if let Some(t) = t {
        spawn("copier", move || {
            let _ = sys::copy(&t);
        })
    }
}

pub fn start(s: &S) {
    let (tx, rx) = std::sync::mpsc::channel::<Action>();
    *s.tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    let c = s.clone();
    crate::guard::service("casque", move || crate::headset::follow(&c));
    let s2 = s.clone();
    spawn("actions", move || {
        let mut next: Option<Action> = None;
        while let Some(mut a) = next.take().or_else(|| rx.recv().ok()) {
            // Un curseur qu'on fait glisser n'envoie que sa dernière valeur.
            while matches!(
                a,
                Action::Volume(_) | Action::Brightness(_) | Action::StreamVolume(..)
            ) {
                match rx.try_recv() {
                    Ok(b)
                        if std::mem::discriminant(&a) == std::mem::discriminant(&b)
                            && !matches!((&a, &b), (Action::StreamVolume(x, _), Action::StreamVolume(y, _)) if x != y) =>
                    {
                        a = b
                    }
                    Ok(b) => {
                        next = Some(b);
                        break;
                    }
                    Err(_) => break,
                }
            }
            if crate::guard::catch(|| run(&s2, a)).is_none() {
                s2.toast("Cette action a eu un souci")
            }
        }
    });
    let s2 = s.clone();
    crate::guard::service("apps", move || {
        loop {
            let news = sys::AppsWatch::new();
            let apps = sys::apps();
            s2.update(|d| {
                let ch = *d.apps != apps;
                if ch {
                    d.apps = Arc::new(apps)
                }
                ch
            });
            // Une application installée ou retirée se voit en une seconde ; relecture complète de temps en temps, plus
            // souvent là où les sous-dossiers ne sont pas suivis.
            let far = if cfg!(target_os = "linux") { 1800 } else { 120 };
            news.wait(Duration::from_secs(far))
        }
    });
    let s2 = s.clone();
    crate::guard::service("index", move || {
        peek(&s2);
        follow(&s2)
    });
    let s2 = s.clone();
    crate::guard::service("stats", move || stats(&s2));
    let s2 = s.clone();
    crate::guard::service("web", move || web(&s2));
    s.recover();
    spawn("vignettes", || {
        // Avant la 0.32, elles restaient sur le disque, où une image effacée laissait la sienne.
        if let Some(c) = dirs::cache_dir() {
            let _ = std::fs::remove_dir_all(c.join("lucarne/vignettes"));
        }
        trim_thumbs(THUMBS)
    });
    let s2 = s.clone();
    crate::guard::service("look", move || look(&s2));
    let s2 = s.clone();
    crate::guard::service("agendas", move || crate::agendas::run(&s2));
    let s2 = s.clone();
    crate::guard::service("agents", move || crate::agents::run(&s2));
    let s2 = s.clone();
    crate::guard::service("telechargements", move || crate::grab::run(&s2));
    crate::vault::open(s, false);
    let s2 = s.clone();
    crate::guard::service("partage", move || crate::share::run(&s2));
    let s2 = s.clone();
    crate::guard::service("kdeconnect", move || sys::phone::run(&s2));
    sys::start(s);
    let s2 = s.clone();
    spawn("coller", move || {
        let ok = sys::paste::ready();
        s2.get().can_paste = ok
    });
}

/// La fenêtre du Moniteur, s'il est ouvert.
fn monitor_window(w: &[Win]) -> Option<String> {
    #[cfg(target_os = "linux")]
    let ours = |w: &&Win| w.app == "lucarne-tasks";
    // Windows ne donne que l'exécutable, le même pour tous nos outils : le titre les distingue.
    #[cfg(windows)]
    let me = std::env::current_exe().unwrap_or_default();
    #[cfg(windows)]
    let ours = |w: &&Win| w.title == "Moniteur" && Path::new(&w.app) == me;
    w.iter().find(ours).map(|w| w.id.clone())
}

fn run(s: &S, a: Action) {
    let r = match a {
        Action::Copy(t) => {
            s.get().own_copy = Some(t.clone());
            sys::copy(&t)
        }
        Action::Note(t) => {
            s.get().store.jot(&t);
            s.save_store();
            s.toast("Noté : c'est dans la Journée, onglet Notes");
            Ok(())
        }
        Action::Paste(x, to) => crate::paste::run(s, x, to),
        Action::CopyImage(p) => sys::copy_image(&p),
        Action::Pin(p) => {
            let s = s.clone();
            let (from, on) = {
                let mut d = s.get();
                (d.pin_from.take(), std::mem::take(&mut d.pin_on))
            };
            spawn("epingle", move || match crate::pin::load(&p) {
                Ok(mut pin) => {
                    pin.from = from;
                    pin.on = on;
                    s.pin(pin)
                }
                Err(why) => s.toast(why),
            });
            Ok(())
        }
        Action::Secret(t) => crate::vault::copy(t),
        Action::CopyFiles(v) => sys::copy_files(&v).map(|_| {
            s.toast(if v.len() > 1 {
                "Fichiers copiés, prêts à coller"
            } else {
                "Fichier copié, prêt à coller"
            })
        }),
        // Sans identifiant : une commande tapée, qu'on ne retient pas.
        Action::Launch(app) if app.id.is_empty() => sys::launch(&app),
        Action::Launch(app) => {
            {
                let st = &mut s.get().store;
                st.used(&app.id);
                st.opened(format!("app:{}", app.id), chrono::Local::now().timestamp())
            }
            s.save_store();
            sys::launch(&app)
        }
        Action::Open(p) => {
            // Un raccourci de la liste des récents de Windows n'est pas le fichier : il ne compte pas.
            if p.extension().is_none_or(|e| e != "lnk") {
                let st = &mut s.get().store;
                st.used(&p.to_string_lossy());
                st.opened(
                    format!("file:{}", p.display()),
                    chrono::Local::now().timestamp(),
                )
            }
            s.save_store();
            sys::open(&p)
        }
        Action::Url(u) if u.starts_with("https://") || u.starts_with("http://") => {
            sys::open(Path::new(&u))
        }
        Action::Url(_) => Err("Adresse refusée".into()),
        Action::Trash(p) => trash::delete(&p)
            .map(|_| s.toast("Mis à la corbeille"))
            .map_err(|e| e.to_string()),
        Action::Terminal(p) => sys::terminal(&p),
        Action::Save => {
            s.save_store();
            Ok(())
        }
        Action::Reveal(p) => sys::reveal(&p),
        // Dans la barre, les réglages sont un panneau et non une fenêtre.
        Action::Tool(v) if v.first().is_some_and(|x| x == "settings") => {
            s.update(|d| {
                d.cmds.push(Cmd::Prefs);
                true
            });
            Ok(())
        }
        Action::Tool(v) => tool(&v),
        // Déjà ouvert : la même fenêtre revient devant, à la bonne page.
        Action::Monitor(p) => {
            // Cherchée avant : dans le `match`, l'état resterait pris jusqu'à la fin.
            let open = monitor_window(&s.get().windows);
            match open {
                Some(id) => {
                    p.leave();
                    sys::act(s, Action::Focus(id))
                }
                None => tool(&["tasks".into(), p.arg()]),
            }
        }
        a => sys::act(s, a),
    };
    if let Err(e) = r {
        s.toast(e);
    }
}

/// Elles vivent en mémoire vive : au-delà, les plus anciennes s'en vont.
const THUMBS: u64 = 12 << 20;
/// Une image vient d'être effacée pour de bon : sa vignette aussi. Les autres se referont.
pub fn forget_thumbs() {
    let _ = std::fs::remove_dir_all(thumbs());
}
/// Ne garde, parmi les fichiers de ce dossier qui commencent ainsi, que les `n` plus récents et `max` octets. Ceux de
/// `keep` restent.
pub fn prune(dir: &Path, start: &str, n: usize, max: u64, keep: impl Fn(&Path) -> bool) {
    let mut v: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(start))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    v.sort();
    let (mut count, mut size) = (0, 0u64);
    for (_, len, p) in v.into_iter().rev() {
        (count, size) = (count + 1, size.saturating_add(len));
        if (count > n || size > max) && !keep(&p) {
            let _ = std::fs::remove_file(p);
        }
    }
}
/// Écrit une petite image sans qu'on puisse la lire à moitié faite.
pub fn put_png(f: &Path, px: &[u8], w: u32, h: u32) -> Option<()> {
    static N: AtomicUsize = AtomicUsize::new(0);
    std::fs::create_dir_all(f.parent()?).ok()?;
    let tmp = f.with_extension(format!(
        "{}-{}",
        std::process::id(),
        N.fetch_add(1, Relaxed)
    ));
    let (kind, png) = (image::ColorType::Rgba8, image::ImageFormat::Png);
    let ok = image::save_buffer_with_format(&tmp, px, w, h, kind, png).is_ok()
        && std::fs::rename(&tmp, f).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok.then_some(())
}
pub fn trim_thumbs(max: u64) {
    let mut v: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(thumbs())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut n: u64 = v.iter().map(|x| x.1).sum();
    if n <= max {
        return;
    }
    v.sort();
    for (_, l, p) in v {
        if n <= max / 2 {
            break;
        }
        n -= l;
        let _ = std::fs::remove_file(p);
    }
}
pub fn tool(args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(exe);
    c.args(args);
    detach(c)
}

pub fn detach(#[allow(unused_mut)] mut c: std::process::Command) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let mut c = crate::sys::apart(c);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut ch = c
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("{} : {e}", c.get_program().to_string_lossy()))?;
    spawn("wait", move || {
        let _ = ch.wait();
    });
    Ok(())
}

type Task<T> = Box<dyn FnOnce() -> T + Send>;
/// La dernière réponse et son numéro ; vide si le travail a échoué.
type Slot<T> = Arc<(Mutex<Option<(u64, Option<T>)>>, Condvar)>;
/// Un travail à part dont seule la dernière demande compte : la frappe n'attend jamais une recherche dépassée.
pub struct Latest<T> {
    tx: std::sync::mpsc::Sender<(u64, Task<T>)>,
    got: Slot<T>,
    asked: u64,
    had: u64,
}
impl<T: Send + 'static> Latest<T> {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<(u64, Task<T>)>();
        let got: Slot<T> = Default::default();
        let (out, c) = (got.clone(), ctx.clone());
        spawn("recherche", move || {
            while let Ok(mut x) = rx.recv() {
                while let Ok(y) = rx.try_recv() {
                    x = y
                }
                let r = crate::guard::catch(x.1); // tombée : la réponse est « rien », la suivante aura sa chance
                *out.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((x.0, r));
                out.1.notify_all();
                c.request_repaint();
            }
        });
        Latest {
            tx,
            got,
            asked: 0,
            had: 0,
        }
    }
    pub fn ask(&mut self, f: impl FnOnce() -> T + Send + 'static) {
        self.asked += 1;
        let _ = self.tx.send((self.asked, Box::new(f)));
    }
    pub fn pending(&self) -> bool {
        self.had < self.asked
    }
    /// La réponse à la dernière demande, attendue au plus `max`. Une seule fois par demande.
    pub fn take(&mut self, max: Duration) -> Option<T> {
        if !self.pending() {
            return None;
        }
        let end = Instant::now() + max;
        let mut g = self.got.0.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if g.as_ref().is_some_and(|x| x.0 == self.asked) {
                self.had = self.asked;
                return g.take().and_then(|x| x.1);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            g = self
                .got
                .1
                .wait_timeout(g, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

/// Regarde, hors de l'interface, si les fichiers dont on se sert existent encore : un disque réseau muet ne fige rien.
pub fn peek(s: &S) {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::SeqCst;
    if BUSY.swap(true, SeqCst) {
        return;
    }
    let paths: Vec<PathBuf> = {
        let d = s.get();
        let st = &d.store;
        let mut used: Vec<(&String, &u32)> = st
            .usage
            .iter()
            .filter(|(k, _)| Path::new(k).is_absolute())
            .collect();
        used.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        used.into_iter()
            .take(40)
            .map(|x| PathBuf::from(x.0))
            .chain(st.stash.iter().cloned())
            .collect()
    };
    let known: HashMap<PathBuf, Option<bool>> = paths
        .into_iter()
        .map(|p| {
            let m = std::fs::metadata(&p).ok().map(|m| m.is_dir());
            (p, m)
        })
        .collect();
    s.update(|d| {
        let c = *d.known != known;
        if c {
            d.known = Arc::new(known)
        }
        c
    });
    BUSY.store(false, SeqCst);
}

/// Applications et fichiers qui viennent de servir, le dernier devant : ce que Lucarne a ouvert, et la liste du bureau.
/// Lit le disque : jamais depuis l'interface.
pub fn recents(s: &S) -> Vec<Recent> {
    let (own, apps) = {
        let d = s.get();
        (d.store.recent.clone(), d.apps.clone())
    };
    merge(&own, &apps, sys::latest(), |p| {
        std::fs::metadata(p).ok().map(|m| m.is_dir())
    })
}
fn merge(
    own: &[(String, i64)],
    apps: &[App],
    desk: Vec<(chrono::DateTime<chrono::Local>, PathBuf)>,
    there: impl Fn(&Path) -> Option<bool>,
) -> Vec<Recent> {
    let file = |at, p: PathBuf| {
        // Windows range des raccourcis « rapport.docx.lnk » : on montre le nom du fichier.
        let name = p.file_name()?.to_string_lossy().into_owned();
        Some(Recent {
            key: format!("file:{}", p.display()),
            name: name.strip_suffix(".lnk").unwrap_or(&name).into(),
            at,
            path: Some(p),
            dir: false,
        })
    };
    let mut v: Vec<Recent> = own
        .iter()
        .filter_map(|(k, at)| {
            let at = chrono::DateTime::from_timestamp(*at, 0)?.with_timezone(&chrono::Local);
            match k.split_once(':')? {
                ("app", id) => apps.iter().find(|a| a.id == id).map(|a| Recent {
                    key: k.clone(),
                    name: a.name.clone(),
                    at,
                    path: None,
                    dir: false,
                }),
                ("file", p) => file(at, p.into()),
                _ => None,
            }
        })
        .chain(desk.into_iter().filter_map(|(at, p)| file(at, p)))
        .collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.at));
    let mut seen = HashSet::new();
    v.retain(|r| seen.insert(r.key.clone()));
    // Un fichier effacé ou un disque retiré ne laisse pas de case morte.
    v.into_iter()
        .filter_map(|mut r| {
            if let Some(p) = &r.path {
                r.dir = there(p)?
            }
            Some(r)
        })
        .take(40)
        .collect()
}

/// Sans recherche pendant ce temps, l'index des fichiers retourne sur le disque.
const NAP: Duration = Duration::from_secs(300);
/// L'index sert : il reste, ou revient du disque s'il y était.
pub fn rouse(s: &S) {
    let gone = {
        let mut d = s.get();
        let gone = d.index_used.is_none() && d.index.len() == 0;
        if !gone {
            d.index_used = Some(Instant::now())
        }
        gone
    };
    if gone {
        reindex(s)
    }
}
/// Range l'index dont personne ne se sert. Les dates des dossiers rattrapent, au réveil, ce qui a changé entre-temps.
fn doze(s: &S) {
    let idle = |d: &crate::state::Data| {
        d.index.len() > 0 && d.index_used.is_some_and(|t| t.elapsed() > NAP)
    };
    if !idle(&s.get()) {
        return;
    }
    spawn("index", {
        let s = s.clone();
        move || {
            let mut saved = SAVED.lock().unwrap_or_else(|e| e.into_inner());
            let old = s.get().index.clone();
            // Pas écrit, il ne se retrouverait pas : on le garde.
            if !old.save() {
                s.get().index_used = Some(Instant::now());
                return;
            }
            *saved = Some(Instant::now());
            {
                let mut d = s.get();
                if !idle(&d) || !Arc::ptr_eq(&d.index, &old) {
                    return;
                }
                d.index = Default::default();
                (d.index_at, d.index_used) = (None, None);
            }
            drop(old);
            tidy()
        }
    })
}

pub fn reindex(s: &S) {
    {
        let mut d = s.get();
        d.index_used = Some(Instant::now());
        if d.index_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(20))
        {
            return;
        }
        d.index_at = Some(Instant::now());
    }
    let roots = s.get().cfg.roots();
    renew(s, &roots, |old| {
        // Au lancement, celui de la dernière fois sert tout de suite ; il est mis à jour juste après.
        let old = if old.covers(&roots) {
            old
        } else if let Some(i) = Index::load(&roots) {
            show(s, i)
        } else {
            return Some(Index::build(&roots));
        };
        let dirty = old.stale();
        (!dirty.is_empty()).then(|| old.refresh(&dirty))
    });
}
fn show(s: &S, i: Index) -> Arc<Index> {
    let i = Arc::new(i);
    let old = std::mem::replace(&mut s.get().index, i.clone());
    s.wake();
    drop(old);
    i
}
static FOLLOW: std::sync::OnceLock<Option<sys::Follow>> = std::sync::OnceLock::new();
/// Un changement d'index à la fois, et quand il a été écrit sur le disque.
static SAVED: Mutex<Option<Instant>> = Mutex::new(None);
/// Remplace l'index, un changement à la fois, et le garde sur disque : au plus toutes les dix minutes, les dates rattrapent le reste.
fn renew(s: &S, roots: &[PathBuf], f: impl FnOnce(Arc<Index>) -> Option<Index>) {
    let mut saved = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    let old = s.get().index.clone();
    if let Some(i) = f(old) {
        let i = show(s, i);
        if saved.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
            i.save();
            *saved = Some(Instant::now())
        }
    }
    if let Some(Some(w)) = FOLLOW.get() {
        let i = s.get().index.clone();
        w.cover(roots, i.folders())
    }
    tidy();
}
/// Un fichier créé, renommé ou effacé se retrouve dans la recherche en une seconde environ.
fn follow(s: &S) {
    let Some(w) = FOLLOW.get_or_init(sys::Follow::new) else {
        return;
    };
    reindex(s);
    loop {
        let (dirs, t) = (w.wait(), Instant::now());
        // Rangé sur le disque : ce qui change se verra à la prochaine recherche.
        if s.get().index_used.is_none() {
            continue;
        }
        let roots = s.get().cfg.roots();
        renew(s, &roots, |old| {
            if !old.covers(&roots) {
                return None;
            }
            let dirty = match dirs {
                Some(v) => v.iter().filter_map(|d| old.locate(d)).collect(),
                None => old.stale(),
            };
            (!dirty.is_empty()).then(|| old.refresh(&dirty))
        });
        // Un dossier qui change sans arrêt ne prend jamais plus d'un vingtième d'un cœur.
        std::thread::sleep(
            (t.elapsed() * 20).clamp(Duration::from_secs(1), Duration::from_secs(60)),
        );
    }
}

/// Rend au système la mémoire déjà libérée, que la bibliothèque C garderait sinon pour elle.
pub fn tidy() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::{Memory::*, SystemServices::*};
        let i = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
            Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
            Flags: 0,
        };
        let _ = HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some((&raw const i).cast()),
            size_of_val(&i),
        );
    }
}

/// La même chose dans un instant, sur un thread à part : l'interface n'attend pas.
pub fn tidy_soon() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static DUE: AtomicBool = AtomicBool::new(false);
    if cfg!(test) || DUE.swap(true, SeqCst) {
        return;
    }
    spawn("ménage", || {
        std::thread::sleep(Duration::from_millis(300));
        DUE.store(false, SeqCst);
        tidy()
    })
}

/// Un souci qui dure : (quoi, valeur). Un seuil pour l'annoncer, un plus bas pour l'oublier.
fn trouble(was: bool, ram: f32, temp: Option<f32>) -> Option<(&'static str, f32)> {
    let k = if was { 0.05 } else { 0.0 };
    if ram > 0.93 - k {
        return Some(("Mémoire", ram * 100.0));
    }
    temp.filter(|t| *t > 92.0 - k * 100.0)
        .map(|t| ("Processeur", t))
}

/// Les programmes qui travaillent le plus. Leur liste complète pèse lourd : elle part dès que personne ne regarde.
#[derive(Default)]
struct Table(Option<sysinfo::System>);
impl Table {
    fn read(&mut self, seen: bool) -> Vec<(String, f32, u64)> {
        use sysinfo::*;
        if !seen {
            self.0 = None;
            return vec![];
        }
        if self.0.is_none() {
            self.0 = System::new().ok()
        }
        let Some(sy) = &mut self.0 else {
            return vec![];
        };
        sy.refresh_cpu_usage();
        sy.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .without_tasks(),
        );
        let cores = sy.cpus().len().max(1) as f32;
        let mut procs: HashMap<String, (f32, u64)> = HashMap::new();
        for p in sy.processes().values() {
            let e = procs
                .entry(p.name().to_string_lossy().into_owned())
                .or_default();
            e.0 += p.cpu_usage() / cores;
            e.1 += p.memory();
        }
        let mut list: Vec<_> = procs.into_iter().map(|(k, (c, m))| (k, c, m)).collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)));
        list.truncate(6);
        list
    }
}

fn stats(s: &S) {
    use sysinfo::*;
    let (Ok(mut sy), Ok(mut nets), Ok(mut disks)) = (
        System::new(),
        Networks::new_with_refreshed_list(),
        Disks::new_with_refreshed_list(),
    ) else {
        return;
    };
    let mut comps = Components::new_with_refreshed_list().ok();
    let mut table = Table::default();
    const CPU: [&str; 4] = ["Tctl", "Package", "CPU", "Tdie"];
    let (mut last, mut disk_at, mut temp_at) = (Instant::now(), None::<Instant>, None::<Instant>);
    let (mut level, mut fresh, mut hot) = (1u8, true, 0u8);
    loop {
        // Personne ne regarde : un coup d'œil toutes les dix secondes, juste pour les alertes.
        let nap = match level {
            2 if fresh => 400,
            2 => 1500,
            1 => 2000,
            _ => 10_000,
        };
        s.pause(Duration::from_millis(nap), |d| d.want != level);
        doze(s);
        let want = s.get().want;
        fresh = want == 2 && level != 2;
        let left = level == 2 && want != 2;
        level = want;
        let list = table.read(level == 2);
        if left {
            // Rouvert plus tard, il ne doit pas nommer un programme d'alors.
            s.get().stats.top.clear();
            tidy()
        }
        sy.refresh_cpu_usage();
        sy.refresh_memory();
        let due = |t: &mut Option<Instant>, secs: u64| {
            let go = t.is_none_or(|t| t.elapsed() > Duration::from_secs(secs));
            if go {
                *t = Some(Instant::now())
            }
            go
        };
        // Une seule sonde : relire toutes celles de la machine réveillerait aussi les disques.
        if due(&mut temp_at, if level == 2 { 2 } else { 9 })
            && let Some(c) = comps
                .iter_mut()
                .flat_map(|c| c.iter_mut())
                .find(|c| CPU.iter().any(|k| c.label().contains(k)))
        {
            c.refresh()
        }
        let temp = comps
            .iter()
            .flat_map(|c| c.iter())
            .find(|c| CPU.iter().any(|k| c.label().contains(k)))
            .and_then(|c| c.temperature());
        let ram = sy.used_memory() as f32 / sy.total_memory().max(1) as f32;
        let had = s.get().stats.alert.is_some();
        let bad = trouble(had, ram, temp);
        // Trois mesures de suite avant de déranger.
        hot = if bad.is_some() { (hot + 1).min(3) } else { 0 };
        let alert = bad.filter(|_| had || hot == 3).map(|(k, v)| (k, v.round()));
        let step = |x: f32, was: Option<u8>| {
            let x = x.clamp(0.0, 1.0) * 16.0;
            // Il faut franchir le cran pour de bon : sinon la jauge tremblerait entre deux.
            was.filter(|w| (x - *w as f32).abs() < 0.8)
                .unwrap_or(x.round() as u8)
        };
        let was = s.get().stats.effort;
        let effort = Some([
            step(sy.global_cpu_usage() / 100.0, was.map(|w| w[0])),
            step(ram, was.map(|w| w[1])),
        ]);
        if level == 0 {
            s.update(|d| {
                let st = &mut d.stats;
                (st.ram_used, st.ram_total, st.temp) = (sy.used_memory(), sy.total_memory(), temp);
                let c = st.alert != alert || d.cfg.single() && st.effort != effort;
                (st.alert, st.effort) = (alert, effort);
                c
            });
            continue;
        }
        nets.refresh(true);
        if due(&mut disk_at, 30) {
            disks.refresh(true)
        }
        let dt = last.elapsed().as_secs_f32().max(0.1);
        last = Instant::now();
        let (rx, tx) = nets
            .iter()
            .filter(|(k, _)| !k.to_string_lossy().starts_with("lo"))
            .fold((0, 0), |a, (_, d)| {
                (a.0 + d.received(), a.1 + d.transmitted())
            });
        s.update(|d| {
            let st = &mut d.stats;
            for (q, v) in [
                (&mut st.cpu, sy.global_cpu_usage() / 100.0),
                (&mut st.down, rx as f32 / dt),
                (&mut st.up, tx as f32 / dt),
            ] {
                q.push_back(v);
                if q.len() > 60 {
                    q.pop_front();
                }
            }
            let moved = st.effort != effort;
            st.effort = effort;
            (st.ram_used, st.ram_total, st.temp) = (sy.used_memory(), sy.total_memory(), temp);
            let mut seen = HashSet::new();
            st.disks = disks
                .iter()
                .filter(|x| x.total_space() > 2_000_000_000 && seen.insert(x.name().to_owned()))
                .map(|x| {
                    (
                        x.mount_point().to_string_lossy().into_owned(),
                        x.total_space() - x.available_space(),
                        x.total_space(),
                    )
                })
                .collect();
            // La toute première mesure par programme n'a pas encore de durée : elle vaudrait zéro.
            if level == 2 && !fresh {
                st.top = list
            }
            let new_alert = st.alert != alert;
            st.alert = alert;
            new_alert || level == 2 || d.cfg.single() && moved
        });
    }
}

/// Fond d'écran, mode sombre et configuration : relus quand ils changent.
pub fn look(s: &S) {
    let (mut wall, mut stamp) = (None, None);
    let mut cfg_t = s.config_mtime();
    let mut watch = sys::Watch::new();
    loop {
        let w = sys::wallpaper();
        let m = w
            .as_ref()
            .and_then(|w| std::fs::metadata(w).ok())
            .and_then(|m| m.modified().ok());
        if (w != wall || m != stamp)
            && let Some(p) = &w
            && let Some(seed) = Seed::from_image(p)
        {
            s.update(|d| {
                d.seed = seed;
                true
            });
        }
        (wall, stamp) = (w, m);
        let dark = sys::prefers_dark();
        let still = sys::still();
        s.update(|d| {
            let c = (d.prefers_dark, d.still) != (dark, still);
            (d.prefers_dark, d.still) = (dark, still);
            c
        });
        let t = s.config_mtime();
        if t != cfg_t {
            cfg_t = t;
            // Écrit d'ici pendant la lecture : on relit aussitôt.
            while !s.reread() {}
        }
        watch.wait();
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// L'attente avant de redemander des paroles restées sans réponse ; elle double à chaque échec.
const LYRICS: Duration = Duration::from_secs(15);
/// Météo et paroles, désactivées par défaut. Les autres lectures en ligne : agendas (agendas.rs) et, sous Windows, `update`.
fn web(s: &S) {
    let ag = agent();
    // `wat` : quand redemander la météo.
    let (mut song, mut wkey, mut wat) = (String::new(), String::new(), None::<Instant>);
    // Des paroles restées sans réponse : quand les redemander, et combien attendre la fois d'après.
    let (mut again, mut gap) = (None::<Instant>, LYRICS);
    loop {
        let town = |d: &Data| {
            if d.cfg.weather {
                d.cfg.city.clone()
            } else {
                String::new()
            }
        };
        // Une ville qu'on est en train de taper : on attend la fin du mot avant de la demander.
        let typed = town(&s.get());
        if typed != wkey && !typed.is_empty() {
            s.pause(Duration::from_millis(1200), |d| town(d) != typed);
            if town(&s.get()) != typed {
                continue;
            }
        }
        let city = town(&s.get());
        if city != wkey || (!city.is_empty() && wat.is_none_or(|t| t <= Instant::now())) {
            let r = if city.is_empty() {
                Ok(None)
            } else {
                weather(&ag, &city).map(Some)
            };
            // En cas d'échec, nouvel essai dans une minute.
            wat = Some(Instant::now() + Duration::from_secs(if r.is_err() { 60 } else { 1800 }));
            wkey = city;
            s.update(|d| {
                match r {
                    Ok(w) => {
                        d.weather = w;
                        d.weather_err = None
                    }
                    Err(e) => d.weather_err = Some(e),
                }
                true
            });
        }
        // La météo a pu prendre du temps : ce qui joue, et l'accord, se relisent maintenant.
        let media = s.get().sung().cloned();
        let key = media
            .as_ref()
            .map(|m| format!("{}\n{}\n{}", m.artist, m.title, m.album))
            .unwrap_or_default();
        let new = key != song;
        if new || again.is_some_and(|t| t <= Instant::now()) {
            song = key;
            again = None;
            if new {
                gap = LYRICS
            }
            s.update(|d| {
                (d.lyrics, d.lyric_state) = (Default::default(), 0);
                true
            });
            if let Some(m) = media.filter(|m| !m.title.is_empty()) {
                s.update(|d| {
                    d.lyric_state = 1;
                    true
                });
                let r = lyrics(&ag, &m);
                if r.is_err() {
                    again = Some(Instant::now() + gap);
                    gap = (gap * 2).min(Duration::from_secs(600))
                }
                s.update(|d| {
                    // Un autre morceau, ou les paroles coupées entre-temps : celles-ci ne valent plus.
                    let still = d.sung().is_some_and(|n| {
                        (&n.artist, &n.title, &n.album) == (&m.artist, &m.title, &m.album)
                    });
                    if !still {
                        d.lyric_state = 0;
                        return true;
                    }
                    d.lyric_state = match &r {
                        Ok(l) if l.is_empty() => 2,
                        Ok(_) => 0,
                        Err(_) => 3,
                    };
                    d.lyrics = Arc::new(r.unwrap_or_default());
                    true
                });
            }
        }
        // Rien à demander tant que ni le morceau ni la ville ne changent.
        let wait = again.map_or(Duration::from_secs(60), |t| {
            t.saturating_duration_since(Instant::now())
                .min(Duration::from_secs(60))
        });
        s.pause(wait, |d| {
            let key = d
                .sung()
                .map(|m| format!("{}\n{}\n{}", m.artist, m.title, m.album))
                .unwrap_or_default();
            key != song
                || wkey
                    != if d.cfg.weather {
                        d.cfg.city.as_str()
                    } else {
                        ""
                    }
        });
    }
}

fn get(ag: &ureq::Agent, url: &str, q: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    let mut r = ag.get(url);
    for (k, v) in q {
        r = r.query(*k, *v)
    }
    r.call()
        .and_then(|mut r| r.body_mut().read_json())
        .map_err(|e| e.to_string())
}
/// Les cours du jour (Banque centrale européenne), demandés quand on convertit une somme. Seule la table entière est lue :
/// ni la somme ni les monnaies ne partent.
/// Redemande les cours tout de suite, et le montre.
pub fn rates_again(s: &S) {
    s.update(|d| {
        (d.rates.bad, d.rates.asked) = (false, None);
        d.rates.rev += 1;
        true
    });
    rates(s)
}
pub fn rates(s: &S) {
    {
        let mut d = s.get();
        let again = if d.rates.bad { 5 } else { 6 * 3600 };
        if cfg!(test)
            || d.rates
                .asked
                .is_some_and(|t| t.elapsed() < Duration::from_secs(again))
        {
            return;
        }
        d.rates.asked = Some(Instant::now());
    }
    let s = s.clone();
    spawn("cours", move || {
        let p = data_dir().join("cours.json");
        // Ceux d'hier d'abord : une réponse tout de suite, même sans connexion.
        if s.get().rates.per.is_empty() {
            let old: Rates = load(&p);
            if !old.per.is_empty() {
                s.update(|d| {
                    (d.rates.day, d.rates.per) = (old.day, old.per);
                    d.rates.rev += 1;
                    true
                });
                s.poke()
            }
        }
        let new = get(&agent(), "https://api.frankfurter.dev/v1/latest", &[])
            .ok()
            .and_then(|v| {
                let per: HashMap<String, f64> = v["rates"]
                    .as_object()?
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_f64()?)))
                    .collect();
                (v["base"] == "EUR" && !per.is_empty()).then(|| Rates {
                    day: v["date"].as_str().unwrap_or("").into(),
                    per,
                    ..Default::default()
                })
            });
        if let Some(r) = &new {
            save(&p, r);
        }
        s.update(|d| {
            d.rates.bad = new.is_none();
            if let Some(r) = new {
                (d.rates.day, d.rates.per) = (r.day, r.per)
            }
            d.rates.rev += 1;
            true
        });
        s.poke()
    });
}
fn weather(ag: &ureq::Agent, city: &str) -> Result<Weather, String> {
    let g = get(
        ag,
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", city), ("count", "1"), ("language", "fr")],
    )?;
    let p = g["results"]
        .get(0)
        .ok_or_else(|| format!("Ville introuvable : {city}"))?;
    let (la, lo) = (p["latitude"].to_string(), p["longitude"].to_string());
    let f = get(
        ag,
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", &la),
            ("longitude", &lo),
            ("current", "temperature_2m,weather_code,is_day"),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min",
            ),
            ("timezone", "auto"),
            ("forecast_days", "5"),
        ],
    )?;
    let n = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
    let (c, dd) = (&f["current"], &f["daily"]);
    let days = dd["time"]
        .as_array()
        .ok_or("réponse météo inattendue")?
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let d = chrono::NaiveDate::parse_from_str(t.as_str().unwrap_or(""), "%Y-%m-%d")
                .unwrap_or_default();
            (
                day_short(chrono::Datelike::weekday(&d)).into(),
                n(&dd["weather_code"][i]) as u32,
                n(&dd["temperature_2m_min"][i]),
                n(&dd["temperature_2m_max"][i]),
            )
        })
        .collect();
    Ok(Weather {
        place: p["name"].as_str().unwrap_or(city).into(),
        temp: n(&c["temperature_2m"]),
        code: n(&c["weather_code"]) as u32,
        day: n(&c["is_day"]) > 0.0,
        days,
    })
}
/// D'abord Better Lyrics, mot à mot ; sinon LRCLIB, ligne à ligne.
fn lyrics(ag: &ureq::Agent, m: &Media) -> Result<Vec<LyricLine>, String> {
    let (artist, title) = clean_song(&m.artist, &m.title);
    if let Some(lines) = better_lyrics(ag, &artist, &title, &m.album, m.len) {
        return Ok(lines);
    }
    lrclib(ag, m, &artist, &title)
}
/// Paroles Apple Music, avec le temps de chaque mot. Sans clé, seuls les titres déjà en cache répondent.
fn better_lyrics(
    ag: &ureq::Agent,
    artist: &str,
    title: &str,
    album: &str,
    len: f64,
) -> Option<Vec<LyricLine>> {
    if title.is_empty() {
        return None;
    }
    let dur = if len > 0.0 {
        (len.round() as i64).to_string()
    } else {
        String::new()
    };
    // Le cache public est rangé par album. Certains titres n'y sont que sous l'édition deluxe.
    let mut albums = vec![album.to_owned()];
    if !album.is_empty() {
        albums.push(String::new());
        if !album.to_lowercase().contains("deluxe") {
            albums.push(format!("{album} (Deluxe)"));
        }
    }
    albums
        .into_iter()
        .find_map(|al| better_once(ag, artist, title, &al, &dur))
}
fn better_once(
    ag: &ureq::Agent,
    artist: &str,
    title: &str,
    album: &str,
    dur: &str,
) -> Option<Vec<LyricLine>> {
    let mut req = ag
        .get("https://api.betterlyrics.org/getLyrics")
        .query("s", title)
        .query("a", artist)
        .query("al", album)
        .query("d", dur);
    // Une clé personnelle, jamais écrite dans le dépôt : sans elle, un titre absent du cache passe à LRCLIB.
    if let Ok(key) = std::env::var("BETTER_LYRICS_API_KEY")
        && !key.is_empty()
    {
        req = req.header("X-API-Key", &key);
    }
    let mut resp = req.call().ok()?;
    let v: serde_json::Value = resp.body_mut().read_json().ok()?;
    let lines = parse_ttml(v["ttml"].as_str()?);
    (!lines.is_empty()).then_some(lines)
}
/// D'abord le titre exact, puis une recherche sur un titre nettoyé (« Artiste - Titre (Official Video) »).
fn lrclib(
    ag: &ureq::Agent,
    m: &Media,
    artist: &str,
    title: &str,
) -> Result<Vec<LyricLine>, String> {
    if !artist.is_empty()
        && let Ok(v) = get(
            ag,
            "https://lrclib.net/api/get",
            &[("track_name", title), ("artist_name", artist)],
        )
        && let Some(l) = v["syncedLyrics"].as_str()
        && (m.len <= 0.0 || (v["duration"].as_f64().unwrap_or(m.len) - m.len).abs() < 6.0)
    {
        return Ok(parse_lrc(l));
    }
    let v = get(
        ag,
        "https://lrclib.net/api/search",
        &[("q", format!("{artist} {title}").trim())],
    )?;
    let fold = crate::index::fold;
    let (ft, fa) = (fold(title), fold(artist));
    // Même titre, artiste compatible, durée la plus proche : sinon mieux vaut rien que les mauvaises paroles.
    let best = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let l = x["syncedLyrics"].as_str()?;
            let (t, a) = (
                fold(x["trackName"].as_str()?),
                fold(x["artistName"].as_str().unwrap_or("")),
            );
            if !(t.contains(&ft) || ft.contains(&t))
                || !(fa.is_empty() || a.contains(&fa) || fa.contains(&a))
            {
                return None;
            }
            let d = if m.len > 0.0 {
                (x["duration"].as_f64()? - m.len).abs()
            } else {
                0.0
            };
            (d < 12.0).then_some((d, l))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    Ok(best.map(|b| parse_lrc(b.1)).unwrap_or_default())
}
pub fn clean_song(artist: &str, title: &str) -> (String, String) {
    const NOISE: [&str; 15] = [
        "official",
        "officiel",
        "video",
        "vidéo",
        "clip",
        "audio",
        "lyric",
        "paroles",
        "remaster",
        "visualizer",
        "feat",
        "ft.",
        " hd",
        "4k",
        "prod",
    ];
    let mut t = String::new();
    let mut rest = title;
    while let Some(i) = rest.find(['(', '[']) {
        let close = if rest[i..].starts_with('(') { ')' } else { ']' };
        let Some(j) = rest[i..].find(close) else {
            break;
        };
        let part = rest[i..=i + j].to_lowercase();
        t += &rest[..i];
        if !NOISE.iter().any(|n| part.contains(n)) {
            t += &rest[i..=i + j]
        }
        rest = &rest[i + j + 1..];
    }
    t += rest;
    // Invités en fin de titre, hors parenthèses.
    let low = t.to_lowercase();
    if low.len() == t.len()
        && let Some(i) = [" ft. ", " feat. ", " feat "]
            .iter()
            .filter_map(|n| low.find(n))
            .min()
    {
        t.truncate(i)
    }
    let mut a = artist.trim().trim_end_matches(" - Topic").to_owned();
    for s in ["VEVO", "Vevo"] {
        a = a.trim_end_matches(s).trim().to_owned()
    }
    for sep in [" - ", " – ", " — "] {
        if let Some((x, y)) = t.split_once(sep) {
            // « Titre - Remastered 2011 » : la suite n'est pas le titre.
            if NOISE.iter().any(|n| y.to_lowercase().contains(n)) {
                t = x.to_owned()
            } else {
                a = x.trim().to_owned();
                t = y.to_owned()
            }
            break;
        }
    }
    (a, t.split_whitespace().collect::<Vec<_>>().join(" "))
}
pub fn parse_lrc(s: &str) -> Vec<LyricLine> {
    let mut v = Vec::new();
    for line in s.lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        // Plusieurs dates sur la même ligne : `[00:12.00][00:48.00]Encore`.
        while let Some(body) = rest.strip_prefix('[') {
            let Some((stamp, tail)) = body.split_once(']') else {
                break;
            };
            let Some(at) = lrc_time(stamp) else {
                break;
            };
            stamps.push(at);
            rest = tail;
        }
        if stamps.is_empty() {
            continue;
        }
        let (text, words) = lrc_words(rest);
        let origin = stamps[0];
        for at in stamps {
            let words = words
                .iter()
                .map(|w| LyricWord {
                    at: at + (w.at - origin),
                    end: at + (w.end - origin),
                    text: w.text.clone(),
                })
                .collect();
            v.push(LyricLine {
                at,
                text: text.clone(),
                words,
            });
        }
    }
    v.sort_by(|a, b| a.at.total_cmp(&b.at));
    v
}
/// `[mm:ss.xx]`, rien d'autre : une étiquette comme `[ar:]` n'est pas une date.
fn lrc_time(s: &str) -> Option<f64> {
    let (m, sec) = s.split_once(':')?;
    Some(m.parse::<f64>().ok()? * 60.0 + sec.parse::<f64>().ok()?)
}
/// Texte visible, et les mots datés s'il y en a (`<00:12.00>mot`).
fn lrc_words(s: &str) -> (String, Vec<LyricWord>) {
    let mut words = Vec::new();
    let mut text = String::new();
    let mut rest = s;
    let mut pending = None;
    while let Some(i) = rest.find('<') {
        let before = &rest[..i];
        text.push_str(before);
        if let Some(at) = pending.take() {
            let piece = before.trim();
            if !piece.is_empty() {
                words.push(LyricWord {
                    at,
                    end: at,
                    text: piece.to_owned(),
                });
            }
        }
        let Some((stamp, tail)) = rest[i + 1..].split_once('>') else {
            text.push_str(&rest[i..]);
            rest = "";
            break;
        };
        pending = lrc_time(stamp);
        rest = tail;
    }
    text.push_str(rest);
    if let Some(at) = pending {
        let piece = rest.trim();
        if !piece.is_empty() {
            words.push(LyricWord {
                at,
                end: at,
                text: piece.to_owned(),
            });
        }
    }
    for i in 0..words.len() {
        words[i].end = words.get(i + 1).map_or(words[i].at + 0.35, |w| w.at);
    }
    (text.split_whitespace().collect::<Vec<_>>().join(" "), words)
}
/// TTML Better Lyrics : une ligne par `<p>`, un mot par `<span>`.
pub fn parse_ttml(s: &str) -> Vec<LyricLine> {
    let Ok(doc) = roxmltree::Document::parse(s) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for p in doc.descendants().filter(|n| n.has_tag_name("p")) {
        let Some(at) = p.attribute("begin").and_then(ttml_time) else {
            continue;
        };
        let end = p.attribute("end").and_then(ttml_time).unwrap_or(at);
        let mut words = Vec::new();
        let mut text = String::new();
        let mut prev_end = None;
        for n in p.descendants().filter(|n| n.has_tag_name("span")) {
            let piece = n.text().unwrap_or("").trim();
            if piece.is_empty() {
                continue;
            }
            // « car » + « eers » restent un seul mot : l'espace ne vient que s'il est dans le fichier.
            if let Some(end) = prev_end
                && s.get(end..n.range().start)
                    .is_some_and(|gap| gap.chars().any(char::is_whitespace))
            {
                text.push(' ');
            }
            text.push_str(piece);
            prev_end = Some(n.range().end);
            let start = n.attribute("begin").and_then(ttml_time).unwrap_or(at);
            let stop = n.attribute("end").and_then(ttml_time).unwrap_or(end);
            words.push(LyricWord {
                at: start,
                end: stop.max(start),
                text: piece.to_owned(),
            });
        }
        if text.is_empty() {
            text = p
                .text()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
        }
        if text.is_empty() {
            continue;
        }
        lines.push(LyricLine { at, text, words });
    }
    lines.sort_by(|a, b| a.at.total_cmp(&b.at));
    lines
}
/// `8.142`, `00:08.142` ou `00:00:08.142`.
fn ttml_time(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('s');
    let parts: Vec<_> = s.split(':').collect();
    match parts.as_slice() {
        [sec] => sec.parse().ok(),
        [min, sec] => Some(min.parse::<f64>().ok()? * 60.0 + sec.parse::<f64>().ok()?),
        [hour, min, sec] => Some(
            hour.parse::<f64>().ok()? * 3600.0
                + min.parse::<f64>().ok()? * 60.0
                + sec.parse::<f64>().ok()?,
        ),
        _ => None,
    }
}

pub fn day_short(d: chrono::Weekday) -> &'static str {
    ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."][d.num_days_from_monday() as usize]
}
pub const DAYS: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
pub const MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

// ---------- images (icônes, pochettes, vignettes) ----------
#[derive(Default)]
struct Wanted {
    v: Vec<(String, u32)>,
    shut: bool,
}
impl Wanted {
    /// Une grande image est celle qu'on regarde : elle passe avant les vignettes. Sinon la dernière demandée, la plus visible.
    fn next(&mut self) -> Option<(String, u32)> {
        let i = self
            .v
            .iter()
            .rposition(|x| x.1 > 1000)
            .or(self.v.len().checked_sub(1))?;
        Some(self.v.remove(i))
    }
}
type Queue = (Mutex<Wanted>, Condvar);
enum Tex {
    Pending,
    None,
    Ready(egui::TextureHandle),
}
impl Tex {
    fn bytes(&self) -> usize {
        if let Tex::Ready(t) = self {
            t.byte_size()
        } else {
            0
        }
    }
}
/// Au-delà, les images les plus anciennes sont rendues. Celles qu'on voit restent, quel que soit leur poids.
const ROOM: usize = 128 << 20;
/// Cache de textures chargées par un petit groupe de threads.
pub struct Images {
    q: Arc<Queue>,
    rx: std::sync::mpsc::Receiver<(String, Option<egui::ColorImage>, Option<Hues>)>,
    map: HashMap<String, (Tex, u64)>,
    bar: HashSet<String>, // celles que la barre montre d'elle-même, sans panneau
    /// Ce qui se dessine est un panneau : ses images partent avec lui.
    pub guest: bool,
    frame: u64,
    mono: HashSet<String>,
    tint: HashMap<String, Hues>,
    lost: HashMap<String, (u32, Instant)>, // logos introuvables : nombre d'essais, prochain essai
}
impl Images {
    pub fn new(ctx: &egui::Context) -> Self {
        let q: Arc<Queue> = Default::default();
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..3 {
            let (q, tx, ctx) = (q.clone(), tx.clone(), ctx.clone());
            spawn("images", move || {
                loop {
                    let (k, px) = {
                        let mut g = q.0.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if g.shut {
                                return;
                            }
                            if let Some(x) = g.next() {
                                break x;
                            }
                            g = q.1.wait(g).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let img = crate::guard::catch(|| load_image(&k, px)).flatten();
                    let hues = img
                        .as_ref()
                        .filter(|_| {
                            k.starts_with("http")
                                || k.starts_with("file://")
                                || k.contains("pochette-")
                        })
                        .and_then(hues_of);
                    if tx.send((k, img, hues)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Images {
            q,
            rx,
            map: HashMap::new(),
            bar: HashSet::new(),
            guest: false,
            frame: 0,
            mono: HashSet::new(),
            tint: HashMap::new(),
            lost: HashMap::new(),
        }
    }
    /// À appeler une fois par image : reçoit les textures et libère les moins utilisées.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok((k, i, hues)) = self.rx.try_recv() {
            if k.starts_with("tray:")
                && i.as_ref().is_some_and(|i| {
                    i.pixels()
                        .iter()
                        .all(|p| p.r() == p.a() && p.g() == p.a() && p.b() == p.a())
                })
            {
                self.mono.insert(k.clone());
            }
            if let Some(h) = hues {
                if self.tint.len() > 50 {
                    self.tint.clear()
                }
                self.tint.insert(k.clone(), h);
            }
            // Un jeu pose son logo un moment après sa fenêtre, et une application s'installe pendant que la barre tourne.
            if i.is_some() {
                self.lost.remove(&k);
            } else if k.starts_with("fen:") || k.starts_with("icon:") {
                if self.lost.len() > 200 {
                    self.lost.clear()
                }
                let x = self.lost.entry(k.clone()).or_insert((0, Instant::now()));
                let wait = Duration::from_secs(2 << x.0.min(7));
                *x = (x.0 + 1, Instant::now() + wait);
                if x.0 <= 5 && k.starts_with("fen:") {
                    ctx.request_repaint_after(wait)
                }
            }
            let t = i.map_or(Tex::None, |i| {
                Tex::Ready(ctx.load_texture(&k, i, egui::TextureOptions::LINEAR))
            });
            self.map.insert(k, (t, self.frame));
        }
        // Un dossier traversé en vitesse : ce qui n'est déjà plus à l'écran n'est pas décodé pour rien.
        {
            let (mut g, now) = (
                self.q.0.lock().unwrap_or_else(|e| e.into_inner()),
                self.frame,
            );
            if g.v.len() > 8 {
                let map = &mut self.map;
                g.v.retain(|(k, _)| {
                    let keep = map.get(k).is_some_and(|m| m.1 + 2 >= now);
                    if !keep && matches!(map.get(k), Some((Tex::Pending, _))) {
                        map.remove(k);
                    }
                    keep
                });
            }
        }
        let mut size: usize = self.map.values().map(|v| v.0.bytes()).sum();
        if size > ROOM || self.map.len() > 400 {
            let mut old: Vec<(u64, String, usize)> = self
                .map
                .iter()
                .filter(|(_, v)| v.1 + 2 < self.frame && !matches!(v.0, Tex::Pending))
                .map(|(k, v)| (v.1, k.clone(), v.0.bytes()))
                .collect();
            old.sort_unstable();
            // Un peu plus que nécessaire, pour ne pas recommencer à chaque image.
            for (_, k, n) in old {
                if size <= ROOM / 4 * 3 && self.map.len() <= 300 {
                    break;
                }
                size -= n;
                self.map.remove(&k);
            }
        }
    }
    /// Plus aucun panneau : seules restent les images de la barre. Une pochette passée s'en va aussi.
    pub fn rest(&mut self) {
        let (bar, now) = (&self.bar, self.frame);
        self.map.retain(|k, v| {
            matches!(v.0, Tex::Pending)
                || bar.contains(k)
                    && (v.1 + 600 >= now
                        || ["icon:", "fen:", "tray:"].iter().any(|p| k.starts_with(p)))
        });
        self.map.shrink_to_fit();
        let map = &self.map;
        self.bar.retain(|k| map.contains_key(k));
        self.tint.retain(|k, _| map.contains_key(k));
    }
    /// Couleur dominante d'une pochette.
    pub fn tint(&self, key: &str) -> Option<egui::Color32> {
        self.hues(key).map(|h| h[0])
    }
    /// Ses deux couleurs, pour la lueur.
    pub fn hues(&self, key: &str) -> Option<Hues> {
        self.tint.get(key).copied()
    }
    /// Vrai pour une icône d'une seule teinte, à colorer selon le thème.
    pub fn mono(&self, key: &str) -> bool {
        self.mono.contains(key)
    }
    pub fn get(&mut self, key: &str, px: u32) -> Option<egui::TextureHandle> {
        if key.is_empty() {
            return None;
        }
        if key.starts_with("icon:")
            && let Some((name, win)) = key.split_once('\u{1f}')
        {
            return self.get(name, px).or_else(|| {
                if matches!(self.map.get(name), Some((Tex::None, _))) {
                    self.get(&format!("fen:{win}"), px)
                } else {
                    None
                }
            });
        }
        if !self.guest && !self.bar.contains(key) {
            self.bar.insert(key.into());
        }
        // L'ancienne réponse reste en place pendant le nouvel essai : rien ne clignote.
        if let Some(x) = self.lost.get_mut(key).filter(|x| x.1 <= Instant::now()) {
            x.1 = Instant::now() + Duration::from_secs(600);
            self.q
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .v
                .push((key.into(), px));
            self.q.1.notify_one();
        }
        if let Some((t, used)) = self.map.get_mut(key) {
            *used = self.frame;
            return if let Tex::Ready(t) = t {
                Some(t.clone())
            } else {
                None
            };
        }
        self.map.insert(key.into(), (Tex::Pending, self.frame));
        self.q
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .v
            .push((key.into(), px));
        self.q.1.notify_one();
        None
    }
}
impl Drop for Images {
    /// Un volet fermé rend ses threads.
    fn drop(&mut self) {
        if let Ok(mut g) = self.q.0.lock() {
            g.shut = true
        }
        self.q.1.notify_all();
    }
}

/// La couleur dominante d'une image et la seconde ; la même deux fois si elle n'en a qu'une.
pub type Hues = [egui::Color32; 2];
/// Les pixels sont rangés par teinte, les plus colorés pesant davantage : du rouge et du bleu ne font pas du violet.
/// Rien pour une image grise.
fn hues_of(i: &egui::ColorImage) -> Option<Hues> {
    const N: usize = 12;
    let mut bins = [[0.0f32; 4]; N];
    for p in i.pixels().iter().step_by((i.pixels().len() / 2000).max(1)) {
        let [r, g, b] = [p.r(), p.g(), p.b()].map(|x| x as f32);
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        let d = hi - lo;
        if d < 8.0 {
            continue;
        }
        let h = if hi == r {
            (g - b) / d + 6.0
        } else if hi == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        let k = (d / 255.0).powi(2) * hi / 255.0;
        for (a, x) in
            bins[(h * N as f32 / 6.0) as usize % N]
                .iter_mut()
                .zip([r * k, g * k, b * k, k])
        {
            *a += x
        }
    }
    if bins.iter().map(|b| b[3]).sum::<f32>() <= 4.0 {
        return None;
    }
    // Une teinte à cheval sur deux cases compte avec ses voisines.
    let near = |i: usize| {
        [i + N - 1, i, i + 1]
            .map(|j| bins[j % N])
            .into_iter()
            .fold([0.0; 4], |a, b| std::array::from_fn(|j| a[j] + b[j]))
    };
    let far = |i: usize, j: usize| i.abs_diff(j).min(N - i.abs_diff(j)) > 2;
    let best = |ok: &dyn Fn(usize) -> bool| {
        (0..N)
            .filter(|i| ok(*i))
            .max_by(|a, b| near(*a)[3].total_cmp(&near(*b)[3]))
    };
    let of = |i: usize| {
        let [r, g, b, w] = near(i).map(|x| x.max(1e-6));
        egui::Color32::from_rgb(
            (r / w).round() as u8,
            (g / w).round() as u8,
            (b / w).round() as u8,
        )
    };
    let one = best(&|_| true)?;
    let two = best(&|i| far(i, one)).filter(|i| near(*i)[3] > 0.15 * near(one)[3]);
    Some([of(one), of(two.unwrap_or(one))])
}
fn load_image(key: &str, px: u32) -> Option<egui::ColorImage> {
    #[cfg(target_os = "linux")]
    if let Some(n) = key.strip_prefix("tray:") {
        return sys::tray_icon(n, px);
    }
    if let Some(c) = key.strip_prefix("emoji:") {
        return emoji(c, px);
    }
    if let Some(p) = key.strip_prefix("grand:") {
        return load_file(Path::new(p), px);
    } // même fichier, autre taille
    if let Some(n) = key.strip_prefix("icon:") {
        return sys::icon(n, px);
    }
    if let Some(w) = key.strip_prefix("fen:") {
        #[cfg(target_os = "linux")]
        {
            let mut v = w.splitn(3, '\u{1f}');
            return sys::window_icon(v.next()?, v.next()?.parse().ok()?, v.next()?, px);
        }
        #[cfg(windows)]
        {
            let _ = w;
            return None;
        }
    }
    if key.starts_with("https://") || key.starts_with("http://") {
        let b = agent()
            .get(key)
            .call()
            .ok()?
            .body_mut()
            .with_config()
            .limit(8 << 20)
            .read_to_vec()
            .ok()?;
        return Some(to_color(image::load_from_memory(&b).ok()?, px));
    }
    let p = key
        .strip_prefix("file://")
        .map(|u| PathBuf::from(unescape(u)))
        .unwrap_or_else(|| key.strip_prefix("file:").unwrap_or(key).into());
    load_file(&p, px)
}
pub fn to_color(i: image::DynamicImage, px: u32) -> egui::ColorImage {
    let i = if i.width() > px || i.height() > px {
        i.thumbnail(px, px)
    } else {
        i
    }
    .into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)
}
/// Vignettes déjà faites : rouvrir les copies ne décode pas chaque capture de nouveau. Sous Linux, dans un dossier privé en
/// mémoire vive, vidé à la fermeture de la session ; sous Windows, vidé à chaque lancement.
pub fn thumbs() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("lucarne-vignettes-{}", std::process::id()));
    }
    dirs::runtime_dir()
        .or_else(dirs::cache_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("lucarne/vignettes")
}
pub fn load_file(p: &Path, px: u32) -> Option<egui::ColorImage> {
    let m = std::fs::metadata(p)
        .ok()
        .filter(|m| px <= 256 && m.len() > 200_000);
    let Some(m) = m else { return decode(p, px) };
    let id = std::hash::BuildHasher::hash_one(
        &std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(),
        (p, m.len(), m.modified().ok(), px),
    );
    let f = thumbs().join(format!("{id:016x}.png"));
    if let Some(i) = image::ImageReader::open(&f)
        .ok()
        .and_then(|r| r.with_guessed_format().ok()?.decode().ok())
    {
        return Some(to_color(i, px));
    }
    let i = decode(p, px)?;
    // À côté puis renommée : une autre fenêtre ne lit jamais une vignette à moitié écrite.
    let tmp = f.with_extension(
        format!("tmp{:?}", std::thread::current().id()).replace(['(', ')'], "")
            + &std::process::id().to_string(),
    );
    let b: Vec<u8> = i
        .pixels()
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let _ = std::fs::create_dir_all(thumbs());
    if image::save_buffer_with_format(
        &tmp,
        &b,
        i.width() as u32,
        i.height() as u32,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .is_err()
        || std::fs::rename(&tmp, &f).is_err()
    {
        let _ = std::fs::remove_file(&tmp);
    }
    trim_thumbs(THUMBS);
    Some(i)
}
fn decode(p: &Path, px: u32) -> Option<egui::ColorImage> {
    if p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"))
    {
        return svg(&std::fs::read(p).ok()?, px);
    }
    let mut r = image::ImageReader::open(p)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut l = image::Limits::default();
    l.max_alloc = Some(1 << 30);
    r.limits(l);
    // Un téléphone tenu debout enregistre une photo couchée, et note de quel côté la tourner.
    let mut d = r.into_decoder().ok()?;
    let side = image::ImageDecoder::orientation(&mut d)
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let i = image::DynamicImage::from_decoder(d).ok()?;
    let mut i = if i.width() > px || i.height() > px {
        i.thumbnail(px, px)
    } else {
        i
    };
    i.apply_orientation(side);
    Some(to_color(i, px))
}
pub fn svg(b: &[u8], px: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg};
    // Des milliers de groupes l'un dans l'autre épuiseraient la pile, et la barre avec.
    let o = usvg::Options {
        max_depth: 128,
        ..Default::default()
    };
    let t = usvg::Tree::from_data(b, &o, &usvg::Resolvers::default()).ok()?;
    let s = t.size();
    let k = px as f32 / s.width().max(s.height());
    let (w, h) = (
        (s.width() * k).ceil().max(1.0) as u32,
        (s.height() * k).ceil().max(1.0) as u32,
    );
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&t, tiny_skia::Transform::from_scale(k, k), &mut pm.as_mut());
    Some(egui::ColorImage::from_rgba_premultiplied(
        [w as usize, h as usize],
        pm.data(),
    ))
}
/// Dessine un émoji avec la police en couleur du système. Rien si elle manque ou ne le connaît pas.
fn emoji(c: &str, px: u32) -> Option<egui::ColorImage> {
    use resvg::{
        tiny_skia,
        usvg::{self, fontdb::Database},
    };
    static FONT: std::sync::LazyLock<Option<(Arc<Database>, String)>> =
        std::sync::LazyLock::new(|| {
            let f = [
                "/usr/share/fonts/noto/NotoColorEmoji.ttf",
                "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
                "/usr/share/fonts/google-noto-color-emoji-fonts/NotoColorEmoji.ttf",
                "/usr/share/fonts/noto-emoji/NotoColorEmoji.ttf",
                "C:\\Windows\\Fonts\\seguiemj.ttf",
            ]
            .into_iter()
            .find(|f| Path::new(f).is_file())?;
            let mut db = Database::new();
            db.load_font_file(f).ok()?;
            let name = db.faces().next()?.families.first()?.0.clone();
            Some((Arc::new(db), name))
        });
    let (db, name) = FONT.as_ref()?;
    let s = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='120' height='120'><text x='60' y='93' font-size='90' text-anchor='middle' font-family='{name}'>{c}</text></svg>"
    );
    let db = db.clone();
    let font = usvg::FontdbResolver::new(move || db);
    let t = usvg::Tree::from_str(
        &s,
        &usvg::Options::default(),
        &usvg::Resolvers {
            font: &font,
            ..Default::default()
        },
    )
    .ok()?;
    let mut pm = tiny_skia::Pixmap::new(px, px)?;
    resvg::render(
        &t,
        tiny_skia::Transform::from_scale(px as f32 / 120.0, px as f32 / 120.0),
        &mut pm.as_mut(),
    );
    pm.data()
        .iter()
        .any(|b| *b != 0)
        .then(|| egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data()))
}
pub fn unescape(s: &str) -> String {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%'
            && let Some(h) = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            o.push(h);
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Les programmes sont mesurés tant qu'on regarde ; ensuite, leur liste ne reste pas en mémoire.
    #[test]
    fn programmes_le_temps_d_un_regard() {
        let mut t = Table::default();
        t.read(true);
        // Deux mesures font une durée ; ce test travaille entre elles.
        let at = Instant::now();
        while at.elapsed() < Duration::from_millis(600) {
            std::hint::black_box(at);
        }
        let l = t.read(true);
        assert!(!l.is_empty() && l.len() <= 6);
        assert!(l[0].1 > 0.0, "au moins ce test travaille");
        assert!(l.windows(2).all(|w| w[0].1 >= w[1].1));
        assert!(t.0.as_ref().is_some_and(|s| !s.processes().is_empty()));
        assert!(t.read(false).is_empty() && t.0.is_none());
    }
    /// Le dernier devant, une seule fois chacun, sans ce qui a disparu.
    #[test]
    fn recents_reunis() {
        let at = |n: i64| {
            chrono::DateTime::from_timestamp(n, 0)
                .unwrap()
                .with_timezone(&chrono::Local)
        };
        let app = App {
            id: "kate".into(),
            name: "Kate".into(),
            hint: String::new(),
            exec: String::new(),
            icon: String::new(),
            class: String::new(),
            terminal: false,
            acts: vec![],
        };
        let mut st = Store::default();
        for (k, n) in [
            ("app:partie", 90),
            ("file:/x/a.txt", 10),
            ("app:kate", 20),
            ("file:/x/a.txt", 30),
        ] {
            st.opened(k.into(), n)
        }
        assert_eq!(st.recent.len(), 3);
        let desk = vec![
            (at(40), "/x/a.txt".into()),
            (at(35), "/x/dossier".into()),
            (at(50), "/x/effacé.pdf".into()),
            (at(5), "/x/plan.odt.lnk".into()),
        ];
        let v = merge(&st.recent, &[app], desk, |p| {
            (!p.ends_with("effacé.pdf")).then(|| p.ends_with("dossier"))
        });
        let names: Vec<_> = v.iter().map(|r| (r.name.as_str(), r.dir)).collect();
        assert_eq!(
            names,
            [
                ("a.txt", false),
                ("dossier", true),
                ("Kate", false),
                ("plan.odt", false)
            ]
        );
    }
    /// Panneau refermé : ses images partent, celles de la barre restent.
    #[test]
    fn images_rendues_au_repos() {
        let c = egui::Context::default();
        let mut i = Images::new(&c);
        let d = std::env::temp_dir().join(format!("lucarne-repos-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let key = |n: &str| {
            let p = d.join(n);
            image::RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 40]))
                .save(&p)
                .unwrap();
            format!("file:{}", p.display())
        };
        let (bar, guest) = (key("barre.png"), key("panneau.png"));
        for _ in 0..500 {
            i.poll(&c);
            let a = i.get(&bar, 16).is_some();
            i.guest = true;
            let b = i.get(&guest, 16).is_some();
            i.guest = false;
            if a && b {
                break;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        assert!(i.map.len() == 2 && i.map.values().all(|v| v.0.bytes() > 0));
        i.rest();
        assert!(i.map.contains_key(&bar) && !i.map.contains_key(&guest));
        // Une pochette que la barre ne montre plus depuis longtemps s'en va aussi.
        i.frame += 1000;
        i.rest();
        assert!(i.map.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Sans recherche, l'index retourne sur le disque ; la recherche suivante le retrouve entier.
    #[test]
    fn index_au_repos() {
        let s = crate::state::Shared::demo();
        let d = std::env::temp_dir().join(format!("lucarne-somme-{}", std::process::id()));
        std::fs::create_dir_all(d.join("dossier")).unwrap();
        std::fs::write(d.join("dossier/devis.txt"), "x").unwrap();
        s.get().cfg.roots = vec![d.clone()];
        reindex(&s);
        let n = s.get().index.len();
        assert!(n > 0);
        doze(&s);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(s.get().index.len(), n, "il vient de servir");
        s.get().index_used = Instant::now().checked_sub(NAP * 2);
        doze(&s);
        let wait = |ok: &dyn Fn() -> bool| {
            for _ in 0..300 {
                if ok() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10))
            }
            false
        };
        assert!(wait(&|| s.get().index.len() == 0), "il dort");
        rouse(&s);
        let hit = s
            .get()
            .index
            .search("devis", crate::index::Kind::All, 5, &|_| 0);
        assert_eq!(hit.len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn couleurs_de_pochette() {
        let of = |f: &dyn Fn(usize) -> [u8; 3]| {
            hues_of(&egui::ColorImage::from_rgb(
                [40, 40],
                &(0..1600).flat_map(f).collect::<Vec<_>>(),
            ))
        };
        // Deux tiers de rouge, un tiers de bleu : pas de violet.
        assert_eq!(
            of(&|i| if i % 3 == 0 {
                [20, 40, 220]
            } else {
                [230, 30, 20]
            })
            .unwrap()
            .map(|c| c.to_array()),
            [[230, 30, 20, 255], [20, 40, 220, 255]]
        );
        let one = of(&|_| [30, 200, 90]).unwrap();
        assert_eq!(one[0], one[1]);
        assert!(
            of(&|i| [i as u8; 3]).is_none(),
            "une photo grise n'a pas de couleur"
        );
    }
    #[test]
    fn seule_la_derniere_demande_compte() {
        let c = egui::Context::default();
        let mut l = Latest::new(&c);
        assert!(!l.pending() && l.take(Duration::ZERO).is_none());
        for i in 0..50 {
            l.ask(move || {
                std::thread::sleep(Duration::from_millis(5));
                i
            })
        }
        // Les demandes dépassées sont sautées, pas calculées une à une.
        let t = Instant::now();
        assert_eq!(l.take(Duration::from_secs(5)), Some(49));
        assert!(
            t.elapsed() < Duration::from_millis(150)
                && !l.pending()
                && l.take(Duration::ZERO).is_none()
        );
    }
    #[test]
    fn coller_n_attend_personne() {
        let (p, c) = (Paste::default(), egui::Context::default());
        // Une application figée : la demande rend la main aussitôt, et n'en empile pas plus de quatre.
        let t = Instant::now();
        for _ in 0..20 {
            p.with(
                || {
                    std::thread::sleep(Duration::from_millis(200));
                    None
                },
                || {},
            )
        }
        assert!(
            t.elapsed() < Duration::from_millis(100)
                && p.0.1.load(Relaxed) == 4
                && p.take().is_empty()
        );
        std::thread::sleep(Duration::from_millis(400));
        let (tx, rx) = std::sync::mpsc::channel();
        p.with(
            || Some("un\r\ndeux".into()),
            move || {
                let _ = tx.send(());
            },
        );
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // Le texte arrive avant l'image suivante, et Ctrl+C devient « copier ».
        let key = egui::Event::Key {
            key: egui::Key::C,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        let mut raw = egui::RawInput {
            events: vec![key],
            ..Default::default()
        };
        p.keys(&c, &mut raw);
        assert_eq!(
            raw.events,
            [egui::Event::Copy, egui::Event::Paste("un\ndeux".into())]
        );
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn un_tube_muet_est_abandonne() {
        use std::io::Write;
        let (r, mut w) = std::io::pipe().unwrap();
        w.write_all(b"debut").unwrap();
        let t = Instant::now();
        assert!(sys::read_by(r, 100, Duration::from_millis(120)).is_none());
        assert!((100..600).contains(&t.elapsed().as_millis()));
        let (r, mut w) = std::io::pipe().unwrap();
        w.write_all("été".as_bytes()).unwrap();
        drop(w);
        assert_eq!(
            sys::read_by(r, 100, Duration::from_secs(5)).unwrap(),
            "été".as_bytes()
        );
    }
    /// Un morceau passerait pour le contenu entier : trop long, rien n'est rendu.
    #[cfg(target_os = "linux")]
    #[test]
    fn jamais_un_contenu_coupe() {
        use std::io::Write;
        let read = |n: usize| {
            let (r, mut w) = std::io::pipe().unwrap();
            w.write_all(&vec![b'a'; n]).unwrap();
            drop(w);
            sys::read_all(r, 100, Duration::from_secs(5))
        };
        assert_eq!(read(100).map(|b| b.len()), Ok(100));
        assert_eq!(read(101), Err(sys::Halt::Big));
    }
    #[test]
    fn dessin_trop_imbrique() {
        let deep = |n: usize| {
            let (a, b) = ("<g opacity='.9'>".repeat(n), "</g>".repeat(n));
            format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'>{a}<path d='M0 0h8v8z'/>{b}</svg>"
            )
        };
        // Sur la pile des fils de la barre.
        let run = |s: String| {
            std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn(move || svg(s.as_bytes(), 32).is_some())
                .unwrap()
                .join()
                .unwrap()
        };
        assert!(run(deep(20)));
        run(deep(20_000));
    }
    #[test]
    fn les_plus_vieux_s_en_vont() {
        let d = std::env::temp_dir().join(format!("lucarne-prune-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let t = std::time::SystemTime::now();
        for i in 0..6u64 {
            let f = std::fs::File::create(d.join(format!("zone-{i}"))).unwrap();
            f.set_len(10).unwrap();
            f.set_modified(t - Duration::from_secs(i)).unwrap();
        }
        std::fs::write(d.join("autre"), "x").unwrap();
        let left = || {
            let mut v: Vec<String> = std::fs::read_dir(&d)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v.join(" ")
        };
        prune(&d, "zone-", 4, u64::MAX, |p| p.ends_with("zone-5"));
        assert_eq!(left(), "autre zone-0 zone-1 zone-2 zone-3 zone-5");
        prune(&d, "zone-", 9, 20, |_| false);
        assert_eq!(left(), "autre zone-0 zone-1");
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn grande_image_avant_les_vignettes() {
        let mut w = Wanted {
            v: [("a", 192), ("photo", 4096), ("b", 192), ("c", 192)]
                .map(|x| (x.0.to_owned(), x.1))
                .to_vec(),
            shut: false,
        };
        let mut next = || w.next().map(|x| x.0).unwrap_or_default();
        assert_eq!(
            [next(), next(), next(), next(), next()],
            ["photo", "c", "b", "a", ""]
        );
    }
    #[test]
    fn photo_debout_et_vignette_gardee() {
        use image::ImageEncoder;
        let d = std::env::temp_dir().join(format!("lucarne-photo-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let f = d.join("a.jpg");
        // Une image couchée, bruitée pour peser son poids, que son étiquette demande de tourner d'un quart.
        let mut x = 1u32;
        let px: Vec<u8> = (0..800 * 600 * 3)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect();
        let mut b = vec![];
        let mut e = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 95);
        e.set_exif_metadata(vec![
            b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0,
        ])
        .unwrap();
        e.write_image(&px, 800, 600, image::ExtendedColorType::Rgb8)
            .unwrap();
        std::fs::write(&f, &b).unwrap();
        assert_eq!(load_file(&f, 4096).unwrap().resolution(), [600, 800]);
        let a = load_file(&f, 192).unwrap();
        assert_eq!(a.resolution(), [144, 192]);
        assert_eq!(std::fs::read_dir(thumbs()).unwrap().count(), 1);
        assert!(
            load_file(&f, 192).unwrap() == a,
            "la vignette relue est la même"
        );
        // L'image effacée pour de bon n'en laisse aucune trace.
        forget_thumbs();
        assert!(!thumbs().exists());
        assert!(load_file(&f, 192).is_some());
        trim_thumbs(0);
        assert_eq!(std::fs::read_dir(thumbs()).unwrap().count(), 0);
        let _ = (
            std::fs::remove_dir_all(&d),
            std::fs::remove_dir_all(thumbs()),
        );
    }
    /// Un long parcours de photos ne garde en mémoire que ce qu'on voit, plus un peu.
    #[test]
    fn images_bornees() {
        let c = egui::Context::default();
        let mut i = Images::new(&c);
        for n in 0..40 {
            let t = c.load_texture(
                "x",
                egui::ColorImage::filled([2048, 1024], egui::Color32::RED),
                Default::default(),
            );
            i.map.insert(format!("p{n}"), (Tex::Ready(t), i.frame));
            i.poll(&c);
            i.get("p0", 96); // toujours à l'écran
        }
        let size: usize = i.map.values().map(|v| v.0.bytes()).sum();
        assert!(
            size <= ROOM
                && i.map.contains_key("p0")
                && i.map.contains_key("p39")
                && !i.map.contains_key("p5"),
            "{} Mo",
            size >> 20
        );
    }
    #[test]
    fn titres_de_chansons() {
        let f = |a: &str, t: &str| {
            let (a, t) = clean_song(a, t);
            format!("{a}|{t}")
        };
        assert_eq!(
            f(
                "DaftPunkVEVO",
                "Daft Punk - Get Lucky (Official Video) ft. Pharrell"
            ),
            "Daft Punk|Get Lucky"
        );
        assert_eq!(
            f(
                "RickAstleyVEVO",
                "Rick Astley - Never Gonna Give You Up (Official Music Video)"
            ),
            "Rick Astley|Never Gonna Give You Up"
        );
        assert_eq!(
            f("Queen", "Bohemian Rhapsody - Remastered 2011"),
            "Queen|Bohemian Rhapsody"
        );
        assert_eq!(f("Stromae - Topic", "Papaoutai"), "Stromae|Papaoutai");
        assert_eq!(f("A", "Titre (Partie 2)"), "A|Titre (Partie 2)");
    }
    #[test]
    fn lrc() {
        assert_eq!(
            parse_lrc("[ar:x]\n[00:12.50] Salut\n[01:02.00]Toi\n[00:20.00][00:40.00]Encore"),
            vec![
                LyricLine {
                    at: 12.5,
                    text: "Salut".into(),
                    words: vec![],
                },
                LyricLine {
                    at: 20.0,
                    text: "Encore".into(),
                    words: vec![],
                },
                LyricLine {
                    at: 40.0,
                    text: "Encore".into(),
                    words: vec![],
                },
                LyricLine {
                    at: 62.0,
                    text: "Toi".into(),
                    words: vec![],
                },
            ]
        );
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="8.142" end="10.984"><span begin="8.142" end="8.719">Sun's</span> <span begin="8.719" end="8.929">up</span></p>
        </div></body></tt>"#;
        let lines = parse_ttml(ttml);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Sun's up");
        assert_eq!(lines[0].words.len(), 2);
        assert!((lines[0].words[1].at - 8.719).abs() < 0.001);
        let glued = parse_ttml(
            r#"<tt><body><div><p begin="1:08.190" end="1:09.000"><span begin="1:08.190" end="1:08.400">car</span><span begin="1:08.400" end="1:08.900">eers</span> <span begin="1:08.900" end="1:09.000">now</span></p></div></body></tt>"#,
        );
        assert_eq!(glued[0].text, "careers now");
        assert_eq!(glued[0].words.len(), 3);
    }
    #[test]
    fn uri() {
        assert_eq!(unescape("/a%20b/%C3%A9t%C3%A9%"), "/a b/été%");
    }
    /// Un schéma autre que http(s) est refusé avant d'atteindre le système.
    #[test]
    fn adresse() {
        let s = crate::state::Shared::demo();
        for bad in [
            "javascript:alert(1)",
            "file:///tmp/x",
            "zoommtg://zoom.us/join",
        ] {
            s.get().toast = None;
            run(&s, Action::Url(bad.into()));
            assert_eq!(
                s.get().toast.as_ref().map(|t| t.0.as_str()),
                Some("Adresse refusée"),
                "{bad}"
            );
        }
    }
}
