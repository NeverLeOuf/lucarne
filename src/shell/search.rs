//! La recherche, sous deux visages. Alt+Espace ouvre dans l'encoche une palette où l'on tape : actions, calculs, réglages.
//! Meta ouvre depuis la barre la grille des applications. Une fois qu'on tape, les deux répondent à tout.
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

const FILTERS: f32 = 36.0; // la ligne de filtres, là dès qu'on tape
const FOOT: f32 = 46.0; // pied : filet, touches, actions
const MAX: usize = 9;
/// Ce qu'une image peut attendre les fichiers sans que l'œil le voie.
const HASTE: Duration = Duration::from_millis(if cfg!(test) { 2000 } else { 3 });
pub(super) const TITLE: f32 = 26.0; // titre d'un groupe
pub(super) const DIGITS: [Key; 9] = [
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
    Day,
    Many(Vec<Action>),
    Key(char),    // une fonction du guide
    Fill(String), // complète la frappe
    Pin(String),
    Stash(std::path::PathBuf),
    Forget,
    Knob(&'static str),
    Way(&'static str, usize), // un réglage de la barre, et une de ses valeurs
    Try(&'static launch::Skill),
    StopTimer,
    Shelf(PathBuf), // la dernière capture, à retoucher
    PickColor,
    Rates,         // redemande les cours du jour
    Read(PathBuf), // le texte d'une image, lu à part
    Code(String),  // un code du coffre, collé sans passer par l'historique
    Note(String),  // le texte surligné, gardé en note
}
/// `key` désigne l'élément dans la mémoire des choix.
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
    copy_img: Option<PathBuf>,
    key: Option<String>,
    win: Option<String>,
    head: &'static str,
    on: Option<(Mode, bool)>,
    hold: Vec<PathBuf>, // à tirer vers l'application en dessous
}
impl Item {
    /// A-t-il d'autres actions que la sienne ? L'aide, elle, n'a rien de plus à offrir.
    fn more(&self) -> bool {
        self.key.is_some()
            || !matches!(
                self.run,
                Do::Fill(_)
                    | Do::StopTimer
                    | Do::Try(_)
                    | Do::Rates
                    | Do::Code(_)
                    | Do::Note(_)
                    | Do::Act(Action::Pace(_))
            )
    }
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
            copy_img: None,
            key: None,
            win: None,
            head: "",
            on: None,
            hold: Vec::new(),
        }
    }
    fn key(mut self, k: impl Into<String>) -> Item {
        self.key = Some(k.into());
        self
    }
}
/// Second niveau : les actions d'un résultat, ou les valeurs d'un réglage. La frappe d'avant attend.
struct Sub {
    title: String,
    list: Vec<Item>,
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
            .ok()
            .and_then(crate::state::dated)
            .map(|t| format!("Modifié le {}", t.format("%d/%m/%Y à %H:%M")))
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
    last: Option<(String, Kind, [usize; 5])>, // frappe, filtre, et ce qui a servi à répondre
    hits: Vec<index::Hit>,                 // fichiers trouvés, ajoutés au reste dès qu'ils arrivent
    kind: Kind,
    items: Vec<Item>,
    sub: Option<Sub>,
    pub dock: bool, // appelée depuis la barre : elle en sort
    pub grid: grid::Grid,
    tune: bool,  // « / » : les actions et les réglages
    tall: usize, // palette : le plus de lignes montrées depuis qu'on tape
    rank: f32,
    turn: f64,
    from: f32, // filtre en place, depuis quand, et de quel côté il vient
    facts: Option<(PathBuf, Arc<std::sync::Mutex<Option<Facts>>>)>,
    shown: Vec<(usize, Rect)>, // lignes visibles, pour que l'image naisse de la bonne
}
impl Search {
    /// Le lanceur garde sa taille, grille ou réponses. La palette, compacte au repos, ne fait que grandir pendant qu'on tape.
    fn height(&self, cx: &Look) -> f32 {
        if !self.dock && self.sub.is_none() {
            let n = self.items.len().min(self.rows());
            let n = if self.rest() {
                n
            } else {
                n.max(self.tall).max(2)
            };
            let h = HEAD + self.filters() + n as f32 * ROW + self.heads() as f32 * TITLE + FOOT;
            return h.min(cx.high.min(HEIGHT) - cx.band - 24.0);
        }
        let fix = HEAD + FILTERS + MAX as f32 * ROW + FOOT;
        let need = HEAD
            + self.filters()
            + self.items.len().min(self.rows()) as f32 * ROW
            + self.heads() as f32 * TITLE
            + FOOT;
        fix.max(need).min(cx.high.min(HEIGHT) - cx.band - 24.0)
    }
    /// Rien de tapé, rien de filtré.
    fn blank(&self) -> bool {
        self.pick.q.trim().is_empty() && self.sub.is_none() && self.kind == Kind::All
    }
    /// Le lanceur au repos : la grille.
    fn home(&self) -> bool {
        self.dock && self.blank()
    }
    /// La palette au repos : de quoi commencer à taper.
    fn rest(&self) -> bool {
        !self.dock && self.blank()
    }
    /// L'aide : ses lignes ne sont pas des fichiers, rien à y filtrer.
    fn guide(&self) -> bool {
        self.kind == Kind::All && self.pick.q.trim_start().starts_with('?')
    }
    fn filters(&self) -> f32 {
        if self.rest() || (self.guide() && self.sub.is_none()) {
            0.0
        } else {
            FILTERS
        }
    }
    /// Ce que la palette propose avant la première lettre : les dernières actions, puis ce qui se tape.
    fn start(store: &Store, cx: &Look) -> Vec<Item> {
        const FIRST: [&str; 3] = [
            "cmd:Capture d'écran",
            "cmd:Presse-papiers",
            "cmd:Couper le son",
        ];
        let c = cx.s.get().cfg.clone();
        let (all, knobs) = (commands(), knobs::all(&c));
        let of = |k: &str| {
            let (sort, id) = k.split_once(':')?;
            match sort {
                "cmd" => all
                    .iter()
                    .find(|c| c.0 == id)
                    .map(|c| Item::new(c.2, c.0, "", "", c.3.clone(), 0).key(k)),
                "knob" => knobs
                    .iter()
                    .find(|k| k.id == id)
                    .map(|k| Self::knob_row(k, 0)),
                _ => TOOLS
                    .iter()
                    .find(|t| t.0 == id)
                    .map(|t| Self::tool_row(t, 0)),
            }
        };
        let mut v = Self::now(cx);
        let mut recent: Vec<Item> = store.did.iter().filter_map(|k| of(k)).take(3).collect();
        let mine = !recent.is_empty();
        if !mine {
            recent.extend(FIRST.iter().filter_map(|k| of(k)))
        }
        if let Some(i) = recent.first_mut() {
            i.head = if mine {
                "Récemment"
            } else {
                "À portée de main"
            }
        }
        v.extend(recent);
        let n = v.len();
        v.extend(
            [
                (
                    ic::CALCULATOR,
                    "Calculer et convertir",
                    "18 % de 240, 5 km en miles, 50 USD",
                    "Essayer",
                    "18% de 240",
                ),
                (
                    ic::TIMER,
                    "Minuteur, rendez-vous, tâche",
                    "minuteur 10 min, dentiste mardi 14h",
                    "Essayer",
                    "minuteur 10 min",
                ),
                (ic::SLIDERS_HORIZONTAL, "Actions et réglages", "", "/", "/"),
                (ic::SPARKLE, "Tout ce que Lucarne sait faire", "", "?", "?"),
            ]
            .map(|(g, what, how, tag, q)| Item::new(g, what, how, tag, Do::Fill(q.into()), 0)),
        );
        v[n].head = "Tape directement";
        v
    }
    /// Ce qui se passe maintenant, avant la première lettre. Au plus trois lignes, sans lire le disque.
    fn now(cx: &Look) -> Vec<Item> {
        let mut v = Vec::new();
        if let Some(i) = Self::selection(cx) {
            v.push(i);
        }
        if let Some(who) = cx.v.st.mic_by.iter().find(|n| *n != "pipewire") {
            v.push(Item::new(
                ic::MICROPHONE_SLASH,
                format!("Couper le micro de {who}"),
                "Le micro est en service",
                "Couper",
                Do::Act(Action::MicMute),
                0,
            ));
        } else if !cx.v.st.mic_by.is_empty() {
            v.push(Item::new(
                ic::MICROPHONE_SLASH,
                "Couper le micro",
                "Le micro est en service",
                "Couper",
                Do::Act(Action::MicMute),
                0,
            ));
        } else if let Some((e, url)) = cx.v.join_soon(cx.clock) {
            v.push(Item::new(
                ic::VIDEO_CAMERA,
                "Rejoindre",
                e.title.clone(),
                "Ouvrir",
                Do::Act(Action::Url(url.to_owned())),
                0,
            ));
        } else if cx.v.timer.is_some() {
            v.push(Item::new(
                ic::TIMER,
                "Arrêter le minuteur",
                "",
                "Arrêter",
                Do::StopTimer,
                0,
            ));
        }
        v.extend(Self::page_codes(cx));
        if let Some(g) = cx.v.got.as_ref().filter(|g| g.held()) {
            let mut i = Item::new(
                ic::DOWNLOAD_SIMPLE,
                g.name(),
                if g.files.len() == 1 {
                    "Dans ta main"
                } else {
                    "Dans ta main, à tirer"
                },
                "Copier",
                Do::Act(Action::CopyFiles(g.files.clone())),
                0,
            );
            if let Some(p) = g.image() {
                i.tex = format!("file:{}", p.display());
            }
            i.hold = g.files.clone();
            v.push(i);
        }
        let clip = cx.s.get().clips.front().cloned();
        if let Some(ClipEntry::Image { path, w, h }) = clip
            && crate::pin::supported(&path)
            && !v.iter().any(|i| i.hold.iter().any(|p| p == &path))
        {
            let mut i = Item::new(
                ic::IMAGE,
                "Image copiée",
                format!("{w} × {h}"),
                "Épingler",
                Do::Act(Action::Pin(path.clone())),
                0,
            );
            i.tex = format!("file:{}", path.display());
            i.copy_img = Some(path.clone());
            i.hold = vec![path];
            v.push(i);
        }
        v.truncate(3);
        if let Some(i) = v.first_mut() {
            i.head = "Maintenant";
        }
        v
    }
    /// Texte surligné, s'il dit autre chose que la dernière copie.
    fn selection(cx: &Look) -> Option<Item> {
        let t = {
            let d = cx.s.get();
            let t = d.picked.as_deref()?.trim().to_owned();
            if t.is_empty() || t.len() > 2000 {
                return None;
            }
            let last = d.clips.front().and_then(|c| c.as_text()).unwrap_or("");
            if t == last.trim() {
                return None;
            }
            t
        };
        if let Some((n, from, to)) = query::money(&t) {
            crate::services::rates(cx.s);
            let r = cx.s.get().rates.clone();
            return Some(match r.convert(n, from, to) {
                Some(x) => Item::new(
                    ic::CURRENCY_EUR,
                    query::cash(x, to),
                    query::cash(n, from),
                    "Copier",
                    Do::Intent(Intent::Value(query::cash(x, to))),
                    0,
                ),
                None => Item::new(
                    ic::CURRENCY_EUR,
                    "Je cherche le cours du jour…",
                    format!("{} en {to}", query::cash(n, from)),
                    "",
                    Do::Rates,
                    0,
                ),
            });
        }
        if let Some(m) = crate::meant::read(&t, cx.clock) {
            let (title, sub) = m.face(cx.clock);
            let run = match &m {
                crate::meant::Meant::Agenda(p) => Do::Intent(Intent::Event {
                    title: p.title.clone(),
                    at: p.at,
                    end: p.end,
                }),
                crate::meant::Meant::Color { rgb, .. } => Do::Act(Action::Copy(rgb.clone())),
                other => Do::Act(Action::Url(other.url().unwrap_or_default())),
            };
            return Some(Item::new(m.glyph(), title, sub, m.act(), run, 0));
        }
        Some(Item::new(
            ic::PENCIL_SIMPLE,
            Self::short_pick(&t),
            "Texte surligné",
            "En faire une note",
            Do::Note(t.to_owned()),
            0,
        ))
    }
    fn short_pick(t: &str) -> String {
        let line = t.lines().next().unwrap_or(t).trim();
        let n = line.chars().count();
        if n <= 42 {
            line.to_owned()
        } else {
            format!("{}…", line.chars().take(41).collect::<String>())
        }
    }
    /// La page devant demande peut-être un code. Seulement quand on ouvre Alt+Espace, jamais dans l'encoche.
    fn page_codes(cx: &Look) -> Vec<Item> {
        match &cx.v.wanted {
            crate::vault::Wanted::One(id) => {
                cx.v.vault
                    .get(id)
                    .map(|a| Self::code_row(a, cx.v.veil, 0))
                    .into_iter()
                    .collect()
            }
            crate::vault::Wanted::Many(site) if !site.is_empty() => {
                cx.v.vault
                    .list
                    .iter()
                    .filter(|a| a.site == *site)
                    .map(|a| Self::code_row(a, cx.v.veil, 0))
                    .collect()
            }
            _ => vec![],
        }
    }
    fn code_row(a: &crate::vault::Account, veil: bool, score: i32) -> Item {
        let code = crate::vault::spaced(&a.code(crate::vault::now() as u64));
        let shown = if veil {
            "Masqué pendant le partage".into()
        } else {
            code
        };
        let sub = if a.login.is_empty() {
            shown
        } else {
            format!("{} · {shown}", a.login)
        };
        Item::new(
            ic::KEY,
            a.site.clone(),
            sub,
            if veil { "Copier" } else { "Coller" },
            Do::Code(a.id.clone()),
            score,
        )
        .key(format!("code:{}", a.id))
    }
    /// Nom exact d'une application : elle passe devant, même si un code 2FA porte le même nom.
    /// Une fenêtre déjà ouverte de cette application passe avant de la relancer.
    fn prefer_app(q: &str, v: &mut Vec<Item>, cx: &Look) {
        let f = index::fold(q.trim());
        if f.is_empty() {
            return;
        }
        let app = cx.v.apps.iter().find(|a| {
            index::fold(&a.name) == f
                || index::fold(&a.id) == f
                || a.id.rsplit('.').next().is_some_and(|s| index::fold(s) == f)
        });
        let window_of = |it: &Item, id: &str| {
            it.win.as_ref().is_some_and(|wid| {
                cx.v.windows.iter().any(|w| {
                    w.id == *wid && find_app(&cx.v.apps, &w.app).is_some_and(|x| x.id == id)
                })
            })
        };
        let at = if let Some(a) = app {
            v.iter().position(|i| window_of(i, &a.id)).or_else(|| {
                v.iter()
                    .position(|i| i.pin.as_deref() == Some(a.id.as_str()))
            })
        } else {
            v.iter()
                .position(|i| i.win.is_some() && index::fold(&i.title) == f)
        };
        if let Some(i) = at.filter(|i| *i > 0) {
            let it = v.remove(i);
            v.insert(0, it);
        }
        // Alt+2 colle le code, une fois l'application (ou sa fenêtre) en tête.
        let headed = v.first().is_some_and(|it| {
            app.is_some_and(|a| it.pin.as_deref() == Some(a.id.as_str()) || window_of(it, &a.id))
                || (it.win.is_some() && index::fold(&it.title) == f)
        });
        if headed
            && let Some(i) = v
                .iter()
                .position(|it| matches!(it.run, Do::Code(_)) && index::fold(&it.title) == f)
                .filter(|i| *i > 1)
        {
            let it = v.remove(i);
            v.insert(1, it);
        }
    }
    /// La phrase courte reste en tête, sans une seconde ligne qui dit la même chose.
    fn prefer_plain(q: &str, v: &mut Vec<Item>) {
        if launch::plain(q).is_none() {
            return;
        }
        if let Some(i) = v
            .iter()
            .position(|it| it.key.as_deref().is_some_and(|k| k.starts_with("say:")))
            .filter(|i| *i > 0)
        {
            let it = v.remove(i);
            v.insert(0, it);
        }
        if let Some(title) = v.first().map(|i| i.title.clone()) {
            let mut first = true;
            v.retain(|it| {
                if it.title != title {
                    return true;
                }
                let keep = first;
                first = false;
                keep
            });
        }
    }
    /// La ligne d'état reste en tête, même après qu'on a déjà choisi un profil.
    fn prefer_energy(q: &str, v: &mut Vec<Item>) {
        if !Self::asks_energy(q) {
            return;
        }
        if let Some(i) = v
            .iter()
            .position(|it| it.title.starts_with("Énergie : "))
            .filter(|i| *i > 0)
        {
            let it = v.remove(i);
            v.insert(0, it);
        }
    }
    fn asks_energy(q: &str) -> bool {
        let f = index::fold(q.trim());
        f.len() >= 4 && ("energie".starts_with(&f) || "alimentation".starts_with(&f))
    }
    /// Phrase courte : Entrée lance l'action déjà connue, sans mot-clé imposé.
    fn plain_rows(cx: &Look, q: &str) -> Vec<Item> {
        let Some(p) = launch::plain(q) else {
            return vec![];
        };
        let row = |glyph, title: &str, sub: &str, tag: &'static str, run, key: &str| {
            Item::new(glyph, title, sub, tag, run, 13_000).key(key)
        };
        match p {
            launch::Plain::Mic => vec![row(
                ic::MICROPHONE_SLASH,
                "Couper le micro",
                "",
                "Couper",
                Do::Act(Action::MicMute),
                "say:micro",
            )],
            launch::Plain::Perf if cfg!(target_os = "linux") => vec![row(
                ic::GAUGE,
                "Performance",
                "Mode jeu",
                "Changer",
                Do::Act(Action::Pace(crate::state::Pace::Perf)),
                "say:perf",
            )],
            launch::Plain::Perf => vec![],
            launch::Plain::Shot => {
                if let Some(g) =
                    cx.v.got
                        .as_ref()
                        .filter(|g| g.held() && g.act == crate::grab::Do::Edit)
                    && let Some(f) = g.files.first()
                {
                    vec![row(
                        ic::CAMERA,
                        "Dernière capture",
                        "Dans ta main",
                        "Retoucher",
                        Do::Shelf(f.clone()),
                        "say:capture",
                    )]
                } else {
                    vec![row(
                        ic::CAMERA,
                        "Capture d'écran",
                        "",
                        "Capturer",
                        Do::Act(Action::Screenshot),
                        "say:capture",
                    )]
                }
            }
            launch::Plain::Remind(rest) => {
                let now = cx.clock;
                match query::parse(&rest, now) {
                    Some(Intent::Event { title, at, end }) => {
                        let when = crate::agendas::when(at, end, now);
                        vec![row(
                            ic::CALENDAR_PLUS,
                            &title.clone(),
                            &when,
                            "Ajouter",
                            Do::Intent(Intent::Event { title, at, end }),
                            "say:rappel",
                        )]
                    }
                    _ => vec![row(
                        ic::CHECK_CIRCLE,
                        &rest.clone(),
                        "Nouvelle tâche",
                        "Ajouter",
                        Do::Intent(Intent::Todo(rest)),
                        "say:rappel",
                    )],
                }
            }
        }
    }
    /// « alimentation » ou « énergie » : le profil en cours, et de quoi en changer.
    fn energy_rows(cx: &Look, q: &str) -> Vec<Item> {
        if !Self::asks_energy(q) {
            return vec![];
        }
        let Some(now) = cx.v.st.pace else {
            let why = if cfg!(windows) {
                "Les profils d'énergie se changent sous Linux"
            } else {
                "Le profil n'est pas encore connu"
            };
            return vec![Item::new(
                ic::GAUGE,
                "Énergie indisponible",
                why,
                "",
                Do::Fill("énergie".into()),
                12_000,
            )];
        };
        let row =
            |title: String, sub: &str, tag: &'static str, pace: crate::state::Pace, score: i32| {
                let mut i = Item::new(
                    ic::GAUGE,
                    title,
                    sub,
                    tag,
                    Do::Act(Action::Pace(pace)),
                    score,
                );
                i.on = Some((Mode::One, pace == now));
                i
            };
        let mut v = vec![row(
            format!("Énergie : {}", now.said()),
            "Entrée passe au suivant",
            "Changer",
            now.next(),
            12_000,
        )];
        for p in [
            crate::state::Pace::Balance,
            crate::state::Pace::Perf,
            crate::state::Pace::Eco,
        ] {
            v.push(row(
                p.said().into(),
                "",
                if p == now { "En cours" } else { "Choisir" },
                p,
                11_900,
            ));
        }
        v
    }
    /// « 2fa » montre tous les codes. Le nom d'un site montre le sien.
    fn asked_codes(cx: &Look, q: &str) -> Vec<Item> {
        let fold = index::fold(q.trim());
        let all = matches!(fold.as_str(), "2fa" | "otp" | "totp" | "codes");
        let vault = &cx.v.vault;
        if all {
            match vault.state {
                crate::vault::State::Ready if vault.list.is_empty() => {
                    return vec![Item::new(
                        ic::KEY,
                        "Aucun code pour l'instant",
                        "Ajoute-en un depuis « Codes de connexion »",
                        "",
                        Do::Go(Open::Codes),
                        11_000,
                    )];
                }
                crate::vault::State::Locked | crate::vault::State::Bad(_) => {
                    return vec![Item::new(
                        ic::KEY,
                        "Le trousseau est fermé",
                        "Entrée pour l'ouvrir",
                        "",
                        Do::Go(Open::Codes),
                        11_000,
                    )];
                }
                crate::vault::State::Unread | crate::vault::State::Opening => {
                    return vec![Item::new(
                        ic::KEY,
                        "Ouverture du trousseau…",
                        "",
                        "",
                        Do::Go(Open::Codes),
                        11_000,
                    )];
                }
                _ => {}
            }
        }
        vault
            .list
            .iter()
            .filter(|a| all || launch::command(&a.site, &a.login, q).is_some())
            .map(|a| Self::code_row(a, cx.v.veil, if all { 11_000 } else { 8_000 }))
            .collect()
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
    fn enter(&mut self, title: String, list: Vec<Item>) {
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

pub(super) const TOOLS: [(&str, &str, &str, &str); 2] = [
    (
        "tasks",
        "Moniteur",
        "Ce qui tourne et ce qui ralentit",
        ic::GAUGE,
    ),
    (
        "settings",
        "Réglages de Lucarne",
        "Barre, couleurs, agendas",
        ic::SLIDERS_HORIZONTAL,
    ),
];

impl Panel for Search {
    fn from(&self) -> Option<Slot> {
        self.dock.then_some(Slot::Dock)
    }
    fn size(&self, cx: &Look) -> Vec2 {
        vec2(680.0, self.height(cx))
    }
    fn open(&mut self, cx: &mut Cx) {
        *self = Search {
            hunt: self.hunt.take(),
            grid: std::mem::take(&mut self.grid),
            dock: self.dock,
            ..Default::default()
        };
        self.grid.open(cx);
        let s = cx.s.clone();
        spawn("index", move || reindex(&s));
        let s = cx.s.clone();
        spawn("fichiers", move || peek(&s));
        crate::vault::open(cx.s, false);
        if !cfg!(test) {
            // Le surlignage d'avant n'est peut-être plus là : rien tant que le nouveau n'est pas lu.
            cx.s.get().picked = None;
            let s = cx.s.clone();
            spawn("selection", move || {
                let t = crate::sys::primary(Duration::from_millis(250));
                s.update(|d| {
                    if d.picked == t {
                        false
                    } else {
                        d.picked = t;
                        true
                    }
                });
            });
        }
    }
    /// Résultats, index emprunté et thread de recherche s'en vont.
    fn shut(&mut self) {
        self.grid.shut();
        *self = Search {
            grid: std::mem::take(&mut self.grid),
            dock: self.dock,
            ..Default::default()
        }
    }
    fn back(&mut self) -> bool {
        self.back_up() || self.home() && self.grid.back()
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
            if self.home() {
                self.grid.more(cx)
            } else {
                self.open_actions(self.pick.sel.max(0) as usize, cx)
            }
        }
        let sub = self.sub.as_ref().map(|s| s.title.clone());
        if ui.is_enabled() && sub.is_none() && !self.guide() {
            let d = ui.input_mut(|i| {
                i.count_and_consume_key(Modifiers::NONE, Key::Tab) as i32
                    - i.count_and_consume_key(Modifiers::SHIFT, Key::Tab) as i32
            });
            if d != 0 {
                let i = KINDS.iter().position(|k| k.0 == self.kind).unwrap_or(0) as i32;
                self.kind = KINDS[(i + d).rem_euclid(6) as usize].0
            }
        }
        let step = if self.home() {
            self.grid.steps(ui)
        } else {
            [false; 4]
        };
        let enter = self.pick.field(
            ui,
            Rect::from_min_size(r.min, vec2(r.width(), HEAD)),
            match &sub {
                Some(_) => "Que faire ?",
                None if self.dock => "Chercher une application, un fichier…",
                None => "Calculer, régler, lancer une action…",
            },
            match &sub {
                Some(_) => ic::LIST,
                None => ic::MAGNIFYING_GLASS,
            },
            cx,
        );
        if self.home() {
            (self.last, self.tune) = (None, false);
            self.items.clear();
            return self.grid.draw(ui, r, step, enter && ui.is_enabled(), cx);
        }
        self.grid.menu = None; // la grille n'est plus là : son menu non plus
        self.build_items(ui.ctx(), Duration::ZERO, cx);
        // Entrée suit la frappe de près : on attend alors les fichiers, pour ouvrir le bon.
        if enter {
            self.build_items(ui.ctx(), Duration::from_millis(250), cx)
        }
        let (rest, filters) = (self.rest(), self.filters());
        self.tall = if rest {
            0
        } else {
            self.tall.max(self.items.len().min(self.rows()))
        };
        // Filtres
        let mut x = r.left() + 16.0;
        if let Some(title) = &sub {
            text_clip(
                ui.painter(),
                pos2(x + 6.0, r.top() + HEAD + 13.0),
                Align2::LEFT_CENTER,
                &if self.sub.as_ref().is_some_and(|s| s.knob.is_some()) {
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
                "Actions et réglages. Entrée lance, ou change sous tes yeux.",
                regular(13.0),
                t.dim,
            );
        }
        if sub.is_none() && !self.tune && !rest && !self.guide() {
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
        let shift = self.from * 16.0 * (1.0 - new);
        self.pick.clamp(self.items.len(), self.rows());
        let mut list = Rect::from_min_max(
            pos2(r.left() + 8.0, r.top() + HEAD + filters),
            pos2(r.right() - 8.0, r.bottom() - FOOT),
        );
        // Le pied suit le bord du verre : rien ne saute pendant que le panneau change de hauteur.
        let foot_at = cx.brim.max(r.top() + HEAD + filters + FOOT);
        let (base, clip) = (ui.opacity(), ui.clip_rect());
        ui.set_clip_rect(clip.with_max_y(clip.max.y.min(foot_at - FOOT + 6.0)));
        if self.side() {
            self.details(ui, list.with_min_x(list.right() - 262.0), cx);
            list.max.x -= 270.0;
        }
        ui.set_opacity(base * new);
        if self.items.is_empty() {
            let m = if self.pick.q.is_empty() {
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
        let n = self.items.len();
        let mut run = None;
        if let Some(i) = self.pick.list(
            ui,
            list,
            n,
            self.rows(),
            |scroll, row| tops(&self.items, scroll, row),
            cx,
        ) {
            run = Some((i, false))
        }
        let list = list.translate(vec2(shift, 0.0));
        self.shown.clear();
        for row in 0..self.rows().min(n.saturating_sub(self.pick.scroll)) {
            let i = self.pick.scroll + row;
            let it = self.items[i].clone();
            let q = Rect::from_min_size(
                list.min + vec2(0.0, tops(&self.items, self.pick.scroll, row)),
                vec2(list.width(), ROW),
            );
            self.shown.push((i, q));
            if !it.hold.is_empty() {
                cx.carry_from(ui, q, &it.hold);
            }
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
            match (!it.tex.is_empty())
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
                        it.glyph,
                        icon_fill(18.0),
                        t.text.lerp_to_gamma(t.on_accent, on),
                    );
                }
            }
            let hero = matches!(it.run, Do::Intent(_));
            let tw = width(&p, it.tag, regular(12.0));
            let w = q.width() - 62.0 - tw - 32.0;
            if it.sub.is_empty() {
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
            } else if let Some((Mode::Flip, on)) = it.on {
                let k = fade(ui.ctx(), ui.scope_id().with(("état", &it.title)), on, 0.16);
                switch(
                    &p,
                    Rect::from_center_size(pos2(q.right() - 35.0, q.center().y), vec2(42.0, 24.0)),
                    k,
                    &t,
                )
            } else if let (Some((Mode::One, true)), Do::Way(..)) = (it.on, &it.run) {
                text(
                    &p,
                    pos2(q.right() - 24.0, q.center().y),
                    Align2::CENTER_CENTER,
                    ic::CHECK,
                    icon(18.0),
                    t.accent,
                );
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
            Some(i) if i.copy_img.is_some() && i.tag == "Épingler" => {
                &[("Entrée", "Épingler"), ("Ctrl Entrée", "Lire le texte")]
            }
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
            Some(i) if self.guide() && matches!(i.run, Do::Try(_)) => &[("Entrée", "Essayer")],
            Some(i) if matches!(i.run, Do::Try(_)) => &[("Entrée", "Essayer"), ("Tab", "Filtrer")],
            // Un geste se lit : il n'y a rien à valider.
            Some(i) if self.guide() && matches!(i.run, Do::Fill(_)) => &[],
            _ if self.guide() => &[("Entrée", "Valider"), ("Alt 1 à 9", "Choisir")],
            _ if self.tune => &[("Entrée", "Valider")],
            _ if rest => &[("Entrée", "Valider"), ("Tab", "Fichiers")],
            _ if self.pick.q.is_empty() => &[("Entrée", "Valider"), ("Tab", "Filtrer")],
            _ => &[
                ("Entrée", "Valider"),
                ("Alt 1 à 9", "Choisir"),
                ("Tab", "Filtrer"),
            ],
        };
        keys(ui.painter(), r.left() + 16.0, fy, foot, &t);
        if sub.is_none() && n > 0 && !rest {
            let more = self
                .items
                .get(self.pick.sel as usize)
                .is_some_and(Item::more);
            if more
                && action(
                    ui,
                    pos2(r.right() - 8.0, fy),
                    "Actions",
                    "Ctrl K",
                    "actions",
                    &t,
                )
            {
                self.open_actions(self.pick.sel as usize, cx);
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
            let run = match (&it.reveal, &it.pin, &it.copy_img) {
                (_, _, Some(p)) if alt && sub.is_none() && it.tag == "Épingler" => {
                    Do::Read(p.clone())
                }
                (Some(p), _, _) if alt && sub.is_none() => Do::Act(Action::Reveal(p.clone())),
                (_, Some(id), _) if alt && sub.is_none() => Do::Pin(id.clone()),
                _ => it.run,
            };
            if let Do::Act(Action::Pin(_)) = &run {
                self.pin_from(i, cx);
            }
            self.perform(run, it.key, cx);
        }
    }
}
impl Search {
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
        Item::new(
            ic::GLOBE,
            l.name,
            format!("Tape « {} » puis ta recherche", l.key),
            "Lien",
            Do::Fill(format!("{} ", l.key)),
            score,
        )
    }
    /// Une possibilité à essayer, avec ce qu'il faut taper.
    fn skill_row(s: &'static launch::Skill, score: i32) -> Item {
        Item::new(
            s.glyph,
            s.what,
            format!("Tape « {} »", s.ask),
            "Essayer",
            Do::Try(s),
            score,
        )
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
        i.on = Some((Mode::One, k.ways[n].on));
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
        let row = |c: (&'static str, _, &'static str, Do), n| {
            Item::new(c.2, c.0, "", "Action", c.3, n).key(format!("cmd:{}", c.0))
        };
        if !q.is_empty() {
            let mut v = Self::knob_rows(cx, q);
            // « /home » est un dossier : seule une vraie correspondance fait une action.
            v.extend(offered(cx).into_iter().filter_map(|c| {
                let n = launch::command(c.0, c.1, q).filter(|n| *n > 100)?;
                Some(row(c, n + 40))
            }));
            v.extend(front);
            v.sort_by_key(|i| std::cmp::Reverse(i.score));
            return v;
        }
        let c = cx.s.get().cfg.clone();
        let mut v = front;
        v.extend(head(
            offered(cx)
                .into_iter()
                .map(|c| Item {
                    tag: "",
                    ..row(c, 0)
                })
                .collect(),
            "Actions",
        ));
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
            cx.v.dock()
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
        v
    }
    /// Refait la liste si la frappe a changé ou si des fichiers viennent d'arriver, attendus au plus `wait`.
    fn build_items(&mut self, ctx: &Context, wait: Duration, cx: &Look) {
        let landed = match self.hunt.as_mut().and_then(|h| h.take(wait)) {
            Some(h) => {
                self.hits = h;
                true
            }
            None => false,
        };
        let (ix, known, rev, now) = {
            let d = cx.s.get();
            let now = d.got.as_ref().map_or(0, |g| g.n as usize)
                ^ d.status.mic_by.len()
                ^ (d.store.timer.is_some() as usize) << 8
                ^ d.clips.len() << 16
                ^ d.agenda.len() << 24
                ^ Arc::as_ptr(&d.vault) as usize
                ^ (crate::vault::now() as u64 / 30) as usize
                ^ d.windows
                    .iter()
                    .find(|w| w.active)
                    .map_or(0, |w| w.title.len())
                ^ (d.status.pace.map_or(0, |p| p as usize + 1) << 12)
                ^ d.picked.as_ref().map_or(0, |t| t.len());
            (
                d.index.clone(),
                Arc::as_ptr(&d.known) as usize,
                d.rates.rev,
                now,
            )
        };
        let key = (
            self.pick.q.clone(),
            self.kind,
            [
                Arc::as_ptr(&ix) as usize,
                Arc::as_ptr(&cx.v.apps) as usize,
                known,
                rev,
                now,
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
        self.tune = false;
        if self.sub.is_some() {
            self.items = self.sub_items(cx);
            return;
        }
        let store = cx.s.get().store.clone();
        let q = self.pick.q.trim().to_owned();
        let all = self.kind == Kind::All;
        let mut v: Vec<Item> = vec![];
        if self.rest() {
            self.items = Self::start(&store, cx);
            return;
        }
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
        let parsed_color = all.then(|| crate::color::PickedColor::parse(&q)).flatten();
        let tune = if all && !color_cmd {
            q.strip_prefix('/')
                .map(|f| Self::tuning(cx, f.trim()))
                .unwrap_or_default()
        } else {
            vec![]
        };
        if color_cmd || parsed_color.is_some() {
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
            // Le catalogue : les raccourcis, ce qui se tape, puis tout ce qui se lance.
            let f = f.trim();
            // La touche vraiment obtenue ; aucune sous Windows, qui garde les siennes.
            let (nth, taken) = {
                let d = cx.s.get();
                let nth = match d.app_keys.get(&1).map(String::as_str) {
                    None | Some("") => None,
                    Some(_) if d.cfg.hide_taskbar => Some("Meta+1 à 9".to_owned()),
                    Some(k) => Some(format!("{k} à 9")),
                };
                (nth, d.cfg.hide_taskbar)
            };
            v = std::iter::once((
                keys::GO.1,
                match cx.v.go_key.as_str() {
                    "" => "Entrée pour le faire".to_owned(),
                    k => k.to_owned(),
                },
                keys::GO.2,
                Do::Key(keys::GO.0),
            ))
            .chain(keys::KEYS.iter().map(|(c, what, g)| {
                // Windows ne laisse pas prendre ces touches : la ligne reste, elle fait la même chose.
                let how = if cfg!(windows) {
                    "Entrée pour le faire".to_owned()
                } else {
                    format!("Meta+Ctrl+{c}")
                };
                (*what, how, *g, Do::Key(*c))
            }))
            .chain(keys::GESTURES.iter().map(|(what, k, g)| {
                (
                    *what,
                    keys::said(k, taken).to_owned(),
                    *g,
                    Do::Fill("?".into()),
                )
            }))
            .chain(nth.map(|k| {
                let what = "Ouvrir l'icône n° 1 à 9";
                (what, k, ic::APP_WINDOW, Do::Fill("?".into()))
            }))
            .filter(|(what, k, ..)| launch::command(what, k, f).is_some())
            .map(|(what, k, g, run)| Item::new(g, what, k, "Raccourci", run, 0))
            .collect();
            let learn = v.len();
            v.extend(
                launch::skills()
                    .filter(|s| {
                        launch::command(s.what, &format!("{} {} {}", s.group, s.more, s.ask), f)
                            .is_some()
                    })
                    .map(|s| {
                        let mut i = Self::skill_row(s, 0);
                        i.tag = s.group;
                        i
                    }),
            );
            if f.is_empty() {
                (v[0].head, v[learn].head) = ("Au clavier", "Ce que tu peux taper ici")
            }
            v.extend(
                TOOLS
                    .iter()
                    .filter(|t| launch::command(t.1, t.2, f).is_some())
                    .map(|t| Self::tool_row(t, 0)),
            );
            v.extend(
                offered(cx)
                    .into_iter()
                    .filter(|c| launch::command(c.0, c.1, f).is_some())
                    .map(|c| Item::new(c.2, c.0, "", "Action", c.3, 0).key(format!("cmd:{}", c.0))),
            );
        } else {
            if all {
                Self::named(&q, &store, &web, &mut v, cx)
            }
            let boost = |usage: &std::collections::HashMap<String, u32>, p: &std::path::Path| {
                usage
                    .get(p.to_string_lossy().as_ref())
                    .map_or(0, |n| ((*n as f32 + 1.0).log2() * 20.0) as i32)
            };
            if !same {
                let (q, kind, usage) = (q.clone(), self.kind, store.usage.clone());
                // Une recherche restée ouverte longtemps retrouve son index.
                let s = cx.s.clone();
                if ix.len() == 0 {
                    spawn("index", move || crate::services::rouse(&s))
                } else {
                    s.get().index_used = Some(Instant::now())
                }
                let hunt = self.hunt.get_or_insert_with(|| Latest::new(ctx));
                hunt.ask(move || ix.search(&q, kind, 60, &|p| boost(&usage, p)));
                // Presque toujours là avant l'image suivante. Sinon la liste s'affiche sans attendre, avec ce qui
                // convient encore de la frappe d'avant.
                match hunt.take(HASTE) {
                    Some(h) => self.hits = h,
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
            Self::prefer_app(&q, &mut v, cx);
            Self::prefer_energy(&q, &mut v);
            Self::prefer_plain(&q, &mut v);
            v.truncate(80);
            if all {
                // Chercher sur le web reste sur la première page.
                if launch::ask(&q).is_none() && !q.starts_with('>') {
                    v.insert(v.len().min(MAX - 1), web(&launch::LINKS[0], &q, 0))
                }
            }
        }
        self.items = v;
    }
    /// Tout ce qui se trouve par son nom ou par un mot-clé, hors fichiers.
    fn named(
        q: &str,
        store: &Store,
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
        v.extend(Self::asked_codes(cx, q));
        v.extend(Self::energy_rows(cx, q));
        v.extend(Self::plain_rows(cx, q));
        let ask = launch::ask(q);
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
                    Do::Rates,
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
                let mut i = web(l, &r, if full { 300 } else { 12_000 });
                if full {
                    i.sub += &format!(". Plus court : « {} {r} »", l.key)
                }
                v.push(i)
            }
            Some(launch::Ask::Volume(n)) => v.push(Item::new(
                ic::SPEAKER_HIGH,
                format!("Volume à {:.0} %", n * 100.0),
                "",
                "Régler",
                Do::Act(Action::Volume(n)),
                12_000,
            )),
            Some(launch::Ask::Light(n)) if cx.v.st.brightness.is_some() => v.push(Item::new(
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
        if cx.v.timer.is_some()
            && let Some(s) = launch::command("Arrêter le minuteur", "stop fin focus chrono", q)
        {
            v.push(Item::new(
                ic::TIMER,
                "Arrêter le minuteur",
                "",
                "Action",
                Do::StopTimer,
                s + 60,
            ))
        }
        for (name, more, glyph, run) in offered(cx) {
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
        for l in &launch::LINKS {
            if let Some(s) = if index::fold(q) == l.key {
                Some(300)
            } else {
                index::fuzzy(l.name, q)
            } {
                v.push(Self::link_row(l, s + 30))
            }
        }
        // Sans clé : une copie ne doit jamais finir dans la mémoire des choix par mégarde.
        // Seul le début compte : le presse-papiers, lui, cherche dans la copie entière.
        if q.chars().count() > 2 {
            let f = index::fold(q);
            let d = cx.s.get();
            let mut n = 0usize;
            for c in d.clips.iter() {
                if n >= 3 {
                    break;
                }
                match c {
                    ClipEntry::Text(c)
                        if index::fold(&c.chars().take(2000).collect::<String>()).contains(&f) =>
                    {
                        v.push(Item::new(
                            ic::CLIPBOARD_TEXT,
                            c.trim().chars().take(200).collect::<String>(),
                            "Dans ce que tu as copié",
                            "Copie",
                            Do::Act(Action::Copy(c.to_owned())),
                            60,
                        ));
                        n += 1;
                    }
                    ClipEntry::Image { path, w, h }
                        if crate::pin::supported(path)
                            && index::fold(&c.search_text()).contains(&f) =>
                    {
                        let mut i = Item::new(
                            ic::IMAGE,
                            "Image copiée",
                            format!("{w} × {h} · Dans ce que tu as copié"),
                            "Épingler",
                            Do::Act(Action::Pin(path.clone())),
                            220,
                        );
                        i.tex = format!("file:{}", path.display());
                        i.copy_img = Some(path.clone());
                        v.push(i);
                        n += 1;
                    }
                    _ => {}
                }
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
        // Nom exact : la fenêtre déjà ouverte compte, même si son titre ne dit pas le nom.
        if let Some(a) = cx.v.apps.iter().find(|a| {
            let f = index::fold(q.trim());
            index::fold(&a.name) == f
                || index::fold(&a.id) == f
                || a.id.rsplit('.').next().is_some_and(|s| index::fold(s) == f)
        }) {
            for w in &cx.v.windows {
                if find_app(&cx.v.apps, &w.app).is_some_and(|x| x.id == a.id)
                    && !v.iter().any(|i| i.win.as_deref() == Some(w.id.as_str()))
                {
                    let mut i = Item::new(
                        ic::APP_WINDOW,
                        &w.title,
                        "Fenêtre ouverte",
                        "Basculer",
                        Do::Act(Action::Focus(w.id.clone())),
                        500,
                    );
                    (i.tex, i.win) = (w.icon_key(Some(a)), Some(w.id.clone()));
                    v.push(i);
                }
            }
        }
    }
    fn actions(it: &Item, cx: &Look) -> Vec<Item> {
        let row = |g, title: &str, sub: &str, run| Item::new(g, title, sub, "", run, 0);
        let act = Do::Act;
        let mut first = it.clone();
        (first.title, first.sub, first.tag) = (
            match it.tag {
                "Copier" | "Copie" => "Copier",
                "Épingler" => "Épingler",
                "Basculer" => "Basculer dessus",
                "Action" | "Lancer" => "Lancer",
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
        if let Some(p) = &it.copy_img {
            v.push(row(
                ic::COPY,
                "Copier l'image",
                "Pour la coller ailleurs",
                act(Action::CopyImage(p.clone())),
            ));
        }
        if let Some(p) = &it.reveal {
            if crate::pin::supported(p) {
                v.push(row(
                    ic::PUSH_PIN,
                    "Épingler",
                    "Garder flottante au-dessus des fenêtres",
                    act(Action::Pin(p.clone())),
                ));
            }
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
        if let Do::Act(Action::Url(u)) = &it.run {
            v.push(row(
                ic::COPY,
                "Copier l'adresse",
                u,
                act(Action::Copy(u.clone())),
            ))
        }
        if let Some(p) = &it.copy_img {
            v.push(row(
                ic::COPY,
                "Copier l'image",
                "Pour la coller ailleurs",
                act(Action::CopyImage(p.clone())),
            ));
        }
        if let Some(p) = &it.reveal {
            if crate::pin::supported(p) {
                v.push(row(
                    ic::PUSH_PIN,
                    "Épingler",
                    "Garder flottante au-dessus des fenêtres",
                    act(Action::Pin(p.clone())),
                ));
            }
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
        s.list
            .iter()
            .filter(|i| q.is_empty() || index::fuzzy(&i.title, q).is_some())
            .cloned()
            .collect()
    }
    fn open_actions(&mut self, i: usize, cx: &mut Cx) {
        if self.sub.is_some() {
            return;
        }
        let Some(it) = self.items.get(i).cloned() else {
            return;
        };
        self.pick.sel = i as i32;
        if !it.more() {
            return;
        }
        cx.learn(Tip::Search);
        let v = Self::actions(&it, cx);
        self.enter(it.title, v);
    }
    /// L'image naît de la ligne choisie, au clavier comme à la souris.
    fn pin_from(&self, i: usize, cx: &Cx) {
        if let Some((_, q)) = self.shown.iter().find(|(j, _)| *j == i) {
            crate::pin::pin_here(cx.s, *q, crate::config::UI_SCALE, cx.screen);
        }
    }
    /// Exécute un choix. `key` : ce qui a été choisi, à retenir pour cette frappe.
    fn perform(&mut self, run: Do, key: Option<String>, cx: &mut Cx) {
        let s = cx.s.clone();
        if self.sub.is_none()
            && let Some(k) = &key
            && !matches!(
                run,
                Do::Fill(_)
                    | Do::Forget
                    | Do::Act(Action::Suspend | Action::Power(_) | Action::Pace(_))
            )
        {
            {
                let (mut d, rest) = (s.get(), self.rest());
                d.store.learn(&self.pick.q, k);
                // Un réglage changé depuis « Récemment » ne file pas sous la souris.
                if !(rest && d.store.did.contains(k)) {
                    d.store.done(k)
                }
            }
            s.act(Action::Save)
        }
        // Éteindre ou mettre en veille ne doit jamais remonter tout seul sous la touche Entrée.
        // Ce qui range la recherche elle-même la laisse ouverte.
        match &run {
            Do::Fill(q) => {
                self.fill(q.clone());
                return;
            }
            Do::Rates => return crate::services::rates_again(&s),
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
                        self.enter(k.title.into(), vec![]);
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
            Do::Act(Action::Pace(p))
                if self
                    .items
                    .get(self.pick.sel as usize)
                    .and_then(|i| i.key.as_deref())
                    == Some("say:perf") =>
            {
                let p = *p;
                s.act(Action::Pace(p));
                cx.go(Open::None);
                return;
            }
            // Le profil change sous les yeux : la liste reste, pour enchaîner ou revenir.
            Do::Act(Action::Pace(p)) => {
                let p = *p;
                s.update(|d| {
                    d.status.pace = Some(p);
                    true
                });
                s.act(Action::Pace(p));
                self.last = None;
                return;
            }
            Do::StopTimer => {
                s.get().store.timer = None;
                s.act(Action::Save);
                s.toast("Minuteur arrêté");
                cx.go(Open::None);
                return;
            }
            Do::Shelf(p) => {
                let p = p.clone();
                crate::shelf::put(&s, &mut s.get(), vec![p], None);
                cx.go(Open::Shelf);
                return;
            }
            Do::Note(text) => {
                let text = text.clone();
                {
                    let mut d = s.get();
                    d.store.jot(&text);
                }
                s.act(Action::Save);
                s.toast("Gardé dans tes notes");
                cx.go(Open::None);
                return;
            }
            Do::Code(id) => {
                let code = s
                    .get()
                    .vault
                    .get(id)
                    .map(|a| crate::vault::Hush::new(a.code(crate::vault::now() as u64)));
                cx.go(Open::None);
                let Some(code) = code else { return };
                if !cx.v.veil && cx.v.pastes() {
                    let _ = crate::paste::secret(&s, code, cx.v.front.clone());
                } else {
                    s.act(Action::Secret(code));
                    s.toast("Code copié");
                }
                return;
            }
            Do::Read(p) => {
                cx.go(Open::None);
                let (s, p) = (s.clone(), p.clone());
                crate::services::spawn("lecture", move || {
                    let text = image::open(&p)
                        .map_err(|_| "Image illisible".to_string())
                        .and_then(|i| crate::sys::read_text(&i));
                    match text {
                        Ok(t) if !t.trim().is_empty() => {
                            let _ = crate::sys::copy(t.trim());
                            s.toast("Texte copié");
                        }
                        Ok(_) => s.toast("Aucun texte trouvé dans cette image"),
                        Err(e) => s.toast(e),
                    }
                });
                return;
            }
            Do::PickColor => {
                crate::color::pick(&s);
                cx.go(Open::None);
                return;
            }
            _ => {}
        }
        cx.go(Open::None);
        match run {
            Do::Act(Action::Copy(t)) => Self::give(cx, t),
            Do::Act(a) => {
                if matches!(a, Action::Pin(_)) {
                    self.pin_from(self.pick.sel as usize, cx);
                }
                s.act(a);
            }
            Do::Many(v) => v.into_iter().for_each(|a| s.act(a)),
            Do::Intent(Intent::Value(v)) => Self::give(cx, v),
            Do::Intent(i) => cx.apply(i),
            Do::Go(o) => cx.go(o),
            Do::Day => cx.ask(Ask::Day(cx.clock.date_naive())),
            Do::Key(c) => cx.key(c),
            Do::Pin(id) => cx.pin(&id),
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
                    d.store.did.clear();
                    d.store.usage.clear();
                    d.store.recent.clear()
                }
                s.act(Action::Save);
                s.toast("La recherche repart de zéro")
            }
            _ => {}
        }
    }
    /// Colle le résultat dans la fenêtre d'où l'on vient. Sinon il reste copié, prêt à coller.
    fn give(cx: &Cx, text: String) {
        let text = text.replace('\u{202f}', "");
        if cx.v.pastes() {
            cx.s.act(Action::Paste(ClipEntry::Text(text), cx.v.front.clone()));
        } else {
            cx.s.act(Action::Copy(text));
            cx.s.toast("Copié, prêt à coller");
        }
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
/// Les actions possibles à cet instant : rien à jouer, ou un direct, et changer de titre n'aurait aucun effet.
fn offered(cx: &Look) -> Vec<(&'static str, &'static str, &'static str, Do)> {
    let (prev, next) = cx.v.skips();
    let mut v = commands();
    v.retain(|c| match &c.3 {
        Do::Act(Action::Media(m)) => {
            cx.v.heard.is_some()
                && match *m {
                    "Next" => next,
                    "Previous" => prev,
                    _ => true,
                }
        }
        _ => true,
    });
    v
}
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
            "Presse-papiers",
            "copies historique collé",
            ic::CLIPBOARD_TEXT,
            Do::Go(Open::Clip),
        ),
        (
            "Agents IA",
            "claude codex antigravity terminal",
            ic::SPARKLE,
            Do::Go(Open::Agents),
        ),
        (
            "Calendrier",
            "agenda rendez-vous",
            ic::CALENDAR_BLANK,
            Do::Day,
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
            "Contrôles",
            "wi-fi bluetooth volume luminosité éteindre rapide",
            ic::SLIDERS_HORIZONTAL,
            Do::Key('P'),
        ),
        ("Place nette", "bureau vide", ic::SPARKLE, Do::Key('Q')),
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
        ]);
    }
    v
}

/// Un mot à presser au pied de la liste, la touche dessinée à côté. `at` : son bord droit.
fn action(ui: &Ui, at: Pos2, s: &str, k: &str, id: &str, t: &Theme) -> bool {
    let p = ui.painter();
    let w = width(p, s, semi(12.0)) + width(p, k, semi(12.0)) + 34.0;
    let c = Rect::from_min_max(pos2(at.x - w, at.y - 16.0), pos2(at.x, at.y + 16.0));
    let (resp, h) = hot(ui, c, id);
    rr(p, c, R_CTRL, t.raised.gamma_multiply(h * 0.7));
    let x = text(
        p,
        pos2(c.left() + 7.0, at.y),
        Align2::LEFT_CENTER,
        s,
        semi(12.0),
        t.text,
    )
    .right();
    key(p, x + 6.0, at.y, k, t);
    resp.clicked()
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
                (d.cfg.welcomed, d.index_at) = (true, Some(Instant::now()));
                d.cfg.tip_done(Tip::Search);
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
    fn actions_au_clavier() {
        let mut b = Bench::new();
        b.write("firef");
        assert_eq!(b.first(), "Firefox");
        b.key(Key::K, Modifiers::CTRL);
        assert_eq!(
            (b.first(), b.sh.pieces.search.pick.q.as_str()),
            ("Ouvrir".into(), "")
        );
        // Échap quitte les actions et rend la frappe d'avant, puis quitte la recherche.
        b.key(Key::Escape, Modifiers::NONE);
        assert_eq!(b.sh.pieces.search.pick.q, "firef");
        assert!(b.sh.open == Open::Search && b.sh.pieces.search.sub.is_none());
        b.key(Key::Escape, Modifiers::NONE);
        assert!(b.sh.open == Open::None && b.asked().is_empty());
        b.open();
        b.write("firef");
        b.enter();
        assert!(b.asked()[0].starts_with("Launch"));
    }
    /// Au repos, la palette ne montre aucune application : des actions, et de quoi taper. Elle retient ce qu'on lance.
    #[test]
    fn palette_au_repos() {
        let mut b = Bench::new();
        let l = |b: &Bench| {
            let v = b.sh.pieces.search.items.iter();
            v.map(|i| (i.tag, i.title.clone())).collect::<Vec<_>>()
        };
        assert!(l(&b).iter().all(|i| i.0 != "Application") && l(&b).len() == 7);
        let small = b.sh.seen(Slot::Pill).height();
        b.write("presse");
        for _ in 0..40 {
            b.frame(vec![])
        }
        assert_eq!(b.first(), "Presse-papiers");
        b.enter();
        assert_eq!(b.sh.open, Open::Clip);
        b.open();
        assert_eq!(l(&b)[0].1, "Presse-papiers");
        assert_eq!(l(&b).len(), 5, "une action récente, quatre invitations");
        // « / » montre les actions et les réglages ; un dossier reste un dossier.
        b.write("/verr");
        assert_eq!(b.first(), "Verrouiller");
        b.sh.set_open(Open::None);
        b.open();
        b.write("/home/x");
        assert!(l(&b).iter().all(|i| i.0 != "Action"));
        // Alt+Espace et Meta passent de l'un à l'autre ; la même touche referme.
        b.sh.set_open(Open::None);
        for (c, dock) in [
            (Cmd::Launcher, true),
            (Cmd::Search, false),
            (Cmd::Launcher, true),
        ] {
            b.sh.s.get().cmds.push(c);
            for _ in 0..40 {
                b.frame(vec![])
            }
            assert!(b.sh.open == Open::Search && b.sh.pieces.search.dock == dock)
        }
        b.sh.s.get().cmds.push(Cmd::Launcher);
        b.frame(vec![]);
        assert_eq!(b.sh.open, Open::None);
        assert!(small < 520.0, "{small}");
    }
    #[test]
    fn web_et_aide() {
        let mut b = Bench::new();
        b.write("yt lo fi 20h");
        b.enter();
        assert_eq!(
            b.asked(),
            [r#"Url("https://www.youtube.com/results?search_query=lo%20fi%2020h")"#]
        );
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
    fn reponses_justes() {
        let mut b = Bench::new();
        assert!(b.sh.pieces.search.rest());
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
        b.write("50 USD");
        assert_eq!(b.first(), "46,73 EUR");
        b.sh.set_open(Open::None);
        b.open();
        // Un mot de tous les jours mène à la possibilité.
        b.write("pomodoro");
        assert_eq!(b.first(), "Se concentrer 25 minutes");
    }
    /// À vide, la palette montre ce qui se passe, puis rend le clavier.
    #[test]
    fn maintenant() {
        let mut b = Bench::new();
        b.sh.s.get().status.mic_by = vec!["Discord".into()];
        b.sh.s.update(|_| true);
        b.open();
        assert_eq!(b.first(), "Couper le micro de Discord");
        b.enter();
        assert!(b.sh.open == Open::None);
        assert!(b.asked().iter().any(|a| a.contains("MicMute")));

        b.sh.s.get().status.mic_by.clear();
        b.sh.s.get().got = Some(std::sync::Arc::new(crate::grab::Got::sample(&[
            "/tmp/lucarne-main.png",
        ])));
        b.open();
        assert_eq!(b.sh.pieces.search.items[0].tag, "Copier");
        assert_eq!(
            b.sh.pieces.search.items[0].hold,
            [std::path::PathBuf::from("/tmp/lucarne-main.png")]
        );
        b.sh.set_open(Open::None);

        b.sh.s.get().got = None;
        b.sh.s.get().clips.push_front(ClipEntry::Image {
            path: "/tmp/copie.png".into(),
            w: 80,
            h: 40,
        });
        b.open();
        assert_eq!(b.first(), "Image copiée");
        assert_eq!(b.sh.pieces.search.items[0].tag, "Épingler");
    }
    /// Alt+Espace lit le texte surligné, sans Ctrl+C.
    #[test]
    fn selection_surlignee() {
        let mut b = Bench::new();
        b.sh.s.get().picked = Some("50 USD".into());
        b.sh.s.get().rates.per.insert("EUR".into(), 1.0);
        b.sh.s.get().rates.per.insert("USD".into(), 1.07);
        b.sh.s.get().rates.rev += 1;
        b.open();
        assert_eq!(b.sh.pieces.search.items[0].head, "Maintenant");
        assert!(
            b.first().contains("EUR") || b.first().contains("cours"),
            "{}",
            b.first()
        );
        b.sh.set_open(Open::None);
        b.sh.s.get().picked = Some("jeudi 15h chez le dentiste".into());
        b.open();
        assert_eq!(b.sh.pieces.search.items[0].tag, "Ajouter à l'agenda");
        b.sh.set_open(Open::None);
        b.sh.s.get().picked = Some("12 rue de la Paix 75002 Paris".into());
        b.open();
        assert_eq!(b.sh.pieces.search.items[0].tag, "Itinéraire");
        b.sh.set_open(Open::None);
        b.sh.s.get().picked = Some("#3366FF".into());
        b.open();
        assert_eq!(b.sh.pieces.search.items[0].tag, "Copier le RGB");
        b.sh.set_open(Open::None);
        b.sh.s.get().picked = Some("localhost:3000".into());
        b.open();
        assert_eq!(b.sh.pieces.search.items[0].tag, "Ouvrir dans le navigateur");
        b.sh.set_open(Open::None);
        b.sh.s.get().picked = Some("une phrase à garder".into());
        b.open();
        assert_eq!(b.sh.pieces.search.items[0].tag, "En faire une note");
        b.sh.set_open(Open::None);
        b.sh.s
            .get()
            .clips
            .push_front(ClipEntry::Text("une phrase à garder".into()));
        b.open();
        assert_ne!(b.sh.pieces.search.items[0].tag, "En faire une note");
    }
    /// Le code ne surgit plus tout seul. Alt+Espace le montre si on le demande, ou si la page le demande.
    #[test]
    fn codes_a_la_demande() {
        let mut b = Bench::new();
        {
            let mut d = b.sh.s.get();
            d.vault = std::sync::Arc::new(crate::vault::demo());
            d.windows = vec![Win {
                id: "page".into(),
                app: "firefox".into(),
                title: "Boîte de réception".into(),
                active: true,
                ..Default::default()
            }];
        }
        b.sh.v.front = "page".into();
        b.open();
        assert_ne!(b.first(), "GitHub");
        b.write("2fa");
        assert!(
            b.sh.pieces
                .search
                .items
                .iter()
                .any(|i| i.title == "GitHub" && matches!(i.run, Do::Code(_))),
            "2fa montre les codes"
        );
        b.key(Key::Escape, Modifiers::NONE);
        b.open();
        b.write("github");
        assert_eq!(b.first(), "GitHub");
        b.enter();
        assert!(b.sh.open == Open::None);
        assert!(
            b.asked().iter().any(|a| a.starts_with("Secret(")),
            "le code se copie sans rester dans l'historique"
        );

        b.sh.s.get().windows[0].title = "Sign in to GitHub".into();
        b.sh.s.update(|_| true);
        b.open();
        b.sh.v.asked = "Sign in to GitHub".into();
        b.sh.v.wanted = b.sh.s.get().vault.wanted("Sign in to GitHub");
        b.sh.pieces.search.last = None;
        b.frame(vec![]);
        assert_eq!(b.first(), "GitHub");
    }
    /// Le nom exact d'une application passe devant son code 2FA.
    #[test]
    fn application_avant_le_code() {
        let mut b = Bench::new();
        {
            let mut d = b.sh.s.get();
            d.vault = std::sync::Arc::new(crate::vault::demo());
            let mut apps = (*d.apps).clone();
            apps.push(App {
                id: "discord".into(),
                name: "Discord".into(),
                hint: String::new(),
                exec: "discord".into(),
                icon: String::new(),
                class: String::new(),
                terminal: false,
                acts: vec![],
            });
            d.apps = Arc::new(apps);
        }
        b.open();
        b.write("discord");
        assert_eq!(b.first(), "Discord");
        assert!(
            matches!(
                b.sh.pieces.search.items.first().map(|i| &i.run),
                Some(Do::Act(Action::Launch(_)))
            ),
            "Entrée ouvre l'application"
        );
        assert!(
            b.sh.pieces
                .search
                .items
                .get(1)
                .is_some_and(|i| i.title == "Discord" && matches!(i.run, Do::Code(_))),
            "le code reste juste derrière"
        );
        // Déjà ouverte : Entrée bascule dessus, le code reste en deuxième.
        b.sh.set_open(Open::None);
        b.sh.s.get().windows = vec![Win {
            id: "disc".into(),
            app: "discord".into(),
            title: "#general".into(),
            ..Default::default()
        }];
        b.open();
        b.write("discord");
        assert!(
            matches!(
                b.sh.pieces.search.items.first().map(|i| &i.run),
                Some(Do::Act(Action::Focus(_)))
            ),
            "Entrée revient à la fenêtre déjà ouverte"
        );
        assert!(
            b.sh.pieces
                .search
                .items
                .get(1)
                .is_some_and(|i| i.title == "Discord" && matches!(i.run, Do::Code(_))),
            "le code reste juste derrière la fenêtre"
        );
    }
    /// « énergie » montre le profil, Entrée passe au suivant, sans fermer.
    #[test]
    fn energie_a_la_demande() {
        let mut b = Bench::new();
        b.sh.s.get().status.pace = Some(crate::state::Pace::Balance);
        b.sh.v.st.pace = Some(crate::state::Pace::Balance);
        b.open();
        b.write("énergie");
        assert_eq!(b.first(), "Énergie : Équilibré");
        b.enter();
        assert!(b.sh.open == Open::Search, "on peut enchaîner");
        assert!(
            b.asked().iter().any(|a| a.contains("Pace")),
            "le profil demandé part au système"
        );
        assert_eq!(b.first(), "Énergie : Performance");
        let order: Vec<_> =
            b.sh.pieces
                .search
                .items
                .iter()
                .filter(|i| matches!(i.title.as_str(), "Équilibré" | "Performance" | "Économie"))
                .map(|i| i.title.as_str())
                .collect();
        assert_eq!(order, ["Équilibré", "Performance", "Économie"]);
        b.enter();
        assert_eq!(b.first(), "Énergie : Économie");
        b.enter();
        assert_eq!(b.first(), "Énergie : Équilibré");
        b.sh.set_open(Open::None);
        b.open();
        b.write("alimentation");
        assert_eq!(b.first(), "Énergie : Équilibré");
        b.sh.set_open(Open::None);
        b.open();
        b.write("alimentation.pdf");
        assert_ne!(b.first(), "Énergie : Équilibré");
    }
    /// Une phrase courte lance l'action déjà là, et Entrée rend le clavier.
    #[test]
    fn phrases_a_la_demande() {
        let mut b = Bench::new();
        b.open();
        b.write("coupe le micro");
        assert_eq!(b.first(), "Couper le micro");
        assert_eq!(
            b.sh.pieces
                .search
                .items
                .iter()
                .filter(|i| i.title == "Couper le micro")
                .count(),
            1,
            "une seule ligne pour le micro"
        );
        b.enter();
        assert_eq!(b.asked(), [r#"MicMute"#]);
        b.open();
        b.write("mode jeu");
        if cfg!(target_os = "linux") {
            assert_eq!(b.first(), "Performance");
        } else {
            assert_ne!(b.first(), "Performance");
        }
        b.open();
        b.write("rappelle-moi dentiste mardi 14h");
        assert!(
            b.first().to_lowercase().contains("dentiste"),
            "{}",
            b.first()
        );
        b.open();
        b.write("discord");
        assert_ne!(b.first(), "Couper le micro");
    }
    /// Entrée colle dans la fenêtre d'où l'on vient ; sans elle, le résultat reste copié.
    #[test]
    fn colle_et_rend_la_main() {
        let mut b = Bench::new();
        {
            let mut d = b.sh.s.get();
            d.can_paste = true;
            d.rates.per.insert("EUR".into(), 1.0);
            d.rates.per.insert("USD".into(), 1.07);
            d.rates.rev += 1;
            d.windows = vec![Win {
                id: "page".into(),
                app: "firefox".into(),
                active: true,
                ..Default::default()
            }];
        }
        b.sh.v.front = "page".into();
        b.open();
        b.write("50 USD");
        b.enter();
        let asked = b.asked();
        assert!(
            asked.iter().any(|a| a.starts_with("Focus(")),
            "le clavier revient : {asked:?}"
        );
        assert!(
            asked.iter().any(|a| a.starts_with("Paste(")),
            "le résultat se colle : {asked:?}"
        );
    }
    /// Une copie se retrouve par son contenu, et n'entre jamais dans la mémoire des choix.
    #[test]
    fn copies() {
        let mut b = Bench::new();
        b.write("example");
        let v = &b.sh.pieces.search.items;
        let i = v.iter().position(|i| i.tag == "Copie").unwrap();
        for _ in 0..i {
            b.key(Key::ArrowDown, Modifiers::NONE)
        }
        b.enter();
        assert_eq!(b.asked(), [r#"Copy("https://example.org/a")"#]);
        assert!(b.sh.s.get().store.picks.is_empty());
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
