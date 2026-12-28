//! Codes de connexion reçus par e-mail (Gmail, Outlook, iCloud, IMAP).
//! Connexion IMAP en lecture seule (`EXAMINE INBOX`) sur TLS 1.2/1.3 : ne marque jamais tes mails comme lus.
//! Le mot de passe d'application vit uniquement dans le trousseau du système, jamais dans un fichier de Lucarne.
use crate::{
    state::{S, data_dir, load, save_private},
    sys::keyring,
};
use chrono::{DateTime, Local};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MailProvider {
    #[default]
    #[serde(rename = "gmail")]
    Gmail,
    #[serde(rename = "outlook")]
    Outlook,
    #[serde(rename = "icloud")]
    ICloud,
    #[serde(rename = "imap")]
    Imap,
}
impl MailProvider {
    pub const ALL: [MailProvider; 4] = [
        MailProvider::Gmail,
        MailProvider::Outlook,
        MailProvider::ICloud,
        MailProvider::Imap,
    ];
    pub fn name(self) -> &'static str {
        match self {
            MailProvider::Gmail => "Gmail",
            MailProvider::Outlook => "Outlook",
            MailProvider::ICloud => "iCloud",
            MailProvider::Imap => "Autre",
        }
    }
    pub fn host(self) -> &'static str {
        match self {
            MailProvider::Gmail => "imap.gmail.com",
            MailProvider::Outlook => "outlook.office365.com",
            MailProvider::ICloud => "imap.mail.me.com",
            MailProvider::Imap => "",
        }
    }
    pub fn port(self) -> u16 {
        993
    }
    /// Microsoft n'accepte plus aucun mot de passe par IMAP depuis septembre 2024 : seul le transfert vers une autre boîte marche.
    pub fn closed(self) -> bool {
        self == MailProvider::Outlook
    }
    /// Le service d'après l'adresse, dès qu'elle est écrite.
    pub fn of(email: &str) -> Option<MailProvider> {
        let host = email.trim().rsplit_once('@')?.1.to_lowercase();
        let name = host.split('.').next().unwrap_or_default();
        match host.as_str() {
            "gmail.com" | "googlemail.com" => Some(MailProvider::Gmail),
            "icloud.com" | "me.com" | "mac.com" => Some(MailProvider::ICloud),
            _ if host.contains('.') && ["outlook", "hotmail", "live", "msn"].contains(&name) => {
                Some(MailProvider::Outlook)
            }
            _ => None,
        }
    }
    /// Page officielle pour créer un mot de passe d'application en 1 clic.
    pub fn help_url(self) -> Option<&'static str> {
        match self {
            MailProvider::Gmail => Some("https://myaccount.google.com/apppasswords"),
            MailProvider::Outlook => {
                Some("https://outlook.live.com/mail/0/options/mail/forwarding")
            }
            MailProvider::ICloud => Some("https://account.apple.com/account/manage"),
            MailProvider::Imap => None,
        }
    }
    pub fn guide(self) -> &'static str {
        match self {
            MailProvider::Gmail => {
                "Sur la page Google, donne un nom (« Lucarne »), puis copie les 16 lettres. La validation en deux étapes doit être active."
            }
            MailProvider::Outlook => {
                "Depuis 2024, Microsoft refuse les mots de passe d'application. La solution : faire suivre tes messages Outlook vers une boîte Gmail ou iCloud, puis relier celle-ci."
            }
            MailProvider::ICloud => {
                "Sur la page Apple : Connexion et sécurité → Mots de passe pour applications. L'identification à deux facteurs doit être active."
            }
            MailProvider::Imap => {
                "Écris ton adresse, ton mot de passe et le serveur de réception (IMAP) indiqué dans l'aide de ta messagerie."
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct MailConfig {
    pub provider: MailProvider,
    pub email: String,
    pub host: String,
    pub port: u16,
}
impl MailConfig {
    pub fn effective_host(&self) -> &str {
        if self.host.trim().is_empty() {
            self.provider.host()
        } else {
            self.host.trim()
        }
    }
    pub fn effective_port(&self) -> u16 {
        if self.port == 0 {
            self.provider.port()
        } else {
            self.port
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MailCode {
    pub code: String,
    pub from: String,
    pub subject: String,
    pub at: DateTime<Local>,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct MailState {
    pub config: Option<MailConfig>,
    pub busy: bool,
    pub err: Option<String>,
    pub code: Option<MailCode>,
    pub last_ok: Option<DateTime<Local>>,
}

fn path() -> PathBuf {
    data_dir().join("mail.json")
}

fn update(s: &S, f: impl FnOnce(&mut MailState)) {
    s.update(|d| {
        let mut st = (*d.mail).clone();
        f(&mut st);
        let changed = st != *d.mail;
        if changed {
            if st.code.is_some() && st.code != d.mail.code {
                crate::haptic::play(crate::haptic::Cue::Code)
            }
            d.mail = Arc::new(st);
        }
        changed
    });
}

/// Charge la configuration e-mail enregistrée au démarrage (aucun appel réseau).
pub fn init(s: &S) {
    let cfg: MailConfig = load(&path());
    if !cfg.email.trim().is_empty() && !cfg.effective_host().is_empty() {
        update(s, |st| st.config = Some(cfg));
    }
}

/// Teste la connexion IMAP, enregistre le mot de passe d'app dans le trousseau et lit le dernier code éventuel.
pub fn connect(s: &S, mut cfg: MailConfig, pass: Zeroizing<String>) {
    cfg.email = cfg.email.trim().to_owned();
    cfg.host = cfg.effective_host().to_owned();
    cfg.port = cfg.effective_port();
    if cfg.email.is_empty() || !cfg.email.contains('@') {
        update(s, |st| {
            st.err = Some("Indique une adresse e-mail valide.".into())
        });
        return;
    }
    if cfg.host.is_empty() {
        update(s, |st| {
            st.err = Some("Indique l'adresse du serveur IMAP (ex. imap.exemple.fr).".into())
        });
        return;
    }
    if pass.trim().is_empty() {
        update(s, |st| {
            st.err = Some("Colle ton mot de passe d'application.".into())
        });
        return;
    }
    update(s, |st| {
        st.busy = true;
        st.err = None;
    });
    let s = s.clone();
    crate::services::spawn("mail-connect", move || {
        match fetch_latest_code(&cfg, pass.trim()) {
            Ok(code) => {
                if let Err(e) = keyring::put_secret(
                    "mail",
                    "imap",
                    &format!("Lucarne : {}", cfg.email),
                    pass.trim(),
                ) {
                    update(&s, |st| {
                        st.busy = false;
                        st.err = Some(e);
                    });
                    return;
                }
                save_private(&path(), &cfg);
                let found = code.is_some();
                update(&s, |st| {
                    st.config = Some(cfg);
                    st.busy = false;
                    st.err = None;
                    st.last_ok = Some(Local::now());
                    if code.is_some() {
                        st.code = code;
                    }
                });
                s.toast(if found {
                    "Boîte connectée · code détecté !"
                } else {
                    "Boîte connectée · prête pour tes codes"
                });
            }
            Err(e) => {
                update(&s, |st| {
                    st.busy = false;
                    st.err = Some(e);
                });
            }
        }
    });
}

/// Vérifie la boîte de réception en arrière-plan pour trouver un code récent (lecture seule).
pub fn check(s: &S) {
    let cfg = match s.get().mail.config.clone() {
        Some(c) => c,
        None => return,
    };
    if s.get().mail.busy {
        return;
    }
    update(s, |st| {
        st.busy = true;
        st.err = None;
    });
    let s = s.clone();
    crate::services::spawn("mail-check", move || {
        let pass = match keyring::get_secret("mail", "imap") {
            Ok(Some(p)) => p,
            Ok(None) => {
                update(&s, |st| {
                    st.busy = false;
                    st.err = Some(
                        "Mot de passe absent du trousseau : reconnecte ta boîte e-mail.".into(),
                    );
                });
                return;
            }
            Err(e) => {
                update(&s, |st| {
                    st.busy = false;
                    st.err = Some(e);
                });
                return;
            }
        };
        match fetch_latest_code(&cfg, pass.trim()) {
            Ok(code) => {
                let got = code.is_some();
                update(&s, |st| {
                    st.busy = false;
                    st.err = None;
                    st.last_ok = Some(Local::now());
                    if code.is_some() {
                        st.code = code;
                    }
                });
                if got {
                    s.toast("Code reçu par e-mail prêt à copier");
                }
            }
            Err(e) => {
                update(&s, |st| {
                    st.busy = false;
                    st.err = Some(e);
                });
            }
        }
    });
}

/// Déconnecte la boîte e-mail et efface le secret du trousseau.
pub fn disconnect(s: &S) {
    let _ = std::fs::remove_file(path());
    update(s, |st| *st = MailState::default());
    let s = s.clone();
    crate::services::spawn("mail-disconnect", move || {
        let _ = keyring::remove_secret("mail", "imap");
        s.toast("Boîte e-mail déconnectée");
    });
}

// ---------- client IMAP TLS léger (lecture seule) ----------

fn tls_config() -> Result<Arc<ClientConfig>, String> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| "Impossible d'initialiser le chiffrement TLS.".to_owned())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

fn imap_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        if !c.is_control() {
            out.push(c);
        }
    }
    out.push('"');
    out
}

fn read_until_tag<R: BufRead>(r: &mut R, tag: &str) -> Result<(bool, Vec<String>), String> {
    let mut lines = vec![];
    for _ in 0..400 {
        let mut line = String::new();
        let n = r
            .read_line(&mut line)
            .map_err(|_| "Connexion interrompue par le serveur e-mail.".to_owned())?;
        if n == 0 {
            break;
        }
        if let Some(rest) = line.strip_prefix(tag) {
            let ok = rest.trim_start().starts_with("OK");
            return Ok((ok, lines));
        }
        lines.push(line);
    }
    Err("Réponse incomplète du serveur IMAP.".into())
}

fn fetch_latest_code(cfg: &MailConfig, pass: &str) -> Result<Option<MailCode>, String> {
    let host = cfg.effective_host();
    let port = cfg.effective_port();
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|_| format!("Serveur {host} introuvable. Vérifie ta connexion."))?
        .next()
        .ok_or_else(|| format!("Serveur {host} introuvable."))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(8))
        .map_err(|_| format!("Impossible de joindre {host}:{port}."))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));

    let server = ServerName::try_from(host.to_owned())
        .map_err(|_| "Nom de serveur IMAP invalide.".to_owned())?;
    let conn = ClientConnection::new(tls_config()?, server)
        .map_err(|_| "Échec du chiffrement TLS.".to_owned())?;
    let mut stream = BufReader::new(StreamOwned::new(conn, tcp));

    // Bannière d'accueil du serveur
    let mut greet = String::new();
    stream
        .read_line(&mut greet)
        .map_err(|_| "Le serveur IMAP ne répond pas.".to_owned())?;

    // Authentification
    let login = format!(
        "A1 LOGIN {} {}\r\n",
        imap_quote(&cfg.email),
        imap_quote(pass)
    );
    stream
        .get_mut()
        .write_all(login.as_bytes())
        .and_then(|_| stream.get_mut().flush())
        .map_err(|_| "Erreur d'envoi vers le serveur IMAP.".to_owned())?;
    let (ok, _) = read_until_tag(&mut stream, "A1")?;
    if !ok {
        return Err(
            "Connexion refusée. Utilise bien un « mot de passe d'application » (pas ton mot de passe habituel)."
                .into(),
        );
    }

    // Lecture seule de INBOX (ne touche pas au statut lu/non-lu)
    stream
        .get_mut()
        .write_all(b"A2 EXAMINE INBOX\r\n")
        .and_then(|_| stream.get_mut().flush())
        .map_err(|_| "Impossible d'ouvrir la boîte de réception.".to_owned())?;
    let (ok, lines) = read_until_tag(&mut stream, "A2")?;
    if !ok {
        return Err("Impossible de lire la boîte de réception (INBOX).".into());
    }
    let total = lines
        .iter()
        .find_map(|l| {
            let mut it = l.split_whitespace();
            if it.next() != Some("*") {
                return None;
            }
            let n = it.next()?.parse::<u32>().ok()?;
            it.next()?.eq_ignore_ascii_case("EXISTS").then_some(n)
        })
        .unwrap_or(0);

    let mut found = None;
    if total > 0 {
        let start = total.saturating_sub(4).max(1);
        for seq in (start..=total).rev() {
            let cmd = format!(
                "A3 FETCH {seq} (BODY.PEEK[HEADER.FIELDS (FROM SUBJECT)] BODY.PEEK[TEXT]<0.1200>)\r\n"
            );
            let _ = stream
                .get_mut()
                .write_all(cmd.as_bytes())
                .and_then(|_| stream.get_mut().flush());
            if let Ok((true, body_lines)) = read_until_tag(&mut stream, "A3") {
                let raw = body_lines.concat();
                let mut from = String::new();
                let mut subject = String::new();
                for l in &body_lines {
                    let low = l.to_ascii_lowercase();
                    if low.starts_with("from:") && from.is_empty() {
                        from = l[5..].trim().to_owned();
                    } else if low.starts_with("subject:") && subject.is_empty() {
                        subject = l[8..].trim().to_owned();
                    }
                }
                if let Some(code) = extract_code(&subject, &raw) {
                    found = Some(MailCode {
                        code,
                        from: clean_sender(&from),
                        subject: subject.chars().take(64).collect(),
                        at: Local::now(),
                    });
                    break;
                }
            }
        }
    }

    let _ = stream.get_mut().write_all(b"A4 LOGOUT\r\n");
    let _ = stream.get_mut().flush();
    Ok(found)
}

fn clean_sender(from: &str) -> String {
    let s = from.trim();
    if let Some((name, _)) = s.split_once('<') {
        let n = name.trim().trim_matches('"').trim();
        if !n.is_empty() {
            return n.chars().take(40).collect();
        }
    }
    s.trim_matches(['<', '>', '"']).chars().take(40).collect()
}

/// Extrait un code de vérification (4 à 8 chiffres) d'un e-mail de connexion / sécurité.
pub fn extract_code(subject: &str, body: &str) -> Option<String> {
    let full = format!("{subject}\n{body}");
    let low = full.to_ascii_lowercase();
    const CUES: [&str; 14] = [
        "code",
        "vérification",
        "verification",
        "sécurité",
        "security",
        "connexion",
        "login",
        "sign in",
        "otp",
        "2fa",
        "passcode",
        "authentification",
        "validation",
        "confirmer",
    ];
    if !CUES.iter().any(|c| low.contains(c)) {
        return None;
    }
    // 1. D'abord chercher un code au format « 123 456 » ou « 123-456 » (6 chiffres groupés).
    let bytes = full.as_bytes();
    for i in 0..bytes.len().saturating_sub(6) {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if prev_ok
            && bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2].is_ascii_digit()
            && (bytes[i + 3] == b' ' || bytes[i + 3] == b'-')
            && bytes[i + 4].is_ascii_digit()
            && bytes[i + 5].is_ascii_digit()
            && bytes[i + 6].is_ascii_digit()
            && (i + 7 == bytes.len() || !bytes[i + 7].is_ascii_alphanumeric())
        {
            return Some(format!("{}{}", &full[i..i + 3], &full[i + 4..i + 7]));
        }
    }
    // 2. Sinon, un jeton isolé de 6 chiffres (prioritaire), ou 4..=8 chiffres (en évitant les années 1990..2035).
    let mut fallback = None;
    for tok in full.split(|c: char| !c.is_ascii_alphanumeric()) {
        if (4..=8).contains(&tok.len()) && tok.bytes().all(|b| b.is_ascii_digit()) {
            if tok.len() == 4 && (tok.starts_with("19") || tok.starts_with("20")) {
                continue;
            }
            if tok.len() == 6 {
                return Some(tok.to_owned());
            }
            if fallback.is_none() {
                fallback = Some(tok.to_owned());
            }
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_codes_mail() {
        assert_eq!(
            extract_code(
                "Votre code de vérification",
                "Utilisez le code 482 910 pour vous connecter."
            )
            .as_deref(),
            Some("482910")
        );
        assert_eq!(
            extract_code(
                "GitHub security code",
                "Your verification code is 913402 (expires in 10 min)."
            )
            .as_deref(),
            Some("913402")
        );
        assert_eq!(
            extract_code("Connexion en 2026", "Code OTP : 7391").as_deref(),
            Some("7391")
        );
        assert_eq!(
            extract_code(
                "Facture de décembre 2026",
                "Montant : 42 EUR, commande 123456"
            ),
            None
        );
    }

    #[test]
    fn fournisseurs_preconfigures() {
        assert_eq!(MailProvider::Gmail.host(), "imap.gmail.com");
        assert_eq!(MailProvider::Outlook.host(), "outlook.office365.com");
        assert_eq!(MailProvider::ICloud.host(), "imap.mail.me.com");
        assert!(MailProvider::Gmail.help_url().is_some());
        for (email, want) in [
            ("a@gmail.com", Some(MailProvider::Gmail)),
            (" A@Me.com ", Some(MailProvider::ICloud)),
            ("a@hotmail.fr", Some(MailProvider::Outlook)),
            ("a@live", None),
            ("a@exemple.fr", None),
            ("a", None),
        ] {
            assert_eq!(MailProvider::of(email), want, "{email}")
        }
    }
}
