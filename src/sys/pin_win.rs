//! Images épinglées sous Windows : une fenêtre flottante transparente (`UpdateLayeredWindow`) par image,
//! sans jamais prendre la main sur la fenêtre active.
use super::win::{bar, cover, hw, polite};
use crate::{
    config::Config,
    pin::{Pin, birth_rect, close_rect, drag_rect, fly_rect, initial_rect, zoom_rect},
    state::S,
    ui::{self, Motion},
};
use std::{
    cell::RefCell,
    ptr::null_mut,
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
    time::Instant,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_HOTKEY: u32 = 0x0312;
/// Identifiant du raccourci Échap, seulement après un clic sur l'image.
const ESC_HOTKEY: i32 = 0x4C45;
static ARMED: AtomicIsize = AtomicIsize::new(0);
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture, TME_LEAVE,
                TRACKMOUSEEVENT, TrackMouseEvent, UnregisterHotKey, VK_ESCAPE,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

thread_local! { static HOST: RefCell<PinHost> = RefCell::default(); }

#[derive(Default)]
struct PinHost {
    s: Option<S>,
    rev: u64,
    items: Vec<WinPin>,
    failed: Vec<u64>,
}

struct WinPin {
    pin: Pin,
    rect: egui::Rect,
    dest: egui::Rect,
    from: Option<egui::Rect>,
    born: Instant,
    flying: bool,
    fade: bool,
    mon: [f32; 4], // x, y, w, h logiques de l'écran qui porte l'image
    dpi: f32,
    win: HWND,
    dc: HDC,
    bmp: Option<HBITMAP>,
    old: Option<HGDIOBJ>,
    bits: *mut u8,
    dib: [i32; 2],
    hovered: bool,
    hover_close: bool,
    dragging: bool,
    drag_cursor: POINT,
    drag_origin: egui::Pos2,
    closing: bool,
}

/// Synchronise les fenêtres épinglées avec l'état partagé.
pub fn sync(s: &S) {
    let (rev, pins) = {
        let d = s.get();
        (d.pins_rev, d.pins.clone())
    };
    let mut gone = Vec::new();
    let mut lost = Vec::new();
    HOST.with_borrow_mut(|h| {
        if h.s
            .as_ref()
            .is_none_or(|old| !std::sync::Arc::ptr_eq(old, s))
        {
            h.s = Some(s.clone());
        }
        if h.rev == rev && h.items.len() + h.failed.len() == pins.len() {
            return;
        }
        h.rev = rev;
        h.failed.retain(|id| pins.iter().any(|p| p.id == *id));
        for i in (0..h.items.len()).rev() {
            if h.items[i].closing || !pins.iter().any(|p| p.id == h.items[i].pin.id) {
                gone.push(h.items.remove(i));
            }
        }
        let still = h.s.as_ref().is_some_and(|s| s.get().still);
        for (idx, p) in pins.into_iter().enumerate() {
            let id = p.id;
            if !h.items.iter().any(|w| w.pin.id == id) && !h.failed.contains(&id) {
                match WinPin::create(p, idx, still) {
                    Ok(w) => h.items.push(w),
                    Err(_) => {
                        h.failed.push(id);
                        lost.push(id);
                    }
                }
            }
        }
    });
    // DestroyWindow peut renvoyer WM_CAPTURECHANGED : hors de l'emprunt.
    for w in gone {
        w.destroy();
    }
    if !lost.is_empty() {
        for id in lost {
            s.unpin(id);
        }
        s.toast("L'image n'a pas pu rester à l'écran");
    }
}

/// Ferme toutes les fenêtres épinglées à l'arrêt de Lucarne.
pub fn clear() {
    let gone: Vec<_> = HOST.with_borrow_mut(|h| {
        h.s = None;
        h.rev = 0;
        h.failed.clear();
        h.items.drain(..).collect()
    });
    for w in gone {
        w.destroy();
    }
    disarm(HWND::default());
}

/// Met à jour la protection contre les partages d'écran sur toutes les fenêtres épinglées.
pub fn veil() {
    HOST.with_borrow(|h| {
        for w in &h.items {
            cover(w.win);
        }
    });
}

fn monitor_rect(near: HWND, dpi: f32) -> [f32; 4] {
    unsafe {
        let m = MonitorFromWindow(near, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            let r = mi.rcMonitor;
            return [
                r.left as f32 / dpi,
                r.top as f32 / dpi,
                ((r.right - r.left) as f32 / dpi).max(320.0),
                ((r.bottom - r.top) as f32 / dpi).max(240.0),
            ];
        }
        [
            0.0,
            0.0,
            (GetSystemMetrics(SM_CXSCREEN) as f32 / dpi).max(320.0),
            (GetSystemMetrics(SM_CYSCREEN) as f32 / dpi).max(240.0),
        ]
    }
}

impl WinPin {
    fn create(pin: Pin, index: usize, still: bool) -> Result<Self, String> {
        let e = |e: windows::core::Error| e.message().to_string();
        unsafe {
            let m = GetModuleHandleW(None).map_err(e)?;
            let cls = w!("LucarneEpingle");
            let wc = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(wndproc),
                hInstance: m.into(),
                lpszClassName: cls,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let win = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(m.into()),
                None,
            )
            .map_err(e)?;
            polite(win);
            cover(win);
            let host_hwnd = hw(bar());
            let ref_win = if host_hwnd.is_invalid() {
                win
            } else {
                host_hwnd
            };
            // Même échelle que `ui_origin` : le DPI de la barre, pas celui de l'écran principal.
            let dpi = (GetDpiForWindow(ref_win).max(96) as f32) / 96.0;
            let mon = monitor_rect(ref_win, dpi);
            let local = initial_rect(pin.orig, [mon[2], mon[3]], index);
            let dest = local.translate(egui::vec2(mon[0], mon[1]));
            ui::set_pace(Config::pace(still));
            let off = still || ui::pace().kind == Motion::Off;
            let from = (!off).then(|| pin.from).flatten().map(|[x, y, w, h]| {
                let local_from =
                    egui::Rect::from_min_size(egui::pos2(x - mon[0], y - mon[1]), egui::vec2(w, h));
                birth_rect(local_from, local, [mon[2], mon[3]])
                    .translate(egui::vec2(mon[0], mon[1]))
            });
            let flying = from.is_some();
            let fade = !off && from.is_none();
            let rect = from.unwrap_or(dest);
            let dc = CreateCompatibleDC(None);
            let mut item = WinPin {
                pin,
                rect,
                dest,
                from,
                born: Instant::now(),
                flying,
                fade,
                mon,
                dpi,
                win,
                dc,
                bmp: None,
                old: None,
                bits: null_mut(),
                dib: [0, 0],
                hovered: false,
                hover_close: false,
                dragging: false,
                drag_cursor: POINT::default(),
                drag_origin: rect.min,
                closing: false,
            };
            if let Err(err) = item.render(true) {
                item.destroy();
                return Err(err);
            }
            if item.flying || item.fade {
                let _ = SetTimer(Some(item.win), 1, 16, None);
            }
            Ok(item)
        }
    }

    fn destroy(mut self) {
        unsafe {
            if let (Some(old), Some(bmp)) = (self.old.take(), self.bmp.take()) {
                SelectObject(self.dc, old);
                let _ = DeleteObject(bmp.into());
            }
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
            if !self.win.is_invalid() {
                disarm(self.win);
                let _ = KillTimer(Some(self.win), 1);
                let _ = DestroyWindow(self.win);
            }
        }
    }

    fn ensure_dib(&mut self, w: i32, h: i32) -> Result<(), String> {
        if self.dib == [w, h] && !self.bits.is_null() {
            return Ok(());
        }
        unsafe {
            if let (Some(old), Some(bmp)) = (self.old.take(), self.bmp.take()) {
                SelectObject(self.dc, old);
                let _ = DeleteObject(bmp.into());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let bmp = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|_| "image refusée par Windows".to_owned())?;
            if bits.is_null() {
                let _ = DeleteObject(bmp.into());
                return Err("image refusée par Windows".into());
            }
            self.old = Some(SelectObject(self.dc, bmp.into()));
            self.bmp = Some(bmp);
            self.bits = bits.cast();
            self.dib = [w, h];
        }
        Ok(())
    }

    fn tick(&mut self) {
        let span = if self.flying { 0.28 } else { 0.18 };
        let k = (self.born.elapsed().as_secs_f32() * ui::pace().speed / span).clamp(0.0, 1.0);
        if self.flying {
            if let Some(from) = self.from {
                self.rect = fly_rect(from, self.dest, k);
            }
            if k >= 1.0 {
                self.flying = false;
                self.from = None;
                self.rect = self.dest;
            }
        }
        if self.fade && k >= 1.0 {
            self.fade = false;
        }
        if !self.flying && !self.fade {
            unsafe {
                let _ = KillTimer(Some(self.win), 1);
            }
        }
        let _ = self.render(false);
    }

    fn alpha(&self) -> u8 {
        if self.flying || !self.fade {
            return 255;
        }
        let k = (self.born.elapsed().as_secs_f32() * ui::pace().speed / 0.18).clamp(0.0, 1.0);
        (ui::ease(k) * 255.0).round() as u8
    }

    fn render(&mut self, first: bool) -> Result<(), String> {
        let w = (self.rect.width() * self.dpi).round().max(1.0) as i32;
        let h = (self.rect.height() * self.dpi).round().max(1.0) as i32;
        self.ensure_dib(w, h)?;
        self.paint_pixels(w, h);
        let dst = POINT {
            x: (self.rect.left() * self.dpi).round() as i32,
            y: (self.rect.top() * self.dpi).round() as i32,
        };
        let size = SIZE { cx: w, cy: h };
        let src = POINT::default();
        let mix = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: self.alpha(),
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            pptDst: &dst,
            psize: &size,
            hdcSrc: self.dc,
            pptSrc: &src,
            pblend: &mix,
            dwFlags: ULW_ALPHA,
            ..Default::default()
        };
        unsafe {
            if !UpdateLayeredWindowIndirect(self.win, &info).as_bool() {
                return Err("composition refusée par Windows".into());
            }
            if first {
                let _ = ShowWindow(self.win, SW_SHOWNOACTIVATE);
            }
        }
        Ok(())
    }

    fn paint_pixels(&self, w: i32, h: i32) {
        let (wu, hu) = (w as usize, h as usize);
        let (sw, sh) = (self.pin.image.width(), self.pin.image.height());
        let px = self.pin.image.pixels();
        let rad = crate::pin::RADIUS * self.dpi;
        let local_r = egui::Rect::from_min_size(egui::Pos2::ZERO, self.rect.size());
        let cr = close_rect(local_r);
        let cx = cr.center().x * self.dpi;
        let cy = cr.center().y * self.dpi;
        let cr_rad = cr.width() * 0.5 * self.dpi;
        let arm = 6.5 * self.dpi;
        let thick = 1.8 * self.dpi;

        let buf = unsafe { std::slice::from_raw_parts_mut(self.bits, wu * hu * 4) };
        for y in 0..hu {
            let fy = y as f32 + 0.5;
            let sy = ((fy / h as f32) * sh as f32 - 0.5).clamp(0.0, (sh.saturating_sub(1)) as f32);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(sh.saturating_sub(1));
            let ty = sy - y0 as f32;

            // DIB bottom-up : la ligne 0 de l'image est en bas du tampon.
            let dst_row = &mut buf[(hu - 1 - y) * wu * 4..(hu - y) * wu * 4];
            let dy_corner = (rad - fy).max(fy - (h as f32 - rad)).max(0.0);

            for x in 0..wu {
                let fx = x as f32 + 0.5;
                let dx_corner = (rad - fx).max(fx - (w as f32 - rad)).max(0.0);
                let corner_a = if dx_corner > 0.0 && dy_corner > 0.0 {
                    (0.5 - (dx_corner.hypot(dy_corner) - rad)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if corner_a <= 0.0 {
                    dst_row[x * 4..x * 4 + 4].fill(0);
                    continue;
                }

                let sx =
                    ((fx / w as f32) * sw as f32 - 0.5).clamp(0.0, (sw.saturating_sub(1)) as f32);
                let x0 = sx.floor() as usize;
                let x1 = (x0 + 1).min(sw.saturating_sub(1));
                let tx = sx - x0 as f32;

                let c00 = px[y0 * sw + x0];
                let c10 = px[y0 * sw + x1];
                let c01 = px[y1 * sw + x0];
                let c11 = px[y1 * sw + x1];
                let lerp_ch = |a: u8, b: u8, c: u8, d: u8| -> f32 {
                    let top = a as f32 + (b as f32 - a as f32) * tx;
                    let bot = c as f32 + (d as f32 - c as f32) * tx;
                    top + (bot - top) * ty
                };
                // egui::Color32 est déjà prémultiplié : on applique seulement le masque de coin.
                let mut r = lerp_ch(c00.r(), c10.r(), c01.r(), c11.r()) * corner_a;
                let mut g = lerp_ch(c00.g(), c10.g(), c01.g(), c11.g()) * corner_a;
                let mut b = lerp_ch(c00.b(), c10.b(), c01.b(), c11.b()) * corner_a;
                let mut a = (lerp_ch(c00.a(), c10.a(), c01.a(), c11.a()) / 255.0) * corner_a;

                if self.hovered {
                    let d = (fx - cx).hypot(fy - cy);
                    let btn_a = (0.5 - (d - cr_rad)).clamp(0.0, 1.0);
                    if btn_a > 0.0 {
                        let (br, bg, bb, ba) = if self.hover_close {
                            (215.0, 62.0, 62.0, 0.94)
                        } else {
                            (18.0, 18.0, 22.0, 0.92)
                        };
                        let sa = btn_a * ba * corner_a;
                        r = br * sa + r * (1.0 - sa);
                        g = bg * sa + g * (1.0 - sa);
                        b = bb * sa + b * (1.0 - sa);
                        a = sa + a * (1.0 - sa);

                        let lx = (fx - cx).abs();
                        let ly = (fy - cy).abs();
                        if lx <= arm + 1.0 && ly <= arm + 1.0 {
                            let d1 = (lx - ly).abs() * std::f32::consts::FRAC_1_SQRT_2;
                            let xa = (0.5 - (d1 - thick * 0.5)).clamp(0.0, 1.0) * btn_a * corner_a;
                            if xa > 0.0 {
                                r = 255.0 * xa + r * (1.0 - xa);
                                g = 255.0 * xa + g * (1.0 - xa);
                                b = 255.0 * xa + b * (1.0 - xa);
                                a = xa + a * (1.0 - xa);
                            }
                        }
                    }
                }

                let au = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
                let clamp_pm = |v: f32| -> u8 { (v.clamp(0.0, 255.0).round() as u8).min(au) };
                dst_row[x * 4] = clamp_pm(b);
                dst_row[x * 4 + 1] = clamp_pm(g);
                dst_row[x * 4 + 2] = clamp_pm(r);
                dst_row[x * 4 + 3] = au;
            }
        }
    }

    fn close_hit(&self, l: LPARAM) -> bool {
        let x = (l.0 & 0xFFFF) as i16 as f32 / self.dpi;
        let y = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / self.dpi;
        let local = egui::Rect::from_min_size(egui::Pos2::ZERO, self.rect.size());
        close_rect(local).contains(egui::pos2(x, y))
    }
}

/// Échap après un clic sur l'image, sans voler le clavier de l'application devant.
fn arm(win: HWND) {
    unsafe {
        let old = ARMED.swap(win.0 as isize, Relaxed);
        if old != 0 && old != win.0 as isize {
            let _ = UnregisterHotKey(Some(hw(old)), ESC_HOTKEY);
        }
        let _ = RegisterHotKey(Some(win), ESC_HOTKEY, MOD_NOREPEAT, VK_ESCAPE.0 as u32);
    }
}
fn disarm(win: HWND) {
    let cur = ARMED.load(Relaxed);
    if cur == 0 {
        return;
    }
    if win.0 as isize != 0 && cur != win.0 as isize {
        return;
    }
    ARMED.store(0, Relaxed);
    unsafe {
        let _ = UnregisterHotKey(Some(hw(cur)), ESC_HOTKEY);
    }
}
fn busy(win: HWND) -> bool {
    HOST.with_borrow(|h| {
        h.items
            .iter()
            .find(|i| i.win == win)
            .is_some_and(|i| i.flying || i.fade)
    })
}

fn close_pin(win: HWND) {
    let mut id = None;
    let mut shared = None;
    HOST.with_borrow_mut(|h| {
        shared = h.s.clone();
        if let Some(w) = h.items.iter_mut().find(|w| w.win == win) {
            w.closing = true;
            id = Some(w.pin.id);
        }
    });
    disarm(win);
    unsafe {
        let _ = ShowWindow(win, SW_HIDE);
    }
    if let (Some(s), Some(id)) = (shared, id) {
        s.unpin(id);
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            HOST.with_borrow_mut(|host| {
                if let Some(item) = host.items.iter_mut().find(|i| i.win == h) {
                    item.tick();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            if !busy(h) {
                close_pin(h);
            }
            return LRESULT(0);
        }
        WM_HOTKEY if w.0 as i32 == ESC_HOTKEY => {
            if ARMED.load(Relaxed) == h.0 as isize && !busy(h) {
                close_pin(h);
            }
            return LRESULT(0);
        }
        WM_KEYDOWN if w.0 as u16 == VK_ESCAPE.0 => {
            if !busy(h) {
                close_pin(h);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let mut hit_close = false;
            let mut grab = false;
            HOST.with_borrow_mut(|host| {
                if let Some(item) = host.items.iter_mut().find(|i| i.win == h) {
                    if item.flying || item.fade {
                        return;
                    }
                    if item.close_hit(l) {
                        hit_close = true;
                    } else {
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        grab = true;
                        item.dragging = true;
                        item.drag_cursor = pt;
                        item.drag_origin = item.rect.min;
                    }
                }
            });
            // SetCapture peut renvoyer WM_CAPTURECHANGED tout de suite.
            if grab {
                unsafe {
                    SetCapture(h);
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                arm(h);
            }
            if hit_close {
                close_pin(h);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            HOST.with_borrow_mut(|host| {
                if let Some(item) = host.items.iter_mut().find(|i| i.win == h) {
                    if item.flying {
                        return;
                    }
                    if item.dragging {
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        let delta = egui::vec2(
                            (pt.x - item.drag_cursor.x) as f32 / item.dpi,
                            (pt.y - item.drag_cursor.y) as f32 / item.dpi,
                        );
                        let origin_rect =
                            egui::Rect::from_min_size(item.drag_origin, item.rect.size());
                        let moved = drag_rect(
                            origin_rect.translate(egui::vec2(-item.mon[0], -item.mon[1])),
                            delta,
                            [item.mon[2], item.mon[3]],
                        );
                        item.rect = moved.translate(egui::vec2(item.mon[0], item.mon[1]));
                        unsafe {
                            let _ = SetWindowPos(
                                h,
                                None,
                                (item.rect.left() * item.dpi).round() as i32,
                                (item.rect.top() * item.dpi).round() as i32,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                            );
                        }
                    } else {
                        if !item.hovered {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: h,
                                dwHoverTime: 0,
                            };
                            unsafe {
                                let _ = TrackMouseEvent(&mut tme);
                            }
                        }
                        let hc = item.close_hit(l);
                        if !item.hovered || item.hover_close != hc {
                            item.hovered = true;
                            item.hover_close = hc;
                            let _ = item.render(false);
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let mut release = false;
            HOST.with_borrow_mut(|host| {
                if let Some(item) = host.items.iter_mut().find(|i| i.win == h)
                    && item.dragging
                {
                    item.dragging = false;
                    release = true;
                }
            });
            // ReleaseCapture envoie WM_CAPTURECHANGED avant de rendre la main.
            if release {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            HOST.with(|cell| {
                if let Ok(mut host) = cell.try_borrow_mut()
                    && let Some(item) = host.items.iter_mut().find(|i| i.win == h)
                {
                    item.dragging = false;
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            HOST.with_borrow_mut(|host| {
                if let Some(item) = host.items.iter_mut().find(|i| i.win == h)
                    && (item.hovered || item.hover_close)
                {
                    item.hovered = false;
                    item.hover_close = false;
                    let _ = item.render(false);
                }
            });
            // Échap n'appartient à l'image que tant que la souris y reste : sinon il est rendu à l'application devant.
            disarm(h);
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((w.0 >> 16) as i16) as f32 / 120.0 * 50.0;
            HOST.with_borrow_mut(|host| {
                if let Some(item) = host.items.iter_mut().find(|i| i.win == h) {
                    if item.flying {
                        return;
                    }
                    let sx = (l.0 & 0xFFFF) as i16 as f32 / item.dpi - item.mon[0];
                    let sy = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / item.dpi - item.mon[1];
                    let local = item.rect.translate(egui::vec2(-item.mon[0], -item.mon[1]));
                    let zoomed = zoom_rect(
                        local,
                        item.pin.orig,
                        [item.mon[2], item.mon[3]],
                        delta,
                        egui::pos2(sx, sy),
                    );
                    item.rect = zoomed.translate(egui::vec2(item.mon[0], item.mon[1]));
                    let _ = item.render(false);
                }
            });
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE => {
            HOST.with_borrow_mut(|host| {
                for item in &mut host.items {
                    item.mon = monitor_rect(item.win, item.dpi);
                    let screen = [item.mon[2], item.mon[3]];
                    let at = egui::vec2(item.mon[0], item.mon[1]);
                    let hold = |r: egui::Rect| {
                        crate::pin::clamp_rect(r.translate(-at), screen).translate(at)
                    };
                    item.rect = hold(item.rect);
                    item.dest = hold(item.dest);
                    item.from = item.from.map(hold);
                    let _ = item.render(false);
                }
            });
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::state::Shared;
    use std::sync::Mutex;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowDisplayAffinity, IsWindowVisible, SendMessageW,
    };

    static LOCK: Mutex<()> = Mutex::new(());

    fn pump() {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }
    fn wait_idle() {
        let t = Instant::now();
        while t.elapsed() < std::time::Duration::from_millis(450) {
            pump();
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    }
    fn pin_hwnd() -> HWND {
        HOST.with_borrow(|h| h.items.first().map(|w| w.win).unwrap_or_default())
    }
    fn count_pins() -> usize {
        HOST.with_borrow(|h| h.items.len())
    }
    fn sample(id: u64) -> Pin {
        Pin {
            id,
            orig: [200, 150],
            image: std::sync::Arc::new(egui::ColorImage::filled([200, 150], egui::Color32::WHITE)),
            from: None,
            on: String::new(),
        }
    }
    fn show(s: &S, n: u64) {
        for id in 1..=n {
            s.pin(sample(id));
        }
        sync(s);
        wait_idle();
    }
    fn click(h: HWND, x: i32, y: i32) {
        let lp = LPARAM(((y as u32) << 16 | (x as u32 & 0xFFFF)) as isize);
        unsafe {
            SendMessageW(h, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(lp));
            SendMessageW(h, WM_LBUTTONUP, Some(WPARAM(0)), Some(lp));
        }
        pump();
    }

    #[test]
    fn epingle_fenetre() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        let s = Shared::demo();
        s.get().still = true;
        show(&s, 1);
        let h = pin_hwnd();
        assert!(!h.is_invalid() && unsafe { IsWindowVisible(h).as_bool() });
        let style = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32;
        assert_ne!(style & WS_EX_TOPMOST.0, 0, "toujours devant");
        assert_ne!(style & WS_EX_NOACTIVATE.0, 0, "sans voler le focus");
        clear();
        {
            // Deux `get()` dans la même ligne gardent le verrou et bloquent l'essai.
            let mut d = s.get();
            d.pins.clear();
            d.pins_rev = d.pins_rev.wrapping_add(1);
        }
        sync(&s);
        pump();
        assert!(pin_hwnd().is_invalid() || count_pins() == 0);
    }

    #[test]
    fn ferme_croix_double_echap() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        let s = Shared::demo();
        s.get().still = true;

        show(&s, 1);
        let h = pin_hwnd();
        assert!(!h.is_invalid());
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(h, &mut rc);
        }
        click(h, rc.right - 16, 16);
        sync(&s);
        pump();
        assert_eq!(s.get().pins.len(), 0, "croix");

        show(&s, 1);
        let h = pin_hwnd();
        unsafe {
            SendMessageW(h, WM_LBUTTONDBLCLK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
        sync(&s);
        pump();
        assert_eq!(s.get().pins.len(), 0, "double-clic");

        show(&s, 1);
        let h = pin_hwnd();
        unsafe {
            SendMessageW(
                h,
                WM_HOTKEY,
                Some(WPARAM(ESC_HOTKEY as usize)),
                Some(LPARAM(0)),
            );
        }
        pump();
        assert_eq!(s.get().pins.len(), 1, "Échap sans clic ne ferme pas");
        click(h, 40, 40);
        unsafe {
            SendMessageW(h, WM_MOUSELEAVE, Some(WPARAM(0)), Some(LPARAM(0)));
            SendMessageW(
                h,
                WM_HOTKEY,
                Some(WPARAM(ESC_HOTKEY as usize)),
                Some(LPARAM(0)),
            );
        }
        pump();
        assert_eq!(
            s.get().pins.len(),
            1,
            "Échap rendu dès que la souris quitte l'image"
        );
        // La touche part avant la file : le curseur réel peut quitter l'image et rendre Échap.
        unsafe {
            let lp = LPARAM((40u32 << 16 | 40) as isize);
            SendMessageW(h, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(lp));
            SendMessageW(h, WM_LBUTTONUP, Some(WPARAM(0)), Some(lp));
            SendMessageW(
                h,
                WM_HOTKEY,
                Some(WPARAM(ESC_HOTKEY as usize)),
                Some(LPARAM(0)),
            );
        }
        sync(&s);
        pump();
        assert_eq!(s.get().pins.len(), 0, "Échap après clic");
        clear();
    }

    #[test]
    fn cinquieme_remplace() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        let s = Shared::demo();
        s.get().still = true;
        show(&s, 5);
        assert_eq!(s.get().pins.len(), 4);
        assert_eq!(count_pins(), 4);
        assert_eq!(s.get().pins[0].id, 2);
        clear();
        s.get().pins.clear();
    }

    #[test]
    fn voile_et_sortie() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        let s = Shared::demo();
        s.get().still = true;
        super::super::win::secret(true);
        show(&s, 1);
        veil();
        let h = pin_hwnd();
        let mut how = 0u32;
        unsafe {
            GetWindowDisplayAffinity(h, &mut how).unwrap();
        }
        assert_eq!(how, 0x11, "WDA_EXCLUDEFROMCAPTURE");
        super::super::win::secret(false);
        veil();
        unsafe {
            GetWindowDisplayAffinity(h, &mut how).unwrap();
        }
        assert_eq!(how, 0);
        clear();
        pump();
        assert!(count_pins() == 0);
        let left = pin_hwnd();
        assert!(left.is_invalid() || !unsafe { IsWindowVisible(left).as_bool() });
    }
}
