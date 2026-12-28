//! Tout ce qui se règle sans ouvrir les réglages : la palette d'Alt+Espace s'en sert pour piloter la barre au clavier.
//! Un réglage est une liste de façons d'être, chacune décrite par la configuration qu'elle donnerait.
use crate::{config::*, icons as ic, theme::PALETTES};

/// `flip` : allumé ou éteint, Entrée bascule. `many` : on en coche plusieurs. Sinon on en choisit une.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Flip,
    One,
    Many,
}
pub struct Knob {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub words: &'static str,
    pub glyph: &'static str,
    pub sort: Mode,
    pub ways: Vec<Way>,
}
pub struct Way {
    pub name: &'static str,
    pub on: bool,
    pub to: Config,
}
impl Knob {
    pub fn on(&self) -> bool {
        self.ways.first().is_some_and(|w| w.on)
    }
    /// Ce qu'il vaut, en un mot.
    pub fn now(&self) -> &'static str {
        match self.sort {
            Mode::Many => "",
            _ => self
                .ways
                .iter()
                .find(|w| w.on)
                .map_or("Sur mesure", |w| w.name),
        }
    }
    /// Ce que fait Entrée sur un interrupteur.
    pub fn flipped(&self) -> usize {
        self.on() as usize
    }
}

/// Les réglages qui ont un effet dans cette configuration, rangés par famille.
pub fn all(c: &Config) -> Vec<Knob> {
    let mut v: Vec<Knob> = vec![];
    let way = |name: &'static str, on: bool, f: &dyn Fn(&mut Config)| {
        let mut to = c.clone();
        f(&mut to);
        Way { name, on, to }
    };
    let mut add = |when: bool,
                   sort: Mode,
                   group: &'static str,
                   id: &'static str,
                   title: &'static str,
                   words: &'static str,
                   glyph: &'static str,
                   ways: Vec<Way>| {
        if when {
            v.push(Knob {
                id,
                group,
                title,
                words,
                glyph,
                sort,
                ways,
            })
        }
    };
    let flip = |f: fn(&mut Config) -> &mut bool| {
        let on = *f(&mut c.clone());
        vec![
            way("Activé", on, &|c| *f(c) = true),
            way("Coupé", !on, &|c| *f(c) = false),
        ]
    };
    let show = |f: fn(&mut Config) -> &mut Show| {
        let now = *f(&mut c.clone());
        [
            ("Auto", Show::Dodge),
            ("Cachée", Show::Hidden),
            ("Toujours", Show::Fixed),
        ]
        .map(|(n, s)| way(n, now == s, &|c| *f(c) = s))
        .into()
    };
    let linux = cfg!(target_os = "linux");
    use Mode::*;

    const B: &str = "Barre";
    add(
        true,
        One,
        B,
        "preset",
        "Barre toute prête",
        "préréglage preset style signature smooth fluide productivité pro façon mac macos minimaliste essentiel complet modèle",
        ic::SPARKLE,
        PRESETS
            .map(|(i, n, ..)| way(n, c.is_preset(i), &|c| c.choose(i)))
            .into(),
    );
    add(
        true,
        One,
        B,
        "layout",
        "Disposition",
        "place encoche haut bas deux barres",
        ic::LAYOUT,
        [
            ("Tout en haut", 0),
            ("Encoche + barre", 1),
            ("Deux barres", 3),
            ("Tout en bas", 2),
        ]
        .map(|(n, i)| way(n, c.layout() == i, &|c| c.set_layout(i)))
        .into(),
    );
    add(
        c.split,
        One,
        B,
        "density",
        "Densité de la barre",
        "hauteur icônes grandes petites compacte confort épaisseur",
        ic::ARROWS_DOWN_UP,
        vec![
            way("Compacte", !c.thick, &|c| c.thick = false),
            way("Confort", c.thick, &|c| c.thick = true),
        ],
    );
    add(
        true,
        One,
        B,
        "mode",
        if c.split {
            "Barre du bas : quand se montrer"
        } else {
            "Quand montrer la barre"
        },
        "cacher masquer toujours visible s'efface automatique",
        ic::EYE,
        show(|c| &mut c.mode),
    );
    add(
        c.split,
        One,
        B,
        "pill_mode",
        if c.status_top() || c.side_top() {
            "Barre du haut : quand se montrer"
        } else {
            "Encoche : quand se montrer"
        },
        "cacher masquer toujours visible s'efface automatique",
        ic::EYE,
        show(|c| &mut c.pill_mode),
    );
    add(
        true,
        One,
        B,
        "solid",
        "Fond de la barre",
        "îlots séparés pleine largeur",
        ic::STACK,
        vec![
            way("Îlots", !c.solid, &|c| c.solid = false),
            way("Barre pleine", c.solid, &|c| c.solid = true),
        ],
    );
    add(
        c.split && c.show_apps,
        One,
        B,
        "center",
        "Place des applications",
        "centre gauche aligner icônes",
        ic::COLUMNS,
        vec![
            way("Au centre", c.center, &|c| c.center = true),
            way("À gauche", !c.center, &|c| c.center = false),
        ],
    );
    add(
        true,
        Flip,
        B,
        "apps",
        "Applications dans la barre",
        "icônes dock épinglées",
        ic::SQUARES_FOUR,
        flip(|c| &mut c.show_apps),
    );
    add(
        c.show_apps,
        Flip,
        B,
        "labels",
        "Titres des fenêtres",
        "nom texte bouton par fenêtre",
        ic::TEXT_AA,
        flip(|c| &mut c.labels),
    );
    add(
        linux && c.show_apps,
        Flip,
        B,
        "previews",
        "Miniatures des fenêtres",
        "aperçu survol",
        ic::IMAGE,
        flip(|c| &mut c.previews),
    );
    add(
        linux,
        Flip,
        B,
        "menus",
        "Menus des applications",
        "fichier édition mac global",
        ic::LIST,
        flip(|c| &mut c.app_menu),
    );
    let split = |i: Info| {
        if c.split || i == Info::Pill {
            i
        } else {
            Info::Bar
        }
    };
    let places = |n: usize| match n {
        0 => Info::Pill,
        1 => Info::Top,
        _ => Info::Bar,
    };
    let at = if c.info_in_pill() {
        0
    } else if c.info_top() {
        1
    } else {
        2
    };
    let names: &[(&'static str, usize)] = if c.split {
        &[("Encoche", 0), ("En haut", 1), ("En bas", 2)]
    } else {
        &[("Encoche", 0), ("Barre", 2)]
    };
    add(
        true,
        One,
        B,
        "info",
        "Infos système",
        "processeur mémoire réseau mesures widgets chiffres",
        ic::CPU,
        names
            .iter()
            .map(|&(n, i)| way(n, at == i, &|c| c.info = split(places(i))))
            .collect(),
    );
    add(
        !c.info_in_pill(),
        Many,
        B,
        "meters",
        "Mesures affichées",
        "processeur mémoire réseau température disque météo",
        ic::GAUGE,
        WIDGETS
            .iter()
            .map(|&(w, n)| {
                let on = c.widgets.contains(&w);
                way(n, on, &|c| {
                    if on {
                        c.widgets.retain(|x| *x != w)
                    } else {
                        c.widgets.push(w)
                    }
                })
            })
            .collect(),
    );
    let at = if c.status_in_pill() {
        0
    } else if c.status_top() {
        1
    } else {
        2
    };
    add(
        true,
        One,
        B,
        "status",
        "Réseau, son et boutons",
        "wifi batterie état icônes place",
        ic::SLIDERS_HORIZONTAL,
        names
            .iter()
            .map(|&(n, i)| {
                way(n, at == i, &|c| {
                    c.status = [Place::Pill, Place::Top, Place::Bar][i]
                })
            })
            .collect(),
    );
    add(
        !c.status_in_pill(),
        Many,
        B,
        "buttons",
        "Boutons affichés",
        "wifi bluetooth son batterie notifications guide",
        ic::SLIDERS_HORIZONTAL,
        BUTTONS
            .iter()
            .map(|&(b, n)| {
                let on = c.buttons.contains(&b);
                way(n, on, &|c| {
                    if on {
                        c.buttons.retain(|x| *x != b)
                    } else {
                        c.buttons.push(b)
                    }
                })
            })
            .collect(),
    );
    add(
        linux,
        Flip,
        B,
        "tray",
        "Applications en arrière-plan",
        "tray notification petites icônes",
        ic::TRAY,
        flip(|c| &mut c.tray),
    );
    add(
        !c.fused(),
        One,
        B,
        "notch",
        "Forme de l'encoche",
        "pilule flottante macbook",
        ic::MINUS,
        vec![
            way("Encoche", c.notch, &|c| c.notch = true),
            way("Flottante", !c.notch, &|c| c.notch = false),
        ],
    );
    add(
        true,
        Flip,
        B,
        "date",
        "Date à côté de l'heure",
        "jour horloge",
        ic::CALENDAR_BLANK,
        flip(|c| &mut c.show_date),
    );
    add(
        true,
        Flip,
        B,
        "hover",
        "Ouvrir l'encoche au survol",
        "souris panneau",
        ic::TARGET,
        flip(|c| &mut c.hub_hover),
    );
    add(
        true,
        Flip,
        B,
        "magnet",
        "L'encoche attire ce que tu glisses",
        "aimant glisser déposer fichier image texte",
        ic::TRAY,
        flip(|c| &mut c.magnet),
    );

    const A: &str = "Apparence";
    add(
        true,
        One,
        A,
        "shade",
        "Clair ou sombre",
        "mode nuit jour dark light",
        ic::MOON,
        [
            ("Auto", Shade::Auto),
            ("Sombre", Shade::Dark),
            ("Clair", Shade::Light),
        ]
        .map(|(n, s)| way(n, c.theme == s, &|c| c.theme = s))
        .into(),
    );
    add(
        true,
        One,
        A,
        "palette",
        "Thème",
        "couleurs palette",
        ic::EYEDROPPER,
        std::iter::once(("Fond d'écran", Colors::Wall))
            .chain(PALETTES.iter().map(|p| (p.name, Colors::Set(p))))
            .map(|(n, p)| {
                way(n, c.palette == p, &|c| {
                    (c.palette, c.accent) = (p, Accent::Auto)
                })
            })
            .collect(),
    );
    add(
        true,
        One,
        A,
        "zoom",
        "Taille de l'interface",
        "zoom texte grand petit échelle",
        ic::TEXT_AA,
        [
            ("Petite", 1.0),
            ("Normale", 1.2),
            ("Grande", 1.4),
            ("Très grande", 1.6),
        ]
        .map(|(n, z)| way(n, (c.zoom - z).abs() < 0.05, &|c| c.zoom = z))
        .into(),
    );
    add(
        true,
        One,
        A,
        "matter",
        "Matière",
        "verre flou transparence liquide dépolie",
        ic::DROP,
        [
            ("Unie", false, c.liquid),
            ("Dépolie", true, false),
            ("Liquide", true, true),
        ]
        .map(|(n, f, l)| {
            way(n, c.frost == f && (!f || c.liquid == l), &|c| {
                (c.frost, c.liquid) = (f, l)
            })
        })
        .into(),
    );
    add(
        c.frost,
        One,
        A,
        "tint",
        "Transparence",
        "verre opaque teinte densité",
        ic::EYE,
        [("Forte", 0.2), ("Moyenne", 0.45), ("Légère", 0.8)]
            .map(|(n, x)| way(n, (c.tint - x).abs() < 0.05, &|c| c.tint = x))
            .into(),
    );
    add(
        true,
        One,
        A,
        "motion",
        "Animations",
        "mouvement rebond",
        ic::SPARKLE,
        [
            ("Comme le système", Moves::Auto),
            ("Vives", Moves::Lively),
            ("Calmes", Moves::Calm),
            ("Aucune", Moves::Off),
        ]
        .map(|(n, m)| way(n, c.motion == m, &|c| c.motion = m))
        .into(),
    );
    add(
        true,
        One,
        A,
        "feel",
        "Sons de Lucarne",
        "haptique effets bruit notification toucher silencieux muet",
        ic::SPEAKER_HIGH,
        [
            ("Soie", Feel::Silk),
            ("Tactile", Feel::Tactile),
            ("Silencieux", Feel::Silent),
        ]
        .map(|(n, m)| way(n, c.feel == m, &|c| c.feel = m))
        .into(),
    );
    add(
        c.motion != Moves::Off,
        One,
        A,
        "pace",
        "Vitesse des animations",
        "lente rapide",
        ic::GAUGE,
        [("Lente", 0.7), ("Normale", 1.0), ("Rapide", 1.5)]
            .map(|(n, x)| way(n, (c.pace - x).abs() < 0.05, &|c| c.pace = x))
            .into(),
    );
    let on = c.frugal();
    add(
        true,
        Flip,
        A,
        "frugal",
        "Mode économe",
        "batterie léger performance vieux pc",
        ic::LIGHTNING,
        vec![
            way("Activé", on, &|c| c.set_frugal(true)),
            way("Coupé", !on, &|c| c.set_frugal(false)),
        ],
    );

    add(
        c.motion != Moves::Off,
        Flip,
        A,
        "rhythm",
        "Barres de musique en rythme",
        "son audio visualiseur spectre égaliseur lueur",
        ic::MUSIC_NOTES,
        flip(|c| &mut c.rhythm),
    );

    const U: &str = "Comportement";
    add(
        c.mode != Show::Fixed || (c.split && c.pill_mode != Show::Fixed),
        One,
        U,
        "edge",
        "Bord de l'écran",
        "rappeler souris coin",
        ic::TARGET,
        [
            ("Malin", Edge::Smart),
            ("Partout", Edge::Wide),
            ("Jamais", Edge::Never),
        ]
        .map(|(n, e)| way(n, c.edge == e, &|c| c.edge = e))
        .into(),
    );
    add(
        c.show_apps,
        One,
        U,
        "middle",
        "Clic du milieu",
        "molette fermer rouvrir",
        ic::TARGET,
        vec![
            way("Fermer", c.middle_close, &|c| c.middle_close = true),
            way("Rouvrir", !c.middle_close, &|c| c.middle_close = false),
        ],
    );
    add(
        true,
        Flip,
        U,
        "share",
        "Partage avec le téléphone",
        "iphone android airdrop localsend kde connect envoyer recevoir fichiers",
        ic::DEVICE_MOBILE,
        flip(|c| &mut c.share),
    );
    add(
        true,
        Flip,
        U,
        "peek",
        "L'encoche surgit pour une alerte",
        "notification code minuteur",
        ic::BELL,
        flip(|c| &mut c.peek),
    );
    add(
        true,
        Flip,
        U,
        "agents_awake",
        "PC éveillé tant qu'un agent IA travaille",
        "claude codex antigravity veille",
        ic::COFFEE,
        flip(|c| &mut c.agents_awake),
    );
    add(
        true,
        Flip,
        U,
        "vault",
        "Code proposé à la connexion",
        "2fa double authentification coffre otp totp",
        ic::KEY,
        flip(|c| &mut c.vault),
    );
    add(
        true,
        Flip,
        U,
        "headset",
        "Le son suit le casque Bluetooth",
        "écouteurs enceinte sortie audio airpods bascule",
        ic::HEADPHONES,
        flip(|c| &mut c.headset),
    );
    add(
        true,
        Flip,
        U,
        "discreet",
        "Discrète quand on partage l'écran",
        "anti-fuite confidentialité masquer cacher codes notes notifications obs discord zoom meet partage enregistrement",
        ic::EYE_SLASH,
        flip(|c| &mut c.discreet),
    );
    add(
        linux,
        Flip,
        U,
        "screens",
        "Une barre sur chaque écran",
        "moniteurs multi",
        ic::DESKTOP,
        flip(|c| &mut c.screens),
    );
    add(
        linux,
        Flip,
        U,
        "desks",
        "Bureaux automatiques",
        "virtuels vide",
        ic::DESKTOP,
        flip(|c| &mut c.desks_auto),
    );
    add(
        true,
        Flip,
        U,
        "hints",
        "Astuces à la première utilisation",
        "aide conseils débutant micro-guides",
        ic::INFO,
        flip(|c| &mut c.hints),
    );
    add(
        true,
        Flip,
        U,
        "mcp",
        "Ouvrir Lucarne aux assistants IA",
        "mcp claude antigravity agent intelligence artificielle",
        ic::EYE,
        flip(|c| &mut c.mcp),
    );
    add(
        c.mcp,
        Many,
        U,
        "mcp_allow",
        "Ce que les assistants IA peuvent demander",
        "mcp claude presse-papiers notes agenda fichiers minuteur",
        ic::EYE,
        Reach::ALL
            .iter()
            .map(|&r| {
                let on = c.mcp_allow.contains(&r);
                way(r.label(), on, &|c| {
                    if on {
                        c.mcp_allow.retain(|x| *x != r)
                    } else {
                        c.mcp_allow.push(r)
                    }
                })
            })
            .collect(),
    );
    add(
        true,
        Flip,
        U,
        "expert",
        "Tous les réglages",
        "avancé expert essentiel simple options",
        ic::SLIDERS_HORIZONTAL,
        flip(|c| &mut c.expert),
    );
    add(
        true,
        Flip,
        U,
        "taskbar",
        if linux {
            "Remplacer la barre de KDE"
        } else {
            "Masquer la barre des tâches"
        },
        "système plasma windows",
        ic::EYE_SLASH,
        flip(|c| &mut c.hide_taskbar),
    );
    v
}
/// Applique la `i`-ème façon d'un réglage, s'il a encore un sens.
pub fn apply(c: &mut Config, id: &str, i: usize) {
    if let Some(w) = all(c)
        .into_iter()
        .find(|k| k.id == id)
        .and_then(|k| k.ways.into_iter().nth(i))
    {
        *c = w.to
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Chaque choix proposé fait ce qu'il dit, dans toutes les dispositions, et se voit coché ensuite.
    #[test]
    fn chaque_choix_tient_parole() {
        for layout in 0..4 {
            let mut c = Config::default();
            c.set_layout(layout);
            let ids: Vec<&str> = all(&c).iter().map(|k| k.id).collect();
            let mut one = ids.clone();
            one.sort();
            one.dedup();
            assert_eq!(one.len(), ids.len(), "identifiants uniques");
            for k in all(&c) {
                assert!(
                    k.sort == Mode::Many || k.ways.iter().filter(|w| w.on).count() <= 1,
                    "{} : un seul choix coché",
                    k.id
                );
                for (i, w) in k.ways.iter().enumerate() {
                    let mut d = c.clone();
                    apply(&mut d, k.id, i);
                    // Certains réglages disparaissent une fois changés : il n'y a alors plus rien à vérifier.
                    let Some(after) = all(&d).into_iter().find(|x| x.id == k.id) else {
                        continue;
                    };
                    if k.sort == Mode::Many {
                        assert_ne!(after.ways[i].on, w.on, "{} {}", k.id, w.name)
                    } else {
                        assert!(
                            after.ways[i].on,
                            "disposition {layout}, {} : {}",
                            k.title, w.name
                        )
                    }
                }
            }
        }
    }
    #[test]
    fn interrupteur_aller_retour() {
        let c = Config::default();
        for k in all(&c).into_iter().filter(|k| k.sort == Mode::Flip) {
            let mut d = c.clone();
            apply(&mut d, k.id, k.flipped());
            let k2 = all(&d).into_iter().find(|x| x.id == k.id).unwrap();
            assert_ne!(k.on(), k2.on(), "{}", k.id);
        }
    }
}
