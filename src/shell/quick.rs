//! Les contrôles rapides : réseau, son, luminosité, extinction. Interrupteurs et volume servent aussi dans l'encoche.
use super::*;

/// Ce que font les couleurs chaudes, et jusqu'à quand.
fn night_text(n: Option<&crate::state::Night>) -> String {
    let Some(n) = n else {
        return "Éclairage chaud".into();
    };
    let at = chrono::DateTime::from_timestamp(n.next, 0)
        .filter(|_| n.next > 0)
        .map(|d| d.with_timezone(&Local).format("%H:%M").to_string());
    match (n.on, n.paused, at) {
        (false, ..) => "Désactivée".into(),
        (_, true, _) => "En pause".into(),
        (.., None) => "Toujours chaude".into(),
        (.., Some(h)) => {
            if n.day {
                format!("Dès {h}")
            } else {
                format!("Jusqu'à {h}")
            }
        }
    }
}
/// Interrupteurs communs au panneau rapide et à l'encoche. Clic droit : la page du système.
pub(super) fn tiles(ui: &mut Ui, at: Pos2, w: f32, cols: usize, th: f32, cx: &mut Cx) {
    let (t, st) = (cx.t, cx.v.st.clone());
    let cw = (w + 8.0) / cols as f32 - 8.0;
    let net = if st.net_name.is_empty() {
        "Hors ligne".to_owned()
    } else {
        st.net_name.clone()
    };
    // Icône, nom, état écrit, allumé, ce que fait un clic, page du système.
    type Tile<'a> = (&'a str, &'a str, String, bool, Option<Action>, &'static str);
    let tiles: [Tile; 6] = [
        (
            if st.wifi.is_some() {
                ic::WIFI_HIGH
            } else {
                ic::NETWORK
            },
            if st.wifi.is_some() {
                "Wi-Fi"
            } else {
                "Réseau"
            },
            if st.wifi == Some(false) {
                "Désactivé".into()
            } else {
                net
            },
            st.wifi.unwrap_or(!st.net_name.is_empty()),
            st.wifi.map(|w| Action::Wifi(!w)),
            "wifi",
        ),
        (
            ic::BLUETOOTH,
            "Bluetooth",
            st.bt_dev.as_ref().map_or(
                match st.bt {
                    None => "Absent",
                    Some(true) => "Activé",
                    _ => "Désactivé",
                }
                .into(),
                |d| d.0.clone(),
            ),
            st.bt == Some(true),
            st.bt.map(|b| Action::Bluetooth(!b)),
            "bluetooth",
        ),
        (
            if st.mic_muted {
                ic::MICROPHONE_SLASH
            } else {
                ic::MICROPHONE
            },
            "Micro",
            if st.mic_muted { "Coupé" } else { "Ouvert" }.into(),
            !st.mic_muted,
            Some(Action::MicMute),
            "sound",
        ),
        (
            ic::MOON_STARS,
            "Nuit",
            night_text(st.night.as_ref()),
            st.night.as_ref().is_some_and(|n| n.on && !n.paused),
            Some(Action::NightLight),
            "night",
        ),
        (
            ic::COFFEE,
            "Éveillé",
            if cx.v.awake {
                "Ni veille ni verrou"
            } else if cx.v.agents.awake {
                "Un agent IA travaille"
            } else {
                "Veille normale"
            }
            .into(),
            cx.v.awake,
            Some(Action::Awake(!cx.v.awake)),
            "",
        ),
        (
            ic::BELL_SLASH,
            "Silence",
            if cx.v.quiet {
                "Notifs en attente"
            } else {
                "Notifs affichées"
            }
            .into(),
            cx.v.quiet,
            Some(Action::Quiet(!cx.v.quiet)),
            "",
        ),
    ];
    let base = ui.opacity();
    for (i, (g, name, sub, on, act, page)) in tiles.into_iter().enumerate() {
        let (mut q, p) = cx.rise(
            ui,
            base,
            Rect::from_min_size(
                at + vec2(
                    (i % cols) as f32 * (cw + 8.0),
                    (i / cols) as f32 * (th + 8.0),
                ),
                vec2(cw, th),
            ),
            i,
        );
        let (resp, h) = tap(ui, &mut q, name);
        let k = fade(ui.ctx(), resp.id.with("on"), on, 0.2);
        // Posé à même le verre : seule la pastille s'allume, la zone n'apparaît qu'au survol.
        rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
        let c = pos2(q.left() + 24.0, q.center().y);
        p.circle_filled(c, 18.0, t.raised.lerp_to_gamma(t.fill, k));
        text(
            &p,
            c,
            Align2::CENTER_CENTER,
            g,
            icon_fill(18.0),
            t.text.lerp_to_gamma(t.on_accent, k),
        );
        text(
            &p,
            pos2(q.left() + 52.0, q.center().y - 9.0),
            Align2::LEFT_CENTER,
            name,
            semi(13.0),
            t.text,
        );
        text_clip(
            &p,
            pos2(q.left() + 52.0, q.center().y + 9.0),
            Align2::LEFT_CENTER,
            &sub,
            regular(12.0),
            t.dim,
            cw - 58.0,
        );
        let resp = if page.is_empty() || act.is_none() {
            resp
        } else {
            resp.on_hover_text("Clic droit : ses réglages")
        };
        // Rien à basculer ici : le clic mène où cela se règle.
        if resp.clicked() && act.is_none() && !page.is_empty() {
            cx.s.act(Action::SystemSettings(page));
            cx.go(Open::None)
        }
        if resp.clicked()
            && let Some(a) = act
        {
            // Réponse immédiate ; le service corrigera si l'action échoue.
            {
                let mut d = cx.s.get();
                match &a {
                    Action::Wifi(b) => d.status.wifi = Some(*b),
                    Action::Bluetooth(b) => d.status.bt = Some(*b),
                    Action::MicMute => d.status.mic_muted ^= true,
                    Action::Awake(b) => d.awake = *b,
                    Action::Quiet(b) => d.quiet = *b,
                    Action::NightLight => {
                        if let Some(n) = &mut d.status.night {
                            if n.on { n.paused ^= true } else { n.on = true }
                        }
                    }
                    _ => {}
                }
            }
            cx.s.act(a);
        }
        if resp.secondary_clicked() && !page.is_empty() {
            cx.s.act(Action::SystemSettings(page));
            cx.go(Open::None)
        }
    }
    ui.set_opacity(base);
}
/// Volume général et son bouton muet.
pub(super) fn volume_row(ui: &mut Ui, r: Rect, cx: &Look) {
    let (t, vol, muted) = (cx.t, cx.v.st.vol, cx.v.st.muted);
    if let Some(v) = slider_muted(
        ui,
        r.with_max_x(r.right() - r.height() - 8.0),
        vol.min(1.0),
        muted,
        vol_icon(vol, muted),
        &t,
        "volume",
    ) {
        cx.s.get().status.vol = v;
        cx.s.act(Action::Volume(v));
        if muted && unmutes(ui, vol, v) {
            cx.s.get().status.muted = false;
            cx.s.act(Action::Mute);
        }
    }
    let m = Rect::from_min_max(pos2(r.right() - r.height(), r.top()), r.max);
    let (resp, h) = hot(ui, m, "muet");
    rr(
        ui.painter(),
        m,
        R_CARD,
        if muted {
            t.fill
        } else {
            t.surface.lerp_to_gamma(t.raised, h)
        },
    );
    text(
        ui.painter(),
        m.center(),
        Align2::CENTER_CENTER,
        ic::SPEAKER_X,
        icon(18.0),
        if muted { t.on_accent } else { t.text },
    );
    if resp.clicked() {
        cx.s.get().status.muted ^= true;
        cx.s.act(Action::Mute)
    }
}

#[derive(Default)]
pub(super) struct Quick {
    outs: Outs,
}
impl Quick {
    fn mixer_height(&self, v: &View) -> f32 {
        let n = v.mixer().len();
        n as f32 * 36.0 + if n == 0 { 0.0 } else { 8.0 } + self.outs.height(v)
    }
    fn mixer_ui(&mut self, ui: &mut Ui, l: f32, w: f32, mut y: f32, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        y = self.outs.draw(ui, l, w, y, cx);
        for (name, ids, vol, muted) in cx.v.mixer() {
            // Une ligne légère par application : le volume général doit rester ce qu'on voit d'abord.
            let c = y + 16.0;
            let key = cx.v.sound_icon(&name);
            app_icon(
                &p,
                Rect::from_center_size(pos2(l + 15.0, c), Vec2::splat(22.0)),
                cx.img,
                &key,
                &name,
                &t,
            );
            text_clip(
                &p,
                pos2(l + 36.0, c),
                Align2::LEFT_CENTER,
                &name,
                regular(13.0),
                if muted { t.dim } else { t.text },
                92.0,
            );
            if let Some(v) = fader(
                ui,
                Rect::from_min_max(pos2(l + 142.0, c - 14.0), pos2(l + w - 46.0, c + 14.0)),
                vol.min(1.0),
                muted,
                &t,
                &name,
            ) {
                cx.set_streams(ids.clone(), Some(v), None)
            }
            if icon_btn(
                ui,
                pos2(l + w - 18.0, c),
                18.0,
                if muted {
                    ic::SPEAKER_X
                } else {
                    vol_icon(vol, false)
                },
                &t,
                (&name, "muet"),
            )
            .on_hover_text(if muted {
                "Remettre le son"
            } else {
                "Couper le son"
            })
            .clicked()
            {
                cx.set_streams(ids, None, Some(!muted))
            }
            y += 36.0;
        }
    }
}
impl Panel for Quick {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(
            372.0,
            378.0
                + self.mixer_height(cx.v)
                + if cx.v.st.brightness.is_some() {
                    52.0
                } else {
                    0.0
                }
                + if cx.v.st.battery.is_some() { 26.0 } else { 0.0 },
        )
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let st = cx.v.st.clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let base = ui.opacity();
        tiles(ui, r.min + vec2(16.0, 16.0), w, 2, 50.0, cx);
        ui.set_opacity(base);
        let mut y = r.top() + 194.0;
        volume_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 42.0)), cx);
        y += 52.0;
        if let Some(b) = st.brightness {
            if let Some(v) = slider(
                ui,
                Rect::from_min_size(pos2(l, y), vec2(w, 42.0)),
                b,
                ic::SUN,
                &t,
                "lum",
            ) {
                cx.s.get().status.brightness = Some(v);
                cx.s.act(Action::Brightness(v))
            }
            y += 52.0;
        }
        self.mixer_ui(ui, l, w, y, cx);
        y += self.mixer_height(cx.v);
        hrule(ui.painter(), Rangef::new(l + 6.0, l + w - 6.0), y - 3.0, &t);
        let bw = (w - 24.0) / 4.0;
        for (i, (g, name, a)) in [
            (ic::CAMERA, "Capture", Action::Screenshot),
            (ic::LOCK, "Verrouiller", Action::Lock),
            if cfg!(target_os = "linux") {
                (ic::POWER, "Éteindre…", Action::Power("promptAll"))
            } else {
                (ic::MOON, "Veille", Action::Suspend)
            },
            (
                ic::GEAR_SIX,
                "Réglages",
                Action::Tool(vec!["settings".into()]),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let (mut q, p) = cx.rise(
                ui,
                base,
                Rect::from_min_size(pos2(l + i as f32 * (bw + 8.0), y), vec2(bw, 66.0)),
                6 + i,
            );
            let (resp, h) = tap(ui, &mut q, name);
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
            text(
                &p,
                q.center() - vec2(0.0, 9.0),
                Align2::CENTER_CENTER,
                g,
                icon(22.0),
                t.text,
            );
            text(
                &p,
                q.center() + vec2(0.0, 17.0),
                Align2::CENTER_CENTER,
                name,
                regular(12.0),
                t.dim,
            );
            if resp.clicked() {
                cx.go(Open::None);
                cx.s.act(a)
            }
        }
        ui.set_opacity(base);
        let mut fy = y + 74.0;
        if let Some((b, ch)) = st.battery {
            text(
                &p,
                pos2(l + 6.0, fy + 8.0),
                Align2::LEFT_CENTER,
                if ch {
                    "Batterie, en charge"
                } else {
                    "Batterie"
                },
                regular(12.0),
                t.dim,
            );
            text(
                &p,
                pos2(l + w - 6.0, fy + 8.0),
                Align2::RIGHT_CENTER,
                format!("{:.0} %", b * 100.0),
                semi(12.0),
                if b < 0.15 && !ch { t.warn } else { t.text },
            );
            fy += 26.0;
        }
        hrule(&p, Rangef::new(l + 6.0, l + w - 6.0), fy, &t);
        let mut qrow = Rect::from_min_size(pos2(l, fy + 8.0), vec2(w, 36.0));
        let (r_quit, h_quit) = tap(ui, &mut qrow, "rapide quitter");
        rr(
            &p,
            qrow,
            R_CTRL,
            t.warn.gamma_multiply(0.08 + 0.14 * h_quit),
        );
        text(
            &p,
            pos2(qrow.left() + 18.0, qrow.center().y),
            Align2::CENTER_CENTER,
            ic::SIGN_OUT,
            icon(18.0),
            t.warn,
        );
        text(
            &p,
            pos2(qrow.left() + 36.0, qrow.center().y),
            Align2::LEFT_CENTER,
            "Quitter Lucarne",
            semi(13.0),
            t.warn.lerp_to_gamma(t.text, 0.25 * (1.0 - h_quit)),
        );
        text(
            &p,
            pos2(qrow.right() - 12.0, qrow.center().y),
            Align2::RIGHT_CENTER,
            "Restaure la barre système",
            regular(12.0),
            t.dim,
        );
        if r_quit.clicked() {
            cx.go(Open::None);
            cx.s.update(|d| {
                d.cmds.push(Cmd::Quit);
                true
            });
        }
    }
}
