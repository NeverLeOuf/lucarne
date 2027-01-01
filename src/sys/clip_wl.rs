//! Historique du presse-papiers Wayland, piloté par événements (ext-data-control, ou wlr-data-control à défaut).
//! Conservé en mémoire/session uniquement ; ce que marquent les gestionnaires de mots de passe est ignoré.
//! KDE Connect, s'il synchronise le téléphone, pose le texte ici : le même événement suffit, sans second réveil.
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
    s.copied(entry)
}
/// Une grande capture sur plusieurs écrans passe, une photo brute non.
const PICTURE: usize = 40 << 20;
/// Lit ce qui vient d'être copié. Trop lourd, il n'entre pas dans l'historique : dit une fois, la copie elle-même va bien.
fn fetch(s: &S, r: std::io::PipeReader, max: usize) -> Option<Vec<u8>> {
    static TOLD: std::sync::Once = std::sync::Once::new();
    let got = super::read_all(r, max, std::time::Duration::from_secs(5));
    if got == Err(super::Halt::Big) {
        TOLD.call_once(|| {
            s.toast("Trop lourd pour l'historique, mais tu peux le coller normalement")
        })
    }
    got.ok()
}
fn save_clip_image(bytes: &[u8], ext_hint: &str) -> Option<(PathBuf, u32, u32)> {
    // Sa taille se lit dans son en-tête : la déplier entière prendrait des centaines de mégaoctets.
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let dir = crate::grab::session();
    let _ = std::fs::create_dir_all(&dir);
    // Garde au plus 20 images en session, et 160 Mo, pour ne pas remplir /run/user.
    crate::services::prune(&dir, "clip-", 19, (160 << 20) - bytes.len() as u64, |_| {
        false
    });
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
        .filter_map(super::desk::from_uri)
        .collect()
}
macro_rules! quiet { ($st:ty; $($t:ty, $u:ty);*) => { $(impl Dispatch<$t, $u> for $st { fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &$u, _: &Connection, _: &QueueHandle<Self>) {} })* } }
use quiet;
/// Les deux protocoles sont identiques au nom près.
macro_rules! protocol { ($m:ident, $v:literal, { $($u:tt)* }) => { mod $m {
    use super::*;
    $($u)*
    struct St { s: S, mimes: HashMap<ObjectId, Vec<String>> }

    pub fn run(s: S) -> Option<()> {
        let c = Connection::connect_to_env().ok()?;
        let (g, mut q) = registry_queue_init::<St>(&c).ok()?;
        let qh = q.handle();
        let seat: WlSeat = g.bind(&qh, 1..=7, ()).ok()?;
        let man: Man = g.bind(&qh, 1..=$v, ()).ok()?;
        let _d = man.get_data_device(&seat, &qh, ());
        let mut st = St { s, mimes: HashMap::new() };
        while q.blocking_dispatch(&mut st).is_ok() {}
        Some(())
    }
    impl Dispatch<Dev, ()> for St {
        fn event(st: &mut Self, _: &Dev, e: dev::Event, _: &(), c: &Connection, _: &QueueHandle<Self>) {
            match e {
                dev::Event::Selection { id: Some(o) } => {
                    let m = st.mimes.remove(&o.id()).unwrap_or_default();
                    let on = st.s.get().cfg.clipboard;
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
                                if let Some(b) = super::fetch(&s, r, 1 << 20) {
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
                            // La marque de l'outil de capture de KDE. Une image de page passe aussi dans la main.
                            let shot = m.iter().any(|m| m == "x-kde-force-image-copy");
                            let page = matches!(ext_hint, "png" | "jpg" | "webp")
                                && !m.iter().any(|m| m == crate::sys::OURS);
                            spawn("clip-img", move || {
                                if let Some(b) = super::fetch(&s, r, PICTURE)
                                    && let Some((path, w, h)) = save_clip_image(&b, ext_hint)
                                {
                                    push_entry(&s, ClipEntry::Image { path: path.clone(), w, h });
                                    if shot {
                                        crate::grab::captured(&s, path)
                                    } else if page {
                                        crate::grab::pictured_offer(&s, path)
                                    }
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
                                if let Some(b) = super::fetch(&s, r, 1 << 20) {
                                    push_entry(&s, ClipEntry::Text(String::from_utf8_lossy(&b).into_owned()))
                                }
                            });
                        }
                    }
                    o.destroy();
                }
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
    /// Il remplace le presse-papiers : à lancer par `packaging/essai-copie.sh`, sous un bureau jetable. GitHub le fait à chaque PR.
    #[test]
    #[ignore = "demande un bureau jetable : packaging/essai-copie.sh"]
    fn un_code_ne_laisse_pas_de_trace() {
        assert!(
            std::env::var_os("LUCARNE_COPIE").is_some(),
            "à lancer par packaging/essai-copie.sh"
        );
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
    /// Une image que Lucarne copie ne revient pas s'annoncer dans la main. Celle d'une page, si.
    #[test]
    #[ignore = "demande un bureau jetable : packaging/essai-copie.sh"]
    fn une_image_copiee_par_lucarne_ne_sannonce_pas() {
        use wl_clipboard_rs::copy::{MimeType, Options, Source};
        assert!(
            std::env::var_os("LUCARNE_COPIE").is_some(),
            "à lancer par packaging/essai-copie.sh"
        );
        let (s, nap) = (Shared::demo(), || {
            std::thread::sleep(Duration::from_millis(500))
        });
        let png = |side| {
            let mut b = std::io::Cursor::new(vec![]);
            image::RgbaImage::new(side, side)
                .write_to(&mut b, image::ImageFormat::Png)
                .unwrap();
            b.into_inner()
        };
        s.get().cfg.clipboard = true;
        start(&s);
        nap();
        let file = std::env::temp_dir().join(format!("lucarne-copie-{}.png", std::process::id()));
        std::fs::write(&file, png(4)).unwrap();
        crate::sys::copy_image(&file).unwrap();
        nap();
        let _ = std::fs::remove_file(&file);
        assert!(
            matches!(s.get().clips.front(), Some(ClipEntry::Image { w: 4, .. })),
            "dans l'historique"
        );
        assert!(s.get().got.is_none(), "sa propre copie ne s'annonce pas");
        Options::new()
            .copy(
                Source::Bytes(png(5).into()),
                MimeType::Specific("image/png".into()),
            )
            .unwrap();
        nap();
        assert!(
            s.get().got.is_some(),
            "l'image d'une page passe dans la main"
        );
    }
}
