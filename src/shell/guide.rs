//! Le guide des raccourcis, le son par application et la musique avec ses paroles.
use super::*;

/// Une fonction = une lettre, dans le guide comme avec Meta+Ctrl.
pub(crate) const KEYS: [(char, &str, &str, &str); 25] = [
    ('R', "Rechercher", "Applis, fichiers…", ic::MAGNIFYING_GLASS),
    ('E', "Événements", "Calendrier", ic::CALENDAR_BLANK),
    ('D', "Bureau", "Cacher les fenêtres", ic::DESKTOP),
    ('V', "Copies", "Ce que tu as copié", ic::CLIPBOARD_TEXT),
    ('O', "Options", "Taille, couleurs…", ic::GEAR_SIX),
    ('W', "Fenêtres", "Changer d'appli", ic::STACK),
    ('M', "Musique", "Lecture et paroles", ic::MUSIC_NOTES),
    ('U', "Vue globale", "Toutes les fenêtres", ic::SQUARES_FOUR),
    ('I', "Image d'écran", "Capturer une zone", ic::CAMERA),
    ('J', "Disposition", "Haut, bas ou séparé", ic::LAYOUT),
    ('F', "Fichiers", "Explorateur", ic::FOLDER),
    ('S', "Son", "Volume par appli", ic::SPEAKER_HIGH),
    ('Q', "Place nette", "Un bureau vide", ic::SPARKLE),
    ('G', "Pipette", "Copier une couleur", ic::EYEDROPPER),
    ('B', "Tout cacher", "Plein écran total", ic::EYE_SLASH),
    ('N', "Notes", "Bloc-notes", ic::NOTE_PENCIL),
    ('P', "Panneau", "Wi-Fi, éteindre…", ic::SLIDERS_HORIZONTAL),
    ('H', "Garder devant", "La fenêtre active", ic::ARROW_LINE_UP),
    ('K', "Focus 25 min", "Lancer le minuteur", ic::TARGET),
    ('Y', "Rester éveillé", "Ni veille ni verrou", ic::COFFEE),
    ('C', "Calculatrice", "Et conversions", ic::CALCULATOR),
    ('T', "Tâches", "Ce qui ralentit le PC", ic::GAUGE),
    ('X', "Couper le son", "De l'appli active", ic::SPEAKER_X),
    ('L', "Verrouiller", "Bloquer l'écran", ic::LOCK),
    ('Z', "Silence", "Notifs en attente", ic::BELL_SLASH),
];
/// Une famille par colonne de `KEYS`.
const FAMILIES: [&str; 5] = ["Ouvrir", "Suivre", "Fenêtres", "Sous la main", "Barre et PC"];
/// Ce que fait vraiment chaque fonction, à lire avant de l'essayer.
fn about(c: char) -> &'static str {
    let kde = cfg!(target_os = "linux");
    match c {
        'R' => "Une application, un fichier, un calcul, un réglage : tape les premières lettres, Entrée ouvre. Alt+Espace y va directement.",
        'W' => "Toutes tes fenêtres ouvertes, la dernière utilisée en tête. Tape un nom pour filtrer, Entrée pour y aller.",
        'S' => "Un curseur par application qui joue du son : baisse la musique sans toucher à l'appel. Flèches pour régler, M pour couper.",
        'M' => "Ce qui joue en ce moment, avec sa pochette et ses paroles si tu les as activées. Clique une ligne pour y sauter.",
        'F' => "L'explorateur de fichiers, dans sa fenêtre : onglets, deux volets, aperçu avec Espace, copier-coller avec les autres applications. F1 y montre tout.",
        'T' => "Le moniteur, dans sa fenêtre : une phrase dit ce qui ralentit le PC et à cause de quelle application.",
        'N' => "Un bloc-notes, dans sa fenêtre. Rien à enregistrer : tes brouillons sont là au prochain lancement.",
        'C' => "Une calculatrice, dans sa fenêtre, qui convertit aussi : tape « 10 km en miles ».",
        'V' => "Tes dernières copies, textes et images. Choisis-en une pour la recopier, puis colle-la où tu veux.",
        'E' => "Le mois et tes rendez-vous. Google Agenda et les autres se branchent dans les réglages, page Données.",
        'P' => "Wi-Fi, Bluetooth, volume, luminosité et extinction, réunis au même endroit.",
        'I' => "Entoure une zone de l'écran avec la souris : l'image est copiée, prête à coller.",
        'D' => "Écarte toutes les fenêtres pour voir le bureau. Refais-le pour les retrouver à leur place.",
        'X' => "Coupe ou remet le son de la fenêtre active, sans chercher laquelle fait du bruit.",
        'O' => "Tout ce qui se règle : barres toutes prêtes, thèmes, taille, présence à l'écran.",
        'L' => "Verrouille la session. Ton mot de passe la rouvre, rien n'est fermé.",
        'Y' => "Empêche la veille et le verrouillage pendant un film ou un long calcul. Un deuxième appui rétablit la veille.",
        'Z' => "Les notifications attendent sans s'afficher. Un deuxième appui les rétablit.",
        'B' => "Retire toutes les barres, pour un vrai plein écran. Refais Meta+Ctrl+B pour les retrouver.",
        'J' => "Change l'emplacement des barres, en images. Le choix s'applique tout de suite.",
        'U' => "Toutes les fenêtres d'un coup d'œil, avec la vue d'ensemble de KDE. Échap pour en sortir.",
        'K' => "Vingt-cinq minutes de concentration, décomptées dans l'encoche. Ici, un deuxième appui l'arrête.",
        'Q' if kde => "Un bureau vide, sans rien fermer. Meta+Ctrl+← te ramène à tes fenêtres ; clic droit sur les points de la barre pour gérer tes bureaux.",
        'Q' => "Un bureau vide, sans rien fermer. Win+Ctrl+← te ramène à tes fenêtres.",
        'G' => "Clique un point de l'écran : sa couleur est copiée, en code #RRVVBB.",
        'H' => "La fenêtre active reste au-dessus des autres, pour une vidéo ou une note. Refais-le pour la libérer.",
        _ => "",
    }
}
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
    rr(p, r, 10.0, t.raised.lerp_to_gamma(t.fill, hot));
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
            'Y' => { let on = !self.v.awake; self.leave(); self.s.act(Action::Awake(on)); self.s.toast(if on { "Le PC reste éveillé" } else { "Veille normale" }) }
            'Z' => { let on = !self.v.quiet; self.leave(); self.s.act(Action::Quiet(on)); self.s.toast(if on { "Silence activé" } else { "Notifications rétablies" }) }
            'B' => {
                self.set_open(Open::None);
                let on = { let mut d = self.s.get(); d.zen ^= true; d.zen };
                if !on { self.s.toast("Barres de retour") }
            }
            'J' => self.toggle(Open::Layout),
            // Dans le guide, un essai doit pouvoir se défaire.
            'K' if self.open == Open::Guide && self.v.timer.is_some() => { self.s.get().store.timer = None; self.s.save_store(); self.s.toast("Minuteur arrêté") }
            'K' => { self.leave(); self.apply(crate::query::Intent::Timer { secs: 1500, focus: true }) }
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
            'X' => { self.leave(); self.mute_front() }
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
    /// Ces fonctions changent un état sans rien montrer : essayées depuis le guide, elles le laissent ouvert.
    fn leave(&mut self) { if self.open != Open::Guide { self.set_open(Open::None) } }
    /// Essaie une fonction depuis le guide. Si elle a besoin de l'écran, l'encoche garde un « ‹ Guide » trois minutes.
    fn guide_try(&mut self, c: char) {
        if !self.v.cfg.tried.contains(c) {
            let cfg = { let mut d = self.s.get(); d.cfg.tried.push(c); d.cfg.clone() };
            save_config(&cfg);
        }
        self.trying = true;
        self.guide_do(c);
        self.trying = false;
        if self.open != Open::Guide { self.tour = self.now + 180.0 }
    }
    /// Sur un petit écran, les gestes du bas laissent la place aux fonctions.
    fn guide_tips(&self) -> bool { self.pill.screen_h >= 674.0 + BACK }
    pub(super) fn guide_size(&self) -> Vec2 { vec2(1040.0f32.min(self.width - 2.0 * M), if self.guide_tips() { 652.0 } else { 548.0 }) }
    pub(super) fn guide_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let p = ui.painter().clone();
        let tried = KEYS.iter().filter(|k| self.v.cfg.tried.contains(k.0)).count();
        text(&p, r.min + vec2(20.0, 30.0), Align2::LEFT_CENTER, "Que veux-tu faire ?", display(20.0), t.text);
        // Le résultat d'un essai s'écrit ici : l'encoche, qui le dirait, est recouverte par le guide.
        let told = self.v.toast.as_ref().filter(|x| x.1.elapsed().as_secs_f32() < 4.0).map(|x| x.0.clone());
        if told.is_some() { ui.ctx().request_repaint_after_secs(0.5) }
        let sub = match (&told, tried) {
            (Some(s), _) => s.clone(),
            (_, 0) => "Survole pour lire, clique ou appuie sur la lettre pour essayer. Tu reviendras ici ensuite.".into(),
            (_, n) if n == KEYS.len() => "Tu as tout essayé. Après chaque essai, Échap ou le bouton Guide ramène ici.".into(),
            (_, n) => format!("{n} sur {} essayées. Après chaque essai, Échap ou le bouton Guide ramène ici.", KEYS.len()),
        };
        text(&p, r.min + vec2(20.0, 56.0), Align2::LEFT_CENTER, sub, regular(13.0), if told.is_some() { t.accent } else { t.dim });
        let gk = self.s.get().guide_key.clone();
        if !gk.is_empty() {
            let w = width(&p, &gk, semi(13.0)) + 12.4;
            text(&p, pos2(r.right() - 34.0 - w, r.top() + 34.0), Align2::RIGHT_CENTER, "Ouvrir le guide", regular(13.0), t.dim);
            keycap(&p, pos2(r.right() - 26.0 - w, r.top() + 34.0), &gk, 13.0, &t, 0.0);
        }
        let (dx, dy) = (pressed(ui, Key::ArrowRight) as i32 - pressed(ui, Key::ArrowLeft) as i32, pressed(ui, Key::ArrowDown) as i32 - pressed(ui, Key::ArrowUp) as i32);
        let to = self.guide_sel as i32 + dx + 5 * dy;
        if (0..KEYS.len() as i32).contains(&to) { self.guide_sel = to as usize }
        let (l, top) = (r.left() + 14.0, r.top() + 104.0);
        let (cw, ch) = ((r.width() - 28.0 - 32.0) / 5.0, 58.0);
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        let mut go = pressed(ui, Key::Enter).then(|| KEYS[self.guide_sel].0);
        let base = ui.opacity();
        for (i, f) in FAMILIES.into_iter().enumerate() { text(&p, pos2(l + 4.0 + i as f32 * (cw + 8.0), top - 14.0), Align2::LEFT_CENTER, f, semi(12.0), t.dim); }
        for (i, (c, name, sub, g)) in KEYS.into_iter().enumerate() {
            let (mut q, p) = self.rise(ui, base, Rect::from_min_size(pos2(l + (i % 5) as f32 * (cw + 8.0), top + (i / 5) as f32 * (ch + 8.0)), vec2(cw, ch)), i % 5 + i / 5 * 2);
            let (resp, h) = tap(ui, &mut q, ("guide", c));
            if resp.hovered() && moved { self.guide_sel = i }
            let on = match c { 'Y' => self.v.awake, 'Z' => self.v.quiet, 'K' => self.v.timer.is_some(), _ => false };
            rr(&p, q, 14.0, t.surface.lerp_to_gamma(t.raised, h * 0.7));
            if i == self.guide_sel { p.rect_stroke(q, CornerRadius::same(14), Stroke::new(1.5, t.fill), StrokeKind::Inside); }
            keycap(&p, pos2(q.left() + 12.0, q.center().y - 1.0), &c.to_string(), 15.0, &t, h.max(on as u8 as f32));
            text(&p, pos2(q.right() - 18.0, q.top() + 18.0), Align2::CENTER_CENTER, g, icon(18.0), t.dim.lerp_to_gamma(t.accent, if i == self.guide_sel { 1.0 } else { h }));
            if self.v.cfg.tried.contains(c) { text(&p, pos2(q.right() - 18.0, q.bottom() - 16.0), Align2::CENTER_CENTER, ic::CHECK, icon(12.0), t.dim); }
            text_clip(&p, pos2(q.left() + 48.0, q.center().y - 9.0), Align2::LEFT_CENTER, name, semi(15.0), t.text, cw - 80.0);
            text_clip(&p, pos2(q.left() + 48.0, q.center().y + 11.0), Align2::LEFT_CENTER, if on { "Activé" } else { sub }, regular(12.0), if on { t.accent } else { t.dim }, cw - 78.0);
            if resp.clicked() || Key::from_name(&c.to_string()).is_some_and(|k| pressed(ui, k)) { (self.guide_sel, go) = (i, Some(c)) }
        }
        ui.set_opacity(base);
        // La fonction choisie, expliquée : on lit ici, on essaie, on y revient.
        let (c, name, _, g) = KEYS[self.guide_sel];
        let y = top + 5.0 * (ch + 8.0) + 4.0;
        let d = Rect::from_min_size(pos2(l, y), vec2(r.width() - 28.0, 90.0));
        rr(&p, d, 14.0, t.surface);
        text(&p, pos2(d.left() + 32.0, d.center().y), Align2::CENTER_CENTER, g, icon(28.0), t.accent);
        let go_r = Rect::from_center_size(pos2(d.right() - 64.0, d.center().y), vec2(100.0, 36.0));
        if self.chip(ui, go_r, "Essayer", "essayer") { go = Some(c) }
        let mut right = go_r.left() - 16.0;
        if cfg!(target_os = "linux") {
            let k = format!("Meta+Ctrl+{c}");
            let w = width(&p, &k, semi(12.0)) + 11.4;
            keycap(&p, pos2(right - w, d.center().y - 1.0), &k, 12.0, &t, 0.0);
            right -= w + 18.0;
        }
        let x = d.left() + 62.0;
        text(&p, pos2(x, d.top() + 22.0), Align2::LEFT_CENTER, name, semi(15.0), t.text);
        let say = if cfg!(windows) && matches!(c, 'G' | 'H' | 'U') { "Pas encore disponible sous Windows." } else { about(c) };
        let say = p.layout(say.into(), regular(13.0), t.dim, right - x);
        p.galley(pos2(x, d.top() + 38.0), say, t.dim);
        // Deuxième partie : les gestes directs.
        if self.guide_tips() {
            let y = d.bottom() + 22.0;
            text(&p, pos2(l + 6.0, y), Align2::LEFT_CENTER, "Sans passer par ici", semi(13.0), t.dim);
            let w3 = (r.width() - 28.0) / 3.0;
            for (i, (k, what)) in TIPS.into_iter().enumerate() {
                let at = pos2(l + 6.0 + (i % 3) as f32 * w3, y + 28.0 + (i / 3) as f32 * 32.0);
                let w = keycap(&p, at, k, 12.0, &t, 0.0);
                text_clip(&p, pos2(at.x + w + 9.0, at.y), Align2::LEFT_CENTER, what, regular(13.0), t.text, w3 - w - 20.0);
            }
        }
        if let Some(c) = go { self.guide_try(c) }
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
        vec2(460.0, 56.0 + 76.0 + if self.v.outputs.len() > 1 { 42.0 + if self.outs { self.v.outputs.len().min(7) as f32 * 34.0 } else { 0.0 } } else { 0.0 } + 26.0 + if n == 0 { 60.0 } else { n as f32 * 76.0 } + 40.0)
    }
    /// Une ligne claire : nom, curseur, bouton écrit en toutes lettres. Renvoie (volume, bascule muet).
    #[allow(clippy::too_many_arguments)]
    fn sound_row(&mut self, ui: &mut Ui, r: Rect, name: &str, icon_key: Option<&str>, vol: f32, muted: bool, on: bool) -> (Option<f32>, bool) {
        let t = self.t;
        let base = ui.opacity();
        let (r, p) = self.rise(ui, base, r, ((r.top() - 60.0) / 76.0).max(0.0) as usize);
        rr(&p, r, 14.0, t.surface);
        if on { p.rect_stroke(r, CornerRadius::same(14), Stroke::new(2.0, t.fill), StrokeKind::Inside); }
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
        rr(&p, b, 14.0, if muted { t.fill } else { t.raised.lerp_to_gamma(t.line, h) });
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
            let key = self.sound_icon(&name);
            let me = self.sound_sel == i as i32 + 1;
            let (v, m) = self.sound_row(ui, Rect::from_min_size(pos2(l, y), vec2(w, 66.0)), &name, Some(&key), vol, muted, me);
            if let Some(v) = v.or((me && step != 0.0).then(|| (vol + step).clamp(0.0, 1.0))) { self.set_streams(ids.clone(), Some(v), None) }
            if m || (me && mute) { self.set_streams(ids, None, Some(!muted)) }
            y += 76.0;
        }
        keys(&p, l + 6.0, r.bottom() - 22.0, &[("↑ ↓", "choisir"), ("← →", "régler"), ("M", "couper")], &t);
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
        let hue = self.img.tint(&m.art).map_or(t.fill, |c| pill::vivid(c, t.dark));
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
        text(&p, pos2(cx, y), Align2::CENTER_CENTER, if m.playing { ic::PAUSE } else { ic::PLAY }, icon_fill(22.0), over(hue));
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
