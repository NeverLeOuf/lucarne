//! Le trousseau de Windows (Gestionnaire d'identification), chiffré avec la session de la personne.
use windows::Win32::Security::Credentials::*;
use windows::core::{HSTRING, PWSTR};
use zeroize::Zeroizing;

const HEAD: &str = "Lucarne/2fa/";
const MISSING: windows::core::HRESULT = windows::core::HRESULT(0x8007_0490_u32 as i32); // ERROR_NOT_FOUND
fn say(_: windows::core::Error) -> String {
    "Le trousseau de Windows ne répond pas".into()
}
/// Tous les comptes gardés : identifiant et contenu. Toujours ouvert quand la session l'est.
pub fn all(_: bool) -> Result<Option<crate::vault::Kept>, String> {
    let (mut n, mut list) = (0u32, std::ptr::null_mut());
    match unsafe { CredEnumerateW(&HSTRING::from(format!("{HEAD}*")), None, &mut n, &mut list) } {
        Err(e) if e.code() == MISSING => return Ok(Some(vec![])),
        r => r.map_err(say)?,
    }
    let mut v = vec![];
    for i in 0..n as usize {
        // Windows rend `n` adresses valides jusqu'à `CredFree`.
        let c = unsafe { &**list.add(i) };
        let name = unsafe { c.TargetName.to_string() }.unwrap_or_default();
        if c.CredentialBlob.is_null() {
            continue;
        }
        let b = unsafe {
            std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize)
        };
        if let (Some(id), Ok(t)) = (name.strip_prefix(HEAD), std::str::from_utf8(b)) {
            v.push((id.to_owned(), Zeroizing::new(t.to_owned())))
        }
        zeroize::Zeroize::zeroize(b);
    }
    unsafe { CredFree(list as _) };
    Ok(Some(v))
}
pub fn put(id: &str, label: &str, secret: &str) -> Result<(), String> {
    if secret.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err("Cette clé est trop longue pour le trousseau de Windows".into());
    }
    let (name, note) = (HSTRING::from(format!("{HEAD}{id}")), HSTRING::from(label));
    let mut b = Zeroizing::new(secret.as_bytes().to_vec());
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_ptr() as _),
        Comment: PWSTR(note.as_ptr() as _),
        CredentialBlobSize: b.len() as u32,
        CredentialBlob: b.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0) }.map_err(say)
}
pub fn remove(id: &str) -> Result<(), String> {
    remove_secret("2fa", id)
}
pub fn put_secret(kind: &str, id: &str, label: &str, secret: &str) -> Result<(), String> {
    if secret.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err("Cette clé est trop longue pour le trousseau de Windows".into());
    }
    let (name, note) = (
        HSTRING::from(format!("Lucarne/{kind}/{id}")),
        HSTRING::from(label),
    );
    let mut b = Zeroizing::new(secret.as_bytes().to_vec());
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_ptr() as _),
        Comment: PWSTR(note.as_ptr() as _),
        CredentialBlobSize: b.len() as u32,
        CredentialBlob: b.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0) }.map_err(say)
}
pub fn get_secret(kind: &str, id: &str) -> Result<Option<Zeroizing<String>>, String> {
    let target = HSTRING::from(format!("Lucarne/{kind}/{id}"));
    let mut ptr = std::ptr::null_mut();
    match unsafe { CredReadW(&target, CRED_TYPE_GENERIC, None, &mut ptr) } {
        Err(e) if e.code() == MISSING => return Ok(None),
        r => r.map_err(say)?,
    }
    let out = if ptr.is_null() {
        None
    } else {
        let c = unsafe { &*ptr };
        let res = if c.CredentialBlob.is_null() {
            None
        } else {
            let b = unsafe {
                std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize)
            };
            let s = std::str::from_utf8(b)
                .ok()
                .map(|t| Zeroizing::new(t.to_owned()));
            zeroize::Zeroize::zeroize(b);
            s
        };
        unsafe { CredFree(ptr as _) };
        res
    };
    Ok(out)
}
pub fn remove_secret(kind: &str, id: &str) -> Result<(), String> {
    match unsafe {
        CredDeleteW(
            &HSTRING::from(format!("Lucarne/{kind}/{id}")),
            CRED_TYPE_GENERIC,
            None,
        )
    } {
        Err(e) if e.code() == MISSING => Ok(()),
        r => r.map_err(say),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aller_retour() {
        let id = format!("essai-{}", std::process::id());
        put(&id, "Lucarne : essai", "otpauth://un").unwrap();
        put(&id, "Lucarne : essai", "otpauth://deux").unwrap();
        let v = all(false).unwrap().unwrap();
        assert_eq!(
            v.iter()
                .filter(|x| x.0 == id && *x.1 == "otpauth://deux")
                .count(),
            1
        );
        remove(&id).unwrap();
        remove(&id).unwrap();
        assert!(all(false).unwrap().unwrap().iter().all(|x| x.0 != id));
    }
}
