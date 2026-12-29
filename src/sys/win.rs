//! Couche système Windows : fenêtres, raccourcis, audio, médias, radios, barre des tâches.
use super::{AGAIN, again, next_try};
use crate::{
    services::{detach, spawn},
    state::*,
    theme::Seed,
};
use chrono::{DateTime, Local};
use std::{
    collections::{HashMap, HashSet},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows::{
    Devices::Radios::{Radio, RadioKind, RadioState},
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler},
    Storage::Streams::DataReader,
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::*,
        },
        Storage::FileSystem::*,
        System::{
            Com::*, DataExchange::*, LibraryLoader::GetModuleHandleW, Power::*, Registry::*,
            Shutdown::LockWorkStation, Threading::*,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

const CLASS: PCWSTR = w!("LucarneHost");
const MSG: u32 = WM_APP + 7;
pub(super) static STATE: OnceLock<S> = OnceLock::new();
pub(super) static HWND_BAR: AtomicIsize = AtomicIsize::new(0);
static PREV: AtomicIsize = AtomicIsize::new(0);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static STOPPING: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);

pub fn stop_requested() -> bool {
    STOPPING.load(Relaxed)
}

/// Une sonnette : Windows la tire quand quelque chose change, et le fil qui l'attend dort le reste du temps.
pub(super) struct Bell(Mutex<bool>, Condvar);
impl Bell {
    pub(super) const fn new() -> Bell {
        Bell(Mutex::new(false), Condvar::new())
    }
    pub(super) fn ring(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.1.notify_all();
    }
    /// Vrai si elle a sonné avant `max`. Un coup donné pendant qu'on travaillait compte.
    pub(super) fn wait(&self, max: Duration) -> bool {
        let (mut g, _) = self
            .1
            .wait_timeout_while(self.0.lock().unwrap_or_else(|e| e.into_inner()), max, |x| {
                !*x
            })
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }
}
static STIR: Bell = Bell::new();
static CLIP: Bell = Bell::new();
static RADIOS: Bell = Bell::new();
static MEDIA: Bell = Bell::new();
static AWAKE: Bell = Bell::new();
pub(super) static SOUND: Bell = Bell::new();
pub(super) static NOTIFS: Bell = Bell::new();

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub(super) fn bar() -> isize {
    HWND_BAR.load(Relaxed)
}
pub(super) fn hw(v: isize) -> HWND {
    HWND(v as *mut _)
}

// ---------- instance unique et commandes ----------
pub fn send(cmd: &str) -> bool {
    // Au-delà de 1000 : une lettre du guide.
    let i = match (Cmd::ALL.iter().position(|c| c.0 == cmd), Cmd::parse(cmd)) {
        (Some(i), _) => i,
        (_, Some(Cmd::Do(c))) => 1000 + c as usize,
        _ => return false,
    };
    unsafe {
        FindWindowW(CLASS, None)
            .is_ok_and(|h| PostMessageW(Some(h), MSG, WPARAM(i), LPARAM(0)).is_ok())
    }
}
pub fn single(_: &S) -> bool {
    unsafe {
        // Le mutex vit autant que le processus.
        // Repartie après une erreur : l'ancienne met un instant à finir.
        for _ in 0..if again() > 0 { 100 } else { 1 } {
            let m = CreateMutexW(None, true, w!("Local\\LucarneUnique"));
            let taken = GetLastError() == ERROR_ALREADY_EXISTS;
            match m {
                Ok(_) if !taken => return true,
                Ok(h) => {
                    let _ = CloseHandle(h);
                }
                Err(_) => return false,
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }
}
/// Pas de veille tant qu'un agent IA travaille ; l'écran, lui, peut s'éteindre. La demande tient au fil qui l'appelle.
pub fn stay(on: bool) -> bool {
    let want = if on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe { SetThreadExecutionState(want).0 != 0 && on }
}
fn push(c: Cmd) {
    if let Some(s) = STATE.get() {
        s.order(c)
    }
}
unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == MSG {
        if let Some(c) = w.0.checked_sub(1000).and_then(|c| char::from_u32(c as u32)) {
            push(Cmd::Do(c))
        } else if let Some(c) = Cmd::ALL.get(w.0) {
            push(c.1.clone())
        }
        return LRESULT(0);
    }
    match m {
        WM_CLIPBOARDUPDATE => CLIP.ring(),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION if w.0 == 0 => {}
        WM_ENDSESSION | WM_CLOSE | WM_DESTROY => {
            stop();
            push(Cmd::Quit);
        }
        // Batterie, secteur, réveil : la lecture du son s'en charge avec le reste.
        WM_POWERBROADCAST => {
            SOUND.ring();
            if w.0 as u32 == PBT_APMRESUMEAUTOMATIC {
                RADIOS.ring()
            }
        }
        WM_WTSSESSION_CHANGE => {
            if let Some(s) = STATE.get()
                && let Some(on) = match w.0 as u32 {
                    WTS_SESSION_LOCK => Some(true),
                    WTS_SESSION_UNLOCK => Some(false),
                    _ => None,
                }
            {
                s.update(|d| d.lock(on))
            }
        }
        // Une fenêtre demande qu'on la regarde : son icône clignoterait dans la barre des tâches.
        m if m == CALLS.load(Relaxed) && w.0 as u32 == HSHELL_REDRAW | HSHELL_HIGHBIT => {
            let top = unsafe { GetAncestor(hw(l.0), GA_ROOTOWNER) };
            let new = top != unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) }
                && ASKING
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(top.0 as isize);
            if new {
                STIR.ring()
            }
        }
        // Écran branché, ou barre des tâches relancée : à revoir tout de suite.
        WM_DISPLAYCHANGE => {
            SCREENS.lock().unwrap_or_else(|e| e.into_inner()).clear();
            STIR.ring()
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Le message par lequel Windows raconte les fenêtres, et celles qui attendent un regard.
static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
const HSHELL_HIGHBIT: u32 = 0x8000;
static ASKING: std::sync::LazyLock<Mutex<std::collections::HashSet<isize>>> =
    std::sync::LazyLock::new(Default::default);

// ---------- raccourcis ----------
/// Touche muette : évite que Windows ouvre le menu Démarrer ou active la barre de menus.
pub(super) fn mask() {
    let k = |f| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0xE8),
                dwFlags: f,
                ..Default::default()
            },
        },
    };
    unsafe {
        SendInput(
            &[k(KEYBD_EVENT_FLAGS(0)), k(KEYEVENTF_KEYUP)],
            size_of::<INPUT>() as i32,
        );
    }
}
/// Bureau virtuel neuf : Windows n'offre pas d'autre voie publique que son raccourci, Win+Ctrl+D.
fn fresh_desktop() {
    let k = |v: VIRTUAL_KEY, f| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: v,
                dwFlags: f,
                ..Default::default()
            },
        },
    };
    let (dn, up, d) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP, VIRTUAL_KEY(0x44));
    unsafe {
        SendInput(
            &[
                k(VK_LWIN, dn),
                k(VK_CONTROL, dn),
                k(d, dn),
                k(d, up),
                k(VK_CONTROL, up),
                k(VK_LWIN, up),
            ],
            size_of::<INPUT>() as i32,
        );
    }
}
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    static WIN: AtomicBool = AtomicBool::new(false);
    static ALONE: AtomicBool = AtomicBool::new(false);
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let vk = VIRTUAL_KEY(k.vkCode as u16);
        let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if !k.flags.contains(LLKHF_INJECTED) {
            let alt = k.flags.contains(LLKHF_ALTDOWN) || w.0 as u32 == WM_SYSKEYDOWN;
            if vk == VK_LWIN || vk == VK_RWIN {
                if down {
                    // Le verrouillage a pu avaler le relâchement d'avant : si aucune n'était tenue, c'est un nouvel appui.
                    let fresh = ![VK_LWIN, VK_RWIN]
                        .iter()
                        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
                    if !WIN.swap(true, Relaxed) || fresh {
                        ALONE.store(true, Relaxed)
                    }
                } else {
                    WIN.store(false, Relaxed);
                    if ALONE.swap(false, Relaxed) {
                        mask();
                        push(Cmd::Launcher)
                    }
                }
            } else if down {
                ALONE.store(false, Relaxed);
                // Verrouiller avec Win+L, ou une demande d'administrateur, avale le relâchement : on regarde la vraie touche.
                if WIN.load(Relaxed)
                    && ![VK_LWIN, VK_RWIN]
                        .iter()
                        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
                {
                    WIN.store(false, Relaxed)
                }
                let c = if alt && vk == VK_SPACE {
                    Some(Cmd::Search)
                } else if WIN.load(Relaxed)
                    && vk == VK_V
                    && STATE.get().is_some_and(|s| s.get().cfg.clipboard)
                {
                    Some(Cmd::Clip)
                } else if WIN.load(Relaxed)
                    && vk == VK_RETURN
                    // Avec Ctrl, c'est le Narrateur.
                    && unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } >= 0
                {
                    Some(Cmd::Go)
                } else {
                    None
                };
                if let Some(c) = c {
                    mask();
                    push(c);
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}
fn keys() {
    unsafe {
        let Ok(m) = GetModuleHandleW(None) else {
            return;
        };
        let c = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: m.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&c);
        if let Ok(h) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(m.into()),
            None,
        ) {
            let _ = AddClipboardFormatListener(h);
            CALLS.store(RegisterWindowMessageW(w!("SHELLHOOK")), Relaxed);
            let _ = RegisterShellHookWindow(h);
            let _ = windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(
                h,
                windows::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION,
            );
            // GUID_BATTERY_PERCENTAGE_REMAINING : chaque pour cent, pas seulement les seuils.
            let _ = RegisterPowerSettingNotification(
                HANDLE(h.0),
                &windows::core::GUID::from_u128(0xa7ad8041_b45a_4cae_87a3_eecbb468a9e1),
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
        }
        if let Some(s) = STATE.get() {
            s.get().go_key = "Win+Entrée".into()
        }
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(m.into()), 0);
        // Filet de sécurité : si le hook est absent ou retiré par Windows, le raccourci officiel répond.
        let _ = RegisterHotKey(None, 1, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32);
        let mut msg = MSG_::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                mask();
                push(Cmd::Search)
            }
            DispatchMessageW(&msg);
        }
        if let Ok(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}
use windows::Win32::UI::WindowsAndMessaging::MSG as MSG_;
pub fn alt_space(_: bool) -> Result<(), String> {
    Ok(())
}
pub fn search_key() -> String {
    "Alt+Espace".into()
}
/// La fenêtre se voit à l'écran, mais aucun partage ni enregistrement ne la reçoit. Demande Windows 10 2004 ; avant, sans effet.
pub fn shield(f: &eframe::Frame, on: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    static NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if NOW.load(Relaxed) == on {
        return;
    }
    let Ok(RawWindowHandle::Win32(h)) = f.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    let how = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    unsafe {
        let _ = SetWindowDisplayAffinity(hw(h.hwnd.get()), how);
    }
    NOW.store(on, Relaxed)
}

// ---------- fenêtre de la barre ----------
pub fn host_window(f: &eframe::Frame, keep: (bool, bool), px: [f32; 2]) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(h)) = f.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    let h = h.hwnd.get();
    HWND_BAR.store(h, Relaxed);
    super::drag::accept(hw(h));
    polite(hw(h));
    static DONE: [AtomicIsize; 2] = [AtomicIsize::new(-1), AtomicIsize::new(-1)];
    reserve(h, &DONE[0], true, keep.0, px[0] as i32);
    // Windows ne donne qu'un bord par fenêtre : celui du haut passe par une fenêtre invisible, créée la première fois qu'il sert.
    if keep.1 && HWND_TOP_EDGE.load(Relaxed) == 0 {
        let t = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows::core::w!("STATIC"),
                windows::core::w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        };
        HWND_TOP_EDGE.store(t.map_or(0, |t| t.0 as isize), Relaxed)
    }
    let t = HWND_TOP_EDGE.load(Relaxed);
    if t != 0 {
        reserve(t, &DONE[1], false, keep.1, px[1] as i32)
    }
}
static HWND_TOP_EDGE: AtomicIsize = AtomicIsize::new(0);
/// Une fenêtre transparente grande comme l'écran passe pour un jeu : Windows couperait les notifications de tout le monde.
pub(super) fn polite(h: HWND) {
    static DONE: Mutex<Vec<isize>> = Mutex::new(vec![]);
    let mut d = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if !d.contains(&(h.0 as isize)) {
        d.push(h.0 as isize);
        unsafe {
            let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
        }
    }
}
/// Réserve une bande d'écran, comme la barre des tâches, ou la rend. Les fenêtres agrandies suivent aussitôt.
fn reserve(h: isize, done: &AtomicIsize, bottom: bool, keep: bool, px: i32) {
    let key = px as isize * 4 + keep as isize * 2 + bottom as isize;
    if done.swap(key, Relaxed) == key {
        return;
    }
    unsafe {
        let mut a = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hw(h),
            uCallbackMessage: WM_APP + 8,
            uEdge: if bottom { ABE_BOTTOM } else { ABE_TOP },
            ..Default::default()
        };
        if !keep {
            SHAppBarMessage(ABM_REMOVE, &mut a);
            return;
        }
        SHAppBarMessage(ABM_NEW, &mut a);
        let (w, hh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        a.rc = RECT {
            left: 0,
            top: if bottom { hh - px } else { 0 },
            right: w,
            bottom: if bottom { hh } else { px },
        };
        SHAppBarMessage(ABM_SETPOS, &mut a);
    }
}
/// Découpe au contour des îlots la fenêtre qui reçoit la souris. La marge laisse passer de l'un à l'autre sans rien perdre ;
/// si cette fenêtre doit se montrer elle-même, plus de marge : son pilote pourrait la rendre noire.
pub fn shape(v: &[(egui::Rect, f32)], ppp: f32) {
    static LAST: std::sync::Mutex<Vec<[i32; 5]>> = std::sync::Mutex::new(vec![]);
    let h = HWND_BAR.load(Relaxed);
    if h == 0 {
        return;
    }
    let m = if super::sheet::live() { 26.0 } else { 0.0 };
    let q: Vec<[i32; 5]> = v
        .iter()
        .map(|(r, c)| {
            let r = r.expand(m);
            [
                (r.left() * ppp).floor() as i32,
                (r.top() * ppp).floor() as i32,
                (r.right() * ppp).ceil() as i32 + 1,
                (r.bottom() * ppp).ceil() as i32 + 1,
                ((c + m) * 2.0 * ppp) as i32,
            ]
        })
        .collect();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last == q {
        return;
    }
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for [a, b, c, d, r] in &q {
            let x = CreateRoundRectRgn(*a, *b, *c, *d, *r, *r);
            CombineRgn(Some(all), Some(all), Some(x), RGN_OR);
            let _ = DeleteObject(x.into());
        }
        SetWindowRgn(hw(h), Some(all), true); // la région appartient désormais au système
    }
    *last = q;
}
pub fn grab_focus(on: bool) {
    unsafe {
        let me = hw(HWND_BAR.load(Relaxed));
        if on {
            let p = GetForegroundWindow();
            if p != me {
                PREV.store(p.0 as isize, Relaxed)
            }
            mask(); // autorise le changement de premier plan
            let _ = SetForegroundWindow(me);
        } else if GetForegroundWindow() == me {
            // Rend la main à la fenêtre précédente si rien d'autre ne l'a prise.
            let _ = SetForegroundWindow(hw(PREV.load(Relaxed)));
        }
    }
}
pub(super) fn taskbar(hide: bool) {
    if hide && STOPPING.load(Relaxed) {
        return;
    }
    if HIDDEN.swap(hide, Relaxed) == hide && !hide {
        return;
    }
    unsafe {
        let c = if hide { SW_HIDE } else { SW_SHOWNA };
        if let Some(h) = super::tray_win::real()
            && IsWindowVisible(h).as_bool() == hide
        {
            let _ = ShowWindow(h, c);
        }
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            let _ = ShowWindow(h, c);
            after = Some(h)
        }
    }
}
fn force_restore_taskbar() {
    HIDDEN.store(false, Relaxed);
    show_all()
}
/// La vraie barre des tâches, pas la nôtre.
pub(super) fn hw_real() -> Option<HWND> {
    super::tray_win::real()
}
/// Une Lucarne tourne-t-elle ?
pub(super) fn running() -> bool {
    unsafe {
        OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            w!("Local\\LucarneUnique"),
        )
        .map(|m| CloseHandle(m))
        .is_ok()
    }
}
/// Remontre la barre des tâches, sur tous les écrans.
pub(super) fn show_all() {
    unsafe {
        if let Some(h) = super::tray_win::real() {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            let _ = ShowWindow(h, SW_SHOWNA);
            after = Some(h)
        }
    }
}

pub fn start(s: &S) {
    let _ = STATE.set(s.clone());
    // Quoi qu'il arrive, la barre des tâches revient. Puis Lucarne repart, sauf si les erreurs s'enchaînent.
    let born = Instant::now();
    if again() > 0 {
        s.toast("Lucarne est repartie après une erreur")
    }
    crate::guard::install(move || {
        stop();
        if let Some(k) = next_try(again(), born.elapsed())
            && let Ok(exe) = std::env::current_exe()
        {
            let _ = Command::new(exe).env(AGAIN, k.to_string()).spawn();
        }
    });
    spawn("keys", keys);
    for (n, f) in [
        ("windows", win_loop as fn(&S)),
        ("status", super::sound_win::status_loop),
        ("bluetooth", super::headset::follow),
        ("spectre", |s| {
            crate::spectrum::run(s, super::sound_win::Listen::open)
        }),
        ("notifs", super::notif_win::notif_loop),
        ("radios", radio_loop),
        ("media", media_loop),
        ("clipboard", clip_loop),
    ] {
        let s = s.clone();
        spawn(n, move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            f(&s)
        });
    }
}
pub fn stop() {
    STOPPING.store(true, std::sync::atomic::Ordering::SeqCst);
    if STOPPED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    super::tray_win::tend(false);
    force_restore_taskbar();
    stay(false);
    unsafe {
        for h in [&HWND_BAR, &HWND_TOP_EDGE] {
            let mut a = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: hw(h.load(Relaxed)),
                ..Default::default()
            };
            SHAppBarMessage(ABM_REMOVE, &mut a);
        }
    }
}

// ---------- fenêtres ----------
unsafe extern "system" fn each(h: HWND, l: LPARAM) -> windows::core::BOOL {
    unsafe {
        let v = &mut *(l.0 as *mut Vec<HWND>);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let mut cloak = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut _ as *mut _, 4);
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if IsWindowVisible(h).as_bool()
            && cloak == 0
            && ex & WS_EX_TOOLWINDOW.0 == 0
            && (!owned || ex & WS_EX_APPWINDOW.0 != 0)
            && h.0 as isize != HWND_BAR.load(Relaxed)
            && GetWindowTextLengthW(h) > 0
        {
            v.push(h)
        }
    }
    true.into()
}
fn exe_of(h: HWND) -> (String, u32) {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    (exe_of_pid(pid), pid)
}
/// Ce thread passe après tout le reste, processeur et disque : personne n'attend ce qu'il fait.
pub fn calm() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}
pub fn exe_of_pid(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n)
            .is_ok();
        let _ = CloseHandle(p);
        if ok {
            String::from_utf16_lossy(&b[..n as usize])
        } else {
            String::new()
        }
    }
}
/// Windows prévient dès qu'une fenêtre s'ouvre, change ou passe devant, et quand la souris bouge : la barre suit tout de suite, et dort le reste du temps.
unsafe extern "system" fn stir(
    _: HWINEVENTHOOK,
    e: u32,
    h: HWND,
    what: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if what == OBJID_CURSOR.0 {
        return edge();
    }
    if e == EVENT_OBJECT_SHOW && what == OBJID_WINDOW.0 {
        BUBBLE.shown(h)
    }
    if e == EVENT_SYSTEM_CAPTURESTART
        || what == OBJID_WINDOW.0 && [EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW].contains(&e)
    {
        super::drag::born(h)
    }
    // Les boutons bougent sans cesse : seules les fenêtres entières comptent.
    if what != OBJID_WINDOW.0 || child != 0 || unsafe { GetAncestor(h, GA_ROOT) } != h {
        return;
    }
    STIR.ring();
}
/// La bulle de volume de Windows. L'encoche montre déjà le son : la bulle s'efface, si elle arrive avec un changement de volume.
pub(super) struct Bubble(Mutex<(Option<Instant>, Option<(Instant, isize)>)>);
pub(super) static BUBBLE: Bubble = Bubble(Mutex::new((None, None)));
impl Bubble {
    const NEAR: Duration = Duration::from_millis(400);
    fn hide(h: isize) {
        if STATE.get().is_some_and(|s| s.get().cfg.hide_taskbar) {
            unsafe {
                let _ = ShowWindowAsync(hw(h), SW_HIDE);
            }
        }
    }
    /// Le volume vient de changer. La bulle arrive avant ou après : les deux se retiennent.
    pub(super) fn volume(&self) {
        let mut b = self.0.lock().unwrap_or_else(|e| e.into_inner());
        b.0 = Some(Instant::now());
        let seen = b.1.take().filter(|w| w.0.elapsed() < Self::NEAR);
        drop(b);
        if let Some((_, h)) = seen {
            Self::hide(h)
        }
    }
    fn shown(&self, h: HWND) {
        let mut c = [0u16; 64];
        let mut r = RECT::default();
        unsafe {
            let n = GetClassNameW(h, &mut c).max(0) as usize;
            // La même fenêtre sert à Alt+Tab : elle est alors bien plus grande.
            if String::from_utf16_lossy(&c[..n]) != "XamlExplorerHostIslandWindow"
                || GetWindowRect(h, &mut r).is_err()
                || (r.right - r.left) * 3 > GetSystemMetrics(SM_CXSCREEN)
                || (r.bottom - r.top) * 6 > GetSystemMetrics(SM_CYSCREEN)
            {
                return;
            }
        }
        let mut b = self.0.lock().unwrap_or_else(|e| e.into_inner());
        b.1 = Some((Instant::now(), h.0 as isize));
        let ours = b.0.is_some_and(|t| t.elapsed() < Self::NEAR);
        drop(b);
        if ours {
            Self::hide(h.0 as isize)
        }
    }
}
fn stirs() {
    unsafe {
        for (a, b) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_NAMECHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let _ = SetWinEventHook(
                a,
                b,
                None,
                Some(stir),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
        }
        let mut msg = MSG_::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}
/// Un écran : sa place dans l'ensemble, son échelle, et s'il porte la barre.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Screen {
    id: isize,
    pub name: String,
    pub area: RECT,
    pub dpi: f32,
    pub main: bool,
}
static SCREENS: Mutex<Vec<Screen>> = Mutex::new(vec![]);
unsafe extern "system" fn monitor(
    h: HMONITOR,
    _: HDC,
    _: *mut RECT,
    l: LPARAM,
) -> windows::core::BOOL {
    unsafe {
        let mut i = MONITORINFOEXW {
            monitorInfo: MONITORINFO {
                cbSize: size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        if GetMonitorInfoW(h, (&raw mut i).cast()).as_bool() {
            let n = i
                .szDevice
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(i.szDevice.len());
            (*(l.0 as *mut Vec<Screen>)).push(Screen {
                id: h.0 as isize,
                name: String::from_utf16_lossy(&i.szDevice[..n]),
                area: i.monitorInfo.rcMonitor,
                dpi: x as f32 / 96.0,
                main: i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
    }
    true.into()
}
/// Les écrans branchés, celui de la barre en premier. Relus quand Windows annonce un changement.
pub(super) fn screens() -> Vec<Screen> {
    let mut g = SCREENS.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_empty() {
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(monitor),
                LPARAM(&mut *g as *mut Vec<Screen> as isize),
            );
        }
        g.sort_by_key(|s| !s.main);
    }
    g.clone()
}
/// Où est une fenêtre sur son écran, en points.
fn placed(r: &RECT, s: &Screen) -> [i32; 4] {
    [
        r.left - s.area.left,
        r.top - s.area.top,
        r.right - r.left,
        r.bottom - r.top,
    ]
    .map(|v| (v as f32 / s.dpi) as i32)
}
fn win_loop(s: &S) {
    spawn("fenetres", stirs);
    let mut exes: HashMap<isize, (String, u32)> = HashMap::new();
    let me = std::env::current_exe()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    loop {
        let mut v: Vec<HWND> = vec![];
        let fg = unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
            GetForegroundWindow()
        };
        // Un clic sur la barre lui donne la main avant que le panneau ne s'ouvre : la fenêtre d'avant se retient ici.
        if v.contains(&fg) && fg.0 as isize != HWND_BAR.load(Relaxed) {
            PREV.store(fg.0 as isize, Relaxed)
        }
        // Regardée ou fermée, elle ne demande plus rien.
        let asking = {
            let mut a = ASKING.lock().unwrap_or_else(|e| e.into_inner());
            // Une boîte de dialogue compte pour la fenêtre qui l'a ouverte.
            let seen = unsafe { GetAncestor(fg, GA_ROOTOWNER) }.0 as isize;
            a.retain(|i| {
                *i != fg.0 as isize && *i != seen && unsafe { IsWindow(Some(hw(*i))) }.as_bool()
            });
            a.clone()
        };
        let all = screens();
        let Some(main) = all.first().cloned() else {
            STIR.wait(Duration::from_secs(2));
            continue;
        };
        let (sw, sh) = (main.area.right, main.area.bottom);
        let (bt, bb) = {
            let g = s.get();
            (
                g.cfg.band(false) * g.cfg.zoom(),
                g.cfg.band(true) * g.cfg.zoom(),
            )
        };
        let (bt, bb) = ((bt * main.dpi) as i32, (bb * main.dpi) as i32);
        exes.retain(|k, _| v.iter().any(|h| h.0 as isize == *k));
        let list: Vec<Win> = v
            .into_iter()
            .map(|h| {
                let mut b = [0u16; 512];
                let len = unsafe { GetWindowTextW(h, &mut b) }.max(0) as usize;
                let id = h.0 as isize;
                let title = String::from_utf16_lossy(&b[..len]);
                let (mut app, pid) = exes.entry(id).or_insert_with(|| exe_of(h)).clone();
                // Nos outils partagent un seul exécutable : le titre les distingue.
                if app.eq_ignore_ascii_case(&me)
                    && let Some(t) = crate::tools::TITLES.iter().find(|t| t.1 == title)
                {
                    app = format!("lucarne-{}", t.0)
                }
                let mut r = RECT::default();
                let up = unsafe { GetWindowRect(h, &mut r).is_ok() && !IsIconic(h).as_bool() };
                let on = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }.0 as isize;
                let on = all.iter().find(|s| s.id == on).unwrap_or(&main);
                // Les bandes surveillées sont celles de l'écran qui porte la barre.
                let here = up && r.left < sw && r.right > 0;
                let fs = up
                    && r.left <= on.area.left
                    && r.top <= on.area.top
                    && r.right >= on.area.right
                    && r.bottom >= on.area.bottom
                    && !title.eq_ignore_ascii_case("Program Manager");
                Win {
                    id: id.to_string(),
                    title,
                    app,
                    active: h == fg,
                    pid,
                    top: here && r.top < bt && r.bottom > 0,
                    low: here && r.bottom > sh - bb && r.top < sh,
                    urgent: h != fg && asking.contains(&id),
                    desks: vec![],
                    bare: false,
                    fullscreen: fs,
                    area: up.then(|| placed(&r, on)),
                    out: on.name.clone(),
                }
            })
            .collect();
        s.update(|d| {
            let c = d.windows != list || d.screens.first() != Some(&main.name);
            d.windows = list;
            d.screens = vec![main.name.clone()];
            c
        });
        edge(); // la barre a pu changer de place sous une souris immobile
        // La barre des tâches se remontre à sa guise : on la range à chaque changement (sauf pendant l'arrêt).
        if STOPPING.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        let hide = s.get().cfg.hide_taskbar;
        if hide || HIDDEN.load(Relaxed) {
            taskbar(hide)
        }
        if hide {
            super::sentry::post()
        }
        super::tray_win::tend(hide);
        // Tout ne s'annonce pas : un coup d'œil de loin en loin.
        STIR.wait(Duration::from_secs(10));
        // Une fenêtre qu'on déplace prévient cent fois par seconde.
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Curseur collé au bord de l'écran de la barre : rappelle la barre cachée. Appelée à chaque mouvement de la souris.
fn edge() {
    // Deux fils passent ici : sans ce verrou, une place lue avant un mouvement pouvait s'écrire après lui et rester.
    static LAST: Mutex<u8> = Mutex::new(0);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = POINT::default();
    let (w, h) = unsafe {
        if GetCursorPos(&mut p).is_err() {
            return;
        }
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    };
    let x = p.x >= 0 && p.x < w;
    let e = [x && p.y == 0, x && p.y == h - 1];
    let k = e[0] as u8 | (e[1] as u8) << 1;
    if std::mem::replace(&mut *last, k) != k
        && let Some(s) = STATE.get()
    {
        s.update(|d| {
            d.edge = e;
            true
        })
    }
}

// ---------- réseau ----------
fn radios() -> Vec<Radio> {
    Radio::GetRadiosAsync()
        .and_then(|a| a.join())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}
fn radio_loop(s: &S) {
    let _ =
        NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(|_| {
            RADIOS.ring();
            Ok(())
        }));
    let mut n = 0u32;
    let mut r = vec![];
    loop {
        // Une radio branchée après coup ne s'annonce pas : on redemande la liste de temps en temps.
        if n % 5 == 0 {
            r = radios();
            for x in &r {
                let _ = x.StateChanged(&TypedEventHandler::new(|_, _| {
                    RADIOS.ring();
                    Ok(())
                }));
            }
        }
        n = n.wrapping_add(1);
        let on = |k: RadioKind| {
            r.iter()
                .find(|r| r.Kind() == Ok(k))
                .map(|r| r.State() == Ok(RadioState::On))
        };
        let name = NetworkInformation::GetInternetConnectionProfile()
            .and_then(|p| p.ProfileName())
            .map(|n| n.to_string_lossy())
            .unwrap_or_default();
        let (w, b) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
        s.update(|d| {
            let c = (d.status.wifi, d.status.bt, &d.status.net_name) != (w, b, &name);
            d.status.wifi = w;
            d.status.bt = b;
            d.status.net_name = name;
            c
        });
        RADIOS.wait(Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(150));
    }
}
fn set_radio(k: RadioKind, on: bool) -> Result<(), String> {
    let r = radios()
        .into_iter()
        .find(|r| r.Kind() == Ok(k))
        .ok_or("Radio absente")?;
    r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })
        .and_then(|a| a.join())
        .map(|_| ())
        .map_err(|e| e.message().to_string())
}

// ---------- médias ----------
fn manager() -> windows::core::Result<Manager> {
    Manager::RequestAsync()?.join()
}
/// Une vidéo démarre : la musique attend. Rend l'instant où revenir voir.
fn one_at_a_time(s: &S, m: &Manager, turns: &mut crate::turns::Turns) -> Option<Duration> {
    use crate::turns::{Order, Player};
    let all: Vec<_> = m.GetSessions().ok()?.into_iter().collect();
    let read = |x: &windows::Media::Control::GlobalSystemMediaTransportControlsSession| {
        let st = x.GetPlaybackInfo()?.PlaybackStatus()?;
        let t = x.GetTimelineProperties()?;
        let (end, pos) = (t.EndTime()?.duration, t.Position()?.duration);
        let p = x.TryGetMediaPropertiesAsync()?.join()?;
        let playing = st == Playback::Playing;
        windows::core::Result::Ok(Player {
            id: x.SourceAppUserModelId()?.to_string_lossy(),
            track: format!(
                "{}\n{}",
                p.Title()?.to_string_lossy(),
                p.Artist()?.to_string_lossy()
            ),
            playing,
            over: !playing
                && (st == Playback::Stopped || end > 30_000_000 && pos >= end - 15_000_000),
        })
    };
    let list: Vec<Player> = all.iter().filter_map(|x| read(x).ok()).collect();
    let call = !s.get().status.mic_by.is_empty();
    let (order, soon) = turns.step(&list, call, Instant::now());
    if let Some(o) = order {
        let id = match &o {
            Order::Pause(id) | Order::Play(id) => id,
        };
        let x = all.iter().find(|x| {
            x.SourceAppUserModelId()
                .is_ok_and(|i| i.to_string_lossy() == *id)
        });
        if let Some(x) = x {
            let done = match &o {
                Order::Pause(_) => x.TryPauseAsync(),
                Order::Play(_) => x.TryPlayAsync(),
            };
            if done.and_then(|d| d.join()).unwrap_or(false) {
                crate::turns::tell(s, &o)
            }
        }
    }
    soon
}
fn media_loop(s: &S) {
    let Ok(m) = manager() else { return };
    let mut art = (String::new(), String::new());
    static OTHER: Bell = Bell::new();
    OTHER.ring();
    let _ = m.CurrentSessionChanged(&TypedEventHandler::new(|_, _| {
        OTHER.ring();
        MEDIA.ring();
        Ok(())
    }));
    let _ = m.SessionsChanged(&TypedEventHandler::new(|_, _| {
        MEDIA.ring();
        Ok(())
    }));
    const NAP: Duration = Duration::from_secs(300);
    let mut told = None;
    let mut turns = crate::turns::Turns::default();
    loop {
        // Un autre lecteur prend la main : c'est lui qu'on écoute.
        if OTHER.wait(Duration::ZERO) {
            told = m.GetCurrentSession().ok();
            if let Some(x) = &told {
                let _ = x.MediaPropertiesChanged(&TypedEventHandler::new(|_, _| {
                    MEDIA.ring();
                    Ok(())
                }));
                let _ = x.PlaybackInfoChanged(&TypedEventHandler::new(|_, _| {
                    MEDIA.ring();
                    Ok(())
                }));
                let _ = x.TimelinePropertiesChanged(&TypedEventHandler::new(|_, _| {
                    MEDIA.ring();
                    Ok(())
                }));
            }
        }
        let r = (|| -> windows::core::Result<(Media, f64)> {
            let x = told.as_ref().ok_or(windows::core::Error::empty())?;
            let p = x.TryGetMediaPropertiesAsync()?.join()?;
            let t = x.GetTimelineProperties()?;
            let playing = x.GetPlaybackInfo()?.PlaybackStatus()? == Playback::Playing;
            let (title, artist) = (p.Title()?.to_string_lossy(), p.Artist()?.to_string_lossy());
            let key = format!("{artist}\n{title}");
            if key != art.0 {
                if let Some(old) = art.1.strip_prefix("file:") {
                    let _ = std::fs::remove_file(old);
                }
                // Un nom par morceau, sinon le cache d'images garderait l'ancienne pochette.
                let h = std::hash::BuildHasher::hash_one(
                    &std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(),
                    &key,
                );
                let f = data_dir().join(format!("pochette-{h:x}.img"));
                let ok = (|| -> windows::core::Result<Vec<u8>> {
                    let st = p.Thumbnail()?.OpenReadAsync()?.join()?;
                    let n = st.Size()?.min(8 << 20) as u32;
                    let r = DataReader::CreateDataReader(&st)?;
                    r.LoadAsync(n)?.join()?;
                    let mut b = vec![0; n as usize];
                    r.ReadBytes(&mut b)?;
                    Ok(b)
                })()
                .ok()
                .filter(|b| !b.is_empty())
                .is_some_and(|b| {
                    std::fs::create_dir_all(data_dir())
                        .and_then(|_| std::fs::write(&f, b))
                        .is_ok()
                });
                art = (
                    key,
                    if ok {
                        format!("file:{}", f.display())
                    } else {
                        String::new()
                    },
                );
            }
            let pos = (t.Position()?.duration as f64 / 1e7).max(0.0);
            let start = t.StartTime().map(|d| d.duration).unwrap_or(0);
            let end = t.EndTime().map(|d| d.duration).unwrap_or(0);
            let len = if end > start {
                (end - start) as f64 / 1e7
            } else {
                0.0
            };
            Ok((
                Media {
                    player: x.SourceAppUserModelId()?.to_string_lossy(),
                    track_id: String::new(),
                    title,
                    artist,
                    playing,
                    len,
                    art: art.1.clone(),
                    url: String::new(),
                },
                pos,
            ))
        })()
        .ok()
        .filter(|m| !m.0.title.is_empty());
        s.update(|d| {
            let (m, pos) = r.map_or((None, 0.0), |(m, p)| (Some(m), p));
            // Windows ne rafraîchit la position que par à-coups : on avance nous-mêmes entre deux.
            let same = m.as_ref().map(|m| &m.title) == d.media.as_ref().map(|m| &m.title)
                && (pos - d.media_pos.0).abs() < 0.01
                && m.as_ref().is_some_and(|m| m.playing)
                && d.media_pos.1.is_some();
            if !same {
                d.media_pos = (
                    pos,
                    m.as_ref().filter(|m| m.playing).map(|_| Instant::now()),
                )
            }
            let c = m != d.media;
            d.media = m;
            c
        });
        let soon = one_at_a_time(s, &m, &mut turns);
        MEDIA.wait(soon.map_or(NAP, |x| x.min(NAP)));
        std::thread::sleep(Duration::from_millis(60)); // titre, pochette et position arrivent ensemble
    }
}

// ---------- presse-papiers ----------
/// Cette copie demande-t-elle à ne pas être retenue ? Dans le doute, on ne la retient pas.
fn refused(f: u32) -> bool {
    use windows::Win32::System::Memory::*;
    unsafe {
        if IsClipboardFormatAvailable(f).is_err() {
            return false;
        }
        // Le programme qui vient de copier tient parfois encore le presse-papiers.
        if !(0..10).any(|_| {
            OpenClipboard(None).is_ok() || {
                std::thread::sleep(Duration::from_millis(5));
                false
            }
        }) {
            return true;
        }
        let no = GetClipboardData(f).map_or(true, |h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g).cast::<u8>();
            if p.is_null() {
                return true;
            }
            let no = std::slice::from_raw_parts(p, GlobalSize(g).min(4))
                .iter()
                .all(|b| *b == 0);
            let _ = GlobalUnlock(g);
            no
        });
        let _ = CloseClipboard();
        no
    }
}
fn clip_loop(s: &S) {
    // Windows propose aussi de dire « pas dans l'historique » : zéro, le plus souvent posé par un coffre de mots de passe.
    let history = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
    let ban = unsafe {
        [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("Clipboard Viewer Ignore"),
        ]
        .map(|n| RegisterClipboardFormatW(n))
    };
    let mut last = unsafe { GetClipboardSequenceNumber() };
    loop {
        CLIP.wait(Duration::from_secs(60));
        let n = unsafe { GetClipboardSequenceNumber() };
        if n == last {
            continue;
        }
        last = n;
        if !s.get().cfg.clipboard
            || ban
                .iter()
                .any(|f| unsafe { IsClipboardFormatAvailable(*f) }.is_ok())
            || refused(history)
        {
            continue;
        }
        if let Ok(mut c) = arboard::Clipboard::new() {
            let entry = if let Ok(files) = c.get().file_list()
                && !files.is_empty()
            {
                Some(ClipEntry::Files(files))
            } else if let Ok(t) = c.get_text()
                && !t.trim().is_empty()
                && t.len() < 1 << 20
            {
                Some(ClipEntry::Text(t))
            } else {
                None
            };
            if let Some(entry) = entry {
                s.copied(entry)
            }
        }
    }
}
/// Suit les disques de l'index : Windows dit où un nom apparaît ou disparaît, rien ne tourne entre-temps.
pub struct Follow {
    tx: std::sync::mpsc::Sender<Option<PathBuf>>,
    rx: Mutex<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    on: Arc<Mutex<HashSet<PathBuf>>>,
}
impl Follow {
    pub fn new() -> Option<Follow> {
        let (tx, rx) = std::sync::mpsc::channel();
        Some(Follow {
            tx,
            rx: Mutex::new(rx),
            on: Default::default(),
        })
    }
    /// Les disques fixes seulement : suivre une clé USB empêcherait de l'éjecter.
    pub fn cover(&self, roots: &[PathBuf], _: impl Iterator<Item = PathBuf>) {
        for r in roots {
            let disk: PathBuf = r
                .components()
                .take(1)
                .map(|c| c.as_os_str().to_owned())
                .collect::<PathBuf>()
                .join("\\");
            if unsafe { GetDriveTypeW(&HSTRING::from(disk.as_path())) } != 3
                || !self
                    .on
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(r.clone())
            {
                continue;
            }
            let (r, tx, on) = (r.clone(), self.tx.clone(), self.on.clone());
            spawn("veille", move || {
                follow(&r, &tx);
                on.lock().unwrap_or_else(|e| e.into_inner()).remove(&r);
            });
        }
    }
    /// Dort jusqu'au prochain changement, et rend les dossiers touchés. None : trop de changements d'un coup, il faut tout revoir.
    pub fn wait(&self) -> Option<HashSet<PathBuf>> {
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let first = rx.recv().ok()?;
        // Une archive qui se déplie ne compte que pour une fois.
        std::thread::sleep(Duration::from_millis(700));
        std::iter::once(first).chain(rx.try_iter()).collect()
    }
}
fn follow(root: &Path, tx: &std::sync::mpsc::Sender<Option<PathBuf>>) {
    unsafe {
        let Ok(h) = CreateFileW(
            &HSTRING::from(root),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        ) else {
            return;
        };
        let mut buf = vec![0u32; 16384];
        loop {
            let mut n = 0;
            if ReadDirectoryChangesW(
                h,
                buf.as_mut_ptr().cast(),
                (buf.len() * 4) as u32,
                true,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                Some(&mut n),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            if n == 0 {
                if tx.send(None).is_err() {
                    break;
                }
                continue;
            }
            let b = std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), n as usize);
            let mut at = 0;
            while let Some(e) = b.get(at..at + 12) {
                let int =
                    |k: usize| u32::from_le_bytes([e[k], e[k + 1], e[k + 2], e[k + 3]]) as usize;
                let name: Vec<u16> = b[at + 12..(at + 12 + int(8)).min(b.len())]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                let name = String::from_utf16_lossy(&name);
                if !name.split('\\').any(crate::index::skipped)
                    && let Some(d) = root.join(&name).parent()
                {
                    let _ = tx.send(Some(d.to_owned()));
                }
                if int(0) == 0 {
                    break;
                }
                at += int(0);
            }
        }
        let _ = CloseHandle(h);
    }
}

/// Les programmes reliés à ce port de ce PC.
pub fn peers(port: u16) -> Vec<u32> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    // 2 : IPv4, 23 : IPv6. « localhost » peut mener à l'un comme à l'autre.
    let table = |family: u32| unsafe {
        let ask = |b: Option<*mut core::ffi::c_void>, n: &mut u32| {
            GetExtendedTcpTable(b, n, false, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
        };
        let mut n = 0;
        ask(None, &mut n);
        n += 4096; // il peut s'en ouvrir entre les deux
        let mut buf = vec![0u32; n as usize / 4 + 1];
        if ask(Some(buf.as_mut_ptr().cast()), &mut n) != 0 {
            return vec![0];
        }
        buf
    };
    let at = |p: u32| (p as u16).swap_bytes() == port;
    let me = u32::from_ne_bytes([127, 0, 0, 1]);
    // Un compte, puis six nombres par liaison : état, adresse et port d'ici, adresse et port de là-bas, programme.
    let four = table(2);
    let rows = four.first().copied().unwrap_or(0) as usize;
    let mut v: Vec<u32> = four[1..]
        .as_chunks::<6>()
        .0
        .iter()
        .take(rows)
        .filter(|r| r[0] == 5 && r[3] == me && at(r[4]))
        .map(|r| r[5])
        .collect();
    // Quatorze en IPv6 : adresse (4), zone et port d'ici, les mêmes de là-bas, état, programme.
    let six = table(23);
    let rows = six.first().copied().unwrap_or(0) as usize;
    let here = [[0, 0, 0, 1u32.to_be()], [0, 0, 0xFFFFu32.to_be(), me]];
    v.extend(
        six[1..]
            .as_chunks::<14>()
            .0
            .iter()
            .take(rows)
            .filter(|r| r[12] == 5 && here.iter().any(|h| r[6..10] == *h) && at(r[11]))
            .map(|r| r[13]),
    );
    v
}
/// Chaque changement de nom dans ce dossier : ce qui s'est passé (2 parti, 4 ancien nom, 5 nouveau nom), et le nom.
pub fn names(dir: &Path, mut f: impl FnMut(Vec<(u32, String)>)) {
    unsafe {
        let Ok(h) = CreateFileW(
            &HSTRING::from(dir),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        ) else {
            return;
        };
        let mut buf = vec![0u32; 4096];
        loop {
            let mut n = 0;
            if ReadDirectoryChangesW(
                h,
                buf.as_mut_ptr().cast(),
                (buf.len() * 4) as u32,
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME,
                Some(&mut n),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            let b = std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), n as usize);
            let (mut at, mut v) = (0, vec![]);
            while let Some(e) = b.get(at..at + 12) {
                let int = |k: usize| u32::from_le_bytes([e[k], e[k + 1], e[k + 2], e[k + 3]]);
                let end = (at + 12 + int(8) as usize).min(b.len());
                let name: Vec<u16> = b[at + 12..end]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                v.push((int(4), String::from_utf16_lossy(&name)));
                if int(0) == 0 {
                    break;
                }
                at += int(0) as usize
            }
            if !v.is_empty() {
                f(v)
            }
        }
        let _ = CloseHandle(h);
    }
}

/// Ce dont dépend l'allure de la barre : thème et fond de Windows, réglages de Lucarne. Dort jusqu'à ce que l'un change.
pub struct Watch {
    keys: Vec<(HKEY, HANDLE)>,
    dir: Option<HANDLE>,
}
impl Watch {
    pub fn new() -> Watch {
        let d = dirs::config_dir().unwrap_or_default().join("lucarne");
        let _ = std::fs::create_dir_all(&d);
        unsafe {
            let keys = [
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("Control Panel\\Desktop"),
            ]
            .into_iter()
            .filter_map(|k| {
                let mut h = HKEY::default();
                RegOpenKeyExW(HKEY_CURRENT_USER, k, None, KEY_NOTIFY, &mut h)
                    .ok()
                    .ok()?;
                let e = CreateEventW(None, false, false, None).ok()?;
                let _ = RegNotifyChangeKeyValue(h, true, REG_NOTIFY_CHANGE_LAST_SET, Some(e), true);
                Some((h, e))
            })
            .collect();
            Watch {
                keys,
                dir: FindFirstChangeNotificationW(
                    &HSTRING::from(d.as_path()),
                    false,
                    FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME,
                )
                .ok(),
            }
        }
    }
    pub fn wait(&mut self) {
        let v: Vec<HANDLE> = self.keys.iter().map(|k| k.1).chain(self.dir).collect();
        if v.is_empty() {
            std::thread::sleep(Duration::from_secs(3));
            return;
        }
        let n = unsafe { WaitForMultipleObjects(&v, false, 60_000) }.0 as usize;
        // Un changement en amène d'autres : ils comptent pour un seul.
        std::thread::sleep(Duration::from_millis(80));
        // Réarmé avant la relecture : rien ne se perd entre les deux.
        unsafe {
            if let Some((h, e)) = self.keys.get(n) {
                let _ =
                    RegNotifyChangeKeyValue(*h, true, REG_NOTIFY_CHANGE_LAST_SET, Some(*e), true);
            } else if n == self.keys.len()
                && let Some(d) = self.dir
            {
                let _ = FindNextChangeNotification(d);
            }
        }
    }
}
pub fn paste(_: Duration) -> Option<String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .ok()
}
/// Une copie que ni l'historique de Windows, ni son nuage, ni Lucarne ne retiennent.
pub fn copy_secret(t: &str) -> Result<(), String> {
    use arboard::SetExtWindows;
    arboard::Clipboard::new()
        .and_then(|mut c| {
            c.set()
                .exclude_from_monitoring()
                .exclude_from_cloud()
                .exclude_from_history()
                .text(t)
        })
        .map_err(|e| e.to_string())
}
pub fn copy_nothing() {
    let _ = arboard::Clipboard::new().and_then(|mut c| c.clear());
}
pub fn copy(t: &str) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(t))
        .map_err(|e| e.to_string())
}
pub fn copy_image(p: &Path) -> Result<(), String> {
    super::drag::copy_files(&[p.to_path_buf()])
}

// ---------- actions ----------
fn shell_open(what: &str, args: Option<&str>) -> Result<(), String> {
    let (w, a) = (HSTRING::from(what), args.map(HSTRING::from));
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &w,
            a.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())),
            None,
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("Impossible d'ouvrir {what}"))
    }
}
/// Fait choisir un fichier. Rien : renoncé. Attend la personne : jamais depuis l'interface.
pub fn pick_file(title: &str) -> Result<Option<PathBuf>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)
            .map_err(|e| e.message().to_string())?;
        shown(&d, title)
    }
}
/// Fait choisir un dossier.
pub fn pick_dir(title: &str) -> Result<Option<PathBuf>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)
            .map_err(|e| e.message().to_string())?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .map_err(|e| e.message().to_string())?;
        shown(&d, title)
    }
}
fn shown(d: &IFileDialog, title: &str) -> Result<Option<PathBuf>, String> {
    unsafe {
        let _ = d.SetTitle(&HSTRING::from(title));
        // Fermée sans choix, elle rend une erreur : ce n'en est pas une.
        if d.Show(None).is_err() {
            return Ok(None);
        }
        let p = d
            .GetResult()
            .and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH))
            .map_err(|e| e.message().to_string())?;
        let s = p.to_string();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(s.ok().map(PathBuf::from))
    }
}
/// La fenêtre « Arrêter Windows », celle d'Alt+F4 sur le bureau : elle demande avant d'éteindre.
fn power() -> Result<(), String> {
    unsafe {
        CoCreateInstance::<_, IShellDispatch>(&Shell, None, CLSCTX_ALL)
            .and_then(|x| x.ShutdownWindows())
    }
    .map_err(|e| e.message().to_string())
}
/// Les gestes de KWin, traduits pour Windows.
fn gesture(n: &str) -> Result<(), String> {
    let win = |v: VIRTUAL_KEY| {
        let k = |v: VIRTUAL_KEY, f| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: v,
                    dwFlags: f,
                    ..Default::default()
                },
            },
        };
        let (dn, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
        if unsafe {
            SendInput(
                &[k(VK_LWIN, dn), k(v, dn), k(v, up), k(VK_LWIN, up)],
                size_of::<INPUT>() as i32,
            )
        } == 4
        {
            Ok(())
        } else {
            Err("Windows a refusé le raccourci".to_string())
        }
    };
    // La barre a pris le clavier : le geste vise la fenêtre d'avant.
    std::thread::sleep(Duration::from_millis(160));
    match n {
        "Overview" => win(VK_TAB),
        "Show Desktop" => win(VIRTUAL_KEY(0x44)),
        "Window Quick Tile Left" => win(VK_LEFT),
        "Window Quick Tile Right" => win(VK_RIGHT),
        "Window Maximize" => win(VK_UP),
        "Window Minimize" => unsafe {
            let _ = ShowWindow(GetForegroundWindow(), SW_MINIMIZE);
            Ok(())
        },
        "Window Above Other Windows" => unsafe {
            let h = GetForegroundWindow();
            if h.is_invalid() || h.0 as isize == HWND_BAR.load(Relaxed) {
                return Err("Aucune fenêtre à garder devant".into());
            }
            let up = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            SetWindowPos(
                h,
                Some(if up { HWND_NOTOPMOST } else { HWND_TOPMOST }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
            .map_err(|e| e.message().to_string())
        },
        _ => Err("Ce geste n'existe pas sous Windows".into()),
    }
}
pub fn act(s: &S, a: Action) -> Result<(), String> {
    let e = |e: windows::core::Error| e.message().to_string();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    match a {
        Action::Volume(v) => super::sound_win::volume(v),
        Action::Mute | Action::MicMute => super::sound_win::mute(matches!(a, Action::MicMute)),
        Action::Media(m) => manager()
            .and_then(|x| x.GetCurrentSession())
            .and_then(|x| match m {
                "Next" => x.TrySkipNextAsync()?.join(),
                "Previous" => x.TrySkipPreviousAsync()?.join(),
                _ => x.TryTogglePlayPauseAsync()?.join(),
            })
            .map(|_| ())
            .map_err(e),
        Action::Seek(x) => {
            let target = match s.get().media.as_ref().and_then(|m| m.valid_len()) {
                Some(l) => x.clamp(0.0, l),
                None => x.max(0.0),
            };
            manager()
                .and_then(|m| m.GetCurrentSession())
                .and_then(|m| {
                    m.TryChangePlaybackPositionAsync((target * 1e7).round() as i64)?
                        .join()
                })
                .map_err(e)?;
            s.update(|d| {
                d.media_pos = (
                    target,
                    d.media
                        .as_ref()
                        .filter(|m| m.playing)
                        .map(|_| Instant::now()),
                );
                true
            });
            s.poke();
            Ok(())
        }
        Action::Awake(on) => {
            s.update(|d| {
                let c = d.awake != on;
                d.awake = on;
                c
            });
            let s = s.clone();
            // La demande tient tant que ce fil vit.
            if on {
                crate::services::spawn("eveil", move || {
                    unsafe {
                        SetThreadExecutionState(
                            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
                        );
                    }
                    while s.get().awake {
                        AWAKE.wait(Duration::from_secs(60));
                    }
                })
            } else {
                AWAKE.ring()
            }
            Ok(())
        }
        Action::Quiet(on) => {
            s.update(|d| {
                d.quiet = on;
                true
            });
            Ok(())
        }
        Action::Wifi(on) => set_radio(RadioKind::WiFi, on),
        Action::Bluetooth(on) => set_radio(RadioKind::Bluetooth, on),
        Action::Brightness(_) => Err("Luminosité non gérée sous Windows pour l'instant".into()),
        Action::Focus(id) => unsafe {
            let h = hw(id.parse().map_err(|_| "fenêtre invalide")?);
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            mask();
            if SetForegroundWindow(h).as_bool() {
                Ok(())
            } else {
                Err("Windows a refusé le changement de fenêtre".into())
            }
        },
        Action::CloseWin(id) => unsafe {
            PostMessageW(
                Some(hw(id.parse().map_err(|_| "fenêtre invalide")?)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            )
            .map_err(e)
        },
        Action::Minimize(id) => unsafe {
            let _ = ShowWindow(hw(id.parse().map_err(|_| "fenêtre invalide")?), SW_MINIMIZE);
            Ok(())
        },
        Action::StreamVolume(v, x) => super::sound_win::stream_volume(&v, x),
        Action::StreamMute(v, on) => super::sound_win::stream_mute(&v, on),
        Action::Lock => unsafe { LockWorkStation().map_err(e) },
        Action::Suspend => {
            if unsafe { SetSuspendState(0, 0, 0) } != 0 {
                Ok(())
            } else {
                Err("Mise en veille refusée".into())
            }
        }
        Action::Screenshot => shell_open("ms-screenclip:", None),
        Action::NightLight => shell_open("ms-settings:nightlight", None),
        Action::SystemSettings(p) => shell_open(
            match p {
                "wifi" => "ms-settings:network-status",
                "bluetooth" => "ms-settings:bluetooth",
                "sound" => "ms-settings:sound",
                "night" => "ms-settings:nightlight",
                "notifications" => "ms-settings:privacy-notifications",
                _ => "ms-settings:",
            },
            None,
        ),
        Action::Fresh => {
            fresh_desktop();
            Ok(())
        }
        Action::DeskNew => {
            fresh_desktop();
            Ok(())
        }
        Action::Tray(id, how) => super::tray_win::act(&id, how),
        // Déjà confirmé dans le lanceur. Sans /f, une application qui a du travail à enregistrer peut encore retenir Windows.
        Action::Power(n @ ("reboot" | "shutdown")) => {
            let mut c = Command::new("shutdown.exe");
            c.args([if n == "reboot" { "/r" } else { "/s" }, "/t", "0"]);
            detach(c)
        }
        Action::Power(_) => power(),
        Action::Kwin(n) => gesture(n),
        // Windows n'offre pas de voie publique pour ceux-là : le dire vaut mieux que ne rien faire.
        Action::Desktop(_) | Action::DeskDrop(_) | Action::DeskGather | Action::DeskMove(..) => {
            Err("Windows ne laisse pas gérer ses bureaux ; Win+Tab les montre".into())
        }
        // Windows a refusé : ses propres réglages restent à un clic.
        Action::Output(id) => {
            super::headset::output(&id).or_else(|_| shell_open("ms-settings:sound", None))
        }
        Action::Shots(_) => Err("Pas d'aperçu des fenêtres sous Windows pour l'instant".into()),
        Action::TrayScroll(..) | Action::TrayMenu(..) | Action::TrayPick(..) => {
            Err("Sous Windows, ces icônes n'ont que des clics".into())
        }
        // Faites plus haut, dans `services::act`. Sans « _ », une action nouvelle ne peut plus être oubliée ici.
        Action::Launch(_)
        | Action::Open(_)
        | Action::Reveal(_)
        | Action::Url(_)
        | Action::Trash(_)
        | Action::Terminal(_)
        | Action::Save
        | Action::Tool(_)
        | Action::Monitor(_)
        | Action::Note(_)
        | Action::Copy(_)
        | Action::CopyImage(_)
        | Action::Secret(_)
        | Action::Paste(..)
        | Action::CopyFiles(_) => Err("Action mal aiguillée".into()),
    }
}
pub fn open(p: &Path) -> Result<(), String> {
    shell_open(&p.to_string_lossy(), None)
}
/// Le montre dans l'explorateur, choisi parmi les autres.
pub fn reveal(p: &Path) -> Result<(), String> {
    let mut c = Command::new("explorer.exe");
    // L'explorateur lit lui-même sa ligne : le chemin reste entre guillemets après la virgule.
    std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/select,\"{}\"", p.display()));
    detach(c)
}
pub fn terminal(dir: &Path) -> Result<(), String> {
    let mut c = Command::new("wt.exe");
    c.arg("-d").arg(dir);
    detach(c).or_else(|_| {
        let mut c = Command::new("cmd.exe");
        c.args(["/c", "start", "powershell.exe"]).current_dir(dir);
        detach(c)
    })
}
/// La liste des récents de Windows : un raccourci par fichier, daté de sa dernière ouverture.
pub fn latest() -> Vec<(DateTime<Local>, PathBuf)> {
    let Some(d) = dirs::config_dir() else {
        return vec![];
    };
    let mut v: Vec<(DateTime<Local>, PathBuf)> =
        std::fs::read_dir(d.join("Microsoft\\Windows\\Recent"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "lnk"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?.into(), e.path())))
            .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.truncate(60);
    v
}
pub fn recents(_: &App) -> Vec<PathBuf> {
    vec![]
}
pub fn launch(a: &App) -> Result<(), String> {
    shell_open(&a.exec, None)
}
pub use super::sound_win::play;

// ---------- applications et icônes ----------
pub(super) unsafe fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}
/// Le dossier virtuel « Applications » réunit logiciels classiques et du Store.
fn apps_folder() -> windows::core::Result<Vec<App>> {
    unsafe {
        let f: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let it: IEnumShellItems = f.BindToHandler(None, &BHID_EnumItems)?;
        let mut v = vec![];
        loop {
            let mut x = [None];
            if it.Next(&mut x, None).is_err() {
                break;
            }
            let Some(x) = x[0].take() else { break };
            let (Ok(n), Ok(id)) = (
                x.GetDisplayName(SIGDN_NORMALDISPLAY),
                x.GetDisplayName(SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            let (name, id) = (take(n), take(id));
            let path = format!("shell:AppsFolder\\{id}");
            v.push(App {
                class: String::new(),
                hint: String::new(),
                icon: path.clone(),
                exec: path,
                name,
                id,
                terminal: false,
                acts: vec![],
            });
        }
        Ok(v)
    }
}
fn start_menu(v: &mut Vec<App>, d: &Path) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            start_menu(v, &p);
            continue;
        }
        if p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("appref-ms"))
        {
            let s = p.to_string_lossy().into_owned();
            v.push(App {
                id: s.clone(),
                name: p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                hint: String::new(),
                exec: s.clone(),
                icon: s,
                class: String::new(),
                terminal: false,
                acts: vec![],
            });
        }
    }
}
/// Change quand une application est installée ou retirée.
pub fn apps_stamp() -> Vec<Option<std::time::SystemTime>> {
    ["ProgramData", "APPDATA"]
        .iter()
        .map(|k| {
            std::fs::metadata(
                PathBuf::from(std::env::var_os(k)?)
                    .join("Microsoft\\Windows\\Start Menu\\Programs"),
            )
            .ok()?
            .modified()
            .ok()
        })
        .collect()
}
pub fn apps() -> Vec<App> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut v = apps_folder().unwrap_or_default();
    if v.is_empty() {
        for k in ["ProgramData", "APPDATA"] {
            if let Some(d) = std::env::var_os(k) {
                start_menu(
                    &mut v,
                    &PathBuf::from(d).join("Microsoft\\Windows\\Start Menu\\Programs"),
                )
            }
        }
    }
    v.retain(|a| {
        let l = a.name.to_lowercase();
        !l.contains("uninstall") && !l.contains("désinstall")
    });
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}
/// Une image de Windows en rouge, vert, bleu, alpha.
unsafe fn pixels(bmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(
            bmp.into(),
            size_of::<BITMAP>() as i32,
            Some(&mut b as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        let mut out = vec![0u8; (w * h * 4).max(0) as usize];
        let mut i = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = GetDC(None);
        let got = GetDIBits(
            dc,
            bmp,
            0,
            h as u32,
            Some(out.as_mut_ptr() as *mut _),
            &mut i,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if got == 0 {
            return None;
        }
        // BGRA prémultiplié ; certaines vieilles icônes n'ont pas d'alpha.
        let opaque = out.chunks_exact(4).all(|p| p[3] == 0);
        for p in out.chunks_exact_mut(4) {
            p.swap(0, 2);
            if opaque {
                p[3] = 255
            }
        }
        Some((w as u32, h as u32, out))
    }
}
/// L'image d'une icône de la zone de notification.
pub(super) unsafe fn icon_pixels(h: HICON) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(h, &mut i).ok()?;
        let v = if i.hbmColor.is_invalid() {
            None
        } else {
            pixels(i.hbmColor)
        };
        for b in [i.hbmColor, i.hbmMask] {
            if !b.is_invalid() {
                let _ = DeleteObject(b.into());
            }
        }
        v
    }
}
/// L'icône lue dans son fichier. L'autre voie laisse chaque image dans une liste de Windows, en grand, tant que Lucarne tourne.
unsafe fn drawn(it: &IShellItem, px: u32) -> Option<egui::ColorImage> {
    unsafe {
        let x: IExtractIconW = it.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let (mut path, mut at, mut flags) = ([0u16; 1024], 0, 0);
        x.GetIconLocation(GIL_FORSHELL, &mut path, &mut at, &mut flags)
            .ok()?;
        let mut h = HICON::default();
        let path = PCWSTR(path.as_ptr());
        if flags & GIL_NOTFILENAME == 0 {
            SHDefExtractIconW(path, at, 0, Some(&mut h), None, px)
                .ok()
                .ok()?
        } else {
            x.Extract(path, at as u32, Some(&mut h), None, px).ok()?
        }
        if h.is_invalid() {
            return None;
        }
        let got = icon_pixels(h);
        let _ = DestroyIcon(h);
        // Sans transparence, une vieille icône aurait un fond noir : l'autre voie sait la détourer.
        let (w, h, v) = got.filter(|(_, _, v)| v.chunks_exact(4).any(|p| p[3] < 255))?;
        Some(egui::ColorImage::from_rgba_unmultiplied(
            [w as usize, h as usize],
            &v,
        ))
    }
}
pub fn icon(name: &str, px: u32) -> Option<egui::ColorImage> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let n = HSTRING::from(name);
        let it: IShellItem = SHCreateItemFromParsingName(&n, None).ok()?;
        if let Some(i) = drawn(&it, px) {
            return Some(i);
        }
        let f: IShellItemImageFactory = windows::core::Interface::cast(&it).ok()?;
        let bmp = f
            .GetImage(
                SIZE {
                    cx: px as i32,
                    cy: px as i32,
                },
                SIIGBF_ICONONLY,
            )
            .ok()?;
        let got = pixels(bmp);
        let _ = DeleteObject(bmp.into());
        let (w, h, px) = got?;
        Some(egui::ColorImage::from_rgba_premultiplied(
            [w as usize, h as usize],
            &px,
        ))
    }
}

// ---------- apparence ----------
pub fn wallpaper() -> Option<PathBuf> {
    let mut b = [0u16; 1024];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            b.len() as u32,
            Some(b.as_mut_ptr() as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?
    };
    let n = b.iter().position(|c| *c == 0)?;
    let p = PathBuf::from(String::from_utf16_lossy(&b[..n]));
    // Copie tenue par Windows, valable aussi pour les diaporamas.
    let t = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("Microsoft\\Windows\\Themes\\TranscodedWallpaper");
    if p.is_file() {
        Some(p)
    } else {
        t.is_file().then_some(t)
    }
}
pub fn cached_seed() -> Option<Seed> {
    Seed::from_image(&wallpaper()?)
}
/// « Effets d'animation » coupés dans les réglages de Windows.
pub fn still() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && !on.as_bool()
}
pub fn prefers_dark() -> Option<bool> {
    let (mut v, mut n) = (1u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as *mut _),
            Some(&mut n),
        )
    };
    r.is_ok().then_some(v == 0)
}
/// Windows ne donne qu'un nom de compte : on salue sans nom plutôt que de travers.
pub fn first_name() -> String {
    String::new()
}
pub fn autostart(set: Option<bool>) -> Result<bool, String> {
    let k = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    unsafe {
        match set {
            Some(true) => {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let v = wide(Path::new(&format!("\"{}\"", exe.display())));
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    k,
                    w!("Lucarne"),
                    REG_SZ.0,
                    Some(v.as_ptr() as *const _),
                    v.len() as u32 * 2,
                )
                .ok()
                .map_err(|e| e.message().to_string())?;
            }
            Some(false) => {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, k, w!("Lucarne"));
            }
            None => {}
        }
        Ok(RegGetValueW(
            HKEY_CURRENT_USER,
            k,
            w!("Lucarne"),
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
        .is_ok())
    }
}

/// Le presse-papiers, le clavier et la barre des tâches sont uniques : ces essais passent chacun leur tour.
#[cfg(test)]
pub(super) static TURN: Mutex<()> = Mutex::new(());
#[cfg(test)]
mod essais {
    use super::*;
    fn turn() -> std::sync::MutexGuard<'static, ()> {
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Les services qui écoutent Windows, une seule fois pour tous les essais.
    fn listen() -> &'static S {
        static ONCE: std::sync::Once = std::sync::Once::new();
        let s = state();
        s.get().cfg.clipboard = true;
        ONCE.call_once(|| {
            for f in [win_loop as fn(&S), clip_loop] {
                std::thread::spawn(move || f(s));
            }
            std::thread::spawn(keys);
            std::thread::sleep(Duration::from_millis(700));
        });
        s
    }
    /// Laisse passer un moment, en répondant à Windows.
    fn rest(ms: u64) {
        let t = Instant::now();
        wait(|| t.elapsed() > Duration::from_millis(ms));
    }
    fn plain(class: PCWSTR, w: i32, h: i32) -> HWND {
        unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!(""),
                WS_POPUP,
                10,
                10,
                w,
                h,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        }
    }
    /// Attend, en répondant à Windows : lire le titre d'une fenêtre de ce programme passe par le fil qui l'a créée.
    fn wait(f: impl Fn() -> bool) -> bool {
        (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            unsafe {
                let mut m = MSG_::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            f()
        })
    }
    fn state() -> &'static S {
        let _ = STATE.set(Shared::demo());
        STATE.get().unwrap()
    }
    #[test]
    fn ecrans_et_places() {
        let v = screens();
        assert!(
            !v.is_empty() && v[0].main && v[0].dpi > 0.4 && !v[0].name.is_empty(),
            "{v:?}"
        );
        let s = Screen {
            id: 1,
            name: "B".into(),
            area: RECT {
                left: 1920,
                top: -200,
                right: 4480,
                bottom: 1240,
            },
            dpi: 2.0,
            main: false,
        };
        assert_eq!(
            placed(
                &RECT {
                    left: 2020,
                    top: 0,
                    right: 3020,
                    bottom: 800
                },
                &s
            ),
            [50, 100, 500, 400]
        );
    }
    /// Le vrai Windows sonne : presse-papiers, souris au bord, fenêtre ouverte.
    #[test]
    fn windows_previent() {
        let _t = turn();
        let s = listen();
        copy("texte d'essai").unwrap();
        assert!(
            wait(|| {
                s.get()
                    .clips
                    .iter()
                    .any(|c| c.as_text() == Some("texte d'essai"))
            }),
            "copie vue"
        );
        unsafe {
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("fenêtre d'essai"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                50,
                60,
                300,
                200,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            // Une fenêtre de notre propre programme ne prévient pas : le bureau, lui, change de premier plan.
            STIR.ring();
            assert!(
                wait(
                    || s.get().windows.iter().any(|w| w.title == "fenêtre d'essai"
                        && w.out == screens()[0].name
                        && w.area.is_some())
                ),
                "fenêtre vue"
            );
            let _ = DestroyWindow(h);
            for (y, at) in [(300, false), (0, true), (300, false)] {
                SetCursorPos(400, y).unwrap();
                // Une souris tenue en main tremble : Windows tait parfois un déplacement demandé par notre propre programme.
                let step = std::cell::Cell::new(1);
                let seen = wait(|| {
                    step.set(-step.get());
                    mouse_event(MOUSEEVENTF_MOVE, step.get(), 0, 0, 0);
                    s.get().edge[0] == at
                });
                assert!(seen, "souris à {y}");
            }
        }
    }
    /// Copie un texte comme le fait un autre programme, avec les marques qu'il y ajoute, d'un seul tenant.
    fn copy_as(owner: HWND, t: &str, marks: &[(PCWSTR, u32)]) {
        use windows::Win32::System::Memory::*;
        let put = |f: u32, b: &[u8]| unsafe {
            let g = GlobalAlloc(GMEM_MOVEABLE, b.len()).unwrap();
            let p = GlobalLock(g).cast::<u8>();
            assert!(!p.is_null());
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(f, Some(HANDLE(g.0))).unwrap();
        };
        assert!(
            wait(|| unsafe { OpenClipboard(Some(owner)) }.is_ok()),
            "presse-papiers libre"
        );
        unsafe { EmptyClipboard() }.unwrap();
        let text: Vec<u8> = t
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        put(13, &text); // CF_UNICODETEXT
        for (name, v) in marks {
            put(unsafe { RegisterClipboardFormatW(*name) }, &v.to_le_bytes())
        }
        unsafe { CloseClipboard() }.unwrap();
    }
    /// Un coffre de mots de passe marque sa copie : elle n'entre jamais dans l'historique.
    #[test]
    fn mots_de_passe_jamais_retenus() {
        let _t = turn();
        let s = listen();
        let h = plain(w!("STATIC"), 1, 1);
        let kept = |t: &str| s.get().clips.iter().any(|c| c.as_text() == Some(t));
        let history = w!("CanIncludeInClipboardHistory");
        // La même copie, sans refus : sans ce témoin, un essai muet passerait pour réussi.
        for (t, marks) in [
            ("témoin sans marque", &[][..]),
            ("témoin accepté", &[(history, 1)][..]),
        ] {
            copy_as(h, t, marks);
            assert!(wait(|| kept(t)), "{t}");
        }
        for (t, mark) in [
            ("faux secret 1", (history, 0)),
            (
                "faux secret 2",
                (w!("ExcludeClipboardContentFromMonitorProcessing"), 0),
            ),
            ("faux secret 3", (w!("Clipboard Viewer Ignore"), 1)),
        ] {
            copy_as(h, t, &[mark]);
            rest(500);
            assert!(!kept(t), "{t} retenu");
        }
        copy_secret("faux secret 4").unwrap();
        rest(500);
        assert!(!kept("faux secret 4"), "copie de Lucarne retenue");
        copy("témoin final").unwrap();
        assert!(wait(|| kept("témoin final")), "l'écoute vit encore");
        assert!(
            !s.get()
                .clips
                .iter()
                .any(|c| { c.as_text().is_some_and(|t| t.starts_with("faux secret")) })
        );
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    /// Verrouiller avec Win+L avale le relâchement de la touche : les frappes suivantes ne sont pas prises pour des Win+…
    #[test]
    fn touche_win_jamais_coincee() {
        let _t = turn();
        let s = state();
        s.get().cfg.clipboard = true;
        s.get().cmds.clear();
        let held = || unsafe { GetAsyncKeyState(VK_LWIN.0 as i32) } < 0;
        let press = |down: bool| {
            let i = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LWIN,
                        dwFlags: if down {
                            KEYBD_EVENT_FLAGS(0)
                        } else {
                            KEYEVENTF_KEYUP
                        },
                        ..Default::default()
                    },
                },
            };
            if !down {
                mask() // le menu Démarrer reste fermé
            }
            unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
            assert!(wait(|| held() == down), "touche Win simulée");
        };
        // Vrai si la frappe est gardée par Lucarne.
        let key = |k: VIRTUAL_KEY, down: bool| {
            let e = KBDLLHOOKSTRUCT {
                vkCode: k.0 as u32,
                ..Default::default()
            };
            let m = if down { WM_KEYDOWN } else { WM_KEYUP };
            unsafe {
                hook(
                    HC_ACTION as i32,
                    WPARAM(m as usize),
                    LPARAM(&raw const e as isize),
                )
            }
            .0 == 1
        };
        let got = || std::mem::take(&mut s.get().cmds);
        assert!(!held(), "aucune touche tenue au départ");

        key(VK_LWIN, true);
        key(VK_LWIN, false);
        assert_eq!(got(), [Cmd::Launcher], "Win seule");

        key(VK_LWIN, true);
        press(true);
        assert!(key(VK_V, true), "Win+V gardé");
        press(false);
        key(VK_LWIN, false);
        assert_eq!(got(), [Cmd::Clip], "Win+V, sans ouvrir le lanceur");

        // Win+L, puis plus rien : le relâchement est perdu.
        let lock = || {
            key(VK_LWIN, true);
            press(true);
            key(VIRTUAL_KEY(0x4C), true);
            press(false);
        };
        lock();
        assert!(!key(VK_V, true), "un simple v s'écrit");
        assert_eq!(got(), [], "un simple v n'ouvre rien");
        lock();
        key(VK_LWIN, true);
        key(VK_LWIN, false);
        assert_eq!(
            got(),
            [Cmd::Launcher],
            "premier appui après le verrouillage"
        );
    }
    /// La bulle de volume s'efface une fois ; la même fenêtre, grande pour Alt+Tab, n'est jamais touchée.
    #[test]
    fn bulle_de_volume_sans_toucher_alt_tab() {
        let _t = turn();
        let s = state();
        let class = w!("XamlExplorerHostIslandWindow");
        unsafe extern "system" fn blank(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(blank),
                hInstance: GetModuleHandleW(None).unwrap().into(),
                lpszClassName: class,
                ..Default::default()
            });
        }
        let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let small = plain(class, sw / 6, sh / 12);
        // Trop large, ou trop haute : chacune suffit à reconnaître Alt+Tab.
        let others = [plain(class, sw / 2, sh / 12), plain(class, sw / 6, sh / 2)];
        let show = |h| unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        };
        let seen = |h| unsafe { IsWindowVisible(h) }.as_bool();
        s.get().cfg.hide_taskbar = true;

        show(small);
        BUBBLE.shown(small);
        rest(200);
        assert!(seen(small), "sans changement de volume, on n'y touche pas");
        rest(500);
        BUBBLE.volume();
        BUBBLE.shown(small);
        assert!(wait(|| !seen(small)), "le volume d'abord");

        rest(500);
        show(small);
        BUBBLE.shown(small);
        BUBBLE.volume();
        assert!(wait(|| !seen(small)), "la bulle d'abord");
        show(small);
        BUBBLE.volume();
        rest(300);
        assert!(seen(small), "une bulle déjà effacée ne se retouche pas");

        for h in others {
            show(h);
            BUBBLE.shown(h);
            BUBBLE.volume();
            rest(300);
            assert!(seen(h), "Alt+Tab reste");
        }

        s.get().cfg.hide_taskbar = false;
        taskbar(false);
        unsafe {
            for h in [small, others[0], others[1]] {
                let _ = DestroyWindow(h);
            }
        }
    }
    /// Écoute ce qui sort du PC. Un ordinateur sans carte son le dit, sans tomber.
    #[test]
    fn ecoute_de_la_sortie() {
        use crate::spectrum::Tap;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        match super::super::sound_win::Listen::open(state()) {
            Err(e) => println!("pas de sortie son ici : {e}"),
            Ok(mut l) => {
                let mut v = vec![];
                for _ in 0..10 {
                    l.read(&mut v, false).unwrap();
                }
                println!("{} Hz, {} valeurs lues", l.rate(), v.len());
                assert!(v.iter().all(|x| x.is_finite()))
            }
        }
    }
    #[test]
    fn reglages_suivis() {
        let mut w = Watch::new();
        let f = dirs::config_dir()
            .unwrap()
            .join("lucarne")
            .join("essai.tmp");
        std::thread::spawn({
            let f = f.clone();
            move || {
                std::thread::sleep(Duration::from_millis(300));
                std::fs::write(f, "x").unwrap()
            }
        });
        let t = Instant::now();
        w.wait();
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        let _ = std::fs::remove_file(f);
    }
}
