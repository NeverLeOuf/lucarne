//! Opérations sur les fichiers : rien n'est jamais écrasé, la source d'un déplacement
//! n'est retirée qu'une fois la copie complète.
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};

/// « rapport.pdf » -> « rapport (2).pdf » si le nom est déjà pris.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if p.symlink_metadata().is_err() {
        return p;
    }
    let (stem, ext) = match name.rfind('.').filter(|i| *i > 0) {
        Some(i) => name.split_at(i),
        None => (name, ""),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap()
}
/// Avancement d'une opération, lu par l'interface pendant qu'elle tourne.
#[derive(Default)]
pub struct Prog {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}
impl Prog {
    fn stop(&self) -> io::Result<()> {
        if self.cancel.load(Relaxed) {
            Err(io::Error::other("annulé"))
        } else {
            Ok(())
        }
    }
}
/// Taille d'un fichier ou d'une arborescence, sans suivre les liens ni changer de disque.
pub fn weight(p: &Path, stop: &(dyn Fn() -> bool + Sync)) -> u64 {
    use rayon::prelude::*;
    let Ok(m) = p.symlink_metadata() else {
        return 0;
    };
    if !m.is_dir() {
        return if m.is_file() { m.len() } else { 0 };
    }
    #[cfg(unix)]
    let dev = std::os::unix::fs::MetadataExt::dev(&m);
    #[cfg(windows)]
    let dev = 0;
    fn walk(d: &Path, dev: u64, stop: &(dyn Fn() -> bool + Sync)) -> u64 {
        if stop() {
            return 0;
        }
        let mut sub = vec![];
        let mut n = 0;
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue }; // ne suit pas les liens
            if m.is_file() {
                n += m.len()
            } else if m.is_dir() {
                #[cfg(unix)]
                if std::os::unix::fs::MetadataExt::dev(&m) != dev {
                    continue;
                }
                sub.push(e.path());
            }
        }
        n + sub.par_iter().map(|p| walk(p, dev, stop)).sum::<u64>()
    }
    walk(p, dev, stop)
}
fn copy_tree(from: &Path, to: &Path, g: &Prog) -> io::Result<()> {
    g.stop()?;
    let m = from.symlink_metadata()?;
    if m.is_symlink() {
        #[cfg(unix)]
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
        #[cfg(windows)]
        return fs::copy(from, to).map(|_| ());
    }
    if m.is_dir() {
        fs::create_dir(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()), g)?
        }
        return fs::set_permissions(to, m.permissions());
    }
    if !m.is_file() {
        return Ok(());
    } // tubes, sockets, périphériques
    let (src, mut dst) = (fs::File::open(from)?, fs::File::create_new(to)?);
    // Par tranches, pour suivre et interrompre ; le noyau copie lui-même quand il le peut.
    loop {
        g.stop()?;
        let n = io::copy(&mut io::Read::take(&src, 32 << 20), &mut dst)?;
        if n == 0 {
            break;
        }
        g.done.fetch_add(n, Relaxed);
    }
    dst.set_permissions(m.permissions())?;
    if let Ok(t) = m.modified() {
        let _ = dst.set_modified(t);
    }
    Ok(())
}
fn remove(p: &Path) -> io::Result<()> {
    if p.symlink_metadata()?.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}
/// Copie ou déplace vers un chemin précis, qui ne doit pas exister.
fn place(src: &Path, to: &Path, mv: bool, g: &Prog) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(io::Error::other("le nom est déjà pris"));
    }
    if mv && fs::rename(src, to).is_ok() {
        g.done.fetch_add(1, Relaxed);
        return Ok(());
    }
    if let Err(x) = copy_tree(src, to, g) {
        // Copie partielle, créée par nous. Un nom apparu entre-temps n'est pas à nous.
        if x.kind() != io::ErrorKind::AlreadyExists {
            let _ = remove(to);
        }
        return Err(x);
    }
    // D'un disque à l'autre : la source ne part qu'une fois la copie vraiment écrite, pas seulement en mémoire.
    if mv {
        flush(to)?;
        remove(src)?
    }
    Ok(())
}
#[cfg(target_os = "linux")]
fn flush(p: &Path) -> io::Result<()> {
    let f = fs::File::open(p.parent().unwrap_or(p))?;
    if unsafe { libc::syncfs(std::os::fd::AsRawFd::as_raw_fd(&f)) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
#[cfg(not(target_os = "linux"))]
fn flush(_: &Path) -> io::Result<()> {
    Ok(())
}
pub fn transfer(src: &Path, dir: &Path, mv: bool, g: &Prog) -> Result<PathBuf, String> {
    let name = src.file_name().ok_or("nom invalide")?.to_string_lossy();
    let e = |e: io::Error| format!("{name} : {}", super::plain(&e));
    let (rs, rd) = (
        src.canonicalize()
            .or_else(|x| {
                if src.is_symlink() {
                    Ok(src.to_owned())
                } else {
                    Err(x)
                }
            })
            .map_err(e)?,
        dir.canonicalize().map_err(e)?,
    );
    if src.is_dir() && !src.is_symlink() && rd.starts_with(&rs) {
        return Err(format!(
            "{name} : impossible de placer un dossier dans lui-même"
        ));
    }
    if mv && src.parent().and_then(|p| p.canonicalize().ok()).as_deref() == Some(&rd) {
        return Ok(src.into());
    }
    let to = free_name(dir, &name);
    place(src, &to, mv, g).map_err(e)?;
    Ok(to)
}

// ---------- noms déjà pris ----------
/// Que faire quand le nom existe déjà à l'arrivée. Aucun choix ne détruit quoi que ce soit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clash {
    Both,
    Replace,
    Merge,
    Skip,
}
type Bin<'a> = &'a dyn Fn(&Path) -> Result<(), String>;
pub fn to_bin(p: &Path) -> Result<(), String> {
    trash::delete(p).map_err(|e| format!("corbeille indisponible ({e})"))
}

/// Ceux dont le nom est déjà pris. Copier un fichier dans son propre dossier le double : rien à demander.
pub fn clashes(src: &[PathBuf], dir: &Path) -> Vec<PathBuf> {
    let home = dir.canonicalize().ok();
    src.iter()
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| dir.join(n).symlink_metadata().is_ok())
                && p.parent().and_then(|d| d.canonicalize().ok()) != home
        })
        .cloned()
        .collect()
}
/// Vrai dossier, et non lien vers un dossier.
pub fn real_dir(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_dir())
}

#[derive(Default)]
struct Log {
    pairs: Vec<(PathBuf, PathBuf)>,
    binned: Vec<PathBuf>,
    errs: Vec<String>,
}
/// Copie ou déplace un lot. Rend de quoi l'annuler, même partiel, et ce qui a échoué.
pub fn bring(
    src: &[PathBuf],
    dir: &Path,
    mv: bool,
    how: Clash,
    bin: Bin,
    g: &Prog,
) -> (Option<Undo>, Vec<String>) {
    let (at, mut l) = (chrono::Utc::now().timestamp(), Log::default());
    let taken: std::collections::HashSet<PathBuf> = clashes(src, dir).into_iter().collect();
    for p in src {
        if g.cancel.load(Relaxed) {
            break;
        }
        let to = dir.join(p.file_name().unwrap_or_default());
        let how = if taken.contains(p) { how } else { Clash::Both };
        let r = match how {
            Clash::Skip => continue,
            Clash::Replace => replace(p, &to, mv, bin, g, &mut l),
            Clash::Merge if real_dir(p) && real_dir(&to) => {
                apart(p, &to).and_then(|_| merge(p, &to, mv, bin, g, &mut l))
            }
            _ => transfer(p, dir, mv, g).map(|to| {
                if to != *p {
                    l.pairs.push((p.clone(), to))
                }
            }),
        };
        if let Err(e) = r {
            l.errs.push(e)
        }
    }
    let mut u = vec![];
    if !l.pairs.is_empty() {
        u.push(if mv {
            Undo::Moved(l.pairs)
        } else {
            Undo::Made(l.pairs.into_iter().map(|p| p.1).collect())
        })
    }
    // Après : la place doit d'abord être rendue.
    if !l.binned.is_empty() {
        u.push(Undo::Trashed(l.binned, at))
    }
    (
        if u.len() > 1 {
            Some(Undo::Many(u))
        } else {
            u.pop()
        },
        l.errs,
    )
}
/// Remplacer un dossier par ce qu'il contient, ou un fichier par lui-même, perdrait tout.
fn apart(src: &Path, to: &Path) -> Result<(), String> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let (Ok(a), Ok(b)) = (src.canonicalize(), to.canonicalize()) else {
        return Ok(());
    };
    if a.starts_with(&b) || b.starts_with(&a) {
        Err(format!("{name} : l'un contient l'autre"))
    } else {
        Ok(())
    }
}
/// L'ancien part à la corbeille, et seulement quand le nouveau est prêt à prendre sa place.
fn replace(src: &Path, to: &Path, mv: bool, bin: Bin, g: &Prog, l: &mut Log) -> Result<(), String> {
    let name = to
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let e = |e: io::Error| format!("{name} : {}", super::plain(&e));
    apart(src, to)?;
    let out = |l: &mut Log| {
        bin(to)
            .map_err(|e| format!("{name} : {e}"))
            .map(|_| l.binned.push(to.into()))
    };
    if mv
        && to
            .parent()
            .is_some_and(|d| crate::sys::probe::same_disk(src, d))
    {
        out(l)?;
        place(src, to, true, g).map_err(e)?;
    } else {
        let tmp = free_name(
            to.parent().ok_or("dossier inconnu")?,
            &format!(".lucarne-{}-{name}", std::process::id()),
        );
        place(src, &tmp, false, g).map_err(e)?;
        if let Err(x) = out(l) {
            let _ = remove(&tmp);
            return Err(x);
        }
        place(&tmp, to, true, g).map_err(e)?;
        if mv {
            flush(to).and_then(|_| remove(src)).map_err(e)?
        }
    }
    l.pairs.push((src.into(), to.into()));
    Ok(())
}
/// Verse un dossier dans un autre. Deux fichiers différents de même nom restent côte à côte ; deux identiques n'en font qu'un.
fn merge(src: &Path, to: &Path, mv: bool, bin: Bin, g: &Prog, l: &mut Log) -> Result<(), String> {
    let e = |p: &Path, e: io::Error| format!("{} : {e}", p.display());
    for c in fs::read_dir(src).map_err(|x| e(src, x))? {
        let c = c.map_err(|x| e(src, x))?.path();
        g.stop().map_err(|x| e(&c, x))?;
        let name = c
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let t = to.join(c.file_name().unwrap_or_default());
        if real_dir(&c) && real_dir(&t) {
            merge(&c, &t, mv, bin, g, l)?;
            continue;
        }
        if twins(&c, &t) {
            if mv {
                bin(&c)?;
                l.binned.push(c)
            }
            continue;
        }
        let t = if t.symlink_metadata().is_ok() {
            free_name(to, &name)
        } else {
            t
        };
        // Un fichier illisible n'arrête pas les autres.
        match place(&c, &t, mv, g) {
            Ok(()) => l.pairs.push((c, t)),
            Err(x) => l.errs.push(e(&c, x)),
        }
    }
    if mv {
        let _ = fs::remove_dir(src);
    } // refusé tant qu'il reste quelque chose
    Ok(())
}
fn twins(a: &Path, b: &Path) -> bool {
    let (Ok(x), Ok(y)) = (a.symlink_metadata(), b.symlink_metadata()) else {
        return false;
    };
    if !x.is_file() || !y.is_file() || x.len() != y.len() {
        return false;
    }
    let (Ok(x), Ok(y)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let (mut x, mut y) = (
        io::BufReader::with_capacity(1 << 16, x),
        io::BufReader::with_capacity(1 << 16, y),
    );
    use io::BufRead;
    loop {
        let (Ok(p), Ok(q)) = (x.fill_buf(), y.fill_buf()) else {
            return false;
        };
        let n = p.len().min(q.len());
        if n == 0 {
            return p.len() == q.len();
        }
        if p[..n] != q[..n] {
            return false;
        }
        x.consume(n);
        y.consume(n);
    }
}

// ---------- archives ----------
/// bsdtar : fourni avec Windows, présent sur la plupart des Linux. Il refuse de lui-même
/// les chemins absolus et les « .. » qui sortiraient du dossier d'arrivée.
fn tar(args: &[&std::ffi::OsStr], g: &Prog) -> Result<(), String> {
    #[cfg(windows)]
    let mut c = {
        let mut c = std::process::Command::new(
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
                .join("System32\\tar.exe"),
        );
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut c = std::process::Command::new("bsdtar");
    let mut ch = c
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                "Il manque l'outil qui ouvre les archives : installe « libarchive » (bsdtar)".into()
            } else {
                e.to_string()
            }
        })?;
    // Lu à part : un tube plein bloquerait l'archiveur.
    let mut err = ch.stderr.take().unwrap();
    let h = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = io::Read::read_to_end(&mut err, &mut b);
        String::from_utf8_lossy(&b)
            .lines()
            .next()
            .unwrap_or("échec")
            .to_owned()
    });
    let st = loop {
        if g.cancel.load(Relaxed) {
            let _ = ch.kill();
            let _ = ch.wait();
            return Err("annulé".into());
        }
        if let Some(s) = ch.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    };
    let e = h.join().unwrap_or_default();
    if st.success() { Ok(()) } else { Err(e) }
}
/// Toujours dans un dossier neuf : rien d'existant n'est touché.
pub fn extract(p: &Path, g: &Prog) -> Result<PathBuf, String> {
    let name = p.file_name().ok_or("nom invalide")?.to_string_lossy();
    let low = name.to_lowercase();
    let cut = [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"]
        .iter()
        .find(|e| low.ends_with(**e))
        .map_or_else(
            || name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len()),
            |e| name.len() - e.len(),
        );
    let to = free_name(
        p.parent().ok_or("dossier inconnu")?,
        name.get(..cut).unwrap_or(&name),
    );
    fs::create_dir(&to).map_err(|e| e.to_string())?;
    if let Err(e) = tar(&["-xf".as_ref(), p.as_ref(), "-C".as_ref(), to.as_ref()], g) {
        let _ = fs::remove_dir_all(&to);
        return Err(format!("{name} : {e}"));
    }
    Ok(to)
}
pub fn compress(v: &[PathBuf], dir: &Path, g: &Prog) -> Result<PathBuf, String> {
    let base = if let [p] = v {
        p.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    } else {
        "Archive".into()
    };
    let to = free_name(dir, &format!("{base}.zip"));
    // Noms relatifs préfixés de « ./ » : un fichier nommé « -x » ou « @x » reste un fichier.
    let names: Vec<std::ffi::OsString> = v
        .iter()
        .map(|p| {
            Path::new(".")
                .join(p.strip_prefix(dir).unwrap_or(p))
                .into_os_string()
        })
        .collect();
    let mut a: Vec<&std::ffi::OsStr> = vec![
        "-a".as_ref(),
        "-cf".as_ref(),
        to.as_ref(),
        "-C".as_ref(),
        dir.as_ref(),
    ];
    a.extend(names.iter().map(|n| n.as_os_str()));
    if let Err(e) = tar(&a, g) {
        let _ = fs::remove_file(&to);
        return Err(e);
    }
    Ok(to)
}

/// Ce qu'il faut pour revenir en arrière.
#[derive(Clone, Debug)]
pub enum Undo {
    Moved(Vec<(PathBuf, PathBuf)>),
    Made(Vec<PathBuf>),
    Trashed(Vec<PathBuf>, i64),
    Many(Vec<Undo>),
}
impl Undo {
    pub fn label(&self) -> &'static str {
        match self {
            Undo::Moved(_) => "Déplacement ou nom annulé",
            Undo::Made(_) => "Création annulée (à la corbeille)",
            Undo::Trashed(..) => "Restauré depuis la corbeille",
            Undo::Many(_) => "Tout est remis comme avant",
        }
    }
    /// Ne remplace jamais ce qui aurait pris la place entre-temps.
    pub fn run(self, g: &Prog) -> Result<(), String> {
        match self {
            Undo::Moved(v) => unmove(&v, g),
            Undo::Many(v) => {
                let e: Vec<String> = v.into_iter().filter_map(|u| u.run(g).err()).collect();
                if e.is_empty() {
                    Ok(())
                } else {
                    Err(e.join(" ; "))
                }
            }
            Undo::Made(v) => {
                let v: Vec<_> = v
                    .into_iter()
                    .filter(|p| p.symlink_metadata().is_ok())
                    .collect();
                trash::delete_all(&v).map_err(|e| e.to_string())
            }
            Undo::Trashed(v, at) => {
                let l = trash::os_limited::list().map_err(|e| e.to_string())?;
                let pick: Vec<_> = v
                    .iter()
                    .filter_map(|p| {
                        l.iter()
                            .filter(|i| i.original_path() == *p && i.time_deleted >= at - 2)
                            .max_by_key(|i| i.time_deleted)
                    })
                    .cloned()
                    .collect();
                if pick.len() < v.len() {
                    return Err("Certains éléments ne sont plus dans la corbeille".into());
                }
                trash::os_limited::restore_all(pick).map_err(|e| e.to_string())
            }
        }
    }
}
fn unmove(v: &[(PathBuf, PathBuf)], g: &Prog) -> Result<(), String> {
    // En deux temps : un renommage en lot peut avoir échangé des noms.
    if v.iter().all(|(a, b)| a.parent() == b.parent()) {
        return swap(
            &v.iter()
                .map(|(a, b)| (b.clone(), a.clone()))
                .collect::<Vec<_>>(),
        );
    }
    let e: Vec<String> = v
        .iter()
        .rev()
        .filter_map(|(a, b)| {
            a.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|_| place(b, a, true, g))
                .err()
                .map(|e| format!("{} : {e}", a.display()))
        })
        .collect();
    if e.is_empty() {
        Ok(())
    } else {
        Err(e.join(" ; "))
    }
}

/// Applique le modèle : {nom} {ext} {n} {date}, après rechercher/remplacer.
pub fn pattern(p: &Path, find: &str, rep: &str, tpl: &str, n: usize, width: usize) -> String {
    let full = p
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let (stem, ext) = if p.is_dir() {
        (full.as_str(), "")
    } else {
        match full.rfind('.').filter(|i| *i > 0) {
            Some(i) => (&full[..i], &full[i + 1..]),
            None => (full.as_str(), ""),
        }
    };
    let stem = if find.is_empty() {
        stem.to_owned()
    } else {
        stem.replace(find, rep)
    };
    let date = || {
        p.metadata()
            .and_then(|m| m.modified())
            .map(|t| {
                chrono::DateTime::<chrono::Local>::from(t)
                    .format("%Y-%m-%d")
                    .to_string()
            })
            .unwrap_or_default()
    };
    // Un seul passage : un nom qui contient « {n} » n'est pas interprété à son tour.
    let (mut out, mut rest) = (String::new(), tpl);
    while let Some(i) = rest.find('{') {
        out += &rest[..i];
        rest = &rest[i..];
        let (k, v) = if rest.starts_with("{nom}") {
            (5, stem.clone())
        } else if rest.starts_with("{ext}") {
            (5, ext.to_owned())
        } else if rest.starts_with("{n}") {
            (3, format!("{n:0width$}"))
        } else if rest.starts_with("{date}") {
            (6, date())
        } else {
            (1, "{".into())
        };
        out += &v;
        rest = &rest[k..];
    }
    out += rest;
    if !ext.is_empty() && !tpl.contains("{ext}") {
        out += ".";
        out += ext
    }
    out
}
/// Première raison de refuser un lot, avec la ligne fautive.
pub fn check(v: &[(PathBuf, String)]) -> Option<(usize, &'static str)> {
    let from: std::collections::HashSet<&Path> = v.iter().map(|x| x.0.as_path()).collect();
    let mut seen = std::collections::HashSet::new();
    v.iter().enumerate().find_map(|(i, (p, n))| {
        let to = p.with_file_name(n);
        if n.trim().is_empty()
            || n == "."
            || n == ".."
            || n.contains(['/', '\\', '\0'])
            || (cfg!(windows) && n.contains([':', '*', '?', '"', '<', '>', '|']))
        {
            Some((i, "nom invalide"))
        } else if !seen.insert(if cfg!(windows) {
            PathBuf::from(to.to_string_lossy().to_lowercase())
        } else {
            to.clone()
        }) {
            Some((i, "nom en double"))
        } else if to != *p
            && !from.contains(to.as_path())
            && to.symlink_metadata().is_ok()
            && !same(&to, p)
        {
            Some((i, "nom déjà pris"))
        } else {
            None
        }
    })
}
fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .ok()
        .is_some_and(|x| b.canonicalize().ok() == Some(x))
}
/// Renommages simultanés via des noms provisoires. Tout ou rien.
fn swap(v: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let from: std::collections::HashSet<&Path> = v.iter().map(|x| x.0.as_path()).collect();
    if let Some((_, t)) = v
        .iter()
        .find(|(p, t)| !from.contains(t.as_path()) && t.symlink_metadata().is_ok() && !same(t, p))
    {
        return Err(format!(
            "« {} » existe déjà",
            t.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    let mut log: Vec<(PathBuf, PathBuf)> = vec![];
    let go = |a: &Path, b: &Path, log: &mut Vec<(PathBuf, PathBuf)>| -> io::Result<()> {
        if b.symlink_metadata().is_ok() && !same(a, b) {
            return Err(io::Error::other("nom pris entre-temps"));
        }
        fs::rename(a, b)?;
        log.push((a.into(), b.into()));
        Ok(())
    };
    let tmp = |i: usize, p: &Path| p.with_file_name(format!(".lucarne-{}-{i}", std::process::id()));
    let r = (|| {
        for (i, (a, _)) in v.iter().enumerate() {
            go(a, &tmp(i, a), &mut log)?
        }
        for (i, (a, b)) in v.iter().enumerate() {
            go(&tmp(i, a), b, &mut log)?
        }
        Ok(())
    })();
    r.map_err(|e: io::Error| {
        for (a, b) in log.iter().rev() {
            let _ = fs::rename(b, a);
        }
        e.to_string()
    })
}
pub fn rename_many(v: &[(PathBuf, String)]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if let Some((i, why)) = check(v) {
        return Err(format!("« {} » : {why}", v[i].1));
    }
    let v: Vec<(PathBuf, PathBuf)> = v
        .iter()
        .map(|(p, n)| (p.clone(), p.with_file_name(n)))
        .filter(|(a, b)| a != b)
        .collect();
    swap(&v)?;
    Ok(v)
}
pub fn rename(p: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err("Nom invalide".into());
    }
    let to = p.with_file_name(name);
    if to == p {
        return Ok(to);
    }
    // Changer seulement la casse reste permis sur les systèmes qui l'ignorent.
    let same = to
        .canonicalize()
        .ok()
        .is_some_and(|a| p.canonicalize().ok() == Some(a));
    if to.symlink_metadata().is_ok() && !same {
        return Err(format!("« {name} » existe déjà"));
    }
    fs::rename(p, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sans_perte() {
        let d = std::env::temp_dir().join(format!("lucarne-ops-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("a/sub")).unwrap();
        fs::create_dir_all(d.join("b")).unwrap();
        fs::write(d.join("a/x.txt"), "source").unwrap();
        fs::write(d.join("a/sub/y"), "y").unwrap();
        fs::write(d.join("b/x.txt"), "déjà là").unwrap();
        let g = Prog::default();
        // copie : renomme au lieu d'écraser
        let t = transfer(&d.join("a/x.txt"), &d.join("b"), false, &g).unwrap();
        assert_eq!(t.file_name().unwrap(), "x (2).txt");
        assert_eq!(fs::read_to_string(d.join("b/x.txt")).unwrap(), "déjà là");
        assert!(transfer(&d.join("a"), &d.join("a/sub"), true, &g).is_err());
        assert!(d.join("a/sub/y").exists());
        // déplacement dans le même dossier : sans effet
        assert_eq!(
            transfer(&d.join("a/x.txt"), &d.join("a"), true, &g).unwrap(),
            d.join("a/x.txt")
        );
        transfer(&d.join("a"), &d.join("b"), true, &g).unwrap();
        assert!(!d.join("a").exists() && d.join("b/a/sub/y").exists());
        assert!(rename(&d.join("b/x.txt"), "x (2).txt").is_err());
        assert!(rename(&d.join("b/x.txt"), "../z").is_err());
        fs::remove_dir_all(&d).unwrap();
    }
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lucarne-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    /// Corbeille d'essai : un dossier à part, pour ne pas toucher à la vraie.
    fn binned(d: &Path) -> impl Fn(&Path) -> Result<(), String> {
        let b = d.join("corbeille");
        fs::create_dir_all(&b).unwrap();
        move |p: &Path| {
            fs::rename(p, free_name(&b, &p.file_name().unwrap().to_string_lossy()))
                .map_err(|e| e.to_string())
        }
    }
    #[test]
    fn noms_deja_pris() {
        let d = dir("pris");
        let bin = binned(&d);
        let g = Prog::default();
        let w = |p: &str, t: &str| {
            fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            fs::write(d.join(p), t).unwrap()
        };
        let r = |p: &str| fs::read_to_string(d.join(p)).unwrap_or_default();
        for mv in [false, true] {
            w("a/x", "neuf");
            w("b/x", "ancien");
            w("a/seul", "1");
            let src = [d.join("a/x"), d.join("a/seul")];
            assert_eq!(clashes(&src, &d.join("b")), [d.join("a/x")]);
            assert!(clashes(&src, &d.join("a")).is_empty());
            // Ignorer : seul ce qui ne gêne pas passe.
            let (_, e) = bring(&src, &d.join("b"), false, Clash::Skip, &bin, &g);
            assert!(e.is_empty() && r("b/x") == "ancien" && r("b/seul") == "1");
            // Remplacer : l'ancien est à la corbeille, pas perdu.
            let (u, e) = bring(&src[..1], &d.join("b"), mv, Clash::Replace, &bin, &g);
            assert!(e.is_empty() && matches!(u, Some(Undo::Many(_))), "{e:?}");
            assert_eq!(
                (r("b/x"), r("corbeille/x"), d.join("a/x").exists()),
                ("neuf".into(), "ancien".into(), !mv)
            );
            assert_eq!(
                fs::read_dir(d.join("b")).unwrap().count(),
                2,
                "aucun nom provisoire oublié"
            );
            for x in ["a", "b"] {
                fs::remove_dir_all(d.join(x)).unwrap()
            }
            fs::remove_file(d.join("corbeille/x")).unwrap();
        }
        // Corbeille en panne : rien ne bouge.
        w("a/x", "neuf");
        w("b/x", "ancien");
        for mv in [false, true] {
            let (u, e) = bring(
                &[d.join("a/x")],
                &d.join("b"),
                mv,
                Clash::Replace,
                &|_| Err("panne".into()),
                &g,
            );
            assert!(
                u.is_none()
                    && e.len() == 1
                    && r("a/x") == "neuf"
                    && r("b/x") == "ancien"
                    && fs::read_dir(d.join("b")).unwrap().count() == 1
            );
        }
        // Remplacer un dossier par ce qu'il contient l'aurait jeté avec.
        w("p/p/f", "précieux");
        for how in [Clash::Replace, Clash::Merge] {
            let (u, e) = bring(&[d.join("p/p")], &d, true, how, &bin, &g);
            assert!(u.is_none() && e.len() == 1 && r("p/p/f") == "précieux")
        }
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn fusion_et_retour() {
        let d = dir("fusion");
        let bin = binned(&d);
        let g = Prog::default();
        let w = |p: &str, t: &str| {
            fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            fs::write(d.join(p), t).unwrap()
        };
        let r = |p: &str| fs::read_to_string(d.join(p)).unwrap_or_default();
        w("a/f/x.txt", "un");
        w("a/f/s/y", "y");
        w("a/f/pareil", "=");
        w("b/f/x.txt", "deux");
        w("b/f/pareil", "=");
        w("b/f/reste", "r");
        let (_, e) = bring(
            &[d.join("a/f")],
            &d.join("b"),
            false,
            Clash::Merge,
            &bin,
            &g,
        );
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(
            (
                r("b/f/x.txt"),
                r("b/f/x (2).txt"),
                r("b/f/s/y"),
                r("b/f/reste")
            ),
            ("deux".into(), "un".into(), "y".into(), "r".into())
        );
        assert!(!d.join("b/f/pareil (2)").exists() && d.join("a/f/pareil").exists());
        for f in ["b/f/x (2).txt", "b/f/s/y"] {
            fs::remove_file(d.join(f)).unwrap()
        }
        fs::remove_dir(d.join("b/f/s")).unwrap();
        // En déplaçant : la source disparaît, et l'annulation la rend.
        let (u, e) = bring(&[d.join("a/f")], &d.join("b"), true, Clash::Merge, &bin, &g);
        assert!(
            e.is_empty() && !d.join("a/f").exists() && r("corbeille/pareil") == "=",
            "{e:?}"
        );
        let Some(Undo::Many(mut u)) = u else { panic!() };
        u.remove(0).run(&g).unwrap();
        assert_eq!(
            (r("a/f/x.txt"), r("a/f/s/y"), r("b/f/x.txt")),
            ("un".into(), "y".into(), "deux".into())
        );
        assert!(!d.join("b/f/x (2).txt").exists());
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn lot_echange_et_annulation() {
        let d = dir("lot");
        for n in ["a", "b", "c"] {
            fs::write(d.join(n), n).unwrap()
        }
        let r = |n: &str| fs::read_to_string(d.join(n)).unwrap();
        let v = [(d.join("a"), "b".to_owned()), (d.join("b"), "a".into())];
        let done = rename_many(&v).unwrap();
        assert_eq!((r("a"), r("b")), ("b".into(), "a".into()));
        Undo::Moved(done).run(&Prog::default()).unwrap();
        assert_eq!(
            (r("a"), r("b"), r("c")),
            ("a".into(), "b".into(), "c".into())
        );
        assert_eq!(
            check(&[(d.join("a"), "c".into())]),
            Some((0, "nom déjà pris"))
        );
        assert_eq!(
            check(&[(d.join("a"), "z".into()), (d.join("b"), "z".into())]),
            Some((1, "nom en double"))
        );
        assert_eq!(
            check(&[(d.join("a"), "../z".into())]),
            Some((0, "nom invalide"))
        );
        assert_eq!(fs::read_dir(&d).unwrap().count(), 3); // aucun nom provisoire oublié
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn modele_de_nom() {
        let p = Path::new("/x/IMG_12.tar.jpg");
        assert_eq!(
            pattern(p, "IMG", "Vacances", "{nom}", 1, 1),
            "Vacances_12.tar.jpg"
        );
        assert_eq!(pattern(p, "", "", "photo {n}", 7, 3), "photo 007.jpg");
        assert_eq!(pattern(p, "", "", "{n}.{ext}", 7, 1), "7.jpg");
        assert_eq!(
            pattern(Path::new("/x/{n}é"), "", "", "{nom}-{x}", 7, 1),
            "{n}é-{x}"
        );
    }
    #[test]
    fn copie_annulee_et_retour() {
        let d = dir("retour");
        fs::create_dir_all(d.join("src/s")).unwrap();
        fs::create_dir(d.join("dst")).unwrap();
        fs::write(d.join("src/s/f"), vec![1u8; 5000]).unwrap();
        assert_eq!(weight(&d.join("src"), &|| false), 5000);
        let g = Prog::default();
        g.cancel.store(true, Relaxed);
        assert!(transfer(&d.join("src"), &d.join("dst"), false, &g).is_err());
        assert_eq!(fs::read_dir(d.join("dst")).unwrap().count(), 0);
        let g = Prog::default();
        transfer(&d.join("src"), &d.join("dst"), false, &g).unwrap();
        assert_eq!(g.done.load(Relaxed), 5000);
        let to = d.join("dst/x");
        fs::rename(d.join("src"), &to).unwrap();
        // la place d'origine a été reprise : on refuse au lieu d'écraser
        fs::write(d.join("src"), "nouveau").unwrap();
        assert!(
            Undo::Moved(vec![(d.join("src"), to.clone())])
                .run(&g)
                .is_err()
        );
        assert_eq!(fs::read_to_string(d.join("src")).unwrap(), "nouveau");
        assert!(to.join("s/f").exists());
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    #[cfg(unix)]
    fn archives() {
        if !std::process::Command::new("bsdtar")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return;
        }
        let d = dir("zip");
        fs::write(d.join("@piège"), "a").unwrap();
        fs::write(d.join("-b"), "b").unwrap();
        let g = Prog::default();
        let z = compress(&[d.join("@piège"), d.join("-b")], &d, &g).unwrap();
        let o = extract(&z, &g).unwrap();
        assert_eq!(
            (
                fs::read_to_string(o.join("@piège")).unwrap(),
                fs::read_to_string(o.join("-b")).unwrap()
            ),
            ("a".into(), "b".into())
        );
        fs::write(d.join("faux.zip"), "rien").unwrap();
        assert!(extract(&d.join("faux.zip"), &g).is_err() && !d.join("faux").exists());
        fs::remove_dir_all(&d).unwrap();
    }
}
