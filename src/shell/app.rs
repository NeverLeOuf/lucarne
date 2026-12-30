//! Clic droit sur une application : ses fenêtres, son volume, ses actions, ses fichiers récents.
use super::*;

type Recents = Arc<std::sync::Mutex<Vec<std::path::PathBuf>>>;
#[derive(Default)]
pub(super) struct AppMenu {
    pub key: String,
    pub top: bool, // appelé depuis son nom, en haut de l'écran
    recents: Recents,
}
impl AppMenu {
    fn item(&self, v: &View) -> Option<DockItem> {
        v.dock().into_iter().find(|i| i.key == self.key)
    }
    /// « Bureau 1 2 3 » : y envoyer la fenêtre, sans la suivre.
    fn send_row(ui: &mut Ui, r: Rect, win: &Win, cx: &Look) {
        let t = cx.t;
        let n = cx.v.desks.len().min(8);
        text(
            ui.painter(),
            pos2(r.left() + 6.0, r.center().y),
            Align2::LEFT_CENTER,
            "Bureau",
            semi(12.0),
            t.dim,
        );
        let bw = ((r.width() - 64.0) / n as f32).min(48.0);
        for (i, (id, ..)) in cx.v.desks.clone().iter().enumerate().take(n) {
            let on = win.desks.contains(id);
            let q = Rect::from_min_size(
                pos2(r.left() + 64.0 + i as f32 * bw, r.top()),
                vec2(bw - 6.0, r.height()),
            );
            let (resp, h) = hot(ui, q, ("envoyer", id));
            rr(
                ui.painter(),
                q,
                R_CTRL,
                if on {
                    t.fill
                } else {
                    t.surface.lerp_to_gamma(t.raised, h)
                },
            );
            text(
                ui.painter(),
                q.center(),
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                semi(13.0),
                if on { t.on_accent } else { t.text },
            );
            if resp.clicked() && !on {
                cx.s.act(Action::DeskMove(win.id.clone(), id.clone()));
                cx.s.toast(format!("Fenêtre envoyée sur le bureau {}", i + 1))
            }
        }
    }
    /// Sa hauteur entière.
    fn tall(&self, cx: &Look) -> f32 {
        let i = self.item(cx.v);
        let n = i.as_ref().map_or(0, |i| i.wins.len().min(8)) as f32;
        let snap = if n > 0.0 && cfg!(target_os = "linux") {
            78.0 + if cx.v.desks.len() > 1 { 44.0 } else { 0.0 }
        } else {
            0.0
        };
        let list = |n: usize| if n > 0 { 28.0 + n as f32 * 34.0 } else { 0.0 };
        let acts = i
            .as_ref()
            .and_then(|i| i.app.as_ref())
            .map_or(0, |a| a.acts.len().min(5));
        58.0 + n * 40.0
            + snap
            + if i.as_ref().is_some_and(|i| !cx.v.sound(i).is_empty()) {
                50.0
            } else {
                0.0
            }
            + list(acts)
            + list(self.recents.lock().unwrap_or_else(|e| e.into_inner()).len())
            + if i
                .as_ref()
                .is_some_and(|i| i.app.is_some() || i.wins.len() > 1)
            {
                52.0
            } else {
                6.0
            }
    }
    fn rows(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let Some(it) = self.item(cx.v) else {
            if cx.open == Open::App {
                cx.go(Open::None)
            }
            return;
        };
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 14.0, r.width() - 28.0);
        app_icon(
            &p,
            Rect::from_center_size(r.min + vec2(32.0, 31.0), Vec2::splat(30.0)),
            cx.img,
            &it.icon_key(),
            &it.name,
            &t,
        );
        text_clip(
            &p,
            r.min + vec2(56.0, 31.0),
            Align2::LEFT_CENTER,
            &it.name,
            semi(15.0),
            t.text,
            w - 50.0,
        );
        let mut y = r.top() + 58.0;
        let (base, mut row) = (ui.opacity(), 0);
        for x in it.wins.iter().take(8) {
            let (q, p) = cx.rise(
                ui,
                base,
                Rect::from_min_size(pos2(l, y), vec2(w, 36.0)),
                row,
            );
            row += 1;
            let (resp, h) = hot(ui, q.with_max_x(q.right() - 36.0), ("fen", &x.id));
            rr(&p, q, R_CTRL, t.surface.lerp_to_gamma(t.raised, h));
            if x.active {
                rr(
                    &p,
                    Rect::from_min_size(q.min + vec2(5.0, 10.0), vec2(3.0, 16.0)),
                    FULL,
                    t.accent,
                )
            }
            text_clip(
                &p,
                pos2(q.left() + 16.0, q.center().y),
                Align2::LEFT_CENTER,
                &x.title,
                regular(13.0),
                t.text,
                w - 60.0,
            );
            if icon_btn(
                ui,
                pos2(q.right() - 18.0, q.center().y),
                12.0,
                ic::X,
                &t,
                ("fermer", &x.id),
            )
            .clicked()
            {
                cx.s.act(Action::CloseWin(x.id.clone()))
            }
            if resp.clicked() {
                cx.s.act(Action::Focus(x.id.clone()));
                cx.go(Open::None)
            }
            y += 40.0;
        }
        // Ranger la fenêtre sans chercher le raccourci.
        if let Some(x) = it
            .wins
            .iter()
            .find(|w| w.active)
            .or(it.wins.first())
            .filter(|_| cfg!(target_os = "linux"))
        {
            let acts = [
                (ic::ARROW_LEFT, "Gauche", "Window Quick Tile Left"),
                (ic::CORNERS_OUT, "Agrandir", "Window Maximize"),
                (ic::ARROW_RIGHT, "Droite", "Window Quick Tile Right"),
                (ic::ARROW_LINE_UP, "Devant", "Window Above Other Windows"),
            ];
            let bw = (w + 10.0) / acts.len() as f32 - 10.0;
            for (i, (g, name, act)) in acts.into_iter().enumerate() {
                let (mut q, p) = cx.rise(
                    ui,
                    base,
                    Rect::from_min_size(pos2(l + i as f32 * (bw + 10.0), y + 6.0), vec2(bw, 58.0)),
                    row + i,
                );
                let (resp, h) = tap(ui, &mut q, ("ranger", i));
                rr(&p, q, R_CARD, t.surface.lerp_to_gamma(t.raised, h));
                text(
                    &p,
                    q.center() - vec2(0.0, 9.0),
                    Align2::CENTER_CENTER,
                    g,
                    icon(18.0),
                    t.text,
                );
                text(
                    &p,
                    q.center() + vec2(0.0, 14.0),
                    Align2::CENTER_CENTER,
                    name,
                    regular(12.0),
                    t.dim,
                );
                if resp.clicked() {
                    cx.go(Open::None);
                    cx.s.act(Action::Focus(x.id.clone()));
                    cx.s.act(Action::Kwin(act))
                }
            }
            row += 3;
            y += 78.0;
            if cx.v.desks.len() > 1 {
                Self::send_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 32.0)), x, cx);
                y += 44.0
            }
        }
        let (ids, vol, muted) = {
            let v = cx.v.sound(&it);
            (
                v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
                v.iter().map(|s| s.vol).fold(0.0, f32::max),
                v.iter().all(|s| s.muted),
            )
        };
        if !ids.is_empty() {
            sound::stream_row(
                ui,
                Rect::from_min_size(pos2(l, y), vec2(w, 40.0)),
                ids,
                vol,
                muted,
                "app",
                cx,
            );
            y += 50.0
        }
        // Actions de l'application, puis ses derniers fichiers.
        let acts: Vec<(String, App)> = it
            .app
            .iter()
            .flat_map(|a| {
                a.acts.iter().take(5).map(|(n, e)| {
                    (
                        n.clone(),
                        App {
                            exec: e.clone(),
                            ..a.clone()
                        },
                    )
                })
            })
            .collect();
        let files: Vec<(String, App)> = it
            .app
            .iter()
            .flat_map(|a| {
                self.recents
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|f| {
                        (
                            f.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                            a.with_files(std::slice::from_ref(f)),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        for (title, list, g) in [
            ("Actions", acts, ic::ARROW_SQUARE_OUT),
            ("Récents", files, ic::FILE_TEXT),
        ] {
            if list.is_empty() {
                continue;
            }
            let (q, p) = cx.rise(
                ui,
                base,
                Rect::from_min_size(pos2(l, y), vec2(w, 28.0)),
                row,
            );
            text(
                &p,
                pos2(q.left() + 6.0, q.center().y),
                Align2::LEFT_CENTER,
                title,
                semi(12.0),
                t.dim,
            );
            y += 28.0;
            for (i, (name, a)) in list.into_iter().enumerate() {
                row += 1;
                let (q, p) = cx.rise(
                    ui,
                    base,
                    Rect::from_min_size(pos2(l, y), vec2(w, 32.0)),
                    row,
                );
                let (resp, h) = hot(ui, q, (title, i));
                rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
                text(
                    &p,
                    pos2(q.left() + 18.0, q.center().y),
                    Align2::CENTER_CENTER,
                    g,
                    icon(14.0),
                    t.accent,
                );
                text_clip(
                    &p,
                    pos2(q.left() + 36.0 + 3.0 * h, q.center().y),
                    Align2::LEFT_CENTER,
                    &name,
                    regular(13.0),
                    t.text,
                    w - 50.0,
                );
                if resp.clicked() {
                    cx.s.act(Action::Launch(Box::new(a)));
                    cx.go(Open::None)
                }
                y += 34.0;
            }
        }
        ui.set_opacity(base);
        let pinned = cx.v.cfg.pinned.contains(&it.key);
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(pos2(l, y + 4.0), vec2(w, 34.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        u.spacing_mut().item_spacing.x = 8.0;
        if let Some(a) = &it.app {
            if button(
                &mut u,
                ic::PLUS,
                if it.wins.is_empty() {
                    "Ouvrir"
                } else {
                    "Nouvelle"
                },
                false,
                &t,
            )
            .clicked()
            {
                cx.s.act(Action::Launch(Box::new(a.clone())));
                cx.go(Open::None)
            }
            if button(
                &mut u,
                ic::PUSH_PIN,
                if pinned { "Retirer" } else { "Épingler" },
                pinned,
                &t,
            )
            .clicked()
            {
                cx.pin(&a.id.clone());
                if it.wins.is_empty() {
                    cx.go(Open::None)
                }
            }
        }
        if it.wins.len() > 1 && button(&mut u, ic::X, "Tout fermer", false, &t).clicked() {
            for w in &it.wins {
                cx.s.act(Action::CloseWin(w.id.clone()))
            }
            cx.go(Open::None)
        }
    }
}
impl Panel for AppMenu {
    fn from(&self) -> Option<Slot> {
        self.top.then_some(Slot::Meters)
    }
    fn size(&self, cx: &Look) -> Vec2 {
        // Sur un petit écran, le menu défile au lieu de cacher ses boutons.
        let room = cx.high - 2.0 * cx.band - BACK;
        vec2(360.0, self.tall(cx).min(room))
    }
    fn open(&mut self, cx: &mut Cx) {
        // Lus à part : un gros historique ou un disque réseau muet ne figent rien. Un nouveau panneau, un nouveau casier.
        self.recents = Default::default();
        if let Some(a) = self.item(cx.v).and_then(|i| i.app) {
            let (s, slot) = (cx.s.clone(), self.recents.clone());
            spawn("recents", move || {
                let v = crate::sys::recents(&a);
                if !v.is_empty() {
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = v;
                    s.update(|_| true)
                }
            });
        }
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let tall = self.tall(cx);
        if tall <= r.height() + 0.5 {
            return self.rows(ui, r, cx);
        }
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(r)
                .id_salt(("menu-app", &self.key)),
        );
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                let (q, _) = ui.allocate_exact_size(vec2(r.width(), tall), Sense::hover());
                self.rows(ui, q, cx)
            });
    }
}
