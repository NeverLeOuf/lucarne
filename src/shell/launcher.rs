//! Le lanceur (touche Super) : les applications en grille, ce qui vient de servir, et de quoi éteindre.
//! La recherche (Alt+Espace) calcule, convertit et règle ; ici, on regarde et on choisit.
use super::{
    picker::{HEAD, ROW},
    *,
};
use crate::{index::fuzzy, state::Recent};
use std::sync::Mutex;

const WIDE: f32 = 680.0;
const PAD: f32 = 24.0;
const COLS: usize = 6;
const TILE: f32 = 96.0;
const CAP: f32 = 32.0; // titre d'un groupe
const GAP: f32 = 8.0;
const FOOT: f32 = 48.0;
/// Récents montrés à l'accueil ; la frappe, elle, cherche dans tous.
const NEAR: usize = 6;
/// Le temps de confirmer, là où le système ne demande rien.
const SURE: f64 = 4.0;

/// Ce qu'une case fait. Les nombres désignent `list` et `near`.
#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    App(usize),
    Recent(usize),
    All(bool),  // toutes les applications, ou retour aux épinglées
    Everywhere, // la même frappe, dans la recherche
    Power(usize),
}
/// Une case et sa place depuis le haut du contenu ; le pied, lui, ne défile pas.
type Cell = (Rect, What);

const POWER: [(&str, &str); 4] = [
    (ic::LOCK, "Verrouiller"),
    (ic::MOON, "Veille"),
    (ic::ARROW_CLOCKWISE, "Redémarrer"),
    (ic::POWER, "Éteindre"),
];
/// Sous KDE, le bureau demande avant d'éteindre. Windows ne le fait pas : la case demande elle-même.
fn power(i: usize) -> (Action, bool) {
    let kde = cfg!(target_os = "linux");
    match i {
        0 => (Action::Lock, false),
        1 => (Action::Suspend, false),
        2 => (
            Action::Power(if kde { "promptReboot" } else { "reboot" }),
            !kde,
        ),
        _ => (
            Action::Power(if kde { "promptShutDown" } else { "shutdown" }),
            !kde,
        ),
    }
}

/// Une ligne du menu du clic droit.
#[derive(Clone)]
enum Pick {
    Do(Action),
    Pin(String),
}
struct Menu {
    at: Pos2,
    rows: Vec<(&'static str, String, Pick)>,
    sel: i32,
}

#[derive(Default)]
pub(super) struct Launcher {
    pick: Picker,
    all: bool,
    list: Vec<App>,
    near: Vec<Recent>,
    made: Option<Made>,
    slot: Arc<Mutex<Arc<Vec<Recent>>>>, // rempli à part : un disque muet ne fige rien
    cells: Vec<Cell>,
    sel: usize,
    scroll: f32,
    at: Option<Spring>,     // le défilement, tel qu'il se voit
    hl: Option<SpringRect>, // la case choisie glisse de l'une à l'autre
    turn: f64,              // la liste a changé de nature
    mouse: Option<Pos2>, // rien à l'ouverture : la case sous une souris immobile n'est pas choisie
    menu: Option<Menu>,
    sure: Option<(usize, f64)>,
}
/// Ce qui a servi à composer la liste : tant que rien n'a bougé, elle reste.
#[derive(PartialEq)]
struct Made {
    q: String,
    all: bool,
    apps: usize,
    pinned: Vec<String>,
    near: usize,
}

impl Launcher {
    fn recents(&self) -> Arc<Vec<Recent>> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Épinglées à la barre, puis favorites de la recherche.
    fn pinned(cx: &Look) -> Vec<String> {
        let mut v = cx.v.cfg.pinned.clone();
        for f in &cx.s.get().store.favs {
            if let Some(id) = f.strip_prefix("app:")
                && !v.iter().any(|p| p == id)
            {
                v.push(id.into())
            }
        }
        v.retain(|id| cx.v.apps.iter().any(|a| a.id == *id));
        v
    }
    fn compose(&mut self, cx: &Look) {
        let q = self.pick.q.trim().to_owned();
        let (pinned, seen) = (Self::pinned(cx), self.recents());
        // Rien d'épinglé : la grille montre tout, plutôt qu'une page vide.
        let all = self.all || pinned.is_empty();
        let made = Made {
            q,
            all,
            apps: Arc::as_ptr(&cx.v.apps) as usize,
            pinned,
            near: Arc::as_ptr(&seen) as usize,
        };
        if self.made.as_ref() == Some(&made) {
            return;
        }
        let fresh = self
            .made
            .as_ref()
            .is_none_or(|m| m.q != made.q || m.all != made.all);
        if !made.q.is_empty() {
            let mut v: Vec<(i32, &App)> = {
                let d = cx.s.get();
                cx.v.apps
                    .iter()
                    .filter_map(|a| {
                        let used = d.store.usage.get(&a.id).copied().unwrap_or(0).min(200) as i32
                            + d.store.learned(&made.q, &format!("app:{}", a.id));
                        fuzzy(&a.name, &made.q).map(|n| (n + used, a))
                    })
                    .collect()
            };
            v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
            self.list = v.into_iter().map(|x| x.1.clone()).collect();
            let mut v: Vec<(i32, &Recent)> = seen
                .iter()
                .filter(|r| r.path.is_some())
                .filter_map(|r| fuzzy(&r.name, &made.q).map(|n| (n, r)))
                .collect();
            v.sort_by_key(|x| std::cmp::Reverse(x.0));
            self.near = v.into_iter().take(NEAR).map(|x| x.1.clone()).collect()
        } else {
            self.list = if made.all {
                let mut v: Vec<App> = cx.v.apps.to_vec();
                v.sort_by_cached_key(|a| crate::index::fold(&a.name));
                v
            } else {
                made.pinned
                    .iter()
                    .filter_map(|id| cx.v.apps.iter().find(|a| a.id == *id))
                    .cloned()
                    .collect()
            };
            // Ce qui est déjà juste au-dessus n'a pas à revenir en dessous.
            self.near = if self.all {
                vec![]
            } else {
                seen.iter()
                    .filter(|r| {
                        r.key
                            .strip_prefix("app:")
                            .is_none_or(|id| !made.pinned.iter().any(|p| p == id))
                    })
                    .take(NEAR)
                    .cloned()
                    .collect()
            }
        }
        self.made = Some(made);
        if fresh {
            (self.scroll, self.at, self.hl, self.menu) = (0.0, None, None, None);
            self.sel = usize::MAX // la première vraie case, une fois les places connues
        }
    }
    /// Place chaque case et renvoie la hauteur du contenu.
    fn lay(&mut self) -> f32 {
        self.cells.clear();
        let (typed, inner) = (!self.pick.q.trim().is_empty(), WIDE - 2.0 * PAD);
        let w = inner / COLS as f32;
        let mut y = 0.0;
        // Rien d'épinglé : pas d'autre page où aller.
        let turn = !typed && self.made.as_ref().is_some_and(|m| !m.pinned.is_empty());
        if turn {
            self.cells.push((
                Rect::from_min_max(pos2(inner - 184.0, 0.0), pos2(inner, CAP)),
                What::All(!self.all),
            ))
        }
        if !self.list.is_empty() {
            y += CAP;
            for i in 0..self.list.len() {
                self.cells.push((
                    Rect::from_min_size(
                        pos2((i % COLS) as f32 * w, y + (i / COLS) as f32 * TILE),
                        vec2(w, TILE),
                    ),
                    What::App(i),
                ))
            }
            y += self.list.len().div_ceil(COLS) as f32 * TILE + GAP;
        }
        if !self.near.is_empty() {
            y += CAP;
            for i in 0..self.near.len() {
                self.cells.push((
                    Rect::from_min_size(
                        pos2((i % 2) as f32 * inner / 2.0, y + (i / 2) as f32 * ROW),
                        vec2(inner / 2.0, ROW),
                    ),
                    What::Recent(i),
                ))
            }
            y += self.near.len().div_ceil(2) as f32 * ROW + GAP;
        }
        if typed {
            if self.list.is_empty() && self.near.is_empty() {
                y += CAP
            }
            self.cells.push((
                Rect::from_min_size(pos2(0.0, y), vec2(inner, ROW)),
                What::Everywhere,
            ));
            y += ROW + GAP
        }
        y
    }
    /// Hauteur du contenu à l'écran : celle de l'accueil, qui ne bouge plus pendant qu'on tape.
    fn body(&self, cx: &Look) -> f32 {
        let pins = Self::pinned(cx).len();
        let grid = |n: usize| CAP + n as f32 * TILE + GAP;
        let near = self.recents().len().min(NEAR).div_ceil(2);
        let near = if near > 0 {
            CAP + near as f32 * ROW + GAP
        } else {
            0.0
        };
        let want = if pins == 0 {
            grid(3) + near
        } else {
            (grid(pins.div_ceil(COLS).min(3)) + near).max(grid(2))
        };
        want.min(cx.high.min(HEIGHT) - cx.band - 24.0 - HEAD - FOOT)
            .max(CAP + TILE)
    }
    /// La case voisine dans une direction : la rangée la plus proche d'abord, puis la colonne la plus proche.
    fn next(cells: &[Cell], from: usize, down: bool) -> usize {
        let Some(at) = cells.get(from).map(|c| c.0.center()) else {
            return from;
        };
        cells
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                if down {
                    c.0.top() > at.y
                } else {
                    c.0.bottom() < at.y
                }
            })
            .min_by(|a, b| {
                let k = |c: &Cell| {
                    (
                        (c.0.center().y - at.y).abs().round(),
                        (c.0.center().x - at.x).abs(),
                    )
                };
                let (a, b) = (k(a.1), k(b.1));
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            })
            .map_or(from, |x| x.0)
    }
    fn app_menu(a: &App, pinned: bool) -> Vec<(&'static str, String, Pick)> {
        let mut v = vec![
            (
                ic::ARROW_SQUARE_OUT,
                "Ouvrir".to_owned(),
                Pick::Do(Action::Launch(Box::new(a.clone()))),
            ),
            if pinned {
                (
                    ic::PUSH_PIN_SLASH,
                    "Retirer de la barre".to_owned(),
                    Pick::Pin(a.id.clone()),
                )
            } else {
                (ic::PUSH_PIN, "Épingler".to_owned(), Pick::Pin(a.id.clone()))
            },
        ];
        v.extend(a.acts.iter().take(4).map(|(n, e)| {
            (
                ic::CARET_RIGHT,
                n.clone(),
                Pick::Do(Action::Launch(Box::new(App {
                    exec: e.clone(),
                    ..a.clone()
                }))),
            )
        }));
        v
    }
    fn open_menu(&mut self, what: What, at: Pos2, cx: &Look) {
        let app = |a: &App| Self::app_menu(a, cx.v.cfg.pinned.contains(&a.id));
        let rows = match what {
            What::App(i) => self.list.get(i).map(app),
            What::Recent(i) => self.near.get(i).and_then(|r| match &r.path {
                None => self.app_of(r, cx).map(app),
                Some(p) => {
                    let mut v = vec![(
                        ic::ARROW_SQUARE_OUT,
                        "Ouvrir".to_owned(),
                        Pick::Do(Action::Open(p.clone())),
                    )];
                    // Sous Windows, la liste ne donne qu'un raccourci : son dossier n'est pas celui du fichier.
                    if p.extension().is_none_or(|e| e != "lnk") {
                        v.push((
                            ic::FOLDER_OPEN,
                            "Montrer dans son dossier".to_owned(),
                            Pick::Do(Action::Reveal(p.clone())),
                        ))
                    }
                    Some(v)
                }
            }),
            _ => None,
        };
        if let Some(rows) = rows {
            self.menu = Some(Menu { at, rows, sel: 0 })
        }
    }
    fn app_of<'a>(&self, r: &Recent, cx: &Look<'a>) -> Option<&'a App> {
        let id = r.key.strip_prefix("app:")?;
        cx.v.apps.iter().find(|a| a.id == id)
    }
    fn run(&mut self, what: What, ctrl: bool, cx: &mut Cx) {
        match what {
            What::App(i) => {
                let Some(a) = self.list.get(i).cloned() else {
                    return;
                };
                if ctrl {
                    return cx.pin(&a.id);
                }
                {
                    let q = self.pick.q.clone();
                    cx.s.get().store.learn(&q, &format!("app:{}", a.id));
                }
                cx.go(Open::None);
                cx.s.act(Action::Launch(Box::new(a)))
            }
            What::Recent(i) => {
                let Some(r) = self.near.get(i).cloned() else {
                    return;
                };
                let act = match &r.path {
                    Some(p) => Some(Action::Open(p.clone())),
                    None => self
                        .app_of(&r, cx)
                        .map(|a| Action::Launch(Box::new(a.clone()))),
                };
                cx.go(Open::None);
                if let Some(a) = act {
                    cx.s.act(a)
                }
            }
            What::All(on) => (self.all, self.turn) = (on, cx.now),
            What::Everywhere => cx.ask(Ask::Fill(self.pick.q.trim().into())),
            What::Power(i) => {
                let (act, ask) = power(i);
                if ask && self.sure.is_none_or(|s| s.0 != i || cx.now - s.1 > SURE) {
                    self.sure = Some((i, cx.now));
                    return;
                }
                cx.go(Open::None);
                cx.s.act(act)
            }
        }
    }
    fn draw_menu(&mut self, ui: &mut Ui, r: Rect, enter: bool, cx: &mut Cx) {
        let t = cx.t;
        let Some(m) = &mut self.menu else {
            return;
        };
        let n = m.rows.len() as i32;
        let d = pressed(ui, Key::ArrowDown) as i32 - pressed(ui, Key::ArrowUp) as i32;
        m.sel = (m.sel + d).rem_euclid(n);
        // Un clic à côté le ferme, sans rien lancer dessous.
        let out = ui.interact(r, ui.scope_id().with("hors menu"), Sense::click());
        let size = vec2(240.0, n as f32 * 32.0 + 16.0);
        let b = Rect::from_min_size(
            pos2(
                m.at.x.min(r.right() - size.x - 8.0),
                m.at.y.min(r.bottom() - size.y - 8.0),
            ),
            size,
        );
        let p = ui.painter().clone();
        island(&p, b, R_CARD, &t, 1.0);
        rr(&p, b, R_CARD, t.bg.to_opaque());
        rr(&p, b, R_CARD, t.surface);
        let mut hit = enter.then_some(m.sel as usize);
        for (i, (g, label, _)) in m.rows.iter().enumerate() {
            let q = Rect::from_min_size(
                b.min + vec2(8.0, 8.0 + i as f32 * 32.0),
                vec2(size.x - 16.0, 32.0),
            );
            let (resp, h) = hot(ui, q, ("menu", i));
            let on = if i as i32 == m.sel { 1.0 } else { h };
            rr(&p, q, R_CTRL, t.raised.gamma_multiply(on));
            text(
                &p,
                pos2(q.left() + 16.0, q.center().y),
                Align2::CENTER_CENTER,
                g,
                icon(14.0),
                t.dim,
            );
            text_clip(
                &p,
                pos2(q.left() + 32.0, q.center().y),
                Align2::LEFT_CENTER,
                label,
                regular(13.0),
                t.text,
                q.width() - 40.0,
            );
            if resp.clicked() {
                hit = Some(i)
            }
        }
        let row = hit.and_then(|i| m.rows.get(i)).map(|r| r.2.clone());
        if row.is_some() || out.clicked() || out.secondary_clicked() {
            self.menu = None
        }
        match row {
            Some(Pick::Pin(id)) => cx.pin(&id),
            Some(Pick::Do(a)) => {
                cx.go(Open::None);
                cx.s.act(a)
            }
            None => {}
        }
    }
}

/// Quand, en peu de mots.
fn ago(now: DateTime<Local>, at: DateTime<Local>) -> String {
    let m = (now - at).num_minutes();
    let days = (now.date_naive() - at.date_naive()).num_days();
    match m {
        ..1 => "À l'instant".into(),
        1..60 => format!("Il y a {m} min"),
        _ if days <= 0 => format!("Il y a {} h", m / 60),
        _ if days == 1 => format!("Hier à {}", at.format("%H:%M")),
        _ if days < 7 => format!("Il y a {days} jours"),
        _ => format!("Le {}", at.format("%d/%m/%Y")),
    }
}
/// Un nom sous son icône, sur deux lignes au plus.
fn label(p: &Painter, at: Pos2, s: &str, w: f32, c: Color32) {
    let mut j = epaint::text::LayoutJob::simple(s.into(), regular(12.0), c, w);
    (j.wrap.max_rows, j.halign) = (2, Align::Center);
    let g = p.layout_job(j);
    p.galley(at, g, c);
}

impl Panel for Launcher {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(WIDE, HEAD + self.body(cx) + FOOT)
    }
    fn open(&mut self, cx: &mut Cx) {
        // Les derniers récents connus restent sous les yeux pendant qu'on les relit.
        *self = Launcher {
            slot: self.slot.clone(),
            turn: f64::MIN,
            ..Default::default()
        };
        let (s, slot) = (cx.s.clone(), self.slot.clone());
        spawn("lanceur", move || {
            let v = crate::services::recents(&s);
            {
                let mut old = slot.lock().unwrap_or_else(|e| e.into_inner());
                if **old == v {
                    return;
                }
                *old = Arc::new(v)
            }
            s.update(|_| true)
        });
    }
    fn shut(&mut self) {
        // Les derniers récents restent : quelques lignes, et le lanceur s'ouvre d'emblée à sa taille.
        *self = Launcher {
            slot: self.slot.clone(),
            ..Default::default()
        }
    }
    fn back(&mut self) -> bool {
        if self.menu.take().is_some() {
            return true;
        }
        if !self.pick.q.is_empty() {
            self.pick.q.clear();
            return true;
        }
        std::mem::take(&mut self.all)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let held = self.menu.is_some();
        // Les flèches vont à la grille, ou au menu quand il est là : jamais au champ.
        let step = [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ]
        .map(|k| !held && pressed(ui, k));
        let head = Rect::from_min_size(r.min, vec2(r.width(), HEAD));
        // Pendant que le menu est ouvert, le champ garde sa frappe et attend.
        let enter = if held {
            text(
                ui.painter(),
                pos2(head.left() + 30.0, head.center().y),
                Align2::CENTER_CENTER,
                ic::MAGNIFYING_GLASS,
                icon(22.0),
                t.accent,
            );
            let none = self.pick.q.is_empty();
            text_clip(
                ui.painter(),
                pos2(head.left() + 54.0, head.center().y),
                Align2::LEFT_CENTER,
                if none { HINT } else { &self.pick.q },
                regular(20.0),
                if none { t.dim } else { t.text },
                head.width() - 80.0,
            );
            pressed(ui, Key::Enter)
        } else {
            self.pick.field(ui, head, HINT, ic::MAGNIFYING_GLASS, cx) && ui.is_enabled()
        };
        self.compose(cx);
        let tall = self.lay();
        let foot = cx.brim.max(r.top() + HEAD + FOOT);
        let body = Rect::from_min_max(
            pos2(r.left() + PAD, r.top() + HEAD),
            pos2(r.right() - PAD, foot - FOOT),
        );

        // Le pied : quatre mots, à droite, toujours au même endroit.
        let p = ui.painter().clone();
        let mut x = r.right() - PAD + 8.0;
        for i in (0..POWER.len()).rev() {
            let w = width(&p, POWER[i].1, regular(12.0)) + 44.0;
            // Au clavier, il vient après tout le reste, aussi long que soit le contenu.
            self.cells.push((
                Rect::from_min_max(
                    pos2(x - w - body.left(), tall + FOOT),
                    pos2(x - body.left(), tall + FOOT + 32.0),
                ),
                What::Power(i),
            ));
            x -= w
        }
        let n = self.cells.len();
        self.cells[n - POWER.len()..].reverse();

        let first = self
            .cells
            .iter()
            .position(|c| !matches!(c.1, What::All(_)))
            .unwrap_or(0);
        if self.sel >= n {
            self.sel = first
        }
        let [left, right, up, down] = step;
        let was = self.sel;
        if left {
            self.sel = self.sel.saturating_sub(1)
        }
        if right {
            self.sel = (self.sel + 1).min(n - 1)
        }
        if up || down {
            self.sel = Self::next(&self.cells, self.sel, down)
        }
        let room = (tall - body.height()).max(0.0);
        if self.sel != was && !matches!(self.cells[self.sel].1, What::Power(_)) {
            let c = self.cells[self.sel].0;
            // Le titre du groupe vient avec sa première rangée.
            self.scroll = self
                .scroll
                .min(c.top() - CAP)
                .max(c.bottom() + GAP - body.height())
        }
        let mouse = ui
            .input(|i| i.pointer.hover_pos())
            .or(self.mouse)
            .unwrap_or_default();
        if body.contains(mouse) && !held {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta().y)
        }
        self.scroll = self.scroll.clamp(0.0, room);
        let moved = self.mouse.is_some_and(|m| mouse.distance(m) > 1.0);
        self.mouse = Some(mouse);
        let (dt, still) = (
            ui.input(|i| i.stable_dt).min(0.05),
            pace().kind == Motion::Off,
        );
        let s = self.at.get_or_insert(Spring::new(self.scroll));
        s.to = self.scroll;
        s.step(dt, 40.0, 1.0);
        if still {
            *s = Spring::new(self.scroll)
        }
        let at = s.x;
        if !s.done() {
            ui.ctx().request_repaint()
        }

        // La nouvelle page se lève en fondu ; la frappe, elle, ne fait jamais attendre.
        let new = if pace().kind == Motion::Off {
            1.0
        } else {
            ease((cx.now - self.turn) as f32 * pace().speed / 0.20)
        };
        if new < 1.0 {
            ui.ctx().request_repaint()
        }
        let (base, clip) = (ui.opacity(), ui.clip_rect());
        let shut = clip.intersect(body.expand2(vec2(12.0, 0.0)));
        ui.set_clip_rect(shut);
        ui.set_opacity(base * new);
        let from = body.min - vec2(0.0, at);
        let typed = !self.pick.q.trim().is_empty();
        let p = ui.painter().clone();
        let mut run = None;

        // Les titres, chacun au-dessus de sa première case.
        for (r, what) in &self.cells {
            let s = match what {
                What::App(0) if typed => "Applications",
                What::App(0) if self.made.as_ref().is_some_and(|m| m.all) => {
                    "Toutes les applications"
                }
                What::App(0) => "Épinglées",
                What::Recent(0) if typed => "Fichiers récents",
                What::Recent(0) => "Récents",
                What::Everywhere if self.list.is_empty() && self.near.is_empty() => {
                    "Aucune application de ce nom"
                }
                _ => continue,
            };
            title(&p, from + vec2(12.0, r.top() - CAP / 2.0), s, &t);
        }
        // La case choisie : neutre, elle glisse de l'une à l'autre.
        let (sr, sw) = self.cells[self.sel];
        if !matches!(sw, What::Power(_)) {
            let hl = self.hl.get_or_insert(SpringRect::new(sr));
            hl.to(sr);
            hl.step_with(dt, (32.0, 0.95));
            if still {
                *hl = SpringRect::new(sr)
            }
            if !hl.done() {
                ui.ctx().request_repaint()
            }
            let q = hl.rect().translate(from.to_vec2());
            thumb(&p, q.shrink(1.0), R_CARD, &t);
        }
        let now = cx.clock;
        for i in 0..n - POWER.len() {
            let (c, what) = self.cells[i];
            let q = c.translate(from.to_vec2());
            if !shut.intersects(q) {
                continue;
            }
            let (resp, h) = hot(ui, q.intersect(shut), ("case", i));
            if resp.hovered() && moved && !held {
                self.sel = i
            }
            if resp.clicked() {
                run = Some((what, false))
            }
            if resp.secondary_clicked() {
                self.sel = i;
                self.open_menu(what, mouse, cx)
            }
            match what {
                What::App(k) => {
                    let Some(a) = self.list.get(k) else { continue };
                    app_icon(
                        &p,
                        Rect::from_center_size(
                            pos2(q.center().x, q.top() + 34.0),
                            Vec2::splat(40.0),
                        ),
                        cx.img,
                        &format!("icon:{}", a.icon),
                        &a.name,
                        &t,
                    );
                    label(
                        &p,
                        pos2(q.center().x, q.top() + 60.0),
                        &a.name,
                        q.width() - 12.0,
                        t.text,
                    );
                }
                What::Recent(k) => {
                    let Some(x) = self.near.get(k) else { continue };
                    let ir = Rect::from_center_size(
                        pos2(q.left() + 28.0, q.center().y),
                        Vec2::splat(28.0),
                    );
                    match (&x.path, self.app_of(x, cx)) {
                        (None, Some(a)) => {
                            app_icon(&p, ir, cx.img, &format!("icon:{}", a.icon), &a.name, &t)
                        }
                        (path, _) => {
                            let g = path
                                .as_ref()
                                .map_or(ic::APP_WINDOW, |_| kind_icon(x.name.as_ref(), x.dir));
                            rr(&p, ir, R_CTRL, t.raised);
                            text(
                                &p,
                                ir.center(),
                                Align2::CENTER_CENTER,
                                g,
                                icon_fill(18.0),
                                t.text,
                            );
                        }
                    }
                    let w = q.width() - 64.0;
                    text_clip(
                        &p,
                        pos2(q.left() + 52.0, q.center().y - 8.0),
                        Align2::LEFT_CENTER,
                        &x.name,
                        semi(13.0),
                        t.text,
                        w,
                    );
                    text_clip(
                        &p,
                        pos2(q.left() + 52.0, q.center().y + 10.0),
                        Align2::LEFT_CENTER,
                        &ago(now, x.at),
                        regular(12.0),
                        t.dim,
                        w,
                    );
                }
                What::All(on) => {
                    let s = if on {
                        "Toutes les applications"
                    } else {
                        "Épinglées"
                    };
                    let c = t
                        .dim
                        .lerp_to_gamma(t.text, h.max((i == self.sel) as u8 as f32));
                    text(
                        &p,
                        pos2(q.right() - 28.0, q.center().y),
                        Align2::RIGHT_CENTER,
                        s,
                        semi(12.0),
                        c,
                    );
                    text(
                        &p,
                        pos2(q.right() - 16.0, q.center().y),
                        Align2::CENTER_CENTER,
                        if on { ic::CARET_RIGHT } else { ic::CARET_LEFT },
                        icon(12.0),
                        c,
                    );
                }
                What::Everywhere => {
                    text(
                        &p,
                        pos2(q.left() + 28.0, q.center().y),
                        Align2::CENTER_CENTER,
                        ic::MAGNIFYING_GLASS,
                        icon(18.0),
                        t.dim,
                    );
                    text_clip(
                        &p,
                        pos2(q.left() + 52.0, q.center().y),
                        Align2::LEFT_CENTER,
                        &format!("Chercher « {} » partout", self.pick.q.trim()),
                        semi(13.0),
                        t.text,
                        q.width() - 64.0,
                    );
                }
                What::Power(_) => {}
            }
        }
        // Où l'on en est dans une longue liste.
        if room > 0.0 {
            let k = body.height() / tall;
            let h = (body.height() * k).max(24.0);
            let y = body.top() + (body.height() - h) * (at / room).clamp(0.0, 1.0);
            rr(
                &p,
                Rect::from_min_size(pos2(body.right() + 4.0, y), vec2(4.0, h)),
                FULL,
                t.dim.gamma_multiply(0.4),
            );
        }
        ui.set_opacity(base);
        ui.set_clip_rect(clip);

        let p = ui.painter().clone();
        hrule(
            &p,
            Rangef::new(r.left() + 1.0, r.right() - 1.0),
            foot - FOOT,
            &t,
        );
        let y = foot - FOOT / 2.0;
        if self.sure.is_some_and(|s| cx.now - s.1 > SURE) {
            self.sure = None
        }
        if let Some(s) = self.sure {
            ui.ctx()
                .request_repaint_after_secs((SURE - (cx.now - s.1)) as f32 + 0.05)
        }
        for i in n - POWER.len()..n {
            let (c, what) = self.cells[i];
            let What::Power(k) = what else { continue };
            let q =
                Rect::from_center_size(pos2(body.left() + c.center().x, y), vec2(c.width(), 32.0));
            let (resp, h) = hot(ui, q, ("alim", k));
            if resp.hovered() && moved && !held {
                self.sel = i
            }
            if resp.clicked() {
                run = Some((what, false))
            }
            let on = h.max((i == self.sel) as u8 as f32);
            let sure = self.sure.is_some_and(|s| s.0 == k);
            let (g, name) = POWER[k];
            let c = if sure {
                t.warn
            } else {
                t.dim.lerp_to_gamma(t.text, on)
            };
            rr(&p, q, R_CTRL, t.raised.gamma_multiply(on));
            text(
                &p,
                pos2(q.left() + 18.0, y),
                Align2::CENTER_CENTER,
                g,
                icon(14.0),
                c,
            );
            // Même largeur : rien ne bouge sous la souris au moment de confirmer.
            text(
                &p,
                pos2(q.left() + 32.0, y),
                Align2::LEFT_CENTER,
                if sure { "Confirmer" } else { name },
                regular(12.0),
                c,
            );
        }
        let hint: &[(&str, &str)] = match self.cells[self.sel].1 {
            What::App(i)
                if self
                    .list
                    .get(i)
                    .is_some_and(|a| cx.v.cfg.pinned.contains(&a.id)) =>
            {
                &[("Entrée", "Ouvrir"), ("Ctrl Entrée", "Retirer")]
            }
            What::App(_) => &[("Entrée", "Ouvrir"), ("Ctrl Entrée", "Épingler")],
            What::Recent(_) => &[("Entrée", "Ouvrir")],
            _ => &[("Entrée", "Valider")],
        };
        keys(&p, r.left() + PAD, y, hint, &t);

        if held {
            self.draw_menu(ui, r, enter, cx);
            return;
        }
        if enter {
            run = Some((self.cells[self.sel].1, ui.input(|i| i.modifiers.ctrl)))
        }
        if let Some((what, ctrl)) = run {
            self.run(what, ctrl, cx)
        }
    }
}
const HINT: &str = "Filtrer les applications et les fichiers récents";

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    struct Banc {
        ctx: Context,
        sh: Shell,
        rx: Receiver<Action>,
        n: u32,
    }
    impl Banc {
        /// Quarante applications, sept épinglées, et un passé récent.
        fn new() -> Banc {
            let s = Shared::demo();
            let (tx, rx) = channel();
            *s.tx.lock().unwrap() = Some(tx);
            {
                let mut d = s.get();
                d.cfg = Config {
                    welcomed: true,
                    hints: false,
                    ..Config::plain()
                };
                d.cfg.pinned = (0..7).map(|i| format!("a{i}")).collect();
                d.apps = Arc::new(
                    (0..40)
                        .map(|i| App {
                            id: format!("a{i}"),
                            name: format!("Outil {i:02}"),
                            hint: String::new(),
                            exec: format!("a{i}"),
                            icon: String::new(),
                            class: String::new(),
                            terminal: false,
                            acts: vec![("Nouvelle fenêtre".into(), format!("a{i} --new"))],
                        })
                        .collect(),
                );
            }
            let ctx = Context::default();
            let mut b = Banc {
                sh: Shell::new(&ctx, s),
                ctx,
                rx,
                n: 0,
            };
            let near = |key: &str, name: &str, path: Option<&str>| Recent {
                key: key.into(),
                name: name.into(),
                at: Local::now(),
                path: path.map(Into::into),
                dir: false,
            };
            b.images(10, vec![]);
            b.sh.s.get().cmds.push(Cmd::Launcher);
            b.images(60, vec![]);
            // Posés après l'ouverture : la vraie liste de ce PC ne doit pas les remplacer.
            std::thread::sleep(Duration::from_millis(100));
            *b.sh.pieces.launcher.slot.lock().unwrap() = Arc::new(vec![
                near("app:a20", "Outil 20", None),
                near("app:a1", "Outil 01", None),
                near("file:/x/Rapport.odt", "Rapport.odt", Some("/x/Rapport.odt")),
            ]);
            b.images(60, vec![]);
            b
        }
        fn images(&mut self, k: usize, events: Vec<egui::Event>) {
            let mut e = Some(events);
            for _ in 0..k {
                self.n += 1;
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                    time: Some(self.n as f64 / 60.0),
                    focused: true,
                    events: e.take().unwrap_or_default(),
                    ..Default::default()
                };
                let sh = &mut self.sh;
                self.ctx.run_ui(raw, |ui| sh.ui(ui)).textures_delta.clear();
            }
        }
        fn key(&mut self, key: Key, modifiers: Modifiers) {
            self.images(
                3,
                vec![
                    egui::Event::ModifiersChanged(modifiers),
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    },
                ],
            );
            self.images(1, vec![egui::Event::ModifiersChanged(Modifiers::NONE)])
        }
        fn press(&mut self, key: Key) {
            self.key(key, Modifiers::NONE)
        }
        fn write(&mut self, s: &str) {
            self.images(3, vec![egui::Event::Text(s.into())])
        }
        fn l(&self) -> &Launcher {
            &self.sh.pieces.launcher
        }
        fn on(&self) -> What {
            self.l().cells[self.l().sel].1
        }
        fn asked(&self) -> Vec<Action> {
            self.rx
                .try_iter()
                .filter(|a| !matches!(a, Action::Save))
                .collect()
        }
        /// Clic droit au milieu de la case choisie.
        fn menu(&mut self) {
            let r = self.sh.seen(Slot::Bubble);
            let c = self.l().cells[self.l().sel].0;
            let at = r.min + vec2(PAD, HEAD) + c.center().to_vec2();
            let click = |pressed| egui::Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.images(3, vec![egui::Event::PointerMoved(at)]);
            self.images(1, vec![click(true)]);
            self.images(3, vec![click(false)]);
        }
    }
    /// La touche ouvre, la touche referme ; les flèches suivent la grille.
    #[test]
    fn super_ouvre_et_les_fleches_choisissent() {
        let mut b = Banc::new();
        assert!(b.sh.open == Open::Launcher && b.sh.keyboard());
        assert_eq!((b.l().list.len(), b.on()), (7, What::App(0)));
        // Une application épinglée ne revient pas dans les récents, juste en dessous.
        assert_eq!(b.l().near.len(), 2);
        b.press(Key::ArrowRight);
        b.press(Key::ArrowDown);
        assert_eq!(b.on(), What::App(6), "la seule de la deuxième rangée");
        b.press(Key::ArrowDown);
        assert_eq!(b.on(), What::Recent(0));
        b.press(Key::ArrowDown);
        assert!(matches!(b.on(), What::Power(_)));
        b.press(Key::ArrowUp);
        assert!(matches!(b.on(), What::Recent(_)));
        assert!(b.asked().is_empty(), "se déplacer ne lance rien");
        b.sh.s.get().cmds.push(Cmd::Launcher);
        b.images(60, vec![]);
        assert!(b.sh.open == Open::None);
    }
    /// Une souris posée là d'avance ne choisit rien ; dès qu'elle bouge, si.
    #[test]
    fn souris_immobile() {
        let mut b = Banc::new();
        let c = |b: &Banc, i: usize| {
            let r = b.sh.seen(Slot::Bubble);
            r.min + vec2(PAD, HEAD) + b.l().cells[i].0.center().to_vec2()
        };
        let at = c(&b, 4);
        b.sh.set_open(Open::None);
        b.images(60, vec![egui::Event::PointerMoved(at)]);
        b.sh.set_open(Open::Launcher);
        b.images(60, vec![]);
        assert_eq!(b.on(), What::App(0));
        b.images(3, vec![egui::Event::PointerMoved(at + vec2(4.0, 0.0))]);
        assert!(b.on() != What::App(0));
    }
    #[test]
    fn filtrer_puis_ouvrir() {
        let mut b = Banc::new();
        let size = b.sh.panel_size(Open::Launcher);
        b.write("outil 23");
        assert_eq!(b.l().list[0].name, "Outil 23");
        assert_eq!(
            b.sh.panel_size(Open::Launcher),
            size,
            "rien ne bouge pendant qu'on tape"
        );
        b.press(Key::Enter);
        assert!(matches!(&b.asked()[..], [Action::Launch(a)] if a.id == "a23"));
        assert!(b.sh.open == Open::None);
        // Un fichier récent se trouve aussi par son nom.
        b.sh.set_open(Open::Launcher);
        b.images(40, vec![]);
        *b.sh.pieces.launcher.slot.lock().unwrap() = Arc::new(vec![Recent {
            key: "file:/x/Rapport.odt".into(),
            name: "Rapport.odt".into(),
            at: Local::now(),
            path: Some("/x/Rapport.odt".into()),
            dir: false,
        }]);
        b.write("rapp");
        assert_eq!(b.on(), What::Recent(0));
        b.press(Key::Enter);
        assert!(matches!(&b.asked()[..], [Action::Open(p)] if p.ends_with("Rapport.odt")));
    }
    /// Sans réponse ici, la frappe passe à la recherche, qui sait calculer.
    #[test]
    fn sans_reponse_la_recherche_prend_la_suite() {
        let mut b = Banc::new();
        b.write("12*12");
        assert_eq!(b.on(), What::Everywhere);
        b.press(Key::Enter);
        b.images(5, vec![]);
        assert!(b.sh.open == Open::Search);
        assert!(b.asked().is_empty());
    }
    /// Échap recule d'un pas : le menu, la frappe, la page, puis le lanceur.
    #[test]
    fn echap_recule_d_un_pas() {
        let mut b = Banc::new();
        b.press(Key::ArrowLeft);
        assert_eq!(b.on(), What::All(true));
        b.press(Key::Enter);
        assert!(b.l().all && b.l().list.len() == 40);
        for _ in 0..6 {
            b.press(Key::ArrowDown)
        }
        assert!(b.l().scroll > 0.0, "la grille suit la case choisie");
        b.write("outil");
        assert_eq!(b.l().scroll, 0.0);
        b.menu();
        assert!(b.l().menu.is_some());
        b.press(Key::Escape);
        assert!(b.l().menu.is_none() && b.l().pick.q == "outil");
        b.press(Key::Escape);
        assert!(b.l().pick.q.is_empty() && b.l().all);
        b.press(Key::Escape);
        assert!(!b.l().all && b.sh.open == Open::Launcher);
        b.press(Key::Escape);
        assert!(b.sh.open == Open::None && b.asked().is_empty());
    }
    #[test]
    fn epingler_au_clavier_et_au_clic_droit() {
        let mut b = Banc::new();
        b.write("outil 31");
        b.key(Key::Enter, Modifiers::CTRL);
        assert!(b.sh.s.get().cfg.pinned.contains(&"a31".into()));
        b.menu();
        assert_eq!(b.l().menu.as_ref().unwrap().rows.len(), 3);
        b.press(Key::ArrowDown);
        b.press(Key::Enter);
        assert!(b.l().menu.is_none() && b.sh.open == Open::Launcher);
        assert!(!b.sh.s.get().cfg.pinned.contains(&"a31".into()));
        // La dernière ligne est l'action propre à l'application.
        b.menu();
        b.press(Key::ArrowUp);
        b.press(Key::Enter);
        assert!(matches!(&b.asked()[..], [Action::Launch(a)] if a.exec == "a31 --new"));
    }
    /// Lu, jamais pressé : ces cases agissent sur la vraie machine.
    #[test]
    fn eteindre_demande_toujours() {
        assert!(matches!(power(0), (Action::Lock, false)));
        assert!(matches!(power(1), (Action::Suspend, false)));
        for i in [2, 3] {
            let (Action::Power(n), ask) = power(i) else {
                panic!()
            };
            assert!(n.starts_with("prompt") != ask, "{n}");
        }
    }
    #[test]
    fn quand() {
        use chrono::TimeZone;
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        let now = at(28, 13, 0);
        for (t, s) in [
            (at(28, 13, 0), "À l'instant"),
            (at(28, 12, 48), "Il y a 12 min"),
            (at(28, 9, 0), "Il y a 4 h"),
            (at(27, 22, 5), "Hier à 22:05"),
            (at(25, 9, 0), "Il y a 3 jours"),
            (at(2, 9, 0), "Le 02/12/2026"),
        ] {
            assert_eq!(ago(now, t), s)
        }
    }
}
