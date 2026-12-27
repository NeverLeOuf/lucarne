//! Le presse-papiers : texte, images et fichiers copiés, avec vraies miniatures, à recopier d'un geste.
use super::{picker::HEAD, *};
use crate::index;

const ROW: f32 = 48.0;

/// La recherche, le nombre de copies, et l'empreinte de la première.
type Asked = (String, usize, ClipEntry);
#[derive(Default)]
pub(super) struct Clip {
    pick: Picker,
    found: Option<(Asked, Arc<Vec<ClipEntry>>)>,
}
impl Clip {
    /// Copies qui contiennent `q`, déjà replié.
    pub fn copies(&mut self, q: &str, s: &S) -> Arc<Vec<ClipEntry>> {
        let d = s.get();
        let Some(first) = d.clips.front().cloned() else {
            self.found = None;
            return Arc::new(vec![]);
        };
        let key = (q.to_owned(), d.clips.len(), first);
        if let Some((k, v)) = &self.found
            && *k == key
        {
            return v.clone();
        }
        let v = Arc::new(
            d.clips
                .iter()
                .filter(|c| q.is_empty() || index::fold(&c.search_text()).contains(q))
                .cloned()
                .collect::<Vec<_>>(),
        );
        self.found = Some((key, v.clone()));
        v
    }
}
/// Couleur hexadécimale éventuelle (#rgb ou #rrggbb) pour afficher une pastille.
fn hex_swatch(s: &str) -> Option<Color32> {
    let h = s.trim().strip_prefix('#')?;
    match h.len() {
        6 => {
            let r = u8::from_str_radix(&h[0..2], 16).ok()?;
            let g = u8::from_str_radix(&h[2..4], 16).ok()?;
            let b = u8::from_str_radix(&h[4..6], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        3 => {
            let r = u8::from_str_radix(&h[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&h[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&h[2..3], 16).ok()? * 17;
            Some(Color32::from_rgb(r, g, b))
        }
        _ => None,
    }
}
/// Le panneau a la taille de ce qu'il montre.
fn rows(s: &S) -> usize {
    let n = s.get().clips.len();
    if n == 0 { 3 } else { n.clamp(3, 7) }
}
impl Panel for Clip {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(580.0, HEAD + rows(cx.s) as f32 * ROW + 52.0)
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
            let p = ui.painter();
            text(
                p,
                list.center() - vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                ic::CLIPBOARD_TEXT,
                icon(28.0),
                t.dim,
            );
            text(
                p,
                list.center() + vec2(0.0, 18.0),
                Align2::CENTER_CENTER,
                if !on {
                    "Historique désactivé dans les réglages"
                } else if q.is_empty() {
                    "Rien de copié pour l'instant"
                } else {
                    "Aucune copie ne correspond"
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
            && let Some(ClipEntry::Text(c)) = go.and_then(|i| all.get(i))
        {
            cx.ask(Ask::Name(c.clone()));
            return;
        }
        let mut remove: Option<ClipEntry> = None;
        for (row, entry) in all.iter().skip(self.pick.scroll).take(7).enumerate() {
            let q_rect = Rect::from_min_size(
                list.min + vec2(0.0, row as f32 * ROW),
                vec2(list.width(), ROW),
            );
            let p = ui.painter().clone();
            let thumb_r = Rect::from_center_size(
                pos2(q_rect.left() + 30.0, q_rect.center().y),
                vec2(40.0, 34.0),
            );
            let tex = entry
                .thumb_path()
                .and_then(|path| cx.img.get(&format!("file:{}", path.to_string_lossy()), 160));
            let (title_s, sub_s) = match entry {
                ClipEntry::Image { w, h, .. } => ("Image copiée".to_owned(), format!("{w} × {h}")),
                ClipEntry::Files(files) => {
                    let first_name = files
                        .first()
                        .and_then(|f| f.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Fichier".into());
                    let label = if files.len() > 1 {
                        format!("{first_name}  +{}", files.len() - 1)
                    } else {
                        first_name
                    };
                    let detail = if files.len() > 1 {
                        format!("{} fichiers", files.len())
                    } else {
                        "Fichier".into()
                    };
                    (label, detail)
                }
                ClipEntry::Text(c) => {
                    let n = c.lines().count();
                    let detail = if n > 1 {
                        format!("{n} lignes")
                    } else {
                        String::new()
                    };
                    (c.trim().to_owned(), detail)
                }
            };
            if let Some(tex) = tex {
                cover(&p, thumb_r, R_CTRL, &tex, ui.opacity());
                p.rect_stroke(
                    thumb_r,
                    CornerRadius::same(R_CTRL as u8),
                    Stroke::new(1.0, t.line),
                    StrokeKind::Inside,
                );
            } else if let ClipEntry::Text(c) = entry
                && let Some(col) = hex_swatch(c)
            {
                let sw = Rect::from_center_size(thumb_r.center(), vec2(26.0, 26.0));
                rr(&p, sw, R_CTRL, col);
                p.rect_stroke(
                    sw,
                    CornerRadius::same(R_CTRL as u8),
                    Stroke::new(1.0, t.line),
                    StrokeKind::Inside,
                );
            } else {
                let g = match entry {
                    ClipEntry::Image { .. } => ic::IMAGE,
                    ClipEntry::Files(v) => {
                        v.first().map_or(ic::FILE, |f| kind_icon(f, cx.is_dir(f)))
                    }
                    ClipEntry::Text(c) => {
                        let one = c.trim();
                        if one.starts_with("http") {
                            ic::LINK
                        } else if c.lines().count() > 1 {
                            ic::TEXT_AA
                        } else {
                            ic::QUOTES
                        }
                    }
                };
                let badge = Rect::from_center_size(thumb_r.center(), vec2(32.0, 32.0));
                rr(&p, badge, R_CTRL, t.surface);
                text(
                    &p,
                    badge.center(),
                    Align2::CENTER_CENTER,
                    g,
                    icon(18.0),
                    t.accent,
                );
            }
            let hovered_row = ui
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|m| q_rect.contains(m));
            let text_left = thumb_r.right() + 12.0;
            let phone = entry.as_text().is_some_and(|c| cx.v.share.brought(c));
            let right_reserve = if hovered_row { 40.0 } else { 16.0 }
                + if sub_s.is_empty() { 0.0 } else { 78.0 }
                + if phone { 24.0 } else { 0.0 };
            text_clip(
                &p,
                pos2(text_left, q_rect.center().y),
                Align2::LEFT_CENTER,
                &title_s,
                regular(13.0),
                t.text,
                (q_rect.right() - right_reserve - text_left).max(40.0),
            );
            let mut end = q_rect.right() - if hovered_row { 38.0 } else { 16.0 };
            if phone {
                let at = pos2(end - 8.0, q_rect.center().y);
                text(
                    &p,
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
                end -= 24.0
            }
            if !sub_s.is_empty() {
                text(
                    &p,
                    pos2(end, q_rect.center().y),
                    Align2::RIGHT_CENTER,
                    sub_s,
                    regular(12.0),
                    t.dim,
                );
            }
            let x_r = Rect::from_center_size(
                pos2(q_rect.right() - 18.0, q_rect.center().y),
                vec2(24.0, 24.0),
            );
            let (rx, hx) = hot(ui, x_r, ("clip-del", row));
            let vis = if hovered_row { 1.0 } else { hx };
            if vis > 0.01 {
                text(
                    &p,
                    x_r.center(),
                    Align2::CENTER_CENTER,
                    ic::X,
                    icon(14.0),
                    t.dim.lerp_to_gamma(t.warn, hx).gamma_multiply(vis),
                );
            }
            if rx.clicked() {
                remove = Some(entry.clone());
                go = None;
            }
        }
        if let Some(dead) = remove {
            cx.s.get().clips.retain(|c| *c != dead);
            self.found = None;
            return;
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
            &[("Entrée", "Copier"), ("Ctrl Entrée", "Garder")],
            &t,
        );
        let total = cx.s.get().clips.len();
        let foot = if total > 0 {
            format!("{total} en mémoire · Oublié à l'arrêt")
        } else {
            "Oublié à l'arrêt".into()
        };
        text_clip(
            ui.painter(),
            pos2(x, fy),
            Align2::LEFT_CENTER,
            &foot,
            regular(12.0),
            t.dim,
            (r.right() - 96.0 - x).max(40.0),
        );
        if total > 0 {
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
                cx.s.get().clips.clear();
                self.found = None;
            }
        }
        if let Some(entry) = go.and_then(|i| all.get(i)) {
            cx.learn(Tip::Clip);
            match entry {
                ClipEntry::Text(x) => {
                    cx.s.act(Action::Copy(x.clone()));
                    cx.s.toast("Copié, prêt à coller");
                }
                ClipEntry::Image { path, .. } => {
                    cx.s.act(Action::CopyImage(path.clone()));
                    cx.s.toast("Image copiée, prête à coller");
                }
                ClipEntry::Files(v) => {
                    cx.s.act(Action::CopyFiles(v.clone()));
                }
            }
            cx.go(Open::None);
        }
    }
}
