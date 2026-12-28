//! Le coffre : codes 2FA à 6 chiffres, scan QR code à l'écran en 1 clic et codes reçus par e-mail (Gmail, Outlook, iCloud, IMAP).
use super::*;
use crate::{
    mail::{self, MailConfig, MailProvider},
    vault::{self, Hush, State, Wanted, import},
};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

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
#[derive(Default)]
struct ScanSlot {
    busy: bool,
    /// Lu, et s'il manque encore des QR codes au même export.
    done: Option<Result<bool, String>>,
    /// Une webcam lisible est branchée.
    cam: bool,
}

pub(super) struct Codes {
    adding: bool,
    importing: bool, // depuis une autre application
    #[cfg(target_os = "linux")]
    cam: Option<(crate::webcam::Cam, Option<TextureHandle>)>,
    mail_wizard: bool,
    site: String,
    key: String,
    focus: bool, // le premier champ prend le clavier à l'ouverture du formulaire
    err: Option<String>,
    gone: Option<String>, // compte à retirer, à confirmer
    top: f32,             // défilement de la liste
    sel: usize,           // ligne choisie ; après la dernière, « Ajouter »
    scan: Arc<Mutex<ScanSlot>>,
    // Champs de l'assistant e-mail (Gmail, Outlook, iCloud, IMAP)
    mail_provider: MailProvider,
    mail_email: String,
    leaving: bool, // le bouton demande confirmation
    mail_pass: String,
    mail_host: String,
}
impl Default for Codes {
    fn default() -> Self {
        Self {
            adding: false,
            importing: false,
            #[cfg(target_os = "linux")]
            cam: None,
            mail_wizard: false,
            site: String::new(),
            key: String::new(),
            focus: false,
            err: None,
            gone: None,
            top: 0.0,
            sel: 0,
            scan: Arc::new(Mutex::new(ScanSlot::default())),
            mail_provider: MailProvider::Gmail,
            mail_email: String::new(),
            leaving: false,
            mail_pass: String::new(),
            mail_host: String::new(),
        }
    }
}
impl Codes {
    fn form(&self, v: &vault::Vault) -> bool {
        !self.mail_wizard
            && !self.importing
            && (self.adding || (v.state == State::Ready && v.list.is_empty()))
    }
    fn clear(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
        zeroize::Zeroize::zeroize(&mut self.mail_pass);
        self.site.clear();
        self.err = None;
        self.adding = false;
        self.importing = false;
        #[cfg(target_os = "linux")]
        {
            self.cam = None
        }
        self.mail_wizard = false;
    }
    fn open_import(&mut self, cx: &Look) {
        self.clear();
        self.importing = true;
        #[cfg(target_os = "linux")]
        {
            let (slot, s) = (self.scan.clone(), cx.s.clone());
            spawn("webcams", move || {
                let on = !crate::webcam::list().is_empty();
                slot.lock().unwrap_or_else(|e| e.into_inner()).cam = on;
                s.wake()
            })
        }
        #[cfg(windows)]
        let _ = cx;
    }
    fn open_mail_wizard(&mut self, cx: &Look) {
        self.clear();
        self.mail_wizard = true;
        self.focus = true;
        if let Some(cfg) = &cx.v.mail.config {
            self.mail_provider = cfg.provider;
            self.mail_email = cfg.email.clone();
            self.mail_host = cfg.host.clone();
        }
    }
    fn start_scan(&mut self, cx: &mut Cx) {
        {
            let mut st = self.scan.lock().unwrap_or_else(|e| e.into_inner());
            if st.busy {
                return;
            }
            st.busy = true;
            st.done = None;
        }
        self.err = None;
        let slot = self.scan.clone();
        let s = cx.s.clone();
        cx.s.toast("Encadre le QR code à lire");
        spawn("qr-2fa", move || {
            let r = crate::qr::scan_screen()
                .and_then(import::codes)
                .and_then(|h| tell(&s, h));
            let mut st = slot.lock().unwrap_or_else(|e| e.into_inner());
            (st.busy, st.done) = (false, Some(r));
            drop(st);
            s.wake();
        });
    }
    fn poll_scan(&mut self) -> bool {
        let (busy, done) = {
            let mut st = self.scan.lock().unwrap_or_else(|e| e.into_inner());
            (st.busy, st.done.take())
        };
        if let Some(res) = done {
            match res {
                // La suite de l'export attend : on reste là où l'on en était.
                Ok(more) => {
                    if !(more && self.importing) {
                        self.clear()
                    }
                }
                Err(e) => self.err = Some(e),
            }
        }
        busy
    }
}
impl Panel for Codes {
    fn size(&self, cx: &Look) -> Vec2 {
        let v = &cx.v.vault;
        let mail_card = if cx.v.mail.code.is_some() || cx.v.mail.config.is_some() {
            58.0
        } else {
            0.0
        };
        let h = if self.mail_wizard {
            let extra = match self.mail_provider {
                MailProvider::Imap => 8.0,
                p if p.closed() => -148.0,
                _ => 16.0,
            };
            378.0 + extra
        } else if self.importing {
            #[cfg(target_os = "linux")]
            if self.cam.is_some() {
                return vec2(464.0, 420.0f32.min(cx.high - 2.0 * cx.band - BACK));
            }
            let cam = self.scan.lock().unwrap_or_else(|e| e.into_inner()).cam;
            if cam { 392.0 } else { 348.0 }
        } else if self.form(v) {
            488.0
        } else if v.state != State::Ready {
            176.0
        } else {
            64.0 + mail_card + v.list.len().min(ROWS) as f32 * LINE + 68.0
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
        if cx.v.mail.config.is_some() && !cx.v.mail.busy {
            mail::check(cx.s);
        }
    }
    /// Une clé tapée puis abandonnée ne reste pas en mémoire.
    fn shut(&mut self) {
        self.clear()
    }
    fn back(&mut self) -> bool {
        let had = self.adding || self.importing || self.mail_wizard || self.gone.is_some();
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
            if self.mail_wizard {
                "Codes reçus par e-mail"
            } else if self.importing {
                "Importer mes comptes"
            } else {
                "Codes de connexion"
            },
            semi(15.0),
            t.text,
        );
        if self.mail_wizard {
            return self.draw_mail_wizard(ui, r, cx);
        }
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
                    "Codes par e-mail",
                    "trousseau-mail",
                ) {
                    self.open_mail_wizard(cx);
                }
                if cx.chip(
                    ui,
                    Rect::from_min_size(pos2(l + 240.0, cx.brim - 48.0), vec2(96.0, 32.0)),
                    "Réglages",
                    "reglages trousseau",
                ) {
                    cx.ask(Ask::Settings("Données"))
                }
            }
            return;
        }
        let mut list_top = r.top() + 54.0;
        // Carte e-mail (code récent détecté ou statut boîte connectée)
        if cx.v.mail.code.is_some() || cx.v.mail.config.is_some() {
            let card = Rect::from_min_size(pos2(l, list_top), vec2(w, 50.0));
            self.draw_mail_banner(ui, card, cx);
            list_top += 58.0;
        }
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
        // 3 actions directes : Scanner un QR à l'écran, Ajouter une clé, Codes par e-mail
        let scan_r = Rect::from_min_size(pos2(l, y), vec2(150.0, 32.0));
        if action_pill(
            ui,
            scan_r,
            ic::CAMERA,
            if scanning { "Scan…" } else { "Scanner un QR" },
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
        let mail_r = Rect::from_min_size(
            pos2(plus.right() + 8.0, y),
            vec2((r.right() - 16.0 - (plus.right() + 8.0)).max(110.0), 32.0),
        );
        let mail_lbl = if cx.v.mail.config.is_some() {
            "Boîte e-mail"
        } else {
            "Codes par e-mail"
        };
        if action_pill(ui, mail_r, ic::ENVELOPE, mail_lbl, false, "coffre-mail", &t) {
            self.open_mail_wizard(cx);
        }
        // Une image par seconde : l'anneau n'a pas besoin de plus.
        ui.ctx().request_repaint_after(Duration::from_millis(
            1000 - (at.fract() * 1000.0) as u64 % 1000 + 5,
        ))
    }
}
impl Codes {
    fn draw_mail_banner(&mut self, ui: &mut Ui, card: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let m = cx.v.mail.clone();
        rr(&p, card, R_CARD, t.surface);
        text(
            &p,
            pos2(card.left() + 20.0, card.center().y),
            Align2::CENTER_CENTER,
            ic::ENVELOPE,
            icon_fill(18.0),
            t.accent,
        );
        let ref_r =
            Rect::from_center_size(pos2(card.right() - 22.0, card.center().y), vec2(28.0, 28.0));
        if icon_btn(
            ui,
            ref_r.center(),
            14.0,
            ic::ARROW_CLOCKWISE,
            &t,
            "rafraichir-mail",
        )
        .on_hover_text("Vérifier les nouveaux codes e-mail")
        .clicked()
        {
            mail::check(cx.s);
        }
        if let Some(code) = &m.code {
            let copy_r = Rect::from_center_size(
                pos2(ref_r.left() - 62.0, card.center().y),
                vec2(108.0, 28.0),
            );
            let (resp, h) = hot(ui, copy_r, "copier-code-mail");
            rr(&p, copy_r, R_CTRL, t.fill.lerp_to_gamma(t.text, 0.14 * h));
            text(
                &p,
                copy_r.center(),
                Align2::CENTER_CENTER,
                if cx.v.veil {
                    piece::HIDDEN.into()
                } else {
                    vault::spaced(&code.code)
                },
                semi(13.0),
                t.on_accent,
            );
            if resp
                .on_hover_text("Copier ce code reçu par e-mail")
                .clicked()
            {
                cx.s.act(Action::Secret(Hush::new(code.code.clone())));
                cx.s.toast("Code e-mail copié");
                cx.go(Open::None);
            }
            let room = (copy_r.left() - (card.left() + 38.0) - 8.0).max(60.0);
            text_clip(
                &p,
                pos2(card.left() + 38.0, card.center().y - 8.0),
                Align2::LEFT_CENTER,
                &format!("Code e-mail · {}", code.from),
                semi(12.0),
                t.text,
                room,
            );
            text_clip(
                &p,
                pos2(card.left() + 38.0, card.center().y + 9.0),
                Align2::LEFT_CENTER,
                &code.subject,
                regular(12.0),
                t.dim,
                room,
            );
        } else {
            let who = m
                .config
                .as_ref()
                .map(|c| format!("{} · {}", c.provider.name(), c.email))
                .unwrap_or_default();
            let sub = if m.busy {
                "Vérification de la boîte de réception…".to_owned()
            } else if let Some(e) = &m.err {
                e.clone()
            } else {
                "Aucun code reçu récemment · clic ↻ pour actualiser".to_owned()
            };
            let room = (ref_r.left() - (card.left() + 38.0) - 8.0).max(80.0);
            text_clip(
                &p,
                pos2(card.left() + 38.0, card.center().y - 8.0),
                Align2::LEFT_CENTER,
                &who,
                semi(12.0),
                t.text,
                room,
            );
            text_clip(
                &p,
                pos2(card.left() + 38.0, card.center().y + 9.0),
                Align2::LEFT_CENTER,
                &sub,
                regular(12.0),
                if m.err.is_some() { t.warn } else { t.dim },
                room,
            );
        }
    }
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
                "Encadre le QR code…"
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
            ic::ENVELOPE,
            "Recevoir mes codes par e-mail",
            false,
            "form-mail-wizard",
            &t,
        ) {
            self.open_mail_wizard(cx);
            return;
        }
        if action_pill(
            ui,
            wide(top_y + 88.0),
            ic::DOWNLOAD_SIMPLE,
            "Importer depuis Google Authenticator / Authy",
            false,
            "form-import",
            &t,
        ) {
            self.open_import(cx);
            return;
        }
        say(ui, top_y + 136.0, SMS, t.dim);
        top_y += 132.0;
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
                    " → Transférer des comptes → Exporter.\nScanne le QR code avec ta webcam ou une capture."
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
        #[cfg(target_os = "linux")]
        if let Some((cam, tex)) = &mut self.cam {
            let (image, line, over) = {
                let mut v = cam.view();
                (v.image.take(), v.say.clone(), v.over.take())
            };
            if let Some(i) = image {
                match tex {
                    Some(x) => x.set(i, Default::default()),
                    None => *tex = Some(ui.ctx().load_texture("webcam", i, Default::default())),
                }
            }
            let q = Rect::from_min_size(pos2(l, y), vec2(w, (w * 9.0 / 16.0).min(220.0)));
            rr(ui.painter(), q, R_CARD, t.raised);
            match tex {
                Some(x) => cover(ui.painter(), q, R_CARD, x, 1.0),
                None => {
                    text(
                        ui.painter(),
                        q.center(),
                        Align2::CENTER_CENTER,
                        "Ouverture de la webcam…",
                        regular(12.0),
                        t.dim,
                    );
                }
            }
            say(
                ui,
                q.bottom() + 8.0,
                if line.is_empty() {
                    "Montre le QR code à la webcam, bien en face."
                } else {
                    &line
                },
                t.dim,
            );
            match over {
                Some(Ok(())) => return self.clear(),
                Some(Err(e)) => (self.cam, self.err) = (None, Some(e)),
                None => {
                    if cx.chip(ui, leave, "Arrêter la webcam", "webcam non") {
                        self.cam = None
                    }
                }
            }
            return;
        }
        let mut wide = |ui: &Ui, ico: &str, name: &str, first: bool| {
            let q = Rect::from_min_size(pos2(l, y), vec2(w, 36.0));
            y += 44.0;
            action_pill(ui, q, ico, name, first, name, &t)
        };
        #[cfg(target_os = "linux")]
        let cam = self.scan.lock().unwrap_or_else(|e| e.into_inner()).cam;
        #[cfg(windows)]
        let cam = false;
        #[cfg(target_os = "linux")]
        if cam && wide(ui, ic::VIDEO_CAMERA, "Scanner avec ma webcam", true) {
            let (s, w) = (cx.s.clone(), cx.s.clone());
            self.err = None;
            let open = crate::webcam::Cam::open(
                move || w.wake(),
                move |c| {
                    let more = tell(&s, import::codes(c)?)?;
                    Ok(("Lu. Passe au QR code suivant.".into(), more))
                },
            );
            self.cam = Some((open, None));
            return;
        }
        let shot = if scanning {
            "Encadre le QR code…"
        } else {
            "Capturer le QR code à l'écran"
        };
        if wide(ui, ic::CAMERA, shot, !cam) && !scanning {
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
                    Some(p) => import::file(&p).and_then(|h| import::keep(&s, h)).map(Some),
                    None => Ok(None),
                });
                match r {
                    Ok(Some(say)) => {
                        s.toast(format!("{say}. Supprime ce fichier, il contient tes clés"))
                    }
                    Ok(None) => {}
                    Err(e) => s.toast(e),
                }
            });
            cx.go(Open::None)
        }
        let y = say(
            ui,
            y + 4.0,
            "Accepte l'export sans mot de passe de 2FAS, Aegis, Bitwarden ou Proton Pass.",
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
    fn draw_mail_wizard(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let m = cx.v.mail.clone();

        // Étape 1 : choix rapide du fournisseur (Gmail, Outlook, iCloud, IMAP)
        let mut y = r.top() + 50.0;
        title(&p, pos2(l + 4.0, y + 6.0), "1. Choisis ta messagerie", &t);
        y += 18.0;
        let pw = (w - 24.0) / 4.0;
        for (i, prov) in MailProvider::ALL.into_iter().enumerate() {
            let q = Rect::from_min_size(pos2(l + i as f32 * (pw + 8.0), y), vec2(pw, 30.0));
            let on = self.mail_provider == prov;
            let (resp, h) = hot(ui, q, ("mail-prov", i));
            rr(
                &p,
                q,
                R_CTRL,
                if on {
                    t.fill
                } else {
                    t.raised.gamma_multiply(0.45 + 0.45 * h)
                },
            );
            text(
                &p,
                q.center(),
                Align2::CENTER_CENTER,
                prov.name(),
                semi(12.0),
                if on { t.on_accent } else { t.text },
            );
            if resp.clicked() {
                self.mail_provider = prov;
                if prov != MailProvider::Imap {
                    self.mail_host.clear();
                }
            }
        }
        y += 40.0;

        // Explication guidée + lien direct pour créer le mot de passe d'application
        let g = p.layout(
            self.mail_provider.guide().into(),
            regular(12.0),
            t.dim,
            w - 8.0,
        );
        let gh = g.size().y;
        p.galley(pos2(l + 4.0, y), g, t.dim);
        y += gh + 8.0;
        if let Some(url) = self.mail_provider.help_url() {
            let help_r = Rect::from_min_size(pos2(l, y), vec2(w, 30.0));
            if action_pill(
                ui,
                help_r,
                ic::ARROW_SQUARE_OUT,
                &if self.mail_provider.closed() {
                    "Faire suivre mes messages Outlook".to_owned()
                } else {
                    format!(
                        "Créer un mot de passe d'application {}",
                        self.mail_provider.name()
                    )
                },
                true,
                "mail-help-url",
                &t,
            ) {
                cx.s.act(Action::Url(url.into()));
            }
            y += 38.0;
        }

        let fy = cx.brim - 48.0;
        if self.mail_provider.closed() {
            // Rien à remplir ici : la boîte qui reçoit, elle, se relie.
            let q = Rect::from_min_size(pos2(l, fy), vec2(174.0, 32.0));
            if cx.chip(ui, q, "Relier Gmail", "mail-vers-gmail") {
                (self.mail_provider, self.focus) = (MailProvider::Gmail, true);
                self.mail_email.clear()
            }
            let q = Rect::from_min_size(pos2(q.right() + 8.0, fy), vec2(88.0, 32.0));
            if cx.chip(ui, q, "Retour", "mail-retour") {
                self.mail_wizard = false
            }
            return;
        }
        // Étape 2 : champs (Adresse, Mot de passe d'application, Serveur si IMAP)
        let mut field = |id_n: usize, s: &mut String, label: &str, hint: &str, hide: bool| {
            title(ui.painter(), pos2(l + 4.0, y + 6.0), label, &t);
            let q = Rect::from_min_size(pos2(l, y + 18.0), vec2(w, 32.0));
            rr(ui.painter(), q, R_CTRL, t.raised);
            let e = ui.put(
                q.shrink2(vec2(12.0, 4.0)),
                TextEdit::singleline(s)
                    .id(Id::unique(("mail-field", id_n)))
                    .char_limit(320)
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
            y += 56.0;
            e
        };
        let first = field(
            0,
            &mut self.mail_email,
            "Adresse e-mail",
            "prenom.nom@gmail.com",
            false,
        );
        field(
            1,
            &mut self.mail_pass,
            "Mot de passe d'application",
            "Colle le mot de passe d'app (jamais stocké en clair)",
            true,
        );
        if self.mail_provider == MailProvider::Imap {
            field(
                2,
                &mut self.mail_host,
                "Serveur de réception, donné par ta messagerie",
                "imap.exemple.fr",
                false,
            );
        }
        if std::mem::take(&mut self.focus) {
            first.request_focus();
        }
        // L'adresse dit déjà le service : rien à choisir.
        if first.changed()
            && let Some(p) = MailProvider::of(&self.mail_email)
        {
            self.mail_provider = p
        }

        let status = if m.busy {
            ("Connexion sécurisée en cours…", t.accent)
        } else if let Some(e) = &m.err {
            (e.as_str(), t.warn)
        } else if m.config.is_some() {
            (
                "Boîte connectée en lecture seule (ne marque aucun mail comme lu).",
                t.accent,
            )
        } else {
            (
                "Lucarne lit seulement les codes. Le mot de passe reste dans le trousseau du PC.",
                t.dim,
            )
        };
        let sg = p.layout(status.0.to_owned(), regular(12.0), status.1, w - 8.0);
        p.galley(pos2(l + 4.0, y), sg, status.1);

        let conn_r = Rect::from_min_size(pos2(l, fy), vec2(174.0, 32.0));
        if action_pill(
            ui,
            conn_r,
            ic::CHECK,
            if m.busy {
                "Vérification…"
            } else {
                "Tester et connecter"
            },
            true,
            "mail-connect-btn",
            &t,
        ) && !m.busy
        {
            let cfg = MailConfig {
                provider: self.mail_provider,
                email: self.mail_email.clone(),
                host: self.mail_host.clone(),
                port: 993,
            };
            let pass = Zeroizing::new(self.mail_pass.clone());
            mail::connect(cx.s, cfg, pass);
        }
        let back_r = Rect::from_min_size(pos2(conn_r.right() + 8.0, fy), vec2(88.0, 32.0));
        if cx.chip(ui, back_r, "Retour", "mail-retour") {
            self.mail_wizard = false;
        }
        if m.config.is_some() {
            let disc_r = Rect::from_min_size(
                pos2(back_r.right() + 8.0, fy),
                vec2((r.right() - 16.0 - (back_r.right() + 8.0)).max(96.0), 32.0),
            );
            let say = if self.leaving {
                "Oui, déconnecter"
            } else {
                "Déconnecter"
            };
            if cx.chip(ui, disc_r, say, "mail-deconnecter") {
                if std::mem::replace(&mut self.leaving, true) {
                    self.leaving = false;
                    mail::disconnect(cx.s);
                    self.mail_pass.clear();
                }
            } else if self.leaving && ui.input(|i| i.pointer.any_pressed()) {
                self.leaving = false
            }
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
