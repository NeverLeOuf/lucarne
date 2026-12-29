//! Le trousseau du bureau (KWallet, GNOME Keyring…), par le service que tous partagent, `org.freedesktop.secrets`.
//! Les échanges sont chiffrés : un programme qui écoute D-Bus n'y lit rien.
use secret_service::{EncryptionType, Error, blocking::SecretService};
use std::collections::HashMap;
use zeroize::Zeroizing;

const KIND: [(&str, &str); 2] = [("application", "lucarne"), ("type", "2fa")];
fn tags(id: Option<&str>) -> HashMap<&str, &str> {
    KIND.into_iter().chain(id.map(|i| ("compte", i))).collect()
}
fn say(e: Error) -> String {
    match e {
        Error::Unavailable => {
            "Aucun trousseau sur ce bureau. Sous KDE, allume KWallet dans la Configuration du système"
        }
        Error::Prompt | Error::Locked | Error::PromptDisconnected => "Le trousseau est resté fermé",
        _ => "Le trousseau du système ne répond pas",
    }
    .into()
}
fn service<'a>() -> Result<SecretService<'a>, String> {
    SecretService::connect(EncryptionType::Dh).map_err(say)
}
/// Tous les comptes gardés : identifiant et contenu. None : trousseau fermé, et on n'a pas voulu demander de l'ouvrir.
pub fn all(ask: bool) -> Result<Option<crate::vault::Kept>, String> {
    let ss = service()?;
    let r = ss.search_items(tags(None)).map_err(say)?;
    if !r.locked.is_empty() {
        if !ask {
            return Ok(None);
        }
        ss.unlock_all(&r.locked.iter().collect::<Vec<_>>())
            .map_err(say)?
    }
    let mut v = vec![];
    for i in r.unlocked.iter().chain(&r.locked) {
        let id = i.get_attributes().map_err(say)?.remove("compte");
        let secret = Zeroizing::new(i.get_secret().map_err(say)?);
        if let (Some(id), Ok(t)) = (id, std::str::from_utf8(&secret)) {
            v.push((id, Zeroizing::new(t.to_owned())))
        }
    }
    Ok(Some(v))
}
pub fn put(id: &str, label: &str, secret: &str) -> Result<(), String> {
    let ss = service()?;
    // Un bureau tout neuf n'a pas encore de trousseau : le système propose alors d'en créer un.
    let c = match ss.get_default_collection() {
        Err(Error::NoResult) => ss.create_collection("Lucarne", "default"),
        c => c,
    }
    .map_err(say)?;
    if c.is_locked().map_err(say)? {
        c.unlock().map_err(say)?
    }
    c.create_item(label, tags(Some(id)), secret.as_bytes(), true, "text/plain")
        .map(|_| ())
        .map_err(say)
}
pub fn remove(id: &str) -> Result<(), String> {
    remove_secret("2fa", id)
}
pub fn put_secret(kind: &str, id: &str, label: &str, secret: &str) -> Result<(), String> {
    let ss = service()?;
    let c = match ss.get_default_collection() {
        Err(Error::NoResult) => ss.create_collection("Lucarne", "default"),
        c => c,
    }
    .map_err(say)?;
    if c.is_locked().map_err(say)? {
        c.unlock().map_err(say)?
    }
    let attrs: HashMap<&str, &str> = [("application", "lucarne"), ("type", kind), ("compte", id)]
        .into_iter()
        .collect();
    c.create_item(label, attrs, secret.as_bytes(), true, "text/plain")
        .map(|_| ())
        .map_err(say)
}
pub fn get_secret(kind: &str, id: &str) -> Result<Option<Zeroizing<String>>, String> {
    let ss = service()?;
    let attrs: HashMap<&str, &str> = [("application", "lucarne"), ("type", kind), ("compte", id)]
        .into_iter()
        .collect();
    let r = ss.search_items(attrs).map_err(say)?;
    if !r.locked.is_empty() {
        ss.unlock_all(&r.locked.iter().collect::<Vec<_>>())
            .map_err(say)?;
    }
    for i in r.unlocked.iter().chain(&r.locked) {
        let secret = Zeroizing::new(i.get_secret().map_err(say)?);
        if let Ok(t) = std::str::from_utf8(&secret) {
            return Ok(Some(Zeroizing::new(t.to_owned())));
        }
    }
    Ok(None)
}
pub fn remove_secret(kind: &str, id: &str) -> Result<(), String> {
    let ss = service()?;
    let attrs: HashMap<&str, &str> = [("application", "lucarne"), ("type", kind), ("compte", id)]
        .into_iter()
        .collect();
    let r = ss.search_items(attrs).map_err(say)?;
    for i in r.unlocked.iter().chain(&r.locked) {
        if i.is_locked().map_err(say)? {
            i.unlock().map_err(say)?
        }
        i.delete().map_err(say)?
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Avec un vrai trousseau, jetable : LUCARNE_TROUSSEAU=1 dans un `dbus-run-session` à HOME temporaire.
    #[test]
    #[ignore = "demande un trousseau jetable"]
    fn aller_retour() {
        assert!(std::env::var_os("LUCARNE_TROUSSEAU").is_some());
        assert!(all(true).unwrap().unwrap().is_empty());
        put("a1", "Lucarne : é", "otpauth://un").unwrap();
        put("b2", "Lucarne : b", "otpauth://deux").unwrap();
        put("a1", "Lucarne : é", "otpauth://trois").unwrap();
        let mut v = all(false).unwrap().unwrap();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(v.len(), 2);
        assert_eq!(
            (v[0].0.as_str(), v[0].1.as_str()),
            ("a1", "otpauth://trois")
        );
        remove("a1").unwrap();
        remove("a1").unwrap();
        assert_eq!(all(false).unwrap().unwrap().len(), 1);
        remove("b2").unwrap();
    }
}
