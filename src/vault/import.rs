//! Faire venir ses comptes d'une autre application : l'export de Google Authenticator (un ou plusieurs QR codes), un fichier de
//! 2FAS, Aegis, Bitwarden ou Proton, ou une simple liste de liens `otpauth://`. Aucun message ne répète une clé.
use super::*;
use serde_json::Value;
use std::path::Path;

/// Ce qu'on a su lire.
#[derive(Debug, Default)]
pub struct Haul {
    pub found: Vec<Account>,
    /// Comptes lus mais pas gérés (codes à compteur, Steam…).
    pub skipped: usize,
    /// Export de Google en plusieurs QR codes : (numéro de l'export, rang de celui-ci, total).
    pub part: Option<(i64, usize, usize)>,
}
/// Un export de plus ne tient pas dans la vraie vie, et borne ce qu'un fichier piégé peut coûter.
const MOST: usize = 1000;
const LOCKED: &str = "Cet export est protégé par un mot de passe : refais-le sans chiffrement";

pub fn is_group(t: &str) -> bool {
    t.trim_start()
        .get(..18)
        .is_some_and(|x| x.eq_ignore_ascii_case("otpauth-migration:"))
}

impl Haul {
    fn take(&mut self, site: &str, raw: &str) {
        if self.found.len() + self.skipped >= MOST {
            return;
        }
        match parse(site, raw) {
            Ok(a) if self.found.iter().any(|b| b.key == a.key) => {}
            Ok(a) => self.found.push(a),
            Err(_) => self.skipped += 1,
        }
    }
    fn merge(&mut self, o: Haul) {
        self.skipped += o.skipped;
        self.part = o.part.or(self.part);
        for a in o.found {
            if !self.found.iter().any(|b| b.key == a.key) {
                self.found.push(a)
            }
        }
    }
    fn checked(self) -> Result<Haul, String> {
        match (self.found.is_empty(), self.skipped) {
            (false, _) => Ok(self),
            (true, 0) => Err("Aucun compte trouvé dans cet export".into()),
            (true, _) => {
                Err("Aucun de ces comptes ne donne un code qui change avec l'heure".into())
            }
        }
    }
}

// ---------- Google Authenticator ----------
fn unbase64(s: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut v = Zeroizing::new(Vec::with_capacity(s.len()));
    let (mut acc, mut n) = (0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let x = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            // Un « + » mal recopié d'une adresse devient une espace ; l'écriture « url » a ses propres signes.
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6 | x as u32) & 0x3fff;
        n += 6;
        if n >= 8 {
            n -= 8;
            v.push((acc >> n) as u8)
        }
    }
    Some(v)
}
/// Un champ protobuf : son numéro et ce qu'il porte.
enum Field<'a> {
    Num(u64),
    Bytes(&'a [u8]),
}
fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let (x, rest) = b.split_first()?;
        *b = rest;
        v |= ((x & 0x7f) as u64) << (7 * i);
        if x & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}
fn cut<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, rest) = b.split_at_checked(n)?;
    *b = rest;
    Some(a)
}
fn fields(mut b: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    let mut v = vec![];
    while !b.is_empty() {
        let tag = varint(&mut b)?;
        let f = match tag & 7 {
            0 => Field::Num(varint(&mut b)?),
            1 => {
                cut(&mut b, 8)?;
                continue;
            }
            2 => {
                let n = varint(&mut b)?.try_into().ok()?;
                Field::Bytes(cut(&mut b, n)?)
            }
            5 => {
                cut(&mut b, 4)?;
                continue;
            }
            _ => return None,
        };
        v.push((tag >> 3, f))
    }
    Some(v)
}
fn google(link: &str) -> Result<Haul, String> {
    const BAD: &str = "Ce QR code d'export est incomplet ou abîmé";
    let data = link
        .split_once('?')
        .and_then(|(_, q)| q.split('&').find_map(|p| p.strip_prefix("data=")))
        .ok_or(BAD)?;
    let raw = unbase64(&Zeroizing::new(unescape(data))).ok_or(BAD)?;
    let (mut haul, mut part) = (Haul::default(), (0i64, 0usize, 1usize));
    for (n, f) in fields(&raw).ok_or(BAD)? {
        match (n, f) {
            (1, Field::Bytes(one)) => {
                let (mut a, mut name, mut kind) = (blank(), String::new(), 2);
                for (n, f) in fields(one).ok_or(BAD)? {
                    match (n, f) {
                        (1, Field::Bytes(b)) => a.key = Arc::new(Zeroizing::new(b.to_vec())),
                        (2, Field::Bytes(b)) => name = String::from_utf8_lossy(b).into_owned(),
                        (3, Field::Bytes(b)) => a.site = String::from_utf8_lossy(b).into_owned(),
                        (4, Field::Num(x)) => {
                            a.algo = match x {
                                0 | 1 => Algo::Sha1,
                                2 => Algo::Sha256,
                                3 => Algo::Sha512,
                                _ => {
                                    kind = 1;
                                    continue;
                                }
                            }
                        }
                        (5, Field::Num(2)) => a.digits = 8,
                        // 1 : un code à compteur, qui ne dépend pas de l'heure.
                        (6, Field::Num(1)) => kind = 1,
                        _ => {}
                    }
                }
                let (who, login) = name.split_once(':').unwrap_or(("", &name));
                if a.site.trim().is_empty() {
                    a.site = who.to_owned()
                }
                a.login = login.to_owned();
                match finish(a) {
                    Ok(a) if kind == 2 => {
                        if !haul.found.iter().any(|b| b.key == a.key) {
                            haul.found.push(a)
                        }
                    }
                    _ => haul.skipped += 1,
                }
            }
            (3, Field::Num(n)) => part.2 = (n as usize).clamp(1, 100),
            (4, Field::Num(n)) => part.1 = (n as usize).min(99),
            (5, Field::Num(n)) => part.0 = n as i64,
            _ => {}
        }
    }
    haul.part = (part.2 > 1).then_some(part);
    Ok(haul)
}

// ---------- fichiers ----------
/// Le texte d'une clé lu dans un fichier ne traîne pas en mémoire.
fn wipe(v: &mut Value) {
    match v {
        Value::String(s) => zeroize::Zeroize::zeroize(s),
        Value::Array(a) => a.iter_mut().for_each(wipe),
        Value::Object(o) => o.iter_mut().for_each(|(_, v)| wipe(v)),
        _ => {}
    }
}
fn txt<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}
/// Un compte dont l'export donne les morceaux un par un.
fn pieces(haul: &mut Haul, site: &str, login: &str, key: &str, v: &Value) {
    let kind = [txt(v, "tokenType"), txt(v, "type")].join("");
    if !kind.is_empty() && !kind.eq_ignore_ascii_case("totp") {
        return haul.skipped += 1;
    }
    let num = |k: &str, d: u64| v.get(k).and_then(Value::as_u64).unwrap_or(d);
    let algo = [txt(v, "algorithm"), txt(v, "algo")].join("");
    let algo = if algo.is_empty() { "SHA1" } else { &algo };
    let link = Zeroizing::new(format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&algorithm={}&digits={}&period={}",
        escape(site),
        escape(login),
        escape(key),
        escape(site),
        algo.replace('-', ""),
        num("digits", 6),
        num("period", 30),
    ));
    haul.take("", &link)
}
/// Tout lien de compte, où qu'il soit : Proton, et les formats qu'on ne connaît pas encore.
fn links(haul: &mut Haul, v: &Value) {
    match v {
        Value::String(s) if is_key(s) => {
            if let Ok(h) = line(s) {
                haul.merge(h)
            } else {
                haul.skipped += 1
            }
        }
        Value::Array(a) => a.iter().for_each(|v| links(haul, v)),
        Value::Object(o) => o.values().for_each(|v| links(haul, v)),
        _ => {}
    }
}
fn json(v: &Value) -> Result<Haul, String> {
    let mut haul = Haul::default();
    let list = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned();
    if v.get("encrypted").and_then(Value::as_bool) == Some(true)
        || (v.get("header").is_some() && v.get("db").is_some_and(Value::is_string))
        || (!txt(v, "servicesEncrypted").is_empty())
    {
        return Err(LOCKED.into());
    }
    if let Some(all) = list(v, "services") {
        // 2FAS
        for mut x in all {
            let otp = x.get("otp").cloned().unwrap_or(Value::Null);
            let site = [txt(&otp, "issuer"), txt(&x, "name")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_owned();
            pieces(
                &mut haul,
                &site,
                txt(&otp, "account"),
                txt(&x, "secret"),
                &otp,
            );
            wipe(&mut x)
        }
    } else if let Some(all) = v.get("db").and_then(|d| list(d, "entries")) {
        // Aegis
        for mut x in all {
            let mut info = x.get("info").cloned().unwrap_or(Value::Null);
            if let (Value::Object(o), Some(t)) = (&mut info, x.get("type")) {
                o.insert("type".into(), t.clone());
            }
            let (site, name) = (txt(&x, "issuer"), txt(&x, "name"));
            let (site, name) = if site.is_empty() {
                (name, "")
            } else {
                (site, name)
            };
            pieces(&mut haul, site, name, txt(&info, "secret"), &info);
            wipe(&mut info);
            wipe(&mut x)
        }
    } else if let Some(all) = list(v, "items") {
        // Bitwarden : la clé seule, ou un lien. La plupart des éléments n'en ont pas.
        for mut x in all {
            if let Some(login) = x.get("login") {
                let key = txt(login, "totp");
                if is_key(key) {
                    haul.take(txt(&x, "name"), key);
                    if let Some(a) = haul.found.last_mut()
                        && a.login.is_empty()
                    {
                        a.login = txt(login, "username").to_owned()
                    }
                } else if key.contains("://") {
                    haul.skipped += 1
                } else if !key.is_empty() {
                    pieces(
                        &mut haul,
                        txt(&x, "name"),
                        txt(login, "username"),
                        key,
                        &Value::Null,
                    )
                }
            }
            wipe(&mut x)
        }
    } else {
        links(&mut haul, v)
    }
    Ok(haul)
}
/// Un lien, d'un compte ou de tout un groupe.
fn line(t: &str) -> Result<Haul, String> {
    if is_group(t) {
        return google(t.trim());
    }
    let mut h = Haul::default();
    h.take("", t);
    Ok(h)
}
/// Tout ce qu'un export peut contenir : du JSON, ou des liens ligne par ligne.
pub fn text(t: &str) -> Result<Haul, String> {
    let t = t.trim_start_matches('\u{feff}').trim();
    if t.starts_with(['{', '[']) {
        let mut v: Value = serde_json::from_str(t).map_err(|_| "Ce fichier est abîmé")?;
        let r = json(&v);
        wipe(&mut v);
        return r?.checked();
    }
    let mut haul = Haul::default();
    for l in t.lines().filter(|l| is_key(l)) {
        haul.merge(line(l)?)
    }
    haul.checked()
}
/// Un fichier d'export, ou l'image d'un QR code. Ne jamais appeler depuis l'interface.
pub fn file(p: &Path) -> Result<Haul, String> {
    const BIG: u64 = 32 << 20;
    if std::fs::metadata(p).map_err(|_| "Fichier illisible")?.len() > BIG {
        return Err("Ce fichier est trop gros pour un export".into());
    }
    let b = Zeroizing::new(std::fs::read(p).map_err(|_| "Fichier illisible")?);
    if b.starts_with(b"PK") {
        return Err("Décompresse d'abord cette archive, puis choisis le fichier .json".into());
    }
    if let Ok(img) = image::load_from_memory(&b) {
        let img = img.to_luma8();
        return codes(crate::qr::read(img.width(), img.height(), img.as_raw()));
    }
    match std::str::from_utf8(&b) {
        Ok(t) if t.trim_start().starts_with("-----BEGIN PGP") => Err(LOCKED.into()),
        Ok(t) => text(t),
        Err(_) => Err("Ce fichier n'est ni un export, ni une image".into()),
    }
}
/// Les QR codes d'une image.
pub fn codes(all: Vec<String>) -> Result<Haul, String> {
    if all.is_empty() {
        return Err("Aucun QR code lisible ici : cadre-le de plus près, bien net".into());
    }
    let mut haul = Haul::default();
    for c in all.iter().filter(|c| is_key(c)) {
        haul.merge(line(c)?)
    }
    if haul.found.is_empty() && haul.skipped == 0 {
        return Err("Ce QR code n'est pas une clé de connexion".into());
    }
    haul.checked()
}

// ---------- ranger ----------
/// Range tout, à la suite, et le raconte. Ne jamais appeler depuis l'interface : le trousseau peut demander son mot de passe.
pub fn keep(s: &S, haul: Haul) -> Result<String, String> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if s.get().vault.state != State::Ready {
        return Err("Le trousseau n'est pas ouvert : ouvre-le, puis recommence".into());
    }
    let (mut new, mut known, mut err) = (0, 0, None);
    for mut a in haul.found {
        if s.get().vault.list.iter().any(|b| b.key == a.key) {
            known += 1;
            continue;
        }
        a.id = fresh_id()?;
        match store(&a) {
            Ok(()) => {
                new += 1;
                change(s, |v| v.list.push(a))
            }
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    if new > 0 {
        s.set(|c| c.vault = true)
    }
    let many = |n: usize| if n > 1 { "s" } else { "" };
    if let Some(e) = err {
        return Err(if new > 0 {
            format!("{new} compte{} ajouté{}, puis : {e}", many(new), many(new))
        } else {
            e
        });
    }
    let mut say = match new {
        0 => "Rien de nouveau".to_owned(),
        n => format!("{n} compte{} ajouté{} au coffre", many(n), many(n)),
    };
    if known > 0 {
        say += &format!(" · {known} déjà là")
    }
    if haul.skipped > 0 {
        say += &format!(" · {} non géré{}", haul.skipped, many(haul.skipped))
    }
    if let Some((_, i, n)) = haul.part {
        say += &format!(" · QR code {} sur {n}", i + 1)
    }
    Ok(say)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Deux comptes et un code à compteur, encodés à la main comme le fait Google Authenticator.
    fn export() -> String {
        fn field(n: u8, b: &[u8]) -> Vec<u8> {
            [&[n << 3 | 2, b.len() as u8][..], b].concat()
        }
        let one = |key: &[u8], name: &str, site: &str, rest: &[u8]| {
            [
                field(1, key),
                field(2, name.as_bytes()),
                field(3, site.as_bytes()),
                rest.to_vec(),
            ]
            .concat()
        };
        let mut b = vec![];
        for x in [
            one(
                b"Hello!\xde\xad\xbe\xef",
                "GitHub:zoe",
                "GitHub",
                &[0x20, 1, 0x28, 1, 0x30, 2],
            ),
            one(
                b"0123456789abcdef",
                "Banque:moi",
                "",
                &[0x20, 2, 0x28, 2, 0x30, 2],
            ),
            one(b"compteur-hotp", "vieux", "Vieux", &[0x30, 1, 0x38, 4]),
        ] {
            b.extend(field(1, &x))
        }
        b.extend([0x10, 1, 0x18, 2, 0x20, 1, 0x28, 42]);
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::from("otpauth-migration://offline?data=");
        for c in b.chunks(3) {
            let v = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i > c.len() {
                    s.push_str("%3D")
                } else {
                    match T[(v >> (18 - 6 * i)) as usize & 63] {
                        b'+' => s.push_str("%2B"),
                        b'/' => s.push_str("%2F"),
                        x => s.push(x as char),
                    }
                }
            }
        }
        s
    }
    #[test]
    fn export_de_google() {
        let h = text(&export()).unwrap();
        assert_eq!((h.found.len(), h.skipped, h.part), (2, 1, Some((42, 1, 2))));
        let (a, b) = (&h.found[0], &h.found[1]);
        assert_eq!(
            (a.site.as_str(), a.login.as_str(), a.digits),
            ("GitHub", "zoe", 6)
        );
        assert_eq!(a.code(59), parse("x", "JBSWY3DPEHPK3PXP").unwrap().code(59));
        assert_eq!((b.site.as_str(), b.login.as_str()), ("Banque", "moi"));
        assert_eq!((b.algo, b.digits), (Algo::Sha256, 8));
        // Coupé n'importe où : un refus propre, jamais une panne ni une clé répétée.
        let e = export();
        for n in 0..e.len() {
            if let Err(m) = text(&e[..n]) {
                assert!(!m.contains("data"), "{m}")
            }
        }
    }
    #[test]
    fn fichiers_des_autres_applications() {
        let is = |t: &str, want: &[(&str, &str)], skipped: usize| {
            let h = text(t).unwrap();
            let got: Vec<_> = h.found.iter().map(|a| (&*a.site, &*a.login)).collect();
            assert_eq!((got.as_slice(), h.skipped), (want, skipped), "{t}")
        };
        is(
            r#"{"services":[{"name":"GitHub","secret":"JBSWY3DPEHPK3PXP","otp":{"account":"zoe","issuer":"GitHub","digits":6,"period":30,"algorithm":"SHA1","tokenType":"TOTP"}},{"name":"Steam","secret":"KRSXG5DSNFXGOIDB","otp":{"tokenType":"STEAM"}}],"schemaVersion":4}"#,
            &[("GitHub", "zoe")],
            1,
        );
        is(
            r#"{"version":1,"header":{"slots":null,"params":null},"db":{"version":3,"entries":[{"type":"totp","name":"zoe","issuer":"Discord","info":{"secret":"JBSWY3DPEHPK3PXP","algo":"SHA256","digits":8,"period":60}},{"type":"hotp","name":"x","issuer":"y","info":{"secret":"KRSXG5DSNFXGOIDB","counter":1}}]}}"#,
            &[("Discord", "zoe")],
            1,
        );
        is(
            r#"{"encrypted":false,"items":[{"name":"Google","login":{"username":"zoe@exemple.fr","totp":"jbsw y3dp ehpk 3pxp"}},{"name":"Sans code","login":{"username":"a","totp":null}},{"name":"Note"},{"name":"Banque","login":{"username":"zoe","totp":"otpauth://totp/Banque?secret=KRSXG5DSNFXGOIDB"}},{"name":"Jeu","login":{"totp":"steam://KRSXG5DSNFXGOIDB"}}]}"#,
            &[("Google", "zoe@exemple.fr"), ("Banque", "Banque")],
            1,
        );
        // Proton Pass, puis Proton Authenticator.
        is(
            r#"{"version":"1.2","vaults":{"a":{"items":[{"data":{"metadata":{"name":"GitHub"},"content":{"totpUri":"otpauth://totp/GitHub:zoe?secret=JBSWY3DPEHPK3PXP&issuer=GitHub"}}},{"data":{"content":{"totpUri":""}}}]}}}"#,
            &[("GitHub", "zoe")],
            0,
        );
        is(
            r#"{"version":1,"entries":[{"id":"1","content":{"uri":"otpauth://totp/a:b?secret=JBSWY3DPEHPK3PXP","entry_type":"Totp"}}]}"#,
            &[("a", "b")],
            0,
        );
        is(
            "# mes comptes\r\notpauth://totp/a:b?secret=JBSWY3DPEHPK3PXP\r\n\r\notpauth://totp/c:d?secret=KRSXG5DSNFXGOIDB\notpauth://totp/a:b?secret=JBSWY3DPEHPK3PXP",
            &[("a", "b"), ("c", "d")],
            0,
        );
        for locked in [
            r#"{"encrypted":true,"items":[]}"#,
            r#"{"version":1,"header":{"slots":[]},"db":"AAAA"}"#,
            r#"{"services":[],"servicesEncrypted":"AAAA:BBBB"}"#,
        ] {
            assert_eq!(text(locked).unwrap_err(), LOCKED)
        }
        for bad in ["", "bonjour", "{", "[]", r#"{"items":[]}"#] {
            assert!(text(bad).is_err(), "{bad}")
        }
    }
    /// D'un QR code dans une image jusqu'au coffre ; une deuxième fois n'ajoute rien.
    #[test]
    fn du_qr_au_coffre() {
        let link = "otpauth://totp/GitHub:moi?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        let q = crate::qr::encode(link).unwrap();
        let n = (q.size + 8) * 5;
        let img = image::GrayImage::from_fn(n as u32, n as u32, |x, y| {
            let (x, y) = (
                (x as usize / 5).wrapping_sub(4),
                (y as usize / 5).wrapping_sub(4),
            );
            image::Luma([if x < q.size && y < q.size && q.at(x, y) {
                10
            } else {
                240
            }])
        });
        let p = std::env::temp_dir().join(format!("lucarne-import-{}.png", std::process::id()));
        img.save(&p).unwrap();
        let s = Shared::demo();
        s.get().vault = Arc::new(Vault {
            state: State::Ready,
            list: vec![],
        });
        assert_eq!(
            keep(&s, file(&p).unwrap()).unwrap(),
            "1 compte ajouté au coffre"
        );
        assert_eq!(
            keep(&s, file(&p).unwrap()).unwrap(),
            "Rien de nouveau · 1 déjà là"
        );
        let _ = std::fs::remove_file(p);
        assert_eq!(s.get().vault.list.len(), 1);
    }
    /// Un vrai fichier, à la main : `LUCARNE_EXPORT=… cargo test export_reel -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn export_reel() {
        let Some(p) = std::env::var_os("LUCARNE_EXPORT") else {
            return;
        };
        let t = Instant::now();
        let h = file(Path::new(&p)).unwrap();
        println!(
            "{} comptes, {} non gérés, {:?} en {:?}",
            h.found.len(),
            h.skipped,
            h.part,
            t.elapsed()
        )
    }
}
