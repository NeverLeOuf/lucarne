//! Index de fichiers en mémoire : parcours parallèle, noms repliés (casse + accents)
//! dans un seul tampon contigu, recherche SIMD (memmem) répartie sur les cœurs.
use rayon::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

const SAME: u32 = u32::MAX;
const DIR: u32 = 1 << 31;

#[derive(Default)]
pub struct Index {
    fold: Vec<u8>, // noms repliés, séparés par \0
    fold_off: Vec<u32>,
    orig: Vec<u8>, // nom d'origine, seulement s'il diffère du nom replié
    orig_off: Vec<u32>,
    parent: Vec<u32>,    // bit de poids fort : dossier
    depth: Vec<u8>,      // nombre de dossiers au-dessus, sous la racine
    roots: Vec<PathBuf>, // les premières entrées sont les racines
    dirs: Vec<Folder>,   // dossiers lus, dans l'ordre de leur numéro
    born: u64,           // dernière lecture complète, en secondes
}

/// Un dossier lu : ses entrées se suivent. `at` est sa date, qui change dès qu'un nom y apparaît ou en part.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Folder {
    id: u32,
    start: u32,
    count: u32,
    at: i64,
}
/// Date d'un dossier ; -1 s'il ne répond pas.
fn stamp(p: &Path) -> i64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(-1, |d| d.as_nanos() as i64)
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
/// Ce que l'index ne suit pas : dossiers cachés et dossiers de machine.
pub fn skipped(name: &str) -> bool {
    name.starts_with('.') || SKIP.contains(&name)
}
/// Ce qu'il y a dans un dossier, et sa date. Modifié à l'instant, il peut l'être encore sans changer de date : 0, à revoir.
fn list(p: &Path) -> (i64, Vec<(String, bool)>) {
    let at = stamp(p);
    let at = if at > 0 && (at / 1_000_000_000) as u64 + 2 >= now() {
        0
    } else {
        at
    };
    let Ok(rd) = std::fs::read_dir(p) else {
        return (at, vec![]);
    };
    (
        at,
        rd.flatten()
            .filter_map(|e| {
                let n = e.file_name().into_string().ok()?;
                let d = e.file_type().ok()?.is_dir();
                (!n.starts_with('.') && !(d && SKIP.contains(&n.as_str()))).then_some((n, d))
            })
            .collect(),
    )
}
/// Sur ses propres threads, peu pressés : une recherche en cours n'attend jamais la lecture d'un dossier.
fn quietly<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    match rayon::ThreadPoolBuilder::new()
        .num_threads(3)
        .thread_name(|_| "index".into())
        .start_handler(|_| crate::sys::calm())
        .build()
    {
        Ok(p) => p.install(f),
        Err(_) => f(),
    }
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub path: PathBuf,
    pub name: String,
    pub dir: bool,
    pub score: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    All,
    Files,
    Dirs,
    Images,
    Docs,
    Media,
}
impl Kind {
    fn exts(self) -> &'static [&'static str] {
        match self {
            Kind::Images => &[
                "png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "avif", "heic", "tiff", "raw",
                "psd",
            ],
            Kind::Docs => &[
                "pdf", "txt", "md", "doc", "docx", "odt", "rtf", "xls", "xlsx", "ods", "csv",
                "ppt", "pptx", "odp", "epub",
            ],
            Kind::Media => &[
                "mp3", "flac", "ogg", "wav", "m4a", "opus", "mp4", "mkv", "webm", "mov", "avi",
            ],
            _ => &[],
        }
    }
}

const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "__pycache__",
    "$RECYCLE.BIN",
    "System Volume Information",
    "AppData",
    "venv",
    "site-packages",
    "lost+found",
];
const MAGIC: &[u8] = b"lucarne index 1";
/// Repère un fichier abîmé ou écrit à moitié.
fn sum(b: &[u8]) -> u64 {
    let (w, r) = b.as_chunks::<8>();
    w.iter()
        .map(|x| u64::from_le_bytes(*x))
        .chain(r.iter().map(|x| *x as u64))
        .fold(b.len() as u64, |h, x| {
            (h.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95)
        })
}

/// Replie un caractère : minuscule et sans accent latin.
fn fold_char(c: char, out: &mut Vec<u8>) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase() as u8);
        return;
    }
    let r = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "a",
        'ç' | 'Ç' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => "i",
        'ñ' | 'Ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => "u",
        'ÿ' | 'ý' | 'Ý' => "y",
        'œ' | 'Œ' => "oe",
        'æ' | 'Æ' => "ae",
        '’' => "'",
        '\u{300}'..='\u{36f}' => "", // accents décomposés (macOS, archives)
        _ => {
            let mut b = [0; 4];
            for l in c.to_lowercase() {
                out.extend_from_slice(l.encode_utf8(&mut b).as_bytes());
            }
            return;
        }
    };
    out.extend_from_slice(r.as_bytes());
}
pub fn fold(s: &str) -> String {
    let mut v = Vec::with_capacity(s.len());
    s.chars().for_each(|c| fold_char(c, &mut v));
    String::from_utf8(v).unwrap_or_default()
}

/// Score d'un nom replié pour un terme replié ; None si absent.
pub fn score(name: &[u8], q: &[u8]) -> Option<i32> {
    Some(score_at(name, q, memchr::memmem::find(name, q)?))
}
/// Le même, quand on sait déjà où le terme apparaît d'abord.
fn score_at(name: &[u8], q: &[u8], at: usize) -> i32 {
    let stem = name
        .iter()
        .rposition(|b| *b == b'.')
        .filter(|p| *p > 0)
        .unwrap_or(name.len());
    let boundary = at == 0 || !name[at - 1].is_ascii_alphanumeric();
    let mut s = 100;
    if at == 0 {
        s += 60
    }
    if boundary {
        s += 40
    }
    if name.len() == q.len() || (at == 0 && stem == q.len()) {
        s += 120
    }
    s - (name.len() as i32 - q.len() as i32).min(60) / 2
}

/// Correspondance souple (sous-séquence) pour les noms courts : applications, fenêtres.
pub fn fuzzy(name: &str, q: &str) -> Option<i32> {
    let (n, q) = (fold(name), fold(q));
    if q.is_empty() {
        return Some(0);
    }
    if let Some(s) = score(n.as_bytes(), q.as_bytes()) {
        return Some(s + 60);
    }
    // Initiales : « vsc » -> « Visual Studio Code »
    let ini: String = n
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .collect();
    if ini.starts_with(&q) {
        return Some(130);
    }
    if q.len() < 3 {
        return None;
    }
    let (mut last, mut gaps, mut it) = (None, 0i32, n.char_indices());
    for c in q.chars() {
        let (i, _) = it.find(|(_, x)| *x == c)?;
        if let Some(l) = last {
            gaps += (i - l) as i32 - 1
        }
        last = Some(i);
    }
    (gaps <= q.len() as i32 / 2 && n.starts_with(q.chars().next()?)).then_some(60 - gaps * 5)
}

impl Index {
    pub fn len(&self) -> usize {
        self.parent.len()
    }

    fn push(&mut self, name: &str, parent: u32, dir: bool, buf: &mut Vec<u8>) -> u32 {
        let id = self.parent.len() as u32;
        buf.clear();
        name.chars().for_each(|c| fold_char(c, buf));
        self.fold_off.push(self.fold.len() as u32);
        self.fold.extend_from_slice(buf);
        self.fold.push(0);
        if buf == name.as_bytes() {
            self.orig_off.push(SAME);
        } else {
            self.orig_off.push(self.orig.len() as u32);
            self.orig.extend_from_slice(name.as_bytes());
            self.orig.push(0);
        }
        self.parent.push(parent | if dir { DIR } else { 0 });
        self.depth.push(
            if (id as usize) < self.roots.len() || (parent as usize) < self.roots.len() {
                0
            } else {
                self.depth[parent as usize].saturating_add(1)
            },
        );
        id
    }

    /// Reprend une entrée d'un autre index, sans la replier de nouveau.
    fn take(&mut self, o: &Index, i: usize, parent: u32) -> u32 {
        let id = self.parent.len() as u32;
        self.fold_off.push(self.fold.len() as u32);
        self.fold.extend_from_slice(o.fold_name(i));
        self.fold.push(0);
        if o.orig_off[i] == SAME {
            self.orig_off.push(SAME)
        } else {
            self.orig_off.push(self.orig.len() as u32);
            self.orig.extend_from_slice(o.name(i).as_bytes());
            self.orig.push(0);
        }
        self.parent.push(parent | o.parent[i] & DIR);
        self.depth.push(o.depth[i]);
        id
    }

    pub fn build(roots: &[PathBuf]) -> Index {
        quietly(|| Index {
            born: now(),
            ..Self::read(roots, &Index::default(), &HashSet::new())
        })
    }
    /// Le même, à jour : seuls les dossiers `dirty` sont relus, et ceux qu'on y découvre.
    pub fn refresh(&self, dirty: &HashSet<u32>) -> Index {
        quietly(|| Index {
            born: self.born,
            ..Self::read(&self.roots, self, dirty)
        })
    }
    /// Les dossiers dont la date a changé : bien plus rapide que de tout relire.
    pub fn stale(&self) -> HashSet<u32> {
        quietly(|| {
            self.dirs
                .par_iter()
                .filter(|d| d.at == 0 || stamp(&self.path(d.id as usize)) != d.at)
                .map(|d| d.id)
                .collect()
        })
    }
    pub fn covers(&self, roots: &[PathBuf]) -> bool {
        !self.parent.is_empty()
            && self.roots == roots
            && now().saturating_sub(self.born) < 3 * 86400
    }
    /// À jour, au plus court : l'index `old`, sinon celui du disque, sinon une lecture complète.
    pub fn fresh(old: Option<&Index>, roots: &[PathBuf]) -> Index {
        let kept = if old.is_some_and(|o| o.covers(roots)) {
            None
        } else {
            Index::load(roots)
        };
        match old.filter(|o| o.covers(roots)).or(kept.as_ref()) {
            Some(o) => o.refresh(&o.stale()),
            None => Index::build(roots),
        }
    }

    /// Parcours en largeur : chaque niveau est lu en parallèle, puis fusionné.
    fn read(roots: &[PathBuf], old: &Index, dirty: &HashSet<u32>) -> Index {
        enum Kids {
            Same(Folder),
            New(i64, Vec<(String, bool)>, Option<Folder>),
        }
        let mut ix = Index {
            roots: roots.to_vec(),
            ..Default::default()
        };
        let mut buf = Vec::new();
        let known = old.roots == roots;
        let mut level: Vec<(u32, PathBuf, Option<u32>)> = roots
            .iter()
            .enumerate()
            .map(|(i, r)| {
                (
                    ix.push(&r.to_string_lossy(), i as u32, true, &mut buf),
                    r.clone(),
                    known.then_some(i as u32),
                )
            })
            .collect();
        while !level.is_empty() {
            let mut next = Vec::new();
            for chunk in level.chunks(4096) {
                let read: Vec<Kids> = chunk
                    .par_iter()
                    .map(|(_, p, was)| {
                        let f = was.and_then(|o| old.folder(o));
                        if let Some(f) = f
                            && !dirty.contains(&f.id)
                        {
                            return Kids::Same(f);
                        }
                        let (at, v) = list(p);
                        Kids::New(at, v, f)
                    })
                    .collect();
                for ((pid, path, _), kids) in chunk.iter().zip(read) {
                    let start = ix.len() as u32;
                    // Garde-fou des décalages 32 bits.
                    let room = |ix: &Index| SAME as usize - ix.fold.len() >= 4096;
                    let at = match kids {
                        Kids::Same(f) => {
                            for i in f.start..f.start + f.count {
                                if !room(&ix) {
                                    return ix;
                                }
                                let id = ix.take(old, i as usize, *pid);
                                if old.parent[i as usize] & DIR != 0 {
                                    next.push((id, path.join(old.name(i as usize)), Some(i)))
                                }
                            }
                            f.at
                        }
                        Kids::New(at, v, f) => {
                            let had: HashMap<&str, u32> = f
                                .iter()
                                .flat_map(|f| f.start..f.start + f.count)
                                .filter(|i| old.parent[*i as usize] & DIR != 0)
                                .map(|i| (old.name(i as usize), i))
                                .collect();
                            for (n, d) in v {
                                if !room(&ix) {
                                    return ix;
                                }
                                let id = ix.push(&n, *pid, d, &mut buf);
                                if d {
                                    next.push((id, path.join(&n), had.get(n.as_str()).copied()))
                                }
                            }
                            at
                        }
                    };
                    ix.dirs.push(Folder {
                        id: *pid,
                        start,
                        count: ix.len() as u32 - start,
                        at,
                    });
                }
            }
            level = next;
        }
        ix.fold.shrink_to_fit();
        ix.orig.shrink_to_fit();
        ix.parent.shrink_to_fit();
        ix.depth.shrink_to_fit();
        ix.fold_off.shrink_to_fit();
        ix.orig_off.shrink_to_fit();
        ix.dirs.shrink_to_fit();
        ix
    }
    fn folder(&self, id: u32) -> Option<Folder> {
        self.dirs
            .binary_search_by_key(&id, |f| f.id)
            .ok()
            .map(|i| self.dirs[i])
    }
    /// Le numéro d'un dossier de l'index, d'après son chemin.
    pub fn locate(&self, d: &Path) -> Option<u32> {
        self.roots
            .iter()
            .enumerate()
            .find_map(|(r, root)| self.down(r as u32, d.strip_prefix(root).ok()?))
    }
    fn down(&self, mut at: u32, rest: &Path) -> Option<u32> {
        for c in rest.components() {
            let (c, f) = (c.as_os_str().to_str()?, self.folder(at)?);
            at = (f.start..f.start + f.count)
                .find(|i| self.parent[*i as usize] & DIR != 0 && self.name(*i as usize) == c)?;
        }
        Some(at)
    }
    /// Chemins des dossiers, des plus hauts aux plus profonds.
    pub fn folders(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.dirs.iter().map(|f| self.path(f.id as usize))
    }

    // ---------- gardé sur disque ----------
    pub fn file() -> PathBuf {
        if cfg!(test) {
            std::env::temp_dir().join(format!("lucarne-index-{}.bin", std::process::id()))
        } else {
            dirs::cache_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("lucarne/index.bin")
        }
    }
    pub fn save(&self) -> bool {
        self.save_to(&Self::file()).is_ok()
    }
    fn save_to(&self, p: &Path) -> std::io::Result<()> {
        let mut b: Vec<u8> = Vec::with_capacity(
            self.fold.len() + self.orig.len() + self.len() * 14 + self.dirs.len() * 20,
        );
        let mut put = |v: &[u8]| {
            b.extend((v.len() as u64).to_le_bytes());
            b.extend_from_slice(v)
        };
        put(MAGIC);
        put(&serde_json::to_vec(&self.roots).unwrap_or_default());
        put(&self.born.to_le_bytes());
        put(&self.fold);
        put(&self.orig);
        put(&self.depth);
        for v in [&self.fold_off, &self.orig_off, &self.parent] {
            put(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>())
        }
        put(&self
            .dirs
            .iter()
            .flat_map(|f| {
                let mut x = [0; 20];
                x[..4].copy_from_slice(&f.id.to_le_bytes());
                x[4..8].copy_from_slice(&f.start.to_le_bytes());
                x[8..12].copy_from_slice(&f.count.to_le_bytes());
                x[12..].copy_from_slice(&f.at.to_le_bytes());
                x
            })
            .collect::<Vec<_>>());
        b.extend(sum(&b).to_le_bytes());
        // Écrit à côté puis mis en place d'un coup : la barre et les Fichiers peuvent le lire à tout moment.
        let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::create_dir_all(p.parent().unwrap_or(p))?;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        o.open(&tmp)
            .and_then(|mut f| std::io::Write::write_all(&mut f, &b))
            .and_then(|_| std::fs::rename(&tmp, p))
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
    }
    /// Celui du disque, s'il est entier et concerne ces racines.
    pub fn load(roots: &[PathBuf]) -> Option<Index> {
        Self::load_from(&Self::file()).filter(|i| i.covers(roots))
    }
    fn load_from(p: &Path) -> Option<Index> {
        let b = std::fs::read(p).ok()?;
        let (body, end) = b.split_last_chunk::<8>()?;
        if sum(body) != u64::from_le_bytes(*end) {
            return None;
        }
        let mut rest = body;
        let mut get = || -> Option<&[u8]> {
            let (n, r) = rest.split_first_chunk::<8>()?;
            let (v, r) = r.split_at_checked(u64::from_le_bytes(*n) as usize)?;
            rest = r;
            Some(v)
        };
        if get()? != MAGIC {
            return None;
        }
        let ints = |v: &[u8]| {
            v.as_chunks::<4>()
                .0
                .iter()
                .map(|x| u32::from_le_bytes(*x))
                .collect::<Vec<_>>()
        };
        let ix = Index {
            roots: serde_json::from_slice(get()?).ok()?,
            born: u64::from_le_bytes(get()?.try_into().ok()?),
            fold: get()?.to_vec(),
            orig: get()?.to_vec(),
            depth: get()?.to_vec(),
            fold_off: ints(get()?),
            orig_off: ints(get()?),
            parent: ints(get()?),
            dirs: get()?
                .as_chunks::<20>()
                .0
                .iter()
                .map(|x| {
                    let n = |i: usize| u32::from_le_bytes([x[i], x[i + 1], x[i + 2], x[i + 3]]);
                    Folder {
                        id: n(0),
                        start: n(4),
                        count: n(8),
                        at: i64::from_le_bytes(x[12..].try_into().unwrap()),
                    }
                })
                .collect(),
        };
        let n = ix.len();
        (n >= ix.roots.len() && [ix.depth.len(), ix.fold_off.len(), ix.orig_off.len()] == [n; 3])
            .then_some(ix)
    }

    fn fold_name(&self, i: usize) -> &[u8] {
        let a = self.fold_off[i] as usize;
        let b = self
            .fold_off
            .get(i + 1)
            .map_or(self.fold.len(), |x| *x as usize);
        &self.fold[a..b - 1]
    }
    pub fn name(&self, i: usize) -> &str {
        let b = match self.orig_off[i] {
            SAME => self.fold_name(i),
            o => {
                let s = &self.orig[o as usize..];
                &s[..memchr::memchr(0, s).unwrap_or(s.len())]
            }
        };
        std::str::from_utf8(b).unwrap_or("")
    }
    pub fn path(&self, mut i: usize) -> PathBuf {
        let mut parts = vec![];
        while i >= self.roots.len() {
            parts.push(self.name(i));
            i = (self.parent[i] & !DIR) as usize;
        }
        let mut p = self.roots[i].clone();
        p.extend(parts.iter().rev());
        p
    }

    /// Où se trouve un dossier : lui-même, ou les racines qu'il contient. Vide s'il n'est pas dans l'index.
    fn place(&self, d: &Path) -> Vec<u32> {
        self.roots
            .iter()
            .enumerate()
            .filter_map(|(r, root)| {
                if root.starts_with(d) {
                    return Some(r as u32);
                }
                self.down(r as u32, d.strip_prefix(root).ok()?)
            })
            .collect()
    }

    /// `under` limite la recherche à un dossier. `boost` favorise des chemins (fichiers récents).
    pub fn search(
        &self,
        query: &str,
        kind: Kind,
        under: Option<&Path>,
        limit: usize,
        boost: &(dyn Fn(&Path) -> i32 + Sync),
    ) -> Vec<Hit> {
        let q = fold(query);
        let mut toks: Vec<&[u8]> = q.split_whitespace().map(str::as_bytes).collect();
        toks.sort_by_key(|t| std::cmp::Reverse(t.len()));
        toks.dedup();
        toks.truncate(32);
        let within = under.map(|u| self.place(u));
        if toks.is_empty()
            || self.fold_off.is_empty()
            || within.as_ref().is_some_and(|w| w.is_empty())
        {
            return vec![];
        }
        let find: Vec<_> = toks
            .iter()
            .map(|t| memchr::memmem::Finder::new(*t))
            .collect();
        let (exts, n, roots) = (kind.exts(), self.len(), self.roots.len());
        let chunk = (n / (rayon::current_num_threads() * 4)).max(8192);
        // Ce que valent les dossiers au-dessus d'une entrée : les termes qu'on y trouve, et s'ils sont sous `under`.
        // Les fichiers d'un même dossier se suivent : on ne remonte qu'une fois pour tous.
        let above = |mut p: usize| -> (u32, bool) {
            let (mut has, mut inside) = (0u32, within.is_none());
            loop {
                inside |= within.as_ref().is_some_and(|w| w.contains(&(p as u32)));
                if p < roots {
                    return (has, inside);
                }
                let name = self.fold_name(p);
                if toks.len() > 1 {
                    for (k, f) in find.iter().enumerate() {
                        if has & (1 << k) == 0 && f.find(name).is_some() {
                            has |= 1 << k
                        }
                    }
                }
                p = (self.parent[p] & !DIR) as usize;
            }
        };
        // Chaque tâche balaye une tranche contiguë, avec chaque terme comme pivot
        // possible : « 2024 facture » trouve facture.pdf rangé dans 2024/.
        let mut found: Vec<(i32, u32)> = (0..n.div_ceil(chunk))
            .into_par_iter()
            .flat_map_iter(|c| {
                let (a, b) = ((c * chunk).max(roots), ((c + 1) * chunk).min(n));
                let mut out: Vec<(i32, u32)> = vec![];
                if a >= b {
                    return out;
                }
                let start = self.fold_off[a] as usize;
                let end = self
                    .fold_off
                    .get(b)
                    .map_or(self.fold.len(), |x| *x as usize);
                let hay = &self.fold[start..end];
                let plain = toks.len() == 1 && within.is_none();
                let mut last = (usize::MAX, (0, true));
                let mut eval = |i: usize, k: usize, at: usize| -> Option<(i32, u32)> {
                    let dir = self.parent[i] & DIR != 0;
                    if (kind == Kind::Files && dir) || (kind == Kind::Dirs && !dir) {
                        return None;
                    }
                    let name = self.fold_name(i);
                    // Un terme d'avant est aussi dans ce nom : l'entrée a déjà été vue.
                    if find[..k].iter().any(|f| f.find(name).is_some()) {
                        return None;
                    }
                    if !exts.is_empty() {
                        let e = name
                            .iter()
                            .rposition(|b| *b == b'.')
                            .map(|p| &name[p + 1..])?;
                        if dir || !exts.iter().any(|x| x.as_bytes() == e) {
                            return None;
                        }
                    }
                    let mut s = score_at(name, toks[k], at);
                    if !plain {
                        let p = (self.parent[i] & !DIR) as usize;
                        if last.0 != p {
                            last = (p, above(p))
                        }
                        let (has, inside) = last.1;
                        if !inside {
                            return None;
                        }
                        for (j, f) in find.iter().enumerate().skip(k + 1) {
                            s += match f.find(name) {
                                Some(at) => score_at(name, toks[j], at),
                                None if has & (1 << j) != 0 => 25,
                                None => return None,
                            };
                        }
                        for j in 0..k {
                            if has & (1 << j) != 0 {
                                s += 25
                            } else {
                                return None;
                            }
                        }
                    }
                    Some((
                        s / toks.len() as i32 - self.depth[i] as i32 * 4 + if dir { 12 } else { 0 },
                        i as u32,
                    ))
                };
                for (k, finder) in find.iter().enumerate() {
                    let (mut pos, mut i) = (0, a);
                    while let Some(m) = finder.find(&hay[pos..]) {
                        let abs = start + pos + m;
                        // Souvent l'entrée d'à côté ; sinon, on la cherche.
                        let next = |i: usize| {
                            self.fold_off
                                .get(i + 1)
                                .map_or(self.fold.len(), |x| *x as usize)
                        };
                        for _ in 0..4 {
                            if next(i) <= abs {
                                i += 1
                            }
                        }
                        if next(i) <= abs {
                            i += self.fold_off[i..b].partition_point(|o| *o as usize <= abs) - 1
                        }
                        out.extend(eval(i, k, abs - self.fold_off[i] as usize));
                        i += 1;
                        if i >= b {
                            break;
                        }
                        pos = self.fold_off[i] as usize - start;
                    }
                }
                let keep = limit.max(64) * 4;
                if out.len() > keep {
                    out.select_nth_unstable_by(keep, |x, y| y.cmp(x));
                    out.truncate(keep);
                }
                out
            })
            .collect();
        if found.len() > limit * 8 {
            found.select_nth_unstable_by(limit * 8, |x, y| y.cmp(x));
            found.truncate(limit * 8);
        }
        let mut hits: Vec<Hit> = found
            .par_iter()
            .map(|(s, i)| {
                let i = *i as usize;
                let path = self.path(i);
                Hit {
                    score: s + boost(&path),
                    name: self.name(i).to_owned(),
                    dir: self.parent[i] & DIR != 0,
                    path,
                }
            })
            .collect();
        hits.par_sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
        hits.truncate(limit);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (PathBuf, Index) {
        let d = std::env::temp_dir().join(format!(
            "lucarne-ix-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        for f in [
            "Impôts/2024/Facture Été.pdf",
            "Impôts/2023/facture.pdf",
            "photos/été.jpg",
            "node_modules/x/facture.js",
            "notes.txt",
        ] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let ix = Index::build(std::slice::from_ref(&d));
        (d, ix)
    }
    #[test]
    fn recherche() {
        let (d, ix) = sample();
        let names = |q: &str, k| {
            ix.search(q, k, None, 10, &|_| 0)
                .into_iter()
                .map(|h| {
                    h.path
                        .strip_prefix(&d)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names("facture", Kind::All),
            ["Impôts/2023/facture.pdf", "Impôts/2024/Facture Été.pdf"]
        );
        // accents ignorés, terme trouvé dans un dossier parent, ordre indifférent
        assert_eq!(
            names("2024 ete", Kind::All),
            ["Impôts/2024/Facture Été.pdf"]
        );
        assert_eq!(names("impots", Kind::Dirs), ["Impôts"]);
        assert_eq!(names("ete", Kind::Images), ["photos/été.jpg"]);
        assert!(names("absent", Kind::All).is_empty());
        assert_eq!(
            ix.search(
                "facture",
                Kind::All,
                Some(&d.join("Impôts/2023")),
                10,
                &|_| 0
            )
            .len(),
            1
        );
    }
    fn all(ix: &Index) -> Vec<PathBuf> {
        let mut v: Vec<_> = (0..ix.len()).map(|i| ix.path(i)).collect();
        v.sort();
        v
    }
    #[test]
    fn mis_a_jour_comme_relu() {
        let (d, ix) = sample();
        assert_eq!(
            ix.locate(&d.join("Impôts/2023"))
                .map(|i| ix.path(i as usize)),
            Some(d.join("Impôts/2023"))
        );
        std::fs::rename(d.join("Impôts/2023"), d.join("photos/Année 2023")).unwrap();
        std::fs::create_dir_all(d.join("neuf/dedans")).unwrap();
        std::fs::write(d.join("neuf/dedans/Été.txt"), "").unwrap();
        std::fs::remove_file(d.join("notes.txt")).unwrap();
        // Seuls les dossiers touchés sont relus ; le résultat est celui d'une lecture complète.
        let dirty: HashSet<u32> = [d.clone(), d.join("Impôts"), d.join("photos")]
            .iter()
            .filter_map(|p| ix.locate(p))
            .collect();
        let (new, full) = (ix.refresh(&dirty), Index::build(std::slice::from_ref(&d)));
        assert_eq!((dirty.len(), all(&new)), (3, all(&full)));
        let find = |ix: &Index, q: &str| {
            ix.search(q, Kind::All, Some(&d), 10, &|_| 0)
                .into_iter()
                .map(|h| (h.path, h.score))
                .collect::<Vec<_>>()
        };
        for q in ["facture", "2023 facture", "ete", "neuf"] {
            assert_eq!(find(&new, q), find(&full, q), "{q}")
        }
        // Par les dates seules, sans qu'on nous dise rien.
        assert_eq!(all(&ix.refresh(&ix.stale())), all(&full));
    }
    #[test]
    fn suit_les_dossiers() {
        let (d, ix) = sample();
        let w = crate::sys::Follow::new().unwrap();
        w.cover(std::slice::from_ref(&d), ix.folders());
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(d.join("photos/.cache"), "").unwrap();
        std::fs::rename(d.join("Impôts/2023"), d.join("photos/2023")).unwrap();
        let v = w.wait().unwrap();
        assert!(
            v.contains(&d.join("Impôts")) && v.contains(&d.join("photos")) && !v.contains(&d),
            "{v:?}"
        );
        // Le dossier déplacé est suivi à sa nouvelle place, et le nouvel index l'y trouve.
        let ix = ix.refresh(&v.iter().filter_map(|p| ix.locate(p)).collect());
        w.cover(std::slice::from_ref(&d), ix.folders());
        std::fs::write(d.join("photos/2023/neuf.txt"), "").unwrap();
        let v = w.wait().unwrap();
        assert!(v.contains(&d.join("photos/2023")), "{v:?}");
        let ix = ix.refresh(&v.iter().filter_map(|p| ix.locate(p)).collect());
        assert_eq!(
            ix.search("neuf", Kind::All, None, 5, &|_| 0)[0].path,
            d.join("photos/2023/neuf.txt")
        );
    }
    #[test]
    fn garde_sur_disque() {
        let (d, ix) = sample();
        let f = d.with_extension("bin");
        ix.save_to(&f).unwrap();
        let back = Index::load_from(&f).unwrap();
        assert_eq!(
            (all(&back), &back.dirs, &back.depth),
            (all(&ix), &ix.dirs, &ix.depth)
        );
        assert!(back.covers(std::slice::from_ref(&d)) && !back.covers(&[d.join("photos")]));
        // Coupé ou abîmé, il est ignoré.
        let mut b = std::fs::read(&f).unwrap();
        let n = b.len();
        b[n / 2] ^= 1;
        std::fs::write(&f, &b).unwrap();
        assert!(Index::load_from(&f).is_none());
        b[n / 2] ^= 1;
        std::fs::write(&f, &b[..n - 9]).unwrap();
        assert!(Index::load_from(&f).is_none());
        std::fs::remove_file(&f).unwrap();
    }
    #[test]
    fn souple() {
        assert!(fuzzy("Visual Studio Code", "vsc").is_some());
        assert!(fuzzy("Firefox", "fire") > fuzzy("Campfire", "fire"));
        assert!(fuzzy("Spotify", "sptfy").is_some());
        assert!(fuzzy("Firefox", "zebra").is_none());
    }
}
