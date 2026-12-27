//! Index de fichiers en mémoire : parcours parallèle, noms repliés (casse + accents)
//! dans un seul tampon contigu, recherche SIMD (memmem) répartie sur les cœurs.
use rayon::prelude::*;
use std::path::{Path, PathBuf};

const SAME: u32 = u32::MAX;
const DIR: u32 = 1 << 31;

#[derive(Default)]
pub struct Index {
    fold: Vec<u8>,     // noms repliés, séparés par \0
    fold_off: Vec<u32>,
    orig: Vec<u8>,     // nom d'origine, seulement s'il diffère du nom replié
    orig_off: Vec<u32>,
    parent: Vec<u32>,  // bit de poids fort : dossier
    depth: Vec<u8>,    // nombre de dossiers au-dessus, sous la racine
    roots: Vec<PathBuf>, // les premières entrées sont les racines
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
            Kind::Images => &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "avif", "heic", "tiff", "raw", "psd"],
            Kind::Docs => &["pdf", "txt", "md", "doc", "docx", "odt", "rtf", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp", "epub"],
            Kind::Media => &["mp3", "flac", "ogg", "wav", "m4a", "opus", "mp4", "mkv", "webm", "mov", "avi"],
            _ => &[],
        }
    }
}

const SKIP: &[&str] = &["node_modules", "target", "__pycache__", "$RECYCLE.BIN", "System Volume Information", "AppData", "venv", "site-packages", "lost+found"];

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
pub fn score(name: &[u8], q: &[u8]) -> Option<i32> { Some(score_at(name, q, memchr::memmem::find(name, q)?)) }
/// Le même, quand on sait déjà où le terme apparaît d'abord.
fn score_at(name: &[u8], q: &[u8], at: usize) -> i32 {
    let stem = name.iter().rposition(|b| *b == b'.').filter(|p| *p > 0).unwrap_or(name.len());
    let boundary = at == 0 || !name[at - 1].is_ascii_alphanumeric();
    let mut s = 100;
    if at == 0 { s += 60 }
    if boundary { s += 40 }
    if name.len() == q.len() || (at == 0 && stem == q.len()) { s += 120 }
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
    let ini: String = n.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
    if ini.starts_with(&q) {
        return Some(130);
    }
    if q.len() < 3 {
        return None;
    }
    let (mut last, mut gaps, mut it) = (None, 0i32, n.char_indices());
    for c in q.chars() {
        let (i, _) = it.find(|(_, x)| *x == c)?;
        if let Some(l) = last { gaps += (i - l) as i32 - 1 }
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
        self.depth.push(if (id as usize) < self.roots.len() || (parent as usize) < self.roots.len() { 0 } else { self.depth[parent as usize].saturating_add(1) });
        id
    }

    /// Parcours en largeur : chaque niveau est lu en parallèle, puis fusionné.
    /// Sur ses propres threads, peu pressés : une recherche en cours n'attend jamais la lecture d'un dossier.
    pub fn build(roots: &[PathBuf]) -> Index {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(3).thread_name(|_| "index".into()).start_handler(|_| crate::sys::calm()).build();
        match pool { Ok(p) => p.install(|| Self::read(roots)), Err(_) => Self::read(roots) }
    }
    fn read(roots: &[PathBuf]) -> Index {
        let mut ix = Index { roots: roots.to_vec(), ..Default::default() };
        let mut buf = Vec::new();
        let mut level: Vec<(u32, PathBuf)> = roots
            .iter()
            .enumerate()
            .map(|(i, r)| (ix.push(&r.to_string_lossy(), i as u32, true, &mut buf), r.clone()))
            .collect();
        while !level.is_empty() {
            let mut next = Vec::new();
            for chunk in level.chunks(4096) {
                let read: Vec<Vec<(String, bool)>> = chunk
                    .par_iter()
                    .map(|(_, p)| {
                        let Ok(rd) = std::fs::read_dir(p) else { return vec![] };
                        rd.flatten()
                            .filter_map(|e| {
                                let n = e.file_name().into_string().ok()?;
                                let d = e.file_type().ok()?.is_dir();
                                (!n.starts_with('.') && !(d && SKIP.contains(&n.as_str()))).then_some((n, d))
                            })
                            .collect()
                    })
                    .collect();
                for ((pid, path), entries) in chunk.iter().zip(read) {
                    for (n, d) in entries {
                        // Garde-fou des décalages 32 bits.
                        if self::SAME as usize - ix.fold.len() < 4096 {
                            return ix;
                        }
                        let id = ix.push(&n, *pid, d, &mut buf);
                        if d {
                            next.push((id, path.join(&n)));
                        }
                    }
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
        ix
    }

    fn fold_name(&self, i: usize) -> &[u8] {
        let a = self.fold_off[i] as usize;
        let b = self.fold_off.get(i + 1).map_or(self.fold.len(), |x| *x as usize);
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
        self.roots.iter().enumerate().filter_map(|(r, root)| {
            if root.starts_with(d) { return Some(r as u32) }
            let mut at = r as u32;
            for c in d.strip_prefix(root).ok()?.components() {
                let c = c.as_os_str().to_str()?;
                at = (self.roots.len()..self.len()).find(|i| self.parent[*i] == at | DIR && self.name(*i) == c)? as u32;
            }
            Some(at)
        }).collect()
    }

    /// `under` limite la recherche à un dossier. `boost` favorise des chemins (fichiers récents).
    pub fn search(&self, query: &str, kind: Kind, under: Option<&Path>, limit: usize, boost: &(dyn Fn(&Path) -> i32 + Sync)) -> Vec<Hit> {
        let q = fold(query);
        let mut toks: Vec<&[u8]> = q.split_whitespace().map(str::as_bytes).collect();
        toks.sort_by_key(|t| std::cmp::Reverse(t.len()));
        toks.dedup();
        toks.truncate(32);
        let within = under.map(|u| self.place(u));
        if toks.is_empty() || self.fold_off.is_empty() || within.as_ref().is_some_and(|w| w.is_empty()) {
            return vec![];
        }
        let find: Vec<_> = toks.iter().map(|t| memchr::memmem::Finder::new(*t)).collect();
        let (exts, n, roots) = (kind.exts(), self.len(), self.roots.len());
        let chunk = (n / (rayon::current_num_threads() * 4)).max(8192);
        // Ce que valent les dossiers au-dessus d'une entrée : les termes qu'on y trouve, et s'ils sont sous `under`.
        // Les fichiers d'un même dossier se suivent : on ne remonte qu'une fois pour tous.
        let above = |mut p: usize| -> (u32, bool) {
            let (mut has, mut inside) = (0u32, within.is_none());
            loop {
                inside |= within.as_ref().is_some_and(|w| w.contains(&(p as u32)));
                if p < roots { return (has, inside) }
                let name = self.fold_name(p);
                if toks.len() > 1 { for (k, f) in find.iter().enumerate() { if has & (1 << k) == 0 && f.find(name).is_some() { has |= 1 << k } } }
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
                if a >= b { return out }
                let start = self.fold_off[a] as usize;
                let end = self.fold_off.get(b).map_or(self.fold.len(), |x| *x as usize);
                let hay = &self.fold[start..end];
                let plain = toks.len() == 1 && within.is_none();
                let mut last = (usize::MAX, (0, true));
                let mut eval = |i: usize, k: usize, at: usize| -> Option<(i32, u32)> {
                    let dir = self.parent[i] & DIR != 0;
                    if (kind == Kind::Files && dir) || (kind == Kind::Dirs && !dir) { return None }
                    let name = self.fold_name(i);
                    // Un terme d'avant est aussi dans ce nom : l'entrée a déjà été vue.
                    if find[..k].iter().any(|f| f.find(name).is_some()) { return None }
                    if !exts.is_empty() {
                        let e = name.iter().rposition(|b| *b == b'.').map(|p| &name[p + 1..])?;
                        if dir || !exts.iter().any(|x| x.as_bytes() == e) { return None }
                    }
                    let mut s = score_at(name, toks[k], at);
                    if !plain {
                        let p = (self.parent[i] & !DIR) as usize;
                        if last.0 != p { last = (p, above(p)) }
                        let (has, inside) = last.1;
                        if !inside { return None }
                        for (j, f) in find.iter().enumerate().skip(k + 1) {
                            s += match f.find(name) { Some(at) => score_at(name, toks[j], at), None if has & (1 << j) != 0 => 25, None => return None };
                        }
                        for j in 0..k { if has & (1 << j) != 0 { s += 25 } else { return None } }
                    }
                    Some((s / toks.len() as i32 - self.depth[i] as i32 * 4 + if dir { 12 } else { 0 }, i as u32))
                };
                for (k, finder) in find.iter().enumerate() {
                    let (mut pos, mut i) = (0, a);
                    while let Some(m) = finder.find(&hay[pos..]) {
                        let abs = start + pos + m;
                        // Souvent l'entrée d'à côté ; sinon, on la cherche.
                        let next = |i: usize| self.fold_off.get(i + 1).map_or(self.fold.len(), |x| *x as usize);
                        for _ in 0..4 { if next(i) <= abs { i += 1 } }
                        if next(i) <= abs { i += self.fold_off[i..b].partition_point(|o| *o as usize <= abs) - 1 }
                        out.extend(eval(i, k, abs - self.fold_off[i] as usize));
                        i += 1;
                        if i >= b { break }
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
                Hit { score: s + boost(&path), name: self.name(i).to_owned(), dir: self.parent[i] & DIR != 0, path }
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
        let d = std::env::temp_dir().join(format!("lucarne-ix-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        for f in ["Impôts/2024/Facture Été.pdf", "Impôts/2023/facture.pdf", "photos/été.jpg", "node_modules/x/facture.js", "notes.txt"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let ix = Index::build(&[d.clone()]);
        (d, ix)
    }
    #[test]
    fn recherche() {
        let (d, ix) = sample();
        let names = |q: &str, k| ix.search(q, k, None, 10, &|_| 0).into_iter().map(|h| h.path.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/")).collect::<Vec<_>>();
        assert_eq!(names("facture", Kind::All), ["Impôts/2023/facture.pdf", "Impôts/2024/Facture Été.pdf"]);
        // accents ignorés, terme trouvé dans un dossier parent, ordre indifférent
        assert_eq!(names("2024 ete", Kind::All), ["Impôts/2024/Facture Été.pdf"]);
        assert_eq!(names("impots", Kind::Dirs), ["Impôts"]);
        assert_eq!(names("ete", Kind::Images), ["photos/été.jpg"]);
        assert!(names("absent", Kind::All).is_empty());
        assert_eq!(ix.search("facture", Kind::All, Some(&d.join("Impôts/2023")), 10, &|_| 0).len(), 1);
    }
    #[test]
    fn souple() {
        assert!(fuzzy("Visual Studio Code", "vsc").is_some());
        assert!(fuzzy("Firefox", "fire") > fuzzy("Campfire", "fire"));
        assert!(fuzzy("Spotify", "sptfy").is_some());
        assert!(fuzzy("Firefox", "zebra").is_none());
    }
}
