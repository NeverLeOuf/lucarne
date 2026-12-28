//! Ce qui joue : pochette, commandes, et les paroles qui défilent.
use super::*;

#[derive(Default)]
pub(super) struct Music {
    verse: Verse,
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
        self.verse = Verse::default()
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
        cx.aura(
            &p.with_clip_rect(b.intersect(p.clip_rect())),
            b.center(),
            b.size() * vec2(0.62, 0.7),
            &m.art,
        );
        if let Some(to) = self.verse.draw(ui, b.shrink(8.0), &ly, pos, &t) {
            cx.s.act(Action::Seek(to));
            // La ligne choisie s'allume sous le doigt, sans attendre la réponse du lecteur.
            cx.s.get().media_pos = (to, m.playing.then(Instant::now));
        }
    }
}

/// Les paroles : la ligne chantée en grand, les autres en retrait, chacune portée par son propre ressort.
#[derive(Default)]
struct Verse {
    song: usize, // les paroles suivies : d'autres repartent de zéro
    at: Vec<Spring>,
    lit: Vec<Spring>,
    look: Option<(f32, f64)>, // décalage choisi à la molette, et jusqu'à quand
}
/// La ligne chantée ; les autres sont la même, en plus petit : rien ne se recoupe quand l'une prend la place de l'autre.
const BIG: f32 = 28.0;
const SMALL: f32 = 0.68;
const GAP: f32 = 16.0;
/// Le ressort a besoin d'un peu d'avance pour arriver avec la voix.
const LEAD: f64 = 0.25;
/// Après un coup de molette, les paroles reprennent le fil d'elles-mêmes.
const BROWSE: f64 = 3.0;
impl Verse {
    /// Dessine, et rend l'instant de la ligne cliquée.
    fn draw(
        &mut self,
        ui: &Ui,
        r: Rect,
        ly: &Arc<Vec<(f64, String)>>,
        pos: f64,
        t: &Theme,
    ) -> Option<f64> {
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.05)));
        let sung = ly.partition_point(|l| l.0 <= pos + LEAD).checked_sub(1);
        let i = sung.unwrap_or(0);
        let wrap = r.width() - 40.0;
        let lines: Vec<_> = ly
            .iter()
            .map(|(_, s)| {
                let quiet = s.trim().is_empty();
                (!quiet).then(|| p.layout(s.trim().to_owned(), display(BIG), t.text, wrap))
            })
            .collect();
        // Le haut de chaque ligne, sur toute la chanson. En retrait, une ligne prend moins de place qu'en grand.
        let high = |n: usize| lines[n].as_ref().map_or(20.0, |g| g.size().y);
        let mut tops = Vec::with_capacity(lines.len());
        let mut y = 0.0;
        for n in 0..lines.len() {
            tops.push(y);
            y += high(n) * if n == i { 1.0 } else { SMALL } + GAP;
        }
        let song = Arc::as_ptr(ly) as usize;
        let fresh = self.song != song || self.at.len() != ly.len();
        if fresh {
            self.song = song;
            self.look = None;
            self.lit = (0..ly.len())
                .map(|n| Spring::new((Some(n) == sung) as u8 as f32))
                .collect();
        }
        // La ligne chantée se tient un peu au-dessus du milieu : on lit surtout ce qui vient.
        let rest = r.height() * 0.40 - tops[i] - high(i) / 2.0;
        let turn = if ui.rect_contains_pointer(r) {
            ui.input(|i| i.smooth_scroll_delta().y)
        } else {
            0.0
        };
        if turn != 0.0 && ui.is_enabled() {
            let from = self.look.map_or(rest, |l| l.0);
            let end = (r.height() * 0.5 - y).min(rest);
            self.look = Some((
                (from + turn).clamp(end, (r.height() * 0.4).max(rest)),
                now + BROWSE,
            ))
        }
        self.look = self.look.filter(|l| l.1 > now);
        let browse = self.look.is_some();
        let shift = self.look.map_or(rest, |l| l.0);
        if fresh {
            self.at = tops.iter().map(|y| Spring::new(y + shift)).collect()
        }
        let (mut moving, mut hit) = (false, None);
        for n in 0..lines.len() {
            let goal = tops[n] + shift;
            let s = &mut self.at[n];
            // Un grand saut dans le morceau : on arrive d'à côté, sans faire défiler toute la chanson.
            if (s.x - goal).abs() > r.height() {
                s.x = goal + (s.x - goal).signum() * 80.0;
                s.v = 0.0
            }
            s.to = goal;
            if browse {
                (s.x, s.v) = (goal, 0.0)
            } else {
                // Les suivantes partent un rien après, comme entraînées par la première.
                let after = n.saturating_sub(i).min(6) as f32;
                s.step(dt, 13.0 - after, 1.0);
            }
            let l = &mut self.lit[n];
            l.to = (Some(n) == sung) as u8 as f32;
            // Un ressort compte en pixels : à l'échelle de 0 à 1, il s'arrêterait trop tôt.
            l.x *= 100.0;
            l.v *= 100.0;
            l.to *= 100.0;
            l.step(dt, 12.0, 1.0);
            moving |= !(s.done() && l.done());
            l.x /= 100.0;
            l.v /= 100.0;
            l.to /= 100.0;
            let k = l.x.clamp(0.0, 1.0);
            let size = SMALL + (1.0 - SMALL) * k;
            let q = Rect::from_min_size(
                r.min + vec2(20.0, s.x),
                vec2(
                    lines[n].as_ref().map_or(56.0, |g| g.size().x) * size,
                    high(n) * size,
                ),
            );
            if q.bottom() < r.top() || q.top() > r.bottom() {
                continue;
            }
            let zone =
                Rect::from_x_y_ranges(r.x_range(), q.expand2(vec2(0.0, GAP / 2.0)).y_range());
            let zone = zone.intersect(r);
            let mut over = 0.0;
            if zone.is_positive() {
                let (resp, h) = hot(ui, zone, ("ligne", n));
                over = h;
                rr(
                    &p,
                    zone.shrink2(vec2(4.0, 0.0)),
                    R_CTRL,
                    t.raised.gamma_multiply(h * 0.5),
                );
                if resp.clicked() {
                    hit = Some(ly[n].0)
                }
            }
            // Plus on s'éloigne de la ligne chantée, plus on s'efface ; et rien n'est tranché net au bord.
            let far = (n as f32 - i as f32).abs();
            let back = if browse {
                0.75
            } else {
                (0.68 - 0.07 * (far - 1.0).max(0.0)).max(0.38)
            };
            let edge =
                (((q.top() - r.top()).min(r.bottom() - q.bottom()) + 24.0) / 32.0).clamp(0.0, 1.0);
            let show = (back + (1.0 - back) * k.max(over)) * edge;
            if let Some(g) = &lines[n] {
                let mut s = egui::epaint::TextShape::new(q.min, g.clone(), t.text);
                if size < 0.999 {
                    let at = q.min.to_vec2();
                    s.transform(egui::emath::TSTransform::new(at * (1.0 - size), size))
                }
                s.opacity_factor *= show;
                p.add(s);
            } else {
                // Un passage sans voix : trois points qui se remplissent jusqu'à la reprise.
                let next = ly.get(n + 1).map_or(ly[n].0, |l| l.0);
                let part = ((pos - ly[n].0) / (next - ly[n].0).max(0.1)).clamp(0.0, 1.0) as f32;
                for d in 0..3 {
                    let full = if Some(n) == sung {
                        (part * 3.0 - d as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    p.circle_filled(
                        pos2(q.left() + 4.0 + d as f32 * 14.0, q.center().y),
                        3.0 + full,
                        t.text.gamma_multiply(show * (0.4 + 0.6 * full)),
                    );
                }
            }
        }
        if moving {
            ui.ctx().request_repaint()
        } else if browse {
            ui.ctx().request_repaint_after_secs(0.2)
        }
        hit.inspect(|_| self.look = None)
    }
}
