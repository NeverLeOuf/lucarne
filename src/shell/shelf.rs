//! L'aimant : l'encoche s'ouvre dès qu'un glisser commence, prend ce qu'on y lâche, et propose quoi en faire.
//! Elle ne prend ni le clavier ni les clics d'à côté : cela couperait le glisser en cours.
use super::*;
use crate::shelf::{self as desk, Job, Kind, Out, What};

const W: f32 = 460.0;
const HEAD: f32 = 80.0;
const ROW: f32 = 40.0;
const TEXT: f32 = 168.0;
/// La rangée « Envoyer à », sous la zone de dépôt.
const SEND: f32 = 92.0;
/// La même place, quand il n'y a encore aucun téléphone.
const PAIR: f32 = 56.0;
/// Le temps de voir qu'on glisse vraiment : un clic un peu tremblé n'ouvre rien.
const SURE: f32 = 0.12;
/// Au-delà, la fin du glisser s'est perdue.
const LOST: f32 = 60.0;

#[derive(Default)]
pub(super) struct Shelf {
    pub landed: bool, // un dépôt vient d'arriver
    called: bool,     // ouvert par un glisser, et non par un clic
    leave: Option<f64>,
    /// Les appareils à qui envoyer en lâchant dessus, là où ils sont dessinés.
    pub aims: Vec<(Rect, String)>,
    /// Édition express : floutage d'une zone sensible directement sur l'aperçu.
    blurring: bool,
    sel: Option<(Pos2, Pos2)>, // coordonnées normalisées (0..=1) dans l'aperçu
    last_n: u64,
}
/// Les appareils proposés sous la zone de dépôt. Un texte ne part pas comme un fichier.
fn peers(v: &View) -> &[crate::share::Peer] {
    let x = &v.share.peers;
    if v.drag.kind == Kind::Text || !live(&v.drag) {
        return &[];
    }
    &x[..x.len().min(3)]
}
/// Aucun téléphone encore : pendant qu'on survole l'encoche avec un fichier, un endroit où le lâcher pour en relier un.
fn unpaired(v: &View) -> bool {
    v.drag.over && matches!(v.drag.kind, Kind::File | Kind::Image) && v.share.peers.is_empty()
}
/// Un glisser est en cours, et il est temps d'en parler.
fn live(d: &desk::Drag) -> bool {
    d.over
        || d.due.is_some_and(|t| t.elapsed().as_secs_f32() < 25.0)
        || d.away
            .is_some_and(|t| (SURE..LOST).contains(&t.elapsed().as_secs_f32()))
}
fn job(j: Job) -> &'static str {
    match j {
        Job::Light => "Alléger",
        Job::Png => "En PNG",
        Job::Webp => "En WebP",
        Job::Read => "Copier le texte",
        Job::Blur => "Flouter",
        Job::Agenda => "Ajouter à mes rendez-vous",
        Job::Accounts => "Ajouter les codes 2FA",
    }
}

impl Panel for Shelf {
    fn size(&self, cx: &Look) -> Vec2 {
        let x = &cx.v.shelf;
        if live(&cx.v.drag) || x.is_empty() {
            let send = if !peers(cx.v).is_empty() {
                SEND
            } else if unpaired(cx.v) || (cx.v.drag.due.is_some() && !self.aims.is_empty()) {
                PAIR
            } else {
                0.0
            };
            return vec2(400.0, 136.0 + send);
        }
        let blur_h = if self.blurring && x.what() == What::Images && !x.files.is_empty() {
            244.0
        } else {
            0.0
        };
        let jobs = if x.jobs().is_empty() { 0.0 } else { ROW };
        let out = match (&x.busy, &x.out) {
            (Some(_), _) => 48.0,
            (_, Some(Out::Files(..))) => 48.0 + ROW,
            (_, Some(Out::Text(..))) => TEXT + ROW,
            (_, Some(Out::Done(_))) => 48.0 + ROW,
            (_, Some(Out::Keys(..))) => 72.0, // les clés sont au coffre : il n'y a plus qu'à choisir le sort de l'image
            (_, Some(Out::Bad(_))) => 88.0,
            _ => 0.0,
        };
        vec2(
            W,
            (HEAD + blur_h + jobs + ROW + out + 8.0).min(cx.high - 2.0 * cx.band - BACK),
        )
    }
    fn open(&mut self, cx: &mut Cx) {
        (self.leave, self.called) = (None, false);
        self.blurring = false;
        self.sel = None;
        self.aims.clear();
        crate::share::look(cx.s)
    }
    fn shut(&mut self) {
        self.blurring = false;
        self.sel = None;
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        if self.last_n != cx.v.shelf.n {
            self.last_n = cx.v.shelf.n;
            self.blurring = false;
            self.sel = None;
        }
        if live(&cx.v.drag) || cx.v.shelf.is_empty() {
            // Le reçu qui arrive garde les places d'où il a été lâché.
            let aims = magnet(ui, r, cx);
            if cx.v.drag.due.is_none() {
                self.aims = aims
            }
        } else {
            self.draw_item(ui, r, cx)
        }
    }
}

/// Ce qu'on pourra faire de ce qu'on tient, avant même de lâcher.
fn magnet(ui: &mut Ui, r: Rect, cx: &mut Cx) -> Vec<(Rect, String)> {
    let (t, d) = (cx.t, &cx.v.drag);
    let p = ui.painter().clone();
    let (mut r, mut aims) = (r, vec![]);
    let who = peers(cx.v);
    if !who.is_empty() {
        let low = r.with_min_y(r.bottom() - SEND);
        r.max.y -= SEND;
        title(
            &p,
            pos2(low.left() + 16.0, low.top() + 8.0),
            "Envoyer à",
            &t,
        );
        let n = who.len() as f32;
        let w = (low.width() - 24.0 - 8.0 * (n - 1.0)) / n;
        for (i, x) in who.iter().enumerate() {
            let q = Rect::from_min_size(
                pos2(low.left() + 12.0 + i as f32 * (w + 8.0), low.top() + 24.0),
                vec2(w, 56.0),
            );
            let on = d.pos.or(d.drop).is_some_and(|m| q.contains(m));
            let k = fade(ui.ctx(), ui.scope_id().with(("vers", &x.id)), on, 0.12);
            rr(&p, q, R_CARD, t.raised.lerp_to_gamma(t.fill, k));
            let c = t.text.lerp_to_gamma(t.on_accent, k);
            text(
                &p,
                q.center() - vec2(0.0, 11.0),
                Align2::CENTER_CENTER,
                phone::face(x.kind),
                icon(18.0),
                t.accent.lerp_to_gamma(t.on_accent, k),
            );
            let room = w - 16.0;
            // Un nom un peu long se resserre avant de se couper.
            let font = semi(if width(&p, &x.name, semi(12.0)) > room {
                10.0
            } else {
                12.0
            });
            let left = (q.center().x - width(&p, &x.name, font.clone()) / 2.0).max(q.left() + 8.0);
            text_clip(
                &p,
                pos2(left, q.center().y + 13.0),
                Align2::LEFT_CENTER,
                &x.name,
                font,
                c,
                room + 1.0,
            );
            aims.push((q, x.id.clone()))
        }
    }
    if who.is_empty() && r.height() > 136.0 + PAIR / 2.0 {
        let q = Rect::from_min_max(
            pos2(r.left() + 12.0, r.bottom() - PAIR),
            r.max - vec2(12.0, 12.0),
        );
        r.max.y -= PAIR;
        let on = d.pos.or(d.drop).is_some_and(|m| q.contains(m));
        let k = fade(ui.ctx(), ui.scope_id().with("relier"), on, 0.12);
        rr(&p, q, R_CARD, t.raised.lerp_to_gamma(t.fill, k));
        let say = "Envoyer à mon téléphone";
        let x = q.center().x - (width(&p, say, semi(13.0)) + 24.0) / 2.0;
        text(
            &p,
            pos2(x + 8.0, q.center().y),
            Align2::CENTER_CENTER,
            ic::DEVICE_MOBILE,
            icon(18.0),
            t.accent.lerp_to_gamma(t.on_accent, k),
        );
        text(
            &p,
            pos2(x + 24.0, q.center().y),
            Align2::LEFT_CENTER,
            say,
            semi(13.0),
            t.text.lerp_to_gamma(t.on_accent, k),
        );
        aims.push((q, String::new()))
    }
    let k = fade(
        ui.ctx(),
        ui.scope_id().with("dessus"),
        (d.over || d.due.is_some())
            && !d
                .pos
                .or(d.drop)
                .is_some_and(|m| aims.iter().any(|a| a.0.contains(m))),
        0.14,
    );
    let empty = !live(d);
    let phone = cx.v.share.handset.as_ref().map(|h| h.line());
    let (g, say, sub) = match d.kind {
        _ if d.due.is_some() => (ic::TRAY, "Bien reçu", "Un instant…"),
        _ if empty => (
            ic::TRAY,
            "Glisse quelque chose ici",
            phone
                .as_deref()
                .unwrap_or("Un fichier, une image ou du texte"),
        ),
        Kind::Image => (
            ic::IMAGE,
            "Dépose l'image ici",
            "Pour l'alléger, la convertir ou en lire le texte",
        ),
        Kind::Text => (
            ic::TEXT_AA,
            "Dépose le texte ici",
            "Pour le copier plus tard ou en faire une note",
        ),
        Kind::File => (
            ic::TRAY,
            "Dépose ici",
            "Pour le garder sous la main, l'alléger, le convertir…",
        ),
        Kind::Any => (
            ic::TRAY,
            "Dépose ici",
            "Fichier, image ou texte : choisis ensuite quoi en faire",
        ),
    };
    well(&p, r.shrink(12.0), k, g, say, sub, &t);
    aims
}

/// L'endroit où lâcher : un cadre en tirets qui s'allume, un signe, deux lignes.
pub(super) fn well(p: &Painter, q: Rect, k: f32, g: &str, say: &str, sub: &str, t: &Theme) {
    rr(p, q, R_CARD, t.accent.gamma_multiply(0.06 + 0.12 * k));
    let edge = Stroke::new(1.5, t.dim.lerp_to_gamma(t.accent, 0.3 + 0.7 * k));
    // Les coins d'abord, puis des tirets d'un coin à l'autre.
    let c = R_CARD;
    for (m, a) in [
        (q.min + vec2(c, c), 2),
        (pos2(q.right() - c, q.top() + c), 3),
        (q.max - vec2(c, c), 0),
        (pos2(q.left() + c, q.bottom() - c), 1),
    ] {
        p.add(Shape::line(
            (0..=8)
                .map(|i| {
                    m + Vec2::angled((a as f32 + i as f32 / 8.0) * std::f32::consts::FRAC_PI_2) * c
                })
                .collect(),
            edge,
        ));
    }
    for (a, b) in [
        (q.left_top() + vec2(c, 0.0), q.right_top() - vec2(c, 0.0)),
        (
            q.right_top() + vec2(0.0, c),
            q.right_bottom() - vec2(0.0, c),
        ),
        (
            q.right_bottom() - vec2(c, 0.0),
            q.left_bottom() + vec2(c, 0.0),
        ),
        (q.left_bottom() - vec2(0.0, c), q.left_top() + vec2(0.0, c)),
    ] {
        p.extend(Shape::dashed_line(&[a, b], edge, 6.0, 5.0));
    }
    let m = q.center();
    let lone = sub.is_empty();
    text(
        p,
        m - vec2(0.0, if lone { 16.0 } else { 28.0 } + 3.0 * k),
        Align2::CENTER_CENTER,
        g,
        icon(28.0),
        t.accent,
    );
    text(
        p,
        m + vec2(0.0, if lone { 16.0 } else { 6.0 }),
        Align2::CENTER_CENTER,
        say,
        semi(15.0),
        t.text,
    );
    if !lone {
        text(
            p,
            m + vec2(0.0, 28.0),
            Align2::CENTER_CENTER,
            sub,
            regular(12.0),
            t.dim,
        );
    }
}

impl Shelf {
    fn draw_item(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let x = cx.v.shelf.clone();
        let p = ui.painter().clone();
        let b = r.shrink2(vec2(16.0, 0.0));
        // Ce que c'est.
        let pic = Rect::from_min_size(b.min + vec2(0.0, 16.0), Vec2::splat(48.0));
        let first = x.files.first();
        let tex = first
            .filter(|f| desk::previewable(f))
            .and_then(|f| cx.img.get(&format!("file:{}", f.to_string_lossy()), 256));
        match &tex {
            Some(i) => cover(&p, pic, R_CTRL, i, ui.opacity()),
            None => {
                rr(&p, pic, R_CTRL, t.raised);
                text(
                    &p,
                    pic.center(),
                    Align2::CENTER_CENTER,
                    first.map_or(ic::TEXT_AA, |f| kind_icon(f, cx.is_dir(f))),
                    icon(22.0),
                    t.accent,
                );
            }
        }
        let name = first
            .map(|f| {
                f.file_name()
                    .unwrap_or(f.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| {
                x.text.as_ref().map_or(String::new(), |t| {
                    t.chars()
                        .take(200)
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
            });
        let name = if x.files.len() > 1 {
            format!(
                "{name} et {} autre{}",
                x.files.len() - 1,
                if x.files.len() > 2 { "s" } else { "" }
            )
        } else {
            name
        };
        let left = pic.right() + 12.0;
        text_clip(
            &p,
            pos2(left, pic.center().y - 9.0),
            Align2::LEFT_CENTER,
            &name,
            semi(13.0),
            t.text,
            b.right() - left - 36.0,
        );
        text_clip(
            &p,
            pos2(left, pic.center().y + 10.0),
            Align2::LEFT_CENTER,
            &x.about,
            regular(12.0),
            t.dim,
            b.right() - left - 36.0,
        );
        if icon_btn(
            ui,
            pos2(b.right() - 8.0, pic.center().y),
            14.0,
            ic::X,
            &t,
            "fermer",
        )
        .clicked()
        {
            cx.go(Open::None)
        }
        let mut y = r.top() + HEAD;

        // Éditeur express de floutage directement dans l'encoche (tracé rectangle à la souris sur la capture).
        if self.blurring
            && x.what() == What::Images
            && let Some(f) = first
        {
            let big_tex = cx
                .img
                .get(&format!("grand:{}", f.to_string_lossy()), 800)
                .or(tex);
            let canvas = Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), 196.0));
            rr(&p, canvas, R_CARD, t.surface);
            let img_r = if let Some(ref i) = big_tex {
                let sz = i.resolution_vec2();
                let sc = (canvas.width() / sz.x.max(1.0)).min(canvas.height() / sz.y.max(1.0));
                let draw_r = Rect::from_center_size(canvas.center(), sz * sc);
                p.image(
                    i.id(),
                    draw_r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE.gamma_multiply(ui.opacity()),
                );
                draw_r
            } else {
                canvas.shrink(8.0)
            };
            let resp = ui.interact(
                img_r,
                ui.scope_id().with("flou-zone"),
                Sense::click_and_drag(),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            let to_norm = |pt: Pos2| {
                pos2(
                    ((pt.x - img_r.left()) / img_r.width().max(1.0)).clamp(0.0, 1.0),
                    ((pt.y - img_r.top()) / img_r.height().max(1.0)).clamp(0.0, 1.0),
                )
            };
            if resp.drag_started()
                && let Some(pt) = resp.interact_pointer_pos()
            {
                let n = to_norm(pt);
                self.sel = Some((n, n));
            } else if resp.dragged()
                && let Some(pt) = resp.interact_pointer_pos()
                && let Some((a, _)) = self.sel
            {
                self.sel = Some((a, to_norm(pt)));
            }
            let (a, z) = self.sel.unwrap_or((pos2(0.22, 0.32), pos2(0.78, 0.68)));
            let sel_r = Rect::from_two_pos(
                pos2(
                    img_r.left() + a.x * img_r.width(),
                    img_r.top() + a.y * img_r.height(),
                ),
                pos2(
                    img_r.left() + z.x * img_r.width(),
                    img_r.top() + z.y * img_r.height(),
                ),
            );
            p.rect_filled(sel_r, CornerRadius::same(4), t.fill.gamma_multiply(0.32));
            p.rect_stroke(
                sel_r,
                CornerRadius::same(4),
                Stroke::new(1.5, t.fill),
                StrokeKind::Inside,
            );
            let bar =
                Rect::from_min_size(pos2(b.left(), canvas.bottom() + 8.0), vec2(b.width(), 32.0));
            match acts(ui, bar, &["Appliquer le flou", "Annuler"], true, cx) {
                Some(0) => {
                    desk::blur_region(cx.s, [a.x, a.y, z.x, z.y]);
                    self.blurring = false;
                    self.sel = None;
                }
                Some(1) => {
                    self.blurring = false;
                    self.sel = None;
                }
                _ => {}
            }
            y = bar.bottom() + 8.0;
        }

        let row = |y: f32| Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), 32.0));
        // Ce qu'on peut en faire.
        let jobs = x.jobs();
        if !jobs.is_empty() {
            let hit = acts(
                ui,
                row(y),
                &jobs
                    .iter()
                    .map(|j| match j {
                        Job::Accounts if x.about.starts_with("1 ") => "Ajouter le code 2FA",
                        j => job(*j),
                    })
                    .collect::<Vec<_>>(),
                x.busy.is_none(),
                cx,
            );
            if let Some(i) = hit {
                if jobs[i] == Job::Blur {
                    self.blurring = !self.blurring;
                    self.sel = None;
                } else {
                    desk::start(cx.s, jobs[i]);
                }
            }
            y += ROW;
        }
        // Ce qui vaut pour tout.
        if matches!(x.out, Some(Out::Keys(..))) {
            y -= ROW
        } else if let Some(f) = first {
            // Seule, une image se copie comme image : elle se colle dans une conversation ou un document.
            let alone = x.files.len() == 1
                && desk::previewable(f)
                && !f.extension().is_some_and(|e| e == "svg" || e == "ico");
            let pin = x.files.len() == 1 && desk::pinnable(f);
            let zip = x.files.len() == 1 && crate::grab::archive(f);
            let copy = if alone { "Copier l'image" } else { "Copier" };
            let mut names = Vec::new();
            if zip {
                names.push("Extraire");
            }
            names.push(copy);
            if pin {
                names.push("Épingler");
            }
            names.push(if cx.v.share.handset.is_some() {
                "Envoyer à l'iPhone"
            } else {
                "Téléphone"
            });
            let open = if cx
                .v
                .got
                .as_ref()
                .is_some_and(|g| g.dir && g.files.first() == Some(f))
            {
                "Ouvrir le dossier"
            } else {
                "Ouvrir"
            };
            names.extend([open, "Montrer"]);
            let hit = acts(ui, row(y), &names, false, cx).and_then(|i| names.get(i).copied());
            match hit {
                Some("Extraire") => {
                    let g = cx.v.got.clone().filter(|g| g.files.first() == Some(f));
                    if let Some(g) = g {
                        crate::grab::extract(cx.s, &g);
                    } else {
                        crate::grab::offer(cx.s, x.files.clone());
                        if let Some(g) = cx.s.get().got.clone() {
                            crate::grab::extract(cx.s, &g);
                        }
                    }
                }
                Some("Copier l'image") => {
                    cx.s.act(Action::CopyImage(f.clone()));
                    cx.s.toast("Image copiée, prête à coller");
                    cx.go(Open::None)
                }
                Some("Copier") => copy_files(&x.files, cx),
                Some("Épingler") => {
                    let i = names.iter().position(|n| *n == "Épingler").unwrap_or(0);
                    crate::pin::pin_here(
                        cx.s,
                        btn(row(y), names.len(), i),
                        crate::config::UI_SCALE,
                        cx.screen,
                    );
                    cx.s.act(Action::Pin(f.clone()));
                    cx.go(Open::None)
                }
                Some("Envoyer à l'iPhone") => {
                    if let Some(h) = cx.v.share.handset.clone() {
                        if h.near {
                            crate::share::send(cx.s, &h.id, x.files.clone());
                            cx.go(Open::Phone);
                        } else {
                            cx.s.toast(format!("{} est absent : vise le code.", h.name));
                            cx.s.order(Cmd::Send(x.files.clone()));
                        }
                    }
                }
                Some("Téléphone") => cx.s.order(Cmd::Send(x.files.clone())),
                Some("Ouvrir") | Some("Ouvrir le dossier") => cx.s.act(Action::Open(f.clone())),
                Some("Montrer") => cx.s.act(Action::Reveal(f.clone())),
                _ => {}
            }
        } else if let Some(s) = &x.text
            && let Some(i) = acts(ui, row(y), &["Copier", "En faire une note"], false, cx)
        {
            if i == 0 { copy(s, cx) } else { note(s, cx) }
        }
        y += ROW;
        // Ce que ça a donné.
        if x.busy.is_none() && x.out.is_none() {
            return;
        }
        hrule(&p, b.x_range(), y, &t);
        y += 8.0;
        if let Some(j) = x.busy {
            text(
                &p,
                pos2(b.left(), y + 14.0),
                Align2::LEFT_CENTER,
                j.doing(),
                semi(13.0),
                t.text,
            );
            // Une lueur qui passe : le travail avance, sans dire de combien.
            let bar = Rect::from_min_size(pos2(b.left(), y + 32.0), vec2(b.width(), 3.0));
            rr(&p, bar, FULL, t.raised);
            let k = if pace().kind == Motion::Off {
                0.5
            } else {
                ui.ctx().request_repaint_after_secs(0.033);
                (cx.now / 1.6).fract() as f32
            };
            let m = lerp(bar.left() - 60.0..=bar.right() + 60.0, k);
            let g = Rect::from_x_y_ranges(m - 60.0..=m + 60.0, bar.y_range()).intersect(bar);
            if g.width() > 3.0 {
                rr(&p, g, FULL, t.fill)
            }
            return;
        }
        match x.out.as_ref() {
            Some(Out::Bad(e)) => {
                text(
                    &p,
                    pos2(b.left() + 9.0, y + 20.0),
                    Align2::CENTER_CENTER,
                    ic::INFO,
                    icon(18.0),
                    t.warn,
                );
                let g = p.layout(e.clone(), regular(13.0), t.text, b.width() - 32.0);
                p.galley(
                    pos2(b.left() + 28.0, y + 20.0 - g.size().y.min(40.0) / 2.0),
                    g,
                    t.text,
                );
                if let Some(job) = x.last {
                    let q = Rect::from_min_size(pos2(b.left() + 28.0, y + 48.0), vec2(96.0, 28.0));
                    if cx.chip(ui, q, "Réessayer", "depot-encore") {
                        crate::shelf::start(cx.s, job)
                    }
                }
            }
            Some(Out::Done(say)) => {
                text(
                    &p,
                    pos2(b.left() + 9.0, y + 16.0),
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(18.0),
                    t.accent,
                );
                text_clip(
                    &p,
                    pos2(b.left() + 28.0, y + 16.0),
                    Align2::LEFT_CENTER,
                    say,
                    semi(13.0),
                    t.text,
                    b.width() - 28.0,
                );
                if acts(ui, row(y + 40.0), &["Voir mes rendez-vous"], true, cx).is_some() {
                    cx.ask(Ask::Day(cx.clock.date_naive()))
                }
            }
            Some(Out::Keys(say, whole)) => {
                text(
                    &p,
                    pos2(b.left() + 9.0, y + 16.0),
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(18.0),
                    t.accent,
                );
                text_clip(
                    &p,
                    pos2(b.left() + 28.0, y + 16.0),
                    Align2::LEFT_CENTER,
                    say,
                    semi(13.0),
                    t.text,
                    b.width() - 28.0,
                );
                let one = x.keys.len() < 2;
                let image = x.keys.iter().all(|f| desk::picture(f));
                let (why, drop) = match (image, one) {
                    (true, true) => (
                        "Cette image montre encore tes clés à qui l'ouvre.",
                        "Supprimer l'image",
                    ),
                    (true, false) => (
                        "Ces images montrent encore tes clés à qui les ouvre.",
                        "Supprimer les images",
                    ),
                    (false, true) => (
                        "Ce fichier montre encore tes clés à qui l'ouvre.",
                        "Supprimer le fichier",
                    ),
                    _ => (
                        "Ces fichiers montrent encore tes clés à qui les ouvre.",
                        "Supprimer les fichiers",
                    ),
                };
                let keep = if one { "Garder" } else { "Tout garder" };
                // Tout n'a pas pu être repris : l'original est alors le seul à porter le reste.
                let (why, names) = if *whole {
                    (why, [drop, keep])
                } else {
                    (
                        "Garde l'original : il porte des comptes que le coffre ne gère pas.",
                        [keep, drop],
                    )
                };
                text_clip(
                    &p,
                    pos2(b.left() + 28.0, y + 36.0),
                    Align2::LEFT_CENTER,
                    why,
                    regular(12.0),
                    t.dim,
                    b.width() - 28.0,
                );
                if let Some(i) = acts(ui, row(y + 60.0), &names, true, cx) {
                    if names[i] == drop {
                        desk::erase(cx.s)
                    } else {
                        desk::settle(cx.s)
                    }
                    cx.go(Open::None)
                }
            }
            Some(Out::Files(v, say)) => {
                // Le résultat repart comme l'image est venue : en le tirant.
                let q = row(y);
                let (_, h) = hot(ui, q, "résultat à tirer");
                cx.carry_from(ui, q, v);
                rr(
                    &p,
                    q.expand2(vec2(4.0, 0.0)),
                    R_CTRL,
                    t.raised.gamma_multiply(0.7 * h),
                );
                if h > 0.0 {
                    ui.ctx().set_cursor_icon(CursorIcon::Grab)
                }
                text(
                    &p,
                    pos2(b.left() + 9.0, y + 16.0),
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(18.0),
                    t.accent,
                );
                let w = text(
                    &p,
                    pos2(b.right(), y + 16.0),
                    Align2::RIGHT_CENTER,
                    format!("{say} · à glisser"),
                    regular(12.0),
                    t.dim,
                );
                let n = v
                    .first()
                    .and_then(|f| f.file_name())
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                text_clip(
                    &p,
                    pos2(b.left() + 28.0, y + 16.0),
                    Align2::LEFT_CENTER,
                    &if v.len() > 1 {
                        format!("{} images prêtes", v.len())
                    } else {
                        n
                    },
                    semi(13.0),
                    t.text,
                    w.left() - b.left() - 40.0,
                );
                let pin = v.len() == 1 && desk::pinnable(&v[0]);
                let mut names = vec![if pin { "Copier" } else { "Copier le résultat" }];
                if pin {
                    names.push("Épingler");
                }
                names.extend(["Ouvrir", "Montrer"]);
                match acts(ui, row(y + 40.0), &names, true, cx) {
                    Some(0) => copy_files(v, cx),
                    Some(1) if pin => {
                        crate::pin::pin_here(
                            cx.s,
                            btn(row(y + 40.0), names.len(), 1),
                            crate::config::UI_SCALE,
                            cx.screen,
                        );
                        cx.s.act(Action::Pin(v[0].clone()));
                        cx.go(Open::None);
                    }
                    Some(i) if i == 1 + pin as usize => {
                        if let Some(f) = v.first() {
                            cx.s.act(Action::Open(f.clone()))
                        }
                    }
                    Some(i) if i == 2 + pin as usize => {
                        if let Some(f) = v.first() {
                            cx.s.act(Action::Reveal(f.clone()))
                        }
                    }
                    _ => {}
                }
            }
            Some(Out::Text(say, s)) => {
                title(&p, pos2(b.left(), y + 10.0), say, &t);
                let q =
                    Rect::from_min_max(pos2(b.left(), y + 26.0), pos2(b.right(), y + TEXT - 12.0));
                let mut u = ui.new_child(UiBuilder::new().max_rect(q).id_salt("texte"));
                u.set_clip_rect(ui.clip_rect().intersect(q));
                ScrollArea::vertical()
                    .id_salt(x.n)
                    .auto_shrink([false, false])
                    .show(&mut u, |u| {
                        u.add(
                            Label::new(RichText::new(&**s).font(regular(13.0)).color(t.text))
                                .wrap()
                                .selectable(false),
                        );
                    });
                match acts(
                    ui,
                    row(y + TEXT - 8.0),
                    &["Copier ce texte", "En faire une note"],
                    true,
                    cx,
                ) {
                    Some(0) => copy(s, cx),
                    Some(1) => note(s, cx),
                    _ => {}
                }
            }
            None => {}
        }
    }
}
fn copy(s: &str, cx: &mut Cx) {
    cx.s.act(Action::Copy(s.into()));
    cx.s.toast("Copié, prêt à coller");
    cx.go(Open::None)
}
fn note(s: &str, cx: &mut Cx) {
    cx.s.act(Action::Note(s.into()));
    cx.go(Open::None)
}
fn copy_files(v: &[std::path::PathBuf], cx: &mut Cx) {
    cx.s.act(Action::CopyFiles(v.to_vec()));
    cx.go(Open::None)
}
/// Le i-ème bouton d'une rangée d'égale largeur.
fn btn(r: Rect, n: usize, i: usize) -> Rect {
    let w = (r.width() - 8.0 * (n as f32 - 1.0)) / n as f32;
    Rect::from_min_size(r.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, r.height()))
}
/// Des boutons d'égale largeur. `strong` : ce sont eux qu'on propose.
fn acts(ui: &Ui, r: Rect, names: &[&str], strong: bool, cx: &Look) -> Option<usize> {
    let mut hit = None;
    for (i, name) in names.iter().enumerate() {
        if act(ui, btn(r, names.len(), i), name, strong && i == 0, cx) {
            hit = Some(i)
        }
    }
    hit
}
pub(super) fn act(ui: &Ui, mut r: Rect, s: &str, strong: bool, cx: &Look) -> bool {
    let t = &cx.t;
    let id = (s, r.top() as i32);
    let (resp, h) = tap(ui, &mut r, id);
    rr(
        ui.painter(),
        r,
        R_CTRL,
        if strong {
            t.fill.lerp_to_gamma(t.text, h * 0.15)
        } else {
            t.raised.gamma_multiply(0.55 + 0.45 * h)
        },
    );
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        s,
        semi(12.0),
        if strong { t.on_accent } else { t.text },
    );
    resp.clicked()
}

/// Quand il vient et quand il s'en va.
impl Shell {
    pub(super) fn shelf_tick(&mut self, ctx: &Context) {
        let landed = std::mem::take(&mut self.pieces.shelf.landed);
        if landed {
            // Déposé pendant qu'on écrit ailleurs dans la barre : il attend dans la réserve, sans couper la frappe.
            if self.open != Open::Shelf && (!self.modal() || self.open == Open::Phone) {
                self.set_open(Open::Shelf)
            }
            self.pieces.shelf.called = false;
            self.pieces.shelf.leave = None;
        }
        let d = self.v.drag.clone();
        if let Some(t) = d.away {
            let t = t.elapsed().as_secs_f32();
            if t < SURE {
                ctx.request_repaint_after_secs(SURE - t + 0.005)
            } else if t < LOST {
                ctx.request_repaint_after_secs((LOST - t).max(0.05))
            } else {
                // Une fin jamais annoncée est oubliée : la barre se rendort.
                self.s.get().drag.away = None
            }
        }
        // Sur une icône de la barre, c'est elle qu'on vise. Mais le panneau ouvert passe devant.
        let glass = self.seen(Slot::Pill);
        let aims = self.open != Open::Shelf
            && d.pos
                .is_some_and(|m| !glass.contains(m) && self.item_at(m).is_some());
        let on = live(&d) && !(d.over && aims && d.away.is_none());
        if self.open != Open::Shelf {
            if on && self.lead && !self.v.zen && !self.modal() && !aims && self.open != Open::Link {
                self.set_open(Open::Shelf);
                self.pieces.shelf.called = true;
                ctx.request_repaint()
            }
            return;
        }
        if on {
            self.pieces.shelf.leave = None;
            return;
        }
        // Lâché ailleurs : l'encoche s'efface aussitôt.
        if self.pieces.shelf.called {
            self.set_open(Open::None);
            ctx.request_repaint();
            return;
        }
        let over = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|m| glass.expand(4.0).contains(m));
        if over {
            self.by_key = false
        }
        if over || self.by_key || self.v.shelf.busy.is_some() {
            self.pieces.shelf.leave = None;
            return;
        }
        let wait = if self.v.shelf.out.is_some() || !self.v.shelf.keys.is_empty() {
            20.0
        } else {
            4.0
        };
        let since = *self.pieces.shelf.leave.get_or_insert(self.now);
        if self.now - since > wait {
            self.set_open(Open::None);
            ctx.request_repaint()
        } else {
            ctx.request_repaint_after_secs((wait - (self.now - since)) as f32 + 0.01)
        }
    }
}
