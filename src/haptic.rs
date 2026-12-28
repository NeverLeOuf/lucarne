//! Le toucher de Lucarne : des sons courts, calculés en mémoire (48 kHz) et joués sans passer par un fichier ni un lecteur.
//! Tout naît et meurt en silence, donc sans clic ; les fréquences restent basses. La sortie ne s'ouvre qu'au premier son et se
//! referme peu après le dernier : au repos, rien ne tourne.
use crate::state::Data;
use std::{
    f32::consts::{PI, TAU},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

pub const RATE: u32 = 48_000;
/// Un cran de curseur : 12 ms, comme un petit moteur sous le doigt.
const TICK: usize = 576;
/// Après le dernier son, la sortie reste ouverte ce temps-là : le cran suivant part sans attendre.
const LINGER: Duration = Duration::from_millis(1500);
/// Deux crans plus proches ne font qu'un bourdonnement.
const APART: Duration = Duration::from_millis(28);
/// Un seul volume, discret ; celui du PC fait le reste.
const LOUD: f32 = 0.36;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    /// Un curseur passe un cran.
    Tick,
    /// Une notification.
    Notice,
    /// Un code de connexion est arrivé.
    Code,
    /// Le minuteur est fini.
    Done,
}

// ---------- ce qui se joue ----------
/// Une lame qu'on frappe doucement : une note, ses partiels qui s'éteignent plus vite qu'elle.
fn strike(out: &mut Vec<f32>, at: f32, hz: f32, secs: f32, gain: f32) {
    let n = (secs * RATE as f32) as usize;
    let start = (at * RATE as f32) as usize;
    if out.len() < start + n {
        out.resize(start + n, 0.0)
    }
    // Presque un sinus, une attaque lente.
    let (rise, fall, parts) = (0.014, 4.5, [(1.0, 1.0, 1.0), (2.0, 0.10, 2.2)]);
    for (i, x) in out[start..start + n].iter_mut().enumerate() {
        let (t, k) = (i as f32 / RATE as f32, i as f32 / n as f32);
        let open = (t / rise).min(1.0);
        // Montée et extinction en cosinus : aucune marche, ni au début ni à la fin.
        let shape = (0.5 - 0.5 * (PI * open).cos()) * (0.5 + 0.5 * (PI * k).cos());
        let tone: f32 = parts
            .iter()
            .map(|(m, g, d)| g * (TAU * hz * m * t).sin() * (-fall * d * k).exp())
            .sum();
        *x += gain * shape * tone
    }
}
/// Le son d'un moment, entre -1 et 1.
pub fn synth(cue: Cue) -> Vec<f32> {
    let mut v = vec![];
    match cue {
        Cue::Tick => {
            v = (0..TICK)
                .map(|i| {
                    let (t, k) = (i as f32 / RATE as f32, i as f32 / (TICK - 1) as f32);
                    // Une bosse douce, plus raide au départ qu'à l'arrivée.
                    let shape = (PI * k.powf(0.6)).sin().powi(2);
                    0.55 * shape * (TAU * 170.0 * t).sin()
                })
                .collect()
        }
        Cue::Notice => {
            strike(&mut v, 0.0, 329.63, 0.42, 0.34);
            strike(&mut v, 0.09, 440.0, 0.50, 0.26)
        }
        Cue::Code => {
            strike(&mut v, 0.0, 392.0, 0.30, 0.32);
            strike(&mut v, 0.11, 523.25, 0.42, 0.32)
        }
        Cue::Done => {
            for (i, hz) in [261.63, 329.63, 392.0].into_iter().enumerate() {
                strike(&mut v, 0.16 * i as f32, hz, 1.0, 0.27)
            }
        }
    }
    v.iter_mut().for_each(|x| *x = (*x * LOUD).clamp(-1.0, 1.0));
    v
}

// ---------- quand ----------
static ON: AtomicBool = AtomicBool::new(false); // muet tant que les réglages ne sont pas lus
static MUSIC: AtomicBool = AtomicBool::new(false);
/// Reprend les réglages et ce qui joue. Appelé à chaque image : deux valeurs à ranger, rien de plus.
pub fn follow(d: &Data) {
    ON.store(d.cfg.sounds, Relaxed);
    MUSIC.store(d.media.as_ref().is_some_and(|m| m.playing), Relaxed)
}
/// Un curseur va de `a` à `b` : un cran tous les vingtièmes. Sous de la musique, il se tait.
pub fn slide(a: f32, b: f32) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let step = |x: f32| (x * 20.0).round() as i32;
    if step(a) == step(b) || MUSIC.load(Relaxed) {
        return;
    }
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if l.is_none_or(|t| t.elapsed() >= APART) {
        *l = Some(Instant::now());
        play(Cue::Tick)
    }
}
pub fn play(cue: Cue) {
    if ON.load(Relaxed) {
        sound(cue)
    }
}
/// Joue sans regarder l'interrupteur : c'est lui qui se fait entendre quand on l'allume.
pub fn sound(cue: Cue) {
    // Les essais ne font pas de bruit chez la personne qui les lance.
    if cfg!(test) {
        return;
    }
    static OUT: Mutex<Option<Sender<Vec<f32>>>> = Mutex::new(None);
    let mut o = OUT.lock().unwrap_or_else(|e| e.into_inner());
    let v = synth(cue);
    match o.as_ref().map(|s| s.send(v.clone())) {
        Some(Ok(())) => {}
        _ => start(&mut o, v),
    }
}
fn start(o: &mut Option<Sender<Vec<f32>>>, first: Vec<f32>) {
    let (tx, rx) = channel();
    let _ = tx.send(first);
    *o = Some(tx);
    crate::services::spawn("toucher", move || {
        if let Err(e) = crate::sys::play(&mut Mix::new(rx)) {
            eprintln!("lucarne : {e}")
        }
    })
}

/// Ce qui sonne en ce moment, mélangé à la demande de la sortie.
pub struct Mix {
    rx: Receiver<Vec<f32>>,
    on: Vec<(Vec<f32>, usize)>,
    last: Instant,
}
impl Mix {
    fn new(rx: Receiver<Vec<f32>>) -> Mix {
        Mix {
            rx,
            on: vec![],
            last: Instant::now(),
        }
    }
    /// Remplit `out`. Faux : plus rien à dire depuis un moment, la sortie peut se fermer.
    pub fn fill(&mut self, out: &mut [f32]) -> bool {
        self.on.extend(self.rx.try_iter().map(|v| (v, 0)));
        out.fill(0.0);
        for (v, at) in &mut self.on {
            let n = out.len().min(v.len() - *at);
            for (o, x) in out.iter_mut().zip(&v[*at..*at + n]) {
                *o = (*o + x).clamp(-1.0, 1.0)
            }
            *at += n
        }
        self.on.retain(|(v, at)| *at < v.len());
        if !self.on.is_empty() {
            self.last = Instant::now()
        }
        self.last.elapsed() < LINGER
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Cue; 4] = [Cue::Tick, Cue::Notice, Cue::Code, Cue::Done];
    /// Sans clic (début, fin et pas entre deux points tout en douceur), jamais trop fort, et grave.
    #[test]
    fn sons_doux() {
        for cue in ALL {
            let v = synth(cue);
            let top = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!((0.05..=0.5).contains(&top), "{cue:?} : crête {top}");
            assert!(v[0].abs() < 1e-3 && v[v.len() - 1].abs() < 1e-3, "{cue:?}");
            let jump = v.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(jump < 0.04, "{cue:?} : marche de {jump}");
            // Passages par zéro : la hauteur moyenne reste sous 700 Hz.
            let turns = v.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
            let hz = turns as f32 / 2.0 / (v.len() as f32 / RATE as f32);
            assert!(hz < 700.0, "{cue:?} : {hz} Hz");
        }
        assert_eq!(synth(Cue::Tick).len(), 576, "12 ms à 48 kHz");
    }
    /// Le vrai chemin jusqu'à la carte son : `cargo test sortie_reelle -- --ignored`.
    #[test]
    #[ignore = "fait du bruit"]
    fn sortie_reelle() {
        let (tx, rx) = channel();
        for c in ALL {
            tx.send(synth(c)).unwrap()
        }
        let t = Instant::now();
        crate::sys::play(&mut Mix::new(rx)).unwrap();
        let s = t.elapsed().as_secs_f32();
        assert!((1.5..6.0).contains(&s), "refermée après {s} s");
    }
    #[test]
    fn melange_borne_puis_se_ferme() {
        let (tx, rx) = channel();
        let mut m = Mix::new(rx);
        for _ in 0..20 {
            tx.send(synth(Cue::Done)).unwrap()
        }
        let mut b = [0.0; 480];
        let mut heard = false;
        for _ in 0..200 {
            assert!(m.fill(&mut b));
            heard |= b.iter().any(|x| *x != 0.0);
            assert!(b.iter().all(|x| x.abs() <= 1.0))
        }
        assert!(heard && m.on.is_empty());
        m.last = Instant::now() - LINGER;
        assert!(!m.fill(&mut b) && b.iter().all(|x| *x == 0.0));
    }
}
