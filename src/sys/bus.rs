//! Attendre un message de D-Bus en dormant pour de bon.
//!
//! zbus attend d'ordinaire par `async_io::block_on`. Tant qu'un seul fil y est, celui d'async-io ne se fie plus au noyau :
//! après chaque message, il se rendort et se réveille une dizaine de fois, au cas où. Une écoute sans fin l'y laissait
//! toujours. Ici, le fil qui écoute dort jusqu'à ce qu'on l'appelle, et celui d'async-io, jusqu'au prochain message.
use std::{
    pin::{Pin, pin},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    task::{Context, Poll, Wake, Waker},
    thread::{Thread, park},
};
use zbus::{
    MatchRule, MessageStream, blocking::Connection, connection::Builder,
    export::futures_core::Stream,
};

struct Bell {
    rung: AtomicBool,
    who: Thread,
}
impl Wake for Bell {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref()
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.rung.store(true, SeqCst);
        self.who.unpark()
    }
}
/// Mène `f` au bout sur ce fil, qui dort entre deux appels.
fn rest<F: Future>(f: F) -> F::Output {
    let bell = Arc::new(Bell {
        rung: AtomicBool::new(false),
        who: std::thread::current(),
    });
    let waker = Waker::from(bell.clone());
    let (mut f, mut c) = (pin!(f), Context::from_waker(&waker));
    loop {
        if let Poll::Ready(x) = f.as_mut().poll(&mut c) {
            return x;
        }
        // Appelé pendant qu'on regardait : la sonnette l'a retenu, même si le réveil s'est perdu.
        while !bell.rung.swap(false, SeqCst) {
            park()
        }
    }
}

/// Ouvre une liaison faite pour durer.
pub fn link(b: Builder<'static>) -> zbus::Result<Connection> {
    let c = Connection::from(zbus::block_on(b.internal_executor(false).build())?);
    let turn = c.inner().executor().clone();
    // zbus exige de faire tourner l'exécuteur sans s'arrêter. `is_empty` peut être vrai
    // un instant (verrouillage, Orders qui se rendort) : s'arrêter là, plus personne
    // n'écoute, et `org.lucarne.Shell` reste muet.
    std::thread::Builder::new()
        .name("bus".into())
        .spawn(move || {
            rest(async {
                loop {
                    turn.tick().await
                }
            })
        })?;
    Ok(c)
}

/// Les messages d'une liaison, un par un. La boucle dort entre deux.
pub struct Heard<T = MessageStream>(T);
impl Heard {
    pub fn rule<R>(rule: R, c: &Connection) -> zbus::Result<Self>
    where
        R: TryInto<MatchRule<'static>>,
        R::Error: Into<zbus::Error>,
    {
        let rule = rule.try_into().map_err(Into::into)?;
        zbus::block_on(MessageStream::for_match_rule(rule, c.inner(), Some(64))).map(Heard)
    }
    /// Tout ce qui arrive.
    pub fn all(c: &Connection) -> Self {
        Heard(MessageStream::from(c.inner()))
    }
}
impl Heard<zbus::proxy::SignalStream<'static>> {
    pub fn signal(p: &zbus::blocking::Proxy<'static>, name: &'static str) -> zbus::Result<Self> {
        zbus::block_on(p.inner().receive_signal(name)).map(Heard)
    }
}
impl<T: Stream + Unpin> Iterator for Heard<T> {
    type Item = T::Item;
    fn next(&mut self) -> Option<T::Item> {
        rest(std::future::poll_fn(|c| Pin::new(&mut self.0).poll_next(c)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    /// Appelé avant, pendant ou après s'être endormi : jamais oublié, même si autre chose endort et réveille ce fil.
    #[test]
    fn sonnette_jamais_perdue() {
        for k in 0..300u64 {
            let (mut n, t) = (0, Instant::now());
            rest(std::future::poll_fn(|c| {
                n += 1;
                if n > 3 {
                    return Poll::Ready(());
                }
                let w = c.waker().clone();
                if k % 3 == 0 {
                    w.wake();
                    // Une attente à l'intérieur mange le réveil du fil, pas la sonnette.
                    std::thread::park_timeout(Duration::from_micros(50));
                } else {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_micros(k % 7 * 20));
                        w.wake()
                    });
                }
                Poll::Pending
            }));
            assert!(t.elapsed() < Duration::from_secs(5));
        }
    }
    /// Une liaison durable répond, entend ses signaux, et son fil s'en va avec elle.
    #[test]
    fn liaison_qui_dort() {
        let Ok(b) = Builder::session() else { return };
        let Ok(c) = link(b) else { return };
        let Some(me) = c.unique_name().map(|n| n.to_string()) else {
            return;
        };
        let rule = "type='signal',interface='org.lucarne.Essai'";
        let mut it = Heard::rule(rule, &c).unwrap();
        let far = link(Builder::session().unwrap()).unwrap();
        for n in 0..50u32 {
            far.emit_signal(Some(me.as_str()), "/", "org.lucarne.Essai", "Un", &n)
                .unwrap();
            let m: zbus::Message = it.next().unwrap().unwrap();
            assert_eq!(m.body().deserialize::<u32>().unwrap(), n);
        }
    }
}
