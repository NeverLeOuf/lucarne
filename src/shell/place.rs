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
    pub icons: usize,                 // applications, avec ou sans titre
    pub titled: usize,                // celles qui voudraient un titre
    pub unit: f32,                    // côté d'une icône
    pub ends: f32,                    // recherche et marges de l'îlot des applications
    pub desks: f32,                   // points des bureaux
    pub words: Vec<(f32, f32, f32)>, // mots à gauche : (largeur normale, largeur compacte, largeur de jauge)
    pub right_words: Vec<(f32, f32)>, // modules à droite : (largeur normale, largeur compacte)
    pub buttons: Option<f32>,        // rien : ils vivent dans l'encoche
    pub tray: usize,                 // icônes de notification présentes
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
    pub right_words: Vec<Option<bool>>, // modules à droite : None caché, Some(false) compact, Some(true) complet
    pub tray: usize,                    // icônes de notification qui tiennent
}

/// Mêmes demandes, mêmes places. Quand la place manque cèdent, dans l'ordre : les jauges, le passage en mode
/// compact (icône + chiffre sans jamais tronquer un mot), les modules en partant du dernier, puis les titres.
pub(super) fn solve(row: Row, want: &Want) -> Plan {
    let (icons, unit) = (want.icons as f32, want.unit);
    // Un coin près de l'encoche s'arrête à sa plus grande largeur : il ne bouge pas quand elle grandit.
    let corner = (row.width - WIDE) / 2.0 - M - GAP;
    let around = want.ends + want.desks;
    let bare = around + icons * unit + if want.icons > 0 { 6.0 } else { 0.0 };

    // Les boutons d'abord, puis les modules de droite (adaptatifs), puis les icônes de notification dans la place restante.
    let (tray, right_words, bw) = match want.buttons {
        None => {
            if want.right_words.is_empty() {
                (TRAY_MAX, vec![], 0.0)
            } else {
                let room = if row.buttons_top || !row.split {
                    corner
                } else {
                    row.width - 2.0 * M - GAP - bare
                };
                let (rw, r_w) = fit_right(&want.right_words, room);
                (TRAY_MAX, rw, if r_w > 0.0 { GAP + r_w } else { 0.0 })
            }
        }
        Some(b) => {
            let room = if row.buttons_top || !row.split {
                corner
            } else {
                row.width - 2.0 * M - GAP - bare
            };
            let sep_w = if want.right_words.is_empty() {
                0.0
            } else {
                12.0
            };
            let right_room = (room - GAP - b - sep_w).max(0.0);
            let (rw, r_w) = fit_right(&want.right_words, right_room);
            let rw_used = if r_w > 0.0 { r_w + sep_w } else { 0.0 };
            let tray = ((room - b - rw_used - 30.0) / TRAY).clamp(0.0, TRAY_MAX as f32) as usize;
            let w = b + rw_used + tray_width(tray.min(want.tray));
            (tray, rw, if w == 0.0 { 0.0 } else { GAP + w })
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
    let (words, mw) = fit(
        &want.words,
        if row.meters_top {
            corner
        } else if mid {
            centered(base, M) - M - GAP
        } else {
            room - base - GAP
        },
    );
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
        right_words,
        tray,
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

/// Même logique adaptative pour les modules à droite : complet si la place le permet, sinon compact (icône + chiffre).
fn fit_right(words: &[(f32, f32)], room: f32) -> (Vec<Option<bool>>, f32) {
    if words.is_empty() || room <= 0.0 {
        return (vec![None; words.len()], 0.0);
    }
    let full_sum: f32 = words.iter().map(|(w, _)| *w).sum();
    if full_sum <= room {
        return (vec![Some(true); words.len()], full_sum);
    }
    let mut x = 0.0;
    let mut v: Vec<Option<bool>> = words
        .iter()
        .map(|(w, c)| {
            let cw = c.min(*w);
            (x + cw <= room).then(|| {
                x += cw;
                (cw - *w).abs() < 0.5
            })
        })
        .collect();
    for (slot, (w, c)) in v.iter_mut().zip(words) {
        if *slot == Some(false) {
            let extra = (*w - c.min(*w)).max(0.0);
            if x + extra <= room {
                x += extra;
                *slot = Some(true);
            }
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
            right_words: vec![(110.0, 54.0), (84.0, 48.0)],
            buttons: Some(200.0),
            tray: 4,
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
            for row in rows(width as f32) {
                let p = solve(row, &want());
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
            gauge > word && word > title && title > 0,
            "jauge {gauge}, mesure {word}, titres {title}"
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
