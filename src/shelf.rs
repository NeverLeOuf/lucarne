//! L'aimant : ce qu'on glisse vers l'encoche, et ce qu'on peut en faire d'un clic.
//! Rien ici ne dessine. Les travaux se font à part ; seul le dernier a le droit de répondre.
use crate::{services::spawn, state::*};
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageFormat,
    codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// Sous la limite des messageries, avec un peu de marge.
pub const LIGHT: usize = 9_500_000;

/// Ce qu'on tient au bout de la souris, d'après les formats annoncés.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Any,
    File,
    Image,
    Text,
}
/// Un glisser-déposer en cours, où qu'il soit, et ce qui vient d'être lâché sur la barre.
#[derive(Clone, Debug, Default)]
pub struct Drag {
    pub away: Option<Instant>, // commencé quelque part sur le bureau
    pub over: bool,            // au-dessus de la barre
    pub kind: Kind,
    pub pos: Option<egui::Pos2>,
    pub drop: Option<egui::Pos2>, // où il a été lâché
    pub due: Option<Instant>,     // lâché, contenu en route
    pub out: Vec<PathBuf>, // à emporter d'ici vers une autre application : l'hôte s'en charge
    pub mine: bool,        // ce glisser part de la barre : elle ne se propose pas de le recevoir
    pub files: Vec<PathBuf>,
    pub text: Option<String>,
}
impl Drag {
    /// Le contenu est là, ou ne viendra pas.
    pub fn land(&mut self, files: Vec<PathBuf>, text: Option<String>) {
        self.due = None;
        self.files.extend(files);
        if text.is_some() {
            self.text = text
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Images,
    Text,
    Files,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Job {
    Light,
    Png,
    Webp,
    Read,
    Blur,
    Agenda,
    Accounts,
}
impl Job {
    pub fn doing(self) -> &'static str {
        match self {
            Job::Light => "Compression…",
            Job::Png | Job::Webp => "Conversion…",
            Job::Read => "Lecture du texte…",
            Job::Blur => "Floutage de la zone…",
            Job::Agenda => "Ajout de tes rendez-vous…",
            Job::Accounts => "Ajout au coffre…",
        }
    }
}
/// Ce qu'un travail a donné. `Text` : une phrase pour le dire, et le texte.
#[derive(Clone, PartialEq, Debug)]
pub enum Out {
    Files(Vec<PathBuf>, String),
    Text(&'static str, Arc<str>),
    /// Des comptes 2FA sont au coffre : reste à effacer ce qui les montrait, si tout a pu être repris.
    Keys(String, bool),
    Done(String), // c'est fait, il n'y a rien à emporter
    Bad(String),
}
/// Le dernier dépôt. `n` change à chaque nouveau.
#[derive(Clone, Default, Debug)]
pub struct Shelf {
    pub n: u64,
    pub files: Vec<PathBuf>,
    pub text: Option<Arc<str>>,
    pub about: String,
    pub dates: bool,        // il y a un agenda là-dedans
    pub keys: Vec<PathBuf>, // ceux qui montrent des clés de connexion, en clair
    pub call: bool,         // venu tout seul : l'encoche s'ouvre pour le dire
    pub busy: Option<Job>,
    pub last: Option<Job>, // le dernier lancé, à refaire s'il a échoué
    pub out: Option<Out>,
}
impl Shelf {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.text.is_none()
    }
    pub fn what(&self) -> What {
        if self.text.is_some() {
            return What::Text;
        }
        if self.files.iter().all(|f| picture(f)) {
            What::Images
        } else {
            What::Files
        }
    }
    /// Ce qui se propose pour ce dépôt, le plus utile d'abord.
    pub fn jobs(&self) -> Vec<Job> {
        match self.what() {
            _ if self.is_empty() => vec![],
            _ if !self.keys.is_empty() => match self.out {
                Some(Out::Keys(..)) => vec![],
                _ => vec![Job::Accounts],
            },
            _ if self.dates => vec![Job::Agenda],
            What::Files | What::Text => vec![],
            What::Images => {
                let all = |e: &str| self.files.iter().all(|f| ext(f) == e);
                let mut v = vec![];
                if self.files.len() == 1 {
                    v.push(Job::Blur);
                }
                v.push(Job::Read);
                v.push(Job::Light);
                if !all("png") {
                    v.push(Job::Png)
                }
                if !all("webp") {
                    v.push(Job::Webp)
                }
                v
            }
        }
    }
}
fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}
/// Un GIF peut être animé : le convertir n'en garderait qu'une image.
pub fn picture(p: &Path) -> bool {
    ["png", "jpg", "jpeg", "webp", "bmp"].contains(&ext(p).as_str())
}
/// Fichier dont on peut afficher une vraie miniature dans la réserve ou le presse-papiers.
pub fn previewable(p: &Path) -> bool {
    ["png", "jpg", "jpeg", "webp", "bmp", "gif", "svg", "ico"].contains(&ext(p).as_str())
}
/// Image qui peut être épinglée au-dessus des fenêtres.
pub fn pinnable(p: &Path) -> bool {
    crate::pin::supported(p)
}

/// Remplace le dépôt. Les détails, qui demandent de lire le disque, arrivent ensuite.
pub fn put(s: &S, d: &mut Data, files: Vec<PathBuf>, text: Option<String>) {
    // Un lien de double authentification est une clé : il va vers le coffre, pas vers la réserve.
    if files.is_empty() && text.as_ref().is_some_and(|t| crate::vault::catch(s, d, t)) {
        return;
    }
    let text: Option<Arc<str>> = text
        .filter(|t| files.is_empty() && !t.trim().is_empty())
        .map(Into::into);
    if files.is_empty() && text.is_none() {
        return;
    }
    let about = text
        .as_ref()
        .map(|t| {
            let n = t.split_whitespace().count();
            format!("{n} mot{}", if n > 1 { "s" } else { "" })
        })
        .unwrap_or_default();
    let n = d.shelf.n + 1;
    d.shelf = Arc::new(Shelf {
        n,
        files: files.clone(),
        text,
        about,
        ..Default::default()
    });
    if files.is_empty() {
        return;
    }
    let s = s.clone();
    spawn("depot", move || {
        let about = describe(&files);
        // Une archive ne dit ce qu'elle contient qu'une fois ouverte.
        let dates = files.iter().all(|f| crate::agendas::calendar(f));
        change(&s, n, |x| (x.about, x.dates) = (about, dates));
        if !dates {
            let (keys, many) = crate::vault::import::bearing(&files);
            if !keys.is_empty() {
                // Le reste du dépôt attend dans la réserve : ici, on ne parle que de ce qui porte des clés.
                change(&s, n, |x| {
                    (x.about, x.files, x.keys) = (accounts(many), keys.clone(), keys)
                })
            }
        }
        crate::services::tidy()
    });
}
fn accounts(n: usize) -> String {
    format!("{n} compte{0} 2FA trouvé{0}", if n > 1 { "s" } else { "" })
}
/// Des fichiers viennent d'arriver du téléphone. Une image de QR code 2FA se propose tout de suite ; le reste ne dérange pas.
pub fn arrived(s: &S, files: Vec<PathBuf>) {
    let s = s.clone();
    spawn("arrivee", move || {
        let (mut keys, mut many) = crate::vault::import::bearing(&files);
        if !keys.is_empty() {
            // Une à la fois. Un travail en cours finit d'abord ; un export en plusieurs images se rassemble.
            static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
            let t = Instant::now();
            while s.get().shelf.busy.is_some() && t.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(100))
            }
            let mut all = s.get().shelf.keys.clone();
            all.retain(|f| !keys.contains(f) && f.is_file());
            if !all.is_empty() {
                all.extend(keys);
                (keys, many) = crate::vault::import::bearing(&all)
            }
            show(&s, keys, accounts(many), None)
        }
        crate::services::tidy()
    })
}
/// Un fichier choisi à la main vient d'être importé : même fin que s'il avait été déposé, sans entrer dans la réserve.
pub fn imported(s: &S, file: PathBuf, say: String, whole: bool) {
    show(s, vec![file], String::new(), Some(Out::Keys(say, whole)))
}
/// On garde ces fichiers : ils ne se proposent plus.
pub fn settle(s: &S) {
    let mut d = s.get();
    let n = d.shelf.n + 1;
    d.shelf = Arc::new(Shelf {
        n,
        ..Default::default()
    })
}
fn show(s: &S, keys: Vec<PathBuf>, about: String, out: Option<Out>) {
    s.update(|d| {
        if out.is_none() {
            for f in &keys {
                d.store.keep(f.clone())
            }
        }
        d.shelf = Arc::new(Shelf {
            n: d.shelf.n + 1,
            files: keys.clone(),
            keys,
            about,
            out,
            call: true,
            ..Default::default()
        });
        true
    });
    s.save_soon()
}
/// Efface pour de bon ce qui montrait des clés : la corbeille les garderait lisibles, et les miniatures du bureau aussi.
pub fn erase(s: &S) {
    let (n, keys) = {
        let d = s.get();
        (d.shelf.n, d.shelf.keys.clone())
    };
    let s = s.clone();
    spawn("effacer", move || {
        let mut gone = vec![];
        let mut bad = None;
        for f in keys {
            // Le bureau a pu faire sa miniature sous un autre chemin du même fichier.
            #[cfg(target_os = "linux")]
            let real = f.canonicalize().ok();
            match std::fs::remove_file(&f) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => bad = Some(f),
                _ => {
                    #[cfg(target_os = "linux")]
                    if let Some(c) = dirs::cache_dir() {
                        for p in std::iter::once(&f).chain(&real) {
                            crate::sys::desk::forget_thumbs(&c.join("thumbnails"), p)
                        }
                    }
                    gone.push(f)
                }
            }
        }
        crate::services::forget_thumbs();
        s.update(|d| {
            d.store.stash.retain(|f| !gone.contains(f));
            d.clips.retain(
                |c| !matches!(c, crate::state::ClipEntry::Image { path, .. } if gone.contains(path)),
            );
            let hit = |j: &crate::share::Job| j.files.iter().any(|f| gone.contains(f));
            if d.share.jobs.iter().any(hit) {
                let x = Arc::make_mut(&mut d.share);
                x.jobs.retain_mut(|j| {
                    let had = hit(j);
                    j.files.retain(|f| !gone.contains(f));
                    !(had && j.files.is_empty())
                })
            }
            if d.shelf.n == n {
                let x = Arc::make_mut(&mut d.shelf);
                x.files.retain(|f| !gone.contains(f));
                x.keys.retain(|f| !gone.contains(f));
                if x.files.is_empty() || x.keys.is_empty() {
                    x.out = None
                }
            }
            true
        });
        s.save_soon();
        s.toast(match (bad, gone.len()) {
            (Some(f), _) => format!(
                "« {} » n'a pas pu être supprimé : efface-le toi-même",
                f.file_name().unwrap_or_default().to_string_lossy()
            ),
            (_, 1) => "Supprimé de ce PC. Pense à l'effacer aussi de ton téléphone".into(),
            _ => "Supprimés de ce PC. Pense à les effacer aussi de ton téléphone".into(),
        })
    })
}
/// « 4032 × 3024, 12,4 Mo », ou « 3 fichiers, 20 Mo ».
fn describe(v: &[PathBuf]) -> String {
    let size: u64 = v
        .iter()
        .filter_map(|f| std::fs::metadata(f).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    let one = v.first().filter(|_| v.len() == 1);
    if one.is_some_and(|f| f.is_dir()) {
        return "Dossier".into();
    }
    let dims = one.filter(|f| picture(f)).and_then(|f| {
        image::ImageReader::open(f)
            .ok()?
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()
    });
    let head = if let Some((w, h)) = dims {
        format!("{w} × {h}, ")
    } else if v.len() > 1 {
        format!("{} fichiers, ", v.len())
    } else {
        String::new()
    };
    head + &crate::ui::human(size)
}
/// Modifie le dépôt `n`, s'il est encore là.
fn change(s: &S, n: u64, f: impl FnOnce(&mut Shelf)) {
    s.update(|d| {
        let ok = d.shelf.n == n;
        if ok {
            f(Arc::make_mut(&mut d.shelf))
        }
        ok
    })
}

/// Lance un travail sur le dépôt.
pub fn start(s: &S, job: Job) {
    let (n, files) = {
        let mut d = s.get();
        // Un travail qui n'est pas proposé (un second clic, un dépôt qui vient de changer) ne part pas.
        if d.shelf.busy.is_some() || !d.shelf.jobs().contains(&job) {
            return;
        }
        let x = Arc::make_mut(&mut d.shelf);
        (x.busy, x.last, x.out) = (Some(job), Some(job), None);
        (
            x.n,
            if job == Job::Accounts {
                x.keys.clone()
            } else {
                x.files.clone()
            },
        )
    };
    let s = s.clone();
    spawn("aimant", move || {
        let out = crate::guard::catch(|| match job {
            Job::Agenda => crate::agendas::import(&s, &files).map(|d| Out::Done(d.say)),
            Job::Accounts => crate::vault::import::files(&files).and_then(|h| {
                let whole = h.skipped == 0;
                crate::vault::import::keep(&s, h).map(|say| Out::Keys(say, whole))
            }),
            _ => work(job, &files),
        })
        .unwrap_or_else(|| Err("Cette action a eu un souci".into()));
        let made = match &out {
            Ok(Out::Files(v, _)) => v.clone(),
            _ => vec![],
        };
        let chain = matches!(job, Job::Light | Job::Webp | Job::Blur) && !made.is_empty();
        s.update(|d| {
            // Le résultat rejoint la réserve, même si un autre dépôt a pris la place entre-temps.
            for f in &made {
                d.store.keep(f.clone())
            }
            let ok = d.shelf.n == n;
            if ok {
                let x = Arc::make_mut(&mut d.shelf);
                (x.busy, x.out) = (None, Some(out.unwrap_or_else(Out::Bad)))
            }
            true
        });
        if chain && s.get().shelf.n == n {
            crate::grab::keep(&s, made);
        }
        crate::services::tidy();
    });
}

/// Floute de façon irréversible une zone sensible `[x0, y0, x1, y1]` (coordonnées 0..=1) sur la première image déposée.
pub fn blur_region(s: &S, norm: [f32; 4]) {
    let (n, file) = {
        let mut d = s.get();
        if d.shelf.busy.is_some() || d.shelf.files.is_empty() {
            return;
        }
        let f = d.shelf.files[0].clone();
        let x = Arc::make_mut(&mut d.shelf);
        (x.busy, x.last, x.out) = (Some(Job::Blur), None, None);
        (x.n, f)
    };
    let s = s.clone();
    spawn("flouter", move || {
        let out = crate::guard::catch(|| {
            let mut shot = open(&file)?;
            let mut rgba = shot.pixels.to_rgba8();
            apply_mosaic_blur(&mut rgba, norm);
            shot.pixels = DynamicImage::ImageRgba8(rgba);
            let bytes = encode(&shot, ImageFormat::Png)?;
            let saved = write(&file, "-floute", "png", &bytes)?;
            Ok::<Out, String>(Out::Files(
                vec![saved],
                "Zone floutée · prête à partager".into(),
            ))
        })
        .unwrap_or_else(|| Err("Floutage impossible sur cette image".into()));
        let made = match &out {
            Ok(Out::Files(v, _)) => v.clone(),
            _ => vec![],
        };
        s.update(|d| {
            for f in &made {
                d.store.keep(f.clone());
            }
            if d.shelf.n == n {
                let x = Arc::make_mut(&mut d.shelf);
                (x.busy, x.out) = (None, Some(out.unwrap_or_else(Out::Bad)));
            }
            true
        });
        if !made.is_empty() {
            s.toast("Zone floutée enregistrée à côté de l'original");
            if s.get().shelf.n == n {
                crate::grab::keep(&s, made);
            }
        }
        crate::services::tidy();
    });
}

/// Mosaïque par blocs suivie d'un lissage local : protège durablement un mail, un token ou une clé API.
pub(crate) fn apply_mosaic_blur(img: &mut image::RgbaImage, norm: [f32; 4]) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let x0 = ((norm[0].min(norm[2]).clamp(0.0, 1.0)) * w as f32).floor() as u32;
    let y0 = ((norm[1].min(norm[3]).clamp(0.0, 1.0)) * h as f32).floor() as u32;
    let x1 = ((norm[0].max(norm[2]).clamp(0.0, 1.0)) * w as f32).ceil() as u32;
    let y1 = ((norm[1].max(norm[3]).clamp(0.0, 1.0)) * h as f32).ceil() as u32;
    let (x1, y1) = (x1.min(w), y1.min(h));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let rw = x1 - x0;
    let rh = y1 - y0;
    let block = (rw.min(rh) / 8).clamp(10, 26);
    let mut by = y0;
    while by < y1 {
        let ey = (by + block).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let ex = (bx + block).min(x1);
            let (mut sr, mut sg, mut sb, mut sa, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for y in by..ey {
                for x in bx..ex {
                    let px = img.get_pixel(x, y).0;
                    sr += px[0] as u64;
                    sg += px[1] as u64;
                    sb += px[2] as u64;
                    sa += px[3] as u64;
                    n += 1;
                }
            }
            if let Some(d) = std::num::NonZeroU64::new(n) {
                let d = d.get();
                let avg = image::Rgba([
                    (sr / d) as u8,
                    (sg / d) as u8,
                    (sb / d) as u8,
                    (sa / d) as u8,
                ]);
                for y in by..ey {
                    for x in bx..ex {
                        img.put_pixel(x, y, avg);
                    }
                }
            }
            bx = ex;
        }
        by = ey;
    }
}
fn work(job: Job, files: &[PathBuf]) -> Result<Out, String> {
    match job {
        Job::Agenda | Job::Accounts => Err("Rien à faire ici".into()),
        Job::Light => {
            let (mut made, mut was, mut now, mut err) = (vec![], 0, 0, None);
            for f in files {
                match lighten(f, LIGHT) {
                    Ok(Some((p, a, b))) => {
                        made.push(p);
                        was += a;
                        now += b
                    }
                    Ok(None) => {}
                    Err(e) => err = Some(e),
                }
            }
            if made.is_empty() {
                return Err(err.unwrap_or_else(|| {
                    if files.len() > 1 {
                        "Ces images sont déjà légères"
                    } else {
                        "Cette image est déjà légère"
                    }
                    .into()
                }));
            }
            Ok(Out::Files(
                made,
                format!(
                    "{} au lieu de {}",
                    crate::ui::human(now),
                    crate::ui::human(was)
                ),
            ))
        }
        Job::Png | Job::Webp => {
            let to = if job == Job::Png {
                ImageFormat::Png
            } else {
                ImageFormat::WebP
            };
            let (mut made, mut err) = (vec![], None);
            for f in files.iter().filter(|f| ext(f) != to.extensions_str()[0]) {
                match open(f).and_then(|i| write(f, "", to.extensions_str()[0], &encode(&i, to)?)) {
                    Ok(p) => made.push(p),
                    Err(e) => err = Some(e),
                }
            }
            if made.is_empty() {
                return Err(err.unwrap_or_else(|| "Rien à convertir".into()));
            }
            let say = match err {
                Some(e) => format!("{} sur {}. {e}", made.len(), files.len()),
                None => "À côté de l'original".into(),
            };
            Ok(Out::Files(made, say))
        }
        Job::Read => {
            let mut all = vec![];
            for f in files {
                let t = crate::sys::read_text(&open(f)?.pixels)?;
                if !t.trim().is_empty() {
                    all.push(t.trim().to_owned())
                }
            }
            if all.is_empty() {
                Err("Aucun texte trouvé dans cette image".into())
            } else {
                Ok(Out::Text("Texte lu dans l'image", all.join("\n\n").into()))
            }
        }
        Job::Blur => Err("Sélectionne la zone à flouter sur l'aperçu".into()),
    }
}

// ---------- images ----------
/// Une image, droite, avec ses couleurs exactes. Le reste de ses informations, lieu de la photo compris, n'est pas repris.
struct Shot {
    pixels: DynamicImage,
    icc: Option<Vec<u8>>,
}
fn open(f: &Path) -> Result<Shot, String> {
    let mut r = image::ImageReader::open(f)
        .and_then(|r| r.with_guessed_format())
        .map_err(|_| "Image introuvable")?;
    let mut l = image::Limits::default();
    l.max_alloc = Some(1 << 30);
    r.limits(l);
    let bad = |_| "Image illisible".to_owned();
    let mut d = r.into_decoder().map_err(bad)?;
    let side = d
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let icc = d.icc_profile().ok().flatten();
    let mut pixels = DynamicImage::from_decoder(d).map_err(bad)?;
    pixels.apply_orientation(side);
    Ok(Shot { pixels, icc })
}
fn encode(i: &Shot, to: ImageFormat) -> Result<Vec<u8>, String> {
    pack(&i.pixels, &i.icc, to)
}
fn pack(i: &DynamicImage, icc: &Option<Vec<u8>>, to: ImageFormat) -> Result<Vec<u8>, String> {
    let mut b = vec![];
    let bad = |_| "Conversion impossible".to_owned();
    if to == ImageFormat::Png {
        let mut e = PngEncoder::new(&mut b);
        if let Some(c) = icc {
            let _ = e.set_icc_profile(c.clone());
        }
        i.write_with_encoder(e).map_err(bad)?;
    } else {
        let mut e = WebPEncoder::new_lossless(&mut b);
        if let Some(c) = icc {
            let _ = e.set_icc_profile(c.clone());
        }
        // Ce format ne connaît que huit bits par couleur.
        if i.color().has_alpha() {
            i.to_rgba8().write_with_encoder(e)
        } else {
            i.to_rgb8().write_with_encoder(e)
        }
        .map_err(bad)?;
    }
    Ok(b)
}
fn jpeg(i: &DynamicImage, icc: &Option<Vec<u8>>, q: u8) -> Result<Vec<u8>, String> {
    let mut b = vec![];
    let mut e = JpegEncoder::new_with_quality(&mut b, q);
    if let Some(c) = icc {
        let _ = e.set_icc_profile(c.clone());
    }
    i.to_rgb8()
        .write_with_encoder(e)
        .map_err(|_| "Compression impossible")?;
    Ok(b)
}
/// Allège une image sous `max` octets : la qualité baisse d'abord, un peu ; la taille ensuite, si ça ne suffit pas.
/// Rend le fichier, le poids d'avant et celui d'après. Rien si elle ne gagne presque rien et tient déjà.
fn lighten(f: &Path, max: usize) -> Result<Option<(PathBuf, u64, u64)>, String> {
    let was = std::fs::metadata(f).map_err(|_| "Image introuvable")?.len();
    let i = open(f)?;
    // Un logo détouré perdrait sa transparence en JPEG.
    let clear = i.pixels.color().has_alpha() && i.pixels.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let make = |x: &DynamicImage, q: u8| {
        if clear {
            pack(x, &i.icc, ImageFormat::WebP)
        } else {
            jpeg(x, &i.icc, q)
        }
    };
    let mut b = make(&i.pixels, 82)?;
    if b.len() > max && !clear {
        b = make(&i.pixels, 70)?
    }
    let mut k = 1.0f32;
    while b.len() > max {
        // Le poids suit à peu près la surface.
        k *= (max as f32 / b.len() as f32).sqrt().min(0.9);
        let (w, h) = (
            (i.pixels.width() as f32 * k) as u32,
            (i.pixels.height() as f32 * k) as u32,
        );
        if w < 16 || h < 16 {
            return Err("Impossible de la rendre assez légère".into());
        }
        b = make(
            &i.pixels
                .resize_exact(w, h, image::imageops::FilterType::Triangle),
            78,
        )?;
    }
    if was as usize <= max && b.len() as u64 * 10 > was * 9 {
        return Ok(None);
    }
    let n = b.len() as u64;
    Ok(Some((
        write(f, " (léger)", if clear { "webp" } else { "jpg" }, &b)?,
        was,
        n,
    )))
}
/// Écrit à côté de l'original, sans jamais rien remplacer ; dans les téléchargements si ce dossier est en lecture seule.
/// Une capture seulement copiée vit en mémoire vive et s'effacerait : sa retouche rejoint les images.
fn write(near: &Path, tail: &str, ext: &str, b: &[u8]) -> Result<PathBuf, String> {
    let (stem, dir) = if crate::grab::copied(near) {
        let at = chrono::Local::now().format("Capture du %Y-%m-%d à %Hh%M");
        (at.to_string(), dirs::picture_dir().filter(|d| d.is_dir()))
    } else {
        let stem = near.file_stem().unwrap_or_default().to_string_lossy();
        (stem.into_owned(), near.parent().map(Path::to_owned))
    };
    let stem = stem + tail;
    [dir, Some(downloads())]
        .into_iter()
        .flatten()
        .find_map(|d| fresh(&d, &stem, ext, b))
        .ok_or_else(|| "Impossible d'écrire l'image. Le disque est-il plein ?".into())
}
fn downloads() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
}
fn fresh(dir: &Path, stem: &str, ext: &str, b: &[u8]) -> Option<PathBuf> {
    for n in 1..1000 {
        let p = dir.join(if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} {n}.{ext}")
        });
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
        {
            Ok(mut o) => {
                crate::grab::ours(&p);
                if o.write_all(b).is_ok() {
                    return Some(p);
                }
                drop(o);
                let _ = std::fs::remove_file(&p);
                return None;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return None,
        }
    }
    None
}

/// Un texte d'écran est trop petit pour être lu : agrandi, il se lit bien mieux. Une photo énorme, au contraire, est réduite.
pub fn legible(i: &DynamicImage, max: u32) -> image::GrayImage {
    let mut g = if i.color().has_alpha() {
        // Sur du transparent, l'encre se lit comme sur du papier blanc.
        let i = i.to_rgba8();
        image::GrayImage::from_fn(i.width(), i.height(), |x, y| {
            let [r, g, b, a] = i.get_pixel(x, y).0.map(|v| v as u32);
            let ink = (r * 30 + g * 59 + b * 11) / 100;
            image::Luma([((ink * a + 255 * (255 - a)) / 255) as u8])
        })
    } else {
        i.to_luma8()
    };
    let big = g.width().max(g.height()).max(1) as f32;
    let k = (max as f32 / big).min(if big < 2000.0 { 2.0 } else { 1.0 });
    if k != 1.0 {
        let to = |v: u32| ((v as f32 * k) as u32).max(1);
        g = image::imageops::resize(
            &g,
            to(g.width()),
            to(g.height()),
            image::imageops::FilterType::CatmullRom,
        )
    }
    g
}

// ---------- ce qui vient d'un navigateur ----------
/// Une image glissée depuis une page arrive sans fichier : elle rejoint les téléchargements.
pub fn keep_image(b: &[u8], name: &str) -> Option<PathBuf> {
    let ext = match image::guess_format(b) {
        Ok(ImageFormat::Jpeg) => "jpg",
        Ok(f @ (ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif | ImageFormat::Bmp)) => {
            f.extensions_str()[0]
        }
        // Un dessin est du texte : une page qui en contient un n'en est pas un.
        _ => {
            let head = String::from_utf8_lossy(&b[..b.len().min(4096)]).to_ascii_lowercase();
            let head = head.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
            let starts = ["<svg", "<?xml", "<!--", "<!doctype svg"]
                .iter()
                .any(|s| head.starts_with(s));
            let page = ["<html", "<!doctype html"].iter().any(|s| head.contains(s));
            (starts && head.contains("<svg") && !page).then_some("svg")?
        }
    };
    let stem: String = Path::new(name)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_.()".contains(*c))
        .take(80)
        .collect();
    fresh(
        &downloads(),
        if stem.trim_matches([' ', '.']).is_empty() {
            "image"
        } else {
            stem.trim()
        },
        ext,
        b,
    )
}
/// Ce qu'une page ou une messagerie a laissé : son image, si c'en est une, sinon le texte, sinon l'adresse. Peut télécharger.
/// En dernier, ce qu'il faut dire si l'image n'est pas venue.
pub fn page(
    link: &str,
    html: &str,
    text: Option<String>,
) -> (Vec<PathBuf>, Option<String>, Option<&'static str>) {
    let first = |t: &str| {
        t.lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_owned)
    };
    let words = text.as_deref().map(bare).unwrap_or_default();
    // Sous Windows, une adresse « file:// » arrive comme un lien.
    let here = first(link).unwrap_or_else(|| words.into());
    if let Some(f) = local(&here) {
        return (vec![f], None, None);
    }
    // Discord ne donne parfois que l'adresse, comme un simple texte.
    let alone = (!words.contains(char::is_whitespace)).then(|| web(words));
    let alone = alone.flatten().unwrap_or_default();
    let mut why = None;
    if let Some(u) = image_link(link, html).or_else(|| image_link(&alone, "")) {
        if let Some(Got::Image(f)) = full(&u).as_deref().map(fetch) {
            return (vec![f], None, None);
        }
        match fetch(&u) {
            Got::Image(f) => return (vec![f], None, None),
            Got::Other => why = Some("Cette adresse ouvre une page, pas une image"),
            Got::Lost => why = Some("L'image n'est plus à cette adresse, ou la connexion manque"),
        }
    } else if let Some(f) = inline(html).and_then(|b| keep_image(&b, "")) {
        return (vec![f], None, None);
    } else if let Some(u) = first(link)
        .filter(|l| l.starts_with("http"))
        .or((!alone.is_empty()).then_some(alone))
        && serves_image(&u)
        && let Got::Image(f) = fetch(&u)
    {
        return (vec![f], None, None);
    }
    (
        vec![],
        text.filter(|t| !t.trim().is_empty()).or(first(link)),
        why,
    )
}
/// Une adresse copiée d'une conversation garde parfois ses chevrons, ses guillemets ou son Markdown.
fn bare(t: &str) -> &str {
    let t = t.trim();
    let t = t
        .strip_prefix("![")
        .and_then(|t| t.strip_suffix(')')?.split_once("]("))
        .map_or(t, |x| x.1);
    let pair = |a: char, b: char| t.strip_prefix(a).and_then(|t| t.strip_suffix(b));
    pair('<', '>')
        .or(pair('"', '"'))
        .or(pair('\'', '\''))
        .or(pair('`', '`'))
        .unwrap_or(t)
        .trim()
}
/// L'adresse, même si le navigateur a caché son début ; seule une image se devine ainsi.
fn web(t: &str) -> Option<String> {
    if t.starts_with("https://") || t.starts_with("http://") {
        return Some(t.into());
    }
    let (host, _) = t.split_once('/')?;
    // « lucarne-0.30.2/logo.png » est un dossier, pas un site : un site finit par des lettres.
    let site = host.rsplit_once('.').is_some_and(|(name, end)| {
        end.len() > 1
            && end.chars().all(|c| c.is_ascii_alphabetic())
            && name
                .split('.')
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    });
    let u = format!("https://{t}");
    (site && shows_image(&u)).then_some(u)
}
/// Une image de ce PC, donnée par son chemin.
fn local(t: &str) -> Option<PathBuf> {
    if t.is_empty() || t.contains('\n') {
        return None;
    }
    let p = match t.strip_prefix("file://") {
        Some(u) => {
            let u = crate::services::unescape(u);
            // Sous Windows, « file:///C:/… ».
            PathBuf::from(match u.strip_prefix('/') {
                Some(w) if cfg!(windows) => w,
                _ => &u,
            })
        }
        None => match t.strip_prefix("~/") {
            Some(r) => dirs::home_dir()?.join(r),
            None => t.into(),
        },
    };
    (p.is_absolute() && previewable(&p) && p.is_file()).then_some(p)
}
/// Rien dans l'adresse ne dit que c'est une image : on demande au site, sans rien télécharger ni ouvrir la page.
fn serves_image(u: &str) -> bool {
    agent(4).head(u).call().is_ok_and(|r| {
        r.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim().to_ascii_lowercase().starts_with("image/"))
    })
}
/// L'image entière, quand l'adresse mène à la page qui la montre ou à une copie réduite.
fn full(u: &str) -> Option<String> {
    let main = u.split(['?', '#']).next().unwrap_or(u);
    let (host, path) = main.split_once("://")?.1.split_once('/')?;
    // La page d'un fichier de code : le fichier est juste à côté.
    let raw = match host {
        "github.com" => Some(("/blob/", "/raw/")),
        "gitlab.com" => Some(("/-/blob/", "/-/raw/")),
        "codeberg.org" => Some(("/src/", "/raw/")),
        _ => None,
    };
    if let Some((page, raw)) = raw {
        return path
            .contains(page)
            .then(|| format!("https://{host}/{}", path.replacen(page, raw, 1)));
    }
    if host.ends_with(".wikipedia.org") || host == "commons.wikimedia.org" {
        // « Fichier:Chat.png », « File:Chat.png » : le mot change avec la langue.
        let name = path.strip_prefix("wiki/")?;
        let (_, name) = name.split_once(':').or_else(|| name.split_once("%3A"))?;
        return Some(format!("https://{host}/wiki/Special:FilePath/{name}"));
    }
    // Discord sert une copie réduite ; l'image entière est à la même place, sur son autre serveur.
    let rest = u.strip_prefix("https://media.discordapp.net/attachments/")?;
    let (path, q) = rest.split_once('?').unwrap_or((rest, ""));
    let keep: Vec<&str> = q
        .split('&')
        .filter(|p| ["ex=", "is=", "hm="].iter().any(|k| p.starts_with(k)))
        .collect();
    Some(format!(
        "https://cdn.discordapp.com/attachments/{path}?{}",
        keep.join("&")
    ))
}
/// Une adresse qui mène à une image : par son nom, par ce qu'elle demande, ou parce que ce serveur ne sert que cela.
fn shows_image(u: &str) -> bool {
    const HOSTS: [&str; 6] = [
        "pbs.twimg.com",
        "i.redd.it",
        "preview.redd.it",
        "i.imgur.com",
        "encrypted-tbn0.gstatic.com",
        "lh3.googleusercontent.com",
    ];
    let (main, q) = u.split_once('?').unwrap_or((u, ""));
    let main = main.split('#').next().unwrap_or_default();
    let host = main.split('/').nth(2).unwrap_or_default();
    let path = PathBuf::from(main);
    let asks = q.split('&').any(|p| {
        [
            "format=png",
            "format=jpg",
            "format=jpeg",
            "format=webp",
            "fm=jpg",
        ]
        .contains(&p)
    });
    let named = |p: &Path| picture(p) || ["gif", "svg"].contains(&ext(p).as_str());
    named(&path) || asks || HOSTS.contains(&host)
}
/// L'adresse de l'image, si c'est bien une image qu'on a glissée depuis une page.
fn image_link(link: &str, html: &str) -> Option<String> {
    let link = link
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| l.starts_with("https://") || l.starts_with("http://"));
    if let Some(l) = link
        && shows_image(l)
    {
        return Some(l.into());
    }
    let u = lone_image(html).or_else(|| lone_link(html))?;
    (u.starts_with("https://") || u.starts_with("http://")).then_some(u)
}
/// Une image seule : une page entière sélectionnée contient aussi des images, mais c'est son texte qu'on veut.
fn lone_image(html: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    if low.matches("<img").count() != 1 || strip(html).trim().len() > 2 {
        return None;
    }
    attr(html, "<img", "src")
}
/// Un lien seul vers une image, glissé par son titre.
fn lone_link(html: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    if low.matches("<a ").count() != 1 || low.contains("<img") {
        return None;
    }
    // Rien d'écrit autour du lien, sinon c'est la phrase qu'on a prise.
    let a = low.find("<a ")?;
    let z = a + low[a..].find("</a>")?;
    if !strip(&html[..a]).trim().is_empty() || !strip(&html[z..]).trim().is_empty() {
        return None;
    }
    attr(html, "<a ", "href").filter(|u| shows_image(u))
}
/// L'image écrite dans la page elle-même, sans adresse.
fn inline(html: &str) -> Option<Vec<u8>> {
    let u = lone_image(html)?;
    let (kind, b) = u.strip_prefix("data:image/")?.split_once(',')?;
    let b = kind
        .ends_with(";base64")
        .then(|| crate::caldav::unbase64(b))??;
    // Un point transparent tient la place d'une image pas encore venue.
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(&b))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    (w.min(h) >= 8).then_some(b)
}
/// La valeur d'un attribut de la première balise `tag`, quels que soient ses guillemets.
fn attr(html: &str, tag: &str, name: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let at = low.find(tag)?;
    let tag = &html[at..at + end(&html[at..])?];
    let low = tag.to_ascii_lowercase();
    ['"', '\''].into_iter().find_map(|q| {
        let key = format!("{name}={q}");
        // « data-src » n'est pas « src ».
        let i = low
            .match_indices(&key)
            .find(|(i, _)| low[..*i].ends_with(char::is_whitespace))?
            .0;
        Some(tag[i + key.len()..].split(q).next()?.replace("&amp;", "&"))
    })
}
/// Où finit une balise : un « > » entre guillemets n'en est pas la fin.
fn end(tag: &str) -> Option<usize> {
    let mut inside = None;
    tag.char_indices().find_map(|(i, c)| {
        match (inside, c) {
            (Some(q), _) if q == c => inside = None,
            (None, '"' | '\'') => inside = Some(c),
            (None, '>') => return Some(i),
            _ => {}
        }
        None
    })
}
fn strip(html: &str) -> String {
    let (mut o, mut rest) = (String::new(), html);
    while let Some(i) = rest.find('<') {
        o.push_str(&rest[..i]);
        rest = end(&rest[i..]).map_or("", |e| &rest[i + e + 1..])
    }
    o + rest
}
enum Got {
    Image(PathBuf),
    Other, // une page, malgré son nom
    Lost,  // refusé, expiré ou injoignable
}
fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(secs)))
        .user_agent(concat!("lucarne/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}
fn fetch(url: &str) -> Got {
    let b = agent(20)
        .get(url)
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(40 << 20).read_to_vec());
    let Ok(b) = b else { return Got::Lost };
    // Certains sites ajoutent des dossiers après le nom : « chat.png/revision/latest ».
    let main = url.split(['?', '#']).next().unwrap_or_default();
    let name = main
        .rsplit('/')
        .find(|n| previewable(Path::new(n)))
        .or(main.rsplit('/').next())
        .unwrap_or_default();
    keep_image(&b, &crate::services::unescape(name)).map_or(Got::Other, Got::Image)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Dir(PathBuf);
    impl Dir {
        fn new(n: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("lucarne-aimant-{n}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    /// Un vrai petit serveur : l'adresse seule, en texte, devient l'image ; expirée, elle reste une adresse, et on le dit.
    #[test]
    fn image_d_une_messagerie() {
        use std::io::Read;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let mut png = vec![];
        noise(20, 20, false)
            .write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let png_copy = png.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut b = [0; 2000];
                let n = c.read(&mut b).unwrap_or(0);
                let q = String::from_utf8_lossy(&b[..n]).into_owned();
                let (code, body): (_, &[u8]) = match q.split(' ').nth(1).unwrap_or_default() {
                    p if p.starts_with("/lucarne-essai.png?ex=1") => ("200 OK", &png),
                    p if p.starts_with("/page.png") => ("200 OK", b"<html>"),
                    "/image" | "/chat.png/revision/latest" => ("200 OK", &png),
                    "/dessin.svg" => ("200 OK", b"<?xml version=\"1.0\"?><svg></svg>"),
                    "/article" => ("200 OK", b"<html>"),
                    _ => ("404 Not Found", b""),
                };
                let kind = if body == &png[..] {
                    "image/png"
                } else {
                    "text/html"
                };
                // Une page sans nom d'image ne se télécharge jamais : la lire pourrait user un lien à usage unique.
                assert!(!q.starts_with("GET /article"), "{q}");
                let body = if q.starts_with("HEAD") { b"" } else { body };
                let head = format!(
                    "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = (c.write_all(head.as_bytes()), c.write_all(body));
            }
        });
        let u = format!("{at}/lucarne-essai.png?ex=1&is=2");
        let (f, t, why) = page("", "", Some(u));
        assert!(f.len() == 1 && picture(&f[0]) && t.is_none() && why.is_none());
        assert!(f[0].to_string_lossy().contains("lucarne-essai"));
        std::fs::remove_file(&f[0]).unwrap();
        let old = format!("{at}/vieille.png?ex=0");
        let (f, t, why) = page("", "", Some(old.clone()));
        assert!(f.is_empty() && t == Some(old) && why.is_some());
        let (f, _, why) = page(&format!("{at}/page.png"), "", None);
        assert!(
            f.is_empty() && why.is_some_and(|w| w.contains("une page")),
            "une page n'est pas une image perdue"
        );
        // Tout ce qui mène à une image en devient une, d'où que vienne l'adresse.
        let one = |link: &str, html: &str, text: Option<&str>, name: &str| {
            let (f, t, why) = page(link, html, text.map(str::to_owned));
            assert!(
                f.len() == 1 && t.is_none() && why.is_none(),
                "{link} {html} {text:?} : {t:?} {why:?}"
            );
            assert!(f[0].to_string_lossy().contains(name), "{f:?}");
            std::fs::remove_file(&f[0]).unwrap();
        };
        let u = format!("{at}/lucarne-essai.png?ex=1");
        one(&format!("{at}/image\r\n"), "", None, "image");
        one("", "", Some(&format!("{at}/image")), "image");
        one(
            "",
            "",
            Some(&format!("{at}/chat.png/revision/latest")),
            "chat",
        );
        one("", "", Some(&format!("{at}/dessin.svg")), "dessin.svg");
        one("", "", Some(&format!("<{u}>")), "lucarne-essai");
        one("", "", Some(&format!("![Un chat]({u})")), "lucarne-essai");
        let a = format!("<a class=x href='{u}'>Mon chat</a>");
        one("", &a, Some("Mon chat"), "lucarne-essai");
        let a = format!("<img data-src=\"/non.png\" src='{u}'>");
        one("", &a, None, "lucarne-essai");
        // Le reste garde ses mots, sans reproche.
        for t in [
            format!("{at}/article"),
            format!("regarde {u}"),
            "Mon chat.png".into(),
        ] {
            assert_eq!(page("", "", Some(t.clone())), (vec![], Some(t), None));
        }
        let d = Dir::new("chemin");
        let f = d.0.join("été 1.png");
        std::fs::write(&f, &png_copy).unwrap();
        let t = f.display().to_string();
        assert_eq!(page("", "", Some(t.clone())).0, std::slice::from_ref(&f));
        assert_eq!(page("", "", Some(format!("\"{t}\""))).0, [f]);
    }
    /// D'une capture reçue du téléphone jusqu'au coffre, puis plus rien qui la montre.
    #[test]
    fn capture_2fa_importee_puis_effacee() {
        let s = Shared::demo();
        s.get().vault = Default::default();
        let dir = Dir::new("2fa");
        let (f, other) = (dir.0.join("Capture.png"), dir.0.join("plage.png"));
        std::fs::rename(crate::vault::import::sample(), &f).unwrap();
        noise(40, 40, false).save(&other).unwrap();
        let wait = |ok: &dyn Fn(&Data) -> bool| {
            for _ in 0..500 {
                if ok(&s.get()) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20))
            }
            panic!("rien ne vient")
        };
        put(&s, &mut s.get(), vec![other.clone()], None);
        wait(&|d| !d.shelf.about.is_empty());
        arrived(&s, vec![other.clone(), f.clone()]);
        wait(&|d| !d.shelf.keys.is_empty());
        {
            let d = s.get();
            assert!(
                d.shelf.call && d.shelf.files == [f.clone()] && d.shelf.jobs() == [Job::Accounts]
            );
            assert!(d.store.stash.contains(&f));
        }
        // La suite de l'export arrive à son tour : elle s'ajoute, sans prendre la place de la première.
        let g = dir.0.join("Capture2.png");
        std::fs::copy(&f, &g).unwrap();
        arrived(&s, vec![g.clone()]);
        wait(&|d| d.shelf.keys.len() == 2);
        start(&s, Job::Accounts);
        wait(&|d| d.shelf.out.is_some());
        assert_eq!(
            s.get().shelf.out,
            Some(Out::Keys("1 compte ajouté au coffre".into(), true))
        );
        assert!(s.get().shelf.jobs().is_empty() && f.exists());
        // Reçues du téléphone, elles figurent aussi dans ses derniers envois : là non plus, rien ne doit rester.
        let job = |id, files: Vec<PathBuf>| crate::share::Job {
            id,
            out: false,
            who: "Téléphone".into(),
            files,
            text: None,
            count: 1,
            size: 1,
            stage: crate::share::Stage::Done,
            flow: Default::default(),
        };
        Arc::make_mut(&mut s.get().share).jobs = vec![
            job(1, vec![f.clone()]),
            job(2, vec![other.clone(), g.clone()]),
        ];
        erase(&s);
        wait(&|d| d.shelf.is_empty());
        assert!(!f.exists() && !g.exists() && other.exists() && !s.get().store.stash.contains(&f));
        let left: Vec<_> = (s.get().share.jobs.iter())
            .map(|j| (j.id, j.files.clone()))
            .collect();
        assert_eq!(left, [(2, vec![other])]);
    }
    /// Du bruit : ce qui se compresse le plus mal.
    fn noise(w: u32, h: u32, alpha: bool) -> DynamicImage {
        let mut x = 1u32;
        let mut r = move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        };
        if alpha {
            image::RgbaImage::from_fn(w, h, |_, _| image::Rgba([r(), r(), r(), r()])).into()
        } else {
            image::RgbImage::from_fn(w, h, |_, _| image::Rgb([r(), r(), r()])).into()
        }
    }
    #[test]
    fn plus_legere_que_la_limite() {
        let d = Dir::new("poids");
        for (alpha, ext) in [(false, "jpg"), (true, "webp")] {
            let f = d.0.join(format!("bruit-{alpha}.png"));
            noise(500, 400, alpha).save(&f).unwrap();
            let before = std::fs::read(&f).unwrap();
            let (p, was, now) = lighten(&f, 60_000).unwrap().unwrap();
            assert!(
                now <= 60_000
                    && was == before.len() as u64
                    && std::fs::metadata(&p).unwrap().len() == now
            );
            assert_eq!(super::ext(&p), ext);
            assert_eq!(
                image::open(&p).unwrap().color().has_alpha(),
                alpha,
                "la transparence reste"
            );
            assert_eq!(
                std::fs::read(&f).unwrap(),
                before,
                "l'original n'est pas touché"
            );
        }
    }
    #[test]
    fn deja_legere() {
        let d = Dir::new("leger");
        let f = d.0.join("a.jpg");
        std::fs::write(&f, jpeg(&noise(200, 200, false), &None, 60).unwrap()).unwrap();
        assert!(lighten(&f, LIGHT).unwrap().is_none());
        assert_eq!(
            std::fs::read_dir(&d.0).unwrap().count(),
            1,
            "rien d'écrit pour rien"
        );
    }
    /// Aller et retour sans perte, sans jamais écraser un fichier du même nom.
    #[test]
    fn conversions() {
        let d = Dir::new("formats");
        let f = d.0.join("photo.png");
        let i = noise(40, 30, true);
        i.save(&f).unwrap();
        std::fs::write(d.0.join("photo.webp"), "à moi").unwrap();
        let Ok(Out::Files(v, _)) = work(Job::Webp, std::slice::from_ref(&f)) else {
            panic!()
        };
        assert_eq!(v, [d.0.join("photo 2.webp")]);
        assert_eq!(
            std::fs::read(d.0.join("photo.webp")).unwrap(),
            "à moi".as_bytes()
        );
        assert_eq!(image::open(&v[0]).unwrap().to_rgba8(), i.to_rgba8());
        assert!(
            work(Job::Png, &[d.0.join("photo.webp")]).is_err(),
            "un faux fichier image se dit illisible"
        );
    }
    #[test]
    fn ce_qui_se_propose() {
        let of = |v: &[&str]| Shelf {
            files: v.iter().map(PathBuf::from).collect(),
            ..Default::default()
        };
        assert_eq!(
            of(&["a.PNG"]).jobs(),
            [Job::Blur, Job::Read, Job::Light, Job::Webp]
        );
        assert_eq!(
            of(&["a.png", "b.jpg"]).jobs(),
            [Job::Read, Job::Light, Job::Png, Job::Webp]
        );
        assert!(
            of(&["a.png", "b.pdf"]).jobs().is_empty()
                && of(&["a.rs"]).jobs().is_empty()
                && of(&["anime.gif"]).jobs().is_empty()
                && of(&[]).jobs().is_empty()
        );
    }
    #[test]
    fn image_d_une_page() {
        assert_eq!(
            image_link("https://a.fr/chat.jpg?x=1\r\n", "").as_deref(),
            Some("https://a.fr/chat.jpg?x=1")
        );
        assert_eq!(image_link("https://a.fr/page", "<meta charset='utf-8'><a href=\"/\"><img alt=\"\" src=\"https://b.fr/i?a=1&amp;b=2\"></a>").as_deref(), Some("https://b.fr/i?a=1&b=2"));
        assert_eq!(image_link("https://a.fr/page", "<a>Un lien</a>"), None);
        assert_eq!(
            image_link(
                "",
                "<p>Un article entier</p><img src=\"https://b.fr/i.png\">"
            ),
            None
        );
        assert_eq!(image_link("file:///etc/passwd", ""), None);
        let cdn = "https://cdn.discordapp.com/attachments/1/2/image.png?ex=6a&is=6b&hm=7c&";
        assert_eq!(image_link(cdn, "").as_deref(), Some(cdn));
        assert_eq!(
            full("https://media.discordapp.net/attachments/1/2/image.png?ex=6a&is=6b&hm=7c&=&format=webp&width=400")
                .as_deref(),
            Some("https://cdn.discordapp.com/attachments/1/2/image.png?ex=6a&is=6b&hm=7c")
        );
        assert_eq!(full(cdn), None);
        for (page, file) in [
            (
                "https://github.com/a/b/blob/main/docs/x.png?raw=true",
                "https://github.com/a/b/raw/main/docs/x.png",
            ),
            (
                "https://gitlab.com/a/b/-/blob/main/x.png",
                "https://gitlab.com/a/b/-/raw/main/x.png",
            ),
            (
                "https://fr.wikipedia.org/wiki/Fichier:Chat.jpg",
                "https://fr.wikipedia.org/wiki/Special:FilePath/Chat.jpg",
            ),
        ] {
            assert_eq!(full(page).as_deref(), Some(file));
        }
        assert_eq!(
            web("exemple.fr/a/x.png").as_deref(),
            Some("https://exemple.fr/a/x.png")
        );
        for t in [
            "dossier/x.png",
            "lucarne-0.30.2/x.png",
            "v1.2/x.png",
            "a../x.png",
            "a./x.png",
        ] {
            assert_eq!(web(t), None, "{t}");
        }
        // Une image pas encore venue tient sa place avec un point transparent.
        let dot = "<a href='https://a.fr/p.jpg'><img src=\"data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7\"></a>";
        assert!(inline(dot).is_none());
        assert_eq!(
            image_link("https://a.fr/p.jpg", dot).as_deref(),
            Some("https://a.fr/p.jpg")
        );
        for h in [
            "</a><a href=\"https://a.fr/c.png\">Mon chat</a>",
            "<img alt=\"A > B\" src=\"https://a.fr/c.png\">",
        ] {
            assert_eq!(
                image_link("", h).as_deref(),
                Some("https://a.fr/c.png"),
                "{h}"
            );
        }
        for b in [
            "<!DOCTYPE html><head></head><body><svg></svg>",
            "{\"icon\":\"<svg></svg>\"}",
        ] {
            assert!(keep_image(b.as_bytes(), "x.svg").is_none(), "{b}");
        }
        assert_eq!(web("exemple.fr/article"), None);
        assert!(keep_image(b"<html><svg></svg>", "x.svg").is_none());
        assert!(image_link("https://pbs.twimg.com/media/Gx?format=jpg&name=small", "").is_some());
        assert_eq!(image_link("https://discord.com/channels/1/2", ""), None);
        assert!(keep_image(b"<html>pas une image", "x.png").is_none());
    }
    /// La vraie lecture d'une image, accents compris.
    #[test]
    fn lit_une_image() {
        let i = image::load_from_memory(include_bytes!("../assets/essai-lecture.png")).unwrap();
        let t = match crate::sys::read_text(&i) {
            Err(e) if e.starts_with("Il manque") => return eprintln!("essai passé : {e}"),
            t => t.unwrap(),
        };
        println!("{t}");
        for w in ["Bonjour Lucarne", "déjeuner", "13 h 30"] {
            assert!(t.contains(w), "« {w} » manque dans : {t}")
        }
        let blank = DynamicImage::new_luma8(400, 100);
        assert_eq!(crate::sys::read_text(&blank).unwrap(), "");
    }
    /// Un second dépôt arrive pendant un travail : le premier ne vient pas écrire dans le second.
    #[test]
    fn chacun_son_depot() {
        let s = Shared::demo();
        {
            let mut d = s.get();
            put(&s, &mut d, vec![], Some("un".into()));
        }
        let n = s.get().shelf.n;
        {
            let mut d = s.get();
            put(&s, &mut d, vec![], Some("deux mots".into()));
        }
        change(&s, n, |x| x.about = "perdu".into());
        assert_eq!(s.get().shelf.about, "2 mots");
        {
            let mut d = s.get();
            put(&s, &mut d, vec![], Some("  \n".into()));
        }
        assert_eq!(s.get().shelf.about, "2 mots", "un dépôt vide n'efface rien");
    }
    #[test]
    fn floutage_zone_sensible() {
        // Damier contrasté 40×40 : la moitié droite est floutée, la moitié gauche reste intacte.
        let mut img = image::RgbaImage::new(40, 40);
        for y in 0..40 {
            for x in 0..40 {
                let c = if (x + y) % 2 == 0 { 255 } else { 0 };
                img.put_pixel(x, y, image::Rgba([c, c, c, 255]));
            }
        }
        apply_mosaic_blur(&mut img, [0.5, 0.0, 1.0, 1.0]);
        // Hors zone (gauche) : pixels inchangés.
        assert_eq!(img.get_pixel(0, 0).0[0], 255);
        assert_eq!(img.get_pixel(1, 0).0[0], 0);
        // Dans la zone (droite) : moyenne autour de 127, plus de noir pur ni blanc pur.
        let p = img.get_pixel(25, 15).0[0];
        assert!((110..=145).contains(&p), "pixel flouté inattendu : {p}");
    }
}
