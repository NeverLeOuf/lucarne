//! Le verre liquide : ce qui est derrière un îlot, ravivé, flouté et vraiment dévié sur ses bords.
//!
//! Le compositeur ne donne à une application que le flou de ce qu'elle recouvre, jamais l'image elle-même : la
//! dévier est impossible. Le fond d'écran, lui, est connu. Tant qu'aucune fenêtre n'est derrière, l'îlot le dessine
//! donc lui-même, au bon endroit, à travers une lentille ; dès qu'une fenêtre passe dessous, le flou vivant revient.
//! Recette (couleurs ravivées, teinte en dégradé, ombre en deux couches) inspirée de Smooth ; aucun code repris.
use egui::*;
use std::{path::Path, sync::Arc};

/// Le fond d'écran, prêt pour le verre : presque net pour les bords, très flou pour le milieu.
pub struct Wall {
    crisp: ColorImage,
    soft: ColorImage,
    pub luma: f32,
}
impl std::fmt::Debug for Wall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Wall({:.2})", self.luma)
    }
}
impl Wall {
    pub fn load(p: &Path) -> Option<Arc<Wall>> {
        let i = image::ImageReader::open(p)
            .ok()?
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?;
        Some(Arc::new(Wall::new(&i.thumbnail(960, 960).to_rgb8())))
    }
    #[cfg(test)]
    pub fn test() -> Arc<Wall> {
        Arc::new(Wall::new(&image::RgbImage::from_pixel(
            64,
            36,
            image::Rgb([60, 90, 160]),
        )))
    }
    fn new(i: &image::RgbImage) -> Wall {
        // Le flou ternit les couleurs : on leur rend de la vie.
        let mut i = i.clone();
        let mut sum = 0.0;
        for p in i.pixels_mut() {
            let [r, g, b] = p.0.map(f32::from);
            let l = 0.299 * r + 0.587 * g + 0.114 * b;
            sum += l;
            p.0 = [r, g, b].map(|c| (l + (c - l) * 1.45).clamp(0.0, 255.0) as u8);
        }
        let luma = sum / 255.0 / (i.width() * i.height()).max(1) as f32;
        let small = image::imageops::thumbnail(&i, (i.width() / 4).max(1), (i.height() / 4).max(1));
        let rgb = |i: &image::RgbImage| {
            ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw())
        };
        Wall {
            crisp: rgb(&image::imageops::blur(&i, 1.6)),
            soft: rgb(&image::imageops::blur(&small, 7.0)),
            luma,
        }
    }
}

/// Les images du fond, côté carte graphique.
#[derive(Default)]
pub struct Glass {
    of: Option<Arc<Wall>>,
    tex: Option<[TextureHandle; 2]>,
    aspect: f32,
}
impl Glass {
    pub fn sync(&mut self, ctx: &Context, w: &Option<Arc<Wall>>) {
        let same = match (&self.of, w) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.of = w.clone();
        self.tex = w.as_ref().map(|w| {
            [
                ctx.load_texture("verre-net", w.crisp.clone(), TextureOptions::LINEAR),
                ctx.load_texture("verre-flou", w.soft.clone(), TextureOptions::LINEAR),
            ]
        });
        self.aspect = w.as_ref().map_or(1.0, |w| {
            w.crisp.width() as f32 / w.crisp.height().max(1) as f32
        });
    }
    /// Les deux arrondis qui soudent l'encoche au bord de l'écran.
    pub fn ears(&self, p: &Painter, r: Rect, screen: Rect, a: f32, low: bool) {
        let Some([_, soft]) = &self.tex else { return };
        const E: f32 = crate::shell::EAR;
        let (map, c) = (
            Map::new(screen, self.aspect),
            Color32::from_white_alpha((a * 255.0) as u8),
        );
        let (edge, s) = if low {
            (r.bottom(), -1.0)
        } else {
            (r.top(), 1.0)
        };
        for (x, d) in [(r.left(), -1.0), (r.right(), 1.0)] {
            let o = pos2(x + d * E, edge + s * E);
            let mut m = Mesh::with_texture(soft.id());
            for q in std::iter::once(pos2(x, edge)).chain((0..=10).map(|i| {
                let a = i as f32 / 10.0 * std::f32::consts::FRAC_PI_2;
                o + vec2(-d * a.cos(), -s * a.sin()) * E
            })) {
                m.vertices.push(epaint::Vertex {
                    pos: q,
                    uv: map.uv(q),
                    color: c,
                })
            }
            for i in 1..11 {
                m.add_triangle(0, i, i + 1)
            }
            p.add(m);
        }
    }
    pub fn ready(&self) -> bool {
        self.tex.is_some()
    }
    /// Pose le fond d'écran, vu à travers la lentille. `screen` : l'écran entier, dans les coordonnées de `r`.
    pub fn paint(&self, p: &Painter, r: Rect, radius: f32, screen: Rect, a: f32) {
        let Some([crisp, soft]) = &self.tex else {
            return;
        };
        if a <= 0.0 || !(r.width() > 2.0 && r.height() > 2.0) {
            return;
        }
        let map = Map::new(screen, self.aspect);
        p.add(lens(soft.id(), r, radius, &map, |_| a, true));
        // Le bord laisse voir plus net que le milieu, où l'on lit.
        p.add(lens(
            crisp.id(),
            r,
            radius,
            &map,
            |k| a * (1.0 - k).powf(0.8),
            false,
        ));
    }
}

/// Où tombe un point de l'écran dans l'image, mise à l'échelle et rognée comme le fait le bureau.
struct Map {
    min: Pos2,
    size: Vec2,
}
impl Map {
    fn new(s: Rect, aspect: f32) -> Map {
        let k = if s.width() / s.height().max(1.0) > aspect {
            vec2(s.width(), s.width() / aspect)
        } else {
            vec2(s.height() * aspect, s.height())
        };
        Map {
            min: s.center() - k / 2.0,
            size: k,
        }
    }
    fn uv(&self, q: Pos2) -> Pos2 {
        pos2(
            (q.x - self.min.x) / self.size.x,
            (q.y - self.min.y) / self.size.y,
        )
    }
}
/// Largeur du biseau : large sur un panneau, à l'écart des mots sur une barre.
pub fn bevel(r: Rect) -> f32 {
    (r.size().min_elem() * 0.30).min(20.0)
}
const CORNER: usize = 10;
/// Contour arrondi, toujours avec le même nombre de points ; chacun vient avec la direction du dedans.
fn contour(r: Rect, radius: f32, inset: f32) -> impl Iterator<Item = (Pos2, Vec2)> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    // Au-delà du rayon, un coin rétréci n'est plus rond mais garde sa place.
    let c = r.shrink(radius.max(inset));
    let k = (radius - inset).max(0.0);
    [
        (c.right_bottom(), 0.0f32),
        (c.left_bottom(), 90.0),
        (c.left_top(), 180.0),
        (c.right_top(), 270.0),
    ]
    .into_iter()
    .flat_map(move |(o, a)| {
        (0..=CORNER).map(move |n| {
            let d = Vec2::angled((a + n as f32 * 90.0 / CORNER as f32).to_radians());
            (o + d * k, -d)
        })
    })
}
/// `alpha` reçoit 0 au bord, 1 là où la lentille devient plate. `fill` : le milieu aussi.
fn lens(
    tex: TextureId,
    r: Rect,
    radius: f32,
    map: &Map,
    alpha: impl Fn(f32) -> f32,
    fill: bool,
) -> Mesh {
    let d = bevel(r);
    let mut m = Mesh::with_texture(tex);
    let n = 4 * (CORNER as u32 + 1);
    // Le premier anneau, transparent, adoucit le contour.
    const RINGS: [f32; 9] = [-0.03, 0.03, 0.10, 0.20, 0.32, 0.46, 0.62, 0.80, 1.0];
    for (i, k) in RINGS.into_iter().enumerate() {
        let c = Color32::from_white_alpha((if i == 0 { 0.0 } else { alpha(k) } * 255.0) as u8);
        // Une goutte : la lumière plie fort au bord, plus du tout au milieu.
        let bend = d * 1.15 * (1.0 - k.max(0.0)).powi(2);
        let inset = if i < 2 { (i as f32 - 0.5) * 0.9 } else { d * k };
        for (q, inn) in contour(r, radius, inset) {
            m.vertices.push(epaint::Vertex {
                pos: q,
                uv: map.uv(q + inn * bend),
                color: c,
            });
        }
    }
    for ring in 0..RINGS.len() as u32 - 1 {
        for e in 0..n {
            let (a, b) = (ring * n + e, ring * n + (e + 1) % n);
            m.add_triangle(a, b, b + n);
            m.add_triangle(a, b + n, a + n);
        }
    }
    if fill {
        let first = (RINGS.len() as u32 - 1) * n;
        for e in 1..n - 1 {
            m.add_triangle(first, first + e, first + e + 1)
        }
    }
    m
}
/// Une teinte qui s'assombrit vers le bas et s'éclaircit au bord : la tranche du verre reste limpide.
pub fn tint(p: &Painter, r: Rect, radius: f32, c: Color32) {
    if !(r.width() > 2.0 && r.height() > 2.0) {
        return;
    }
    let mut m = lens(
        TextureId::default(),
        r,
        radius,
        &Map::new(r, 1.0),
        |k| 0.62 + 0.38 * k.min(1.0),
        true,
    );
    for v in &mut m.vertices {
        let down = ((v.pos.y - r.top()) / r.height()).clamp(0.0, 1.0);
        v.uv = epaint::WHITE_UV;
        v.color = c.gamma_multiply((v.color.a() as f32 / 255.0 * (0.94 + 0.08 * down)).min(1.0));
    }
    p.add(m);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lentille() {
        let (screen, r) = (
            Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0)),
            Rect::from_min_size(pos2(500.0, 10.0), vec2(300.0, 48.0)),
        );
        for (r, radius) in [
            (r, 24.0),
            (r.expand(200.0), 28.0),
            (Rect::from_center_size(r.center(), vec2(20.0, 14.0)), 24.0),
        ] {
            let map = Map::new(screen, 1.5);
            let m = lens(TextureId::default(), r, radius, &map, |_| 1.0, true);
            assert!(m.is_valid());
            for v in &m.vertices {
                assert!(
                    v.pos.is_finite() && r.expand(1.0).contains(v.pos),
                    "la lentille reste dans l'îlot"
                );
                // Sur les bords, on voit plus loin vers le dedans ; jamais hors de l'îlot.
                let seen = map.min + v.uv.to_vec2() * map.size;
                assert!(r.expand(1.0).contains(seen), "{seen:?} hors de {r:?}");
            }
            // Au milieu, rien n'est dévié : le fond d'écran se raccorde à celui du bureau.
            let v = m.vertices.last().unwrap();
            assert!((map.uv(v.pos) - v.uv).length() < 1e-4);
        }
    }
    #[test]
    fn image_rognee_comme_le_bureau() {
        let s = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        for a in [0.5, 1.0, 16.0 / 9.0, 3.0] {
            let m = Map::new(s, a);
            let (min, max) = (m.uv(s.min), m.uv(s.max));
            assert!(
                min.x >= -1e-4 && min.y >= -1e-4 && max.x <= 1.0001 && max.y <= 1.0001,
                "l'écran est couvert"
            );
            assert!(
                (m.uv(s.center()) - pos2(0.5, 0.5)).length() < 1e-4
                    && (m.size.x / m.size.y - a).abs() < 1e-3
            );
        }
    }
    #[test]
    fn couleurs_ravivees() {
        let w = Wall::new(&image::RgbImage::from_pixel(
            64,
            40,
            image::Rgb([200, 120, 100]),
        ));
        let c = w.soft.as_raw()[0..3].to_vec();
        assert!(c[0] > 210 && c[2] < 90, "{c:?}");
        assert!((w.luma - 0.55).abs() < 0.05);
    }
}
