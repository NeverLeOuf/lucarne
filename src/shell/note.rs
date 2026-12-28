//! Un seul champ pour ce qu'on veut noter : un rendez-vous, une tâche, un minuteur. Il dit au fur et à mesure ce qu'il a compris.
//! Le même sert à changer un rendez-vous : on clique dessus, et il s'écrit ici.
use super::*;
use crate::{agendas, query::Intent, state::Back};

#[derive(Default)]
pub(super) struct Note {
    pub text: String,
    pub pin: Option<DateTime<Local>>, // heure choisie sur la ligne
    pub aim: bool,                    // le champ prend le clavier dès qu'il est là
    edit: Option<Event>,              // celui qu'on change
    fresh: Option<(String, f64)>,     // ce qui vient d'arriver dans la liste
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
#[allow(clippy::type_complexity)]
fn changed(
    e: &Event,
    s: &str,
    now: DateTime<Local>,
) -> Option<(String, DateTime<Local>, Option<DateTime<Local>>)> {
    let s = s.trim();
    // Rien n'a bougé après le nom : seul le nom change.
    let tail = spelled(e, now).strip_prefix(&e.title)?.to_owned();
    if let Some(name) = s.strip_suffix(&tail) {
        let name = name.trim();
        return (!name.is_empty()).then(|| (name.into(), e.at, e.end));
    }
    // Le nom n'a pas bougé : une heure écrite dedans n'est pas la sienne.
    let (name, rest) = match s.strip_prefix(&e.title) {
        Some(rest) => (Some(e.title.clone()), format!("x{rest}")),
        None => (None, s.to_owned()),
    };
    match calendar::written(&rest, e.at.date_naive(), now)? {
        Intent::Event { title, at, end } => Some((name.unwrap_or(title), at, end)),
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
    /// Renonce à ce qui est commencé. Vrai s'il y avait quelque chose.
    pub fn close(&mut self) -> bool {
        let was = self.edit.is_some() || self.pin.is_some();
        if was {
            *self = Note::default()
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
        *self = Note {
            text: spelled(e, cx.clock),
            aim: true,
            edit: Some(e.clone()),
            ..Default::default()
        };
        true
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
            (Some(Some((_, at, end))), _) => (ic::PENCIL_SIMPLE, agendas::when(*at, *end, now)),
            (Some(None), _) => (ic::INFO, "Il manque l'heure".into()),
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
        if go {
            if let Some(e) = &self.edit {
                if let Some(Some((title, at, end))) = edit {
                    agendas::edit(cx.s, e, &title, at, end);
                    *self = Note {
                        fresh: Some((title.clone(), cx.now)),
                        ..Default::default()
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
            return s.save_store();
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
    s.save_store();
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
        let at = now + chrono::Duration::hours(3);
        assert!(
            matches!(meaning("Sport", today, Some(at), now), Some(Intent::Event { at: a, .. }) if a == at)
        );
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
        let c = |s: &str| changed(&e, s, now);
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
        assert_eq!(c("24/12 16h-17h"), None);
    }
}
