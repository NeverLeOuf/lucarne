//! Les raccourcis : Meta+Ctrl et une lettre. La recherche en montre la liste avec « ? ».
use super::*;

/// Huit, choisis parce qu'ils servent au milieu d'autre chose. Le reste se trouve par la recherche.
pub(crate) const KEYS: [(char, &str, &str); 8] = [
    ('J', "Ta journée", ic::CALENDAR_BLANK),
    ('V', "Tes copies", ic::CLIPBOARD_TEXT),
    ('P', "Les contrôles", ic::SLIDERS_HORIZONTAL),
    ('I', "Capturer une zone de l'écran", ic::CAMERA),
    ('K', "Focus 25 minutes", ic::TARGET),
    ('Z', "Silence des notifications", ic::BELL_SLASH),
    ('B', "Cacher toutes les barres", ic::EYE_SLASH),
    ('O', "Régler Lucarne", ic::GEAR_SIX),
];
/// La palette. Sous KDE, Alt+Espace vient avec la place de la barre ; à côté d'elle, c'est Meta+Espace.
const PALETTE: &str = "Alt+Espace";
pub(super) fn said(keys: &'static str, taken: bool) -> &'static str {
    let beside = cfg!(target_os = "linux") && !taken;
    match keys {
        PALETTE if beside => "Meta+Espace",
        "Meta" if beside => "Une fois la barre remplacée",
        _ => keys,
    }
}
pub(super) fn palette(c: &Config) -> &'static str {
    said(PALETTE, c.hide_taskbar)
}
/// Ce qui se fait sans lettre.
pub(super) const GESTURES: [(&str, &str, &str); 4] = [
    ("Ouvrir la palette", PALETTE, ic::MAGNIFYING_GLASS),
    (
        "Toutes tes applications",
        if cfg!(windows) { "Win" } else { "Meta" },
        ic::SQUARES_FOUR,
    ),
    (
        "QR code, résultat ou note de ta copie",
        "Copier deux fois",
        ic::COPY,
    ),
    (
        "Rappeler la barre cachée",
        "Pousser contre le bord",
        ic::ARROW_DOWN,
    ),
];

/// L'aller-retour, sur une touche à lui.
pub(crate) const GO: (char, &str, &str) = (
    '\r',
    "Aller à ce qui t'attend, puis revenir",
    ic::ARROW_SQUARE_OUT,
);

/// Ce que fait chaque lettre, au clavier ou depuis la recherche.
impl Shell {
    pub(super) fn key_do(&mut self, c: char) {
        let quick = |s: &mut Shell, a: Action| {
            s.set_open(Open::None);
            s.s.act(a)
        };
        match c {
            '\r' => self.swing(),
            'J' => self.hub_at(hub::DAY),
            'P' => self.hub_at(hub::CONTROLS),
            'S' => self.toggle(Open::Sound),
            'M' => self.toggle(Open::Music),
            'V' => self.toggle(Open::Clip),
            'O' => self.toggle(Open::Prefs),
            'I' => quick(self, Action::Screenshot),
            'Y' => {
                let on = !self.v.awake;
                self.set_open(Open::None);
                self.s.act(Action::Awake(on));
                self.s.toast(if on {
                    "Le PC reste éveillé"
                } else {
                    "Veille normale"
                })
            }
            'Z' => {
                let on = !self.v.quiet;
                self.set_open(Open::None);
                self.s.act(Action::Quiet(on));
                self.s.toast(if on {
                    "Silence activé"
                } else {
                    "Notifications rétablies"
                })
            }
            'B' => {
                self.set_open(Open::None);
                let on = !self.s.get().zen;
                self.s.hush(on);
                if !on {
                    self.s.toast("Barres de retour")
                }
            }
            'K' => {
                self.set_open(Open::None);
                self.see().apply(crate::query::Intent::Timer {
                    secs: 1500,
                    focus: true,
                })
            }
            'Q' => {
                self.set_open(Open::None);
                if cfg!(target_os = "linux") && !self.v.cfg.desks_auto {
                    self.s.set(|c| c.desks_auto = true);
                    self.s.toast("Bureau vide prêt. Meta+Ctrl+← pour revenir")
                }
                self.s.act(Action::Fresh)
            }
            'H' => quick(self, Action::Kwin("Window Above Other Windows")),
            'X' => {
                self.set_open(Open::None);
                self.mute_front()
            }
            _ => {}
        }
    }
    /// Coupe ou remet le son de la fenêtre active.
    fn mute_front(&mut self) {
        let Some(it) = self
            .v
            .dock()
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
}
