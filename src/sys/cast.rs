//! Qui regarde l'écran. KWin et les portails publient chaque partage ou enregistrement comme un flux PipeWire : on écoute le
//! registre de PipeWire, qui annonce les flux et leurs lecteurs. Rien à relire à intervalles, et aucune image ne passe ici.
//! Le protocole : un en-tête de 16 octets (objet, code et taille, numéro, descripteurs), puis des valeurs « POD ».
use std::{
    collections::HashMap,
    io::{Error, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
};

const REGISTRY: u32 = 2;
/// Un message plus gros n'est pas du protocole : on raccroche au lieu de le garder en mémoire.
const MAX: usize = 1 << 20;

// ---------- valeurs ----------
#[derive(Debug, PartialEq)]
enum Pod<'a> {
    Int(i32),
    Str(&'a str),
    Struct(&'a [u8]),
    Other,
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
/// La valeur en tête de `b`, et ce qui la suit.
fn pod(b: &[u8]) -> Option<(Pod<'_>, &[u8])> {
    let (n, kind) = (u32_at(b, 0)? as usize, u32_at(b, 4)?);
    let body = b.get(8..8usize.checked_add(n)?)?;
    let rest = b.get(8 + n.checked_next_multiple_of(8)?..).unwrap_or(&[]);
    let v = match kind {
        4 => Pod::Int(u32_at(body, 0)? as i32),
        8 => Pod::Str(std::str::from_utf8(body.split(|c| *c == 0).next()?).unwrap_or("")),
        14 => Pod::Struct(body),
        _ => Pod::Other,
    };
    Some((v, rest))
}
struct Pods<'a>(&'a [u8]);
impl<'a> Iterator for Pods<'a> {
    type Item = Pod<'a>;
    fn next(&mut self) -> Option<Pod<'a>> {
        let (v, rest) = pod(self.0)?;
        self.0 = rest;
        Some(v)
    }
}
fn int(o: &mut Vec<u8>, v: i32) {
    for x in [4, 4, v as u32, 0] {
        o.extend(x.to_ne_bytes())
    }
}
fn string(o: &mut Vec<u8>, s: &str) {
    o.extend((s.len() as u32 + 1).to_ne_bytes());
    o.extend(8u32.to_ne_bytes());
    o.extend(s.as_bytes());
    o.push(0);
    o.resize(o.len().next_multiple_of(8), 0)
}
fn nest(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut body = vec![];
    f(&mut body);
    let mut o = (body.len() as u32).to_ne_bytes().to_vec();
    o.extend(14u32.to_ne_bytes());
    o.extend(body);
    o
}

// ---------- ce que PipeWire annonce ----------
#[derive(Default)]
struct Graph {
    clients: HashMap<u32, String>,
    nodes: HashMap<u32, (String, Option<u32>)>, // nom, client
    links: HashMap<u32, (u32, u32)>,            // de, vers
}
/// Un flux d'écran : KWin, ou le portail d'un autre bureau.
fn screen(node: &str) -> bool {
    [
        "kwin-screencast",
        "xdg-desktop-portal",
        "xdph-streaming",
        "gnome-shell",
        "mutter",
    ]
    .iter()
    .any(|p| node.starts_with(p))
}
/// Le bureau lit aussi ces flux, pour les miniatures de ses fenêtres : ce n'est pas un partage.
fn desktop(app: &str) -> bool {
    [
        "plasmashell",
        "kwin_wayland",
        "krunner",
        "lucarne",
        "wireplumber",
        "gnome-shell",
        "xdg-desktop-portal",
    ]
    .iter()
    .any(|p| app.starts_with(p))
}
impl Graph {
    fn add(&mut self, id: u32, kind: &str, p: &HashMap<&str, &str>) {
        let num = |k: &str| p.get(k).and_then(|v| v.parse::<u32>().ok());
        match kind.rsplit(':').next() {
            Some("Client") => {
                // Le vrai nom du programme : une application peut se présenter comme elle veut.
                let comm = num("pipewire.sec.pid")
                    .and_then(|n| std::fs::read_to_string(format!("/proc/{n}/comm")).ok())
                    .map(|s| s.trim().to_owned());
                let name = comm
                    .or_else(|| p.get("application.name").map(|s| s.to_string()))
                    .unwrap_or_default();
                self.clients.insert(id, name);
            }
            Some("Node") => {
                let name = p.get("node.name").copied().unwrap_or_default();
                self.nodes.insert(id, (name.into(), num("client.id")));
            }
            Some("Link") => {
                if let (Some(a), Some(b)) = (num("link.output.node"), num("link.input.node")) {
                    self.links.insert(id, (a, b));
                }
            }
            _ => {}
        }
    }
    fn gone(&mut self, id: u32) {
        self.clients.remove(&id);
        self.nodes.remove(&id);
        self.links.remove(&id);
    }
    /// Les applications qui reçoivent l'écran en ce moment.
    fn watchers(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .links
            .values()
            .filter(|(a, _)| self.nodes.get(a).is_some_and(|n| screen(&n.0)))
            .filter_map(|(_, b)| self.nodes.get(b))
            .map(|(name, client)| {
                client
                    .and_then(|c| self.clients.get(&c))
                    .filter(|n| !n.is_empty())
                    .unwrap_or(name)
                    .clone()
            })
            .filter(|n| !desktop(n))
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

// ---------- la liaison ----------
fn door() -> Option<PathBuf> {
    let dir = ["PIPEWIRE_RUNTIME_DIR", "XDG_RUNTIME_DIR"]
        .iter()
        .find_map(std::env::var_os)?;
    Some(PathBuf::from(dir).join("pipewire-0"))
}
struct Link {
    io: UnixStream,
    seq: u32,
}
impl Link {
    fn send(&mut self, id: u32, code: u32, body: &[u8]) -> Result<(), Error> {
        let mut m = vec![];
        for x in [id, code << 24 | body.len() as u32, self.seq, 0] {
            m.extend(x.to_ne_bytes())
        }
        self.seq += 1;
        m.extend(body);
        self.io.write_all(&m)
    }
}
/// Suit les partages jusqu'à ce que PipeWire raccroche. `tell` reçoit la liste à chaque changement.
pub fn follow(mut tell: impl FnMut(Vec<String>)) -> Result<(), Error> {
    let io = UnixStream::connect(door().ok_or_else(|| Error::other("pas de session"))?)?;
    let mut l = Link { io, seq: 0 };
    l.send(0, 1, &nest(|o| int(o, 3)))?; // bonjour, version 3
    let me = nest(|o| {
        int(o, 1);
        string(o, "application.name");
        string(o, "Lucarne")
    });
    l.send(1, 2, &nest(|o| o.extend(me)))?;
    let list = nest(|o| {
        int(o, 3);
        int(o, REGISTRY as i32)
    });
    l.send(0, 5, &list)?;
    let (mut g, mut last) = (Graph::default(), vec![]);
    let (mut head, mut b) = ([0u8; 16], vec![]);
    loop {
        l.io.read_exact(&mut head)?;
        let id = u32_at(&head, 0).unwrap_or(0);
        let word = u32_at(&head, 4).unwrap_or(0);
        let (code, n) = (word >> 24, (word & 0xff_ffff) as usize);
        if n > MAX {
            return Err(Error::other("message trop gros"));
        }
        b.resize(n, 0);
        l.io.read_exact(&mut b)?;
        let Some((Pod::Struct(args), _)) = pod(&b) else {
            continue;
        };
        let mut a = Pods(args);
        match (id, code) {
            // Il demande si on est là.
            (0, 2) => {
                if let (Some(Pod::Int(x)), Some(Pod::Int(y))) = (a.next(), a.next()) {
                    let back = nest(|o| {
                        int(o, x);
                        int(o, y)
                    });
                    l.send(0, 3, &back)?
                }
            }
            (REGISTRY, 0) => {
                let (Some(Pod::Int(id)), _, Some(Pod::Str(kind)), _, Some(Pod::Struct(props))) =
                    (a.next(), a.next(), a.next(), a.next(), a.next())
                else {
                    continue;
                };
                let mut p = Pods(props);
                p.next();
                let mut map = HashMap::new();
                while let (Some(Pod::Str(k)), Some(Pod::Str(v))) = (p.next(), p.next()) {
                    map.insert(k, v);
                }
                g.add(id as u32, kind, &map)
            }
            (REGISTRY, 1) => {
                if let Some(Pod::Int(id)) = a.next() {
                    g.gone(id as u32)
                }
            }
            _ => continue,
        }
        let now = g.watchers();
        if now != last {
            last = now.clone();
            tell(now)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valeurs_aller_retour() {
        let b = nest(|o| {
            int(o, -7);
            string(o, "node.name");
            string(o, "")
        });
        assert_eq!(b.len() % 8, 0);
        let Some((Pod::Struct(x), [])) = pod(&b) else {
            panic!("une structure et rien après")
        };
        let v: Vec<_> = Pods(x).collect();
        assert_eq!(v, [Pod::Int(-7), Pod::Str("node.name"), Pod::Str("")]);
        // Coupé n'importe où, rien ne tombe.
        for n in 0..b.len() {
            let _ = pod(&b[..n]).map(|x| x.1.len());
            Pods(&b[..n]).count();
        }
        assert!(pod(&[0xff; 64]).is_none());
    }
    #[test]
    fn un_partage_pas_une_miniature() {
        let mut g = Graph::default();
        g.add(
            10,
            "PipeWire:Interface:Client",
            &[("application.name", "kwin_wayland")].into(),
        );
        g.add(
            11,
            "PipeWire:Interface:Client",
            &[("application.name", "plasmashell")].into(),
        );
        g.add(
            12,
            "PipeWire:Interface:Client",
            &[("application.name", "obs")].into(),
        );
        let node =
            |n: &'static str, c: &'static str| HashMap::from([("node.name", n), ("client.id", c)]);
        g.add(
            20,
            "PipeWire:Interface:Node",
            &node("kwin-screencast-DP-1", "10"),
        );
        g.add(21, "PipeWire:Interface:Node", &node("plasmashell", "11"));
        g.add(22, "PipeWire:Interface:Node", &node("obs", "12"));
        g.add(
            23,
            "PipeWire:Interface:Node",
            &node("v4l2_input.webcam", "10"),
        );
        let link = |a: &'static str, b: &'static str| {
            HashMap::from([("link.output.node", a), ("link.input.node", b)])
        };
        g.add(30, "PipeWire:Interface:Link", &link("20", "21"));
        g.add(31, "PipeWire:Interface:Link", &link("23", "22"));
        assert!(g.watchers().is_empty(), "une miniature et une webcam");
        g.add(32, "PipeWire:Interface:Link", &link("20", "22"));
        assert_eq!(g.watchers(), ["obs"]);
        g.gone(32);
        assert!(g.watchers().is_empty());
    }
    /// Avec le PipeWire de la session, ou celui de PIPEWIRE_RUNTIME_DIR : écrit ce qui change pendant dix secondes.
    #[test]
    #[ignore = "demande un PipeWire"]
    fn ecoute_reelle() {
        std::thread::spawn(|| {
            let r = follow(|v| println!("écran vu par {v:?}"));
            println!("fin : {r:?}")
        });
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}
