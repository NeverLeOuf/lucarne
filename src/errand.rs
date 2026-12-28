//! Ce que les fenêtres de Lucarne (Fichiers, Photos…) confient à la barre : garder un fichier, l'envoyer au téléphone.
//!
//! La demande passe par la même porte que les questions des assistants IA (`sys::ask`), sur sa propre clé. Un assistant ne
//! peut pas s'en servir : `lucarne mcp` écrit lui-même la ligne qu'il transmet, et n'y met jamais cette clé.
use crate::state::{Cmd, S};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Errand {
    /// Dans la réserve de l'encoche.
    Keep(Vec<PathBuf>),
    /// Le panneau Téléphone s'ouvre avec ces fichiers, et la personne choisit à qui. Rien ne part tout seul.
    Phone(Vec<PathBuf>),
    /// La police survolée dans la fenêtre des réglages, à essayer sur la barre. Rien : l'essai est fini.
    Font(Option<crate::fonts::Face>),
}
use Errand::*;

#[derive(Serialize, Deserialize)]
struct Line {
    lucarne: Errand,
}
#[derive(Serialize, Deserialize)]
struct Reply {
    ok: bool,
    text: String,
}

/// Demande à la barre, et attend sa réponse : jamais depuis l'interface. L'erreur est une phrase à montrer.
pub fn ask(e: Errand) -> Result<String, String> {
    const ALONE: &str = "Lance d'abord la barre de Lucarne";
    // Les essais ne parlent pas à la barre de la personne qui les lance.
    if cfg!(test) {
        return Err(ALONE.into());
    }
    let line = serde_json::to_string(&Line { lucarne: e })
        .map_err(|_| "Ce nom de fichier ne passe pas")?;
    let r = crate::sys::ask(&line).ok_or(ALONE)?;
    match serde_json::from_str::<Reply>(&r) {
        Ok(r) if r.ok => Ok(r.text),
        Ok(r) => Err(r.text),
        Err(_) => Err("La barre n'a pas compris. Redémarre Lucarne après sa mise à jour".into()),
    }
}

/// Tout ce qui arrive par la porte : une demande de nos fenêtres, sinon la question d'un assistant IA.
pub fn answer(s: &S, line: &str) -> String {
    let Ok(l) = serde_json::from_str::<Line>(line) else {
        return crate::mcp::answer(s, line);
    };
    let r = crate::guard::catch(|| run(s, l.lucarne))
        .unwrap_or_else(|| Err("Lucarne a eu un souci avec cette demande".into()));
    let (ok, text) = match r {
        Ok(t) => (true, t),
        Err(t) => (false, t),
    };
    serde_json::to_string(&Reply { ok, text }).unwrap_or_default()
}
fn run(s: &S, e: Errand) -> Result<String, String> {
    let real = |v: Vec<PathBuf>| -> Result<Vec<PathBuf>, String> {
        let v: Vec<_> = v
            .into_iter()
            .filter(|p| p.is_absolute() && p.symlink_metadata().is_ok())
            .collect();
        if v.is_empty() {
            Err("Ce fichier n'existe plus".into())
        } else {
            Ok(v)
        }
    };
    match e {
        Keep(v) => {
            let v = real(v)?;
            let (n, max) = (v.len(), crate::state::STASH);
            s.update(|d| {
                // Dans l'ordre choisi : le premier reste devant.
                for f in v.into_iter().take(max).rev() {
                    d.store.keep(f)
                }
                true
            });
            s.save_store();
            Ok(if n > max {
                format!("La réserve garde {max} fichiers : les premiers y sont")
            } else if n > 1 {
                format!("{n} éléments dans la réserve de l'encoche")
            } else {
                "Dans la réserve de l'encoche".into()
            })
        }
        Phone(v) => {
            s.order(Cmd::Send(real(v)?));
            Ok("Choisis l'appareil dans l'encoche".into())
        }
        Font(f) => {
            // La fenêtre peut disparaître en plein essai : sans nouvelles d'elle, la barre reprend sa police.
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            s.update(|d| {
                d.font_try = f.map(|f| (f, Some(end)));
                true
            });
            Ok(String::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(e: Errand) -> String {
        serde_json::to_string(&Line { lucarne: e }).unwrap()
    }
    #[test]
    fn la_barre_garde_et_propose() {
        let s = crate::state::Shared::demo();
        let (a, b) = (std::env::temp_dir(), std::env::current_exe().unwrap());
        let r: Reply =
            serde_json::from_str(&answer(&s, &line(Keep(vec![a.clone(), b.clone()])))).unwrap();
        assert!(r.ok, "{}", r.text);
        assert_eq!(s.get().store.stash, [a.clone(), b]);
        // Le téléphone : la barre ouvre le choix, elle n'envoie rien d'elle-même.
        answer(&s, &line(Phone(vec![a.clone()])));
        assert_eq!(s.get().cmds, [Cmd::Send(vec![a])]);
        assert!(s.get().share.jobs.is_empty());
        // Un fichier disparu se dit, au lieu d'entrer dans la réserve.
        let r: Reply =
            serde_json::from_str(&answer(&s, &line(Keep(vec!["/nulle/part".into()])))).unwrap();
        assert!(!r.ok && s.get().store.stash.len() == 2);
    }
    /// Un assistant IA n'a pas cette porte : sa question reste une question.
    #[test]
    fn un_assistant_ne_commande_pas() {
        let s = crate::state::Shared::demo();
        let r = answer(
            &s,
            r#"{"who":"x","tool":"keep","args":{"lucarne":{"keep":["/tmp"]}}}"#,
        );
        assert!(r.contains("\"ok\":false"), "{r}");
    }
}
