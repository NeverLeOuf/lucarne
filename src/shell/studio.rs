//! Widget Studio : mode d'édition visuel avec aperçu en direct pour composer et réorganiser les îlots modulaires.
use super::*;
use crate::config::{MAC, MINIMAL};

#[derive(Default)]
pub(super) struct Studio {
    dragging: Option<(Module, bool)>, // (widget, déjà dans la barre)
    drag_pos: Pos2,
}

/// Coupe proprement à une limite de mot (jamais un mot coupé en deux comme « GP… » ou « Sugar Talking - Li »).
pub(super) fn clean_cut(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.trim().chars().collect();
    if chars.len() <= max {
        return s.trim().to_owned();
    }
    let slice: String = chars[..max].iter().collect();
    if let Some(i) = slice.rfind(|c: char| c.is_whitespace() || c == '·' || c == '-')
        && i >= max / 2
    {
        return format!("{}…", slice[..i].trim_end_matches([' ', '-', '·', ',']));
    }
    format!("{}…", slice.trim_end())
}

/// Les widgets d'un côté qui ont quelque chose à dire : sans musique, « Média » laisse la place. On les voit tous quand on les range.
pub(super) fn speaking(cx: &Look, side: Side) -> Vec<Module> {
    let mut v = cx.v.cfg.studio_on(side);
    if !cx.edit_widgets && cx.v.media.as_ref().is_none_or(|m| m.title.is_empty()) {
        v.retain(|m| *m != Module::Media)
    }
    v
}
/// Valeur en direct d'un widget : (icône, libellé normal, libellé compact icône+chiffre, détail, alerte).
pub(super) fn live_modes(w: Module, cx: &Look) -> (&'static str, String, String, String, bool) {
    match w {
        Module::Media => match &cx.v.media {
            Some(m) if !m.title.is_empty() => (
                if m.playing {
                    ic::MUSIC_NOTES
                } else {
                    ic::PAUSE
                },
                if m.is_live() {
                    format!("LIVE · {}", clean_cut(&m.title, 15))
                } else {
                    clean_cut(&m.title, 20)
                },
                if m.is_live() {
                    "LIVE".into()
                } else {
                    clean_cut(&m.title, 10)
                },
                if m.is_live() {
                    if m.artist.is_empty() {
                        "● LIVE · En direct".into()
                    } else {
                        format!("● LIVE · {}", m.artist)
                    }
                } else if m.artist.is_empty() {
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
                "Média".into(),
                "Aucune lecture en cours".into(),
                false,
            ),
        },
        Module::Perf => {
            let cpu = cx.v.cpu.last().copied().unwrap_or(0.0) * 100.0;
            let ram = cx.v.ram.last().copied().unwrap_or(0.0) * 100.0;
            let gpu = cx.v.gpu.map(|g| g * 100.0);
            let full = format!("CPU {cpu:.0}% · RAM {ram:.0}%");
            let compact = format!("{cpu:.0}%");
            let detail = match (cx.s.get().stats.temp, gpu) {
                (Some(t), Some(g)) => format!("{t:.0} °C · GPU {g:.0} %"),
                (Some(t), None) => format!("Processeur à {t:.0} °C"),
                (None, Some(g)) => format!("Carte graphique {g:.0} %"),
                (None, None) => "Suivi en temps réel".into(),
            };
            (ic::GAUGE, full, compact, detail, cpu > 88.0 || ram > 88.0)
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
            let full = match (temp.is_empty(), next) {
                (false, Some(e)) => format!("{temp} · {}", e.at.format("%H:%M")),
                (false, None) => temp.clone(),
                (true, Some(e)) => format!("{} {}", e.at.format("%H:%M"), clean_cut(&e.title, 10)),
                (true, None) => "Agenda".into(),
            };
            let compact = match (temp.is_empty(), next) {
                (false, _) => temp.clone(),
                (true, Some(e)) => e.at.format("%H:%M").to_string(),
                (true, None) => "Agenda".into(),
            };
            let sub = match next {
                Some(e) => format!("{} à {}", e.title, e.at.format("%H:%M")),
                None if !temp.is_empty() => {
                    cx.v.weather
                        .as_ref()
                        .map_or("Météo du jour".into(), |m| m.place.clone())
                }
                None if !cx.v.cfg.weather => "Météo à activer · Agenda prêt".into(),
                None => "Aucun rendez-vous prévu".into(),
            };
            (ico, full, compact, sub, false)
        }
        Module::Ai => {
            if let Some(a) = cx.v.mcp.now() {
                (
                    ic::SPARKLE,
                    clean_cut(&a.who, 14),
                    "IA".into(),
                    a.say(),
                    a.what.private(),
                )
            } else if let Some((g, full, detail, warn)) = agents::brief(cx.v, cx.clock) {
                let compact =
                    cx.v.agents
                        .quotas
                        .iter()
                        .filter(|q| q.alive(cx.clock))
                        .max_by(|a, b| a.used.total_cmp(&b.used))
                        .map_or_else(
                            || "IA".into(),
                            |q| format!("{:.0}%", (100.0 - q.used).max(0.0)),
                        );
                (g, clean_cut(&full, 16), compact, detail, warn)
            } else if let Some(web) = ai_panel::detect_web_ai(&cx.v.windows).first() {
                let all = ai_panel::detect_web_ai(&cx.v.windows);
                let label = if all.len() > 1 {
                    format!("{} +{}", web.service.replace(" Web", ""), all.len() - 1)
                } else {
                    web.service.replace(" Web", "")
                };
                (
                    ic::SPARKLE,
                    clean_cut(&label, 14),
                    clean_cut(&label, 10),
                    format!(
                        "Ouvert dans ton navigateur · {}",
                        clean_cut(&web.tab_title, 28)
                    ),
                    false,
                )
            } else if cx.v.cfg.mcp {
                let n = cx.v.mcp.log.len();
                let allowed = cx.v.cfg.mcp_allow.len();
                (
                    ic::SPARKLE,
                    if n > 0 {
                        format!("IA · {n}")
                    } else {
                        "IA".into()
                    },
                    "IA".into(),
                    format!(
                        "{allowed} autorisation{} active{}",
                        if allowed > 1 { "s" } else { "" },
                        if allowed > 1 { "s" } else { "" }
                    ),
                    false,
                )
            } else {
                (
                    ic::SPARKLE,
                    "IA".into(),
                    "IA".into(),
                    "Tes assistants et leurs quotas".into(),
                    false,
                )
            }
        }
        Module::ScreenTime => {
            let short = crate::screen::spent(cx.v.day.total());
            let detail = match cx.v.day.kinds().first() {
                Some((k, s, _)) => format!("Surtout {} : {}", k.title(), crate::screen::spent(*s)),
                None => "Compté sur ce PC".into(),
            };
            (ic::HOURGLASS, short.clone(), short, detail, false)
        }
        Module::Controls => {
            let (_, net) = cx.v.net();
            let full = if cx.v.st.muted {
                "Son coupé".into()
            } else {
                format!("Son {:.0} %", cx.v.st.vol * 100.0)
            };
            let compact = if cx.v.st.muted {
                "Muet".into()
            } else {
                format!("{:.0}%", cx.v.st.vol * 100.0)
            };
            (ic::SLIDERS_HORIZONTAL, full, compact, net, cx.v.st.muted)
        }
    }
}

/// Valeur en direct d'un widget : (icône, court libellé pour la barre, détail pour le tiroir, alerte).
pub(super) fn live(w: Module, cx: &Look) -> (&'static str, String, String, bool) {
    let (g, full, _, detail, warn) = live_modes(w, cx);
    (g, full, detail, warn)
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

/// Refait toute la barre d'un coup, et laisse revenir à celle d'avant.
fn remake(cx: &Cx, say: &str, f: impl FnOnce(&mut Config)) {
    let old = cx.s.get().cfg.clone();
    cx.s.set(f);
    cx.s.offer(say, crate::state::Back::Bar(Box::new(old)))
}
impl Panel for Studio {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(
            760.0f32.min(cx.width - 2.0 * M),
            596.0f32
                .min(cx.high - 2.0 * (cx.band + 8.0) - BACK)
                .max(480.0),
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
        let is_mac = cx.v.cfg.is_preset(MAC) && cx.v.cfg.studio.is_empty();
        let is_mod = !cx.v.cfg.studio.is_empty() && cx.v.cfg.status == Place::Top;
        let mode_y = r.top() + 20.0;
        let mw = 132.0;
        let mac_r = Rect::from_min_size(pos2(l + w - mw * 2.0 - 8.0, mode_y), vec2(mw, 32.0));
        let mod_r = Rect::from_min_size(pos2(l + w - mw, mode_y), vec2(mw, 32.0));
        text_clip(
            &p,
            pos2(l, r.top() + 56.0),
            Align2::LEFT_CENTER,
            "Glisse un widget dans ta barre, ou clique dessus.",
            regular(13.0),
            t.dim,
            w - 2.0 * mw - 24.0,
        );
        if mode_btn(ui, mac_r, "Façon Mac", is_mac, "studio mac", cx) {
            remake(cx, "Barre façon Mac", |c| {
                c.choose(MAC);
                c.studio.clear();
            });
        }
        if mode_btn(ui, mod_r, "Avec widgets", is_mod, "studio mod", cx) {
            remake(cx, "Widgets ajoutés", |c| c.arrange(apply_modular));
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

        // Gauche de l'aperçu : modules actifs de gauche.
        let left_zone = Rect::from_min_max(
            pos2(strip.left() + 8.0, strip.top() + 8.0),
            pos2(notch_r.left() - 8.0, strip.bottom() - 8.0),
        );
        let left_active = cx.v.cfg.studio_on(Side::Left);
        let right_active = cx.v.cfg.studio_on(Side::Right);
        let mut chip_centers: Vec<(Module, Side, f32)> = vec![];
        if left_active.is_empty() {
            let (lz_resp, lz_h) = hot(ui, left_zone, "studio-zone-gauche-vide");
            if !drag_over_bar && lz_h > 0.01 {
                rr(&p, left_zone, R_CTRL, t.raised.gamma_multiply(0.45 * lz_h));
            }
            text_clip(
                &p,
                left_zone.center(),
                Align2::CENTER_CENTER,
                if drag_over_bar {
                    "Dépose à gauche"
                } else if cx.v.cfg.app_menu {
                    "Nom de l'app · Cliquer pour ajouter"
                } else {
                    "+ Ajouter des widgets ici"
                },
                regular(12.0),
                if drag_over_bar || lz_h > 0.2 {
                    t.accent
                } else {
                    t.dim
                },
                left_zone.width() - 12.0,
            );
            if lz_resp.clicked() && !drag_over_bar {
                cx.s.set(|c| c.arrange(apply_modular));
            }
        } else {
            let n = left_active.len();
            let cw = ((left_zone.width() - (n.saturating_sub(1) as f32) * 8.0) / n as f32)
                .clamp(68.0, 148.0);
            let mut x = left_zone.left();
            for (idx, &wid) in left_active.iter().enumerate() {
                if x + cw > left_zone.right() + 2.0 {
                    break;
                }
                let q = Rect::from_min_size(pos2(x, left_zone.top() + 4.0), vec2(cw, 32.0));
                chip_centers.push((wid, Side::Left, q.center().x));
                let id = ui.scope_id().with(("actif-g", wid));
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
                let (g, _, compact, _, warn) = live_modes(wid, cx);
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
                    &compact,
                    semi(12.0),
                    t.text,
                    (cw - 48.0).max(16.0),
                );
                let xbtn =
                    Rect::from_center_size(pos2(q.right() - 12.0, q.center().y), vec2(20.0, 20.0));
                let (rx, hx) = hot(ui, xbtn, ("retirer studio g", idx));
                text(
                    &p,
                    xbtn.center(),
                    Align2::CENTER_CENTER,
                    ic::X,
                    icon(12.0),
                    t.dim.lerp_to_gamma(t.warn, hx),
                );
                if rx.clicked() {
                    cx.s.set(|c| {
                        c.arrange(|c| {
                            c.studio.retain(|x| *x != wid);
                            c.studio_sides.remove(&wid);
                        })
                    });
                } else if resp.drag_started() {
                    self.dragging = Some((wid, true));
                }
                if resp.dragged()
                    && let Some(m) = resp.interact_pointer_pos()
                {
                    self.drag_pos = m;
                }
                x += cw + 8.0;
            }
        }

        // Droite de l'aperçu : modules actifs de droite + statuts permanents indépendants.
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
                rx -= 20.0;
            }
        }
        let rw_room = (rx - right_pill.left() - 8.0).max(0.0);
        if !right_active.is_empty() && rw_room > 40.0 {
            let n = right_active.len();
            let cw = ((rw_room - (n.saturating_sub(1) as f32) * 4.0) / n as f32).clamp(40.0, 96.0);
            let mut x = right_pill.left() + 4.0;
            for (idx, &wid) in right_active.iter().enumerate() {
                if x + cw > rx {
                    break;
                }
                let q = Rect::from_min_size(pos2(x, right_pill.top() + 2.0), vec2(cw, 28.0));
                chip_centers.push((wid, Side::Right, q.center().x));
                let id = ui.scope_id().with(("actif-d", wid));
                let resp = ui.interact(q, id, Sense::click_and_drag());
                let h = fade(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
                rr(&p, q, R_CTRL, t.bg.lerp_to_gamma(t.raised, 0.4 + 0.4 * h));
                let (g, _, compact, _, warn) = live_modes(wid, cx);
                if cw >= 68.0 {
                    text(
                        &p,
                        pos2(q.left() + 12.0, q.center().y),
                        Align2::CENTER_CENTER,
                        g,
                        icon(12.0),
                        if warn { t.warn } else { t.accent },
                    );
                    text_clip(
                        &p,
                        pos2(q.left() + 22.0, q.center().y),
                        Align2::LEFT_CENTER,
                        &compact,
                        semi(12.0),
                        t.text,
                        (cw - 40.0).max(16.0),
                    );
                } else {
                    text(
                        &p,
                        pos2(q.left() + 13.0, q.center().y),
                        Align2::CENTER_CENTER,
                        g,
                        icon(14.0),
                        if warn { t.warn } else { t.accent },
                    );
                }
                let xbtn =
                    Rect::from_center_size(pos2(q.right() - 10.0, q.center().y), vec2(18.0, 18.0));
                let (rx_btn, hx) = hot(ui, xbtn, ("retirer studio d", idx));
                text(
                    &p,
                    xbtn.center(),
                    Align2::CENTER_CENTER,
                    ic::X,
                    icon(12.0),
                    t.dim.lerp_to_gamma(t.warn, hx),
                );
                if rx_btn.clicked() {
                    cx.s.set(|c| {
                        c.arrange(|c| {
                            c.studio.retain(|x| *x != wid);
                            c.studio_sides.remove(&wid);
                        })
                    });
                } else if resp.drag_started() {
                    self.dragging = Some((wid, true));
                }
                if resp.dragged()
                    && let Some(m) = resp.interact_pointer_pos()
                {
                    self.drag_pos = m;
                }
                x += cw + 4.0;
            }
        }
        y += 68.0;

        // Barre de bascule rapide des statuts permanents à droite.
        let perm: [(Btn, &str, &str); 6] = [
            (Btn::Net, "Wi-Fi", "Afficher l'état du réseau à droite"),
            (Btn::Bluetooth, "Bluetooth", "Afficher Bluetooth à droite"),
            (Btn::Sound, "Volume", "Afficher le volume à droite"),
            (Btn::Battery, "Batterie", "Afficher la batterie à droite"),
            (Btn::Notifs, "Notifs", "Afficher les notifications à droite"),
            (
                Btn::Clock,
                "Horloge",
                "Afficher l'heure et la date à droite",
            ),
        ];
        let pw = (w - 5.0 * 8.0) / 6.0;
        for (i, (b, name, tip)) in perm.into_iter().enumerate() {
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
            text_clip(
                &p,
                q.center(),
                Align2::CENTER_CENTER,
                name,
                semi(12.0),
                if on { t.on_accent } else { t.text },
                (pw - 12.0).max(24.0),
            );
            if resp.on_hover_text(tip).clicked() {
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
        y += 40.0;

        // Bascule limpide : garder la barre du haut toujours visible, ou mode Auto réactif sur tout le bord haut.
        let top_keep = cx.v.cfg.top_pinned();
        let mut vis_row = Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
        let (vis_resp, vis_h) = tap(ui, &mut vis_row, "studio-barre-haut-visible");
        rr(
            &p,
            vis_row,
            R_CTRL,
            t.surface.lerp_to_gamma(t.raised, 0.5 * vis_h),
        );
        let vis_k = fade(ui.ctx(), vis_resp.id.with("on"), top_keep, 0.16);
        switch(
            &p,
            Rect::from_center_size(
                pos2(vis_row.right() - 28.0, vis_row.center().y),
                vec2(40.0, 22.0),
            ),
            vis_k,
            &t,
        );
        let vis_sub = if top_keep {
            "Toujours visible (s'efface en plein écran)"
        } else {
            "Auto : touche le bord haut (gauche, centre ou droite) pour révéler"
        };
        let vis_title_w = width(&p, "Garder la barre du haut visible", semi(12.0));
        text(
            &p,
            pos2(vis_row.left() + 12.0, vis_row.center().y),
            Align2::LEFT_CENTER,
            "Garder la barre du haut visible",
            semi(12.0),
            t.text,
        );
        text_clip(
            &p,
            pos2(vis_row.left() + 24.0 + vis_title_w, vis_row.center().y),
            Align2::LEFT_CENTER,
            vis_sub,
            regular(12.0),
            t.dim,
            (vis_row.right() - 60.0 - (vis_row.left() + 24.0 + vis_title_w)).max(40.0),
        );
        if vis_resp.clicked() {
            cx.s.set(|c| c.set_top_pinned(!top_keep));
        }
        y += 52.0;

        // Zone 2 : Tiroir de widgets avec aperçu en direct (grille 3 × 2, hauteur adaptée à l'écran).
        title(&p, pos2(l, y), "Tous les widgets", &t);
        y += 16.0;
        let fy = r.bottom() - 32.0;
        let cw = (w - 16.0) / 3.0;
        let ch = ((fy - 32.0 - y - 8.0) / 2.0).clamp(90.0, 124.0);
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
            text_clip(
                &p,
                pos2(q.left() + 36.0, q.top() + 22.0),
                Align2::LEFT_CENTER,
                wid.title(),
                semi(13.0),
                t.text,
                (cw - if on { 72.0 } else { 48.0 }).max(40.0),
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
                    c.arrange(|c| {
                        if c.studio.contains(&wid) {
                            c.studio.retain(|x| *x != wid);
                        } else {
                            c.studio.push(wid);
                        }
                    })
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
                if strip.expand(8.0).contains(self.drag_pos) {
                    let drop_x = self.drag_pos.x;
                    let side = if drop_x < strip.center().x {
                        Side::Left
                    } else {
                        Side::Right
                    };
                    let before = chip_centers
                        .iter()
                        .filter(|(m, s, _)| *s == side && *m != wid)
                        .find(|(_, _, cx)| *cx > drop_x)
                        .map(|(m, _, _)| *m);
                    cx.s.set(|c| {
                        c.arrange(|c| {
                            c.studio_sides.insert(wid, side);
                            c.studio.retain(|x| *x != wid);
                            if let Some(target) = before
                                && let Some(pos) = c.studio.iter().position(|x| *x == target)
                            {
                                c.studio.insert(pos, wid);
                            } else {
                                c.studio.push(wid);
                            }
                        })
                    });
                } else if !from_bar {
                    // Déposé hors de la barre depuis le tiroir : rien à faire.
                }
                self.dragging = None;
            }
        }

        // Pied de panneau.
        hrule(&p, Rangef::new(l, l + w), fy - 24.0, &t);
        let secondary_w = if cx.v.cfg.studio.is_empty() {
            164.0
        } else {
            112.0
        };
        let secondary_x = l + w - 120.0 - secondary_w;
        text_clip(
            &p,
            pos2(l, fy),
            Align2::LEFT_CENTER,
            "Tout change en direct dans ta barre.",
            regular(12.0),
            t.dim,
            (secondary_x - l - 12.0).max(80.0),
        );
        if cx.v.cfg.studio.is_empty() {
            if cx.chip(
                ui,
                Rect::from_min_size(pos2(secondary_x, fy - 16.0), vec2(secondary_w, 32.0)),
                "Ajouter les essentiels",
                "studio essentiels",
            ) {
                cx.s.set(|c| c.arrange(apply_modular));
            }
        } else if cx.chip(
            ui,
            Rect::from_min_size(pos2(secondary_x, fy - 16.0), vec2(secondary_w, 32.0)),
            "Tout retirer",
            "studio vider",
        ) {
            remake(cx, "Widgets retirés", |c| c.arrange(|c| c.studio.clear()));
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
