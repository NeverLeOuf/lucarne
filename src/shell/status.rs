//! L'îlot des statuts permanents à droite : icônes indépendantes (Wi-Fi, Bluetooth, Volume, Batterie, Notifications, Heure),
//! chacune ouvrant son mini-panneau dédié.
use super::*;

#[derive(Default)]
pub(super) struct Status {
    pub tray: usize, // icônes de notification qui tiennent à côté de l'encoche
    pos: Vec<(&'static str, f32)>,
    wanted_right: Vec<(Module, f32, f32)>, // (module, largeur normale, largeur compacte)
    pub shown_right: Vec<(Module, f32, bool)>, // (module, largeur, compact)
    pub studio_pos: Vec<(Module, f32)>,    // centre X des widgets de droite
}
impl Status {
    /// Centre horizontal d'un bouton de statut (ou d'un module de droite), pour ancrer son mini-panneau juste dessous.
    pub fn x_of(&self, what: &str) -> Option<f32> {
        self.pos.iter().find(|(k, _)| *k == what).map(|(_, x)| *x)
    }
    pub fn x_of_module(&self, m: Module) -> Option<f32> {
        self.studio_pos
            .iter()
            .find(|(k, _)| *k == m)
            .map(|(_, x)| *x)
    }
}
impl Island for Status {
    fn want(&mut self, p: &Painter, cx: &Look, w: &mut place::Want) {
        w.buttons = (!cx.v.cfg.status_in_pill()).then(|| zones(p, cx).iter().map(|z| z.4).sum());
        w.tray = if cx.v.cfg.tray { cx.v.tray.len() } else { 0 };
        self.wanted_right.clear();
        for wid in studio::speaking(cx, Side::Right) {
            let (_, full, compact, _, _) = studio::live_modes(wid, cx);
            let sample_f = full.replace(|ch: char| ch.is_ascii_digit(), "0");
            let sample_c = compact.replace(|ch: char| ch.is_ascii_digit(), "0");
            let fw = width(p, &sample_f, semi(12.0)) + 34.0;
            let cw = width(p, &sample_c, semi(12.0)) + 32.0;
            self.wanted_right.push((wid, fw, cw.min(fw)));
        }
        w.right_words = self.wanted_right.iter().map(|x| (x.1, x.2)).collect();
    }
    fn got(&mut self, plan: &place::Plan) {
        self.tray = plan.tray;
        self.shown_right.clear();
        for ((wid, fw, cw), kept) in self.wanted_right.drain(..).zip(&plan.right_words) {
            match kept {
                Some(true) => self.shown_right.push((wid, fw, false)),
                Some(false) => self.shown_right.push((wid, cw.min(fw), true)),
                None => {}
            }
        }
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let tw = cx.tray_width();
        if tw > 0.0 {
            tray::icons(ui, r, cx)
        }
        let mut x = r.left() + tw + 8.0;
        self.pos.clear();
        self.studio_pos.clear();
        let p = ui.painter().clone();
        let alt = ui.input(|i| i.modifiers.alt);
        let can_drag = cx.edit_widgets || alt;
        let has_right = !self.shown_right.is_empty();
        for (wid, w, compact) in self.shown_right.clone() {
            let q = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            self.studio_pos.push((wid, q.center().x));
            let id = ui.scope_id().with(("studio-droite", wid));
            let b = ui.interact(
                cx.reach(q, Slot::Status),
                id,
                if can_drag {
                    Sense::click_and_drag()
                } else {
                    Sense::click()
                },
            );
            let h = fade(ui.ctx(), id.with("h"), b.hovered(), 0.12);
            if b.hovered() {
                ui.ctx().set_cursor_icon(if b.dragged() {
                    CursorIcon::Grabbing
                } else if can_drag {
                    CursorIcon::Grab
                } else {
                    CursorIcon::PointingHand
                });
            }
            let pill_r = q.shrink2(vec2(2.0, 4.0));
            let dragging = cx.drag_widget == Some(wid);
            rr(
                &p,
                pill_r,
                R_CTRL,
                if dragging {
                    t.accent.gamma_multiply(0.24)
                } else {
                    t.raised.gamma_multiply(0.35 + 0.55 * h)
                },
            );
            if cx.edit_widgets {
                p.rect_stroke(
                    pill_r,
                    CornerRadius::same(R_CTRL as u8),
                    Stroke::new(1.0, t.accent.gamma_multiply(0.55 + 0.45 * h)),
                    StrokeKind::Inside,
                );
            }
            let (g, full_s, compact_s, detail, warn) = studio::live_modes(wid, cx);
            let shown_s = if compact { &compact_s } else { &full_s };
            let ai_quota = (wid == Module::Ai)
                .then(|| {
                    cx.v.agents
                        .quotas
                        .iter()
                        .filter(|q| q.alive(cx.clock))
                        .max_by(|a, b| a.used.total_cmp(&b.used))
                })
                .flatten();
            let media_live =
                wid == Module::Media && cx.v.media.as_ref().is_some_and(|m| m.is_live());
            if let Some(qt) = ai_quota {
                ring(
                    &p,
                    pos2(q.left() + 14.0, r.center().y),
                    6.5,
                    qt.used / 100.0,
                    2.2,
                    agents::heat(qt, &t),
                    t.raised,
                );
            } else if media_live {
                p.circle_filled(
                    pos2(q.left() + 14.0, r.center().y),
                    4.0,
                    Color32::from_rgb(220, 38, 38),
                );
            } else {
                text(
                    &p,
                    pos2(q.left() + 14.0, r.center().y),
                    Align2::CENTER_CENTER,
                    g,
                    icon(14.0),
                    if warn { t.warn } else { t.accent },
                );
            }
            text_clip(
                &p,
                pos2(q.left() + 26.0, r.center().y),
                Align2::LEFT_CENTER,
                shown_s,
                semi(12.0),
                if warn { t.warn } else { t.text },
                (q.width() - 32.0).max(16.0),
            );
            // Micro-indicateur Smart Stack iOS discret sur le bord droit au survol.
            if h > 0.05 {
                for k in 0..3 {
                    let cy = r.center().y + (k as f32 - 1.0) * 4.5;
                    p.circle_filled(
                        pos2(pill_r.right() - 4.5, cy),
                        1.2,
                        if k == 1 {
                            t.accent.gamma_multiply(h)
                        } else {
                            t.dim.gamma_multiply(0.55 * h)
                        },
                    );
                }
            }
            if b.hovered() && !b.dragged() {
                let dy = ui.input(|i| i.smooth_scroll_delta().y);
                if dy.abs() > 1.0 {
                    cx.ask(Ask::CycleWidget(
                        Side::Right,
                        wid,
                        if dy < 0.0 { 1 } else { -1 },
                    ));
                }
                cx.peek.hover = Some((
                    format!("widget {wid:?}"),
                    format!(
                        "{} — {detail}\n{}",
                        wid.title(),
                        if cx.edit_widgets {
                            "Glisse pour réorganiser ou déplacer à gauche"
                        } else {
                            "Clic : ouvrir · Molette : changer de carte · Alt+glisser : déplacer"
                        }
                    ),
                    q.center().x,
                ))
            }
            if b.drag_started() || b.dragged() {
                cx.peek.dismiss();
                if let Some(pos) = b.interact_pointer_pos() {
                    cx.ask(Ask::DragWidget(Some((wid, pos))));
                }
            } else if b.clicked() && !cx.edit_widgets {
                glow(ui, &b, pill_r, 10.0);
                cx.peek.dismiss();
                match wid {
                    Module::Media => cx.toggle(Open::Music),
                    Module::Perf => meters::watch(crate::tools::mesures::Page::All, cx),
                    Module::Weather => cx.toggle(Open::Calendar),
                    Module::Ai => cx.ask(Ask::Ai(Slot::Status)),
                    Module::ScreenTime => cx.ask(Ask::Screen(Slot::Status)),
                    Module::Controls => cx.toggle(Open::Quick),
                }
            }
            if b.secondary_clicked() {
                cx.peek.dismiss();
                cx.ask(Ask::BarMenu(Slot::Status));
            }
            x += w;
        }
        if has_right && !cx.v.cfg.status_in_pill() {
            sep(&p, x + 6.0, r.center().y, &t);
            x += 12.0;
        }
        if cx.v.cfg.status_in_pill() {
            return;
        }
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
