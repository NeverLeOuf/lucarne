//! Un seul champ pour ce qu'on veut noter : un rendez-vous, une tâche, un minuteur. Il dit au fur et à mesure ce qu'il a compris.
//! Le même sert à changer un rendez-vous : on clique dessus, et il s'écrit ici.
use super::*;
use crate::{agendas, query::Intent, state::Back};

type Draft = (String, Option<DateTime<Local>>);
#[derive(Default)]
pub(super) struct Note {
    pub text: String,
    pub pin: Option<DateTime<Local>>, // heure choisie sur la ligne
    pub aim: bool,                    // le champ prend le clavier dès qu'il est là
    edit: Option<Event>,              // celui qu'on change
    fresh: Option<(String, f64)>,     // ce qui vient d'arriver dans la liste
    draft: Draft,                     // ce qu'on écrivait avant de changer un rendez-vous
}
/// Ce qui vient d'être noté.
pub(super) struct Told {
    pub typing: bool,
    pub noted: Option<Intent>,
}
/// Ce que veut dire une phrase. Sans heure, c'est une chose à faire.
pub(super) fn meaning(
    s: &str,
    sel: NaiveDate,
    pin: Option<DateTime<Local>>,
    now: DateTime<Local>,
) -> Option<Intent> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(i @ (Intent::Timer { .. } | Intent::Todo(_))) = crate::query::parse(s, now) {
        return Some(i);
    }
    // Une heure écrite l'emporte sur celle choisie sur la ligne.
    calendar::written(s, sel, now)
        .or(pin.map(|at| Intent::Event {
            title: s.into(),
            at,
            end: None,
        }))
        .or_else(|| Some(Intent::Todo(s.into())))
}
/// Un rendez-vous tel qu'on l'écrirait : « Dentiste 28/12 16h-17h30 ».
fn spelled(e: &Event, now: DateTime<Local>) -> String {
    let away = (e.at.date_naive() - now.date_naive()).num_days();
    // Sans année, un jour passé serait compris comme celui de l'an prochain.
    let day = e.at.format(if (0..300).contains(&away) {
        "%d/%m"
    } else {
        "%d/%m/%Y"
    });
    if e.all_day {
        return format!("{} {day}", e.title);
    }
    let hour = |x: DateTime<Local>| match x.minute() {
        0 => format!("{}h", x.hour()),
        m => format!("{}h{m:02}", x.hour()),
    };
    let end = e.end.filter(|x| *x - e.at < chrono::Duration::hours(24));
    let to = end.map_or(String::new(), |x| format!("-{}", hour(x)));
    format!("{} {day} {}{to}", e.title, hour(e.at))
}
/// Ce que devient `e` d'après la phrase. Rien : elle n'a plus de sens.
fn changed(e: &Event, s: &str, now: DateTime<Local>) -> Option<agendas::New> {
    let s = s.trim();
    // Rien n'a bougé après le nom : seul le nom change.
    let tail = spelled(e, now).strip_prefix(&e.title)?.to_owned();
    if let Some(name) = s.strip_suffix(&tail) {
        let name = name.trim();
        return (!name.is_empty()).then(|| agendas::New {
            title: name.into(),
            at: e.at,
            end: e.end,
            all_day: e.all_day,
        });
    }
    // Une heure écrite dans son nom n'est pas la sienne : le nom d'avant passe pour un seul mot, ce qui le suit s'y ajoute.
    let kept = s.strip_prefix(&e.title).map(|rest| format!("x{rest}"));
    let mut x = crate::query::said(kept.as_deref().unwrap_or(s), now)?;
    if let Some(more) = kept.and_then(|_| x.title.strip_prefix('x')) {
        x.title = format!("{}{more}", e.title)
    }
    // Une journée entière change de jour sans qu'on lui donne d'heure.
    if e.all_day
        && x.timeless()
        && let Some(d) = x.day
    {
        let day = |d: NaiveDate| hours::at(d, 0.0);
        let gap = d - e.at.date_naive();
        return Some(agendas::New {
            title: x.title,
            at: day(d),
            end: e.end.map(|x| day(x.date_naive() + gap)),
            all_day: true,
        });
    }
    match x.place(now, e.at.date_naive(), true)? {
        Intent::Event { title, at, end } => Some(agendas::New {
            title,
            at,
            end,
            all_day: false,
        }),
        _ => None,
    }
}

impl Note {
    pub fn writing(&self) -> bool {
        !self.text.is_empty()
    }
    pub fn editing(&self, e: &Event) -> bool {
        self.edit.as_ref() == Some(e)
    }
    /// La ligne qu'on vient d'écrire s'allume, puis se fond parmi les autres : on voit où elle est allée.
    pub fn glow(&self, p: &Painter, q: Rect, title: &str, cx: &Cx) {
        let Some((_, at)) = self.fresh.as_ref().filter(|x| x.0 == title) else {
            return;
        };
        let k = 1.0 - ((cx.now - at) / 1.4).clamp(0.0, 1.0) as f32;
        if k > 0.0 {
            rr(p, q, R_CTRL, cx.t.accent.gamma_multiply(0.28 * k * k));
            p.ctx().request_repaint()
        }
    }
    /// Le champ, avec ce qu'on y écrivait avant de changer un rendez-vous.
    fn resume((text, pin): Draft) -> Note {
        Note {
            text,
            pin,
            ..Default::default()
        }
    }
    /// Renonce à ce qui est commencé. Vrai s'il y avait quelque chose.
    pub fn close(&mut self) -> bool {
        let was = self.edit.is_some() || self.pin.is_some();
        if was {
            *self = Note::resume(std::mem::take(&mut self.draft))
        }
        was
    }
    /// Reprend un rendez-vous dans le champ. Faux : il ne se change pas d'ici.
    pub fn take(&mut self, e: &Event, cx: &Cx) -> bool {
        if e.locked {
            return false;
        }
        if e.series {
            cx.s.toast("Il se répète : change-le dans l'agenda d'où il vient");
            return true;
        }
        self.begin(e, cx.clock);
        true
    }
    fn begin(&mut self, e: &Event, now: DateTime<Local>) {
        // D'un rendez-vous à l'autre, ce qu'on écrivait avant le premier attend toujours.
        let draft = if self.edit.is_some() {
            std::mem::take(&mut self.draft)
        } else {
            (std::mem::take(&mut self.text), self.pin)
        };
        *self = Note {
            text: spelled(e, now),
            aim: true,
            edit: Some(e.clone()),
            draft,
            ..Default::default()
        };
    }
    pub fn draw(&mut self, ui: &mut Ui, p: &Painter, q: Rect, sel: NaiveDate, cx: &mut Cx) -> Told {
        let (t, now) = (cx.t, cx.clock);
        let id = Id::unique("à noter");
        let edit = self.edit.as_ref().map(|e| changed(e, &self.text, now));
        let what = match &edit {
            Some(_) => None,
            None => meaning(&self.text, sel, self.pin, now),
        };
        // Ce qui a été compris, et le bouton pour le faire.
        let (glyph, say) = match (&edit, &what) {
            (Some(Some(x)), _) => (ic::PENCIL_SIMPLE, x.when(now)),
            (Some(None), _) => (
                ic::INFO,
                if self.edit.as_ref().is_some_and(|e| e.all_day) {
                    "Il manque le jour".into()
                } else {
                    "Il manque l'heure".into()
                },
            ),
            (None, Some(Intent::Event { at, end, .. })) => {
                (ic::CALENDAR_PLUS, agendas::when(*at, *end, now))
            }
            (None, Some(Intent::Timer { secs, focus })) => (
                ic::TIMER,
                format!(
                    "{} {}",
                    if *focus { "Focus" } else { "Minuteur" },
                    hms(*secs as i64)
                ),
            ),
            (None, Some(_)) => (ic::CHECK_CIRCLE, "À faire".into()),
            _ => ("", String::new()),
        };
        rr(p, q, R_CTRL, t.raised);
        let w = if say.is_empty() {
            0.0
        } else {
            (width(p, &say, semi(12.0)) + 44.0).min(q.width() * 0.6)
        };
        let hint = match self.pin {
            Some(at) => format!("Quoi à {} ?", at.format("%H:%M")),
            None if q.width() < 400.0 => "Dentiste demain 16h".into(),
            None => "Dentiste demain 16h, acheter du pain, minuteur 10 min…".into(),
        };
        let e = ui.put(
            Rect::from_min_max(
                q.min + vec2(12.0, 2.0),
                pos2(q.right() - w - 8.0, q.bottom() - 2.0),
            ),
            TextEdit::singleline(&mut self.text)
                .id(id)
                .char_limit(300)
                .frame(Frame::NONE)
                .font(regular(13.0))
                .align(Align2::LEFT_CENTER)
                .hint_text(RichText::new(hint).color(t.dim)),
        );
        let mut typing = e.clicked() || e.has_focus();
        if std::mem::take(&mut self.aim) {
            e.request_focus();
            typing = true
        }
        // Au clavier aussi, l'heure se déplace : un quart d'heure par flèche.
        if let Some(at) = self.pin.filter(|_| e.has_focus()) {
            let d = ui.input_mut(|i| {
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i64
                    - i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i64
            });
            let to = at + chrono::Duration::minutes(15 * d);
            if d != 0 && to > now && to.date_naive() == at.date_naive() {
                self.pin = Some(to)
            }
        }
        let mut go = ui.is_enabled()
            && ui.input(|i| i.key_pressed(Key::Enter))
            && (e.has_focus() || e.lost_focus());
        if w > 0.0 {
            let mut c = Rect::from_min_max(
                pos2(q.right() - w - 4.0, q.top() + 4.0),
                q.max - vec2(4.0, 4.0),
            );
            let (resp, h) = tap(ui, &mut c, "noter");
            let ok = !matches!(edit, Some(None));
            let ink = if ok { t.text } else { t.warn };
            rr(p, c, R_CTRL, t.accent.gamma_multiply(0.16 + 0.12 * h));
            text(
                p,
                pos2(c.left() + 14.0, c.center().y),
                Align2::CENTER_CENTER,
                glyph,
                icon(14.0),
                if ok { t.accent } else { t.warn },
            );
            text_clip(
                p,
                pos2(c.left() + 28.0, c.center().y),
                Align2::LEFT_CENTER,
                &say,
                semi(12.0),
                ink,
                c.width() - 36.0,
            );
            go |= resp
                .on_hover_text(match (&edit, &what) {
                    (Some(_), _) => "Entrée pour changer le rendez-vous",
                    (_, Some(Intent::Todo(_))) => {
                        "Entrée pour l'ajouter à ta liste. Écris une heure pour en faire un rendez-vous"
                    }
                    _ => "Entrée pour valider",
                })
                .clicked()
        }
        let mut noted = None;
        if go && self.edit.is_none() == what.is_some() && !matches!(edit, Some(None)) {
            // Le champ se vide : Ctrl+Z parle de ce qui vient d'être noté, plus de la frappe.
            TextEdit::store_state(ui.ctx(), id, Default::default())
        }
        if go {
            if let Some(e) = &self.edit {
                if let Some(Some(x)) = edit {
                    let agendas::New { title, at, end, .. } = x.clone();
                    agendas::edit(cx.s, e, x);
                    *self = Note {
                        fresh: Some((title.clone(), cx.now)),
                        ..Note::resume(std::mem::take(&mut self.draft))
                    };
                    noted = Some(Intent::Event { title, at, end })
                }
            } else if let Some(i) = what {
                cx.apply(i.clone());
                let name = match &i {
                    Intent::Event { title, .. } => Some(title.clone()),
                    Intent::Todo(x) => Some(x.clone()),
                    _ => None,
                };
                *self = Note {
                    aim: true,
                    fresh: name.map(|n| (n, cx.now)),
                    ..Default::default()
                };
                noted = Some(i)
            }
        }
        Told { typing, noted }
    }
}
/// Note une intention écrite : minuteur, rendez-vous, tâche.
pub(super) fn apply(s: &S, i: Intent) {
    let (say, back) = match i {
        Intent::Value(v) => {
            s.act(Action::Copy(v.replace('\u{202f}', "")));
            return s.toast("Résultat copié");
        }
        Intent::Timer { secs, focus } => {
            s.get().store.timer = Some(Timer {
                end: Local::now() + chrono::Duration::seconds(secs as i64),
                total: secs,
                focus,
            });
            return s.save_soon();
        }
        Intent::Event { title, at, end } => {
            let (say, e) = agendas::book(&mut s.get(), &title, at, end);
            (say, Back::Agenda(agendas::Back::Added(e)))
        }
        Intent::Todo(text) => {
            s.get().store.todos.insert(
                0,
                Todo {
                    text: text.clone(),
                    done: false,
                },
            );
            (format!("« {text} » à faire"), Back::Added(text))
        }
    };
    s.save_soon();
    s.poke();
    s.offer(say, back)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn un_seul_champ() {
        let now = Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap();
        let today = now.date_naive();
        let m = |s: &str| meaning(s, today, None, now);
        assert_eq!(
            m("Acheter du pain"),
            Some(Intent::Todo("Acheter du pain".into()))
        );
        assert!(matches!(
            m("Dentiste demain 16h"),
            Some(Intent::Event { .. })
        ));
        assert!(matches!(m("minuteur 10 min"), Some(Intent::Timer { .. })));
        assert_eq!(m("  "), None);
        for x in [
            "Acheter 3 pommes",
            "Lire 1984",
            "Finir le rapport 2026",
            "Appeler le 06 12 34 56 78",
            "Changer 2 pneus",
            "Payer 45 €",
            "Relire la page 12",
        ] {
            assert_eq!(m(x), Some(Intent::Todo(x.into())));
        }
        let at = now + chrono::Duration::hours(3);
        assert!(
            matches!(meaning("Sport", today, Some(at), now), Some(Intent::Event { at: a, .. }) if a == at)
        );
    }
    /// Changer un rendez-vous n'efface pas la phrase commencée : elle revient quand on y renonce.
    #[test]
    fn phrase_commencee_gardee() {
        let now = Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap();
        let ev = |title: &str| Event {
            title: title.into(),
            at: now,
            ..Default::default()
        };
        let mut n = Note {
            text: "Appeler Lé".into(),
            pin: Some(now),
            ..Default::default()
        };
        n.begin(&ev("Dentiste"), now);
        assert!(n.text.starts_with("Dentiste") && n.pin.is_none());
        n.begin(&ev("Sport"), now);
        assert!(n.text.starts_with("Sport"));
        assert!(n.close());
        assert_eq!((n.text.as_str(), n.pin), ("Appeler Lé", Some(now)));
        assert!(n.edit.is_none());
        // Un second renoncement vide pour de bon.
        assert!(n.close() && n.text.is_empty() && !n.close());
    }
    #[test]
    fn changer_en_ecrivant() {
        let now = Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap();
        let h = chrono::Duration::hours;
        let e = Event {
            title: "Vol 8h Lyon".into(),
            at: now + h(6),
            end: Some(now + h(7)),
            ..Default::default()
        };
        assert_eq!(spelled(&e, now), "Vol 8h Lyon 24/12 16h-17h");
        let of = |e: &Event, s: &str, now| changed(e, s, now).map(|x| (x.title, x.at, x.end));
        let c = |s: &str| of(&e, s, now);
        assert_eq!(c(&spelled(&e, now)), Some((e.title.clone(), e.at, e.end)));
        assert_eq!(
            c("Train 24/12 16h-17h"),
            Some(("Train".into(), e.at, e.end))
        );
        // Une heure dans le nom ne trompe personne.
        assert_eq!(
            c("Vol 8h Lyon 24/12 18h"),
            Some((e.title.clone(), now + h(8), None))
        );
        assert_eq!(c("Vol 8h Lyon demain 16h-18h").unwrap().1, now + h(30));
        assert_eq!(c("Vol 8h Lyon"), None);
        // Déjà commencé : prolonger ne le déplace pas.
        let late = now + h(6) + chrono::Duration::minutes(30);
        assert_eq!(
            of(&e, "Vol 8h Lyon 24/12 16h-19h", late),
            Some((e.title.clone(), e.at, Some(now + h(9))))
        );
        assert_eq!(
            of(&e, "Vol 8h Lyon 24/12/2026 15h-16h", now + h(24 * 3)),
            Some((e.title.clone(), now + h(5), Some(now + h(6))))
        );
        assert_eq!(c("24/12 16h-17h"), None);
        // Le nom et l'heure à la fois : rien de ce qui est écrit ne se perd.
        assert_eq!(
            c("Vol 8h Lyon Bron 24/12 18h"),
            Some(("Vol 8h Lyon Bron".into(), now + h(8), None))
        );
        assert_eq!(c("Vol 8h Lyon à 18h").unwrap().1, now + h(8));
        // Passé, il se reporte depuis aujourd'hui.
        let day = |s: &str, now| of(&e, s, now).unwrap().1.format("%d/%m %H").to_string();
        assert_eq!(day("Vol 8h Lyon demain 14h", now + h(24 * 3)), "28/12 14");
        assert_eq!(day("Vol 8h Lyon aujourd'hui 14h", late), "24/12 14");
        assert_eq!(day("Vol 8h Lyon lundi 14h", late), "28/12 14");
        // Une journée entière reste entière, et garde sa longueur.
        let at = |d| Local.with_ymd_and_hms(2027, 1, d, 0, 0, 0).unwrap();
        let e = Event {
            title: "Vacances".into(),
            at: at(15),
            end: Some(at(18)),
            all_day: true,
            ..Default::default()
        };
        let x = changed(&e, "Vacances 20/01", now).unwrap();
        assert_eq!((x.at, x.end, x.all_day), (at(20), Some(at(23)), true));
        assert_eq!(x.when(now), "20 janvier, journée");
        assert!(!changed(&e, "Vacances 20/01 14h", now).unwrap().all_day);
        assert!(changed(&e, "Vacances", now).is_none());
    }
    /// Sans date, une phrase va au jour choisi, quelle que soit sa tournure.
    #[test]
    fn au_jour_choisi() {
        let now = Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap();
        let sel = NaiveDate::from_ymd_opt(2027, 1, 15).unwrap();
        for s in [
            "Dentiste 14h",
            "Dentiste à 14h",
            "Dentiste 14h à 16h",
            "Dentiste à 14h pendant 2h",
            "Rendre le livre à Paul à 14h",
        ] {
            assert!(
                matches!(calendar::written(s, sel, now), Some(Intent::Event { at, .. }) if at.format("%d/%m %H").to_string() == "15/01 14"),
                "{s}"
            )
        }
        assert!(
            matches!(calendar::written("Dentiste demain à 14h", sel, now), Some(Intent::Event { at, .. }) if at.date_naive() == now.date_naive() + chrono::Duration::days(1))
        );
    }
}
