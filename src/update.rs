//! Mises à jour sous Windows : la dernière version publiée sur GitHub, posée par le même installateur.
//! Sous Linux, c'est le gestionnaire d'AppImage qui s'en charge : Lucarne ne demande rien.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    #[default]
    Idle,
    Busy(&'static str),
    Latest,
    Ready(String, String),
    Failed(String),
}
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(any(windows, test))]
const SETUP: &str = "Lucarne-Setup.exe";
/// « v0.10.0 » est plus récente que « 0.9.3 ». Une version illisible ne l'est jamais.
#[cfg(any(windows, test))]
fn newer(tag: &str, cur: &str) -> bool {
    let p = |s: &str| {
        let v: Vec<u32> = s
            .trim_start_matches('v')
            .split('.')
            .map(|x| x.parse().ok())
            .collect::<Option<_>>()?;
        (v.len() == 3).then_some(v)
    };
    matches!((p(tag), p(cur)), (Some(a), Some(b)) if a > b)
}
/// La version proposée et l'adresse de son installateur, s'il y a mieux que `cur`.
#[cfg(any(windows, test))]
fn pick(v: &serde_json::Value, cur: &str) -> Option<(String, String)> {
    let tag = v["tag_name"].as_str().filter(|t| newer(t, cur))?;
    let url = v["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == SETUP)?["browser_download_url"]
        .as_str()?;
    url.starts_with("https://github.com/NeverLeOuf/lucarne/")
        .then(|| (tag.trim_start_matches('v').into(), url.into()))
}

#[cfg(windows)]
pub use win::*;
#[cfg(windows)]
mod win {
    use super::*;
    use crate::{services::spawn, state::*};
    use std::{path::PathBuf, time::Duration};
    const LATEST: &str = "https://api.github.com/repos/NeverLeOuf/lucarne/releases/latest";

    fn dir() -> Option<PathBuf> {
        std::env::current_exe().ok()?.parent().map(Into::into)
    }
    /// Posée par l'installateur, et non un simple .exe lancé d'ici ou de là.
    pub fn installed() -> bool {
        dir().is_some_and(|d| d.join("uninstall.exe").is_file())
    }
    fn agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(600)))
            .timeout_connect(Some(Duration::from_secs(12)))
            .user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    }
    fn set(s: &S, u: Update) {
        s.update(|d| {
            let c = d.update != u;
            d.update = u;
            c
        })
    }

    fn check(s: &S) {
        set(s, Update::Busy("Recherche en cours…"));
        let r = agent()
            .get(LATEST)
            .call()
            .and_then(|mut r| r.body_mut().read_json::<serde_json::Value>());
        set(
            s,
            match r {
                Ok(v) => pick(&v, VERSION).map_or(Update::Latest, |(v, u)| Update::Ready(v, u)),
                Err(e) => Update::Failed(format!("GitHub ne répond pas : {e}")),
            },
        );
    }
    /// Une fois par jour, et rien si le réglage est coupé.
    pub fn watch(s: S) {
        if !installed() {
            return;
        }
        if let Some(d) = dir() {
            let _ = std::fs::remove_file(d.join("lucarne.old.exe"));
        }
        spawn("update", move || {
            let mut told = String::new();
            std::thread::sleep(Duration::from_secs(60));
            loop {
                if s.get().cfg.updates && !matches!(s.get().update, Update::Busy(_)) {
                    check(&s);
                    let u = s.get().update.clone();
                    if let Update::Ready(v, _) = u
                        && v != told
                    {
                        s.toast(format!("Lucarne {v} est prête : Réglages, Version"));
                        told = v
                    }
                }
                std::thread::sleep(Duration::from_secs(24 * 3600));
            }
        });
    }
    pub fn look(s: &S) {
        let s = s.clone();
        spawn("update", move || check(&s));
    }
    /// Télécharge puis laisse la place : l'installateur ferme Lucarne et la relance.
    pub fn install(s: &S, url: String) {
        let s = s.clone();
        set(&s, Update::Busy("Téléchargement…"));
        spawn("update", move || {
            let go = || -> Result<(), String> {
                let f = std::env::temp_dir().join(SETUP);
                let mut r = agent().get(&url).call().map_err(|e| e.to_string())?;
                let want = r
                    .headers()
                    .get("content-length")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok());
                let n = {
                    let mut o = std::fs::File::create(&f).map_err(|e| e.to_string())?;
                    std::io::copy(&mut r.body_mut().as_reader(), &mut o)
                        .map_err(|e| e.to_string())?
                };
                if want.is_some_and(|w| w != n) {
                    return Err("téléchargement incomplet".into());
                }
                set(&s, Update::Busy("Installation : Lucarne va se relancer."));
                // S'il réussit, la barre est déjà fermée quand il rend la main.
                let r = std::process::Command::new(f)
                    .args(["/S", "/RELANCE"])
                    .status()
                    .map_err(|e| e.to_string())?;
                if r.success() {
                    Ok(())
                } else {
                    Err("ferme les fenêtres de Lucarne, puis réessaie".into())
                }
            };
            set(
                &s,
                match go() {
                    Ok(()) => Update::Busy("Installée. Relance Lucarne."),
                    Err(e) => Update::Failed(format!("Mise à jour impossible : {e}")),
                },
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        for (a, b, r) in [
            ("v0.10.0", "0.9.3", true),
            ("v0.2.0", "0.1.0", true),
            ("v0.1.0", "0.1.0", false),
            ("v0.1.0", "0.2.0", false),
            ("continuous", "0.1.0", false),
            ("v1.0", "0.1.0", false),
        ] {
            assert_eq!(newer(a, b), r, "{a} {b}")
        }
    }
    #[test]
    fn choix_de_l_installateur() {
        let v = |url: &str| serde_json::json!({ "tag_name": "v0.2.0", "assets": [{ "name": "Lucarne-x86_64.AppImage", "browser_download_url": "x" }, { "name": SETUP, "browser_download_url": url }] });
        let ok = "https://github.com/NeverLeOuf/lucarne/releases/download/v0.2.0/Lucarne-Setup.exe";
        assert_eq!(pick(&v(ok), "0.1.0"), Some(("0.2.0".into(), ok.into())));
        assert_eq!(pick(&v(ok), "0.2.0"), None);
        assert_eq!(
            pick(&v("https://ailleurs.example/Lucarne-Setup.exe"), "0.1.0"),
            None
        );
        assert_eq!(
            pick(&serde_json::json!({ "message": "Not Found" }), "0.1.0"),
            None
        );
    }
}
