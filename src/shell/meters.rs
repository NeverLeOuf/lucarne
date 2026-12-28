//! L'îlot des mesures : le nom de l'application au premier plan, puis l'état du PC.
use super::*;
use crate::tools::mesures::{Kind, Page};

#[derive(Default)]
pub(super) struct Meters {
    words: Vec<(Word, f32, f32, f32)>, // ce qu'il voudrait montrer : (mot, largeur normale, largeur compacte, jauge)
    pub shown: Vec<(Word, f32, bool)>, // (mot, largeur effective, mode compact)
    gauged: Vec<Meter>,                // mesures qui ont la place pour leur courbe ou leur anneau
}
impl Island for Meters {
    fn want(&mut self, p: &Painter, cx: &Look, w: &mut place::Want) {
        self.words =
            cx.v.front_name()
                .map(|n| {
                    let full = width(p, &n, semi(13.0)).min(156.0) + 18.0;
                    let compact = width(p, &n, semi(13.0)).min(92.0) + 16.0;
                    (Word::Front, full, compact, 0.0)
                })
                .into_iter()
                .collect();
        if cx.v.cfg.labels() {
            self.words
                .extend(crate::config::METERS.iter().filter_map(|n| {
                    let ww = wide(p, *n, cx)?;
                    Some((Word::Meter(*n), ww, ww, gauge_w(*n)))
                }))
        }
        w.words = self.words.iter().map(|w| (w.1, w.2, w.3)).collect();
    }
    fn got(&mut self, plan: &place::Plan) {
        self.shown.clear();
        self.gauged.clear();
        for ((word, fw, cw, g), kept) in self.words.drain(..).zip(&plan.words) {
            match (word, kept) {
                (_, Some(place::Fit::Full { gauge })) => {
                    self.shown
                        .push((word, if *gauge { fw + g } else { fw }, false));
                    if *gauge && let Word::Meter(n) = word {
                        self.gauged.push(n)
                    }
                }
                (_, Some(place::Fit::Compact)) => {
                    self.shown.push((word, cw.min(fw), true));
                }
                (_, None) => {}
            }
        }
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let (resp, h) = hot(ui, cx.reach(r, Slot::Meters), "widgets");
        let mut x = r.left() + 16.0;
        let m = ui.input(|i| i.pointer.hover_pos());
        let mut over = None;
        for (word, w, _) in self.shown.clone() {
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
                Word::Meter(name) => name,
            };
            let Some((g, s)) = read(name, cx) else {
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
                over = Some(name);
                cx.peek.hover = Some((
                    format!("widget {name:?}"),
                    format!("{tip}\nClic : {}", hint(name)),
                    x + w / 2.0 - 8.0,
                ))
            }
            x += w;
        }
        if resp.clicked() && self.shown.iter().any(|w| matches!(w.0, Word::Meter(_))) {
            cx.peek.dismiss();
            // Au bord de l'îlot, entre deux mesures : la première.
            let first = self.shown.iter().find_map(|w| match w.0 {
                Word::Meter(n) => Some(n),
                _ => None,
            });
            if let Some(n) = over.or(first) {
                go(n, cx)
            }
        }
        if resp.secondary_clicked() {
            cx.peek.dismiss();
            cx.ask(Ask::BarMenu(Slot::Meters))
        }
    }
}
/// Le Moniteur, à la page voulue ; un panneau ouvert lui laisse la place.
pub(super) fn watch(p: Page, cx: &mut Cx) {
    cx.s.act(Action::Monitor(p));
    cx.go(Open::None)
}
/// Où mène le clic sur une mesure : là où l'on en sait plus.
fn go(n: Meter, cx: &mut Cx) {
    match n {
        Meter::Cpu => watch(Page::One(Kind::Cpu), cx),
        Meter::Ram => watch(Page::One(Kind::Ram), cx),
        Meter::Weather => cx.ask(Ask::Hub(hub::DAY)),
    }
}
/// Ce que fait le clic, dit au survol.
fn hint(n: Meter) -> &'static str {
    match n {
        Meter::Cpu => "ce qui occupe le processeur",
        Meter::Ram => "ce qui prend la mémoire",
        Meter::Weather => "ta journée",
    }
}
/// Icône et valeur d'une mesure ; rien si le PC ne la donne pas.
fn read(name: Meter, cx: &Look) -> Option<(&'static str, String)> {
    let pct = |v: &[f32]| v.last().map(|x| format!("{:.0} %", x * 100.0));
    Some(match name {
        Meter::Cpu => (ic::CPU, pct(&cx.v.cpu)?),
        Meter::Ram => (ic::MEMORY, pct(&cx.v.ram)?),
        Meter::Weather => {
            let w = cx.v.weather.as_ref()?;
            (sky(w.code, w.day).0, format!("{:.0}°", w.temp))
        }
    })
}
/// Mot affiché à la place d'une icône trop obscure, et explication au survol.
fn label(name: Meter) -> (&'static str, &'static str) {
    match name {
        Meter::Cpu => ("CPU", "Processeur utilisé"),
        Meter::Ram => ("RAM", "Mémoire utilisée"),
        Meter::Weather => ("", "Météo"),
    }
}
fn wide(p: &Painter, name: Meter, cx: &Look) -> Option<f32> {
    let (_, s) = read(name, cx)?;
    let k = label(name).0;
    // Chiffres comptés à la même largeur, deux au moins : rien ne danse, les écarts restent égaux.
    let s = s.replace(|c: char| c.is_ascii_digit(), "0");
    let s = if s.starts_with("0 ") {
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
        Meter::Ram => 20.0,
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
        _ => None,
    };
    if let Some(f) = full {
        ring(p, at + vec2(7.0, 0.0), 6.0, f, 2.5, c, t.raised)
    }
}
