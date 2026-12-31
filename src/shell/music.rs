//! Ce qui joue : pochette, commandes, et les paroles qui défilent.
use super::*;

#[derive(Default)]
pub(super) struct Music {
    verse: Verse,
}
impl Panel for Music {
    fn shut(&mut self) {
        self.verse = Verse::default()
    }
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
        // La pochette teinte à peine le fond : l'ambiance, sans manger le contraste des paroles.
        p.rect_filled(r, 0.0, hue.gamma_multiply(if t.dark { 0.10 } else { 0.06 }));
        let (back, on) = cx.v.skips();
        let (mut prev, mut next, mut play) = (
            pressed(ui, Key::ArrowLeft) && back,
            pressed(ui, Key::ArrowRight) && on,
            pressed(ui, Key::Space),
        );
        let dv =
            0.05 * (pressed(ui, Key::ArrowUp) as i32 - pressed(ui, Key::ArrowDown) as i32) as f32;
        if dv != 0.0 {
            let v = (cx.v.st.vol + dv).clamp(0.0, 1.0);
            cx.volume(ui, v)
        }
        // À gauche : pochette, titre, commandes. Un direct n'a que sa pochette ici : le reste prend la place des paroles.
        let live = cx.v.live;
        let a = Rect::from_min_size(r.min + vec2(16.0, 16.0), vec2(230.0, 230.0));
        let a = if live {
            a.translate(vec2(0.0, r.center().y - a.center().y))
        } else {
            a
        };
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
        if live {
            let b = Rect::from_min_max(
                pos2(a.right() + 16.0, r.top() + 16.0),
                r.max - vec2(16.0, 16.0),
            );
            rr(&p, b, R_CARD, t.surface.lerp_to_gamma(hue, 0.10));
            let at = b.right_top() + vec2(-16.0, 16.0);
            live_badge(&p, at, Align2::RIGHT_TOP, &t, m.playing);
            let c = b.center();
            let room = b.width() - 48.0;
            text_clip(
                &p,
                c - vec2(0.0, 68.0),
                Align2::CENTER_CENTER,
                &m.title,
                semi(15.0),
                t.text,
                room,
            );
            text_clip(
                &p,
                c - vec2(0.0, 44.0),
                Align2::CENTER_CENTER,
                cx.v.live_line(&m.artist),
                regular(13.0),
                t.dim,
                room,
            );
            if big_play(ui, c + vec2(0.0, 16.0), m.playing, hue) || play {
                cx.s.act(Action::Media("PlayPause"))
            }
            text(
                &p,
                pos2(c.x, b.bottom() - 24.0),
                Align2::CENTER_CENTER,
                "Espace pause   ↑ ↓ son",
                regular(12.0),
                t.dim,
            );
            return;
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
        if m.playing {
            // Le temps qui passe et la ligne qui vient, même dans un silence ou sans animations.
            let next = cx.v.next_line(LEAD).map_or(1.0, |n| n.min(1.0));
            ui.ctx().request_repaint_after_secs(next)
        }
        if let Some(len) = m.valid_len() {
            let bar = Rect::from_min_size(pos2(a.left(), a.bottom() + 68.0), vec2(a.width(), 6.0));
            let s = seek(ui, bar, pos, len, hue, &t, "position grande", m.no_seek);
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
        }
        let y = a.bottom() + 116.0;
        prev |= back
            && icon_btn(
                ui,
                pos2(mid - 62.0, y),
                24.0,
                ic::SKIP_BACK,
                &t,
                "prec grand",
            )
            .clicked();
        next |= on
            && icon_btn(
                ui,
                pos2(mid + 62.0, y),
                24.0,
                ic::SKIP_FORWARD,
                &t,
                "suiv grand",
            )
            .clicked();
        play |= big_play(ui, pos2(mid, y), m.playing, hue);
        text(
            &p,
            pos2(mid, r.bottom() - 18.0),
            Align2::CENTER_CENTER,
            match (back, on) {
                (true, true) => "Espace pause   ← → titre   ↑ ↓ son",
                (true, false) => "Espace pause   ← titre   ↑ ↓ son",
                (false, true) => "Espace pause   → titre   ↑ ↓ son",
                (false, false) => "Espace pause   ↑ ↓ son",
            },
            regular(12.0),
            t.dim,
        );
        for (hit, k) in [(prev, "Previous"), (next, "Next"), (play, "PlayPause")] {
            if hit {
                cx.s.act(Action::Media(k))
            }
        }

        // À droite : les paroles défilent, la ligne chantée au centre.
        let b = Rect::from_min_max(
            pos2(a.right() + 16.0, r.top() + 16.0),
            r.max - vec2(16.0, 16.0),
        );
        rr(&p, b, R_CARD, t.surface.lerp_to_gamma(hue, 0.16));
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
                        "Pas de réponse de LRCLIB. Lucarne réessaie toute seule.",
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
            if cx.v.cfg.lyrics {
                hush_lyrics(ui, b, cx);
            }
            return;
        }
        cx.aura(
            &p.with_clip_rect(b.intersect(p.clip_rect())),
            b.center(),
            b.size() * vec2(0.62, 0.7),
            &m.art,
        );
        let to = self.verse.draw(ui, b.shrink(8.0), &ly, pos, &t, m.no_seek);
        // Un oui se reprend là où il s'est donné. Posé après les lignes : c'est lui qui prend le clic.
        if hush_lyrics(ui, b, cx) {
            return;
        }
        if let Some(to) = to {
            cx.s.act(Action::Seek(to));
            // La ligne choisie s'allume sous le doigt, sans attendre la réponse du lecteur.
            cx.s.get().media_pos = (to, m.playing.then(Instant::now));
        }
    }
}

fn big_play(ui: &mut Ui, at: Pos2, playing: bool, hue: Color32) -> bool {
    let r = Rect::from_center_size(at, Vec2::splat(54.0));
    let (resp, h) = hot(ui, r, "lecture grand");
    let p = ui.painter();
    p.circle_filled(at, 25.0 + h * 2.0, hue);
    text(
        p,
        at,
        Align2::CENTER_CENTER,
        if playing { ic::PAUSE } else { ic::PLAY },
        icon_fill(22.0),
        over(hue),
    );
    resp.clicked()
}

/// Les paroles : la ligne chantée en grand, les autres en retrait. Le bloc défile d'un seul élan.
#[derive(Default)]
struct Verse {
    song: usize,                 // les paroles suivies : d'autres repartent de zéro
    cut: (usize, f32, Vec<f32>), // où couper chaque ligne : calculé une fois par chanson et par largeur
    lit: Vec<Spring>,
    look: Option<(f32, f64)>, // décalage choisi à la molette, et jusqu'à quand
    shift: f32,               // où le bloc est posé, pour repartir de là
}
/// La ligne chantée ; les autres sont la même, en plus petit : rien ne se recoupe quand l'une prend la place de l'autre.
const BIG: f32 = 28.0;
const LIFT: f32 = 1.05;
const SMALL: f32 = 0.68;
const GAP: f32 = 16.0;
/// Passage d'une ligne à l'autre : assez long pour se suivre, assez court pour ne pas traîner.
const SCROLL: f32 = 0.36;
/// Blanc de la ligne chantée, sur le sombre seulement. En clair, le texte du thème reste le plus lisible.
const SUNG: Color32 = Color32::from_rgb(0xf5, 0xf7, 0xfa);
/// Le ressort a besoin d'un peu d'avance pour arriver avec la voix.
const LEAD: f64 = 0.25;
/// Après un coup de molette, les paroles reprennent le fil d'elles-mêmes.
const BROWSE: f64 = 3.0;
/// En haut et en bas, les paroles fondent sur cette hauteur au lieu d'être tranchées au bord.
const MELT: f32 = 40.0;
/// Le texte par bandes fines, de plus en plus claires vers le bord. Loin des bords, il se dessine d'un seul tenant.
fn melt(p: &Painter, r: Rect, q: Rect, s: egui::epaint::TextShape) {
    const BANDS: usize = 8;
    let inner = r.shrink2(vec2(0.0, MELT));
    if inner.top() <= q.top() && q.bottom() <= inner.bottom() {
        p.add(s);
        return;
    }
    let band = |ys: Rangef, k: f32| {
        if ys.intersects(q.y_range()) {
            let mut s = s.clone();
            s.opacity_factor *= k;
            p.with_clip_rect(Rect::from_x_y_ranges(r.x_range(), ys).intersect(p.clip_rect()))
                .add(s);
        }
    };
    band(inner.y_range(), 1.0);
    let h = MELT / BANDS as f32;
    for i in 0..BANDS {
        let k = (i as f32 + 0.5) / BANDS as f32;
        let k = k * k * (3.0 - 2.0 * k);
        let d = i as f32 * h;
        band(Rangef::new(r.top() + d, r.top() + d + h), k);
        band(Rangef::new(r.bottom() - d - h, r.bottom() - d), k);
    }
}
/// Une ligne trop longue se partage en parts égales : jamais un mot tout seul à la fin.
/// Rend la largeur où la couper.
fn verse(p: &Painter, s: &str, wrap: f32) -> f32 {
    let lay = |w: f32| p.layout(s.to_owned(), display(BIG), Color32::WHITE, w);
    let g = lay(wrap);
    let n = g.rows.len();
    if n < 2 {
        return wrap;
    }
    let whole: f32 = g.rows.iter().map(|r| r.rect().width()).sum();
    // Le premier partage qui tient sur autant de lignes.
    [1.04, 1.12, 1.22]
        .iter()
        .map(|k| whole / n as f32 * k)
        .filter(|w| *w < wrap)
        .find(|w| lay(*w).rows.len() <= n)
        .unwrap_or(wrap)
}
impl Verse {
    /// Dessine, et rend l'instant de la ligne cliquée.
    fn draw(
        &mut self,
        ui: &Ui,
        r: Rect,
        ly: &Arc<Vec<(f64, String)>>,
        pos: f64,
        t: &Theme,
        fixed: bool,
    ) -> Option<f64> {
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.05)));
        let sung = ly.partition_point(|l| l.0 <= pos + LEAD).checked_sub(1);
        let i = sung.unwrap_or(0);
        let wrap = r.width() - 40.0;
        let song = Arc::as_ptr(ly) as usize;
        if (self.cut.0, self.cut.1, self.cut.2.len()) != (song, wrap, ly.len()) {
            let cut = ly.iter().map(|l| verse(&p, l.1.trim(), wrap)).collect();
            self.cut = (song, wrap, cut)
        }
        let lines: Vec<_> = ly
            .iter()
            .zip(&self.cut.2)
            .map(|((_, s), w)| {
                let s = s.trim();
                (!s.is_empty()).then(|| p.layout(s.to_owned(), display(BIG), t.text, *w))
            })
            .collect();
        // Le haut de chaque ligne, sur toute la chanson. En retrait, une ligne prend moins de place qu'en grand.
        let high = |n: usize| lines[n].as_ref().map_or(20.0, |g| g.size().y);
        let mut tops = Vec::with_capacity(lines.len());
        let mut y = 0.0;
        for n in 0..lines.len() {
            tops.push(y);
            y += high(n) * if n == i { LIFT } else { SMALL } + GAP;
        }
        let fresh = self.song != song || self.lit.len() != ly.len();
        if fresh {
            self.song = song;
            self.look = None;
            self.lit = (0..ly.len())
                .map(|n| Spring::new((Some(n) == sung) as u8 as f32))
                .collect();
        }
        // La ligne chantée se tient un peu au-dessus du milieu : on lit surtout ce qui vient.
        let rest = r.height() * 0.40 - tops[i] - high(i) * LIFT / 2.0;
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
        let goal = self.look.map_or(rest, |l| l.0);
        let jump = fresh || browse || (self.shift - goal).abs() > r.height();
        let shift = if jump {
            // Relecture, autre chanson, ou saut dans le morceau : on se pose, sans faire défiler tout le texte.
            let id = ui.scope_id().with("paroles-defile");
            ui.ctx()
                .data_mut(|d| d.insert_temp(id, (Spring::new(goal), 0u64)));
            goal
        } else {
            glide_px(ui.ctx(), ui.scope_id().with("paroles-defile"), goal, SCROLL)
        };
        self.shift = shift;
        let ink = if t.dark { SUNG } else { t.text };
        let (mut moving, mut hit) = ((shift - goal).abs() > 0.4, None);
        for n in 0..lines.len() {
            let l = &mut self.lit[n];
            l.to = (Some(n) == sung) as u8 as f32;
            // Un ressort compte en pixels : à l'échelle de 0 à 1, il s'arrêterait trop tôt.
            l.x *= 100.0;
            l.v *= 100.0;
            l.to *= 100.0;
            l.step(dt, 12.0, 1.0);
            moving |= !l.done();
            l.x /= 100.0;
            l.v /= 100.0;
            l.to /= 100.0;
            let k = l.x.clamp(0.0, 1.0);
            let size = SMALL + (LIFT - SMALL) * k;
            let y = tops[n] + shift;
            let q = Rect::from_min_size(
                r.min + vec2(20.0, y),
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
            if zone.is_positive() && !fixed {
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
            // Voisines lisibles, puis le reste s'efface : la profondeur vient de l'opacité, sans flou.
            let far = match sung {
                Some(s) => n.abs_diff(s),
                None => n + 1,
            };
            let back = if browse { 0.75 } else { depth(far) };
            let show = back + (1.0 - back) * k.max(over);
            if let Some(g) = &lines[n] {
                let mut s =
                    egui::epaint::TextShape::new(q.min, g.clone(), t.text.lerp_to_gamma(ink, k));
                if (size - 1.0).abs() > 0.001 {
                    let at = q.min.to_vec2();
                    s.transform(egui::emath::TSTransform::new(at * (1.0 - size), size))
                }
                s.opacity_factor *= show;
                melt(&p, r, q, s);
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
                    let near = (q.center().y - r.top()).min(r.bottom() - q.center().y) / MELT;
                    p.circle_filled(
                        pos2(q.left() + 4.0 + d as f32 * 14.0, q.center().y),
                        3.0 + full,
                        ink.gamma_multiply(show * near.clamp(0.0, 1.0) * (0.4 + 0.6 * full)),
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
/// Opacité d'une ligne selon sa distance à celle qui se chante.
fn depth(far: usize) -> f32 {
    match far {
        0 => 1.0,
        1 => 0.45,
        _ => 0.22,
    }
}
/// « Masquer » au coin des paroles, sous la souris seulement. Plus rien ne part alors à LRCLIB.
fn hush_lyrics(ui: &Ui, b: Rect, cx: &Cx) -> bool {
    let k = fade(
        ui.ctx(),
        ui.scope_id().with("masquer"),
        ui.rect_contains_pointer(b),
        0.16,
    );
    if k <= 0.0 {
        return false;
    }
    let w = width(ui.painter(), "Masquer les paroles", regular(12.0)) + 24.0;
    let r = Rect::from_min_size(pos2(b.right() - w - 8.0, b.bottom() - 40.0), vec2(w, 32.0));
    let (resp, h) = hot(ui, r, "paroles non");
    rr(ui.painter(), r, R_CTRL, cx.t.raised.gamma_multiply(k));
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        "Masquer les paroles",
        regular(12.0),
        cx.t.dim.lerp_to_gamma(cx.t.text, h).gamma_multiply(k),
    );
    if resp.clicked() {
        cx.s.set(|c| c.lyrics = false);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profondeur_des_paroles() {
        assert_eq!(depth(0), 1.0);
        assert_eq!(depth(1), 0.45);
        assert_eq!(depth(2), 0.22);
        assert_eq!(depth(5), 0.22);
    }
}
