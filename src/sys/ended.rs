//! « C'est fini » : une commande longue se termine dans un terminal qu'on ne regarde plus.
//! Rien ne tourne en attendant : on regarde une fois, en quittant le terminal, puis le noyau prévient à la fin.
use crate::state::*;
use chrono::{DateTime, Local};
use std::{
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::Duration,
};

/// Plus courte, elle était finie avant qu'on ait changé de fenêtre.
const LONG: i64 = 15;
/// Au-delà, quelqu'un lance des centaines de commandes : les plus anciennes s'oublient.
const MOST: usize = 32;

/// Un terminal, d'après son identifiant.
fn terminal(app: &str) -> bool {
    let n = app.rsplit('.').next().unwrap_or(app).to_lowercase();
    ["foot", "footclient", "rio", "warp", "st"].contains(&&*n)
        || [
            "term",
            "konsole",
            "kitty",
            "ghostty",
            "alacritty",
            "tilix",
            "yakuake",
            "ptyxis",
            "blackbox",
            "contour",
            "console",
        ]
        .iter()
        .any(|k| n.contains(k))
}

struct Bell {
    left: Mutex<Vec<(String, u32)>>,
    fd: OwnedFd,
}
static BELL: OnceLock<Bell> = OnceLock::new();
/// Une fenêtre n'est plus devant. Appelé pour chacune : ne fait que sonner.
pub(super) fn left(w: &Win) {
    if let Some(b) = BELL.get()
        && terminal(&w.app)
    {
        let mut v = b.left.lock().unwrap_or_else(|e| e.into_inner());
        v.push((w.id.clone(), w.pid));
        let one = 1u64;
        unsafe { libc::write(b.fd.as_raw_fd(), (&raw const one).cast(), 8) };
    }
}

/// Ce que le noyau dit d'un programme.
#[derive(Debug, PartialEq, Clone, Copy)]
struct Stat {
    parent: u32,
    group: i32,
    session: i32,
    tty: i32,
    front: i32, // le groupe au premier plan de son terminal
    born: u64,  // en battements d'horloge depuis le démarrage
}
fn stat(pid: u32) -> Option<Stat> {
    parse(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}
fn parse(s: &str) -> Option<Stat> {
    // Le nom, entre parenthèses, peut lui-même en contenir.
    let v: Vec<&str> = s.rsplit_once(')')?.1.split_whitespace().collect();
    Some(Stat {
        parent: v.get(1)?.parse().ok()?,
        group: v.get(2)?.parse().ok()?,
        session: v.get(3)?.parse().ok()?,
        tty: v.get(4)?.parse().ok()?,
        front: v.get(5)?.parse().ok()?,
        born: v.get(19)?.parse().ok()?,
    })
}
fn children(pid: u32) -> Vec<u32> {
    std::fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|t| std::fs::read_to_string(t.path().join("children")).ok())
        .flat_map(|s| {
            s.split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect::<Vec<u32>>()
        })
        .collect()
}
/// Les interpréteurs ouverts par ce terminal : chacun mène la session de son onglet.
fn shells(pid: u32, deep: u8, v: &mut Vec<u32>) {
    for c in children(pid) {
        match stat(c) {
            Some(s) if s.tty != 0 && s.session == c as i32 => v.push(c),
            Some(_) if deep > 0 => shells(c, deep - 1, v),
            _ => {}
        }
    }
}
/// Le programme au premier plan dans cet onglet, ou rien si l'interpréteur attend une commande.
fn running(shell: u32) -> Option<u32> {
    let s = stat(shell)?;
    if s.front <= 0 || s.front == s.group {
        return None;
    }
    let front = s.front as u32;
    // Dans « a | b », `a` a pu finir le premier : `b` porte encore son groupe.
    let alive = |p: &u32| stat(*p).is_some_and(|x| x.group == s.front);
    Some(front)
        .filter(alive)
        .or_else(|| children(shell).into_iter().find(alive))
}

struct Job {
    fd: OwnedFd,
    pid: u32,
    group: i32,
    piped: bool, // « a | b » : le code d'un seul ne dit rien de l'ensemble
    shell: u32,
    win: String,
    name: String,
    place: String,
    tab: Option<[String; 3]>,
    since: DateTime<Local>,
}
fn job(shell: u32, win: &str) -> Option<Job> {
    let pid = running(shell)?;
    let own = stat(pid)?;
    let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if raw < 0 {
        return None;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw as i32) };
    let up: f64 = std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split(' ')
        .next()?
        .parse()
        .ok()?;
    let tick = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    let age = (up - own.born as f64 / tick).max(0.0);
    let args = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let env = std::fs::read(format!("/proc/{shell}/environ")).unwrap_or_default();
    let env = |k: &str| {
        env.split(|b| *b == 0).find_map(|l| {
            let l = std::str::from_utf8(l).ok()?;
            Some(l.strip_prefix(k)?.strip_prefix('=')?.to_owned())
        })
    };
    let place: PathBuf = std::fs::read_link(format!("/proc/{shell}/cwd")).unwrap_or_default();
    Some(Job {
        fd,
        pid,
        group: own.group,
        piped: children(shell)
            .into_iter()
            .any(|p| p != pid && stat(p).is_some_and(|x| x.group == own.group)),
        shell,
        win: win.into(),
        name: name(&String::from_utf8_lossy(&args))?,
        place: if Some(&place) == dirs::home_dir().as_ref() {
            String::new()
        } else {
            place
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned())
        },
        tab: env("KONSOLE_DBUS_SERVICE")
            .zip(env("KONSOLE_DBUS_WINDOW"))
            .zip(env("KONSOLE_DBUS_SESSION"))
            .map(|((a, b), c)| [a, b, c]),
        since: Local::now() - chrono::Duration::milliseconds((age * 1000.0) as i64),
    })
}
/// Un logiciel à fenêtre lancé d'ici : le fermer n'apprend rien à personne.
fn shows(s: &S, j: &Job) -> bool {
    let v: Vec<u32> = s.get().windows.iter().map(|w| w.pid).collect();
    v.into_iter()
        .any(|p| p != 0 && stat(p).is_some_and(|x| x.group == j.group))
}
/// Le deuxième mot de ceux-là est un verbe. Ailleurs, ce peut être un mot de passe.
const VERBS: [&str; 24] = [
    "cargo",
    "git",
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "deno",
    "go",
    "make",
    "just",
    "ninja",
    "docker",
    "podman",
    "dotnet",
    "pip",
    "uv",
    "poetry",
    "flutter",
    "gradle",
    "mvn",
    "flatpak",
    "terraform",
    "kubectl",
    "gh",
];
/// La commande en deux mots, comme on la dirait : « cargo build », « build.sh ». Ses autres arguments peuvent être privés.
fn name(args: &str) -> Option<String> {
    let base = |s: &str| s.rsplit('/').next().unwrap_or(s).to_owned();
    // Certains récrivent leur ligne en une seule phrase : « npm run build ».
    let v: Vec<&str> = args.split(['\0', ' ']).filter(|a| !a.is_empty()).collect();
    let first = base(v.first()?).trim_start_matches('-').to_owned();
    let word = |a: &&&str| {
        a.len() <= 40 && !a.starts_with('-') && !a.contains(['=', ':', '@']) && !a.is_empty()
    };
    let next = v.get(1).filter(word).map(|a| base(a));
    let runs = ["sh", "bash", "zsh", "fish", "dash", "node", "perl", "ruby"].contains(&&*first)
        || first.starts_with("python");
    // Ailleurs, un nom de fichier n'apprend rien de plus que la commande.
    let verb = |a: &String| a.chars().all(|c| c.is_ascii_lowercase() || c == '-') && a.len() <= 12;
    let tool = VERBS.contains(&&*first);
    Some(match next {
        Some(n) if runs => n,
        Some(n) if tool && n == "run" => {
            let third = v.get(2).filter(word).map(|a| base(a));
            [Some(first), Some(n), third]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        }
        Some(n) if tool && verb(&n) => format!("{first} {n}"),
        _ => first,
    })
}
/// Comment il a fini : un code, 0 si tout va bien. Rien sur un noyau d'avant la 6.15.
fn code(fd: &OwnedFd) -> Option<i32> {
    const GET_INFO: libc::Ioctl = 0xC040_FF0Bu32 as libc::Ioctl;
    const EXIT: u64 = 1 << 3;
    #[repr(C)]
    struct Info {
        mask: u64,
        other: [u32; 13],
        exit: i32,
    }
    let mut i = Info {
        mask: EXIT,
        other: [0; 13],
        exit: 0,
    };
    let ok = unsafe { libc::ioctl(fd.as_raw_fd(), GET_INFO, &raw mut i) } == 0;
    // Tué par un signal : 128 de plus que son numéro, comme le disent les interpréteurs.
    (ok && i.mask & EXIT != 0).then_some({
        if i.exit & 0x7f != 0 {
            128 + (i.exit & 0x7f)
        } else {
            i.exit >> 8 & 0xff
        }
    })
}
fn span(s: i64) -> String {
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s:02} s"),
        (h, m, _) => format!("{h} h {m:02}"),
    }
}
/// Ce qu'il faut dire, sauf si c'est sous les yeux ou trop court.
fn say(j: &Job, code: Option<i32>, now: DateTime<Local>) -> Option<(String, String)> {
    let long = (now - j.since).num_seconds();
    // Ctrl+C, ou un onglet qu'on ferme : la personne sait déjà.
    if long < LONG || matches!(code, Some(130)) {
        return None;
    }
    let title = match code {
        Some(c) if c != 0 => format!("{} a échoué", j.name),
        _ => format!("{} a fini", j.name),
    };
    let mut body = format!("En {}", span(long));
    if !j.place.is_empty() {
        body += &format!(", dans {}", j.place)
    }
    Some((title, body))
}

pub(super) fn run(s: &S) {
    let b = match BELL.get() {
        Some(b) => b,
        None => {
            let raw = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
            if raw < 0 {
                return;
            }
            BELL.get_or_init(|| Bell {
                left: Default::default(),
                fd: unsafe { OwnedFd::from_raw_fd(raw) },
            })
        }
    };
    let mut jobs: Vec<Job> = vec![];
    loop {
        let watch = |fd: &OwnedFd| libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let mut v: Vec<_> = std::iter::once(&b.fd)
            .chain(jobs.iter().map(|j| &j.fd))
            .map(watch)
            .collect();
        if unsafe { libc::poll(v.as_mut_ptr(), v.len() as u64, -1) } < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        let ended: Vec<u32> = jobs
            .iter()
            .zip(&v[1..])
            .filter(|(_, p)| p.revents != 0)
            .map(|(j, _)| j.pid)
            .collect();
        if !ended.is_empty() {
            // Le temps que l'interpréteur en prenne acte, ou lance la suite de « a && b ».
            std::thread::sleep(Duration::from_millis(300));
        }
        for pid in ended {
            let Some(k) = jobs.iter().position(|j| j.pid == pid) else {
                continue;
            };
            let old = jobs.swap_remove(k);
            if let Some(next) = job(old.shell, &old.win) {
                if !shows(s, &next) {
                    jobs.push(Job {
                        since: old.since,
                        piped: next.piped || old.piped && next.group == old.group,
                        ..next
                    })
                }
                continue;
            }
            // Onglet fermé : c'est la personne, ou le terminal, qui a arrêté.
            if stat(old.shell).is_none() {
                continue;
            }
            let app = {
                let d = s.get();
                let w = d.windows.iter().find(|w| w.id == old.win);
                w.filter(|w| !w.active).map(|w| w.app.clone())
            };
            if let Some(app) = app
                && let Some((title, body)) =
                    say(&old, code(&old.fd).filter(|_| !old.piped), Local::now())
            {
                let link = Origin {
                    win: old.win,
                    // Un terminal lancé depuis Konsole en garde les traces : ce n'est pas son onglet.
                    tab: old.tab.filter(|_| app.to_lowercase().contains("konsole")),
                    ..Default::default()
                };
                super::notified(s, "", &app, title, body, Some(link))
            }
        }
        if v[0].revents != 0 {
            let mut n = 0u64;
            unsafe { libc::read(b.fd.as_raw_fd(), (&raw mut n).cast(), 8) };
            let left = std::mem::take(&mut *b.left.lock().unwrap_or_else(|e| e.into_inner()));
            for (win, pid) in left {
                let mut v = vec![];
                shells(pid, 2, &mut v);
                for sh in v {
                    let known = jobs.iter().position(|j| j.shell == sh);
                    // Mise de côté par Ctrl+Z, l'ancienne laisse sa place à celle qui tourne.
                    if known.is_some_and(|k| running(sh).is_none_or(|p| p == jobs[k].pid)) {
                        continue;
                    }
                    if let Some(j) = job(sh, &win).filter(|j| !shows(s, j)) {
                        if let Some(k) = known {
                            jobs.swap_remove(k);
                        }
                        jobs.push(j)
                    }
                }
            }
            let k = jobs.len().saturating_sub(MOST);
            jobs.drain(..k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn noms() {
        let n = |s: &str| name(&s.replace(' ', "\0")).unwrap_or_default();
        assert_eq!(n("cargo build --release"), "cargo build");
        assert_eq!(n("/usr/bin/ffmpeg -i secret.mov"), "ffmpeg");
        assert_eq!(n("bash /home/x/build.sh prod"), "build.sh");
        assert_eq!(n("python3 rendu.py"), "rendu.py");
        assert_eq!(n("npm run build"), "npm run build");
        assert_eq!(n("curl https://a:b@c.fr"), "curl");
        assert_eq!(n("mysql motdepasse"), "mysql");
        assert_eq!(n("outil run motdepasse"), "outil");
        assert_eq!(n("make"), "make");
        assert_eq!(name("npm run build"), Some("npm run build".into()));
        assert_eq!(name(""), None);
        assert!(terminal("org.kde.konsole") && terminal("com.mitchellh.ghostty"));
        assert!(
            terminal("foot") && !terminal("com.valvesoftware.portrait") && !terminal("firefox")
        );
        assert_eq!(
            [span(42), span(192), span(3900)],
            ["42 s", "3 min 12 s", "1 h 05"]
        );
        let s = parse("12 (a) b) S 10 12 9 34816 15 4 0 0 0 0 0 0 0 0 20 0 1 0 777 0").unwrap();
        assert_eq!(
            (s.parent, s.group, s.session, s.front, s.born),
            (10, 12, 9, 15, 777)
        );
    }
    /// Un vrai interpréteur dans un vrai terminal : la commande se trouve, sa suite aussi, et sa fin se lit.
    #[test]
    fn pour_de_vrai() {
        use std::{io::Write, process::*};
        let Ok(mut c) = Command::new("script")
            // `exec` : sans lui, le `sh` d'Ubuntu reste devant et passe pour l'onglet.
            .args(["-q", "-c", "exec bash --norc --noprofile -i", "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let mut keys = c.stdin.take().unwrap();
        let until = |f: &dyn Fn() -> Option<Job>| {
            (0..100).find_map(|_| {
                std::thread::sleep(Duration::from_millis(30));
                f()
            })
        };
        let look = || {
            let mut v = vec![];
            shells(c.id(), 2, &mut v);
            v.first().and_then(|s| job(*s, "w"))
        };
        std::thread::sleep(Duration::from_millis(400));
        assert!(look().is_none(), "il attend une commande");
        writeln!(keys, "sleep 1; bash -c 'sleep 1; exit 3'").unwrap();
        let j = until(&look).unwrap();
        assert_eq!(j.name, "sleep");
        assert!(!j.piped);
        // Une fenêtre ouverte par la commande : un logiciel, pas un travail qui finit.
        let s = Shared::demo();
        assert!(!shows(&s, &j));
        s.get().windows = vec![Win {
            pid: j.pid,
            ..Default::default()
        }];
        assert!(shows(&s, &j));
        let wait = |j: &Job| {
            let mut p = libc::pollfd {
                fd: j.fd.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            assert_eq!(unsafe { libc::poll(&mut p, 1, 5000) }, 1);
            std::thread::sleep(Duration::from_millis(200));
        };
        wait(&j);
        let k = job(j.shell, "w").expect("la suite");
        assert!(k.pid != j.pid);
        // Un noyau ancien ne dit pas le code : on annonce alors une simple fin.
        assert!([None, Some(0)].contains(&code(&j.fd)));
        wait(&k);
        assert!([None, Some(3)].contains(&code(&k.fd)));
        assert!(job(j.shell, "w").is_none());
        writeln!(keys, "sleep 1 | cat").unwrap();
        assert!(until(&look).unwrap().piped);
        let later = |s| k.since + chrono::Duration::seconds(s);
        assert!(say(&k, Some(3), later(3)).is_none(), "trop court");
        assert!(say(&k, Some(130), later(90)).is_none(), "Ctrl+C");
        assert!(say(&k, Some(2), later(90)).is_some(), "make qui échoue");
        assert!(say(&k, Some(3), later(90)).unwrap().0.ends_with("a échoué"));
        assert!(say(&k, None, later(90)).unwrap().0.ends_with("a fini"));
        let _ = c.kill();
        let _ = c.wait();
    }
}
