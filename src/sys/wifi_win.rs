//! Le Wi-Fi connecté et sa clé, demandés au service Wi-Fi de Windows.
use crate::{vault::Hush, wifi::Wifi};
use windows::{
    Win32::{Foundation::HANDLE, NetworkManagement::WiFi::*},
    core::{PCWSTR, PWSTR},
};

/// La liaison se referme quoi qu'il arrive.
struct Door(HANDLE);
impl Drop for Door {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.0, None);
        }
    }
}
pub fn wifi() -> Result<Wifi, String> {
    let none = || "Aucun Wi-Fi connecté".to_owned();
    unsafe {
        let (mut v, mut h) = (0, HANDLE::default());
        if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
            return Err("Le service Wi-Fi de Windows est arrêté".into());
        }
        let d = Door(h);
        let mut list = std::ptr::null_mut();
        if WlanEnumInterfaces(d.0, None, &mut list) != 0 || list.is_null() {
            return Err(none());
        }
        let n = (*list).dwNumberOfItems as usize;
        let all: Vec<_> = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), n)
            .iter()
            .map(|i| i.InterfaceGuid)
            .collect();
        WlanFreeMemory(list.cast());
        for id in all {
            let (mut size, mut p) = (0, std::ptr::null_mut());
            let ok = WlanQueryInterface(
                d.0,
                &id,
                wlan_intf_opcode_current_connection,
                None,
                &mut size,
                &mut p,
                None,
            );
            if ok != 0 || p.is_null() {
                continue;
            }
            let profile = (*p.cast::<WLAN_CONNECTION_ATTRIBUTES>()).strProfileName;
            WlanFreeMemory(p);
            let (mut xml, mut flags) = (PWSTR::null(), WLAN_PROFILE_GET_PLAINTEXT_KEY);
            let ok = WlanGetProfile(
                d.0,
                &id,
                PCWSTR(profile.as_ptr()),
                None,
                &mut xml,
                Some(&mut flags),
                None,
            );
            if ok != 0 || xml.is_null() {
                return Err("Windows refuse de donner ce réseau".into());
            }
            let text = Hush::new(xml.to_string().unwrap_or_default());
            WlanFreeMemory(xml.0.cast());
            return crate::wifi::from_xml(text.show());
        }
    }
    Err(none())
}
