//! Le presse-papiers : texte, images et fichiers copiés, avec vraies miniatures, à recopier d'un geste.
use super::{picker::HEAD, *};
use crate::index;

const ROW: f32 = 48.0;
/// La clé de connexion qui vient d'être copiée, au-dessus de la liste.
const KEY: f32 = 56.0;
fn offer(v: &View) -> f32 {
    if v.caught.is_some() { KEY } else { 0.0 }
}

/// La recherche, le nombre de copies, et l'empreinte de la première.
type Asked = (String, usize, ClipEntry);
/// Une touche tenue avec Entrée ou le clic. Lue aussi dans la frappe même : elle peut être déjà relâchée quand l'image se dessine.
fn with(ui: &Ui, f: impl Fn(&Modifiers) -> bool) -> bool {
    ui.input(|i| {
        f(&i.modifiers)
            || i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if f(modifiers))
            })
    })
}
#[derive(Default)]
pub(super) struct Clip {
    pick: Picker,
    found: Option<(Asked, Arc<Vec<ClipEntry>>)>,
    due: Option<(ClipEntry, Option<String>, f64)>, // choisie : à coller dans cette fenêtre ou à copier, dès les touches relâchées
}
impl Clip {
    /// Colle dans la fenêtre d'où l'on vient, ou copie seulement ; puis le panneau se range.
    fn give(entry: ClipEntry, to: Option<String>, cx: &mut Cx) {
        if let Some(w) = to {
            cx.s.act(Action::Paste(entry, w))
        } else {
            match entry {
                ClipEntry::Text(x) => {
                    cx.s.act(Action::Copy(x));
                    cx.s.toast("Copié, prêt à coller");
                }
                ClipEntry::Image { path, .. } => {
                    cx.s.act(Action::CopyImage(path));
                    cx.s.toast("Image copiée, prête à coller");
                }
                ClipEntry::Files(v) => cx.s.act(Action::CopyFiles(v)),
            }
        }
        cx.go(Open::None);
    }
    /// Retire des copies, le temps de changer d'avis.
    fn drop(&mut self, cx: &Cx, keep: impl Fn(&ClipEntry) -> bool, say: &str) {
        let old = {
            let mut d = cx.s.get();
            let old = d.clips.clone();
            d.clips.retain(keep);
            old
        };
        self.found = None;
        cx.s.offer(say, crate::state::Back::Clips(old.into()))
    }
    /// Copies qui contiennent `q`, déjà replié.
    pub fn copies(&mut self, q: &str, s: &S) -> Arc<Vec<ClipEntry>> {
        let d = s.get();
        let Some(first) = d.clips.front().cloned() else {
            self.found = None;
            return Arc::new(vec![]);
        };
        let key = (q.to_owned(), d.clips.len(), first);
        if let Some((k, v)) = &self.found
            && *k == key
        {
            return v.clone();
        }
        let v = Arc::new(
            d.clips
                .iter()
                .filter(|c| q.is_empty() || index::fold(&c.search_text()).contains(q))
                .cloned()
                .collect::<Vec<_>>(),
        );
        self.found = Some((key, v.clone()));
        v
    }
}
/// Nettoie un texte copié pour un collage sans mise en forme (espaces insécables, caractères invisibles, retours cassés, balises simples).
pub(super) fn clean_plain_text(s: &str) -> String {
    let mut no_tags = String::with_capacity(s.len());
    let mut in_tag = false;
    let looks_html = s.contains("</")
        || s.contains("<br")
        || s.contains("<p>")
        || s.contains("<div")
        || s.contains("<span");
    for ch in s.chars() {
        if looks_html {
            match ch {
                '<' => {
                    in_tag = true;
                    continue;
                }
                '>' if in_tag => {
                    in_tag = false;
                    no_tags.push(' ');
                    continue;
                }
                _ if in_tag => continue,
                _ => {}
            }
        }
        match ch {
            '\u{00a0}' | '\u{202f}' | '\u{2007}' | '\t' => no_tags.push(' '),
            '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}' | '\r' => {}
            _ => no_tags.push(ch),
        }
    }
    let mut out = Vec::new();
    let mut blank = false;
    for raw in no_tags.lines() {
        let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            if !blank && !out.is_empty() {
                out.push(String::new());
                blank = true;
            }
        } else {
            out.push(collapsed);
            blank = false;
        }
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.join("\n")
}

/// Couleur hexadécimale éventuelle (#rgb ou #rrggbb) pour afficher une pastille.
fn hex_swatch(s: &str) -> Option<Color32> {
    let h = s.trim().strip_prefix('#')?;
    let v: Vec<u8> = h
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    match v[..] {
        [r, g, b] => Some(Color32::from_rgb(r * 17, g * 17, b * 17)),
        [r, rr, g, gg, b, bb] => Some(Color32::from_rgb(r * 16 + rr, g * 16 + gg, b * 16 + bb)),
        _ => None,
    }
}
/// Largeur du bouton « En faire une note ».
const NOTE: f32 = 128.0;
/// Le panneau a la taille de ce qu'il montre.
fn rows(cx: &Look) -> usize {
    // Neuf, comme les chiffres du clavier. Un petit écran en garde sept.
    let most = if cx.high < 760.0 { 7 } else { 9 };
    cx.s.get().clips.len().clamp(3, most)
}
/// Une adresse seule : elle s'ouvre, et n'a pas de mise en forme à perdre.
fn link(s: &str) -> Option<&str> {
    let s = s.trim();
    ((s.starts_with("https://") || s.starts_with("http://")) && !s.contains(char::is_whitespace))
        .then_some(s)
}
/// Alt et un chiffre : la ligne visée. Alt Gr écrit des caractères (« @ », « # ») et ne choisit jamais rien : Windows
/// l'annonce comme Ctrl et Alt ensemble, Linux sans Alt.
fn digit(ui: &Ui) -> Option<usize> {
    ui.input_mut(|i| {
        (0..search::DIGITS.len()).find(|k| {
            let key = search::DIGITS[*k];
            let asked = i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: x, pressed: true, repeat: false, modifiers: m, .. }
                    if *x == key && m.alt && !m.ctrl && !m.command)
            });
            asked && {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Key { key: x, .. } if *x == key));
                true
            }
        })
    })
}
impl Panel for Clip {
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(580.0, HEAD + offer(cx.v) + rows(cx) as f32 * ROW + 52.0)
    }
    fn open(&mut self, _: &mut Cx) {
        *self = Default::default()
    }
    fn shut(&mut self) {
        *self = Default::default()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        // Pris avant le champ : ces touches ne sont pas du texte.
        let (note, key, visit) = if ui.is_enabled() {
            ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::COMMAND, Key::N),
                    i.consume_key(Modifiers::COMMAND, Key::D),
                    i.consume_key(Modifiers::COMMAND, Key::O),
                )
            })
        } else {
            (false, false, false)
        };
        let nth = ui.is_enabled().then(|| digit(ui)).flatten();
        let numbers = ui.is_enabled() && ui.input(|i| i.modifiers.alt && !i.modifiers.ctrl);
        let enter = self.pick.field(
            ui,
            Rect::from_min_size(r.min, vec2(r.width(), HEAD)),
            "Chercher dans le presse-papiers…",
            ic::CLIPBOARD_TEXT,
            cx,
        );
        let q = index::fold(&self.pick.q);
        let (all, on) = (self.copies(&q, cx.s), cx.v.cfg.clipboard);
        self.pick.clamp(all.len(), rows(&cx.look));
        // Suppr au clavier retire la copie sélectionnée sans lâcher le clavier.
        if ui.is_enabled()
            && self.pick.q.is_empty()
            && pressed(ui, Key::Delete)
            && let Some(dead) = all.get(self.pick.sel as usize).cloned()
        {
            self.drop(cx, |c| *c != dead, "Copie retirée");
            return;
        }
        let list = Rect::from_min_size(
            pos2(r.left() + 8.0, r.top() + HEAD + offer(cx.v)),
            vec2(r.width() - 16.0, rows(&cx.look) as f32 * ROW),
        );
        if let Some((site, _)) = cx.v.caught.clone() {
            let b = Rect::from_min_size(
                pos2(list.left(), r.top() + HEAD),
                vec2(list.width(), KEY - 8.0),
            );
            let p = ui.painter().clone();
            rr(&p, b, R_CTRL, t.accent.gamma_multiply(0.12));
            text(
                &p,
                pos2(b.left() + 30.0, b.center().y),
                Align2::CENTER_CENTER,
                ic::KEY,
                icon(18.0),
                t.accent,
            );
            let q = Rect::from_min_max(
                pos2(b.right() - 152.0, b.top() + 8.0),
                b.max - vec2(8.0, 8.0),
            );
            for (dy, s, f, c) in [
                (-9.0, site.as_str(), semi(13.0), t.text),
                (
                    9.0,
                    "Clé de double authentification, absente de cette liste",
                    regular(12.0),
                    t.dim,
                ),
            ] {
                text_clip(
                    &p,
                    pos2(b.left() + 62.0, b.center().y + dy),
                    Align2::LEFT_CENTER,
                    s,
                    f,
                    c,
                    q.left() - b.left() - 74.0,
                );
            }
            if shelf::act(ui, q, "Ajouter au coffre", true, cx) || key {
                crate::vault::accept(cx.s);
                cx.go(Open::None);
                return;
            }
        }
        if all.is_empty() {
            let p = ui.painter().clone();
            text(
                &p,
                list.center() - vec2(0.0, 26.0),
                Align2::CENTER_CENTER,
                ic::CLIPBOARD_TEXT,
                icon(28.0),
                t.dim,
            );
            text(
                &p,
                list.center() + vec2(0.0, 4.0),
                Align2::CENTER_CENTER,
                if !on {
                    "Historique désactivé dans les réglages"
                } else if q.is_empty() {
                    "Rien de copié pour l'instant"
                } else {
                    "Aucune copie ne correspond"
                },
                regular(13.0),
                t.dim,
            );
            let act_r = Rect::from_center_size(list.center() + vec2(0.0, 38.0), vec2(172.0, 30.0));
            if !on {
                if cx.chip(ui, act_r, "Activer l'historique", "clip activer") {
                    cx.s.set(|c| c.clipboard = true);
                }
            } else if !q.is_empty() && cx.chip(ui, act_r, "Effacer la recherche", "clip vider") {
                self.pick.q.clear();
            }
        }
        let rows = ((list.height() / ROW).round() as usize).max(1);
        let mut go = self
            .pick
            .list(ui, list, all.len(), rows, |_, row| row as f32 * ROW, cx);
        let into = cx.v.pastes();
        if enter && ui.is_enabled() && self.due.is_none() {
            go = Some(self.pick.sel as usize)
        }
        // Le chiffre écrit devant la ligne : une ligne qu'on ne voit pas ne se choisit pas.
        if let Some(n) = nth.filter(|n| *n < rows && self.due.is_none())
            && self.pick.scroll + n < all.len()
        {
            go = Some(self.pick.scroll + n)
        }
        let mut visited = visit
            .then(|| all.get(self.pick.sel.max(0) as usize))
            .flatten()
            .and_then(|e| link(e.as_text()?))
            .map(str::to_owned);
        // Un texte choisi devient une note, qui reste après l'arrêt de Lucarne.
        let mut kept = note
            .then(|| all.get(self.pick.sel.max(0) as usize))
            .flatten()
            .and_then(ClipEntry::as_text)
            .map(str::to_owned);
        let mut plain_copy: Option<String> = None;
        let mut planned: Option<crate::plan::Plan> = None;
        if go.is_some()
            && with(ui, |m| m.shift)
            && let Some(ClipEntry::Text(c)) = go.and_then(|i| all.get(i))
        {
            plain_copy = Some(clean_plain_text(c));
            go = None;
        }
        let mut remove: Option<ClipEntry> = None;
        for (row, entry) in all.iter().skip(self.pick.scroll).take(rows).enumerate() {
            let q_rect = Rect::from_min_size(
                list.min + vec2(0.0, row as f32 * ROW),
                vec2(list.width(), ROW),
            );
            let p = ui.painter().clone();
            let thumb_r = Rect::from_center_size(
                pos2(q_rect.left() + 30.0, q_rect.center().y),
                vec2(40.0, 34.0),
            );
            let tex = entry
                .thumb_path()
                .and_then(|path| cx.img.get(&format!("file:{}", path.to_string_lossy()), 160));
            let (title_s, sub_s) = match entry {
                ClipEntry::Image { w, h, .. } => ("Image copiée".to_owned(), format!("{w} × {h}")),
                ClipEntry::Files(files) => {
                    let first_name = files
                        .first()
                        .and_then(|f| f.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Fichier".into());
                    let label = if files.len() > 1 {
                        format!("{first_name}  +{}", files.len() - 1)
                    } else {
                        first_name
                    };
                    let detail = if files.len() > 1 {
                        format!("{} fichiers", files.len())
                    } else {
                        "Fichier".into()
                    };
                    (label, detail)
                }
                ClipEntry::Text(c) => {
                    let n = c.lines().count();
                    let detail = if n > 1 {
                        format!("{n} lignes")
                    } else {
                        String::new()
                    };
                    let single = c.lines().find(|l| !l.trim().is_empty()).unwrap_or(c).trim();
                    (single.to_owned(), detail)
                }
            };
            if let Some(tex) = tex {
                cover(&p, thumb_r, R_CTRL, &tex, ui.opacity());
                p.rect_stroke(
                    thumb_r,
                    CornerRadius::same(R_CTRL as u8),
                    Stroke::new(1.0, t.line),
                    StrokeKind::Inside,
                );
            } else if let ClipEntry::Text(c) = entry
                && let Some(col) = hex_swatch(c)
            {
                let sw = Rect::from_center_size(thumb_r.center(), vec2(26.0, 26.0));
                rr(&p, sw, R_CTRL, col);
                p.rect_stroke(
                    sw,
                    CornerRadius::same(R_CTRL as u8),
                    Stroke::new(1.0, t.line),
                    StrokeKind::Inside,
                );
            } else {
                let g = match entry {
                    ClipEntry::Image { .. } => ic::IMAGE,
                    ClipEntry::Files(v) => {
                        v.first().map_or(ic::FILE, |f| kind_icon(f, cx.is_dir(f)))
                    }
                    ClipEntry::Text(c) => {
                        let one = c.trim();
                        if link(one).is_some() {
                            ic::LINK
                        } else if c.lines().count() > 1 {
                            ic::TEXT_AA
                        } else {
                            ic::QUOTES
                        }
                    }
                };
                let badge = Rect::from_center_size(thumb_r.center(), vec2(32.0, 32.0));
                rr(&p, badge, R_CTRL, t.surface);
                text(
                    &p,
                    badge.center(),
                    Align2::CENTER_CENTER,
                    g,
                    icon(18.0),
                    t.accent,
                );
            }
            let hovered_row = ui
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|m| q_rect.contains(m))
                && !numbers
                && !cx.v.drag.mine;
            // Une image ou un fichier se tire vers une autre application. Le clic, lui, colle toujours.
            let files = match entry {
                ClipEntry::Image { path, .. } => std::slice::from_ref(path),
                ClipEntry::Files(v) => v,
                ClipEntry::Text(_) => &[],
            };
            let pin_img = match entry {
                ClipEntry::Image { path, .. } if crate::pin::supported(path) => Some(path.clone()),
                ClipEntry::Files(v) if v.len() == 1 && crate::pin::supported(&v[0]) => {
                    Some(v[0].clone())
                }
                _ => None,
            };
            let show_pin = hovered_row && pin_img.is_some();
            let grip = q_rect.with_max_x(q_rect.right() - if show_pin { 104.0 } else { 32.0 });
            if !files.is_empty() && self.due.is_none() {
                cx.carry_from(ui, grip, files)
            }
            let sub_s = if hovered_row && !files.is_empty() && !show_pin {
                "à glisser".to_owned()
            } else {
                sub_s
            };
            let is_text = matches!(entry, ClipEntry::Text(_));
            // Au survol : « Ouvrir » pour une adresse, « Brut » pour un texte à recopier sans mise en forme.
            let site = entry.as_text().and_then(link);
            let show_plain = hovered_row && is_text;
            let text_left = thumb_r.right() + 12.0;
            // Au survol d'un texte ou d'une image, le détail laisse place à ce qu'on peut en faire.
            let words = entry.as_text().filter(|_| hovered_row);
            let dated = words.and_then(|s| crate::plan::read(s, cx.clock));
            let agenda = dated
                .as_ref()
                .map(|_| width(&p, "Ajouter à l'agenda", semi(12.0)) + 16.0)
                .unwrap_or(0.0);
            let sub_s = if words.is_some() || show_pin {
                String::new()
            } else {
                sub_s
            };
            let right_reserve = if numbers {
                52.0
            } else if show_plain {
                92.0 + NOTE + if agenda > 0.0 { agenda + 6.0 } else { 0.0 }
            } else if show_pin {
                112.0
            } else if hovered_row {
                40.0
            } else {
                16.0
            } + if sub_s.is_empty() || show_plain {
                0.0
            } else {
                78.0
            };
            text_clip(
                &p,
                pos2(text_left, q_rect.center().y),
                Align2::LEFT_CENTER,
                &title_s,
                regular(13.0),
                t.text,
                (q_rect.right() - right_reserve - text_left).max(40.0),
            );
            if numbers {
                // Tant qu'Alt est tenu, comme dans la recherche.
                let k = Rect::from_center_size(
                    pos2(q_rect.right() - 24.0, q_rect.center().y),
                    vec2(24.0, 24.0),
                );
                rr(&p, k, R_CTRL, t.raised);
                text(
                    &p,
                    k.center(),
                    Align2::CENTER_CENTER,
                    row + 1,
                    semi(12.0),
                    t.text,
                );
            } else if !sub_s.is_empty() && !show_plain {
                text(
                    &p,
                    pos2(
                        q_rect.right() - if hovered_row { 38.0 } else { 16.0 },
                        q_rect.center().y,
                    ),
                    Align2::RIGHT_CENTER,
                    sub_s,
                    regular(12.0),
                    t.dim,
                );
            }
            if let ClipEntry::Text(raw) = entry {
                let b_r = Rect::from_center_size(
                    pos2(q_rect.right() - 56.0, q_rect.center().y),
                    vec2(if site.is_some() { 54.0 } else { 46.0 }, 24.0),
                );
                let (rb, hb) = hot(ui, b_r, ("clip-plain", row));
                let bvis = if show_plain {
                    1.0
                } else if numbers {
                    0.0
                } else {
                    hb
                };
                if bvis > 0.01 {
                    rr(
                        &p,
                        b_r,
                        FULL,
                        t.surface.lerp_to_gamma(t.raised, hb).gamma_multiply(bvis),
                    );
                    text(
                        &p,
                        b_r.center(),
                        Align2::CENTER_CENTER,
                        if site.is_some() { "Ouvrir" } else { "Brut" },
                        semi(12.0),
                        t.dim.lerp_to_gamma(t.accent, hb).gamma_multiply(bvis),
                    );
                }
                if rb.clicked() {
                    match site {
                        Some(s) => visited = Some(s.to_owned()),
                        None => plain_copy = Some(clean_plain_text(raw)),
                    }
                    go = None;
                } else if hovered_row
                    && (raw.lines().nth(1).is_some() || raw.chars().nth(54).is_some())
                {
                    cx.peek.tip = Some(Whole::aside(raw, q_rect))
                }
            }
            let x_r = Rect::from_center_size(
                pos2(q_rect.right() - 18.0, q_rect.center().y),
                vec2(24.0, 24.0),
            );
            let (rx, hx) = hot(ui, x_r, ("clip-del", row));
            let vis = if hovered_row {
                1.0
            } else if numbers {
                0.0
            } else {
                hx
            };
            if vis > 0.01 {
                text(
                    &p,
                    x_r.center(),
                    Align2::CENTER_CENTER,
                    ic::X,
                    icon(14.0),
                    t.dim.lerp_to_gamma(t.warn, hx).gamma_multiply(vis),
                );
            }
            if rx.clicked() {
                remove = Some(entry.clone());
                go = None;
            }
            if let Some(p_img) = pin_img {
                let p_r = Rect::from_center_size(
                    pos2(q_rect.right() - 68.0, q_rect.center().y),
                    vec2(64.0, 24.0),
                );
                let (rp, hp) = hot(ui, p_r, ("clip-pin", row));
                let pvis = if show_pin {
                    1.0
                } else if numbers {
                    0.0
                } else {
                    hp
                };
                if pvis > 0.01 {
                    rr(
                        &p,
                        p_r,
                        FULL,
                        t.surface.lerp_to_gamma(t.raised, hp).gamma_multiply(pvis),
                    );
                    text(
                        &p,
                        p_r.center(),
                        Align2::CENTER_CENTER,
                        "Épingler",
                        semi(12.0),
                        t.dim.lerp_to_gamma(t.accent, hp).gamma_multiply(pvis),
                    );
                }
                if rp.clicked() {
                    crate::pin::pin_here(cx.s, p_r, cx.v.cfg.zoom(), cx.screen);
                    cx.s.act(Action::Pin(p_img));
                    cx.go(Open::None);
                    return;
                }
            }
            if let Some(s) = words {
                let q = Rect::from_center_size(
                    pos2(q_rect.right() - 83.0 - NOTE / 2.0, q_rect.center().y),
                    vec2(NOTE, 28.0),
                );
                if cx.chip(ui, q, "En faire une note", "clip-note") {
                    kept = Some(s.to_owned());
                    go = None;
                }
                if let Some(plan) = dated {
                    let a = Rect::from_center_size(
                        pos2(q.left() - 6.0 - agenda / 2.0, q_rect.center().y),
                        vec2(agenda, 28.0),
                    );
                    if cx.chip(ui, a, "Ajouter à l'agenda", "clip-agenda") {
                        planned = Some(plan);
                        go = None;
                    }
                }
            }
        }
        if let Some(dead) = remove {
            self.drop(cx, |c| *c != dead, "Copie retirée");
            return;
        }
        if let Some(s) = kept {
            cx.s.act(Action::Note(s));
            cx.go(Open::None);
            return;
        }
        if let Some(p) = planned {
            cx.apply(crate::query::Intent::Event {
                title: p.title,
                at: p.at,
                end: p.end,
            });
            cx.go(Open::None);
            return;
        }
        if let Some(s) = visited {
            cx.s.act(Action::Url(s));
            cx.go(Open::None);
            return;
        }
        let fy = cx.brim - 22.0;
        ui.painter().hline(
            r.left() + 1.0..=r.right() - 1.0,
            fy - 22.0,
            Stroke::new(1.0, t.line),
        );
        let x = keys(
            ui.painter(),
            r.left() + 16.0,
            fy,
            &[
                ("Entrée", if into { "Coller" } else { "Copier" }),
                (all.get(self.pick.sel.max(0) as usize))
                    .and_then(|e| link(e.as_text()?))
                    .map_or(("Maj Entrée", "Sans style"), |_| ("Ctrl O", "Ouvrir")),
                ("Alt 1-9", "Choisir"),
                ("Ctrl N", "Note"),
            ],
            &t,
        );
        let total = cx.s.get().clips.len();
        // En entier ou pas du tout.
        let note = "S'efface quand tu éteins";
        if width(ui.painter(), note, regular(12.0)) <= r.right() - 96.0 - x {
            text(
                ui.painter(),
                pos2(x, fy),
                Align2::LEFT_CENTER,
                note,
                regular(12.0),
                t.dim,
            );
        }
        if total > 0 {
            let c = Rect::from_center_size(pos2(r.right() - 50.0, fy), vec2(70.0, 26.0));
            let (resp, h) = hot(ui, c, "vider");
            rr(ui.painter(), c, FULL, t.surface.lerp_to_gamma(t.raised, h));
            text(
                ui.painter(),
                c.center(),
                Align2::CENTER_CENTER,
                "Vider",
                semi(12.0),
                t.text,
            );
            if resp.clicked() {
                self.drop(cx, |_| false, "Presse-papiers vidé");
            }
        }
        let chosen = plain_copy
            .map(ClipEntry::Text)
            .or_else(|| go.and_then(|i| all.get(i)).cloned());
        if let Some(entry) = chosen {
            cx.learn(Tip::Clip);
            let to = (into && !with(ui, |m| m.ctrl)).then(|| cx.v.front.clone());
            self.due = Some((entry, to, cx.now))
        }
        // Échap, ou un clic ailleurs : on a changé d'avis.
        if !ui.is_enabled() {
            self.due = None
        }
        // Les touches de la frappe se relâchent ici : encore tenues, elles se mêleraient à celles du collage.
        if let Some((entry, to, at)) = self.due.take() {
            let held = ui.input(|i| i.key_down(Key::Enter) || i.modifiers.any());
            // Alt se tient plus longtemps : on lit les chiffres avant d'en taper un.
            let most = if ui.input(|i| i.modifiers.alt) {
                2.0
            } else {
                0.6
            };
            if held && cx.now - at < most {
                self.due = Some((entry, to, at));
                ui.ctx().request_repaint_after_secs(0.02)
            } else {
                // Toujours tenues : coller serait hasardeux, la copie suffit.
                Self::give(entry, to.filter(|_| !held), cx)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nettoyage_texte_brut() {
        let dirty = "  <p>Bonjour\u{00a0}tout\u{202f}le\u{200b}  monde</p>\r\n\r\n\r\n  <div>Ligne   2</div>  ";
        assert_eq!(clean_plain_text(dirty), "Bonjour tout le monde\n\nLigne 2");
        assert_eq!(
            clean_plain_text("  Un\t\ttexte   propre  "),
            "Un texte propre"
        );
    }
    #[test]
    fn adresses_seules() {
        for ok in ["https://a.fr", " http://a.fr/x?y=1\n"] {
            assert_eq!(link(ok), Some(ok.trim()))
        }
        for no in [
            "voir https://a.fr",
            "https://a.fr et puis",
            "httpd",
            "file:///x",
            "",
        ] {
            assert_eq!(link(no), None, "{no}")
        }
    }
    /// Un mot-dièse accentué fait six octets sans être une couleur : le copier fermait Lucarne.
    #[test]
    fn couleur_ou_mot_diese() {
        for no in [
            "#métro", "#début", "#€", "#éa", "#génie", "#+f+f+f", "#", "#ff88", "métro",
        ] {
            assert_eq!(hex_swatch(no), None, "{no}")
        }
        for (ok, c) in [
            ("#ff8800", Color32::from_rgb(255, 136, 0)),
            (" #F80\n", Color32::from_rgb(255, 136, 0)),
            ("#0a0B0c", Color32::from_rgb(10, 11, 12)),
        ] {
            assert_eq!(hex_swatch(ok), Some(c), "{ok}")
        }
    }
}
