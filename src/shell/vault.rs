//! Le coffre : les codes à 6 chiffres, à copier d'un clic, et de quoi en ajouter.
use super::*;
use crate::vault::{self, Hush, State, Wanted};

const LINE: f32 = 56.0;
const ROWS: usize = 6;

#[derive(Default)]
pub(super) struct Codes {
    adding: bool,
    site: String,
    key: String,
    focus: bool, // le premier champ prend le clavier à l'ouverture du formulaire
    err: Option<String>,
    gone: Option<String>, // compte à retirer, à confirmer
    top: f32,             // défilement de la liste
    sel: usize,           // ligne choisie ; après la dernière, « Ajouter »
}
impl Codes {
    fn form(&self, v: &vault::Vault) -> bool {
        self.adding || (v.state == State::Ready && v.list.is_empty())
    }
    fn clear(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
        self.site.clear();
        self.err = None;
        self.adding = false;
    }
}
impl Panel for Codes {
    fn size(&self, cx: &Look) -> Vec2 {
        let v = &cx.v.vault;
        let h = if self.form(v) {
            304.0
        } else if v.state != State::Ready {
            168.0
        } else {
            64.0 + v.list.len().min(ROWS) as f32 * LINE + 64.0
        };
        vec2(440.0, h)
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
        vault::open(cx.s, true)
    }
    /// Une clé tapée puis abandonnée ne reste pas en mémoire.
    fn shut(&mut self) {
        self.clear()
    }
    fn back(&mut self) -> bool {
        let had = self.adding || self.gone.is_some();
        self.clear();
        self.gone = None;
        had
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let v = cx.v.vault.clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        text(
            ui.painter(),
            pos2(l + 4.0, r.top() + 32.0),
            Align2::LEFT_CENTER,
            "Codes de connexion",
            semi(15.0),
            t.text,
        );
        if self.form(&v) {
            return self.draw_form(ui, r, !v.list.is_empty(), cx);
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
                let q = Rect::from_min_size(pos2(l, cx.brim - 48.0), vec2(120.0, 32.0));
                if cx.chip(ui, q, "Réessayer", "ouvrir le trousseau") {
                    vault::open(cx.s, true)
                }
                if cx.chip(
                    ui,
                    q.translate(vec2(128.0, 0.0)),
                    "Réglages",
                    "reglages trousseau",
                ) {
                    cx.ask(Ask::Settings("Données"))
                }
            }
            return;
        }
        let at = vault::now();
        let list = Rect::from_min_size(
            pos2(l, r.top() + 56.0),
            vec2(w, v.list.len().min(ROWS) as f32 * LINE),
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
                vault::spaced(&a.code(at as u64)),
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
        let plus = Rect::from_min_size(pos2(l, y), vec2(152.0, 32.0));
        if self.sel == n {
            ui.painter().rect_stroke(
                plus,
                R_CTRL,
                Stroke::new(2.0, t.accent),
                StrokeKind::Outside,
            );
        }
        if cx.chip(ui, plus, "Ajouter un compte", "ajouter") || self.sel == n && enter {
            self.clear();
            (self.adding, self.focus) = (true, true)
        }
        keys(
            ui.painter(),
            plus.right() + 24.0,
            y + 16.0,
            &[("Entrée", "Copier"), ("Suppr", "Retirer")],
            &t,
        );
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
    fn draw_form(&mut self, ui: &mut Ui, r: Rect, back: bool, cx: &mut Cx) {
        let t = cx.t;
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let say = |ui: &Ui, y: f32, s: &str, c: Color32| {
            let g = ui.painter().layout(s.to_owned(), regular(12.0), c, w - 8.0);
            ui.painter().galley(pos2(l + 4.0, y), g, c);
        };
        say(
            ui,
            r.top() + 48.0,
            "Sur le site, active la connexion en deux étapes. Devant le QR code, choisis « Saisir la clé à la main », puis colle-la ici.",
            t.dim,
        );
        let field = |ui: &mut Ui, n: usize, s: &mut String, name: &str, hint: &str, hide: bool| {
            let y = r.top() + 92.0 + n as f32 * 60.0;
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
            "Colle ici la clé, ou un lien otpauth://",
            true,
        );
        if std::mem::take(&mut self.focus) {
            a.request_focus()
        }
        match &self.err {
            Some(e) => say(ui, r.top() + 220.0, e, t.warn),
            None => say(
                ui,
                r.top() + 220.0,
                "Gardée par le trousseau de ton système, sur ce PC seulement.",
                t.dim,
            ),
        }
        let q = Rect::from_min_size(pos2(l, cx.brim - 48.0), vec2(96.0, 32.0));
        let enter = ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Enter));
        if cx.chip(ui, q, "Ajouter", "garder") || enter && !self.key.trim().is_empty() {
            match vault::add(cx.s, &self.site, &self.key) {
                Ok(()) => self.clear(),
                Err(e) => self.err = Some(e),
            }
        }
        let mut next_x = q.right() + 8.0;
        if back {
            let cancel_r = Rect::from_min_size(pos2(next_x, cx.brim - 48.0), vec2(92.0, 32.0));
            if cx.chip(ui, cancel_r, "Annuler", "annuler") {
                self.clear()
            }
            next_x = cancel_r.right() + 8.0;
        }
        // Action directe sur l'état vide : coller la dernière copie texte déjà en mémoire (zéro blocage UI).
        let clip_hint =
            cx.s.get()
                .clips
                .front()
                .and_then(|c| c.as_text())
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 512)
                .map(str::to_owned);
        if self.key.is_empty() && cx.v.caught.is_some() {
            let wide = (r.right() - 16.0 - next_x).min(168.0);
            let q = Rect::from_min_size(pos2(next_x, cx.brim - 48.0), vec2(wide, 32.0));
            if cx.chip(ui, q, "Ajouter le lien copié", "lien-copie") {
                vault::accept(cx.s);
                self.clear()
            }
        } else if self.key.is_empty()
            && let Some(clip) = clip_hint
        {
            let paste_w = (r.right() - 16.0 - next_x).min(156.0);
            if paste_w >= 110.0
                && cx.chip(
                    ui,
                    Rect::from_min_size(pos2(next_x, cx.brim - 48.0), vec2(paste_w, 32.0)),
                    "Coller la copie",
                    "coller-cle",
                )
            {
                self.key = clip;
                self.err = None;
            }
        } else if !back && !cx.v.cfg.vault {
            let on_w = (r.right() - 16.0 - next_x).min(188.0);
            if on_w >= 120.0
                && cx.chip(
                    ui,
                    Rect::from_min_size(pos2(next_x, cx.brim - 48.0), vec2(on_w, 32.0)),
                    "Activer dans l'encoche",
                    "activer-coffre",
                )
            {
                cx.s.set(|c| c.vault = true);
            }
        }
    }
}
