//! L'îlot des statuts permanents à droite : icônes indépendantes (Wi-Fi, Bluetooth, Volume, Batterie, Notifications, Heure),
//! chacune ouvrant son mini-panneau dédié.
use super::*;
use crate::config::{Side, Widgets};

pub(super) struct Status {
    pub tray: usize, // icônes de notification qui tiennent à côté de l'encoche
    pos: Vec<(&'static str, f32)>,
    pub deck: widget::Deck,
    own: Rect,   // le verre des boutons, à côté de ceux des widgets
    twice: bool, // le widget « Contrôles » montre déjà les siens : l'îlot ne les répète pas
    lean: bool,  // les boutons ont laissé leurs chiffres et la date à un widget
    full: Option<Full>,
    asked: Full,
}
/// Une barre où « Contrôles » n'a pas tenu, sa largeur et ses widgets : inutile de réessayer tant qu'elle n'a pas changé.
type Full = (f32, Widgets);
impl Default for Status {
    fn default() -> Self {
        Status {
            tray: 0,
            pos: vec![],
            deck: Default::default(),
            own: Rect::ZERO,
            twice: false,
            lean: false,
            full: None,
            asked: Default::default(),
        }
    }
}
impl Status {
    /// Centre horizontal d'un bouton de statut, pour ancrer son mini-panneau juste dessous.
    pub fn x_of(&self, what: &str) -> Option<f32> {
        self.pos.iter().find(|(k, _)| *k == what).map(|(_, x)| *x)
    }
}
impl Status {
    pub fn own(&self) -> Rect {
        self.own
    }
}
impl Island for Status {
    fn want(&mut self, p: &Painter, cx: &Look, w: &mut place::Want) {
        let laid = &cx.v.cfg.studio;
        if self
            .full
            .as_ref()
            .is_some_and(|f| f.0 != cx.width || f.1 != *laid)
        {
            self.full = None
        }
        // À droite, sa place dépend de celle qu'il libère : on la compte d'avance, et on y revient s'il ne tient pas.
        self.twice = if laid.right.contains(&Module::Controls) {
            self.full.is_none()
        } else {
            cx.v.shows(Module::Controls)
        };
        self.asked = (cx.width, laid.clone());
        let sum = |full| zones(p, cx, self.twice, full).iter().map(|z| z.w).sum();
        w.buttons = (!cx.v.cfg.status_in_pill()).then(|| sum(true));
        w.lean = sum(false);
        w.first = laid.right.iter().position(|m| *m == Module::Controls);
        w.tray = if cx.v.cfg.tray { cx.v.tray.len() } else { 0 };
        w.right = self.deck.want(p, cx, Side::Right);
    }
    fn got(&mut self, plan: &place::Plan) {
        self.tray = plan.tray;
        self.lean = plan.lean;
        self.deck.got(&plan.right);
        if self.deck.lost.contains(&Module::Controls) && self.full.is_none() {
            self.full = Some(self.asked.clone())
        }
    }
    /// Les widgets d'abord, du côté de l'encoche ; les boutons gardent le coin.
    fn panes(&mut self, ctx: &Context, r: Rect, _: &Look) -> Vec<Rect> {
        let w = self.deck.width();
        self.deck.lay(ctx, r.left(), r);
        self.own = r.with_min_x(if w > 0.0 {
            r.left() + w + place::SPLIT
        } else {
            r.left()
        });
        self.deck
            .spots
            .iter()
            .map(|s| s.1)
            .chain([self.own])
            .collect()
    }
    fn draw(&mut self, ui: &mut Ui, _: Rect, cx: &mut Cx) {
        self.pos.clear();
        self.deck.draw(ui, cx, Slot::Status);
        let r = self.own;
        if r.width() < 8.0 {
            return;
        }
        let tw = cx.tray_width();
        if tw > 0.0 && !cx.v.cfg.status_in_pill() {
            tray::icons(ui, r, cx)
        }
        let mut x = r.left() + tw + 8.0;
        for (i, z) in zones(ui.painter(), cx, self.twice, !self.lean)
            .into_iter()
            .enumerate()
        {
            let q = Rect::from_min_size(pos2(x, r.top()), vec2(z.w, r.height()));
            self.pos.push((z.what, q.center().x));
            x += z.w;
            zone(ui, q, i, z, cx, Slot::Status);
        }
    }
}
/// Un bouton d'état : son panneau s'ouvre d'un clic, ou d'un cran de molette. Celle du son règle le volume.
pub(super) fn zone(ui: &Ui, q: Rect, i: usize, z: Zone, cx: &mut Cx, slot: Slot) {
    let t = cx.t;
    let Zone {
        what, g, s, tip, ..
    } = z;
    let (resp, h) = hot(ui, cx.reach(q, slot), ("etat", i));
    if resp.clicked() {
        glow(ui, &resp, q.shrink2(vec2(1.0, 4.0)), 10.0)
    }
    rr(
        ui.painter(),
        q.shrink2(vec2(1.0, 4.0)),
        R_CTRL,
        t.raised.gamma_multiply(h),
    );
    let warn =
        (what == "son" && cx.v.st.muted) || g == ic::MICROPHONE_SLASH || g == ic::BATTERY_LOW;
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
        if !s.is_empty() {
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
        let mid = if s.is_empty() {
            q.center().x
        } else {
            q.left() + 15.0
        };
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
                pos2(q.left() + 28.0, q.center().y),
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
    let panel = match what {
        "reseau" => Some(Open::Net),
        "bluetooth" => Some(Open::Bluetooth),
        "batterie" => Some(Open::Power),
        "son" => Some(Open::Sound),
        "rapide" => Some(Open::Quick),
        _ => None,
    };
    let x = q.center().x;
    if resp.clicked() {
        cx.peek.dismiss();
        match (panel, what) {
            (Some(o), _) => cx.ask(Ask::Under(o, slot, x)),
            (_, "fichiers") => cx.s.act(Action::Tool(vec!["files".into()])),
            (_, "outils") => cx.ask(Ask::Hub(2)),
            (_, "heure") => cx.toggle(Open::Calendar),
            (_, "notifs") => cx.ask(Ask::Hub(4)),
            (_, "guide") => cx.toggle(Open::Guide),
            _ => cx.toggle(Open::Prefs),
        }
    }
    if resp.secondary_clicked() {
        cx.peek.dismiss();
        cx.ask(Ask::BarMenu(slot));
    }
    if !resp.hovered() {
        return;
    }
    if what == "son" {
        let d = ui.input(|i| i.smooth_scroll_delta().y);
        if d != 0.0 {
            let v = (cx.v.st.vol + d / 900.0).clamp(0.0, 1.0);
            cx.s.get().status.vol = v;
            cx.s.act(Action::Volume(v));
            cx.learn(Tip::Quick);
        }
    } else if cx.open == Open::None && extras::notch(ui) != 0 {
        match (panel, what) {
            (Some(o), _) => cx.ask(Ask::Under(o, slot, x)),
            (_, "heure") => cx.toggle(Open::Calendar),
            _ => {}
        }
    }
}
/// Un bouton d'état : son nom, son icône, son texte, son explication au survol et sa largeur.
pub(super) struct Zone {
    what: &'static str,
    g: &'static str,
    s: String,
    tip: String,
    pub w: f32,
}
/// Ceux que réunit le widget « Contrôles », choisis ou non dans les réglages.
pub(super) const TOGETHER: [Btn; 4] = [Btn::Net, Btn::Sound, Btn::Battery, Btn::Clock];
pub(super) fn controls(p: &Painter, cx: &Look, full: bool) -> Vec<Zone> {
    build(p, cx, full, &|b| TOGETHER.contains(&b))
        .into_iter()
        .filter(|z| ["reseau", "son", "batterie", "heure"].contains(&z.what))
        .collect()
}
fn zones(p: &Painter, cx: &Look, twice: bool, full: bool) -> Vec<Zone> {
    build(p, cx, full, &|b| {
        cx.v.cfg.buttons.contains(&b) && !(twice && TOGETHER.contains(&b))
    })
}
/// Les boutons demandés, avec la date et les chiffres si `full`. Les états passagers (micro coupé, silence,
/// éveil) s'ajoutent aux boutons choisis tant qu'ils durent.
fn build(p: &Painter, cx: &Look, full: bool, on: &dyn Fn(Btn) -> bool) -> Vec<Zone> {
    let s = &cx.v.st;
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
            format!("{net}\nClic : le détail"),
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
        let (day, dw) = if cx.v.cfg.show_date && full {
            let day = format!("{} {}", day_short(cx.clock.weekday()), cx.clock.day());
            let w = width(p, &day, regular(13.0)) + 8.0;
            (day, w)
        } else {
            (String::new(), 0.0)
        };
        let cw = dw + width(p, "00:00", semi(13.0)) + 16.0;
        v.push((
            "heure",
            "",
            day,
            "Date et heure\nClic : calendrier".into(),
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
    v.into_iter()
        .map(|(what, g, s, tip, w)| {
            // Serrés, la batterie et le son ne gardent que leur icône : le chiffre se lit au survol.
            if !full && ["batterie", "son"].contains(&what) {
                let tip = format!("{s} · {tip}");
                return Zone {
                    what,
                    g,
                    s: String::new(),
                    tip,
                    w: 30.0,
                };
            }
            Zone { what, g, s, tip, w }
        })
        .collect()
}
