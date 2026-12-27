//! Le presse-papiers : ce qui a été copié, à recopier d'un geste.
use super::{
    picker::{HEAD, ROW},
    *,
};
use crate::index;

/// La recherche, le nombre de copies, et l'adresse de la première.
type Asked = (String, usize, usize);
#[derive(Default)]
pub(super) struct Clip {
    pick: Picker,
    found: Option<(Asked, Arc<Vec<String>>)>, // copies trouvées, et pour quoi
}
impl Clip {
    /// Copies qui contiennent `q`, déjà replié. Une copie peut peser un mégaoctet : on ne les relit que si la
    /// recherche ou l'historique change. Toute nouvelle copie arrive en tête, dans un texte tout neuf.
    pub fn copies(&mut self, q: &str, s: &S) -> Arc<Vec<String>> {
        let d = s.get();
        let key = (
            q.to_owned(),
            d.clips.len(),
            d.clips.front().map_or(0, |c| c.as_ptr() as usize),
        );
        if let Some((k, v)) = &self.found
            && *k == key
        {
            return v.clone();
        }
        let v = Arc::new(
            d.clips
                .iter()
                .filter(|c| q.is_empty() || index::fold(c).contains(q))
                .cloned()
                .collect::<Vec<_>>(),
        );
        self.found = Some((key, v.clone()));
        v
    }
}
/// Le panneau a la taille de ce qu'il montre.
fn rows(s: &S) -> usize {
    let n = s.get().clips.len();
    if n == 0 { 2 } else { n.clamp(3, 7) }
}
impl Panel for Clip {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(560.0, HEAD + rows(cx.s) as f32 * ROW + 52.0)
    }
    fn open(&mut self, _: &mut Cx) {
        *self = Default::default()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let enter = self.pick.field(
            ui,
            Rect::from_min_size(r.min, vec2(r.width(), HEAD)),
            "Chercher dans le presse-papiers…",
            ic::CLIPBOARD_TEXT,
            cx,
        );
        let q = index::fold(&self.pick.q);
        let (all, on) = (self.copies(&q, cx.s), cx.v.cfg.clipboard);
        self.pick.clamp(all.len(), 7);
        let list = Rect::from_min_size(
            pos2(r.left() + 8.0, r.top() + HEAD),
            vec2(r.width() - 16.0, rows(cx.s) as f32 * ROW),
        );
        if all.is_empty() {
            text(
                ui.painter(),
                list.center(),
                Align2::CENTER_CENTER,
                if on {
                    "Rien de copié pour l'instant"
                } else {
                    "Historique désactivé dans les réglages"
                },
                regular(13.0),
                t.dim,
            );
        }
        let mut go = self
            .pick
            .list(ui, list, all.len(), 0, |_, row| row as f32 * ROW, cx);
        if enter && ui.is_enabled() {
            go = Some(self.pick.sel as usize)
        }
        if go.is_some()
            && ui.input(|i| i.modifiers.ctrl)
            && let Some(c) = go.and_then(|i| all.get(i))
        {
            cx.ask(Ask::Name(c.clone()));
            return;
        }
        for (row, c) in all.iter().skip(self.pick.scroll).take(7).enumerate() {
            let q = Rect::from_min_size(
                list.min + vec2(0.0, row as f32 * ROW),
                vec2(list.width(), ROW),
            );
            let p = ui.painter();
            let one = c.trim();
            let n = c.lines().count();
            let g = if one.starts_with("http") {
                ic::LINK
            } else if n > 1 {
                ic::TEXT_AA
            } else {
                ic::QUOTES
            };
            text(
                p,
                pos2(q.left() + 24.0, q.center().y),
                Align2::CENTER_CENTER,
                g,
                icon(18.0),
                t.accent,
            );
            text_clip(
                p,
                pos2(q.left() + 46.0, q.center().y),
                Align2::LEFT_CENTER,
                one,
                regular(13.0),
                t.text,
                q.width() - 130.0,
            );
            let phone = cx.v.share.brought(c);
            if phone {
                let at = pos2(q.right() - 24.0, q.center().y);
                text(
                    p,
                    at,
                    Align2::CENTER_CENTER,
                    ic::DEVICE_MOBILE,
                    icon(14.0),
                    t.dim,
                );
                ui.interact(
                    Rect::from_center_size(at, Vec2::splat(24.0)),
                    ui.scope_id().with(("du téléphone", row)),
                    Sense::hover(),
                )
                .on_hover_text("Venu du téléphone");
            }
            if n > 1 {
                text(
                    p,
                    pos2(q.right() - if phone { 40.0 } else { 16.0 }, q.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{n} lignes"),
                    regular(12.0),
                    t.dim,
                );
            }
        }
        let fy = cx.brim - 22.0;
        ui.painter().hline(
            r.left() + 1.0..=r.right() - 1.0,
            fy - 22.0,
            Stroke::new(1.0, t.line),
        );
        let x = keys(
            ui.painter(),
            r.left() + 16.0,
            fy,
            &[("Entrée", "Copier"), ("Ctrl Entrée", "Garder sous un nom")],
            &t,
        );
        text_clip(
            ui.painter(),
            pos2(x, fy),
            Align2::LEFT_CENTER,
            "Oublié à l'arrêt",
            regular(12.0),
            t.dim,
            r.right() - 100.0 - x,
        );
        let c = Rect::from_center_size(pos2(r.right() - 50.0, fy), vec2(70.0, 26.0));
        let (resp, h) = hot(ui, c, "vider");
        rr(ui.painter(), c, FULL, t.surface.lerp_to_gamma(t.raised, h));
        text(
            ui.painter(),
            c.center(),
            Align2::CENTER_CENTER,
            "Vider",
            semi(12.0),
            t.text,
        );
        if resp.clicked() {
            cx.s.get().clips.clear()
        }
        if let Some(x) = go.and_then(|i| all.get(i)) {
            cx.learn(Tip::Clip);
            cx.s.act(Action::Copy(x.clone()));
            cx.go(Open::None);
            cx.s.toast("Copié, prêt à coller");
        }
    }
}
