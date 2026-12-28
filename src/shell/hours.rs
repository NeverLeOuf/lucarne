//! La journée sur une ligne : ce qui vient, le temps qu'il fait, et les heures. Survolée, une heure dit ce qui est prévu ou combien
//! de temps est libre ; un clic la choisit pour un rendez-vous.
use super::*;
use chrono::TimeZone;

/// Hauteur du bandeau dans la Journée : la phrase seule, puis avec la ligne des heures.
const LOW: f32 = 24.0;
const TALL: f32 = 64.0;
/// La ligne commence là où s'aligne le texte du panneau.
const INSET: f32 = 16.0;
/// On pose un rendez-vous au quart d'heure.
const SNAP: f32 = 4.0;
/// Sans fin connue, un rendez-vous occupe une demi-heure.
const HALF: i64 = 30;

pub(super) fn hour_of(t: DateTime<Local>) -> f32 {
    t.hour() as f32 + t.minute() as f32 / 60.0
}
/// Un instant du jour, en heures depuis minuit.
pub(super) fn at(day: NaiveDate, hour: f32) -> DateTime<Local> {
    let n = day.and_hms_opt(0, 0, 0).unwrap_or_default()
        + chrono::Duration::seconds((hour.clamp(0.0, 23.999) * 3600.0) as i64);
    // Une heure sautée au changement d'heure n'existe pas : la suivante la remplace.
    Local
        .from_local_datetime(&n)
        .earliest()
        .or_else(|| {
            Local
                .from_local_datetime(&(n + chrono::Duration::hours(1)))
                .earliest()
        })
        .unwrap_or_else(Local::now)
}

/// « 2 h 15 », « 45 min ».
fn span(m: i64) -> String {
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}
/// Ce qu'il faut savoir à cette heure-là : une phrase, et sa suite. `live` : c'est maintenant, pas une heure qu'on survole.
pub(super) fn outlook(
    events: &[Event],
    at: DateTime<Local>,
    live: bool,
    now: DateTime<Local>,
) -> (String, String) {
    let day = at.date_naive();
    let end = |e: &Event| e.end.unwrap_or(e.at + chrono::Duration::minutes(HALF));
    let mut v: Vec<&Event> = events.iter().filter(|e| !e.all_day && e.on(day)).collect();
    v.sort_by_key(|e| e.at);
    if let Some(e) = v.iter().rfind(|e| e.at <= at && at < end(e)) {
        let sub = match e.end {
            Some(x) => format!("jusqu'à {}", x.format("%H:%M")),
            None => format!("à {}", e.at.format("%H:%M")),
        };
        return (e.title.clone(), sub);
    }
    if let Some(e) = v.iter().find(|e| e.at > at) {
        return (
            if live {
                format!("Libre jusqu'à {}", e.at.format("%H:%M"))
            } else {
                format!(
                    "Libre pendant {}",
                    span(((e.at - at).num_seconds() + 59) / 60)
                )
            },
            format!("puis {}, à {}", e.title, e.at.format("%H:%M")),
        );
    }
    if !live {
        return if at < now {
            ("Rien de noté".into(), String::new())
        } else {
            ("Libre".into(), "Clique pour prévoir quelque chose".into())
        };
    }
    (
        if v.is_empty() {
            "Rien de prévu aujourd'hui"
        } else {
            "Plus rien aujourd'hui"
        }
        .into(),
        String::new(),
    )
}

/// La nuit ne prend de place que si elle sert : la ligne part de 6 h, ou de plus tôt s'il s'y passe quelque chose.
pub(super) fn first(v: &View, day: NaiveDate, now: DateTime<Local>) -> f32 {
    v.events
        .iter()
        .filter(|e| !e.all_day && e.on(day))
        .map(|e| {
            if e.at.date_naive() < day {
                0.0
            } else {
                hour_of(e.at)
            }
        })
        .chain((day == now.date_naive()).then(|| hour_of(now)))
        .fold(6.0, f32::min)
        .floor()
}
/// Où tombe une heure sur la ligne.
pub(super) fn x_of(r: Rect, from: f32, hour: f32) -> f32 {
    remap(hour, from..=24.0, r.left() + INSET..=r.right() - INSET)
}

/// La ligne n'est là que si elle a quelque chose à montrer. Ce qui dure toute la journée n'y tient pas.
pub(super) fn busy(v: &View, day: NaiveDate) -> bool {
    v.events.iter().any(|e| !e.all_day && e.on(day))
}
/// Hauteur du bandeau, ligne dépliée de `k`.
pub(super) fn tall(k: f32) -> f32 {
    lerp(LOW..=TALL, k)
}

/// Ce qu'on y a fait.
#[derive(Default)]
pub(super) struct Told {
    pub picked: Option<DateTime<Local>>,
    pub plan: bool, // « Planifier », un jour sans rendez-vous
}
/// `pin` : un rendez-vous en train de s'écrire. `k` : où en est la ligne, qui se déplie ou se replie.
pub(super) fn draw(
    ui: &Ui,
    r: Rect,
    day: NaiveDate,
    pin: Option<DateTime<Local>>,
    k: f32,
    cx: &Look,
) -> Told {
    let (t, now) = (cx.t, cx.clock);
    let today = now.date_naive();
    let p = ui.painter();
    let id = ui.scope_id().with("heures");
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let lined = busy(cx.v, day);
    let from = first(cx.v, day, now);
    let x = |h: f32| x_of(r, from, h);
    let pin = pin.filter(|p| p.date_naive() == day);
    let at = resp
        .hover_pos()
        .or(resp.interact_pointer_pos())
        .filter(|_| ui.is_enabled() && lined)
        .map(|m| {
            let h = remap_clamp(m.x, x(from)..=x(24.0), from..=24.0);
            self::at(day, ((h * SNAP).round() / SNAP).min(23.75))
        });
    // La ligne : ce qui est passé s'efface, ce qui est prévu s'y pose.
    let y = r.top() + 36.0;
    let whole = p;
    let mut faded = p.clone();
    faded.multiply_opacity(k);
    let p = &faded;
    let past = if day == today {
        x(hour_of(now))
    } else {
        x(from)
    };
    let bar = |a: f32, b: f32, h: f32, c: Color32| {
        rr(
            p,
            Rect::from_min_max(pos2(a, y - h / 2.0), pos2(b.max(a + h), y + h / 2.0)),
            FULL,
            c,
        )
    };
    bar(x(from), x(24.0), 2.0, t.dim.gamma_multiply(0.24));
    bar(past, x(24.0), 2.0, t.dim.gamma_multiply(0.36));
    for e in cx.v.events.iter().filter(|e| !e.all_day && e.on(day)) {
        let a = if e.at.date_naive() < day {
            from
        } else {
            hour_of(e.at)
        };
        let b = match e.end {
            Some(x) if x.date_naive() > day => 24.0,
            Some(x) => hour_of(x),
            None => (a + HALF as f32 / 60.0).min(24.0),
        };
        let gone = day == today && b <= hour_of(now);
        bar(
            x(a),
            x(b),
            6.0,
            e.hue
                .map_or(t.accent, |h| feed_color(h, &t))
                .gamma_multiply(if gone { 0.4 } else { 1.0 }),
        );
    }
    for h in (0..=24).step_by(3).filter(|h| *h as f32 >= from) {
        text(
            p,
            pos2(x(h as f32), r.top() + 54.0),
            Align2::CENTER_CENTER,
            format!("{h} h"),
            regular(12.0),
            t.dim,
        );
    }
    if day == today {
        p.circle_filled(pos2(past, y), 4.0, t.text);
    }
    // L'heure montrée du doigt, ou celle du rendez-vous qu'on écrit.
    let on = fade(ui.ctx(), id.with("curseur"), at.or(pin).is_some(), 0.12);
    if let Some(h) = at.or(pin).map(hour_of).filter(|_| k > 0.0) {
        p.circle(
            pos2(x(h), y),
            6.0 * on,
            t.bg,
            Stroke::new(2.0 * on, t.accent),
        );
    }
    let p = whole;
    let (head, sub) = match (at, pin) {
        (Some(at), _) => {
            let (a, b) = outlook(&cx.v.events, at, false, now);
            (format!("{}   {a}", at.format("%H:%M")), b)
        }
        (_, Some(pin)) => (
            pin.format("%H:%M").to_string(),
            "Écris ce que c'est, puis Entrée".into(),
        ),
        _ if day == today => outlook(&cx.v.events, now, true, now),
        _ => {
            let n = cx.v.events.iter().filter(|e| e.on(day)).count();
            (
                match n {
                    0 => "Journée libre".into(),
                    1 => "Un rendez-vous".into(),
                    n => format!("{n} rendez-vous"),
                },
                format!(
                    "{} {}",
                    DAYS[day.weekday().num_days_from_monday() as usize],
                    day.day()
                ),
            )
        }
    };
    // Le temps d'aujourd'hui ne dit rien d'un autre jour : la rangée du dessous s'en charge.
    let mut edge = r.right() - INSET;
    let line = r.top() + 12.0;
    if let Some(w) = cx.v.weather.as_ref().filter(|_| day == today) {
        let a = text(
            p,
            pos2(edge, line),
            Align2::RIGHT_CENTER,
            format!("{:.0}°", w.temp),
            semi(15.0),
            t.text,
        );
        let b = text(
            p,
            pos2(a.left() - 8.0, line),
            Align2::RIGHT_CENTER,
            sky(w.code, w.day).1,
            regular(13.0),
            t.dim,
        );
        edge = b.left() - 16.0
    }
    let left = r.left() + INSET;
    text_clip(
        p,
        pos2(left, line),
        Align2::LEFT_CENTER,
        &head,
        semi(15.0),
        t.text,
        edge - left,
    );
    let mut left = left + width(p, &head, semi(15.0)) + 12.0;
    if !sub.is_empty() && edge - left > 48.0 {
        left = text_clip(
            p,
            pos2(left, line),
            Align2::LEFT_CENTER,
            &sub,
            regular(13.0),
            t.dim,
            edge - left,
        )
        .right()
            + 12.0;
    }
    // Rien à montrer sur la ligne : un mot suffit pour y poser quelque chose.
    let mut plan = false;
    if !lined && pin.is_none() {
        let say = "Planifier";
        let c = Rect::from_min_size(
            pos2(left - 4.0, line - 14.0),
            vec2(width(p, say, regular(13.0)) + 36.0, 28.0),
        );
        let (resp, h) = hot(ui, c, "planifier");
        rr(p, c, R_CTRL, t.raised.gamma_multiply(0.7 * h));
        let ink = t.dim.lerp_to_gamma(t.text, h);
        text(
            p,
            pos2(c.left() + 14.0, line),
            Align2::CENTER_CENTER,
            ic::PLUS,
            icon(12.0),
            ink,
        );
        text(
            p,
            pos2(c.left() + 24.0, line),
            Align2::LEFT_CENTER,
            say,
            regular(13.0),
            ink,
        );
        plan = resp.clicked()
    }
    let future = at.filter(|a| *a > now);
    if future.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand)
    }
    Told {
        picked: future.filter(|_| resp.clicked()),
        plan,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn la_journee_en_une_phrase() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let h = |x: f32| at(day, x);
        let ev = |t: &str, a: f32, b: Option<f32>| Event {
            title: t.into(),
            at: h(a),
            end: b.map(h),
            ..Default::default()
        };
        let v = [ev("Dentiste", 16.0, Some(17.0)), ev("Appel", 9.0, None)];
        let ask = |x: f32, live| outlook(&v, h(x), live, h(13.0)).0;
        assert_eq!(ask(13.0, true), "Libre jusqu'à 16:00");
        assert_eq!(ask(13.75, false), "Libre pendant 2 h 15");
        assert_eq!(ask(16.5, false), "Dentiste");
        assert_eq!(ask(9.25, false), "Appel");
        assert_eq!(ask(20.0, false), "Libre");
        assert_eq!(ask(17.0, true), "Plus rien aujourd'hui");
        assert_eq!(outlook(&[], h(8.0), false, h(13.0)).0, "Rien de noté");
        assert_eq!(
            outlook(&[], h(13.0), true, h(13.0)).0,
            "Rien de prévu aujourd'hui"
        );
    }
}
