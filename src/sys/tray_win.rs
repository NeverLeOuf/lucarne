//! Zone de notification de Windows. Les applications envoient leurs icônes à la première fenêtre nommée
//! « Shell_TrayWnd » : quand Lucarne masque la barre des tâches, elle se place devant, garde une copie de chaque
//! message et le transmet à la vraie. Barre des tâches visible, elle ne s'en mêle pas.
use super::win::*;
use crate::{services::spawn, state::*};
use std::{
    ffi::c_void,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed},
    },
};
use windows::{
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

const TRAY: PCWSTR = w!("Shell_TrayWnd");
static ON: AtomicBool = AtomicBool::new(false);
/// Le fil de cette fenêtre tourne déjà.
static RUN: AtomicBool = AtomicBool::new(false);
static MINE: AtomicIsize = AtomicIsize::new(0);
static ICONS: Mutex<Vec<Icon>> = Mutex::new(vec![]);

/// Une icône telle que l'application l'a décrite. `call` : le message qu'elle attend quand on clique.
#[derive(Clone, Default, Debug, PartialEq)]
struct Icon {
    hwnd: isize,
    id: u32,
    guid: [u8; 16],
    call: u32,
    image: isize,
    tip: String,
    hidden: bool,
    version: u32,
    file: String,
}
#[derive(Debug, PartialEq)]
enum News {
    Set(Icon, u32),
    Gone(Icon),
    Version(Icon),
}
/// Lit un message de `Shell_NotifyIcon`. Il est toujours au format 32 bits, même entre programmes 64 bits.
fn parse(b: &[u8]) -> Option<News> {
    let int = |at: usize| {
        b.get(at..at + 4)
            .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
    };
    if int(0)? != 0x3475_3423 {
        return None;
    }
    let what = int(4)?;
    let n = 8; // début de NOTIFYICONDATA
    let (size, flags) = (int(n)? as usize, int(n + 12)?);
    let has = |f: u32| flags & f != 0;
    // Les poignées de Windows tiennent sur 32 bits, signées.
    let hand = |v: u32| v as i32 as isize;
    let mut i = Icon {
        hwnd: hand(int(n + 4)?),
        id: int(n + 8)?,
        ..Default::default()
    };
    if has(NIF_GUID.0) && size >= 952 {
        i.guid = b.get(n + 936..n + 952)?.try_into().ok()?
    }
    if has(NIF_MESSAGE.0) {
        i.call = int(n + 16)?
    }
    if has(NIF_ICON.0) {
        i.image = hand(int(n + 20)?)
    }
    if has(NIF_TIP.0) {
        let len = if size >= 280 { 256 } else { 128 };
        let t: Vec<u16> = b
            .get(n + 24..(n + 24 + len).min(b.len()))?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|c| *c != 0)
            .collect();
        i.tip = String::from_utf16_lossy(&t);
    }
    if has(NIF_STATE.0) && size >= 288 {
        i.hidden = int(n + 280)? & int(n + 284)? & NIS_HIDDEN.0 != 0
    }
    if size >= 804 {
        i.version = int(n + 800)?
    }
    match NOTIFY_ICON_MESSAGE(what) {
        NIM_ADD | NIM_MODIFY => Some(News::Set(i, flags)),
        NIM_DELETE => Some(News::Gone(i)),
        NIM_SETVERSION => Some(News::Version(i)),
        _ => None,
    }
}
fn same(a: &Icon, b: &Icon) -> bool {
    if a.guid != [0; 16] || b.guid != [0; 16] {
        a.guid == b.guid
    } else {
        a.hwnd == b.hwnd && a.id == b.id
    }
}
/// Reporte un message sur la liste : seuls les champs annoncés changent.
fn merge(v: &mut Vec<Icon>, n: News) {
    match n {
        News::Gone(i) => v.retain(|x| !same(x, &i)),
        News::Version(i) => {
            if let Some(x) = v.iter_mut().find(|x| same(x, &i)) {
                x.version = i.version
            }
        }
        News::Set(i, flags) => {
            let at = v.iter().position(|x| same(x, &i)).unwrap_or_else(|| {
                v.push(Icon {
                    version: 0,
                    ..i.clone()
                });
                v.len() - 1
            });
            let (x, has) = (&mut v[at], |f: u32| flags & f != 0);
            x.hwnd = i.hwnd;
            if has(NIF_MESSAGE.0) {
                x.call = i.call
            }
            if has(NIF_ICON.0) {
                x.image = i.image;
                x.file = i.file
            }
            if has(NIF_TIP.0) {
                x.tip = i.tip
            }
            if has(NIF_STATE.0) {
                x.hidden = i.hidden
            }
        }
    }
}
/// L'image d'une icône, copiée tout de suite : l'application peut la détruire juste après.
fn keep(h: isize) -> Option<PathBuf> {
    let (w, hh, px) = unsafe { icon_pixels(HICON(h as *mut c_void))? };
    let k = std::hash::BuildHasher::hash_one(
        &std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(),
        &px,
    );
    let f = dirs::cache_dir()?
        .join("lucarne")
        .join(format!("zone-{k:x}.png"));
    if !f.exists() {
        std::fs::create_dir_all(f.parent()?).ok()?;
        image::save_buffer(&f, &px, w, hh, image::ColorType::Rgba8).ok()?;
    }
    Some(f)
}
fn key(i: &Icon) -> String {
    format!("{}/{}", i.hwnd, i.id)
}
fn show() {
    let v: Vec<Tray> = ICONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|i| !i.hidden && !i.file.is_empty())
        .map(|i| Tray {
            id: key(i),
            name: i.tip.clone(),
            icon: format!("file:{}", i.file),
            alert: false,
            menu: String::new(),
            ..Default::default()
        })
        .collect();
    if let Some(s) = STATE.get() {
        s.update(|d| {
            let c = d.tray != v;
            d.tray = v;
            c
        })
    }
}
/// La vraie barre des tâches, celle d'un autre programme.
pub(super) fn real() -> Option<HWND> {
    let mut after = None;
    loop {
        let h = unsafe { FindWindowExW(None, after, TRAY, None) }.ok()?;
        if h.0 as isize != MINE.load(Relaxed) {
            return Some(h);
        }
        after = Some(h);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_COPYDATA && l.0 != 0 {
            let c = &*(l.0 as *const COPYDATASTRUCT);
            if c.dwData == 1
                && !c.lpData.is_null()
                && let Some(mut n) = parse(std::slice::from_raw_parts(
                    c.lpData.cast::<u8>(),
                    c.cbData as usize,
                ))
            {
                if let News::Set(i, _) = &mut n
                    && i.image != 0
                {
                    i.file = keep(i.image)
                        .map(|f| f.display().to_string())
                        .unwrap_or_default()
                }
                merge(&mut ICONS.lock().unwrap_or_else(|e| e.into_inner()), n);
                show();
            }
        }
        if m == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        // Tout le reste concerne la vraie barre : elle garde sa zone à jour pour le jour où elle revient.
        if (m == WM_COPYDATA || (WM_USER..0xC000).contains(&m))
            && let Some(r) = real()
        {
            let mut out = 0usize;
            let ok = SendMessageTimeoutW(r, m, w, l, SMTO_ABORTIFHUNG, 1000, Some(&mut out));
            return if ok.0 != 0 {
                LRESULT(out as isize)
            } else {
                LRESULT((m == WM_COPYDATA) as isize)
            };
        }
        DefWindowProcW(h, m, w, l)
    }
}
/// Une fenêtre tant que le réglage est allumé. Rallumé pendant qu'elle se ferme, il en ouvre une autre.
fn host() {
    loop {
        while ON.load(Relaxed) {
            if !window() {
                return eprintln!("lucarne : zone de notification refusée par Windows");
            }
        }
        RUN.store(false, Relaxed);
        if !ON.load(Relaxed) || RUN.swap(true, Relaxed) {
            return;
        }
    }
}
fn window() -> bool {
    unsafe {
        let Ok(m) = GetModuleHandleW(None) else {
            return false;
        };
        let c = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: m.into(),
            lpszClassName: TRAY,
            ..Default::default()
        };
        RegisterClassW(&c);
        let Ok(h) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            TRAY,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(m.into()),
            None,
        ) else {
            return false;
        };
        MINE.store(h.0 as isize, Relaxed);
        front();
        // Les applications déjà lancées renvoient leur icône à ce signal, celui d'un Explorateur qui redémarre.
        let _ = SendNotifyMessageW(
            HWND_BROADCAST,
            RegisterWindowMessageW(w!("TaskbarCreated")),
            WPARAM(0),
            LPARAM(0),
        );
        // Éteint pendant l'ouverture : personne n'a pu la fermer.
        if !ON.load(Relaxed) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        MINE.store(0, Relaxed);
        ICONS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        show();
    }
    true
}
/// Les messages vont à la première fenêtre de la pile : la nôtre doit rester devant celle de Windows.
fn front() {
    let h = MINE.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = SetWindowPos(
                hw(h),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}
/// Suit le réglage « Masquer la barre des tâches » ; appelée à chaque changement de fenêtre.
pub(super) fn tend(on: bool) {
    let was = ON.swap(on, Relaxed);
    if on && !RUN.swap(true, Relaxed) {
        return spawn("zone", host);
    }
    let h = MINE.load(Relaxed);
    if h == 0 {
        return;
    }
    if !on {
        if was {
            unsafe {
                let _ = PostMessageW(Some(hw(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    if unsafe { FindWindowW(TRAY, None) }.is_ok_and(|h| h.0 as isize != MINE.load(Relaxed)) {
        front()
    }
    // Une application plantée ne retire pas son icône.
    let gone = {
        let mut v = ICONS.lock().unwrap_or_else(|e| e.into_inner());
        let n = v.len();
        v.retain(|i| unsafe { IsWindow(Some(hw(i.hwnd))) }.as_bool());
        v.len() != n
    };
    if gone {
        show()
    }
}
/// Les messages qu'une application attend pour un clic, selon la version qu'elle a annoncée.
fn clicks(i: &Icon, how: &str, at: (i32, i32)) -> Vec<(usize, isize)> {
    let v: &[u32] = match how {
        "Activate" => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        "SecondaryActivate" => &[WM_MBUTTONDOWN, WM_MBUTTONUP],
        _ => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
    };
    v.iter()
        .filter(|m| i.version >= 3 || !matches!(**m, NIN_SELECT | WM_CONTEXTMENU))
        .map(|m| {
            if i.version >= 4 {
                (
                    ((at.1 as u16 as usize) << 16) | at.0 as u16 as usize,
                    ((i.id as u16 as isize) << 16) | *m as isize,
                )
            } else {
                (i.id as usize, *m as isize)
            }
        })
        .collect()
}
pub(super) fn act(id: &str, how: &str) -> Result<(), String> {
    let i = ICONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|i| key(i) == id)
        .cloned()
        .ok_or("Cette icône n'est plus là")?;
    if i.call == 0 {
        return Err("Cette application n'attend pas de clic".into());
    }
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sans cette permission, son menu ne se refermerait pas.
        let mut pid = 0;
        GetWindowThreadProcessId(hw(i.hwnd), Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        for (w, l) in clicks(&i, how, (p.x, p.y)) {
            PostMessageW(Some(hw(i.hwnd)), i.call, WPARAM(w), LPARAM(l))
                .map_err(|e| e.message().to_string())?
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn message(what: u32, hwnd: u32, id: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        for (at, v) in [
            (0, 0x3475_3423),
            (4, what),
            (8, 956),
            (12, hwnd),
            (16, id),
            (20, flags),
            (24, 0x8001),
        ] {
            put(at, v)
        }
        for (k, c) in tip.encode_utf16().enumerate() {
            b[32 + k * 2..34 + k * 2].copy_from_slice(&c.to_le_bytes())
        }
        b
    }
    #[test]
    fn icones_lues() {
        let mut v = vec![];
        let mut go = |b: Vec<u8>| {
            merge(&mut v, parse(&b).unwrap());
            v.clone()
        };
        let all = NIF_MESSAGE.0 | NIF_TIP.0;
        let l = go(message(0, 0xFFFF_0010, 7, all, "Volume : 40 %"));
        assert_eq!(
            (l.len(), l[0].hwnd, l[0].call, l[0].tip.as_str()),
            (1, 0xFFFF_0010u32 as i32 as isize, 0x8001, "Volume : 40 %")
        );
        // Seul ce qui est annoncé change.
        assert_eq!(
            go(message(1, 0xFFFF_0010, 7, NIF_TIP.0, "Muet"))[0].call,
            0x8001
        );
        assert_eq!(go(message(0, 0x20, 7, all, "Autre")).len(), 2);
        assert_eq!(go(message(2, 0xFFFF_0010, 7, 0, "")).len(), 1);
        assert!(parse(&[1, 2, 3]).is_none() && parse(&message(9, 1, 1, 0, "")).is_none());
        assert_eq!(
            clicks(
                &Icon {
                    id: 7,
                    version: 0,
                    ..Default::default()
                },
                "ContextMenu",
                (3, 4)
            ),
            [(7, WM_RBUTTONDOWN as isize), (7, WM_RBUTTONUP as isize)]
        );
        assert_eq!(
            clicks(
                &Icon {
                    id: 7,
                    version: 4,
                    ..Default::default()
                },
                "Activate",
                (3, 4)
            )[2],
            ((4 << 16) | 3, (7 << 16) | NIN_SELECT as isize)
        );
    }
    /// Une vraie icône posée par Windows, reçue puis transmise.
    #[test]
    fn icone_recue() {
        let _t = super::super::win::TURN
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = STATE.set(Shared::demo());
        let s = STATE.get().unwrap();
        // Le suivi des fenêtres, lancé par l'autre essai, lit le même réglage.
        s.get().cfg.hide_taskbar = true;
        let wait = |f: &dyn Fn() -> bool| {
            (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                f()
            })
        };
        assert!(
            wait(&|| {
                tend(true);
                MINE.load(Relaxed) != 0
            }),
            "fenêtre ouverte"
        );
        unsafe {
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("essai"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut n = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: h,
                uID: 42,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_APP + 3,
                hIcon: LoadIconW(None, IDI_WARNING).unwrap(),
                ..Default::default()
            };
            for (k, c) in "Lucarne essaie".encode_utf16().enumerate() {
                n.szTip[k] = c
            }
            let _ = Shell_NotifyIconW(NIM_ADD, &n);
            assert!(
                wait(&|| s.get().tray.iter().any(|t| t.name == "Lucarne essaie")),
                "icône reçue"
            );
            let t = s
                .get()
                .tray
                .iter()
                .find(|t| t.name == "Lucarne essaie")
                .cloned()
                .unwrap();
            assert!(
                std::fs::metadata(t.icon.trim_start_matches("file:")).is_ok_and(|m| m.len() > 100),
                "image gardée"
            );
            act(&t.id, "ContextMenu").unwrap();
            let mut m = MSG::default();
            assert!(
                PeekMessageW(&mut m, Some(h), WM_APP + 3, WM_APP + 3, PM_REMOVE).as_bool()
                    && m.lParam.0 == WM_RBUTTONDOWN as isize,
                "clic transmis"
            );
            let _ = Shell_NotifyIconW(NIM_DELETE, &n);
            assert!(
                wait(&|| !s.get().tray.iter().any(|t| t.name == "Lucarne essaie")),
                "icône retirée"
            );
            let _ = DestroyWindow(h);
        }
        s.get().cfg.hide_taskbar = false;
        taskbar(false);
        assert!(
            wait(&|| {
                tend(false);
                MINE.load(Relaxed) == 0
            }),
            "la vraie barre reprend sa place"
        );
        // Éteint puis rallumé aussitôt : la zone revient toujours, et se ferme toujours.
        for i in 0..20 {
            for on in [true, false, true] {
                tend(on);
                std::thread::sleep(Duration::from_millis(i % 4));
            }
            assert!(wait(&|| MINE.load(Relaxed) != 0), "rallumée, tour {i}");
            tend(false);
            assert!(
                wait(&|| MINE.load(Relaxed) == 0 && !RUN.load(Relaxed)),
                "éteinte, tour {i}"
            );
        }
    }
}
