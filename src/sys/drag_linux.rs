//! Savoir qu'un glisser-déposer commence, où qu'il soit, et lire le texte d'une image.
//!
//! Wayland ne dit rien d'un glisser aux applications qu'il ne survole pas. Mais pour que les vieilles applications X11
//! puissent le recevoir, KWin prend la sélection `XdndSelection` au début de chaque glisser, et la rend à la fin. L'écouter
//! ne demande aucune surveillance : le fil dort entre deux.
use crate::{shelf::Pull, state::*};
use image::DynamicImage;
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{AtomEnum, ConnectionExt as _, KeyButMask},
    },
};

/// Quand rien ne dira que le glisser est fini : on n'attend pas plus. Le tenir au-dessus de la barre le prolonge.
const FORGOT: Duration = Duration::from_secs(6);

pub fn watch(s: &S) {
    let s = s.clone();
    // Sans X11 du tout, il reste le glisser qui passe sur la barre.
    if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
        return;
    }
    crate::guard::service("glisser", move || {
        loop {
            s.pause(Duration::MAX / 4, |d| d.cfg.magnet);
            let t = Instant::now();
            let _ = listen(&s);
            end(&s);
            // Xwayland s'arrête parfois, puis revient.
            std::thread::sleep(if t.elapsed() < Duration::from_secs(60) {
                Duration::from_secs(120)
            } else {
                Duration::from_secs(5)
            });
        }
    });
}
pub(super) fn begin(s: &S) {
    s.update(|d| {
        d.drag.away = Some(Instant::now());
        true
    })
}
pub(super) fn end(s: &S) {
    s.update(|d| d.drag.away.take().is_some())
}

fn listen(s: &S) -> Result<(), Box<dyn std::error::Error>> {
    let (c, n) = x11rb::connect(None)?;
    let root = c.setup().roots[n].root;
    let xdnd = c.intern_atom(false, b"XdndSelection")?.reply()?.atom;
    let check = c
        .intern_atom(false, b"_NET_SUPPORTING_WM_CHECK")?
        .reply()?
        .atom;
    let nested = c.query_extension(b"XWAYLAND")?.reply()?.present;
    c.xfixes_query_version(5, 0)?.reply()?;
    c.xfixes_select_selection_input(
        root,
        xdnd,
        SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE,
    )?;
    c.flush()?;
    // KWin rend la sélection à la fin du glisser. Avant sa réécriture (6.3 par exemple), il la gardait :
    // on ne compte sur lui qu'après l'avoir vu faire.
    let mut honest = false;
    let mut now: Option<(Instant, bool)> = None; // le glisser en cours, et s'il vient de KWin
    loop {
        let event = match now {
            // Rien en cours, ou une fin qui sera annoncée : le fil dort.
            None => Some(c.wait_for_event()?),
            Some((_, true)) if honest => Some(c.wait_for_event()?),
            Some((t, _)) => {
                std::thread::sleep(Duration::from_millis(150));
                // Sous Wayland, X11 ne sait pas toujours que le bouton est relâché.
                let over = if nested {
                    t.elapsed() > FORGOT && !s.get().drag.over
                } else {
                    let m = c.query_pointer(root)?.reply()?.mask;
                    !m.contains(KeyButMask::BUTTON1)
                };
                if over {
                    now = None;
                    end(s);
                }
                c.poll_for_event()?
            }
        };
        let Some(Event::XfixesSelectionNotify(e)) = event else {
            continue;
        };
        if e.owner == x11rb::NONE {
            honest |= now.is_some_and(|n| n.1);
            now = None;
            end(s);
            continue;
        }
        // Un onglet qu'on détache n'est pas à déposer ici, et l'aimant couvrirait les autres onglets.
        // Ce qui part de la barre n'a pas à y revenir.
        if s.get().drag.mine || !s.get().cfg.magnet || (nested && super::kwin::grips_tab()) {
            continue;
        }
        let wm = c
            .get_property(false, root, check, AtomEnum::WINDOW, 0, 1)?
            .reply()?
            .value32()
            .and_then(|mut v| v.next())
            .unwrap_or(0);
        let mask = !c.setup().resource_id_mask;
        now = Some((
            Instant::now(),
            nested && wm != 0 && wm & mask == e.owner & mask,
        ));
        begin(s);
    }
}

// ---------- ce que propose un glisser ----------
pub const URIS: &str = "text/uri-list";
const TEXTS: [&str; 4] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];
/// De quoi il s'agit, d'après les formats annoncés. Rien si on ne saurait qu'en faire, un onglet par exemple.
pub fn kind(m: &[String]) -> Option<crate::shelf::Kind> {
    use crate::shelf::Kind::*;
    let has = |k: &str| m.iter().any(|x| x == k);
    if m.iter().any(|x| {
        x.contains("tabbrowser-tab")
            || x.contains("chromium/x-window-drag")
            || x.starts_with("chromium/x-tab")
    }) {
        return None;
    }
    if m.iter().any(|x| x.starts_with("image/")) {
        return Some(if has(URIS) && !has("text/html") {
            File
        } else {
            Image
        });
    }
    if has(URIS) {
        return Some(if has("text/html") { Any } else { File });
    }
    TEXTS.iter().any(|t| has(t)).then_some(Text)
}
/// Le format à accepter d'abord, pour que celui qui donne sache qu'on prend.
pub fn best(m: &[String]) -> Option<&str> {
    m.iter()
        .map(String::as_str)
        .find(|x| *x == URIS || x.starts_with("image/") || TEXTS.contains(x))
}
/// Lit ce qui vient d'être lâché : un fichier, sinon une image, sinon le texte. `get` lit un format.
pub fn take(
    m: &[String],
    get: impl Fn(&str, usize) -> Option<Vec<u8>>,
) -> (Vec<PathBuf>, Option<String>) {
    use crate::shelf::{keep_image, page};
    let has = |k: &str| m.iter().any(|x| x == k);
    let words = |k: &str| {
        get(k, 1 << 20)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    };
    let uris = if has(URIS) {
        words(URIS)
    } else {
        String::new()
    };
    let files: Vec<PathBuf> = uris.lines().filter_map(super::desk::from_uri).collect();
    if !files.is_empty() {
        return (files, None);
    }
    let link = uris
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .unwrap_or_default();
    if let Some(k) = [
        "image/png",
        "image/jpeg",
        "image/webp",
        "image/gif",
        "image/bmp",
    ]
    .into_iter()
    .find(|k| has(k))
        && let Some(f) = get(k, 64 << 20).and_then(|b| {
            keep_image(
                &b,
                link.split(['?', '#'])
                    .next()
                    .unwrap_or_default()
                    .rsplit('/')
                    .next()
                    .unwrap_or_default(),
            )
        })
    {
        return (vec![f], None);
    }
    let html = if has("text/html") {
        words("text/html")
    } else {
        String::new()
    };
    page(&uris, &html, TEXTS.into_iter().find(|t| has(t)).map(words))
}

// ---------- ce qu'on donne ----------
/// Le laissez-passer des applications enfermées (Discord en Flatpak…) : sans lui, elles verraient un chemin interdit.
const PASS: &str = "application/vnd.portal.filetransfer";

pub fn pass(files: &[PathBuf]) -> Option<String> {
    use zbus::zvariant::{Fd, Value};
    let none = std::collections::HashMap::<&str, Value>::new;
    let open: Vec<_> = files
        .iter()
        .map(std::fs::File::open)
        .collect::<Result<_, _>>()
        .ok()?;
    let p = super::linux::proxy(
        super::linux::session()?,
        "org.freedesktop.portal.Documents",
        "/org/freedesktop/portal/documents",
        "org.freedesktop.portal.FileTransfer",
    )?;
    let mut how = none();
    // Certaines applications lisent une première fois en survol : le laissez-passer sert jusqu'au bout.
    how.insert("autostop", Value::from(false));
    let key: String = p.call("StartTransfer", &(how,)).ok()?;
    let fds: Vec<Fd> = open.iter().map(Fd::from).collect();
    p.call::<_, _, ()>("AddFiles", &(&key, fds, none())).ok()?;
    Some(key)
}
pub(super) fn offers(p: &Pull) -> Vec<&'static str> {
    p.pass.iter().map(|_| PASS).chain([URIS]).collect()
}
pub(super) fn answer(p: &Pull, mime: &str) -> Vec<u8> {
    if mime == PASS {
        return p.pass.clone().unwrap_or_default().into_bytes();
    }
    p.files
        .iter()
        .map(|f| super::desk::uri(f) + "\r\n")
        .collect::<String>()
        .into_bytes()
}

// ---------- texte d'une image ----------
/// Tesseract, celui que l'AppImage emporte ou celui du système. Tout se passe sur ce PC.
fn reader() -> Option<(PathBuf, Option<PathBuf>)> {
    let own = std::env::current_exe().ok().and_then(|e| {
        Some((
            e.with_file_name("tesseract"),
            e.parent()?.parent()?.join("share/tessdata"),
        ))
    });
    if let Some((bin, data)) = own.filter(|o| o.0.is_file() && o.1.is_dir()) {
        return Some((bin, Some(data)));
    }
    super::have("tesseract").then(|| ("tesseract".into(), None))
}
pub fn read_text(i: &DynamicImage) -> Result<String, String> {
    let (bin, data) = reader().ok_or("Il manque Tesseract pour lire les images. Installe « tesseract » et « tesseract-data-fra »")?;
    let cmd = || {
        let mut c = Command::new(&bin);
        if let Some(d) = &data {
            c.arg("--tessdata-dir").arg(d);
        }
        c.env("OMP_THREAD_LIMIT", "2");
        c
    };
    let o = cmd()
        .arg("--list-langs")
        .output()
        .map_err(|_| "Tesseract ne démarre pas")?;
    let have =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    let langs: Vec<&str> = ["fra", "eng"]
        .into_iter()
        .filter(|l| have.lines().any(|x| x.trim() == *l))
        .collect();
    if langs.is_empty() {
        return Err("Il manque les langues de Tesseract. Installe « tesseract-data-fra »".into());
    }
    let g = crate::shelf::legible(i, 4000);
    let mut p = cmd()
        .args(["stdin", "stdout", "--psm", "3", "-l", &langs.join("+")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Tesseract ne démarre pas")?;
    let mut to = p.stdin.take().ok_or("Tesseract ne répond pas")?;
    // Écrit à part : Tesseract peut répondre avant d'avoir tout lu, et chacun attendrait l'autre.
    crate::services::spawn("lecture", move || {
        let _ = write!(to, "P5\n{} {}\n255\n", g.width(), g.height())
            .and_then(|_| to.write_all(g.as_raw()));
    });
    let o = p
        .wait_with_output()
        .map_err(|_| "Tesseract ne répond pas")?;
    if !o.status.success() {
        return Err("Tesseract n'a pas su lire cette image".into());
    }
    Ok(String::from_utf8_lossy(&o.stdout)
        .replace('\u{c}', "")
        .trim()
        .to_owned())
}
/// Des fichiers, prêts à coller dans une messagerie ou un dossier.
pub fn copy_files(v: &[PathBuf]) -> Result<(), String> {
    if super::desk::clip_set(v, false) {
        return Ok(());
    }
    super::linux::x_clip(|c| c.set().file_list(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::Kind;
    fn m(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    #[test]
    fn ce_qu_on_tient() {
        assert_eq!(kind(&m(&[URIS, "text/plain"])), Some(Kind::File));
        assert_eq!(
            kind(&m(&["text/html", "text/plain;charset=utf-8"])),
            Some(Kind::Text)
        );
        assert_eq!(
            kind(&m(&["text/html", "image/png", URIS])),
            Some(Kind::Image)
        );
        assert_eq!(
            kind(&m(&[
                "application/x-moz-tabbrowser-tab",
                "text/x-moz-text-internal"
            ])),
            None
        );
        assert_eq!(kind(&m(&["application/x-truc"])), None);
    }
    #[test]
    fn ce_qu_on_lache() {
        let get = |k: &str, _| {
            Some(
                match k {
                    URIS => "file:///tmp/a%20b.png\r\n# note\r\nfile:///tmp/%C3%A9t%C3%A9.txt\r\n",
                    _ => "bonjour",
                }
                .as_bytes()
                .to_vec(),
            )
        };
        assert_eq!(
            take(&m(&[URIS, "text/plain"]), get),
            (vec!["/tmp/a b.png".into(), "/tmp/été.txt".into()], None)
        );
        assert_eq!(
            take(&m(&["text/plain"]), get),
            (vec![], Some("bonjour".into()))
        );
        let link = |k: &str, _| {
            Some(
                match k {
                    URIS => "https://exemple.fr/page\r\n",
                    _ => "",
                }
                .as_bytes()
                .to_vec(),
            )
        };
        assert_eq!(
            take(&m(&[URIS, "text/plain"]), link),
            (vec![], Some("https://exemple.fr/page".into()))
        );
    }
}
