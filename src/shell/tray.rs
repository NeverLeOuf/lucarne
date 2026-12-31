//! Le menu d'une icône de notification ou de l'application au premier plan.
use super::*;

const STEP: f32 = 32.0; // d'une icône à la suivante
/// Largeur des icônes d'arrière-plan, sur la barre. Rien si aucune.
pub(super) fn wide(n: usize) -> f32 {
    if n == 0 { 0.0 } else { n as f32 * STEP }
}
/// Montre `show` icônes, puis un « +N » si le reste n'a plus de place. Rend le centre de chaque icône.
pub(super) fn icons(
    ui: &mut Ui,
    r: Rect,
    cx: &mut Cx,
    show: usize,
    more: Option<usize>,
) -> Vec<(String, f32)> {
    let t = cx.t;
    let mut x = r.left() + 22.0;
    let mut at = vec![];
    for i in cx.v.tray.iter().take(show).cloned() {
        at.push((i.id.clone(), x));
        let q = Rect::from_center_size(pos2(x, r.center().y), vec2(STEP, r.height()));
        let (resp, h) = hot(ui, cx.reach(q, Slot::Status), ("zone", &i.id));
        let s = 17.0 + 2.0 * h;
        let ic_r = Rect::from_center_size(q.center(), Vec2::splat(s));
        match cx.img.get(&i.icon, 64) {
            Some(tex) => {
                let c = if cx.img.mono(&i.icon) {
                    if i.alert {
                        t.accent
                    } else {
                        t.dim.lerp_to_gamma(t.text, 0.6 + 0.4 * h)
                    }
                } else {
                    Color32::WHITE
                };
                ui.painter().image(
                    tex.id(),
                    ic_r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    c,
                );
            }
            None => {
                text(
                    ui.painter(),
                    q.center(),
                    Align2::CENTER_CENTER,
                    i.name
                        .chars()
                        .next()
                        .unwrap_or('•')
                        .to_uppercase()
                        .to_string(),
                    semi(12.0),
                    t.dim,
                );
            }
        }
        if i.alert {
            ui.painter()
                .circle_filled(q.center() + vec2(8.0, -8.0), 3.5, t.warn);
        }
        if resp.hovered() {
            cx.peek.hover = Some((
                format!("zone {}", i.id),
                format!("{}\nClic : ouvrir · Clic droit : menu", i.name),
                x,
            ));
            let d = notch(ui);
            if d != 0 {
                cx.s.act(Action::TrayScroll(i.id.clone(), d * 120))
            }
        }
        if resp.clicked() {
            cx.peek.dismiss();
            if i.only_menu {
                cx.ask(Ask::Menu(i.id.clone()))
            } else {
                cx.s.act(Action::Tray(i.id.clone(), "Activate"))
            }
        }
        if resp.middle_clicked() {
            cx.s.act(Action::Tray(i.id.clone(), "SecondaryActivate"))
        }
        if resp.secondary_clicked() {
            cx.peek.dismiss();
            cx.ask(Ask::Menu(i.id.clone()))
        }
        x += STEP;
    }
    if let Some(n) = more.filter(|n| *n > 0) {
        let q = Rect::from_center_size(pos2(x, r.center().y), vec2(STEP, r.height()));
        let (resp, h) = hot(ui, cx.reach(q, Slot::Status), "zone-plus");
        text(
            ui.painter(),
            q.center(),
            Align2::CENTER_CENTER,
            format!("+{n}"),
            semi(12.0),
            t.dim.lerp_to_gamma(t.text, h),
        );
        if resp.hovered() {
            let names: Vec<_> =
                cx.v.tray
                    .iter()
                    .skip(show)
                    .map(|i| i.name.as_str())
                    .collect();
            cx.peek.hover = Some((
                "zone plus".into(),
                format!("{}\nClic : l'icône suivante", names.join(", ")),
                x,
            ));
        }
        if resp.clicked()
            && let Some(i) = cx.v.tray.get(show).cloned()
        {
            cx.peek.dismiss();
            if i.only_menu {
                cx.ask(Ask::Menu(i.id))
            } else {
                cx.s.act(Action::Tray(i.id, "Activate"))
            }
        }
        if resp.secondary_clicked()
            && let Some(i) = cx.v.tray.get(show)
        {
            cx.peek.dismiss();
            cx.ask(Ask::Menu(i.id.clone()))
        }
    }
    at
}

/// Largeur d'un menu.
pub(super) const WIDE: f32 = 300.0;
#[derive(Default)]
pub(super) struct TrayMenu {
    pub id: String,
    pub app: Option<Tray>, // le menu montré est celui d'une application, pas d'une icône de notification
    pub path: Vec<i32>,
    pub first: usize, // d'où part le chemin : 1 quand on a déplié un menu depuis son titre dans la barre
}
impl TrayMenu {
    /// Le titre de la barre d'où pend ce menu.
    pub fn root(&self) -> Option<i32> {
        (self.first > 0)
            .then(|| self.path.first().copied())
            .flatten()
    }
    /// Ce qui se lit en tête : l'application, ou le menu où l'on est entré.
    fn title(&self, v: &View) -> Option<String> {
        let (last, up) = self.path.split_last()?;
        let mut l = &v.menu.as_ref().filter(|m| m.0 == self.id)?.1;
        for n in up {
            l = &l.iter().find(|m| m.id == *n)?.sub
        }
        Some(l.iter().find(|m| m.id == *last)?.label.clone())
    }
    fn owner(&self, v: &View) -> Option<Tray> {
        self.app
            .clone()
            .or_else(|| v.tray.iter().find(|i| i.id == self.id).cloned())
    }
    fn rows(&self, v: &View) -> Option<Vec<MenuItem>> {
        let (id, v) = v.menu.as_ref()?;
        if *id != self.id {
            return None;
        }
        let mut l = v;
        for n in &self.path {
            l = &l.iter().find(|m| m.id == *n)?.sub
        }
        Some(l.clone())
    }
}
impl Panel for TrayMenu {
    fn from(&self) -> Option<Slot> {
        self.app.is_some().then_some(Slot::Meters)
    }
    fn back(&mut self) -> bool {
        self.path.len() > self.first && self.path.pop().is_some()
    }
    fn size(&self, cx: &Look) -> Vec2 {
        let h = self.rows(cx.v).map_or(44.0, |v| {
            v.iter()
                .map(|m| if m.sep { 11.0 } else { 34.0 })
                .sum::<f32>()
                .max(34.0)
        });
        vec2(WIDE, (h + 58.0).min(640.0))
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let Some(i) = self.owner(cx.v) else {
            if cx.open == Open::Tray {
                cx.go(Open::None)
            }
            return;
        };
        let head = Rect::from_min_size(r.min, vec2(r.width(), 46.0));
        if self.path.len() <= self.first {
            let q = Rect::from_center_size(head.left_center() + vec2(28.0, 2.0), Vec2::splat(20.0));
            if let Some(x) = cx.img.get(&i.icon, 64) {
                ui.painter().image(
                    x.id(),
                    q,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    if cx.img.mono(&i.icon) {
                        t.text
                    } else {
                        Color32::WHITE
                    },
                );
            }
        } else if icon_btn(
            ui,
            head.left_center() + vec2(28.0, 2.0),
            15.0,
            ic::CARET_LEFT,
            &t,
            "retour",
        )
        .clicked()
        {
            self.path.pop();
            return;
        }
        text_clip(
            ui.painter(),
            head.left_center() + vec2(50.0, 2.0),
            Align2::LEFT_CENTER,
            &self.title(cx.v).unwrap_or_else(|| i.name.clone()),
            semi(13.0),
            t.text,
            r.width() - 70.0,
        );
        let Some(rows) = self.rows(cx.v) else {
            text(
                ui.painter(),
                r.center() + vec2(0.0, 18.0),
                Align2::CENTER_CENTER,
                "Ouverture…",
                regular(13.0),
                t.dim,
            );
            return;
        };
        if rows.is_empty() {
            text(
                ui.painter(),
                r.center() + vec2(0.0, 18.0),
                Align2::CENTER_CENTER,
                "Aucune action proposée",
                regular(13.0),
                t.dim,
            );
        }
        let list = Rect::from_min_max(
            pos2(r.left() + 8.0, head.bottom()),
            pos2(r.right() - 8.0, r.bottom() - 8.0),
        );
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(list)
                .id_salt(("menu", &self.path)),
        );
        let mut hit: Option<MenuItem> = None;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut u, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for m in &rows {
                    if m.sep {
                        let (q, _) =
                            ui.allocate_exact_size(vec2(list.width(), 11.0), Sense::hover());
                        ui.painter().hline(
                            q.x_range().shrink(10.0),
                            q.center().y,
                            Stroke::new(1.0, t.line),
                        );
                        continue;
                    }
                    let (q, resp) = ui.allocate_exact_size(
                        vec2(list.width(), 34.0),
                        if m.enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let h = fade(
                        ui.ctx(),
                        resp.id.with("h"),
                        m.enabled && resp.hovered(),
                        0.1,
                    );
                    let p = ui.painter();
                    rr(p, q, R_CTRL, t.raised.gamma_multiply(h));
                    let c = if m.enabled {
                        t.text
                    } else {
                        t.dim.gamma_multiply(0.6)
                    };
                    if m.on == Some(true) {
                        text(
                            p,
                            q.left_center() + vec2(18.0, 0.0),
                            Align2::CENTER_CENTER,
                            ic::CHECK,
                            icon(14.0),
                            t.accent,
                        );
                    }
                    text_clip(
                        p,
                        q.left_center() + vec2(34.0, 0.0),
                        Align2::LEFT_CENTER,
                        &m.label,
                        regular(13.0),
                        c,
                        q.width() - 64.0,
                    );
                    if m.more || !m.sub.is_empty() {
                        text(
                            p,
                            q.right_center() - vec2(16.0, 0.0),
                            Align2::CENTER_CENTER,
                            ic::CARET_RIGHT,
                            icon(12.0),
                            t.dim,
                        );
                    }
                    if resp.clicked() {
                        hit = Some(m.clone())
                    }
                }
            });
        if let Some(m) = hit {
            if m.sub.is_empty() && !m.more {
                cx.s.act(Action::TrayPick(i.id, i.menu, m.id));
                cx.go(Open::None)
            } else {
                self.path.push(m.id)
            }
        }
    }
}
