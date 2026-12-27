//! Casques Bluetooth et choix de la sortie sous Windows : le système prévient, rien n'est relu en boucle.
use super::win::*;
use crate::{
    headset::{Headset, seen},
    state::S,
};
use std::time::Duration;
use windows::{
    Devices::{
        Bluetooth::{
            BluetoothConnectionStatus, BluetoothDevice, BluetoothMajorClass, BluetoothMinorClass,
        },
        Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher},
    },
    Foundation::{IPropertyValue, TypedEventHandler},
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, FunctionDiscovery::*},
        Foundation::{DEVPROPKEY, PROPERTYKEY},
        Media::Audio::*,
        System::Com::{StructuredStorage::*, *},
    },
    core::{
        GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Result as R, implement, interface,
    },
};

static HEADS: Bell = Bell::new();
const HOME: &str = "System.Devices.Aep.ContainerId";
/// Le niveau que Windows montre dans ses réglages, posé sur un des morceaux de l'appareil.
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};

#[implement(IMMNotificationClient)]
struct Ear;
impl IMMNotificationClient_Impl for Ear_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> R<()> {
        HEADS.ring();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> R<()> {
        HEADS.ring();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> R<()> {
        HEADS.ring();
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> R<()> {
        HEADS.ring();
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> R<()> {
        Ok(())
    }
}

/// Une sortie en service, et l'appareil dont elle fait partie.
struct Out {
    id: String,
    name: String,
    home: Option<GUID>,
    call: bool, // sortie d'appel, au son étroit (Windows 10 en donne deux par casque)
}
fn list() -> R<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn outs(l: &IMMDeviceEnumerator) -> R<Vec<Out>> {
    unsafe {
        let v = l.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        Ok((0..v.GetCount()?)
            .filter_map(|i| {
                let d = v.Item(i).ok()?;
                let p = d.OpenPropertyStore(STGM_READ).ok()?;
                Some(Out {
                    id: take(d.GetId().ok()?),
                    name: take(
                        PropVariantToStringAlloc(&p.GetValue(&PKEY_Device_FriendlyName).ok()?)
                            .ok()?,
                    ),
                    home: p
                        .GetValue(&PKEY_Device_ContainerId)
                        .and_then(|x| PropVariantToGUID(&x))
                        .ok(),
                    call: p
                        .GetValue(&PKEY_AudioEndpoint_FormFactor)
                        .and_then(|x| PropVariantToUInt32(&x))
                        .is_ok_and(|x| x == Headset_ as u32),
                })
            })
            .collect())
    }
}
#[allow(non_upper_case_globals)]
const Headset_: i32 = windows::Win32::Media::Audio::Headset.0;

/// Le niveau de batterie, cherché parmi les morceaux de l'appareil : seul l'un d'eux le porte.
fn battery(addr: &str) -> Option<u8> {
    ["BTHENUM", "BTHLE", "BTHHFENUM"]
        .iter()
        .find_map(|root| unsafe {
            let (root, mut n) = (HSTRING::from(*root), 0);
            let how = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
            if CM_Get_Device_ID_List_SizeW(&mut n, &root, how) != CR_SUCCESS {
                return None;
            }
            let mut b = vec![0u16; n as usize];
            if CM_Get_Device_ID_ListW(&root, &mut b, how) != CR_SUCCESS {
                return None;
            }
            b.split(|c| *c == 0)
                .map(String::from_utf16_lossy)
                .filter(|id| id.to_uppercase().contains(addr))
                .find_map(|id| {
                    let (mut node, mut kind, mut v, mut n) = (0, Default::default(), [0u8; 4], 4);
                    (CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL)
                        == CR_SUCCESS
                        && CM_Get_DevNode_PropertyW(
                            node,
                            &BATTERY,
                            &mut kind,
                            Some(v.as_mut_ptr()),
                            &mut n,
                            0,
                        ) == CR_SUCCESS
                        && n == 1
                        && v[0] <= 100)
                        .then_some(v[0])
                })
        })
}

/// Un appareil connecté, tel que Windows le décrit.
struct Near {
    name: String,
    addr: String,
    home: Option<GUID>,
    audio: bool,
    speaker: bool,
}
fn near(sel: &HSTRING) -> R<Vec<Near>> {
    let v = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(
        sel,
        &windows::Foundation::Collections::IIterable::<HSTRING>::from(vec![HSTRING::from(HOME)]),
    )?
    .join()?;
    Ok(v.into_iter()
        .filter_map(|i| {
            let d = BluetoothDevice::FromIdAsync(&i.Id().ok()?)
                .ok()?
                .join()
                .ok()?;
            Some(Near {
                name: d.Name().ok()?.to_string_lossy(),
                addr: format!("{:012X}", d.BluetoothAddress().ok()?),
                home: i
                    .Properties()
                    .and_then(|p| p.Lookup(&HSTRING::from(HOME)))
                    .and_then(|x| x.cast::<IPropertyValue>()?.GetGuid())
                    .ok(),
                audio: d.ClassOfDevice().and_then(|c| c.MajorClass())
                    == Ok(BluetoothMajorClass::AudioVideo),
                speaker: d
                    .ClassOfDevice()
                    .and_then(|c| c.MinorClass())
                    .is_ok_and(|m| {
                        [
                            BluetoothMinorClass::AudioVideoLoudspeaker,
                            BluetoothMinorClass::AudioVideoPortableAudio,
                            BluetoothMinorClass::AudioVideoCarAudio,
                            BluetoothMinorClass::AudioVideoHifiAudioDevice,
                        ]
                        .contains(&m)
                    }),
            })
        })
        .collect())
}
/// Prévient quand un appareil se connecte ou s'en va.
fn watch(sel: &HSTRING) -> R<DeviceWatcher> {
    let w = DeviceInformation::CreateWatcherAqsFilter(sel)?;
    w.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        |_, _| {
            HEADS.ring();
            Ok(())
        },
    ))?;
    let gone = || {
        TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, _| {
            HEADS.ring();
            Ok(())
        })
    };
    w.Removed(&gone())?;
    // Sans abonnement aux changements, Windows n'annonce plus rien après la première liste.
    w.Updated(&gone())?;
    w.Start()?;
    Ok(w)
}

pub(super) fn follow(s: &S) {
    let sel = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
        BluetoothConnectionStatus::Connected,
    );
    let _watch = sel.as_ref().ok().and_then(|x| watch(x).ok());
    let list = list().ok();
    let ear: IMMNotificationClient = Ear.into();
    if let Some(l) = &list {
        let _ = unsafe { l.RegisterEndpointNotificationCallback(&ear) };
    }
    let mut tries = 0;
    loop {
        let all = list.as_ref().and_then(|l| outs(l).ok()).unwrap_or_default();
        let cur = list.as_ref().and_then(|l| unsafe {
            Some(take(
                l.GetDefaultAudioEndpoint(eRender, eConsole)
                    .ok()?
                    .GetId()
                    .ok()?,
            ))
        });
        let v = sel
            .as_ref()
            .ok()
            .and_then(|x| near(x).ok())
            .unwrap_or_default();
        let mut heads: Vec<Headset> = v
            .iter()
            .filter(|n| n.audio)
            .map(|n| Headset {
                id: n.addr.clone(),
                name: n.name.clone(),
                speaker: n.speaker,
                level: battery(&n.addr),
                parts: vec![],
                // Vide tant que sa sortie n'est pas là : jamais celle d'un autre.
                out: Some(
                    all.iter()
                        .filter(|o| n.home.is_some() && o.home == n.home)
                        .min_by_key(|o| o.call)
                        .map_or(String::new(), |o| o.id.clone()),
                ),
            })
            .collect();
        heads.sort_by(|a, b| a.id.cmp(&b.id));
        let dev = heads
            .first()
            .map(|h| (h.name.clone(), h.left()))
            .or_else(|| v.first().map(|n| (n.name.clone(), battery(&n.addr))));
        let blind = heads.iter().any(|h| h.level.is_none());
        let some = !heads.is_empty();
        s.update(|d| {
            let o: Vec<_> = all
                .into_iter()
                .map(|o| {
                    let on = Some(&o.id) == cur.as_ref();
                    (o.id, o.name, on)
                })
                .collect();
            let c = d.outputs != o;
            d.outputs = o;
            c
        });
        seen(s, dev, heads);
        // Le niveau arrive un peu après la connexion, puis Windows ne prévient plus quand il baisse.
        let rest = match (some, blind) {
            (true, true) if tries < 5 => 3,
            (true, _) => 300,
            _ => 3600,
        };
        tries = if HEADS.wait(Duration::from_secs(rest)) {
            0
        } else {
            tries + 1
        };
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Choisir la sortie : Windows n'a pas de porte officielle pour cela. Celle-ci est la sienne, que tous les réglages de son utilisent
/// depuis Windows 7 ; si elle change un jour, l'appel est refusé et rien d'autre ne casse.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    // Dix fonctions qu'on n'appelle pas : seule leur place compte.
    unsafe fn a(&self) -> HRESULT;
    unsafe fn b(&self) -> HRESULT;
    unsafe fn c(&self) -> HRESULT;
    unsafe fn d(&self) -> HRESULT;
    unsafe fn e(&self) -> HRESULT;
    unsafe fn f(&self) -> HRESULT;
    unsafe fn g(&self) -> HRESULT;
    unsafe fn h(&self) -> HRESULT;
    unsafe fn i(&self) -> HRESULT;
    unsafe fn j(&self) -> HRESULT;
    unsafe fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
pub(super) fn output(id: &str) -> Result<(), String> {
    let id = HSTRING::from(id);
    unsafe {
        CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL)
            .and_then(|p| {
                [eConsole, eMultimedia, eCommunications]
                    .into_iter()
                    .try_for_each(|r| p.set_default(PCWSTR(id.as_ptr()), r).ok())
            })
            .map_err(|e| e.message().to_string())
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    /// Sans casque ni carte son chez GitHub : on vérifie que Windows répond, et que rien ne tombe.
    #[test]
    fn windows_repond() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        assert_eq!(battery("000000000000"), None);
        let sel = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
            BluetoothConnectionStatus::Connected,
        )
        .unwrap();
        println!("sélecteur : {sel:?}");
        println!("appareils : {:?}", near(&sel).map(|v| v.len()));
        println!(
            "sorties : {:?}",
            list().and_then(|l| outs(&l)).map(|v| v.len())
        );
        drop(watch(&sel).unwrap());
        let p = unsafe { CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL) };
        assert!(p.is_ok(), "la porte des sorties a changé : {:?}", p.err());
        assert!(output("sortie-qui-n-existe-pas").is_err());
    }
}
