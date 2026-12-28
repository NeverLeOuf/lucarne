//! Le toucher de Lucarne : des sons courts, calculés en mémoire (48 kHz) et joués sans passer par un fichier ni un lecteur.
//! Tout naît et meurt en silence, donc sans clic ; les fréquences restent basses. La sortie ne s'ouvre qu'au premier son et se
//! referme peu après le dernier : au repos, rien ne tourne.
use crate::{config::Feel, state::Data};
use std::{
    f32::consts::{PI, TAU},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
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
fn strike(out: &mut Vec<f32>, at: f32, hz: f32, secs: f32, gain: f32, feel: Feel) {
    let n = (secs * RATE as f32) as usize;
    let start = (at * RATE as f32) as usize;
    if out.len() < start + n {
        out.resize(start + n, 0.0)
    }
    // Soie : presque un sinus, une attaque lente. Tactile : du bois, plus sec, avec un peu de matière au départ.
    let (rise, fall, parts): (f32, f32, &[(f32, f32, f32)]) = match feel {
        Feel::Silk => (0.014, 4.5, &[(1.0, 1.0, 1.0), (2.0, 0.10, 2.2)]),
        _ => (
            0.004,
            7.5,
            &[(1.0, 1.0, 1.0), (2.76, 0.16, 5.0), (4.1, 0.05, 9.0)],
        ),
    };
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
/// Le son d'un moment, entre -1 et 1. Vide si tout est silencieux.
pub fn synth(cue: Cue, feel: Feel, volume: f32) -> Vec<f32> {
    let mut v = vec![];
    if feel == Feel::Silent || volume <= 0.0 {
        return v;
    }
    let silk = feel == Feel::Silk;
    match cue {
        Cue::Tick => {
            let (hz, body) = if silk { (170.0, 0.0) } else { (230.0, 0.22) };
            v = (0..TICK)
                .map(|i| {
                    let (t, k) = (i as f32 / RATE as f32, i as f32 / (TICK - 1) as f32);
                    // Une bosse douce, plus raide au départ qu'à l'arrivée.
                    let shape = (PI * k.powf(0.6)).sin().powi(2);
                    0.55 * shape * ((TAU * hz * t).sin() + body * (TAU * 3.1 * hz * t).sin())
                })
                .collect()
        }
        Cue::Notice if silk => {
            strike(&mut v, 0.0, 329.63, 0.42, 0.34, feel);
            strike(&mut v, 0.09, 440.0, 0.50, 0.26, feel)
        }
        Cue::Notice => strike(&mut v, 0.0, 293.66, 0.26, 0.46, feel),
        Cue::Code => {
            strike(&mut v, 0.0, 392.0, 0.30, 0.32, feel);
            strike(&mut v, 0.11, 523.25, 0.42, 0.32, feel)
        }
        Cue::Done => {
            for (i, hz) in [261.63, 329.63, 392.0].into_iter().enumerate() {
                strike(&mut v, 0.16 * i as f32, hz, 1.0, 0.27, feel)
            }
        }
    }
    // L'oreille entend en puissances : à mi-course, moitié moins fort.
    let g = volume.clamp(0.0, 1.0).powi(2);
    v.iter_mut().for_each(|x| *x = (*x * g).clamp(-1.0, 1.0));
    v
}

// ---------- quand ----------
static FEEL: AtomicU32 = AtomicU32::new(2); // muet tant que les réglages ne sont pas lus
static LOUD: AtomicU32 = AtomicU32::new(0);
static MUSIC: AtomicBool = AtomicBool::new(false);
/// Reprend les réglages et ce qui joue. Appelé à chaque image : trois nombres à ranger, rien de plus.
pub fn follow(d: &Data) {
    FEEL.store(
        match d.cfg.feel {
            Feel::Silk => 0,
            Feel::Tactile => 1,
            Feel::Silent => 2,
        },
        Relaxed,
    );
    LOUD.store(d.cfg.feel_volume.to_bits(), Relaxed);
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
    let feel = match FEEL.load(Relaxed) {
        0 => Feel::Silk,
        1 => Feel::Tactile,
        _ => Feel::Silent,
    };
    try_on(cue, feel, f32::from_bits(LOUD.load(Relaxed)))
}
/// Fait entendre un réglage avant de le garder.
pub fn try_on(cue: Cue, feel: Feel, volume: f32) {
    // Les essais ne font pas de bruit chez la personne qui les lance.
    if cfg!(test) {
        return;
    }
    let v = synth(cue, feel, volume);
    if v.is_empty() {
        return;
    }
    static OUT: Mutex<Option<Sender<Vec<f32>>>> = Mutex::new(None);
    let mut o = OUT.lock().unwrap_or_else(|e| e.into_inner());
    let v = match o.as_ref().map(|s| s.send(v)) {
        Some(Ok(())) => return,
        Some(Err(e)) => e.0,
        None => return start(&mut o, synth(cue, feel, volume)),
    };
    start(&mut o, v)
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
        for feel in [Feel::Silk, Feel::Tactile] {
            for cue in ALL {
                let v = synth(cue, feel, 1.0);
                let name = format!("{feel:?} {cue:?}");
                let top = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!((0.1..=0.95).contains(&top), "{name} : crête {top}");
                assert!(v[0].abs() < 1e-3 && v[v.len() - 1].abs() < 1e-3, "{name}");
                let jump = v.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
                assert!(jump < 0.08, "{name} : marche de {jump}");
                // Passages par zéro : la hauteur moyenne reste sous 700 Hz.
                let turns = v.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
                let hz = turns as f32 / 2.0 / (v.len() as f32 / RATE as f32);
                assert!(hz < 700.0, "{name} : {hz} Hz");
                assert!(synth(cue, feel, 0.0).is_empty());
                assert!(synth(cue, Feel::Silent, 1.0).is_empty());
            }
            assert_eq!(synth(Cue::Tick, feel, 1.0).len(), 576, "12 ms à 48 kHz");
        }
    }
    /// Le vrai chemin jusqu'à la carte son : `cargo test sortie_reelle -- --ignored`.
    #[test]
    #[ignore = "fait du bruit"]
    fn sortie_reelle() {
        let (tx, rx) = channel();
        for c in ALL {
            tx.send(synth(c, Feel::Silk, 0.6)).unwrap()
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
            tx.send(synth(Cue::Done, Feel::Tactile, 1.0)).unwrap()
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
