//! Ce que les Fichiers montrent par-dessus la liste : noms déjà pris, « Ouvrir avec », propriétés, aide. Et la corbeille.
use super::*;
use trash::{TrashItem, os_limited};

pub enum Sheet {
    Clash {
        src: Vec<PathBuf>,
        mv: bool,
        d: PathBuf,
        taken: Vec<PathBuf>,
    },
    #[cfg_attr(windows, allow(dead_code))]
    With(With),
    Props(Props),
    Purge(Vec<TrashItem>),
    Help,
}
pub struct With {
    pub path: PathBuf,
    pub data: Option<(String, Vec<App>, Vec<App>)>,
    q: String,
    always: bool,
    fresh: bool,
}
pub struct Props {
    paths: Vec<PathBuf>,
    size: Arc<AtomicU64>,
    done: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}
impl Drop for Props {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed)
    }
}

#[derive(Clone)]
pub struct Item {
    it: TrashItem,
    name: String,
    from: String,
    at: Option<SystemTime>,
    dir: bool,
    size: String,
}
#[derive(Default)]
pub struct Bin {
    items: Option<Vec<Item>>,
    err: Option<String>,
    sel: BTreeSet<usize>,
    anchor: usize,
}
impl Bin {
    pub fn got(&mut self, r: Result<Vec<Item>, String>) {
        // La sélection vise des lignes : la liste a changé, elle ne vaut plus rien.
        self.sel.clear();
        (self.items, self.err) = match r {
            Ok(v) => (Some(v), None),
            Err(e) => (Some(vec![]), Some(e)),
        };
    }
    fn chosen(&self) -> Vec<TrashItem> {
        self.items
            .iter()
            .flat_map(|v| self.sel.iter().filter_map(|i| v.get(*i)))
            .map(|i| i.it.clone())
            .collect()
    }
}
fn read_bin() -> Result<Vec<Item>, String> {
    let mut l = os_limited::list().map_err(|e| e.to_string())?;
    l.sort_by_key(|i| std::cmp::Reverse(i.time_deleted));
    Ok(l.into_iter()
        .map(|it| {
            let m = os_limited::metadata(&it).ok().map(|m| m.size);
            let (dir, size) = match &m {
                Some(s) => match s.size() {
                    Some(n) => (false, human(n)),
                    None => (true, s.entries().map_or(String::new(), elems)),
                },
                None => (false, String::new()),
            };
            let home = dirs::home_dir().unwrap_or_default();
            let from = it.original_parent.strip_prefix(&home).map_or_else(
                |_| it.original_parent.display().to_string(),
                |p| {
                    if p.as_os_str().is_empty() {
                        "Dossier personnel".into()
                    } else {
                        p.display().to_string()
                    }
                },
            );
            Item {
                name: it.name.to_string_lossy().into_owned(),
                from,
                at: (it.time_deleted > 0).then(|| {
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(it.time_deleted as u64)
                }),
                dir,
                size,
                it,
            }
        })
        .collect())
}

/// L'aide : ce qui existe, avec le geste ou la touche.
const HELP: [(&str, &str, &str); 16] = [
    (
        ic::MAGNIFYING_GLASS,
        "Taper un nom cherche ici et dans tous les sous-dossiers",
        "Lettres",
    ),
    (
        ic::EYE,
        "Aperçu du fichier : image, texte, contenu d'un dossier",
        "Espace",
    ),
    (
        ic::COLUMNS,
        "Deux dossiers côte à côte, pour glisser de l'un à l'autre",
        "Ctrl+D, F6",
    ),
    (
        ic::PLUS,
        "Onglets, retrouvés à la prochaine ouverture",
        "Ctrl+T, W, Tab",
    ),
    (
        ic::SQUARES_FOUR,
        "Tracer un cadre pour en choisir plusieurs",
        "Souris, Ctrl",
    ),
    (
        ic::COPY,
        "Copier vers une autre application, ou coller ce qui en vient",
        "Ctrl+C, X, V",
    ),
    (
        ic::IMAGE,
        "Une capture d'écran copiée se colle en fichier",
        "Ctrl+V",
    ),
    (
        ic::PENCIL_SIMPLE,
        "Renommer, un seul ou tout un lot avec numéros et dates",
        "F2",
    ),
    (
        ic::ARROW_COUNTER_CLOCKWISE,
        "Annuler une copie, un déplacement, un nom, une suppression",
        "Ctrl+Z",
    ),
    (
        ic::TRASH,
        "Rien n'est effacé pour de bon : la corbeille se parcourt et se restaure",
        "Suppr",
    ),
    (
        ic::DEVICE_MOBILE,
        "Envoyer sur mon téléphone, puis choisir l'appareil dans l'encoche",
        "Ctrl+Maj+E",
    ),
    (
        ic::TRAY,
        "Mettre dans la réserve de l'encoche",
        "Ctrl+Maj+R",
    ),
    (
        ic::PUSH_PIN,
        "Garder un dossier sous la main dans la barre latérale",
        "Clic droit",
    ),
    (
        ic::LOCK,
        "Savoir quel programme bloque un fichier",
        "Clic droit",
    ),
    (ic::LINK, "Taper un chemin", "Ctrl+L"),
    (
        ic::TERMINAL_WINDOW,
        "Terminal ici. Fichiers cachés : Ctrl+H",
        "F4",
    ),
];

fn name(p: &Path) -> String {
    if Some(p) == dirs::home_dir().as_deref() {
        return "Dossier personnel".into();
    }
    p.file_name().map_or(p.display().to_string(), |n| {
        n.to_string_lossy().into_owned()
    })
}
pub fn boxed(id: &str, t: &Theme) -> Modal {
    Modal::new(Id::unique(id)).frame(
        Frame::NONE
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.line))
            .corner_radius(R_PANEL as u8)
            .inner_margin(Margin::same(24)),
    )
}
fn dim(ui: &mut Ui, t: &Theme, s: impl Into<String>) {
    ui.add(Label::new(RichText::new(s).font(regular(12.0)).color(t.dim)).wrap());
}

impl Pane {
    pub(super) fn with(&mut self, p: PathBuf) {
        #[cfg(windows)]
        if let Err(e) = desk::ask_app(&p) {
            self.say(e, true)
        }
        #[cfg(not(windows))]
        {
            let q = p.clone();
            self.later("avec", move || {
                let (m, a, b) = desk::openers(&q);
                Some(News::With(q, m, a, b))
            });
            self.sheet = Some(Sheet::With(With {
                path: p,
                data: None,
                q: String::new(),
                always: false,
                fresh: true,
            }));
        }
    }
    pub(super) fn props(&mut self, paths: Vec<PathBuf>) {
        let p = Props {
            paths,
            size: Default::default(),
            done: Default::default(),
            stop: Default::default(),
        };
        let (v, size, done, stop, c) = (
            p.paths.clone(),
            p.size.clone(),
            p.done.clone(),
            p.stop.clone(),
            self.ctx.clone(),
        );
        spawn("proprietes", move || {
            for p in &v {
                size.fetch_add(ops::weight(p, &|| stop.load(Relaxed)), Relaxed);
            }
            done.store(true, Relaxed);
            c.request_repaint();
        });
        self.sheet = Some(Sheet::Props(p));
    }

    pub(super) fn sheet_ui(&mut self, ui: &Ui, t: &Theme) {
        let Some(mut sh) = self.sheet.take() else {
            return;
        };
        let keep = match &mut sh {
            Sheet::Clash { src, mv, d, taken } => match clash_ui(ui, t, d, taken, src.len()) {
                Some(Some(how)) => {
                    let (s, d) = (std::mem::take(src), std::mem::take(d));
                    self.start(s, *mv, d, how);
                    false
                }
                Some(None) => false,
                None => true,
            },
            Sheet::With(w) => self.with_ui(ui, t, w),
            Sheet::Props(p) => self.props_ui(ui, t, p),
            Sheet::Purge(v) => self.purge_ui(ui, t, v),
            Sheet::Help => {
                let m = boxed("aide", t).show(ui, |ui| {
                    ui.set_width(600.0);
                    ui.label(RichText::new("Tout ce qu'on peut faire ici").font(semi(15.0)));
                    ui.add_space(8.0);
                    for (g, s, k) in HELP {
                        let (r, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                        text(
                            ui.painter(),
                            pos2(r.left() + 10.0, r.center().y),
                            Align2::CENTER_CENTER,
                            g,
                            icon(18.0),
                            t.accent,
                        );
                        text(
                            ui.painter(),
                            pos2(r.left() + 32.0, r.center().y),
                            Align2::LEFT_CENTER,
                            s,
                            regular(13.0),
                            t.text,
                        );
                        text(
                            ui.painter(),
                            r.right_center(),
                            Align2::RIGHT_CENTER,
                            k,
                            semi(12.0),
                            t.dim,
                        );
                    }
                    ui.add_space(8.0);
                    button(ui, "", "Compris", true, t).clicked()
                });
                !(m.inner || m.should_close())
            }
        };
        if keep {
            self.sheet = Some(sh)
        }
    }

    fn with_ui(&mut self, ui: &Ui, t: &Theme, w: &mut With) -> bool {
        let mut pick: Option<App> = None;
        let m = boxed("avec", t).show(ui, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new(format!("Ouvrir « {} » avec", name(&w.path))).font(semi(15.0)));
            ui.add_space(4.0);
            let e = ui.add(
                TextEdit::singleline(&mut w.q)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(8, 8))
                    .background_color(t.raised)
                    .hint_text("Chercher une application"),
            );
            if std::mem::take(&mut w.fresh) {
                e.request_focus()
            }
            let Some((kind, fit, rest)) = &w.data else {
                dim(ui, t, "Lecture des applications…");
                return;
            };
            let f = crate::index::fold(w.q.trim());
            let ok = |a: &&App| {
                f.is_empty()
                    || crate::index::fold(&a.name).contains(&f)
                    || crate::index::fold(&a.hint).contains(&f)
            };
            let (a, b): (Vec<&App>, Vec<&App>) = (
                fit.iter().filter(ok).collect(),
                rest.iter().filter(ok).collect(),
            );
            let n = a.len();
            let all: Vec<&App> = a.into_iter().chain(b).collect();
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                pick = all.first().map(|a| (*a).clone())
            }
            ScrollArea::vertical()
                .max_height(320.0)
                .auto_shrink([false, true])
                .show_rows(ui, 38.0, all.len(), |ui, rows| {
                    for i in rows {
                        let app = all[i];
                        let (r, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 6.0, 38.0),
                            Sense::click(),
                        );
                        rr(
                            ui.painter(),
                            r,
                            R_CTRL,
                            t.raised
                                .gamma_multiply(if resp.hovered() { 1.0 } else { 0.0 }),
                        );
                        let q = Rect::from_center_size(
                            pos2(r.left() + 22.0, r.center().y),
                            Vec2::splat(24.0),
                        );
                        match self.img.get(&format!("icon:{}", app.icon), 64) {
                            Some(x) => cover(ui.painter(), q, 0.0, &x, 1.0),
                            None => {
                                text(
                                    ui.painter(),
                                    q.center(),
                                    Align2::CENTER_CENTER,
                                    ic::APP_WINDOW,
                                    icon(18.0),
                                    t.dim,
                                );
                            }
                        }
                        let a = text_clip(
                            ui.painter(),
                            pos2(r.left() + 44.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &app.name,
                            if i < n { semi(13.0) } else { regular(13.0) },
                            t.text,
                            r.width() * 0.5,
                        );
                        text_clip(
                            ui.painter(),
                            pos2(a.right() + 10.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &app.hint,
                            regular(12.0),
                            t.dim,
                            r.right() - a.right() - 20.0,
                        );
                        if resp.clicked() {
                            pick = Some(app.clone())
                        }
                    }
                });
            if all.is_empty() {
                dim(ui, t, "Aucune application de ce nom")
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                toggle(ui, &mut w.always, t);
                ui.label(RichText::new("Toujours, pour ce type de fichier").font(regular(13.0)))
                    .on_hover_text(kind);
            });
        });
        let Some(a) = pick else {
            return !m.should_close();
        };
        let mut bad = None;
        if w.always
            && let Some((k, ..)) = &w.data
        {
            bad = desk::always(k, &a).err()
        }
        if let Err(e) = crate::sys::launch(&a.with_files(std::slice::from_ref(&w.path))) {
            bad = Some(e)
        }
        if let Some(e) = bad {
            self.say(e, true)
        }
        false
    }

    fn props_ui(&mut self, ui: &Ui, t: &Theme, p: &Props) -> bool {
        let one = if let [p] = &p.paths[..] {
            Some(p)
        } else {
            None
        };
        #[cfg_attr(windows, allow(unused_mut))]
        let mut bad: Option<String> = None;
        let m = boxed("proprietes", t).show(ui, |ui| {
            ui.set_width(420.0);
            ui.add(
                Label::new(
                    RichText::new(
                        one.map_or_else(|| format!("{} éléments", p.paths.len()), |p| name(p)),
                    )
                    .font(semi(15.0)),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            let row = |ui: &mut Ui, k: &str, v: String| {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(110.0, 18.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_width(110.0);
                            ui.label(RichText::new(k).font(regular(12.0)).color(t.dim))
                        },
                    );
                    ui.add(
                        Label::new(RichText::new(v).font(regular(13.0)))
                            .wrap()
                            .selectable(true),
                    );
                });
            };
            if let Some(d) = p.paths[0].parent() {
                row(ui, "Dans", d.display().to_string())
            }
            let n = p.size.load(Relaxed);
            row(
                ui,
                "Taille",
                if p.done.load(Relaxed) {
                    human(n)
                } else {
                    "Calcul…".into()
                },
            );
            if !p.done.load(Relaxed) {
                ui.ctx().request_repaint_after_secs(0.2)
            }
            let Some((one, m)) = one.and_then(|p| Some((p, p.symlink_metadata().ok()?))) else {
                return;
            };
            if let Ok(l) = std::fs::read_link(one) {
                row(ui, "Lien vers", l.display().to_string())
            }
            row(ui, "Modifié", when(m.modified().ok()));
            if let Ok(c) = m.created() {
                row(ui, "Créé", when(Some(c)))
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::{MetadataExt, PermissionsExt};
                let mode = m.permissions().mode();
                let who = |s: u32| match (mode >> s) & 0o7 {
                    0 => "rien",
                    4 | 5 => "lire",
                    6 | 7 => "lire et modifier",
                    _ => "partiel",
                };
                if !m.is_symlink() {
                    row(
                        ui,
                        "Droits",
                        format!(
                            "Toi : {}. Groupe : {}. Autres : {}.",
                            who(6),
                            who(3),
                            who(0)
                        )
                        .replace(
                            "Toi",
                            if m.uid() == unsafe { libc::getuid() } {
                                "Toi"
                            } else {
                                "Propriétaire"
                            },
                        ),
                    )
                }
                if m.is_file() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let mut on = mode & 0o100 != 0;
                        if toggle(ui, &mut on, t).changed() {
                            // Qui peut lire peut lancer, comme « chmod +x ».
                            let mode = if on {
                                mode | ((mode & 0o444) >> 2)
                            } else {
                                mode & !0o111
                            };
                            bad = std::fs::set_permissions(
                                one,
                                std::fs::Permissions::from_mode(mode),
                            )
                            .err()
                            .map(|e| e.to_string());
                        }
                        ui.label(
                            RichText::new("Peut se lancer comme un programme").font(regular(13.0)),
                        );
                    });
                }
            }
        });
        if let Some(e) = bad {
            self.say(e, true)
        }
        !m.should_close() && !(ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.alt))
    }

    // ---------- corbeille ----------
    pub(super) fn open_bin(&mut self) {
        if self.bin.is_none() {
            self.bin = Some(Bin::default())
        }
        self.later("corbeille", || Some(News::Bin(read_bin())));
    }
    fn restore(&mut self, v: Vec<TrashItem>) {
        if v.is_empty() {
            return;
        }
        self.job(
            format!("Restauration de {}", elems(v.len())),
            format!("{} remis à leur place", elems(v.len())),
            move |g| {
                let (mut back, mut errs) = (vec![], vec![]);
                // Un par un : une place reprise entre-temps n'empêche pas les autres de revenir.
                for i in v {
                    if g.cancel.load(Relaxed) {
                        break;
                    }
                    let p = i.original_path();
                    match os_limited::restore_all([i]) {
                        Ok(()) => back.push(p),
                        Err(trash::Error::RestoreCollision { .. }) => {
                            errs.push(format!("« {} » existe déjà à son ancienne place", name(&p)))
                        }
                        Err(e) => errs.push(e.to_string()),
                    }
                }
                ((!back.is_empty()).then_some(Undo::Made(back)), errs)
            },
        );
    }
    pub(super) fn bin_keys(&mut self, ui: &Ui) {
        let k = |k| ui.input(|i| i.key_pressed(k));
        let Some(b) = &mut self.bin else { return };
        if k(Key::A) && ui.input(|i| i.modifiers.command) {
            b.sel = (0..b.items.as_ref().map_or(0, Vec::len)).collect()
        }
        let v = b.chosen();
        if k(Key::Enter) {
            self.restore(v)
        } else if k(Key::Delete) {
            if !v.is_empty() {
                self.sheet = Some(Sheet::Purge(v))
            }
        } else if k(Key::Escape)
            || k(Key::Backspace)
            || (ui.input(|i| i.modifiers.alt) && (k(Key::ArrowLeft) || k(Key::ArrowUp)))
        {
            self.bin = None
        } else if k(Key::Z) && ui.input(|i| i.modifiers.command) {
            self.undo()
        } else if k(Key::F5) {
            self.open_bin()
        }
    }
    pub(super) fn bin_ui(&mut self, ui: &mut Ui, t: &Theme) {
        if self.active {
            self.keys(ui, 1)
        }
        let Some(mut b) = self.bin.take() else { return };
        let full = ui.available_rect_before_wrap();
        let (mut back, mut purge) = (vec![], vec![]);
        let items = b.items.clone().unwrap_or_default();
        let bar = full.with_max_y(full.top() + 40.0);
        let s = if b.items.is_none() {
            "Lecture…".into()
        } else if b.sel.is_empty() {
            elems(items.len())
        } else {
            format!("{} sélectionné(s)", b.sel.len())
        };
        text(
            ui.painter(),
            pos2(bar.left() + 8.0, bar.center().y),
            Align2::LEFT_CENTER,
            s,
            semi(13.0),
            t.dim,
        );
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(bar)
                .layout(Layout::right_to_left(Align::Center)),
        );
        if !items.is_empty() {
            if b.sel.is_empty() {
                if button(&mut u, ic::TRASH, "Vider…", false, t).clicked() {
                    purge = items.iter().map(|i| i.it.clone()).collect()
                }
            } else {
                if button(&mut u, ic::ARROW_COUNTER_CLOCKWISE, "Restaurer", true, t).clicked() {
                    back = b.chosen()
                }
                if button(&mut u, "", "Supprimer définitivement…", false, t).clicked() {
                    purge = b.chosen()
                }
            }
        }
        let view = Rect::from_min_max(
            pos2(full.left(), bar.bottom() + 6.0),
            full.max - vec2(0.0, 30.0),
        );
        if items.is_empty() && b.items.is_some() {
            text(
                ui.painter(),
                view.center() - vec2(0.0, 24.0),
                Align2::CENTER_CENTER,
                ic::TRASH,
                icon(44.0),
                t.line,
            );
            text(
                ui.painter(),
                view.center() + vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                b.err.as_deref().unwrap_or("La corbeille est vide"),
                regular(13.0),
                t.dim,
            );
        }
        let wide = view.width() > 560.0;
        let mut u = ui.new_child(UiBuilder::new().max_rect(view).id_salt("corbeille"));
        u.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).show_rows(
            &mut u,
            34.0,
            items.len(),
            |ui, rows| {
                for i in rows {
                    let e = &items[i];
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(ui.available_width() - 4.0, 34.0),
                        Sense::click(),
                    );
                    let r = r.with_max_y(r.bottom() - 2.0);
                    rr(
                        ui.painter(),
                        r,
                        R_CTRL,
                        if b.sel.contains(&i) {
                            t.accent.gamma_multiply(0.22)
                        } else {
                            t.surface.gamma_multiply(resp.hovered() as u8 as f32)
                        },
                    );
                    let y = r.center().y;
                    text(
                        ui.painter(),
                        pos2(r.left() + 22.0, y),
                        Align2::CENTER_CENTER,
                        kind_icon(Path::new(&e.name), e.dir),
                        if e.dir { icon_fill(18.0) } else { icon(18.0) },
                        if e.dir { t.accent } else { t.dim },
                    );
                    let end = r.right() - if wide { 260.0 } else { 90.0 };
                    let a = text_clip(
                        ui.painter(),
                        pos2(r.left() + 44.0, y),
                        Align2::LEFT_CENTER,
                        &e.name,
                        regular(13.0),
                        t.text,
                        (end - r.left() - 60.0) * 0.6,
                    );
                    text_clip(
                        ui.painter(),
                        pos2(a.right() + 10.0, y),
                        Align2::LEFT_CENTER,
                        &e.from,
                        regular(12.0),
                        t.dim,
                        end - a.right() - 20.0,
                    );
                    if wide {
                        text(
                            ui.painter(),
                            pos2(end, y),
                            Align2::LEFT_CENTER,
                            when(e.at),
                            regular(12.0),
                            t.dim,
                        );
                    }
                    text(
                        ui.painter(),
                        pos2(r.right() - 86.0, y),
                        Align2::LEFT_CENTER,
                        &e.size,
                        regular(12.0),
                        t.dim,
                    );
                    if resp.clicked() || (resp.secondary_clicked() && !b.sel.contains(&i)) {
                        let m = ui.input(|i| i.modifiers);
                        if m.shift {
                            b.sel = (b.anchor.min(i)..=b.anchor.max(i)).collect()
                        } else if m.command {
                            if !b.sel.remove(&i) {
                                b.sel.insert(i);
                            }
                            b.anchor = i
                        } else {
                            b.sel = [i].into();
                            b.anchor = i
                        }
                    }
                    resp.context_menu(|ui| {
                        if ui
                            .button(format!("{}   Restaurer", ic::ARROW_COUNTER_CLOCKWISE))
                            .clicked()
                        {
                            back = b.chosen();
                            ui.close()
                        }
                        if ui
                            .button(format!("{}   Supprimer définitivement…", ic::TRASH))
                            .clicked()
                        {
                            purge = b.chosen();
                            ui.close()
                        }
                    });
                }
            },
        );
        self.bin = Some(b);
        self.status(ui, t, full);
        self.restore(back);
        if !purge.is_empty() {
            self.sheet = Some(Sheet::Purge(purge))
        }
    }
    fn purge_ui(&mut self, ui: &Ui, t: &Theme, v: &mut Vec<TrashItem>) -> bool {
        let m = boxed("vider", t).show(ui, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new(if let [i] = &v[..] {
                    format!("Supprimer « {} » pour de bon ?", i.name.to_string_lossy())
                } else {
                    format!("Supprimer {} éléments pour de bon ?", v.len())
                })
                .font(semi(15.0)),
            );
            ui.label(
                RichText::new("C'est la seule action de Fichiers qui ne s'annule pas.")
                    .color(t.warn),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                (
                    button(ui, "", "Annuler", true, t).clicked(),
                    button(ui, ic::TRASH, "Supprimer", false, t).clicked(),
                )
            })
            .inner
        });
        if m.inner.1 {
            let v = std::mem::take(v);
            self.job(
                format!("Suppression de {}", elems(v.len())),
                format!(
                    "{} {} pour de bon",
                    elems(v.len()),
                    past("supprimé", v.len())
                ),
                move |g| {
                    (
                        None,
                        v.iter()
                            .take_while(|_| !g.cancel.load(Relaxed))
                            .filter_map(|i| {
                                os_limited::purge_all([i])
                                    .err()
                                    .map(|e| format!("{} : {e}", i.name.to_string_lossy()))
                            })
                            .collect(),
                    )
                },
            );
            return false;
        }
        !(m.inner.0 || m.should_close())
    }
}

/// `Some(None)` : on renonce. `Some(Some(…))` : le choix fait.
fn clash_ui(ui: &Ui, t: &Theme, d: &Path, taken: &[PathBuf], all: usize) -> Option<Option<Clash>> {
    let mut out = None;
    let m = boxed("pris", t).show(ui, |ui| {
        ui.set_width(520.0);
        let dirs = taken.iter().any(|p| ops::real_dir(p) && ops::real_dir(&d.join(p.file_name().unwrap_or_default())));
        ui.add(Label::new(RichText::new(if let [p] = taken { format!("« {} » existe déjà dans « {} »", name(p), name(d)) } else { format!("{} éléments existent déjà dans « {} »", taken.len(), name(d)) }).font(semi(15.0))).wrap());
        ui.add_space(4.0);
        if let [p] = taken {
            let say = |p: &Path| p.metadata().ok().map(|m| if m.is_dir() { when(m.modified().ok()) } else { format!("{}, {}", human(m.len()), when(m.modified().ok())) }).unwrap_or_default();
            let to = d.join(p.file_name().unwrap_or_default());
            let newer = |a: &Path, b: &Path| matches!((a.metadata().and_then(|m| m.modified()), b.metadata().and_then(|m| m.modified())), (Ok(a), Ok(b)) if a > b);
            dim(ui, t, format!("Celui qui arrive : {}{}", say(p), if newer(p, &to) { ", plus récent" } else { "" }));
            dim(ui, t, format!("Celui déjà là : {}{}", say(&to), if newer(&to, p) { ", plus récent" } else { "" }));
        } else { for p in taken.iter().take(4) { dim(ui, t, name(p)) } if taken.len() > 4 { dim(ui, t, format!("et {} autres", taken.len() - 4)) } }
        ui.add_space(8.0);
        let mut line = |ui: &mut Ui, g: &str, l: &str, sub: &str, how: Clash, main: bool| {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(170.0, 32.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(170.0); if button(ui, g, l, main, t).clicked() { out = Some(Some(how)) } });
                dim(ui, t, sub);
            });
        };
        line(ui, ic::COPY, "Garder les deux", "Le nouveau prend un numéro.", Clash::Both, true);
        if dirs { line(ui, ic::FOLDER_OPEN, "Fusionner", "Les dossiers se mélangent. Les fichiers différents de même nom restent tous les deux.", Clash::Merge, false) }
        line(ui, ic::ARROW_CLOCKWISE, "Remplacer", if dirs { "Le dossier déjà là part entier à la corbeille." } else { "Celui déjà là part à la corbeille." }, Clash::Replace, false);
        if all > taken.len() { line(ui, ic::SKIP_FORWARD, "Ignorer", "Seuls les autres passent.", Clash::Skip, false) }
        ui.add_space(4.0);
        if button(ui, "", "Annuler", false, t).clicked() { out = Some(None) }
        if ui.input(|i| i.key_pressed(Key::Enter)) { out = Some(Some(Clash::Both)) }
    });
    out.or_else(|| m.should_close().then_some(None))
}
