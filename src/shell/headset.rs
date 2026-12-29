//! La carte d'un casque : elle descend de l'encoche quand il se connecte, dit son nom, ses batteries et où va le son, puis s'en va.
//! Comme l'aimant, elle ne prend ni le clavier ni les clics d'à côté.
use super::*;
use crate::headset::{Headset, Part};

const W: f32 = 360.0;
const HEAD: f32 = 88.0;
const PARTS: f32 = 88.0;
const ACT: f32 = 48.0;
/// Le temps de la lire.
const STAY: f64 = 6.0;
/// Sous ce niveau, on le dit avec des mots.
const LOW: u8 = 20;

#[derive(Default)]
pub(super) struct Card {
    known: Option<Vec<String>>, // les casques déjà là ; rien tant que le système n'a pas répondu
    who: Option<Headset>,       // celui qu'elle montre, gardé pendant qu'elle se referme
    before: Option<(String, String)>, // la dernière sortie qui n'est pas un casque : identifiant, nom
    leave: Option<f64>,
    fresh: bool, // les anneaux partent de zéro, une fois
}
/// Où est le son, et ce qu'on peut y changer.
enum Sound {
    Here,
    Away(String), // la sortie du casque, prête mais pas choisie
    Soon,
}
fn sound(h: &Headset, v: &View) -> Sound {
    match v.outputs.iter().find(|o| h.owns(&o.0)) {
        Some(o) if o.2 => Sound::Here,
        Some(o) => Sound::Away(o.0.clone()),
        None => Sound::Soon,
    }
}
impl Card {
    /// Le bouton du bas : revenir à la sortie d'avant, ou passer sur le casque.
    fn offer(&self, v: &View) -> Option<(String, String)> {
        match sound(self.who.as_ref()?, v) {
            Sound::Here => self
                .before
                .as_ref()
                .filter(|b| v.outputs.iter().any(|o| o.0 == b.0))
                .map(|b| {
                    (b.0.clone(), {
                        let short: String = b.1.chars().take(36).collect();
                        let dots = if short.len() < b.1.len() { "…" } else { "" };
                        format!("Revenir à {}{dots}", short.trim_end())
                    })
                }),
            Sound::Away(o) => Some((o, "Passer le son ici".into())),
            Sound::Soon => None,
        }
    }
}
impl Panel for Card {
    fn size(&self, cx: &Look) -> Vec2 {
        let parts = self.who.as_ref().is_some_and(|h| !h.parts.is_empty());
        vec2(
            W,
            HEAD + if parts { PARTS } else { 0.0 }
                + if self.offer(cx.v).is_some() { ACT } else { 0.0 },
        )
    }
    fn open(&mut self, _: &mut Cx) {
        (self.leave, self.fresh) = (None, true)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, p) = (cx.t, ui.painter().clone());
        let Some(h) = self.who.clone() else {
            text(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                "Connecte un casque Bluetooth",
                regular(13.0),
                t.dim,
            );
            return;
        };
        let b = r.shrink2(vec2(16.0, 0.0));
        let y = r.top() + HEAD / 2.0;
        // L'appareil au centre de sa batterie : l'anneau se remplit, c'est le seul mouvement de la carte.
        let (left, fresh) = (h.left(), std::mem::take(&mut self.fresh));
        let face = pos2(b.left() + 28.0, y);
        dial(ui, face, 28.0, left, "casque", fresh, &t);
        text(
            &p,
            face,
            Align2::CENTER_CENTER,
            if h.speaker {
                ic::SPEAKER_HIGH
            } else {
                ic::HEADPHONES
            },
            icon_fill(28.0),
            t.text,
        );
        let mut end = b.right() - 32.0;
        // Avec le détail dessous, un chiffre de plus ne dirait rien de neuf.
        if let Some(n) = left.filter(|_| h.parts.is_empty()) {
            end = text(
                &p,
                pos2(end, y),
                Align2::RIGHT_CENTER,
                format!("{n} %"),
                display(20.0),
                if n < LOW { t.warn } else { t.text },
            )
            .left()
                - 12.0;
        }
        let x = face.x + 44.0;
        text_clip(
            &p,
            pos2(x, y - 10.0),
            Align2::LEFT_CENTER,
            &h.name,
            semi(15.0),
            t.text,
            end - x,
        );
        let low = left.is_some_and(|n| n < LOW);
        text_clip(
            &p,
            pos2(x, y + 11.0),
            Align2::LEFT_CENTER,
            match sound(&h, cx.v) {
                _ if low => "Batterie bientôt vide",
                Sound::Here => "Le son passe par ici",
                Sound::Away(_) => "Connecté, le son est ailleurs",
                Sound::Soon => "Connecté",
            },
            regular(12.0),
            if low { t.warn } else { t.dim },
            end - x,
        );
        if icon_btn(
            ui,
            pos2(b.right() - 8.0, y),
            14.0,
            ic::X,
            &t,
            "fermer la carte",
        )
        .clicked()
        {
            cx.go(Open::None)
        }
        let mut y = r.top() + HEAD;
        if !h.parts.is_empty() {
            hrule(&p, b.x_range(), y, &t);
            let w = b.width() / h.parts.len() as f32;
            for (i, (part, n)) in h.parts.iter().enumerate() {
                let x = b.left() + w * (i as f32 + 0.5);
                let c = pos2(x - 32.0, y + PARTS / 2.0);
                dial(ui, c, 14.0, Some(*n), part_name(*part), fresh, &t);
                text(
                    &p,
                    c + vec2(24.0, -9.0),
                    Align2::LEFT_CENTER,
                    format!("{n} %"),
                    semi(15.0),
                    if *n < LOW { t.warn } else { t.text },
                );
                text(
                    &p,
                    c + vec2(24.0, 10.0),
                    Align2::LEFT_CENTER,
                    part_name(*part),
                    regular(12.0),
                    t.dim,
                );
            }
            y += PARTS;
        }
        if let Some((out, say)) = self.offer(cx.v) {
            let strong = !matches!(sound(&h, cx.v), Sound::Here);
            if shelf::act(
                ui,
                Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), 32.0)),
                &say,
                strong,
                cx,
            ) {
                cx.s.act(Action::Output(out));
                self.leave = None
            }
        }
    }
}
fn part_name(p: Part) -> &'static str {
    match p {
        Part::Left => "Gauche",
        Part::Right => "Droite",
        Part::Case => "Boîtier",
    }
}
/// Un anneau qui se remplit jusqu'au niveau ; vide si l'appareil ne le dit pas.
fn dial(ui: &Ui, c: Pos2, radius: f32, n: Option<u8>, id: &str, fresh: bool, t: &Theme) {
    let id = ui.scope_id().with(("batterie", id));
    if fresh {
        glide(ui.ctx(), id, 0.0, 0.0);
    }
    let to = n.map_or(0.0, |n| n as f32 / 100.0);
    let k = glide(ui.ctx(), id, to, 0.45);
    let c2 = if n.is_some_and(|n| n < LOW) {
        t.warn
    } else {
        t.fill
    };
    ring(
        ui.painter(),
        c,
        radius,
        k.clamp(0.0, 1.0),
        if radius > 20.0 { 4.0 } else { 3.0 },
        c2,
        t.raised,
    );
}
/// Quand elle vient et quand elle s'en va.
impl Shell {
    pub(super) fn headset_tick(&mut self, ctx: &Context) {
        let v = &self.v;
        let c = &mut self.pieces.headset;
        if let Some(o) = v.outputs.iter().find(|o| o.2)
            && let Some(heads) = &v.headsets
            && !heads.iter().any(|h| h.owns(&o.0))
            && !o.0.starts_with("bluez")
        {
            c.before = Some((o.0.clone(), o.1.clone()))
        }
        let Some(heads) = v.headsets.clone() else {
            return;
        };
        // Au premier regard, un casque déjà là n'arrive pas.
        let new = c
            .known
            .as_ref()
            .and_then(|k| heads.iter().find(|h| !k.contains(&h.id)))
            .cloned();
        c.known = Some(heads.iter().map(|h| h.id.clone()).collect());
        let gone = c
            .who
            .as_ref()
            .is_some_and(|w| !heads.iter().any(|h| h.id == w.id));
        // Sa batterie arrive souvent un instant après lui.
        if let Some(w) = &mut c.who
            && let Some(h) = heads.iter().find(|h| h.id == w.id)
            && w != h
        {
            *w = h.clone()
        }
        if let Some(h) = new.filter(|_| self.lead) {
            let hidden = self.vis_of(Slot::Pill).hidden;
            // Une carte par-dessus ce qu'on fait déjà, ou sur les onglets d'un navigateur, gênerait : la pilule le dit en petit.
            if matches!(self.open, Open::None | Open::Card)
                && !self.v.zen
                && !self.fullscreen_here()
                && !(hidden && self.over_tabs(self.low(Slot::Pill)))
            {
                self.pieces.headset.who = Some(h);
                self.pieces.headset.leave = None;
                self.set_open(Open::Card);
                ctx.request_repaint();
            } else {
                self.pieces.pill.plug(h.name.clone(), h.left())
            }
            return;
        }
        if self.open != Open::Card {
            return;
        }
        if gone {
            self.set_open(Open::None);
            ctx.request_repaint();
            return;
        }
        let over = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|m| self.seen(Slot::Pill).expand(4.0).contains(m));
        if over {
            self.pieces.headset.leave = None;
            return;
        }
        let since = *self.pieces.headset.leave.get_or_insert(self.now);
        if self.now - since > STAY {
            self.set_open(Open::None);
            ctx.request_repaint()
        } else {
            ctx.request_repaint_after_secs((STAY - (self.now - since)) as f32 + 0.01)
        }
    }
}
