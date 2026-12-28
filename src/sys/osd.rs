//! Le « pop » et le panneau de volume de Plasma, mis de côté tant que Lucarne tient la barre : c'est elle qui répond à la molette
//! du clavier. L'état d'origine est écrit avant d'y toucher ; même après un arrêt brutal, on sait le rendre.
use super::linux::sh;
use std::path::Path;

const KEYS: [&str; 3] = ["AudioFeedback", "VolumeOsd", "MuteOsd"];
/// Chaque réglage tel qu'il était ; rien : jamais choisi, Plasma suit alors sa valeur d'office.
type Was = Vec<(String, Option<String>)>;
type Put<'a> = &'a dyn Fn(&str, Option<&str>) -> Result<(), String>;

fn get(k: &str) -> Option<String> {
    let o = std::process::Command::new("kreadconfig6")
        .args(["--file", "plasmaparc", "--group", "General", "--key", k])
        .output()
        .ok()?;
    let v = String::from_utf8_lossy(&o.stdout).trim().to_owned();
    (!v.is_empty()).then_some(v)
}
/// `--notify` : Plasma l'applique aussitôt, sans être relancé.
fn put(k: &str, v: Option<&str>) -> Result<(), String> {
    let mut a = vec![
        "--notify",
        "--file",
        "plasmaparc",
        "--group",
        "General",
        "--key",
        k,
    ];
    match v {
        Some(v) => a.push(v),
        None => a.extend(["--delete", ""]),
    }
    sh("kwriteconfig6", &a)
}
/// Met de côté, ou rend.
pub(super) fn yields(on: bool) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    swap(
        on,
        &crate::state::data_dir().join("son-kde.json"),
        &get,
        &put,
    )
}
fn swap(on: bool, f: &Path, get: &dyn Fn(&str) -> Option<String>, put: Put) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    if on {
        if !f.exists() {
            let was: Was = KEYS.iter().map(|k| ((*k).to_owned(), get(k))).collect();
            let _ = f.parent().map(std::fs::create_dir_all);
            let tmp = f.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(&was).map_err(|e| e.to_string())?)
                .map_err(e)?;
            std::fs::rename(&tmp, f).map_err(e)?
        }
        return KEYS.iter().try_for_each(|k| {
            if get(k).as_deref() == Some("false") {
                Ok(())
            } else {
                put(k, Some("false"))
            }
        });
    }
    let Ok(b) = std::fs::read(f) else {
        return Ok(());
    };
    // Fichier abîmé : les valeurs d'office de Plasma valent mieux qu'un bureau muet.
    let was: Was = serde_json::from_slice(&b)
        .unwrap_or_else(|_| KEYS.iter().map(|k| ((*k).to_owned(), None)).collect());
    for (k, v) in was {
        // Changé depuis dans les réglages de KDE : ce choix-là est le bon.
        if KEYS.contains(&&*k) && get(&k).as_deref() == Some("false") {
            put(&k, v.as_deref())?
        }
    }
    std::fs::remove_file(f).map_err(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};
    #[test]
    fn son_de_plasma_rendu_tel_quel() {
        let f = std::env::temp_dir().join(format!("lucarne-son-{}.json", std::process::id()));
        let now = RefCell::new(HashMap::from([(
            "VolumeOsd".to_owned(),
            "false".to_owned(),
        )]));
        let was = now.borrow().clone();
        let get = |k: &str| now.borrow().get(k).cloned();
        let put = |k: &str, v: Option<&str>| {
            match v {
                Some(v) => now.borrow_mut().insert(k.into(), v.into()),
                None => now.borrow_mut().remove(k),
            };
            Ok(())
        };
        for _ in 0..2 {
            // Deux fois : un arrêt brutal n'a pas fait oublier l'état d'origine.
            assert!(swap(true, &f, &get, &put).is_ok());
            assert!(KEYS.iter().all(|k| get(k).as_deref() == Some("false")));
        }
        assert!(swap(false, &f, &get, &put).is_ok() && !f.exists());
        assert_eq!(*now.borrow(), was);
        // Rallumé entre-temps dans les réglages de KDE : on n'y revient pas.
        assert!(swap(true, &f, &get, &put).is_ok() && put("MuteOsd", Some("true")).is_ok());
        assert!(swap(false, &f, &get, &put).is_ok());
        assert_eq!(get("MuteOsd").as_deref(), Some("true"));
    }
}
