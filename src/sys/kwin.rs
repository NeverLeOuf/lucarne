//! Ce que KWin sait et fait pour la barre : fenêtres, bord de l'écran et bureaux, par un seul script qui reste chargé
//! (`kwin.js`). Il demande la suite, on lui répond quand il y a un ordre ; il n'envoie que ce qui a changé.
use super::linux::*;
use crate::{services::spawn, state::*};
use serde_json::{Value, json};
use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Condvar, Mutex, MutexGuard},
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

const SCRIPT: &str = include_str!("kwin.js");
const NAME: &str = "lucarne";
/// KDE abandonne un appel sans réponse au bout de 25 secondes : on répond « rien » juste avant.
const HOLD: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Line {
    turn: u32,
    conf: Value,
    on: bool,
    next: u64,
    orders: Vec<Order>,
    waker: Option<Waker>,
    asked: Option<Instant>,
    told: Option<Instant>,
}
/// Un ordre reste là jusqu'à ce que le script, l'ayant exécuté, demande la suite.
struct Order {
    n: u64,
    v: Value,
    gone: bool,
}
static LINE: (Mutex<Option<Line>>, Condvar) = (Mutex::new(None), Condvar::new());
fn line() -> MutexGuard<'static, Option<Line>> {
    let mut g = LINE.0.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_default();
    g
}

/// La réponse au script : elle attend un ordre. Un script d'avant reçoit `null` et s'arrête.
pub(super) struct Orders {
    pub turn: u32,
    pub since: Option<Instant>,
}
impl Future for Orders {
    type Output = String;
    fn poll(mut self: Pin<&mut Self>, c: &mut Context) -> Poll<String> {
        let mut g = line();
        let l = g.as_mut().unwrap();
        if self.turn != l.turn {
            return Poll::Ready("null".into());
        }
        let since = *self.since.get_or_insert_with(|| {
            l.orders.retain(|o| !o.gone);
            LINE.1.notify_all();
            Instant::now()
        });
        if !l.orders.is_empty() || since.elapsed() >= HOLD {
            (l.waker, l.asked, l.told) = (None, None, Some(Instant::now()));
            let v: Vec<Value> = l
                .orders
                .iter_mut()
                .map(|o| {
                    o.gone = true;
                    o.v.clone()
                })
                .collect();
            LINE.1.notify_all();
            return Poll::Ready(Value::from(v).to_string());
        }
        (l.waker, l.asked) = (Some(c.waker().clone()), Some(since));
        LINE.1.notify_all();
        Poll::Pending
    }
}
static NUDGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Session déverrouillée : recharger le script tout de suite, sans attendre le prochain délai.
pub(super) fn nudge() {
    NUDGE.store(true, std::sync::atomic::Ordering::SeqCst);
    LINE.1.notify_all();
}

/// Répond « rien » aux attentes trop longues, et recharge un script qui ne demande plus la suite (KWin relancé). Dort le reste du temps.
fn hold() {
    const LATE: Duration = Duration::from_secs(5);
    const MOST: Duration = Duration::from_secs(30);
    let mut backoff = Duration::from_secs(1);
    if !load() {
        backoff = Duration::from_secs(1);
    }
    line().as_mut().unwrap().told = Some(Instant::now());
    let mut g = line();
    loop {
        if NUDGE.swap(false, std::sync::atomic::Ordering::SeqCst) {
            drop(g);
            if load() {
                backoff = Duration::from_secs(1);
            } else {
                backoff = (backoff * 2).min(MOST);
            }
            g = line();
            continue;
        }
        let l = g.as_mut().unwrap();
        let left = match (l.asked, l.told) {
            (Some(t), _) => HOLD.saturating_sub(t.elapsed()),
            (_, Some(t)) if !l.on => backoff.saturating_sub(t.elapsed()),
            (_, Some(t)) => LATE.saturating_sub(t.elapsed()),
            _ => LATE,
        };
        if !left.is_zero() {
            g = LINE
                .1
                .wait_timeout(g, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
            continue;
        }
        let lost = l.asked.is_none();
        let wake = l.waker.take();
        l.asked = None;
        l.told = Some(Instant::now());
        drop(g);
        if let Some(w) = wake {
            w.wake();
        }
        if lost {
            if load() {
                backoff = Duration::from_secs(1);
            } else {
                backoff = (backoff * 2).min(MOST);
            }
        }
        g = line();
    }
}
/// Donne un ordre, et attend que le script l'ait exécuté. Muet, il est rechargé une fois.
pub(super) fn order(o: Value) -> Result<(), String> {
    if !line().as_ref().unwrap().on {
        return Err("Le bureau ne répond pas".into());
    }
    if give(&o) || (load() && give(&o)) {
        Ok(())
    } else {
        Err("Le bureau ne répond pas".into())
    }
}
/// Le curseur tient-il un onglet, tout en haut d'une fenêtre sans barre de titre ? Sans réponse vite reçue, non.
pub(super) fn grips_tab() -> bool {
    let n = {
        let mut g = line();
        let l = g.as_mut().unwrap();
        if !l.on {
            return false;
        }
        l.next += 1;
        let n = l.next;
        l.orders.push(Order {
            n,
            v: json!(["grip", n]),
            gone: false,
        });
        if let Some(w) = l.waker.take() {
            w.wake()
        }
        n
    };
    let (g, _) = GRIP
        .1
        .wait_timeout_while(
            GRIP.0.lock().unwrap_or_else(|e| e.into_inner()),
            Duration::from_millis(200),
            |g| g.0 != n,
        )
        .unwrap_or_else(|e| e.into_inner());
    let yes = g.0 == n && g.1;
    drop(g);
    line().as_mut().unwrap().orders.retain(|o| o.n != n);
    yes
}
/// La réponse du script, et à quelle question.
static GRIP: (Mutex<(u64, bool)>, Condvar) = (Mutex::new((0, false)), Condvar::new());
pub(super) fn grip(n: u64, tab: bool) {
    *GRIP.0.lock().unwrap_or_else(|e| e.into_inner()) = (n, tab);
    GRIP.1.notify_all();
}
fn give(o: &Value) -> bool {
    let (n, w) = {
        let mut g = line();
        let l = g.as_mut().unwrap();
        l.next += 1;
        let n = l.next;
        l.orders.push(Order {
            n,
            v: o.clone(),
            gone: false,
        });
        (n, l.waker.take())
    };
    if let Some(w) = w {
        w.wake()
    }
    let waits = |g: &mut Option<Line>| g.as_ref().unwrap().orders.iter().any(|x| x.n == n);
    let (mut g, _) = LINE
        .1
        .wait_timeout_while(line(), Duration::from_millis(1500), waits)
        .unwrap_or_else(|e| e.into_inner());
    let l = g.as_mut().unwrap();
    let left = l.orders.len();
    l.orders.retain(|x| x.n != n);
    left == l.orders.len()
}
/// Charge le script. Faux sans KWin.
fn load() -> bool {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if line().as_ref().unwrap().conf.is_null() {
        return false;
    }
    let Some(c) = session() else { return false };
    let (js, wake) = {
        let mut g = line();
        let l = g.as_mut().unwrap();
        l.turn += 1;
        let wake = l.waker.take();
        l.asked = None;
        l.told = Some(Instant::now());
        l.orders.retain(|o| !o.gone);
        (
            SCRIPT
                .replace("TOUR", &l.turn.to_string())
                .replace("REGLAGES", &l.conf.to_string()),
            wake,
        )
    };
    // L'ancien Orders doit se terminer : son tour a changé, il rend `null`. Sans ce réveil,
    // la tâche reste pendue et plus aucun appel vers Lucarne n'aboutit.
    if let Some(w) = wake {
        w.wake();
    }
    let dir = dirs::runtime_dir().unwrap_or_else(data_dir).join("lucarne");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join("lucarne.js");
    if std::fs::write(&f, js).is_err() {
        return false;
    }
    unload();
    let ask = |m: &str, a: &dyn Fn() -> zbus::Result<zbus::Message>| {
        a().map_err(|e| eprintln!("lucarne : KWin, {m} : {e}")).ok()
    };
    // KWin numérote les scripts d'après leur nombre : le numéro rendu peut être celui d'un autre, et le lancer par ce
    // numéro ne fait alors rien. `start` lance tout ce qui est chargé et ne tourne pas encore, sans passer par lui.
    let at = (
        Some("org.kde.KWin"),
        "/Scripting",
        Some("org.kde.kwin.Scripting"),
    );
    let ok = ask("chargement", &|| {
        c.call_method(
            at.0,
            at.1,
            at.2,
            "loadScript",
            &(f.to_string_lossy().as_ref(), NAME),
        )
    })
    .and_then(|m| m.body().deserialize::<i32>().ok())
    .is_some_and(|i| i >= 0)
        && ask("lancement", &|| {
            c.call_method(at.0, at.1, at.2, "start", &())
        })
        .is_some();
    line().as_mut().unwrap().on = ok;
    ok
}
/// À l'arrêt : le script s'en va, et rien ne le recharge.
pub(super) fn stop() {
    {
        let mut g = line();
        if let Some(l) = g.as_mut() {
            (l.on, l.conf) = (false, Value::Null);
        }
    }
    unload();
}
fn unload() {
    // Les deux derniers noms sont ceux d'avant la 0.4.3, encore chargés si elle remplace une barre en marche.
    for n in [NAME, "lucarne-watch", "lucarne-bureaux"] {
        let _ = session().map(|c| {
            c.call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                "unloadScript",
                &(n,),
            )
        });
    }
}

// ---------- fenêtres ----------
#[derive(serde::Deserialize)]
struct W {
    id: String,
    title: String,
    app: String,
    active: bool,
    pid: i64,
    top: bool,
    low: bool,
    urgent: bool,
    desks: Vec<String>,
    bare: bool,
    #[serde(default)]
    fs: bool,
    out: String,
    area: Option<[i32; 4]>,
}
impl From<W> for Win {
    fn from(w: W) -> Win {
        Win {
            id: w.id,
            title: w.title,
            app: w.app,
            active: w.active,
            pid: w.pid.max(0) as u32,
            top: w.top,
            low: w.low,
            urgent: w.urgent,
            desks: w.desks,
            bare: w.bare,
            fullscreen: w.fs,
            out: w.out,
            area: w.area,
        }
    }
}
#[derive(serde::Deserialize)]
struct News {
    n: u64,
    all: bool,
    set: Vec<W>,
    order: Option<Vec<String>>,
}
/// Reporte des nouvelles sur la liste. Faux s'il en manque : il faut alors tout redemander.
fn merge(v: &mut Vec<Win>, last: &mut u64, m: News) -> bool {
    if !m.all && m.n != *last + 1 {
        return false;
    }
    *last = m.n;
    if m.all {
        v.clear()
    }
    for w in m.set {
        let w = Win::from(w);
        match v.iter_mut().find(|x| x.id == w.id) {
            Some(x) => *x = w,
            None => v.push(w),
        }
    }
    let Some(o) = m.order else { return true };
    v.retain(|w| o.contains(&w.id));
    v.sort_by_key(|w| o.iter().position(|i| *i == w.id));
    v.len() == o.len()
}
pub(super) fn windows(s: &S, json: &str) {
    static LAST: Mutex<u64> = Mutex::new(0);
    let Ok(m) = serde_json::from_str::<News>(json) else {
        return;
    };
    let (mut last, mut whole) = (LAST.lock().unwrap_or_else(|e| e.into_inner()), true);
    // Une nouvelle arrivée après une plus récente, quand tout vient d'être renvoyé, n'apprend plus rien.
    if !m.all && m.n <= *last {
        return;
    }
    let (mut front, mut quit) = (false, None);
    s.update(|d| {
        let mut v = d.windows.clone();
        whole = merge(&mut v, &mut last, m);
        let c = whole && d.windows != v;
        if c {
            let on = |v: &[Win]| v.iter().find(|w| w.active).map(|w| w.id.clone());
            let moved = on(&d.windows) != on(&v);
            front = d.cfg.app_menu() && moved;
            quit = d.windows.iter().find(|w| w.active && moved).cloned();
            d.windows = v
        }
        c
    });
    if let Some(w) = quit {
        super::ended::left(&w)
    }
    // Les services qui suivent le plein écran (énergie) dorment jusqu'à ce changement.
    s.poke();
    // Une autre application devant : ses menus sont à lire.
    if front {
        s.poke()
    }
    if !whole {
        spawn("fenetres", || {
            let _ = order(json!(["all"]));
        })
    }
}
/// Suit les fenêtres ; la bande surveillée a la hauteur réelle de la barre.
pub(super) fn watch(c: &Config, zen: bool, screens: &[String]) {
    let z = crate::config::UI_SCALE;
    let side = |low: bool| json!({ "top": !low, "on": c.band(low) > 0.0, "always": zen, "fixed": c.show(low) == crate::config::Show::Fixed, "band": (c.band(low) * z).round() });
    let mut conf = json!({ "bars": screens, "sides": [side(false), side(true)] });
    let on = {
        let mut g = line();
        if let Some(l) = g.as_mut() {
            conf["auto"] = json!(l.conf["auto"] == true);
            l.conf = conf.clone();
            l.on
        } else {
            false
        }
    };
    if on {
        let _ = order(json!(["setup", conf]));
        return;
    }
    static HOLDER: std::sync::Once = std::sync::Once::new();
    HOLDER.call_once(|| {
        spawn("kwin", hold);
        // Tuée net, Lucarne laisserait son script suivre les fenêtres pour rien.
        super::sentry::post()
    });
}

// ---------- bureaux virtuels ----------
fn kept() -> PathBuf {
    data_dir().join("bureaux.json")
}
/// Tout sur le bureau en cours. Les bureaux automatiques en recréeraient un aussitôt : ils se coupent.
pub(super) fn gather(s: &S) -> Result<(), String> {
    let auto = s.get().cfg.desks_auto;
    order(json!(["gather"]))?;
    if auto {
        line().as_mut().unwrap().conf["auto"] = json!(false);
        let _ = std::fs::write(kept(), "1");
        s.set(|c| c.desks_auto = false);
        s.poke();
    }
    s.toast(if auto {
        "Un seul bureau, bureaux automatiques coupés"
    } else {
        "Toutes les fenêtres sont ici"
    });
    Ok(())
}
/// Allume ou éteint la gestion automatique. À l'arrêt, on retrouve le nombre de bureaux d'avant.
pub(super) fn auto_desks(on: bool) {
    line().as_mut().unwrap().conf["auto"] = json!(on);
    if on {
        if !kept().exists()
            && let Some(n) = super::tray::desk_count()
        {
            let _ = std::fs::create_dir_all(data_dir());
            let _ = std::fs::write(kept(), n.to_string());
        }
        let _ = order(json!(["auto", true, 0]));
        return;
    }
    let Some(n) = std::fs::read_to_string(kept())
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
    else {
        return;
    };
    if order(json!(["auto", false, n.clamp(1, 20)])).is_ok() {
        let _ = std::fs::remove_file(kept());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn news(n: u64, all: bool, set: &[(&str, &str)], order: Option<&[&str]>) -> News {
        let set: Vec<Value> = set.iter().map(|(id, t)| json!({ "id": id, "title": t, "app": "x", "active": false, "pid": 1, "top": false, "low": false, "urgent": false, "desks": [], "bare": false, "out": "", "area": null })).collect();
        serde_json::from_value(json!({ "n": n, "all": all, "set": set, "order": order })).unwrap()
    }
    #[test]
    fn fenetres_par_differences() {
        let (mut v, mut n) = (vec![], 0);
        let see = |v: &[Win]| {
            v.iter()
                .map(|w| format!("{}={}", w.id, w.title))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(
            !merge(&mut v, &mut n, news(4, false, &[("a", "un")], None)),
            "rien de sûr avant une liste complète"
        );
        assert!(
            merge(
                &mut v,
                &mut n,
                news(5, true, &[("a", "un"), ("b", "deux")], Some(&["b", "a"]))
            ) && see(&v) == "b=deux a=un"
        );
        assert!(
            merge(&mut v, &mut n, news(6, false, &[("a", "neuf")], None))
                && see(&v) == "b=deux a=neuf"
        );
        assert!(
            merge(
                &mut v,
                &mut n,
                news(7, false, &[("c", "trois")], Some(&["c", "a"]))
            ) && see(&v) == "c=trois a=neuf"
        );
        assert!(
            !merge(&mut v, &mut n, news(9, false, &[], Some(&["a"]))),
            "une nouvelle perdue se voit"
        );
        assert!(
            !merge(&mut v, &mut n, news(8, false, &[], Some(&["a", "z"]))),
            "une fenêtre inconnue aussi"
        );
    }
}
