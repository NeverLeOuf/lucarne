//! L'îlot des mesures : le nom de l'application au premier plan, puis l'état du PC.
use super::*;

#[derive(Default)]
pub(super) struct Meters {
    words: Vec<(Word, f32, f32)>, // ce qu'il voudrait montrer, sa largeur, et celle de sa jauge
    pub shown: Vec<(Word, f32)>,
    pub lost: Vec<Meter>, // mesures sans place dans la barre
    gauged: Vec<Meter>,   // mesures qui ont la place pour leur courbe ou leur anneau
}
impl Island for Meters {
    fn want(&mut self, p: &Painter, cx: &Look, w: &mut place::Want) {
        let c = &cx.v.cfg;
        self.words =
            cx.v.front_name()
                .map(|n| (Word::Front, width(p, &n, semi(13.0)).min(160.0) + 18.0, 0.0))
                .into_iter()
                .collect();
        if !c.info_in_pill() {
            self.words.extend(c.widgets.iter().filter_map(|n| {
                Some((
                    Word::Meter(*n),
                    wide(p, *n, cx)?,
                    if c.gauges { gauge_w(*n) } else { 0.0 },
                ))
            }))
        }
        for &wid in &c.studio {
            let (_, short, _, _) = studio::live(wid, cx);
            let sample = short.replace(|ch: char| ch.is_ascii_digit(), "0");
            let sw = (width(p, &sample, semi(12.0)).min(156.0)) + 34.0;
            self.words.push((Word::Studio(wid), sw, 0.0));
        }
        w.words = self.words.iter().map(|w| (w.1, w.2)).collect();
    }
    fn got(&mut self, plan: &place::Plan) {
        self.shown.clear();
        self.lost.clear();
        self.gauged.clear();
        for ((word, w, g), kept) in self.words.drain(..).zip(&plan.words) {
            match (word, kept) {
                (_, Some(gauge)) => {
                    self.shown.push((word, if *gauge { w + g } else { w }));
                    if *gauge && let Word::Meter(n) = word {
                        self.gauged.push(n)
                    }
                }
                (Word::Meter(n), None) => self.lost.push(n),
                (Word::Front | Word::Studio(_), None) => {}
            }
        }
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let (resp, h) = hot(ui, cx.reach(r, Slot::Meters), "widgets");
        let mut x = r.left() + 16.0;
        let m = ui.input(|i| i.pointer.hover_pos());
        for (word, w) in self.shown.clone() {
            let name = match word {
                Word::Front => {
                    let q = Rect::from_min_size(pos2(x - 8.0, r.top()), vec2(w, r.height()));
                    let (b, h) = hot(ui, cx.reach(q, Slot::Meters), "menu-application");
                    rr(
                        ui.painter(),
                        q.shrink2(vec2(1.0, 4.0)),
                        R_CTRL,
                        t.raised.gamma_multiply(h),
                    );
                    let s = cx.v.front_name().unwrap_or_default();
                    text_clip(
                        ui.painter(),
                        pos2(x, r.center().y),
                        Align2::LEFT_CENTER,
                        &s,
                        semi(13.0),
                        t.text,
                        w - 16.0,
                    );
                    if b.hovered() {
                        cx.peek.hover = Some((
                            "widget menu".into(),
                            format!("{s}\nClic : ses menus"),
                            q.center().x,
                        ))
                    }
                    if b.clicked() {
                        glow(ui, &b, q.shrink2(vec2(1.0, 4.0)), 10.0);
                        cx.peek.dismiss();
                        cx.ask(Ask::Front)
                    }
                    if b.secondary_clicked() {
                        cx.peek.dismiss();
                        cx.ask(Ask::BarMenu(Slot::Meters));
                    }
                    x += w;
                    continue;
                }
                Word::Studio(wid) => {
                    let q = Rect::from_min_size(pos2(x - 8.0, r.top()), vec2(w, r.height()));
                    let (b, h) = hot(ui, cx.reach(q, Slot::Meters), ("studio-ilot", wid));
                    rr(
                        ui.painter(),
                        q.shrink2(vec2(2.0, 4.0)),
                        R_CTRL,
                        t.raised.gamma_multiply(0.35 + 0.55 * h),
                    );
                    let (g, short, detail, warn) = studio::live(wid, cx);
                    text(
                        ui.painter(),
                        pos2(x + 4.0, r.center().y),
                        Align2::CENTER_CENTER,
                        g,
                        icon(14.0),
                        if warn { t.warn } else { t.accent },
                    );
                    text_clip(
                        ui.painter(),
                        pos2(x + 16.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &short,
                        semi(12.0),
                        if warn { t.warn } else { t.text },
                        (w - 28.0).max(16.0),
                    );
                    if b.hovered() {
                        cx.peek.hover = Some((
                            format!("widget {wid:?}"),
                            format!(
                                "{} — {detail}\nClic : ouvrir · Clic droit : menu",
                                wid.title()
                            ),
                            q.center().x,
                        ))
                    }
                    if b.clicked() {
                        glow(ui, &b, q.shrink2(vec2(2.0, 4.0)), 10.0);
                        cx.peek.dismiss();
                        match wid {
                            Module::Media => cx.toggle(Open::Music),
                            Module::Perf => cx.toggle(Open::Monitor),
                            Module::Weather => cx.toggle(Open::Calendar),
                            Module::Ai if agents::brief(cx.v, cx.clock).is_some() => {
                                cx.toggle(Open::Agents)
                            }
                            Module::Ai => cx.ask(Ask::Settings("Données")),
                            Module::ScreenTime => cx.ask(Ask::Hub(0)),
                            Module::Controls => cx.toggle(Open::Quick),
                        }
                    }
                    if b.secondary_clicked() {
                        cx.peek.dismiss();
                        cx.ask(Ask::BarMenu(Slot::Meters));
                    }
                    x += w;
                    continue;
                }
                Word::Meter(name) => name,
            };
            let Some((g, s, _)) = read(name, cx) else {
                continue;
            };
            let (k, tip) = label(name);
            let high = matches!(name, Meter::Cpu | Meter::Ram)
                && s.trim_end_matches(" %")
                    .parse::<f32>()
                    .is_ok_and(|v| v > 88.0);
            let y = r.center().y;
            let at = if k.is_empty() {
                text(
                    ui.painter(),
                    pos2(x + 8.0, y),
                    Align2::CENTER_CENTER,
                    g,
                    icon(18.0),
                    if high { t.warn } else { t.accent },
                );
                x + 20.0
            } else {
                text(
                    ui.painter(),
                    pos2(x, y),
                    Align2::LEFT_CENTER,
                    k,
                    regular(12.0),
                    t.dim,
                )
                .right()
                    + 5.0
            };
            let at = if self.gauged.contains(&name) {
                gauge(
                    ui.painter(),
                    name,
                    pos2(at + 1.0, y),
                    if high { t.warn } else { t.accent },
                    cx,
                );
                at + gauge_w(name)
            } else {
                at
            };
            text(
                ui.painter(),
                pos2(at, y),
                Align2::LEFT_CENTER,
                s,
                semi(12.0),
                if high {
                    t.warn
                } else {
                    t.dim.lerp_to_gamma(t.text, 0.7 + 0.3 * h)
                },
            );
            if resp.hovered() && m.is_some_and(|m| m.x >= x - 8.0 && m.x < x + w - 8.0) {
                cx.peek.hover = Some((
                    format!("widget {name:?}"),
                    format!("{tip}\nClic : tout voir"),
                    x + w / 2.0 - 8.0,
                ))
            }
            x += w;
        }
        if resp.clicked() && self.shown.iter().any(|w| matches!(w.0, Word::Meter(_))) {
            cx.peek.dismiss();
            cx.toggle(Open::Monitor)
        }
        if resp.secondary_clicked() {
            cx.peek.dismiss();
            cx.ask(Ask::BarMenu(Slot::Meters))
        }
    }
}
/// Icône, valeur et largeur d'une mesure ; rien si le PC ne la donne pas.
fn read(name: Meter, cx: &Look) -> Option<(&'static str, String, f32)> {
    let pct = |v: &[f32]| v.last().map(|x| (format!("{:.0} %", x * 100.0), 40.0));
    Some(match name {
        Meter::Cpu => {
            let (s, w) = pct(&cx.v.cpu)?;
            (ic::CPU, s, w)
        }
        Meter::Ram => {
            let (s, w) = pct(&cx.v.ram)?;
            (ic::MEMORY, s, w)
        }
        Meter::Net => (
            ic::ARROW_DOWN,
            format!("{}/s", human(*cx.v.down.last()? as u64)),
            62.0,
        ),
        Meter::Up => (
            ic::ARROW_UP,
            format!("{}/s", human(*cx.v.up.last()? as u64)),
            62.0,
        ),
        Meter::Temp => (
            ic::THERMOMETER,
            format!("{:.0} °C", cx.s.get().stats.temp?),
            42.0,
        ),
        Meter::Disk => {
            let d = cx.s.get();
            let x = d.stats.disks.first()?;
            (ic::HARD_DRIVE, human(x.2 - x.1), 48.0)
        }
        Meter::Weather => {
            let w = cx.v.weather.as_ref()?;
            (sky(w.code, w.day).0, format!("{:.0}°", w.temp), 28.0)
        }
        Meter::Todo => (
            ic::CHECK_CIRCLE,
            cx.v.todos.iter().filter(|t| !t.done).count().to_string(),
            14.0,
        ),
        Meter::Event => {
            let e =
                cx.v.events
                    .iter()
                    .filter(|e| !e.all_day && e.at > Local::now())
                    .min_by_key(|e| e.at)?;
            (
                ic::CALENDAR_BLANK,
                format!(
                    "{} {}",
                    e.at.format("%H:%M"),
                    e.title.chars().take(10).collect::<String>()
                ),
                110.0,
            )
        }
        Meter::Uptime => {
            let u = cx.s.get().stats.uptime;
            (
                ic::HOURGLASS,
                format!("{} h {:02}", u / 3600, u / 60 % 60),
                60.0,
            )
        }
    })
}
/// Mot affiché à la place d'une icône trop obscure, et explication au survol.
fn label(name: Meter) -> (&'static str, &'static str) {
    match name {
        Meter::Cpu => ("CPU", "Processeur utilisé"),
        Meter::Ram => ("RAM", "Mémoire utilisée"),
        Meter::Net => ("", "Vitesse de réception"),
        Meter::Up => ("", "Vitesse d'envoi"),
        Meter::Temp => ("", "Température du processeur"),
        Meter::Disk => ("Libre", "Place libre sur le disque"),
        Meter::Weather => ("", "Météo"),
        Meter::Todo => ("À faire", "Tâches en attente"),
        Meter::Event => ("", "Prochain rendez-vous"),
        Meter::Uptime => ("Allumé", "Durée depuis l'allumage"),
    }
}
fn wide(p: &Painter, name: Meter, cx: &Look) -> Option<f32> {
    let (_, s, _) = read(name, cx)?;
    let k = label(name).0;
    // Chiffres comptés à la même largeur, deux au moins : rien ne danse, les écarts restent égaux.
    let s = s.replace(|c: char| c.is_ascii_digit(), "0");
    let s = if name != Meter::Todo && s.starts_with("0 ") {
        format!("0{s}")
    } else {
        s
    };
    Some(
        width(p, &s, semi(12.0))
            + if k.is_empty() {
                22.0
            } else {
                width(p, k, regular(12.0)) + 5.0
            }
            + 16.0,
    )
}
/// Place d'une petite jauge entre le mot et le chiffre.
fn gauge_w(name: Meter) -> f32 {
    match name {
        Meter::Cpu => 34.0,
        Meter::Ram | Meter::Disk => 20.0,
        _ => 0.0,
    }
}
fn gauge(p: &Painter, name: Meter, at: Pos2, c: Color32, cx: &Look) {
    let t = cx.t;
    let full = match name {
        Meter::Cpu => {
            return sparkline(
                p,
                Rect::from_min_size(at - vec2(0.0, 7.0), vec2(28.0, 14.0)),
                &cx.v.cpu[cx.v.cpu.len().saturating_sub(20)..],
                c,
            );
        }
        Meter::Ram => cx.v.ram.last().copied(),
        Meter::Disk => {
            cx.s.get()
                .stats
                .disks
                .first()
                .map(|d| d.1 as f32 / d.2.max(1) as f32)
        }
        _ => None,
    };
    if let Some(f) = full {
        ring(p, at + vec2(7.0, 0.0), 6.0, f, 2.5, c, t.raised)
    }
}
