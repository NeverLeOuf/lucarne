//! Une seule chose joue à la fois : une vidéo démarre, la musique se met en pause, puis reprend quand la vidéo est finie.
//! Un jeu n'est pas un lecteur : il ne se déclare pas au système, et ne coupe donc rien.
use std::time::{Duration, Instant};

/// Un lecteur, tel que le système le décrit.
#[derive(Clone, Debug, Default)]
pub struct Player {
    pub id: String,
    pub track: String,
    pub playing: bool,
    pub over: bool, // arrivé au bout, ou arrêté
}
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Pause(String),
    Play(String),
}
struct Held {
    id: String,
    track: String,
    at: Instant,
    idle: Option<Instant>, // la vidéo ne joue plus depuis
    over: Option<Instant>, // elle est finie ou fermée depuis
    by: Vec<String>, // les lecteurs qui ont joué entre-temps : un vieil onglet en pause ne compte pas
}
#[derive(Default)]
pub struct Turns {
    was: Option<bool>, // une vidéo jouait ; rien : première lecture
    held: Option<Held>,
}
/// Un site enchaîne parfois une autre vidéo après la première : la musique ne s'y glisse pas.
const NEXT: Duration = Duration::from_secs(10);
/// Onglet fermé ou page changée.
const GONE: Duration = Duration::from_secs(4);
/// Le temps qu'un lecteur obéisse.
const OBEY: Duration = Duration::from_millis(1500);
/// Une vidéo laissée en pause plus longtemps est abandonnée : la musique ne resurgit pas une heure après.
const FORGET: Duration = Duration::from_secs(1800);

#[derive(PartialEq)]
enum Sort {
    Music,
    Video,
    Other,
}
fn sort(id: &str) -> Sort {
    let id = id.to_lowercase();
    let has = |v: &[&str]| v.iter().any(|x| id.contains(x));
    if has(&[
        "kdeconnect",
        "playerctld",
        "discord",
        "vesktop",
        "telegram",
        "slack",
        "teams",
        "signal",
        "whatsapp",
        "zoom",
    ]) {
        // La musique du téléphone, un simple relais, et les messageries : un appel n'est pas un morceau.
        Sort::Other
    } else if has(&[
        "chrom",
        "helium",
        "firefox",
        "brave",
        "edge",
        "vivaldi",
        "opera",
        "zen",
        "librewolf",
        "floorp",
        "waterfox",
        "browser",
        "mpv",
        "vlc",
        "haruna",
        "dragonplayer",
        "celluloid",
        "totem",
        "showtime",
        "smplayer",
        "zunevideo",
        "kodi",
        "jellyfin",
        "plex",
        "stremio",
    ]) {
        Sort::Video
    } else {
        Sort::Music
    }
}
impl Turns {
    /// Ce qu'il faut demander maintenant, et quand revenir voir. `call` : le micro sert, ce n'est pas le moment de relancer.
    pub fn step(
        &mut self,
        l: &[Player],
        call: bool,
        now: Instant,
    ) -> (Option<Order>, Option<Duration>) {
        let of = |k: Sort| l.iter().filter(move |p| sort(&p.id) == k);
        let video = of(Sort::Video).any(|p| p.playing);
        // Ce qui jouait déjà quand Lucarne arrive reste comme il est.
        let starts = video && self.was == Some(false);
        self.was = Some(video);
        if let Some(h) = &mut self.held {
            let same = of(Sort::Music).find(|p| p.id == h.id && p.track == h.track);
            // Fermée, changée de titre ou relancée à la main : la personne a repris la main.
            if same.is_none_or(|p| p.playing && now - h.at > OBEY) {
                self.held = None;
                return (None, None);
            }
            if video {
                (h.idle, h.over) = (None, None);
                for p in of(Sort::Video).filter(|p| p.playing) {
                    if !h.by.contains(&p.id) {
                        h.by.push(p.id.clone())
                    }
                }
                return (None, None);
            }
            let idle = now - *h.idle.get_or_insert(now);
            let mut left = l.iter().filter(|p| h.by.contains(&p.id)).peekable();
            let wait = match (left.peek().is_some(), left.all(|p| p.over)) {
                (false, _) => GONE,
                (_, true) => NEXT,
                // En pause au milieu : quelqu'un parle, peut-être. La musique attend la vraie fin.
                _ if idle > FORGET => {
                    self.held = None;
                    return (None, None);
                }
                _ => {
                    h.over = None;
                    return (None, Some(FORGET));
                }
            };
            // Laissée en pause un quart d'heure puis fermée : on compte depuis la fermeture.
            let over = now - *h.over.get_or_insert(now);
            if over < wait {
                return (None, Some(wait - over));
            }
            let id = h.id.clone();
            self.held = None;
            return ((!call).then_some(Order::Play(id)), None);
        }
        if starts && let Some(p) = of(Sort::Music).find(|p| p.playing) {
            self.held = Some(Held {
                id: p.id.clone(),
                track: p.track.clone(),
                at: now,
                idle: None,
                over: None,
                by: (of(Sort::Video).filter(|p| p.playing))
                    .map(|p| p.id.clone())
                    .collect(),
            });
            return (Some(Order::Pause(p.id.clone())), None);
        }
        (None, None)
    }
}

/// Dit une fois pourquoi la musique s'est tue. Ensuite, le geste parle de lui-même.
pub fn tell(s: &crate::state::S, o: &Order) {
    static TOLD: std::sync::Once = std::sync::Once::new();
    if matches!(o, Order::Pause(_)) {
        TOLD.call_once(|| s.toast("Musique en pause le temps de la vidéo"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SPOT: &str = "org.mpris.MediaPlayer2.spotify";
    const WEB: &str = "org.mpris.MediaPlayer2.chromium.instance3106";
    fn p(id: &str, playing: bool, over: bool) -> Player {
        Player {
            id: id.into(),
            track: "x".into(),
            playing,
            over,
        }
    }
    struct Banc(Turns, Instant);
    impl Banc {
        fn at(&mut self, s: u64, l: &[Player]) -> Option<Order> {
            self.0.step(l, false, self.1 + Duration::from_secs(s)).0
        }
    }
    fn banc() -> Banc {
        let mut b = Banc(Turns::default(), Instant::now());
        assert_eq!(b.at(0, &[p(SPOT, true, false)]), None);
        assert_eq!(
            b.at(1, &[p(SPOT, true, false), p(WEB, true, false)]),
            Some(Order::Pause(SPOT.into()))
        );
        b
    }
    #[test]
    fn la_musique_laisse_la_place_puis_revient() {
        let mut b = banc();
        let (off, on) = (p(SPOT, false, false), p(WEB, true, false));
        assert_eq!(
            b.at(1, &[p(SPOT, true, false), on.clone()]),
            None,
            "elle obéit"
        );
        assert_eq!(b.at(60, &[off.clone(), on.clone()]), None);
        // Finie, mais une autre s'enchaîne.
        assert_eq!(b.at(70, &[off.clone(), p(WEB, false, true)]), None);
        assert_eq!(b.at(75, &[off.clone(), on]), None);
        assert_eq!(b.at(100, &[off.clone(), p(WEB, false, true)]), None);
        assert_eq!(
            b.at(111, &[off.clone(), p(WEB, false, true)]),
            Some(Order::Play(SPOT.into()))
        );
        assert_eq!(b.at(112, &[p(SPOT, true, false)]), None);
    }
    #[test]
    fn jamais_contre_la_personne() {
        // Relancée à la main pendant la vidéo : on n'y touche plus.
        let mut b = banc();
        let both = [p(SPOT, true, false), p(WEB, true, false)];
        assert_eq!(b.at(20, &both), None);
        assert_eq!(b.at(30, &both), None);
        assert_eq!(b.at(40, &[p(SPOT, false, false)]), None);
        assert_eq!(b.at(60, &[p(SPOT, false, false)]), None);
        // Vidéo en pause au milieu : silence, jusqu'à ce que l'onglet se ferme.
        let mut b = banc();
        let off = p(SPOT, false, false);
        assert_eq!(b.at(10, &[off.clone(), p(WEB, false, false)]), None);
        assert_eq!(b.at(300, &[off.clone(), p(WEB, false, false)]), None);
        // Une page qui se recharge ferme l'onglet un instant : on compte depuis là.
        assert_eq!(b.at(301, std::slice::from_ref(&off)), None);
        assert_eq!(
            b.at(306, std::slice::from_ref(&off)),
            Some(Order::Play(SPOT.into()))
        );
        // Un autre lecteur, en pause depuis le matin, ne retient pas la musique.
        let mut b = banc();
        let old = p("org.mpris.MediaPlayer2.vlc", false, false);
        let l = [off.clone(), old, p(WEB, false, true)];
        assert_eq!(b.at(10, &l), None);
        assert_eq!(b.at(21, &l), Some(Order::Play(SPOT.into())));
        // Abandonnée : la musique ne resurgit pas.
        let mut b = banc();
        b.at(10, &[off.clone(), p(WEB, false, false)]);
        b.at(2000, &[off.clone(), p(WEB, false, false)]);
        assert_eq!(b.at(2010, std::slice::from_ref(&off)), None);
        // En appel : elle ne se relance pas toute seule.
        let mut b = banc();
        b.at(10, std::slice::from_ref(&off));
        let t = b.1 + Duration::from_secs(20);
        assert_eq!(b.0.step(&[off], true, t).0, None);
    }
    #[test]
    fn ce_qui_ne_compte_pas() {
        let mut b = Banc(Turns::default(), Instant::now());
        // Tout jouait déjà au lancement, puis le téléphone s'en mêle.
        assert_eq!(b.at(0, &[p(SPOT, true, false), p(WEB, true, false)]), None);
        assert_eq!(b.at(1, &[p(SPOT, true, false), p(WEB, false, false)]), None);
        let tel = "org.mpris.MediaPlayer2.kdeconnect.mpris_1";
        assert_eq!(b.at(2, &[p(SPOT, true, false), p(tel, true, false)]), None);
        // Sans musique, une vidéo ne demande rien et ne relance rien.
        assert_eq!(b.at(3, &[p(SPOT, false, false), p(WEB, true, false)]), None);
        assert_eq!(b.at(9, &[p(SPOT, false, false)]), None);
        assert_eq!(b.at(20, &[p(SPOT, false, false)]), None);
    }
}
