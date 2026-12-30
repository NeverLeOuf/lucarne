//! Le bout d'une ligne de rendez-vous : le supprimer là où il est vraiment, ou dire pourquoi on ne peut pas.
//! Le même geste dans la Journée et dans le Calendrier.
use super::*;

/// La ligne qui pose une question, à la place du rendez-vous.
#[derive(Default)]
pub(super) struct Rdv {
    ask: Option<(u64, String, DateTime<Local>)>,
    away: Option<f64>, // la souris a quitté la ligne : la question s'efface d'elle-même
}
fn id(e: &Event) -> (u64, String, DateTime<Local>) {
    (e.feed, e.title.clone(), e.at)
}
/// Un petit bouton, posé à gauche du précédent.
fn small(ui: &Ui, q: Rect, edge: &mut f32, s: &str, col: Color32, id: usize, cx: &Cx) -> bool {
    let t = cx.t;
    let w = width(ui.painter(), s, semi(12.0)) + 16.0;
    let mut c = Rect::from_center_size(
        pos2(*edge - w / 2.0, q.center().y),
        vec2(w, (q.height() - 4.0).min(24.0)),
    );
    *edge = c.left() - 4.0;
    let (resp, h) = tap(ui, &mut c, ("rdv", id, s));
    rr(
        ui.painter(),
        c,
        R_CTRL,
        t.raised.lerp_to_gamma(t.line, 0.4 + 0.6 * h),
    );
    text(
        ui.painter(),
        c.center(),
        Align2::CENTER_CENTER,
        s,
        semi(12.0),
        col,
    );
    resp.clicked()
}

impl Rdv {
    /// La ligne dit pourquoi ce rendez-vous ne se change pas.
    pub fn tell(&mut self, e: &Event) {
        (self.ask, self.away) = (Some(id(e)), None)
    }
    pub fn close(&mut self) -> bool {
        self.ask.take().is_some()
    }
    /// La question, si c'est à cette ligne de la poser. Vrai : la ligne est prise.
    pub fn asks(&mut self, ui: &Ui, q: Rect, e: &Event, cx: &mut Cx) -> bool {
        if self.ask.as_ref() != Some(&id(e)) {
            return false;
        }
        let t = cx.t;
        let k = fade(ui.ctx(), ui.scope_id().with(("rdv?", id(e))), true, 0.16);
        rr(
            ui.painter(),
            q,
            R_CTRL,
            if e.locked {
                t.raised
            } else {
                t.warn.gamma_multiply(0.12)
            }
            .gamma_multiply(k),
        );
        let mut edge = q.right() - 4.0;
        let mut over = false;
        if icon_btn(
            ui,
            pos2(edge - 10.0, q.center().y),
            12.0,
            ic::X,
            &t,
            "rdv garder",
        )
        .on_hover_text(if e.locked { "Fermer" } else { "Garder" })
        .clicked()
        {
            over = true
        }
        edge -= 26.0;
        let say = if e.locked {
            let f = cx.s.get().feeds.iter().find(|f| f.key() == e.feed).cloned();
            let link = f.as_ref().is_some_and(|f| f.account.is_none());
            let (from, page, file) = f.map_or(("Agenda", None, false), |f| {
                (f.from(), f.page(e.at.date_naive()), f.file())
            });
            if let Some(url) = page
                && small(ui, q, &mut edge, &format!("Ouvrir {from}"), t.text, 0, cx)
            {
                cx.s.act(Action::Url(url));
                over = true
            }
            // Ce n'est qu'un lien, et le compte permettrait d'écrire : on montre le chemin.
            let way = match from {
                "iCloud" => Some(link::Way::Apple),
                "Google" if crate::google::ready() => Some(link::Way::Google),
                _ => None,
            };
            if let Some(way) = way.filter(|_| link)
                && small(ui, q, &mut edge, "Pouvoir modifier", t.text, 0, cx)
            {
                self.ask = None;
                cx.ask(Ask::Link(way));
                return true;
            }
            if file {
                "Copie d'un fichier : elle ne se modifie pas"
            } else {
                "Lecture seule"
            }
        } else {
            let (all, one) = (e.series, if e.series { "Celui-ci" } else { "Supprimer" });
            if all && small(ui, q, &mut edge, "Toute la série", t.warn, 0, cx) {
                crate::agendas::erase(cx.s, e, true);
                over = true
            }
            if small(ui, q, &mut edge, one, t.warn, 0, cx) {
                crate::agendas::erase(cx.s, e, false);
                over = true
            }
            if e.guests {
                "Prévient les invités"
            } else {
                "Il se répète"
            }
        };
        text_clip(
            ui.painter(),
            pos2(q.left() + 12.0, q.center().y),
            Align2::LEFT_CENTER,
            say,
            regular(12.0),
            t.text.gamma_multiply(k),
            edge - q.left() - 16.0,
        );
        // Un clic ailleurs, ou la souris partie depuis un moment : on n'a rien décidé.
        if ui.rect_contains_pointer(q) {
            self.away = None
        } else {
            let since = *self.away.get_or_insert(cx.now);
            over |= cx.now - since > 3.0 || ui.input(|i| i.pointer.any_pressed());
            ui.ctx().request_repaint_after_secs(0.5)
        }
        if over {
            self.ask = None
        }
        true
    }
    /// Ce qui se dit au bout de la ligne, et la place que cela prend. `row` : (rang, survol 0..1, bouton Rejoindre).
    pub fn tail(
        &mut self,
        ui: &Ui,
        q: Rect,
        e: &Event,
        (i, h, join): (usize, f32, bool),
        cx: &mut Cx,
    ) -> f32 {
        let t = cx.t;
        let p = ui.painter();
        let c = pos2(q.right() - 14.0, q.center().y);
        if e.send.is_some() {
            let late = cx.s.get().feeds_late;
            let r = text(
                p,
                pos2(q.right() - 28.0, c.y),
                Align2::RIGHT_CENTER,
                if late { "En attente" } else { "Envoi…" },
                regular(12.0),
                t.dim,
            );
            let on = Rect::from_min_max(r.min, pos2(q.right(), q.bottom()));
            if late && ui.rect_contains_pointer(on) {
                ui.interact(on, ui.scope_id().with(("attend", i)), Sense::hover())
                    .on_hover_text("Il partira dès que possible. Rien n'est perdu");
            }
        }
        let b = Rect::from_center_size(c, vec2(24.0, q.height().min(24.0)));
        let (resp, hx) = hot(ui, b, ("rdv fin", i));
        text(
            p,
            c,
            Align2::CENTER_CENTER,
            if e.locked { ic::LOCK } else { ic::TRASH },
            icon(14.0),
            if e.locked {
                t.dim.lerp_to_gamma(t.text, hx)
            } else {
                t.dim
                    .lerp_to_gamma(t.warn, hx)
                    .gamma_multiply(h.max(hx).max(resp.has_focus() as u8 as f32))
            },
        );
        let gone = resp
            .on_hover_text(if e.locked {
                "Lecture seule. Clique pour savoir pourquoi"
            } else {
                "Supprimer"
            })
            .clicked();
        if gone {
            // Un message laisse revenir dessus : seul ce qui touche d'autres jours ou d'autres gens se demande avant.
            if !(e.locked || e.series || e.guests) {
                crate::agendas::erase(cx.s, e, false)
            } else {
                (self.ask, self.away) = (Some(id(e)), None)
            }
        }
        if e.send.is_some() {
            return 92.0;
        }
        let mut edge = q.right() - 28.0;
        if join
            && let Some(url) = e.join.as_deref().filter(|u| u.starts_with("https://"))
            && small(ui, q, &mut edge, "Rejoindre", t.accent, i, cx)
        {
            cx.s.act(Action::Url(url.to_owned()))
        }
        // Google ne se modifie pas d'ici, mais sa page s'ouvre déjà remplie.
        if e.at > Local::now() && !e.locked && crate::agendas::offers(&cx.s.get(), e) {
            let right = edge;
            if small(ui, q, &mut edge, "+ Google", t.text, i, cx) {
                crate::agendas::hand(cx.s, e)
            }
            let on = Rect::from_min_max(pos2(edge, q.top()), pos2(right, q.bottom()));
            ui.interact(on, ui.scope_id().with(("google", i)), Sense::hover())
                .on_hover_text(
                    "Il n'est que dans Lucarne. Ouvre Google, déjà rempli : il reste à enregistrer",
                );
        }
        q.right() - edge
    }
}
