//! Ce qui joue : pochette, commandes, et les paroles qui défilent.
use super::*;

#[derive(Default)]
pub(super) struct Music {
    verse: Verse,
    /// Les deux couleurs restent tant que la pochette ne change pas : un cache vidé ne noircit pas le fond.
    hues: Option<(String, [Color32; 2])>,
}
impl Panel for Music {
    fn shut(&mut self) {
        self.verse = Verse::default();
        self.hues = None
    }
    fn size(&self, cx: &Look) -> Vec2 {
        if cx.v.media.is_some() {
            // Le retour tient dans la marge : la hauteur garde l'air sous les commandes, sans la notice.
            vec2(720.0, 448.0)
        } else {
            vec2(460.0, 150.0)
        }
    }
    fn open(&mut self, _: &mut Cx) {
        self.verse = Verse::default();
        self.hues = None
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        // Le masque arrondi passe avant tout le reste, sur la partie vraiment visible.
        let seen = r.intersect(ui.clip_rect());
        if !seen.is_positive() {
            return;
        }
        let corners = notch_corners(cx, seen);
        let p = ui.painter().with_clip_rect(seen);
        let Some(m) = cx.v.media.clone() else {
            wash(&p, seen, corners, None, &t, t.fill);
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
        let hues = self.kept_hues(cx, &m.art);
        let hue = hues.map_or(t.fill, |h| pill::vivid(h[0], t.dark));
        // Dégradé fixe des deux couleurs de la pochette : rien ne se recalcule d'une image à l'autre.
        wash(&p, seen, corners, hues, &t, hue);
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
        // Sous le retour, aligné sur sa marge : la pochette ne remonte pas sous « ‹ Journée ».
        let top = 52.0;
        let a = Rect::from_min_size(r.min + vec2(16.0, top), vec2(230.0, 230.0));
        let a = if live {
            a.translate(vec2(0.0, r.center().y - a.center().y))
        } else {
            a
        };
        let art = Rect::from_center_size(a.center(), Vec2::splat(230.0));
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
        if live {
            let b = Rect::from_min_max(
                pos2(a.right() + 16.0, r.top() + top),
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
        for (hit, k) in [(prev, "Previous"), (next, "Next"), (play, "PlayPause")] {
            if hit {
                cx.s.act(Action::Media(k))
            }
        }

        // À droite : les paroles flottent sur le fond, la ligne chantée au centre.
        let b = Rect::from_min_max(
            pos2(a.right() + 16.0, r.top() + top),
            r.max - vec2(16.0, 16.0),
        );
        let ly = cx.v.lyrics.clone();
        if ly.is_empty() {
            let (one, two) = if !cx.v.cfg.lyrics {
                (
                    "Afficher les paroles ?",
                    "Le titre et l'artiste serviront à chercher les paroles.",
                )
            } else {
                match cx.v.lyric_state {
                    1 => ("Recherche des paroles…", ""),
                    2 => (
                        "Pas de paroles pour ce titre",
                        "Aucune source n'a ce texte pour l'instant.",
                    ),
                    3 => (
                        "Paroles indisponibles",
                        "Pas de réponse. Lucarne réessaie toute seule.",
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
        if m.playing && pace().kind != Motion::Off {
            // Le balayage suit le mot en cours : seulement tant que cette vue est ouverte.
            ui.ctx().request_repaint();
        }
        let to = self.verse.draw(ui, b, &ly, pos, &t, m.no_seek);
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
    song: usize,                        // les paroles suivies : d'autres repartent de zéro
    cut: (usize, f32, usize, Vec<f32>), // où couper chaque ligne : chanson, largeur, ligne chantée
    lit: Vec<f32>,
    look: Option<(f32, f64)>, // décalage choisi à la molette, et jusqu'à quand
    shift: f32,               // où le bloc est posé, pour repartir de là
}
/// La ligne chantée ; les autres sont la même, en plus petit : rien ne se recoupe quand l'une prend la place de l'autre.
const BIG: f32 = 28.0;
const SMALL: f32 = 20.0;
const GAP: f32 = 16.0;
/// Passage d'une ligne à l'autre : le bloc se pose, sans saut.
const SCROLL: f32 = 0.50;
/// La ligne qui devient active grandit et s'éclaircit, sans saut.
const TURN: f32 = 0.22;
/// Blanc pur de la ligne chantée, sur le sombre seulement. En clair, le texte du thème reste le plus lisible.
const SUNG: Color32 = Color32::WHITE;
/// Le ressort a besoin d'un peu d'avance pour arriver avec la voix.
const LEAD: f64 = 0.25;
/// Après un coup de molette, les paroles reprennent le fil d'elles-mêmes.
const BROWSE: f64 = 3.0;
/// En haut et en bas, les paroles fondent sur cette hauteur : une ligne entière s'efface avant le bord.
const MELT: f32 = 80.0;
/// Le texte par bandes fines, de plus en plus claires vers le bord. Au bord, l'opacité tombe à zéro.
fn melt(p: &Painter, r: Rect, q: Rect, s: egui::epaint::TextShape) {
    const BANDS: usize = 16;
    let inner = r.shrink2(vec2(0.0, MELT));
    if inner.top() <= q.top() && q.bottom() <= inner.bottom() {
        p.add(s);
        return;
    }
    let band = |ys: Rangef, k: f32| {
        if k > 0.0 && ys.intersects(q.y_range()) {
            let mut s = s.clone();
            s.opacity_factor *= k;
            p.with_clip_rect(Rect::from_x_y_ranges(r.x_range(), ys).intersect(p.clip_rect()))
                .add(s);
        }
    };
    band(inner.y_range(), 1.0);
    let h = MELT / BANDS as f32;
    for i in 0..BANDS {
        let k = i as f32 / BANDS as f32;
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
        ly: &Arc<Vec<crate::state::LyricLine>>,
        pos: f64,
        t: &Theme,
        fixed: bool,
    ) -> Option<f64> {
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.05)));
        let sung = ly.partition_point(|l| l.at <= pos + LEAD).checked_sub(1);
        let i = sung.unwrap_or(0);
        let wrap = r.width() - 40.0;
        let song = Arc::as_ptr(ly) as usize;
        let sung_at = sung.unwrap_or(usize::MAX);
        if (self.cut.0, self.cut.1, self.cut.2, self.cut.3.len()) != (song, wrap, sung_at, ly.len())
        {
            let cut = ly.iter().map(|l| verse(&p, l.text.trim(), wrap)).collect();
            self.cut = (song, wrap, sung_at, cut)
        }
        let fresh = self.song != song || self.lit.len() != ly.len();
        if fresh {
            self.song = song;
            self.look = None;
            self.lit = (0..ly.len())
                .map(|n| (Some(n) == sung) as u8 as f32)
                .collect();
        }
        for (n, lit) in self.lit.iter_mut().enumerate() {
            let want = (Some(n) == sung) as u8 as f32;
            let step = if pace().kind == Motion::Off {
                1.0
            } else {
                (dt / TURN).clamp(0.0, 1.0)
            };
            if (*lit - want).abs() <= step {
                *lit = want;
            } else if *lit < want {
                *lit += step;
            } else {
                *lit -= step;
            }
        }
        let lines: Vec<_> = ly
            .iter()
            .enumerate()
            .zip(&self.cut.3)
            .map(|((n, line), w)| {
                let s = line.text.trim();
                let k = ease(self.lit.get(n).copied().unwrap_or(0.0).clamp(0.0, 1.0));
                let size = SMALL + (BIG - SMALL) * k;
                let font = if k > 0.02 { display(size) } else { semi(SMALL) };
                (!s.is_empty()).then(|| p.layout(s.to_owned(), font, t.text, *w))
            })
            .collect();
        // Le haut de chaque ligne : la chantée est plus grande, les autres restent à leur taille.
        let high = |n: usize| lines[n].as_ref().map_or(20.0, |g| g.size().y);
        let mut tops = Vec::with_capacity(lines.len());
        let mut y = 0.0;
        for n in 0..lines.len() {
            tops.push(y);
            y += high(n) + GAP;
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
            let want = (Some(n) == sung) as u8 as f32;
            moving |= (self.lit[n] - want).abs() > 0.001;
            let k = ease(self.lit[n].clamp(0.0, 1.0));
            let y = tops[n] + shift;
            let q = Rect::from_min_size(
                r.min + vec2(20.0, y),
                vec2(lines[n].as_ref().map_or(56.0, |g| g.size().x), high(n)),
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
                    hit = Some(ly[n].at)
                }
            }
            // Seule la phrase chantée reste nette : les autres s'effacent jusqu'à 0,15.
            let far = match sung {
                Some(s) => n.abs_diff(s),
                None => n + 1,
            };
            let back = if browse { 0.75 } else { depth(far) };
            let show = back + (1.0 - back) * k.max(over);
            if let Some(g) = &lines[n] {
                // Tant que le mot n'est pas chanté, la ligne active reste en retrait : le blanc arrive avec la voix.
                let sung_ink = if k > 0.02 && !browse && pace().kind != Motion::Off {
                    ink.gamma_multiply(if t.dark { 0.55 } else { 0.62 })
                } else {
                    ink
                };
                let color = t.text.lerp_to_gamma(sung_ink, k);
                // Loin de la phrase chantée, un décalage d'un demi-pixel adoucit sans flou coûteux.
                if far >= 2 && !browse {
                    let mut soft = lyric_text(q.min + vec2(0.5, 0.35), g.clone(), color);
                    soft.opacity_factor *= show * 0.28;
                    melt(&p, r, q, soft);
                }
                let live = k > 0.02 && !browse && pace().kind != Motion::Off;
                if live && !ly[n].words.is_empty() && Some(n) == sung {
                    // Chaque mot se remplit à son heure ; celui qu'on chante monte d'un rien.
                    word_line(&p, r, q, g, &ly[n], pos, (color, ink, show * k));
                } else {
                    let mut s = lyric_text(q.min, g.clone(), color);
                    s.opacity_factor *= show;
                    melt(&p, r, q, s);
                    // Sans temps par mot, la ligne entière se remplit sur sa durée.
                    if live {
                        let until = ly.get(n + 1).map_or(ly[n].at + 4.0, |l| l.at);
                        for clip in sung_clips(g, q, &ly[n], pos, until) {
                            let clip = clip.intersect(r);
                            if clip.is_positive() {
                                let mut lit = lyric_text(q.min, g.clone(), ink);
                                lit.opacity_factor *= show * k;
                                melt(&p.with_clip_rect(clip), r, q, lit);
                            }
                        }
                    } else if k > 0.02 && !browse {
                        let mut lit = lyric_text(q.min, g.clone(), ink);
                        lit.opacity_factor *= show * k;
                        melt(&p, r, q, lit);
                    }
                }
            } else {
                // Un passage sans voix : trois points qui se remplissent jusqu'à la reprise.
                let next = ly.get(n + 1).map_or(ly[n].at, |l| l.at);
                let part = ((pos - ly[n].at) / (next - ly[n].at).max(0.1)).clamp(0.0, 1.0) as f32;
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
/// Bandes déjà chantées, une par rangée : le blanc suit le texte même s'il passe à la ligne.
fn sung_clips(
    g: &egui::Galley,
    q: Rect,
    line: &crate::state::LyricLine,
    pos: f64,
    until: f64,
) -> Vec<Rect> {
    let target = sung_chars(line, pos, until);
    let mut seen = 0.0;
    let mut clips = Vec::new();
    for row in &g.rows {
        let mut fill = 0.0;
        let mut lit = false;
        for glyph in &row.glyphs {
            if seen + 1.0 <= target {
                fill = glyph.pos.x + glyph.advance_width;
                lit = true;
                seen += 1.0;
            } else if seen < target {
                fill = glyph.pos.x + glyph.advance_width * (target - seen);
                lit = true;
                seen = target;
                break;
            } else {
                break;
            }
        }
        if lit && fill > 0.4 {
            let top = q.top() + row.pos.y;
            clips.push(Rect::from_min_max(
                pos2(q.left() + row.pos.x, top),
                pos2(q.left() + row.pos.x + fill, top + row.size.y),
            ));
        }
        if seen >= target {
            break;
        }
    }
    clips
}
/// Combien de caractères de la ligne sont déjà chantés, fraction comprise.
fn sung_chars(line: &crate::state::LyricLine, pos: f64, until: f64) -> f32 {
    let shown = line.text.trim();
    let n = shown.chars().count() as f32;
    if line.words.is_empty() {
        let span = (until - line.at).max(0.2);
        return n * ((pos - line.at) / span).clamp(0.0, 1.0) as f32;
    }
    let mut at = 0usize;
    let mut sung = 0.0;
    for w in &line.words {
        let rest = shown.get(at..).unwrap_or("");
        let gap = usize::from(rest.starts_with(' ') && !w.text.starts_with(' '));
        let body = rest.get(gap..).unwrap_or("");
        if !body.starts_with(&w.text) {
            break;
        }
        let lead = rest[..gap].chars().count() as f32;
        let wide = w.text.chars().count() as f32;
        if pos >= w.end {
            sung += lead + wide;
            at += gap + w.text.len();
        } else if pos > w.at {
            let k = ((pos - w.at) / (w.end - w.at).max(0.05)).clamp(0.0, 1.0) as f32;
            sung += lead + wide * k;
            break;
        } else {
            break;
        }
    }
    sung.min(n)
}
/// Coins du fond : les mêmes que l'encoche, y compris le bord soudé à l'écran.
fn notch_corners(cx: &Cx, r: Rect) -> CornerRadius {
    let rad = R_PANEL.min(r.width() / 2.0).min(r.height() / 2.0) as u8;
    if !cx.notched {
        return CornerRadius::same(rad);
    }
    if cx.low(Slot::Pill) {
        CornerRadius {
            nw: rad,
            ne: rad,
            sw: 0,
            se: 0,
        }
    } else {
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: rad,
            se: rad,
        }
    }
}
/// 1 dans l'encoche, 0 dans l'angle coupé par l'arrondi.
fn round_alpha(at: Pos2, r: Rect, c: CornerRadius) -> f32 {
    if !r.contains(at) {
        return 0.0;
    }
    let corner = |origin: Pos2, rad: u8, left: bool, top: bool| {
        let rad = rad as f32;
        if rad < 0.5 {
            return 1.0;
        }
        let inside_x = if left {
            at.x >= origin.x + rad
        } else {
            at.x <= origin.x - rad
        };
        let inside_y = if top {
            at.y >= origin.y + rad
        } else {
            at.y <= origin.y - rad
        };
        if inside_x || inside_y {
            return 1.0;
        }
        let center = pos2(
            if left { origin.x + rad } else { origin.x - rad },
            if top { origin.y + rad } else { origin.y - rad },
        );
        ((rad + 0.7 - at.distance(center)) / 1.4).clamp(0.0, 1.0)
    };
    corner(r.left_top(), c.nw, true, true)
        .min(corner(r.right_top(), c.ne, false, true))
        .min(corner(r.left_bottom(), c.sw, true, false))
        .min(corner(r.right_bottom(), c.se, false, false))
}
impl Music {
    fn kept_hues(&mut self, cx: &Cx, art: &str) -> Option<[Color32; 2]> {
        if art.is_empty() {
            return None;
        }
        if let Some(h) = cx.img.hues(art) {
            self.hues = Some((art.to_owned(), h));
            return Some(h);
        }
        self.hues
            .as_ref()
            .and_then(|(key, h)| (key == art).then_some(*h))
    }
}
/// Dégradé fixe des deux couleurs, coupé par l'arrondi de l'encoche.
fn wash(
    p: &Painter,
    r: Rect,
    corners: CornerRadius,
    hues: Option<[Color32; 2]>,
    t: &Theme,
    hue: Color32,
) {
    p.rect_filled(
        r,
        corners,
        hue.gamma_multiply(if t.dark { 0.10 } else { 0.06 }),
    );
    let Some([one, two]) = hues else {
        return;
    };
    let one = pill::vivid(one, t.dark);
    let two = pill::vivid(two, t.dark);
    let gain = if t.dark { 0.42 } else { 0.30 };
    let a1 = pill::soft(one, t) * gain;
    let a2 = pill::soft(two, t) * gain;
    const NX: u32 = 12;
    const NY: u32 = 8;
    let mut mesh = Mesh::default();
    for y in 0..=NY {
        for x in 0..=NX {
            let u = x as f32 / NX as f32;
            let v = y as f32 / NY as f32;
            let at = pos2(r.left() + r.width() * u, r.top() + r.height() * v);
            let k1 = ((1.0 - u) * (1.0 - 0.35 * v)).clamp(0.0, 1.0);
            let k2 = (u * (0.35 + 0.65 * v)).clamp(0.0, 1.0);
            let col = one.lerp_to_gamma(two, (u * 0.55 + v * 0.45).clamp(0.0, 1.0));
            let a = (a1 * k1 + a2 * k2).min(0.48);
            mesh.colored_vertex(at, col.gamma_multiply(a * round_alpha(at, r, corners)));
        }
    }
    let stride = NX + 1;
    for y in 0..NY {
        for x in 0..NX {
            let i = y * stride + x;
            mesh.add_triangle(i, i + 1, i + stride);
            mesh.add_triangle(i + 1, i + stride + 1, i + stride);
        }
    }
    p.add(mesh);
}
/// Le galley garde la couleur de mise en page : sans ce forçage, le blanc du mot chanté n'apparaît pas.
fn lyric_text(
    pos: Pos2,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
) -> egui::epaint::TextShape {
    egui::epaint::TextShape::new(pos, galley, color).with_override_text_color(color)
}
/// La ligne chantée, mot par mot. Le mot en cours monte de 2 px.
fn word_line(
    p: &Painter,
    r: Rect,
    q: Rect,
    g: &std::sync::Arc<egui::Galley>,
    line: &crate::state::LyricLine,
    pos: f64,
    tone: (Color32, Color32, f32),
) {
    let (waiting, ink, opacity) = tone;
    let shown = line.text.trim();
    let mut cursor = 0usize;
    for w in &line.words {
        let rest = shown.get(cursor..).unwrap_or("");
        let gap = usize::from(rest.starts_with(' ') && !w.text.starts_with(' '));
        let body = rest.get(gap..).unwrap_or("");
        if !body.starts_with(&w.text) {
            break;
        }
        let start = shown[..cursor + gap].chars().count();
        let len = w.text.chars().count();
        let frac = if pos >= w.end {
            1.0
        } else if pos > w.at {
            ((pos - w.at) / (w.end - w.at).max(0.05)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let lift = if pos >= w.at && pos < w.end { 2.0 } else { 0.0 };
        let origin = q.min - vec2(0.0, lift);
        let laid = q.translate(vec2(0.0, -lift));
        for rect in glyph_rects(g, q, start, len) {
            let rect = rect.translate(vec2(0.0, -lift)).intersect(r);
            if !rect.is_positive() {
                continue;
            }
            let mut shape = lyric_text(origin, g.clone(), waiting);
            shape.opacity_factor *= opacity;
            melt(&p.with_clip_rect(rect), r, laid, shape);
        }
        if frac > 0.0 {
            for clip in word_clips(g, q, start, len, frac) {
                let clip = clip.translate(vec2(0.0, -lift)).intersect(r);
                if clip.is_positive() {
                    let mut lit = lyric_text(origin, g.clone(), ink);
                    lit.opacity_factor *= opacity;
                    melt(&p.with_clip_rect(clip), r, laid, lit);
                }
            }
        }
        cursor += gap + w.text.len();
    }
}
/// Rectangles des glyphes d'un mot, une entrée par rangée.
fn glyph_rects(g: &egui::Galley, q: Rect, start: usize, len: usize) -> Vec<Rect> {
    word_clips(g, q, start, len, 1.0)
}
/// Partie déjà chantée d'un mot, rangée par rangée.
fn word_clips(g: &egui::Galley, q: Rect, start: usize, len: usize, frac: f32) -> Vec<Rect> {
    let end = start + len;
    let sung = start as f32 + len as f32 * frac.clamp(0.0, 1.0);
    let mut seen = 0usize;
    let mut clips = Vec::new();
    for row in &g.rows {
        let mut left = None;
        let mut fill = 0.0;
        for glyph in &row.glyphs {
            let i = seen;
            seen += 1;
            if i < start || i >= end {
                continue;
            }
            if (i as f32) + 1.0 <= sung {
                left.get_or_insert(glyph.pos.x);
                fill = glyph.pos.x + glyph.advance_width;
            } else if (i as f32) < sung {
                left.get_or_insert(glyph.pos.x);
                fill = glyph.pos.x + glyph.advance_width * (sung - i as f32);
            }
        }
        if let Some(x) = left {
            let top = q.top() + row.pos.y;
            clips.push(Rect::from_min_max(
                pos2(q.left() + row.pos.x + x, top),
                pos2(q.left() + row.pos.x + fill, top + row.size.y),
            ));
        }
        if seen >= end {
            break;
        }
    }
    clips
}
/// Opacité d'une ligne selon sa distance à celle qui se chante.
fn depth(far: usize) -> f32 {
    match far {
        0 => 1.0,
        1 => 0.26,
        2 => 0.18,
        _ => 0.15,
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
        assert_eq!(depth(1), 0.26);
        assert_eq!(depth(2), 0.18);
        assert_eq!(depth(5), 0.15);
    }

    #[test]
    fn le_coin_haut_gauche_reste_dans_l_arrondi() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 120.0));
        let corners = CornerRadius::same(16);
        assert_eq!(round_alpha(r.left_top(), r, corners), 0.0);
        assert_eq!(round_alpha(pos2(24.0, 24.0), r, corners), 1.0);
        assert_eq!(round_alpha(pos2(8.0, 40.0), r, corners), 1.0);
    }
}
