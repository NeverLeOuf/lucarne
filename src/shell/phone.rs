//! Le téléphone : ce qu'il veut envoyer, ce qui est en route, et à qui envoyer d'ici.
use super::*;
use crate::share::{self, Job, Kind, Net, Offer, Share, Stage, Way};

const HEAD: f32 = 48.0;
const ROW: f32 = 48.0;
const PHOTO: f32 = 152.0; // la photo qui vient d'arriver, et l'espace sous elle
const TITLE: f32 = 32.0;
const QR: f32 = 160.0;
const CARD: f32 = QR + 24.0; // le code à viser, et sa marge
const LINK: f32 = 32.0; // le passage vers les applications, et retour
/// Ouvert tout seul, il s'en va de même, un moment après la fin.
const STAY: f64 = 8.0;

pub(super) struct Phone {
    /// Descendu de lui-même pour une demande : il ne prend pas le clavier.
    pub auto: bool,
    /// Dernière demande montrée.
    pub seen: u64,
    calm: Option<f64>,              // plus rien en cours depuis
    skip: Vec<std::path::PathBuf>,  // fichiers de la réserve à ne pas envoyer
    given: Vec<std::path::PathBuf>, // choisis dans Fichiers : ils passent avant la réserve
    app_tab: usize,                 // 0 = LocalSend, 1 = KDE Connect
    /// Le pont du QR code : il ne vit qu'avec le panneau.
    pub bridge: Option<share::Pont>,
    /// Un échange par ce pont est en route, ou le mot de passe est demandé : cliquer ailleurs ne le coupe pas.
    pub moving: bool,
    bare: bool,     // « Montrer quand même »
    pub apps: bool, // le guide des applications, à la place du code
    qr_local: Option<crate::qr::Qr>,
    qr_kde: Option<crate::qr::Qr>,
}
impl Default for Phone {
    fn default() -> Self {
        Self {
            auto: false,
            seen: 0,
            calm: None,
            skip: vec![],
            given: vec![],
            app_tab: 0,
            bridge: None,
            moving: false,
            bare: false,
            apps: false,
            qr_local: crate::qr::encode("https://localsend.org/download"),
            qr_kde: crate::qr::encode("https://kdeconnect.kde.org/download.html"),
        }
    }
}
/// Relier un téléphone est un oui : le partage s'allume, et le panneau montre comment.
pub(super) fn pair(cx: &mut Cx) {
    if !cx.v.cfg.share {
        cx.s.set(|c| c.share = true)
    }
    cx.go(Open::Phone)
}
/// « 3 fichiers, 12 Mo ».
fn count(n: usize, size: u64) -> String {
    let n = if n > 1 {
        format!("{n} fichiers")
    } else {
        "1 fichier".into()
    };
    if size > 0 {
        format!("{n}, {}", human(size))
    } else {
        n
    }
}
fn link(t: &str) -> bool {
    let t = t.trim();
    (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace)
}
fn name(p: &std::path::Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
pub(super) fn face(k: Kind) -> &'static str {
    match k {
        Kind::Phone => ic::DEVICE_MOBILE,
        Kind::Computer => ic::LAPTOP,
    }
}
fn picture(p: &std::path::Path) -> bool {
    let e = p
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    ["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&e.as_str())
}
impl Phone {
    fn jobs(x: &Share) -> &[Job] {
        &x.jobs[..x.jobs.len().min(3)]
    }
    fn offer_h(o: &Offer) -> f32 {
        72.0 + if o.text.is_some() {
            48.0
        } else {
            o.names.len().min(3) as f32 * 20.0 + 8.0
        } + 48.0
    }
    /// Des fichiers choisis ailleurs, tous cochés. Le panneau est déjà ouvert.
    pub fn give(&mut self, v: Vec<std::path::PathBuf>) {
        (self.given, self.auto) = (v, false);
        self.skip.clear()
    }
    /// Ce qu'on propose d'envoyer, et combien de lignes le montrent. La dernière résume le reste s'il y en a trop.
    fn listed<'a>(&'a self, v: &'a View) -> (&'a [std::path::PathBuf], usize) {
        if self.given.is_empty() {
            let n = v.stash.len().min(4);
            (&v.stash[..n], n)
        } else {
            (&self.given, self.given.len().min(4))
        }
    }
    /// Ce qui partirait vers l'appareil choisi. Le dernier posé d'abord ; les autres se cochent.
    pub(super) fn picked(&self, v: &View) -> Vec<std::path::PathBuf> {
        self.listed(v)
            .0
            .iter()
            .filter(|p| !self.skip.contains(p))
            .cloned()
            .collect()
    }
    fn offer(&self, ui: &mut Ui, r: Rect, o: &Offer, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let c = pos2(r.left() + 24.0, r.top() + 32.0);
        p.circle_filled(c, 20.0, t.fill);
        text(
            &p,
            c,
            Align2::CENTER_CENTER,
            face(o.kind),
            icon_fill(22.0),
            t.on_accent,
        );
        let (x, w) = (r.left() + 56.0, r.width() - 64.0);
        text_clip(
            &p,
            pos2(x, r.top() + 24.0),
            Align2::LEFT_CENTER,
            &o.who,
            semi(15.0),
            t.text,
            w,
        );
        let what = match &o.text {
            Some(l) if link(l) => "t'envoie un lien".to_owned(),
            Some(_) => "t'envoie un message".to_owned(),
            None => format!("veut t'envoyer {}", count(o.names.len(), o.size)),
        };
        text_clip(
            &p,
            pos2(x, r.top() + 44.0),
            Align2::LEFT_CENTER,
            &what,
            regular(13.0),
            t.dim,
            w,
        );
        let y = r.top() + 72.0;
        if let Some(m) = &o.text {
            let m = if cx.v.veil {
                "Masqué pendant le partage d'écran"
            } else {
                m
            };
            for (i, l) in m.trim().lines().take(2).enumerate() {
                text_clip(
                    &p,
                    pos2(x, y + 12.0 + i as f32 * 20.0),
                    Align2::LEFT_CENTER,
                    l,
                    regular(13.0),
                    t.text,
                    w,
                );
            }
        }
        let n = o.names.len();
        for (i, f) in o
            .names
            .iter()
            .take(3)
            .enumerate()
            .filter(|_| o.text.is_none())
        {
            let l = if i == 2 && n > 3 {
                format!("et {} autres", n - 2)
            } else {
                f.clone()
            };
            text_clip(
                &p,
                pos2(x, y + 8.0 + i as f32 * 20.0),
                Align2::LEFT_CENTER,
                &l,
                regular(13.0),
                t.text,
                w,
            );
        }
        let foot = Rect::from_min_max(
            pos2(r.left(), r.bottom() - 44.0),
            pos2(r.right(), r.bottom() - 8.0),
        );
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(foot)
                .layout(Layout::right_to_left(Align::Center)),
        );
        u.spacing_mut().item_spacing.x = 8.0;
        let mut said = None;
        match &o.text {
            None => {
                if button(&mut u, ic::DOWNLOAD_SIMPLE, "Recevoir", true, &t).clicked() {
                    said = Some(true)
                }
            }
            Some(m) => {
                let url = link(m);
                if url && button(&mut u, ic::GLOBE, "Ouvrir ici", true, &t).clicked() {
                    cx.s.act(Action::Url(m.trim().into()));
                    said = Some(true)
                }
                if button(&mut u, ic::COPY, "Copier", !url, &t).clicked() {
                    cx.s.act(Action::Copy(m.clone()));
                    cx.s.toast("Copié, prêt à coller");
                    said = Some(true)
                }
            }
        }
        if button(
            &mut u,
            "",
            if o.text.is_some() {
                "Ignorer"
            } else {
                "Refuser"
            },
            false,
            &t,
        )
        .clicked()
        {
            said = Some(false)
        }
        if let Some(yes) = said {
            share::answer(cx.s, o.id, yes);
            if self.auto && (!yes || o.text.is_some()) {
                cx.go(Open::None)
            }
        }
    }
    fn job(&self, ui: &mut Ui, r: Rect, j: &Job, big: bool, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        // Un fichier arrivé se tire tel quel vers une conversation, un dossier, un montage.
        if !j.out && j.stage == Stage::Done && !j.files.is_empty() {
            // Au-dessus de la ligne, la photo se prend tout entière ; sur la ligne, les boutons restent libres.
            let grip = if big {
                r.with_max_y(r.top() + PHOTO)
            } else {
                r.with_max_x(r.right() - 176.0)
            };
            let resp = ui.interact(grip, ui.scope_id().with(("tirer", j.id)), Sense::click());
            rr(
                &p,
                grip,
                R_CTRL,
                t.raised
                    .gamma_multiply(if resp.hovered() { 0.7 } else { 0.0 }),
            );
            cx.carry(ui, &resp, &j.files);
            resp.on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Glisse-le vers une autre application");
        }
        let one = j.files.first().filter(|_| !j.out && j.stage == Stage::Done);
        let mut thumb = one.filter(|f| picture(f) && !cx.v.veil).and_then(|f| {
            cx.img.get(
                &format!("grand:{}", f.display()),
                if big { 640 } else { 96 },
            )
        });
        let mut r = r;
        if big {
            let q = Rect::from_min_max(r.min, pos2(r.right(), r.top() + PHOTO - 8.0))
                .shrink2(vec2(8.0, 0.0));
            rr(&p, q, R_CARD, t.raised);
            if let Some(x) = thumb.take() {
                cover(&p, q, R_CARD, &x, ui.opacity())
            }
            r.min.y += PHOTO
        }
        let c = pos2(r.left() + 24.0, r.center().y);
        if let Some(x) = &thumb {
            cover(
                &p,
                Rect::from_center_size(c, Vec2::splat(36.0)),
                R_CTRL,
                x,
                ui.opacity(),
            )
        } else {
            let g = match (&j.text, &j.stage) {
                (_, Stage::Failed(_)) => ic::X,
                (Some(m), _) => {
                    if link(m) {
                        ic::LINK
                    } else {
                        ic::QUOTES
                    }
                }
                (_, Stage::Done) if j.out => ic::CHECK,
                _ if j.out => ic::PAPER_PLANE_TILT,
                _ => ic::DOWNLOAD_SIMPLE,
            };
            text(&p, c, Align2::CENTER_CENTER, g, icon(22.0), t.accent);
        }
        let head = match (&j.text, &j.files[..]) {
            (Some(_), _) if cx.v.veil => "Message masqué au partage".into(),
            (Some(m), _) => m.trim().lines().next().unwrap_or_default().to_owned(),
            (_, [f]) => name(f),
            _ => count(j.count, j.size),
        };
        let done = j.flow.done().min(j.size);
        let way = if j.out { "Vers" } else { "De" };
        let sub = match &j.stage {
            Stage::Asking => format!("{} doit accepter", j.who),
            Stage::Going if j.size > 0 => {
                format!("{way} {} : {} sur {}", j.who, human(done), human(j.size))
            }
            Stage::Going | Stage::Done => format!("{way} {}", j.who),
            Stage::Stopped => "Arrêté".into(),
            Stage::Failed(e) => e.clone(),
        };
        // Les boutons d'abord : les mots s'arrêtent avant eux.
        let area = Rect::from_min_max(
            pos2(r.center().x, r.top()),
            pos2(r.right() - 8.0, r.bottom()),
        );
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(area)
                .layout(Layout::right_to_left(Align::Center)),
        );
        u.spacing_mut().item_spacing.x = 8.0;
        if j.stage.live() {
            // KDE Connect mène ses envois seul : rien à arrêter d'ici.
            if j.size > 0 && button(&mut u, "", "Arrêter", false, &t).clicked() {
                share::stop(cx.s, j.id)
            }
        } else if let Some(m) = &j.text {
            if button(&mut u, "", "Copier", false, &t).clicked() {
                cx.s.act(Action::Copy(m.clone()));
                cx.s.toast("Copié, prêt à coller")
            }
        } else if let Some(f) = one {
            let (label, a) = if j.count > 1 {
                ("Montrer", Action::Reveal(f.clone()))
            } else {
                ("Ouvrir", Action::Open(f.clone()))
            };
            if button(&mut u, "", label, false, &t).clicked() {
                cx.s.act(a)
            }
            if button(&mut u, "", "Copier", false, &t).clicked() {
                cx.s.act(if j.files.len() == 1 && picture(f) {
                    Action::CopyImage(f.clone())
                } else {
                    Action::CopyFiles(j.files.clone())
                });
                cx.s.toast("Copié, prêt à coller")
            }
        }
        let (x, w) = (r.left() + 52.0, u.min_rect().left() - r.left() - 64.0);
        text_clip(
            &p,
            pos2(x, r.center().y - 9.0),
            Align2::LEFT_CENTER,
            &head,
            semi(13.0),
            t.text,
            w,
        );
        text_clip(
            &p,
            pos2(x, r.center().y + 9.0),
            Align2::LEFT_CENTER,
            &sub,
            regular(12.0),
            t.dim,
            w,
        );
        if j.stage == Stage::Going && j.size > 0 {
            let b = Rect::from_min_size(pos2(x, r.bottom() - 4.0), vec2(w, 3.0));
            rr(&p, b, FULL, t.raised);
            let k = glide(
                ui.ctx(),
                ui.scope_id().with(("part", j.id)),
                done as f32 / j.size as f32,
                0.2,
            );
            rr(
                &p,
                b.with_max_x(b.left() + b.width() * k.clamp(0.0, 1.0)),
                FULL,
                t.fill,
            );
        }
    }
    /// Une ligne discrète qui change de façon de faire.
    fn switch(&self, ui: &mut Ui, l: f32, y: f32, w: f32, label: &str, cx: &Look) -> bool {
        let t = cx.t;
        let p = ui.painter().clone();
        let q = Rect::from_min_size(pos2(l + 8.0, y), vec2(w - 16.0, LINK));
        let (resp, h) = hot(ui, q, "tel-autre-facon");
        rr(&p, q, R_CTRL, t.raised.gamma_multiply(h * 0.7));
        text(
            &p,
            q.center(),
            Align2::CENTER_CENTER,
            label,
            semi(12.0),
            t.dim.lerp_to_gamma(t.text, h),
        );
        resp.clicked()
    }
    /// Le code à viser avec l'appareil photo, et ce qu'il faut savoir à côté.
    fn code(&mut self, ui: &mut Ui, r: Rect, files: &[std::path::PathBuf], cx: &mut Cx) {
        use share::PontState as S;
        let t = cx.t;
        let p = ui.painter().clone();
        rr(&p, r, R_CARD, t.surface);
        let q = Rect::from_min_size(r.min + vec2(12.0, 12.0), Vec2::splat(QR));
        let x = q.right() + 16.0;
        let w = (r.right() - 12.0 - x).max(100.0);
        let state = match &self.bridge {
            Some(b) => b.state(),
            None => S::Starting,
        };
        let seen = self.bridge.as_ref().is_some_and(|b| b.seen());
        let hide = cx.v.veil && !self.bare;
        let off = !cx.v.cfg.share;
        let what = match files {
            [] => "Tu pourras envoyer tes photos d'ici vers ce PC.".to_owned(),
            [f] => format!("Il pourra aussi récupérer « {} ».", name(f)),
            _ => format!("Il pourra aussi récupérer {} fichiers.", files.len()),
        };
        let (head, sub, act) = match &state {
            _ if off => (
                "Partage éteint",
                "Allume-le pour échanger avec ton téléphone.".to_owned(),
                Some("Allumer"),
            ),
            S::Starting => ("Préparation du code…", String::new(), None),
            S::Ready { .. } if hide => (
                "Code masqué",
                "Ton écran est partagé.".to_owned(),
                Some("Montrer quand même"),
            ),
            S::Ready { shut, .. } => (
                "Vise avec l'appareil photo",
                "Sur le même Wi-Fi que ce PC. Rien à installer.".to_owned(),
                shut.as_ref().filter(|_| !seen).map(|_| "Autoriser"),
            ),
            S::Expired => (
                "Ce code a expiré",
                "Rien depuis 5 minutes.".to_owned(),
                Some("Nouveau code"),
            ),
            S::Failed(e) => ("Pas de code pour l'instant", e.clone(), Some("Réessayer")),
        };
        match &state {
            S::Ready { qr, .. } if !off && !hide => crate::qr::draw(&p, q, qr),
            _ => {
                rr(&p, q, R_CARD, t.raised);
                text(
                    &p,
                    q.center(),
                    Align2::CENTER_CENTER,
                    ic::DEVICE_MOBILE,
                    icon(28.0),
                    t.dim,
                );
            }
        }
        text_clip(
            &p,
            pos2(x, r.top() + 24.0),
            Align2::LEFT_CENTER,
            head,
            semi(15.0),
            t.text,
            w,
        );
        let g = p.layout(sub, regular(12.0), t.dim, w);
        let mut y = r.top() + 40.0;
        let tall = g.size().y;
        p.galley(pos2(x, y), g, t.dim);
        y += tall + 8.0;
        let ready = matches!(state, S::Ready { .. }) && !off && !hide;
        if ready {
            let g = p.layout(what, regular(12.0), t.text, w);
            p.galley(pos2(x, y), g, t.text);
            let (foot, col) = if seen {
                ("Téléphone connecté", t.accent)
            } else if act.is_some() {
                ("Le pare-feu peut le bloquer.", t.warn)
            } else {
                ("", t.dim)
            };
            let at = if act.is_some() { 52.0 } else { 20.0 };
            text_clip(
                &p,
                pos2(x, r.bottom() - at),
                Align2::LEFT_CENTER,
                foot,
                semi(12.0),
                col,
                w,
            );
        }
        let Some(label) = act else { return };
        let b = Rect::from_min_size(pos2(x, r.bottom() - 40.0), vec2(w, 28.0));
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(b)
                .layout(Layout::left_to_right(Align::Center)),
        );
        if !button(&mut u, "", label, true, &t).clicked() {
            return;
        }
        match state {
            _ if off => cx.s.set(|c| c.share = true),
            S::Ready { .. } if hide => self.bare = true,
            S::Ready {
                shut: Some(how), ..
            } => {
                if let Some(b) = &self.bridge {
                    b.unlock(how);
                    // Dès cette image : la fenêtre du mot de passe ne doit pas refermer le panneau.
                    self.moving = true
                }
            }
            S::Expired | S::Failed(_) => {
                self.bridge = None;
                cx.s.wake()
            }
            _ => {}
        }
    }
    fn send_h(&self, v: &View) -> f32 {
        match self.listed(v).1 {
            0 => 0.0,
            n => TITLE + n as f32 * 32.0 + 8.0,
        }
    }
    /// Guide visuel en 2 étapes avec QR Code (LocalSend / KDE Connect) et détection Wi-Fi automatique.
    fn draw_guide(&mut self, ui: &mut Ui, l: f32, y: f32, w: f32, x: &Share, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let pad_x = l + 8.0;
        let inner_w = w - 16.0;

        // Étape 1 : QR Code scannable (LocalSend ou KDE Connect)
        let card1 = Rect::from_min_size(pos2(pad_x, y + 4.0), vec2(inner_w, 142.0));
        rr(&p, card1, R_CARD, t.surface);
        let qr_r = Rect::from_min_size(card1.min + vec2(12.0, 12.0), vec2(118.0, 118.0));
        let active_qr = if self.app_tab == 0 {
            self.qr_local.as_ref()
        } else {
            self.qr_kde.as_ref()
        };
        if let Some(qr) = active_qr {
            crate::qr::draw(&p, qr_r, qr);
        }

        let rx = qr_r.right() + 14.0;
        let rw = (card1.right() - 12.0 - rx).max(100.0);
        // Sélecteur 2 apps : LocalSend | KDE Connect
        let tab_r = Rect::from_min_size(pos2(rx, card1.top() + 12.0), vec2(rw, 26.0));
        rr(&p, tab_r, R_CTRL, t.raised.gamma_multiply(0.55));
        let tw = (rw - 4.0) / 2.0;
        for (i, label) in ["LocalSend", "KDE Connect"].into_iter().enumerate() {
            let q = Rect::from_min_size(
                pos2(tab_r.left() + 2.0 + i as f32 * tw, tab_r.top() + 2.0),
                vec2(tw, 22.0),
            );
            let on = self.app_tab == i;
            let (resp, h) = hot(ui, q, ("tel-app-tab", i));
            if on {
                rr(&p, q, R_CTRL, t.fill);
            } else if h > 0.01 {
                rr(&p, q, R_CTRL, t.raised.gamma_multiply(h));
            }
            text(
                &p,
                q.center(),
                Align2::CENTER_CENTER,
                label,
                semi(12.0),
                if on { t.on_accent } else { t.text },
            );
            if resp.clicked() {
                self.app_tab = i;
            }
        }
        text_clip(
            &p,
            pos2(rx, tab_r.bottom() + 14.0),
            Align2::LEFT_CENTER,
            if self.app_tab == 0 {
                "1. Installe LocalSend"
            } else {
                "1. Installe KDE Connect"
            },
            semi(13.0),
            t.text,
            rw,
        );
        let desc = if self.app_tab == 0 {
            "Scanne ce code avec l'appareil photo. iPhone et Android, gratuit, sans compte."
        } else {
            "Scanne ce code avec l'appareil photo, puis associe ce PC dans l'application."
        };
        let g = p.layout(desc.into(), regular(12.0), t.dim, rw);
        p.galley(pos2(rx, tab_r.bottom() + 26.0), g, t.dim);

        let url = if self.app_tab == 0 {
            "https://localsend.org/download"
        } else {
            "https://kdeconnect.kde.org/download.html"
        };
        let link_r =
            Rect::from_min_size(pos2(rx, card1.bottom() - 30.0), vec2(rw.min(148.0), 22.0));
        let (lresp, lh) = hot(ui, link_r, "tel-lien-pc");
        text(
            &p,
            pos2(link_r.left(), link_r.center().y),
            Align2::LEFT_CENTER,
            "Ouvrir sur ce PC ↗",
            semi(12.0),
            t.accent.lerp_to_gamma(t.text, 0.25 * lh),
        );
        if lresp.clicked() {
            cx.s.act(Action::Url(url.into()));
        }

        // Étape 2 : Détection automatique sur le même Wi-Fi
        let card2 = Rect::from_min_size(pos2(pad_x, card1.bottom() + 10.0), vec2(inner_w, 108.0));
        rr(&p, card2, R_CARD, t.surface);
        let me = share::pc_name();
        let (sent, paired) = (
            format!("2. Envoie une photo à « {me} »"),
            format!("2. Associe « {me} »"),
        );
        let (step2_title, step2_sub, ico_col) = match &x.net {
            Net::Off => (
                "2. Rends ce PC visible",
                "Ton téléphone le trouvera sur le même Wi-Fi. Rien n'arrive sans ton accord.",
                t.dim,
            ),
            Net::Broken(e) => ("2. Partage interrompu sur le réseau", e.as_str(), t.warn),
            Net::On(_) if x.shut.is_some() => (
                "2. Autorise Lucarne dans le pare-feu",
                "Le pare-feu bloque la détection Wi-Fi. Autorise-la en un clic.",
                t.warn,
            ),
            Net::On(_) if self.app_tab == 1 => (
                paired.as_str(),
                "Il apparaît dans KDE Connect, sur le même Wi-Fi. Associe-le, puis accepte ici.",
                t.accent,
            ),
            Net::On(_) => (
                sent.as_str(),
                "Dans LocalSend, sur le même Wi-Fi : Envoyer, choisis une photo, puis touche ce nom.",
                t.accent,
            ),
        };
        let pulse =
            if matches!(x.net, Net::On(_)) && x.shut.is_none() && pace().kind == Motion::Lively {
                ui.ctx().request_repaint_after_secs(0.08);
                0.55 + 0.45 * (cx.now as f32 * 3.0).sin().abs()
            } else {
                1.0
            };
        text(
            &p,
            pos2(card2.left() + 20.0, card2.top() + 22.0),
            Align2::CENTER_CENTER,
            ic::WIFI_HIGH,
            icon(18.0),
            ico_col.gamma_multiply(pulse),
        );
        text_clip(
            &p,
            pos2(card2.left() + 36.0, card2.top() + 22.0),
            Align2::LEFT_CENTER,
            step2_title,
            semi(13.0),
            t.text,
            card2.width() - 48.0,
        );
        let g2 = p.layout(
            step2_sub.to_owned(),
            regular(12.0),
            t.dim,
            card2.width() - 24.0,
        );
        p.galley(pos2(card2.left() + 12.0, card2.top() + 36.0), g2, t.dim);

        let foot = Rect::from_min_size(
            pos2(card2.left() + 12.0, card2.bottom() - 38.0),
            vec2(card2.width() - 24.0, 30.0),
        );
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(foot)
                .layout(Layout::left_to_right(Align::Center)),
        );
        u.spacing_mut().item_spacing.x = 8.0;
        match &x.net {
            Net::Off => {
                if button(
                    &mut u,
                    ic::WIFI_HIGH,
                    "Activer la détection Wi-Fi",
                    true,
                    &t,
                )
                .clicked()
                {
                    cx.s.set(|c| c.share = true);
                }
            }
            Net::Broken(_) => {
                if button(&mut u, ic::ARROW_CLOCKWISE, "Réessayer", true, &t).clicked() {
                    share::look(cx.s);
                    cx.s.toast("Nouvelle tentative de partage…");
                }
            }
            Net::On(_) if x.shut.is_some() => {
                if button(&mut u, "", "Autoriser le Wi-Fi", true, &t).clicked() {
                    share::unlock(cx.s)
                }
                if button(&mut u, ic::ARROW_CLOCKWISE, "Chercher", false, &t).clicked() {
                    share::look(cx.s);
                }
            }
            Net::On(_) => {
                if button(
                    &mut u,
                    ic::ARROW_CLOCKWISE,
                    "Relancer la recherche",
                    true,
                    &t,
                )
                .clicked()
                {
                    share::look(cx.s);
                    cx.s.toast("Recherche d'appareils sur le Wi-Fi…");
                }
            }
        }
    }
}
/// La photo à montrer en grand : la dernière reçue, seule, et jamais pendant un partage d'écran.
fn shown(x: &Share, cx: &Look) -> Option<u64> {
    let j = Phone::jobs(x)
        .iter()
        .find(|j| !j.out && j.stage == Stage::Done)?;
    (!cx.v.veil && x.offer.is_none() && matches!(&j.files[..], [f] if picture(f))).then_some(j.id)
}
impl Panel for Phone {
    fn size(&self, cx: &Look) -> Vec2 {
        let x = &cx.v.share;
        let mut h = HEAD + 16.0;
        if let Some(o) = &x.offer {
            h += Self::offer_h(o)
        }
        h += Self::jobs(x).len() as f32 * ROW;
        if shown(x, cx).is_some() {
            h += PHOTO
        }
        if x.offer.is_none() {
            let empty = if self.listed(cx.v).1 == 0 { 44.0 } else { 0.0 };
            let peers = TITLE + x.peers.len().min(5) as f32 * ROW;
            h += if !x.peers.is_empty() {
                peers + self.send_h(cx.v) + empty + if self.auto { 0.0 } else { CARD + 8.0 }
            } else if self.auto {
                268.0
            } else if self.apps {
                LINK + 268.0
            } else {
                self.send_h(cx.v) + empty + CARD + 8.0 + LINK
            }
        }
        vec2(448.0, h.min(cx.high - 2.0 * cx.band - BACK))
    }
    fn open(&mut self, cx: &mut Cx) {
        (self.auto, self.calm) = (false, None);
        (self.bare, self.apps) = (false, false);
        // Ce qu'on a dans la main part d'abord (le fichier qui vient d'arriver, sinon le dépôt) ;
        // sinon le dernier posé, seul : jamais toute la réserve par surprise.
        let hand = cx.v.got.as_ref().filter(|g| g.held()).map(|g| &g.files);
        self.given = hand.unwrap_or(&cx.v.shelf.files).clone();
        self.skip = if self.given.is_empty() {
            cx.v.stash.iter().skip(1).cloned().collect()
        } else {
            vec![]
        };
        share::look(cx.s)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let x = cx.v.share.clone();
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 8.0, r.width() - 16.0);
        text(
            &p,
            pos2(l + 16.0, r.top() + 26.0),
            Align2::LEFT_CENTER,
            "Téléphone",
            semi(15.0),
            t.text,
        );
        // Pastille d'état en direct dans l'en-tête
        let (badge, bcol) = match &x.net {
            Net::On(_) if x.shut.is_some() => ("Pare-feu", t.warn),
            Net::On(_) => ("Wi-Fi actif", t.accent),
            Net::Broken(_) => ("Erreur", t.warn),
            Net::Off => ("En pause", t.dim),
        };
        let bw = width(&p, badge, semi(12.0)) + 16.0;
        let br = Rect::from_center_size(
            pos2(r.right() - 56.0 - bw / 2.0, r.top() + 26.0),
            vec2(bw, 22.0),
        );
        rr(&p, br, FULL, bcol.gamma_multiply(0.16));
        text(
            &p,
            br.center(),
            Align2::CENTER_CENTER,
            badge,
            semi(12.0),
            bcol,
        );

        if icon_btn(
            ui,
            pos2(r.right() - 28.0, r.top() + 26.0),
            16.0,
            ic::X,
            &t,
            "fermer le téléphone",
        )
        .on_hover_text("Fermer")
        .clicked()
        {
            cx.go(Open::None)
        }
        if self.auto {
            let busy = x.offer.is_some() || x.jobs.iter().any(|j| j.stage.live());
            let over = ui
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|m| r.contains(m));
            if busy || over {
                self.calm = None
            } else {
                let left = STAY - (cx.now - *self.calm.get_or_insert(cx.now));
                if left <= 0.0 {
                    cx.go(Open::None)
                } else {
                    ui.ctx().request_repaint_after_secs(left as f32 + 0.02)
                }
            }
        }
        let mut y = r.top() + HEAD;
        if let Some(o) = &x.offer {
            let h = Self::offer_h(o);
            self.offer(ui, Rect::from_min_size(pos2(l, y), vec2(w, h)), o, cx);
            y += h
        }
        for j in Self::jobs(&x) {
            let big = shown(&x, cx) == Some(j.id);
            let h = if big { ROW + PHOTO } else { ROW };
            self.job(ui, Rect::from_min_size(pos2(l, y), vec2(w, h)), j, big, cx);
            y += h
        }
        if x.offer.is_some() {
            return;
        }
        let alone = x.peers.is_empty();
        if alone && self.auto {
            self.draw_guide(ui, l, y, w, &x, cx);
            return;
        }
        if alone && self.apps {
            if self.switch(ui, l, y, w, "‹  Sans application, avec un code à viser", cx) {
                self.apps = false
            }
            self.draw_guide(ui, l, y + LINK, w, &x, cx);
            return;
        }
        let files = self.picked(cx.v);
        let (list, rows) = {
            let (v, n) = self.listed(cx.v);
            (v.to_vec(), n)
        };
        if rows > 0 {
            title(&p, pos2(l + 16.0, y + 18.0), "À envoyer", &t);
            y += TITLE;
            for (i, f) in list.iter().take(rows).enumerate() {
                let q = Rect::from_min_size(pos2(l, y), vec2(w, 32.0));
                if i + 1 == rows && list.len() > rows {
                    text(
                        &p,
                        pos2(q.left() + 48.0, q.center().y),
                        Align2::LEFT_CENTER,
                        format!("et {} autres", list.len() + 1 - rows),
                        regular(13.0),
                        t.dim,
                    );
                    y += 32.0;
                    continue;
                }
                let on = !self.skip.contains(f);
                let (resp, h) = hot(ui, q, ("à envoyer", i));
                rr(&p, q, R_CTRL, t.raised.gamma_multiply(h * 0.7));
                let k = fade(ui.ctx(), resp.id.with("on"), on, 0.16);
                let b =
                    Rect::from_center_size(pos2(q.left() + 24.0, q.center().y), Vec2::splat(18.0));
                rr(&p, b, R_CTRL, t.raised.lerp_to_gamma(t.fill, k));
                text(
                    &p,
                    b.center(),
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(12.0),
                    t.on_accent.gamma_multiply(k),
                );
                text_clip(
                    &p,
                    pos2(q.left() + 48.0, q.center().y),
                    Align2::LEFT_CENTER,
                    &name(f),
                    regular(13.0),
                    t.dim.lerp_to_gamma(t.text, k),
                    w - 64.0,
                );
                if resp.clicked() {
                    if on {
                        self.skip.push(f.clone())
                    } else {
                        self.skip.retain(|s| s != f)
                    }
                }
                y += 32.0
            }
            y += 8.0
        } else {
            let hint = Rect::from_min_size(pos2(l + 8.0, y + 4.0), vec2(w - 16.0, 36.0));
            rr(&p, hint, R_CTRL, t.surface);
            let btn_r = Rect::from_min_size(
                pos2(hint.right() - 108.0, hint.top() + 4.0),
                vec2(104.0, 28.0),
            );
            text_clip(
                &p,
                pos2(hint.left() + 12.0, hint.center().y),
                Align2::LEFT_CENTER,
                "Glisse un fichier sur l'encoche pour l'envoyer",
                regular(12.0),
                t.dim,
                (btn_r.left() - hint.left() - 20.0).max(40.0),
            );
            if cx.chip(ui, btn_r, "Choisir…", "tel-fichiers") {
                let s = cx.s.clone();
                spawn("choisir", move || {
                    match crate::sys::pick_file("Choisir un fichier à envoyer") {
                        Ok(Some(f)) => s.order(Cmd::Send(vec![f])),
                        Ok(None) => {}
                        Err(e) => s.toast(e),
                    }
                });
            }
            y += 44.0;
        }
        if !self.auto {
            let q = Rect::from_min_size(pos2(l + 8.0, y + 4.0), vec2(w - 16.0, CARD));
            self.code(ui, q, &files, cx);
            y += CARD + 8.0
        }
        if alone {
            if !self.auto && self.switch(ui, l, y, w, "Avec LocalSend ou KDE Connect  ›", cx) {
                self.apps = true
            }
            return;
        }
        title(
            &p,
            pos2(l + 16.0, y + 18.0),
            if files.is_empty() {
                "À portée"
            } else {
                "À qui ?"
            },
            &t,
        );
        y += TITLE;
        for d in x.peers.iter().take(5) {
            let mut q = Rect::from_min_size(pos2(l, y), vec2(w, ROW));
            let (resp, h) = tap(ui, &mut q, ("appareil", &d.id));
            rr(&p, q, R_CARD, t.raised.gamma_multiply(0.7 * h));
            text(
                &p,
                pos2(q.left() + 24.0, q.center().y),
                Align2::CENTER_CENTER,
                face(d.kind),
                icon(22.0),
                t.accent,
            );
            text_clip(
                &p,
                pos2(q.left() + 48.0, q.center().y - 9.0),
                Align2::LEFT_CENTER,
                &d.name,
                semi(13.0),
                t.text,
                w - 150.0,
            );
            let via = if d.way == Way::Kde {
                "Relié à ce PC"
            } else {
                "Sur ton réseau"
            };
            text(
                &p,
                pos2(q.left() + 48.0, q.center().y + 9.0),
                Align2::LEFT_CENTER,
                via,
                regular(12.0),
                t.dim,
            );
            if !files.is_empty() {
                text(
                    &p,
                    pos2(q.right() - 16.0, q.center().y),
                    Align2::RIGHT_CENTER,
                    "Envoyer",
                    semi(13.0),
                    t.accent,
                );
            }
            if resp.clicked() {
                if files.is_empty() {
                    cx.s.toast("Dépose d'abord un fichier sur l'encoche")
                } else {
                    share::send(cx.s, &d.id, files.clone())
                }
            }
            y += ROW
        }
    }
}
