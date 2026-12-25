//! Le guide des raccourcis, le son par application et la musique avec ses paroles.
use super::*;

/// Une fonction = une lettre, dans le guide comme avec Meta+Ctrl.
pub(crate) const KEYS: [(char, &str, &str, &str); 25] = [
    ('R', "Rechercher", "Applis, fichiers…", ic::MAGNIFYING_GLASS),
    ('W', "Fenêtres", "Changer d'appli", ic::STACK),
    ('S', "Son", "Volume par appli", ic::SPEAKER_HIGH),
    ('M', "Musique", "Lecture et paroles", ic::MUSIC_NOTES),
    ('F', "Fichiers", "Explorateur", ic::FOLDER),
    ('T', "Tâches", "Ce qui ralentit le PC", ic::GAUGE),
    ('N', "Notes", "Bloc-notes", ic::NOTE_PENCIL),
    ('C', "Calculatrice", "Et conversions", ic::CALCULATOR),
    ('V', "Copies", "Ce que tu as copié", ic::CLIPBOARD_TEXT),
    ('E', "Événements", "Calendrier", ic::CALENDAR_BLANK),
    ('P', "Panneau", "Wi-Fi, éteindre…", ic::SLIDERS_HORIZONTAL),
    ('I', "Image d'écran", "Capturer une zone", ic::CAMERA),
    ('D', "Bureau", "Cacher les fenêtres", ic::DESKTOP),
    ('X', "Couper le son", "De l'appli active", ic::SPEAKER_X),
    ('O', "Options", "Taille, couleurs…", ic::GEAR_SIX),
    ('L', "Verrouiller", "Bloquer l'écran", ic::LOCK),
    ('Y', "Rester éveillé", "Ni veille ni verrou", ic::COFFEE),
    ('Z', "Silence", "Notifs en attente", ic::BELL_SLASH),
    ('B', "Tout cacher", "Plein écran total", ic::EYE_SLASH),
    ('J', "Disposition", "Haut, bas ou séparé", ic::LAYOUT),
    ('U', "Vue globale", "Toutes les fenêtres", ic::SQUARES_FOUR),
    ('K', "Focus 25 min", "Lancer le minuteur", ic::TARGET),
    ('Q', "Place nette", "Un bureau vide", ic::SPARKLE),
    ('G', "Pipette", "Copier une couleur", ic::EYEDROPPER),
    ('H', "Garder devant", "La fenêtre active", ic::ARROW_LINE_UP),
];
/// Ce qui se fait sans ouvrir le guide.
const TIPS: [(&str, &str); 6] = [
    ("Alt+Espace", "rechercher"), ("Meta+1 à 9", "ouvrir l'icône n° 1 à 9"), ("Pousser contre le bord", "rappeler la barre"),
    ("Clic droit sur une icône", "ses options"), ("Meta+Ctrl+← →", "changer de bureau"), ("Souris au centre", "journée, musique, système"),
];

/// Touche dessinée. Renvoie sa largeur.
fn keycap(p: &Painter, at: Pos2, s: &str, size: f32, t: &Theme, hot: f32) -> f32 {
    let w = (width(p, s, semi(size)) + size * 0.95).max(size * 1.75);
    let r = Rect::from_min_size(pos2(at.x, at.y - size * 0.9), vec2(w, size * 1.8));
    rr(p, r.translate(vec2(0.0, 2.0)), 10.0, t.line);
    rr(p, r, 10.0, t.raised.lerp_to_gamma(t.accent, hot));
    text(p, r.center(), Align2::CENTER_CENTER, s, semi(size), t.text.lerp_to_gamma(t.on_accent, hot));
    w
}
fn pressed(ui: &Ui, k: Key) -> bool { ui.is_enabled() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, k)) }

impl Shell {
    pub(super) fn guide_do(&mut self, c: char) {
        let tool = |s: &mut Shell, n: &str| { s.set_open(Open::None); s.s.act(Action::Tool(vec![n.into()])) };
        let quick = |s: &mut Shell, a: Action| { s.set_open(Open::None); s.s.act(a) };
        match c {
            'R' => self.toggle(Open::Search),
            'W' => { self.toggle(Open::Switch); self.search.sel = 1 }
            'S' => self.toggle(Open::Sound),
            'M' => self.toggle(Open::Music),
            'V' => self.toggle(Open::Clip),
            'E' => self.toggle(Open::Calendar),
            'P' => self.toggle(Open::Quick),
            'O' => self.toggle(Open::Prefs),
            'F' => tool(self, "files"), 'T' => tool(self, "tasks"), 'N' => tool(self, "notes"), 'C' => tool(self, "calc"),
            'I' => quick(self, Action::Screenshot), 'L' => quick(self, Action::Lock),
            'D' => quick(self, if cfg!(target_os = "linux") { Action::Kwin("Show Desktop") } else { Action::Tool(vec!["desk".into()]) }),
            'Y' => { let on = !self.v.awake; self.set_open(Open::None); self.s.act(Action::Awake(on)); self.s.toast(if on { "Le PC reste éveillé" } else { "Veille normale" }) }
            'Z' => { let on = !self.v.quiet; self.set_open(Open::None); self.s.act(Action::Quiet(on)); self.s.toast(if on { "Silence activé" } else { "Notifications rétablies" }) }
            'B' => {
                self.set_open(Open::None);
                let on = { let mut d = self.s.get(); d.zen ^= true; d.zen };
                if !on { self.s.toast("Barres de retour") }
            }
            'J' => self.toggle(Open::Layout),
            'K' => { self.set_open(Open::None); self.apply(crate::query::Intent::Timer { secs: 1500, focus: true }) }
            'G' | 'H' | 'U' if cfg!(windows) => self.s.toast("Pas encore disponible sous Windows"),
            'Q' => {
                self.set_open(Open::None);
                if cfg!(target_os = "linux") && !self.v.cfg.desks_auto {
                    let c = { let mut d = self.s.get(); d.cfg.desks_auto = true; d.cfg.clone() };
                    save_config(&c);
                    self.s.toast("Bureau vide prêt. Meta+Ctrl+← pour revenir")
                }
                self.s.act(Action::Fresh)
            }
            'G' => quick(self, Action::Pick),
            'U' => quick(self, Action::Kwin("Overview")),
            'H' => quick(self, Action::Kwin("Window Above Other Windows")),
            'X' => { self.set_open(Open::None); self.mute_front() }
            _ => {}
        }
    }
    /// Coupe ou remet le son de la fenêtre active.
    fn mute_front(&mut self) {
        let Some(it) = self.dock(false).into_iter().find(|i| i.wins.iter().any(|w| w.active)) else { self.s.toast("Aucune fenêtre devant toi"); return };
        let (ids, off) = { let v = self.sound(&it); (v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), v.iter().all(|s| s.muted)) };
        if ids.is_empty() { self.s.toast(format!("{} ne joue pas de son", it.name)); return }
        self.set_streams(ids, None, Some(!off));
        self.s.toast(format!("{} : son {}", it.name, if off { "remis" } else { "coupé" }));
    }

    // ---------- guide ----------
    pub(super) fn guide_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        text(&p, r.min + vec2(20.0, 32.0), Align2::LEFT_CENTER, "Que veux-tu faire ?", display(20.0), t.text);
        text(&p, r.min + vec2(20.0, 58.0), Align2::LEFT_CENTER, "Appuie sur une lettre, ou clique.", regular(13.0), t.dim);
        let gk = self.s.get().guide_key.clone();
        if !gk.is_empty() {
            let w = width(&p, &gk, semi(13.0)) + 12.4;
            text(&p, pos2(r.right() - 34.0 - w, r.top() + 34.0), Align2::RIGHT_CENTER, "Revenir ici", regular(13.0), t.dim);
            keycap(&p, pos2(r.right() - 26.0 - w, r.top() + 34.0), &gk, 13.0, &t, 0.0);
        }
        let (l, top) = (r.left() + 14.0, r.top() + 80.0);
        let (cw, ch) = ((r.width() - 28.0 - 40.0) / 5.0, 72.0);
        let mut go = None;
        let base = ui.opacity();
        for (i, (c, name, sub, g)) in KEYS.into_iter().enumerate() {
            let (mut q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l + (i % 5) as f32 * (cw + 10.0), top + (i / 5) as f32 * (ch + 10.0)), vec2(cw, ch)), i % 5 + i / 5 * 2);
            let (resp, h) = tap(ui, &mut q, ("guide", c));
            rr(&p, q, 14.0, t.surface.lerp_to_gamma(t.raised, h * 0.7));
            keycap(&p, pos2(q.left() + 12.0, q.center().y - 1.0), &c.to_string(), 17.0, &t, h);
            text(&p, pos2(q.right() - 20.0, q.top() + 20.0), Align2::CENTER_CENTER, g, icon(18.0), t.accent);
            text_clip(&p, pos2(q.left() + 54.0, q.center().y - 10.0), Align2::LEFT_CENTER, name, semi(15.0), t.text, cw - 90.0);
            text_clip(&p, pos2(q.left() + 54.0, q.center().y + 11.0), Align2::LEFT_CENTER, sub, regular(12.0), t.dim, cw - 62.0);
            let k = Key::from_name(&c.to_string());
            if resp.clicked() || k.is_some_and(|k| pressed(ui, k)) { go = Some(c) }
        }
        ui.set_opacity(base);
        // Deuxième partie : les gestes directs.
        let y = top + 5.0 * (ch + 10.0) + 14.0;
        text(&p, pos2(l + 6.0, y), Align2::LEFT_CENTER, if cfg!(target_os = "linux") { "Sans passer par ici   (chaque lettre marche aussi avec Meta+Ctrl)" } else { "Sans passer par ici" }, semi(13.0), t.dim);
        let w3 = (r.width() - 28.0) / 3.0;
        for (i, (k, what)) in TIPS.into_iter().enumerate() {
            let at = pos2(l + 6.0 + (i % 3) as f32 * w3, y + 32.0 + (i / 3) as f32 * 36.0);
            let w = keycap(&p, at, k, 12.0, &t, 0.0);
            text_clip(&p, pos2(at.x + w + 9.0, at.y), Align2::LEFT_CENTER, what, regular(13.0), t.text, w3 - w - 20.0);
        }
        if let Some(c) = go { self.guide_do(c) }
    }

    // ---------- disposition ----------
    pub(super) fn layout_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        text(&p, r.min + vec2(20.0, 32.0), Align2::LEFT_CENTER, "Choisis ta disposition", display(20.0), t.text);
        text(&p, r.min + vec2(20.0, 57.0), Align2::LEFT_CENTER, "Clique pour l'essayer tout de suite. Tu pourras changer dans les réglages.", regular(13.0), t.dim);
        let mut c = self.s.get().cfg.clone();
        let old = c.layout();
        let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(r.min + vec2(14.0, 78.0), vec2(r.width() - 28.0, 160.0))));
        crate::tools::layout_tiles(&mut u, &t, &mut c);
        let d = pressed(ui, Key::ArrowRight) as i32 - pressed(ui, Key::ArrowLeft) as i32;
        if d != 0 { let l = crate::tools::LAYOUTS; let i = l.iter().position(|x| x.0 == c.layout()).unwrap_or(0) as i32; c.set_layout(l[(i + d).rem_euclid(4) as usize].0) }
        if c.layout() != old { self.s.get().cfg = c.clone(); save_config(&c); ui.ctx().request_repaint() }
        let note = if c.low_main() { "La barre de ton système est rangée. Elle revient si tu repasses en haut, ou quand Lucarne se ferme." } else { "La barre de ton système reste à sa place, en bas." };
        text_clip(&p, pos2(r.left() + 20.0, r.bottom() - 66.0), Align2::LEFT_CENTER, note, regular(12.0), t.dim, r.width() - 40.0);
        if self.chip(ui, Rect::from_min_size(pos2(r.right() - 134.0, r.bottom() - 48.0), vec2(120.0, 34.0)), "C'est bon", "ok disposition") || pressed(ui, Key::Enter) { self.set_open(Open::None) }
    }

    // ---------- son ----------
    pub(super) fn sound_size(&self) -> Vec2 {
        let n = self.mixer().len();
        vec2(460.0, 56.0 + 76.0 + if self.v.outputs.len() > 1 { 42.0 + if self.outs { self.v.outputs.len().min(7) as f32 * 34.0 } else { 0.0 } } else { 0.0 } + 26.0 + if n == 0 { 60.0 } else { n as f32 * 76.0 } + 36.0)
    }
    /// Une ligne claire : nom, curseur, bouton écrit en toutes lettres. Renvoie (volume, bascule muet).
    #[allow(clippy::too_many_arguments)]
    fn sound_row(&mut self, ui: &mut Ui, r: Rect, name: &str, icon_key: Option<&str>, vol: f32, muted: bool, on: bool) -> (Option<f32>, bool) {
        let t = self.t;
        let base = ui.opacity();
        let (r, p) = self.rise(ui, base, r, ((r.top() - 60.0) / 76.0).max(0.0) as usize);
        rr(&p, r, 14.0, t.surface);
        if on { p.rect_stroke(r, CornerRadius::same(14), Stroke::new(2.0, t.accent), StrokeKind::Inside); }
        let i = Rect::from_center_size(pos2(r.left() + 28.0, r.center().y), Vec2::splat(30.0));
        match icon_key { Some(k) => app_icon(&p, i, &mut self.img, k, name, &t), None => { text(&p, i.center(), Align2::CENTER_CENTER, vol_icon(vol, muted), icon_fill(22.0), t.accent); } }
        let x = r.left() + 54.0;
        let bw = 92.0;
        text_clip(&p, pos2(x, r.top() + 17.0), Align2::LEFT_CENTER, name, semi(13.0), t.text, r.right() - x - bw - 20.0);
        let q = Rect::from_min_max(pos2(x, r.top() + 30.0), pos2(r.right() - bw - 20.0, r.bottom() - 8.0));
        rr(&p, q, 14.0, t.raised);
        let v = slider(ui, q, vol.min(1.0), vol_icon(vol, muted), &t, &format!("son {name}"));
        let mut b = Rect::from_min_size(pos2(r.right() - bw - 10.0, q.top()), vec2(bw, q.height()));
        let (resp, h) = tap(ui, &mut b, ("couper", name));
        rr(&p, b, 14.0, if muted { t.accent } else { t.raised.lerp_to_gamma(t.line, h) });
        text(&p, b.center(), Align2::CENTER_CENTER, if muted { "Remettre" } else { "Couper" }, semi(13.0), if muted { t.on_accent } else { t.text });
        ui.set_opacity(base);
        (v, resp.clicked())
    }
    pub(super) fn sound_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 14.0, r.width() - 28.0);
        text(&p, r.min + vec2(20.0, 30.0), Align2::LEFT_CENTER, "Son", display(20.0), t.text);
        let apps = self.mixer();
        // Clavier : haut et bas choisissent, gauche et droite règlent, M coupe.
        let n = apps.len() as i32 + 1;
        self.sound_sel = (self.sound_sel + pressed(ui, Key::ArrowDown) as i32 - pressed(ui, Key::ArrowUp) as i32).rem_euclid(n);
        let step = 0.05 * (pressed(ui, Key::ArrowRight) as i32 - pressed(ui, Key::ArrowLeft) as i32) as f32;
        let mute = pressed(ui, Key::M) | pressed(ui, Key::Space);
        let mut y = r.top() + 56.0;
        let (vol, muted) = (self.v.st.vol, self.v.st.muted);
        let me = self.sound_sel == 0;
        let (v, m) = self.sound_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 66.0)), "Volume général", None, vol, muted, me);
        let v = v.or((me && step != 0.0).then(|| (vol + step).clamp(0.0, 1.0)));
        if let Some(v) = v { self.s.get().status.vol = v; self.s.act(Action::Volume(v)) }
        if m || (me && mute) { self.s.get().status.muted ^= true; self.s.act(Action::Mute) }
        y += 76.0;
        y = self.output_ui(ui, l, w, y);
        text(&p, pos2(l + 6.0, y + 8.0), Align2::LEFT_CENTER, "Applications", semi(13.0), t.dim);
        y += 26.0;
        if apps.is_empty() { text(&p, pos2(r.center().x, y + 24.0), Align2::CENTER_CENTER, "Aucune application ne joue de son", regular(13.0), t.dim); y += 60.0; }
        for (i, (name, ids, vol, muted)) in apps.into_iter().enumerate() {
            let key = format!("icon:{}", self.v.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&name) || a.id.eq_ignore_ascii_case(&name)).or_else(|| find_app(&self.v.apps, &name)).map_or(&name, |a| &a.icon));
            let me = self.sound_sel == i as i32 + 1;
            let (v, m) = self.sound_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 66.0)), &name, Some(&key), vol, muted, me);
            if let Some(v) = v.or((me && step != 0.0).then(|| (vol + step).clamp(0.0, 1.0))) { self.set_streams(ids.clone(), Some(v), None) }
            if m || (me && mute) { self.set_streams(ids, None, Some(!muted)) }
            y += 76.0;
        }
        text(&p, pos2(r.center().x, r.bottom() - 20.0), Align2::CENTER_CENTER, "↑ ↓  choisir      ← →  régler      M  couper", regular(12.0), t.dim);
    }

    // ---------- musique ----------
    pub(super) fn music_size(&self) -> Vec2 { if self.v.media.is_some() { vec2(720.0, 430.0) } else { vec2(460.0, 150.0) } }
    pub(super) fn music_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        let Some(m) = self.v.media.clone() else {
            text(&p, r.center() - vec2(0.0, 22.0), Align2::CENTER_CENTER, ic::MUSIC_NOTES, icon_fill(28.0), t.accent);
            text(&p, r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Aucune musique en cours", semi(15.0), t.text);
            text(&p, r.center() + vec2(0.0, 36.0), Align2::CENTER_CENTER, "Lance un titre dans ton lecteur ou ton navigateur.", regular(13.0), t.dim);
            return;
        };
        let hue = self.img.tint(&m.art).map_or(t.accent, |c| pill::vivid(c, t.dark));
        let (mut prev, mut next, mut play) = (pressed(ui, Key::ArrowLeft), pressed(ui, Key::ArrowRight), pressed(ui, Key::Space));
        let dv = 0.05 * (pressed(ui, Key::ArrowUp) as i32 - pressed(ui, Key::ArrowDown) as i32) as f32;
        if dv != 0.0 { let v = (self.v.st.vol + dv).clamp(0.0, 1.0); self.s.get().status.vol = v; self.s.act(Action::Volume(v)) }
        // À gauche : pochette, titre, commandes.
        let a = Rect::from_min_size(r.min + vec2(14.0, 14.0), vec2(230.0, 230.0));
        let art = Rect::from_center_size(a.center(), Vec2::splat(230.0));
        if let Some(x) = self.img.get(&m.art, 256) { cover(&p, art, 14.0, &x, 1.0) } else { rr(&p, art, 14.0, t.surface); text(&p, art.center(), Align2::CENTER_CENTER, ic::MUSIC_NOTES, icon_fill(56.0), hue); }
        if m.playing {
            let b = Rect::from_min_size(art.left_bottom() + vec2(10.0, -36.0), vec2(38.0, 26.0));
            rr(&p, b, 10.0, Color32::from_black_alpha(170));
            pill::music_bars(&p, b.center(), 5, 16.0, self.now, if t.dark { hue } else { hue.lerp_to_gamma(Color32::WHITE, 0.6) });
            ui.ctx().request_repaint_after_secs(0.033);
        }
        let cx = a.center().x;
        text_clip(&p, pos2(cx, a.bottom() + 26.0), Align2::CENTER_CENTER, &m.title, semi(15.0), t.text, 236.0);
        text_clip(&p, pos2(cx, a.bottom() + 48.0), Align2::CENTER_CENTER, &m.artist, regular(13.0), t.dim, 236.0);
        let pos = self.v.media_pos.0 + self.v.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
        if m.len > 0.0 {
            let bar = Rect::from_min_size(pos2(a.left(), a.bottom() + 68.0), vec2(a.width(), 6.0));
            if let Some(x) = seek(ui, bar, pos, m.len, hue, &t, "position grande") { self.s.act(Action::Seek(x)) }
            text(&p, bar.left_bottom() + vec2(0.0, 12.0), Align2::LEFT_CENTER, hms(pos.min(m.len) as i64), regular(12.0), t.dim);
            text(&p, bar.right_bottom() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, hms(m.len as i64), regular(12.0), t.dim);
        }
        let y = a.bottom() + 116.0;
        prev |= icon_btn(ui, pos2(cx - 62.0, y), 24.0, ic::SKIP_BACK, &t, "prec grand").clicked();
        next |= icon_btn(ui, pos2(cx + 62.0, y), 24.0, ic::SKIP_FORWARD, &t, "suiv grand").clicked();
        let (resp, h) = hot(ui, Rect::from_center_size(pos2(cx, y), Vec2::splat(54.0)), "lecture grand");
        p.circle_filled(pos2(cx, y), 25.0 + h * 2.0, hue);
        text(&p, pos2(cx, y), Align2::CENTER_CENTER, if m.playing { ic::PAUSE } else { ic::PLAY }, icon_fill(22.0), t.on_accent);
        play |= resp.clicked();
        text(&p, pos2(cx, r.bottom() - 18.0), Align2::CENTER_CENTER, "Espace pause   ← → titre   ↑ ↓ son", regular(12.0), t.dim);
        for (on, k) in [(prev, "Previous"), (next, "Next"), (play, "PlayPause")] { if on { self.s.act(Action::Media(k)) } }

        // À droite : les paroles défilent, la ligne chantée au centre.
        let b = Rect::from_min_max(pos2(a.right() + 14.0, r.top() + 14.0), r.max - vec2(14.0, 14.0));
        rr(&p, b, 14.0, t.surface.lerp_to_gamma(hue, 0.10));
        let ly = self.v.lyrics.clone();
        if ly.is_empty() {
            let (one, two) = if !self.v.cfg.lyrics { ("Afficher les paroles ?", "Le titre et l'artiste seront envoyés à LRCLIB.") } else {
                match self.v.lyric_state { 1 => ("Recherche des paroles…", ""), 2 => ("Pas de paroles pour ce titre", "Elles viennent de LRCLIB, une base libre et incomplète."), 3 => ("Paroles indisponibles", "Pas de réponse de LRCLIB. Nouvel essai au prochain titre."), _ => ("Paroles", "") }
            };
            text(&p, b.center() - vec2(0.0, 26.0), Align2::CENTER_CENTER, one, semi(15.0), t.text);
            text(&p, b.center(), Align2::CENTER_CENTER, two, regular(12.0), t.dim);
            if !self.v.cfg.lyrics && self.chip(ui, Rect::from_center_size(b.center() + vec2(0.0, 38.0), vec2(150.0, 34.0)), "Oui, afficher", "paroles oui") {
                let c = { let mut d = self.s.get(); d.cfg.lyrics = true; d.cfg.clone() };
                save_config(&c);
            }
            return;
        }
        let i = ly.partition_point(|l| l.0 <= pos) as f32 - 1.0;
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        let s = self.lyric_at.get_or_insert(Spring::new(i * 40.0));
        if (s.x - i * 40.0).abs() > 400.0 { *s = Spring::new(i * 40.0) }
        s.to = i * 40.0;
        s.step(dt, 11.0, 1.0);
        if !s.done() { ui.ctx().request_repaint() }
        let off = s.x / 40.0;
        let q = p.with_clip_rect(b.shrink(6.0).intersect(p.clip_rect()));
        for (n, (at, line)) in ly.iter().enumerate() {
            let d = n as f32 - off;
            if d.abs() > 5.0 { continue }
            // Un clic sur une ligne y emmène la musique.
            let zone = Rect::from_center_size(pos2(b.center().x, b.center().y + d * 40.0), vec2(b.width() - 24.0, 38.0)).intersect(b.shrink(6.0));
            let (resp, h) = if zone.is_positive() { let x = hot(ui, zone, ("ligne", n)); (Some(x.0), x.1) } else { (None, 0.0) };
            rr(&q, zone, 10.0, t.raised.gamma_multiply(h * 0.7));
            if resp.is_some_and(|r| r.clicked()) { self.s.act(Action::Seek(*at)) }
            let near = (1.0 - d.abs()).clamp(0.0, 1.0).max(h * 0.6);
            let c = t.dim.gamma_multiply((1.0 - d.abs() * 0.17).clamp(0.12, 1.0)).lerp_to_gamma(t.text, near);
            let s = if line.is_empty() { "♪" } else { line };
            // Une ligne trop longue rétrécit avant d'être coupée.
            let size = (16.0 + 3.0 * near).min((16.0 + 3.0 * near) * (b.width() - 36.0) / width(&q, s, semi(16.0 + 3.0 * near)).max(1.0)).max(12.5);
            text_clip(&q, pos2(b.center().x, b.center().y + d * 40.0), Align2::CENTER_CENTER, s, semi(size), c, b.width() - 28.0);
        }
    }
}
