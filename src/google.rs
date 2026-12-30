//! Se connecter à Google par le navigateur (OAuth 2.0, application de bureau, PKCE). C'est la seule voie que Google garantit pour les agendas.
//! Il faut un identifiant d'application, donné à la compilation : sans lui, rien de tout cela n'est proposé.
use crate::caldav::{Fault, percent, unbase64, urlsafe};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const ID: Option<&str> = option_env!("LUCARNE_GOOGLE_ID");
/// Pour une application installée, Google ne le tient pas pour un secret ; il l'exige quand même.
const SECRET: Option<&str> = option_env!("LUCARNE_GOOGLE_SECRET");
const TOKEN: &str = "https://oauth2.googleapis.com/token";
/// Le temps de choisir son compte et d'accepter.
const PATIENCE: Duration = Duration::from_secs(300);

/// Cette version de Lucarne sait se connecter à Google.
pub fn ready() -> bool {
    ID.is_some_and(|i| !i.is_empty())
}
fn random() -> Result<String, String> {
    let mut b = [0u8; 32];
    aws_lc_rs::rand::fill(&mut b).map_err(|_| "Le système ne répond pas, réessaie")?;
    Ok(urlsafe(&b))
}
fn form(v: &[(&str, &str)]) -> String {
    v.iter()
        .map(|(k, v)| format!("{k}={}", percent(v)))
        .collect::<Vec<_>>()
        .join("&")
}
fn token(more: &[(&str, &str)]) -> Result<serde_json::Value, Fault> {
    let mut v = vec![("client_id", ID.unwrap_or_default())];
    v.extend(
        SECRET
            .filter(|s| !s.is_empty())
            .map(|s| ("client_secret", s)),
    );
    v.extend(more);
    let body = Zeroizing::new(form(&v));
    let ag: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .https_only(true)
        .http_status_as_error(false)
        .build()
        .into();
    let mut r = ag
        .post(TOKEN)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(body.as_str())
        .map_err(|_| Fault::Away)?;
    match r.status().as_u16() {
        200 => r.body_mut().read_json().map_err(|_| Fault::Odd(0)),
        400 | 401 => {
            let v = r.body_mut().read_json::<serde_json::Value>();
            Err(refused(&v.unwrap_or_default()))
        }
        n => Err(Fault::Odd(n)),
    }
}
/// L'autorisation a été retirée, ou a expiré, quand Google le dit. Tout autre refus peut passer : ne pas demander de se
/// reconnecter pour rien, ni oublier ce qui reste à envoyer.
fn refused(v: &serde_json::Value) -> Fault {
    if v["error"] == "invalid_grant" {
        Fault::Password
    } else {
        Fault::Away
    }
}
/// De quoi lire et écrire pendant une heure, contre l'autorisation gardée au trousseau.
pub fn renew(refresh: &str) -> Result<Zeroizing<String>, Fault> {
    let v = token(&[("grant_type", "refresh_token"), ("refresh_token", refresh)])?;
    let t = v["access_token"].as_str().ok_or(Fault::Odd(0))?;
    Ok(Zeroizing::new(t.to_owned()))
}
/// L'adresse du compte, écrite dans la réponse que Google vient de nous donner lui-même.
fn who(id_token: &str) -> Option<String> {
    let b = unbase64(id_token.split('.').nth(1)?)?;
    let v: serde_json::Value = serde_json::from_slice(&b).ok()?;
    Some(v["email"].as_str()?.to_owned()).filter(|e| e.contains('@'))
}
/// `code` d'une réponse du navigateur ; une erreur s'il a été refusé ; rien si ce n'est pas la réponse attendue.
fn answer(line: &str, state: &str) -> Option<Result<String, ()>> {
    let q = line.strip_prefix("GET /?")?.split(' ').next()?;
    let get = |k: &str| {
        q.split('&')
            .filter_map(|x| x.split_once('='))
            .find(|x| x.0 == k)
            .map(|x| x.1)
    };
    if get("state") != Some(state) {
        return None;
    }
    Some(get("code").and_then(unpercent).ok_or(()))
}
fn unpercent(s: &str) -> Option<String> {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            o.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3
        } else {
            o.push(b[i]);
            i += 1
        }
    }
    String::from_utf8(o).ok()
}
/// Ouvre la page de Google et attend la réponse. Rend l'adresse du compte et l'autorisation à garder.
/// `stop` : la personne a renoncé.
pub fn login(stop: impl Fn() -> bool) -> Result<(String, Zeroizing<String>), String> {
    let say = |f: Fault| f.say(crate::caldav::Who::Google);
    let l = TcpListener::bind("127.0.0.1:0").map_err(|_| "Connexion impossible sur ce PC")?;
    l.set_nonblocking(true)
        .map_err(|_| "Connexion impossible sur ce PC")?;
    let port = l
        .local_addr()
        .map_err(|_| "Connexion impossible sur ce PC")?
        .port();
    let back = format!("http://127.0.0.1:{port}");
    let (state, proof) = (random()?, Zeroizing::new(random()?));
    let print = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, proof.as_bytes());
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        form(&[
            ("client_id", ID.unwrap_or_default()),
            ("redirect_uri", &back),
            ("response_type", "code"),
            (
                "scope",
                "openid email https://www.googleapis.com/auth/calendar"
            ),
            ("code_challenge", &urlsafe(print.as_ref())),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ])
    );
    crate::sys::open(std::path::Path::new(&url))?;
    let t0 = Instant::now();
    let code = loop {
        if stop() {
            return Err(String::new());
        }
        if t0.elapsed() > PATIENCE {
            return Err("Pas de réponse de ton navigateur. Réessaie quand tu veux".into());
        }
        let Ok((mut c, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        let _ = (
            c.set_nonblocking(false),
            c.set_read_timeout(Some(Duration::from_secs(3))),
        );
        let mut b = [0u8; 8192];
        let n = c.read(&mut b).unwrap_or(0);
        let text = String::from_utf8_lossy(&b[..n]);
        let got = answer(text.lines().next().unwrap_or_default(), &state);
        let (status, words) = match &got {
            Some(Ok(_)) => (
                "200 OK",
                "C'est bon. Tu peux fermer cet onglet et revenir à Lucarne.",
            ),
            Some(Err(())) => ("200 OK", "Rien n'a été relié. Tu peux fermer cet onglet."),
            None => ("404 Not Found", ""),
        };
        let page = format!(
            "<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\"><title>Lucarne</title><p style=\"font:18px system-ui;margin:20vh auto;text-align:center\">{words}</p></html>"
        );
        let _ = write!(
            c,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        match got {
            Some(Ok(code)) => break Zeroizing::new(code),
            Some(Err(())) => return Err("Tu as refusé l'accès : rien n'est relié".into()),
            None => {}
        }
    };
    let v = token(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &back),
        ("code_verifier", &proof),
    ])
    .map_err(say)?;
    let user = v["id_token"].as_str().and_then(who);
    match (user, v["refresh_token"].as_str()) {
        (Some(u), Some(r)) => Ok((u, Zeroizing::new(r.to_owned()))),
        _ => Err(say(Fault::Odd(0))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seul_un_vrai_refus_demande_de_se_reconnecter() {
        let f = |e: &str| refused(&serde_json::json!({ "error": e }));
        assert!(f("invalid_grant") == Fault::Password);
        assert!(f("temporarily_unavailable") == Fault::Away);
        assert!(refused(&serde_json::Value::Null).passing());
    }
    #[test]
    fn reponse_du_navigateur() {
        let a = |l: &str| answer(l, "s1");
        assert_eq!(
            a("GET /?state=s1&code=4%2F0Ab&scope=x HTTP/1.1"),
            Some(Ok("4/0Ab".into()))
        );
        assert_eq!(
            a("GET /?error=access_denied&state=s1 HTTP/1.1"),
            Some(Err(()))
        );
        // Une autre page du navigateur ne peut pas répondre à notre place.
        for l in [
            "GET /?code=x&state=autre HTTP/1.1",
            "GET /?code=x HTTP/1.1",
            "GET /favicon.ico HTTP/1.1",
            "",
        ] {
            assert_eq!(a(l), None, "{l}")
        }
        assert_eq!(a("GET /?state=s1&code=%é HTTP/1.1"), Some(Err(())));
        let id = format!("a.{}.c", urlsafe(br#"{"email":"lea@exemple.fr"}"#));
        assert_eq!(who(&id).as_deref(), Some("lea@exemple.fr"));
        assert!(who("a.b").is_none() && who("").is_none());
    }
}
