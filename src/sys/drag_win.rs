//! Savoir qu'un glisser-déposer commence sous Windows, recevoir ce qui est lâché, et lire le texte d'une image.
//!
//! Windows ne prévient pas qu'un glisser commence, mais il donne alors la souris à une fenêtre cachée, celle du
//! presse-papiers (`CLIPBRDWNDCLASS`). La petite image qui suit la souris (`SysDragImage`) ne vient pas toujours.
//! La barre écoute déjà ces deux évènements : rien de plus ne tourne au repos.
use super::win::*;
use crate::{
    services::spawn,
    shelf::{Kind, page},
    state::*,
};
use image::DynamicImage;
use std::{
    path::PathBuf,
    sync::atomic::{
        AtomicBool, AtomicIsize,
        Ordering::{Relaxed, SeqCst},
    },
    time::{Duration, Instant},
};
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::{
        Foundation::*,
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*,
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{
            HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, Ref, Result as R, implement, w},
};

// ---------- un glisser commence ----------
static ON: AtomicBool = AtomicBool::new(false);
fn held() -> bool {
    [VK_LBUTTON, VK_RBUTTON]
        .into_iter()
        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}
/// Une fenêtre vient de naître, de se montrer ou de prendre la souris. Appelé pour chacune : ne fait presque rien si ce n'est pas celle d'un glisser.
pub(super) fn born(h: HWND) {
    let mut b = [0u16; 16];
    let n = unsafe { GetClassNameW(h, &mut b) }.max(0) as usize;
    let class = String::from_utf16_lossy(&b[..n]);
    if !["CLIPBRDWNDCLASS", "SysDragImage"].contains(&class.as_str())
        || !held()
        || ON.swap(true, SeqCst)
    {
        return;
    }
    let Some(s) = STATE.get().cloned() else {
        return ON.store(false, SeqCst);
    };
    spawn("glisser", move || {
        // Ce qui part de la barre n'a pas à y revenir.
        let on = {
            let d = s.get();
            d.cfg.magnet && !d.drag.mine
        };
        if on && !grips_tab() {
            s.update(|d| {
                d.drag.away = Some(Instant::now());
                true
            });
        }
        // Rien n'annonce la fin de façon sûre : on regarde le bouton, le temps du glisser seulement.
        while held() {
            std::thread::sleep(Duration::from_millis(80))
        }
        s.update(|d| d.drag.away.take().is_some());
        ON.store(false, SeqCst);
    });
}
/// La souris est-elle sur les onglets d'une fenêtre sans barre de titre ? L'aimant les couvrirait.
fn grips_tab() -> bool {
    unsafe {
        let mut m = POINT::default();
        if GetCursorPos(&mut m).is_err() {
            return false;
        }
        let h = GetAncestor(WindowFromPoint(m), GA_ROOT);
        let (mut r, mut c, mut o) = (RECT::default(), RECT::default(), POINT::default());
        if GetWindowRect(h, &mut r).is_err() || GetClientRect(h, &mut c).is_err() {
            return false;
        }
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(h, &mut o);
        let k = GetDpiForWindow(h).max(96) as f32 / 96.0;
        // Le bureau et l'Explorateur ont aussi du contenu tout en haut, mais on y prend des fichiers.
        let mut b = [0u16; 32];
        let n = GetClassNameW(h, &mut b).max(0) as usize;
        let class = String::from_utf16_lossy(&b[..n]);
        !["Progman", "WorkerW", "CabinetWClass"].contains(&class.as_str())
            && ((o.y - r.top) as f32) < 12.0 * k
            && ((m.y - r.top) as f32) < 48.0 * k
    }
}

// ---------- ce qu'on lâche ----------
fn asked(f: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: f,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}
fn has(o: &IDataObject, f: u16) -> bool {
    unsafe { o.QueryGetData(&asked(f)) }.is_ok()
}
fn named(n: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(n) as u16 }
}
fn html() -> u16 {
    named(w!("HTML Format"))
}
fn link() -> u16 {
    named(w!("UniformResourceLocatorW"))
}
fn tab() -> u16 {
    named(w!("application/x-moz-tabbrowser-tab"))
}
fn bytes(o: &IDataObject, f: u16) -> Option<Vec<u8>> {
    unsafe {
        let mut m = o.GetData(&asked(f)).ok()?;
        let g = m.u.hGlobal;
        let p = GlobalLock(g) as *const u8;
        // Une page peut donner n'importe quoi : au-delà d'un mégaoctet, le reste est laissé.
        let v = (!p.is_null())
            .then(|| std::slice::from_raw_parts(p, GlobalSize(g).min(1 << 20)).to_vec());
        let _ = GlobalUnlock(g);
        ReleaseStgMedium(&mut m);
        v
    }
}
fn wide(o: &IDataObject, f: u16) -> Option<String> {
    let v: Vec<u16> = bytes(o, f)?
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|c| *c != 0)
        .collect();
    Some(String::from_utf16_lossy(&v))
}
fn files(o: &IDataObject) -> Vec<PathBuf> {
    unsafe {
        let Ok(mut m) = o.GetData(&asked(CF_HDROP.0)) else {
            return vec![];
        };
        let h = HDROP(m.u.hGlobal.0);
        let v = (0..DragQueryFileW(h, u32::MAX, None))
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
                PathBuf::from(
                    <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&b[..n]),
                )
            })
            .collect();
        ReleaseStgMedium(&mut m);
        v
    }
}
fn kind(o: &IDataObject) -> Option<Kind> {
    if has(o, tab()) {
        return None;
    }
    if has(o, CF_HDROP.0) {
        return Some(if has(o, html()) {
            Kind::Image
        } else {
            Kind::File
        });
    }
    if has(o, link()) {
        return Some(Kind::Any);
    }
    has(o, CF_UNICODETEXT.0).then_some(Kind::Text)
}

#[implement(IDropTarget)]
struct Target {
    s: S,
    h: isize,
}
impl Target_Impl {
    /// Le point de l'écran, dans la barre.
    fn at(&self, p: &POINTL) -> egui::Pos2 {
        let mut m = POINT { x: p.x, y: p.y };
        let h = hw(self.h);
        let dpi = unsafe {
            let _ = ScreenToClient(h, &mut m);
            GetDpiForWindow(h).max(96) as f32 / 96.0
        };
        egui::pos2(m.x as f32, m.y as f32) / (dpi * self.s.get().cfg.zoom())
    }
    fn say(&self, e: *mut DROPEFFECT, ok: bool) {
        // Copier, jamais déplacer : l'original reste où il est.
        if let Some(e) = unsafe { e.as_mut() } {
            *e = if ok && e.contains(DROPEFFECT_COPY) {
                DROPEFFECT_COPY
            } else if ok && e.contains(DROPEFFECT_LINK) {
                DROPEFFECT_LINK
            } else {
                DROPEFFECT_NONE
            }
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        o: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        p: &POINTL,
        e: *mut DROPEFFECT,
    ) -> R<()> {
        let mine = self.s.get().drag.mine;
        let k = o.as_ref().and_then(kind).filter(|_| !mine);
        let at = self.at(p);
        self.say(e, k.is_some());
        self.s.update(|d| {
            (d.drag.over, d.drag.pos) = (k.is_some(), k.map(|_| at));
            d.drag.kind = k.unwrap_or_default();
            true
        });
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> R<()> {
        let at = self.at(p);
        let mut over = false;
        self.s.update(|d| {
            over = d.drag.over;
            let new = over && d.drag.pos != Some(at);
            if new {
                d.drag.pos = Some(at)
            }
            new
        });
        self.say(e, over);
        Ok(())
    }
    fn DragLeave(&self) -> R<()> {
        self.s.update(|d| {
            (d.drag.over, d.drag.pos) = (false, None);
            true
        });
        Ok(())
    }
    fn Drop(
        &self,
        o: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        p: &POINTL,
        e: *mut DROPEFFECT,
    ) -> R<()> {
        let at = self.at(p);
        let mine = self.s.get().drag.mine;
        let good = o.as_ref().filter(|o| !mine && kind(o).is_some());
        self.say(e, good.is_some());
        self.s.update(|d| {
            (d.drag.over, d.drag.pos, d.drag.away) = (false, None, None);
            if good.is_some() {
                (d.drag.drop, d.drag.due) = (Some(at), Some(Instant::now()))
            }
            true
        });
        let Some(o) = good else { return Ok(()) };
        // Ce qui est donné ne se lit qu'ici, pendant l'appel. Seul le téléchargement d'une image de page attend son fil.
        let v = files(o);
        let text = wide(o, CF_UNICODETEXT.0);
        let url = wide(o, link()).unwrap_or_default();
        let html = bytes(o, html())
            .map(|b| fragment(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        let s = self.s.clone();
        spawn("depot", move || {
            let got = if v.is_empty() {
                page(&url, &html, text)
            } else {
                (v, None)
            };
            s.update(|d| {
                d.drag.land(got.0, got.1);
                true
            });
        });
        Ok(())
    }
}
/// Windows entoure le morceau de page de repères : seul ce qu'ils encadrent a été glissé.
fn fragment(t: &str) -> String {
    let a = t.split_once("<!--StartFragment-->").map_or(t, |x| x.1);
    a.split_once("<!--EndFragment-->")
        .map_or(a, |x| x.0)
        .trim_matches('\0')
        .into()
}
/// Prend la place du receveur de winit, qui ne connaît que les fichiers. À appeler sur le fil de la fenêtre.
pub(super) fn accept(h: HWND) {
    static DONE: AtomicIsize = AtomicIsize::new(0);
    let Some(s) = STATE.get().cloned() else {
        return;
    };
    if DONE.swap(h.0 as isize, Relaxed) == h.0 as isize {
        return;
    }
    let t: IDropTarget = Target { s, h: h.0 as isize }.into();
    unsafe {
        let _ = RevokeDragDrop(h);
        if let Err(e) = RegisterDragDrop(h, &t) {
            eprintln!("lucarne : glisser-déposer : {e}")
        }
    }
}

// ---------- ce qu'on donne ----------
/// Windows n'enferme pas les applications : rien à demander d'avance.
pub fn pass(_: &[PathBuf]) -> Option<String> {
    None
}
/// Confie à Windows ce qu'on vient de tirer hors de la barre. À appeler sur le fil de la fenêtre : il y reste jusqu'au
/// lâcher, et Windows fait tourner la fenêtre pendant ce temps.
pub fn carry(s: &S) {
    let pull = {
        let mut d = s.get();
        if !std::mem::take(&mut d.drag.go) {
            return;
        }
        d.drag.hold.take()
    };
    let Some(pull) = pull else { return };
    let h = hw(HWND_BAR.load(Relaxed));
    s.get().drag.mine = true;
    let took = unsafe { give(h, &pull.files) };
    // Windows a gardé le bouton pour lui : la fenêtre le croit toujours enfoncé.
    unsafe {
        let _ = PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), LPARAM(-1));
        let _ = PostMessageW(
            Some(h),
            windows::Win32::UI::Controls::WM_MOUSELEAVE,
            WPARAM(0),
            LPARAM(0),
        );
    }
    s.update(|d| {
        d.drag.mine = false;
        // La capture a trouvé sa place : l'encoche n'a plus à la proposer.
        if took && d.fly.as_ref().is_some_and(|f| pull.files.contains(&f.file)) {
            d.fly = None
        }
        true
    })
}
unsafe fn give(h: HWND, files: &[PathBuf]) -> bool {
    unsafe {
        let ids: Vec<_> = files
            .iter()
            .map(|f| ILCreateFromPathW(&HSTRING::from(f.as_os_str())) as *const _)
            .collect();
        let go = || -> R<bool> {
            let v = SHCreateShellItemArrayFromIDLists(&ids)?;
            let o: IDataObject = v.BindToHandler(None, &BHID_DataObject)?;
            // Copier, jamais déplacer. La vignette est celle de l'Explorateur.
            let e = SHDoDragDrop(Some(h), &o, None, DROPEFFECT_COPY)?;
            Ok(e != DROPEFFECT_NONE)
        };
        let r = go();
        for i in ids {
            ILFree(Some(i))
        }
        r.unwrap_or_else(|e| {
            eprintln!("lucarne : glisser vers une application : {e}");
            false
        })
    }
}

/// Des fichiers, prêts à coller dans une messagerie ou un dossier.
pub fn copy_files(v: &[PathBuf]) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set().file_list(v))
        .map_err(|e| e.to_string())
}

// ---------- texte d'une image ----------
/// Le lecteur de Windows, dans les langues installées. Tout se passe sur ce PC.
pub fn read_text(i: &DynamicImage) -> Result<String, String> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "Il manque la lecture d'images de Windows. Ajoute ta langue dans Paramètres, Heure et langue")?;
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600);
    let g = crate::shelf::legible(i, max.min(4000));
    let run = || -> R<String> {
        let w = DataWriter::new()?;
        w.WriteBytes(g.as_raw())?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(
            &w.DetachBuffer()?,
            BitmapPixelFormat::Gray8,
            g.width() as i32,
            g.height() as i32,
        )?;
        let r = engine.RecognizeAsync(&b)?.join()?;
        let v: Vec<HSTRING> = r.Lines()?.into_iter().map(|l| l.Text()).collect::<R<_>>()?;
        Ok(v.iter()
            .map(|l| l.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n"))
    };
    run().map_err(|e| format!("Windows n'a pas su lire cette image : {}", e.message()))
}
