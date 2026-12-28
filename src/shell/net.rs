//! Mini-panneau Réseau & Wi-Fi, ouvert depuis l'icône réseau à droite.
use super::*;

/// Le réseau à partager : pas encore lu, son nom et son QR code, ou pourquoi c'est impossible.
type Card = Option<Result<(String, crate::qr::Qr), String>>;
const QR: f32 = 176.0;

#[derive(Default)]
pub(super) struct Net {
    card: Option<Arc<std::sync::Mutex<Card>>>,
}
impl Net {
    #[cfg(target_os = "linux")]
    pub fn demo(&mut self) {
        let qr = crate::qr::encode("WIFI:T:WPA;S:Maison;P:exemple-12345;;");
        let got = qr.map(|q| ("Maison".to_owned(), q)).ok_or(String::new());
        self.card = Some(Arc::new(std::sync::Mutex::new(Some(got))))
    }
}
impl Panel for Net {
    fn size(&self, cx: &Look) -> Vec2 {
        let extra = match (&self.card, cx.v.st.wifi) {
            (Some(_), _) => QR + 24.0,
            (_, Some(_)) => 96.0,
            _ => 0.0,
        };
        vec2(320.0, 176.0 + extra)
    }
    fn back(&mut self) -> bool {
        self.card.take().is_some()
    }
    /// La clé du réseau part avec le panneau.
    fn shut(&mut self) {
        self.card = None
    }
    fn open(&mut self, _: &mut Cx) {
        self.card = None
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let (t, st) = (cx.t, cx.v.st.clone());
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let (g, label) = cx.v.net();
        let on = st.wifi.unwrap_or(!st.net_name.is_empty());

        text(
            &p,
            pos2(l + 16.0, r.top() + 32.0),
            Align2::CENTER_CENTER,
            g,
            icon_fill(22.0),
            if on { t.accent } else { t.dim },
        );
        text_clip(
            &p,
            pos2(l + 40.0, r.top() + 24.0),
            Align2::LEFT_CENTER,
            if st.wifi.is_some() {
                "Wi-Fi"
            } else {
                "Réseau"
            },
            semi(15.0),
            t.text,
            w - 48.0,
        );
        text_clip(
            &p,
            pos2(l + 40.0, r.top() + 44.0),
            Align2::LEFT_CENTER,
            label.strip_prefix("Wi-Fi : ").unwrap_or(&label),
            regular(12.0),
            t.dim,
            w - 48.0,
        );

        let mut y = r.top() + 64.0;
        hrule(&p, Rangef::new(l, l + w), y, &t);
        y += 12.0;

        if let Some(card) = self.card.clone() {
            let card = card.lock().unwrap_or_else(|e| e.into_inner());
            let q = Rect::from_center_size(pos2(r.center().x, y + QR / 2.0 + 4.0), Vec2::splat(QR));
            let (head, sub) = match &*card {
                None => ("Lecture du réseau…".to_owned(), ""),
                Some(Err(e)) => (e.clone(), ""),
                Some(Ok(_)) if cx.v.veil => (
                    "Masqué".to_owned(),
                    "Ton écran est partagé : ce code donne ton Wi-Fi.",
                ),
                Some(Ok((name, qr))) => {
                    crate::qr::draw(&p, q, qr);
                    (name.clone(), "Vise-le avec l'appareil photo du téléphone.")
                }
            };
            let ty = if matches!(&*card, Some(Ok(_))) && !cx.v.veil {
                q.bottom() + 20.0
            } else {
                q.center().y
            };
            let c = Align2::CENTER_CENTER;
            text_clip(&p, pos2(r.center().x, ty), c, &head, semi(13.0), t.text, w);
            text_clip(
                &p,
                pos2(r.center().x, ty + 20.0),
                c,
                sub,
                regular(12.0),
                t.dim,
                w,
            );
            let done = Rect::from_min_size(pos2(l, r.bottom() - 48.0), vec2(w, 32.0));
            if cx.chip(ui, done, "Terminé", "wifi qr fin") {
                self.card = None
            }
            return;
        }

        if let Some(wifi) = st.wifi {
            let mut row = Rect::from_min_size(pos2(l, y), vec2(w, 44.0));
            let (resp, h) = tap(ui, &mut row, "wifi bascule");
            rr(&p, row, R_CARD, t.raised.gamma_multiply(0.55 * h));
            text(
                &p,
                pos2(row.left() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                if wifi {
                    "Wi-Fi activé"
                } else {
                    "Wi-Fi désactivé"
                },
                semi(13.0),
                t.text,
            );
            let k = fade(ui.ctx(), resp.id.with("on"), wifi, 0.16);
            switch(
                &p,
                Rect::from_center_size(pos2(row.right() - 28.0, row.center().y), vec2(42.0, 24.0)),
                k,
                &t,
            );
            if resp.clicked() {
                cx.s.get().status.wifi = Some(!wifi);
                cx.s.act(Action::Wifi(!wifi));
            }
            y += 52.0;
            if cx.chip(
                ui,
                Rect::from_min_size(pos2(l, y), vec2(w, 32.0)),
                "Connecter un téléphone à ce Wi-Fi",
                "wifi qr",
            ) {
                let card: Arc<std::sync::Mutex<Card>> = Default::default();
                self.card = Some(card.clone());
                let s = cx.s.clone();
                crate::services::spawn("wifi-qr", move || {
                    let got = crate::wifi::card();
                    *card.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
                    s.poke()
                })
            }
            y += 44.0;
        }

        // Débits instantanés discrets (tabular-nums).
        let down = cx.v.down.last().copied().unwrap_or(0.0) as u64;
        let up = cx.v.up.last().copied().unwrap_or(0.0) as u64;
        let half = (w - 8.0) / 2.0;
        for (i, (ico, title_s, val)) in [
            (ic::ARROW_DOWN, "Réception", format!("{}/s", human(down))),
            (ic::ARROW_UP, "Envoi", format!("{}/s", human(up))),
        ]
        .into_iter()
        .enumerate()
        {
            let q = Rect::from_min_size(pos2(l + i as f32 * (half + 8.0), y), vec2(half, 44.0));
            rr(&p, q, R_CARD, t.surface);
            text(
                &p,
                pos2(q.left() + 16.0, q.center().y),
                Align2::CENTER_CENTER,
                ico,
                icon(14.0),
                t.accent,
            );
            text(
                &p,
                pos2(q.left() + 32.0, q.top() + 14.0),
                Align2::LEFT_CENTER,
                title_s,
                regular(12.0),
                t.dim,
            );
            text(
                &p,
                pos2(q.left() + 32.0, q.bottom() - 14.0),
                Align2::LEFT_CENTER,
                val,
                semi(12.0),
                t.text,
            );
        }
        y += 56.0;

        let cw = (w - 8.0) / 2.0;
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l, y), vec2(cw, 32.0)),
            "Réglages réseau",
            "wifi reg",
        ) {
            cx.go(Open::None);
            cx.s.act(Action::SystemSettings("wifi"));
        }
        if cx.chip(
            ui,
            Rect::from_min_size(pos2(l + cw + 8.0, y), vec2(cw, 32.0)),
            "Tous les contrôles",
            "wifi rapide",
        ) {
            cx.ask(Ask::Hub(hub::CONTROLS));
        }
    }
}
