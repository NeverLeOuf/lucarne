//! L'îlot des statuts permanents à droite : icônes indépendantes (Wi-Fi, Bluetooth, Volume, Batterie, Notifications, Heure),
//! chacune ouvrant son mini-panneau dédié.
use super::*;

#[derive(Default)]
pub(super) struct Status {
    pub tray: usize, // icônes de notification qui tiennent à côté de l'encoche
    pos: Vec<(&'static str, f32)>,
}
impl Status {
    /// Centre horizontal d'un bouton de statut, pour ancrer son mini-panneau juste dessous.
    pub fn x_of(&self, what: &str) -> Option<f32> {
        self.pos.iter().find(|(k, _)| *k == what).map(|(_, x)| *x)
    }
}
impl Island for Status {
    fn want(&mut self, p: &Painter, cx: &Look, w: &mut place::Want) {
        w.buttons = (!cx.v.cfg.status_in_pill()).then(|| zones(p, cx).iter().map(|z| z.4).sum());
        w.tray = if cx.v.cfg.tray { cx.v.tray.len() } else { 0 };
    }
    fn got(&mut self, plan: &place::Plan) {
        self.tray = plan.tray
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let tw = cx.tray_width();
        if tw > 0.0 {
            tray::icons(ui, r, cx)
        }
        let mut x = r.left() + tw + 8.0;
        self.pos.clear();
        let p = ui.painter().clone();
        for (i, (what, g, s, tip, w)) in zones(&p, cx).into_iter().enumerate() {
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
            if what == "heure" {
                // Date + heure en tabular-nums (zéro saut d'une minute à l'autre).
                let clk = text(
                    ui.painter(),
                    pos2(q.right() - 8.0, q.center().y),
                    Align2::RIGHT_CENTER,
                    cx.clock.format("%H:%M"),
                    semi(13.0),
                    t.text,
                );
                if cx.v.cfg.show_date {
                    text(
                        ui.painter(),
                        pos2(clk.left() - 8.0, q.center().y),
                        Align2::RIGHT_CENTER,
                        s,
                        regular(13.0),
                        t.dim,
                    );
                }
            } else {
                let mid = if s.is_empty() { q.center().x } else { x + 15.0 };
                if g == "?" {
                    ui.painter()
                        .circle_stroke(q.center(), 8.5, Stroke::new(1.4, c));
                    text(
                        ui.painter(),
                        q.center(),
                        Align2::CENTER_CENTER,
                        "?",
                        semi(12.0),
                        c,
                    );
                } else {
                    text(
                        ui.painter(),
                        pos2(mid, q.center().y),
                        Align2::CENTER_CENTER,
                        g,
                        icon(18.0),
                        c,
                    );
                }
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
                    "fichiers" => cx.s.act(Action::Tool(vec!["files".into()])),
                    "outils" => cx.ask(Ask::Hub(2)),
                    "reseau" => cx.toggle(Open::Net),
                    "bluetooth" => cx.toggle(Open::Bluetooth),
                    "batterie" => cx.toggle(Open::Power),
                    "heure" => cx.toggle(Open::Calendar),
                    "notifs" => cx.ask(Ask::Hub(4)),
                    "son" => cx.toggle(Open::Sound),
                    "guide" => cx.toggle(Open::Guide),
                    "reglages" => cx.toggle(Open::Prefs),
                    _ => cx.toggle(Open::Quick),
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
                cx.s.get().status.vol = v;
                cx.s.act(Action::Volume(v));
                cx.learn(Tip::Quick);
            }
            x += w;
        }
    }
}
/// Zones de l'îlot : (nom, icône, texte, explication, largeur). Les états passagers (micro coupé, silence,
/// éveil) s'ajoutent aux boutons choisis tant qu'ils durent.
fn zones(p: &Painter, cx: &Look) -> Vec<(&'static str, &'static str, String, String, f32)> {
    let s = &cx.v.st;
    let on = |n: Btn| cx.v.cfg.buttons.contains(&n);
    let mut v = vec![];
    if on(Btn::Files) {
        v.push((
            "fichiers",
            ic::FOLDER,
            String::new(),
            "Fichiers\nClic : ouvrir l'explorateur".into(),
            30.0,
        ))
    }
    if on(Btn::Tools) {
        v.push((
            "outils",
            ic::SQUARES_FOUR,
            String::new(),
            "Outils\nMinuteur, fichiers gardés, capture, copies".into(),
            30.0,
        ))
    }
    if on(Btn::Net) {
        let (g, net) = cx.v.net();
        v.push((
            "reseau",
            g,
            String::new(),
            format!("{net}\nClic : mini-panneau Réseau · Clic droit : menu"),
            30.0,
        ))
    }
    if on(Btn::Bluetooth) && s.bt.is_some() {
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
        v.push(("bluetooth", g, String::new(), tip, 28.0))
    }
    if cx.v.awake {
        v.push((
            "rapide",
            ic::COFFEE,
            String::new(),
            "Le PC reste éveillé\nClic : contrôles rapides".into(),
            28.0,
        ))
    }
    if s.mic_muted {
        v.push((
            "rapide",
            ic::MICROPHONE_SLASH,
            String::new(),
            "Micro coupé\nClic : contrôles rapides".into(),
            28.0,
        ))
    }
    if on(Btn::Battery)
        && let Some((b, ch)) = s.battery
    {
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
                "{}\nClic : Énergie et autonomie",
                if ch { "Batterie en charge" } else { "Batterie" }
            ),
            66.0,
        ))
    }
    if on(Btn::Sound) {
        v.push((
            "son",
            vol_icon(s.vol, s.muted),
            if s.muted {
                "Coupé".into()
            } else {
                format!("{:.0} %", s.vol * 100.0)
            },
            "Son\nClic : volume par application · Molette : régler".into(),
            if s.muted { 74.0 } else { 68.0 },
        ))
    }
    if on(Btn::Notifs) || cx.v.quiet {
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
                30.0
            },
        ));
    }
    if on(Btn::Clock) {
        let day = format!("{} {}", day_short(cx.clock.weekday()), cx.clock.day());
        let dw = if cx.v.cfg.show_date {
            width(p, &day, regular(13.0)) + 8.0
        } else {
            0.0
        };
        let cw = dw + width(p, "00:00", semi(13.0)) + 16.0;
        v.push((
            "heure",
            "",
            day,
            "Date et heure\nClic : calendrier · Clic droit : menu & quitter".into(),
            cw,
        ));
    }
    if on(Btn::Guide) {
        v.push((
            "guide",
            "?",
            String::new(),
            format!("Tous les raccourcis\n{}", cx.s.get().guide_key),
            30.0,
        ))
    }
    if on(Btn::Prefs) {
        v.push((
            "reglages",
            ic::GEAR_SIX,
            String::new(),
            "Réglages\nTaille, couleurs, contenu de la barre".into(),
            30.0,
        ))
    }
    v
}
