//! Recherche (Alt+Espace).
use super::{
    picker::{HEAD, ROW},
    *,
};
use crate::{
    index::{self, Kind},
    knobs::{self, Mode},
    launch,
    query::{self, Intent},
};
use std::path::PathBuf;

const CHIPS: f32 = 42.0; // pilules de la recherche vide
const FILTERS: f32 = 36.0; // la ligne de filtres, qui prend leur place dès qu'on tape
const TURN: f64 = 12.0; // secondes que reste chacune
const FOOT: f32 = 46.0; // pied : filet, touches, actions
const MAX: usize = 9;
/// Ce qu'une image peut attendre les fichiers sans que l'œil le voie.
const HASTE: Duration = Duration::from_millis(if cfg!(test) { 2000 } else { 3 });
pub(super) const TITLE: f32 = 26.0; // titre d'un groupe
const DIGITS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

#[derive(Clone, Debug)]
enum Do {
    Act(Action),
    Intent(Intent),
    Go(Open),
    Many(Vec<Action>),
    Key(char),    // une fonction du guide
    Fill(String), // complète la frappe
    Text(String), // un texte gardé, à copier une fois ses modèles remplis
    NewLink(launch::Link),
    NewText(launch::Snip),
    Fav(String),
    AskAlias(String, String),
    Alias(String, String),
    Pin(String),
    Stash(std::path::PathBuf),
    Engine(String),
    DropLink(String),
    DropText(String),
    Forget,
    Knob(&'static str),
    Way(&'static str, usize), // un réglage de la barre, et une de ses valeurs
    Try(&'static launch::Skill),
    Known(&'static str),
    Tips(bool),
    StopTimer,
    PickColor,
    Font(crate::fonts::Face),
}
/// `key` désigne l'élément pour les favoris, les alias et la mémoire des choix.
#[derive(Clone)]
struct Item {
    glyph: &'static str,
    tex: String,
    title: String,
    sub: String,
    tag: &'static str,
    run: Do,
    reveal: Option<PathBuf>,
    score: i32,
    pin: Option<String>,
    key: Option<String>,
    win: Option<String>,
    head: &'static str,
    on: Option<(Mode, bool)>,
}
impl Item {
    fn new(
        glyph: &'static str,
        title: impl Into<String>,
        sub: impl Into<String>,
        tag: &'static str,
        run: Do,
        score: i32,
    ) -> Item {
        Item {
            glyph,
            tex: String::new(),
            title: title.into(),
            sub: sub.into(),
            tag,
            run,
            reveal: None,
            score,
            pin: None,
            key: None,
            win: None,
            head: "",
            on: None,
        }
    }
    fn key(mut self, k: impl Into<String>) -> Item {
        self.key = Some(k.into());
        self
    }
}
/// Second niveau : les actions d'un résultat, ou le choix de son alias. La frappe d'avant attend.
struct Sub {
    title: String,
    list: Vec<Item>,
    alias: Option<String>,
    knob: Option<&'static str>,
    q: String,
    sel: i32,
    scroll: usize,
}

/// Ce que l'aperçu dit d'un fichier, lu à part pour ne jamais retenir la frappe.
struct Facts {
    about: String,
    head: String,
}
impl Facts {
    fn read(p: &std::path::Path) -> Facts {
        use std::io::Read;
        let Ok(m) = std::fs::metadata(p) else {
            return Facts {
                about: "Introuvable".into(),
                head: String::new(),
            };
        };
        let when = m
            .modified()
            .map(|t| {
                format!(
                    "Modifié le {}",
                    DateTime::<Local>::from(t).format("%d/%m/%Y à %H:%M")
                )
            })
            .unwrap_or_default();
        if m.is_dir() {
            let mut v: Vec<String> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect();
            v.sort_by_key(|n| n.to_lowercase());
            return Facts {
                about: format!(
                    "{} élément{}\n{when}",
                    v.len(),
                    if v.len() > 1 { "s" } else { "" }
                ),
                head: v.iter().take(14).cloned().collect::<Vec<_>>().join("\n"),
            };
        }
        let mut b = vec![];
        if m.is_file()
            && matches!(kind_icon(p, false), x if x == ic::FILE_TEXT || x == ic::FILE_CODE)
            && let Ok(f) = std::fs::File::open(p)
        {
            let _ = f.take(3000).read_to_end(&mut b);
        }
        // Un octet nul : un format de bureautique, pas du texte.
        let head = if b.contains(&0) || b.starts_with(b"PK") {
            String::new()
        } else {
            String::from_utf8_lossy(&b)
                .trim_end_matches('\u{fffd}')
                .lines()
                .take(40)
                .map(|l| l.chars().take(90).collect::<String>().replace('\t', "  "))
                .collect::<Vec<_>>()
                .join("\n")
        };
        Facts {
            about: format!("{}\n{when}", human(m.len())),
            head,
        }
    }
}

#[derive(Default)]
pub(super) struct Search {
    pub(super) pick: Picker,
    hunt: Option<Latest<Vec<index::Hit>>>, // recherche de fichiers, à part
    last: Option<(String, Kind, [usize; 4])>, // frappe, filtre, et ce qui a servi à répondre
    hits: Vec<index::Hit>,                 // fichiers trouvés, ajoutés au reste dès qu'ils arrivent
    since: Option<Instant>,
    kind: Kind,
    items: Vec<Item>,
    sub: Option<Sub>,
    chips: bool,      // rien de tapé : les pilules sont là
    spun: (f64, f64), // temps passé à les faire tourner, et dernière image
    tune: bool,       // « / » : la liste des réglages de la barre
    rank: f32,
    turn: f64,
    from: f32, // filtre en place, depuis quand, et de quel côté il vient
    took: f32,
    faces: crate::fonts::Swatches,
    trying: Option<crate::fonts::Face>, // la police essayée sur la barre
    facts: Option<(PathBuf, Arc<std::sync::Mutex<Option<Facts>>>)>,
}
impl Search {
    fn height(&self) -> f32 {
        HEAD + if self.chips { CHIPS } else { FILTERS }
            + self
                .items
                .len()
                .clamp(if self.side() { 7 } else { 1 }, self.rows()) as f32
                * ROW
            + self.heads() as f32 * TITLE
            + FOOT
    }
    /// Titres visibles en même temps, au plus : la place à leur garder ne change pas en défilant.
    fn heads(&self) -> usize {
        let r = self.rows();
        (0..=self.items.len().saturating_sub(r))
            .map(|i| {
                self.items[i..]
                    .iter()
                    .take(r)
                    .filter(|i| !i.head.is_empty())
                    .count()
            })
            .max()
            .unwrap_or(0)
    }
    /// Lignes visibles : les titres de l'accueil prennent la place de l'une d'elles.
    fn rows(&self) -> usize {
        if self.items.iter().any(|i| !i.head.is_empty()) {
            MAX - 1
        } else {
            MAX
        }
    }
    /// Un filtre de fichiers est choisi : la liste partage la place avec un aperçu.
    fn side(&self) -> bool {
        self.kind != Kind::All && self.sub.is_none() && !self.items.is_empty()
    }
    fn enter(&mut self, title: String, list: Vec<Item>, alias: Option<String>) {
        // D'un second niveau à l'autre, on garde la toute première frappe.
        let (q, sel, scroll) = match self.sub.take() {
            Some(s) => (s.q, s.sel, s.scroll),
            None => (
                std::mem::take(&mut self.pick.q),
                self.pick.sel,
                self.pick.scroll,
            ),
        };
        self.sub = Some(Sub {
            title,
            list,
            alias,
            knob: None,
            q,
            sel,
            scroll,
        });
        self.pick.q.clear();
        (self.pick.sel, self.pick.scroll, self.last) = (0, 0, None);
    }
    /// Revient à la liste. Faux s'il n'y avait rien à quitter.
    fn back_up(&mut self) -> bool {
        let Some(s) = self.sub.take() else {
            return false;
        };
        (
            self.pick.q,
            self.pick.sel,
            self.pick.scroll,
            self.last,
            self.pick.to_end,
        ) = (s.q, s.sel, s.scroll, None, true);
        true
    }
    pub(super) fn fill(&mut self, q: String) {
        self.sub = None;
        (
            self.pick.q,
            self.pick.sel,
            self.pick.scroll,
            self.last,
            self.pick.to_end,
        ) = (q, 0, 0, None, true)
    }
}

pub(super) const TOOLS: [(&str, &str, &str, &str); 6] = [
    ("files", "Fichiers", "Explorateur à onglets", ic::FOLDER),
    (
        "tasks",
        "Moniteur",
        "Ce qui tourne et ce qui ralentit",
        ic::GAUGE,
    ),
    ("notes", "Notes", "Bloc-notes à onglets", ic::NOTE_PENCIL),
    (
        "calc",
        "Calculatrice",
        "Calculs et conversions",
        ic::CALCULATOR,
    ),
    ("photos", "Photos", "Visionneuse d'images", ic::IMAGE),
    (
        "settings",
        "Réglages de Lucarne",
        "Barre, widgets, thème",
        ic::SLIDERS_HORIZONTAL,
    ),
];

impl Panel for Search {
    fn size(&self, _: &Look) -> Vec2 {
        vec2(680.0, self.height())
    }
    fn open(&mut self, cx: &mut Cx) {
        *self = Search {
            hunt: self.hunt.take(),
            ..Default::default()
        };
        {
            let mut d = cx.s.get();
            d.store.opens = d.store.opens.wrapping_add(1);
        }
        let s = cx.s.clone();
        spawn("index", move || reindex(&s));
        let s = cx.s.clone();
        spawn("fichiers", move || peek(&s));
    }
    /// Résultats, index emprunté et thread de recherche s'en vont.
    fn shut(&mut self) {
        *self = Default::default()
    }
    fn back(&mut self) -> bool {
        self.back_up()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        const KINDS: [(Kind, &str); 6] = [
            (Kind::All, "Tout"),
            (Kind::Files, "Fichiers"),
            (Kind::Dirs, "Dossiers"),
            (Kind::Images, "Images"),
            (Kind::Docs, "Documents"),
            (Kind::Media, "Médias"),
        ];
        // Pris avant le champ, qui y verrait « effacer jusqu'au bout ».
        let more = ui.is_enabled() && ui.input_mut(|i| { let n = i.events.len(); i.events.retain(|e| !matches!(e, egui::Event::Key { key: Key::K, pressed: true, modifiers, .. } if modifiers.ctrl)); i.events.len() < n });
        if more && !self.back() {
            self.open_actions(self.pick.sel.max(0) as usize, cx)
        }
        let sub = self
            .sub
            .as_ref()
            .map(|s| (s.title.clone(), s.alias.is_some()));
        if ui.is_enabled() && sub.is_none() {
            let d = ui.input_mut(|i| {
                i.count_and_consume_key(Modifiers::NONE, Key::Tab) as i32
                    - i.count_and_consume_key(Modifiers::SHIFT, Key::Tab) as i32
            });
            if d != 0 {
                let i = KINDS.iter().position(|k| k.0 == self.kind).unwrap_or(0) as i32;
                self.kind = KINDS[(i + d).rem_euclid(6) as usize].0
            }
        }
        let enter = self.pick.field(
            ui,
            Rect::from_min_size(r.min, vec2(r.width(), HEAD)),
            match &sub {
                Some((_, true)) => "Un mot court, comme « ff »",
                Some(_) => "Que faire ?",
                None => "Chercher, calculer, lancer, ranger…",
            },
            match &sub {
                Some((_, true)) => ic::TAG,
                Some(_) => ic::LIST,
                None => ic::MAGNIFYING_GLASS,
            },
            cx,
        );
        self.build_items(ui.ctx(), Duration::ZERO, cx);
        // Entrée suit la frappe de près : on attend alors les fichiers, pour ouvrir le bon.
        if enter {
            self.build_items(ui.ctx(), Duration::from_millis(250), cx)
        }
        // Filtres
        let mut x = r.left() + 16.0;
        if let Some((title, alias)) = &sub {
            text_clip(
                ui.painter(),
                pos2(x + 6.0, r.top() + HEAD + 13.0),
                Align2::LEFT_CENTER,
                &if *alias {
                    format!("Un mot pour {title}")
                } else if self.sub.as_ref().is_some_and(|s| s.knob.is_some()) {
                    format!("{title}. Entrée essaie, Échap revient.")
                } else {
                    format!("Actions : {title}")
                },
                semi(13.0),
                t.dim,
                r.width() - 44.0,
            );
        }
        // Les réglages ne se filtrent pas comme des fichiers : cette ligne dit plutôt ce qui va se passer.
        if self.tune {
            text(
                ui.painter(),
                pos2(x + 6.0, r.top() + HEAD + 13.0),
                Align2::LEFT_CENTER,
                "Régler Lucarne. Entrée change, et la barre suit sous tes yeux.",
                regular(13.0),
                t.dim,
            );
        }
        if sub.is_none() && !self.tune && !self.chips {
            // La sélection passe d'un filtre à l'autre sous les mots, sans disparaître.
            let cells = KINDS.map(|(k, name)| {
                let c = Rect::from_min_size(
                    pos2(x, r.top() + HEAD),
                    vec2(width(ui.painter(), name, semi(12.0)) + 24.0, 26.0),
                );
                x = c.right() + 4.0;
                (k, name, c)
            });
            let at = cells
                .iter()
                .find(|c| c.0 == self.kind)
                .map_or(cells[0].2, |c| c.2);
            let s = slide(ui.ctx(), ui.scope_id().with("filtre"), at.x_range());
            thumb(
                ui.painter(),
                Rect::from_x_y_ranges(s, at.y_range()),
                FULL,
                &t,
            );
            for (k, name, c) in cells {
                let (resp, h) = hot(ui, c, name);
                text(
                    ui.painter(),
                    c.center(),
                    Align2::CENTER_CENTER,
                    name,
                    semi(12.0),
                    t.dim.lerp_to_gamma(t.text, under(c.x_range(), s).max(h)),
                );
                if resp.clicked() {
                    self.kind = k
                }
            }
        }
        // Un autre filtre : la nouvelle liste vient du côté où l'on va. La frappe, elle, ne fait jamais attendre.
        let rank = KINDS.iter().position(|k| k.0 == self.kind).unwrap_or(0) as f32;
        if rank != self.rank {
            (self.turn, self.from, self.rank) = (cx.now, (rank - self.rank).signum(), rank)
        }
        let new = if pace().kind == Motion::Off {
            1.0
        } else {
            ease((cx.now - self.turn) as f32 * pace().speed / 0.24)
        };
        if new < 1.0 {
            ui.ctx().request_repaint()
        }
        let shift = if pace().kind == Motion::Calm {
            0.0
        } else {
            self.from * 16.0 * (1.0 - new)
        };
        self.pick.clamp(self.items.len(), self.rows());
        let mut list = Rect::from_min_max(
            pos2(
                r.left() + 8.0,
                r.top() + HEAD + if self.chips { 0.0 } else { FILTERS },
            ),
            pos2(r.right() - 8.0, r.bottom() - FOOT),
        );
        // Le pied suit le bord du verre : rien ne saute pendant que le panneau change de hauteur.
        let foot_at = cx.brim.max(r.top() + HEAD + FILTERS + FOOT);
        let (base, clip) = (ui.opacity(), ui.clip_rect());
        ui.set_clip_rect(clip.with_max_y(clip.max.y.min(foot_at - FOOT + 6.0)));
        if self.side() {
            self.details(ui, list.with_min_x(list.right() - 262.0), cx);
            list.max.x -= 270.0;
        }
        ui.set_opacity(base * new);
        if self.items.is_empty() {
            let m = if sub.as_ref().is_some_and(|s| s.1) {
                "Tape le mot, puis Entrée"
            } else if self.pick.q.is_empty() {
                "Tape pour chercher partout"
            } else if self.hunt.as_ref().is_some_and(|h| h.pending()) {
                "Recherche…"
            } else {
                "Rien trouvé"
            };
            text(
                ui.painter(),
                list.center(),
                Align2::CENTER_CENTER,
                m,
                regular(13.0),
                t.dim,
            );
        }
        if self.chips {
            let c = Rect::from_min_size(
                pos2(r.left() + 12.0, list.top()),
                vec2(r.width() - 24.0, 30.0),
            );
            list.min.y += CHIPS;
            if let Some(x) = self.sparks(ui, c, cx) {
                match x.id {
                    "stash" => cx.ask(Ask::Hub(2)),
                    "clip" => cx.go(Open::Clip),
                    _ => self.fill(x.ask.into()),
                }
                return;
            }
        }
        let n = self.items.len();
        let mut run = None;
        if let Some(i) = self.pick.list(
            ui,
            list,
            n,
            self.heads(),
            |scroll, row| tops(&self.items, scroll, row),
            cx,
        ) {
            run = Some((i, false))
        }
        let list = list.translate(vec2(shift, 0.0));
        for row in 0..self.rows().min(n.saturating_sub(self.pick.scroll)) {
            let i = self.pick.scroll + row;
            let it = self.items[i].clone();
            let q = Rect::from_min_size(
                list.min + vec2(0.0, tops(&self.items, self.pick.scroll, row)),
                vec2(list.width(), ROW),
            );
            if !it.head.is_empty() {
                text(
                    ui.painter(),
                    pos2(q.left() + 16.0, q.top() - TITLE / 2.0 + 1.0),
                    Align2::LEFT_CENTER,
                    it.head,
                    semi(12.0),
                    t.dim,
                );
            }
            let ic_r =
                Rect::from_center_size(pos2(q.left() + 26.0, q.center().y), vec2(28.0, 28.0));
            let p = ui.painter().clone();
            let sign = it.tex.strip_prefix("signe:");
            match (!it.tex.is_empty() && sign.is_none())
                .then(|| cx.img.get(&it.tex, 96))
                .flatten()
            {
                Some(x) if it.tex.starts_with("file:") => cover(&p, ic_r, R_CTRL, &x, 1.0),
                Some(x) => {
                    p.image(
                        x.id(),
                        ic_r,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => {
                    // Neutres, sauf celle qu'Entrée lancera : la couleur montre où l'on est.
                    let on = fade(
                        ui.ctx(),
                        ui.scope_id().with(("pastille", row)),
                        i as i32 == self.pick.sel,
                        0.10,
                    );
                    rr(&p, ic_r, R_CTRL, t.raised.lerp_to_gamma(t.fill, on));
                    text(
                        &p,
                        ic_r.center(),
                        Align2::CENTER_CENTER,
                        sign.unwrap_or(it.glyph),
                        if sign.is_some() {
                            semi(15.0)
                        } else {
                            icon_fill(18.0)
                        },
                        t.text.lerp_to_gamma(t.on_accent, on),
                    );
                }
            }
            // Une police se présente avec ses propres lettres.
            let own = match &it.run {
                Do::Font(f) => {
                    let px = (24.0 * ui.ctx().pixels_per_point()).round() as u32;
                    self.faces.get(ui.ctx(), f, px)
                }
                _ => None,
            };
            let hero = matches!(it.run, Do::Intent(_));
            let tw = width(&p, it.tag, regular(12.0));
            let w = q.width() - 62.0 - tw - 32.0;
            if let Some(own) = &own {
                for (tex, y, c) in [(&own[0], -9.0, t.text), (&own[1], 11.0, t.dim)] {
                    stamp(&p, pos2(q.left() + 52.0, q.center().y + y), tex, 24.0, w, c)
                }
            } else if it.sub.is_empty() {
                text_clip(
                    &p,
                    pos2(q.left() + 52.0, q.center().y),
                    Align2::LEFT_CENTER,
                    &it.title,
                    semi(13.0),
                    t.text,
                    w,
                );
            } else {
                text_clip(
                    &p,
                    pos2(q.left() + 52.0, q.center().y - if hero { 7.0 } else { 8.0 }),
                    Align2::LEFT_CENTER,
                    &it.title,
                    if hero { display(20.0) } else { semi(13.0) },
                    t.text,
                    w,
                );
                text_clip(
                    &p,
                    pos2(
                        q.left() + 52.0,
                        q.center().y + if hero { 13.0 } else { 10.0 },
                    ),
                    Align2::LEFT_CENTER,
                    &it.sub,
                    regular(12.0),
                    t.dim,
                    w,
                );
            }
            // Alt enfoncé : chaque ligne montre son chiffre.
            if ui.input(|i| i.modifiers.alt) {
                let k =
                    Rect::from_center_size(pos2(q.right() - 24.0, q.center().y), vec2(24.0, 24.0));
                rr(&p, k, R_CTRL, t.raised);
                text(
                    &p,
                    k.center(),
                    Align2::CENTER_CENTER,
                    row + 1,
                    semi(12.0),
                    t.text,
                );
            } else if let Some((mode @ (Mode::Flip | Mode::Many), on)) = it.on {
                let k = fade(ui.ctx(), ui.scope_id().with(("état", &it.title)), on, 0.16);
                if mode == Mode::Flip {
                    switch(
                        &p,
                        Rect::from_center_size(
                            pos2(q.right() - 35.0, q.center().y),
                            vec2(42.0, 24.0),
                        ),
                        k,
                        &t,
                    )
                } else if k > 0.0 {
                    text(
                        &p,
                        pos2(q.right() - 24.0, q.center().y),
                        Align2::CENTER_CENTER,
                        ic::CHECK,
                        icon(18.0),
                        t.accent.gamma_multiply(k),
                    );
                }
            } else {
                // Une même étiquette répétée à chaque ligne ne dit rien : à l'accueil, seule la ligne choisie la porte.
                let me = i as i32 == self.pick.sel;
                if me || !matches!(it.run, Do::Try(_)) {
                    text(
                        &p,
                        pos2(q.right() - 16.0, q.center().y),
                        Align2::RIGHT_CENTER,
                        it.tag,
                        regular(12.0),
                        if me { t.text } else { t.dim },
                    );
                }
            }
        }
        if ui.is_enabled()
            && let Some(k) =
                (0..MAX).find(|k| ui.input_mut(|i| i.consume_key(Modifiers::ALT, DIGITS[*k])))
            && self.pick.scroll + k < n
        {
            run = Some((self.pick.scroll + k, false))
        }
        ui.set_opacity(base);
        ui.set_clip_rect(clip);
        // Pied : raccourcis et temps réel de la recherche.
        let fy = foot_at - 20.0;
        ui.painter().hline(
            r.left() + 1.0..=r.right() - 1.0,
            foot_at - FOOT + 6.0,
            Stroke::new(1.0, t.line),
        );
        let want = match self.items.get(self.pick.sel as usize).map(|i| &i.run) {
            Some(Do::Font(f)) => Some(f.clone()),
            _ => None,
        };
        if want != self.trying {
            cx.s.get().font_try = want.clone().map(|f| (f, None));
            self.trying = want;
            ui.ctx().request_repaint()
        }
        let foot: &[(&str, &str)] = match self.items.get(self.pick.sel as usize) {
            Some(i) if matches!(i.run, Do::Way(..)) => {
                if sub.is_some() {
                    &[("Entrée", "Essayer"), ("Échap", "Revenir")]
                } else {
                    &[("Entrée", "Essayer")]
                }
            }
            _ if sub.is_some() => &[("Entrée", "Valider"), ("Échap", "Revenir")],
            Some(i) if let Some((m, on)) = i.on => match m {
                Mode::Flip if on => &[("Entrée", "Couper")],
                Mode::Flip => &[("Entrée", "Activer")],
                _ => &[("Entrée", "Choisir")],
            },
            Some(i) if i.reveal.is_some() => &[
                ("Entrée", "Ouvrir"),
                ("Ctrl Entrée", "Dossier"),
                ("Tab", "Filtrer"),
            ],
            Some(i) if i.pin.is_some() => &[
                ("Entrée", "Ouvrir"),
                ("Ctrl Entrée", "Épingler"),
                ("Tab", "Filtrer"),
            ],
            Some(i) if matches!(i.run, Do::Try(_)) => &[("Entrée", "Essayer"), ("Tab", "Filtrer")],
            _ if self.tune => &[("Entrée", "Valider")],
            _ if self.pick.q.is_empty() => &[("Entrée", "Valider"), ("Tab", "Filtrer")],
            _ => &[
                ("Entrée", "Valider"),
                ("Alt 1 à 9", "Choisir"),
                ("Tab", "Filtrer"),
            ],
        };
        keys(ui.painter(), r.left() + 16.0, fy, foot, &t);
        if sub.is_none() && n > 0 {
            // Les actions, puis le catalogue : des mots, la touche dessinée à côté.
            let mut right = r.right() - 8.0;
            let mut link = |ui: &Ui, s: &str, k: &str, id: &str| {
                let (a, b) = (
                    width(ui.painter(), s, semi(12.0)),
                    if k.is_empty() {
                        0.0
                    } else {
                        width(ui.painter(), k, semi(12.0)) + 18.0
                    },
                );
                let c = Rect::from_min_max(
                    pos2(right - a - b - 16.0, fy - 16.0),
                    pos2(right, fy + 16.0),
                );
                let (resp, h) = hot(ui, c, id);
                rr(ui.painter(), c, R_CTRL, t.raised.gamma_multiply(h * 0.7));
                let x = text(
                    ui.painter(),
                    pos2(c.left() + 7.0, fy),
                    Align2::LEFT_CENTER,
                    s,
                    semi(12.0),
                    t.text,
                )
                .right();
                if !k.is_empty() {
                    key(ui.painter(), x + 6.0, fy, k, &t);
                }
                right = c.left() - 4.0;
                resp.clicked()
            };
            if link(ui, "Actions", "Ctrl K", "actions") {
                self.open_actions(self.pick.sel as usize, cx);
                return;
            }
            if self.pick.q.is_empty()
                && self.kind == Kind::All
                && link(ui, "Tout ce que je sais faire", "?", "catalogue")
            {
                self.fill("?".into());
                return;
            }
        }
        if let Some(i) = self.pick.asked.take() {
            self.open_actions(i, cx);
            return;
        }
        let ctrl = ui.input(|i| i.modifiers.ctrl);
        if enter && ui.is_enabled() {
            run = Some((self.pick.sel as usize, ctrl))
        }
        if let Some((i, alt)) = run
            && let Some(it) = self.items.get(i).cloned()
        {
            let run = match (&it.reveal, &it.pin) {
                (Some(p), _) if alt && sub.is_none() => Do::Act(Action::Reveal(p.clone())),
                (_, Some(id)) if alt && sub.is_none() => Do::Pin(id.clone()),
                _ => it.run,
            };
            self.perform(run, it.key, cx);
        }
    }
}
impl Search {
    /// Donne un nom à une copie, pour la retrouver plus tard en le tapant.
    pub fn name(&mut self, copy: &str) {
        self.enter(
            copy.trim().chars().take(80).collect(),
            vec![],
            Some(format!("clip:{copy}")),
        )
    }
    /// L'élément derrière une clé, s'il existe encore.
    fn resolve(cx: &Look, key: &str, store: &Store) -> Option<Item> {
        let (kind, id) = key.split_once(':')?;
        match kind {
            "app" => {
                cx.v.apps
                    .iter()
                    .find(|a| a.id == id)
                    .map(|a| Self::app_row(a, 0))
            }
            "file" => {
                let p = PathBuf::from(id);
                let dir = cx.known(&p)?;
                Some(Self::file_row(p, dir, 0))
            }
            "link" => launch::links(&store.links)
                .iter()
                .find(|l| l.key == id)
                .map(|l| Self::link_row(l, 0)),
            "text" => store
                .texts
                .iter()
                .find(|x| x.key == id)
                .map(|x| Self::text_row(x, 0)),
            "sign" => launch::sign_name(id).map(|_| Self::sign_row(id)),
            "tool" => TOOLS
                .iter()
                .find(|t| t.0 == id)
                .map(|t| Self::tool_row(t, 0)),
            "knob" => {
                let c = cx.s.get().cfg.clone();
                knobs::all(&c)
                    .iter()
                    .find(|k| k.id == id)
                    .map(|k| Self::knob_row(k, 0))
            }
            "cmd" => commands()
                .into_iter()
                .find(|c| c.0 == id)
                .map(|c| Item::new(c.2, c.0, "", "Action", c.3, 0).key(key)),
            _ => None,
        }
    }
    fn app_row(a: &App, score: i32) -> Item {
        let mut i = Item::new(
            ic::APP_WINDOW,
            &a.name,
            &a.hint,
            "Application",
            Do::Act(Action::Launch(Box::new(a.clone()))),
            score,
        )
        .key(format!("app:{}", a.id));
        (i.tex, i.pin) = (format!("icon:{}", a.icon), Some(a.id.clone()));
        i
    }
    fn file_row(path: PathBuf, dir: bool, score: i32) -> Item {
        let home = dirs::home_dir().unwrap_or_default();
        let par = path.parent().unwrap_or(&path);
        let sub = par.strip_prefix(&home).map_or_else(
            |_| par.display().to_string(),
            |x| {
                if x.as_os_str().is_empty() {
                    "Dossier personnel".into()
                } else {
                    x.display().to_string()
                }
            },
        );
        let g = kind_icon(&path, dir);
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let mut i = Item::new(
            g,
            name,
            sub,
            if dir { "Dossier" } else { "Fichier" },
            Do::Act(Action::Open(path.clone())),
            score,
        )
        .key(format!("file:{}", path.display()));
        if g == ic::FILE_IMAGE {
            i.tex = format!("file:{}", path.display())
        }
        i.reveal = Some(path);
        i
    }
    fn link_row(l: &launch::Link, score: i32) -> Item {
        let run = if l.url.contains("{q}") {
            Do::Fill(format!("{} ", l.key))
        } else {
            Do::Act(Action::Url(l.url.clone()))
        };
        let sub = if l.url.contains("{q}") {
            format!("Tape « {} » puis ta recherche", l.key)
        } else {
            l.url.clone()
        };
        Item::new(ic::GLOBE, &l.name, sub, "Lien", run, score).key(format!("link:{}", l.key))
    }
    fn text_row(x: &launch::Snip, score: i32) -> Item {
        Item::new(
            ic::QUOTES,
            &x.key,
            x.body.trim(),
            "Texte",
            Do::Text(x.body.clone()),
            score,
        )
        .key(format!("text:{}", x.key))
    }
    /// Une possibilité à essayer, avec ce qu'il faut taper.
    fn skill_row(s: &'static launch::Skill, score: i32) -> Item {
        Item::new(
            s.glyph,
            s.what,
            if s.id == "actions" {
                "Choisis un résultat, puis Ctrl+K ou clic droit".into()
            } else {
                format!("Tape « {} »", s.ask)
            },
            "Essayer",
            Do::Try(s),
            score,
        )
    }
    /// Un symbole ou un émoji, que Entrée copie.
    fn sign_row(c: &str) -> Item {
        let mut i = Item::new(
            ic::TEXT_AA,
            launch::sign_name(c).unwrap_or(c),
            "",
            "Copier",
            Do::Act(Action::Copy(c.into())),
            0,
        )
        .key(format!("sign:{c}"));
        i.tex = format!(
            "{}:{c}",
            if launch::SYMBOLS.iter().any(|s| s.0 == c) {
                "signe"
            } else {
                "emoji"
            }
        );
        i
    }
    fn knob_row(k: &knobs::Knob, score: i32) -> Item {
        let mut i = Item::new(
            k.glyph,
            k.title,
            "",
            if k.sort == Mode::Flip { "" } else { k.now() },
            Do::Knob(k.id),
            score,
        )
        .key(format!("knob:{}", k.id));
        i.on = Some((k.sort, k.on()));
        i
    }
    fn way_row(k: &knobs::Knob, n: usize, title: String, score: i32) -> Item {
        let mut i = Item::new(k.glyph, title, "", "", Do::Way(k.id, n), score);
        i.on = Some((Mode::Many, k.ways[n].on));
        i
    }
    fn tool_row(t: &(&'static str, &'static str, &'static str, &'static str), score: i32) -> Item {
        Item::new(
            t.3,
            t.1,
            t.2,
            "Outil",
            Do::Act(Action::Tool(vec![t.0.into()])),
            score,
        )
        .key(format!("tool:{}", t.0))
    }
    /// La possibilité que ce choix met en œuvre : une fois essayée, l'accueil cesse de la proposer.
    fn skill_of(run: &Do, key: Option<&str>) -> Option<&'static str> {
        Some(match run {
            Do::Try(s) => s.id,
            Do::Intent(Intent::Value(v))
                if v.ends_with(|c: char| c.is_ascii_uppercase())
                    && v.len() > 4
                    && v.as_bytes()[v.len() - 4] == b' ' =>
            {
                "money"
            }
            Do::Knob(_) | Do::Way(..) => "tune",
            Do::Intent(Intent::Value(_)) => "calc",
            Do::Intent(Intent::Timer { focus, .. }) => {
                if *focus {
                    "focus"
                } else {
                    "timer"
                }
            }
            Do::Intent(Intent::Event { .. }) => "event",
            Do::Intent(Intent::Todo(_)) => "todo",
            Do::Go(Open::Clip) => "clip",
            Do::NewLink(_) => "link",
            Do::NewText(_) => "text",
            Do::Act(Action::Volume(_)) => "volume",
            Do::Act(Action::Mute) => "sound",
            Do::Act(Action::Kwin(n)) if n.contains("Tile") => "win",
            Do::Act(Action::Copy(_)) if key.is_some_and(|k| k.starts_with("sign:")) => "emoji",
            Do::Act(Action::Launch(a)) if a.id.is_empty() => "shell",
            Do::Act(Action::Url(u)) => {
                if u.contains("youtube.com") {
                    "yt"
                } else if u.contains("/maps/") {
                    "map"
                } else if u.contains("deepl.com") {
                    "tr"
                } else {
                    "web"
                }
            }
            _ => return None,
        })
    }
    /// Les réglages qui répondent à une frappe : par leur nom, ou par une de leurs valeurs (« nord », « animations calmes »).
    fn knob_rows(cx: &Look, q: &str) -> Vec<Item> {
        let c = cx.s.get().cfg.clone();
        let mut v = vec![];
        for k in &knobs::all(&c) {
            if let Some(s) = launch::command(k.title, k.words, q) {
                v.push(Self::knob_row(k, s + 30));
                continue;
            }
            if k.sort == Mode::Flip || q.chars().count() < 3 {
                continue;
            }
            for (n, w) in k.ways.iter().enumerate() {
                let full = format!("{} : {}", k.title, w.name);
                if let Some(s) = index::fuzzy(w.name, q).filter(|s| *s > 150).or_else(|| {
                    index::fuzzy(&format!("{} {}", k.title, w.name), q).filter(|s| *s > 100)
                }) {
                    v.push(Self::way_row(k, n, full, s + 20))
                }
            }
        }
        v
    }
    /// « / » : ce qu'on peut faire à l'application devant soi, puis tous les réglages, chacun avec sa valeur du moment.
    fn tuning(cx: &Look, q: &str) -> Vec<Item> {
        let head = |mut v: Vec<Item>, h: &'static str| {
            if let Some(i) = v.first_mut().filter(|_| q.is_empty()) {
                i.head = h
            }
            v
        };
        let front = head(
            Self::front_rows(cx)
                .into_iter()
                .filter(|i| q.is_empty() || index::fuzzy(&i.title, q).is_some())
                .collect(),
            "L'application devant toi",
        );
        if !q.is_empty() {
            let mut v = Self::knob_rows(cx, q);
            v.extend(front);
            v.sort_by_key(|i| std::cmp::Reverse(i.score));
            return v;
        }
        let c = cx.s.get().cfg.clone();
        let mut v = front;
        let mut last = "";
        for k in knobs::all(&c) {
            let mut i = Self::knob_row(&k, 0);
            if k.group != last {
                (i.head, last) = (k.group, k.group)
            }
            v.push(i);
        }
        v
    }
    fn front_rows(cx: &Look) -> Vec<Item> {
        let Some(it) =
            cx.v.dock(false)
                .into_iter()
                .find(|i| i.wins.iter().any(|w| w.id == cx.v.front))
        else {
            return vec![];
        };
        let act = Do::Act;
        let mut v = vec![];
        let mut add = |g, title: String, run| v.push(Item::new(g, title, "", "", run, 100));
        if let Some(a) = find_app(&cx.v.apps, &it.wins[0].app) {
            let on = cx.v.cfg.pinned.contains(&a.id);
            add(
                ic::PUSH_PIN,
                format!(
                    "{} {} la barre",
                    if on { "Retirer" } else { "Épingler" },
                    if on {
                        format!("{} de", a.name)
                    } else {
                        format!("{} à", a.name)
                    }
                ),
                Do::Pin(a.id.clone()),
            )
        }
        let v2 = cx.v.sound(&it);
        if !v2.is_empty() {
            let off = v2.iter().all(|s| s.muted);
            add(
                if off { ic::SPEAKER_HIGH } else { ic::SPEAKER_X },
                format!(
                    "{} le son de {}",
                    if off { "Remettre" } else { "Couper" },
                    it.name
                ),
                act(Action::StreamMute(
                    v2.iter().map(|s| s.id.clone()).collect(),
                    !off,
                )),
            )
        }
        if cfg!(target_os = "linux") {
            add(
                ic::ARROW_LEFT,
                "Fenêtre à gauche".into(),
                act(Action::Kwin("Window Quick Tile Left")),
            );
            add(
                ic::ARROW_RIGHT,
                "Fenêtre à droite".into(),
                act(Action::Kwin("Window Quick Tile Right")),
            );
        }
        add(
            ic::X,
            format!("Fermer {}", it.name),
            act(Action::CloseWin(cx.v.front.clone())),
        );
        for i in &mut v {
            i.key = None
        }
        v
    }
    fn arrived(&mut self, h: Vec<index::Hit>) {
        self.hits = h;
        if let Some(t) = self.since.take() {
            self.took = t.elapsed().as_secs_f32() * 1000.0
        }
    }
    /// Refait la liste si la frappe a changé ou si des fichiers viennent d'arriver, attendus au plus `wait`.
    fn build_items(&mut self, ctx: &Context, wait: Duration, cx: &Look) {
        let landed = match self.hunt.as_mut().and_then(|h| h.take(wait)) {
            Some(h) => {
                self.arrived(h);
                true
            }
            None => false,
        };
        let (ix, known, rev) = {
            let d = cx.s.get();
            (d.index.clone(), Arc::as_ptr(&d.known) as usize, d.rates.rev)
        };
        let key = (
            self.pick.q.clone(),
            self.kind,
            [
                Arc::as_ptr(&ix) as usize,
                Arc::as_ptr(&cx.v.apps) as usize,
                known,
                rev,
            ],
        );
        let same = self.last.as_ref() == Some(&key);
        if same && !landed {
            return;
        }
        let typed = self
            .last
            .as_ref()
            .is_some_and(|l| (&l.0, l.1) != (&key.0, key.1));
        self.last = Some(key);
        if typed {
            self.pick.sel = 0;
            self.pick.scroll = 0
        }
        (self.tune, self.chips) = (false, false);
        if self.sub.is_some() {
            self.items = self.sub_items(cx);
            return;
        }
        let (store, clip) = {
            let d = cx.s.get();
            (
                d.store.clone(),
                d.clips.front().and_then(|c| c.as_text()).map(str::to_owned),
            )
        };
        let q = self.pick.q.trim().to_owned();
        let all = self.kind == Kind::All;
        let mut v: Vec<Item> = vec![];
        let links = launch::links(&store.links);
        let web = |l: &launch::Link, q: &str, score| {
            Item::new(
                ic::GLOBE,
                format!("Chercher « {q} »"),
                format!("{}, dans le navigateur", l.name),
                "Web",
                Do::Act(Action::Url(l.to(q))),
                score,
            )
        };
        // « / » pilote la barre. Un chemin de fichier commence pareil : sans réglage à montrer, on cherche comme d'habitude.
        let color_cmd = all
            && q.strip_prefix('/').is_some_and(|f| {
                let f = index::fold(f.trim());
                !f.is_empty()
                    && ("couleur".starts_with(&f)
                        || "pipette".starts_with(&f)
                        || "color".starts_with(&f))
            });
        // « /police » : chacune écrite avec elle-même, et la ligne choisie s'essaie sur toute la barre.
        let font_cmd = all.then(|| q.strip_prefix('/')).flatten().and_then(|f| {
            let (w, rest) = f.trim().split_once(' ').unwrap_or((f.trim(), ""));
            let w = index::fold(w);
            (w.len() > 1 && ("police".starts_with(&w) || "font".starts_with(&w)))
                .then(|| index::fold(rest.trim()))
        });
        let parsed_color = all.then(|| crate::color::PickedColor::parse(&q)).flatten();
        let tune = if all && !color_cmd && font_cmd.is_none() {
            q.strip_prefix('/')
                .map(|f| Self::tuning(cx, f.trim()))
                .unwrap_or_default()
        } else {
            vec![]
        };
        let mut reading = false;
        if let Some(f) = font_cmd {
            self.tune = true;
            let pc = crate::fonts::installed(ctx);
            reading = pc.is_none();
            v = Self::fonts(cx, pc, &f)
        } else if color_cmd || parsed_color.is_some() {
            v = vec![];
            if color_cmd {
                v.push(Item::new(
                    ic::EYEDROPPER,
                    "Pipette couleur",
                    "Lit la couleur sous le curseur et la copie en HEX / RGB",
                    "/couleur",
                    Do::PickColor,
                    9500,
                ));
            }
            let shown = parsed_color.or_else(|| {
                cx.s.get()
                    .picked_color
                    .map(|(r, g, b)| crate::color::PickedColor { r, g, b })
            });
            if let Some(c) = shown {
                let hex = c.hex();
                let rgb = c.rgb();
                let hsl = c.hsl();
                v.push(Item::new(
                    ic::PALETTE,
                    hex.clone(),
                    format!("Copier en HEX · {rgb} · {hsl}"),
                    "HEX",
                    Do::Act(Action::Copy(hex)),
                    9400,
                ));
                v.push(Item::new(
                    ic::PALETTE,
                    rgb.clone(),
                    format!("Copier en RGB · {}", c.hex()),
                    "RGB",
                    Do::Act(Action::Copy(rgb)),
                    9300,
                ));
            }
        } else if !tune.is_empty() {
            self.tune = true;
            v = tune;
        } else if all && let Some(f) = q.strip_prefix('?') {
            // Le catalogue : ce qui se tape, puis tout ce qui se lance.
            let f = f.trim();
            v = launch::skills()
                .filter(|s| {
                    launch::command(s.what, &format!("{} {} {}", s.group, s.more, s.ask), f)
                        .is_some()
                })
                .map(|s| {
                    let mut i = Self::skill_row(s, 0);
                    i.tag = s.group;
                    i
                })
                .collect();
            v.extend(
                TOOLS
                    .iter()
                    .filter(|t| launch::command(t.1, t.2, f).is_some())
                    .map(|t| Self::tool_row(t, 0)),
            );
            v.extend(
                commands()
                    .into_iter()
                    .filter(|c| launch::command(c.0, c.1, f).is_some())
                    .map(|c| Item::new(c.2, c.0, "", "Action", c.3, 0).key(format!("cmd:{}", c.0))),
            );
        } else if all && let Some(s) = q.strip_prefix(':').or_else(|| q.strip_prefix("emoji ")) {
            v = launch::symbols(s)
                .into_iter()
                .chain(launch::emojis(s))
                .map(|(c, _)| Self::sign_row(c))
                .collect();
            // Ceux dont on se sert passent devant.
            v.sort_by_cached_key(|i| {
                let k = i.key.as_deref().unwrap_or("");
                std::cmp::Reverse(
                    store.usage.get(k).copied().unwrap_or(0) as i32 + store.learned(&q, k),
                )
            });
            v.truncate(400);
        } else if all && q.is_empty() {
            self.chips = !store.no_tips;
            v = Self::home(&store, clip.as_deref(), cx);
        } else {
            if all {
                Self::named(&q, &store, &links, clip.as_deref(), &web, &mut v, cx)
            }
            let boost = |usage: &std::collections::HashMap<String, u32>, p: &std::path::Path| {
                usage
                    .get(p.to_string_lossy().as_ref())
                    .map_or(0, |n| ((*n as f32 + 1.0).log2() * 20.0) as i32)
            };
            if !same {
                let (q, kind, usage) = (q.clone(), self.kind, store.usage.clone());
                self.since = Some(Instant::now());
                // Une recherche restée ouverte longtemps retrouve son index.
                let s = cx.s.clone();
                if ix.len() == 0 {
                    spawn("index", move || crate::services::rouse(&s))
                } else {
                    s.get().index_used = Some(Instant::now())
                }
                let hunt = self.hunt.get_or_insert_with(|| Latest::new(ctx));
                hunt.ask(move || ix.search(&q, kind, None, 60, &|p| boost(&usage, p)));
                // Presque toujours là avant l'image suivante. Sinon la liste s'affiche sans attendre, avec ce qui
                // convient encore de la frappe d'avant.
                match hunt.take(HASTE) {
                    Some(h) => self.arrived(h),
                    None => {
                        let f = index::fold(&self.pick.q);
                        self.hits.retain(|h| {
                            let p = index::fold(&h.path.to_string_lossy());
                            f.split_whitespace().all(|t| p.contains(t))
                        })
                    }
                }
            }
            v.extend(
                self.hits
                    .iter()
                    .map(|h| Self::file_row(h.path.clone(), h.dir, h.score)),
            );
            for i in &mut v {
                if let Some(k) = &i.key {
                    i.score += store.learned(&q, k)
                }
            }
            v.sort_by_key(|i| std::cmp::Reverse(i.score));
            v.truncate(80);
            if all {
                // L'alias exact passe devant tout ; chercher sur le web reste sur la première page.
                if let Some(k) = store.aliases.get(&index::fold(&q))
                    && let Some(i) = Self::resolve(cx, k, &store)
                {
                    v.retain(|x| x.key.as_ref() != Some(k));
                    v.insert(0, i)
                }
                if launch::ask(&q, &links, clip.as_deref()).is_none()
                    && !q.starts_with('>')
                    && let Some(l) = launch::engine(&links, &store.engine)
                {
                    v.insert(v.len().min(MAX - 1), web(&l, &q, 0))
                }
            }
        }
        self.items = v;
        // La liste du PC arrive un instant plus tard : elle se redemande à la prochaine image.
        if reading {
            self.last = None
        }
    }
    /// Les polices : celle en place d'abord, celles de Lucarne, puis celles du PC dès qu'elles sont lues.
    fn fonts(cx: &Look, pc: Option<Arc<Vec<String>>>, f: &str) -> Vec<Item> {
        use crate::fonts::Face;
        let now = cx.s.get().cfg.font.clone();
        let mut all = vec![now.clone()];
        all.extend(Face::CHOICE.into_iter().filter(|x| *x != now));
        all.extend(
            pc.iter()
                .flat_map(|v| v.iter().cloned().map(Face::Installed))
                .filter(|x| *x != now),
        );
        all.into_iter()
            .filter(|x| index::fold(x.name()).contains(f))
            .map(|x| {
                let tag = if x == now { "En place" } else { "Choisir" };
                let mut i = Item::new(
                    ic::TEXT_AA,
                    x.name(),
                    crate::fonts::SAMPLE,
                    tag,
                    Do::Font(x.clone()),
                    0,
                );
                i.on = Some((Mode::Many, x == now));
                i
            })
            .collect()
    }
    /// Sans frappe : ce qui sert le plus, ce qui se passe maintenant, et les outils. Les pilules, au-dessus, font découvrir le reste.
    fn home(store: &Store, clip: Option<&str>, cx: &Look) -> Vec<Item> {
        let now = cx.clock;
        let favs: Vec<Item> = store
            .favs
            .iter()
            .filter_map(|k| Self::resolve(cx, k, store))
            .map(|mut i| {
                i.tag = "Favori";
                i
            })
            .collect();
        let n = |k: &str| store.usage.get(k).copied().unwrap_or(0);
        let mut used: Vec<(u32, Item)> =
            cx.v.apps
                .iter()
                .map(|a| (n(&a.id), Self::app_row(a, 0)))
                .filter(|x| x.0 > 0)
                .collect();
        let mut files: Vec<(&String, u32)> = store
            .usage
            .iter()
            .filter(|(k, _)| {
                std::path::Path::new(k).is_absolute() && !cx.v.apps.iter().any(|a| a.id == **k)
            })
            .map(|(k, n)| (k, *n))
            .collect();
        files.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        used.extend(
            files.into_iter().take(6).filter_map(|(k, n)| {
                Self::resolve(cx, &format!("file:{k}"), store).map(|i| (n, i))
            }),
        );
        used.retain(|x| x.1.key.as_ref().is_none_or(|k| !store.favs.contains(k)));
        used.sort_by_key(|x| std::cmp::Reverse(x.0));
        let mut live = vec![];
        if let Some(t) = &store.timer
            && t.end > now
        {
            live.push(Item::new(
                ic::TIMER,
                if t.focus {
                    "Arrêter la concentration"
                } else {
                    "Arrêter le minuteur"
                },
                format!("Se termine à {}", t.end.format("%H:%M")),
                "",
                Do::StopTimer,
                0,
            ))
        }
        if let Some(e) =
            cx.v.events
                .iter()
                .filter(|e| !e.all_day && e.at > now && e.at - now < chrono::Duration::hours(3))
                .min_by_key(|e| e.at)
        {
            live.push(Item::new(
                ic::CALENDAR_BLANK,
                &e.title,
                format!("À {}, ouvrir le calendrier", e.at.format("%H:%M")),
                "",
                Do::Go(Open::Calendar),
                0,
            ))
        }
        if let Some(u) = clip.and_then(launch::url) {
            live.push(Item::new(
                ic::LINK,
                "Ouvrir le lien copié",
                u.clone(),
                "Web",
                Do::Act(Action::Url(u)),
                0,
            ))
        }
        if let Some(m) = cx.v.media.as_ref().filter(|m| !m.title.is_empty()) {
            live.push(Item::new(
                if m.playing { ic::PAUSE } else { ic::PLAY },
                if m.playing {
                    "Mettre en pause"
                } else {
                    "Reprendre la musique"
                },
                &m.title,
                "",
                Do::Act(Action::Media("PlayPause")),
                0,
            ))
        }
        live.truncate(2);
        // Huit lignes en tout : rien à faire défiler, sauf si les favoris débordent d'eux-mêmes.
        let mut often = favs;
        often.extend(
            used.into_iter()
                .map(|x| x.1)
                .take(4usize.saturating_sub(often.len())),
        );
        let left = (MAX - 1).saturating_sub(often.len() + live.len());
        let tools: Vec<Item> = TOOLS
            .iter()
            .map(|t| Self::tool_row(t, 0))
            .filter(|i| i.key.as_ref().is_none_or(|k| !store.favs.contains(k)))
            .take(left)
            .collect();
        let mut v = vec![];
        // Entrée sans rien taper ne doit pas ouvrir un lien ou couper la musique par surprise.
        let (live, tools) = (("En ce moment", live), ("Outils de Lucarne", tools));
        let (a, b) = if often.is_empty() {
            (tools, live)
        } else {
            (live, tools)
        };
        for (head, mut g) in [("Souvent", often), a, b] {
            if let Some(i) = g.first_mut() {
                i.head = head
            }
            v.append(&mut g);
        }
        v
    }
    /// Tout ce qui se trouve par son nom ou par un mot-clé, hors fichiers.
    #[allow(clippy::too_many_arguments)]
    fn named(
        q: &str,
        store: &Store,
        links: &[launch::Link],
        clip: Option<&str>,
        web: &dyn Fn(&launch::Link, &str, i32) -> Item,
        v: &mut Vec<Item>,
        cx: &Look,
    ) {
        let now = cx.clock;
        let boost = |k: &str| {
            store
                .usage
                .get(k)
                .map_or(0, |n| ((*n as f32 + 1.0).log2() * 14.0) as i32)
        };
        let ask = launch::ask(q, links, clip);
        if ask.is_none()
            && let Some((n, from, to)) = query::money(q)
        {
            crate::services::rates(cx.s);
            let r = cx.s.get().rates.clone();
            let day = NaiveDate::parse_from_str(&r.day, "%Y-%m-%d").map_or(String::new(), |d| {
                format!(", cours du {}", d.format("%d/%m"))
            });
            v.push(match r.convert(n, from, to) {
                Some(x) => Item::new(
                    ic::CURRENCY_EUR,
                    query::cash(x, to),
                    format!("{}{day}", query::cash(n, from)),
                    "Copier",
                    Do::Intent(Intent::Value(query::cash(x, to))),
                    10_000,
                ),
                None if r.bad => Item::new(
                    ic::CURRENCY_EUR,
                    "Cours indisponibles",
                    "Vérifie ta connexion, puis Entrée pour réessayer",
                    "",
                    Do::Fill(q.into()),
                    10_000,
                ),
                None => Item::new(
                    ic::CURRENCY_EUR,
                    "Je cherche le cours du jour…",
                    format!("{} en {to}", query::cash(n, from)),
                    "",
                    Do::Fill(q.into()),
                    10_000,
                ),
            });
        } else if ask.is_none()
            && let Some(i) = query::parse(q, now)
        {
            let (glyph, title, sub, tag) = match &i {
                Intent::Value(x) => (ic::EQUALS, x.clone(), q.to_owned(), "Copier"),
                Intent::Timer { secs, focus } => (
                    if *focus { ic::TARGET } else { ic::TIMER },
                    format!(
                        "{} de {}",
                        if *focus {
                            "Session de concentration"
                        } else {
                            "Minuteur"
                        },
                        hms(*secs as i64)
                    ),
                    format!(
                        "Se termine à {}",
                        (now + chrono::Duration::seconds(*secs as i64)).format("%H:%M")
                    ),
                    "Lancer",
                ),
                Intent::Event { title, at, end } => (
                    ic::CALENDAR_PLUS,
                    title.clone(),
                    crate::agendas::when(*at, *end, now),
                    "Ajouter",
                ),
                Intent::Todo(x) => (
                    ic::CHECK_CIRCLE,
                    x.clone(),
                    "Nouvelle tâche".into(),
                    "Ajouter",
                ),
            };
            v.push(Item::new(glyph, title, sub, tag, Do::Intent(i), 10_000));
        }
        match ask {
            Some(launch::Ask::Web(l, r)) => {
                // Écrit en entier, le mot peut aussi commencer un nom : « google chrome » reste l'application.
                let full = index::fold(q)
                    .split_whitespace()
                    .next()
                    .is_some_and(|h| launch::long(h) != h);
                let mut i = web(&l, &r, if full { 300 } else { 12_000 });
                if full {
                    i.sub += &format!(". Plus court : « {} {r} »", l.key)
                }
                v.push(i)
            }
            Some(launch::Ask::NewLink(l)) => v.push(Item::new(
                ic::LINK,
                format!("Créer le raccourci « {} »", l.key),
                l.url.clone(),
                "Garder",
                Do::NewLink(l),
                12_000,
            )),
            Some(launch::Ask::NewText(x)) => v.push(Item::new(
                ic::QUOTES,
                format!("Garder le texte « {} »", x.key),
                x.body.trim().to_owned(),
                "Garder",
                Do::NewText(x),
                12_000,
            )),
            Some(launch::Ask::Volume(n)) => v.push(Item::new(
                ic::SPEAKER_HIGH,
                format!("Volume à {:.0} %", n * 100.0),
                "",
                "Régler",
                Do::Act(Action::Volume(n)),
                12_000,
            )),
            Some(launch::Ask::Light(n)) => v.push(Item::new(
                ic::SUN,
                format!("Luminosité à {:.0} %", n * 100.0),
                "",
                "Régler",
                Do::Act(Action::Brightness(n)),
                12_000,
            )),
            Some(launch::Ask::Shell(c)) if cfg!(target_os = "linux") => {
                // Le terminal reste ouvert après la commande, pour en lire le résultat.
                let e = c
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('%', "%%");
                let a = App {
                    id: String::new(),
                    name: c.clone(),
                    hint: String::new(),
                    exec: format!("sh -c \"{e}\nexec \\\"${{SHELL:-sh}}\\\"\""),
                    icon: String::new(),
                    class: String::new(),
                    terminal: true,
                    acts: vec![],
                };
                v.push(Item::new(
                    ic::TERMINAL_WINDOW,
                    c,
                    "Lancer dans un terminal",
                    "Terminal",
                    Do::Act(Action::Launch(Box::new(a))),
                    12_000,
                ))
            }
            _ => {}
        }
        if let Some(u) = launch::url(q) {
            v.push(Item::new(
                ic::GLOBE,
                format!("Ouvrir {q}"),
                u.clone(),
                "Web",
                Do::Act(Action::Url(u)),
                9_000,
            ))
        }
        for a in cx.v.apps.iter() {
            let Some(s) = launch::command(&a.name, &a.hint, q) else {
                continue;
            };
            v.push(Self::app_row(a, s + boost(&a.id) + 80));
        }
        for t in &TOOLS {
            if let Some(s) = launch::command(t.1, t.2, q) {
                v.push(Self::tool_row(t, s + 90))
            }
        }
        for (name, more, glyph, run) in commands() {
            if let Some(s) = launch::command(name, more, q) {
                v.push(Item::new(glyph, name, "", "Action", run, s + 40).key(format!("cmd:{name}")))
            }
        }
        v.extend(Self::knob_rows(cx, q));
        // Un mot qui décrit une possibilité la fait découvrir, si elle ne répond pas déjà.
        if q.chars().count() > 2 && v.iter().all(|i| i.score < 9_000) {
            for s in launch::skills() {
                if let Some(n) = launch::command(s.what, s.more, q).filter(|n| *n > 100) {
                    v.push(Self::skill_row(s, n + 20))
                }
            }
        }
        for l in links {
            if let Some(s) = if index::fold(q) == l.key {
                Some(300)
            } else {
                index::fuzzy(&l.name, q)
            } {
                v.push(Self::link_row(l, s + 30))
            }
        }
        for x in &store.texts {
            if let Some(s) = launch::command(&x.key, &x.body, q) {
                v.push(Self::text_row(x, s + 100))
            }
        }
        // Sans clé : une copie ne doit jamais finir dans le fichier des favoris par mégarde.
        // Seul le début compte : le presse-papiers, lui, cherche dans la copie entière.
        if q.chars().count() > 2 {
            let f = index::fold(q);
            let d = cx.s.get();
            for c in d
                .clips
                .iter()
                .filter_map(|c| c.as_text())
                .filter(|c| index::fold(&c.chars().take(2000).collect::<String>()).contains(&f))
                .take(3)
            {
                v.push(Item::new(
                    ic::CLIPBOARD_TEXT,
                    c.trim().chars().take(200).collect::<String>(),
                    "Dans ce que tu as copié",
                    "Copie",
                    Do::Act(Action::Copy(c.to_owned())),
                    60,
                ))
            }
        }
        for w in &cx.v.windows {
            if let Some(s) = index::fuzzy(&w.title, q).filter(|s| *s > 100) {
                let mut i = Item::new(
                    ic::APP_WINDOW,
                    &w.title,
                    "Fenêtre ouverte",
                    "Basculer",
                    Do::Act(Action::Focus(w.id.clone())),
                    s + 50,
                );
                (i.tex, i.win) = (w.icon_key(find_app(&cx.v.apps, &w.app)), Some(w.id.clone()));
                v.push(i);
            }
        }
    }
    fn actions(it: &Item, cx: &Look) -> Vec<Item> {
        let row = |g, title: &str, sub: &str, run| Item::new(g, title, sub, "", run, 0);
        let act = Do::Act;
        let mut first = it.clone();
        (first.title, first.sub, first.tag) = (
            match it.tag {
                "Copier" | "Texte" | "Copie" => "Copier",
                "Basculer" => "Basculer dessus",
                "Action" | "Lancer" => "Lancer",
                "Garder" => "Garder",
                "Ajouter" => "Ajouter",
                "Régler" => "Régler",
                _ if matches!(it.run, Do::Knob(_)) => "Changer",
                _ if matches!(it.run, Do::Fill(_)) => "Taper une recherche",
                _ => "Ouvrir",
            }
            .into(),
            it.title.clone(),
            "Entrée",
        );
        let mut v = vec![first];
        if let Do::Try(s) = &it.run {
            v[0].title = "Essayer".into();
            v.push(row(
                ic::CHECK,
                "Je connais déjà",
                "Ne plus me la proposer",
                Do::Known(s.id),
            ));
            v.push(row(
                ic::EYE_SLASH,
                "Masquer toutes les propositions",
                "« Montrer les propositions » les ramène",
                Do::Tips(false),
            ));
            return v;
        }
        let d = cx.s.get();
        if let Some(id) = &it.pin
            && let Some(a) = cx.v.apps.iter().find(|a| a.id == *id)
        {
            for (n, cmd) in &a.acts {
                let mut b = a.clone();
                b.exec = cmd.clone();
                v.push(row(
                    ic::ARROW_SQUARE_OUT,
                    n,
                    "Proposé par l'application",
                    act(Action::Launch(Box::new(b))),
                ))
            }
            let wins: Vec<&Win> =
                cx.v.windows
                    .iter()
                    .filter(|w| find_app(&cx.v.apps, &w.app).is_some_and(|x| x.id == *id))
                    .collect();
            if let Some(w) = wins.first() {
                v.push(row(
                    ic::STACK,
                    "Basculer sur sa fenêtre",
                    &w.title,
                    act(Action::Focus(w.id.clone())),
                ))
            }
            if !wins.is_empty() {
                v.push(row(
                    ic::X,
                    if wins.len() > 1 {
                        "Fermer toutes ses fenêtres"
                    } else {
                        "Fermer sa fenêtre"
                    },
                    "Elle demandera d'enregistrer s'il le faut",
                    Do::Many(
                        wins.iter()
                            .map(|w| Action::CloseWin(w.id.clone()))
                            .collect(),
                    ),
                ))
            }
            let on = cx.v.cfg.pinned.contains(id);
            v.push(row(
                ic::PUSH_PIN,
                if on {
                    "Retirer de la barre"
                } else {
                    "Épingler à la barre"
                },
                "Ctrl+Entrée",
                Do::Pin(id.clone()),
            ));
        }
        if let Some(p) = &it.reveal {
            let dir = if it.tag == "Dossier" || p.is_dir() {
                p.clone()
            } else {
                p.parent().unwrap_or(p).to_path_buf()
            };
            v.push(row(
                ic::FOLDER_OPEN,
                "Montrer dans son dossier",
                "Ctrl+Entrée",
                act(Action::Reveal(p.clone())),
            ));
            v.push(row(
                ic::COPY,
                "Copier le chemin",
                &p.display().to_string(),
                act(Action::Copy(p.display().to_string())),
            ));
            v.push(row(
                ic::TERMINAL_WINDOW,
                "Ouvrir un terminal ici",
                &dir.display().to_string(),
                act(Action::Terminal(dir)),
            ));
            v.push(row(
                ic::TRAY,
                "Mettre dans la réserve",
                "Pour le retrouver au centre de la barre",
                Do::Stash(p.clone()),
            ));
        }
        if let Some(w) = &it.win {
            v.push(row(
                ic::ARROW_DOWN,
                "Réduire la fenêtre",
                "",
                act(Action::Minimize(w.clone())),
            ));
            v.push(row(
                ic::X,
                "Fermer la fenêtre",
                "",
                act(Action::CloseWin(w.clone())),
            ));
        }
        if it.tag == "Copie"
            && let Do::Act(Action::Copy(c)) = &it.run
        {
            v.push(row(
                ic::QUOTES,
                "Garder sous un nom",
                "Pour le recopier plus tard en le tapant",
                Do::AskAlias(format!("clip:{c}"), it.title.clone()),
            ))
        }
        if let Do::Act(Action::Url(u)) = &it.run {
            v.push(row(
                ic::COPY,
                "Copier l'adresse",
                u,
                act(Action::Copy(u.clone())),
            ))
        }
        if let Some(k) = &it.key {
            let fav = d.store.favs.contains(k);
            v.push(row(
                ic::STAR,
                if fav {
                    "Retirer des favoris"
                } else {
                    "Ajouter aux favoris"
                },
                "Les favoris s'affichent dès l'ouverture",
                Do::Fav(k.clone()),
            ));
            let al = d.store.alias_of(k).map(|a| format!("Actuel : {a}"));
            v.push(row(
                ic::TAG,
                if al.is_some() {
                    "Changer l'alias"
                } else {
                    "Donner un alias"
                },
                al.as_deref()
                    .unwrap_or("Un mot court qui le met toujours en premier"),
                Do::AskAlias(k.clone(), it.title.clone()),
            ));
            if let Some(l) = k.strip_prefix("link:") {
                if d.store.engine != l
                    && launch::links(&d.store.links)
                        .iter()
                        .any(|x| x.key == l && x.url.contains("{q}"))
                {
                    v.push(row(
                        ic::MAGNIFYING_GLASS,
                        "Chercher avec lui par défaut",
                        "Pour « Chercher … » sous les résultats",
                        Do::Engine(l.into()),
                    ))
                }
                if let Some(x) = d.store.links.iter().find(|x| x.key == l) {
                    v.push(row(
                        ic::PENCIL_SIMPLE,
                        "Modifier",
                        &x.url,
                        Do::Fill(format!("lien {} {}", x.key, x.url)),
                    ));
                    v.push(row(
                        ic::TRASH,
                        "Supprimer ce lien",
                        "",
                        Do::DropLink(l.into()),
                    ));
                }
            }
            if let Some(x) = k
                .strip_prefix("text:")
                .and_then(|t| d.store.texts.iter().find(|x| x.key == t))
            {
                // Le champ n'a qu'une ligne : un texte plus long y perdrait ses retours.
                if !x.body.contains('\n') {
                    v.push(row(
                        ic::PENCIL_SIMPLE,
                        "Modifier",
                        "",
                        Do::Fill(format!("texte {} {}", x.key, x.body)),
                    ))
                }
                v.push(row(
                    ic::TRASH,
                    "Supprimer ce texte",
                    "",
                    Do::DropText(x.key.clone()),
                ));
            }
        }
        if let Some(p) = &it.reveal {
            v.push(row(
                ic::TRASH,
                "Mettre à la corbeille",
                "",
                act(Action::Trash(p.clone())),
            ))
        }
        v
    }
    fn sub_items(&self, cx: &Look) -> Vec<Item> {
        let (Some(s), q) = (&self.sub, self.pick.q.trim()) else {
            return vec![];
        };
        if let Some(id) = s.knob {
            let c = cx.s.get().cfg.clone();
            return knobs::all(&c)
                .iter()
                .filter(|k| k.id == id)
                .flat_map(|k| {
                    (0..k.ways.len())
                        .filter(|n| q.is_empty() || index::fuzzy(k.ways[*n].name, q).is_some())
                        .map(|n| Self::way_row(k, n, k.ways[n].name.into(), 0))
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        let Some(key) = &s.alias else {
            return s
                .list
                .iter()
                .filter(|i| q.is_empty() || index::fuzzy(&i.title, q).is_some())
                .cloned()
                .collect();
        };
        if let Some(body) = key.strip_prefix("clip:") {
            let a = index::fold(q).replace(char::is_whitespace, "-");
            return (!a.is_empty())
                .then(|| {
                    Item::new(
                        ic::QUOTES,
                        format!("Garder sous « {a} »"),
                        body.trim().to_owned(),
                        "Garder",
                        Do::NewText(launch::Snip {
                            key: a.clone(),
                            body: body.into(),
                        }),
                        0,
                    )
                })
                .into_iter()
                .collect();
        }
        let d = cx.s.get();
        let old = d.store.alias_of(key);
        if q.is_empty() {
            return old
                .map(|a| {
                    Item::new(
                        ic::TRASH,
                        format!("Retirer l'alias « {a} »"),
                        &s.title,
                        "",
                        Do::Alias(String::new(), key.clone()),
                        0,
                    )
                })
                .into_iter()
                .collect();
        }
        let a = index::fold(q);
        let taken = d.store.aliases.get(&a).filter(|k| *k != key).map_or_else(
            || s.title.clone(),
            |k| {
                format!(
                    "Remplace {}",
                    Self::resolve(cx, k, &d.store)
                        .map_or_else(|| "un ancien élément".into(), |i| i.title)
                )
            },
        );
        vec![Item::new(
            ic::TAG,
            format!("Taper « {a} » pour trouver {}", s.title),
            taken,
            "Garder",
            Do::Alias(a, key.clone()),
            0,
        )]
    }
    fn open_actions(&mut self, i: usize, cx: &mut Cx) {
        if self.sub.is_some() {
            return;
        }
        let Some(it) = self.items.get(i).cloned() else {
            return;
        };
        self.pick.sel = i as i32;
        // L'aide et les symboles n'ont rien de plus à offrir.
        if matches!(it.run, Do::Fill(_) | Do::StopTimer) && it.key.is_none() {
            return;
        }
        if !matches!(it.run, Do::Try(_)) && cx.s.get().store.know("actions") {
            cx.s.act(Action::Save)
        }
        cx.learn(Tip::Search);
        let v = Self::actions(&it, cx);
        self.enter(it.title, v, None);
    }
    /// Exécute un choix. `key` : ce qui a été choisi, à retenir pour cette frappe.
    fn perform(&mut self, run: Do, key: Option<String>, cx: &mut Cx) {
        let now = cx.clock;
        let s = cx.s.clone();
        if self.sub.is_none()
            && let Some(k) = &key
            && !matches!(
                run,
                Do::Fill(_) | Do::Forget | Do::Act(Action::Suspend | Action::Power(_))
            )
        {
            s.get().store.learn(&self.pick.q, k);
            s.act(Action::Save)
        }
        // Éteindre ou mettre en veille ne doit jamais remonter tout seul sous la touche Entrée.
        if let (Do::Act(Action::Copy(_)), Some(k)) = (&run, &key)
            && k.starts_with("sign:")
        {
            s.get().store.used(k);
            s.act(Action::Save)
        }
        if let Some(id) = Self::skill_of(&run, key.as_deref())
            && s.get().store.know(id)
        {
            s.act(Action::Save)
        }
        // Ce qui range la recherche elle-même la laisse ouverte.
        let msg = match &run {
            Do::Fill(q) => {
                self.fill(q.clone());
                return;
            }
            Do::Try(x) => {
                self.fill(x.ask.into());
                return;
            }
            // Le réglage prend effet sous les yeux et la liste reste : on enchaîne, ou on revient en arrière.
            Do::Knob(id) => {
                let k = {
                    let c = s.get().cfg.clone();
                    knobs::all(&c).into_iter().find(|k| k.id == *id)
                };
                match k {
                    Some(k) if k.sort == Mode::Flip => {
                        s.set(|c| knobs::apply(c, id, k.flipped()));
                        self.last = None
                    }
                    Some(k) => {
                        self.enter(k.title.into(), vec![], None);
                        if let Some(x) = &mut self.sub {
                            x.knob = Some(k.id)
                        }
                        self.pick.sel = k
                            .ways
                            .iter()
                            .position(|w| w.on)
                            .filter(|_| k.sort == Mode::One)
                            .unwrap_or(0) as i32;
                    }
                    None => {}
                }
                return;
            }
            Do::Way(id, n) => {
                s.set(|c| knobs::apply(c, id, *n));
                self.last = None;
                return;
            }
            Do::Known(id) => {
                s.get().store.know(id);
                "Je ne la proposerai plus".into()
            }
            Do::Tips(on) => {
                s.get().store.no_tips = !on;
                if *on {
                    "Propositions de retour"
                } else {
                    "Propositions masquées"
                }
                .into()
            }
            Do::StopTimer => {
                s.get().store.timer = None;
                "Minuteur arrêté".into()
            }
            Do::PickColor => {
                crate::color::pick(&s);
                cx.go(Open::None);
                return;
            }
            Do::Font(f) => {
                s.set(|c| c.font = f.clone());
                // Elle passe en tête de liste, et on reste dessus.
                (self.pick.sel, self.pick.scroll, self.last) = (0, 0, None);
                return;
            }
            Do::AskAlias(k, title) => {
                self.enter(title.clone(), vec![], Some(k.clone()));
                return;
            }
            Do::Alias(a, k) => {
                s.get().store.set_alias(a, k);
                if a.is_empty() {
                    "Alias retiré".to_owned()
                } else {
                    format!("« {a} » est prêt")
                }
            }
            Do::Fav(k) => if s.get().store.toggle_fav(k) {
                "Ajouté aux favoris"
            } else {
                "Retiré des favoris"
            }
            .into(),
            Do::Engine(k) => {
                s.get().store.engine = k.clone();
                "Moteur par défaut changé".into()
            }
            Do::DropLink(k) => {
                let mut d = s.get();
                d.store.links.retain(|l| l.key != *k);
                d.store.drop_key(&format!("link:{k}"));
                "Lien supprimé".into()
            }
            Do::DropText(k) => {
                let mut d = s.get();
                d.store.texts.retain(|x| x.key != *k);
                d.store.drop_key(&format!("text:{k}"));
                "Texte supprimé".into()
            }
            _ => String::new(),
        };
        if !msg.is_empty() {
            s.act(Action::Save);
            s.toast(msg);
            if !self.back_up() {
                self.last = None
            }
            return;
        }
        cx.go(Open::None);
        match run {
            Do::Act(a) => {
                let copied = matches!(a, Action::Copy(_));
                s.act(a);
                if copied {
                    s.toast("Copié, prêt à coller")
                }
            }
            Do::Many(v) => v.into_iter().for_each(|a| s.act(a)),
            Do::Intent(i) => cx.apply(i),
            Do::Go(o) => cx.go(o),
            Do::Key(c) => cx.key(c),
            Do::Pin(id) => cx.pin(&id),
            Do::Text(b) => {
                let clip = s
                    .get()
                    .clips
                    .front()
                    .and_then(|c| c.as_text())
                    .unwrap_or_default()
                    .to_owned();
                s.act(Action::Copy(launch::expand(&b, now, &clip)));
                s.toast("Copié, prêt à coller");
            }
            Do::NewLink(l) => {
                s.toast(if l.url.contains("{q}") {
                    format!("Tape « {} » puis ta recherche", l.key)
                } else {
                    format!("Tape « {} » pour l'ouvrir", l.key)
                });
                let mut d = s.get();
                d.store.links.retain(|x| x.key != l.key);
                d.store.links.push(l);
                s.act(Action::Save);
            }
            Do::NewText(x) => {
                s.toast(format!("Tape « {} » pour le recopier", x.key));
                let mut d = s.get();
                d.store.texts.retain(|y| y.key != x.key);
                d.store.texts.push(x);
                s.act(Action::Save);
            }
            Do::Stash(p) => {
                let new = {
                    let mut d = s.get();
                    let new = !d.store.stash.contains(&p);
                    if new {
                        d.store.stash.insert(0, p);
                        d.store.stash.truncate(STASH)
                    }
                    new
                };
                s.act(Action::Save);
                s.toast(if new {
                    "Gardé dans la réserve, au centre de la barre"
                } else {
                    "Déjà dans la réserve"
                })
            }
            Do::Forget => {
                {
                    let mut d = s.get();
                    d.store.picks.clear();
                    d.store.usage.clear();
                    d.store.recent.clear()
                }
                s.act(Action::Save);
                s.toast("La recherche repart de zéro")
            }
            _ => {}
        }
    }
    /// Trois pilules côte à côte. Toutes les quelques secondes, l'une laisse sa place à la suivante ; la souris dessus les arrête.
    fn sparks(&mut self, ui: &mut Ui, r: Rect, cx: &Look) -> Option<&'static launch::Spark> {
        let t = cx.t;
        let (all, from) = {
            let d = cx.s.get();
            (
                launch::sparks(&d.store.known),
                d.store.opens.saturating_sub(1) as usize,
            )
        };
        let still = pace().kind == Motion::Off
            || ui.input(|i| i.pointer.hover_pos().is_some_and(|m| r.contains(m)));
        let (sum, last) = &mut self.spun;
        if !still && *last > 0.0 {
            *sum += cx.now - *last
        }
        *last = cx.now;
        let sum = *sum;
        let (w, base) = ((r.width() - 12.0) / 3.0, ui.opacity());
        let (mut hit, mut wait) = (None, TURN);
        for i in 0..3 {
            // Chacune à son tour : jamais deux en même temps.
            let at = sum / TURN + i as f64 / 3.0;
            let (n, k) = (at as usize, (at.fract() * TURN / 0.4) as f32);
            let x = all[(from + i + 3 * n) % all.len()];
            wait = wait.min((1.0 - at.fract()) * TURN);
            let e = if n == 0 {
                1.0
            } else {
                1.0 - (1.0 - k.min(1.0)).powi(3)
            };
            if e < 1.0 {
                wait = 0.0
            }
            let mut c = Rect::from_min_size(
                pos2(r.left() + i as f32 * (w + 6.0), r.top()),
                vec2(w, r.height()),
            );
            let (resp, h) = tap(ui, &mut c, ("pilule", i));
            rr(
                ui.painter(),
                c,
                FULL,
                t.raised.gamma_multiply(0.45 + 0.55 * h),
            );
            ui.set_opacity(base * e);
            let p = ui.painter().with_clip_rect(c.intersect(ui.clip_rect()));
            let c = c.translate(vec2(0.0, 8.0 * (1.0 - e)));
            text(
                &p,
                pos2(c.left() + 15.0, c.center().y),
                Align2::CENTER_CENTER,
                x.glyph,
                icon(14.0),
                t.accent,
            );
            let mut job = text::LayoutJob::default();
            for (s, f, col) in [
                (x.before, regular(12.0), t.dim.lerp_to_gamma(t.text, h)),
                (x.ask, semi(12.0), t.text),
                (x.after, regular(12.0), t.dim.lerp_to_gamma(t.text, h)),
            ] {
                if !s.is_empty() {
                    job.append(
                        s,
                        if job.text.is_empty() { 0.0 } else { 4.0 },
                        TextFormat::simple(f, col),
                    )
                }
            }
            job.wrap = text::TextWrapping {
                max_width: w - 32.0,
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let g = p.layout_job(job);
            p.galley(
                pos2(c.left() + 26.0, c.center().y - g.size().y / 2.0),
                g,
                t.text,
            );
            ui.set_opacity(base);
            if resp.clicked() {
                hit = Some(x)
            }
        }
        if !still {
            ui.ctx().request_repaint_after_secs(wait as f32 + 0.01)
        }
        hit
    }
    /// Aperçu du fichier choisi : image ou début du texte, taille et date.
    fn details(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let Some(it) = self.items.get(self.pick.sel as usize).cloned() else {
            return;
        };
        let Some(path) = it.reveal else { return };
        if self.facts.as_ref().is_none_or(|f| f.0 != path) {
            let slot: Arc<std::sync::Mutex<Option<Facts>>> = Default::default();
            self.facts = Some((path.clone(), slot.clone()));
            let (ctx, p) = (ui.ctx().clone(), path.clone());
            spawn("apercu", move || {
                let f = Facts::read(&p);
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
                ctx.request_repaint()
            });
        }
        rr(ui.painter(), r, FULL, t.surface.gamma_multiply(0.6));
        let p = ui
            .painter()
            .with_clip_rect(r.shrink(12.0).intersect(ui.clip_rect()));
        let q = Rect::from_min_max(
            r.min + vec2(12.0, 12.0),
            pos2(r.right() - 12.0, r.bottom() - 84.0),
        );
        let guard = self
            .facts
            .as_ref()
            .map(|f| f.1.lock().unwrap_or_else(|e| e.into_inner()));
        let facts = guard.as_ref().and_then(|g| g.as_ref());
        if it.glyph == ic::FILE_IMAGE
            && let Some(x) = cx.img.get(&format!("grand:{}", path.display()), 512)
        {
            let s = x.resolution_vec2();
            cover(
                &p,
                Rect::from_center_size(q.center(), s * (q.width() / s.x).min(q.height() / s.y)),
                R_CTRL,
                &x,
                1.0,
            );
        } else if let Some(f) = facts.filter(|f| !f.head.is_empty()) {
            p.with_clip_rect(q.intersect(p.clip_rect())).text(
                q.min,
                Align2::LEFT_TOP,
                &f.head,
                regular(12.0),
                t.dim,
            );
        } else {
            text(
                &p,
                q.center(),
                Align2::CENTER_CENTER,
                it.glyph,
                icon_fill(56.0),
                t.accent.gamma_multiply(0.7),
            );
        }
        text_clip(
            &p,
            pos2(q.left(), r.bottom() - 62.0),
            Align2::LEFT_CENTER,
            &it.title,
            semi(13.0),
            t.text,
            q.width(),
        );
        for (i, l) in facts.map_or("", |f| &f.about).lines().enumerate() {
            text(
                &p,
                pos2(q.left(), r.bottom() - 40.0 + i as f32 * 18.0),
                Align2::LEFT_CENTER,
                l,
                regular(12.0),
                t.dim,
            );
        }
    }
}
/// Haut de la n-ième ligne visible, titres compris.
fn tops(items: &[Item], scroll: usize, row: usize) -> f32 {
    row as f32 * ROW
        + items
            .iter()
            .skip(scroll)
            .take(row + 1)
            .filter(|i| !i.head.is_empty())
            .count() as f32
            * TITLE
}
/// Les commandes : nom, autres mots pour la trouver, icône, effet.
fn commands() -> Vec<(&'static str, &'static str, &'static str, Do)> {
    let act = Do::Act;
    let mut v = vec![
        (
            "Verrouiller",
            "bloquer écran lock",
            ic::LOCK,
            act(Action::Lock),
        ),
        (
            "Mettre en veille",
            "dormir suspendre",
            ic::MOON,
            act(Action::Suspend),
        ),
        (
            "Capture d'écran",
            "screenshot image zone",
            ic::CAMERA,
            act(Action::Screenshot),
        ),
        (
            "Pipette couleur",
            "/couleur couleur pipette color hex rgb eyedropper",
            ic::EYEDROPPER,
            Do::PickColor,
        ),
        (
            "Changer de police",
            "/police typographie écriture font texte caractères",
            ic::TEXT_AA,
            Do::Fill("/police ".into()),
        ),
        (
            "Éclairage nocturne",
            "lumière bleue nuit",
            ic::MOON_STARS,
            act(Action::NightLight),
        ),
        (
            "Couper le son",
            "muet silence mute",
            ic::SPEAKER_X,
            act(Action::Mute),
        ),
        (
            "Couper le micro",
            "muet mute microphone",
            ic::MICROPHONE_SLASH,
            act(Action::MicMute),
        ),
        (
            "Lecture ou pause",
            "musique play",
            ic::PLAY,
            act(Action::Media("PlayPause")),
        ),
        (
            "Titre suivant",
            "musique next chanson",
            ic::SKIP_FORWARD,
            act(Action::Media("Next")),
        ),
        (
            "Titre précédent",
            "musique previous chanson",
            ic::SKIP_BACK,
            act(Action::Media("Previous")),
        ),
        (
            "Lanceur d'applications",
            "menu démarrer grille toutes les applications récents super windows launchpad",
            ic::SQUARES_FOUR,
            Do::Go(Open::Launcher),
        ),
        (
            "Presse-papiers",
            "copies historique collé",
            ic::CLIPBOARD_TEXT,
            Do::Go(Open::Clip),
        ),
        (
            "Agents IA",
            "claude codex antigravity quotas github builds pull request terminal",
            ic::SPARKLE,
            Do::Go(Open::Agents),
        ),
        (
            "Calendrier",
            "agenda rendez-vous",
            ic::CALENDAR_BLANK,
            Do::Go(Open::Calendar),
        ),
        (
            "Guide des raccourcis",
            "aide touches clavier",
            ic::INFO,
            Do::Go(Open::Guide),
        ),
        (
            "Widget Studio",
            "widgets îlots modulaires personnaliser édition barre",
            ic::SQUARES_FOUR,
            Do::Go(Open::Studio),
        ),
        (
            "Wi-Fi et réseau",
            "internet connexion",
            ic::WIFI_HIGH,
            act(Action::SystemSettings("wifi")),
        ),
        (
            "Téléphone",
            "partage envoyer recevoir fichier photo iphone android airdrop localsend kde connect",
            ic::DEVICE_MOBILE,
            Do::Go(Open::Phone),
        ),
        (
            "Réglages Bluetooth",
            "casque appareil",
            ic::BLUETOOTH,
            act(Action::SystemSettings("bluetooth")),
        ),
        (
            "Réglages du son",
            "audio sortie",
            ic::SPEAKER_HIGH,
            act(Action::SystemSettings("sound")),
        ),
        (
            "Réglages du système",
            "paramètres configuration",
            ic::GEAR,
            act(Action::SystemSettings("")),
        ),
        ("Changer de fenêtre", "basculer", ic::STACK, Do::Key('W')),
        (
            "Son par application",
            "volume mixeur",
            ic::SPEAKER_HIGH,
            Do::Key('S'),
        ),
        (
            "Musique et paroles",
            "lyrics chanson",
            ic::MUSIC_NOTES,
            Do::Key('M'),
        ),
        (
            "Codes de connexion",
            "2fa double authentification coffre otp totp mot de passe",
            ic::KEY,
            Do::Go(Open::Codes),
        ),
        ("Rester éveillé", "café veille", ic::COFFEE, Do::Key('Y')),
        (
            "Silence",
            "ne pas déranger notifications",
            ic::BELL_SLASH,
            Do::Key('Z'),
        ),
        (
            "Tout cacher",
            "plein écran barres",
            ic::EYE_SLASH,
            Do::Key('B'),
        ),
        (
            "Changer la disposition",
            "barre haut bas encoche",
            ic::LAYOUT,
            Do::Key('J'),
        ),
        ("Place nette", "bureau vide", ic::SPARKLE, Do::Key('Q')),
        (
            "Montrer les propositions",
            "suggestions astuces aide découvrir essayer",
            ic::SPARKLE,
            Do::Tips(true),
        ),
        (
            "Oublier les choix appris",
            "effacer historique recherche",
            ic::TRASH,
            Do::Forget,
        ),
    ];
    v.extend([
        (
            "Fenêtre à gauche",
            "ranger moitié",
            ic::ARROW_LEFT,
            act(Action::Kwin("Window Quick Tile Left")),
        ),
        (
            "Fenêtre à droite",
            "ranger moitié",
            ic::ARROW_RIGHT,
            act(Action::Kwin("Window Quick Tile Right")),
        ),
        (
            "Agrandir la fenêtre",
            "maximiser",
            ic::CORNERS_OUT,
            act(Action::Kwin("Window Maximize")),
        ),
        (
            "Réduire la fenêtre",
            "minimiser",
            ic::ARROW_DOWN,
            act(Action::Kwin("Window Minimize")),
        ),
        (
            "Afficher le bureau",
            "cacher fenêtres",
            ic::DESKTOP,
            act(Action::Kwin("Show Desktop")),
        ),
        (
            "Vue d'ensemble",
            "toutes les fenêtres",
            ic::SQUARES_FOUR,
            act(Action::Kwin("Overview")),
        ),
        (
            "Garder la fenêtre devant",
            "dessus épingler",
            ic::ARROW_LINE_UP,
            Do::Key('H'),
        ),
    ]);
    if cfg!(windows) {
        v.push((
            "Éteindre ou redémarrer",
            "arrêter shutdown reboot déconnexion session",
            ic::POWER,
            act(Action::Power("promptAll")),
        ))
    }
    if cfg!(target_os = "linux") {
        v.extend([
            (
                "Éteindre l'ordinateur",
                "arrêter shutdown",
                ic::POWER,
                act(Action::Power("promptShutDown")),
            ),
            (
                "Redémarrer",
                "reboot relancer",
                ic::ARROW_CLOCKWISE,
                act(Action::Power("promptReboot")),
            ),
            (
                "Fermer la session",
                "déconnexion logout",
                ic::SIGN_OUT,
                act(Action::Power("promptLogout")),
            ),
            (
                "Bureaux virtuels",
                "supprimer bureau gérer espaces nouveau",
                ic::DESKTOP,
                Do::Go(Open::Desks),
            ),
            (
                "Tout réunir sur ce bureau",
                "supprimer bureaux virtuels ramener fenêtres",
                ic::STACK,
                act(Action::DeskGather),
            ),
            ("Pipette", "couleur écran", ic::EYEDROPPER, Do::Key('G')),
        ]);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    struct Bench {
        ctx: Context,
        sh: Shell,
        rx: Receiver<Action>,
        t: f64,
    }
    impl Bench {
        fn new() -> Bench {
            let s = Shared::demo();
            let (tx, rx) = channel();
            *s.tx.lock().unwrap() = Some(tx);
            let app = |id: &str, name: &str| App {
                id: id.into(),
                name: name.into(),
                hint: String::new(),
                exec: id.into(),
                icon: String::new(),
                class: String::new(),
                terminal: false,
                acts: vec![],
            };
            {
                let mut d = s.get();
                // Ni guide de bienvenue, ni parcours du disque pendant l'essai.
                (d.cfg.welcomed, d.cfg.hints, d.index_at) = (true, false, Some(Instant::now()));
                d.apps = Arc::new(vec![app("firefox", "Firefox"), app("files", "Filelight")]);
                d.clips.push_front("https://example.org/a".into());
            }
            let ctx = Context::default();
            let mut b = Bench {
                sh: Shell::new(&ctx, s),
                ctx,
                rx,
                t: 0.0,
            };
            b.open();
            b
        }
        fn frame(&mut self, mut events: Vec<egui::Event>) {
            self.t += 1.0 / 60.0;
            let modifiers = events
                .iter()
                .find_map(|e| {
                    if let egui::Event::Key { modifiers, .. } = e {
                        Some(*modifiers)
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                time: Some(self.t),
                focused: true,
                events,
                ..Default::default()
            };
            let (sh, ctx) = (&mut self.sh, self.ctx.clone());
            let mut o = ctx.run_ui(raw, |ui| sh.ui(ui));
            o.textures_delta.clear(); // rien ne peint : les textures sont rendues sans être envoyées
        }
        fn open(&mut self) {
            self.sh.set_open(Open::Search);
            for _ in 0..40 {
                self.frame(vec![])
            }
        }
        fn write(&mut self, s: &str) {
            self.frame(vec![egui::Event::Text(s.into())]);
            self.frame(vec![])
        }
        fn key(&mut self, key: Key, modifiers: Modifiers) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.frame(vec![])
        }
        fn enter(&mut self) {
            self.key(Key::Enter, Modifiers::NONE)
        }
        fn first(&self) -> String {
            self.sh
                .pieces
                .search
                .items
                .first()
                .map_or(String::new(), |i| i.title.clone())
        }
        /// Les actions demandées, sans les enregistrements.
        fn asked(&self) -> Vec<String> {
            self.rx
                .try_iter()
                .filter(|a| !matches!(a, Action::Save))
                .map(|a| format!("{a:?}"))
                .collect()
        }
    }

    #[test]
    fn alias_puis_favori_au_clavier() {
        let mut b = Bench::new();
        b.write("firef");
        assert_eq!(b.first(), "Firefox");
        b.key(Key::K, Modifiers::CTRL);
        assert_eq!(
            (b.first(), b.sh.pieces.search.pick.q.as_str()),
            ("Ouvrir".into(), "")
        );
        b.write("alias");
        b.enter();
        b.write("nav");
        b.enter();
        // Retour à la frappe d'avant, l'alias gardé.
        assert_eq!(b.sh.pieces.search.pick.q, "firef");
        assert_eq!(b.sh.s.get().store.alias_of("app:firefox"), Some("nav"));
        b.key(Key::K, Modifiers::CTRL);
        b.write("favoris");
        b.enter();
        assert!(b.asked().is_empty(), "rien ne doit s'être lancé");
        // Échap quitte les actions, puis la recherche.
        b.key(Key::K, Modifiers::CTRL);
        b.key(Key::Escape, Modifiers::NONE);
        assert!(b.sh.open == Open::Search && b.sh.pieces.search.sub.is_none());
        b.key(Key::Escape, Modifiers::NONE);
        assert!(b.sh.open == Open::None);
        b.open();
        assert_eq!(
            (
                b.first(),
                b.sh.pieces.search.items[0].tag,
                b.sh.pieces.search.items[1].title.as_str()
            ),
            ("Firefox".into(), "Favori", "Ouvrir le lien copié")
        );
        b.write("nav");
        assert_eq!(b.first(), "Firefox");
        b.enter();
        assert!(b.asked()[0].starts_with("Launch"));
    }
    #[test]
    fn web_textes_et_aide() {
        let mut b = Bench::new();
        b.write("yt lo fi 20h");
        b.enter();
        assert_eq!(
            b.asked(),
            [r#"Url("https://www.youtube.com/results?search_query=lo%20fi%2020h")"#]
        );
        b.open();
        b.write("texte adr 12 rue des Lilas");
        b.enter();
        b.open();
        b.write("adr");
        b.enter();
        assert_eq!(b.asked(), [r#"Copy("12 rue des Lilas")"#]);
        // Sans autre réponse, le web ; l'exemple choisi dans l'aide se place dans le champ.
        b.open();
        b.write("zzqx");
        assert_eq!(
            (b.sh.pieces.search.items.len(), b.first()),
            (1, "Chercher « zzqx »".into())
        );
        b.sh.set_open(Open::None);
        b.open();
        b.write("?calc");
        b.enter();
        assert_eq!(b.sh.pieces.search.pick.q, "18% de 240");
        b.write("0");
        assert_eq!(
            (b.sh.pieces.search.pick.q.as_str(), b.first().as_str()),
            ("18% de 2400", "432")
        );
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn commande_de_terminal_intacte() {
        let mut b = Bench::new();
        let c = r#"echo "a  b" 50% $HOME \n 'c'"#;
        b.write(&format!("> {c}"));
        let Do::Act(Action::Launch(a)) = b.sh.pieces.search.items[0].run.clone() else {
            panic!()
        };
        let v = crate::sys::split_exec(&a.exec);
        assert_eq!(
            (v.len(), v[2].as_str()),
            (3, format!("{c}\nexec \"${{SHELL:-sh}}\"").as_str())
        );
    }
    #[test]
    fn accueil_qui_apprend() {
        let mut b = Bench::new();
        let titles = |b: &Bench| {
            b.sh.pieces
                .search
                .items
                .iter()
                .map(|i| i.title.clone())
                .collect::<Vec<_>>()
        };
        // Rien d'utilisé : les outils, et trois pilules à essayer au-dessus.
        assert!(titles(&b).len() < MAX && titles(&b)[0] == "Fichiers" && b.sh.pieces.search.chips);
        let clic = |b: &mut Bench, i: f32| {
            let r = b.sh.seen(Slot::Pill);
            let m = pos2(r.left() + 60.0 + i * 220.0, r.top() + HEAD + 15.0);
            for pressed in [true, false] {
                b.frame(vec![
                    egui::Event::PointerMoved(m),
                    egui::Event::PointerButton {
                        pos: m,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ])
            }
            b.frame(vec![]);
        };
        clic(&mut b, 0.0);
        assert_eq!(
            (
                b.sh.pieces.search.pick.q.as_str(),
                b.first().as_str(),
                b.sh.pieces.search.chips
            ),
            ("= 245 * 19%", "46,55", false)
        );
        assert!(b.asked().is_empty(), "essayer montre, sans rien lancer");
        b.enter();
        assert!(b.sh.s.get().store.known.iter().any(|k| k == "calc"));
        // Chacune passe à son tour, sauf sous la souris ou une fois masquées.
        b.sh.set_open(Open::None);
        b.open();
        for _ in 0..(TURN * 60.0) as usize {
            b.frame(vec![egui::Event::PointerMoved(pos2(5.0, 890.0))])
        }
        assert!(b.sh.pieces.search.spun.0 > TURN * 0.9);
        let r = b.sh.seen(Slot::Pill);
        b.frame(vec![egui::Event::PointerMoved(pos2(
            r.center().x,
            r.top() + HEAD + 15.0,
        ))]);
        let was = b.sh.pieces.search.spun.0;
        for _ in 0..60 {
            b.frame(vec![])
        }
        assert!(b.sh.pieces.search.spun.0 - was < 0.05);
        b.sh.s.get().apps = Arc::new(vec![App {
            name: "Google Chrome".into(),
            ..b.sh.v.apps[0].clone()
        }]);
        b.write("google chrome");
        assert_eq!(
            (b.first(), b.sh.pieces.search.items[1].tag),
            ("Google Chrome".into(), "Web")
        );
        // Le cours connu répond ; sans lui, la recherche le dit.
        b.sh.set_open(Open::None);
        b.open();
        b.write("50 € en USD");
        assert_eq!(b.first(), "Je cherche le cours du jour…");
        {
            let mut d = b.sh.s.get();
            d.rates.per.insert("USD".into(), 1.07);
            d.rates.rev += 1;
        }
        b.frame(vec![]);
        assert_eq!(b.first(), "53,50 USD");
        b.sh.set_open(Open::None);
        b.open();
        // Un mot de tous les jours mène à la possibilité.
        b.write("pomodoro");
        assert_eq!(b.first(), "Se concentrer 25 minutes");
        // On peut tout masquer, puis tout retrouver.
        b.key(Key::K, Modifiers::CTRL);
        b.write("masquer");
        b.enter();
        assert!(b.sh.s.get().store.no_tips);
        b.sh.set_open(Open::None);
        b.open();
        assert!(!b.sh.pieces.search.chips);
        b.write("montrer les prop");
        b.enter();
        assert!(!b.sh.s.get().store.no_tips);
    }
    #[test]
    fn copies_et_emojis() {
        let mut b = Bench::new();
        b.write(":coeur rouge");
        b.enter();
        assert_eq!(b.asked(), [r#"Copy("❤\u{fe0f}")"#]);
        b.open();
        b.write(":");
        assert_eq!(b.sh.pieces.search.items[0].key.as_deref(), Some("sign:❤️"));
        // Une copie se retrouve par son contenu et se garde sous un nom.
        b.sh.set_open(Open::None);
        b.open();
        b.write("example");
        let i =
            b.sh.pieces
                .search
                .items
                .iter()
                .position(|i| i.tag == "Copie")
                .unwrap();
        for _ in 0..i {
            b.key(Key::ArrowDown, Modifiers::NONE)
        }
        b.key(Key::K, Modifiers::CTRL);
        b.write("garder");
        b.enter();
        b.write("Mon site");
        b.enter();
        let d = b.sh.s.get();
        assert_eq!(
            (
                d.store.texts[0].key.as_str(),
                d.store.texts[0].body.as_str()
            ),
            ("mon-site", "https://example.org/a")
        );
        assert!(d.store.picks.values().all(|k| !k.contains("example")));
    }
    #[test]
    fn apprend_les_choix() {
        let mut b = Bench::new();
        b.write("fi");
        let i =
            b.sh.pieces
                .search
                .items
                .iter()
                .position(|i| i.title == "Filelight")
                .unwrap();
        assert!(i > 0);
        for _ in 0..i {
            b.key(Key::ArrowDown, Modifiers::NONE)
        }
        b.enter();
        b.open();
        b.write("fi");
        assert_eq!(b.first(), "Filelight");
    }
}
