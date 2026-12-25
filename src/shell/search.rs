//! Recherche (Alt+Espace), changement de fenêtre et presse-papiers.
use super::*;
use crate::{index::{self, Kind}, query::{self, Intent}};

const ROW: f32 = 46.0;
const HEAD: f32 = 58.0;
const MAX: usize = 9;
const DIGITS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];

#[derive(Clone)]
enum Do { Act(Action), Intent(Intent), Go(Open) }
#[derive(Clone)]
struct Item { glyph: &'static str, tex: String, title: String, sub: String, tag: &'static str, run: Do, reveal: Option<std::path::PathBuf>, score: i32, pin: Option<String> }

#[derive(Default)]
pub(crate) struct SearchState {
    q: String,
    last: Option<(String, Kind, usize)>,
    kind: Kind,
    items: Vec<Item>,
    pub sel: i32,
    scroll: usize,
    found: Option<((String, usize, usize), Arc<Vec<String>>)>, // copies trouvées, et pour quoi
    hl: Option<Spring>,
    took: f32,
    mouse: Pos2,
}
impl SearchState {
    pub fn reset(&mut self) { *self = Default::default() }
    pub fn step(&mut self, n: i32) { self.sel += n }
    pub fn height(&self) -> f32 { HEAD + 34.0 + self.items.len().clamp(1, MAX) as f32 * ROW + 34.0 }
    fn clamp(&mut self, n: usize) {
        if n == 0 { self.sel = 0; return }
        self.sel = self.sel.rem_euclid(n as i32);
        let s = self.sel as usize;
        self.scroll = self.scroll.min(s).max((s + 1).saturating_sub(MAX));
    }
}

pub(super) const TOOLS: [(&str, &str, &str, &str); 6] = [
    ("files", "Fichiers", "Explorateur à onglets", ic::FOLDER),
    ("tasks", "Moniteur", "Processus et performances", ic::GAUGE),
    ("notes", "Notes", "Bloc-notes à onglets", ic::NOTE_PENCIL),
    ("calc", "Calculatrice", "Calculs et conversions", ic::CALCULATOR),
    ("photos", "Photos", "Visionneuse d'images", ic::IMAGE),
    ("settings", "Réglages de Lucarne", "Barre, widgets, thème", ic::SLIDERS_HORIZONTAL),
];

impl Shell {
    fn build_items(&mut self, now: DateTime<Local>) {
        let ix = self.s.get().index.clone();
        let key = (self.search.q.clone(), self.search.kind, ix.len() ^ self.v.apps.len());
        if self.search.last.as_ref() == Some(&key) { return }
        let typed = self.search.last.as_ref().is_some_and(|l| (&l.0, l.1) != (&key.0, key.1));
        self.search.last = Some(key);
        if typed { self.search.sel = 0; self.search.scroll = 0 }
        let t0 = Instant::now();
        let usage = self.s.get().store.usage.clone();
        let boost = |k: &str| usage.get(k).map_or(0, |n| ((*n as f32 + 1.0).log2() * 14.0) as i32);
        let q = self.search.q.trim().to_owned();
        let mut v: Vec<Item> = vec![];
        let blank = Item { glyph: ic::FILE, tex: String::new(), title: String::new(), sub: String::new(), tag: "", run: Do::Go(Open::None), reveal: None, score: 0, pin: None };
        if self.search.kind == Kind::All {
            if let Some(i) = query::parse(&q, now) {
                let (glyph, title, sub, tag) = match &i {
                    Intent::Value(x) => (ic::EQUALS, x.clone(), q.clone(), "Copier"),
                    Intent::Timer { secs, focus } => (if *focus { ic::TARGET } else { ic::TIMER }, format!("{} de {}", if *focus { "Session de concentration" } else { "Minuteur" }, hms(*secs as i64)), format!("Se termine à {}", (now + chrono::Duration::seconds(*secs as i64)).format("%H:%M")), "Lancer"),
                    Intent::Event { title, at } => (ic::CALENDAR_PLUS, title.clone(), format!("{} {} {} à {}", DAYS[at.weekday().num_days_from_monday() as usize], at.day(), MONTHS[at.month0() as usize], at.format("%H:%M")), "Ajouter"),
                    Intent::Todo(x) => (ic::CHECK_CIRCLE, x.clone(), "Nouvelle tâche".into(), "Ajouter"),
                };
                v.push(Item { glyph, title, sub, tag, run: Do::Intent(i), score: 10_000, ..blank.clone() });
            }
            for a in self.v.apps.iter() {
                let b = boost(&a.id);
                let Some(s) = index::fuzzy(&a.name, &q).or_else(|| (q.len() > 2).then(|| index::fuzzy(&a.hint, &q)).flatten().filter(|s| *s > 150).map(|s| s - 90)) else { continue };
                if q.is_empty() && b == 0 { continue }
                v.push(Item { glyph: ic::APP_WINDOW, tex: format!("icon:{}", a.icon), title: a.name.clone(), sub: a.hint.clone(), tag: "Application", run: Do::Act(Action::Launch(Box::new(a.clone()))), score: s + b + 80, pin: Some(a.id.clone()), ..blank.clone() });
            }
            for (cmd, name, sub, glyph) in TOOLS {
                if let Some(s) = index::fuzzy(name, &q) { v.push(Item { glyph, title: name.into(), sub: sub.into(), tag: "Outil", run: Do::Act(Action::Tool(vec![cmd.into()])), score: s + 90, ..blank.clone() }) }
            }
            if !q.is_empty() {
                for (name, glyph, run) in [
                    ("Verrouiller", ic::LOCK, Do::Act(Action::Lock)), ("Mettre en veille", ic::MOON, Do::Act(Action::Suspend)), ("Capture d'écran", ic::CAMERA, Do::Act(Action::Screenshot)),
                    ("Éclairage nocturne", ic::MOON_STARS, Do::Act(Action::NightLight)), ("Couper le son", ic::SPEAKER_X, Do::Act(Action::Mute)), ("Presse-papiers", ic::CLIPBOARD_TEXT, Do::Go(Open::Clip)), ("Calendrier", ic::CALENDAR_BLANK, Do::Go(Open::Calendar)),
                    ("Wi-Fi et réseau", ic::WIFI_HIGH, Do::Act(Action::SystemSettings("wifi"))), ("Réglages Bluetooth", ic::BLUETOOTH, Do::Act(Action::SystemSettings("bluetooth"))), ("Réglages du son", ic::SPEAKER_HIGH, Do::Act(Action::SystemSettings("sound"))), ("Réglages du système", ic::GEAR, Do::Act(Action::SystemSettings(""))),
                ].into_iter().chain(if cfg!(target_os = "linux") { vec![
                    ("Éteindre l'ordinateur", ic::POWER, Do::Act(Action::Power("promptShutDown"))), ("Redémarrer", ic::ARROW_CLOCKWISE, Do::Act(Action::Power("promptReboot"))), ("Fermer la session", ic::SIGN_OUT, Do::Act(Action::Power("promptLogout"))),
                    ("Fenêtre à gauche", ic::ARROW_LEFT, Do::Act(Action::Kwin("Window Quick Tile Left"))), ("Fenêtre à droite", ic::ARROW_RIGHT, Do::Act(Action::Kwin("Window Quick Tile Right"))), ("Agrandir la fenêtre", ic::CORNERS_OUT, Do::Act(Action::Kwin("Window Maximize"))),
                    ("Réduire la fenêtre", ic::ARROW_DOWN, Do::Act(Action::Kwin("Window Minimize"))), ("Afficher le bureau", ic::DESKTOP, Do::Act(Action::Kwin("Show Desktop"))), ("Vue d'ensemble", ic::SQUARES_FOUR, Do::Act(Action::Kwin("Overview"))),
                ] } else { vec![] }) {
                    if let Some(s) = index::fuzzy(name, &q) { v.push(Item { glyph, title: name.into(), tag: "Action", run, score: s + 40, ..blank.clone() }) }
                }
                for w in &self.v.windows {
                    if let Some(s) = index::fuzzy(&w.title, &q).filter(|s| *s > 100) {
                        let icon = find_app(&self.v.apps, &w.app).map_or(w.app.clone(), |a| a.icon.clone());
                        v.push(Item { glyph: ic::APP_WINDOW, tex: format!("icon:{icon}"), title: w.title.clone(), sub: "Fenêtre ouverte".into(), tag: "Basculer", run: Do::Act(Action::Focus(w.id.clone())), score: s + 50, ..blank.clone() })
                    }
                }
            }
        }
        if !q.is_empty() {
            let home = dirs::home_dir().unwrap_or_default();
            let hits = ix.search(&q, self.search.kind, None, 60, &|p| usage.get(p.to_string_lossy().as_ref()).map_or(0, |n| ((*n as f32 + 1.0).log2() * 20.0) as i32));
            for h in hits {
                let par = h.path.parent().unwrap_or(&h.path);
                let sub = par.strip_prefix(&home).map_or_else(|_| par.display().to_string(), |x| if x.as_os_str().is_empty() { "Dossier personnel".into() } else { x.display().to_string() });
                let image = matches!(kind_icon(&h.path, h.dir), x if x == ic::FILE_IMAGE);
                v.push(Item { glyph: kind_icon(&h.path, h.dir), tex: if image { format!("file:{}", h.path.display()) } else { String::new() }, title: h.name, sub, tag: if h.dir { "Dossier" } else { "Fichier" }, run: Do::Act(Action::Open(h.path.clone())), reveal: Some(h.path), score: h.score, ..blank.clone() });
            }
        }
        v.sort_by(|a, b| b.score.cmp(&a.score));
        v.truncate(80);
        self.search.took = t0.elapsed().as_secs_f32() * 1000.0;
        self.search.items = v;
    }

    pub(super) fn apply(&mut self, i: Intent) {
        {
            let mut d = self.s.get();
            match &i {
                Intent::Timer { secs, focus } => d.store.timer = Some(Timer { end: Local::now() + chrono::Duration::seconds(*secs as i64), total: *secs, focus: *focus }),
                Intent::Event { title, at } => { d.store.events.push(Event { title: title.clone(), at: *at }); d.store.events.sort_by_key(|e| e.at) }
                Intent::Todo(t) => d.store.todos.insert(0, Todo { text: t.clone(), done: false }),
                Intent::Value(_) => {}
            }
        }
        match i {
            Intent::Value(v) => { self.s.act(Action::Copy(v.replace('\u{202f}', ""))); self.s.toast("Résultat copié") }
            Intent::Event { title, .. } => { self.s.save_store(); self.s.toast(format!("« {title} » ajouté")) }
            Intent::Todo(_) => { self.s.save_store(); self.s.toast("Tâche ajoutée") }
            _ => self.s.save_store(),
        }
    }

    /// Champ de saisie commun ; renvoie vrai si Entrée.
    fn field(&mut self, ui: &mut Ui, r: Rect, hint: &str, glyph: &str) -> bool {
        let t = self.t;
        text(ui.painter(), pos2(r.left() + 30.0, r.center().y), Align2::CENTER_CENTER, glyph, icon(22.0), t.accent);
        let id = Id::unique("recherche");
        // Les flèches et Tab pilotent la liste, pas le champ.
        let (dn, up, pd, pu) = ui.input_mut(|i| {
            (i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i32, i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i32, i.count_and_consume_key(Modifiers::NONE, Key::PageDown) as i32, i.count_and_consume_key(Modifiers::NONE, Key::PageUp) as i32)
        });
        self.search.sel += dn - up + (pd - pu) * 6;
        let fr = Rect::from_min_max(pos2(r.left() + 54.0, r.top() + 6.0), pos2(r.right() - 20.0, r.bottom() - 6.0));
        let e = TextEdit::singleline(&mut self.search.q).id(id).frame(Frame::NONE).font(regular(20.0)).align(Align2::LEFT_CENTER).hint_text(RichText::new(hint).font(regular(20.0)).color(t.dim)).text_color(t.text).desired_width(fr.width()).lock_focus(true);
        ui.put(fr, e);
        if ui.is_enabled() && !ui.memory(|m| m.has_focus(id)) { ui.memory_mut(|m| m.request_focus(id)) }
        ui.input(|i| i.key_pressed(Key::Enter))
    }

    pub(super) fn search_ui(&mut self, ui: &mut Ui, r: Rect, now: DateTime<Local>) {
        let t = self.t;
        const KINDS: [(Kind, &str); 6] = [(Kind::All, "Tout"), (Kind::Files, "Fichiers"), (Kind::Dirs, "Dossiers"), (Kind::Images, "Images"), (Kind::Docs, "Documents"), (Kind::Media, "Médias")];
        if ui.is_enabled() {
            let d = ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, Key::Tab) as i32 - i.count_and_consume_key(Modifiers::SHIFT, Key::Tab) as i32);
            if d != 0 { let i = KINDS.iter().position(|k| k.0 == self.search.kind).unwrap_or(0) as i32; self.search.kind = KINDS[(i + d).rem_euclid(6) as usize].0 }
        }
        let enter = self.field(ui, Rect::from_min_size(r.min, vec2(r.width(), HEAD)), "Applications, fichiers, calculs, « minuteur 10 min »…", ic::MAGNIFYING_GLASS);
        self.build_items(now);
        // Filtres
        let mut x = r.left() + 16.0;
        for (k, name) in KINDS {
            let w = width(ui.painter(), name, semi(12.0)) + 22.0;
            let c = Rect::from_min_size(pos2(x, r.top() + HEAD), vec2(w, 26.0));
            let (resp, h) = hot(ui, c, name);
            let on = ui.ctx().animate_bool_with_time(resp.id.with("on"), k == self.search.kind, 0.15);
            rr(ui.painter(), c, 14.0, t.surface.lerp_to_gamma(t.raised, h).lerp_to_gamma(t.accent, on));
            text(ui.painter(), c.center(), Align2::CENTER_CENTER, name, semi(12.0), t.dim.lerp_to_gamma(t.on_accent, on));
            if resp.clicked() { self.search.kind = k }
            x += w + 6.0;
        }
        self.search.clamp(self.search.items.len());
        let list = Rect::from_min_max(pos2(r.left() + 8.0, r.top() + HEAD + 34.0), pos2(r.right() - 8.0, r.bottom() - 34.0));
        if self.search.items.is_empty() {
            let m = if self.search.q.is_empty() { "Tape pour chercher partout" } else { "Rien trouvé" };
            text(ui.painter(), list.center(), Align2::CENTER_CENTER, m, regular(13.0), t.dim);
        }
        let n = self.search.items.len();
        let mut run = None;
        if let Some(i) = self.list(ui, list, n) { run = Some((i, false)) }
        for row in 0..MAX.min(n.saturating_sub(self.search.scroll)) {
            let i = self.search.scroll + row;
            let it = self.search.items[i].clone();
            let q = Rect::from_min_size(list.min + vec2(0.0, row as f32 * ROW), vec2(list.width(), ROW));
            let ic_r = Rect::from_center_size(pos2(q.left() + 26.0, q.center().y), vec2(28.0, 28.0));
            let p = ui.painter().clone();
            match (!it.tex.is_empty()).then(|| self.img.get(&it.tex, 96)).flatten() {
                Some(x) if it.tex.starts_with("file:") => cover(&p, ic_r, 10.0, &x, 1.0),
                Some(x) => { p.image(x.id(), ic_r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                None => { rr(&p, ic_r, 10.0, t.accent.gamma_multiply(0.16)); text(&p, ic_r.center(), Align2::CENTER_CENTER, it.glyph, icon_fill(18.0), t.accent); }
            }
            let hero = matches!(it.run, Do::Intent(_));
            let tw = width(&p, it.tag, regular(12.0));
            let w = q.width() - 62.0 - tw - 28.0;
            if it.sub.is_empty() {
                text_clip(&p, pos2(q.left() + 52.0, q.center().y), Align2::LEFT_CENTER, &it.title, semi(13.0), t.text, w);
            } else {
                text_clip(&p, pos2(q.left() + 52.0, q.center().y - 8.0), Align2::LEFT_CENTER, &it.title, if hero { display(15.0) } else { semi(13.0) }, t.text, w);
                text_clip(&p, pos2(q.left() + 52.0, q.center().y + 10.0), Align2::LEFT_CENTER, &it.sub, regular(12.0), t.dim, w);
            }
            // Alt enfoncé : chaque ligne montre son chiffre.
            if ui.input(|i| i.modifiers.alt) {
                let k = Rect::from_center_size(pos2(q.right() - 24.0, q.center().y), vec2(24.0, 24.0));
                rr(&p, k, 10.0, t.raised);
                text(&p, k.center(), Align2::CENTER_CENTER, row + 1, semi(12.0), t.accent);
            } else { text(&p, pos2(q.right() - 14.0, q.center().y), Align2::RIGHT_CENTER, it.tag, regular(12.0), if i as i32 == self.search.sel { t.accent } else { t.dim }); }
        }
        if ui.is_enabled() && let Some(k) = (0..MAX).find(|k| ui.input_mut(|i| i.consume_key(Modifiers::ALT, DIGITS[*k]))) && self.search.scroll + k < n { run = Some((self.search.scroll + k, false)) }
        // Pied : raccourcis et temps réel de la recherche.
        let fy = r.bottom() - 18.0;
        let foot = match self.search.items.get(self.search.sel as usize) {
            Some(i) if i.reveal.is_some() => "Entrée  ouvrir     Ctrl+Entrée  dossier     Tab  filtrer",
            Some(i) if i.pin.is_some() => "Entrée  ouvrir     Ctrl+Entrée  épingler     Tab  filtrer",
            _ => "Entrée  valider     Alt+1 à 9  choisir     Tab  filtrer",
        };
        text(ui.painter(), pos2(r.left() + 22.0, fy), Align2::LEFT_CENTER, foot, regular(12.0), t.dim);
        if !self.search.q.is_empty() {
            let c = self.s.get().index.len();
            text(ui.painter(), pos2(r.right() - 22.0, fy), Align2::RIGHT_CENTER, format!("{} fichiers en {} ms", query::fmt(c as f64), format!("{:.1}", self.search.took).replace('.', ",")), regular(12.0), t.dim);
        }
        let ctrl = ui.input(|i| i.modifiers.ctrl);
        if enter && ui.is_enabled() { run = Some((self.search.sel as usize, ctrl)) }
        if let Some((i, alt)) = run && let Some(it) = self.search.items.get(i).cloned() {
            if alt && let Some(p) = it.reveal { self.s.act(Action::Reveal(p)); self.set_open(Open::None); return }
            if alt && let Some(id) = it.pin { self.pin(&id); self.set_open(Open::None); return }
            self.set_open(Open::None);
            match it.run { Do::Act(a) => self.s.act(a), Do::Intent(i) => self.apply(i), Do::Go(o) => self.set_open(o) }
        }
    }

    /// Surbrillance glissante, survol, clic et molette d'une liste. Renvoie l'élément cliqué.
    fn list(&mut self, ui: &mut Ui, r: Rect, n: usize) -> Option<usize> {
        if n == 0 { return None }
        let rows = ((r.height() / ROW).round() as usize).max(1);
        let d = ui.input(|i| i.smooth_scroll_delta().y);
        let mouse = ui.input(|i| i.pointer.hover_pos()).unwrap_or(self.search.mouse);
        if r.contains(mouse) && d != 0.0 && n > rows {
            let id = ui.scope_id().with("molette");
            let acc = ui.data(|x| x.get_temp::<f32>(id)).unwrap_or(0.0) - d;
            let k = (acc / ROW).trunc();
            ui.data_mut(|x| x.insert_temp(id, acc - k * ROW));
            self.search.scroll = (self.search.scroll as i32 + k as i32).clamp(0, (n - rows) as i32) as usize;
            self.search.sel = self.search.sel.clamp(self.search.scroll as i32, (self.search.scroll + rows - 1) as i32);
        }
        let mut hit = None;
        for row in 0..rows.min(n - self.search.scroll) {
            let q = Rect::from_min_size(r.min + vec2(0.0, row as f32 * ROW), vec2(r.width(), ROW));
            let resp = ui.interact(q, ui.scope_id().with(("ligne", row)), Sense::click());
            // La souris ne prend la main que si elle bouge.
            if resp.hovered() && mouse.distance(self.search.mouse) > 1.0 { self.search.sel = (self.search.scroll + row) as i32 }
            if resp.clicked() { hit = Some(self.search.scroll + row) }
        }
        self.search.mouse = mouse;
        let y = r.top() + (self.search.sel - self.search.scroll as i32) as f32 * ROW;
        let s = self.search.hl.get_or_insert(Spring::new(y));
        s.to = y;
        s.step(ui.input(|i| i.stable_dt).min(0.05), 32.0, 0.9);
        if !s.done() { ui.ctx().request_repaint() }
        rr(ui.painter(), Rect::from_min_size(pos2(r.left(), s.x), vec2(r.width(), ROW)), 14.0, self.t.surface.lerp_to_gamma(self.t.raised, 0.5));
        hit
    }

    // ---------- fenêtres ----------
    fn switch_wins(&self) -> Vec<Win> {
        self.v.windows.iter().filter(|w| self.search.q.is_empty() || index::fuzzy(&format!("{} {}", w.title, find_app(&self.v.apps, &w.app).map_or("", |a| &a.name)), &self.search.q).is_some()).take(12).cloned().collect()
    }
    pub(super) fn switch_size(&self) -> Vec2 {
        let n = self.switch_wins().len().max(1);
        vec2((n.clamp(3, 6) as f32 * 148.0 + 24.0).max(468.0), HEAD + n.div_ceil(6) as f32 * 132.0 + 12.0)
    }
    pub(super) fn switch_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        if ui.is_enabled() {
            let d = ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, Key::Tab) as i32 + i.count_and_consume_key(Modifiers::NONE, Key::ArrowRight) as i32 - i.count_and_consume_key(Modifiers::SHIFT, Key::Tab) as i32 - i.count_and_consume_key(Modifiers::NONE, Key::ArrowLeft) as i32);
            self.search.sel += d;
        }
        let enter = self.field(ui, Rect::from_min_size(r.min, vec2(r.width(), HEAD)), "Nom de la fenêtre…", ic::STACK);
        let w = self.switch_wins();
        if self.open == Open::Switch { self.ask_thumbs(ui.ctx(), &w, 1.5) }
        self.search.clamp(w.len());
        let mut go = (enter && ui.is_enabled()).then_some(self.search.sel as usize);
        if self.held_open && !self.super_held { self.held_open = false; go = Some(self.search.sel as usize) }
        if w.is_empty() { text(ui.painter(), pos2(r.center().x, r.top() + HEAD + 50.0), Align2::CENTER_CENTER, "Aucune fenêtre", regular(13.0), t.dim); }
        for (i, x) in w.iter().enumerate() {
            let c = Rect::from_min_size(pos2(r.left() + 16.0 + (i % 6) as f32 * 148.0, r.top() + HEAD + (i / 6) as f32 * 132.0), vec2(140.0, 124.0));
            let (resp, h) = hot(ui, c, ("carte", &x.id));
            let on = ui.ctx().animate_bool_with_time(resp.id.with("on"), i as i32 == self.search.sel, 0.14);
            let p = ui.painter().clone();
            rr(&p, c, 14.0, t.surface.gamma_multiply(0.5 + 0.5 * h).lerp_to_gamma(t.raised, on));
            if on > 0.0 { p.rect_stroke(c, CornerRadius::same(14), Stroke::new(2.0, t.accent.gamma_multiply(on)), StrokeKind::Inside); }
            let a = find_app(&self.v.apps, &x.app);
            let (key, name) = (format!("icon:{}", a.map_or(&x.app, |a| &a.icon)), a.map_or_else(|| TOOLS.iter().find(|t| x.app.ends_with(&format!("lucarne-{}", t.0))).map_or_else(|| x.app.rsplit(['\\', '/']).next().unwrap_or_default().to_owned(), |t| t.1.into()), |a| a.name.clone()));
            if self.v.cfg.previews && self.thumb(ui.ctx(), &x.id).is_some() { self.window_card(ui, Rect::from_center_size(pos2(c.center().x, c.top() + 43.0), vec2(124.0, 72.0) + Vec2::splat(4.0 * on)), x, &key, &name) }
            else { app_icon(&p, Rect::from_center_size(pos2(c.center().x, c.top() + 42.0), Vec2::splat(44.0 + 5.0 * on)), &mut self.img, &key, &name, &t) }
            text_clip(&p, pos2(c.center().x, c.bottom() - 36.0), Align2::CENTER_CENTER, &name, semi(13.0), t.text, 124.0);
            text_clip(&p, pos2(c.center().x, c.bottom() - 18.0), Align2::CENTER_CENTER, &x.title, regular(12.0), t.dim, 124.0);
            if resp.clicked() { go = Some(i) }
            if resp.middle_clicked() { self.s.act(Action::CloseWin(x.id.clone())) }
        }
        if let Some(x) = go.and_then(|i| w.get(i)) { self.s.act(Action::Focus(x.id.clone())) }
        if go.is_some() { self.set_open(Open::None) }
    }

    // ---------- presse-papiers ----------
    /// Copies qui contiennent `q`, déjà replié. Une copie peut peser un mégaoctet : on ne les relit que si la
    /// recherche ou l'historique change. Toute nouvelle copie arrive en tête, dans un texte tout neuf.
    pub(super) fn copies(&mut self, q: &str) -> Arc<Vec<String>> {
        let d = self.s.get();
        let key = (q.to_owned(), d.clips.len(), d.clips.front().map_or(0, |c| c.as_ptr() as usize));
        if let Some((k, v)) = &self.search.found && *k == key { return v.clone() }
        let v = Arc::new(d.clips.iter().filter(|c| q.is_empty() || index::fold(c).contains(q)).cloned().collect::<Vec<_>>());
        self.search.found = Some((key, v.clone()));
        v
    }
    pub(super) fn clip_ui(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.t;
        let enter = self.field(ui, Rect::from_min_size(r.min, vec2(r.width(), HEAD)), "Chercher dans le presse-papiers…", ic::CLIPBOARD_TEXT);
        let q = index::fold(&self.search.q);
        let (all, on) = (self.copies(&q), self.v.cfg.clipboard);
        self.search.clamp(all.len());
        self.search.scroll = self.search.scroll.max((self.search.sel as usize + 1).saturating_sub(7));
        let list = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + HEAD), vec2(r.width() - 16.0, 7.0 * ROW));
        if all.is_empty() { text(ui.painter(), list.center(), Align2::CENTER_CENTER, if on { "Rien de copié pour l'instant" } else { "Historique désactivé dans les réglages" }, regular(13.0), t.dim); }
        let mut go = self.list(ui, list, all.len());
        if enter && ui.is_enabled() { go = Some(self.search.sel as usize) }
        for (row, c) in all.iter().skip(self.search.scroll).take(7).enumerate() {
            let q = Rect::from_min_size(list.min + vec2(0.0, row as f32 * ROW), vec2(list.width(), ROW));
            let p = ui.painter();
            let one = c.trim();
            let n = c.lines().count();
            let g = if one.starts_with("http") { ic::LINK } else if n > 1 { ic::TEXT_AA } else { ic::QUOTES };
            text(p, pos2(q.left() + 24.0, q.center().y), Align2::CENTER_CENTER, g, icon(18.0), t.accent);
            text_clip(p, pos2(q.left() + 46.0, q.center().y), Align2::LEFT_CENTER, one, regular(13.0), t.text, q.width() - 130.0);
            if n > 1 { text(p, pos2(q.right() - 14.0, q.center().y), Align2::RIGHT_CENTER, format!("{n} lignes"), regular(12.0), t.dim); }
        }
        let fy = r.bottom() - 22.0;
        text(ui.painter(), pos2(r.left() + 22.0, fy), Align2::LEFT_CENTER, "Gardé en mémoire vive, jamais écrit sur le disque", regular(12.0), t.dim);
        let c = Rect::from_center_size(pos2(r.right() - 50.0, fy), vec2(70.0, 26.0));
        let (resp, h) = hot(ui, c, "vider");
        rr(ui.painter(), c, 14.0, t.surface.lerp_to_gamma(t.raised, h));
        text(ui.painter(), c.center(), Align2::CENTER_CENTER, "Vider", semi(12.0), t.text);
        if resp.clicked() { self.s.get().clips.clear() }
        if let Some(x) = go.and_then(|i| all.get(i)) {
            self.s.act(Action::Copy(x.clone()));
            self.set_open(Open::None);
            self.s.toast("Copié, prêt à coller");
        }
    }
}
