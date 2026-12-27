//! De quoi parler à un appareil du réseau : une identité, une liaison chiffrée, et juste assez de HTTP.
//! Personne ne garantit ces certificats : c'est leur empreinte qui dit à qui l'on parle, comme le veut LocalSend.
use aws_lc_rs::{digest, rand};
use rustls::{
    CertificateError, ClientConfig, Connection, DigitallySignedStruct, DistinguishedName, Error,
    ServerConfig, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// Une attente du réseau se découpe en pas de cette durée, pour pouvoir y renoncer entre deux.
const STEP: Duration = Duration::from_millis(250);
/// Un en-tête plus long n'a rien d'honnête.
const HEAD: usize = 16 << 10;

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    let v: Option<Vec<u8>> = s
        .as_bytes()
        .chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect();
    v.filter(|v| !v.is_empty())
}
/// Un mot que personne ne devine.
pub fn secret() -> Result<String, String> {
    let mut b = [0; 16];
    rand::fill(&mut b).map_err(|_| "Pas de hasard disponible")?;
    Ok(hex(&b))
}
/// L'empreinte d'un fichier, calculée au fil de sa réception.
pub struct Sum(digest::Context);
impl Sum {
    pub fn new() -> Sum {
        Sum(digest::Context::new(&digest::SHA256))
    }
    pub fn add(&mut self, b: &[u8]) {
        self.0.update(b)
    }
    pub fn end(self) -> String {
        hex(self.0.finish().as_ref())
    }
}
fn print(cert: &CertificateDer) -> String {
    hex(digest::digest(&digest::SHA256, cert).as_ref())
}

/// Ce PC, tel que les autres appareils le reconnaissent d'une fois à l'autre.
pub struct Identity {
    pub print: String,
    cert: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
    crypto: Arc<CryptoProvider>,
}
#[derive(Serialize, Deserialize, Default)]
struct Kept {
    cert: String,
    key: String,
}
impl Identity {
    /// Celle du fichier, ou une neuve.
    pub fn load(p: &Path) -> Result<Identity, String> {
        let k: Kept = crate::state::load(p);
        if let (Some(c), Some(k)) = (unhex(&k.cert), unhex(&k.key)) {
            return Ok(Identity::of(c, k));
        }
        let me = Identity::new()?;
        let kept = Kept {
            cert: hex(&me.cert),
            key: hex(me.key.secret_pkcs8_der()),
        };
        crate::state::save_private(p, &kept);
        Ok(me)
    }
    fn of(cert: Vec<u8>, key: Vec<u8>) -> Identity {
        let cert = CertificateDer::from(cert);
        Identity {
            print: print(&cert),
            cert,
            key: key.into(),
            crypto: Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
        }
    }
    /// RSA 2048, comme LocalSend : les vieux téléphones n'ont jamais vu autre chose.
    pub fn new() -> Result<Identity, String> {
        let e = |e: rcgen::Error| e.to_string();
        let key =
            rcgen::KeyPair::generate_rsa_for(&rcgen::PKCS_RSA_SHA256, rcgen::RsaKeySize::_2048)
                .map_err(e)?;
        let mut p = rcgen::CertificateParams::default();
        p.distinguished_name = rcgen::DistinguishedName::new();
        p.distinguished_name
            .push(rcgen::DnType::CommonName, "LocalSend User");
        let cert = p.self_signed(&key).map_err(e)?;
        Ok(Identity::of(cert.der().to_vec(), key.serialize_der()))
    }
    pub fn server(&self) -> Result<Arc<ServerConfig>, String> {
        let any = Arc::new(Known {
            crypto: self.crypto.clone(),
            print: None,
        });
        let mut c = ServerConfig::builder_with_provider(self.crypto.clone())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_client_cert_verifier(any)
            .with_single_cert(vec![self.cert.clone()], self.key.clone_key().into())
            .map_err(|e| e.to_string())?;
        c.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(c))
    }
    fn client(&self, print: &str) -> Result<Arc<ClientConfig>, String> {
        let one = Arc::new(Known {
            crypto: self.crypto.clone(),
            print: Some(print.to_ascii_uppercase()),
        });
        let mut c = ClientConfig::builder_with_provider(self.crypto.clone())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .dangerous()
            .with_custom_certificate_verifier(one)
            .with_client_auth_cert(vec![self.cert.clone()], self.key.clone_key().into())
            .map_err(|e| e.to_string())?;
        c.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(c))
    }
}

/// Vérifie qu'en face, on possède bien le certificat montré ; et, si on l'attend, que c'est le bon.
#[derive(Debug)]
struct Known {
    crypto: Arc<CryptoProvider>,
    print: Option<String>,
}
impl ServerCertVerifier for Known {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer,
        _: &[CertificateDer],
        _: &ServerName,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if self.print.as_ref().is_some_and(|p| *p != print(cert)) {
            return Err(CertificateError::ApplicationVerificationFailure.into());
        }
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(m, c, d, &self.crypto.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(m, c, d, &self.crypto.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.crypto
            .signature_verification_algorithms
            .supported_schemes()
    }
}
impl ClientCertVerifier for Known {
    /// Les anciennes versions de LocalSend n'en montrent pas.
    fn client_auth_mandatory(&self) -> bool {
        false
    }
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        _: &CertificateDer,
        _: &[CertificateDer],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        ServerCertVerifier::verify_tls12_signature(self, m, c, d)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        ServerCertVerifier::verify_tls13_signature(self, m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ServerCertVerifier::supported_verify_schemes(self)
    }
}

type Stop = Box<dyn Fn() -> bool + Send>;
/// Une liaison chiffrée. Un silence trop long la coupe, et `stop` permet d'y renoncer à tout moment.
pub struct Link {
    tls: Connection,
    tcp: TcpStream,
    pub idle: Duration,
    pub stop: Stop,
    last: Instant,
    ahead: Vec<u8>, // lu avec l'en-tête, pas encore rendu
}
/// Ce qu'il reste à lire d'un corps.
#[derive(Debug, PartialEq)]
pub enum Left {
    Bytes(u64),
    Chunk(u64),
    Close,
}
/// Première ligne et corps annoncé.
pub struct Head {
    pub first: String,
    pub left: Left,
}
impl Link {
    fn new(tls: Connection, tcp: TcpStream, idle: Duration, stop: Stop) -> io::Result<Link> {
        tcp.set_read_timeout(Some(STEP))?;
        tcp.set_write_timeout(Some(STEP))?;
        tcp.set_nodelay(true)?;
        Ok(Link {
            tls,
            tcp,
            idle,
            stop,
            last: Instant::now(),
            ahead: vec![],
        })
    }
    pub fn accept(cfg: Arc<ServerConfig>, tcp: TcpStream, stop: Stop) -> io::Result<Link> {
        let c = rustls::ServerConnection::new(cfg).map_err(io::Error::other)?;
        Link::new(c.into(), tcp, Duration::from_secs(10), stop)
    }
    /// Appelle un appareil dont on connaît l'empreinte : un autre à la même adresse ne recevrait rien.
    pub fn call(me: &Identity, at: SocketAddr, print: &str, stop: Stop) -> io::Result<Link> {
        let cfg = me.client(print).map_err(io::Error::other)?;
        let c = rustls::ClientConnection::new(cfg, ServerName::IpAddress(at.ip().into()))
            .map_err(io::Error::other)?;
        let tcp = TcpStream::connect_timeout(&at, Duration::from_secs(3))?;
        Link::new(c.into(), tcp, Duration::from_secs(10), stop)
    }
    /// L'empreinte de celui d'en face, une fois la conversation commencée.
    pub fn who(&self) -> Option<String> {
        self.tls.peer_certificates()?.first().map(print)
    }
    /// Fait avancer la liaison d'un pas. Rien venu à temps : on attend encore, sauf si c'est trop long.
    fn turn(&mut self) -> io::Result<()> {
        match self.tls.complete_io(&mut self.tcp) {
            Ok(_) => self.last = Instant::now(),
            Err(e) => {
                let slow = [
                    ErrorKind::WouldBlock,
                    ErrorKind::TimedOut,
                    ErrorKind::Interrupted,
                ];
                if !slow.contains(&e.kind()) || self.last.elapsed() > self.idle {
                    return Err(e);
                }
            }
        }
        if (self.stop)() {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        Ok(())
    }
    fn raw(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if !self.ahead.is_empty() {
            let n = out.len().min(self.ahead.len());
            out[..n].copy_from_slice(&self.ahead[..n]);
            self.ahead.drain(..n);
            return Ok(n);
        }
        self.last = Instant::now();
        loop {
            match self.tls.reader().read(out) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => self.turn()?,
                r => return r,
            }
        }
    }
    pub fn send(&mut self, mut b: &[u8]) -> io::Result<()> {
        self.last = Instant::now();
        while !b.is_empty() {
            let n = self.tls.writer().write(b)?;
            b = &b[n..];
            while self.tls.is_handshaking() || self.tls.wants_write() {
                self.turn()?
            }
        }
        Ok(())
    }
    /// Celui d'en face a-t-il raccroché ? Ne fait pas attendre.
    pub fn gone(&mut self) -> bool {
        if self.tcp.set_nonblocking(true).is_err() {
            return true;
        }
        let r = self.tls.read_tls(&mut self.tcp);
        let end = match r {
            Ok(0) => true,
            Ok(_) => !self
                .tls
                .process_new_packets()
                .is_ok_and(|s| !s.peer_has_closed()),
            Err(e) => e.kind() != ErrorKind::WouldBlock,
        };
        // Un système peut oublier ces délais en changeant de mode.
        let back = self.tcp.set_nonblocking(false).is_err()
            || self.tcp.set_read_timeout(Some(STEP)).is_err();
        end || back
    }

    /// Lit un en-tête, de requête ou de réponse.
    pub fn head(&mut self) -> io::Result<Head> {
        let bad = || io::Error::from(ErrorKind::InvalidData);
        let (mut b, mut t) = (vec![], [0; 4096]);
        let end = Instant::now() + self.idle;
        let at = loop {
            if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            // Un octet de temps en temps tiendrait la place sans jamais finir.
            if b.len() > HEAD || Instant::now() > end {
                return Err(bad());
            }
            match self.raw(&mut t)? {
                0 => return Err(ErrorKind::UnexpectedEof.into()),
                n => b.extend_from_slice(&t[..n]),
            }
        };
        self.ahead = b.split_off(at + 4);
        let text = std::str::from_utf8(&b[..at]).map_err(|_| bad())?;
        let mut lines = text.split("\r\n");
        let first = lines.next().unwrap_or_default().to_owned();
        let mut left = first.starts_with("HTTP/").then_some(Left::Close);
        for (k, v) in lines.filter_map(|l| l.split_once(':')) {
            if k.eq_ignore_ascii_case("content-length") && left != Some(Left::Chunk(0)) {
                left = Some(Left::Bytes(v.trim().parse().map_err(|_| bad())?))
            } else if k.eq_ignore_ascii_case("transfer-encoding") {
                if !v.trim().eq_ignore_ascii_case("chunked") {
                    return Err(bad());
                }
                left = Some(Left::Chunk(0))
            } else if k.eq_ignore_ascii_case("expect") {
                self.send(b"HTTP/1.1 100 Continue\r\n\r\n")?
            }
        }
        if [" 100 ", " 204 "].iter().any(|c| first.contains(c)) && first.starts_with("HTTP/") {
            left = Some(Left::Bytes(0))
        }
        Ok(Head {
            first,
            left: left.unwrap_or(Left::Bytes(0)),
        })
    }
    fn line(&mut self) -> io::Result<String> {
        let (mut v, mut c) = (vec![], [0]);
        while v.len() < 256 {
            if self.raw(&mut c)? == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            if c[0] == b'\n' {
                return String::from_utf8(v)
                    .map(|s| s.trim().to_owned())
                    .map_err(io::Error::other);
            }
            v.push(c[0])
        }
        Err(ErrorKind::InvalidData.into())
    }
    /// Lit la suite d'un corps ; 0 quand il est fini.
    pub fn body(&mut self, left: &mut Left, out: &mut [u8]) -> io::Result<usize> {
        if *left == Left::Chunk(0) {
            let l = self.line()?;
            let n = u64::from_str_radix(l.split(';').next().unwrap_or_default().trim(), 16)
                .map_err(io::Error::other)?;
            if n == 0 {
                while !self.line()?.is_empty() {}
                *left = Left::Bytes(0);
            } else {
                *left = Left::Chunk(n)
            }
        }
        let max = match left {
            Left::Bytes(n) | Left::Chunk(n) => {
                out.len().min(usize::try_from(*n).unwrap_or(usize::MAX))
            }
            Left::Close => out.len(),
        };
        if max == 0 {
            return Ok(0);
        }
        let n = self.raw(&mut out[..max])?;
        match left {
            Left::Close => return Ok(n),
            _ if n == 0 => return Err(ErrorKind::UnexpectedEof.into()),
            Left::Bytes(l) => *l -= n as u64,
            Left::Chunk(l) => {
                *l -= n as u64;
                if *l == 0 && !self.line()?.is_empty() {
                    return Err(ErrorKind::InvalidData.into());
                }
            }
        }
        Ok(n)
    }
    /// Tout le corps, s'il tient dans `max`.
    pub fn all(&mut self, mut left: Left, max: usize) -> io::Result<Vec<u8>> {
        let (mut v, mut t) = (vec![], [0; 8192]);
        loop {
            match self.body(&mut left, &mut t)? {
                0 => return Ok(v),
                n if v.len() + n > max => return Err(ErrorKind::InvalidData.into()),
                n => v.extend_from_slice(&t[..n]),
            }
        }
    }
    pub fn reply(&mut self, code: u16, json: &str) -> io::Result<()> {
        // Aucun corps après un 204 : la norme l'interdit.
        let kind = if code == 204 {
            String::new()
        } else {
            format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                json.len()
            )
        };
        self.send(format!("HTTP/1.1 {code} .\r\n{kind}Connection: close\r\n\r\n{json}").as_bytes())
    }
    /// Raccroche proprement.
    pub fn close(mut self) {
        self.tls.send_close_notify();
        while self.tls.wants_write() && self.tls.write_tls(&mut self.tcp).is_ok_and(|n| n > 0) {}
        let _ = self.tcp.shutdown(std::net::Shutdown::Write);
    }
}

/// Écrit une valeur dans une adresse.
pub fn quote(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
/// La valeur d'un paramètre d'adresse.
pub fn param(path: &str, key: &str) -> Option<String> {
    let v = path
        .split_once('?')?
        .1
        .split('&')
        .find_map(|p| p.strip_prefix(key)?.strip_prefix('='))?;
    let (b, mut out, mut i) = (v.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(unhex(v.get(i + 1..i + 3)?)?[0]);
            i += 3
        } else {
            out.push(if b[i] == b'+' { b' ' } else { b[i] });
            i += 1
        }
    }
    String::from_utf8(out).ok()
}
