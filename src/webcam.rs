//! La webcam, le temps de lire un QR code. Les images viennent de `ffmpeg`, ne sont écrites nulle part et s'oublient aussitôt ;
//! la caméra s'éteint dès que le code est lu ou que le panneau se ferme.
use std::{
    io::Read,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

const W: usize = 1280;
const H: usize = 720;
/// L'aperçu est trois fois plus petit : on vise, on ne filme pas.
const SMALL: usize = 3;

#[derive(Default)]
pub struct View {
    pub image: Option<egui::ColorImage>,
    pub say: String,
    /// Tout est lu, ou la caméra n'a rien donné.
    pub over: Option<Result<(), String>>,
}
#[derive(Default)]
struct Shared {
    view: Mutex<View>,
    child: Mutex<Option<Child>>,
    stop: AtomicBool,
}
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub struct Cam(Arc<Shared>);
impl Drop for Cam {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
        if let Some(c) = hold(&self.0.child).as_mut() {
            let _ = c.kill();
        }
    }
}
/// Les caméras du PC, si `ffmpeg` est là pour les lire. Lit le disque : jamais depuis l'interface.
pub fn list() -> Vec<String> {
    let ffmpeg = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("ffmpeg").is_file()));
    let mut v: Vec<String> = std::fs::read_dir("/dev")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            ffmpeg
                && n.strip_prefix("video")
                    .is_some_and(|x| x.parse::<u8>().is_ok())
        })
        .map(|n| format!("/dev/{n}"))
        .collect();
    v.sort_by_key(|n| (n.len(), n.clone()));
    v
}
impl Cam {
    pub fn view(&self) -> MutexGuard<'_, View> {
        hold(&self.0.view)
    }
    /// Ouvre la première caméra qui donne une image. `on` reçoit les QR codes lus, et dit s'il en attend d'autres.
    pub fn open(
        wake: impl Fn() + Send + 'static,
        on: impl FnMut(Vec<String>) -> Result<(String, bool), String> + Send + 'static,
    ) -> Cam {
        let inputs = || {
            list()
                .into_iter()
                .map(|d| {
                    ["-f", "v4l2", "-video_size", "1280x720", "-i", &d]
                        .map(String::from)
                        .to_vec()
                })
                .collect()
        };
        Self::from(inputs, wake, on)
    }
    fn from(
        inputs: impl FnOnce() -> Vec<Vec<String>> + Send + 'static,
        wake: impl Fn() + Send + 'static,
        mut on: impl FnMut(Vec<String>) -> Result<(String, bool), String> + Send + 'static,
    ) -> Cam {
        let sh = Arc::new(Shared::default());
        let me = sh.clone();
        crate::services::spawn("webcam", move || {
            let mut r =
                Err("La webcam ne répond pas. Une autre application s'en sert peut-être".into());
            for i in inputs() {
                if me.stop.load(Relaxed) {
                    break;
                }
                if let Some(x) = me.watch(&i, &wake, &mut on) {
                    r = x;
                    break;
                }
            }
            hold(&me.view).over = Some(r);
            wake()
        });
        Cam(sh)
    }
}
impl Shared {
    /// Rien : cette entrée n'a pas donné une seule image.
    fn watch(
        &self,
        input: &[String],
        wake: &impl Fn(),
        on: &mut impl FnMut(Vec<String>) -> Result<(String, bool), String>,
    ) -> Option<Result<(), String>> {
        let size =
            format!("fps=8,scale={W}:{H}:force_original_aspect_ratio=decrease,pad={W}:{H}:-1:-1");
        let mut c = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "quiet", "-nostdin"])
            .args(input)
            .args(["-vf", &size, "-pix_fmt", "gray", "-f", "rawvideo", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let out = c.stdout.take();
        *hold(&self.child) = Some(c);
        let r = out.and_then(|o| self.frames(o, wake, on));
        if let Some(mut c) = hold(&self.child).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        r
    }
    fn frames(
        &self,
        mut out: impl Read,
        wake: &impl Fn(),
        on: &mut impl FnMut(Vec<String>) -> Result<(String, bool), String>,
    ) -> Option<Result<(), String>> {
        let (mut b, mut seen, mut any) = (vec![0u8; W * H], vec![], false);
        while !self.stop.load(Relaxed) {
            if out.read_exact(&mut b).is_err() {
                return any.then(|| Err("La webcam s'est arrêtée".into()));
            }
            any = true;
            let small: Vec<u8> = (0..H / SMALL)
                .flat_map(|y| (0..W / SMALL).map(move |x| (x, y)))
                // En miroir, comme on se voit : viser devient naturel.
                .map(|(x, y)| b[y * SMALL * W + (W - 1 - x * SMALL)])
                .collect();
            hold(&self.view).image =
                Some(egui::ColorImage::from_gray([W / SMALL, H / SMALL], &small));
            let new: Vec<String> = crate::qr::read(W as u32, H as u32, &b)
                .into_iter()
                .filter(|c| !seen.contains(c))
                .collect();
            if !new.is_empty() {
                seen.extend(new.clone());
                match on(new) {
                    Ok((say, true)) | Err(say) => hold(&self.view).say = say,
                    Ok((say, false)) => {
                        hold(&self.view).say = say;
                        return Some(Ok(()));
                    }
                }
            }
            wake()
        }
        Some(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Une image fixe à la place de la caméra : le reste du chemin est le vrai.
    #[test]
    fn un_qr_devant_la_camera() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let q = crate::qr::encode("otpauth://totp/a:b?secret=JBSWY3DPEHPK3PXP").unwrap();
        let n = (q.size + 8) * 8;
        let img = image::GrayImage::from_fn(n as u32, n as u32, |x, y| {
            let (x, y) = (
                (x as usize / 8).wrapping_sub(4),
                (y as usize / 8).wrapping_sub(4),
            );
            image::Luma([if x < q.size && y < q.size && q.at(x, y) {
                40
            } else {
                210
            }])
        });
        let p = std::env::temp_dir().join(format!("lucarne-cam-{}.png", std::process::id()));
        img.save(&p).unwrap();
        let bad = vec!["-i".into(), "/absent".into()];
        let good = ["-loop", "1", "-i", &p.to_string_lossy()]
            .map(String::from)
            .to_vec();
        let got = Arc::new(Mutex::new(vec![]));
        let g = got.clone();
        let cam = Cam::from(
            || vec![bad, good],
            || {},
            move |c| {
                hold(&g).extend(c);
                Ok(("lu".into(), false))
            },
        );
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while cam.view().over.is_none() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20))
        }
        let _ = std::fs::remove_file(p);
        let v = cam.view();
        assert!(v.over == Some(Ok(())) && v.image.is_some() && v.say == "lu");
        assert_eq!(*hold(&got), ["otpauth://totp/a:b?secret=JBSWY3DPEHPK3PXP"]);
        drop(v);
        assert!(hold(&cam.0.child).is_none(), "ffmpeg est arrêté");
    }
}
