//! Les contrôles, dans l'encoche : réseau, son, lumière, état du PC, téléphone, extinction.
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
/// Hauteur d'un interrupteur, et des rangées sous eux.
const TILE: f32 = 56.0;
const LINE: f32 = 40.0;
const CHIP: f32 = 32.0;
/// Ce que demande l'onglet.
pub(super) fn tall(cx: &Look) -> f32 {
    2.0 * TILE
        + 8.0
        + 8.0
        + LINE
        + 8.0
        + CHIP
        + 8.0
        + if cx.v.st.pace.is_some() {
            CHIP + 8.0
        } else {
            0.0
        }
        + if cx.v.tray.is_empty() {
            0.0
        } else {
            CHIP + 8.0
        }
        + 8.0
        + TILE
        + 16.0
        + CHIP
}
/// Les interrupteurs. Clic droit : la page du système ; « › » : la liste des réseaux ou des appareils.
fn tiles(ui: &mut Ui, at: Pos2, w: f32, cx: &mut Cx) {
    let (cols, th) = (3, TILE);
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
                "Notifications en attente"
            } else {
                "Notifications affichées"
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
            cw - 58.0 - 24.0,
        );
        // Ce qui s'ouvre plus loin : les réseaux à portée, les appareils connus.
        let more = match page {
            "wifi" => Some(Open::Net),
            "bluetooth" if act.is_some() => Some(Open::Bluetooth),
            _ => None,
        };
        if let Some(o) = more
            && further(ui, q, name, &t)
        {
            cx.go(o);
            continue;
        }
        let resp = if page.is_empty() || act.is_none() {
            resp
        } else {
            resp.on_hover_text("Clic droit : ses réglages")
        };
        // Rien à basculer ici : le clic mène où cela se règle.
        if resp.clicked() && act.is_none() && !page.is_empty() {
            if page == "wifi" {
                cx.go(Open::Net)
            } else {
                cx.s.act(Action::SystemSettings(page));
                cx.go(Open::None)
            }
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
/// « › » au bout d'une case : elle mène plus loin que son interrupteur.
fn further(ui: &Ui, q: Rect, id: &str, t: &Theme) -> bool {
    let c = q.with_min_x(q.right() - 32.0);
    let (resp, h) = hot(ui, c, (id, "plus loin"));
    rr(
        ui.painter(),
        c.shrink2(vec2(0.0, 10.0)),
        R_CTRL,
        t.raised.gamma_multiply(h),
    );
    text(
        ui.painter(),
        c.center(),
        Align2::CENTER_CENTER,
        ic::CARET_RIGHT,
        icon(12.0),
        t.dim.lerp_to_gamma(t.text, h),
    );
    resp.clicked()
}
/// Volume général et son bouton muet.
fn volume_row(ui: &mut Ui, r: Rect, cx: &Look) {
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
        cx.volume(ui, v)
    }
    let m = Rect::from_min_max(pos2(r.right() - r.height(), r.top()), r.max);
    if mute(ui, m, muted, &t, "muet") {
        cx.s.get().status.muted ^= true;
        cx.s.act(Action::Mute)
    }
}

/// L'état du PC en une phrase, et ce qui la justifie.
fn health(cx: &Look) -> (&'static str, String, String, bool) {
    let (used, total, disk, temp, top) = {
        let d = cx.s.get();
        let s = &d.stats;
        (
            s.ram_used,
            s.ram_total,
            s.disks.first().cloned(),
            s.temp,
            s.top.first().map(|x| x.0.clone()),
        )
    };
    let cpu = cx.v.cpu.last().copied().unwrap_or(0.0);
    let ram = used as f32 / total.max(1) as f32;
    let full = disk
        .as_ref()
        .map_or(0.0, |d| d.1 as f32 / d.2.max(1) as f32);
    let (g, say, bad) = if ram > 0.9 {
        (ic::MEMORY, "Mémoire presque pleine".into(), true)
    } else if full > 0.92 {
        (ic::HARD_DRIVE, "Disque presque plein".into(), true)
    } else if temp.is_some_and(|x| x > 90.0) {
        (ic::THERMOMETER, "Le processeur chauffe".into(), true)
    } else if cpu > 0.85 {
        (
            ic::CPU,
            top.map_or("Ton PC travaille dur".into(), |n| {
                format!("{n} occupe ton PC")
            }),
            false,
        )
    } else {
        (ic::CHECK_CIRCLE, "Ton PC va bien".into(), false)
    };
    let mut sub = vec![];
    if let Some((b, ch)) = cx.v.st.battery {
        sub.push(format!(
            "Batterie {:.0} %{}",
            b * 100.0,
            if ch { ", en charge" } else { "" }
        ))
    }
    if total > 0 && sub.is_empty() {
        sub.push(format!("Mémoire {:.0} %", ram * 100.0))
    }
    if let Some(d) = disk {
        sub.push(format!("{} libres", human(d.2 - d.1)))
    }
    (g, say, sub.join(" · "), bad)
}
/// Une case qui dit quelque chose, et mène plus loin.
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    mut q: Rect,
    id: &str,
    g: &str,
    say: &str,
    sub: &str,
    bad: bool,
    t: &Theme,
) -> bool {
    let (resp, h) = tap(ui, &mut q, id);
    let p = ui.painter();
    rr(p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
    text(
        p,
        pos2(q.left() + 24.0, q.center().y),
        Align2::CENTER_CENTER,
        g,
        icon_fill(22.0),
        if bad { t.warn } else { t.accent },
    );
    for (s, y, f, k) in [
        (say, -9.0, semi(13.0), t.text),
        (sub, 9.0, regular(12.0), t.dim),
    ] {
        text_clip(
            p,
            pos2(q.left() + 52.0, q.center().y + y),
            Align2::LEFT_CENTER,
            s,
            f,
            k,
            q.width() - 84.0,
        );
    }
    text(
        p,
        pos2(q.right() - 16.0, q.center().y),
        Align2::CENTER_CENTER,
        ic::CARET_RIGHT,
        icon(12.0),
        t.dim.lerp_to_gamma(t.text, h),
    );
    resp.clicked()
}
/// Un bouton du pied : une icône et un mot.
fn foot(ui: &mut Ui, mut q: Rect, g: &str, name: &str, warn: bool, t: &Theme) -> bool {
    let (resp, h) = tap(ui, &mut q, name);
    let p = ui.painter();
    rr(
        p,
        q,
        R_CTRL,
        if warn {
            t.warn.gamma_multiply(0.10 + 0.16 * h)
        } else {
            t.raised.lerp_to_gamma(t.line, h)
        },
    );
    text(
        p,
        pos2(q.left() + 18.0, q.center().y),
        Align2::CENTER_CENTER,
        g,
        icon(14.0),
        if warn { t.warn } else { t.accent },
    );
    text(
        p,
        pos2(q.left() + 34.0, q.center().y),
        Align2::LEFT_CENTER,
        name,
        semi(12.0),
        if warn {
            t.warn.lerp_to_gamma(t.text, 0.2 * (1.0 - h))
        } else {
            t.text
        },
    );
    resp.clicked()
}
pub(super) fn draw(ui: &mut Ui, b: Rect, cx: &mut Cx) {
    let t = cx.t;
    let base = ui.opacity();
    tiles(ui, b.min, b.width(), cx);
    let mut y = b.top() + 2.0 * TILE + 16.0;
    let half = (b.width() - 8.0) / 2.0;
    let light = cx.v.st.brightness;
    let r = Rect::from_min_size(
        pos2(b.left(), y),
        vec2(if light.is_some() { half } else { b.width() }, LINE),
    );
    volume_row(ui, r.with_max_x(r.right() - 32.0), cx);
    if further(ui, r, "son", &t) {
        cx.go(Open::Sound)
    }
    if let Some(l) = light
        && let Some(v) = slider(
            ui,
            Rect::from_min_size(pos2(b.left() + half + 8.0, y), vec2(half, LINE)),
            l,
            ic::SUN,
            &t,
            "lum",
        )
    {
        cx.s.get().status.brightness = Some(v);
        cx.s.act(Action::Brightness(v))
    }
    y += LINE + 8.0;
    if let Some(now) = cx.v.st.pace {
        let n = crate::state::Pace::ALL.len() as f32;
        let cw = (b.width() + 8.0) / n - 8.0;
        for (i, p) in crate::state::Pace::ALL.into_iter().enumerate() {
            let mut q =
                Rect::from_min_size(pos2(b.left() + i as f32 * (cw + 8.0), y), vec2(cw, CHIP));
            let (resp, h) = tap(ui, &mut q, p.label());
            let on = p == now;
            rr(
                ui.painter(),
                q,
                R_CTRL,
                if on {
                    t.fill
                } else {
                    t.raised.lerp_to_gamma(t.line, h)
                },
            );
            text(
                ui.painter(),
                q.center(),
                Align2::CENTER_CENTER,
                p.label(),
                semi(12.0),
                if on { t.on_accent } else { t.text },
            );
            if resp.clicked() && !on {
                cx.s.get().status.pace = Some(p);
                cx.s.act(Action::Pace(p));
            }
        }
        y += CHIP + 8.0;
    }
    // Ce qui se fait d'un clic. L'écran de l'iPhone n'est proposé que si le PC sait le recevoir.
    let mirror = cx.s.get().mirror.clone();
    let mut names = vec!["Capture", "Copies", "Verrouiller", OFF];
    if let Some(pin) = &mirror {
        names.insert(
            2,
            if pin.is_some() {
                "Fermer l'iPhone"
            } else {
                "Écran de l'iPhone"
            },
        )
    }
    let cw = (b.width() + 8.0) / names.len() as f32 - 8.0;
    for (i, n) in names.into_iter().enumerate() {
        let q = Rect::from_min_size(pos2(b.left() + i as f32 * (cw + 8.0), y), vec2(cw, CHIP));
        if !cx.chip(ui, q, n, n) {
            continue;
        }
        match n {
            "Copies" => cx.go(Open::Clip),
            "Capture" | "Verrouiller" => {
                cx.go(Open::None);
                cx.s.act(if n == "Capture" {
                    Action::Screenshot
                } else {
                    Action::Lock
                })
            }
            OFF => {
                cx.go(Open::None);
                cx.s.act(if cfg!(target_os = "linux") {
                    Action::Power("promptAll")
                } else {
                    Action::Suspend
                })
            }
            _ => crate::mirror::toggle(cx.s),
        }
    }
    y += CHIP + 8.0;
    // Les icônes des applications en arrière-plan.
    if !cx.v.tray.is_empty() {
        let tr = Rect::from_min_size(pos2(b.left() - 6.0, y), vec2(b.width() + 12.0, CHIP));
        tray::icons(ui, tr, cx);
        y += CHIP + 8.0
    }
    y += 8.0;
    hrule(ui.painter(), b.x_range(), y - 8.0, &t);
    let cell = |i: f32| Rect::from_min_size(pos2(b.left() + i * (half + 8.0), y), vec2(half, TILE));
    let (q, _) = cx.rise(ui, base, cell(0.0), 6);
    let (g, say, sub, bad) = health(cx);
    if card(ui, q, "état du PC", g, &say, &sub, bad, &t) {
        meters::watch(crate::tools::mesures::Page::All, cx)
    }
    // Le téléphone, qu'il soit déjà à portée ou pas encore relié.
    let (q, _) = cx.rise(ui, base, cell(1.0), 7);
    let near =
        cx.v.share
            .peers
            .iter()
            .find(|x| x.kind == crate::share::Kind::Phone);
    let phone = cx.v.share.handset.as_ref().map(|h| h.line());
    let code = mirror.flatten().map(|p| {
        (
            format!("Code pour l'iPhone : {p}"),
            "Centre de contrôle, Recopie de l'écran",
        )
    });
    let (say, sub) = match near {
        _ if let Some((say, sub)) = &code => (say.as_str(), *sub),
        Some(x) => (x.name.as_str(), "Glisse un fichier sur l'encoche"),
        None if phone.is_some() => (
            phone.as_deref().unwrap_or("Téléphone"),
            "Absent : même Wi-Fi, Lucarne ouvert sur le téléphone",
        ),
        None => ("Connecter mon téléphone", "Photos et fichiers, sans câble"),
    };
    if card(ui, q, "téléphone", ic::DEVICE_MOBILE, say, sub, false, &t) {
        phone::pair(cx)
    }
    ui.set_opacity(base);
    // Le pied tient au bas du panneau, quelle que soit sa taille.
    y = (y + TILE + 8.0).max(b.bottom() - CHIP - 4.0);
    hrule(ui.painter(), b.x_range(), y - 4.0, &t);
    let q = Rect::from_min_size(pos2(b.left(), y + 4.0), vec2(112.0, CHIP));
    if foot(ui, q, ic::GEAR_SIX, "Réglages", false, &t) {
        cx.go(Open::Prefs)
    }
    let q = Rect::from_min_size(pos2(b.right() - 152.0, y + 4.0), vec2(152.0, CHIP));
    if foot(ui, q, ic::SIGN_OUT, "Quitter Lucarne", true, &t) {
        cx.go(Open::None);
        cx.s.update(|d| {
            d.cmds.push(Cmd::Quit);
            true
        });
    }
}
const OFF: &str = if cfg!(target_os = "linux") {
    "Éteindre…"
} else {
    "Veille"
};
