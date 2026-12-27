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

/// Écart entre deux verres d'un même îlot.
pub(super) const SPLIT: f32 = 8.0;
/// Écart entre deux îlots qui se partagent un bord.
const GAP: f32 = 16.0;
/// Un titre plus court que ça ne dit plus rien.
const TITLE: f32 = 56.0;
/// Largeur d'une icône de notification.
pub(super) const TRAY: f32 = 27.0;
pub(super) const TRAY_MAX: usize = 10;
pub(super) fn tray_width(n: usize) -> f32 {
    if n > 0 { n as f32 * TRAY + 14.0 } else { 0.0 }
}

/// La ligne à remplir : largeur de l'écran et disposition choisie.
#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    pub width: f32,
    pub split: bool,       // l'encoche a son bord à elle
    pub center: bool,      // applications au milieu, si l'encoche leur laisse le bord
    pub meters_top: bool,  // mesures dans le coin gauche, près de l'encoche
    pub buttons_top: bool, // boutons dans le coin droit, près de l'encoche
}
/// Ce que demandent les îlots.
#[derive(Clone, Debug, Default)]
pub(super) struct Want {
    pub icons: usize,           // applications, avec ou sans titre
    pub titled: usize,          // celles qui voudraient un titre
    pub unit: f32,              // côté d'une icône
    pub ends: f32,              // recherche et marges de l'îlot des applications
    pub desks: f32,             // points des bureaux
    pub words: Vec<(f32, f32)>, // mots des mesures, du plus utile au moins utile, et leur jauge
    pub buttons: Option<f32>,   // rien : ils vivent dans l'encoche
    pub lean: f32,              // les mêmes sans leurs chiffres, si un widget manque de place
    pub first: Option<usize>,   // widget de droite servi avant les autres
    pub tray: usize,            // icônes de notification présentes
    pub left: Vec<(f32, f32)>,  // widgets à gauche de l'encoche, dans l'ordre : au large, et serrés
    pub right: Vec<(f32, f32)>, // et à droite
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
    pub title: Option<f32>, // largeur d'une application titrée ; rien : les icônes seules
    pub words: Vec<Option<bool>>, // rien : pas de place ; sinon, avec sa jauge ou sans
    pub tray: usize,        // icônes de notification qui tiennent
    pub left: Vec<f32>,     // largeur de chaque widget ; zéro : pas de place
    pub right: Vec<f32>,
    pub lean: bool, // les boutons laissent leurs chiffres
}

/// Mêmes demandes, mêmes places. Quand la place manque cèdent, dans l'ordre : les jauges, les mesures en partant de la
/// dernière, puis les titres. La recherche, les applications et les boutons choisis ne cèdent jamais. Un widget prend ce que
/// son côté laisse, avant les icônes de notification, qui se retrouvent dans l'encoche.
pub(super) fn solve(row: Row, want: &Want) -> Plan {
    let (icons, unit) = (want.icons as f32, want.unit);
    // Un coin près de l'encoche s'arrête à sa plus grande largeur : il ne bouge pas quand elle grandit.
    let corner = (row.width - WIDE) / 2.0 - M - GAP;
    let around = want.ends + want.desks;
    let bare = around + icons * unit + if want.icons > 0 { 6.0 } else { 0.0 };

    // Les boutons d'abord. Les icônes de notification prennent ce qui reste : jusqu'à l'encoche, ou jusqu'aux applications.
    let room = if row.buttons_top || !row.split {
        corner
    } else {
        row.width - 2.0 * M - GAP - bare
    };
    let glass = |w: f32| if w > 0.0 { GAP + w } else { 0.0 };
    let mut buttons = want.buttons;
    let mut base = glass(buttons.unwrap_or(0.0));
    let (mut right, mut rw) = beside_of(base, &want.right, room, want.first);
    let lean = want.lean > 0.0 && buttons.is_some_and(|b| b > want.lean) && right.contains(&0.0);
    if lean {
        buttons = Some(want.lean);
        base = glass(want.lean);
        (right, rw) = beside_of(base, &want.right, room, want.first);
    }
    let (tray, bw) = match buttons {
        None => (TRAY_MAX, rw),
        Some(b) => {
            let taken = rw - base + b;
            let tray = ((room - taken - 30.0) / TRAY).clamp(0.0, TRAY_MAX as f32) as usize;
            let icons = tray_width(tray.min(want.tray));
            // Des icônes seules demandent leur propre verre.
            let own = if b == 0.0 && icons > 0.0 {
                GAP + if rw > 0.0 { SPLIT } else { 0.0 }
            } else {
                0.0
            };
            (tray, rw + icons + own)
        }
    };
    let beside = if row.buttons_top || bw == 0.0 {
        0.0
    } else {
        bw + GAP
    };
    let mid = row.split && row.center;
    // La place des applications : jusqu'à l'encoche, ou toute la largeur quand elles ont le bord pour elles.
    let room = if row.split {
        row.width - 2.0 * M - beside
    } else {
        (row.width - WIDE) / 2.0 - M
    };
    // Au centre, sauf si les mesures à gauche ou les boutons à droite n'en laissent pas la place.
    let centered = |w: f32, from: f32| {
        ((row.width - w) / 2.0)
            .min(row.width - M - beside - w)
            .max(from)
    };
    // Les titres se partagent la place à largeur égale. Réduits à deux lettres, les icônes seules se lisent mieux.
    let share = |meters: f32, n: f32| (room - 8.0 - meters - around - 6.0 - (icons - n) * unit) / n;
    let titled = if want.titled > 0 && share(0.0, want.titled as f32) >= unit + TITLE {
        want.titled as f32
    } else {
        0.0
    };

    // Les titres passent avant les mesures : elles prennent ce qu'ils laissent.
    let base = bare + titled * TITLE;
    let room_left = if row.meters_top {
        corner
    } else if mid {
        centered(base, M) - M - GAP
    } else {
        room - base - GAP
    };
    let (words, mw) = fit(&want.words, room_left);
    let (left, mw) = beside_of(mw, &want.left, room_left, None);
    let taken = if row.meters_top || mw == 0.0 {
        0.0
    } else {
        mw + GAP
    };
    let title = (titled > 0.0)
        .then(|| share(taken, titled).min(if row.split { 190.0 } else { 168.0 }))
        .map(|w| if w < unit + 30.0 { unit } else { w });

    let w = bare + title.map_or(0.0, |t| (t - unit) * titled);
    let apps = Span {
        x: if mid { centered(w, M + taken) } else { M },
        w,
    };
    let meters = Span {
        x: if mid || row.meters_top {
            M
        } else {
            apps.x + apps.w + 8.0
        },
        w: mw,
    };
    Plan {
        apps,
        meters,
        buttons: Span {
            x: row.width - M - bw,
            w: bw,
        },
        title,
        words,
        tray,
        left,
        right,
        lean,
    }
}

/// Ajoute à un îlot large de `x` les widgets qui tiennent, chacun dans son verre. D'abord serrés, pour qu'il y en ait le plus
/// possible ; puis les premiers prennent leurs aises dans ce qui reste. Un trop large laisse sa chance au suivant.
/// `first` passe avant les autres.
fn beside_of(
    mut x: f32,
    widgets: &[(f32, f32)],
    room: f32,
    first: Option<usize>,
) -> (Vec<f32>, f32) {
    let mut v = vec![0.0; widgets.len()];
    let rest = (0..widgets.len()).filter(|i| Some(*i) != first);
    for i in first.into_iter().chain(rest) {
        let Some(&(_, small)) = widgets.get(i) else {
            continue;
        };
        let to = x + small + if x > 0.0 { SPLIT } else { 0.0 };
        if to <= room {
            (x, v[i]) = (to, small)
        }
    }
    for (w, &(full, small)) in v.iter_mut().zip(widgets) {
        if *w > 0.0 && x + full - small <= room {
            x += full - small;
            *w = full
        }
    }
    (v, x)
}
/// Garde les premiers mots qui tiennent, puis les jauges dans la place qui reste : aucun mot n'y perd la sienne.
fn fit(words: &[(f32, f32)], room: f32) -> (Vec<Option<bool>>, f32) {
    let mut x = GAP;
    let mut v: Vec<Option<bool>> = words
        .iter()
        .map(|(w, _)| {
            (x + w <= room).then(|| {
                x += w;
                false
            })
        })
        .collect();
    if v.iter().all(Option::is_none) {
        return (v, 0.0);
    }
    for (kept, (_, g)) in v.iter_mut().zip(words) {
        if let Some(k) = kept
            && *g > 0.0
            && x + g <= room
        {
            x += g;
            *k = true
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
            words: vec![(80.0, 34.0), (80.0, 20.0), (90.0, 0.0)],
            buttons: Some(200.0),
            tray: 4,
            lean: 120.0,
            first: None,
            left: vec![],
            right: vec![],
        }
    }
    fn rows(width: f32) -> impl Iterator<Item = Row> {
        (0..16).map(move |k| Row {
            width,
            split: k & 1 > 0,
            center: k & 2 > 0,
            meters_top: k & 5 == 5,
            buttons_top: k & 9 == 9,
        })
    }

    /// Dès que les icônes seules tiennent, rien ne se chevauche et rien ne sort de l'écran, dans toute disposition.
    #[test]
    fn rien_ne_se_chevauche() {
        for width in (1260..4000).step_by(7) {
            for (row, want) in rows(width as f32).flat_map(|r| {
                let widgets = Want {
                    left: vec![(170.0, 100.0), (90.0, 90.0), (150.0, 60.0), (60.0, 60.0)],
                    right: vec![(230.0, 180.0), (120.0, 120.0)],
                    ..want()
                };
                let alone = Want {
                    buttons: Some(0.0),
                    ..widgets.clone()
                };
                let hidden = Want {
                    buttons: None,
                    ..widgets.clone()
                };
                [want(), widgets, alone, hidden].map(|w| (r, w))
            }) {
                let p = solve(row, &want);
                // Les îlots d'un même bord, encoche comprise.
                let pill = Span {
                    x: (row.width - WIDE) / 2.0,
                    w: WIDE,
                };
                let (mut top, mut low) = (vec![pill], vec![]);
                if row.split {
                    low.push(p.apps)
                } else {
                    top.push(p.apps)
                }
                if row.split && !row.meters_top {
                    low.push(p.meters)
                } else {
                    top.push(p.meters)
                }
                if row.split && !row.buttons_top {
                    low.push(p.buttons)
                } else {
                    top.push(p.buttons)
                }
                for mut v in [top, low] {
                    v.retain(|s| s.w > 0.0);
                    v.sort_by(|a, b| a.x.total_cmp(&b.x));
                    assert!(
                        v.windows(2).all(|s| s[0].end() <= s[1].x + 0.01),
                        "{row:?} : {v:?}"
                    );
                    assert!(
                        v.iter()
                            .all(|s| s.x >= M - 0.01 && s.end() <= row.width - M + 0.01),
                        "{row:?} : {v:?}"
                    );
                }
            }
        }
    }
    /// En rétrécissant, une jauge part avant une mesure, et une mesure avant les titres.
    #[test]
    fn ordre_des_sacrifices() {
        let (mut gauge, mut word, mut title) = (0, 0, 0);
        for width in (900..4000).rev() {
            let p = solve(
                Row {
                    width: width as f32,
                    split: false,
                    center: false,
                    meters_top: false,
                    buttons_top: false,
                },
                &want(),
            );
            if gauge == 0 && p.words[1] == Some(false) {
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
            gauge > word && word > title && title > 0,
            "jauge {gauge}, mesure {word}, titres {title}"
        );
    }
    /// Les widgets se serrent avant de disparaître, le dernier d'abord.
    #[test]
    fn widgets_serres_avant_de_partir() {
        let all = [(100.0, 60.0), (100.0, 60.0), (80.0, 80.0)];
        for (room, want) in [
            (296.0, [100.0, 100.0, 80.0]),
            (295.0, [100.0, 60.0, 80.0]),
            (216.0, [60.0, 60.0, 80.0]),
            (215.0, [100.0, 100.0, 0.0]),
            (50.0, [0.0; 3]),
        ] {
            let (v, x) = beside_of(0.0, &all, room, None);
            assert_eq!(v, want, "{room}");
            assert!(x <= room);
        }
        // Celui de droite qui remplace des boutons passe avant ses voisins.
        assert_eq!(beside_of(0.0, &all, 80.0, Some(2)).0, [0.0, 0.0, 80.0]);
        // Les chiffres des boutons s'effacent avant un widget.
        let row = |width| Row {
            width,
            split: true,
            center: true,
            meters_top: true,
            buttons_top: true,
        };
        let one = Want {
            right: vec![(84.0, 84.0)],
            ..want()
        };
        let (wide, tight) = (solve(row(1200.0), &one), solve(row(1090.0), &one));
        assert!(!wide.lean && tight.lean && tight.right == [84.0]);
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
