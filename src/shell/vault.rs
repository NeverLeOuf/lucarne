//! Le coffre : codes à 6 chiffres, ajoutés en lisant leur QR code à l'écran, depuis une autre application ou à la main.
use super::*;
use crate::vault::{self, Hush, State, Wanted, import};
use std::sync::{Arc, Mutex};

const LINE: f32 = 56.0;
const ROWS: usize = 6;
/// Les codes par SMS ne passent pas par Lucarne : le téléphone les envoie au PC comme une notification, et l'encoche les propose.
const SMS: &str = if cfg!(windows) {
    "Codes par SMS : relie ton iPhone ou Android avec « Mobile connecté », ils s'affichent dans l'encoche."
} else {
    "Codes par SMS : relie un Android avec KDE Connect, ils s'affichent dans l'encoche. Un iPhone ne les donne pas à Linux."
};

/// Range ce qui vient d'être lu, le dit, et répond s'il reste des QR codes au même export.
fn tell(s: &S, h: import::Haul) -> Result<bool, String> {
    let more = h.part.is_some_and(|(_, i, n)| i + 1 < n);
    s.toast(import::keep(s, h)?);
    Ok(more)
}
/// Le temps que l'encoche soit rentrée et que l'écran se redessine sans elle.
const AWAY: std::time::Duration = std::time::Duration::from_millis(260);
#[derive(Default)]
struct ScanSlot {
    busy: bool,
    /// Lu, et s'il manque encore des QR codes au même export.
    done: Option<Result<bool, String>>,
}

pub(super) struct Codes {
    adding: bool,
    importing: bool, // depuis une autre application
    site: String,
    key: String,
    focus: bool, // le premier champ prend le clavier à l'ouverture du formulaire
    err: Option<String>,
    gone: Option<String>, // compte à retirer, à confirmer
    top: f32,             // défilement de la liste
    sel: usize,           // ligne choisie ; après la dernière, « Ajouter »
    scan: Arc<Mutex<ScanSlot>>,
}
impl Default for Codes {
    fn default() -> Self {
        Self {
            adding: false,
            importing: false,
            site: String::new(),
            key: String::new(),
            focus: false,
            err: None,
            gone: None,
            top: 0.0,
            sel: 0,
            scan: Arc::new(Mutex::new(ScanSlot::default())),
        }
    }
}
impl Codes {
    fn form(&self, v: &vault::Vault) -> bool {
        !self.importing && (self.adding || (v.state == State::Ready && v.list.is_empty()))
    }
    fn clear(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
        self.site.clear();
        self.err = None;
        self.adding = false;
        self.importing = false;
    }
    /// Lit le QR code affiché. L'encoche rentre d'abord : elle ne doit jamais le cacher. Elle ne revient que s'il reste à faire.
    fn start_scan(&mut self, cx: &mut Cx) {
        {
            let mut st = self.scan.lock().unwrap_or_else(|e| e.into_inner());
            if st.busy {
                return;
            }
            st.busy = true;
            st.done = None;
        }
        let slot = self.scan.clone();
        let s = cx.s.clone();
        cx.go(Open::None);
        if cfg!(test) {
            return;
        }
        spawn("qr-2fa", move || {
            std::thread::sleep(AWAY);
            let r = match crate::qr::scan_screen(vault::is_key) {
                Ok(None) => {
                    slot.lock().unwrap_or_else(|e| e.into_inner()).busy = false;
                    return s.toast("Lecture annulée");
                }
                Ok(Some(all)) => import::codes(all).and_then(|h| tell(&s, h)),
                Err(e) => Err(e),
            };
            crate::services::tidy();
            let back = !matches!(r, Ok(false));
            {
                let mut st = slot.lock().unwrap_or_else(|e| e.into_inner());
                (st.busy, st.done) = (false, Some(r));
            }
            if back {
                s.order(Cmd::Scanned)
            }
        });
    }
    fn poll_scan(&mut self) -> bool {
        let (busy, done) = {
            let mut st = self.scan.lock().unwrap_or_else(|e| e.into_inner());
            (st.busy, st.done.take())
        };
        if let Some(res) = done {
            match res {
                // La suite de l'export attend.
                Ok(more) => {
                    self.clear();
                    self.importing = more
                }
                Err(e) => {
                    self.clear();
                    (self.adding, self.err) = (true, Some(e))
                }
            }
        }
        busy
    }
}
impl Panel for Codes {
    fn size(&self, cx: &Look) -> Vec2 {
        let v = &cx.v.vault;
        let h = if self.importing {
            348.0
        } else if self.form(v) {
            444.0
        } else if v.state != State::Ready {
            176.0
        } else {
            64.0 + v.list.len().min(ROWS) as f32 * LINE + 68.0
        };
        vec2(464.0, h.min(cx.high - 2.0 * cx.band - BACK))
    }
    fn open(&mut self, cx: &mut Cx) {
        self.clear();
        (self.gone, self.top, self.focus) = (None, 0.0, true);
        self.sel = match &cx.v.wanted {
            Wanted::Many(site) => cx.v.vault.list.iter().position(|a| a.site == *site),
            Wanted::One(id) => cx.v.vault.list.iter().position(|a| a.id == *id),
            _ => None,
        }
        .unwrap_or(0);
        self.top = (self.sel + 1).saturating_sub(ROWS) as f32 * LINE;
        vault::open(cx.s, true);
    }
    /// Une clé tapée puis abandonnée ne reste pas en mémoire.
    fn shut(&mut self) {
        self.clear()
    }
    fn back(&mut self) -> bool {
        let had = self.adding || self.importing || self.gone.is_some();
        self.clear();
        self.gone = None;
        had
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let scanning = self.poll_scan();
        let t = cx.t;
        let v = cx.v.vault.clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        text(
            ui.painter(),
            pos2(l + 4.0, r.top() + 30.0),
            Align2::LEFT_CENTER,
            if self.importing {
                "Importer mes comptes"
            } else {
                "Codes de connexion"
            },
            semi(15.0),
            t.text,
        );
        if self.importing && v.state == State::Ready {
            return self.draw_import(ui, r, scanning, cx);
        }
        if self.form(&v) {
            return self.draw_form(ui, r, !v.list.is_empty(), scanning, cx);
        }
        if v.state != State::Ready {
            let say = match &v.state {
                State::Bad(e) => e.as_str(),
                State::Locked => "Le trousseau est resté fermé",
                _ => "Ouverture du trousseau… Réponds à sa fenêtre si elle s'affiche.",
            };
            let g = ui
                .painter()
                .layout(say.to_owned(), regular(13.0), t.dim, w - 8.0);
            ui.painter().galley(pos2(l + 4.0, r.top() + 56.0), g, t.dim);
            if !matches!(v.state, State::Opening | State::Unread) {
                let q = Rect::from_min_size(pos2(l, cx.brim - 48.0), vec2(112.0, 32.0));
                if cx.chip(ui, q, "Réessayer", "ouvrir le trousseau") {
                    vault::open(cx.s, true)
                }
                if cx.chip(
                    ui,
                    q.translate(vec2(120.0, 0.0)),
                    "Réglages",
                    "reglages trousseau",
                ) {
                    cx.ask(Ask::Settings("Services"))
                }
            }
            return;
        }
        let list_top = r.top() + 54.0;
        let at = vault::now();
        let list_h = (cx.brim - 62.0 - list_top).max(LINE);
        let list = Rect::from_min_size(
            pos2(l, list_top),
            vec2(w, (v.list.len().min(ROWS) as f32 * LINE).min(list_h)),
        );
        let more = (v.list.len() as f32 * LINE - list.height()).max(0.0);
        if ui.rect_contains_pointer(list) {
            self.top -= ui.input(|i| i.smooth_scroll_delta().y)
        }
        // Flèches, Entrée et Suppr font tout ce que fait la souris.
        let n = v.list.len();
        let sel = self.sel.min(n);
        self.sel = if pressed(ui, Key::ArrowDown) {
            (sel + 1).min(n)
        } else if pressed(ui, Key::ArrowUp) {
            sel.saturating_sub(1)
        } else {
            sel
        };
        if self.sel != sel && self.sel < n {
            let y = self.sel as f32 * LINE;
            self.top = self.top.clamp(y + LINE - list.height(), y);
            self.gone = None
        }
        let (enter, del) = (pressed(ui, Key::Enter), pressed(ui, Key::Delete));
        self.top = self.top.clamp(0.0, more);
        let base = ui.opacity();
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(list));
        for (i, a) in v.list.iter().enumerate() {
            let q = Rect::from_min_size(
                list.min + vec2(0.0, i as f32 * LINE - self.top),
                vec2(w, LINE - 8.0),
            );
            if !q.intersects(list) {
                continue;
            }
            let (q, p) = cx.rise(ui, base, q, i);
            if self.gone.as_ref() == Some(&a.id) {
                self.confirm(ui, q, a, enter, del, cx);
                continue;
            }
            let bin = Rect::from_min_max(pos2(q.right() - 40.0, q.top()), q.max);
            let (resp, h) = hot(ui, q.with_max_x(bin.left()), ("code", &a.id));
            let on = i == self.sel;
            rr(
                &p,
                q,
                R_CTRL,
                t.raised.gamma_multiply(if on { 1.0 } else { 0.7 * h }),
            );
            let lead = pos2(q.left() + 20.0, q.center().y);
            ring(&p, lead, 8.0, a.left(at), 2.5, t.fill, t.raised);
            let code = text(
                &p,
                pos2(bin.left() - 8.0, q.center().y),
                Align2::RIGHT_CENTER,
                if cx.v.veil {
                    piece::HIDDEN.into()
                } else {
                    vault::spaced(&a.code(at as u64))
                },
                display(20.0),
                t.text,
            );
            let (tx, room) = (q.left() + 40.0, code.left() - q.left() - 56.0);
            let y = if a.login.is_empty() { 0.0 } else { 9.0 };
            text_clip(
                &p,
                pos2(tx, q.center().y - y),
                Align2::LEFT_CENTER,
                &a.site,
                semi(13.0),
                t.text,
                room,
            );
            text_clip(
                &p,
                pos2(tx, q.center().y + y),
                Align2::LEFT_CENTER,
                &a.login,
                regular(12.0),
                t.dim,
                room,
            );
            let (b, hb) = hot(ui, bin, ("retirer", &a.id));
            text(
                &p,
                bin.center(),
                Align2::CENTER_CENTER,
                ic::TRASH,
                icon(18.0),
                t.dim.lerp_to_gamma(t.warn, hb),
            );
            if b.on_hover_text("Retirer ce compte").clicked() || on && del {
                self.sel = i;
                self.gone = Some(a.id.clone())
            } else if resp.clicked() || on && enter {
                cx.s.act(Action::Secret(Hush::new(a.code(at as u64))));
                cx.s.toast("Code copié");
                cx.go(Open::None)
            }
        }
        ui.set_clip_rect(clip);
        ui.set_opacity(base);
        let y = cx.brim - 48.0;
        let scan_r = Rect::from_min_size(pos2(l, y), vec2(150.0, 32.0));
        if action_pill(
            ui,
            scan_r,
            ic::CAMERA,
            if scanning {
                "Lecture…"
            } else {
                "Lire un QR code"
            },
            true,
            "coffre-scan-qr",
            &t,
        ) && !scanning
        {
            self.start_scan(cx);
        }
        let plus = Rect::from_min_size(pos2(scan_r.right() + 8.0, y), vec2(114.0, 32.0));
        if self.sel == n {
            ui.painter().rect_stroke(
                plus,
                R_CTRL,
                Stroke::new(2.0, t.accent),
                StrokeKind::Outside,
            );
        }
        if cx.chip(ui, plus, "Ajouter…", "ajouter") || self.sel == n && enter {
            self.clear();
            (self.adding, self.focus) = (true, true)
        }
        // Une image par seconde : l'anneau n'a pas besoin de plus.
        ui.ctx().request_repaint_after(Duration::from_millis(
            1000 - (at.fract() * 1000.0) as u64 % 1000 + 5,
        ))
    }
}
impl Codes {
    fn confirm(
        &mut self,
        ui: &mut Ui,
        q: Rect,
        a: &vault::Account,
        no_key: bool,
        yes_key: bool,
        cx: &mut Cx,
    ) {
        let t = cx.t;
        let p = ui.painter().clone();
        rr(&p, q, R_CTRL, t.raised);
        let no = Rect::from_center_size(pos2(q.right() - 48.0, q.center().y), vec2(80.0, 32.0));
        let yes = no.translate(vec2(-88.0, 0.0));
        for (dy, s, f, c) in [
            (-9.0, format!("Retirer {} ?", a.site), semi(13.0), t.text),
            (
                9.0,
                "Garde d'abord un code de secours".into(),
                regular(12.0),
                t.warn,
            ),
        ] {
            text_clip(
                &p,
                pos2(q.left() + 16.0, q.center().y + dy),
                Align2::LEFT_CENTER,
                &s,
                f,
                c,
                yes.left() - q.left() - 24.0,
            );
        }
        if cx.chip(ui, yes, "Retirer", "oui") || yes_key {
            vault::remove(cx.s, &a.id);
            self.gone = None
        } else if cx.chip(ui, no, "Garder", "non") || no_key {
            self.gone = None
        }
    }
    fn draw_form(&mut self, ui: &mut Ui, r: Rect, back: bool, scanning: bool, cx: &mut Cx) {
        let t = cx.t;
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let say = |ui: &Ui, y: f32, s: &str, c: Color32| {
            let g = ui.painter().layout(s.to_owned(), regular(12.0), c, w - 8.0);
            ui.painter().galley(pos2(l + 4.0, y), g, c);
        };
        // Les deux façons qui ne demandent rien à recopier, puis les SMS, puis la clé à la main.
        let mut top_y = r.top() + 50.0;
        let wide = |y: f32| Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
        if action_pill(
            ui,
            wide(top_y),
            ic::CAMERA,
            if scanning {
                "Lecture de l'écran…"
            } else {
                "Lire le QR code affiché à l'écran"
            },
            true,
            "form-scan-qr",
            &t,
        ) && !scanning
        {
            self.start_scan(cx);
        }
        if action_pill(
            ui,
            wide(top_y + 44.0),
            ic::DOWNLOAD_SIMPLE,
            "Importer depuis Google Authenticator / Authy",
            false,
            "form-import",
            &t,
        ) {
            self.clear();
            self.importing = true;
            return;
        }
        say(ui, top_y + 92.0, SMS, t.dim);
        top_y += 88.0;
        say(
            ui,
            top_y + 44.0,
            "Ou à la main : devant le QR code du site, choisis « Saisir la clé ».",
            t.dim,
        );
        let field = |ui: &mut Ui, n: usize, s: &mut String, name: &str, hint: &str, hide: bool| {
            let y = top_y + 82.0 + n as f32 * 58.0;
            title(ui.painter(), pos2(l + 4.0, y + 8.0), name, &t);
            let q = Rect::from_min_size(pos2(l, y + 20.0), vec2(w, 32.0));
            rr(ui.painter(), q, R_CTRL, t.raised);
            let e = ui.put(
                q.shrink2(vec2(12.0, 4.0)),
                TextEdit::singleline(s)
                    .id(Id::unique(("coffre", n)))
                    .char_limit(2000)
                    .password(hide)
                    .frame(Frame::NONE)
                    .font(regular(13.0))
                    .align(Align2::LEFT_CENTER)
                    .hint_text(RichText::new(hint).color(t.dim)),
            );
            if e.has_focus() {
                ui.painter()
                    .rect_stroke(q, R_CTRL, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            }
            e
        };
        let a = field(
            ui,
            0,
            &mut self.site,
            "Site",
            "GitHub, Discord, ma banque…",
            false,
        );
        field(
            ui,
            1,
            &mut self.key,
            "Clé",
            "Colle ici la clé donnée par le site",
            true,
        );
        if std::mem::take(&mut self.focus) {
            a.request_focus()
        }
        match &self.err {
            Some(e) => say(ui, top_y + 204.0, e, t.warn),
            None => say(
                ui,
                top_y + 204.0,
                "Gardée par le trousseau de ton système, sur ce PC seulement.",
                t.dim,
            ),
        }
        // La dernière copie texte, déjà en mémoire : la coller ne fait rien attendre.
        let clip =
            cx.s.get()
                .clips
                .front()
                .and_then(|c| c.as_text())
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 512)
                .map(str::to_owned);
        #[derive(Clone, Copy, PartialEq)]
        enum Do {
            Add,
            Leave,
            Link,
            Paste,
            Show,
        }
        let mut all = vec![(Do::Add, "Ajouter")];
        if self.key.is_empty() && cx.v.caught.is_some() {
            all.push((Do::Link, "Ajouter le lien copié"))
        } else if self.key.is_empty() && clip.is_some() {
            all.push((Do::Paste, "Coller la copie"))
        } else if !back && !cx.v.cfg.vault {
            all.push((Do::Show, "Activer dans l'encoche"))
        }
        if back {
            all.push((Do::Leave, "Annuler"))
        }
        let enter = ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut run = (enter && !self.key.trim().is_empty()).then_some(Do::Add);
        // Parts égales, sur toute la largeur.
        let part = (w - 8.0 * (all.len() - 1) as f32) / all.len() as f32;
        for (i, (what, name)) in all.into_iter().enumerate() {
            let q = Rect::from_min_size(
                pos2(l + i as f32 * (part + 8.0), cx.brim - 48.0),
                vec2(part, 32.0),
            );
            if cx.chip(ui, q, name, name) {
                run = Some(what)
            }
        }
        match run {
            Some(Do::Add) => match vault::add(cx.s, &self.site, &self.key) {
                Ok(()) => self.clear(),
                Err(e) => self.err = Some(e),
            },
            Some(Do::Leave) => self.clear(),
            Some(Do::Link) => {
                vault::accept(cx.s);
                self.clear()
            }
            Some(Do::Paste) => {
                self.key = clip.unwrap_or_default();
                self.err = None
            }
            Some(Do::Show) => cx.s.set(|c| c.vault = true),
            None => {}
        }
    }
    /// Ses comptes, d'un coup, depuis une autre application.
    fn draw_import(&mut self, ui: &mut Ui, r: Rect, scanning: bool, cx: &mut Cx) {
        let t = cx.t;
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let say = |ui: &Ui, y: f32, s: &str, c: Color32| {
            let g = ui.painter().layout(s.to_owned(), regular(12.0), c, w - 8.0);
            let h = g.size().y;
            ui.painter().galley(pos2(l + 4.0, y), g, c);
            y + h
        };
        // Le signe du menu vient de la police d'icônes : celle du texte ne l'a pas toujours.
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = w - 8.0;
        for (s, f) in [
            ("Sur Google Authenticator : Menu ", regular(12.0)),
            (ic::LIST, icon(12.0)),
            (
                if cfg!(windows) {
                    " → Transférer des comptes → Exporter.\nPrends le QR code en photo, puis choisis cette photo ci-dessous."
                } else {
                    " → Transférer des comptes → Exporter.\nPrends le QR code en photo ou en capture, puis choisis-la ci-dessous."
                },
                regular(12.0),
            ),
        ] {
            job.append(s, 0.0, egui::TextFormat::simple(f, t.text));
        }
        let g = ui.painter().layout_job(job);
        let mut y = r.top() + 52.0 + g.size().y + 12.0;
        ui.painter()
            .galley(pos2(l + 4.0, r.top() + 52.0), g, t.text);
        let leave = Rect::from_min_size(pos2(l, cx.brim - 48.0), vec2(w, 32.0));
        let mut wide = |ui: &Ui, ico: &str, name: &str, first: bool| {
            let q = Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
            y += 44.0;
            action_pill(ui, q, ico, name, first, name, &t)
        };
        let shot = if scanning {
            "Lecture de l'écran…"
        } else {
            "Lire le QR code affiché à l'écran"
        };
        if wide(ui, ic::CAMERA, shot, true) && !scanning {
            self.start_scan(cx)
        }
        if wide(
            ui,
            ic::FOLDER_OPEN,
            "Choisir un fichier ou une photo…",
            false,
        ) {
            // La fenêtre du bureau doit pouvoir passer devant : le panneau lui laisse la place, et le résultat vient dans l'encoche.
            let s = cx.s.clone();
            spawn("import-2fa", move || {
                let r = crate::sys::pick_file("Importer des comptes").and_then(|p| match p {
                    Some(p) => import::file(&p)
                        .and_then(|h| Ok((h.skipped == 0, import::keep(&s, h)?)))
                        .map(|(whole, say)| Some((p, say, whole))),
                    None => Ok(None),
                });
                match r {
                    Ok(Some((p, say, whole))) => crate::shelf::imported(&s, p, say, whole),
                    Ok(None) => {}
                    Err(e) => s.toast(e),
                }
            });
            cx.go(Open::None)
        }
        let y = say(
            ui,
            y + 4.0,
            "Accepte aussi l'export de Mots de passe (Apple), 2FAS, Aegis, Bitwarden ou Proton Pass.",
            t.dim,
        );
        say(
            ui,
            y + 8.0,
            "Authy ne sait pas exporter : sur chaque site, affiche de nouveau le QR code de la connexion en deux étapes, puis capture-le ici.",
            t.dim,
        );
        if let Some(e) = &self.err {
            say(ui, cx.brim - 76.0, e, t.warn);
        }
        if cx.chip(ui, leave, "Retour", "import retour") {
            self.clear()
        }
    }
}

fn action_pill(
    ui: &Ui,
    mut r: Rect,
    ico: &str,
    label: &str,
    primary: bool,
    id: &str,
    t: &Theme,
) -> bool {
    let (resp, h) = tap(ui, &mut r, id);
    let p = ui.painter();
    rr(
        p,
        r,
        R_CTRL,
        if primary {
            t.fill.lerp_to_gamma(t.text, 0.14 * h)
        } else {
            t.raised.gamma_multiply(0.5 + 0.45 * h)
        },
    );
    let fg = if primary { t.on_accent } else { t.text };
    let tw = width(p, label, semi(12.0)).min((r.width() - 34.0).max(20.0));
    let x0 = r.center().x - (tw + 20.0) / 2.0;
    text(
        p,
        pos2(x0 + 8.0, r.center().y),
        Align2::CENTER_CENTER,
        ico,
        icon(14.0),
        if primary { fg } else { t.accent },
    );
    text_clip(
        p,
        pos2(x0 + 20.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        semi(12.0),
        fg,
        (r.width() - 30.0).max(20.0),
    );
    resp.clicked()
}
