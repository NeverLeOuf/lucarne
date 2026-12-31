//! L'îlot des statuts permanents à droite : icônes indépendantes (Wi-Fi, Bluetooth, Volume, Batterie, Notifications, Heure),
//! chacune ouvrant son mini-panneau dédié.
use super::*;

#[derive(Default)]
pub(super) struct Status {
    pos: Vec<(&'static str, f32)>,
    trays: Vec<(String, f32)>,
}
impl Status {
    /// Centre horizontal d'un bouton de statut (ou d'un module de droite), pour ancrer son mini-panneau juste dessous.
    pub fn x_of(&self, what: &str) -> Option<f32> {
        self.pos.iter().find(|(k, _)| *k == what).map(|(_, x)| *x)
    }
    /// Centre d'une icône d'arrière-plan, pour que son menu tombe dessous.
    pub fn tray_x(&self, id: &str) -> Option<f32> {
        self.trays.iter().find(|(k, _)| k == id).map(|(_, x)| *x)
    }
}
impl Island for Status {
    fn want(&mut self, p: &Painter, cx: &Look, w: &mut place::Want) {
        // Tout demander, puis céder la météo, l'effort, puis les icônes d'arrière-plan si l'écran est trop étroit.
        let all = zones(p, cx, 0);
        w.tray = tray::wide(cx.v.tray.len());
        w.buttons = all.iter().map(|z| z.4).sum::<f32>() + w.tray;
        w.soft = SOFT.map(|k| all.iter().find(|z| z.0 == k).map_or(0.0, |z| z.4))
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let mut x = r.left() + 8.0;
        self.pos.clear();
        self.trays.clear();
        let n = cx.v.tray.len();
        let keep = if cx.v.tray_keep == 0 {
            n
        } else {
            cx.v.tray_keep.min(n)
        };
        let more = keep < n && keep > 0;
        let show = if more { keep - 1 } else { keep };
        let tw = tray::wide(show) + if more { 32.0 } else { 0.0 };
        if tw > 0.0 {
            self.trays = tray::icons(
                ui,
                Rect::from_min_size(pos2(x, r.top()), vec2(tw, r.height())),
                cx,
                show,
                more.then_some(n - show),
            );
            x += tw;
        }
        let p = ui.painter().clone();
        for (i, (what, g, s, tip, w)) in zones(&p, cx, cx.v.slim).into_iter().enumerate() {
            let q = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            self.pos.push((what, q.center().x));
            let (resp, h) = hot(ui, cx.reach(q, Slot::Status), ("etat", i));
            if resp.clicked() {
                glow(ui, &resp, q.shrink2(vec2(1.0, 4.0)), 10.0)
            }
            rr(
                ui.painter(),
                q.shrink2(vec2(1.0, 4.0)),
                R_CTRL,
                t.raised.gamma_multiply(h),
            );
            let warn = (what == "son" && cx.v.st.muted)
                || g == ic::MICROPHONE_SLASH
                || g == ic::BATTERY_LOW;
            let c = if warn {
                t.warn
            } else if what == "heure" {
                t.text
            } else {
                t.dim.lerp_to_gamma(t.text, 0.75 + 0.25 * h)
            };
            if what == "reseau" && i > 0 {
                ui.painter().vline(
                    q.left(),
                    Rangef::point(q.center().y).expand(8.0),
                    Stroke::new(1.0, t.line),
                );
            }
            if what == "effort" {
                let [cpu, ram] = cx.v.effort.unwrap_or_default().map(|x| x as f32 / 16.0);
                let id = ui.scope_id().with("effort");
                let cpu = glide(ui.ctx(), id, cpu, 0.6);
                let hot = cpu.max(ram) > 0.9;
                ring(
                    ui.painter(),
                    q.center(),
                    8.0,
                    cpu.max(0.04),
                    2.5,
                    if hot { t.call() } else { t.accent },
                    t.raised,
                );
                ui.painter().circle_filled(
                    q.center(),
                    2.0,
                    if ram > 0.9 { t.call() } else { t.dim },
                );
            } else if what == "heure" {
                // Date + heure en tabular-nums (zéro saut d'une minute à l'autre).
                let clk = text(
                    ui.painter(),
                    pos2(q.right() - 8.0, q.center().y),
                    Align2::RIGHT_CENTER,
                    cx.clock.format("%H:%M"),
                    semi(13.0),
                    t.text,
                );
                text(
                    ui.painter(),
                    pos2(clk.left() - 8.0, q.center().y),
                    Align2::RIGHT_CENTER,
                    s,
                    regular(13.0),
                    t.dim,
                );
            } else {
                let mid = if s.is_empty() { q.center().x } else { x + 15.0 };
                text(
                    ui.painter(),
                    pos2(mid, q.center().y),
                    Align2::CENTER_CENTER,
                    g,
                    icon(18.0),
                    c,
                );
                if !s.is_empty() {
                    text(
                        ui.painter(),
                        pos2(x + 28.0, q.center().y),
                        Align2::LEFT_CENTER,
                        s,
                        semi(12.0),
                        c,
                    );
                }
            }
            if resp.hovered() {
                cx.peek.hover = Some((format!("etat {i}"), tip, q.center().x))
            }
            if resp.clicked() {
                cx.peek.dismiss();
                match what {
                    "reseau" => cx.ask(Ask::State(Open::Net)),
                    "bluetooth" => cx.ask(Ask::State(Open::Bluetooth)),
                    "heure" | "temps" => cx.ask(Ask::Aside(what, hub::DAY)),
                    "effort" => cx.s.act(Action::Monitor(crate::tools::mesures::Page::All)),
                    "notifs" => cx.ask(Ask::Aside(what, hub::NOTIFS)),
                    "son" => cx.ask(Ask::State(Open::Sound)),
                    _ => cx.ask(Ask::Aside(what, hub::CONTROLS)),
                }
            }
            if resp.secondary_clicked() {
                cx.peek.dismiss();
                cx.ask(Ask::BarMenu(Slot::Status));
            }
            // Molette : volume.
            let d = ui.input(|i| i.smooth_scroll_delta().y);
            if what == "son" && resp.hovered() && d != 0.0 {
                let v = (cx.v.st.vol + d / 900.0).clamp(0.0, 1.0);
                cx.volume(ui, v);
                cx.learn(Tip::Quick);
            }
            x += w;
        }
    }
}
/// Ce qui s'efface sur un petit écran plein, dans l'ordre.
const SOFT: [&str; 2] = ["temps", "effort"];
/// Zones de l'îlot, sans les `slim` premières de `SOFT` : (nom, icône, texte, explication, largeur). Les états passagers (micro coupé, silence,
/// éveil) s'ajoutent aux boutons choisis tant qu'ils durent.
fn zones(
    p: &Painter,
    cx: &Look,
    slim: usize,
) -> Vec<(&'static str, &'static str, String, String, f32)> {
    let s = &cx.v.st;
    let mut v = vec![];
    // Sur une barre continue, chaque état est une icône à sa place, à distance égale : le volume se lit à son dessin, et son
    // chiffre au survol.
    let calm = cx.v.cfg.strip() || cx.v.cfg.single();
    let one = |w: f32| if calm { 36.0 } else { w };
    // Le temps qu'il fait et l'effort du PC, d'abord : on les lit, on n'y touche presque jamais.
    if cx.v.cfg.single() {
        if let Some(w) =
            cx.v.weather
                .as_ref()
                .filter(|_| cx.v.cfg.weather && slim < 1)
        {
            let (g, say) = sky(w.code, w.day);
            let deg = format!("{:.0}°", w.temp);
            let wide = 28.0 + width(p, &deg, semi(12.0)) + 8.0;
            v.push((
                "temps",
                g,
                deg,
                format!("{say} · {}\nClic : ta journée", w.place),
                wide,
            ))
        }
        if let Some(e) = cx.v.effort.filter(|_| slim < 2) {
            let [cpu, ram] = e.map(|x| x as f32 / 16.0);
            let say = if ram > 0.9 {
                "Mémoire presque pleine"
            } else if cpu > 0.85 {
                "Ton PC travaille dur"
            } else if cpu > 0.4 {
                "Ton PC est occupé"
            } else {
                "Ton PC est tranquille"
            };
            v.push((
                "effort",
                "",
                String::new(),
                format!("{say}\nClic : le Moniteur"),
                36.0,
            ))
        }
    }
    let (g, net) = cx.v.net();
    v.push((
        "reseau",
        g,
        String::new(),
        format!("{net}\nClic : choisir un réseau"),
        one(30.0),
    ));
    if s.bt.is_some() {
        let (g, tip) = if let Some((n, b)) = &s.bt_dev {
            let bat = b.map_or(String::new(), |b| format!(" ({b} %)"));
            (ic::HEADPHONES, format!("{n}{bat}\nClic : Bluetooth"))
        } else if s.bt == Some(true) {
            (ic::BLUETOOTH, "Bluetooth activé\nClic : Bluetooth".into())
        } else {
            (
                ic::BLUETOOTH_SLASH,
                "Bluetooth désactivé\nClic : Bluetooth".into(),
            )
        };
        v.push(("bluetooth", g, String::new(), tip, one(28.0)))
    }
    if cx.v.awake {
        v.push((
            "eveil",
            ic::COFFEE,
            String::new(),
            "Le PC reste éveillé\nClic : les contrôles".into(),
            one(28.0),
        ))
    }
    if s.mic_muted {
        v.push((
            "micro",
            ic::MICROPHONE_SLASH,
            String::new(),
            "Micro coupé\nClic : les contrôles".into(),
            one(28.0),
        ))
    }
    if let Some((b, ch)) = s.battery {
        v.push((
            "batterie",
            if ch {
                ic::BATTERY_CHARGING
            } else if b > 0.5 {
                ic::BATTERY_HIGH
            } else {
                ic::BATTERY_LOW
            },
            format!("{:.0} %", b * 100.0),
            format!(
                "{}\nClic : les contrôles",
                if ch { "Batterie en charge" } else { "Batterie" }
            ),
            66.0,
        ))
    }
    {
        v.push((
            "son",
            vol_icon(s.vol, s.muted),
            if calm {
                String::new()
            } else if s.muted {
                "Coupé".into()
            } else {
                format!("{:.0} %", s.vol * 100.0)
            },
            format!(
                "Son · {}\nClic : volume par application · Molette : régler",
                if s.muted {
                    "coupé".into()
                } else {
                    format!("{:.0} %", s.vol * 100.0)
                }
            ),
            one(if s.muted { 74.0 } else { 68.0 }),
        ))
    }
    {
        let n = cx.v.notifs.len();
        let say = if cx.v.quiet {
            "Silence : notifications en attente".into()
        } else if n > 1 {
            format!("{n} notifications")
        } else if n == 1 {
            "1 notification".into()
        } else {
            "Aucune notification".to_owned()
        };
        v.push((
            "notifs",
            if cx.v.quiet { ic::BELL_SLASH } else { ic::BELL },
            if n > 0 {
                n.min(99).to_string()
            } else {
                String::new()
            },
            format!("{say}\nClic : les voir"),
            if n > 9 {
                50.0
            } else if n > 0 {
                43.0
            } else {
                one(30.0)
            },
        ));
    }
    if cx.v.cfg.clock_in_status() {
        let day = format!("{} {}", day_short(cx.clock.weekday()), cx.clock.day());
        let cw = width(p, &day, regular(13.0)) + 8.0 + width(p, "00:00", semi(13.0)) + 16.0;
        v.push((
            "heure",
            "",
            day,
            "Date et heure\nClic : ta journée".into(),
            cw,
        ));
    }
    v
}
