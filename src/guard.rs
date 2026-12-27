//! Les pannes : une erreur reste dans la pièce où elle arrive. Ce qui n'est pas gardé ici passe par la reprise complète.
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, PanicHookInfo, catch_unwind},
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum State {
    Bare,
    Held,
    Falling,
}
thread_local! { static STATE: Cell<State> = const { Cell::new(State::Bare) }; }

/// Exécute `f` ; rien si elle est tombée. Ce qu'elle modifiait peut être resté à moitié fait : à l'appelant de repartir à neuf.
pub fn catch<T>(f: impl FnOnce() -> T) -> Option<T> {
    let was = STATE.replace(State::Held);
    let r = catch_unwind(AssertUnwindSafe(f)).ok();
    STATE.set(was);
    r
}
/// Une seconde erreur pendant la chute de la première ne se rattrape pas : le programme s'arrête, quoi qu'on fasse.
fn held() -> bool {
    STATE.replace(State::Falling) == State::Held
}

/// À poser une fois au lancement. Une erreur gardée est seulement notée ; pour une autre, `fatal` remet le bureau en ordre
/// ou relance le programme, puis tout s'arrête : jamais de barre à moitié vivante.
pub fn install(fatal: impl Fn() + Send + Sync + 'static) {
    let (once, old) = (AtomicBool::new(false), std::panic::take_hook());
    std::panic::set_hook(Box::new(move |i| {
        let held = held();
        // Une seule reprise, même si deux fils tombent ensemble : l'autre attend d'être remplacé.
        if !held && once.swap(true, SeqCst) {
            loop {
                std::thread::park()
            }
        }
        old(i);
        note(i, held);
        if held {
            return;
        }
        fatal();
        std::process::abort();
    }));
}
/// Garde la dernière erreur dans un fichier, pour pouvoir la montrer.
fn note(i: &PanicHookInfo, held: bool) {
    let t = format!(
        "{} · Lucarne {} · {} · {}\n{i}\n",
        chrono::Local::now().format("%d/%m/%Y %H:%M:%S"),
        env!("CARGO_PKG_VERSION"),
        std::thread::current().name().unwrap_or("?"),
        if held { "rattrapée" } else { "arrêt" }
    );
    let _ = std::fs::create_dir_all(crate::state::data_dir());
    let _ = std::fs::write(crate::state::data_dir().join("plantage.txt"), t);
}

/// Attente avant de réessayer : elle double à chaque échec, et repart du début après une minute sans souci.
pub struct Retry {
    fails: u32,
    since: Instant,
}
impl Retry {
    pub fn new() -> Retry {
        Retry {
            fails: 0,
            since: Instant::now(),
        }
    }
    pub fn fell(&mut self) -> Duration {
        if self.since.elapsed() > Duration::from_secs(60) {
            self.fails = 0
        }
        self.fails += 1;
        let wait = Duration::from_secs(2 << (self.fails - 1).min(7));
        self.since = Instant::now() + wait;
        wait
    }
    /// Échecs de suite.
    pub fn fails(&self) -> u32 {
        self.fails
    }
}

/// Fait tomber une pièce choisie, pour vérifier que les autres tiennent.
#[cfg(test)]
pub mod trap {
    use std::cell::Cell;
    thread_local! { pub static ON: Cell<&'static str> = const { Cell::new("") }; }
    pub fn here(name: &str) {
        if ON.get() == name {
            std::panic::panic_any("piège")
        }
    }
}

/// Un service qui sait repartir de zéro : s'il tombe, il revient seul, et les autres n'en savent rien.
pub fn service(name: &str, f: impl Fn() + Send + 'static) {
    crate::services::spawn(name, move || {
        let mut r = Retry::new();
        while catch(&f).is_none() {
            std::thread::sleep(r.fell())
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn une_erreur_reste_chez_elle() {
        assert_eq!(catch(|| 3), Some(3));
        assert!(STATE.get() == State::Bare);
        assert!(catch(|| -> u8 { std::panic::panic_any("essai") }).is_none());
        assert!(
            STATE.get() == State::Bare,
            "la suivante hors d'ici n'est plus gardée"
        );
        // Une pièce dans une pièce : la première rattrapée laisse la seconde gardée.
        catch(|| {
            assert!(catch(|| std::panic::panic_any("dedans")).is_none());
            assert!(STATE.get() == State::Held)
        })
        .unwrap();
        // Une erreur pendant la chute d'une autre n'est plus gardée : le crochet doit remettre le bureau en ordre.
        catch(|| {
            assert!(held());
            assert!(!held())
        })
        .unwrap();
        assert!(!held());
        STATE.set(State::Bare);
    }
    #[test]
    fn attente_qui_double() {
        let mut r = Retry::new();
        assert_eq!([(); 3].map(|_| r.fell().as_secs()), [2, 4, 8]);
        for _ in 0..20 {
            r.fell();
        }
        assert_eq!(r.fell().as_secs(), 256);
        r.since = Instant::now().checked_sub(Duration::from_secs(61)).unwrap();
        assert_eq!((r.fell().as_secs(), r.fails()), (2, 1));
    }
}
