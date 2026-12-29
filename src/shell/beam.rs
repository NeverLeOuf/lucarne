//! Un lien copié deux fois descend de l'encoche en QR code, puis s'en va. Ni clavier ni clic d'à côté, comme la carte d'un casque.
use super::*;
use crate::twice::Twice;

const W: f32 = 272.0;
const QR: f32 = 208.0;
const HEAD: f32 = 52.0;
/// Le temps de sortir son téléphone.
const STAY: f64 = 25.0;

#[derive(Default)]
pub(super) struct Beam {
    link: Option<(String, Arc<crate::qr::Qr>)>,
    at: Option<Instant>, // la dernière demande déjà servie
    leave: Option<f64>,
    bare: bool, // « Montrer quand même »
}
/// Le site, sans ce qui l'entoure.
fn host(u: &str) -> &str {
    let u = u.split_once("://").map_or(u, |x| x.1);
    let u = u.split(['/', '?', '#']).next().unwrap_or(u);
    let u = u.rsplit('@').next().unwrap_or(u);
    u.strip_prefix("www.").unwrap_or(u)
}
impl Panel for Beam {
    fn size(&self, _: &Look) -> Vec2 {
        vec2(W, HEAD + QR + 48.0)
    }
    fn open(&mut self, _: &mut Cx) {
        (self.leave, self.bare) = (None, false)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, p) = (cx.t, ui.painter().clone());
        let Some((url, qr)) = &self.link else { return };
        let b = r.shrink2(vec2(16.0, 0.0));
        let y = r.top() + HEAD / 2.0;
        let q = Rect::from_center_size(
            pos2(r.center().x, r.top() + HEAD + QR / 2.0),
            Vec2::splat(QR),
        );
        let hide = cx.v.veil && !self.bare;
        text_clip(
            &p,
            pos2(b.left(), y),
            Align2::LEFT_CENTER,
            if hide { "Lien masqué" } else { host(url) },
            semi(15.0),
            t.text,
            b.width() - 32.0,
        );
        if icon_btn(
            ui,
            pos2(b.right() - 8.0, y),
            14.0,
            ic::X,
            &t,
            "fermer le QR",
        )
        .clicked()
        {
            cx.go(Open::None)
        }
        let mut show = false;
        if hide {
            rr(&p, q, R_CARD, t.raised);
            let c = Rect::from_center_size(q.center(), vec2(160.0, 32.0));
            show = cx.chip(ui, c, "Montrer quand même", "qr montrer")
        } else {
            crate::qr::draw(&p, q, qr);
        }
        self.bare |= show;
        text_clip(
            &p,
            pos2(r.center().x, r.bottom() - 24.0),
            Align2::CENTER_CENTER,
            if hide {
                "Ton écran est partagé"
            } else {
                "Vise-le avec ton téléphone"
            },
            regular(12.0),
            t.dim,
            b.width(),
        );
    }
}
impl Shell {
    pub(super) fn beam_tick(&mut self, ctx: &Context) {
        if let Some((Twice::Link(u, q), at)) = &self.v.twice
            && self.lead
            && self.pieces.beam.at != Some(*at)
        {
            let same = self.open == Open::Beam
                && self.pieces.beam.link.as_ref().is_some_and(|l| l.0 == *u);
            let b = &mut self.pieces.beam;
            (b.link, b.at, b.leave) = (Some((u.clone(), q.clone())), Some(*at), None);
            // Un autre lien se cache à nouveau.
            b.bare = false;
            // Le même geste le referme.
            self.set_open(if same { Open::None } else { Open::Beam });
            ctx.request_repaint()
        }
        if self.open != Open::Beam {
            return;
        }
        // Une autre double copie : sa réponse a besoin de la place.
        if self
            .v
            .twice
            .as_ref()
            .is_some_and(|t| self.pieces.beam.at != Some(t.1))
        {
            self.set_open(Open::None);
            ctx.request_repaint();
            return;
        }
        let over = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|m| self.seen(Slot::Pill).expand(4.0).contains(m));
        if over {
            self.pieces.beam.leave = None;
            return;
        }
        let since = *self.pieces.beam.leave.get_or_insert(self.now);
        if self.now - since > STAY {
            self.set_open(Open::None);
            ctx.request_repaint()
        } else {
            ctx.request_repaint_after_secs((STAY - (self.now - since)) as f32 + 0.01)
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn le_site() {
        for (u, h) in [
            ("https://www.example.org/a?b", "example.org"),
            ("https://moi:secret@example.org/", "example.org"),
            ("http://192.168.1.2:3773/x", "192.168.1.2:3773"),
        ] {
            assert_eq!(super::host(u), h)
        }
    }
}
