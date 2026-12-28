//! Tout ce qui se règle sans ouvrir les réglages : la palette d'Alt+Espace s'en sert pour piloter la barre au clavier.
//! Un réglage est une liste de façons d'être, chacune décrite par la configuration qu'elle donnerait.
use crate::{config::*, fonts::Face, icons as ic, theme::PALETTES};

/// `Flip` : allumé ou éteint, Entrée bascule. Sinon on en choisit une.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Flip,
    One,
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
        self.ways.iter().find(|w| w.on).map_or("", |w| w.name)
    }
    /// Ce que fait Entrée sur un interrupteur.
    pub fn flipped(&self) -> usize {
        self.on() as usize
    }
}

/// Les réglages qui ont un effet dans cette configuration, rangés par famille.
pub fn all(c: &Config) -> Vec<Knob> {
    let linux = cfg!(target_os = "linux");
    let way = |name: &'static str, on: bool, f: &dyn Fn(&mut Config)| {
        let mut to = c.clone();
        f(&mut to);
        Way { name, on, to }
    };
    let knob = |group, id, title, words, glyph, ways| Knob {
        id,
        group,
        title,
        words,
        glyph,
        sort: Mode::One,
        ways,
    };
    let flip = |group, id, title, words, glyph, f: fn(&mut Config) -> &mut bool| {
        let on = *f(&mut c.clone());
        Knob {
            id,
            group,
            title,
            words,
            glyph,
            sort: Mode::Flip,
            ways: vec![
                way("Activé", on, &|c| *f(c) = true),
                way("Coupé", !on, &|c| *f(c) = false),
            ],
        }
    };
    let show = |f: fn(&mut Config) -> &mut Show| {
        let now = *f(&mut c.clone());
        [("Toujours là", Show::Fixed), ("S'efface", Show::Dodge)]
            .map(|(n, s)| way(n, now == s, &|c| *f(c) = s))
            .into()
    };

    const B: &str = "Barre";
    let mut v = vec![
        knob(
            B,
            "style",
            "Style de barre",
            "disposition îlots flottants barre unique façon mac macos productivité windows modèle préréglage",
            ic::LAYOUT,
            Style::ALL
                .map(|(s, n, _)| way(n, c.style == s, &|c| c.wear(s)))
                .into(),
        ),
        knob(
            B,
            "mode",
            match c.style {
                Style::Lucarne => "Barre du bas",
                Style::Mac => "Dock",
                Style::Pro => "Îlots",
            },
            "cacher masquer toujours visible s'efface automatique",
            ic::EYE,
            show(|c| &mut c.mode),
        ),
    ];
    if c.single() {
        v.push(knob(
            B,
            "edge",
            "Place des îlots",
            "en haut en bas bord position",
            ic::LAYOUT,
            vec![
                way("En bas", c.edge == Edge::Bottom, &|c| c.edge = Edge::Bottom),
                way("En haut", c.edge == Edge::Top, &|c| c.edge = Edge::Top),
            ],
        ))
    } else {
        v.push(knob(
            B,
            "pill_mode",
            if c.strip() {
                "Barre du haut"
            } else {
                "Encoche"
            },
            "cacher masquer toujours visible s'efface automatique",
            ic::EYE,
            show(|c| &mut c.pill_mode),
        ))
    }
    if c.style == Style::Lucarne {
        v.push(flip(
            B,
            "corner",
            "Réseau, son et batterie en haut à droite",
            "wifi bluetooth état icônes coin",
            ic::SLIDERS_HORIZONTAL,
            |c| &mut c.corner,
        ));
        v.push(knob(
            B,
            "notch",
            "Forme de l'encoche",
            "pilule flottante macbook",
            ic::MINUS,
            vec![
                way("Soudée au bord", c.notch, &|c| c.notch = true),
                way("Pilule", !c.notch, &|c| c.notch = false),
            ],
        ))
    }
    v.extend([
        flip(
            B,
            "hover",
            "Ouvrir l'encoche au survol",
            "souris panneau",
            ic::TARGET,
            |c| &mut c.hub_hover,
        ),
        flip(
            B,
            "magnet",
            "L'encoche attire ce que tu glisses",
            "aimant glisser déposer fichier image texte",
            ic::TRAY,
            |c| &mut c.magnet,
        ),
    ]);
    const A: &str = "Apparence";
    v.extend([
        knob(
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
        ),
        knob(
            A,
            "palette",
            "Couleurs",
            "thème palette",
            ic::EYEDROPPER,
            std::iter::once(("Fond d'écran", Colors::Wall))
                .chain(PALETTES.iter().map(|p| (p.name, Colors::Set(p))))
                .map(|(n, p)| way(n, c.palette == p, &|c| c.palette = p))
                .collect(),
        ),
        knob(
            A,
            "font",
            "Police",
            "typographie écriture texte caractères",
            ic::TEXT_AA,
            [("Inter", Face::Inter), ("Système", Face::System)]
                .map(|(n, f)| way(n, c.font == f, &|c| c.font = f))
                .into(),
        ),
        knob(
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
        ),
        flip(
            A,
            "frost",
            "Verre dépoli",
            "transparence flou fond matière",
            ic::DROP,
            |c| &mut c.frost,
        ),
        knob(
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
        ),
        flip(
            A,
            "sounds",
            "Sons",
            "bruit effets notification silencieux muet",
            ic::SPEAKER_HIGH,
            |c| &mut c.sounds,
        ),
    ]);
    const U: &str = "Sur ce PC";
    v.extend([
        flip(
            U,
            "share",
            "Partage avec le téléphone",
            "iphone android airdrop localsend kde connect envoyer recevoir fichiers",
            ic::DEVICE_MOBILE,
            |c| &mut c.share,
        ),
        flip(
            U,
            "agents_awake",
            "PC éveillé tant qu'un agent IA travaille",
            "claude antigravity veille",
            ic::COFFEE,
            |c| &mut c.agents_awake,
        ),
        flip(
            U,
            "vault",
            "Code proposé à la connexion",
            "2fa double authentification coffre otp totp",
            ic::KEY,
            |c| &mut c.vault,
        ),
        flip(
            U,
            "headset",
            "Le son suit le casque Bluetooth",
            "écouteurs enceinte sortie audio airpods bascule",
            ic::HEADPHONES,
            |c| &mut c.headset,
        ),
    ]);
    if linux {
        v.extend([
            flip(
                U,
                "screens",
                "Une barre sur chaque écran",
                "moniteurs multi",
                ic::DESKTOP,
                |c| &mut c.screens,
            ),
            flip(
                U,
                "desks",
                "Bureaux automatiques",
                "virtuels vide",
                ic::DESKTOP,
                |c| &mut c.desks_auto,
            ),
        ])
    }
    v.push(flip(
        U,
        "taskbar",
        if linux {
            "Remplacer la barre de KDE"
        } else {
            "Masquer la barre des tâches"
        },
        "système plasma windows",
        ic::EYE_SLASH,
        |c| &mut c.hide_taskbar,
    ));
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
    /// Chaque choix proposé fait ce qu'il dit, dans tous les styles, et se voit coché ensuite.
    #[test]
    fn chaque_choix_tient_parole() {
        for (style, name, _) in Style::ALL {
            let mut c = Config::default();
            c.wear(style);
            let ids: Vec<&str> = all(&c).iter().map(|k| k.id).collect();
            let mut one = ids.clone();
            one.sort();
            one.dedup();
            assert_eq!(one.len(), ids.len(), "identifiants uniques");
            for k in all(&c) {
                assert!(
                    k.ways.iter().filter(|w| w.on).count() <= 1,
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
                    assert!(after.ways[i].on, "{name}, {} : {}", k.title, w.name)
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
