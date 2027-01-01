use super::*;
use std::{net::SocketAddr, time::Instant};

struct Pc {
    s: S,
    dir: PathBuf,
    pont: Option<Pont>,
    at: SocketAddr,
    base: String,
}
impl Drop for Pc {
    fn drop(&mut self) {
        self.pont = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn pc(name: &str, idle: Duration, files: &[(&str, &[u8])]) -> Pc {
    let dir = std::env::temp_dir().join(format!("lucarne-pont-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("reçus")).unwrap();
    let files = files
        .iter()
        .map(|(n, body)| {
            let p = dir.join(n);
            std::fs::write(&p, body).unwrap();
            p
        })
        .collect();
    let s = Shared::demo();
    let hub = Hub::new(&s, dir.join("reçus"), idle, files);
    let h = hub.clone();
    std::thread::spawn(move || Hub::serve(&h, Ipv4Addr::LOCALHOST, None, None).unwrap());
    let pont = Pont(hub);
    let at =
        until(|| matches!(pont.state(), State::Ready { .. }).then(|| pont.0.lock().at)).unwrap();
    Pc {
        s,
        dir,
        at,
        base: format!("/{}", pont.0.token),
        pont: Some(pont),
    }
}
#[track_caller]
fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(x) = f() {
            return x;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "trop long");
        std::thread::sleep(Duration::from_millis(5))
    }
}
impl Pc {
    fn ask(&self, head: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let mut c = TcpStream::connect(self.at).unwrap();
        let length = if head.starts_with("POST") {
            format!("Content-Length: {}\r\n", body.len())
        } else {
            String::new()
        };
        write!(c, "{head} HTTP/1.1\r\nUser-Agent: iPhone\r\n{length}\r\n").unwrap();
        c.write_all(body).unwrap();
        let mut all = vec![];
        c.read_to_end(&mut all).unwrap();
        let end = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let code = String::from_utf8_lossy(&all[9..12]).parse().unwrap();
        (code, all.split_off(end + 4))
    }
    fn get(&self, path: &str) -> (u16, Vec<u8>) {
        self.ask(&format!("GET {}{path}", self.base), b"")
    }
    fn put(&self, lot: &str, n: usize, total: u64, name: &str, body: &[u8]) -> u16 {
        let q = format!("lot={lot}&n={n}&total={total}&nom={}", encode(name));
        self.ask(&format!("POST {}/envoi?{q}", self.base), body).0
    }
    fn received(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.dir.join("reçus"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
    fn jobs(&self) -> Vec<Job> {
        self.s.get().share.jobs.clone()
    }
}

#[test]
fn aller_et_retour() {
    let pc = pc("retour", IDLE, &[("été & 1.txt", b"depuis le PC")]);
    let (code, page) = pc.get("");
    let page = String::from_utf8(page).unwrap();
    assert_eq!(code, 200);
    assert!(page.contains("été &amp; 1.txt"), "le nom, échappé");
    assert!(page.contains("Envoyer depuis l'iPhone"));
    assert!(!page.contains("{{"), "tout est rempli");
    assert_eq!(pc.get("/inter.ttf").1.len(), crate::fonts::INTER.len());
    assert_eq!(pc.get("/f/0"), (200, b"depuis le PC".to_vec()));
    assert_eq!(pc.get("/f/7").0, 404);
    assert!(pc.pont.as_ref().unwrap().seen());

    assert_eq!(pc.put("a", 2, 9, "IMG_1.jpg", b"une"), 200);
    assert_eq!(pc.jobs()[0].stage, Stage::Going, "le lot attend la suite");
    assert_eq!(pc.put("a", 2, 9, "../../.profile", b"deux"), 200);
    assert_eq!(pc.received(), ["IMG_1.jpg", "profile"]);
    // Un même nom n'écrase rien.
    assert_eq!(pc.put("b", 1, 5, "IMG_1.jpg", b"autre"), 200);
    assert_eq!(pc.received(), ["IMG_1 (2).jpg", "IMG_1.jpg", "profile"]);
    let r = pc.dir.join("reçus");
    assert_eq!(std::fs::read(r.join("IMG_1.jpg")).unwrap(), b"une");
    assert_eq!(std::fs::read(r.join("IMG_1 (2).jpg")).unwrap(), b"autre");
    // Dans la main, prêt à glisser ; une ligne par lot dans le panneau.
    let hand = pc.s.get().got.clone().unwrap();
    assert_eq!(hand.files, [r.join("IMG_1 (2).jpg")]);
    let j = pc.jobs();
    assert!(
        j[..2]
            .iter()
            .all(|j| !j.out && j.stage == Stage::Done && j.who == "iPhone")
    );
    assert_eq!(j[1].files, [r.join("IMG_1.jpg"), r.join("profile")]);
}

#[test]
fn sans_le_jeton_rien() {
    let pc = pc("jeton", IDLE, &[("secret.txt", b"x")]);
    for path in ["/", "/f/0", "/0123456789abcdef0123456789abcdef/f/0"] {
        assert_eq!(pc.ask(&format!("GET {path}"), b"").0, 404, "{path}");
    }
    assert_eq!(pc.ask("POST /envoi?lot=a&n=1&total=1&nom=a", b"a").0, 404);
    assert!(pc.received().is_empty() && !pc.pont.as_ref().unwrap().seen());
}

#[test]
fn jamais_partiel() {
    let pc = pc("partiel", IDLE, &[]);
    let mut c = TcpStream::connect(pc.at).unwrap();
    let q = "lot=a&n=1&total=1000&nom=film.mov";
    write!(
        c,
        "POST {}/envoi?{q} HTTP/1.1\r\nContent-Length: 1000\r\n\r\nabc",
        pc.base
    )
    .unwrap();
    until(|| (!pc.received().is_empty()).then_some(()));
    assert!(
        pc.received()[0].ends_with(".part"),
        "caché tant qu'il manque un octet"
    );
    drop(c);
    until(|| matches!(pc.jobs()[0].stage, Stage::Failed(_)).then_some(()));
    assert!(pc.received().is_empty() && pc.s.get().got.is_none());
    // Trop gros pour le disque : refusé avant d'écrire.
    assert_eq!(pc.put("b", 1, u64::MAX, "gros.iso", b"x"), 413);
    assert!(pc.received().is_empty());
}

#[test]
fn ferme_net() {
    let mut pc = pc("ferme", IDLE, &[]);
    let mut c = TcpStream::connect(pc.at).unwrap();
    let q = "lot=a&n=1&total=1000&nom=film.mov";
    write!(
        c,
        "POST {}/envoi?{q} HTTP/1.1\r\nContent-Length: 1000\r\n\r\nabc",
        pc.base
    )
    .unwrap();
    until(|| (!pc.received().is_empty()).then_some(()));
    pc.pont = None;
    until(|| (pc.jobs()[0].stage == Stage::Stopped).then_some(()));
    until(|| pc.received().is_empty().then_some(()));
    until(|| TcpStream::connect(pc.at).is_err().then_some(()));
}

#[test]
fn expire_sans_visite() {
    let pc = pc("expire", Duration::from_millis(150), &[]);
    let p = pc.pont.as_ref().unwrap();
    until(|| matches!(p.state(), State::Expired).then_some(()));
    until(|| TcpStream::connect(pc.at).is_err().then_some(()));
}

#[test]
fn le_lot_en_une_archive() {
    let pc = pc("archive", IDLE, &[("a.txt", b"un"), ("b.txt", b"deux")]);
    let page = String::from_utf8(pc.get("").1).unwrap();
    assert!(page.contains("Tout télécharger (2 fichiers"));
    let (code, body) = pc.get("/tout.zip");
    assert_eq!(code, 200);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(body)).unwrap();
    for (name, want) in [("a.txt", "un"), ("b.txt", "deux")] {
        let mut got = String::new();
        z.by_name(name).unwrap().read_to_string(&mut got).unwrap();
        assert_eq!(got, want)
    }
    until(|| (pc.jobs()[0].stage == Stage::Done).then_some(()));
    assert!(pc.jobs()[0].out);
    // Décoché sur le PC : le lien ne sert plus.
    pc.pont.as_ref().unwrap().offer(vec![pc.dir.join("b.txt")]);
    assert_eq!(pc.get("/f/0").0, 404);
    assert_eq!(pc.get("/f/1"), (200, b"deux".to_vec()));
}

#[test]
fn la_bonne_adresse() {
    let (a, b) = (Ipv4Addr::new(192, 168, 1, 5), Ipv4Addr::new(10, 0, 0, 2));
    let tunnel = Ipv4Addr::new(10, 8, 0, 3);
    assert_eq!(pick(Some(b), &[a, b]), Some(b));
    // Un tunnel emporte le trafic : on reste chez soi.
    assert_eq!(pick(Some(tunnel), &[a]), Some(a));
    assert_eq!(pick(None, &[]), None);
    assert!(real("enp10s0") && real("wlan0") && real("Wi-Fi") && real("Ethernet"));
    for n in [
        "lo",
        "docker0",
        "virbr0",
        "tun0",
        "wg0",
        "tailscale0",
        "vEthernet (WSL)",
    ] {
        assert!(!real(n), "{n}");
    }
}

#[test]
fn la_place_du_lot() {
    let g = 1u64 << 30;
    assert!(!fits(g, 6 * g, true, 5 * g), "refusé dès le premier");
    // 6 Go sur 10 libres : après 5 Go écrits, le dernier passe encore.
    assert!(fits(6 * g, 6 * g, true, 10 * g));
    assert!(fits(g, 6 * g, false, 5 * g));
    assert!(!fits(6 * g, 6 * g, false, 5 * g));
}

#[test]
fn port_dans_la_plage_du_pare_feu() {
    let l = bind(Ipv4Addr::LOCALHOST, Some((53320, 53339))).unwrap();
    assert!((53320..=53339).contains(&l.local_addr().unwrap().port()));
    assert_eq!(decode(&encode("été 100% &.jpg")), "été 100% &.jpg");
}
