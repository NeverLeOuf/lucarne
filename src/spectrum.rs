//! Le spectre de ce qu'on entend : cinq bandes, des graves aux aigus, mesurées sur le son qui sort du PC.
//!
//! La mesure change trente fois par seconde : elle vit ici, hors de `Data`, et seules les barres de musique la lisent. L'écoute
//! ne s'ouvre que si une barre les montre pendant que ça joue. Rien n'est gardé : chaque tranche de son écrase la précédente.
use crate::state::S;
use std::{
    f32::consts::PI,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub const BANDS: usize = 5;
pub type Levels = [f32; BANDS];
type Res<T> = Result<T, String>;

#[derive(Default)]
struct Door {
    who: Vec<usize>,
    shut: Option<Instant>,
} // barres qui regardent ; dernière écoute refermée
/// Ce que l'écoute écrit et que les barres lisent.
#[derive(Default)]
pub struct Meter {
    v: [AtomicU32; BANDS],
    live: AtomicBool,
    door: Mutex<Door>,
    cv: Condvar,
}
impl Meter {
    fn door(&self) -> std::sync::MutexGuard<'_, Door> {
        self.door.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Une barre montre la musique, ou ne la montre plus.
    pub fn look(&self, id: usize, on: bool) {
        let mut d = self.door();
        d.who.retain(|x| *x != id);
        if on {
            d.who.push(id)
        }
        drop(d);
        self.cv.notify_all();
    }
    pub fn wanted(&self) -> bool {
        !self.door().who.is_empty()
    }
    /// Les bandes, de 0 à 1 ; rien tant que le son n'est pas mesuré.
    pub fn levels(&self) -> Option<Levels> {
        self.live
            .load(Relaxed)
            .then(|| std::array::from_fn(|i| f32::from_bits(self.v[i].load(Relaxed))))
    }
    /// Note une mesure. Vrai si les barres dormaient et doivent se réveiller.
    pub fn put(&self, v: Levels) -> bool {
        let was = self.levels().is_some_and(|l| l.iter().any(|x| *x > 0.0));
        for (a, x) in self.v.iter().zip(v) {
            a.store(x.to_bits(), Relaxed)
        }
        let first = !self.live.swap(true, Relaxed);
        first || (!was && v.iter().any(|x| *x > 0.0))
    }
    fn off(&self) {
        self.live.store(false, Relaxed);
        self.door().shut = Some(Instant::now());
    }
    /// Lucarne écoute, ou vient d'arrêter : le bureau peut encore l'annoncer comme un micro.
    pub fn busy(&self) -> bool {
        self.live.load(Relaxed)
            || self
                .door()
                .shut
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }
    /// Dort jusqu'à ce que quelqu'un regarde, ou au plus `max`.
    fn wait(&self, max: Option<Duration>) {
        let g = self.door();
        match max {
            None => drop(self.cv.wait_while(g, |d| d.who.is_empty())),
            Some(m) => drop(self.cv.wait_timeout_while(g, m, |d| !d.who.is_empty())),
        }
    }
}

/// Une prise sur le son qui sort du PC.
pub trait Tap {
    fn rate(&self) -> f32;
    /// Ajoute ce qui est arrivé, sur une seule voie. Rien au bout d'un moment : le PC se tait. `calm` : il se taisait déjà, inutile
    /// de se presser. Une erreur fait rouvrir la prise.
    fn read(&mut self, out: &mut Vec<f32>, calm: bool) -> Res<()>;
}
/// Le service, le même partout : seule la prise dépend du système.
pub fn run<T: Tap>(s: &S, open: impl Fn(&S) -> Res<T>) {
    let (m, mut rest) = (&s.meter, 1);
    loop {
        m.wait(None);
        if let Ok(mut tap) = open(s) {
            let (mut a, mut buf, mut calm) = (Analyser::new(tap.rate()), vec![], true);
            while m.wanted() {
                buf.clear();
                if tap.read(&mut buf, calm).is_err() {
                    break;
                }
                rest = 1;
                let v = a.push(&buf);
                calm = v == Levels::default();
                if m.put(v) {
                    s.wake()
                }
            }
            m.off();
            if !m.wanted() {
                continue;
            }
        }
        // Pas de son sur ce PC, ou un serveur qui redémarre : on réessaie, de moins en moins souvent.
        m.wait(Some(Duration::from_secs(rest)));
        rest = (rest * 2).min(30);
    }
}

const N: usize = 2048;
/// Bornes des bandes, en hertz : à peu près le même nombre d'octaves chacune.
const EDGES: [f32; BANDS + 1] = [40.0, 140.0, 400.0, 1200.0, 4000.0, 12000.0];
/// La musique porte bien moins d'énergie dans les aigus : sans ce rattrapage, seules les graves bougeraient.
const TILT: Levels = [0.0, 2.0, 6.0, 10.0, 15.0];
/// Écart entre une barre pleine et une barre vide, en décibels.
const SPAN: f32 = 28.0;
/// En dessous, c'est du silence. Et le plus faible volume qu'on ramène à pleine hauteur.
const HUSH: f32 = -70.0;
const FLOOR: f32 = -48.0;

/// Les dernières 40 ms de son, et ce qu'elles contiennent.
pub struct Analyser {
    rate: f32,
    ring: Vec<f32>,
    at: usize,
    win: Vec<f32>,
    turn: Vec<(f32, f32)>,
    re: Vec<f32>,
    im: Vec<f32>,
    top: f32,
}
impl Analyser {
    pub fn new(rate: f32) -> Analyser {
        let w = |i: usize, n: usize| 2.0 * PI * i as f32 / n as f32;
        Analyser {
            rate: rate.max(8000.0),
            ring: vec![0.0; N],
            at: 0,
            win: (0..N).map(|i| 0.5 - 0.5 * w(i, N).cos()).collect(),
            turn: (0..N / 2)
                .map(|i| (w(i, N).cos(), -w(i, N).sin()))
                .collect(),
            re: vec![0.0; N],
            im: vec![0.0; N],
            top: FLOOR,
        }
    }
    pub fn push(&mut self, x: &[f32]) -> Levels {
        // Plus rien n'arrive : le silence remplace ce qu'on avait.
        if x.is_empty() {
            self.ring.fill(0.0);
            return Levels::default();
        }
        for v in x {
            self.ring[self.at] = if v.is_finite() { *v } else { 0.0 };
            self.at = (self.at + 1) % N
        }
        for i in 0..N {
            self.re[i] = self.ring[(self.at + i) % N] * self.win[i]
        }
        self.im.fill(0.0);
        fft(&mut self.re, &mut self.im, &self.turn);
        let bin = self.rate / N as f32;
        let mut db: Levels = std::array::from_fn(|b| {
            let (from, to) = (
                (EDGES[b] / bin).ceil() as usize,
                ((EDGES[b + 1] / bin).ceil() as usize).min(N / 2),
            );
            let e: f32 = (from..to)
                .map(|k| self.re[k] * self.re[k] + self.im[k] * self.im[k])
                .sum();
            // Énergie moyenne de la bande, correction de la fenêtre comprise : une sinusoïde pleine vaut -3 dB.
            10.0 * (e * 16.0 / (3.0 * (N * N) as f32)).max(1e-12).log10()
        });
        if db.iter().all(|x| *x < HUSH) {
            return Levels::default();
        }
        for (x, t) in db.iter_mut().zip(TILT) {
            *x += t
        }
        // Un morceau calme bouge autant qu'un morceau fort : la référence monte d'un coup et redescend de 3 dB par seconde.
        let loud = db.iter().copied().fold(FLOOR, f32::max);
        self.top = loud.max(self.top - 3.0 * x.len() as f32 / self.rate);
        db.map(|x| (1.0 + (x - self.top) / SPAN).clamp(0.0, 1.0))
    }
}
/// Transformée de Fourier rapide, sur place ; la longueur est une puissance de deux.
fn fft(re: &mut [f32], im: &mut [f32], turn: &[(f32, f32)]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j)
        }
    }
    let mut len = 2;
    while len <= n {
        let (half, step) = (len / 2, n / len);
        for s in (0..n).step_by(len) {
            for k in 0..half {
                let ((c, d), a, b) = (turn[k * step], s + k, s + k + half);
                let (x, y) = (re[b] * c - im[b] * d, re[b] * d + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        len *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Shared;
    const RATE: f32 = 48000.0;
    fn tone(hz: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * PI * hz * i as f32 / RATE).sin())
            .collect()
    }
    #[test]
    fn chaque_note_dans_sa_bande() {
        for (b, hz) in [80.0, 250.0, 700.0, 2500.0, 7000.0].into_iter().enumerate() {
            let v = Analyser::new(RATE).push(&tone(hz, 0.5, N));
            assert!(v[b] > 0.99, "{hz} Hz : {v:?}");
            for (i, x) in v.iter().enumerate() {
                assert!(i == b || *x < 0.35, "{hz} Hz déborde sur {i} : {v:?}")
            }
        }
    }
    #[test]
    fn silence_et_volume() {
        let mut a = Analyser::new(RATE);
        assert_eq!(a.push(&vec![0.0; N]), Levels::default());
        assert_eq!(
            a.push(&tone(300.0, 1e-5, N)),
            Levels::default(),
            "un souffle n'est pas de la musique"
        );
        // Dix fois moins fort : les barres montent autant.
        assert!(Analyser::new(RATE).push(&tone(300.0, 0.05, N))[1] > 0.99);
        a.push(&tone(300.0, 0.5, N));
        assert_eq!(
            a.push(&[]),
            Levels::default(),
            "plus rien n'arrive : tout retombe"
        );
        assert_eq!(a.push(&[f32::NAN; 64]), Levels::default());
    }
    #[test]
    fn un_passage_calme_se_voit_puis_se_rattrape() {
        let mut a = Analyser::new(RATE);
        a.push(&tone(80.0, 0.8, N));
        let soft = a.push(&tone(80.0, 0.08, N))[0];
        assert!((0.1..0.5).contains(&soft), "{soft}");
        for _ in 0..200 {
            a.push(&tone(80.0, 0.08, N));
        }
        assert!(a.push(&tone(80.0, 0.08, N))[0] > 0.95);
    }
    /// L'écoute s'ouvre quand on regarde, réveille la barre une fois, et se referme.
    #[test]
    fn ecoute_seulement_si_on_regarde() {
        static OPEN: AtomicU32 = AtomicU32::new(0);
        struct Fake;
        impl Tap for Fake {
            fn rate(&self) -> f32 {
                RATE
            }
            fn read(&mut self, out: &mut Vec<f32>, _: bool) -> Res<()> {
                std::thread::sleep(Duration::from_millis(5));
                out.extend(tone(80.0, 0.5, 1600));
                Ok(())
            }
        }
        impl Drop for Fake {
            fn drop(&mut self) {
                OPEN.fetch_sub(1, Relaxed);
            }
        }
        static WOKEN: AtomicU32 = AtomicU32::new(0);
        let s = Shared::demo();
        let _ = s.wake.set(Box::new(|| {
            WOKEN.fetch_add(1, Relaxed);
        }));
        let c = s.clone();
        std::thread::spawn(move || {
            run(&c, |_| {
                OPEN.fetch_add(1, Relaxed);
                Ok(Fake)
            })
        });
        let until = |f: &dyn Fn() -> bool| {
            (0..400).any(|_| {
                std::thread::sleep(Duration::from_millis(5));
                f()
            })
        };
        std::thread::sleep(Duration::from_millis(40));
        assert!(OPEN.load(Relaxed) == 0 && s.meter.levels().is_none() && !s.meter.busy());
        s.meter.look(1, true);
        s.meter.look(2, true);
        assert!(until(&|| s.meter.levels().is_some_and(|l| l[0] > 0.9)));
        s.meter.look(1, false);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(
            (OPEN.load(Relaxed), WOKEN.load(Relaxed)),
            (1, 1),
            "une seule écoute pour deux barres, un seul réveil"
        );
        s.meter.look(2, false);
        assert!(until(
            &|| OPEN.load(Relaxed) == 0 && s.meter.levels().is_none()
        ));
        assert!(s.meter.busy(), "le bureau l'annonce encore un instant");
    }
    /// Le calcul lui-même : bien moins d'un millième de seconde, trente fois par seconde.
    #[test]
    fn calcul_leger() {
        let (mut a, x, t) = (Analyser::new(RATE), tone(440.0, 0.5, 1600), Instant::now());
        for _ in 0..300 {
            std::hint::black_box(a.push(&x));
        }
        let each = t.elapsed() / 300;
        println!("une mesure : {each:?}");
        assert!(each < Duration::from_millis(3), "{each:?}");
    }
}
