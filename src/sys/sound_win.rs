//! Son et batterie sous Windows : le système prévient, rien n'est relu en boucle.
use super::win::*;
use crate::state::*;
use std::{collections::HashMap, path::Path, time::Duration};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{Endpoints::*, *},
        System::{Com::*, Power::*},
    },
    core::{BOOL, GUID, Interface, PCWSTR, Ref, Result as R, implement},
};

/// Ce que Windows appelle quand un volume, une sortie ou une application change. Il ne fait que réveiller la lecture.
#[implement(
    IAudioEndpointVolumeCallback,
    IMMNotificationClient,
    IAudioSessionNotification,
    IAudioSessionEvents
)]
struct Ear;
fn heard() -> R<()> {
    SOUND.ring();
    Ok(())
}
impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> R<()> {
        super::win::BUBBLE.volume();
        heard()
    }
}
impl IMMNotificationClient_Impl for Ear_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> R<()> {
        DEVICES.ring();
        heard()
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> R<()> {
        DEVICES.ring();
        heard()
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> R<()> {
        DEVICES.ring();
        heard()
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> R<()> {
        DEVICES.ring();
        heard()
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> R<()> {
        Ok(())
    }
}
impl IAudioSessionNotification_Impl for Ear_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> R<()> {
        heard()
    }
}
impl IAudioSessionEvents_Impl for Ear_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> R<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> R<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> R<()> {
        heard()
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> R<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> R<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> R<()> {
        heard()
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> R<()> {
        heard()
    }
}
/// La sortie ou l'entrée a changé : il faut tout réabonner.
static DEVICES: Bell = Bell::new();

fn devices() -> R<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn endpoint(cap: bool) -> R<IMMDevice> {
    unsafe { devices()?.GetDefaultAudioEndpoint(if cap { eCapture } else { eRender }, eConsole) }
}
fn volume_of(cap: bool) -> R<IAudioEndpointVolume> {
    unsafe { endpoint(cap)?.Activate(CLSCTX_ALL, None) }
}
fn manager(cap: bool) -> R<IAudioSessionManager2> {
    unsafe { endpoint(cap)?.Activate(CLSCTX_ALL, None) }
}

/// Sessions audio : une par application qui a joué du son.
type Session = (IAudioSessionControl2, ISimpleAudioVolume);
fn sessions(m: &IAudioSessionManager2) -> R<Vec<Session>> {
    unsafe {
        let l = m.GetSessionEnumerator()?;
        Ok((0..l.GetCount()?)
            .filter_map(|i| {
                let c = l.GetSession(i).ok()?;
                Some((c.cast().ok()?, c.cast().ok()?))
            })
            .collect())
    }
}
fn streams(v: &[Session]) -> Vec<Stream> {
    v.iter()
        .filter_map(|(c, v)| unsafe {
            let pid = c.GetProcessId().ok().filter(|p| *p != 0)?;
            let st = c
                .GetState()
                .ok()
                .filter(|s| *s != AudioSessionStateExpired)?;
            let exe = exe_of_pid(pid);
            let name = Path::new(&exe).file_stem()?.to_string_lossy().into_owned();
            Some(Stream {
                id: pid.to_string(),
                name,
                exe,
                pids: vec![pid],
                vol: v.GetMasterVolume().ok()?,
                muted: v.GetMute().ok()?.as_bool(),
                live: st == AudioSessionStateActive,
            })
        })
        .collect()
}

/// Ceux qui écoutent le micro en ce moment, Lucarne exceptée.
fn listeners(v: &[Session]) -> Vec<String> {
    let mut l: Vec<String> = v
        .iter()
        .filter_map(|(c, _)| unsafe {
            let on = c.GetState().is_ok_and(|s| s == AudioSessionStateActive);
            let pid = c.GetProcessId().ok()?;
            if !on || pid == 0 || pid == std::process::id() {
                return None;
            }
            let exe = exe_of_pid(pid);
            Some(Path::new(&exe).file_stem()?.to_string_lossy().into_owned())
        })
        .collect();
    l.sort();
    l.dedup();
    l
}

/// Les abonnements à la sortie et à l'entrée en cours.
struct Heard {
    out: Option<IAudioEndpointVolume>,
    mic: Option<IAudioEndpointVolume>,
    apps: [Option<IAudioSessionManager2>; 2], // celles qu'on entend, l'entrée par défaut
    mics: Vec<IAudioSessionManager2>,         // toutes les entrées actives, pas seulement eConsole
    known: HashMap<String, IAudioSessionControl2>,
    ear: Ear_,
}
fn capture_managers() -> Vec<IAudioSessionManager2> {
    unsafe {
        let Ok(list) = devices() else {
            return vec![];
        };
        let Ok(all) = list.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else {
            return vec![];
        };
        let n = all.GetCount().unwrap_or(0);
        (0..n)
            .filter_map(|i| {
                let d = all.Item(i).ok()?;
                d.Activate(CLSCTX_ALL, None).ok()
            })
            .collect()
    }
}
type Ear_ = (
    IAudioEndpointVolumeCallback,
    IAudioSessionNotification,
    IAudioSessionEvents,
);
impl Heard {
    fn new() -> Heard {
        let ear: Ear_ = (Ear.into(), Ear.into(), Ear.into());
        let (out, mic) = (volume_of(false).ok(), volume_of(true).ok());
        let apps = [false, true].map(|cap| manager(cap).ok());
        let mics = capture_managers();
        unsafe {
            for v in [&out, &mic].into_iter().flatten() {
                let _ = v.RegisterControlChangeNotify(&ear.0);
            }
            for m in apps.iter().flatten() {
                let _ = m.RegisterSessionNotification(&ear.1);
            }
            for m in &mics {
                let _ = m.RegisterSessionNotification(&ear.1);
            }
        }
        Heard {
            out,
            mic,
            apps,
            mics,
            known: HashMap::new(),
            ear,
        }
    }
    /// Une application de plus : suivie à son tour. Une de moins : oubliée.
    fn sessions(&mut self) -> [Vec<Session>; 2] {
        let mut ears = Vec::new();
        for m in &self.mics {
            ears.extend(sessions(m).unwrap_or_default());
        }
        if ears.is_empty() {
            ears = self.apps[1]
                .as_ref()
                .and_then(|m| sessions(m).ok())
                .unwrap_or_default();
        }
        let v = [
            self.apps[0]
                .as_ref()
                .and_then(|m| sessions(m).ok())
                .unwrap_or_default(),
            ears,
        ];
        let id = |c: &IAudioSessionControl2| unsafe {
            let p = c.GetSessionInstanceIdentifier().ok()?;
            Some(take(p))
        };
        let now: HashMap<String, &IAudioSessionControl2> =
            (v.iter().flatten().filter_map(|(c, _)| Some((id(c)?, c)))).collect();
        self.known.retain(|k, c| {
            now.contains_key(k) || {
                unsafe {
                    let _ = c.UnregisterAudioSessionNotification(&self.ear.2);
                }
                false
            }
        });
        for (k, c) in now {
            if !self.known.contains_key(&k)
                && unsafe { c.RegisterAudioSessionNotification(&self.ear.2) }.is_ok()
            {
                self.known.insert(k, c.clone());
            }
        }
        v
    }
}
impl Drop for Heard {
    fn drop(&mut self) {
        unsafe {
            for v in [&self.out, &self.mic].into_iter().flatten() {
                let _ = v.UnregisterControlChangeNotify(&self.ear.0);
            }
            for m in self.apps.iter().flatten() {
                let _ = m.UnregisterSessionNotification(&self.ear.1);
            }
            for m in &self.mics {
                let _ = m.UnregisterSessionNotification(&self.ear.1);
            }
            for c in self.known.values() {
                let _ = c.UnregisterAudioSessionNotification(&self.ear.2);
            }
        }
    }
}
fn battery() -> Option<(f32, bool)> {
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }
        .ok()
        .filter(|_| p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100)
        .map(|_| (p.BatteryLifePercent as f32 / 100.0, p.ACLineStatus == 1))
}
pub(super) fn status_loop(s: &S) {
    let list = devices().ok();
    let ear: IMMNotificationClient = Ear.into();
    if let Some(l) = &list {
        let _ = unsafe { l.RegisterEndpointNotificationCallback(&ear) };
    }
    let mut h = Heard::new();
    loop {
        let [all, ears] = h.sessions();
        let (v, m, mm) = unsafe {
            (
                h.out
                    .as_ref()
                    .and_then(|a| a.GetMasterVolumeLevelScalar().ok()),
                h.out.as_ref().and_then(|a| a.GetMute().ok()),
                h.mic.as_ref().and_then(|a| a.GetMute().ok()),
            )
        };
        let (bat, apps, by) = (battery(), streams(&all), listeners(&ears));
        s.update(|d| {
            let mut x = d.status.clone();
            if let Some(v) = v {
                x.vol = v
            }
            x.muted = m.is_some_and(|m| m.as_bool());
            x.mic_muted = mm.is_some_and(|m| m.as_bool());
            x.battery = bat;
            x.mic_by = by;
            let c = x != d.status || d.streams != apps;
            (d.status, d.streams) = (x, apps);
            c
        });
        // Un curseur de volume qu'on glisse prévient sans cesse.
        SOUND.wait(Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(30));
        if DEVICES.wait(Duration::ZERO) {
            drop(h);
            h = Heard::new()
        }
    }
}

// ---------- barres de musique ----------
/// Le son qui sort du PC, lu sur la sortie en cours (« loopback ») : le micro n'est jamais ouvert.
pub(super) struct Listen {
    client: IAudioClient,
    cap: IAudioCaptureClient,
    rate: f32,
    voices: usize,
    float: bool,
    id: String,
    seen: std::time::Instant,
}
fn id_of(d: &IMMDevice) -> R<String> {
    unsafe { Ok(take(d.GetId()?)) }
}
impl Listen {
    pub(super) fn open(_: &S) -> Result<Listen, String> {
        Self::tap().map_err(text)
    }
    fn tap() -> R<Listen> {
        unsafe {
            let d = endpoint(false)?;
            let client: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
            let f = client.GetMixFormat()?;
            // Le format de mélange de Windows : 32 bits flottants, sauf très vieux pilote. Structure compactée : tout se copie.
            let (rate, voices, bits, tag) = (
                (*f).nSamplesPerSec,
                (*f).nChannels,
                (*f).wBitsPerSample,
                (*f).wFormatTag,
            );
            let float = tag == 3
                || (tag == 0xFFFE && (*f).cbSize >= 22 && {
                    let x = f as *const WAVEFORMATEXTENSIBLE;
                    std::ptr::addr_of!((*x).SubFormat).read_unaligned().data1 == 3
                });
            // 200 ms d'avance : on vient lire quand on veut, sans être réveillé à chaque paquet.
            let done = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000,
                0,
                f,
                None,
            );
            CoTaskMemFree(Some(f as *const _));
            done?;
            if !(float && bits == 32) && bits != 16 {
                return Err(windows::core::Error::new(
                    AUDCLNT_E_UNSUPPORTED_FORMAT,
                    "format de son inconnu",
                ));
            }
            let cap = client.GetService()?;
            client.Start()?;
            Ok(Listen {
                client,
                cap,
                rate: rate as f32,
                voices: voices.max(1) as usize,
                float,
                id: id_of(&d)?,
                seen: std::time::Instant::now(),
            })
        }
    }
    fn drain(&mut self, out: &mut Vec<f32>) -> R<()> {
        unsafe {
            while self.cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                let (n, all) = (n as usize, n as usize * self.voices);
                // Une seule voie : la moyenne de toutes.
                if p.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    out.resize(out.len() + n, 0.0)
                } else if self.float {
                    out.extend(
                        std::slice::from_raw_parts(p as *const f32, all)
                            .chunks_exact(self.voices)
                            .map(|c| c.iter().sum::<f32>() / c.len() as f32),
                    )
                } else {
                    out.extend(
                        std::slice::from_raw_parts(p as *const i16, all)
                            .chunks_exact(self.voices)
                            .map(|c| {
                                c.iter().map(|x| *x as f32 / 32768.0).sum::<f32>() / c.len() as f32
                            }),
                    )
                }
                self.cap.ReleaseBuffer(n as u32)?;
            }
        }
        Ok(())
    }
}
impl crate::spectrum::Tap for Listen {
    fn rate(&self) -> f32 {
        self.rate
    }
    fn read(&mut self, out: &mut Vec<f32>, calm: bool) -> Result<(), String> {
        // Rien n'arrive quand rien ne joue : dans le silence, on vient voir moins souvent.
        std::thread::sleep(Duration::from_millis(if calm { 150 } else { 33 }));
        if self.seen.elapsed() > Duration::from_secs(1) {
            self.seen = std::time::Instant::now();
            if endpoint(false).and_then(|d| id_of(&d)).map_err(text)? != self.id {
                return Err("la sortie a changé".into());
            }
        }
        self.drain(out).map_err(text)
    }
}
impl Drop for Listen {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

// ---------- sons de Lucarne ----------
/// Joue les sons de Lucarne tant que `mix` en a. Windows convertit lui-même vers le format de la carte.
pub fn play(mix: &mut crate::haptic::Mix) -> Result<(), String> {
    fn go(mix: &mut crate::haptic::Mix) -> R<()> {
        const RATE: u32 = crate::haptic::RATE;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let to = endpoint(false)?;
            let client: IAudioClient = to.Activate(CLSCTX_ALL, None)?;
            let id = id_of(&to)?;
            let (mut seen, mut moved) = (std::time::Instant::now(), std::time::Instant::now());
            let lost =
                |why: &str| Err(windows::core::Error::new(AUDCLNT_E_DEVICE_INVALIDATED, why));
            let f = WAVEFORMATEX {
                wFormatTag: 3, // 32 bits flottants
                nChannels: 1,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 4,
                nBlockAlign: 4,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                400_000, // 40 ms, en centaines de nanosecondes
                0,
                &f,
                None,
            )?;
            let (room, out): (u32, IAudioRenderClient) =
                (client.GetBufferSize()?, client.GetService()?);
            // On ne garde que 20 ms d'avance : un cran s'entend au moment du geste.
            let ahead = room.min(RATE / 50);
            let mut on = false;
            loop {
                let n = ahead.saturating_sub(client.GetCurrentPadding()?);
                let mut more = true;
                // Un autre casque ou une autre enceinte a pris la main, ou celle-ci ne joue plus : on la rouvre.
                if seen.elapsed() > Duration::from_millis(500) {
                    seen = std::time::Instant::now();
                    if id_of(&endpoint(false)?)? != id {
                        return lost("son : la sortie a changé");
                    }
                }
                if moved.elapsed() > Duration::from_millis(1500) {
                    return lost("son : la sortie ne répond plus");
                }
                if n > 0 {
                    moved = std::time::Instant::now();
                    let p = out.GetBuffer(n)?;
                    more = mix.fill(std::slice::from_raw_parts_mut(p as *mut f32, n as usize));
                    out.ReleaseBuffer(n, 0)?;
                }
                if !std::mem::replace(&mut on, true) {
                    client.Start()?
                }
                if !more {
                    return client.Stop();
                }
                std::thread::sleep(Duration::from_millis(5))
            }
        }
    }
    go(mix).map_err(text)
}

// ---------- réglages ----------
fn text(e: windows::core::Error) -> String {
    e.message().to_string()
}
pub(super) fn volume(v: f32) -> Result<(), String> {
    unsafe {
        volume_of(false)
            .and_then(|a| a.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null()))
            .map_err(text)
    }
}
pub(super) fn mute(mic: bool) -> Result<(), String> {
    unsafe {
        volume_of(mic)
            .and_then(|a| a.SetMute(!a.GetMute()?.as_bool(), std::ptr::null()))
            .map_err(text)
    }
}
fn each(ids: &[String], f: impl Fn(&ISimpleAudioVolume) -> R<()>) -> Result<(), String> {
    let mut n = 0;
    for (c, v) in manager(false).and_then(|m| sessions(&m)).map_err(text)? {
        if unsafe { c.GetProcessId() }.is_ok_and(|p| ids.contains(&p.to_string())) {
            f(&v).map_err(text)?;
            n += 1
        }
    }
    if n > 0 {
        Ok(())
    } else {
        Err("Cette application ne joue plus de son".into())
    }
}
pub(super) fn stream_volume(ids: &[String], x: f32) -> Result<(), String> {
    each(ids, |a| unsafe {
        a.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null())
    })
}
pub(super) fn stream_mute(ids: &[String], on: bool) -> Result<(), String> {
    each(ids, |a| unsafe { a.SetMute(on, std::ptr::null()) })
}
