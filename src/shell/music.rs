//! Ce qui joue : pochette, commandes, et les paroles qui défilent.
use super::*;

#[derive(Default)]
pub(super) struct Music {
    at: Option<Spring>,
}
impl Panel for Music {
    fn size(&self, cx: &Look) -> Vec2 {
        if cx.v.media.is_some() {
            vec2(720.0, 430.0)
        } else {
            vec2(460.0, 150.0)
        }
    }
    fn open(&mut self, _: &mut Cx) {
        self.at = None
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let Some(m) = cx.v.media.clone() else {
            text(
                &p,
                r.center() - vec2(0.0, 22.0),
                Align2::CENTER_CENTER,
                ic::MUSIC_NOTES,
                icon_fill(28.0),
                t.accent,
            );
            text(
                &p,
                r.center() + vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                "Aucune musique en cours",
                semi(15.0),
                t.text,
            );
            text(
                &p,
                r.center() + vec2(0.0, 36.0),
                Align2::CENTER_CENTER,
                "Lance un titre dans ton lecteur ou ton navigateur.",
                regular(13.0),
                t.dim,
            );
            return;
        };
        let hue = cx
            .img
            .tint(&m.art)
            .map_or(t.fill, |c| pill::vivid(c, t.dark));
        let (mut prev, mut next, mut play) = (
            pressed(ui, Key::ArrowLeft),
            pressed(ui, Key::ArrowRight),
            pressed(ui, Key::Space),
        );
        let dv =
            0.05 * (pressed(ui, Key::ArrowUp) as i32 - pressed(ui, Key::ArrowDown) as i32) as f32;
        if dv != 0.0 {
            let v = (cx.v.st.vol + dv).clamp(0.0, 1.0);
            cx.s.get().status.vol = v;
            cx.s.act(Action::Volume(v))
        }
        // À gauche : pochette, titre, commandes.
        let a = Rect::from_min_size(r.min + vec2(16.0, 16.0), vec2(230.0, 230.0));
        let art = Rect::from_center_size(a.center(), Vec2::splat(230.0));
        cx.aura(&p, art.center(), vec2(440.0, 330.0), &m.art);
        if let Some(x) = cx.img.get(&m.art, 256) {
            cover(&p, art, R_CARD, &x, 1.0)
        } else {
            rr(&p, art, R_CARD, t.surface);
            text(
                &p,
                art.center(),
                Align2::CENTER_CENTER,
                ic::MUSIC_NOTES,
                icon_fill(56.0),
                hue,
            );
        }
        if m.playing {
            let b = Rect::from_min_size(art.left_bottom() + vec2(10.0, -36.0), vec2(38.0, 26.0));
            rr(&p, b, R_CTRL, Color32::from_black_alpha(170));
            cx.music_bars(
                &p,
                b.center(),
                16.0,
                if t.dark {
                    hue
                } else {
                    hue.lerp_to_gamma(Color32::WHITE, 0.6)
                },
            );
        }
        let mid = a.center().x;
        text_clip(
            &p,
            pos2(mid, a.bottom() + 26.0),
            Align2::CENTER_CENTER,
            &m.title,
            semi(15.0),
            t.text,
            236.0,
        );
        text_clip(
            &p,
            pos2(mid, a.bottom() + 48.0),
            Align2::CENTER_CENTER,
            &m.artist,
            regular(13.0),
            t.dim,
            236.0,
        );
        let pos = cx.v.media_at();
        if let Some(len) = m.valid_len() {
            let bar = Rect::from_min_size(pos2(a.left(), a.bottom() + 68.0), vec2(a.width(), 6.0));
            let s = seek(ui, bar, pos, len, hue, &t, "position grande");
            if let Some(target) = s.commit {
                cx.s.act(Action::Seek(target))
            }
            text(
                &p,
                bar.left_bottom() + vec2(0.0, 12.0),
                Align2::LEFT_CENTER,
                hms(s.shown.round() as i64),
                regular(12.0),
                t.dim,
            );
            text(
                &p,
                bar.right_bottom() + vec2(0.0, 12.0),
                Align2::RIGHT_CENTER,
                hms(len.round() as i64),
                regular(12.0),
                t.dim,
            );
        } else {
            live_badge(&p, pos2(mid, a.bottom() + 74.0), Align2::CENTER_CENTER, &t);
        }
        let y = a.bottom() + 116.0;
        prev |= icon_btn(
            ui,
            pos2(mid - 62.0, y),
            24.0,
            ic::SKIP_BACK,
            &t,
            "prec grand",
        )
        .clicked();
        next |= icon_btn(
            ui,
            pos2(mid + 62.0, y),
            24.0,
            ic::SKIP_FORWARD,
            &t,
            "suiv grand",
        )
        .clicked();
        let (resp, h) = hot(
            ui,
            Rect::from_center_size(pos2(mid, y), Vec2::splat(54.0)),
            "lecture grand",
        );
        p.circle_filled(pos2(mid, y), 25.0 + h * 2.0, hue);
        text(
            &p,
            pos2(mid, y),
            Align2::CENTER_CENTER,
            if m.playing { ic::PAUSE } else { ic::PLAY },
            icon_fill(22.0),
            over(hue),
        );
        play |= resp.clicked();
        text(
            &p,
            pos2(mid, r.bottom() - 18.0),
            Align2::CENTER_CENTER,
            "Espace pause   ← → titre   ↑ ↓ son",
            regular(12.0),
            t.dim,
        );
        for (on, k) in [(prev, "Previous"), (next, "Next"), (play, "PlayPause")] {
            if on {
                cx.s.act(Action::Media(k))
            }
        }

        // À droite : les paroles défilent, la ligne chantée au centre.
        let b = Rect::from_min_max(
            pos2(a.right() + 16.0, r.top() + 16.0),
            r.max - vec2(16.0, 16.0),
        );
        rr(&p, b, R_CARD, t.surface.lerp_to_gamma(hue, 0.10));
        let ly = cx.v.lyrics.clone();
        if ly.is_empty() {
            let (one, two) = if !cx.v.cfg.lyrics {
                (
                    "Afficher les paroles ?",
                    "Le titre et l'artiste seront envoyés à LRCLIB.",
                )
            } else {
                match cx.v.lyric_state {
                    1 => ("Recherche des paroles…", ""),
                    2 => (
                        "Pas de paroles pour ce titre",
                        "Elles viennent de LRCLIB, une base libre et incomplète.",
                    ),
                    3 => (
                        "Paroles indisponibles",
                        "Pas de réponse de LRCLIB. Nouvel essai au prochain titre.",
                    ),
                    _ => ("Paroles", ""),
                }
            };
            text(
                &p,
                b.center() - vec2(0.0, 26.0),
                Align2::CENTER_CENTER,
                one,
                semi(15.0),
                t.text,
            );
            text(
                &p,
                b.center(),
                Align2::CENTER_CENTER,
                two,
                regular(12.0),
                t.dim,
            );
            if !cx.v.cfg.lyrics
                && cx.chip(
                    ui,
                    Rect::from_center_size(b.center() + vec2(0.0, 38.0), vec2(150.0, 34.0)),
                    "Oui, afficher",
                    "paroles oui",
                )
            {
                cx.s.set(|c| c.lyrics = true);
            }
            return;
        }
        let i = ly.partition_point(|l| l.0 <= pos) as f32 - 1.0;
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        let s = self.at.get_or_insert(Spring::new(i * 40.0));
        if (s.x - i * 40.0).abs() > 400.0 {
            *s = Spring::new(i * 40.0)
        }
        s.to = i * 40.0;
        s.step(dt, 11.0, 1.0);
        if !s.done() {
            ui.ctx().request_repaint()
        }
        let off = s.x / 40.0;
        let q = p.with_clip_rect(b.shrink(6.0).intersect(p.clip_rect()));
        for (n, (at, line)) in ly.iter().enumerate() {
            let d = n as f32 - off;
            if d.abs() > 5.0 {
                continue;
            }
            // Un clic sur une ligne y emmène la musique.
            let zone = Rect::from_center_size(
                pos2(b.center().x, b.center().y + d * 40.0),
                vec2(b.width() - 24.0, 38.0),
            )
            .intersect(b.shrink(6.0));
            let (resp, h) = if zone.is_positive() {
                let x = hot(ui, zone, ("ligne", n));
                (Some(x.0), x.1)
            } else {
                (None, 0.0)
            };
            rr(&q, zone, R_CTRL, t.raised.gamma_multiply(h * 0.7));
            if resp.is_some_and(|r| r.clicked()) {
                cx.s.act(Action::Seek(*at))
            }
            let near = (1.0 - d.abs()).clamp(0.0, 1.0).max(h * 0.6);
            let c = t
                .dim
                .gamma_multiply((1.0 - d.abs() * 0.17).clamp(0.12, 1.0))
                .lerp_to_gamma(t.text, near);
            let s = if line.is_empty() { "♪" } else { line };
            // Une ligne trop longue rétrécit avant d'être coupée.
            let size = (15.0 + 5.0 * near)
                .min(
                    (15.0 + 5.0 * near) * (b.width() - 36.0)
                        / width(&q, s, semi(15.0 + 5.0 * near)).max(1.0),
                )
                .max(13.0);
            text_clip(
                &q,
                pos2(b.center().x, b.center().y + d * 40.0),
                Align2::CENTER_CENTER,
                s,
                semi(size),
                c,
                b.width() - 32.0,
            );
        }
    }
}
