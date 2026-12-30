//! Sondes Windows : qui tient un fichier ou un port, carte graphique, pause, démarrage.
use std::{
    collections::HashMap,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::*,
        NetworkManagement::IpHelper::*,
        System::{LibraryLoader::*, Performance::*, Registry::*, RestartManager::*, Threading::*},
    },
    core::{HSTRING, PCWSTR, PWSTR, s, w},
};

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn text(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// Demande à ces programmes de fermer leurs fenêtres. Faux : aucun n'en a, ou aucune n'a voulu de la demande.
pub fn close(ids: &[u32]) -> bool {
    use windows::{Win32::UI::WindowsAndMessaging::*, core::BOOL};
    struct Ask<'a>(&'a [u32], bool);
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // La demande vit le temps de cet appel, et Windows ne parcourt les fenêtres que pendant lui.
        let a = unsafe { &mut *(l.0 as *mut Ask) };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            // Une boîte de dialogue suit la fenêtre qui l'a ouverte.
            if a.0.contains(&pid)
                && IsWindowVisible(h).as_bool()
                && GetWindow(h, GW_OWNER).is_err()
                && PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
            {
                a.1 = true
            }
        }
        true.into()
    }
    let mut a = Ask(ids, false);
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut a as *mut _ as isize));
    }
    a.1
}

/// Le Gestionnaire de redémarrage de Windows sait quels programmes tiennent un fichier.
pub fn users_of(path: &Path) -> Vec<(u32, String)> {
    // Il ne connaît que les fichiers : pour un dossier, on interroge ce qu'il contient directement.
    let files: Vec<Vec<u16>> = if path.is_dir() {
        std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .take(500)
            .map(|p| wide(&p))
            .collect()
    } else {
        vec![wide(path)]
    };
    if files.is_empty() {
        return vec![];
    }
    let names: Vec<PCWSTR> = files.iter().map(|f| PCWSTR(f.as_ptr())).collect();
    let mut out = vec![];
    unsafe {
        let mut h = 0u32;
        let mut k = [0u16; 64];
        if RmStartSession(&mut h, None, PWSTR(k.as_mut_ptr())) != ERROR_SUCCESS {
            return out;
        }
        if RmRegisterResources(h, Some(&names), None, None) == ERROR_SUCCESS {
            let mut v = vec![RM_PROCESS_INFO::default(); 64];
            let (mut need, mut n, mut why) = (0u32, v.len() as u32, 0u32);
            if RmGetList(h, &mut need, &mut n, Some(v.as_mut_ptr()), &mut why) == ERROR_SUCCESS {
                out = v[..n as usize]
                    .iter()
                    .map(|p| (p.Process.dwProcessId, text(&p.strAppName)))
                    .collect();
            }
        }
        let _ = RmEndSession(h);
    }
    out
}
pub fn port_users(port: u16) -> Vec<u32> {
    let mut v = vec![];
    // Lignes de 6 mots (IPv4) ou de 56 octets (IPv6), précédées de leur nombre.
    for (af, row, at_port, at_pid) in [(2u32, 24usize, 8usize, 20usize), (23, 56, 20, 52)] {
        unsafe {
            let mut n = 0u32;
            GetExtendedTcpTable(None, &mut n, false, af, TCP_TABLE_OWNER_PID_LISTENER, 0);
            if n < 4 {
                continue;
            }
            let mut b = vec![0u32; n as usize / 4 + 64];
            n = b.len() as u32 * 4;
            if GetExtendedTcpTable(
                Some(b.as_mut_ptr() as *mut _),
                &mut n,
                false,
                af,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            ) != 0
            {
                continue;
            }
            for i in 0..b[0] as usize {
                let at = |o: usize| b.get((4 + i * row + o) / 4).copied().unwrap_or(0);
                if u16::from_be(at(at_port) as u16) == port {
                    v.push(at(at_pid))
                }
            }
        }
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// Sous Windows, le programme et son parent suffisent à trouver l'application.
#[derive(Default, Clone, Debug)]
pub struct Origin {
    pub unit: Option<String>,
    pub tag: Option<String>,
    pub mine: bool,
}
pub fn origin(pid: u32) -> Origin {
    Origin {
        mine: exe(pid).is_some_and(|p| !p.to_string_lossy().to_lowercase().contains("\\windows\\")),
        ..Default::default()
    }
}
pub fn shared(_: u32) -> u64 {
    0
}
pub fn pressure() -> Option<[f32; 3]> {
    None
}
pub fn zram() -> bool {
    false
}
pub fn real_net(_: &str) -> bool {
    true
}

#[derive(Default, Clone)]
pub struct GpuUse {
    pub busy: f32,
    pub mem: u64,
    pub total: u64,
    pub temp: Option<f32>,
    pub per: HashMap<u32, f32>,
}
/// Compteurs de performance « GPU Engine », les mêmes que ceux du Gestionnaire des tâches.
#[derive(Default)]
pub struct Gpu {
    q: Option<(PDH_HQUERY, PDH_HCOUNTER, PDH_HCOUNTER)>,
    tried: bool,
}
impl Gpu {
    fn values(c: PDH_HCOUNTER) -> Vec<(String, f64)> {
        unsafe {
            let (mut size, mut n) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, None);
            if size == 0 {
                return vec![];
            }
            // Les noms suivent les entrées dans le même tampon : on garde l'alignement.
            let mut b = vec![
                PDH_FMT_COUNTERVALUE_ITEM_W::default();
                size as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1
            ];
            if PdhGetFormattedCounterArrayW(
                c,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut n,
                Some(b.as_mut_ptr()),
            ) != 0
            {
                return vec![];
            }
            b[..n as usize]
                .iter()
                .filter(|x| x.FmtValue.CStatus <= 1)
                .map(|x| {
                    (
                        x.szName.to_string().unwrap_or_default(),
                        x.FmtValue.Anonymous.doubleValue,
                    )
                })
                .collect()
        }
    }
    pub fn read(&mut self) -> Option<GpuUse> {
        unsafe {
            if !std::mem::replace(&mut self.tried, true) {
                let (mut q, mut a, mut b) = (
                    PDH_HQUERY::default(),
                    PDH_HCOUNTER::default(),
                    PDH_HCOUNTER::default(),
                );
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) == 0 {
                    if PdhAddEnglishCounterW(
                        q,
                        w!("\\GPU Engine(*)\\Utilization Percentage"),
                        0,
                        &mut a,
                    ) == 0
                    {
                        PdhAddEnglishCounterW(
                            q,
                            w!("\\GPU Adapter Memory(*)\\Dedicated Usage"),
                            0,
                            &mut b,
                        );
                        PdhCollectQueryData(q);
                        self.q = Some((q, a, b));
                    } else {
                        PdhCloseQuery(q);
                    }
                }
                return None;
            }
            let (q, a, b) = self.q?;
            if PdhCollectQueryData(q) != 0 {
                return None;
            }
            let mut g = GpuUse::default();
            // Un moteur (3D, vidéo, copie…) est partagé : on additionne par moteur puis on garde le plus chargé.
            let mut eng: HashMap<String, f32> = HashMap::new();
            for (n, v) in Self::values(a) {
                let v = v as f32 / 100.0;
                let mut p = n.strip_prefix("pid_").unwrap_or("").splitn(2, '_');
                let (Some(pid), Some(e)) = (p.next().and_then(|p| p.parse::<u32>().ok()), p.next())
                else {
                    continue;
                };
                *g.per.entry(pid).or_default() += v;
                *eng.entry(e.to_owned()).or_default() += v;
            }
            if eng.is_empty() {
                return None;
            }
            g.busy = eng.into_values().fold(0.0, f32::max).min(1.0);
            g.mem = Self::values(b).into_iter().map(|v| v.1).fold(0.0, f64::max) as u64;
            Some(g)
        }
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        if let Some((q, ..)) = self.q {
            unsafe {
                PdhCloseQuery(q);
            }
        }
    }
}

pub fn pause(pid: u32, on: bool) -> bool {
    type F = unsafe extern "system" fn(HANDLE) -> i32;
    unsafe {
        let Ok(m) = GetModuleHandleW(w!("ntdll.dll")) else {
            return false;
        };
        let Some(f) = GetProcAddress(
            m,
            if on {
                s!("NtSuspendProcess")
            } else {
                s!("NtResumeProcess")
            },
        ) else {
            return false;
        };
        let f: F = std::mem::transmute(f);
        let Ok(h) = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid) else {
            return false;
        };
        let r = f(h);
        let _ = CloseHandle(h);
        r >= 0
    }
}
pub fn vital(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "system",
        "registry",
        "smss.exe",
        "csrss.exe",
        "wininit.exe",
        "winlogon.exe",
        "services.exe",
        "lsass.exe",
        "svchost.exe",
        "dwm.exe",
        "explorer.exe",
        "fontdrvhost.exe",
        "sihost.exe",
        "ctfmon.exe",
        "audiodg.exe",
        "lucarne.exe",
    ]
    .contains(&n.as_str())
}
pub fn exe(pid: u32) -> Option<PathBuf> {
    Some(super::exe_of_pid(pid))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

// ---------- démarrage ----------
#[derive(Clone, Debug, PartialEq)]
pub struct Startup {
    pub id: String,
    pub name: String,
    pub cmd: String,
    pub on: bool,
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const OK: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\";

/// Windows note ici les programmes coupés depuis le Gestionnaire des tâches : premier octet impair = coupé.
fn approved(root: HKEY, sub: &str, name: &str) -> bool {
    let mut b = [0u8; 12];
    let mut n = 12u32;
    unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(format!("{OK}{sub}")),
            &HSTRING::from(name),
            RRF_RT_REG_BINARY,
            None,
            Some(b.as_mut_ptr() as *mut _),
            Some(&mut n),
        )
    }
    .is_err()
        || b[0] & 1 == 0
}
fn values(root: HKEY) -> Vec<(String, String)> {
    let mut v = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(RUN), None, KEY_READ, &mut k).is_err() {
            return v;
        }
        for i in 0.. {
            let (mut n, mut d) = ([0u16; 512], vec![0u8; 8192]);
            let (mut nl, mut dl) = (n.len() as u32, d.len() as u32);
            if RegEnumValueW(
                k,
                i,
                Some(PWSTR(n.as_mut_ptr())),
                &mut nl,
                None,
                None,
                Some(d.as_mut_ptr()),
                Some(&mut dl),
            )
            .is_err()
            {
                break;
            }
            let c: Vec<u16> = d[..dl as usize]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            v.push((text(&n), text(&c)));
        }
        let _ = RegCloseKey(k);
    }
    v
}
pub fn startup() -> Vec<Startup> {
    let mut v = vec![];
    for (t, root) in [("u", HKEY_CURRENT_USER), ("m", HKEY_LOCAL_MACHINE)] {
        for (n, c) in values(root) {
            v.push(Startup {
                on: approved(root, "Run", &n),
                id: format!("{t}{n}"),
                name: n,
                cmd: c,
            })
        }
    }
    if let Some(d) = std::env::var_os("APPDATA") {
        for e in std::fs::read_dir(
            PathBuf::from(d).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"),
        )
        .into_iter()
        .flatten()
        .flatten()
        {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            v.push(Startup {
                on: approved(HKEY_CURRENT_USER, "StartupFolder", &n),
                id: format!("f{n}"),
                name: n.trim_end_matches(".lnk").into(),
                cmd: e.path().display().to_string(),
            });
        }
    }
    v.sort_by_key(|e| e.name.to_lowercase());
    v
}
pub fn set_startup(e: &Startup, on: bool) -> Result<(), String> {
    let (t, n) = e.id.split_at(1);
    let (root, sub) = match t {
        "m" => (HKEY_LOCAL_MACHINE, "Run"),
        "f" => (HKEY_CURRENT_USER, "StartupFolder"),
        _ => (HKEY_CURRENT_USER, "Run"),
    };
    let mut b = [0u8; 12];
    b[0] = if on { 2 } else { 3 };
    unsafe {
        RegSetKeyValueW(
            root,
            &HSTRING::from(format!("{OK}{sub}")),
            &HSTRING::from(n),
            REG_BINARY.0,
            Some(b.as_ptr() as *const _),
            12,
        )
    }
    .ok()
    .map_err(|x| {
        if t == "m" {
            "Réglé pour tous les comptes : il faut les droits d'administrateur".into()
        } else {
            x.message().to_string()
        }
    })
}
