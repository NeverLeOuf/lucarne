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
/// Une case plus petite que ça ne se vise plus.
const SMALL: f32 = 34.0;
/// Ce que demandent les îlots.
#[derive(Clone, Debug, Default)]
pub(super) struct Want {
    pub icons: usize,           // applications
    pub unit: f32,              // côté d'une case
    pub ends: f32,              // recherche et marges de l'îlot des applications
    pub desks: f32,             // points des bureaux
    pub words: Vec<(f32, f32)>, // mots à gauche : (largeur normale, la plus petite qui se lise encore)
    pub buttons: f32,
    pub soft: [f32; 2], // dans `buttons`, ce qui s'efface si la place manque : d'abord le premier
    pub tray: f32, // dans `buttons`, les icônes d'arrière-plan, qui se serrent avant de pousser l'encoche
    pub pill: f32, // l'encoche
    pub single: bool, // tout sur la même ligne : applications à gauche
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
/// Ce qu'ils obtiennent.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan {
    pub apps: Span,
    pub meters: Span,
    pub buttons: Span,
    pub pill: Span,
    pub unit: f32,               // côté d'une case, réduit si la place manque
    pub words: Vec<Option<f32>>, // largeur obtenue ; rien : pas de place
}

/// Ce qui reste à l'encoche entre ses voisins, les icônes serrées au plus. Ne dépend pas de ce qu'elle demande : sinon elle et
/// les icônes se céderaient la place à tour de rôle.
pub(super) fn pill_room(width: f32, want: &Want) -> f32 {
    if !want.single {
        return f32::INFINITY;
    }
    let bare = want.ends + want.desks + if want.icons > 0 { 6.0 } else { 0.0 };
    let bw = if want.buttons > 0.0 {
        GAP + want.buttons
    } else {
        0.0
    };
    let left = width - 2.0 * M - bw - 2.0 * GAP - bare - want.icons as f32 * SMALL.min(want.unit);
    left.max(72.0)
}
/// Sous cette place, l'encoche ne dirait plus grand-chose : météo et effort la lui laissent.
const TALK: f32 = 240.0;
/// Retire de la demande ce qui peut s'effacer, et dit combien l'a été.
pub(super) fn yield_soft(width: f32, want: &mut Want) -> usize {
    let mut gone = 0;
    for w in std::mem::take(&mut want.soft) {
        if pill_room(width, want) >= TALK {
            break;
        }
        want.buttons -= w;
        gone += 1
    }
    // Puis les icônes d'arrière-plan se serrent, une à une, tant que l'encoche n'a plus sa place.
    while want.tray > 32.0 && overlaps(width, want) {
        want.tray -= 32.0;
        want.buttons -= 32.0;
    }
    gone
}
/// L'encoche et l'îlot d'état se marchent dessus.
fn overlaps(width: f32, want: &Want) -> bool {
    let mut w = want.clone();
    w.pill = if w.single {
        pill_room(width, &w).min(WIDE)
    } else {
        w.pill.max(72.0)
    };
    let p = solve(width, &w);
    p.pill.x + p.pill.w > p.buttons.x + 0.01
        || (!w.single && p.meters.x + p.meters.w > p.pill.x + 0.01)
}
/// Mêmes demandes, mêmes places. L'encoche est au milieu de l'écran, les mots et les boutons dans les coins ; les
/// applications au milieu de leur propre bord, ou à gauche quand il n'y a qu'une barre : la première ne bouge alors jamais.
pub(super) fn solve(width: f32, want: &Want) -> Plan {
    let icons = want.icons as f32;
    let bare = want.ends + want.desks + if want.icons > 0 { 6.0 } else { 0.0 };
    let bw = if want.buttons > 0.0 {
        GAP + want.buttons
    } else {
        0.0
    };
    // Un coin s'arrête à la plus grande largeur de l'encoche : il ne bouge pas quand elle grandit.
    let corner = (width - WIDE) / 2.0 - M - GAP;
    let room = if want.single {
        // Beaucoup d'applications : elles se serrent avant de pousser l'encoche.
        width - 2.0 * M - bw - 2.0 * GAP - want.pill
    } else {
        width - 2.0 * M
    };
    let tight = if want.single { corner.min(room) } else { room };
    let unit = ((tight - bare) / icons.max(1.0)).clamp(SMALL.min(want.unit), want.unit);
    let w = bare + icons * unit;
    let x = if want.single {
        M
    } else {
        ((width - w) / 2.0).max(M)
    };
    let mid = (width - want.pill) / 2.0;
    let pill = if want.single {
        // Vraiment trop : elle se décale, puis se réduit, mais ne passe jamais sur une icône.
        let (from, to) = (x + w + GAP, width - M - bw - GAP);
        let pw = want.pill.min((to - from).max(72.0));
        Span {
            x: mid.max(from).min((to - pw).max(from)),
            w: pw,
        }
    } else {
        Span {
            x: mid,
            w: want.pill,
        }
    };
    let (words, mw) = fit(&want.words, corner);
    Plan {
        apps: Span { x, w },
        meters: Span { x: M, w: mw },
        buttons: Span {
            x: width - M - bw,
            w: bw,
        },
        pill,
        unit,
        words,
    }
}

/// Chacun d'abord au plus court, en laissant tomber ceux de la fin ; puis on élargit du premier au dernier.
fn fit(words: &[(f32, f32)], room: f32) -> (Vec<Option<f32>>, f32) {
    let mut x = GAP;
    let mut full = false;
    let mut v: Vec<Option<f32>> = words
        .iter()
        .map(|(w, c)| {
            let c = c.min(*w);
            full |= x + c > room;
            (!full).then(|| {
                x += c;
                c
            })
        })
        .collect();
    if v.iter().all(Option::is_none) {
        return (v, 0.0);
    }
    for (got, (w, _)) in v.iter_mut().zip(words) {
        if let Some(c) = got {
            let more = (w - *c).clamp(0.0, (room - x).max(0.0));
            x += more;
            *c += more
        }
    }
    (v, x)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn want(single: bool, icons: usize) -> Want {
        Want {
            icons,
            unit: 46.0,
            ends: 48.0,
            desks: 50.0,
            words: vec![(120.0, 80.0), (70.0, 70.0), (80.0, 80.0)],
            buttons: 200.0,
            soft: [0.0; 2],
            tray: 0.0,
            pill: 300.0,
            single,
        }
    }
    /// Dès que les icônes tiennent, rien ne se chevauche et rien ne sort de l'écran.
    #[test]
    fn rien_ne_se_chevauche() {
        for (single, icons, from) in [(false, 9, 1000), (true, 7, 1138), (true, 14, 1300)] {
            for width in from..4000 {
                let width = width as f32;
                let p = solve(width, &want(single, icons));
                assert!(p.pill.end() <= p.buttons.x, "{width} {p:?}");
                let left = if single { p.apps } else { p.meters };
                assert!(left.end() <= p.pill.x, "{width} {p:?}");
                for s in [p.apps, p.meters, p.buttons, p.pill] {
                    assert!(s.x >= M - 0.01 && s.end() <= width - M + 0.01, "{p:?}");
                }
            }
        }
    }
    /// Météo et effort s'effacent avant que l'encoche ne passe sur l'îlot d'état.
    #[test]
    fn petit_ecran_plein() {
        for width in 1066..2000 {
            for icons in 1..=14 {
                let width = width as f32;
                let mut w = Want {
                    buttons: 365.0,
                    soft: [60.0, 36.0],
                    ..want(true, icons)
                };
                let gone = yield_soft(width, &mut w);
                w.pill = pill_room(width, &w).min(WIDE);
                let p = solve(width, &w);
                assert!(p.pill.end() <= p.buttons.x + 0.01, "{width} {icons} {p:?}");
                assert!(p.apps.end() <= p.pill.x + 0.01, "{width} {icons} {p:?}");
                assert!(gone == 0 || icons > 7, "{width} {icons}");
            }
        }
    }
    /// Avec les îlots flottants, ouvrir une application ne déplace pas les précédentes, et l'heure reste au milieu.
    #[test]
    fn barre_unique_stable() {
        for n in 1..=9 {
            let p = solve(1600.0, &want(true, n));
            assert!(p.apps.x == M && p.unit == 46.0, "{n} : {p:?}");
            assert_eq!(p.pill.x, 650.0, "{n}");
        }
    }
    /// En rétrécissant, le nom se raccourcit avant que le dernier menu disparaisse.
    #[test]
    fn ordre_des_sacrifices() {
        let (mut short, mut gone) = (0, 0);
        for width in (500..4000).rev() {
            let p = solve(width as f32, &want(false, 9));
            if short == 0 && p.words[0].is_some_and(|w| w < 120.0) {
                short = width
            }
            if gone == 0 && p.words[2].is_none() {
                gone = width
            }
        }
        assert!(short > gone && gone > 0, "{short} {gone}");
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
