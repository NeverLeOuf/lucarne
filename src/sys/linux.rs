//! Couche système Linux : D-Bus (MPRIS, NetworkManager, BlueZ, KWin…), .desktop, icônes.
use super::{AGAIN, again, next_try, note_crash, probe};
use crate::{services::{detach, spawn, svg, load_file}, state::*};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::{Duration, Instant},
};
use zbus::{blocking::{Connection, MessageIterator, Proxy, connection}, zvariant::{OwnedObjectPath, OwnedValue, Value}};

const NAME: &str = "org.lucarne.Shell";
pub(super) type Props = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

pub(super) fn session() -> Option<&'static Connection> {
    static C: OnceLock<Option<Connection>> = OnceLock::new();
    C.get_or_init(|| connection::Builder::session().ok()?.method_timeout(Duration::from_secs(3)).build().ok()).as_ref()
}
fn system() -> Option<&'static Connection> {
    static C: OnceLock<Option<Connection>> = OnceLock::new();
    C.get_or_init(|| connection::Builder::system().ok()?.method_timeout(Duration::from_secs(3)).build().ok()).as_ref()
}
pub(super) fn proxy(c: &Connection, dest: &str, path: &str, iface: &str) -> Option<Proxy<'static>> {
    zbus::blocking::proxy::Builder::new(c)
        .destination(dest.to_owned()).ok()?
        .path(path.to_owned()).ok()?
        .interface(iface.to_owned()).ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build().ok()
}
pub(super) fn s_of(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(s) => Some(s.to_string()),
        Value::Value(v) => s_of(v),
        Value::Array(a) => {
            let l: Vec<String> = a.iter().filter_map(s_of).collect();
            (!l.is_empty()).then(|| l.join(", "))
        }
        _ => None,
    }
}
pub(super) fn n_of(v: &Value) -> Option<f64> {
    Some(match v {
        Value::I64(x) => *x as f64,
        Value::U64(x) => *x as f64,
        Value::I32(x) => *x as f64,
        Value::U32(x) => *x as f64,
        Value::F64(x) => *x,
        Value::U8(x) => *x as f64,
        Value::Value(v) => return n_of(v),
        _ => return None,
    })
}
pub(super) fn b_of(v: &Value) -> bool {
    matches!(v, Value::Bool(true)) || matches!(v, Value::Value(v) if b_of(v))
}

// ---------- instance unique et commandes ----------
struct Bus(S);
#[zbus::interface(name = "org.lucarne.Shell")]
impl Bus {
    fn command(&self, name: &str) {
        if let Some(c) = Cmd::parse(name) {
            self.0.update(|d| { d.cmds.push(c); true });
        }
    }
    /// Appelé par notre script KWin à chaque changement de fenêtre.
    fn windows(&self, json: &str) {
        #[derive(serde::Deserialize)]
        struct W { id: String, title: String, app: String, active: bool, #[serde(default)] pid: i64, #[serde(default)] top: bool, #[serde(default)] low: bool, #[serde(default)] urgent: bool, #[serde(default)] desks: Vec<String>, #[serde(default)] bare: bool, #[serde(default)] out: String, #[serde(default)] area: Option<[f64; 4]> }
        if let Ok(v) = serde_json::from_str::<Vec<W>>(json) {
            let v: Vec<Win> = v.into_iter().map(|w| Win { id: w.id, title: w.title, app: w.app, active: w.active, pid: w.pid.max(0) as u32, top: w.top, low: w.low, urgent: w.urgent, desks: w.desks, bare: w.bare, out: w.out, area: w.area.map(|a| a.map(|v| v.round() as i32)) }).collect();
            self.0.update(|d| { let c = d.windows != v; d.windows = v; c });
        }
    }
    /// Le script KWin annonce qu'on pousse contre le bord.
    fn edge(&self, low: bool, screen: &str, held: bool) {
        self.0.update(|d| { d.edge_hit[low as usize] = Some(screen.into()); d.edge_held[low as usize] = held.then(|| screen.into()); true })
    }
    /// La souris a quitté le bord, ou est montée sur la barre.
    fn edge_left(&self, low: bool) { self.0.update(|d| d.edge_held[low as usize].take().is_some()) }
    fn edge_ready(&self) { self.0.update(|d| { (d.edge_kwin, d.edge_held) = (true, Default::default()); true }) }
}

/// Envoie une commande à l'instance en cours. Faux si aucune ne tourne.
pub fn send(cmd: &str) -> bool {
    let Some(c) = session().filter(|c| c.call_method(Some(NAME), "/", Some(NAME), "Command", &(cmd,)).is_ok()) else { return false };
    if cmd == "quit" { gone(c) }
    true
}

/// Attend l'arrêt réel : relancée aussitôt, Lucarne se croirait sinon déjà ouverte. Figée, elle est arrêtée de force.
fn gone(c: &zbus::blocking::Connection) {
    let ask = |m: &str| c.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), m, &(NAME,)).ok();
    let pid = ask("GetConnectionUnixProcessID").and_then(|r| r.body().deserialize::<u32>().ok());
    for _ in 0..200 {
        if ask("NameHasOwner").and_then(|r| r.body().deserialize::<bool>().ok()) != Some(true) { return }
        std::thread::sleep(Duration::from_millis(20));
    }
    let Some(pid) = pid.filter(|p| *p > 1 && *p != std::process::id()) else { return };
    eprintln!("lucarne : ne répond plus, arrêt forcé");
    unsafe { libc::kill(pid as i32, libc::SIGKILL); }
    std::thread::sleep(Duration::from_millis(100));
    stop();
}

/// Prend le nom D-Bus. Faux si Lucarne tourne déjà.
pub fn single(s: &S) -> bool {
    let Some(c) = session() else { return true };
    let _ = c.object_server().at("/", Bus(s.clone()));
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let ask = || matches!(c.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()), Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner));
    // Repartie après une erreur : l'ancien nom met un instant à se libérer.
    ask() || (again() > 0 && (0..100).any(|_| { std::thread::sleep(Duration::from_millis(20)); ask() }))
}

// ---------- repartir après une erreur ----------
/// Relance Lucarne dans le même processus. Ne revient que si les erreurs s'enchaînent : la barre de KDE est alors rendue.
fn relaunch() {
    use std::os::unix::process::CommandExt;
    let (n, born) = BORN.get().copied().unwrap_or((0, Instant::now()));
    // Mise à jour entre-temps : le noyau ajoute « (deleted) » au nom de l'ancien fichier.
    let Ok(exe) = std::env::current_exe().map(|e| PathBuf::from(e.to_string_lossy().trim_end_matches(" (deleted)"))) else { return };
    let mut c = Command::new(exe);
    match next_try(n, born.elapsed()) {
        Some(k) => { eprintln!("lucarne : reprise {k}"); let _ = c.env(AGAIN, k.to_string()).exec(); }
        None => { eprintln!("lucarne : trop d'erreurs de suite, arrêt"); let _ = c.arg("kde").status(); }
    }
}
static BORN: OnceLock<(u32, Instant)> = OnceLock::new();
/// Une erreur dans le programme ne laisse pas sans barre : elle est notée, puis Lucarne repart à la même place.
pub fn revive(s: &S) {
    let once = std::sync::atomic::AtomicBool::new(false);
    let _ = BORN.set((again(), Instant::now()));
    if again() > 0 { s.toast("Lucarne est repartie après une erreur") }
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        // Une seule reprise, même si deux fils tombent ensemble : l'autre attend d'être remplacé.
        if once.swap(true, std::sync::atomic::Ordering::SeqCst) { loop { std::thread::park() } }
        old(i);
        note_crash(i);
        relaunch();
    }));
}
/// Le bureau a coupé la liaison : s'il revient (KWin redémarré), Lucarne aussi. Sinon la session se ferme.
pub(super) fn rejoin(why: &str) -> ! {
    eprintln!("lucarne : liaison avec le bureau perdue ({why})");
    if (0..100).any(|_| { std::thread::sleep(Duration::from_millis(100)); smithay_client_toolkit::reexports::client::Connection::connect_to_env().is_ok() }) { relaunch() }
    stop();
    std::process::exit(1)
}

pub fn start(s: &S) {
    let c = s.clone();
    spawn("status", move || status_loop(&c));
    let c = s.clone();
    spawn("audio", move || loop { audio_loop(&c) });
    let c = s.clone();
    spawn("camera", move || camera_loop(&c));
    let c = s.clone();
    spawn("mpris", move || media_loop(&c));
    let c = s.clone();
    spawn("notifs", move || { let _ = notif_loop(&c); });
    let c = s.clone();
    spawn("keys", move || { let _ = hotkeys(&c); });
    super::clip_wl::start(s);
    super::tray::start(s);
    super::appmenu::start(s);
    super::desk::serve(s);
    let c = s.get().cfg.clone();
    watch(&c, false, &[]);
    let c = s.clone();
    spawn("bureau", move || { let _ = desktop_loop(&c); });
}
/// « Afficher le bureau » (Meta+D) cache les fenêtres sans les réduire : KWin le dit seulement ici.
fn desktop_loop(s: &S) -> Option<()> {
    let p = proxy(session()?, "org.kde.KWin", "/KWin", "org.kde.KWin")?;
    let sig = p.receive_signal("showingDesktopChanged").ok()?;
    let set = |on: bool| s.update(|d| { let c = d.desktop != on; d.desktop = on; c });
    set(p.get_property("showingDesktop").unwrap_or(false));
    for m in sig { if let Ok(on) = m.body().deserialize::<bool>() { set(on) } }
    Some(())
}
pub fn stop() {
    // La barre de KDE revient telle qu'elle était.
    let _ = super::tray::replace_panel(false);
    kwin("unloadScript", "lucarne-watch");
    kwin("unloadScript", "lucarne-bureaux");
}

// ---------- bureaux virtuels automatiques ----------
const DESKS: &str = r#"
const used = d => workspace.stackingOrder.some(w => w.normalWindow && !w.skipSwitcher && !w.onAllDesktops && w.desktops.some(x => x.id === d.id));
"#;
const DESKS_AUTO: &str = r#"
function tidy() {
  let v = workspace.desktops.slice();
  const cur = workspace.currentDesktop, last = v[v.length - 1];
  if (used(last)) { if (v.length < 12) workspace.createDesktop(v.length, "Bureau " + (v.length + 1)); }
  // Le bureau où l'on se trouve vient de se vider juste avant le vide de réserve : un seul suffit.
  else if (v.length > 1 && v[v.length - 2].id === cur.id && !used(cur)) workspace.removeDesktop(last);
  v = workspace.desktops.slice();
  for (let i = v.length - 2; i >= 0; i--) if (v[i].id !== cur.id && !used(v[i])) workspace.removeDesktop(v[i]);
  // Les numéros restent dans l'ordre ; un nom choisi à la main n'est jamais touché.
  workspace.desktops.forEach((d, i) => { if (/^(Bureau|Desktop) \d+$/.test(d.name) && d.name !== "Bureau " + (i + 1)) d.name = "Bureau " + (i + 1); });
}
// Après l'animation de passage, et une seule fois par rafale d'ouvertures.
const later = new QTimer(); later.singleShot = true; later.interval = 450; later.timeout.connect(tidy);
const soon = () => later.start();
const hook = w => w.desktopsChanged.connect(soon);
workspace.stackingOrder.forEach(hook);
workspace.windowAdded.connect(w => { hook(w); soon(); });
workspace.windowRemoved.connect(soon);
workspace.currentDesktopChanged.connect(soon);
tidy();
"#;
/// Fonctions communes aux gestes sur les bureaux. Une fenêtre présente sur plusieurs ne perd que celui qui part.
const DESK_DO: &str = r#"
const leave = (d, to) => workspace.stackingOrder.forEach(w => { if (!w.onAllDesktops && w.desktops.some(x => x.id === d.id)) { const v = w.desktops.filter(x => x.id !== d.id); w.desktops = v.length ? v : [to]; } });
const names = () => workspace.desktops.forEach((d, i) => { if (/^(Bureau|Desktop) \d+$/.test(d.name) && d.name !== "Bureau " + (i + 1)) d.name = "Bureau " + (i + 1); });
"#;
fn desk_do(js: &str) -> Result<(), String> { kwin_script(&format!("{DESK_DO}{js}"), "lucarne-do", false).then_some(()).ok_or_else(|| "KWin ne répond pas".into()) }
fn plain_id(id: &str) -> Result<&str, String> { if !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || "{}-".contains(c)) { Ok(id) } else { Err("identifiant invalide".into()) } }
fn drop_desk(id: &str) -> Result<(), String> {
    desk_do(&format!(r#"{{
  const v = workspace.desktops.slice(), i = v.findIndex(d => d.id === "{}");
  if (i >= 0 && v.length > 1) {{
    const to = v[i > 0 ? i - 1 : 1];
    leave(v[i], to);
    if (workspace.currentDesktop.id === v[i].id) workspace.currentDesktop = to;
    workspace.removeDesktop(v[i]);
    names();
  }}
}}"#, plain_id(id)?))
}
/// Tout sur le bureau en cours. Les bureaux automatiques en recréeraient un aussitôt : ils se coupent.
fn gather(s: &S) -> Result<(), String> {
    let auto = s.get().cfg.desks_auto;
    if auto { kwin("unloadScript", "lucarne-bureaux"); }
    desk_do("{ const here = workspace.currentDesktop; workspace.desktops.slice().forEach(d => { if (d.id !== here.id) { leave(d, here); workspace.removeDesktop(d); } }); names(); }")?;
    if auto {
        let _ = std::fs::write(data_dir().join("bureaux.json"), "1");
        let c = { let mut d = s.get(); d.cfg.desks_auto = false; d.cfg.clone() };
        save_config(&c);
        s.poke();
    }
    s.toast(if auto { "Un seul bureau, bureaux automatiques coupés" } else { "Toutes les fenêtres sont ici" });
    Ok(())
}
/// Allume ou éteint la gestion. À l'arrêt, on retrouve le nombre de bureaux d'avant ; aucune fenêtre n'est touchée.
pub(super) fn auto_desks(on: bool) {
    let f = data_dir().join("bureaux.json");
    if on {
        if !f.exists() && let Some(n) = super::tray::desk_count() { let _ = std::fs::create_dir_all(data_dir()); let _ = std::fs::write(&f, n.to_string()); }
        kwin_script(&format!("{DESKS}{DESKS_AUTO}"), "lucarne-bureaux", true);
        return;
    }
    let Some(n) = read(&f).and_then(|t| t.trim().parse::<u32>().ok()) else { return };
    kwin("unloadScript", "lucarne-bureaux");
    let n = n.clamp(1, 20);
    kwin_script(&format!("{DESKS} for (let i = workspace.desktops.length - 1; i >= 0 && workspace.desktops.length > {n}; i--) {{ const d = workspace.desktops[i]; if (!used(d) && d.id !== workspace.currentDesktop.id) workspace.removeDesktop(d); }} while (workspace.desktops.length < {n}) workspace.createDesktop(workspace.desktops.length, \"Bureau \" + (workspace.desktops.length + 1));"), "lucarne-do", false);
    let _ = std::fs::remove_file(f);
}

// ---------- fenêtres (KWin) ----------
/// Suit les fenêtres ; la bande surveillée a la hauteur réelle de la barre.
pub(super) fn watch(c: &Config, zen: bool, screens: &[String]) {
    let z = c.zoom();
    let side = |low: bool| {
        let (main, pill) = (c.low_main() == low, c.low_pill() == low);
        // Cachée même sans fenêtre dessous : le bord doit pouvoir l'appeler à tout moment.
        let always = zen || (main && c.mode == "cachee") || (pill && c.split && c.pill_mode == "cachee");
        format!("{{ top: {}, on: {}, always: {always}, band: {:.0}, since: 0, from: 0, done: false }}", !low, main || pill, c.band(low) * z)
    };
    let js = WATCH.replace("BARRES", &serde_json::to_string(screens).unwrap_or("[]".into())).replace("COTES", &format!("[{}, {}]", side(false), side(true))).replace("CENTRE", &format!("{:.0}", 150.0 * z)).replace("ATTENTE", &format!("{:.0}", c.delay.clamp(0.0, 1.0) * 1000.0))
        .replace("REGLE", match c.edge.as_str() { "large" => "large", "jamais" => "jamais", _ => "malin" });
    kwin_script(&js, "lucarne-watch", true);
}
const WATCH: &str = r#"
// Écrans qui portent une barre ; pas encore connus, celui actif au lancement.
const bars = BARRES, first = workspace.activeScreen;
function ours(o) { return !!o && (bars.length ? bars.indexOf(o.name) >= 0 : o === first); }
const seen = {};
// Vrai quand la dernière chose activée est le fond d'écran. Un panneau ou notre recherche n'y changent rien.
let desk = false;
// Une fenêtre recouvre-t-elle la bande de la barre en haut (ou en bas) de l'écran ?
const sides = COTES;
function covers(w, top) {
  if (desk || w.minimized || !ours(w.output)) return false;
  if (!w.onAllDesktops && w.desktops.length && w.desktops.indexOf(workspace.currentDesktop) < 0) return false;
  const g = w.frameGeometry, s = w.output.geometry;
  return top ? g.y < s.y + sides[0].band : g.y + g.height > s.y + s.height - sides[1].band;
}
// Sa place sur son écran, si on la voit : le verre liquide a besoin de savoir ce qu'il a derrière lui.
function area(w) {
  if (w.minimized || !w.output || (!w.onAllDesktops && w.desktops.length && w.desktops.indexOf(workspace.currentDesktop) < 0)) return null;
  const g = w.frameGeometry, s = w.output.geometry;
  return [g.x - s.x, g.y - s.y, g.width, g.height];
}
// Navigateurs et applications à onglets : leur contenu touche le bord, sans barre de titre au-dessus.
function bare(w) { return !!w.noBorder || Math.abs(w.frameGeometry.height - w.clientGeometry.height) < 2; }
// Le curseur est lu par à-coups, et seulement quand une fenêtre cache la barre : aucune surface
// ne prend de clic au bord, et KWin n'y dessine pas son halo.
// Souris immobile et rien à décider : on attend son prochain mouvement, sans réveiller le processeur.
let watching = false, armed = false, at = null;
function wake() { sleepless(true); beat.start(); }
function sleepless(v) { if (armed !== v) return; armed = !v; if (v) workspace.cursorPosChanged.disconnect(wake); else workspace.cursorPosChanged.connect(wake); }
function push() {
  for (const e of sides) if (e.on) pushSide(e);
  const c = workspace.cursorPos, still = at && c.x === at.x && c.y === at.y;
  at = { x: c.x, y: c.y };
  if (still && !sides.some(e => e.since && !e.done)) { beat.stop(); sleepless(false); }
}
// Tant que la souris reste au bord, la barre reste là : Lucarne ne la voit pas, elle n'y a aucune surface.
function leave(e) {
  if (e.held) { e.held = false; callDBus("org.lucarne.Shell", "/", "org.lucarne.Shell", "EdgeLeft", !e.top); }
  e.since = 0; e.done = false;
}
function pushSide(e) {
  const c = workspace.cursorPos;
  const o = workspace.screens.find(o => { const g = o.geometry; return ours(o) && c.x >= g.x && c.x < g.x + g.width && c.y >= g.y - 1 && c.y <= g.y + g.height; });
  if (o !== e.out) { e.out = o; leave(e); }
  const s = o && o.geometry;
  if (!o || (e.top ? c.y > s.y + 1 : c.y < s.y + s.height - 2)) { leave(e); return; }
  let over = null;
  for (const w of workspace.stackingOrder) if (w.normalWindow && !w.skipSwitcher && w.output === o && covers(w, e.top)) over = w;
  if (over ? over.fullScreen : !e.always) return;
  // En bas, pas d'onglets à protéger : un simple temps d'arrêt suffit.
  const careful = e.top && "REGLE" === "malin" && over && bare(over), now = Date.now();
  // Viser un onglet fait glisser la souris le long du bord : on repart alors de zéro.
  if (!e.since || (careful && Math.abs(c.x - e.from) > 24)) { e.since = now; e.from = c.x; }
  if (e.done || (careful && Math.abs(c.x - s.x - s.width / 2) > CENTRE)) return;
  if (now - e.since >= ATTENTE + (careful ? 330 : 0)) { e.done = true; e.held = !careful; callDBus("org.lucarne.Shell", "/", "org.lucarne.Shell", "Edge", !e.top, String(o.name), !careful); }
}
const beat = new QTimer(); beat.interval = 60;
beat.timeout.connect(push);
callDBus("org.lucarne.Shell", "/", "org.lucarne.Shell", "EdgeReady");
function dump() {
  const f = workspace.activeWindow;
  if (f && (f.desktopWindow || (f.normalWindow && !f.skipSwitcher))) desk = f.desktopWindow;
  const a = [];
  for (const w of workspace.stackingOrder)
    if (w.normalWindow && !w.skipSwitcher)
      a.unshift({ id: String(w.internalId), title: String(w.caption), app: String(w.desktopFileName || w.resourceClass), active: w === workspace.activeWindow, pid: Number(w.pid) || 0, top: covers(w, true), low: covers(w, false), urgent: !!w.demandsAttention, desks: w.onAllDesktops ? [] : w.desktops.map(d => String(d.id)), bare: bare(w), out: w.output ? String(w.output.name) : "", area: area(w) });
  const need = "REGLE" !== "jamais" && sides.some(e => e.on && (e.always || a.some(w => e.top ? w.top : w.low)));
  if (need !== watching) { watching = need; sleepless(true); if (need) beat.start(); else { beat.stop(); sides.forEach(leave); } }
  callDBus("org.lucarne.Shell", "/", "org.lucarne.Shell", "Windows", JSON.stringify(a));
}
// Pendant qu'on la déplace, une fenêtre ne donne sa place qu'en touchant ou en quittant une barre.
function check(w) { const k = covers(w, true) + "/" + covers(w, false) + (w.move || w.resize ? "" : "/" + area(w)); if (seen[w.internalId] !== k) { seen[w.internalId] = k; dump(); } }
// Un terminal qui anime son titre en change dix fois par seconde : la barre n'en suit que quatre.
let waiting = false;
const title = new QTimer(); title.singleShot = true; title.interval = 250; title.timeout.connect(() => { waiting = false; dump(); });
function titled() { if (!waiting) { waiting = true; title.start(); } }
function hook(w) {
  // Le titre change pendant qu'on est au bord : c'est un onglet qu'on visait, pas la barre.
  w.captionChanged.connect(() => { if (w === workspace.activeWindow) for (const e of sides) if (e.top && e.since) e.done = true; titled(); }); w.frameGeometryChanged.connect(() => check(w)); if (w.interactiveMoveResizeFinished) w.interactiveMoveResizeFinished.connect(() => check(w)); w.minimizedChanged.connect(dump); w.desktopsChanged.connect(dump); w.outputChanged.connect(dump); if (w.demandsAttentionChanged) w.demandsAttentionChanged.connect(dump); }
workspace.stackingOrder.forEach(hook);
workspace.windowAdded.connect(w => { hook(w); dump(); });
workspace.windowRemoved.connect(dump);
workspace.windowActivated.connect(dump);
workspace.currentDesktopChanged.connect(dump);
dump();
"#;
fn kwin(method: &str, name: &str) -> bool {
    session().is_some_and(|c| c.call_method(Some("org.kde.KWin"), "/Scripting", Some("org.kde.kwin.Scripting"), method, &(name,)).is_ok())
}
fn kwin_script(js: &str, name: &str, keep: bool) -> bool {
    static ONE: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
    let mut n = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(c) = session() else { return false };
    let dir = dirs::runtime_dir().unwrap_or_else(data_dir).join("lucarne");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join(format!("{name}.js"));
    if std::fs::write(&f, js).is_err() { return false }
    kwin("unloadScript", name);
    // KWin numérote un script d'après leur nombre. Dès qu'un ancien est parti, le nouveau peut recevoir le numéro d'un
    // autre, et ne démarre jamais. Des scripts vides, retirés aussitôt, avancent le compte jusqu'à un numéro libre.
    let taken = script_ids(c);
    let load = |f: &Path, name: &str| c.call_method(Some("org.kde.KWin"), "/Scripting", Some("org.kde.kwin.Scripting"), "loadScript", &(f.to_string_lossy().as_ref(), name)).ok().and_then(|m| m.body().deserialize::<i32>().ok()).filter(|i| *i >= 0);
    let (blank, mut pads) = (dir.join("lucarne-vide.js"), vec![]);
    let mut id = load(&f, name);
    while let Some(i) = id && taken.contains(&i) && pads.len() < 40 {
        // Le script vide prend le numéro occupé à la place du nôtre.
        kwin("unloadScript", name);
        *n += 1;
        let pad = format!("lucarne-vide-{n}");
        if std::fs::write(&blank, "").is_err() || load(&blank, &pad).is_none() { break }
        pads.push(pad);
        id = load(&f, name);
    }
    let ok = id.is_some_and(|i| !taken.contains(&i) && c.call_method(Some("org.kde.KWin"), format!("/Scripting/Script{i}").as_str(), Some("org.kde.kwin.Script"), "run", &()).is_ok());
    if !keep || !ok { kwin("unloadScript", name); }
    for p in pads { kwin("unloadScript", &p); }
    ok
}
/// Numéros des scripts déjà chargés dans KWin, les nôtres et ceux des autres.
fn script_ids(c: &Connection) -> Vec<i32> {
    let x = c.call_method(Some("org.kde.KWin"), "/Scripting", Some("org.freedesktop.DBus.Introspectable"), "Introspect", &()).ok().and_then(|m| m.body().deserialize::<String>().ok()).unwrap_or_default();
    x.split("\"Script").skip(1).filter_map(|t| t.split('"').next()?.parse().ok()).collect()
}
fn win_script(id: &str, js: &str) -> Result<(), String> {
    if !id.chars().all(|c| c.is_ascii_hexdigit() || "{}-".contains(c)) { return Err("identifiant de fenêtre invalide".into()) }
    let ok = kwin_script(&format!("for (const w of workspace.stackingOrder) if (String(w.internalId) === '{id}') {{ {js} }}"), "lucarne-do", false);
    ok.then_some(()).ok_or_else(|| "KWin ne répond pas".into())
}

// ---------- raccourcis globaux ----------
const ALT: i32 = 0x0800_0000;
const META: i32 = 0x1000_0000;
const SHIFT: i32 = 0x0200_0000;
const CTRL: i32 = 0x0400_0000;
const SPACE: i32 = 0x20;
const TAB: i32 = 0x0100_0001;
const V: i32 = 0x56;
/// Meta+chiffre appartient à la barre de KDE tant qu'on ne l'a pas remplacée.
pub(super) fn app_fallback(n: i32) -> i32 { META | ALT | digit_row()[n as usize - 1] }
/// Ce que la rangée des chiffres envoie sans Maj. En AZERTY, « Meta+1 » n'arrive jamais : c'est « Meta+& ».
fn digit_row() -> [i32; 9] {
    let kde = ini(&dirs::config_dir().unwrap_or_default().join("kxkbrc"), "Layout", "LayoutList");
    let l = kde.or_else(|| read("/etc/X11/xorg.conf.d/00-keyboard.conf").and_then(|t| Some(t.split("XkbLayout\"").nth(1)?.split('"').nth(1)?.to_owned()))).unwrap_or_default();
    match l.split(',').next().unwrap_or_default() {
        "fr" => [0x26, 0xC9, 0x22, 0x27, 0x28, 0x2D, 0xC8, 0x5F, 0xC7],
        "be" => [0x26, 0xC9, 0x22, 0x27, 0x28, 0xA7, 0xC8, 0x21, 0xC7],
        _ => [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39],
    }
}
const KRUNNER: [&str; 4] = ["org.kde.krunner.desktop", "_launch", "KRunner", "KRunner"];

pub(super) fn accel() -> Option<Proxy<'static>> {
    proxy(session()?, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel")
}
fn hotkeys(s: &S) -> Option<()> {
    let p = accel()?;
    let c = session()?;
    let mut all = vec![
        ("search".to_owned(), "Rechercher".to_owned(), vec![ALT | SPACE, META | SPACE]),
        ("switch".into(), "Changer de fenêtre".into(), vec![META | TAB]),
        ("clip".into(), "Presse-papiers".into(), vec![META | V, META | SHIFT | V]),
    ];
    let row = digit_row();
    all.push(("guide".into(), "Guide des raccourcis".into(), vec![META | SPACE, META | ALT | SPACE]));
    all.extend((1..=9).map(|n| (format!("app{n}"), format!("Application {n}"), vec![META | row[n - 1], META | ALT | row[n - 1]])));
    all.extend(crate::shell::guide::KEYS.iter().map(|k| (format!("do-{}", k.0.to_ascii_lowercase()), k.1.to_owned(), vec![META | CTRL | k.0 as i32, META | CTRL | SHIFT | k.0 as i32])));
    for (name, label, keys) in all {
        let id = ["lucarne", &name, "Lucarne", &label];
        p.call_method("doRegister", &(&id[..],)).ok()?;
        // Déjà attribué (lancement précédent, ou choix de l'utilisateur) : on le garde. KGlobalAccel
        // déclare « indisponible » une touche que l'on possède déjà.
        let own: Vec<i32> = p.call::<_, _, Vec<i32>>("shortcut", &(&id[..],)).unwrap_or_default().into_iter().filter(|k| *k != 0).collect();
        // Premier raccourci libre : on ne vole jamais celui d'une autre application.
        let free: Vec<i32> = if !own.is_empty() { own } else { keys.into_iter().filter(|k| p.call::<_, _, bool>("isGlobalShortcutAvailable", &(*k, "lucarne")).unwrap_or(false)).take(1).collect() };
        // 2 = SetPresent, 4 = NoAutoloading
        let _ = p.call_method("setShortcut", &(&id[..], &free, 2u32 | 4));
        if let Some(n) = name.strip_prefix("app").and_then(|n| n.parse::<usize>().ok()) {
            let k = if free.iter().any(|k| k & ALT == 0) { format!("Meta+{n}") } else if free.is_empty() { String::new() } else { format!("Meta+Alt+{n}") };
            s.get().app_keys.insert(n, k);
        }
        if name == "guide" { s.get().guide_key = match free.first() { Some(k) if k & ALT == 0 => "Meta+Espace", Some(_) => "Meta+Alt+Espace", None => "" }.into() }
        if free.is_empty() { eprintln!("lucarne : aucun raccourci libre pour « {label} »") }
    }
    let path: OwnedObjectPath = p.call("getComponent", &("lucarne",)).ok()?;
    let comp = proxy(c, "org.kde.kglobalaccel", path.as_str(), "org.kde.kglobalaccel.Component")?;
    for m in comp.receive_signal("globalShortcutPressed").ok()? {
        if let Ok((_, action, _)) = m.body().deserialize::<(String, String, i64)>() && let Some(cmd) = Cmd::parse(&action) {
            s.update(|d| { d.cmds.push(cmd); true });
        }
    }
    Some(())
}
/// Donne Alt+Espace à Lucarne (ou le rend à KRunner). Seulement sur demande explicite.
pub fn alt_space(take: bool) -> Result<(), String> {
    let p = accel().ok_or("KGlobalAccel indisponible : associe Alt+Espace à « lucarne search » dans ton bureau")?;
    let e = |e: zbus::Error| e.to_string();
    let mine = ["lucarne", "search", "Lucarne", "Rechercher"];
    let old: Vec<i32> = p.call("shortcut", &(&KRUNNER[..],)).map_err(e)?;
    let rest: Vec<i32> = old.into_iter().filter(|k| *k != ALT | SPACE && *k != 0).collect();
    if take {
        p.call_method("setForeignShortcut", &(&KRUNNER[..], &rest)).map_err(e)?;
        p.call_method("doRegister", &(&mine[..],)).map_err(e)?;
        p.call_method("setForeignShortcut", &(&mine[..], &[ALT | SPACE][..])).map_err(e)?;
    } else {
        p.call_method("setForeignShortcut", &(&mine[..], &[META | SPACE][..])).map_err(e)?;
        p.call_method("setForeignShortcut", &(&KRUNNER[..], &[&[ALT | SPACE][..], &rest].concat())).map_err(e)?;
    }
    Ok(())
}
pub fn search_key() -> String {
    let k = accel().and_then(|p| p.call::<_, _, Vec<i32>>("shortcut", &(&["lucarne", "search", "Lucarne", "Rechercher"][..],)).ok()).unwrap_or_default();
    match k.first() {
        Some(k) if *k == ALT | SPACE => "Alt+Espace".into(),
        Some(k) if *k == META | SPACE => "Meta+Espace".into(),
        _ => String::new(),
    }
}

// ---------- état : réseau, bluetooth, batterie, luminosité ----------
fn read(p: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_owned())
}
fn sysfs(class: &str) -> Vec<PathBuf> {
    std::fs::read_dir(format!("/sys/class/{class}")).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}
fn backlight() -> Option<(PathBuf, f32)> {
    let p = sysfs("backlight").into_iter().next()?;
    let max: f32 = read(p.join("max_brightness"))?.parse().ok()?;
    (max > 0.0).then_some((p, max))
}
fn nm() -> Option<Proxy<'static>> {
    proxy(system()?, "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager")
}
fn bluez() -> Objects {
    system().and_then(|c| proxy(c, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager")).and_then(|p| p.call("GetManagedObjects", &()).ok()).unwrap_or_default()
}
fn status_loop(s: &S) {
    let has_wifi = sysfs("net").iter().any(|p| p.join("wireless").exists() || p.join("phy80211").exists());
    // Le réseau et le Bluetooth passent par D-Bus : lus souvent seulement si le panneau rapide est ouvert.
    let (mut wifi, mut name, mut bt, mut dev, mut at) = (None, String::new(), None, None, None::<Instant>);
    loop {
        let open = s.get().want_net;
        if open || at.is_none_or(|t| t.elapsed() > Duration::from_secs(14)) {
        at = Some(Instant::now());
        (wifi, name) = (None, String::new());
        if let Some(p) = nm() {
            if has_wifi { wifi = p.get_property::<bool>("WirelessEnabled").ok() }
            if let Ok(a) = p.get_property::<OwnedObjectPath>("PrimaryConnection") && a.as_str() != "/" {
                name = system().and_then(|c| proxy(c, "org.freedesktop.NetworkManager", a.as_str(), "org.freedesktop.NetworkManager.Connection.Active")).and_then(|p| p.get_property("Id").ok()).unwrap_or_default();
            }
        }
        let o = bluez();
        bt = o.values().find_map(|i| i.get("org.bluez.Adapter1")).map(|p| p.get("Powered").is_some_and(|v| b_of(v)));
        dev = o.values().filter(|i| i.get("org.bluez.Device1").and_then(|p| p.get("Connected")).is_some_and(|v| b_of(v))).max_by_key(|i| {
            i["org.bluez.Device1"].get("Icon").and_then(|v| s_of(v)).is_some_and(|i| i.starts_with("audio"))
        }).map(|i| {
            let n = i["org.bluez.Device1"].get("Alias").and_then(|v| s_of(v)).unwrap_or_default();
            (n, i.get("org.bluez.Battery1").and_then(|p| p.get("Percentage")).and_then(|v| n_of(v)).map(|x| x as u8))
        });
        }
        let bat = sysfs("power_supply").into_iter().find(|p| read(p.join("type")).as_deref() == Some("Battery") && read(p.join("scope")).as_deref() != Some("Device"))
            .and_then(|p| Some((read(p.join("capacity"))?.parse::<f32>().ok()? / 100.0, read(p.join("status")).is_some_and(|s| s != "Discharging"))));
        let night = super::cycle::night();
        let br = backlight().and_then(|(p, m)| Some(read(p.join("brightness"))?.parse::<f32>().ok()? / m));
        s.update(|d| {
            let mut n = d.status.clone();
            (n.wifi, n.net_name, n.bt, n.bt_dev, n.battery, n.brightness, n.night) = (wifi, name.clone(), bt, dev.clone(), bat, br, night);
            let c = n != d.status;
            d.status = n;
            c
        });
        let slow = bat.is_none() && br.is_none();
        s.pause(Duration::from_secs(if open { 2 } else if slow { 15 } else { 4 }), |d| d.want_net != open);
    }
}

/// Comme `output()`, mais une commande qui ne répond plus est arrêtée : un son en panne ne bloque pas les boutons suivants.
fn bounded(c: &mut Command, max: Duration) -> std::io::Result<std::process::Output> {
    let ch = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
    let pid = ch.id() as i32;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    // Le veilleur s'en va dès que la réponse arrive.
    let w = std::thread::Builder::new().stack_size(1 << 16).spawn(move || {
        let late = rx.recv_timeout(max) == Err(std::sync::mpsc::RecvTimeoutError::Timeout);
        if late { unsafe { libc::kill(pid, libc::SIGKILL); } }
        late
    })?;
    let o = ch.wait_with_output();
    drop(tx);
    if w.join().unwrap_or(false) { return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "pas de réponse")) }
    o
}
/// Changer tout le thème de Plasma peut être long ; le reste répond en un instant.
fn patience(cmd: &str) -> Duration { Duration::from_secs(if cmd.starts_with("plasma-") { 90 } else { 8 }) }
pub(super) fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = bounded(Command::new(cmd).args(args), patience(cmd)).ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}
fn read_audio(s: &S) {
    let f = |t: &str| -> Option<(f32, bool)> {
        let o = out("wpctl", &["get-volume", t])?;
        Some((o.split_whitespace().nth(1)?.parse().ok().filter(|v: &f32| v.is_finite())?, o.contains("MUTED")))
    };
    let (Some((v, m)), mic) = (f("@DEFAULT_AUDIO_SINK@"), f("@DEFAULT_AUDIO_SOURCE@")) else { return };
    s.update(|d| {
        let n = (v, m, mic.is_some_and(|x| x.1));
        let c = n != (d.status.vol, d.status.muted, d.status.mic_muted);
        (d.status.vol, d.status.muted, d.status.mic_muted) = n;
        c
    });
}
/// Sorties et applications qui jouent du son, d'après PulseAudio/PipeWire.
fn read_streams(s: &S) {
    let list = |k: &str| out("pactl", &["-f", "json", "list", k]).and_then(|o| serde_json::from_str::<Vec<serde_json::Value>>(&o).ok()).unwrap_or_default();
    let def = out("pactl", &["get-default-sink"]).unwrap_or_default().trim().to_owned();
    let sinks = list("sinks").iter().filter_map(|x| { let n = x["name"].as_str()?; Some((n.to_owned(), x["description"].as_str().unwrap_or(n).to_owned(), n == def)) }).collect::<Vec<_>>();
    let inputs = list("sink-inputs");
    // Les applications PipeWire natives ne disent leur processus que dans la fiche du client.
    let clients = if inputs.iter().any(|x| x["properties"]["application.process.id"].is_null()) { list("clients") } else { vec![] };
    let v: Vec<Stream> = inputs.iter().filter_map(|x| parse_stream(x, &clients)).collect();
    s.update(|d| { let c = d.streams != v || d.outputs != sinks; d.streams = v; d.outputs = sinks; c });
}
fn parse_stream(x: &serde_json::Value, clients: &[serde_json::Value]) -> Option<Stream> {
    let num = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
    let owner = || { let id = num(&x["client"])?; let c = &clients.iter().find(|c| num(&c["index"]) == Some(id))?["properties"]; num(&c["application.process.id"]).or_else(|| num(&c["pipewire.sec.pid"])) };
    let p = &x["properties"];
    // Les filtres internes (égaliseur, son surround) ne sont pas des applications.
    if p["node.virtual"] == "true" || p["node.link-group"].is_string() || p["application.id"] == "org.pulseaudio.pavucontrol" { return None }
    let t = |k: &str| p[k].as_str().unwrap_or("").to_owned();
    let bin = t("application.process.binary");
    let name = [t("application.name"), bin.clone(), t("node.name"), t("media.name")].into_iter().find(|n| !n.is_empty())?;
    let vol = x["volume"].as_object().and_then(|o| o.values().filter_map(|c| c["value"].as_f64()).reduce(f64::max)).unwrap_or(0.0) / 65536.0;
    Some(Stream { id: x["index"].as_u64()?.to_string(), name, exe: String::new(), pids: probe::ancestors(num(&p["application.process.id"]).or_else(owner).unwrap_or(0) as u32), vol: vol as f32, muted: x["mute"] == true, live: x["corked"] == false })
}
/// Applications qui enregistrent un vrai micro. Écouter la sortie du PC (visualiseurs) ou mesurer un niveau
/// (curseur de volume du bureau) ne compte pas.
fn recorders(outputs: &[serde_json::Value], sources: &[serde_json::Value]) -> Vec<String> {
    let mut v: Vec<String> = outputs.iter().filter_map(|x| {
        let p = &x["properties"];
        let t = |k: &str| p[k].as_str().unwrap_or("");
        let src = sources.iter().find(|s| s["index"] == x["source"])?;
        if x["corked"] == true || src["name"].as_str().is_some_and(|n| n.ends_with(".monitor")) || src["properties"]["device.class"] == "monitor" || t("stream.monitor") == "true" { return None }
        if t("node.virtual") == "true" || p["node.link-group"].is_string() || t("media.name").to_lowercase().contains("peak") || x["resample_method"] == "peaks" || t("application.id") == "org.pulseaudio.pavucontrol" { return None }
        ["application.name", "application.process.binary", "node.name"].iter().map(|k| t(k)).find(|n| !n.is_empty()).map(String::from)
    }).collect();
    v.sort();
    v.dedup();
    v
}
fn read_recorders(s: &S) {
    let list = |k: &str| out("pactl", &["-f", "json", "list", k]).and_then(|o| serde_json::from_str::<Vec<serde_json::Value>>(&o).ok()).unwrap_or_default();
    let o = list("source-outputs");
    let v = if o.is_empty() { vec![] } else { recorders(&o, &list("sources")) };
    s.update(|d| { let c = d.status.mic_by != v; d.status.mic_by = v; c });
}
/// Processus de l'utilisateur qui tiennent un fichier dont le chemin commence par `prefix`.
fn holders(prefix: &str) -> Vec<String> {
    let mut v = vec![];
    for p in std::fs::read_dir("/proc").into_iter().flatten().flatten().map(|e| e.path()) {
        if !p.file_name().is_some_and(|n| n.as_encoded_bytes()[0].is_ascii_digit()) { continue }
        let held = std::fs::read_dir(p.join("fd")).into_iter().flatten().flatten().any(|f| std::fs::read_link(f.path()).is_ok_and(|l| l.to_string_lossy().starts_with(prefix)));
        // WirePlumber garde un œil sur la caméra sans la filmer.
        if held && let Some(n) = read(p.join("comm")) && n != "wireplumber" { v.push(n) }
    }
    v.sort();
    v.dedup();
    v
}
/// Caméra : le noyau signale chaque ouverture et fermeture. Rien ne tourne entre deux.
fn camera_loop(s: &S) {
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    if fd < 0 { return }
    let watch = |p: &str, mask: u32| if let Ok(c) = std::ffi::CString::new(p) { unsafe { libc::inotify_add_watch(fd, c.as_ptr(), mask); } };
    watch("/dev", libc::IN_CREATE); // une webcam qu'on branche
    let cams = || for f in std::fs::read_dir("/dev").into_iter().flatten().flatten() { if f.file_name().to_string_lossy().starts_with("video") { watch(&f.path().to_string_lossy(), libc::IN_OPEN | libc::IN_CLOSE_WRITE | libc::IN_CLOSE_NOWRITE) } };
    let mut buf = [0u8; 4096];
    loop {
        cams();
        let v = holders("/dev/video");
        s.update(|d| { let c = d.status.cam_by != v; d.status.cam_by = v; c });
        // Un coup d'œil d'une application aux caméras présentes dure moins que ce délai : il ne clignote pas.
        if unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } <= 0 { return }
        std::thread::sleep(Duration::from_millis(500));
        let mut more = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        while unsafe { libc::poll(&mut more, 1, 0) } > 0 && unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
    }
}
/// Ce thread passe après tout le reste, processeur et disque : personne n'attend ce qu'il fait.
pub fn calm() {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10); // sous Linux, 0 désigne le thread et non le programme
        libc::syscall(libc::SYS_ioprio_set, 1, 0, 2 << 13 | 7);
    }
}
/// KDE : vitesse des animations réglée sur « instantanée ».
pub fn still() -> bool {
    dirs::config_dir().and_then(|d| ini(&d.join("kdeglobals"), "KDE", "AnimationDurationFactor")).and_then(|v| v.parse::<f32>().ok()).is_some_and(|v| v <= 0.0)
}
fn audio_loop(s: &S) {
    use std::{io::BufRead, os::unix::process::CommandExt};
    read_audio(s);
    read_streams(s);
    read_recorders(s);
    // Piloté par événements : aucun sondage tant que rien ne change.
    let mut c = Command::new("pactl");
    c.arg("subscribe").env("LC_ALL", "C").stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    unsafe { c.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }) };
    if let Ok(mut ch) = c.spawn() {
        // Les événements arrivent en rafale (un curseur en produit des dizaines) : on les regroupe.
        let (tx, rx) = std::sync::mpsc::channel();
        let o = ch.stdout.take().unwrap();
        spawn("pactl", move || for l in std::io::BufReader::new(o).lines().map_while(Result::ok) { if tx.send(l).is_err() { break } });
        while let Ok(l) = rx.recv() {
            let (mut dev, mut app, mut rec) = (false, false, false);
            let mut note = |l: &str| { rec |= l.contains("source-output") || l.contains("server"); dev |= l.contains("sink #") || l.contains("source #") || l.contains("server"); app |= l.contains("sink-input") || l.contains("server") || (l.contains("sink #") && !l.contains("'change'")) };
            note(&l);
            std::thread::sleep(Duration::from_millis(60));
            while let Ok(l) = rx.try_recv() { note(&l) }
            if dev { read_audio(s) }
            if app { read_streams(s) }
            if rec { read_recorders(s) }
        }
        let _ = ch.wait();
        // Le serveur de son redémarre sans doute : on revient s'abonner.
        return std::thread::sleep(Duration::from_secs(3));
    }
    // Sans `pactl`, il ne reste que le volume à relire de temps en temps ; sans `wpctl` non plus, rien.
    if !have("wpctl") { loop { std::thread::park() } }
    loop {
        std::thread::sleep(Duration::from_secs(5));
        read_audio(s);
        read_streams(s);
        read_recorders(s);
    }
}

// ---------- MPRIS ----------
fn players(c: &Connection) -> Vec<String> {
    zbus::blocking::fdo::DBusProxy::new(c).and_then(|p| Ok(p.list_names()?)).map(|v| v.into_iter().map(|n| n.to_string()).filter(|n| n.starts_with("org.mpris.MediaPlayer2.") && !n.contains("playerctld")).collect()).unwrap_or_default()
}
fn media_loop(s: &S) {
    let Some(c) = session() else { return };
    // Les lecteurs annoncent leurs changements. Une relecture lente rattrape ceux qui se taisent.
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    for (who, rule) in [(false, "type='signal',path='/org/mpris/MediaPlayer2'"), (true, "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'")] {
        let tx = tx.clone();
        spawn("signaux", move || {
            let Some(it) = session().and_then(|c| zbus::blocking::MessageIterator::for_match_rule(rule, c, Some(64)).ok()) else { return };
            for m in it { if m.is_ok() && tx.send(who).is_err() { return } }
        });
    }
    let mut names = vec![];
    let mut relist = true;
    loop {
        if relist { names = players(c) }
        let mut best: Option<(Media, f64)> = None;
        for name in &names {
            let Some(p) = proxy(c, name, "/org/mpris/MediaPlayer2", "org.freedesktop.DBus.Properties") else { continue };
            let Ok(a) = p.call::<_, _, Props>("GetAll", &("org.mpris.MediaPlayer2.Player",)) else { continue };
            let meta: HashMap<String, OwnedValue> = a.get("Metadata").and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).unwrap_or_default();
            let g = |k: &str| meta.get(k).and_then(|v| s_of(v)).unwrap_or_default();
            let m = Media {
                player: name.clone(), title: g("xesam:title"), artist: g("xesam:artist"), art: g("mpris:artUrl"),
                playing: a.get("PlaybackStatus").and_then(|v| s_of(v)).as_deref() == Some("Playing"),
                len: meta.get("mpris:length").and_then(|v| n_of(v)).unwrap_or(0.0) / 1e6,
            };
            let pos = p.call::<_, _, OwnedValue>("Get", &("org.mpris.MediaPlayer2.Player", "Position")).ok().and_then(|v| n_of(&v)).unwrap_or(0.0) / 1e6;
            if !m.title.is_empty() && best.as_ref().is_none_or(|b| m.playing && !b.0.playing) { best = Some((m, pos)) }
        }
        let on = best.as_ref().is_some_and(|b| b.0.playing);
        s.update(|d| {
            let (m, pos) = best.map_or((None, 0.0), |(m, p)| (Some(m), p));
            // Un saut dans le morceau compte aussi comme un changement.
            let seen = d.media_pos.0 + d.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
            d.media_pos = (pos, m.as_ref().filter(|m| m.playing).map(|_| Instant::now()));
            let ch = m != d.media || (seen - pos).abs() > 1.0;
            d.media = m;
            ch
        });
        s.poke();
        relist = match rx.recv_timeout(Duration::from_secs(if on { 5 } else if names.is_empty() { 60 } else { 10 })) {
            Ok(mut r) => {
                std::thread::sleep(Duration::from_millis(80));
                while let Ok(x) = rx.try_recv() { r |= x }
                r
            }
            // Les fils d'écoute sont morts : on retombe sur une lecture régulière.
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => { std::thread::sleep(Duration::from_secs(2)); true }
            Err(_) => true,
        };
    }
}

// ---------- notifications (lecture seule, sur ce PC) ----------
fn notif_loop(s: &S) -> zbus::Result<()> {
    let c = Connection::session()?;
    let rule = "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";
    c.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus.Monitoring"), "BecomeMonitor", &(&[rule][..], 0u32))?;
    for m in MessageIterator::from(c) {
        let Ok(m) = m else { continue };
        if m.header().member().is_none_or(|x| x.as_str() != "Notify") { continue }
        type N = (String, u32, String, String, String, Vec<String>, HashMap<String, OwnedValue>, i32);
        let Ok((app, _, _, title, body, ..)) = m.body().deserialize::<N>() else { continue };
        let body = strip_tags(&body);
        s.update(|d| {
            if !d.cfg.notifications || title.is_empty() { return false }
            let quiet = d.quiet;
            let code = find_code(&format!("{title} {body}"));
            let coded = code.is_some();
            d.notifs.insert(0, Notif { app, title, body, at: chrono::Local::now(), code });
            d.notifs.truncate(30);
            // En silence, elle attend dans la liste ; un code demandé reste utile tout de suite.
            if !quiet || coded { d.notif_seq += 1 }
            true
        });
    }
    Ok(())
}
pub(super) fn strip_tags(s: &str) -> String {
    let mut o = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c { '<' => tag = true, '>' if tag => tag = false, _ if !tag => o.push(c), _ => {} }
    }
    o.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&").trim().to_owned()
}

// ---------- actions ----------
pub(super) fn sh(cmd: &str, args: &[&str]) -> Result<(), String> {
    let o = bounded(Command::new(cmd).args(args), patience(cmd)).map_err(|e| format!("{cmd} : {e}"))?;
    if o.status.success() { Ok(()) } else { Err(format!("{cmd} : {}", String::from_utf8_lossy(&o.stderr).trim())) }
}
pub fn act(s: &S, a: Action) -> Result<(), String> {
    let z = |e: zbus::Error| e.to_string();
    match a {
        Action::Volume(v) => sh("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", v.clamp(0.0, 1.0))]),
        Action::Mute => sh("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
        Action::MicMute => sh("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]),
        Action::Media(m) => {
            let p = s.get().media.as_ref().map(|m| m.player.clone()).ok_or("Aucun lecteur")?;
            session().ok_or("D-Bus")?.call_method(Some(p.as_str()), "/org/mpris/MediaPlayer2", Some("org.mpris.MediaPlayer2.Player"), m, &()).map(|_| ()).map_err(z)
        }
        Action::Seek(x) => {
            let who = s.get().media.as_ref().map(|m| m.player.clone()).ok_or("Aucun lecteur")?;
            let p = proxy(session().ok_or("D-Bus")?, &who, "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player").ok_or("Lecteur")?;
            // Déplacement relatif : compris même des lecteurs qui n'identifient pas leurs pistes.
            let now = proxy(session().ok_or("D-Bus")?, &who, "/org/mpris/MediaPlayer2", "org.freedesktop.DBus.Properties").and_then(|p| p.call::<_, _, OwnedValue>("Get", &("org.mpris.MediaPlayer2.Player", "Position")).ok()).and_then(|v| n_of(&v)).ok_or("Position inconnue")?;
            p.call_method("Seek", &((x * 1e6 - now) as i64,)).map_err(z)?;
            s.update(|d| { d.media_pos = (x, d.media.as_ref().filter(|m| m.playing).map(|_| Instant::now())); true });
            Ok(())
        }
        Action::Awake(on) => {
            // Levées d'elles-mêmes si Lucarne s'arrête : elles tiennent à sa connexion.
            static HELD: std::sync::Mutex<Vec<(&str, &str, u32)>> = std::sync::Mutex::new(vec![]);
            let c = session().ok_or("D-Bus")?;
            let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
            let to = |n: &'static str| n.trim_end_matches(".Inhibit");
            for (n, p, id) in held.drain(..) { let _ = c.call_method(Some(to(n)), p, Some(n), "UnInhibit", &(id,)); }
            if on { for (n, p) in [("org.freedesktop.ScreenSaver", "/ScreenSaver"), ("org.freedesktop.PowerManagement.Inhibit", "/org/freedesktop/PowerManagement/Inhibit")] {
                if let Ok(id) = c.call_method(Some(to(n)), p, Some(n), "Inhibit", &("Lucarne", "Rester éveillé")).and_then(|m| m.body().deserialize::<u32>()) { held.push((n, p, id)) }
            } }
            let ok = !on || !held.is_empty();
            s.update(|d| { d.awake = on && ok; true });
            if ok { Ok(()) } else { Err("Le système refuse de rester éveillé".into()) }
        }
        Action::Quiet(on) => {
            static HELD: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
            let c = session().ok_or("D-Bus")?;
            let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
            let n = "org.freedesktop.Notifications";
            if let Some(id) = held.take() { let _ = c.call_method(Some(n), "/org/freedesktop/Notifications", Some(n), "UnInhibit", &(id,)); }
            if on { *held = c.call_method(Some(n), "/org/freedesktop/Notifications", Some(n), "Inhibit", &("lucarne", "Silence", HashMap::<String, OwnedValue>::new())).ok().and_then(|m| m.body().deserialize::<u32>().ok()); }
            s.update(|d| { d.quiet = on; true });
            Ok(())
        }
        Action::Pick => {
            let s = s.clone();
            // À part : KWin ne répond qu'une fois la couleur choisie.
            spawn("pipette", move || {
                let n = "org.kde.kwin.ColorPicker";
                let Some(c) = session() else { return };
                if let Ok(m) = c.call_method(Some("org.kde.KWin"), "/ColorPicker", Some(n), "pick", &()) && let Ok((v,)) = m.body().deserialize::<(u32,)>() {
                    let h = format!("#{:06X}", v & 0xff_ffff);
                    s.act(Action::Copy(h.clone()));
                    s.toast(format!("{h} copié"));
                }
            });
            Ok(())
        }
        Action::Wifi(on) => nm().ok_or("NetworkManager absent")?.set_property("WirelessEnabled", on).map_err(|e| e.to_string()),
        Action::Bluetooth(on) => {
            let o = bluez();
            let (path, _) = o.iter().find(|(_, i)| i.contains_key("org.bluez.Adapter1")).ok_or("Aucun adaptateur Bluetooth")?;
            proxy(system().ok_or("D-Bus")?, "org.bluez", path.as_str(), "org.bluez.Adapter1").ok_or("BlueZ")?.set_property("Powered", on).map_err(|e| e.to_string())
        }
        Action::Brightness(v) => {
            let (p, m) = backlight().ok_or("Pas d'écran réglable")?;
            let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            proxy(system().ok_or("D-Bus")?, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session").ok_or("logind")?
                .call_method("SetBrightness", &("backlight", n, (v.clamp(0.02, 1.0) * m) as u32)).map(|_| ()).map_err(z)
        }
        Action::Focus(id) => win_script(&id, "w.minimized = false; workspace.activeWindow = w;"),
        Action::CloseWin(id) => win_script(&id, "w.closeWindow();"),
        Action::Minimize(id) => win_script(&id, "w.minimized = true;"),
        Action::StreamVolume(v, x) => v.iter().try_for_each(|i| sh("pactl", &["set-sink-input-volume", i, &format!("{:.0}%", x.clamp(0.0, 1.0) * 100.0)])),
        Action::StreamMute(v, on) => v.iter().try_for_each(|i| sh("pactl", &["set-sink-input-mute", i, if on { "1" } else { "0" }])),
        Action::Output(n) => sh("pactl", &["set-default-sink", &n]),
        Action::Tray(id, how) => {
            let r = super::tray::tray_do(&id, how);
            // Certaines applications n'offrent qu'un menu, sans l'annoncer.
            if r.is_err() && how == "Activate" { s.update(|d| { d.ask_menu = Some(id); true }); return Ok(()) }
            r
        }
        Action::TrayScroll(id, d) => super::tray::tray_scroll(&id, d),
        Action::TrayMenu(id, path) => super::tray::tray_menu(s, &id, &path),
        Action::TrayPick(id, path, n) => super::tray::tray_pick(&id, &path, n),
        Action::DeskNew => super::tray::add_desktop(),
        Action::DeskDrop(id) => drop_desk(&id),
        Action::DeskGather => gather(s),
        Action::DeskMove(w, d) => { let d = plain_id(&d)?; win_script(&w, &format!("const d = workspace.desktops.find(x => x.id === \"{d}\"); if (d) w.desktops = [d];")) }
        Action::Desktop(id) => super::tray::set_desktop(&id),
        Action::Fresh => kwin_script(&format!("{DESKS} let d = workspace.desktops.slice().reverse().find(d => !used(d)); if (!d) {{ workspace.createDesktop(workspace.desktops.length, \"Bureau \" + (workspace.desktops.length + 1)); d = workspace.desktops[workspace.desktops.length - 1]; }} workspace.currentDesktop = d;"), "lucarne-do", false).then_some(()).ok_or_else(|| "KWin ne répond pas".into()),
        Action::Shots(ids) => {
            let s = s.clone();
            // À part : une capture ne doit retarder ni un clic ni le volume.
            spawn("miniatures", move || {
                for id in ids { if let Ok(i) = super::tray::shot(&id) { s.update(|d| {
                    let old = d.shots.get(&id);
                    // Fenêtre immobile : rien à renvoyer à la carte graphique.
                    if old.is_some_and(|x| *x.1 == i) { return false }
                    let n = old.map_or(0, |x| x.0) + 1;
                    d.shots.insert(id, (n, std::sync::Arc::new(i)));
                    true
                }) } }
                s.get().shooting = false;
            });
            Ok(())
        }
        Action::Kwin(n) => {
            // Laisse à la recherche le temps de rendre le clavier à la fenêtre visée.
            std::thread::sleep(Duration::from_millis(160));
            session().ok_or("D-Bus")?.call_method(Some("org.kde.kglobalaccel"), "/component/kwin", Some("org.kde.kglobalaccel.Component"), "invokeShortcut", &(n,)).map(|_| ()).map_err(z)
        }
        Action::Power(n) => session().ok_or("D-Bus")?.call_method(Some("org.kde.LogoutPrompt"), "/LogoutPrompt", Some("org.kde.LogoutPrompt"), n, &()).map(|_| ()).map_err(z),
        Action::Lock => sh("loginctl", &["lock-session"]),
        Action::Suspend => sh("systemctl", &["suspend"]),
        Action::Screenshot => {
            let mut c = if have("spectacle") { let mut c = Command::new("spectacle"); c.args(["-r", "-b", "-c"]); c }
                else { let mut c = Command::new("sh"); c.args(["-c", "grim -g \"$(slurp)\" - | wl-copy"]); c };
            c.env_remove("LUCARNE");
            detach(c)
        }
        // Coupées dans KDE : un raccourci n'y ferait rien, on les allume.
        Action::NightLight if super::cycle::night().is_some_and(|n| !n.on) => super::cycle::set_warm(Pick::Auto),
        Action::NightLight => session().ok_or("D-Bus")?.call_method(Some("org.kde.kglobalaccel"), "/component/kwin", Some("org.kde.kglobalaccel.Component"), "invokeShortcut", &("Toggle Night Color",)).map(|_| ()).map_err(z),
        Action::SystemSettings(p) => {
            let (cmd, arg) = if have("systemsettings") { ("systemsettings", match p { "wifi" => "kcm_networkmanagement", "bluetooth" => "kcm_bluetooth", "sound" => "kcm_pulseaudio", "night" => "kcm_nightlight", _ => "" }) } else { ("gnome-control-center", p) };
            let mut c = Command::new(cmd);
            if !arg.is_empty() { c.arg(arg); }
            detach(c)
        }
        _ => Ok(()),
    }
}
/// Fichiers dont dépend l'allure de la barre : thème et fond de KDE ou de GNOME, réglages de Lucarne.
/// Prévient dès qu'ils changent, au lieu de les relire toutes les trois secondes.
pub struct Watch { fd: i32, recent: bool }
impl Watch {
    pub fn new() -> Watch { Watch::on(&dirs::config_dir().unwrap_or_default()) }
    fn on(d: &Path) -> Watch {
        use std::os::unix::ffi::OsStrExt;
        let _ = std::fs::create_dir_all(d.join("lucarne"));
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        for p in [d.to_owned(), d.join("lucarne"), d.join("kdedefaults"), d.join("dconf")] {
            if let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) { unsafe { libc::inotify_add_watch(fd, c.as_ptr(), libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO); } }
        }
        Watch { fd, recent: true }
    }
    /// Vrai si l'un de ces fichiers a changé avant `max`.
    fn changed(&self, max: Duration) -> bool {
        let end = Instant::now() + max;
        loop {
            let mut p = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
            let left = end.saturating_duration_since(Instant::now());
            if unsafe { libc::poll(&mut p, 1, left.as_millis() as i32) } > 0 && self.read() { return true }
            if left.is_zero() { return false }
        }
    }
    /// Vide la file ; vrai si un fichier qui compte y figure.
    fn read(&self) -> bool {
        const HEAD: usize = std::mem::size_of::<libc::inotify_event>();
        let (mut buf, mut hit) = ([0u8; 4096], false);
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 { return hit }
            let (mut i, n) = (0, n as usize);
            while i + HEAD <= n {
                let len = u32::from_ne_bytes(buf[i + 12..i + 16].try_into().unwrap()) as usize;
                let name = buf[i + HEAD..(i + HEAD + len).min(n)].split(|b| *b == 0).next().unwrap_or_default();
                hit |= [&b"kdeglobals"[..], b"plasma-org.kde.plasma.desktop-appletsrc", b"config.json", b"user"].contains(&name);
                i += HEAD + len;
            }
        }
    }
    /// Dort jusqu'au prochain changement. Le bureau annonce parfois son thème un peu après l'avoir écrit : on
    /// repasse une fois. Le reste du temps, un coup d'œil toutes les trente secondes suffit.
    pub fn wait(&mut self) {
        if self.fd < 0 { return std::thread::sleep(Duration::from_secs(3)) }
        let was = std::mem::replace(&mut self.recent, false);
        if self.changed(Duration::from_secs(if was { 3 } else { 30 })) {
            // Une rafale d'écritures ne compte que pour une.
            std::thread::sleep(Duration::from_millis(300));
            self.read();
            self.recent = true;
        }
    }
}
impl Drop for Watch { fn drop(&mut self) { if self.fd >= 0 { unsafe { libc::close(self.fd); } } } }

/// Suit les dossiers de l'index : le noyau dit où un nom apparaît ou disparaît, rien ne tourne entre-temps.
pub struct Follow { fd: i32, at: std::sync::Mutex<Eyes> }
#[derive(Default)]
struct Eyes { on: HashMap<i32, PathBuf>, seen: HashSet<PathBuf> }
impl Follow {
    pub fn new() -> Option<Follow> { let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) }; (fd >= 0).then(|| Follow { fd, at: Default::default() }) }
    /// Suit ces dossiers, les plus hauts d'abord. Le noyau en accorde un nombre limité à toutes les applications : on n'en
    /// prend qu'une part, et la date des autres est revue à l'ouverture de la recherche.
    pub fn cover(&self, _: &[PathBuf], dirs: impl Iterator<Item = PathBuf>) {
        use std::os::unix::ffi::OsStrExt;
        let max = std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches").ok().and_then(|t| t.trim().parse::<usize>().ok()).unwrap_or(8192) / 4;
        for d in dirs.take(max.min(16384)) {
            let mut g = self.at.lock().unwrap();
            if g.seen.contains(&d) { continue }
            let Ok(c) = std::ffi::CString::new(d.as_os_str().as_bytes()) else { continue };
            let w = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVE | libc::IN_ONLYDIR | libc::IN_EXCL_UNLINK) };
            if w < 0 { if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOSPC) { return } continue }
            // Un dossier déplacé garde son numéro : son ancien chemin ne vaut plus rien.
            if let Some(o) = g.on.insert(w, d.clone()) { g.seen.remove(&o); }
            g.seen.insert(d);
        }
    }
    /// Dort jusqu'au prochain changement, et rend les dossiers touchés. None : trop de changements d'un coup, il faut tout revoir.
    pub fn wait(&self) -> Option<HashSet<PathBuf>> {
        loop {
            let mut p = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
            unsafe { libc::poll(&mut p, 1, -1) };
            // Une archive qui se déplie ne compte que pour une fois.
            std::thread::sleep(Duration::from_millis(700));
            let v = self.drain();
            if v.as_ref().is_none_or(|v| !v.is_empty()) { return v }
        }
    }
    fn drain(&self) -> Option<HashSet<PathBuf>> {
        const HEAD: usize = std::mem::size_of::<libc::inotify_event>();
        let (mut buf, mut out, mut lost) = ([0u8; 16384], HashSet::new(), false);
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 { return (!lost).then_some(out) }
            let (mut i, n) = (0, n as usize);
            while i + HEAD <= n {
                let int = |k: usize| u32::from_ne_bytes(buf[i + k..i + k + 4].try_into().unwrap());
                let (w, mask, len) = (int(0) as i32, int(4), int(12) as usize);
                let name = String::from_utf8_lossy(buf[i + HEAD..(i + HEAD + len).min(n)].split(|b| *b == 0).next().unwrap_or_default()).into_owned();
                i += HEAD + len;
                let mut g = self.at.lock().unwrap();
                if mask & libc::IN_Q_OVERFLOW != 0 { lost = true; continue }
                if mask & libc::IN_IGNORED != 0 { if let Some(d) = g.on.remove(&w) { g.seen.remove(&d); } continue }
                let Some(d) = g.on.get(&w).cloned().filter(|_| !crate::index::skipped(&name)) else { continue };
                if mask & libc::IN_ISDIR != 0 && mask & (libc::IN_MOVED_FROM | libc::IN_DELETE) != 0 {
                    let gone = d.join(&name);
                    let old: Vec<i32> = g.on.iter().filter(|x| x.1.starts_with(&gone)).map(|x| *x.0).collect();
                    for w in old { unsafe { libc::inotify_rm_watch(self.fd, w); } if let Some(p) = g.on.remove(&w) { g.seen.remove(&p); } }
                }
                out.insert(d);
            }
        }
    }
}
impl Drop for Follow { fn drop(&mut self) { unsafe { libc::close(self.fd); } } }

pub fn have(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}
pub fn copy(t: &str) -> Result<(), String> {
    use wl_clipboard_rs::copy::{MimeType, Options, Source};
    if Options::new().copy(Source::Bytes(t.as_bytes().into()), MimeType::Text).is_ok() { return Ok(()) }
    x_clip(|c| c.set_text(t))
}
/// Sous X11, ou quand le bureau ne partage pas son presse-papiers Wayland. Gardé ouvert : le fermer viderait ce qu'on vient d'y poser.
fn x_clip<T>(f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Result<T, String> {
    static C: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);
    let mut c = C.lock().unwrap();
    if c.is_none() { *c = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?) }
    f(c.as_mut().unwrap()).map_err(|e| e.to_string())
}
pub fn paste(limit: Duration) -> Option<String> {
    use wl_clipboard_rs::paste::{ClipboardType, Error, MimeType, Seat, get_contents};
    match get_contents(ClipboardType::Regular, Seat::Unspecified, MimeType::Text) {
        Ok((r, _)) => read_by(r, 1 << 20, limit).map(|b| String::from_utf8_lossy(&b).into_owned()),
        Err(Error::ClipboardEmpty | Error::NoMimeType | Error::NoSeats) => None,
        Err(_) => x_clip(|c| c.get_text()).ok(),
    }
}
/// Lit un tube jusqu'au bout, ou renonce au bout de `limit` : celui qui écrit en face peut être figé.
pub fn read_by(mut r: impl std::io::Read + std::os::fd::AsRawFd, max: usize, limit: Duration) -> Option<Vec<u8>> {
    let (end, mut b, mut buf) = (std::time::Instant::now() + limit, vec![], [0u8; 16384]);
    loop {
        let left = end.checked_duration_since(std::time::Instant::now())?.as_millis() as i32 + 1;
        let mut p = libc::pollfd { fd: r.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, left) } <= 0 { continue }
        match r.read(&mut buf) {
            Ok(0) => return Some(b),
            Ok(n) => { b.extend_from_slice(&buf[..n]); if b.len() >= max { b.truncate(max); return Some(b) } }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}
pub fn open(p: &Path) -> Result<(), String> {
    let mut c = Command::new("xdg-open");
    c.arg(p);
    detach(c)
}
pub fn terminal(dir: &Path) -> Result<(), String> {
    let t = ["konsole", "kitty", "alacritty", "foot", "gnome-terminal", "xterm"].into_iter().find(|t| have(t)).ok_or("Aucun terminal trouvé")?;
    let mut c = Command::new(t);
    c.current_dir(dir);
    detach(c)
}

// ---------- applications ----------
/// Découpe une ligne Exec= (guillemets et champs %x).
pub fn split_exec(s: &str) -> Vec<String> {
    let (mut v, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => { quoted = !quoted; any = true }
            '\\' if quoted => { if let Some(n) = it.next() { cur.push(n) } }
            '%' => { if it.next() == Some('%') { cur.push('%') } }
            c if c.is_whitespace() && !quoted => { if any || !cur.is_empty() { v.push(std::mem::take(&mut cur)) } any = false }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() { v.push(cur) }
    v
}
/// Derniers fichiers ouverts avec cette application, d'après l'historique partagé du bureau.
pub fn recents(a: &App) -> Vec<PathBuf> {
    let t = dirs::data_dir().and_then(|d| std::fs::read_to_string(d.join("recently-used.xbel")).ok()).unwrap_or_default();
    let mut v: Vec<(String, PathBuf)> = parse_recents(&t, a).into_iter().filter(|x| x.1.exists()).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).take(4).collect()
}
fn parse_recents(t: &str, a: &App) -> Vec<(String, PathBuf)> {
    let bin = |e: &str| split_exec(e.trim_matches('\'')).first().and_then(|c| c.rsplit('/').next().map(str::to_lowercase)).unwrap_or_default();
    let attr = |s: &str, k: &str| s.split_once(&format!("{k}=\"")).and_then(|x| x.1.split('"').next()).unwrap_or("").replace("&apos;", "'").replace("&quot;", "\"").replace("&amp;", "&");
    let me = bin(&a.exec);
    t.split("<bookmark ").skip(1).filter(|b| b.split("<bookmark:application ").skip(1).any(|x| { let n = attr(x, "name"); n.eq_ignore_ascii_case(&a.id) || n.eq_ignore_ascii_case(&a.name) || (!me.is_empty() && bin(&attr(x, "exec")) == me) }))
        .filter_map(|b| Some((attr(b, "modified"), PathBuf::from(crate::services::unescape(attr(b, "href").strip_prefix("file://")?))))).collect()
}
pub fn launch(a: &App) -> Result<(), String> {
    let mut v = split_exec(&a.exec);
    if a.terminal {
        let t = ["konsole", "kitty", "alacritty", "foot", "xterm"].into_iter().find(|t| have(t)).ok_or("Aucun terminal trouvé")?;
        v.splice(0..0, [t.to_string(), "-e".into()]);
    }
    let (cmd, args) = v.split_first().ok_or("Exec vide")?;
    let mut c = Command::new(cmd);
    c.args(args);
    // Le moniteur retrouve ainsi l'application derrière chaque processus.
    if !a.id.is_empty() { c.env(super::probe::TAG, &a.id); } else { c.env_remove(super::probe::TAG); }
    if let Some(h) = dirs::home_dir() { c.current_dir(h); }
    detach(c)
}
pub(super) fn data_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').map(PathBuf::from));
    v
}
/// Change quand une application est installée ou retirée.
pub fn apps_stamp() -> Vec<Option<std::time::SystemTime>> {
    data_dirs().iter().map(|d| std::fs::metadata(d.join("applications")).ok()?.modified().ok()).collect()
}
pub fn apps() -> Vec<App> {
    fn walk(d: &Path, base: &Path, f: &mut dyn FnMut(String, PathBuf)) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, base, f) }
            else if p.extension().is_some_and(|e| e == "desktop") { f(p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('/', "-"), p.clone()) }
        }
    }
    let lang = std::env::var("LC_MESSAGES").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    let lang = lang.split(['.', '_']).next().unwrap_or("en").to_owned();
    let (mut seen, mut v) = (HashSet::new(), vec![]);
    for d in data_dirs() {
        let base = d.join("applications");
        walk(&base, &base, &mut |id, p| {
            if !seen.insert(id.clone()) { return }
            let Ok(t) = std::fs::read_to_string(&p) else { return };
            v.extend(parse_desktop(&id, &t, &lang));
        });
    }
    v.sort_by_key(|a: &App| a.name.to_lowercase());
    v
}
pub fn parse_desktop(id: &str, t: &str, lang: &str) -> Option<App> {
    let mut m: HashMap<&str, &str> = HashMap::new();
    let mut on = false;
    for l in t.lines() {
        if l.starts_with('[') { on = l.trim() == "[Desktop Entry]"; continue }
        if on && let Some((k, v)) = l.split_once('=') { m.entry(k.trim()).or_insert(v.trim()); }
    }
    let g = |k: &str| m.get(k).copied().unwrap_or("");
    let loc = |k: &str| m.get(format!("{k}[{lang}]").as_str()).copied().unwrap_or(g(k)).to_owned();
    if g("Type") != "Application" || g("NoDisplay") == "true" || g("Hidden") == "true" || g("Exec").is_empty() { return None }
    let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    // Actions du lanceur : « Nouvelle fenêtre privée », etc.
    let mut acts: Vec<(String, String)> = vec![];
    for x in t.split("\n[Desktop Action ").skip(1) {
        let x = x.split("\n[").next().unwrap_or("");
        let k = |k: &str| x.lines().find_map(|l| l.split_once('=').filter(|p| p.0.trim() == k).map(|p| p.1.trim().to_owned()));
        if let (Some(n), Some(e)) = (k(&format!("Name[{lang}]")).or_else(|| k("Name")), k("Exec")) { acts.push((n, e)) }
    }
    let has = |k: &str| g(k).split(';').any(|x| !x.is_empty() && desk.split(':').any(|d| d == x));
    if (m.contains_key("OnlyShowIn") && !has("OnlyShowIn")) || has("NotShowIn") { return None }
    let hint = { let h = loc("GenericName"); if h.is_empty() { loc("Comment") } else { h } };
    Some(App { id: id.trim_end_matches(".desktop").into(), name: loc("Name"), hint, exec: g("Exec").into(), icon: g("Icon").into(), class: g("StartupWMClass").into(), terminal: g("Terminal") == "true", acts })
}

pub(super) fn icon_theme() -> &'static Vec<PathBuf> {
    static T: OnceLock<Vec<PathBuf>> = OnceLock::new();
    T.get_or_init(|| {
        let cfg = dirs::config_dir().unwrap_or_default();
        let kde = ini(&cfg.join("kdeglobals"), "Icons", "Theme");
        let first = kde.or_else(|| out("gsettings", &["get", "org.gnome.desktop.interface", "icon-theme"]).map(|s| s.trim().trim_matches('\'').to_owned())).unwrap_or_else(|| "breeze".into());
        let bases: Vec<PathBuf> = data_dirs().into_iter().map(|d| d.join("icons")).chain(dirs::home_dir().map(|h| h.join(".icons"))).collect();
        let (mut names, mut i) = (vec![first], 0);
        while i < names.len() {
            for b in &bases {
                if let Some(inh) = ini(&b.join(&names[i]).join("index.theme"), "Icon Theme", "Inherits") {
                    for n in inh.split(',').map(|s| s.trim().to_owned()) { if !names.contains(&n) { names.push(n) } }
                }
            }
            i += 1;
        }
        names.retain(|n| n != "hicolor");
        names.push("hicolor".into());
        names.iter().flat_map(|n| bases.iter().map(move |b| b.join(n))).filter(|p| p.is_dir()).collect()
    })
}
pub(super) fn ini(p: &Path, sec: &str, key: &str) -> Option<String> {
    let t = std::fs::read_to_string(p).ok()?;
    let mut on = false;
    for l in t.lines() {
        if l.starts_with('[') { on = l.trim() == format!("[{sec}]"); }
        else if on && let Some((k, v)) = l.split_once('=') && k.trim() == key { return Some(v.trim().into()) }
    }
    None
}
// ---------- apparence ----------
fn applets() -> Option<PathBuf> { Some(dirs::config_dir()?.join("plasma-org.kde.plasma.desktop-appletsrc")) }
/// Change quand Plasma enregistre un autre réglage de fond d'écran.
pub fn wall_stamp() -> Option<std::time::SystemTime> { std::fs::metadata(applets()?).ok()?.modified().ok() }
/// Vrai si tous les écrans montrent la même image, rognée pour les remplir : le verre liquide sait alors ce qu'il a derrière lui.
pub fn plain_wall() -> bool {
    if std::env::var_os("LUCARNE_WALLPAPER").is_some() || !std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().contains("KDE") { return true }
    let js = "print(JSON.stringify(desktops().filter(d => d.screen >= 0).map(d => { d.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General']; return [String(d.wallpaperPlugin), String(d.readConfig('Image')), String(d.readConfig('FillMode'))] })))";
    // Plasma pas encore prêt : on fait confiance au cas le plus courant, il écrira sa configuration bientôt.
    super::tray::plasma(js).ok().and_then(|t| serde_json::from_str::<Vec<[String; 3]>>(t.trim()).ok()).is_none_or(|v: Vec<[String; 3]>| plain(&v))
}
fn plain(v: &[[String; 3]]) -> bool { v.iter().all(|w| w[0] == "org.kde.image" && w[1] == v[0][1] && matches!(w[2].as_str(), "" | "2" | "undefined" | "null")) }
pub fn wallpaper() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LUCARNE_WALLPAPER") { return Some(p.into()) }
    let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if desk.contains("KDE") {
        let t = std::fs::read_to_string(dirs::config_dir()?.join("plasma-org.kde.plasma.desktop-appletsrc")).unwrap_or_default();
        let img = t.lines().find_map(|l| l.strip_prefix("Image=")).map(|s| s.trim_start_matches("file://").to_owned()).unwrap_or_else(|| {
            // Rien de choisi : fond par défaut du thème global.
            let laf = ini(&dirs::config_dir().unwrap_or_default().join("kdeglobals"), "KDE", "LookAndFeelPackage").or_else(|| ini(&dirs::config_dir().unwrap_or_default().join("kdedefaults/kdeglobals"), "KDE", "LookAndFeelPackage")).unwrap_or_else(|| "org.kde.breeze.desktop".into());
            ini(Path::new(&format!("/usr/share/plasma/look-and-feel/{laf}/contents/defaults")), "Wallpaper", "Image").unwrap_or_else(|| "Next".into())
        });
        let mut p = PathBuf::from(&img);
        if !p.is_absolute() { p = Path::new("/usr/share/wallpapers").join(img) }
        // Plasma note après un « # » quelle version d'un fond à deux images il montre.
        let s = p.to_string_lossy().into_owned();
        let (path, frag) = s.rsplit_once('#').filter(|x| ["day-night", "light", "dark"].contains(&x.1)).unwrap_or((&s, ""));
        let p = PathBuf::from(path);
        let dark = p.join("contents/images_dark");
        // De jour comme de nuit les teintes se valent : le thème en cours suffit à choisir.
        if dark.is_dir() && frag != "light" && (frag == "dark" || prefers_dark() == Some(true)) { return biggest(&dark, false) }
        return pick_wall(p, true);
    }
    let dark = prefers_dark() == Some(true);
    let u = out("gsettings", &["get", "org.gnome.desktop.background", if dark { "picture-uri-dark" } else { "picture-uri" }])?;
    let p = PathBuf::from(crate::services::unescape(u.trim().trim_matches('\'').trim_start_matches("file://")));
    p.is_file().then_some(p)
}
/// Un paquet Plasma contient une image par résolution ; une petite suffit pour les couleurs.
pub(super) fn pick_wall(p: PathBuf, small: bool) -> Option<PathBuf> { if p.is_file() { Some(p) } else { biggest(&p.join("contents/images"), !small) } }
fn biggest(dir: &Path, big: bool) -> Option<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "webp"].contains(&e))).collect();
    v.sort_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(u64::MAX));
    if big { v.pop() } else { v.into_iter().next() }
}
pub fn prefers_dark() -> Option<bool> {
    let p = proxy(session()?, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings")?;
    let v: OwnedValue = p.call("ReadOne", &("org.freedesktop.appearance", "color-scheme")).ok()?;
    match n_of(&v)? as u32 { 1 => Some(true), 2 => Some(false), _ => None }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fond_que_le_verre_peut_dessiner() {
        let w = |p: &str, i: &str, m: &str| [p, i, m].map(String::from);
        let k = "org.kde.image";
        assert!(plain(&[]) && plain(&[w(k, "a", "2"), w(k, "a", "")]));
        assert!(!plain(&[w(k, "a", "2"), w(k, "b", "2")]) && !plain(&[w(k, "a", "1")]) && !plain(&[w("org.kde.slideshow", "a", "2")]));
    }
    #[test]
    fn commande_muette_arretee() {
        let t = Instant::now();
        assert!(bounded(Command::new("sleep").arg("20"), Duration::from_millis(200)).is_err());
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(bounded(Command::new("echo").arg("oui"), Duration::from_secs(8)).unwrap().stdout, b"oui\n");
    }
    #[test]
    fn reprises_sans_boucle() {
        let s = Duration::from_secs;
        assert_eq!((next_try(0, s(5)), next_try(2, s(5)), next_try(3, s(5))), (Some(1), Some(3), None));
        assert_eq!(next_try(3, s(600)), Some(1), "une erreur isolée repart toujours");
    }
    #[test]
    fn decoupe_d_un_panneau_minuscule() {
        for h in [0.0, 1.0, 2.0, 3.0] { let r = egui::Rect::from_min_size(egui::pos2(5.0, 5.0), egui::vec2(9.0, h)).shrink(2.0); crate::sys::layer::bands(r, 12.0); }
    }
    #[test]
    fn micro_ecoute_par_qui() {
        let j = |s: &str| serde_json::from_str::<Vec<serde_json::Value>>(s).unwrap();
        let src = j(r#"[{"index":1,"name":"alsa_input.usb"},{"index":2,"name":"alsa_output.pci.monitor"}]"#);
        let o = j(r#"[{"source":1,"corked":false,"properties":{"application.name":"Discord"}},{"source":1,"corked":false,"properties":{"application.name":"Discord"}},
            {"source":2,"corked":false,"properties":{"application.name":"cava"}},{"source":1,"corked":true,"properties":{"application.name":"OBS"}},
            {"source":1,"corked":false,"properties":{"application.name":"plasmashell","media.name":"Peak detect"}},{"source":9,"corked":false,"properties":{"application.name":"perdu"}}]"#);
        assert_eq!(recorders(&o, &src), ["Discord"]);
    }
    #[test]
    fn qui_tient_un_fichier() {
        let p = std::env::temp_dir().join(format!("lucarne-camera-{}", std::process::id()));
        let f = std::fs::File::create(&p).unwrap();
        assert_eq!(holders(&p.to_string_lossy()).len(), 1);
        drop(f);
        assert!(holders(&p.to_string_lossy()).is_empty());
        let _ = std::fs::remove_file(p);
    }
    #[test]
    fn exec() {
        assert_eq!(split_exec(r#"sh -c "echo \"a b\" 100%%" %U"#), ["sh", "-c", "echo \"a b\" 100%"]);
    }
    #[test]
    fn reglages_surveilles() {
        let d = std::env::temp_dir().join(format!("lucarne-veille-{}", std::process::id()));
        let w = Watch::on(&d);
        assert!(!w.changed(Duration::from_millis(50)));
        // Un fichier quelconque ne réveille personne.
        std::fs::write(d.join("autrerc"), "x").unwrap();
        assert!(!w.changed(Duration::from_millis(50)));
        for f in ["kdeglobals", "lucarne/config.json"] {
            std::fs::write(d.join("tmp"), "x").unwrap();
            std::fs::rename(d.join("tmp"), d.join(f)).unwrap();
            assert!(w.changed(Duration::from_secs(2)), "{f}");
            assert!(!w.changed(Duration::from_millis(50)));
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn listes_de_raccourcis() {
        let t = "[Desktop Entry]\nType=Application\nName=Kate\nExec=kate -b %U\nIcon=k\n\n[Desktop Action n]\nName=New\nName[fr]=Nouveau\nExec=kate -n\n[Desktop Action p]\nName=Vide\n";
        let a = parse_desktop("org.kde.kate.desktop", t, "fr").unwrap();
        assert_eq!(a.acts, [("Nouveau".to_owned(), "kate -n".to_owned())]);
        let x = "<xbel><bookmark href=\"file:///tmp/a%20b.txt\" modified=\"2026-01-02\"><bookmark:application name=\"autre\" exec=\"&apos;/usr/bin/kate %u&apos;\"/></bookmark><bookmark href=\"file:///tmp/c\" modified=\"2026-01-01\"><bookmark:application name=\"gimp\" exec=\"&apos;gimp %u&apos;\"/></bookmark></xbel>";
        assert_eq!(parse_recents(x, &a), [("2026-01-02".to_owned(), PathBuf::from("/tmp/a b.txt"))]);
        assert_eq!(split_exec(&a.with_files(&[PathBuf::from("/tmp/a \"b\" 100%.txt")]).exec), ["kate", "-b", "/tmp/a \"b\" 100%.txt"]);
    }
    #[test]
    fn desktop() {
        let t = "[Desktop Entry]\nType=Application\nName=Files\nName[fr]=Fichiers\nExec=x %u\nIcon=i\n[Desktop Action n]\nName=Autre\nExec=y";
        let a = parse_desktop("x.desktop", t, "fr").unwrap();
        assert_eq!((a.id.as_str(), a.name.as_str(), a.exec.as_str()), ("x", "Fichiers", "x %u"));
        assert!(parse_desktop("x", "[Desktop Entry]\nType=Application\nNoDisplay=true\nExec=x", "fr").is_none());
    }
    #[test]
    fn flux_audio() {
        let f = |p: &str| parse_stream(&serde_json::from_str(&format!(r#"{{"index":7,"client":"9","corked":false,"mute":true,"volume":{{"front-left":{{"value":32768}}}},"properties":{p}}}"#)).unwrap(), &[serde_json::json!({"index": 9, "properties": {"pipewire.sec.pid": std::process::id().to_string()}})]);
        let s = f(r#"{"application.name":"Firefox","application.process.id":"1"}"#).unwrap();
        assert!(s.id == "7" && s.name == "Firefox" && s.muted && s.live && (s.vol - 0.5).abs() < 0.01);
        assert_eq!(f(r#"{"application.name":"natif"}"#).unwrap().pids[0], std::process::id());
        assert!(f(r#"{"application.name":"Filtre","node.link-group":"filter-chain-1"}"#).is_none());
    }
    #[test]
    fn balises() { assert_eq!(strip_tags("<b>Code</b> &amp; 12"), "Code & 12"); }
}
pub fn chime() {
    for f in ["/usr/share/sounds/ocean/stereo/completion-success.oga", "/usr/share/sounds/freedesktop/stereo/complete.oga"] {
        if Path::new(f).exists() { let _ = Command::new("pw-play").arg(f).status(); return }
    }
}
/// Couleurs du fond d'écran, pour ouvrir un outil directement avec la bonne palette.
pub fn cached_seed() -> Option<crate::theme::Seed> {
    crate::theme::Seed::from_image(&wallpaper()?)
}
/// None : lit l'état ; Some : active ou désactive le lancement à l'ouverture de session.
pub fn autostart(set: Option<bool>) -> Result<bool, String> {
    let f = dirs::config_dir().ok_or("pas de dossier de configuration")?.join("autostart/lucarne.desktop");
    match set {
        Some(true) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            std::fs::write(&f, format!("[Desktop Entry]\nType=Application\nName=Lucarne\nExec=\"{}\"\nX-KDE-autostart-phase=2\n", exe.display())).map_err(|e| e.to_string())?;
        }
        Some(false) => if f.exists() { std::fs::remove_file(&f).map_err(|e| e.to_string())? },
        None => {}
    }
    Ok(f.exists())
}
/// Un lancement automatique réglé avant l'AppImage viserait encore l'ancienne Lucarne.
pub fn refresh_autostart() { if super::appimage::source().is_some() && autostart(None) == Ok(true) { let _ = autostart(Some(true)); } }
