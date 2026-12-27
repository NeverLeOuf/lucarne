//! Ce qui change d'une image à l'autre. L'hôte ne montre que ces zones au compositeur, et ne lui
//! envoie rien quand l'image est la même : inutile de deviner ce qui a bougé, on le constate.
use egui::{
    ClippedPrimitive as Prim, Mesh, Rect, TextureId, TexturesDelta,
    epaint::{ImageDelta, Primitive},
};
use std::collections::HashSet;

/// Au-delà, les zones sont réunies en une seule.
const MOST: usize = 12;

#[derive(Default)]
struct Zones(Vec<Rect>);
impl Zones {
    fn add(&mut self, mut r: Rect, clip: Rect) {
        r = r.intersect(clip);
        if !(r.width() > 0.0 && r.height() > 0.0) {
            return;
        }
        // Deux zones voisines n'en font qu'une ; la réunion peut en toucher d'autres à son tour.
        while let Some(i) = self.0.iter().position(|q| q.expand(24.0).intersects(r)) {
            if self.0[i].contains_rect(r) {
                return;
            }
            r = r.union(self.0.swap_remove(i));
        }
        self.0.push(r);
        if self.0.len() > MOST {
            self.0 = vec![self.0.iter().fold(Rect::NOTHING, |a, b| a.union(*b))]
        }
    }
}

/// Zones différentes entre deux images, en points. Vide : rien n'a changé.
pub fn damage(old: &[Prim], new: &[Prim], tex: &TexturesDelta) -> Vec<Rect> {
    // La texture des polices ne fait que s'enrichir, sauf quand elle est renvoyée en entier.
    let redone: HashSet<TextureId> = tex
        .set
        .iter()
        .filter(|(id, d)| {
            **id != TextureId::default() || d.iter().any(|d: &ImageDelta| d.pos.is_none())
        })
        .map(|(id, _)| *id)
        .collect();
    let mut z = Zones::default();
    let same = |a: &Prim, b: &Prim| {
        a.clip_rect == b.clip_rect
            && match (&a.primitive, &b.primitive) {
                (Primitive::Mesh(a), Primitive::Mesh(b)) => a.texture_id == b.texture_id,
                (Primitive::Clear(a), Primitive::Clear(b)) => a == b,
                _ => false,
            }
    };
    // Un élément ajouté ou retiré au milieu ne décale pas la comparaison de ceux d'après.
    let short = old.len().min(new.len());
    let head = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(short - head)
        .take_while(|(a, b)| same(a, b))
        .count();
    let pairs = old[..head]
        .iter()
        .zip(&new[..head])
        .chain(old[old.len() - tail..].iter().zip(&new[new.len() - tail..]));
    for (a, b) in pairs {
        if let (Primitive::Mesh(m), Primitive::Mesh(n)) = (&a.primitive, &b.primitive) {
            if redone.contains(&n.texture_id) {
                whole(&mut z, a);
                whole(&mut z, b)
            } else if m != n {
                meshes(&mut z, m, n, b.clip_rect)
            }
        }
    }
    for p in old[head..old.len() - tail]
        .iter()
        .chain(&new[head..new.len() - tail])
    {
        whole(&mut z, p)
    }
    z.0
}
fn whole(z: &mut Zones, p: &Prim) {
    match &p.primitive {
        Primitive::Mesh(m) => triangles(z, m, p.clip_rect, |_| true),
        Primitive::Clear(r) => z.add(*r, p.clip_rect),
        Primitive::Callback(_) => z.add(p.clip_rect, p.clip_rect),
    }
}
/// Seuls comptent les triangles dont un sommet a changé, avant et après.
fn meshes(z: &mut Zones, a: &Mesh, b: &Mesh, clip: Rect) {
    let (la, lb) = (a.vertices.len(), b.vertices.len());
    let head = a
        .vertices
        .iter()
        .zip(&b.vertices)
        .take_while(|(x, y)| x == y)
        .count();
    let tail = a
        .vertices
        .iter()
        .rev()
        .zip(b.vertices.iter().rev())
        .take(la.min(lb) - head)
        .take_while(|(x, y)| x == y)
        .count();
    let (na, nb) = (
        |i: u32| (head..la - tail).contains(&(i as usize)),
        |i: u32| (head..lb - tail).contains(&(i as usize)),
    );
    // Les triangles jugés intacts doivent vraiment se correspondre, sinon tout est à refaire.
    let kept = |m: &Mesh, l: usize, hit: &dyn Fn(u32) -> bool| {
        m.indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|t| !t.iter().any(|i| hit(*i)))
            .flatten()
            .map(|i| {
                if (*i as usize) < head {
                    (false, *i as usize)
                } else {
                    (true, l - *i as usize)
                }
            })
            .collect::<Vec<_>>()
    };
    let all = kept(a, la, &na) != kept(b, lb, &nb);
    triangles(z, a, clip, |t| all || t.iter().any(|i| na(*i)));
    triangles(z, b, clip, |t| all || t.iter().any(|i| nb(*i)));
}
fn triangles(z: &mut Zones, m: &Mesh, clip: Rect, want: impl Fn(&[u32]) -> bool) {
    for t in m.indices.as_chunks::<3>().0.iter().filter(|t| want(*t)) {
        // Un point de marge : le lissage déborde du tracé.
        z.add(
            Rect::from_points(&[0, 1, 2].map(|i| m.vertices[t[i] as usize].pos)).expand(1.0),
            clip,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, pos2, vec2};
    fn mesh(q: &[(f32, f32, Color32)]) -> Prim {
        let mut m = Mesh::default();
        for (x, w, c) in q {
            m.add_colored_rect(Rect::from_min_size(pos2(*x, 100.0), vec2(*w, 20.0)), *c)
        }
        Prim {
            clip_rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0)),
            primitive: Primitive::Mesh(m),
        }
    }
    const A: Color32 = Color32::RED;
    const B: Color32 = Color32::BLUE;
    fn at(v: &[Rect], x: f32) -> bool {
        v.iter().any(|r| r.contains(pos2(x, 110.0)))
    }
    #[test]
    fn image_identique_rien_a_montrer() {
        let v = [mesh(&[(0.0, 50.0, A), (300.0, 50.0, A)])];
        assert!(damage(&v, &v.clone(), &Default::default()).is_empty());
    }
    #[test]
    fn seul_ce_qui_bouge_compte() {
        let old = [mesh(&[(0.0, 50.0, A), (300.0, 50.0, A), (700.0, 50.0, A)])];
        let d = damage(
            &old,
            &[mesh(&[(0.0, 50.0, A), (300.0, 50.0, B), (700.0, 50.0, A)])],
            &Default::default(),
        );
        assert!(at(&d, 320.0) && !at(&d, 20.0) && !at(&d, 720.0), "{d:?}");
        // Disparu : son ancienne place est à refaire, ses voisins non.
        let d = damage(
            &old,
            &[mesh(&[(0.0, 50.0, A), (700.0, 50.0, A)])],
            &Default::default(),
        );
        assert!(at(&d, 320.0) && !at(&d, 20.0) && !at(&d, 720.0), "{d:?}");
        // Élargi : le côté resté en place fait partie du même tracé.
        let d = damage(
            &old,
            &[mesh(&[(0.0, 50.0, A), (300.0, 90.0, A), (700.0, 50.0, A)])],
            &Default::default(),
        );
        assert!(at(&d, 380.0) && at(&d, 301.0) && !at(&d, 720.0), "{d:?}");
    }
    #[test]
    fn panneau_ajoute_puis_retire() {
        let clip = |mut p: Prim, r: f32| {
            p.clip_rect.max.x = r;
            p
        };
        let (a, b, c) = (
            clip(mesh(&[(0.0, 50.0, A)]), 900.0),
            clip(mesh(&[(300.0, 50.0, A)]), 800.0),
            clip(mesh(&[(700.0, 50.0, A)]), 750.0),
        );
        let (two, three) = ([a.clone(), c.clone()], [a, b, c]);
        for d in [
            damage(&two, &three, &Default::default()),
            damage(&three, &two, &Default::default()),
        ] {
            assert!(at(&d, 320.0) && !at(&d, 20.0) && !at(&d, 720.0), "{d:?}")
        }
    }
    #[test]
    fn image_rechargee_sous_le_meme_trace() {
        let v = |id| {
            let mut p = mesh(&[(0.0, 50.0, Color32::WHITE)]);
            if let Primitive::Mesh(m) = &mut p.primitive {
                m.texture_id = id
            }
            [p]
        };
        let id = TextureId::Managed(7);
        let mut t = TexturesDelta::default();
        t.set.entry(id).or_default().push(ImageDelta::full(
            egui::ColorImage::filled([1, 1], A),
            Default::default(),
        ));
        assert!(at(&damage(&v(id), &v(id), &t), 20.0));
        assert!(damage(&v(TextureId::Managed(8)), &v(TextureId::Managed(8)), &t).is_empty());
        t.clear();
    }
}
