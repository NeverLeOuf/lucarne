//! Aperçus au survol, et la forme de l'encoche.
use super::*;

#[derive(Default)]
pub(super) struct Peek {
    /// Icône survolée pendant cette image : clé, texte de l'étiquette, centre x.
    pub hover: Option<(String, String, f32)>,
    wait: Option<(String, f64)>,
    leave: Option<f64>,
    cur: Option<(String, String, f32)>,
    last: Option<(String, String, f32)>,
    rect: Option<SpringRect>,
    a: f32,
    /// L'aperçu montré est celui d'une application, pas une simple étiquette.
    app: bool,
    pub block: bool,
    asked: f64,
    /// Bord d'où sort l'aperçu.
    pub low: bool,
    tex: std::collections::HashMap<String, (u64, TextureHandle)>,
    /// Un texte trop long pour sa place, survolé pendant cette image : il se lit en entier à côté.
    pub tip: Option<Whole>,
    told: Option<(Whole, f64, f32, Rect)>, // celui qu'on montre, depuis quand, son fondu, où
}
/// Un texte à lire en entier, et ce qui le porte.
#[derive(Clone, PartialEq)]
pub(super) struct Whole {
    text: String,
    by: Rect,
    aside: bool,
}
impl Whole {
    /// À côté de sa ligne, hors du panneau : les lignes voisines restent visibles.
    pub fn aside(s: impl AsRef<str>, by: Rect) -> Whole {
        Whole {
            text: brief(s.as_ref()),
            by,
            aside: true,
        }
    }
    pub fn under(s: impl AsRef<str>, by: Rect) -> Whole {
        Whole {
            text: brief(s.as_ref()),
            by,
            aside: false,
        }
    }
}
/// Le début d'un texte : assez pour le reconnaître, sans parcourir une copie d'un mégaoctet à chaque image.
fn brief(s: &str) -> String {
    const LINES: usize = 10;
    const CHARS: usize = 480;
    let s = s.trim_matches(['\n', '\r']).trim_end();
    let end = s.char_indices().nth(CHARS).map_or(s.len(), |c| c.0);
    let cut = &s[..end];
    let to = cut
        .match_indices('\n')
        .nth(LINES - 1)
        .map_or(cut.len(), |c| c.0);
    let mut o = cut[..to].trim_end().replace('\t', "    ").replace('\r', "");
    if to < s.len() {
        o.push('…')
    }
    o
}
impl Peek {
    /// Où le texte entier est peint.
    pub fn told(&self) -> Option<Rect> {
        self.told.as_ref().filter(|t| t.2 > 0.0).map(|t| t.3)
    }
    pub fn on(&self) -> bool {
        self.cur.is_some()
    }
    pub fn visible(&self) -> bool {
        self.a > 0.0
    }
    /// Où l'aperçu reçoit la souris : plus nulle part dès qu'il se referme.
    pub fn area(&self) -> Option<Rect> {
        self.rect.filter(|_| self.cur.is_some()).map(|r| r.rect())
    }
    /// Où l'aperçu est peint, fondu de sortie compris.
    pub fn painted(&self) -> Option<Rect> {
        self.rect.map(|r| r.rect())
    }
    /// Un clic a répondu : l'aperçu attend que la souris reparte pour revenir.
    pub fn dismiss(&mut self) {
        self.cur = None;
        self.wait = None;
        self.block = true
    }
    /// Dernière miniature connue d'une fenêtre.
    pub fn thumb(&mut self, ctx: &Context, id: &str, s: &S) -> Option<TextureHandle> {
        let d = s.get();
        if let Some((n, i)) = d.shots.get(id)
            && self.tex.get(id).is_none_or(|t| t.0 != *n)
        {
            let i = i.clone();
            let n = *n;
            drop(d);
            match self.tex.get_mut(id) {
                Some(t) => {
                    t.0 = n;
                    t.1.set(i, TextureOptions::LINEAR)
                }
                None => {
                    self.tex.insert(
                        id.into(),
                        (
                            n,
                            ctx.load_texture(format!("fenetre {id}"), i, TextureOptions::LINEAR),
                        ),
                    );
                }
            }
        }
        self.tex.get(id).map(|t| t.1.clone())
    }
    /// Demande des miniatures fraîches, au plus une fois par `every` secondes.
    pub fn ask_thumbs(&mut self, ctx: &Context, wins: &[Win], every: f64, s: &S) {
        if !cfg!(target_os = "linux") || wins.is_empty() {
            return;
        }
        let t = ctx.input(|i| i.time);
        if t - self.asked >= every && !std::mem::replace(&mut s.get().shooting, true) {
            self.asked = t;
            s.act(Action::Shots(wins.iter().map(|w| w.id.clone()).collect()));
        }
        ctx.request_repaint_after_secs(every as f32);
    }
    /// Plus rien à montrer : les images des fenêtres visibles seront reprises au prochain survol. Celles qu'on ne voit
    /// pas (réduites, autre bureau) ne se laissent plus photographier : la dernière connue reste.
    pub fn rest(&mut self, s: &S, v: &View) {
        let keep = |id: &String| v.windows.iter().any(|w| w.id == *id && w.area.is_none());
        self.tex.retain(|k, _| keep(k));
        s.get().shots.retain(|k, _| keep(k));
    }
    fn forget_thumbs(&mut self, s: &S, v: &View) {
        let live: std::collections::HashSet<&String> = v.windows.iter().map(|w| &w.id).collect();
        self.tex.retain(|k, _| live.contains(k));
        s.get().shots.retain(|k, _| live.contains(k));
    }
}
const CARD: Vec2 = vec2(208.0, 158.0);

/// Image d'une fenêtre dans un cadre, ou l'icône de l'application en attendant.
pub(super) fn window_card(ui: &Ui, q: Rect, w: &Win, icon_key: &str, name: &str, cx: &mut Cx) {
    let (p, t) = (ui.painter().clone(), cx.t);
    rr(&p, q, R_CTRL, t.surface);
    if let Some(x) = cx.peek.thumb(ui.ctx(), &w.id, cx.look.s) {
        let s = x.resolution_vec2();
        let k = (q.width() / s.x).min(q.height() / s.y);
        let r = Rect::from_center_size(q.center(), s * k);
        egui::Image::new((x.id(), r.size()))
            .corner_radius(R_CTRL as u8)
            .paint_at(ui, r);
        app_icon(
            &p,
            Rect::from_center_size(q.left_bottom() + vec2(16.0, -14.0), Vec2::splat(22.0)),
            cx.img,
            icon_key,
            name,
            &t,
        );
    } else {
        app_icon(
            &p,
            Rect::from_center_size(q.center(), Vec2::splat(44.0)),
            cx.img,
            icon_key,
            name,
            &t,
        );
    }
}

impl Shell {
    /// Le texte entier de ce qu'on survole. Il ne reçoit pas la souris : passer dessous vise toujours ce qu'on voit derrière.
    pub(super) fn whole_ui(&mut self, root: &mut Ui) {
        const WAIT: f64 = 0.35;
        let ctx = root.ctx().clone();
        let (t, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.05)));
        let tip = self.peek.tip.take();
        let mut told = match (self.peek.told.take(), tip.clone()) {
            // D'une ligne à l'autre, le texte suit sans refaire attendre.
            (Some(o), Some(n)) if o.0 != n && o.2 > 0.0 => (n, o.1, o.2, o.3),
            (Some(o), Some(n)) if o.0 != n => (n, t, 0.0, Rect::NOTHING),
            (Some(o), _) => o,
            (None, Some(n)) => (n, t, 0.0, Rect::NOTHING),
            (None, None) => return,
        };
        let on = tip.is_some() && t - told.1 > WAIT;
        if tip.is_none() && told.2 <= 0.0 {
            return;
        }
        told.2 = if pace().kind == Motion::Off {
            on as u8 as f32
        } else {
            (told.2 + if on { dt / 0.12 } else { -dt / 0.10 }).clamp(0.0, 1.0)
        };
        if told.2 > 0.0 {
            let skin = self.t;
            let p = root.painter().clone();
            let g = p.layout(told.0.text.clone(), regular(13.0), skin.text, 360.0);
            let (size, by) = (g.size() + vec2(24.0, 20.0), told.0.by);
            let screen = ctx.viewport_rect().shrink(8.0);
            let at = if told.0.aside && by.right() + 24.0 + size.x <= screen.right() {
                pos2(by.right() + 24.0, by.center().y - size.y / 2.0)
            } else if told.0.aside && by.left() - 24.0 - size.x >= screen.left() {
                pos2(by.left() - 24.0 - size.x, by.center().y - size.y / 2.0)
            } else if by.bottom() + 8.0 + size.y <= screen.bottom() {
                pos2(by.center().x - size.x / 2.0, by.bottom() + 8.0)
            } else {
                pos2(by.center().x - size.x / 2.0, by.top() - 8.0 - size.y)
            };
            let most = (screen.max - size).max(screen.min);
            told.3 = Rect::from_min_size(at.clamp(screen.min, most), size);
            let mut u = root.new_child(UiBuilder::new().max_rect(told.3).id_salt("en entier"));
            u.set_opacity(told.2);
            let p = u.painter().clone();
            self.plate(&p, told.3, R_CARD, &skin, 0.4);
            p.galley(told.3.min + vec2(12.0, 10.0), g, skin.text);
        }
        if on && told.2 < 1.0 || !on && told.2 > 0.0 {
            ctx.request_repaint()
        } else if !on {
            ctx.request_repaint_after_secs((WAIT - (t - told.1)).max(0.02) as f32)
        }
        self.peek.told = Some(told)
    }
    pub(super) fn peek_ui(&mut self, root: &mut Ui, dock: &[DockItem]) {
        let ctx = root.ctx().clone();
        let (t, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.05)));
        let hover = self.peek.hover.take();
        // L'aperçu sort du bord où se trouve ce qu'on survole ; changer de bord le fait repartir de zéro.
        if let Some((k, ..)) = &hover {
            let low = self.low(if k.starts_with("etat ") || k.starts_with("zone ") {
                Slot::Status
            } else if k.starts_with("widget ") {
                Slot::Meters
            } else {
                Slot::Dock
            });
            if low != self.peek.low {
                self.peek.low = low;
                self.peek.cur = None;
                self.peek.rect = None;
                self.peek.a = 0.0
            }
        }
        let low = self.peek.low;
        let mouse = ctx.input(|i| i.pointer.hover_pos());
        // Le passage entre l'icône et l'aperçu compte comme dessus.
        let over = self.peek.area().is_some_and(|r| {
            mouse.is_some_and(|m| {
                self.on(r.with_min_y(self.band(low) - 8.0), low)
                    .expand2(vec2(6.0, 4.0))
                    .contains(m)
            })
        });
        if self.open != Open::None || self.vis[self.side(low)].hidden {
            self.peek.cur = None;
            self.peek.wait = None
        } else if let Some(h) = hover {
            self.peek.leave = None;
            if self.peek.block {
            } else if self.peek.on() {
                self.peek.cur = Some(h)
            } else {
                let since = match &self.peek.wait {
                    Some((k, s)) if *k == h.0 => *s,
                    _ => {
                        self.peek.wait = Some((h.0.clone(), t));
                        t
                    }
                };
                if t - since > 0.3 {
                    self.peek.cur = Some(h);
                    self.peek.asked = -10.0
                } else {
                    ctx.request_repaint_after_secs(0.05)
                }
            }
        } else {
            self.peek.wait = None;
            self.peek.block = false;
            if over {
                self.peek.leave = None
            } else if self.peek.on() {
                let s = *self.peek.leave.get_or_insert(t);
                if t - s > 0.18 {
                    self.peek.cur = None
                } else {
                    ctx.request_repaint_after_secs(0.04)
                }
            }
        }
        // L'application vient de se fermer : son aperçu n'a plus rien à montrer.
        if self.peek.app
            && self.peek.cur.as_ref().is_some_and(|c| {
                self.peek.last.as_ref().is_some_and(|l| l.0 == c.0)
                    && !dock.iter().any(|d| d.id() == c.0)
            })
        {
            self.peek.cur = None
        }
        let on = self.peek.cur.is_some();
        self.peek.a = (self.peek.a + if on { dt / 0.12 } else { -dt / 0.10 }).clamp(0.0, 1.0);
        if on {
            self.peek.last = self.peek.cur.clone()
        }
        if self.peek.a <= 0.0 {
            if self.peek.rect.take().is_some() {
                self.peek.forget_thumbs(&self.s, &self.v)
            }
            return;
        }
        if self.peek.a < 1.0 {
            ctx.request_repaint()
        }
        let Some((key, label, x)) = self.peek.last.clone() else {
            return;
        };
        let it = dock.iter().find(|d| d.id() == key);
        if on {
            self.peek.app = it.is_some()
        }
        let wins: Vec<Win> = it.map_or(vec![], |i| i.wins.iter().take(5).cloned().collect());
        // Première ligne : ce que c'est. Deuxième : ce qu'on peut en faire.
        let (label, hint) = label
            .split_once('\n')
            .map_or((label.clone(), String::new()), |(a, b)| {
                (a.to_owned(), b.to_owned())
            });
        let snd = it
            .map(|i| self.v.sound(i))
            .filter(|v| !v.is_empty())
            .map(|v| {
                (
                    v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
                    v.iter().map(|s| s.vol).fold(0.0, f32::max),
                    v.iter().all(|s| s.muted),
                )
            });
        let sh = if snd.is_some() { 44.0 } else { 0.0 };
        let tw = width(root.painter(), &label, semi(13.0)).max(width(
            root.painter(),
            &hint,
            regular(12.0),
        ));
        let hh = if hint.is_empty() { 0.0 } else { 18.0 };
        let size = if wins.is_empty() {
            vec2(
                (tw + 32.0).max(if sh > 0.0 { 240.0 } else { 0.0 }),
                34.0 + hh + sh,
            )
        } else {
            vec2(
                (wins.len() as f32 * (CARD.x + 8.0) + 12.0)
                    .max(tw + 36.0)
                    .max(if sh > 0.0 { 260.0 } else { 0.0 }),
                CARD.y + 38.0 + sh + if hint.is_empty() { 0.0 } else { 24.0 },
            )
        };
        let sw = ctx.viewport_rect().width();
        let want = Rect::from_min_size(
            pos2(
                (x - size.x / 2.0).clamp(M, (sw - M - size.x).max(M)),
                self.band(low) + 4.0,
            ),
            size,
        );
        let r = {
            let s = self
                .peek
                .rect
                .get_or_insert_with(|| SpringRect::new(want.translate(vec2(0.0, -10.0))));
            s.to(want);
            s.step(dt);
            if !s.done() {
                ctx.request_repaint()
            }
            s.rect()
        };
        let r = self.on(r, low);
        let th = self.t;
        let mut u = root.new_child(UiBuilder::new().max_rect(r).id_salt("apercu"));
        u.set_opacity(self.peek.a);
        // Il s'efface : un clic à cet endroit ne vise plus ses boutons.
        if !on {
            u.disable()
        }
        let pn = u.painter().clone();
        self.plate(&pn, r, if wins.is_empty() { 15.0 } else { 20.0 }, &th, 0.4);
        u.set_clip_rect(r.shrink(1.0));
        if let Some((ids, vol, muted)) = snd {
            let y = if wins.is_empty() {
                r.top() + 34.0 + hh
            } else {
                r.top() + 34.0 + CARD.y
            };
            self.lend(|_, cx| {
                sound::stream_row(
                    &mut u,
                    Rect::from_min_size(pos2(r.left() + 12.0, y), vec2(r.width() - 24.0, 34.0)),
                    ids,
                    vol,
                    muted,
                    "apercu",
                    cx,
                )
            });
        }
        if wins.is_empty() {
            text(
                u.painter(),
                pos2(r.center().x, r.top() + 17.0),
                Align2::CENTER_CENTER,
                &label,
                semi(13.0),
                th.text,
            );
            if !hint.is_empty() {
                text(
                    u.painter(),
                    pos2(r.center().x, r.top() + 37.0),
                    Align2::CENTER_CENTER,
                    &hint,
                    regular(12.0),
                    th.dim,
                );
            }
            return;
        }
        if !hint.is_empty() {
            text(
                u.painter(),
                pos2(r.center().x, r.bottom() - 15.0),
                Align2::CENTER_CENTER,
                &hint,
                regular(12.0),
                th.dim,
            );
        }
        if on {
            self.peek.ask_thumbs(&ctx, &wins, 0.9, &self.s)
        }
        let Some(it) = it else { return };
        let ik = it.icon_key();
        text_clip(
            u.painter(),
            r.min + vec2(18.0, 18.0),
            Align2::LEFT_CENTER,
            &label,
            semi(13.0),
            th.text,
            r.width() - 36.0,
        );
        for (i, w) in wins.iter().enumerate() {
            let q = Rect::from_min_size(r.min + vec2(10.0 + i as f32 * (CARD.x + 8.0), 32.0), CARD);
            let (resp, h) = hot(&u, q, ("vignette", &w.id));
            rr(
                u.painter(),
                q,
                R_CARD,
                th.raised
                    .gamma_multiply(h.max(if w.active { 0.55 } else { 0.0 })),
            );
            self.lend(|_, cx| {
                window_card(
                    &u,
                    Rect::from_min_size(q.min + vec2(6.0, 6.0), vec2(CARD.x - 12.0, 120.0)),
                    w,
                    &ik,
                    &it.name,
                    cx,
                )
            });
            text_clip(
                u.painter(),
                pos2(q.left() + 8.0, q.bottom() - 15.0),
                Align2::LEFT_CENTER,
                &w.title,
                regular(12.0),
                th.text,
                CARD.x - 20.0,
            );
            let x = pos2(q.right() - 18.0, q.top() + 18.0);
            let near = mouse.is_some_and(|m| q.contains(m));
            if near {
                u.painter().circle_filled(x, 12.0, th.bg);
                if icon_btn(&u, x, 11.0, ic::X, &th, ("fermer vignette", &w.id)).clicked() {
                    self.s.act(Action::CloseWin(w.id.clone()));
                    continue;
                }
            }
            if resp.clicked() {
                self.s.act(Action::Focus(w.id.clone()));
                self.peek.dismiss()
            }
            if resp.middle_clicked() {
                self.s.act(Action::CloseWin(w.id.clone()))
            }
        }
    }

    // ---------- menus de la barre ----------
    pub(super) fn open_menu(&mut self, id: &str) {
        let Some(i) = self.v.tray.iter().find(|i| i.id == id).cloned() else {
            return;
        };
        if i.menu.is_empty() {
            self.s.act(Action::Tray(i.id, "ContextMenu"));
            return;
        }
        self.pieces.tray.app = None;
        self.pieces.tray.first = 0;
        self.show_menu(i);
        self.set_open(Open::Tray);
    }
    fn show_menu(&mut self, i: Tray) {
        self.s.get().menu = None;
        self.v.menu = None;
        self.pieces.tray.path.clear();
        self.pieces.tray.id = i.id.clone();
        self.s.act(Action::TrayMenu(i.id, i.menu));
    }
    /// Menu de l'application au premier plan ; à défaut, son panneau habituel, pour que le nom ne soit jamais muet.
    /// `at` : celui de ses menus dont on a pris le titre dans la barre.
    pub(super) fn open_front(&mut self, at: Option<i32>) {
        let was = self.scene().menu;
        let item = at;
        let want = at.map_or(Word::Front, Word::Menu);
        // Du titre au titre voisin : le même menu glisse, sans se refermer ni redemander ce qu'on a déjà.
        if was.is_some() && was != Some(want) && self.open == Open::Tray {
            (self.pieces.tray.path, self.pieces.tray.first) =
                (at.into_iter().collect(), at.iter().count());
            return;
        }
        self.set_open(Open::None);
        if was.is_some() {
            return;
        }
        let Some(w) = self
            .v
            .windows
            .iter()
            .find(|w| w.id == self.v.front)
            .cloned()
        else {
            return;
        };
        let app = find_app(&self.v.apps, &w.app).cloned();
        let at = self
            .s
            .get()
            .app_menus
            .get(w.id.trim_matches(['{', '}']))
            .cloned();
        let Some((dest, path)) = at else {
            self.pieces.app.key = app.map_or(w.app, |a| a.id);
            self.pieces.app.top = true;
            self.set_open(Open::App);
            return;
        };
        let i = Tray {
            id: format!("{dest}{path}"),
            name: self.v.front_name().unwrap_or_default(),
            icon: format!("icon:{}", app.map_or(w.app, |a| a.icon)),
            menu: path,
            ..Default::default()
        };
        self.show_menu(i.clone());
        self.pieces.tray.app = Some(i);
        (self.pieces.tray.path, self.pieces.tray.first) =
            (item.into_iter().collect(), item.iter().count());
        self.set_open(Open::Tray);
    }
}

/// Molette par crans : -1, 0 ou 1, avec cumul pour les pavés tactiles.
pub(super) fn notch(ui: &Ui) -> i32 {
    let d = ui.input(|i| i.smooth_scroll_delta().y);
    if d == 0.0 {
        return 0;
    }
    let id = Id::unique("crans");
    let (acc, at) = ui
        .data(|x| x.get_temp::<(f32, f64)>(id))
        .unwrap_or((0.0, -1.0));
    let t = ui.input(|i| i.time);
    let acc = if t - at > 0.4 { d } else { acc + d };
    let k = if acc.abs() >= 28.0 {
        acc.signum() as i32
    } else {
        0
    };
    ui.data_mut(|x| x.insert_temp(id, (acc - 45.0 * k as f32, t)));
    k
}

/// Encoche : soudée au bord, avec deux congés qui la fondent dans l'écran.
/// Rayon des deux arrondis qui soudent l'encoche au bord.
pub(crate) const EAR: f32 = 11.0;
pub(super) fn notch_shape(
    p: &Painter,
    r: Rect,
    radius: f32,
    c: Color32,
    shadow: Color32,
    bottom: bool,
) {
    let cr = |a: u8| {
        if bottom {
            CornerRadius {
                nw: a,
                ne: a,
                sw: 0,
                se: 0,
            }
        } else {
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: a,
                se: a,
            }
        }
    };
    let rad = cr(radius.min(r.height() / 2.0) as u8);
    p.add(
        epaint::Shadow {
            offset: [0, if bottom { -3 } else { 3 }],
            blur: (10.0 + r.height() * 0.06).min(34.0) as u8,
            spread: 0,
            color: shadow,
        }
        .as_shape(r, rad),
    );
    p.rect_filled(r, rad, c);
    const E: f32 = EAR;
    let (edge, s) = if bottom {
        (r.bottom(), -1.0)
    } else {
        (r.top(), 1.0)
    };
    for (x, d) in [(r.left(), -1.0f32), (r.right(), 1.0)] {
        // Dépolie, elle ne supporte aucun recouvrement : il se verrait comme un trait clair.
        let corner = pos2(if c.a() > 242 { x - d * 0.5 } else { x }, edge);
        let o = pos2(x + d * E, edge + s * E);
        let arc: Vec<Pos2> = (0..=10)
            .map(|i| {
                let a = i as f32 / 10.0 * std::f32::consts::FRAC_PI_2;
                o + vec2(-d * a.cos() * E, -s * a.sin() * E)
            })
            .collect();
        let mut m = Mesh::default();
        m.colored_vertex(corner, c);
        for q in &arc {
            m.colored_vertex(*q, c)
        }
        for i in 1..arc.len() as u32 {
            m.add_triangle(0, i, i + 1)
        }
        p.add(m);
        p.add(Shape::line(arc, Stroke::new(0.8, c)));
    }
}
