//! La feuille où se voit la barre sous Windows.
//!
//! Rendre une fenêtre OpenGL transparente dépend du pilote graphique : certains la rendent opaque, d'autres le font dès
//! qu'elle a la taille de l'écran, et tout ce qui devait être transparent devient noir. On ne lui demande donc plus rien :
//! egui peint dans une image à part, avec sa transparence, et Windows la compose lui-même (`UpdateLayeredWindow`).
//! La fenêtre d'egui reste dessous, invisible : elle ne sert plus qu'à recevoir la souris et le clavier.
use super::win::{bar, hw};
use eframe::glow::{self, HasContext};
use egui_glow::CallbackFn;
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use windows::{
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

/// Place de l'ombre autour d'un îlot, en points.
const SHADE: f32 = 48.0;
type Area = [i32; 4]; // gauche, haut, droite, bas
static LIVE: AtomicBool = AtomicBool::new(false);
thread_local! { static SHEET: RefCell<Sheet> = RefCell::default(); }

#[derive(Default)]
struct Sheet {
    off: bool,
    fbo: Option<(glow::Framebuffer, glow::Renderbuffer, [i32; 2])>,
    page: Option<Page>,
    last: Vec<Area>,
    read: Vec<u8>,
}
/// La fenêtre affichée et son image, partagée avec Windows. `at` : où elle a été posée.
struct Page {
    win: HWND,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: [i32; 2],
    at: Option<(i32, i32)>,
}

/// Vrai quand la feuille montre la barre : ce qui entoure un îlot est alors vraiment transparent.
pub fn live() -> bool {
    LIVE.load(Relaxed)
}
fn callback(
    r: egui::Rect,
    f: impl Fn(&glow::Context, [i32; 2]) + Send + Sync + 'static,
) -> egui::PaintCallback {
    egui::PaintCallback {
        rect: r,
        callback: Arc::new(CallbackFn::new(move |i, p| {
            f(p.gl(), i.screen_size_px.map(|v| v as i32))
        })),
    }
}
/// À appeler avant de dessiner quoi que ce soit : tout ce qui suit va dans l'image.
pub fn open(ui: &egui::Ui) {
    let r = ui.ctx().viewport_rect();
    ui.painter().with_clip_rect(r).add(callback(r, |gl, size| {
        SHEET.with_borrow_mut(|s| s.open(gl, size))
    }));
}
/// À appeler en dernier, avec les îlots : l'image passe à l'écran.
pub fn close(ctx: &egui::Context, islands: &[(egui::Rect, f32)]) {
    let (r, k) = (ctx.viewport_rect(), ctx.pixels_per_point());
    let v: Vec<Area> = islands
        .iter()
        .map(|(r, _)| {
            let r = r.expand(SHADE) * k;
            [
                r.left().floor() as i32,
                r.top().floor() as i32,
                r.right().ceil() as i32,
                r.bottom().ceil() as i32,
            ]
        })
        .collect();
    let c = ctx.clone();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Debug,
        egui::Id::unique("feuille"),
    ))
    .with_clip_rect(r)
    .add(callback(r, move |gl, size| {
        let first = !live();
        SHEET.with_borrow_mut(|s| s.close(gl, size, &v));
        if first && live() {
            c.request_repaint()
        }
    }));
}

fn join(a: Option<Area>, b: Area) -> Option<Area> {
    Some(a.map_or(b, |a| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    }))
}
fn clip(a: &Area, [w, h]: [i32; 2]) -> Option<Area> {
    let r = [a[0].max(0), a[1].max(0), a[2].min(w), a[3].min(h)];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

impl Sheet {
    fn open(&mut self, gl: &glow::Context, size: [i32; 2]) {
        if self.off {
            return;
        }
        unsafe {
            if self.fbo.is_none_or(|f| f.2 != size) {
                if let Some((f, r, _)) = self.fbo.take() {
                    gl.delete_framebuffer(f);
                    gl.delete_renderbuffer(r);
                }
                let new = (gl.version().major >= 3
                    || gl
                        .supported_extensions()
                        .contains("GL_ARB_framebuffer_object"))
                .then(|| {
                    gl.create_framebuffer()
                        .ok()
                        .zip(gl.create_renderbuffer().ok())
                })
                .flatten();
                let Some((f, r)) = new else {
                    return self.give_up("pas d'image à part");
                };
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(r));
                gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, size[0], size[1]);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::RENDERBUFFER,
                    Some(r),
                );
                gl.bind_renderbuffer(glow::RENDERBUFFER, None);
                self.fbo = Some((f, r, size));
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                    return self.give_up("image à part incomplète");
                }
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, self.fbo.map(|f| f.0));
            gl.disable(glow::SCISSOR_TEST);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }
    fn close(&mut self, gl: &glow::Context, size: [i32; 2], islands: &[Area]) {
        if self.off || self.fbo.is_none_or(|f| f.2 != size) {
            return;
        }
        let fresh = self.page.as_ref().is_none_or(|p| p.size != size);
        if fresh {
            let win = self.page.take().map(|p| p.leave());
            match Page::new(win, size) {
                Ok(p) => self.page = Some(p),
                Err(e) => {
                    unsafe { gl.bind_framebuffer(glow::FRAMEBUFFER, None) }
                    return self.give_up(&e);
                }
            }
            self.last.clear();
        }
        let p = self.page.as_mut().unwrap();
        let now: Vec<Area> = islands.iter().filter_map(|a| clip(a, size)).collect();
        let mut dirty = None;
        // Là où un îlot était, il faut aussi effacer.
        for r in now
            .iter()
            .chain(self.last.iter().filter(|r| !now.contains(r)))
        {
            let (w, h) = ((r[2] - r[0]) as usize, (r[3] - r[1]) as usize);
            self.read.resize(w * h * 4, 0);
            // L'image de Windows commence par le bas, comme celle d'OpenGL.
            unsafe {
                gl.read_pixels(
                    r[0],
                    size[1] - r[3],
                    w as i32,
                    h as i32,
                    glow::BGRA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut self.read)),
                )
            }
            let mut touched = false;
            for (y, row) in self.read.chunks_exact(w * 4).enumerate() {
                let at = ((size[1] - r[3]) as usize + y) * size[0] as usize * 4 + r[0] as usize * 4;
                let to = unsafe { std::slice::from_raw_parts_mut(p.bits.add(at), w * 4) };
                if to != row {
                    to.copy_from_slice(row);
                    touched = true
                }
            }
            // Un îlot immobile n'est pas renvoyé à Windows.
            if touched {
                dirty = join(dirty, *r)
            }
        }
        self.last = now;
        unsafe { gl.bind_framebuffer(glow::FRAMEBUFFER, None) }
        match p.show(dirty) {
            Ok(()) => LIVE.store(true, Relaxed),
            Err(e) => self.give_up(&e),
        }
    }
    /// Plus de feuille : la fenêtre d'egui se montre elle-même, comme avant, mais découpée au ras des îlots, sans rien de noir autour.
    fn give_up(&mut self, why: &str) {
        eprintln!("lucarne : barre sans ombre, {why}");
        self.off = true;
        LIVE.store(false, Relaxed);
        if let Some(p) = self.page.take() {
            unsafe {
                let _ = DestroyWindow(p.leave());
            }
        }
        unsafe {
            let h = hw(bar());
            SetWindowLongPtrW(
                h,
                GWL_EXSTYLE,
                GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize),
            );
        }
    }
}
impl Page {
    fn new(win: Option<HWND>, size: [i32; 2]) -> Result<Page, String> {
        let e = |e: windows::core::Error| e.message().to_string();
        unsafe {
            // Au-dessus de la fenêtre d'egui, qui la possède ; la souris passe au travers.
            let win = match win {
                Some(w) => w,
                None => {
                    let m = GetModuleHandleW(None).map_err(e)?;
                    let c = WNDCLASSW {
                        lpfnWndProc: Some(plain),
                        hInstance: m.into(),
                        lpszClassName: w!("LucarneFeuille"),
                        ..Default::default()
                    };
                    RegisterClassW(&c);
                    CreateWindowExW(
                        WS_EX_LAYERED
                            | WS_EX_TRANSPARENT
                            | WS_EX_TOPMOST
                            | WS_EX_TOOLWINDOW
                            | WS_EX_NOACTIVATE,
                        w!("LucarneFeuille"),
                        w!(""),
                        WS_POPUP,
                        0,
                        0,
                        size[0],
                        size[1],
                        Some(hw(bar())),
                        None,
                        Some(m.into()),
                        None,
                    )
                    .map_err(e)?
                }
            };
            super::win::polite(win);
            super::win::sheet_born(win);
            let i = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size[0],
                    biHeight: size[1],
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &i, DIB_RGB_COLORS, &mut bits, None, 0);
            let (Ok(bmp), false) = (bmp, bits.is_null()) else {
                let _ = DeleteDC(dc);
                let _ = DestroyWindow(win);
                return Err("image refusée par Windows".into());
            };
            let old = SelectObject(dc, bmp.into());
            Ok(Page {
                win,
                dc,
                bmp,
                old,
                bits: bits.cast(),
                size,
                at: None,
            })
        }
    }
    /// Rend l'image et garde la fenêtre.
    fn leave(self) -> HWND {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
        self.win
    }
    fn show(&mut self, dirty: Option<Area>) -> Result<(), String> {
        unsafe {
            let host = hw(bar());
            let mut p = POINT::default();
            let _ = ClientToScreen(host, &mut p);
            let moved = self.at != Some((p.x, p.y));
            if moved || dirty.is_some() {
                let d = dirty
                    .map(|d| RECT {
                        left: d[0],
                        top: d[1],
                        right: d[2],
                        bottom: d[3],
                    })
                    .filter(|_| !moved);
                let (size, from) = (
                    SIZE {
                        cx: self.size[0],
                        cy: self.size[1],
                    },
                    POINT::default(),
                );
                // Les couleurs d'egui sont déjà multipliées par leur transparence, comme Windows les attend.
                let mix = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let i = UPDATELAYEREDWINDOWINFO {
                    cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    pptDst: &p,
                    psize: &size,
                    hdcSrc: self.dc,
                    pptSrc: &from,
                    pblend: &mix,
                    dwFlags: ULW_ALPHA,
                    prcDirty: d.as_ref().map_or(std::ptr::null(), |d| d),
                    ..Default::default()
                };
                if !UpdateLayeredWindowIndirect(self.win, &i).as_bool() {
                    return Err(format!(
                        "composition refusée par Windows ({})",
                        windows::core::Error::from_thread().message()
                    ));
                }
                if self.at.is_none() {
                    let _ = ShowWindow(self.win, SW_SHOWNOACTIVATE);
                }
                self.at = Some((p.x, p.y));
            }
            // La fenêtre d'egui s'efface : un deux cent cinquante-cinquième, assez pour recevoir la souris. winit peut retirer ce style.
            let ex = GetWindowLongPtrW(host, GWL_EXSTYLE);
            if !host.is_invalid() && ex as u32 & WS_EX_LAYERED.0 == 0 {
                SetWindowLongPtrW(host, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
                SetLayeredWindowAttributes(host, COLORREF(0), 1, LWA_ALPHA)
                    .map_err(|e| e.message().to_string())?;
            }
        }
        Ok(())
    }
}
unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Un panneau ouvert sur un écran 4K, envoyé vingt fois à Windows.
    #[test]
    fn envoi_a_windows() {
        let mut p = Page::new(None, [3841, 2160]).unwrap();
        p.show(None).unwrap();
        let t = std::time::Instant::now();
        for i in 0..20 {
            unsafe { *p.bits.add(i * 4 + 3) = 200 }
            p.show(Some([1400, 0, 2500, 700])).unwrap()
        }
        let one = t.elapsed() / 20;
        println!("envoi d'un panneau : {one:?}");
        assert!(one.as_millis() < 16, "{one:?}");
        unsafe {
            let _ = DestroyWindow(p.leave());
        }
    }
    /// Un code à l'écran : la fenêtre qui reçoit l'image sort des partages, même créée après lui.
    #[test]
    fn cachee_aux_partages() {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowDisplayAffinity;
        let how = |h: HWND| {
            let mut n = 0;
            unsafe { GetWindowDisplayAffinity(h, &mut n) }.unwrap();
            n
        };
        crate::sys::win::secret(true);
        let mut p = Page::new(None, [400, 300]).unwrap();
        p.show(None).unwrap();
        let h = p.leave();
        assert_eq!(how(h), 0x11, "WDA_EXCLUDEFROMCAPTURE");
        crate::sys::win::secret(false);
        assert_eq!(how(h), 0);
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    #[test]
    fn zones() {
        assert_eq!(clip(&[-5, -5, 20, 30], [10, 40]), Some([0, 0, 10, 30]));
        assert_eq!(clip(&[12, 0, 20, 30], [10, 40]), None);
        assert_eq!(
            join(join(None, [1, 2, 3, 4]), [0, 3, 2, 9]),
            Some([0, 2, 3, 9])
        );
    }
}
