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
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    /// Un curseur passe un cran.
    Tick,
    /// Le volume du PC change par une touche ou une molette.
    #[cfg_attr(windows, allow(dead_code))] // Windows garde ses propres touches
    Volume,
    /// Une notification.
    Notice,
    /// Un code de connexion est arrivé.
    Code,
    /// Le minuteur est fini.
    Done,
}

// ---------- ce qui se joue ----------
/// Une lame de bois qu'on frappe au feutre : la note et son double à peine désaccordé, qui la rendent ronde ; l'octave ; puis le
/// quatrième partiel des marimbas et un éclat de verre, éteints bien avant elle.
fn strike(out: &mut Vec<f32>, at: f32, hz: f32, secs: f32, gain: f32) {
    const PARTS: [(f32, f32, f32); 5] = [
        (1.0, 1.0, 1.0),
        (1.004, 0.4, 1.1),
        (2.0, 0.16, 1.9),
        (3.98, 0.14, 4.5),
        (9.2, 0.02, 11.0),
    ];
    const RISE: f32 = 0.007;
    let n = (secs * RATE as f32) as usize;
    let start = (at * RATE as f32) as usize;
    if out.len() < start + n {
        out.resize(start + n, 0.0)
    }
    for (i, x) in out[start..start + n].iter_mut().enumerate() {
        let (t, k) = (i as f32 / RATE as f32, i as f32 / n as f32);
        let open = (t / RISE).min(1.0);
        // Montée et extinction en cosinus : aucune marche, ni au début ni à la fin.
        let shape = (0.5 - 0.5 * (PI * open).cos()) * (0.5 + 0.5 * (PI * k).cos());
        let tone: f32 = PARTS
            .iter()
            .map(|(m, g, d)| g * (TAU * hz * m * t).sin() * (-5.0 * d * k).exp())
            .sum();
        *x += gain * shape * tone
    }
}
/// Un choc court : une bosse douce, plus raide au départ qu'à l'arrivée.
fn tap(n: usize, parts: &[(f32, f32)]) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let (t, k) = (i as f32 / RATE as f32, i as f32 / (n - 1) as f32);
            let shape = (PI * k.powf(0.6)).sin().powi(2);
            shape
                * parts
                    .iter()
                    .map(|(hz, g)| g * (TAU * hz * t).sin())
                    .sum::<f32>()
        })
        .collect()
}
/// Le son d'un moment, entre -1 et 1. Chacun a sa force ; le volume du PC fait le reste.
pub fn synth(cue: Cue) -> Vec<f32> {
    let mut v = vec![];
    let peak = match cue {
        Cue::Tick => {
            v = tap(TICK, &[(170.0, 1.0), (340.0, 0.25)]);
            0.28
        }
        Cue::Volume => {
            v = tap(TICK * 5 / 2, &[(262.0, 1.0), (523.0, 0.45), (1046.0, 0.12)]);
            0.36
        }
        Cue::Notice => {
            // Une quinte qui monte, posée sur son octave grave.
            strike(&mut v, 0.0, 220.0, 0.9, 0.35);
            strike(&mut v, 0.0, 440.0, 0.8, 0.8);
            strike(&mut v, 0.11, 659.26, 1.1, 0.75);
            0.52
        }
        Cue::Code => {
            // Trois notes vives : quelque chose à prendre tout de suite.
            for (i, hz) in [440.0, 554.37, 659.26].into_iter().enumerate() {
                strike(&mut v, 0.075 * i as f32, hz, 0.7, 0.7)
            }
            0.52
        }
        Cue::Done => {
            for (i, hz) in [261.63, 329.63, 392.0, 523.25].into_iter().enumerate() {
                strike(&mut v, 0.15 * i as f32, hz, 1.4, 0.7)
            }
            0.56
        }
    };
    let top = v.iter().fold(1e-6f32, |m, x| m.max(x.abs()));
    v.iter_mut().for_each(|x| *x *= peak / top);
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
/// Le dernier cran entendu, et la dernière fois qu'un curseur de Lucarne a bougé.
static LAST: Mutex<(Option<Instant>, Option<Instant>)> = Mutex::new((None, None));
/// Un curseur va de `a` à `b` : un cran tous les vingtièmes. Sous de la musique, il se tait.
pub fn slide(a: f32, b: f32) {
    let step = |x: f32| (x * 20.0).round() as i32;
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    l.1 = Some(Instant::now());
    if step(a) == step(b) || MUSIC.load(Relaxed) {
        return;
    }
    if l.0.is_none_or(|t| t.elapsed() >= APART) {
        l.0 = Some(Instant::now());
        play(Cue::Tick)
    }
}
/// Le volume du PC a changé. Si c'est un curseur de Lucarne, il s'est déjà fait entendre.
#[cfg_attr(windows, allow(dead_code))]
pub fn volume() {
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if l.0.is_none_or(|t| t.elapsed() >= APART)
        && l.1
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
    {
        l.0 = Some(Instant::now());
        play(Cue::Volume)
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
    const ALL: [Cue; 5] = [Cue::Tick, Cue::Volume, Cue::Notice, Cue::Code, Cue::Done];
    /// Sans clic (début, fin et pas entre deux points tout en douceur), jamais trop fort, et grave.
    #[test]
    fn sons_doux() {
        for cue in ALL {
            let v = synth(cue);
            let top = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!((0.25..=0.6).contains(&top), "{cue:?} : crête {top}");
            assert!(v[0].abs() < 1e-3 && v[v.len() - 1].abs() < 1e-3, "{cue:?}");
            let jump = v.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(jump < 0.08, "{cue:?} : marche de {jump}");
            // Passages par zéro : la hauteur moyenne reste sous 700 Hz.
            let turns = v.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
            let hz = turns as f32 / 2.0 / (v.len() as f32 / RATE as f32);
            assert!(hz < 700.0, "{cue:?} : {hz} Hz");
        }
        assert_eq!(synth(Cue::Tick).len(), 576, "12 ms à 48 kHz");
    }
    /// Pour les regarder de près : `LUCARNE_SONS=dossier cargo test sons_a_voir -- --ignored`.
    #[test]
    #[ignore = "écrit des fichiers"]
    fn sons_a_voir() {
        let Some(d) = std::env::var_os("LUCARNE_SONS") else {
            return;
        };
        for c in ALL {
            let b: Vec<u8> = synth(c).iter().flat_map(|x| x.to_le_bytes()).collect();
            std::fs::write(std::path::Path::new(&d).join(format!("{c:?}.f32")), b).unwrap()
        }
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
