//! Les astuces : un mot au pied d'un panneau, ou dit par l'encoche, qui s'efface une fois compris.
use super::*;

/// Hauteur d'une astuce, au pied d'un panneau.
pub(super) const TIP: f32 = 40.0;

#[derive(Default)]
pub(super) struct Tips {
    foot: Option<Tip>,      // astuce au pied du panneau ouvert
    told: Option<f64>,      // dernière astuce dite par l'encoche
    said: [bool; 2],        // déjà dites depuis le lancement : le bord, l'encoche
    since: Option<Instant>, // ouverture du panneau : un message d'avant ne le suit pas
    shown: f64,             // dernière fois qu'il y avait un pied
    hid: bool,              // la barre était cachée à l'image d'avant
}
fn words(t: Tip) -> &'static str {
    match t {
        Tip::Search => "Clic droit sur un résultat, ou Ctrl+K : tout ce qu'on peut en faire.",
        Tip::Clip => "Entrée recopie la ligne choisie. Il ne reste qu'à coller où tu veux.",
        Tip::Hub => "Fais tourner la molette sur les onglets pour passer de l'un à l'autre.",
        Tip::Quick => "La molette sur l'icône du son règle le volume, sans rien ouvrir.",
        Tip::Edge => "Pousse la souris contre le bas de l'écran pour revoir la barre",
        Tip::Pill => "Passe la souris ici : journée, musique, minuteur",
    }
}

impl Tips {
    /// Le pied est là, ou vient de s'en aller : le contenu se tient au bord d'en bas.
    pub(super) fn lifts(&mut self, foot: bool, now: f64) -> bool {
        if foot {
            self.shown = now
        }
        foot || self.shown > 0.0 && now - self.shown < 0.6
    }
}
impl Shell {
    /// La souris a poussé contre le bord.
    pub(super) fn pushed(&mut self) {
        self.learn(Tip::Edge)
    }
    /// Un panneau s'ouvre : le geste est acquis, et ce panneau a peut-être quelque chose à apprendre.
    pub(super) fn greet(&mut self, o: Open) {
        self.tips.foot = None;
        self.tips.since = Some(Instant::now());
        if o == Open::Hub {
            self.learn(Tip::Pill)
        }
        let tip = match o {
            Open::Search => Tip::Search,
            Open::Clip => Tip::Clip,
            Open::Hub => Tip::Hub,
            Open::Quick => Tip::Quick,
            _ => return,
        };
        // Pendant l'accueil, une seule chose à la fois.
        let due = !self.welcoming()
            && {
                let c = &self.s.get().cfg;
                c.tip_due(tip)
            }
            && !(o == Open::Clip && self.s.get().clips.is_empty())
            // Les pilules montrent déjà quoi essayer : ce conseil attend qu'elles aient servi.
            && !(o == Open::Search && {
                let d = self.s.get();
                d.store.known.is_empty() && !d.store.no_tips
            });
        if due {
            self.tips.foot = Some(tip);
            self.s.set(|c| c.tip_seen(tip))
        }
    }
    pub(super) fn learn(&mut self, t: Tip) {
        if self.v.cfg.learned.get(&t) != Some(&Tip::DONE) {
            self.v.cfg.tip_done(t);
            self.s.set(|c| c.tip_done(t))
        }
    }
    /// Hors de tout panneau, l'encoche souffle un mot au bon moment : jamais deux de suite, une fois chacun par lancement.
    pub(super) fn whisper(&mut self) {
        let hid = self.vis[Band::Main].hidden;
        let left = hid && !std::mem::replace(&mut self.tips.hid, hid);
        if !self.lead
            || self.open != Open::None
            || self.v.zen
            || self.tips.told.is_some_and(|t| self.now - t < 30.0)
        {
            return;
        }
        let c = &self.v.cfg;
        let (i, tip) = if left
            && !self.tips.said[0]
            && c.edge != Edge::Never
            && c.low_main()
            && c.tip_due(Tip::Edge)
        {
            (0, Tip::Edge)
        } else if self.now > 20.0
            && !self.tips.said[1]
            && c.hub_hover
            && !self.vis_of(Slot::Pill).hidden
            && c.tip_due(Tip::Pill)
        {
            (1, Tip::Pill)
        } else {
            return;
        };
        (self.tips.said[i], self.tips.told) = (true, Some(self.now));
        self.s.set(|c| c.tip_seen(tip));
        self.s.toast(words(tip));
    }
    /// Le message à dire au pied du panneau ouvert : l'encoche, qui le dirait, est dessous. Le guide a sa propre ligne.
    fn told(&self) -> Option<(&str, bool)> {
        let at = self.v.toast.as_ref()?.1;
        self.v.said().filter(|x| {
            !matches!(self.open, Open::None | Open::Guide)
                && (x.1 || self.tips.since.is_some_and(|t| at >= t))
        })
    }
    pub(super) fn tip_h(&self, o: Open) -> f32 {
        if o == self.open && self.told().is_some()
            || self.tips.foot.is_some() && o == self.open
            || self.tips.foot.is_some() && self.open == Open::None
        {
            TIP
        } else {
            0.0
        }
    }
    /// `edge` : le côté du panneau, où passe le filet.
    pub(super) fn tip_ui(&mut self, ui: &mut Ui, r: Rect, edge: f32) {
        if let Some((s, undo)) = self.told().map(|x| (x.0.to_owned(), x.1)) {
            return self.say_ui(ui, r, edge, &s, undo);
        }
        let (Some(tip), t) = (self.tips.foot, self.t) else {
            return;
        };
        let p = ui.painter();
        // Comprise, elle le dit, et ne reviendra plus.
        let ok = self.v.cfg.learned.get(&tip) == Some(&Tip::DONE);
        hrule(p, Rangef::new(r.left() + 1.0, r.right() - 1.0), edge, &t);
        text(
            p,
            pos2(r.left() + 26.0, r.center().y),
            Align2::CENTER_CENTER,
            if ok { ic::CHECK } else { ic::SPARKLE },
            icon(14.0),
            t.accent,
        );
        text_clip(
            p,
            pos2(r.left() + 42.0, r.center().y),
            Align2::LEFT_CENTER,
            words(tip),
            regular(12.0),
            if ok { t.dim } else { t.text },
            r.width() - 90.0,
        );
        if icon_btn(
            ui,
            pos2(r.right() - 26.0, r.center().y),
            12.0,
            ic::X,
            &t,
            "astuce comprise",
        )
        .clicked()
        {
            self.learn(tip);
            self.tips.foot = None
        }
    }
    /// Ce qui vient d'être fait, et de quoi revenir dessus.
    fn say_ui(&mut self, ui: &mut Ui, r: Rect, edge: f32, s: &str, undo: bool) {
        let t = self.t;
        let y = r.center().y;
        hrule(
            ui.painter(),
            Rangef::new(r.left() + 1.0, r.right() - 1.0),
            edge,
            &t,
        );
        let mut room = r.width() - 60.0;
        if undo {
            let q = Rect::from_center_size(pos2(r.right() - 56.0, y), vec2(80.0, 28.0));
            if self.see().chip(ui, q, "Annuler", "annuler") {
                self.s.undo();
            }
            room -= 92.0
        }
        let p = ui.painter();
        text(
            p,
            pos2(r.left() + 26.0, y),
            Align2::CENTER_CENTER,
            if undo { ic::CHECK } else { ic::INFO },
            icon(14.0),
            t.accent,
        );
        text_clip(
            p,
            pos2(r.left() + 42.0, y),
            Align2::LEFT_CENTER,
            s,
            semi(12.0),
            t.text,
            room,
        );
        ui.ctx().request_repaint_after_secs(0.25)
    }
}
