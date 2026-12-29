//! Appuie sur « coller » à la place de l'utilisateur, dans la fenêtre d'où il vient.
use super::win::{hw, mask};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::*,
    Security::*,
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub fn ready() -> bool {
    true
}
fn of(id: &str) -> Option<HWND> {
    id.parse().ok().map(hw)
}
pub fn there(id: &str, _: bool) -> bool {
    let now = unsafe { GetForegroundWindow() };
    of(id).is_some_and(|h| h == now)
}
/// Lancée en administrateur : Windows refuse, sans le dire, les touches d'un programme ordinaire.
fn elevated(p: HANDLE) -> Option<bool> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(p, TOKEN_QUERY, &mut t).ok()?;
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
        let r = GetTokenInformation(
            t,
            TokenElevation,
            Some((&raw mut e).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut n,
        );
        let _ = CloseHandle(t);
        r.ok().map(|_| e.TokenIsElevated != 0)
    }
}
fn above(h: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return true;
        };
        let its = elevated(p).unwrap_or(true);
        let _ = CloseHandle(p);
        its && !elevated(GetCurrentProcess()).unwrap_or(false)
    }
}
pub fn press(id: &str, shift: bool) -> bool {
    if of(id).is_none_or(above) {
        return false;
    }
    // Entrée encore enfoncée enverrait un message à peine collé.
    let held = || {
        [VK_RETURN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
    };
    let t0 = Instant::now();
    while held() {
        if t0.elapsed() > Duration::from_secs(2) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(12))
    }
    if !there(id, true) {
        return false;
    }
    mask();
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
    let keys: &[VIRTUAL_KEY] = if shift {
        &[VK_CONTROL, VK_SHIFT, VK_V]
    } else {
        &[VK_CONTROL, VK_V]
    };
    let all: Vec<INPUT> = keys
        .iter()
        .map(|v| k(*v, KEYBD_EVENT_FLAGS(0)))
        .chain(keys.iter().rev().map(|v| k(*v, KEYEVENTF_KEYUP)))
        .collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) == all.len() as u32 }
}
