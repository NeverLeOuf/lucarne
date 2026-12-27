//! Les pull requests ouvertes et les builds (GitHub Actions) des dépôts choisis. Rien ne part tant qu'aucun n'est ajouté.
use super::{From, News, Phase, STIR, change};
use crate::state::*;
use chrono::{DateTime, Duration as Span, Local};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::Ordering::SeqCst,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Build {
    None,
    Runs,
    Good,
    Bad,
    /// Une étape demande un accord sur GitHub.
    Waits,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Check {
    pub repo: String,
    pub branch: String,
    pub pr: Option<u64>,
    pub title: String,
    pub draft: bool,
    pub url: String,
    pub build: Build,
}

/// « propriétaire/dépôt », même collé depuis la barre d'adresse.
pub fn repo(raw: &str) -> Option<String> {
    let s = raw.trim();
    let s = s.split_once("github.com/").map_or(s, |x| x.1);
    let mut p = s.trim_end_matches(".git").split('/');
    let (a, b) = (p.next()?, p.next()?);
    let ok = |s: &str| {
        !s.is_empty()
            && s != ".."
            && s != "."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (ok(a) && ok(b)).then(|| format!("{a}/{b}"))
}

// ---------- jeton ----------
/// Il ouvre des dépôts privés : son propre fichier, jamais config.json.
fn token_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_default()
        .join("lucarne/github.json")
}
pub fn set_token(t: &str) {
    if t.is_empty() {
        let _ = std::fs::remove_file(token_path());
    } else {
        save_private(&token_path(), &t)
    }
}
pub fn has_token() -> bool {
    token_path().exists()
}
/// Celui qu'on a collé, sinon celui de l'outil `gh` s'il est connecté.
fn token() -> Option<String> {
    if let Some(t) = super::peek::<String>(&token_path()) {
        return Some(t);
    }
    let mut c = std::process::Command::new("gh");
    c.args(["auth", "token", "--hostname", "github.com"])
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // sans console
    let o = c.output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_owned()).filter(|t| !t.is_empty())
}

// ---------- lecture ----------
/// Une réponse déjà lue : GitHub ne compte pas les demandes auxquelles rien n'a changé.
type Seen = HashMap<String, (String, Value)>;
fn get(
    ag: &ureq::Agent,
    token: Option<&str>,
    path: &str,
    seen: &mut Seen,
) -> Result<Value, String> {
    let mut q = ag
        .get(format!("https://api.github.com/{path}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(t) = token {
        q = q.header("Authorization", format!("Bearer {t}"))
    }
    if let Some((tag, _)) = seen.get(path) {
        q = q.header("If-None-Match", tag)
    }
    let mut r = q.call().map_err(|e| match e {
        ureq::Error::StatusCode(401) => "GitHub refuse le jeton".into(),
        ureq::Error::StatusCode(403 | 429) => {
            "GitHub demande de patienter ; un jeton lève cette limite".into()
        }
        ureq::Error::StatusCode(404) => {
            "Dépôt introuvable, ou privé : il faut alors un jeton".to_owned()
        }
        _ => "GitHub ne répond pas".into(),
    })?;
    if r.status().as_u16() == 304
        && let Some((_, v)) = seen.get(path)
    {
        return Ok(v.clone());
    }
    let tag = r
        .headers()
        .get("etag")
        .and_then(|t| t.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let v: Value = r
        .body_mut()
        .read_json()
        .map_err(|_| "Réponse de GitHub illisible".to_owned())?;
    if !tag.is_empty() {
        seen.insert(path.into(), (tag, v.clone()));
    }
    Ok(v)
}
/// L'état d'un commit : la dernière exécution de chaque workflow, la pire l'emporte.
fn build(runs: &[&Value]) -> Build {
    let mut names = vec![];
    let mut all = Build::None;
    for r in runs {
        let n = &r["workflow_id"];
        if names.contains(&n) {
            continue;
        }
        names.push(n);
        let t = |k: &str| r[k].as_str().unwrap_or_default();
        let b = match (t("status"), t("conclusion")) {
            ("waiting", _) | (_, "action_required") => Build::Waits,
            ("completed", "failure" | "timed_out" | "startup_failure") => Build::Bad,
            ("completed", "success") => Build::Good,
            ("completed", _) => Build::None,
            _ => Build::Runs,
        };
        let rank = |b: Build| {
            [
                Build::None,
                Build::Good,
                Build::Runs,
                Build::Bad,
                Build::Waits,
            ]
            .iter()
            .position(|x| *x == b)
        };
        if rank(b) > rank(all) {
            all = b
        }
    }
    all
}
/// Une ligne par pull request ouverte, puis une par branche dont le build date de moins d'un jour.
fn merge(repo: &str, prs: &Value, runs: &Value, now: DateTime<Local>) -> Vec<Check> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let (prs, runs) = (list(prs), list(&runs["workflow_runs"]));
    let t = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let of = |sha: &Value| -> Vec<&Value> {
        runs.iter()
            .filter(|r| r["head_sha"] == *sha && !sha.is_null())
            .collect()
    };
    let mut v: Vec<Check> = prs
        .iter()
        .map(|p| Check {
            repo: repo.into(),
            branch: t(&p["head"]["ref"]),
            pr: p["number"].as_u64(),
            title: t(&p["title"]),
            draft: p["draft"] == true,
            url: t(&p["html_url"]),
            build: build(&of(&p["head"]["sha"])),
        })
        .collect();
    let mut had: Vec<String> = v.iter().map(|c| c.branch.clone()).collect();
    for r in &runs {
        let b = t(&r["head_branch"]);
        let fresh = DateTime::parse_from_rfc3339(r["updated_at"].as_str().unwrap_or_default())
            .is_ok_and(|a| now.signed_duration_since(a) < Span::days(1));
        if !fresh || had.contains(&b) {
            continue;
        }
        v.push(Check {
            repo: repo.into(),
            pr: None,
            title: t(&r["display_title"]),
            draft: false,
            url: t(&r["html_url"]),
            build: build(&of(&r["head_sha"])),
            branch: b.clone(),
        });
        had.push(b);
    }
    v
}
/// Un build qui vient de finir, ou qui réclame un accord.
fn news(old: &[Check], c: &Check) -> Option<News> {
    let was = old
        .iter()
        .find(|o| (&o.repo, &o.branch, o.pr) == (&c.repo, &c.branch, c.pr))
        .map_or(Build::None, |o| o.build);
    if was == c.build {
        return None;
    }
    let (title, phase) = match c.build {
        Build::Good if was == Build::Runs => ("Build réussi", Phase::Done),
        Build::Bad => ("Build en échec", Phase::Waits),
        Build::Waits => ("GitHub attend ton accord", Phase::Waits),
        _ => return None,
    };
    Some(News {
        title: title.into(),
        body: c.title.clone(),
        phase,
        from: From::Web(c.url.clone()),
    })
}

/// Dort tant qu'aucun dépôt n'est ajouté. Ensuite : chaque minute si un build court, toutes les trois minutes sinon.
pub fn run(s: &S) {
    let ag: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .https_only(true)
        .user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let (mut seen, mut known, mut fails) = (Seen::new(), Vec::<String>::new(), 0u32);
    loop {
        let (stir, repos) = (STIR.load(SeqCst), s.get().cfg.github.clone());
        let mut nap = Duration::from_secs(86_400);
        if repos.is_empty() {
            seen.clear();
            change(s, |a, _| (a.checks, a.trouble) = (vec![], None))
        } else {
            let token = token();
            let key = token.is_some();
            let (mut all, mut err) = (vec![], None);
            for r in &repos {
                let mut one =
                    |p: &str| get(&ag, token.as_deref(), &format!("repos/{r}/{p}"), &mut seen);
                let got = one("pulls?state=open&sort=updated&direction=desc&per_page=10")
                    .and_then(|p| Ok((p, one("actions/runs?per_page=40")?)));
                match got {
                    Ok((p, x)) => all.extend(merge(r, &p, &x, Local::now())),
                    Err(e) => {
                        // Une coupure ne vide pas la liste : la dernière lecture reste.
                        all.extend(
                            s.get()
                                .agents
                                .checks
                                .iter()
                                .filter(|c| c.repo == *r)
                                .cloned(),
                        );
                        err = Some(e)
                    }
                }
            }
            fails = if err.is_some() { fails + 1 } else { 0 };
            let runs = all.iter().any(|c| c.build == Build::Runs);
            // Sans jeton, GitHub n'accorde que soixante demandes par heure.
            let secs = match (key, runs) {
                (true, true) => 60,
                (true, false) => 180,
                _ => 300 * repos.len() as u64,
            };
            nap = Duration::from_secs((secs << fails.min(4)).min(3600));
            change(s, |a, d| {
                for c in all.iter().filter(|c| known.contains(&c.repo)) {
                    if let Some(n) = news(&a.checks, c) {
                        a.tell(n, d.quiet)
                    }
                }
                (a.checks, a.trouble) = (all, err)
            });
        }
        // Un dépôt tout juste ajouté n'annonce pas ses builds d'hier.
        known = repos;
        let end = Instant::now() + nap;
        let (had, mut stir) = (has_token(), stir);
        loop {
            s.pause(end.saturating_duration_since(Instant::now()), |d| {
                d.cfg.github != known || STIR.load(SeqCst) != stir
            });
            // La sonnette sert surtout aux agents : seul un jeton changé mérite une nouvelle lecture.
            stir = STIR.load(SeqCst);
            if Instant::now() >= end || s.get().cfg.github != known || had != has_token() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn adresses() {
        for s in [
            "neverleouf/lucarne",
            "https://github.com/neverleouf/lucarne/pull/3",
            " github.com/neverleouf/lucarne.git ",
        ] {
            assert_eq!(repo(s).as_deref(), Some("neverleouf/lucarne"), "{s}")
        }
        for s in ["", "lucarne", "a b/c", "../x", "a/b?c=d"] {
            assert_eq!(repo(s), None, "{s}")
        }
    }
    #[test]
    fn builds_reunis() {
        let now = Local::now();
        let run = |sha: &str, branch: &str, flow: u32, status: &str, end: &str, days: i64| {
            json!({"head_sha": sha, "head_branch": branch, "workflow_id": flow, "status": status, "conclusion": end,
                "display_title": "titre", "html_url": "https://x", "updated_at": (now - Span::days(days)).to_rfc3339()})
        };
        let prs = json!([{"number": 3, "title": "Ajout", "draft": false, "html_url": "https://pr",
            "head": {"ref": "ajout", "sha": "a"}}]);
        let runs = json!({"workflow_runs": [
            run("a", "ajout", 1, "completed", "success", 0),
            run("a", "ajout", 1, "completed", "failure", 0),
            run("a", "ajout", 2, "in_progress", "", 0),
            run("b", "main", 1, "completed", "failure", 0),
            run("c", "vieille", 1, "completed", "failure", 3),
        ]});
        let v = merge("a/b", &prs, &runs, now);
        assert_eq!(
            v.iter()
                .map(|c| (c.branch.as_str(), c.pr, c.build))
                .collect::<Vec<_>>(),
            [("ajout", Some(3), Build::Runs), ("main", None, Build::Bad)],
            "un essai relancé remplace le précédent, une vieille branche se tait"
        );
        let mut done = v[0].clone();
        done.build = Build::Good;
        assert_eq!(news(&v, &done).unwrap().title, "Build réussi");
        assert_eq!(news(std::slice::from_ref(&done), &done), None);
        assert_eq!(merge("a/b", &json!(null), &json!({}), now), vec![]);
    }
}
