//! Casques et écouteurs Bluetooth : qui est là, et le son qui les suit. Le système les annonce (src/sys/headset_*.rs) ;
//! ici, on décide seulement de la sortie à choisir.
use crate::state::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[cfg_attr(windows, allow(dead_code))] // Windows ne donne qu'un niveau par appareil
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Left,
    Right,
    Case,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Headset {
    pub id: String, // adresse, écrite AA_BB_CC_DD_EE_FF
    pub name: String,
    pub speaker: bool, // enceinte plutôt que casque
    pub level: Option<u8>,
    pub parts: Vec<(Part, u8)>, // chaque écouteur et le boîtier, si l'appareil les détaille
    pub out: Option<String>,    // sa sortie, quand le système la relie lui-même à l'appareil
}
impl Headset {
    /// Ce qu'il reste : l'écouteur le plus bas s'arrêtera le premier, et le boîtier ne joue pas de son.
    pub fn left(&self) -> Option<u8> {
        self.parts
            .iter()
            .filter(|p| p.0 != Part::Case)
            .map(|p| p.1)
            .min()
            .or(self.level)
    }
    /// Sous Linux, l'adresse est dans le nom de la sortie, avec des « : » ou des « _ ».
    pub fn owns(&self, out: &str) -> bool {
        match &self.out {
            Some(o) => o == out,
            None => !self.id.is_empty() && out.replace(':', "_").contains(&self.id),
        }
    }
}

/// Une sortie : identifiant, nom, en cours. Comme dans `Data::outputs`.
type Out = (String, String, bool);
/// La sortie qu'on a changée pour un casque.
struct Taken {
    dev: String,
    back: Option<String>,
    held: bool, // le son y est vraiment passé
}
/// Le son passe sur le casque qui arrive, et revient d'où il venait quand il s'en va. Un choix fait à la main l'emporte.
#[derive(Default)]
struct Turn {
    known: Option<Vec<String>>,
    waiting: Option<(String, Instant)>, // connecté, mais sa sortie n'est pas encore là
    taken: Option<Taken>,
    last: Option<String>, // la sortie d'avant
}
impl Turn {
    /// La sortie à choisir maintenant, s'il y en a une.
    fn step(&mut self, now: Instant, heads: &[Headset], outs: &[Out], on: bool) -> Option<String> {
        let here = |id: &str| heads.iter().any(|h| h.id == id);
        let owner = |o: &str| heads.iter().find(|h| h.owns(o)).map(|h| h.id.as_str());
        let of = |id: &str| outs.iter().find(|o| owner(&o.0) == Some(id));
        let cur = outs.iter().find(|o| o.2).map(|o| o.0.as_str());
        let mut go = None;
        // Au premier regard, un casque déjà là n'arrive pas : on ne touche à rien.
        if let Some(k) = &self.known
            && let Some(h) = heads.iter().find(|h| !k.contains(&h.id))
        {
            self.waiting = Some((h.id.clone(), now))
        }
        self.known = Some(heads.iter().map(|h| h.id.clone()).collect());
        // Un casque sans sortie au bout d'un moment ne la prendra pas par surprise plus tard.
        self.waiting
            .take_if(|w| !here(&w.0) || now.duration_since(w.1) > Duration::from_secs(30));
        if let Some(t) = self.taken.take_if(|t| !here(&t.dev)) {
            // Coupure d'un instant : la prochaine arrivée revient au même endroit.
            self.last = t.back.clone().or(self.last.take());
            go = t
                .back
                .filter(|b| cur != Some(b) && outs.iter().any(|o| o.0 == *b))
        }
        if let Some(t) = &mut self.taken {
            match of(&t.dev) {
                // Sa sortie s'absente quand il change de mode, pour un appel par exemple.
                None => t.held = false,
                Some(o) if o.2 => t.held = true,
                Some(_) if t.held => self.taken = None,
                Some(_) => {}
            }
        }
        if let Some(c) = cur {
            let who = owner(c);
            // Le serveur peut passer sur le casque avant qu'on nous l'annonce : ce n'est pas la sortie d'avant.
            let early = who.is_none() && c.starts_with("bluez");
            // Celui qui arrive non plus ; une fois le son chez lui, un second casque pourra y revenir.
            let new = who.is_some()
                && (who == self.waiting.as_ref().map(|w| w.0.as_str())
                    || who
                        == self
                            .taken
                            .as_ref()
                            .filter(|t| !t.held)
                            .map(|t| t.dev.as_str()));
            if !early && !new {
                self.last = Some(c.into())
            }
        }
        if let Some(o) = self.waiting.as_ref().and_then(|w| of(&w.0))
            && let Some((dev, _)) = self.waiting.take()
            && on
        {
            self.taken = Some(Taken {
                dev,
                back: self.last.clone(),
                held: o.2,
            });
            go = (!o.2).then(|| o.0.clone())
        }
        go
    }
}

/// La même liste, sans la relire.
pub fn same(a: &Option<Arc<Vec<Headset>>>, b: &Option<Arc<Vec<Headset>>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}
/// Dort jusqu'à ce qu'un casque ou une sortie change.
pub fn follow(s: &S) {
    let mut t = Turn::default();
    loop {
        let (heads, outs, on) = {
            let d = s.get();
            (d.headsets.clone(), d.outputs.clone(), d.cfg.headset)
        };
        // Avant la première liste de sorties, on ne sait pas encore où est le son.
        if !outs.is_empty()
            && let Some(heads) = &heads
            && let Some(o) = t.step(Instant::now(), heads, &outs, on)
        {
            s.act(Action::Output(o))
        }
        s.pause(Duration::from_secs(3600), |d| {
            !same(&d.headsets, &heads) || d.outputs != outs || d.cfg.headset != on
        });
    }
}
/// Ce que le système voit : l'appareil à montrer dans les contrôles, et les casques.
pub fn seen(s: &S, dev: Option<(String, Option<u8>)>, heads: Vec<Headset>) {
    s.update(|d| {
        let new = d.headsets.as_deref() != Some(&heads);
        let c = d.status.bt_dev != dev || new;
        d.status.bt_dev = dev;
        if new {
            d.headsets = Some(Arc::new(heads))
        }
        c
    });
    s.poke();
}

#[cfg(test)]
mod tests {
    use super::*;
    const PC: &str = "alsa_output.pci";
    const TV: &str = "alsa_output.hdmi";
    const BT: &str = "bluez_output.AA_BB_CC_DD_EE_FF.1";
    fn heads(n: usize) -> Vec<Headset> {
        ["AA_BB_CC_DD_EE_FF", "11_22_33_44_55_66"][..n]
            .iter()
            .map(|i| Headset {
                id: (*i).into(),
                ..Default::default()
            })
            .collect()
    }
    fn outs(all: &[&str], cur: &str) -> Vec<Out> {
        all.iter()
            .map(|o| ((*o).into(), String::new(), *o == cur))
            .collect()
    }
    /// Déroule les étapes ; chacune dit combien de casques, quelles sorties, laquelle est en cours, et ce qu'on attend.
    fn play(on: bool, v: &[(usize, &[&str], &str, Option<&str>)]) {
        let (mut t, now) = (Turn::default(), Instant::now());
        for (i, (n, all, cur, want)) in v.iter().enumerate() {
            let got = t.step(now, &heads(*n), &outs(all, cur), on);
            assert_eq!(got.as_deref(), *want, "étape {i}");
        }
    }
    #[test]
    fn aller_et_retour() {
        play(
            true,
            &[
                (0, &[PC, TV], PC, None),
                (1, &[PC, TV], PC, None), // connecté, sa sortie arrive après
                (1, &[PC, TV, BT], PC, Some(BT)),
                (1, &[PC, TV, BT], PC, None), // l'ordre est en route
                (1, &[PC, TV, BT], BT, None),
                (0, &[PC, TV], TV, Some(PC)), // le serveur a choisi la télé : on revient au PC
                (0, &[PC, TV], PC, None),
            ],
        );
    }
    #[test]
    fn le_serveur_passe_devant() {
        // La sortie du casque est déjà en cours avant même l'annonce de sa connexion.
        play(
            true,
            &[
                (0, &[PC, TV], TV, None),
                (0, &[PC, TV, BT], BT, None),
                (1, &[PC, TV, BT], BT, None),
                (0, &[PC, TV, BT], BT, Some(TV)),
            ],
        );
    }
    #[test]
    fn un_choix_a_la_main_reste() {
        play(
            true,
            &[
                (0, &[PC, TV], PC, None),
                (1, &[PC, TV, BT], PC, Some(BT)),
                (1, &[PC, TV, BT], BT, None),
                (1, &[PC, TV, BT], TV, None), // la télé, choisie pendant que le casque est là
                (0, &[PC, TV], TV, None),
            ],
        );
    }
    #[test]
    fn un_appel_n_est_pas_un_choix() {
        play(
            true,
            &[
                (0, &[PC], PC, None),
                (1, &[PC, BT], PC, Some(BT)),
                (1, &[PC, BT], BT, None),
                (1, &[PC], PC, None),
                (1, &[PC, BT], PC, None),
                (1, &[PC, BT], BT, None),
                (0, &[PC, BT], BT, Some(PC)),
            ],
        );
    }
    #[test]
    fn deja_la_ou_coupe() {
        play(
            true,
            &[
                (1, &[PC, BT], PC, None),
                (1, &[PC, BT], BT, None),
                (0, &[PC], PC, None),
            ],
        );
        play(
            false,
            &[
                (0, &[PC], PC, None),
                (1, &[PC, BT], PC, None),
                (0, &[PC], PC, None),
            ],
        );
        // La sortie d'avant a disparu entre-temps : le serveur choisit.
        play(
            true,
            &[
                (0, &[PC, TV], TV, None),
                (1, &[PC, TV, BT], BT, None),
                (0, &[PC], PC, None),
            ],
        );
    }
    #[test]
    fn deux_casques() {
        const B2: &str = "bluez_output.11:22:33:44:55:66.1";
        play(
            true,
            &[
                (0, &[PC], PC, None),
                (1, &[PC, BT], PC, Some(BT)),
                (1, &[PC, BT], BT, None),
                (2, &[PC, BT, B2], BT, Some(B2)),
                (2, &[PC, BT, B2], B2, None),
                (1, &[PC, BT], PC, Some(BT)),
            ],
        );
    }
    #[test]
    fn coupure_d_un_instant() {
        play(
            true,
            &[
                (0, &[PC, TV], PC, None),
                (1, &[PC, TV, BT], PC, Some(BT)),
                (1, &[PC, TV, BT], BT, None),
                (0, &[PC, TV, BT], BT, Some(PC)),
                (1, &[PC, TV, BT], BT, None),
                (0, &[PC, TV], TV, Some(PC)),
            ],
        );
    }
    #[test]
    fn trop_tard() {
        let (mut t, now) = (Turn::default(), Instant::now());
        t.step(now, &heads(0), &outs(&[PC], PC), true);
        t.step(now, &heads(1), &outs(&[PC], PC), true);
        let late = now + Duration::from_secs(31);
        assert_eq!(t.step(late, &heads(1), &outs(&[PC, BT], PC), true), None);
    }
    #[test]
    fn ecouteur_le_plus_bas() {
        let mut h = Headset {
            level: Some(90),
            ..Default::default()
        };
        assert_eq!(h.left(), Some(90));
        h.parts = vec![(Part::Left, 70), (Part::Right, 64), (Part::Case, 12)];
        assert_eq!(h.left(), Some(64));
    }
}
