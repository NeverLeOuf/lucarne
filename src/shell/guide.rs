//! Le guide des raccourcis : tout ce que la barre sait faire, à essayer sur place.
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
const FAMILIES: [&str; 5] = [
    "Ouvrir",
    "Suivre",
    "Fenêtres",
    "Sous la main",
    "Barre et PC",
];
/// Ce que fait vraiment chaque fonction, à lire avant de l'essayer.
fn about(c: char) -> &'static str {
    let kde = cfg!(target_os = "linux");
    match c {
        'R' => {
            "Une application, un fichier, un calcul, un réglage : tape les premières lettres, Entrée ouvre. Alt+Espace y va directement."
        }
        'W' => {
            "Toutes tes fenêtres ouvertes, la dernière utilisée en tête. Tape un nom pour filtrer, Entrée pour y aller."
        }
        'S' => {
            "Un curseur par application qui joue du son : baisse la musique sans toucher à l'appel. Flèches pour régler, M pour couper."
        }
        'M' => {
            "Ce qui joue en ce moment, avec sa pochette et ses paroles si tu les as activées. Clique une ligne pour y sauter."
        }
        'F' => {
            "L'explorateur de fichiers, dans sa fenêtre : onglets, deux volets, aperçu avec Espace, copier-coller avec les autres applications. F1 y montre tout."
        }
        'T' => {
            "Le moniteur, dans sa fenêtre : une phrase dit ce qui ralentit le PC et à cause de quelle application."
        }
        'N' => {
            "Un bloc-notes, dans sa fenêtre. Rien à enregistrer : tes brouillons sont là au prochain lancement."
        }
        'C' => "Une calculatrice, dans sa fenêtre, qui convertit aussi : tape « 10 km en miles ».",
        'V' => {
            "Tes dernières copies, textes et images. Choisis-en une pour la recopier, puis colle-la où tu veux."
        }
        'E' => {
            "Le mois et tes rendez-vous. Google Agenda et les autres se branchent dans les réglages, page Données."
        }
        'P' => "Wi-Fi, Bluetooth, volume, luminosité et extinction, réunis au même endroit.",
        'I' => "Entoure une zone de l'écran avec la souris : l'image est copiée, prête à coller.",
        'D' => {
            "Écarte toutes les fenêtres pour voir le bureau. Refais-le pour les retrouver à leur place."
        }
        'X' => "Coupe ou remet le son de la fenêtre active, sans chercher laquelle fait du bruit.",
        'O' => "Tout ce qui se règle : barres toutes prêtes, thèmes, taille, présence à l'écran.",
        'L' => "Verrouille la session. Ton mot de passe la rouvre, rien n'est fermé.",
        'Y' => {
            "Empêche la veille et le verrouillage pendant un film ou un long calcul. Un deuxième appui rétablit la veille."
        }
        'Z' => "Les notifications attendent sans s'afficher. Un deuxième appui les rétablit.",
        'B' => {
            "Retire toutes les barres, pour un vrai plein écran. Refais Meta+Ctrl+B pour les retrouver."
        }
        'J' => "Change l'emplacement des barres, en images. Le choix s'applique tout de suite.",
        'U' => {
            "Toutes les fenêtres d'un coup d'œil, avec la vue d'ensemble de KDE. Échap pour en sortir."
        }
        'K' => {
            "Vingt-cinq minutes de concentration, décomptées dans l'encoche. Ici, un deuxième appui l'arrête."
        }
        'Q' if kde => {
            "Un bureau vide, sans rien fermer. Meta+Ctrl+← te ramène à tes fenêtres ; clic droit sur les points de la barre pour gérer tes bureaux."
        }
        'Q' => "Un bureau vide, sans rien fermer. Win+Ctrl+← te ramène à tes fenêtres.",
        'G' => "Clique un point de l'écran : sa couleur est copiée, en code #RRVVBB.",
        'H' => {
            "La fenêtre active reste au-dessus des autres, pour une vidéo ou une note. Refais-le pour la libérer."
        }
        _ => "",
    }
}
/// Ce qui se fait sans ouvrir le guide.
const TIPS: [(&str, &str); 6] = [
    ("Alt+Espace", "rechercher"),
    (
        if cfg!(windows) { "Win" } else { "Meta" },
        "le lanceur d'applications",
    ),
    ("Meta+1 à 9", "ouvrir l'icône n° 1 à 9"),
    ("Pousser contre le bord", "rappeler la barre"),
    ("Clic droit sur une icône", "ses options"),
    ("Souris au centre", "journée, musique, système"),
];

/// Touche dessinée. Renvoie sa largeur.
fn keycap(p: &Painter, at: Pos2, s: &str, size: f32, t: &Theme, hot: f32) -> f32 {
    let w = (width(p, s, semi(size)) + size * 0.95).max(size * 1.75);
    let r = Rect::from_min_size(pos2(at.x, at.y - size * 0.9), vec2(w, size * 1.8));
    rr(p, r.translate(vec2(0.0, 2.0)), R_CTRL, t.line);
    rr(p, r, R_CTRL, t.raised.lerp_to_gamma(t.fill, hot));
    text(
        p,
        r.center(),
        Align2::CENTER_CENTER,
        s,
        semi(size),
        t.text.lerp_to_gamma(t.on_accent, hot),
    );
    w
}

#[derive(Default)]
pub(super) struct Guide {
    pub sel: usize,
}
/// Sur un petit écran, les gestes du bas laissent la place aux fonctions.
fn tips(cx: &Look) -> bool {
    cx.high >= 674.0 + BACK
}
impl Panel for Guide {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(
            1040.0f32.min(cx.width - 2.0 * M),
            if tips(cx) { 652.0 } else { 548.0 },
        )
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let tried = KEYS.iter().filter(|k| cx.v.cfg.tried.contains(k.0)).count();
        text(
            &p,
            r.min + vec2(20.0, 30.0),
            Align2::LEFT_CENTER,
            "Que veux-tu faire ?",
            display(20.0),
            t.text,
        );
        // Le résultat d'un essai s'écrit ici : l'encoche, qui le dirait, est recouverte par le guide.
        let told =
            cx.v.toast
                .as_ref()
                .filter(|x| x.1.elapsed().as_secs_f32() < 4.0)
                .map(|x| x.0.clone());
        if told.is_some() {
            ui.ctx().request_repaint_after_secs(0.5)
        }
        let sub = match (&told, tried) {
            (Some(s), _) => s.clone(),
            (_, 0) => "Survole pour lire, clique ou appuie sur la lettre pour essayer. Tu reviendras ici ensuite.".into(),
            (_, n) if n == KEYS.len() => "Tu as tout essayé. Après chaque essai, Échap ou le bouton Guide ramène ici.".into(),
            (_, n) => format!("{n} sur {} essayées. Après chaque essai, Échap ou le bouton Guide ramène ici.", KEYS.len()),
        };
        text(
            &p,
            r.min + vec2(20.0, 56.0),
            Align2::LEFT_CENTER,
            sub,
            regular(13.0),
            if told.is_some() { t.accent } else { t.dim },
        );
        let gk = cx.s.get().guide_key.clone();
        if !gk.is_empty() {
            let w = width(&p, &gk, semi(13.0)) + 12.4;
            text(
                &p,
                pos2(r.right() - 34.0 - w, r.top() + 34.0),
                Align2::RIGHT_CENTER,
                "Ouvrir le guide",
                regular(13.0),
                t.dim,
            );
            keycap(
                &p,
                pos2(r.right() - 26.0 - w, r.top() + 34.0),
                &gk,
                13.0,
                &t,
                0.0,
            );
        }
        let (dx, dy) = (
            pressed(ui, Key::ArrowRight) as i32 - pressed(ui, Key::ArrowLeft) as i32,
            pressed(ui, Key::ArrowDown) as i32 - pressed(ui, Key::ArrowUp) as i32,
        );
        let to = self.sel as i32 + dx + 5 * dy;
        if (0..KEYS.len() as i32).contains(&to) {
            self.sel = to as usize
        }
        let (l, top) = (r.left() + 16.0, r.top() + 104.0);
        let (cw, ch) = ((r.width() - 32.0 - 32.0) / 5.0, 58.0);
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        let mut go = pressed(ui, Key::Enter).then(|| KEYS[self.sel].0);
        let base = ui.opacity();
        for i in 1..5 {
            vrule(
                &p,
                l + i as f32 * (cw + 8.0) - 4.0,
                Rangef::new(top - 20.0, top + 5.0 * (ch + 8.0) - 12.0),
                &t,
            )
        }
        for (i, f) in FAMILIES.into_iter().enumerate() {
            text(
                &p,
                pos2(l + 4.0 + i as f32 * (cw + 8.0), top - 16.0),
                Align2::LEFT_CENTER,
                f,
                semi(12.0),
                t.dim,
            );
        }
        for (i, (c, name, sub, g)) in KEYS.into_iter().enumerate() {
            let (mut q, p) = cx.rise(
                ui,
                base,
                Rect::from_min_size(
                    pos2(
                        l + (i % 5) as f32 * (cw + 8.0),
                        top + (i / 5) as f32 * (ch + 8.0),
                    ),
                    vec2(cw, ch),
                ),
                i % 5 + i / 5 * 2,
            );
            let (resp, h) = tap(ui, &mut q, ("guide", c));
            if resp.hovered() && moved {
                self.sel = i
            }
            let on = match c {
                'Y' => cx.v.awake,
                'Z' => cx.v.quiet,
                'K' => cx.v.timer.is_some(),
                _ => false,
            };
            let me = fade(ui.ctx(), resp.id.with("on"), i == self.sel, 0.12);
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.75 * me));
            keycap(
                &p,
                pos2(q.left() + 12.0, q.center().y - 1.0),
                &c.to_string(),
                15.0,
                &t,
                h.max(on as u8 as f32),
            );
            text(
                &p,
                pos2(q.right() - 18.0, q.top() + 18.0),
                Align2::CENTER_CENTER,
                g,
                icon(18.0),
                t.dim
                    .lerp_to_gamma(t.accent, if i == self.sel { 1.0 } else { h }),
            );
            if cx.v.cfg.tried.contains(c) {
                text(
                    &p,
                    pos2(q.right() - 18.0, q.bottom() - 16.0),
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(12.0),
                    t.dim,
                );
            }
            text_clip(
                &p,
                pos2(q.left() + 48.0, q.center().y - 9.0),
                Align2::LEFT_CENTER,
                name,
                semi(15.0),
                t.text,
                cw - 80.0,
            );
            text_clip(
                &p,
                pos2(q.left() + 48.0, q.center().y + 11.0),
                Align2::LEFT_CENTER,
                if on { "Activé" } else { sub },
                regular(12.0),
                if on { t.accent } else { t.dim },
                cw - 78.0,
            );
            if resp.clicked() || Key::from_name(&c.to_string()).is_some_and(|k| pressed(ui, k)) {
                (self.sel, go) = (i, Some(c))
            }
        }
        ui.set_opacity(base);
        // La fonction choisie, expliquée : on lit ici, on essaie, on y revient.
        let (c, name, _, g) = KEYS[self.sel];
        let y = top + 5.0 * (ch + 8.0) + 4.0;
        let d = Rect::from_min_size(pos2(l, y), vec2(r.width() - 32.0, 90.0));
        hrule(&p, d.x_range(), d.top(), &t);
        gleam(&p, pos2(d.left() + 32.0, d.top()), 26.0, 14.0, &t, 1.0);
        text(
            &p,
            pos2(d.left() + 32.0, d.center().y),
            Align2::CENTER_CENTER,
            g,
            icon(28.0),
            t.accent,
        );
        let go_r = Rect::from_center_size(pos2(d.right() - 64.0, d.center().y), vec2(100.0, 36.0));
        if cx.chip(ui, go_r, "Essayer", "essayer") {
            go = Some(c)
        }
        let mut right = go_r.left() - 16.0;
        if cfg!(target_os = "linux") {
            let k = format!("Meta+Ctrl+{c}");
            let w = width(&p, &k, semi(12.0)) + 11.4;
            keycap(&p, pos2(right - w, d.center().y - 1.0), &k, 12.0, &t, 0.0);
            right -= w + 18.0;
        }
        let x = d.left() + 62.0;
        text(
            &p,
            pos2(x, d.top() + 22.0),
            Align2::LEFT_CENTER,
            name,
            semi(15.0),
            t.text,
        );
        let say = if cfg!(windows) && c == 'G' {
            "Pas encore disponible sous Windows."
        } else {
            about(c)
        };
        let say = p.layout(say.into(), regular(13.0), t.dim, right - x);
        p.galley(pos2(x, d.top() + 38.0), say, t.dim);
        // Deuxième partie : les gestes directs.
        if tips(cx) {
            let y = d.bottom() + 22.0;
            text(
                &p,
                pos2(l + 6.0, y),
                Align2::LEFT_CENTER,
                "Sans passer par ici",
                semi(13.0),
                t.dim,
            );
            let w3 = (r.width() - 32.0) / 3.0;
            for (i, (k, what)) in TIPS.into_iter().enumerate() {
                let at = pos2(
                    l + 6.0 + (i % 3) as f32 * w3,
                    y + 28.0 + (i / 3) as f32 * 32.0,
                );
                let w = keycap(&p, at, k, 12.0, &t, 0.0);
                text_clip(
                    &p,
                    pos2(at.x + w + 9.0, at.y),
                    Align2::LEFT_CENTER,
                    what,
                    regular(13.0),
                    t.text,
                    w3 - w - 20.0,
                );
            }
        }
        if let Some(c) = go {
            cx.ask(Ask::Try(c))
        }
    }
}

/// Ce que fait chaque lettre : au clavier, dans le guide, dans la recherche.
impl Shell {
    pub(super) fn guide_do(&mut self, c: char) {
        let tool = |s: &mut Shell, n: &str| {
            s.set_open(Open::None);
            s.s.act(Action::Tool(vec![n.into()]))
        };
        let quick = |s: &mut Shell, a: Action| {
            s.set_open(Open::None);
            s.s.act(a)
        };
        match c {
            'R' => self.toggle(Open::Search),
            'W' => {
                self.toggle(Open::Switch);
                self.pieces.switch.pick.sel = 1
            }
            'S' => self.toggle(Open::Sound),
            'M' => self.toggle(Open::Music),
            'V' => self.toggle(Open::Clip),
            'E' => self.toggle(Open::Calendar),
            'P' => self.toggle(Open::Quick),
            'O' => self.toggle(Open::Prefs),
            'F' => tool(self, "files"),
            'T' => tool(self, "tasks"),
            'N' => tool(self, "notes"),
            'C' => tool(self, "calc"),
            'I' => quick(self, Action::Screenshot),
            'L' => quick(self, Action::Lock),
            'D' => quick(
                self,
                if cfg!(target_os = "linux") {
                    Action::Kwin("Show Desktop")
                } else {
                    Action::Tool(vec!["desk".into()])
                },
            ),
            'Y' => {
                let on = !self.v.awake;
                self.leave();
                self.s.act(Action::Awake(on));
                self.s.toast(if on {
                    "Le PC reste éveillé"
                } else {
                    "Veille normale"
                })
            }
            'Z' => {
                let on = !self.v.quiet;
                self.leave();
                self.s.act(Action::Quiet(on));
                self.s.toast(if on {
                    "Silence activé"
                } else {
                    "Notifications rétablies"
                })
            }
            'B' => {
                self.set_open(Open::None);
                let on = {
                    let mut d = self.s.get();
                    d.zen ^= true;
                    d.zen
                };
                if !on {
                    self.s.toast("Barres de retour")
                }
            }
            'J' => self.toggle(Open::Layout),
            // Dans le guide, un essai doit pouvoir se défaire.
            'K' if self.open == Open::Guide && self.v.timer.is_some() => {
                self.s.get().store.timer = None;
                self.s.save_store();
                self.s.toast("Minuteur arrêté")
            }
            'K' => {
                self.leave();
                self.see().apply(crate::query::Intent::Timer {
                    secs: 1500,
                    focus: true,
                })
            }
            'G' if cfg!(windows) => self.s.toast("Pas encore disponible sous Windows"),
            'Q' => {
                self.set_open(Open::None);
                if cfg!(target_os = "linux") && !self.v.cfg.desks_auto {
                    self.s.set(|c| c.desks_auto = true);
                    self.s.toast("Bureau vide prêt. Meta+Ctrl+← pour revenir")
                }
                self.s.act(Action::Fresh)
            }
            'G' => quick(self, Action::Pick),
            'U' => quick(self, Action::Kwin("Overview")),
            'H' => quick(self, Action::Kwin("Window Above Other Windows")),
            'X' => {
                self.leave();
                self.mute_front()
            }
            _ => {}
        }
    }
    /// Coupe ou remet le son de la fenêtre active.
    fn mute_front(&mut self) {
        let Some(it) = self
            .v
            .dock(false)
            .into_iter()
            .find(|i| i.wins.iter().any(|w| w.active))
        else {
            self.s.toast("Aucune fenêtre devant toi");
            return;
        };
        let (ids, off) = {
            let v = self.v.sound(&it);
            (
                v.iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
                v.iter().all(|s| s.muted),
            )
        };
        if ids.is_empty() {
            self.s.toast(format!("{} ne joue pas de son", it.name));
            return;
        }
        self.see().set_streams(ids, None, Some(!off));
        self.s.toast(format!(
            "{} : son {}",
            it.name,
            if off { "remis" } else { "coupé" }
        ));
    }
    /// Ces fonctions changent un état sans rien montrer : essayées depuis le guide, elles le laissent ouvert.
    fn leave(&mut self) {
        if self.open != Open::Guide {
            self.set_open(Open::None)
        }
    }
    /// Essaie une fonction depuis le guide. Si elle a besoin de l'écran, l'encoche garde un « ‹ Guide » trois minutes.
    pub(super) fn guide_try(&mut self, c: char) {
        if !self.v.cfg.tried.contains(c) {
            self.s.set(|x| x.tried.push(c));
        }
        self.trying = true;
        self.guide_do(c);
        self.trying = false;
        if self.open != Open::Guide {
            self.tour = self.now + 180.0
        }
    }
}
