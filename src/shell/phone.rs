//! Le téléphone : ce qu'il veut envoyer, ce qui est en route, et à qui envoyer d'ici.
use super::*;
use crate::share::{self, Job, Kind, Net, Offer, Share, Stage, Way};

const HEAD: f32 = 48.0;
const ROW: f32 = 48.0;
const TITLE: f32 = 32.0;
/// Ouvert tout seul, il s'en va de même, un moment après la fin.
const STAY: f64 = 8.0;

#[derive(Default)]
pub(super) struct Phone {
    /// Descendu de lui-même pour une demande : il ne prend pas le clavier.
    pub auto: bool,
    /// Dernière demande montrée.
    pub seen: u64,
    calm: Option<f64>,              // plus rien en cours depuis
    skip: Vec<std::path::PathBuf>,  // fichiers à ne pas envoyer
    given: Vec<std::path::PathBuf>, // choisis dans Fichiers : ils passent avant la réserve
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
    fn job(&self, ui: &mut Ui, r: Rect, j: &Job, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let c = pos2(r.left() + 24.0, r.center().y);
        let one = j.files.first().filter(|_| !j.out && j.stage == Stage::Done);
        let thumb = one
            .filter(|f| picture(f))
            .and_then(|f| cx.img.get(&format!("grand:{}", f.display()), 96));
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
                cx.s.act(Action::Copy(m.clone()))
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
    /// Ce que dit le panneau quand il n'y a personne à qui envoyer.
    fn alone(x: &Share) -> (&'static str, String) {
        match &x.net {
            Net::Off => (
                "Envoie et reçois des fichiers, sans câble ni compte",
                "Installe LocalSend, gratuit, sur ton iPhone ou ton Android. Rien n'arrive sur ce PC sans ton accord.".into(),
            ),
            Net::Broken(e) => ("Le partage n'a pas pu s'allumer", format!("{e}. Nouvel essai dans une minute.")),
            Net::On(_) if x.shut.is_some() => (
                "Le pare-feu de ce PC cache Lucarne au téléphone",
                "Autorise le partage sur le réseau local. Le système te demandera ton mot de passe.".into(),
            ),
            Net::On(_) => (
                "Personne à portée pour l'instant",
                "Ouvre LocalSend sur le téléphone, sur le même Wi-Fi que ce PC.".into(),
            ),
        }
    }
    fn send_h(&self, v: &View) -> f32 {
        match self.listed(v).1 {
            0 => 0.0,
            n => TITLE + n as f32 * 32.0 + 8.0,
        }
    }
}
impl Panel for Phone {
    fn size(&self, cx: &Look) -> Vec2 {
        let x = &cx.v.share;
        let mut h = HEAD + 16.0;
        if let Some(o) = &x.offer {
            h += Self::offer_h(o)
        }
        h += Self::jobs(x).len() as f32 * ROW;
        if x.offer.is_none() {
            h += if x.peers.is_empty() {
                160.0
            } else {
                let empty_stash = if self.listed(cx.v).1 == 0 { 44.0 } else { 0.0 };
                TITLE + x.peers.len().min(5) as f32 * ROW + self.send_h(cx.v) + empty_stash
            }
        }
        vec2(420.0, h)
    }
    fn open(&mut self, cx: &mut Cx) {
        (self.auto, self.calm) = (false, None);
        // Un seul fichier part d'office, le dernier posé : jamais toute la réserve par surprise.
        self.skip = cx.v.stash.iter().skip(1).cloned().collect();
        self.given.clear();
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
        // Personne à qui les donner encore : on dit qu'ils attendent.
        if !self.given.is_empty() && x.peers.is_empty() {
            text(
                &p,
                pos2(r.right() - 56.0, r.top() + 26.0),
                Align2::RIGHT_CENTER,
                format!("{} à envoyer", count(self.given.len(), 0)),
                regular(12.0),
                t.dim,
            );
        }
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
            self.job(ui, Rect::from_min_size(pos2(l, y), vec2(w, ROW)), j, cx);
            y += ROW
        }
        if x.offer.is_some() {
            return;
        }
        if x.peers.is_empty() {
            let (a, b) = Self::alone(&x);
            text_clip(
                &p,
                pos2(l + 16.0, y + 20.0),
                Align2::LEFT_CENTER,
                a,
                semi(13.0),
                t.text,
                w - 32.0,
            );
            let g = p.layout(b, regular(13.0), t.dim, w - 32.0);
            p.galley(pos2(l + 16.0, y + 40.0), g, t.dim);
            let foot = Rect::from_min_size(pos2(l + 16.0, y + 108.0), vec2(w - 32.0, 32.0));
            let mut u = ui.new_child(
                UiBuilder::new()
                    .max_rect(foot)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            u.spacing_mut().item_spacing.x = 8.0;
            match &x.net {
                Net::Off => {
                    if button(&mut u, "", "Allumer le partage", true, &t).clicked() {
                        cx.s.set(|c| c.share = true)
                    }
                    if button(&mut u, ic::GLOBE, "Obtenir LocalSend", false, &t).clicked() {
                        cx.s.act(Action::Url("https://localsend.org".into()));
                    }
                }
                Net::Broken(_) => {
                    if button(&mut u, "", "Réessayer", true, &t).clicked() {
                        share::look(cx.s);
                        cx.s.toast("Nouvelle tentative de partage…");
                    }
                }
                Net::On(_) if x.shut.is_some() => {
                    if button(&mut u, "", "Autoriser", true, &t).clicked() {
                        share::unlock(cx.s)
                    }
                    if button(&mut u, "", "Chercher à nouveau", false, &t).clicked() {
                        share::look(cx.s);
                    }
                }
                Net::On(_) => {
                    if button(&mut u, "", "Chercher à nouveau", true, &t).clicked() {
                        share::look(cx.s);
                        cx.s.toast("Recherche d'appareils sur le Wi-Fi…");
                    }
                    if button(&mut u, ic::GLOBE, "Obtenir LocalSend", false, &t).clicked() {
                        cx.s.act(Action::Url("https://localsend.org".into()));
                    }
                }
            }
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
            if cx.chip(ui, btn_r, "Ouvrir Fichiers", "tel-fichiers") {
                cx.s.act(Action::Tool(vec!["files".into()]));
                cx.go(Open::None);
            }
            y += 44.0;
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
                "Par KDE Connect"
            } else {
                "Par LocalSend"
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
