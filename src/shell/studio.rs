//! Widget Studio : mode d'édition visuel avec aperçu en direct pour composer et réorganiser les îlots modulaires.
use super::*;
use crate::config::{MAC, MINIMAL};

#[derive(Default)]
pub(super) struct Studio {
    dragging: Option<(Module, bool)>, // (widget, déjà dans la barre)
    drag_pos: Pos2,
}

/// Valeur en direct d'un widget : (icône, court libellé pour la barre, détail pour le tiroir, alerte).
pub(super) fn live(w: Module, cx: &Look) -> (&'static str, String, String, bool) {
    match w {
        Module::Media => match &cx.v.media {
            Some(m) if !m.title.is_empty() => (
                if m.playing {
                    ic::MUSIC_NOTES
                } else {
                    ic::PAUSE
                },
                m.title.chars().take(18).collect(),
                if m.artist.is_empty() {
                    if m.playing {
                        "En lecture".into()
                    } else {
                        "En pause".into()
                    }
                } else {
                    m.artist.clone()
                },
                false,
            ),
            _ => (
                ic::MUSIC_NOTES,
                "Média".into(),
                "Aucune lecture en cours".into(),
                false,
            ),
        },
        Module::Perf => {
            let cpu = cx.v.cpu.last().copied().unwrap_or(0.0) * 100.0;
            let ram = cx.v.ram.last().copied().unwrap_or(0.0) * 100.0;
            let gpu = cx.v.gpu.map(|g| g * 100.0);
            let bar = match gpu {
                Some(g) => format!("CPU {cpu:.0} % · RAM {ram:.0} % · GPU {g:.0} %"),
                None => format!("CPU {cpu:.0} % · RAM {ram:.0} %"),
            };
            let detail = match (cx.s.get().stats.temp, gpu) {
                (Some(t), Some(g)) => format!("{t:.0} °C · GPU {g:.0} %"),
                (Some(t), None) => format!("Processeur à {t:.0} °C"),
                (None, Some(g)) => format!("Carte graphique {g:.0} %"),
                (None, None) => "Suivi en temps réel".into(),
            };
            (ic::GAUGE, bar, detail, cpu > 88.0 || ram > 88.0)
        }
        Module::Weather => {
            let (ico, temp) =
                cx.v.weather
                    .as_ref()
                    .map_or((ic::CLOUD_SUN, String::new()), |m| {
                        (sky(m.code, m.day).0, format!("{:.0}°", m.temp))
                    });
            let next =
                cx.v.events
                    .iter()
                    .filter(|e| !e.all_day && e.at > cx.clock)
                    .min_by_key(|e| e.at);
            let short = match (temp.is_empty(), next) {
                (false, Some(e)) => format!("{temp} · {}", e.at.format("%H:%M")),
                (false, None) => temp.clone(),
                (true, Some(e)) => format!(
                    "{} {}",
                    e.at.format("%H:%M"),
                    e.title.chars().take(12).collect::<String>()
                ),
                (true, None) => "Agenda".into(),
            };
            let sub = match next {
                Some(e) => format!("{} à {}", e.title, e.at.format("%H:%M")),
                None if !temp.is_empty() => {
                    cx.v.weather
                        .as_ref()
                        .map_or("Météo du jour".into(), |m| m.place.clone())
                }
                None => "Aucun rendez-vous prévu".into(),
            };
            (ico, short, sub, false)
        }
        Module::Ai => {
            if let Some(a) = cx.v.mcp.now() {
                (ic::SPARKLE, a.who.clone(), a.say(), a.what.private())
            } else if let Some(x) = agents::brief(cx.v, cx.clock) {
                x
            } else if cx.v.cfg.mcp {
                let n = cx.v.mcp.log.len();
                let allowed = cx.v.cfg.mcp_allow.len();
                (
                    ic::SPARKLE,
                    if n > 0 {
                        format!("IA · {n}")
                    } else {
                        "IA prête".into()
                    },
                    format!(
                        "{allowed} accès autorisé{}",
                        if allowed > 1 { "s" } else { "" }
                    ),
                    false,
                )
            } else {
                (
                    ic::SPARKLE,
                    "IA".into(),
                    "Assistants coupés (Réglages)".into(),
                    false,
                )
            }
        }
        Module::ScreenTime => {
            let u = cx.v.uptime;
            let short = format!("{} h {:02}", u / 3600, u / 60 % 60);
            (
                ic::HOURGLASS,
                short,
                "Temps d'écran de la session".into(),
                false,
            )
        }
        Module::Controls => {
            let (_, net) = cx.v.net();
            let vol = if cx.v.st.muted {
                "Son coupé".into()
            } else {
                format!("Son {:.0} %", cx.v.st.vol * 100.0)
            };
            (ic::SLIDERS_HORIZONTAL, vol, net, cx.v.st.muted)
        }
    }
}

/// Active le mode Îlots Modulaires sans toucher au thème ni aux applications épinglées.
pub(super) fn apply_modular(c: &mut Config) {
    c.set_layout(3);
    c.info = Info::Pill;
    c.status = Place::Top;
    c.pill_status = false;
    c.notch = true;
    c.solid = false;
    for b in MINIMAL {
        if !c.buttons.contains(&b) {
            c.buttons.push(b);
        }
    }
    if c.studio.is_empty() {
        c.studio = vec![Module::Media, Module::Perf, Module::Weather];
    }
}

impl Panel for Studio {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(
            760.0f32.min(cx.width - 2.0 * M),
            560.0f32
                .min(cx.high - 2.0 * (cx.band + 8.0) - BACK)
                .max(460.0),
        )
    }
    fn open(&mut self, _: &mut Cx) {
        self.dragging = None;
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 24.0, r.width() - 48.0);
        let base = ui.opacity();

        // En-tête : titre clair + modes rapides.
        text(
            &p,
            pos2(l, r.top() + 32.0),
            Align2::LEFT_CENTER,
            "Widget Studio",
            display(20.0),
            t.text,
        );
        text(
            &p,
            pos2(l, r.top() + 56.0),
            Align2::LEFT_CENTER,
            "Glisse un module dans ta barre ou clique pour l'ajouter. Tout change en direct.",
            regular(13.0),
            t.dim,
        );

        let is_mac = cx.v.cfg.is_preset(MAC) && cx.v.cfg.studio.is_empty();
        let is_mod = !cx.v.cfg.studio.is_empty() && cx.v.cfg.status == Place::Top;
        let mode_y = r.top() + 20.0;
        let mw = 132.0;
        let mac_r = Rect::from_min_size(pos2(l + w - mw * 2.0 - 8.0, mode_y), vec2(mw, 32.0));
        let mod_r = Rect::from_min_size(pos2(l + w - mw, mode_y), vec2(mw, 32.0));
        if mode_btn(ui, mac_r, "Façon Mac", is_mac, "studio mac", cx) {
            cx.s.set(|c| {
                c.choose(MAC);
                c.studio.clear();
            });
        }
        if mode_btn(ui, mod_r, "Îlots modulaires", is_mod, "studio mod", cx) {
            cx.s.set(apply_modular);
        }

        // Zone 1 : Aperçu en direct de la barre supérieure (cible de glisser-déposer + réorganisation).
        let mut y = r.top() + 80.0;
        title(&p, pos2(l, y), "Aperçu en direct de ta barre", &t);
        y += 16.0;
        let strip = Rect::from_min_size(pos2(l, y), vec2(w, 56.0));
        let drag_over_bar = self.dragging.is_some()
            && ui
                .input(|i| i.pointer.latest_pos())
                .is_some_and(|m| strip.expand(8.0).contains(m));
        rr(
            &p,
            strip,
            R_CARD,
            if drag_over_bar {
                t.accent.gamma_multiply(0.14)
            } else {
                t.surface
            },
        );
        if drag_over_bar {
            p.rect_stroke(
                strip,
                CornerRadius::same(R_CARD as u8),
                Stroke::new(1.5, t.accent),
                StrokeKind::Inside,
            );
        }

        // Centre de l'aperçu : l'encoche vivante.
        let notch_r = Rect::from_center_size(strip.center(), vec2(128.0, 32.0));
        rr(&p, notch_r, FULL, t.bg);
        text(
            &p,
            notch_r.center(),
            Align2::CENTER_CENTER,
            "Encoche vivante",
            semi(12.0),
            t.dim,
        );

        // Gauche de l'aperçu : modules actifs glissables/réorganisables.
        let left_zone = Rect::from_min_max(
            pos2(strip.left() + 8.0, strip.top() + 8.0),
            pos2(notch_r.left() - 8.0, strip.bottom() - 8.0),
        );
        let active = cx.v.cfg.studio.clone();
        let mut chip_centers: Vec<(Module, f32)> = vec![];
        if active.is_empty() {
            text(
                &p,
                left_zone.center(),
                Align2::CENTER_CENTER,
                if drag_over_bar {
                    "Dépose ici pour ajouter"
                } else if cx.v.cfg.app_menu {
                    "Nom de l'app · Glisse un module ici"
                } else {
                    "Glisse un module ici"
                },
                regular(12.0),
                if drag_over_bar { t.accent } else { t.dim },
            );
        } else {
            let n = active.len();
            let cw = ((left_zone.width() - (n.saturating_sub(1) as f32) * 8.0) / n as f32)
                .clamp(68.0, 148.0);
            let mut x = left_zone.left();
            for (idx, &wid) in active.iter().enumerate() {
                if x + cw > left_zone.right() + 2.0 {
                    break;
                }
                let q = Rect::from_min_size(pos2(x, left_zone.top() + 4.0), vec2(cw, 32.0));
                chip_centers.push((wid, q.center().x));
                let id = ui.scope_id().with(("actif", wid));
                let resp = ui.interact(q, id, Sense::click_and_drag());
                let h = fade(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
                let is_drag = self.dragging.is_some_and(|(d, _)| d == wid);
                rr(
                    &p,
                    q,
                    R_CTRL,
                    if is_drag {
                        t.accent.gamma_multiply(0.25)
                    } else {
                        t.raised.lerp_to_gamma(t.line, 0.4 * h)
                    },
                );
                let (g, short, _, warn) = live(wid, cx);
                text(
                    &p,
                    pos2(q.left() + 14.0, q.center().y),
                    Align2::CENTER_CENTER,
                    g,
                    icon(14.0),
                    if warn { t.warn } else { t.accent },
                );
                text_clip(
                    &p,
                    pos2(q.left() + 26.0, q.center().y),
                    Align2::LEFT_CENTER,
                    &short,
                    semi(12.0),
                    t.text,
                    (cw - 48.0).max(16.0),
                );
                // Bouton retirer (×)
                let xbtn =
                    Rect::from_center_size(pos2(q.right() - 12.0, q.center().y), vec2(20.0, 20.0));
                let (rx, hx) = hot(ui, xbtn, ("retirer studio", idx));
                text(
                    &p,
                    xbtn.center(),
                    Align2::CENTER_CENTER,
                    ic::X,
                    icon(12.0),
                    t.dim.lerp_to_gamma(t.warn, hx),
                );
                if rx.clicked() {
                    cx.s.set(|c| c.studio.retain(|x| *x != wid));
                } else if resp.drag_started() {
                    self.dragging = Some((wid, true));
                }
                // Réorganisation en direct en glissant à gauche ou à droite.
                if resp.dragged()
                    && let Some(m) = resp.interact_pointer_pos()
                {
                    self.drag_pos = m;
                    let near = chip_centers
                        .iter()
                        .min_by(|a, b| (a.1 - m.x).abs().total_cmp(&(b.1 - m.x).abs()))
                        .map(|a| a.0);
                    if let Some(to) = near.filter(|k| *k != wid) {
                        cx.s.set(|c| {
                            if let (Some(a), Some(b)) = (
                                c.studio.iter().position(|k| *k == wid),
                                c.studio.iter().position(|k| *k == to),
                            ) {
                                let item = c.studio.remove(a);
                                c.studio.insert(b, item);
                            }
                        });
                    }
                }
                x += cw + 8.0;
            }
        }

        // Droite de l'aperçu : aperçu des statuts permanents indépendants.
        let right_zone = Rect::from_min_max(
            pos2(notch_r.right() + 8.0, strip.top() + 8.0),
            pos2(strip.right() - 8.0, strip.bottom() - 8.0),
        );
        let right_pill = Rect::from_min_size(
            pos2(right_zone.left(), right_zone.top() + 4.0),
            vec2(right_zone.width(), 32.0),
        );
        rr(&p, right_pill, FULL, t.raised.gamma_multiply(0.55));
        let mut rx = right_pill.right() - 12.0;
        if cx.v.cfg.buttons.contains(&Btn::Clock) {
            let clk = text(
                &p,
                pos2(rx, right_pill.center().y),
                Align2::RIGHT_CENTER,
                cx.clock.format("%H:%M"),
                semi(12.0),
                t.text,
            );
            rx = clk.left() - 12.0;
        }
        for (btn, g) in [
            (Btn::Notifs, ic::BELL),
            (Btn::Battery, ic::BATTERY_HIGH),
            (Btn::Sound, ic::SPEAKER_HIGH),
            (Btn::Bluetooth, ic::BLUETOOTH),
            (Btn::Net, ic::WIFI_HIGH),
        ] {
            if cx.v.cfg.buttons.contains(&btn) && rx > right_pill.left() + 14.0 {
                text(
                    &p,
                    pos2(rx, right_pill.center().y),
                    Align2::CENTER_CENTER,
                    g,
                    icon(14.0),
                    t.dim,
                );
                rx -= 24.0;
            }
        }
        y += 68.0;

        // Barre de bascule rapide des statuts permanents à droite.
        let perm: [(Btn, &str); 6] = [
            (Btn::Net, "Wi-Fi"),
            (Btn::Bluetooth, "Bluetooth"),
            (Btn::Sound, "Volume"),
            (Btn::Battery, "Batterie"),
            (Btn::Notifs, "Notifs"),
            (Btn::Clock, "Heure à droite"),
        ];
        let pw = (w - 5.0 * 8.0) / 6.0;
        for (i, (b, name)) in perm.into_iter().enumerate() {
            let on = !cx.v.cfg.status_in_pill() && cx.v.cfg.buttons.contains(&b);
            let mut q = Rect::from_min_size(pos2(l + i as f32 * (pw + 8.0), y), vec2(pw, 28.0));
            let (resp, h) = tap(ui, &mut q, ("statut studio", i));
            rr(
                &p,
                q,
                FULL,
                if on {
                    t.fill.lerp_to_gamma(t.text, 0.1 * h)
                } else {
                    t.raised.gamma_multiply(0.45 + 0.45 * h)
                },
            );
            text(
                &p,
                q.center(),
                Align2::CENTER_CENTER,
                name,
                semi(12.0),
                if on { t.on_accent } else { t.text },
            );
            if resp.clicked() {
                cx.s.set(|c| {
                    if c.status == Place::Pill {
                        c.status = if c.split { Place::Top } else { Place::Bar };
                        c.pill_status = false;
                    }
                    if c.buttons.contains(&b) {
                        c.buttons.retain(|x| *x != b);
                    } else {
                        c.buttons.push(b);
                    }
                });
            }
        }
        y += 44.0;

        // Zone 2 : Tiroir de widgets avec aperçu en direct (grille 3 × 2, hauteur adaptée à l'écran).
        title(&p, pos2(l, y), "Tiroir de modules (aperçu en direct)", &t);
        y += 16.0;
        let fy = r.bottom() - 32.0;
        let cw = (w - 16.0) / 3.0;
        let ch = ((fy - 32.0 - y - 8.0) / 2.0).clamp(96.0, 128.0);
        for (i, wid) in Module::ALL.into_iter().enumerate() {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            let q0 = Rect::from_min_size(
                pos2(l + col * (cw + 8.0), y + row * (ch + 8.0)),
                vec2(cw, ch),
            );
            let (q, p) = cx.rise(ui, base, q0, i);
            let id = ui.scope_id().with(("tiroir", wid));
            let resp = ui.interact(q, id, Sense::click_and_drag());
            let h = fade(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
            let on = cx.v.cfg.studio.contains(&wid);
            let (g, short, detail, warn) = live(wid, cx);

            rr(
                &p,
                q,
                R_CARD,
                t.surface
                    .lerp_to_gamma(t.raised, 0.45 * h + if on { 0.35 } else { 0.0 }),
            );
            if on {
                p.rect_stroke(
                    q,
                    CornerRadius::same(R_CARD as u8),
                    Stroke::new(1.5, t.fill),
                    StrokeKind::Inside,
                );
            }

            // En-tête de la carte : icône + nom + coche si actif.
            text(
                &p,
                pos2(q.left() + 20.0, q.top() + 22.0),
                Align2::CENTER_CENTER,
                g,
                icon_fill(18.0),
                if warn { t.warn } else { t.accent },
            );
            text(
                &p,
                pos2(q.left() + 36.0, q.top() + 22.0),
                Align2::LEFT_CENTER,
                wid.title(),
                semi(13.0),
                t.text,
            );
            if on {
                let badge = Rect::from_center_size(
                    pos2(q.right() - 18.0, q.top() + 22.0),
                    vec2(20.0, 20.0),
                );
                rr(&p, badge, FULL, t.fill);
                text(
                    &p,
                    badge.center(),
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(12.0),
                    t.on_accent,
                );
            }

            // Mini-aperçu en direct du module.
            let prev =
                Rect::from_min_size(pos2(q.left() + 12.0, q.top() + 42.0), vec2(cw - 24.0, 40.0));
            rr(&p, prev, R_CTRL, t.bg.gamma_multiply(0.75));
            text_clip(
                &p,
                pos2(prev.left() + 12.0, prev.center().y),
                Align2::LEFT_CENTER,
                &short,
                semi(13.0),
                if warn { t.warn } else { t.text },
                prev.width() - if wid == Module::Media { 48.0 } else { 20.0 },
            );
            if wid == Module::Media {
                cx.music_bars(
                    &p,
                    pos2(prev.right() - 18.0, prev.center().y),
                    14.0,
                    t.accent,
                );
            }

            // Légende humaine (zéro jargon).
            text_clip(
                &p,
                pos2(q.left() + 12.0, q.bottom() - 24.0),
                Align2::LEFT_CENTER,
                &detail,
                regular(12.0),
                t.dim,
                cw - 24.0,
            );

            if resp.drag_started() {
                self.dragging = Some((wid, false));
            }
            if resp.dragged()
                && let Some(m) = resp.interact_pointer_pos()
            {
                self.drag_pos = m;
            }
            if resp.clicked() {
                cx.s.set(|c| {
                    if c.studio.contains(&wid) {
                        c.studio.retain(|x| *x != wid);
                    } else {
                        c.studio.push(wid);
                    }
                });
            }
        }
        ui.set_opacity(base);

        // Relâchement d'un glisser-déposer depuis le tiroir sur l'aperçu de barre.
        if let Some((wid, from_bar)) = self.dragging {
            if let Some(m) = ui.input(|i| i.pointer.latest_pos()) {
                self.drag_pos = m;
            }
            if ui.input(|i| i.pointer.any_down()) {
                let ghost = Rect::from_center_size(self.drag_pos, vec2(144.0, 36.0));
                rr(&p, ghost, R_CTRL, t.fill);
                text(
                    &p,
                    ghost.center(),
                    Align2::CENTER_CENTER,
                    wid.title(),
                    semi(13.0),
                    t.on_accent,
                );
                ui.ctx().request_repaint();
            } else {
                if !from_bar && strip.expand(8.0).contains(self.drag_pos) {
                    let drop_x = self.drag_pos.x;
                    let idx = chip_centers
                        .iter()
                        .take_while(|(_, cx)| *cx < drop_x)
                        .count();
                    cx.s.set(|c| {
                        c.studio.retain(|x| *x != wid);
                        let at = idx.min(c.studio.len());
                        c.studio.insert(at, wid);
                    });
                }
                self.dragging = None;
            }
        }

        // Pied de panneau.
        hrule(&p, Rangef::new(l, l + w), fy - 24.0, &t);
        text(
            &p,
            pos2(l, fy),
            Align2::LEFT_CENTER,
            "Clique sur un module ou glisse-le dans ta barre.",
            regular(12.0),
            t.dim,
        );
        if !cx.v.cfg.studio.is_empty()
            && cx.chip(
                ui,
                Rect::from_center_size(pos2(l + w - 176.0, fy), vec2(112.0, 32.0)),
                "Tout retirer",
                "studio vider",
            )
        {
            cx.s.set(|c| c.studio.clear());
        }
        let mut ok_r = Rect::from_center_size(pos2(l + w - 56.0, fy), vec2(112.0, 32.0));
        let (ok, h) = tap(ui, &mut ok_r, "studio ok");
        rr(&p, ok_r, R_CTRL, t.fill.lerp_to_gamma(t.text, 0.15 * h));
        text(
            &p,
            ok_r.center(),
            Align2::CENTER_CENTER,
            "Terminer",
            semi(13.0),
            t.on_accent,
        );
        if ok.clicked() || pressed(ui, Key::Enter) {
            cx.go(Open::None);
        }
    }
}

fn mode_btn(ui: &Ui, mut r: Rect, s: &str, on: bool, id: &str, cx: &Look) -> bool {
    let t = &cx.t;
    let (resp, h) = tap(ui, &mut r, id);
    rr(
        ui.painter(),
        r,
        R_CTRL,
        if on {
            t.fill.lerp_to_gamma(t.text, 0.12 * h)
        } else {
            t.raised.lerp_to_gamma(t.line, h)
        },
    );
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        s,
        semi(12.0),
        if on { t.on_accent } else { t.text },
    );
    resp.clicked()
}
