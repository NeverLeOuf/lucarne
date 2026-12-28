//! Notes : onglets, brouillons conservés automatiquement, vrais fichiers si on veut.
use super::{Tool, theme};
use crate::{icons as ic, state::*, theme::*, ui::*};
use egui::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime},
};

#[derive(Serialize, Deserialize, Clone, Default)]
struct Doc {
    path: Option<PathBuf>,
    text: String,
    #[serde(default)]
    dirty: bool,
    #[serde(default)]
    crlf: bool,
    /// Même onglet d'une fenêtre à l'autre, et d'une ouverture à l'autre.
    #[serde(default)]
    uid: u64,
    /// Changé ici depuis le dernier enregistrement de la session.
    #[serde(skip)]
    touched: bool,
    /// Déjà présent dans la session sur le disque.
    #[serde(skip)]
    synced: bool,
}
fn uid() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let t = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    (t ^ ((std::process::id() as u64) << 40))
        .wrapping_add(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
        .max(1)
}
fn blank() -> Doc {
    Doc {
        uid: uid(),
        ..Default::default()
    }
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Session {
    docs: Vec<Doc>,
    cur: usize,
    mono: bool,
    size: f32,
}

/// Les brouillons, tels que la dernière session les a gardés, et le nombre de vrais fichiers ouverts à côté, laissés de côté.
/// Ne touche à rien, même si la session est illisible.
pub fn drafts() -> (Vec<String>, usize) {
    drafts_in(&data_dir().join("notes.json"))
}
/// Garde ce texte dans un nouveau brouillon. Une fenêtre de Notes ouverte le montre dès qu'on y revient.
pub fn add(text: &str) -> bool {
    add_in(&data_dir().join("notes.json"), text)
}
fn add_in(p: &Path, text: &str) -> bool {
    let mut st: Session = crate::state::load(p);
    let text = text.trim_end().replace("\r\n", "\n");
    // Deux fois le même texte ne fait pas deux notes : la première revient devant.
    st.cur = match st
        .docs
        .iter()
        .position(|d| d.path.is_none() && d.text.trim_end() == text)
    {
        Some(i) => i,
        None => {
            st.docs
                .retain(|d| d.path.is_some() || !d.text.trim().is_empty());
            st.docs.push(Doc { text, ..blank() });
            st.docs.len() - 1
        }
    };
    save(p, &st)
}
fn drafts_in(p: &Path) -> (Vec<String>, usize) {
    let st: Session = std::fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let (files, mine): (Vec<Doc>, Vec<Doc>) = st.docs.into_iter().partition(|d| d.path.is_some());
    (
        mine.into_iter()
            .map(|d| d.text)
            .filter(|t| !t.trim().is_empty())
            .collect(),
        files.len(),
    )
}

pub struct Notes {
    s: S,
    file: PathBuf,
    st: Session,
    saved: Instant,
    pending: bool,
    ask: Option<(bool, String)>,
    msg: Option<(String, bool, Instant)>,
    find: Option<String>,
    sure: Option<(u64, usize)>, // la note qu'on a déjà voulu fermer
    shut: Vec<Doc>,             // fermées, à rouvrir
    #[allow(clippy::type_complexity)]
    picked: Arc<Mutex<Option<(bool, u64, Result<Option<PathBuf>, String>)>>>,
    last_find: usize,
    closed: HashSet<u64>,
    seen: Option<SystemTime>,
    shown: u64,
}

fn stamp(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}
fn load(p: &Path) -> Result<Doc, String> {
    if std::fs::metadata(p).map_err(|e| super::plain(&e))?.len() > 20 << 20 {
        return Err("Fichier trop gros pour Notes (20 Mo au plus)".into());
    }
    let t = String::from_utf8(std::fs::read(p).map_err(|e| super::plain(&e))?)
        .map_err(|_| "Ce fichier n'est pas du texte")?;
    let crlf = t.contains("\r\n");
    Ok(Doc {
        path: Some(p.into()),
        text: if crlf { t.replace("\r\n", "\n") } else { t },
        dirty: false,
        crlf,
        uid: uid(),
        ..Default::default()
    })
}
impl Notes {
    pub fn new(ctx: &Context, s: &S, arg: &str) -> Notes {
        Self::with(ctx, s, arg, data_dir().join("notes.json"))
    }
    fn with(_: &Context, s: &S, arg: &str, file: PathBuf) -> Notes {
        let seen = stamp(&file);
        // Illisible, le fichier est gardé en .bak : les brouillons ne s'effacent pas en silence.
        let st: Session = crate::state::load(&file);
        let mut n = Notes {
            s: s.clone(),
            file,
            st,
            closed: Default::default(),
            seen,
            shown: 0,
            saved: Instant::now(),
            pending: false,
            ask: None,
            msg: None,
            find: None,
            sure: None,
            shut: vec![],
            picked: Default::default(),
            last_find: 0,
        };
        if n.st.size < 8.0 {
            n.st.size = 15.0
        }
        // Un fichier non modifié est relu : il a pu changer entre-temps.
        for d in &mut n.st.docs {
            if d.uid == 0 {
                d.uid = uid()
            }
            d.synced = true;
            if !d.dirty
                && let Some(p) = &d.path
                && let Ok(x) = load(p)
            {
                (d.text, d.crlf) = (x.text, x.crlf)
            }
        }
        if !arg.is_empty() {
            n.open(Path::new(arg))
        }
        if n.st.docs.is_empty() {
            n.st.docs.push(blank())
        }
        n.st.cur = n.st.cur.min(n.st.docs.len() - 1);
        n
    }
    fn open(&mut self, p: &Path) {
        let p = std::path::absolute(p).unwrap_or(p.into());
        if let Some(i) = self
            .st
            .docs
            .iter()
            .position(|d| d.path.as_ref() == Some(&p))
        {
            self.st.cur = i;
            return;
        }
        match load(&p) {
            Ok(d) => {
                self.st.docs.push(d);
                self.st.cur = self.st.docs.len() - 1;
                self.pending = true
            }
            Err(e) => self.msg = Some((e, true, Instant::now())),
        }
    }
    fn write(&mut self, to: Option<PathBuf>) {
        let d = &mut self.st.docs[self.st.cur];
        let Some(p) = to.or(d.path.clone()) else {
            self.ask = Some((
                true,
                dirs::document_dir()
                    .unwrap_or_default()
                    .join("note.txt")
                    .display()
                    .to_string(),
            ));
            return;
        };
        let t = if d.crlf {
            d.text.replace('\n', "\r\n")
        } else {
            d.text.clone()
        };
        // Écriture directe : conserve les liens et les droits du fichier.
        match std::fs::write(&p, t) {
            Ok(()) => {
                self.msg = Some((
                    format!("Enregistré dans {}", p.display()),
                    false,
                    Instant::now(),
                ));
                d.path = Some(p);
                d.dirty = false;
                d.touched = true;
                self.pending = true
            }
            Err(e) => {
                let e = format!("Pas enregistré : {}", super::plain(&e));
                self.msg = Some((e, true, Instant::now()))
            }
        }
    }
    /// Enregistre ; une note sans fichier demande d'abord où.
    fn keep(&mut self, c: &Context) {
        if self.st.docs[self.st.cur].path.is_some() {
            self.write(None)
        } else {
            self.choose(true, c)
        }
    }
    /// La fenêtre du bureau fait choisir le fichier. S'il n'en a pas, un champ prend le chemin.
    fn choose(&mut self, save: bool, c: &Context) {
        if cfg!(test) {
            return self.type_path(save);
        }
        let first = self.st.docs[self.st.cur].text.lines().next();
        let name: String = first
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
            .take(40)
            .collect();
        let name = match name.trim() {
            "" => "note.txt".into(),
            n => format!("{n}.txt"),
        };
        let (slot, c) = (self.picked.clone(), c.clone());
        let uid = self.st.docs[self.st.cur].uid;
        crate::services::spawn("choisir", move || {
            let r = if save {
                crate::sys::pick_save("Enregistrer la note", &name)
            } else {
                crate::sys::pick_file("Ouvrir un fichier texte")
            };
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((save, uid, r));
            c.request_repaint()
        });
    }
    fn type_path(&mut self, save: bool) {
        let d = dirs::document_dir().unwrap_or_default();
        let p = d.join(if save { "note.txt" } else { "" });
        self.ask = Some((save, p.display().to_string()))
    }
    /// Ce que la fenêtre du bureau a répondu.
    fn chosen(&mut self) {
        let got = self.picked.lock().unwrap_or_else(|e| e.into_inner()).take();
        match got {
            Some((true, uid, Ok(Some(p)))) => {
                // Un autre onglet a pu passer devant entre-temps.
                if let Some(i) = self.st.docs.iter().position(|d| d.uid == uid) {
                    self.st.cur = i;
                    self.write(Some(p))
                }
            }
            Some((false, _, Ok(Some(p)))) => self.open(&p),
            Some((save, _, Err(_))) => self.type_path(save),
            _ => {}
        }
    }
    fn session(&mut self) {
        if stamp(&self.file) != self.seen {
            self.merge()
        }
        save(&self.file, &self.st);
        for d in &mut self.st.docs {
            (d.touched, d.synced) = (false, true)
        }
        self.seen = stamp(&self.file);
        self.pending = false;
        self.saved = Instant::now();
    }
    /// Une autre fenêtre de Notes a enregistré entre-temps : on réunit, sans rien perdre d'un côté ni de l'autre.
    fn merge(&mut self) {
        let Some(disk) = std::fs::read(&self.file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Session>(&b).ok())
        else {
            return;
        };
        let cur = self.st.docs[self.st.cur].uid;
        let there: HashSet<u64> = disk.docs.iter().map(|d| d.uid).collect();
        // Fermé là-bas, intact ici : il l'est aussi ici, sauf s'il est sous les yeux.
        self.st
            .docs
            .retain(|d| d.uid == cur || d.touched || !d.synced || there.contains(&d.uid));
        for x in disk.docs {
            if x.uid == 0 || self.closed.contains(&x.uid) {
                continue;
            }
            match self.st.docs.iter_mut().find(|d| d.uid == x.uid) {
                Some(d) => {
                    if !d.touched {
                        *d = x
                    }
                }
                None if x.path.is_none() && x.text.trim().is_empty() => {}
                None => self.st.docs.push(x),
            }
        }
        self.st.cur = self.st.docs.iter().position(|d| d.uid == cur).unwrap_or(0);
    }
    fn close_tab(&mut self, i: usize) {
        let d = &self.st.docs[i];
        if d.dirty && !d.text.trim().is_empty() {
            // Un second geste ferme sans garder.
            let sure = (d.uid, d.text.len());
            if self.sure.replace(sure) != Some(sure) {
                self.st.cur = i;
                self.msg = Some((
                    "Pas enregistré. Ferme encore une fois pour jeter cette note".into(),
                    true,
                    Instant::now(),
                ));
                return;
            }
            self.msg = Some((
                "Note fermée. Ctrl+Maj+T la rouvre".into(),
                false,
                Instant::now(),
            ))
        }
        self.closed.insert(d.uid);
        let gone = self.st.docs.remove(i);
        if gone.path.is_some() || !gone.text.trim().is_empty() {
            self.shut.push(gone);
            if self.shut.len() > 10 {
                self.shut.remove(0);
            }
        }
        if self.st.docs.is_empty() {
            self.st.docs.push(blank())
        }
        if self.st.cur > i || self.st.cur >= self.st.docs.len() {
            self.st.cur = self.st.cur.saturating_sub(1)
        }
        self.pending = true;
    }
}
fn title(d: &Doc) -> String {
    d.path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .or_else(|| {
            d.text
                .lines()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().chars().take(24).collect())
        })
        .unwrap_or_else(|| "Nouvelle note".into())
}
impl Tool for Notes {
    fn close(&mut self) {
        self.session()
    }
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        if self.s.get().veiled() {
            CentralPanel::default()
                .frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(24)))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() / 2.0 - 64.0).max(0.0));
                        ui.label(RichText::new(ic::EYE_SLASH).font(icon(28.0)).color(t.dim));
                        ui.add_space(8.0);
                        ui.label(RichText::new("Notes cachées").font(semi(15.0)));
                        ui.label(
                            RichText::new("Ton écran est partagé ou enregistré.")
                                .font(regular(13.0))
                                .color(t.dim),
                        );
                        ui.add_space(16.0);
                        if button(ui, "", "Montrer quand même", false, &t).clicked() {
                            self.s.get().unveil = true
                        }
                    });
                });
            return;
        }
        let c = ui.ctx().clone();
        let cmd = |k| c.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if cmd(Key::S) {
            self.keep(&c)
        }
        self.chosen();
        let back = Modifiers::COMMAND | Modifiers::SHIFT;
        if c.input_mut(|i| i.consume_key(back, Key::T))
            && let Some(mut d) = self.shut.pop()
        {
            // Un nouvel onglet : l'ancien est noté comme fermé dans les autres fenêtres.
            (d.uid, d.touched, d.synced) = (uid(), true, false);
            self.st.docs.push(d);
            self.st.cur = self.st.docs.len() - 1;
            self.sure = None;
            self.pending = true
        }
        if c.input_mut(|i| i.consume_key(back, Key::S)) {
            self.choose(true, &c)
        }
        if cmd(Key::N) || cmd(Key::T) {
            self.st.docs.push(blank());
            self.st.cur = self.st.docs.len() - 1
        }
        if cmd(Key::W) {
            self.close_tab(self.st.cur)
        }
        if cmd(Key::O) {
            self.choose(false, &c)
        }
        if cmd(Key::F) {
            (self.find, self.last_find) = (Some(String::new()), 0)
        }
        if cmd(Key::Tab) {
            self.st.cur = (self.st.cur + 1) % self.st.docs.len()
        }
        for f in c.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .collect::<Vec<_>>()
        }) {
            self.open(&f)
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(12)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let w = ((ui.available_width() - 190.0) / self.st.docs.len() as f32 - 4.0)
                        .clamp(70.0, 190.0);
                    let (mut pick, mut close) = (None, None);
                    for (i, d) in self.st.docs.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
                        let on = fade(ui.ctx(), resp.id, i == self.st.cur, 0.15);
                        rr(
                            ui.painter(),
                            r,
                            R_CTRL,
                            t.surface
                                .gamma_multiply(if resp.hovered() { 1.0 } else { 0.4 })
                                .lerp_to_gamma(t.raised, on),
                        );
                        text_clip(
                            ui.painter(),
                            pos2(r.left() + 12.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &title(d),
                            semi(12.0),
                            t.dim.lerp_to_gamma(t.text, on),
                            w - 44.0,
                        );
                        if d.dirty && d.path.is_some() && !resp.hovered() {
                            ui.painter().circle_filled(
                                pos2(r.right() - 16.0, r.center().y),
                                3.5,
                                t.accent,
                            );
                        } else if icon_btn(
                            ui,
                            pos2(r.right() - 16.0, r.center().y),
                            11.0,
                            ic::X,
                            &t,
                            ("x", i),
                        )
                        .clicked()
                            || resp.middle_clicked()
                        {
                            close = Some(i)
                        }
                        if resp.clicked() {
                            pick = Some(i)
                        }
                    }
                    if let Some(i) = pick {
                        self.st.cur = i
                    }
                    if let Some(i) = close {
                        self.close_tab(i)
                    }
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
                    let y = r.center().y;
                    if icon_btn(ui, pos2(r.left() + 14.0, y), 15.0, ic::PLUS, &t, "plus")
                        .on_hover_text("Nouvelle note (Ctrl+N)")
                        .clicked()
                    {
                        self.st.docs.push(blank());
                        self.st.cur = self.st.docs.len() - 1
                    }
                    if icon_btn(
                        ui,
                        pos2(r.right() - 16.0, y),
                        17.0,
                        ic::FLOPPY_DISK,
                        &t,
                        "save",
                    )
                    .on_hover_text("Enregistrer (Ctrl+S)")
                    .clicked()
                    {
                        self.keep(&c)
                    }
                    if icon_btn(
                        ui,
                        pos2(r.right() - 50.0, y),
                        17.0,
                        ic::FOLDER_OPEN,
                        &t,
                        "open",
                    )
                    .on_hover_text("Ouvrir (Ctrl+O)")
                    .clicked()
                    {
                        self.choose(false, &c)
                    }
                    if icon_btn(ui, pos2(r.right() - 84.0, y), 17.0, ic::TEXT_AA, &t, "mono")
                        .on_hover_text("Chasse fixe")
                        .clicked()
                    {
                        self.st.mono ^= true;
                        self.pending = true
                    }
                });
                ui.add_space(8.0);
                // Saisie d'un chemin (ouvrir / enregistrer) ou recherche
                if let Some((sv, mut p)) = self.ask.take() {
                    let e = ui.add(
                        TextEdit::singleline(&mut p)
                            .desired_width(f32::INFINITY)
                            .font(regular(13.0))
                            .margin(Margin::symmetric(12, 8))
                            .hint_text(if sv {
                                "Enregistrer sous…"
                            } else {
                                "Fichier à ouvrir…"
                            }),
                    );
                    let ok = ui.input(|i| i.key_pressed(Key::Enter));
                    if ok {
                        let q = PathBuf::from(p.trim());
                        if !sv {
                            self.open(&q)
                        } else if q.exists() {
                            self.msg = Some((
                                "Ce fichier existe déjà : choisis un autre nom".into(),
                                true,
                                Instant::now(),
                            ));
                            self.ask = Some((sv, p))
                        } else {
                            self.write(Some(q))
                        }
                    } else if !ui.input(|i| i.key_pressed(Key::Escape)) {
                        if !e.has_focus() {
                            e.request_focus()
                        }
                        self.ask = Some((sv, p))
                    }
                }
                if let Some(mut q) = self.find.take() {
                    let area_id = Id::unique(("texte", self.st.docs[self.st.cur].uid));
                    let e = ui.add(
                        TextEdit::singleline(&mut q)
                            .desired_width(f32::INFINITY)
                            .font(regular(13.0))
                            .margin(Margin::symmetric(12, 8))
                            .hint_text("Chercher, Entrée pour le suivant"),
                    );
                    // La touche est prise ici : laissée à la note, elle remplacerait le mot trouvé par un retour à la ligne.
                    // Après un clic dans la note, Entrée redevient un retour à la ligne.
                    let there = self.last_find > 0
                        && TextEdit::load_state(ui.ctx(), area_id)
                            .and_then(|s| s.cursor.char_range())
                            .is_some_and(|r| {
                                let r = r.as_sorted_char_range();
                                usize::from(r.start) + 1 == self.last_find && !r.is_empty()
                            });
                    let mine = e.has_focus() || e.lost_focus() || there;
                    if mine
                        && !q.is_empty()
                        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                    {
                        // Recherche caractère par caractère : les positions egui sont en caractères.
                        let low = |s: &str| {
                            s.chars()
                                .map(|c| c.to_lowercase().next().unwrap_or(c))
                                .collect::<Vec<_>>()
                        };
                        let (h, n) = (low(&self.st.docs[self.st.cur].text), low(&q));
                        let at = |from: usize| {
                            (from..h.len().saturating_sub(n.len() - 1))
                                .find(|i| h[*i..].starts_with(&n))
                        };
                        if let Some(i) = at(self.last_find).or_else(|| at(0)) {
                            self.last_find = i + 1;
                            let mut st =
                                TextEdit::load_state(ui.ctx(), area_id).unwrap_or_default();
                            st.cursor.set_char_range(Some(text::CCursorRange::two(
                                text::CCursor::new(i),
                                text::CCursor::new(i + n.len()),
                            )));
                            TextEdit::store_state(ui.ctx(), area_id, st);
                            ui.memory_mut(|m| m.request_focus(area_id));
                        } else {
                            self.msg = Some(("Introuvable".into(), true, Instant::now()))
                        }
                        self.find = Some(q);
                    } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.last_find = 0
                    } else {
                        if !e.has_focus() && self.last_find == 0 {
                            e.request_focus()
                        }
                        self.find = Some(q)
                    }
                }
                let area_id = Id::unique(("texte", self.st.docs[self.st.cur].uid));
                let full = ui.available_rect_before_wrap();
                let body = full.with_max_y(full.bottom() - 26.0);
                rr(ui.painter(), body, R_CARD, t.surface);
                let font = if self.st.mono {
                    FontId::monospace(self.st.size)
                } else {
                    regular(self.st.size)
                };
                let mut u = ui.new_child(UiBuilder::new().max_rect(body.shrink2(vec2(20.0, 16.0))));
                let d = &mut self.st.docs[self.st.cur];
                ScrollArea::vertical()
                    .id_salt(d.uid)
                    .auto_shrink(false)
                    .show(&mut u, |ui| {
                        let e = ui.add_sized(
                            ui.available_size(),
                            TextEdit::multiline(&mut d.text)
                                .id(area_id)
                                .frame(Frame::NONE)
                                .font(font)
                                .margin(Margin::symmetric(16, 8))
                                .desired_width(f32::INFINITY)
                                .lock_focus(true)
                                .hint_text(
                                    RichText::new("Écris ici. Tout est gardé automatiquement.")
                                        .color(t.dim),
                                ),
                        );
                        if e.changed() {
                            d.dirty = true;
                            d.touched = true;
                            self.pending = true
                        }
                        // Une note qui s'affiche est prête à écrire, sans clic.
                        if self.shown != d.uid && self.find.is_none() && self.ask.is_none() {
                            self.shown = d.uid;
                            e.request_focus()
                        }
                    });
                let y = full.bottom() - 10.0;
                let words = d.text.split_whitespace().count();
                let many = |n: usize, s: &str| format!("{n} {s}{}", if n > 1 { "s" } else { "" });
                if words > 0 {
                    text(
                        ui.painter(),
                        pos2(full.left() + 8.0, y),
                        Align2::LEFT_CENTER,
                        format!(
                            "{}   ·   {}   ·   {}",
                            many(words, "mot"),
                            many(d.text.lines().count(), "ligne"),
                            many(d.text.chars().count(), "caractère")
                        ),
                        regular(12.0),
                        t.dim,
                    );
                }
                if let Some((m, bad, at)) = &self.msg
                    && at.elapsed().as_secs() < 5
                {
                    text_clip(
                        ui.painter(),
                        pos2(full.right() - 8.0, y),
                        Align2::RIGHT_CENTER,
                        m,
                        semi(12.0),
                        if *bad { t.warn } else { t.accent },
                        full.width() * 0.6,
                    );
                    ui.ctx().request_repaint_after_secs(1.0)
                }
            });
        let z = c.input(|i| {
            if i.modifiers.command {
                i.smooth_scroll_delta().y
            } else {
                0.0
            }
        });
        if z != 0.0 {
            self.st.size = (self.st.size + z * 0.02).clamp(9.0, 40.0);
            self.pending = true
        }
        // On revient à la fenêtre : une note gardée entre-temps depuis la barre y est déjà.
        let back = c.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        if back && stamp(&self.file) != self.seen {
            self.session()
        }
        // Brouillon enregistré au plus toutes les deux secondes.
        if self.pending {
            if self.saved.elapsed().as_secs() >= 2 {
                self.session()
            } else {
                c.request_repaint_after_secs(2.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(n: &mut Notes, t: &str) {
        n.st.docs.push(Doc {
            text: t.into(),
            dirty: true,
            touched: true,
            ..blank()
        });
        n.st.cur = n.st.docs.len() - 1
    }
    fn textes(n: &Notes) -> Vec<&str> {
        let mut v: Vec<&str> =
            n.st.docs
                .iter()
                .map(|d| d.text.as_str())
                .filter(|t| !t.is_empty())
                .collect();
        v.sort();
        v
    }
    #[test]
    fn deux_fenetres_sans_perte() {
        let d = std::env::temp_dir().join(format!("lucarne-notes2-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("s.json");
        let (c, s) = (Context::default(), Shared::demo());
        let open = || Notes::with(&c, &s, "", f.clone());
        let mut a = open();
        note(&mut a, "commun");
        a.session();
        let mut b = open();
        note(&mut a, "de A");
        a.session();
        std::thread::sleep(std::time::Duration::from_millis(20));
        note(&mut b, "de B");
        b.session();
        assert_eq!(textes(&open()), ["commun", "de A", "de B"]);
        // Modifié dans B, resté ouvert dans A : la version de B gagne.
        let i = b.st.docs.iter().position(|d| d.text == "commun").unwrap();
        (b.st.docs[i].text, b.st.docs[i].touched) = ("commun, suite".into(), true);
        std::thread::sleep(std::time::Duration::from_millis(20));
        b.session();
        std::thread::sleep(std::time::Duration::from_millis(20));
        a.session();
        assert_eq!(textes(&open()), ["commun, suite", "de A", "de B"]);
        // Vidé puis fermé dans A : B ne le ressuscite pas.
        let i = a.st.docs.iter().position(|d| d.text == "de A").unwrap();
        a.st.docs[i].text.clear();
        a.close_tab(i);
        a.session();
        std::thread::sleep(std::time::Duration::from_millis(20));
        b.session();
        assert_eq!(textes(&open()), ["commun, suite", "de B"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Une copie gardée depuis la barre rejoint les brouillons, une seule fois, même si Notes est ouvert.
    #[test]
    fn note_depuis_la_barre() {
        let d = std::env::temp_dir().join(format!("lucarne-notes4-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("s.json");
        let (c, s) = (Context::default(), Shared::demo());
        let mut a = Notes::with(&c, &s, "", f.clone());
        note(&mut a, "déjà là");
        a.session();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(add_in(&f, "copié\r\nailleurs\n") && add_in(&f, "copié\nailleurs"));
        // Fermé, Notes s'ouvrira dessus.
        let b = Notes::with(&c, &s, "", f.clone());
        assert_eq!(textes(&b), ["copié\nailleurs", "déjà là"]);
        assert_eq!(b.st.docs[b.st.cur].text, "copié\nailleurs");
        // Ouvert, il la reçoit sans quitter la note qu'on écrit.
        a.session();
        assert_eq!(textes(&a), ["copié\nailleurs", "déjà là"]);
        assert_eq!(a.st.docs[a.st.cur].text, "déjà là");
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Chercher un mot puis « Entrée » plusieurs fois ne touche pas au texte ; fermer deux fois jette, et se rattrape.
    #[test]
    fn chercher_sans_abimer() {
        let d = std::env::temp_dir().join(format!("lucarne-notes5-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (c, s) = (Context::default(), Shared::demo());
        let mut n = Notes::with(&c, &s, "", d.join("s.json"));
        note(&mut n, "pain, lait, pain");
        let image = |n: &mut Notes, ev: Vec<egui::Event>| {
            let raw = RawInput {
                events: ev,
                focused: true,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 500.0))),
                ..Default::default()
            };
            c.run_ui(raw, |ui| n.ui(ui)).textures_delta.clear();
        };
        let enter = || egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        image(&mut n, vec![]);
        n.find = Some(String::new());
        image(&mut n, vec![]);
        image(&mut n, vec![egui::Event::Text("pain".into())]);
        for at in [1, 13, 1] {
            image(&mut n, vec![enter()]);
            image(&mut n, vec![]);
            assert_eq!(n.last_find, at);
        }
        assert_eq!(n.st.docs[n.st.cur].text, "pain, lait, pain");
        // Chercher autre chose : la frappe va au champ, pas sur le mot trouvé.
        let mut find = enter();
        if let egui::Event::Key { key, modifiers, .. } = &mut find {
            (*key, *modifiers) = (Key::F, Modifiers::COMMAND)
        }
        image(&mut n, vec![find]);
        image(&mut n, vec![]);
        image(&mut n, vec![egui::Event::Text("lait".into())]);
        assert_eq!(n.st.docs[n.st.cur].text, "pain, lait, pain");
        image(&mut n, vec![enter()]);
        assert_eq!(n.last_find, 7);
        // Recherche fermée, la touche écrit de nouveau dans la note.
        n.find = None;
        image(&mut n, vec![enter()]);
        assert_eq!(n.st.docs[n.st.cur].text, "pain, \n, pain");
        let (i, all) = (n.st.cur, n.st.docs.len());
        n.close_tab(i);
        assert_eq!(n.st.docs.len(), all, "la première fois, il prévient");
        n.close_tab(i);
        assert_eq!(n.shut.len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn session_illisible_gardee() {
        let d = std::env::temp_dir().join(format!("lucarne-notes3-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("s.json");
        std::fs::write(&f, "{ abîmé").unwrap();
        Notes::with(&Context::default(), &Shared::demo(), "", f.clone()).session();
        assert_eq!(
            std::fs::read_to_string(f.with_extension("json.bak")).unwrap(),
            "{ abîmé"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn brouillon_et_fins_de_ligne() {
        let d = std::env::temp_dir().join(format!("lucarne-notes-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (f, sess) = (d.join("a.txt"), d.join("s.json"));
        std::fs::write(&f, "un\r\ndeux\r\n").unwrap();
        let (c, s) = (Context::default(), Shared::demo());
        let mut n = Notes::with(&c, &s, f.to_str().unwrap(), sess.clone());
        let i = n.st.cur;
        assert_eq!(n.st.docs[i].text, "un\ndeux\n");
        n.st.docs[i].text.push_str("trois");
        n.st.docs[i].dirty = true;
        n.close();
        // le brouillon survit, le fichier n'est pas touché tant qu'on n'enregistre pas
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "un\r\ndeux\r\n");
        let mut n = Notes::with(&c, &s, "", sess);
        n.st.cur =
            n.st.docs
                .iter()
                .position(|d| d.path.as_ref() == Some(&f))
                .unwrap();
        assert!(n.st.docs[n.st.cur].text.ends_with("trois"));
        n.close_tab(n.st.cur);
        assert!(
            n.st.docs.iter().any(|d| d.path.as_ref() == Some(&f)),
            "un onglet modifié ne se ferme pas"
        );
        n.write(None);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "un\r\ndeux\r\ntrois");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
