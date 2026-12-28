//! Le toucher de Lucarne : des sons courts, calculés en mémoire (48 kHz) et joués sans passer par un fichier ni un lecteur.
//! Tout naît et meurt en silence, donc sans clic ; les fréquences restent basses. La sortie ne s'ouvre qu'au premier son et se
//! referme peu après le dernier : au repos, rien ne tourne.
use crate::state::Data;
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
/// Un cran de curseur ou de volume : 25 ms.
const TICK: usize = 1200;
/// Après le dernier son, la sortie reste ouverte ce temps-là : le cran suivant part sans attendre.
const LINGER: Duration = Duration::from_millis(1500);
/// Deux crans plus proches ne font qu'un bourdonnement.
const APART: Duration = Duration::from_millis(28);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    /// Un curseur passe un cran, ou le volume du PC change par une touche ou une molette.
    Tick,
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
/// Une goutte mate : une seule onde ronde, dont la note tombe un peu en s'éteignant. Toujours la même, d'un cran à l'autre.
fn drop(n: usize) -> Vec<f32> {
    const FROM: f32 = 540.0;
    const TO: f32 = 300.0;
    let mut turn = 0.0f32;
    (0..n)
        .map(|i| {
            let k = i as f32 / (n - 1) as f32;
            turn += TAU * (TO + (FROM - TO) * (-3.5 * k).exp()) / RATE as f32;
            // Une bosse douce, plus raide au départ qu'à l'arrivée.
            (PI * k.powf(0.5)).sin().powi(2) * turn.sin()
        })
        .collect()
}
/// Ce que le tic doit valoir pour s'entendre pareil à tout volume du PC : `v` de 0 à 1, ou un peu plus.
fn steady(v: f32) -> f32 {
    // Ce que le système fait du volume affiché : un cube sous Linux, une courbe voisine du carré sous Windows.
    const CURVE: f32 = if cfg!(windows) { 1.75 } else { 3.0 };
    const HEARD: f32 = 0.034;
    HEARD / v.max(0.01).powf(CURVE)
}
/// Le tic au volume `v`. Sous un tiers, il a sa pleine force : l'onde s'arrondit alors, plus dense, pour rester présente
/// sans jamais saturer la sortie.
fn tick(v: f32) -> (Vec<f32>, f32) {
    const MOST: f32 = 0.95;
    let want = steady(v);
    let drive = (want / MOST).clamp(1.0, 2.5);
    let mut x = drop(TICK);
    if drive > 1.0 {
        // De la goutte nue à la goutte pleine, sans marche d'un cran à l'autre.
        x.iter_mut()
            .for_each(|x| *x += (drive - 1.0) / 1.5 * ((drive * *x).tanh() / drive.tanh() - *x))
    }
    (x, want.min(MOST))
}
/// Le son d'un moment, entre -1 et 1. Chacun a sa force et suit le volume du PC, sauf le tic, qui reste égal.
pub fn synth(cue: Cue) -> Vec<f32> {
    let mut v = vec![];
    let peak = match cue {
        Cue::Tick => {
            let peak;
            (v, peak) = tick(f32::from_bits(LEVEL.load(Relaxed)));
            peak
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
/// Le volume du PC, en bits de `f32`.
static LEVEL: AtomicU32 = AtomicU32::new(0.5f32.to_bits());
/// Reprend les réglages et ce qui joue. Appelé à chaque image : trois valeurs à ranger, rien de plus.
pub fn follow(d: &Data) {
    ON.store(d.cfg.sounds, Relaxed);
    LEVEL.store(d.status.vol.to_bits(), Relaxed);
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
    notch(&mut l.0)
}
fn notch(last: &mut Option<Instant>) {
    if last.is_none_or(|t| t.elapsed() >= APART) {
        *last = Some(Instant::now());
        play(Cue::Tick)
    }
}
/// Lucarne elle-même met le volume du PC à `v` : curseur, molette, flèches ou recherche. Même sous de la musique, on entend
/// ce qu'on règle, comme avec les touches du clavier.
pub fn turn(v: f32) {
    let step = |x: f32| (x * 20.0).round() as i32;
    let was = f32::from_bits(LEVEL.swap(v.to_bits(), Relaxed));
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    l.1 = Some(Instant::now());
    if step(was) != step(v) {
        notch(&mut l.0)
    }
}
/// Le volume du PC vient de passer à `v`. Si c'est un curseur de Lucarne, il s'est déjà fait entendre.
#[cfg_attr(windows, allow(dead_code))]
pub fn volume(v: f32) {
    LEVEL.store(v.to_bits(), Relaxed);
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if l.0.is_none_or(|t| t.elapsed() >= APART)
        && l.1
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
    {
        l.0 = Some(Instant::now());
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
        let mut mix = Mix::new(rx);
        // Casque débranché, serveur de son relancé, réveil du PC : la sortie est rouverte, et le son en cours repris.
        for rest in RETRY {
            let Err(e) = crate::sys::play(&mut mix) else {
                return;
            };
            eprintln!("lucarne : {e}");
            std::thread::sleep(Duration::from_millis(rest));
            if !mix.again() {
                return;
            }
        }
    })
}
/// Attente avant chaque réouverture, en millisecondes. Environ cinq secondes en tout : plus tard, un son ne dirait plus rien.
const RETRY: [u64; 6] = [60, 200, 500, 1000, 1500, 2000];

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
    /// La sortie s'est coupée. Ce qui n'a pas pu s'entendre repart du début, sauf les crans, qui n'ont de sens que sur le
    /// moment. Faux : plus rien à jouer.
    fn again(&mut self) -> bool {
        self.on.extend(self.rx.try_iter().map(|v| (v, 0)));
        self.on
            .retain(|(v, at)| v.len() > TICK && *at < v.len() / 2);
        self.on.iter_mut().for_each(|x| x.1 = 0);
        self.last = Instant::now();
        !self.on.is_empty()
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
            if cue != Cue::Tick {
                assert!((0.25..=0.6).contains(&top), "{cue:?} : crête {top}")
            }
            assert!(v[0].abs() < 1e-3 && v[v.len() - 1].abs() < 1e-3, "{cue:?}");
            let jump = v.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(jump < 0.08, "{cue:?} : marche de {jump}");
            // Passages par zéro : la hauteur moyenne reste sous 700 Hz.
            let turns = v.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
            let hz = turns as f32 / 2.0 / (v.len() as f32 / RATE as f32);
            assert!(hz < 700.0, "{cue:?} : {hz} Hz");
        }
        assert_eq!(synth(Cue::Tick).len(), 1200, "25 ms à 48 kHz");
    }
    /// Ce qui sort des enceintes ne bouge pas quand le volume change, et ne sature jamais.
    #[test]
    #[cfg(not(windows))]
    fn tic_egal() {
        // Force moyenne à la sortie, en décibels, après le volume du système.
        let heard = |v: f32| {
            let (x, peak) = tick(v);
            let top = x.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let mean = x.iter().map(|x| x * x).sum::<f32>() / x.len() as f32;
            assert!(peak <= 1.0 && x[0].abs() < 1e-3 && x[x.len() - 1].abs() < 1e-3);
            20.0 * (mean.sqrt() / top * peak * v.powi(3)).log10()
        };
        for v in [0.35, 0.5, 0.75, 0.9, 1.0, 1.5] {
            assert!((heard(v) - heard(0.5)).abs() < 0.1, "{v} : {} dB", heard(v))
        }
        // L'ancien tic perdait 31 dB de 50 à 15 % ; et chaque cran reste proche du précédent.
        let low = heard(0.5) - heard(0.15);
        println!("de 50 à 15 % : {low} dB");
        assert!(low < 18.0, "{low} dB");
        for i in 4..30 {
            let v = i as f32 / 20.0;
            assert!((heard(v + 0.05) - heard(v)).abs() < 6.0, "{v}")
        }
    }
    /// La note tombe : moins d'allers-retours dans la seconde moitié.
    #[test]
    fn goutte() {
        let v = drop(TICK * 4);
        let turns = |x: &[f32]| x.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
        assert!(turns(&v[..TICK * 2]) > turns(&v[TICK * 2..]));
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
    /// Après une coupure, une notification est rejouée en entier ; un cran, jamais.
    #[test]
    fn reprise_apres_coupure() {
        let (tx, rx) = channel();
        let mut m = Mix::new(rx);
        tx.send(synth(Cue::Tick)).unwrap();
        tx.send(synth(Cue::Notice)).unwrap();
        m.fill(&mut [0.0; 960]);
        assert!(m.again());
        assert_eq!((m.on.len(), m.on[0].1), (1, 0));
        // Déjà presque finie : on ne la répète pas.
        let n = m.on[0].0.len();
        m.on[0].1 = n - 10;
        assert!(!m.again());
        tx.send(synth(Cue::Tick)).unwrap();
        assert!(!m.again());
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
