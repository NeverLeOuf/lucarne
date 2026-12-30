// Le seul script de Lucarne dans KWin. Il suit les fenêtres, surveille les bords et exécute les ordres de la barre.
// Il n'envoie que ce qui change, et ne se recharge jamais : un réglage lui arrive comme un ordre.
const NAME = "org.lucarne.Shell";
const call = (m, ...a) => callDBus(NAME, "/", NAME, m, ...a);

// ---------- réglages, donnés au chargement puis par l'ordre « setup » ----------
const first = workspace.activeScreen;
let bars = [], auto = false;
let sides = [{ top: true }, { top: false }];
// Écrans qui portent une barre ; pas encore connus, celui actif au lancement.
function ours(o) { return !!o && (bars.length ? bars.indexOf(o.name) >= 0 : o === first); }

// ---------- fenêtres ----------
const seen = {};
// Vrai quand la dernière chose activée est le fond d'écran. Un panneau ou notre recherche n'y changent rien.
let desk = false;
// Une fenêtre qui se ferme reste un instant dans la pile, le temps de son animation.
const known = w => !w.deleted && w.normalWindow && !w.skipSwitcher;
const away = w => !w.onAllDesktops && w.desktops.length && w.desktops.indexOf(workspace.currentDesktop) < 0;
// Une fenêtre recouvre-t-elle la bande de la barre en haut (ou en bas) de l'écran ?
function covers(w, top) {
  if (desk || w.minimized || !ours(w.output) || away(w)) return false;
  const g = w.frameGeometry, s = w.output.geometry;
  if (top) return g.y < s.y + sides[0].band;
  // À côté du panneau de KDE, notre barre se pose au-dessus de lui. La place qu'elle réserve elle-même ne compte pas.
  const a = sides[1].fixed ? s : workspace.clientArea(KWin.MaximizeArea, w.output, workspace.currentDesktop);
  return g.y + g.height > a.y + a.height - sides[1].band;
}
// Sa place sur son écran, si on la voit : le verre liquide a besoin de savoir ce qu'il a derrière lui.
function area(w) {
  if (w.minimized || !w.output || away(w)) return null;
  const g = w.frameGeometry, s = w.output.geometry;
  return [g.x - s.x, g.y - s.y, g.width, g.height].map(Math.round);
}
// Navigateurs et applications à onglets : leur contenu touche le bord, sans barre de titre au-dessus.
function bare(w) { return !!w.noBorder || Math.abs(w.frameGeometry.height - w.clientGeometry.height) < 2; }

const beat = new QTimer(); beat.interval = 60;
let watching = false, armed = false, at = null;
let sent = {}, order = "", count = 0;
// Envoie les fenêtres qui ont changé, et l'ordre d'empilement s'il a bougé. `all` : tout, pour repartir d'une base sûre.
function dump(all) {
  const f = workspace.activeWindow;
  if (f && (f.desktopWindow || known(f))) desk = f.desktopWindow;
  const now = {}, set = [], ids = [];
  let hit = [false, false];
  for (const w of workspace.stackingOrder) if (known(w)) {
    const o = { id: String(w.internalId), title: String(w.caption), app: String(w.desktopFileName || w.resourceClass), active: w === f, pid: Number(w.pid) || 0, top: covers(w, true), low: covers(w, false), urgent: !!w.demandsAttention, desks: w.onAllDesktops ? [] : w.desktops.map(d => String(d.id)), bare: bare(w), fs: !!w.fullScreen && !w.minimized && !away(w), out: w.output ? String(w.output.name) : "", area: area(w) };
    const k = JSON.stringify(o);
    ids.unshift(o.id);
    now[o.id] = k;
    hit = [hit[0] || o.top, hit[1] || o.low];
    if (all || sent[o.id] !== k) set.push(o);
  }
  const need = sides.some((e, i) => e.on && (e.always || hit[i]));
  if (need !== watching) { watching = need; sleepless(true); if (need) beat.start(); else { beat.stop(); sides.forEach(leave); } }
  const line = ids.join();
  if (all || set.length || line !== order) call("Windows", JSON.stringify({ n: ++count, all: !!all, set: set, order: all || line !== order ? ids : null }));
  sent = now; order = line;
}
const changed = () => dump(false);
// Pendant qu'on la déplace, une fenêtre ne donne sa place qu'en touchant ou en quittant une barre.
function check(w) { const k = covers(w, true) + "/" + covers(w, false) + (w.move || w.resize ? "" : "/" + area(w)); if (seen[w.internalId] !== k) { seen[w.internalId] = k; changed(); } }
// Un terminal qui anime son titre en change dix fois par seconde : la barre n'en suit que quatre.
let waiting = false;
const title = new QTimer(); title.singleShot = true; title.interval = 250; title.timeout.connect(() => { waiting = false; changed(); });
function titled() { if (!waiting) { waiting = true; title.start(); } }

// ---------- bord de l'écran ----------
// Le curseur est lu par à-coups, et seulement quand une fenêtre cache la barre : aucune surface
// ne prend de clic au bord, et KWin n'y dessine pas son halo.
// Souris immobile et rien à décider : on attend son prochain mouvement, sans réveiller le processeur.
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
  if (e.held) { e.held = false; call("EdgeLeft", !e.top); }
  e.since = 0; e.done = false;
}
function pushSide(e) {
  const c = workspace.cursorPos;
  const o = workspace.screens.find(o => { const g = o.geometry; return ours(o) && c.x >= g.x && c.x < g.x + g.width && c.y >= g.y - 1 && c.y <= g.y + g.height; });
  if (o !== e.out) { e.out = o; leave(e); }
  const s = o && o.geometry;
  if (!o || (e.top ? c.y > s.y + 1 : c.y < s.y + s.height - 2)) { leave(e); return; }
  let over = null;
  for (const w of workspace.stackingOrder) if (known(w) && w.output === o && covers(w, e.top)) over = w;
  if (over ? over.fullScreen : !e.always) return;
  // En bas, pas d'onglets à protéger : un simple temps d'arrêt suffit.
  // En haut, devant un navigateur (onglets contre le bord), un court maintien protège les clics sur toute la largeur (gauche, centre et droite).
  const careful = e.top && over && bare(over), now = Date.now();
  // Viser un onglet fait glisser la souris le long du bord : on repart alors de zéro.
  if (!e.since || (careful && Math.abs(c.x - e.from) > 24)) { e.since = now; e.from = c.x; }
  if (e.done) return;
  if (now - e.since >= (careful ? 380 : 120)) { e.done = true; e.held = true; call("Edge", !e.top, String(o.name), true); }
}
beat.timeout.connect(push);

// ---------- bureaux virtuels ----------
const used = d => workspace.stackingOrder.some(w => known(w) && !w.onAllDesktops && w.desktops.some(x => x.id === d.id));
const add = () => workspace.createDesktop(workspace.desktops.length, "Bureau " + (workspace.desktops.length + 1));
// Les numéros restent dans l'ordre ; un nom choisi à la main n'est jamais touché.
const names = () => workspace.desktops.forEach((d, i) => { if (/^(Bureau|Desktop) \d+$/.test(d.name) && d.name !== "Bureau " + (i + 1)) d.name = "Bureau " + (i + 1); });
// Une fenêtre présente sur plusieurs ne perd que celui qui part.
const quit = (d, to) => workspace.stackingOrder.forEach(w => { if (!w.onAllDesktops && w.desktops.some(x => x.id === d.id)) { const v = w.desktops.filter(x => x.id !== d.id); w.desktops = v.length ? v : [to]; } });
function tidy() {
  if (!auto) return;
  let v = workspace.desktops.slice();
  const cur = workspace.currentDesktop, last = v[v.length - 1];
  if (used(last)) { if (v.length < 12) add(); }
  // Le bureau où l'on se trouve vient de se vider juste avant le vide de réserve : un seul suffit.
  else if (v.length > 1 && v[v.length - 2].id === cur.id && !used(cur)) workspace.removeDesktop(last);
  v = workspace.desktops.slice();
  for (let i = v.length - 2; i >= 0; i--) if (v[i].id !== cur.id && !used(v[i])) workspace.removeDesktop(v[i]);
  names();
}
// Après l'animation de passage, et une seule fois par rafale d'ouvertures.
const later = new QTimer(); later.singleShot = true; later.interval = 450; later.timeout.connect(tidy);
const soon = () => { if (auto) later.start(); };

// ---------- ordres de la barre ----------
const win = (id, f) => { for (const w of workspace.stackingOrder) if (String(w.internalId) === id) { f(w); return; } };
const ops = {
  setup(c) {
    bars = c.bars;
    sides.forEach(leave);
    sides = c.sides.map(e => Object.assign({ since: 0, from: 0, done: false }, e));
    dump(true);
    if (c.auto && !auto) { auto = true; tidy(); }
  },
  all() { dump(true); },
  // Un glisser commence : est-ce un onglet qu'on détache, tout en haut d'une fenêtre sans barre de titre ?
  grip(n) {
    const c = workspace.cursorPos;
    let w = null;
    for (const x of workspace.stackingOrder) { const g = x.frameGeometry; if (known(x) && !x.minimized && !away(x) && c.x >= g.x && c.x < g.x + g.width && c.y >= g.y && c.y < g.y + g.height) w = x; }
    call("Grip", String(n), !!w && bare(w) && c.y < w.frameGeometry.y + 48);
  },
  focus(id) { win(id, w => { w.minimized = false; workspace.activeWindow = w; }); },
  close(id) { win(id, w => w.closeWindow()); },
  minimize(id) { win(id, w => { w.minimized = true; }); },
  move(id, to) { const d = workspace.desktops.find(x => x.id === to); if (d) win(id, w => { w.desktops = [d]; }); },
  // Va sur un bureau vide, créé au besoin.
  fresh() {
    let d = workspace.desktops.slice().reverse().find(d => !used(d));
    if (!d) { add(); d = workspace.desktops[workspace.desktops.length - 1]; }
    workspace.currentDesktop = d;
  },
  drop(id) {
    const v = workspace.desktops.slice(), i = v.findIndex(d => d.id === id);
    if (i < 0 || v.length < 2) return;
    const to = v[i > 0 ? i - 1 : 1];
    quit(v[i], to);
    if (workspace.currentDesktop.id === id) workspace.currentDesktop = to;
    workspace.removeDesktop(v[i]);
    names();
  },
  gather() {
    auto = false;
    const here = workspace.currentDesktop;
    workspace.desktops.slice().forEach(d => { if (d.id !== here.id) { quit(d, here); workspace.removeDesktop(d); } });
    names();
  },
  // Bureaux automatiques. À l'arrêt, on retrouve le nombre d'avant ; aucune fenêtre n'est touchée.
  auto(on, n) {
    auto = on;
    if (on) { tidy(); return; }
    for (let i = workspace.desktops.length - 1; i >= 0 && workspace.desktops.length > n; i--) { const d = workspace.desktops[i]; if (!used(d) && d.id !== workspace.currentDesktop.id) workspace.removeDesktop(d); }
    while (workspace.desktops.length < n) add();
  }
};
// KWin ne sait pas recevoir d'appel : le script demande la suite, et Lucarne ne répond que lorsqu'elle a un ordre.
function listen() {
  callDBus(NAME, "/", NAME, "Orders", "TOUR", r => {
    const v = JSON.parse(r);
    if (!v) return;
    for (const o of v) try { ops[o[0]].apply(null, o.slice(1)); } catch (e) { print("lucarne : " + o[0] + " : " + e); }
    listen();
  });
}

function hook(w) {
  // Le titre change pendant qu'on est au bord : c'est un onglet qu'on visait, pas la barre.
  w.captionChanged.connect(() => { if (w === workspace.activeWindow) for (const e of sides) if (e.top && e.since) e.done = true; titled(); });
  w.frameGeometryChanged.connect(() => check(w));
  if (w.interactiveMoveResizeFinished) w.interactiveMoveResizeFinished.connect(() => check(w));
  w.minimizedChanged.connect(changed);
  if (w.fullScreenChanged) w.fullScreenChanged.connect(changed);
  w.desktopsChanged.connect(() => { changed(); soon(); });
  w.outputChanged.connect(changed);
  if (w.demandsAttentionChanged) w.demandsAttentionChanged.connect(changed);
}
workspace.stackingOrder.forEach(hook);
workspace.windowAdded.connect(w => { hook(w); changed(); soon(); });
workspace.windowRemoved.connect(w => { if (w) delete seen[w.internalId]; changed(); soon(); });
workspace.windowActivated.connect(changed);
workspace.currentDesktopChanged.connect(() => { changed(); soon(); });
call("EdgeReady");
ops.setup(REGLAGES);
listen();
