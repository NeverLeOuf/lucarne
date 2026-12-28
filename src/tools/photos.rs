//! Photos : navigation instantanée (voisines préchargées), zoom sous le curseur.
use super::{Tool, theme};
use crate::{icons as ic, services::*, state::*, theme::*, ui::*};
use egui::*;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub struct Photos {
    s: S,
    img: Images,
    list: Vec<PathBuf>,
    around: Latest<(PathBuf, Vec<PathBuf>)>,
    cur: usize,
    zoom: f32,
    shown: f32,
    pan: Vec2,
    picked: Arc<Mutex<Option<Result<PathBuf, String>>>>, // choisi dans la fenêtre du bureau
    said: Option<String>,
}
fn ok(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"].contains(&e.to_lowercase().as_str())
    })
}
impl Photos {
    pub fn new(ctx: &Context, s: &S, arg: &str) -> Photos {
        let p = if arg.is_empty() {
            dirs::picture_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_default()
        } else {
            std::path::absolute(arg).unwrap_or(arg.into())
        };
        let mut f = Photos {
            s: s.clone(),
            img: Images::new(ctx),
            list: vec![],
            around: Latest::new(ctx),
            cur: 0,
            zoom: 1.0,
            shown: 1.0,
            pan: Vec2::ZERO,
            picked: Default::default(),
            said: None,
        };
        f.open(&p);
        f
    }
    fn open(&mut self, p: &Path) {
        // L'image demandée s'affiche tout de suite ; ses voisines arrivent quand le dossier est lu.
        self.list = if ok(p) { vec![p.into()] } else { vec![] };
        let p = p.to_owned();
        self.around.ask(move || {
            let d = if p.is_dir() {
                &p
            } else {
                p.parent().unwrap_or(&p)
            };
            let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| {
                    (
                        crate::index::fold(&e.file_name().to_string_lossy()),
                        e.path(),
                    )
                })
                .filter(|x| ok(&x.1))
                .collect();
            v.sort_by(|a, b| super::files::natural(&a.0, &b.0));
            (p, v.into_iter().map(|x| x.1).collect())
        });
        self.cur = 0;
        self.reset();
    }
    /// Le bureau fait choisir une image ; ses voisines suivent.
    fn pick(&self, c: &Context) {
        let (slot, c) = (self.picked.clone(), c.clone());
        spawn("choisir", move || {
            let r = crate::sys::pick_file("Ouvrir une image").transpose();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = r;
            c.request_repaint()
        });
    }
    fn reset(&mut self) {
        self.zoom = 1.0;
        self.shown = 1.0;
        self.pan = Vec2::ZERO
    }
    fn step(&mut self, n: i32) {
        if !self.list.is_empty() {
            self.cur = (self.cur as i32 + n).rem_euclid(self.list.len() as i32) as usize;
            self.reset()
        }
    }
}
impl Tool for Photos {
    fn close(&mut self) {
        self.img.clear_all();
        self.list.clear();
    }
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        let c = ui.ctx().clone();
        self.img.poll(&c);
        if let Some((p, v)) = self.around.take(std::time::Duration::ZERO)
            && !v.is_empty()
        {
            self.cur = v.iter().position(|x| *x == p).unwrap_or(0);
            self.list = v
        }
        if let Some(f) = c.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned())) {
            self.open(&f)
        }
        let picked = self.picked.lock().unwrap_or_else(|e| e.into_inner()).take();
        match picked {
            Some(Ok(p)) => {
                self.said = None;
                self.open(&p)
            }
            Some(Err(e)) => self.said = Some(e),
            None => {}
        }
        if c.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            self.pick(&c)
        }
        let k = |k| c.input(|i| i.key_pressed(k));
        if k(Key::Num0) {
            self.zoom = 1.0
        }
        if k(Key::Plus) || k(Key::Equals) {
            self.zoom = (self.zoom * 1.4).min(24.0)
        }
        if k(Key::Minus) {
            self.zoom = (self.zoom / 1.4).max(1.0)
        }
        if k(Key::Home) {
            self.step(-(self.cur as i32))
        }
        if k(Key::End) {
            self.step(self.list.len() as i32 - 1 - self.cur as i32)
        }
        if k(Key::ArrowRight) || k(Key::Space) {
            self.step(1)
        }
        if k(Key::ArrowLeft) {
            self.step(-1)
        }
        if k(Key::Escape) {
            c.send_viewport_cmd(ViewportCommand::Close)
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg))
            .show(ui, |ui| {
                let r = ui.available_rect_before_wrap();
                let Some(p) = self.list.get(self.cur).cloned() else {
                    if self.around.pending() {
                        text(
                            ui.painter(),
                            r.center(),
                            Align2::CENTER_CENTER,
                            "Lecture du dossier…",
                            regular(13.0),
                            t.dim,
                        );
                        return;
                    }
                    text(
                        ui.painter(),
                        r.center() - vec2(0.0, 26.0),
                        Align2::CENTER_CENTER,
                        ic::IMAGE,
                        icon(44.0),
                        t.line,
                    );
                    text(
                        ui.painter(),
                        r.center() + vec2(0.0, 16.0),
                        Align2::CENTER_CENTER,
                        self.said
                            .as_deref()
                            .unwrap_or("Dépose une image ou un dossier ici."),
                        regular(13.0),
                        if self.said.is_some() { t.warn } else { t.dim },
                    );
                    let q = Rect::from_center_size(r.center() + vec2(0.0, 56.0), vec2(168.0, 32.0));
                    let mut u = ui.new_child(
                        UiBuilder::new()
                            .max_rect(q)
                            .layout(Layout::centered_and_justified(Direction::LeftToRight)),
                    );
                    if button(&mut u, ic::IMAGE, "Choisir une image", false, &t)
                        .on_hover_text("Ctrl+O")
                        .clicked()
                    {
                        self.pick(&c)
                    }
                    return;
                };
                let strip = if self.list.len() > 1 { 92.0 } else { 0.0 };
                let view = Rect::from_min_max(r.min + vec2(0.0, 44.0), r.max - vec2(0.0, strip));
                let resp = ui.interact(view, ui.scope_id().with("vue"), Sense::click_and_drag());
                // Clé distincte des vignettes : même fichier, autre résolution.
                let key =
                    |p: &Path| format!("file://{}", p.display().to_string().replace('%', "%25"));
                let n = self.list.len();
                if n > 1 {
                    for d in [1, n - 1] {
                        self.img.get(&key(&self.list[(self.cur + d) % n]), 4096);
                    }
                }
                let tex = self.img.get(&key(&p), 4096);
                if let Some(x) = &tex {
                    let s = x.resolution_vec2();
                    let fit = (view.width() / s.x).min(view.height() / s.y).min(1.0) * 0.98;
                    let m = c
                        .input(|i| i.pointer.hover_pos())
                        .filter(|m| view.contains(*m))
                        .unwrap_or(view.center());
                    let (d, pinch) = c.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
                    let z = self.zoom * (d * 0.004).exp() * pinch;
                    self.zoom = z.clamp(1.0, 24.0 / fit.min(1.0));
                    if resp.double_clicked() {
                        self.zoom = if self.zoom > 1.01 {
                            1.0
                        } else {
                            1.0 / fit * if fit > 0.9 { 2.0 } else { 1.0 }
                        }
                    }
                    let old = self.shown;
                    self.shown += (self.zoom - self.shown)
                        * (1.0 - (-c.input(|i| i.stable_dt).min(0.05) * 18.0).exp());
                    if (self.shown - self.zoom).abs() > 0.001 {
                        c.request_repaint()
                    } else {
                        self.shown = self.zoom
                    }
                    // Le point sous le curseur reste sous le curseur.
                    let rel = m - view.center() - self.pan;
                    self.pan -= rel * (self.shown / old - 1.0);
                    if resp.dragged() {
                        self.pan += resp.drag_delta()
                    }
                    let sz = s * fit * self.shown;
                    let lim = ((sz - view.size()) * 0.5).max(Vec2::ZERO);
                    self.pan = self.pan.clamp(-lim, lim);
                    let q = Rect::from_center_size(view.center() + self.pan, sz);
                    let a = glide(&c, Id::unique(("fondu", &p)), 1.0, 0.18);
                    cover(
                        &ui.painter().with_clip_rect(view),
                        q,
                        if self.shown > 1.01 { 0.0 } else { 10.0 },
                        x,
                        a,
                    );
                } else {
                    text(
                        ui.painter(),
                        view.center(),
                        Align2::CENTER_CENTER,
                        if self.img.failed(&key(&p)) {
                            "Cette image ne s'ouvre pas : fichier abîmé, ou format inconnu"
                        } else {
                            "Chargement…"
                        },
                        regular(13.0),
                        t.dim,
                    );
                }
                if self.zoom > 1.01 && resp.hovered() {
                    c.set_cursor_icon(if resp.dragged() {
                        CursorIcon::Grabbing
                    } else {
                        CursorIcon::Grab
                    })
                }
                // En-tête
                let y = r.top() + 22.0;
                let a = text_clip(
                    ui.painter(),
                    pos2(r.left() + 18.0, y),
                    Align2::LEFT_CENTER,
                    &p.file_name().unwrap_or_default().to_string_lossy(),
                    semi(13.0),
                    t.text,
                    r.width() * 0.5,
                );
                let dim = tex
                    .as_ref()
                    .map(|x| {
                        let s = x.resolution();
                        format!(
                            "{} / {n}    {} × {}    {:.0} %",
                            self.cur + 1,
                            s[0],
                            s[1],
                            self.shown * 100.0
                        )
                    })
                    .unwrap_or_default();
                text(
                    ui.painter(),
                    pos2(a.right() + 14.0, y),
                    Align2::LEFT_CENTER,
                    dim,
                    regular(12.0),
                    t.dim,
                );
                if icon_btn(
                    ui,
                    pos2(r.right() - 24.0, y),
                    17.0,
                    ic::FOLDER,
                    &t,
                    "dossier",
                )
                .on_hover_text("Montrer dans Fichiers")
                .clicked()
                {
                    let _ = tool(&["files".into(), p.display().to_string()]);
                }
                if n > 1 {
                    if icon_btn(
                        ui,
                        pos2(view.left() + 28.0, view.center().y),
                        22.0,
                        ic::CARET_LEFT,
                        &t,
                        "g",
                    )
                    .clicked()
                    {
                        self.step(-1)
                    }
                    if icon_btn(
                        ui,
                        pos2(view.right() - 28.0, view.center().y),
                        22.0,
                        ic::CARET_RIGHT,
                        &t,
                        "d",
                    )
                    .clicked()
                    {
                        self.step(1)
                    }
                    // Pellicule centrée, glissante
                    let pos = glide(&c, Id::unique("pellicule"), self.cur as f32, 0.2);
                    let half = (r.width() / 2.0 / 78.0).ceil() as i32 + 1;
                    let mut pick = None;
                    for i in (self.cur as i32 - half - 2).max(0)
                        ..(self.cur as i32 + half + 3).min(n as i32)
                    {
                        let q = Rect::from_center_size(
                            pos2(r.center().x + (i as f32 - pos) * 78.0, r.bottom() - 46.0),
                            vec2(70.0, 62.0),
                        );
                        if q.right() < r.left() || q.left() > r.right() {
                            continue;
                        }
                        let (resp, h) = hot(ui, q, ("v", i));
                        let on = i as usize == self.cur;
                        if let Some(x) = self
                            .img
                            .get(&format!("file:{}", self.list[i as usize].display()), 192)
                        {
                            cover(
                                ui.painter(),
                                q,
                                R_CTRL,
                                &x,
                                if on { 1.0 } else { 0.55 + 0.35 * h },
                            )
                        } else {
                            rr(ui.painter(), q, R_CTRL, t.surface)
                        }
                        if on {
                            ui.painter().rect_stroke(
                                q,
                                CornerRadius::same(R_CTRL as u8),
                                Stroke::new(2.0, t.accent),
                                StrokeKind::Outside,
                            );
                        }
                        if resp.clicked() {
                            pick = Some(i as usize)
                        }
                    }
                    if let Some(i) = pick {
                        self.cur = i;
                        self.reset()
                    }
                }
            });
    }
}
