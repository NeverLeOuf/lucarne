//! Historique du presse-papiers Wayland, piloté par événements (ext-data-control, ou wlr-data-control à défaut).
//! Conservé en mémoire/session uniquement ; ce que marquent les gestionnaires de mots de passe est ignoré.
use crate::{services::spawn, state::*};
use smithay_client_toolkit::reexports::client::backend::ObjectId;
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, Proxy, QueueHandle, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    os::fd::AsFd,
    path::PathBuf,
};

pub fn start(s: &S) {
    let s = s.clone();
    spawn("clipboard", move || {
        if ext::run(s.clone()).is_none() && wlr::run(s).is_none() {
            eprintln!("lucarne : historique du presse-papiers indisponible sur ce bureau")
        }
    });
}
fn push_entry(s: &S, entry: ClipEntry) {
    if let ClipEntry::Text(ref t) = entry
        && t.trim().is_empty()
    {
        return;
    }
    if let ClipEntry::Files(ref v) = entry
        && v.is_empty()
    {
        return;
    }
    s.update(|d| {
        d.clips.retain(|c| *c != entry);
        d.clips.push_front(entry);
        d.clips.truncate(60);
        true
    });
}
fn save_clip_image(bytes: &[u8], ext_hint: &str) -> Option<(PathBuf, u32, u32)> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let dir = dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lucarne");
    let _ = std::fs::create_dir_all(&dir);
    // Garde au plus 20 images en session pour ne pas remplir /run/user.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let mut clips: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("clip-"))
            .filter_map(|e| {
                let m = e.metadata().ok()?.modified().ok()?;
                Some((m, e.path()))
            })
            .collect();
        if clips.len() >= 20 {
            clips.sort_by_key(|x| x.0);
            for (_, p) in clips.iter().take(clips.len().saturating_sub(19)) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let path = dir.join(format!("clip-{:x}.{ext_hint}", hasher.finish()));
    if !path.exists() {
        std::fs::write(&path, bytes).ok()?;
    }
    Some((path, w, h))
}
fn parse_uris(bytes: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.trim().strip_prefix("file://"))
        .map(|u| PathBuf::from(crate::services::unescape(u)))
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}
macro_rules! quiet { ($st:ty; $($t:ty, $u:ty);*) => { $(impl Dispatch<$t, $u> for $st { fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &$u, _: &Connection, _: &QueueHandle<Self>) {} })* } }
use quiet;
/// Les deux protocoles sont identiques au nom près.
macro_rules! protocol { ($m:ident, $v:literal, { $($u:tt)* }) => { mod $m {
    use super::*;
    $($u)*
    struct St { s: S, mimes: HashMap<ObjectId, Vec<String>>, told: bool }

    pub fn run(s: S) -> Option<()> {
        let c = Connection::connect_to_env().ok()?;
        let (g, mut q) = registry_queue_init::<St>(&c).ok()?;
        let qh = q.handle();
        let seat: WlSeat = g.bind(&qh, 1..=7, ()).ok()?;
        let man: Man = g.bind(&qh, 1..=$v, ()).ok()?;
        let _d = man.get_data_device(&seat, &qh, ());
        let mut st = St { s, mimes: HashMap::new(), told: false };
        while q.blocking_dispatch(&mut st).is_ok() {}
        Some(())
    }
    impl Dispatch<Dev, ()> for St {
        fn event(st: &mut Self, _: &Dev, e: dev::Event, _: &(), c: &Connection, _: &QueueHandle<Self>) {
            match e {
                dev::Event::Selection { id: Some(o) } => {
                    let m = st.mimes.remove(&o.id()).unwrap_or_default();
                    let on = st.s.get().cfg.clipboard;
                    let has = |k: &str| m.iter().any(|m| m == k);
                    // Au démarrage, le bureau redit la dernière copie : ce n'est pas une capture qui vient d'être prise.
                    let first = !std::mem::replace(&mut st.told, true);
                    // Le premier type est celui que Spectacle ajoute à ses captures. Une image copiée ailleurs n'en est pas une.
                    let shot = !first && has("image/png") && (has("x-kde-force-image-copy") || crate::fly::expected()) && st.s.get().cfg.fly;
                    if shot && let Ok((r, w)) = std::io::pipe() {
                        o.receive("image/png".into(), w.as_fd());
                        drop(w);
                        let _ = c.flush();
                        let s = st.s.clone();
                        spawn("capture", move || {
                            if let Some(b) = super::super::read_by(r, 128 << 20, std::time::Duration::from_secs(10)) {
                                // La capture rejoint aussi l'historique, comme toute image copiée.
                                if on && let Some((path, w, h)) = save_clip_image(&b, "png") {
                                    push_entry(&s, ClipEntry::Image { path, w, h });
                                }
                                crate::fly::paste(&s, &b)
                            }
                        });
                        o.destroy();
                        return;
                    }
                    let secret = m.iter().any(|m| m == "x-kde-passwordManagerHint");
                    if on && !secret {
                        if let Some(uri_mime) = m.iter().find(|x| x.as_str() == "text/uri-list")
                            && let Ok((r, w)) = std::io::pipe()
                        {
                            o.receive(uri_mime.clone(), w.as_fd());
                            drop(w);
                            let _ = c.flush();
                            let s = st.s.clone();
                            spawn("clip-uri", move || {
                                if let Some(b) = super::super::read_by(r, 1 << 20, std::time::Duration::from_secs(5)) {
                                    let files = parse_uris(&b);
                                    if !files.is_empty() {
                                        push_entry(&s, ClipEntry::Files(files));
                                    }
                                }
                            });
                        } else if let Some((img_mime, ext_hint)) = [
                            ("image/png", "png"),
                            ("image/jpeg", "jpg"),
                            ("image/webp", "webp"),
                            ("image/bmp", "bmp"),
                        ]
                        .into_iter()
                        .find(|(k, _)| m.iter().any(|x| x == k))
                            && let Ok((r, w)) = std::io::pipe()
                        {
                            o.receive(img_mime.to_owned(), w.as_fd());
                            drop(w);
                            let _ = c.flush();
                            let s = st.s.clone();
                            spawn("clip-img", move || {
                                if let Some(b) = super::super::read_by(r, 12 << 20, std::time::Duration::from_secs(5))
                                    && let Some((path, w, h)) = save_clip_image(&b, ext_hint)
                                {
                                    push_entry(&s, ClipEntry::Image { path, w, h });
                                }
                            });
                        } else if let Some(t) = m.iter().find(|m| ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"].contains(&m.as_str()))
                            && let Ok((r, w)) = std::io::pipe()
                        {
                            o.receive(t.clone(), w.as_fd());
                            drop(w);
                            let _ = c.flush();
                            let s = st.s.clone();
                            spawn("clip-read", move || {
                                if let Some(b) = super::super::read_by(r, 1 << 20, std::time::Duration::from_secs(5)) {
                                    push_entry(&s, ClipEntry::Text(String::from_utf8_lossy(&b).into_owned()))
                                }
                            });
                        }
                    }
                    o.destroy();
                }
                dev::Event::Selection { id: None } => st.told = true,
                dev::Event::PrimarySelection { id: Some(o) } => { st.mimes.remove(&o.id()); o.destroy(); }
                _ => {}
            }
        }
        event_created_child!(St, Dev, [dev::EVT_DATA_OFFER_OPCODE => (Offer, ())]);
    }
    impl Dispatch<Offer, ()> for St {
        fn event(st: &mut Self, o: &Offer, e: off::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            if let off::Event::Offer { mime_type } = e { st.mimes.entry(o.id()).or_default().push(mime_type) }
        }
    }
    super::quiet!(St; WlRegistry, GlobalListContents; WlSeat, (); Man, ());
} } }
protocol!(ext, 1, {
    use wayland_protocols::ext::data_control::v1::client::{
        ext_data_control_device_v1::{self as dev, ExtDataControlDeviceV1 as Dev},
        ext_data_control_manager_v1::ExtDataControlManagerV1 as Man,
        ext_data_control_offer_v1::{self as off, ExtDataControlOfferV1 as Offer},
    };
});
protocol!(wlr, 2, {
    use wayland_protocols_wlr::data_control::v1::client::{
        zwlr_data_control_device_v1::{self as dev, ZwlrDataControlDeviceV1 as Dev},
        zwlr_data_control_manager_v1::ZwlrDataControlManagerV1 as Man,
        zwlr_data_control_offer_v1::{self as off, ZwlrDataControlOfferV1 as Offer},
    };
});

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    /// Sous un bureau Wayland jetable (Sway sans écran) : LUCARNE_COPIE=1. Il remplace le presse-papiers.
    #[test]
    fn un_code_ne_laisse_pas_de_trace() {
        if std::env::var_os("LUCARNE_COPIE").is_none() {
            return;
        }
        let (s, nap) = (Shared::demo(), || {
            std::thread::sleep(Duration::from_millis(500))
        });
        s.get().cfg.clipboard = true;
        start(&s);
        nap();
        let paste = || crate::sys::paste(Duration::from_secs(1));
        crate::sys::copy_secret("482913").unwrap();
        nap();
        assert_eq!(paste().as_deref(), Some("482913"), "il se colle");
        assert!(s.get().clips.is_empty(), "sans entrer dans l'historique");
        crate::sys::copy_nothing();
        nap();
        assert_eq!(paste(), None);
        crate::sys::copy("bonjour").unwrap();
        nap();
        assert_eq!(
            s.get().clips.front().and_then(|c| c.as_text()),
            Some("bonjour")
        );
    }
}
