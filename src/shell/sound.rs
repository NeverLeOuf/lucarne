//! Le son : une ligne par application, et le choix de la sortie.
use super::*;

/// Le choix de la sortie, plié ou non.
#[derive(Default)]
pub(super) struct Outs(bool);
impl Outs {
    /// Place qu'il demande ; rien à choisir, rien à montrer.
    pub fn height(&self, v: &View) -> f32 {
        let n = v.outputs.len().min(7) as f32;
        if n > 1.0 {
            42.0 + if self.0 { n * 34.0 } else { 0.0 }
        } else {
            0.0
        }
    }
    /// Choix de la sortie ; renvoie la position suivante.
    pub fn draw(&mut self, ui: &mut Ui, l: f32, w: f32, mut y: f32, cx: &Look) -> f32 {
        let t = cx.t;
        let p = ui.painter().clone();
        if cx.v.outputs.len() > 1 {
            let q = Rect::from_min_size(pos2(l, y - 4.0), vec2(w, 32.0)).translate(vec2(0.0, 4.0));
            let (resp, h) = hot(ui, q, "sortie");
            rr(&p, q, R_CTRL, t.raised.gamma_multiply(0.45 + 0.45 * h));
            text(
                &p,
                pos2(q.left() + 18.0, q.center().y),
                Align2::CENTER_CENTER,
                ic::HEADPHONES,
                icon(14.0),
                t.accent,
            );
            let cur =
                cx.v.outputs
                    .iter()
                    .find(|o| o.2)
                    .map_or("Choisir une sortie", |o| o.1.as_str());
            text_clip(
                &p,
                pos2(q.left() + 36.0, q.center().y),
                Align2::LEFT_CENTER,
                cur,
                semi(12.0),
                t.text,
                w - 70.0,
            );
            text(
                &p,
                pos2(q.right() - 18.0, q.center().y),
                Align2::CENTER_CENTER,
                if self.0 { ic::CARET_UP } else { ic::CARET_DOWN },
                icon(12.0),
                t.dim,
            );
            if resp.clicked() {
                self.0 ^= true
            }
            y += 42.0;
            if self.0 {
                for (id, name, on) in cx.v.outputs.clone().into_iter().take(7) {
                    let q = Rect::from_min_size(pos2(l + 8.0, y), vec2(w - 8.0, 32.0));
                    let (resp, h) = hot(ui, q, ("sortie", &id));
                    rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
                    if on {
                        text(
                            &p,
                            pos2(q.left() + 14.0, q.center().y),
                            Align2::CENTER_CENTER,
                            ic::CHECK,
                            icon(14.0),
                            t.accent,
                        );
                    }
                    text_clip(
                        &p,
                        pos2(q.left() + 28.0, q.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        regular(12.0),
                        t.text,
                        w - 50.0,
                    );
                    if resp.clicked() {
                        cx.s.act(Action::Output(id));
                        self.0 = false
                    }
                    y += 34.0;
                }
            }
            y += 4.0;
        }
        y
    }
}
/// Curseur de volume d'une application, avec son bouton muet.
pub(super) fn stream_row(
    ui: &mut Ui,
    r: Rect,
    ids: Vec<String>,
    vol: f32,
    muted: bool,
    id: &str,
    cx: &Look,
) {
    let t = cx.t;
    if let Some(v) = slider(
        ui,
        r.with_max_x(r.right() - r.height() - 8.0),
        vol.min(1.0),
        vol_icon(vol, muted),
        &t,
        id,
    ) {
        cx.set_streams(ids.clone(), Some(v), None)
    }
    let m = Rect::from_min_size(
        pos2(r.right() - r.height(), r.top()),
        Vec2::splat(r.height()),
    );
    let (resp, h) = hot(ui, m, (id, "muet"));
    rr(
        ui.painter(),
        m,
        R_CARD,
        if muted {
            t.fill
        } else {
            t.surface.lerp_to_gamma(t.raised, h)
        },
    );
    text(
        ui.painter(),
        m.center(),
        Align2::CENTER_CENTER,
        ic::SPEAKER_X,
        icon(18.0),
        if muted { t.on_accent } else { t.text },
    );
    if resp.clicked() {
        cx.set_streams(ids, None, Some(!muted))
    }
}

#[derive(Default)]
pub(super) struct Sound {
    sel: i32,
    outs: Outs,
}
impl Panel for Sound {
    fn size(&self, cx: &Look) -> Vec2 {
        let n = cx.v.mixer().len();
        vec2(
            460.0,
            56.0 + 76.0
                + self.outs.height(cx.v)
                + 26.0
                + if n == 0 { 60.0 } else { n as f32 * 76.0 }
                + 40.0,
        )
    }
    fn open(&mut self, _: &mut Cx) {
        self.sel = 0
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        text(
            &p,
            r.min + vec2(20.0, 30.0),
            Align2::LEFT_CENTER,
            "Son",
            display(20.0),
            t.text,
        );
        let apps = cx.v.mixer();
        // Clavier : haut et bas choisissent, gauche et droite règlent, M coupe.
        let n = apps.len() as i32 + 1;
        self.sel = (self.sel + pressed(ui, Key::ArrowDown) as i32
            - pressed(ui, Key::ArrowUp) as i32)
            .rem_euclid(n);
        let step = 0.05
            * (pressed(ui, Key::ArrowRight) as i32 - pressed(ui, Key::ArrowLeft) as i32) as f32;
        let mute = pressed(ui, Key::M) | pressed(ui, Key::Space);
        let mut y = r.top() + 56.0;
        let (vol, muted) = (cx.v.st.vol, cx.v.st.muted);
        let me = self.sel == 0;
        let (v, m) = row(
            ui,
            Rect::from_min_size(pos2(l, y), vec2(w, 66.0)),
            "Volume général",
            None,
            vol,
            muted,
            me,
            cx,
        );
        let v = v.or((me && step != 0.0).then(|| (vol + step).clamp(0.0, 1.0)));
        if let Some(v) = v {
            cx.s.get().status.vol = v;
            cx.s.act(Action::Volume(v))
        }
        if m || (me && mute) {
            cx.s.get().status.muted ^= true;
            cx.s.act(Action::Mute)
        }
        y += 76.0;
        y = self.outs.draw(ui, l, w, y, cx);
        text(
            &p,
            pos2(l + 6.0, y + 8.0),
            Align2::LEFT_CENTER,
            "Applications",
            semi(13.0),
            t.dim,
        );
        y += 26.0;
        if apps.is_empty() {
            text(
                &p,
                pos2(r.center().x, y + 24.0),
                Align2::CENTER_CENTER,
                "Aucune application ne joue de son",
                regular(13.0),
                t.dim,
            );
            y += 60.0;
        }
        for (i, (name, ids, vol, muted)) in apps.into_iter().enumerate() {
            let key = cx.v.sound_icon(&name);
            let me = self.sel == i as i32 + 1;
            let (v, m) = row(
                ui,
                Rect::from_min_size(pos2(l, y), vec2(w, 66.0)),
                &name,
                Some(&key),
                vol,
                muted,
                me,
                cx,
            );
            if let Some(v) = v.or((me && step != 0.0).then(|| (vol + step).clamp(0.0, 1.0))) {
                cx.set_streams(ids.clone(), Some(v), None)
            }
            if m || (me && mute) {
                cx.set_streams(ids, None, Some(!muted))
            }
            y += 76.0;
        }
        keys(
            &p,
            l + 6.0,
            r.bottom() - 22.0,
            &[("↑ ↓", "choisir"), ("← →", "régler"), ("M", "couper")],
            &t,
        );
    }
}
/// Une ligne claire : nom, curseur, bouton écrit en toutes lettres. Renvoie (volume, bascule muet).
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    r: Rect,
    name: &str,
    icon_key: Option<&str>,
    vol: f32,
    muted: bool,
    on: bool,
    cx: &mut Cx,
) -> (Option<f32>, bool) {
    let t = cx.t;
    let base = ui.opacity();
    let (r, p) = cx.rise(ui, base, r, ((r.top() - 60.0) / 76.0).max(0.0) as usize);
    let me = fade(ui.ctx(), ui.scope_id().with(("son", name)), on, 0.12);
    rr(&p, r, R_CARD, t.raised.gamma_multiply(0.55 * me));
    let i = Rect::from_center_size(pos2(r.left() + 28.0, r.center().y), Vec2::splat(30.0));
    match icon_key {
        Some(k) => app_icon(&p, i, cx.img, k, name, &t),
        None => {
            text(
                &p,
                i.center(),
                Align2::CENTER_CENTER,
                vol_icon(vol, muted),
                icon_fill(22.0),
                t.accent,
            );
        }
    }
    let x = r.left() + 54.0;
    let bw = 92.0;
    text_clip(
        &p,
        pos2(x, r.top() + 17.0),
        Align2::LEFT_CENTER,
        name,
        semi(13.0),
        t.text,
        r.right() - x - bw - 20.0,
    );
    let q = Rect::from_min_max(
        pos2(x, r.top() + 30.0),
        pos2(r.right() - bw - 20.0, r.bottom() - 8.0),
    );
    rr(&p, q, R_CARD, t.raised);
    let v = slider(
        ui,
        q,
        vol.min(1.0),
        vol_icon(vol, muted),
        &t,
        &format!("son {name}"),
    );
    let mut b = Rect::from_min_size(pos2(r.right() - bw - 8.0, q.top()), vec2(bw, q.height()));
    let (resp, h) = tap(ui, &mut b, ("couper", name));
    rr(
        &p,
        b,
        R_CARD,
        if muted {
            t.fill
        } else {
            t.raised.lerp_to_gamma(t.line, h)
        },
    );
    text(
        &p,
        b.center(),
        Align2::CENTER_CENTER,
        if muted { "Remettre" } else { "Couper" },
        semi(13.0),
        if muted { t.on_accent } else { t.text },
    );
    ui.set_opacity(base);
    (v, resp.clicked())
}
