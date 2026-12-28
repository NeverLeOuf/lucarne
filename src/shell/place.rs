//! Le placement : ce que chaque îlot demande entre, une place pour chacun sort. Rien ici ne dessine ni ne lit l'état.
//!
//! Les hauteurs se comptent depuis le bord où vit l'îlot, en haut comme en bas ; `on_screen` est la seule à les convertir.
use super::{M, pill::WIDE};
use egui::{Rect, pos2};

/// D'une place comptée depuis son bord à sa place sur l'écran, haut de `h`.
pub(super) fn on_screen(r: Rect, low: bool, h: f32) -> Rect {
    if low {
        Rect::from_min_max(pos2(r.left(), h - r.bottom()), pos2(r.right(), h - r.top()))
    } else {
        r
    }
}

/// Écart entre deux îlots qui se partagent un bord.
const GAP: f32 = 16.0;
/// Un titre plus court que ça ne dit plus rien.
const TITLE: f32 = 56.0;
/// Ce que demandent les îlots.
#[derive(Clone, Debug, Default)]
pub(super) struct Want {
    pub icons: usize,                // applications, avec ou sans titre
    pub titled: usize,               // celles qui voudraient un titre
    pub unit: f32,                   // côté d'une icône
    pub ends: f32,                   // recherche et marges de l'îlot des applications
    pub desks: f32,                  // points des bureaux
    pub words: Vec<(f32, f32, f32)>, // mots à gauche : (largeur normale, largeur compacte, largeur de jauge)
    pub buttons: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) struct Span {
    pub x: f32,
    pub w: f32,
}
#[cfg(test)]
impl Span {
    fn end(self) -> f32 {
        self.x + self.w
    }
}
/// Mode retenu pour un mot / module : caché, compact (icône + chiffre), ou complet (avec jauge éventuelle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fit {
    Compact,
    Full { gauge: bool },
}
/// Ce qu'ils obtiennent.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan {
    pub apps: Span,
    pub meters: Span,
    pub buttons: Span,
    pub title: Option<f32>, // largeur d'une application titrée ; rien : les icônes seules
    pub words: Vec<Option<Fit>>, // rien : pas de place ; sinon compact ou complet
}

/// Mêmes demandes, mêmes places : les applications au milieu, en bas ; les mots et les boutons dans les coins, en haut. Quand la
/// place manque dans un coin cèdent, dans l'ordre : les jauges, le passage en mode compact (icône + chiffre sans jamais
/// tronquer un mot), puis les modules en partant du dernier. En bas, ce sont les titres.
pub(super) fn solve(width: f32, want: &Want) -> Plan {
    let (icons, unit, titled) = (want.icons as f32, want.unit, want.titled as f32);
    let bare = want.ends + want.desks + icons * unit + if want.icons > 0 { 6.0 } else { 0.0 };
    // Les titres se partagent la place à largeur égale. Réduits à deux lettres, les icônes seules se lisent mieux.
    let share = (width - 2.0 * M - 8.0 - bare) / titled.max(1.0) + unit;
    let title = (want.titled > 0 && share >= unit + TITLE).then(|| share.min(190.0));
    let w = bare + title.map_or(0.0, |t| (t - unit) * titled);
    // Un coin s'arrête à la plus grande largeur de l'encoche : il ne bouge pas quand elle grandit.
    let (words, mw) = fit(&want.words, (width - WIDE) / 2.0 - M - GAP);
    let bw = if want.buttons > 0.0 {
        GAP + want.buttons
    } else {
        0.0
    };
    Plan {
        apps: Span {
            x: ((width - w) / 2.0).max(M),
            w,
        },
        meters: Span { x: M, w: mw },
        buttons: Span {
            x: width - M - bw,
            w: bw,
        },
        title,
        words,
    }
}

/// Choisit d'abord les largeurs normales ; si tout ne tient pas, passe en mode compact (icône + chiffre)
/// avant d'en retirer, puis ajoute les jauges s'il reste de la place.
fn fit(words: &[(f32, f32, f32)], room: f32) -> (Vec<Option<Fit>>, f32) {
    if words.is_empty() || room <= GAP {
        return (vec![None; words.len()], 0.0);
    }
    let full_sum: f32 = GAP + words.iter().map(|(w, _, _)| *w).sum::<f32>();
    let mut x = GAP;
    let mut v: Vec<Option<Fit>> = if full_sum <= room {
        words
            .iter()
            .map(|(w, _, _)| {
                x += *w;
                Some(Fit::Full { gauge: false })
            })
            .collect()
    } else {
        // Place comptée : on garde d'abord chaque élément en mode compact, puis on élargit du premier au dernier.
        let mut kept: Vec<Option<Fit>> = words
            .iter()
            .map(|(w, c, _)| {
                let cw = c.min(*w);
                (x + cw <= room).then(|| {
                    x += cw;
                    if (cw - *w).abs() < 0.5 {
                        Fit::Full { gauge: false }
                    } else {
                        Fit::Compact
                    }
                })
            })
            .collect();
        for (slot, (w, c, _)) in kept.iter_mut().zip(words) {
            if matches!(slot, Some(Fit::Compact)) {
                let extra = (*w - c.min(*w)).max(0.0);
                if x + extra <= room {
                    x += extra;
                    *slot = Some(Fit::Full { gauge: false });
                }
            }
        }
        kept
    };
    if v.iter().all(Option::is_none) {
        return (v, 0.0);
    }
    for (kept, (_, _, g)) in v.iter_mut().zip(words) {
        if let Some(Fit::Full { gauge }) = kept
            && *g > 0.0
            && x + g <= room
        {
            x += g;
            *gauge = true;
        }
    }
    (v, x)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn want() -> Want {
        Want {
            icons: 9,
            titled: 6,
            unit: 34.0,
            ends: 36.0,
            desks: 50.0,
            words: vec![(80.0, 52.0, 34.0), (80.0, 52.0, 20.0), (90.0, 56.0, 0.0)],
            buttons: 200.0,
        }
    }
    /// Dès que les icônes seules tiennent, rien ne se chevauche et rien ne sort de l'écran.
    #[test]
    fn rien_ne_se_chevauche() {
        for width in 1260..4000 {
            let width = width as f32;
            let p = solve(width, &want());
            let pill = Span {
                x: (width - WIDE) / 2.0,
                w: WIDE,
            };
            assert!(
                p.meters.end() <= pill.x && pill.end() <= p.buttons.x,
                "{p:?}"
            );
            for s in [p.apps, p.meters, p.buttons] {
                assert!(s.x >= M - 0.01 && s.end() <= width - M + 0.01, "{p:?}");
            }
        }
    }
    /// En rétrécissant, une jauge part avant une mesure ; en bas, les titres laissent la place aux icônes.
    #[test]
    fn ordre_des_sacrifices() {
        let (mut gauge, mut word, mut title) = (0, 0, 0);
        for width in (500..4000).rev() {
            let p = solve(width as f32, &want());
            if gauge == 0 && matches!(p.words[1], Some(Fit::Full { gauge: false } | Fit::Compact)) {
                gauge = width
            }
            if word == 0 && p.words[2].is_none() {
                word = width
            }
            if title == 0 && p.title.is_none() {
                title = width
            }
        }
        assert!(
            gauge > word && word > 0 && title > 0,
            "{gauge} {word} {title}"
        );
    }
    #[test]
    fn bas_de_l_ecran() {
        let r = Rect::from_min_max(pos2(10.0, 6.0), pos2(50.0, 42.0));
        assert_eq!(on_screen(r, false, 800.0), r);
        assert_eq!(
            on_screen(r, true, 800.0),
            Rect::from_min_max(pos2(10.0, 758.0), pos2(50.0, 794.0))
        );
        assert_eq!(on_screen(on_screen(r, true, 800.0), true, 800.0), r);
    }
}
