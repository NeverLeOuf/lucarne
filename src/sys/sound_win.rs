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
fn manager() -> R<IAudioSessionManager2> {
    unsafe { endpoint(false)?.Activate(CLSCTX_ALL, None) }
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

/// Les abonnements à la sortie et à l'entrée en cours.
struct Heard {
    out: Option<IAudioEndpointVolume>,
    mic: Option<IAudioEndpointVolume>,
    apps: Option<IAudioSessionManager2>,
    known: HashMap<String, IAudioSessionControl2>,
    ear: Ear_,
}
type Ear_ = (
    IAudioEndpointVolumeCallback,
    IAudioSessionNotification,
    IAudioSessionEvents,
);
impl Heard {
    fn new() -> Heard {
        let ear: Ear_ = (Ear.into(), Ear.into(), Ear.into());
        let (out, mic, apps) = (volume_of(false).ok(), volume_of(true).ok(), manager().ok());
        unsafe {
            for v in [&out, &mic].into_iter().flatten() {
                let _ = v.RegisterControlChangeNotify(&ear.0);
            }
            if let Some(m) = &apps {
                let _ = m.RegisterSessionNotification(&ear.1);
            }
        }
        Heard {
            out,
            mic,
            apps,
            known: HashMap::new(),
            ear,
        }
    }
    /// Une application de plus : suivie à son tour. Une de moins : oubliée.
    fn sessions(&mut self) -> Vec<Session> {
        let v = self
            .apps
            .as_ref()
            .and_then(|m| sessions(m).ok())
            .unwrap_or_default();
        let id = |c: &IAudioSessionControl2| unsafe {
            let p = c.GetSessionInstanceIdentifier().ok()?;
            Some(take(p))
        };
        let now: HashMap<String, &IAudioSessionControl2> =
            v.iter().filter_map(|(c, _)| Some((id(c)?, c))).collect();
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
            if let Some(m) = &self.apps {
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
        let all = h.sessions();
        let (v, m, mm) = unsafe {
            (
                h.out
                    .as_ref()
                    .and_then(|a| a.GetMasterVolumeLevelScalar().ok()),
                h.out.as_ref().and_then(|a| a.GetMute().ok()),
                h.mic.as_ref().and_then(|a| a.GetMute().ok()),
            )
        };
        let (bat, apps) = (battery(), streams(&all));
        s.update(|d| {
            let mut x = d.status.clone();
            if let Some(v) = v {
                x.vol = v
            }
            x.muted = m.is_some_and(|m| m.as_bool());
            x.mic_muted = mm.is_some_and(|m| m.as_bool());
            x.battery = bat;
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
    for (c, v) in manager().and_then(|m| sessions(&m)).map_err(text)? {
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
