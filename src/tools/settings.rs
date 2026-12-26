//! Réglages : appliqués aussitôt, la barre les relit d'elle-même.
use super::{Tool, theme};
use crate::{icons as ic, state::*, theme::{Theme, *}, ui::*};
use egui::*;
use std::sync::{Arc, Mutex};

/// Le raccourci en place, et ce que le changement demandé a donné.
type Told = (String, Option<(String, bool)>);
pub struct Settings { s: S, c: Config, auto: bool, key: String, wait: Option<Arc<Mutex<Option<Told>>>>, msg: Option<(String, bool)>, root: String, feed: String, page: usize, #[cfg_attr(windows, allow(dead_code))] asked: bool }
impl Settings {
    pub fn new(s: &S) -> Settings { let c = s.get().cfg.clone(); Settings { s: s.clone(), c, auto: crate::sys::autostart(None).unwrap_or(false), key: String::new(), wait: None, msg: None, root: String::new(), feed: String::new(), page: 0, asked: false }.ask_key(None) }
    /// KDE peut mettre plusieurs secondes à répondre : la question part à part, la fenêtre reste vive.
    fn ask_key(mut self, take: Option<bool>) -> Settings { self.key_job(take); self }
    fn key_job(&mut self, take: Option<bool>) {
        let slot: Arc<Mutex<Option<Told>>> = Default::default();
        self.wait = Some(slot.clone());
        let s = self.s.clone();
        crate::services::spawn("raccourci", move || {
            let msg = take.map(|on| match crate::sys::alt_space(on) { Ok(()) => ("Raccourci mis à jour".into(), false), Err(e) => (e, true) });
            *slot.lock().unwrap() = Some((crate::sys::search_key(), msg));
            s.update(|_| true);
        });
    }
    /// Ouvert sur une page : « lucarne settings apparence ».
    pub fn at(s: &S, page: &str) -> Settings { let mut o = Settings::new(s); o.page = PAGES.iter().position(|p| p.to_lowercase() == page.to_lowercase()).unwrap_or(0); o }
}
fn card(ui: &mut Ui, t: &Theme, title: &str, f: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(title).font(semi(12.0)).color(t.dim));
    Frame::NONE.fill(t.surface).corner_radius(18).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| { ui.set_width(ui.available_width()); ui.spacing_mut().item_spacing.y = 12.0; f(ui) });
    ui.add_space(12.0);
}
fn line(ui: &mut Ui, t: &Theme, title: &str, sub: &str, f: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let w = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(w * 0.5); // laisse la place à trois choix
            ui.spacing_mut().item_spacing.y = 2.0;
            if sub.is_empty() { ui.add_space(6.0) } // centré sur son bouton
            ui.label(RichText::new(title).font(semi(13.0)));
            if !sub.is_empty() { ui.add(Label::new(RichText::new(sub).font(regular(12.0)).color(t.dim)).wrap()); }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), f);
    });
}
fn choice(ui: &mut Ui, t: &Theme, opts: &[(&str, bool)]) -> Option<usize> { segments(ui, t, opts, false) }
const PAGES: [&str; 4] = ["Barre", "Apparence", "Comportement", "Données"];
/// Écran miniature d'une vignette ; renvoie sa zone.
fn screen(p: &Painter, q: Rect, t: &Theme) -> Rect {
    let s = Rect::from_min_max(q.min + vec2(8.0, 8.0), pos2(q.right() - 8.0, q.bottom() - 30.0));
    rr(p, s, 10.0, t.bg);
    s
}
/// Une vignette à choisir : cadre, survol, nom dessous.
fn tile(ui: &mut Ui, t: &Theme, size: Vec2, id: impl std::hash::Hash + std::fmt::Debug, name: &str, on: bool, draw: impl FnOnce(&Painter, Rect)) -> Response {
    let (mut q, _) = ui.allocate_exact_size(size, Sense::hover());
    let (resp, h) = tap(ui, &mut q, id);
    let p = ui.painter();
    rr(p, q, 14.0, t.raised.gamma_multiply(0.35 + 0.5 * h));
    draw(p, q);
    if on { p.rect_stroke(q, CornerRadius::same(14), Stroke::new(2.0, t.accent), StrokeKind::Inside); }
    text(p, pos2(q.center().x, q.bottom() - 15.0), Align2::CENTER_CENTER, name, if on { semi(12.0) } else { regular(12.0) }, if on { t.accent } else { t.text });
    resp
}
/// Les barres toutes prêtes, en images ; ce que chacune fait s'écrit dessous.
fn preset_tiles(ui: &mut Ui, t: &Theme, c: &mut Config) {
    const ALL: [(&str, &str); 4] = [
        ("Minimaliste", "Rien à l'écran. Le bord du bas fait venir la barre, le milieu du haut l'encoche."),
        ("Essentiel", "En bas la recherche et tes applications. Le reste dans l'encoche."),
        ("macOS", if cfg!(target_os = "linux") { "Nom et menus de l'application en haut à gauche, boutons à droite, dock en bas. Les menus quittent les fenêtres : relance les applications ouvertes." } else { "Nom de l'application en haut à gauche, boutons à droite, dock en bas." }),
        ("Complet", "Infos système en haut à gauche, boutons en haut à droite, applications en bas."),
    ];
    let now = (0..4).find(|i| c.is_preset(*i));
    let mut seen = now;
    let w = (ui.available_width() - 30.0) / 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (i, (name, _)) in ALL.iter().enumerate() {
            let r = tile(ui, t, vec2(w, 108.0), ("tout prêt", i), name, now == Some(i), |p, q| {
                let s = screen(p, q, t);
                let bar = |x: f32, w: f32, top: bool, h: f32, c: Color32| rr(p, Rect::from_center_size(pos2(s.left() + s.width() * x, if top { s.top() + 4.0 + h / 2.0 } else { s.bottom() - 4.0 - h / 2.0 }), vec2(s.width() * w, h)), 5.0, c);
                let notch = |c: Color32| rr(p, Rect::from_min_size(pos2(s.center().x - s.width() * 0.13, s.top()), vec2(s.width() * 0.26, 7.0)), 5.0, c);
                let ghost = t.accent.gamma_multiply(0.22);
                if i == 0 { notch(ghost); bar(0.5, 0.42, false, 8.0, ghost); return }
                notch(t.accent);
                bar(0.5, 0.5, false, 9.0, t.accent);
                if i == 1 { return }
                bar(if i == 2 { 0.12 } else { 0.18 }, if i == 2 { 0.14 } else { 0.27 }, true, 5.0, if i == 2 { t.text } else { t.accent });
                bar(0.85, 0.2, true, 5.0, t.accent);
            });
            if r.hovered() { seen = Some(i) }
            if r.clicked() && now != Some(i) { c.choose(i) }
        }
    });
    // Toujours deux lignes : rien ne saute dessous quand on passe d'une vignette à l'autre.
    let say = seen.map_or("Ta barre à toi. Un clic sur une vignette l'essaie, « Ma barre » y revient.", |i| ALL[i].1);
    ui.allocate_ui(vec2(ui.available_width(), 32.0), |ui| { ui.set_min_height(32.0); ui.add(Label::new(RichText::new(say).font(regular(12.0)).color(t.dim)).wrap()) });
}
/// Les thèmes, chacun montré en clair et en sombre.
fn theme_tiles(ui: &mut Ui, t: &Theme, seed: Seed, c: &mut Config) {
    let n = if ui.available_width() > 620.0 { 6 } else { 4 };
    let w = (ui.available_width() - 10.0 * (n - 1) as f32) / n as f32;
    let all: Vec<(&str, &str)> = std::iter::once(("fond", "Fond d'écran")).chain(PALETTES.iter().map(|p| (p.id, p.name))).collect();
    let now = palette(&c.palette).map_or("fond", |p| p.id);
    ui.spacing_mut().item_spacing.y = 10.0;
    for row in all.chunks(n) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (id, name) in row {
                let r = tile(ui, t, vec2(w, 96.0), ("thème", id), name, now == *id, |p, q| {
                    let s = Rect::from_min_max(q.min + vec2(8.0, 8.0), pos2(q.right() - 8.0, q.bottom() - 30.0));
                    for dark in [false, true] {
                        let m = palette(id).map_or_else(|| Theme::from_seed(seed, dark), |p| Theme::from_palette(p, dark));
                        let h = if dark { s.with_min_x(s.center().x) } else { s.with_max_x(s.center().x) };
                        p.rect_filled(h, if dark { CornerRadius { ne: 10, se: 10, nw: 0, sw: 0 } } else { CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 } }, m.bg);
                        let k = Rect::from_min_max(h.min + vec2(6.0, 7.0), pos2(h.right() - 6.0, h.bottom() - 19.0));
                        rr(p, k, 5.0, m.surface);
                        rr(p, Rect::from_min_size(k.min + vec2(5.0, 6.0), vec2(k.width() * 0.62, 3.0)), 5.0, m.text);
                        rr(p, Rect::from_min_size(k.min + vec2(5.0, 13.0), vec2(k.width() * 0.42, 3.0)), 5.0, m.dim);
                        for (i, c) in [m.accent, m.second, m.warn].into_iter().enumerate() { p.circle_filled(pos2(h.left() + 11.0 + i as f32 * 11.0, h.bottom() - 9.5), 3.8, c); }
                    }
                });
                if r.clicked() { c.palette = (*id).into(); c.accent = "auto".into() }
            }
        });
    }
}
/// Dispositions, dans l'ordre où elles sont proposées.
pub const LAYOUTS: [(usize, &str); 4] = [(0, "Tout en haut"), (1, "Encoche + barre"), (3, "Deux barres"), (2, "Tout en bas")];
/// Une vignette par disposition.
pub fn layout_tiles(ui: &mut Ui, t: &Theme, c: &mut Config) {
    let w = (ui.available_width() - 30.0) / 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (i, name) in LAYOUTS {
            let (mut q, _) = ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
            let (resp, h) = tap(ui, &mut q, ("disposition", i));
            let on = c.layout() == i;
            let p = ui.painter();
            rr(p, q, 14.0, t.surface.lerp_to_gamma(t.raised, h));
            if on { p.rect_stroke(q, CornerRadius::same(14), Stroke::new(2.0, t.accent), StrokeKind::Inside); }
            // Écran miniature, avec une fenêtre dedans.
            let s = Rect::from_min_max(q.min + vec2(14.0, 14.0), pos2(q.right() - 14.0, q.bottom() - 40.0));
            rr(p, s, 10.0, t.bg);
            rr(p, Rect::from_center_size(s.center(), vec2(s.width() * 0.5, s.height() * 0.42)), 5.0, t.raised);
            let bar = |x: f32, w: f32, y: f32, hh: f32| rr(p, Rect::from_center_size(pos2(s.left() + s.width() * x, y), vec2(s.width() * w, hh)), 5.0, t.accent);
            let (top, low) = (s.top() + 8.0, s.bottom() - 9.0);
            match i {
                3 => { rr(p, Rect::from_min_size(pos2(s.center().x - s.width() * 0.13, s.top()), vec2(s.width() * 0.26, 9.0)), 5.0, t.accent); bar(0.17, 0.24, top, 7.0); bar(0.86, 0.18, top, 7.0); bar(0.5, 0.36, low, 9.0) }
                1 => { rr(p, Rect::from_min_size(pos2(s.center().x - s.width() * 0.13, s.top()), vec2(s.width() * 0.26, 9.0)), 5.0, t.accent); bar(0.5, 0.36, low, 9.0); bar(0.14, 0.18, low, 9.0); bar(0.87, 0.16, low, 9.0) }
                _ => { let y = if i == 0 { top } else { low }; bar(0.17, 0.24, y, 7.0); bar(0.5, 0.2, y, 7.0); bar(0.87, 0.16, y, 7.0) }
            }
            text(p, pos2(q.center().x, q.bottom() - 20.0), Align2::CENTER_CENTER, name, semi(13.0), if on { t.accent } else { t.text });
            if resp.clicked() { c.set_layout(i) }
        }
    });
}
impl Tool for Settings {
    fn ui(&mut self, ui: &mut Ui) {
        let t = theme(&self.s);
        CentralPanel::default().frame(Frame::NONE.fill(t.bg).inner_margin(Margin::same(20))).show(ui, |ui| self.body(ui, false));
    }
}
impl Settings {
    /// Thème, couleurs et fond du bureau entier : suivre le soleil, ou en choisir un.
    #[cfg(target_os = "linux")]
    fn cycle_card(&mut self, ui: &mut Ui, t: &Theme) {
        use crate::sys::cycle::*;
        let (c, busy, err) = { let d = self.s.get(); (d.cycle.clone(), d.cycle_busy, d.cycle_err.clone()) };
        if !std::mem::replace(&mut self.asked, true) { change(&self.s, || Ok(())) }
        let Some(c) = c else { return };
        let three = |ui: &mut Ui, names: [&str; 3], on: Pick, sun: bool| choice(ui, t, &[(names[0], on == Pick::Auto), (names[1], on == Pick::Light), (names[2], on == Pick::Dark)][if sun { 0 } else { 1 }..]).map(|i| [Pick::Auto, Pick::Light, Pick::Dark][if sun { i } else { i + 1 }]);
        let s = self.s.clone();
        card(ui, t, "Jour et nuit, sur tout le bureau", |ui| {
            if let Some(e) = &err { ui.label(RichText::new(e).color(t.warn)); }
            ui.add_enabled_ui(!busy, |ui| {
                let full = c.sun && c.theme == Pick::Auto && c.warm == Pick::Auto && matches!(c.wall, Some(Pick::Auto) | None);
                if c.sun {
                    line(ui, t, "Tout suivre le soleil", "Thème, couleurs et fond d'écran, en un clic.", |ui| {
                        if button(ui, "", if full { "Actif" } else { "Activer" }, full, t).clicked() && !full { let wall = c.wall.is_some(); change(&s, move || { set_theme(Pick::Auto)?; set_warm(Pick::Auto)?; if wall { set_wall(Pick::Auto)? } Ok(()) }) }
                    });
                }
                let say = if c.sun { format!("{} le jour, {} la nuit. KDE applique ces thèmes en entier : icônes et couleurs réglées à part sont remplacées.", c.light, c.dark) } else { "Le passage automatique demande Plasma 6.5.".into() };
                line(ui, t, "Thème", &say, |ui| if let Some(p) = three(ui, ["Auto", "Clair", "Sombre"], c.theme, c.sun) { change(&s, move || set_theme(p)) });
                line(ui, t, "Couleurs chaudes", "Moins de bleu à l'écran, pour les yeux et le sommeil.", |ui| if let Some(p) = three(ui, ["Le soir", "Jamais", "Toujours"], c.warm, true) { change(&s, move || set_warm(p)) });
                if c.warm != Pick::Light {
                    let v = [5200, 4500, 3600];
                    let near = (0..3).min_by_key(|i| c.heat.abs_diff(v[*i])).unwrap_or(1);
                    line(ui, t, "Chaleur", "L'écran la montre quelques secondes.", |ui| if let Some(i) = choice(ui, t, &[("Légère", near == 0), ("Moyenne", near == 1), ("Forte", near == 2)]) { change(&s, move || set_heat(v[i])) });
                }
                if let Some(w) = c.wall {
                    let say = if w == Pick::Own { "Lucarne en prépare une version claire et une version sombre. Ton image n'est pas modifiée." } else { "Deux versions de ton image. L'originale n'est pas modifiée." };
                    line(ui, t, "Fond d'écran", say, |ui| if c.sun { if let Some(p) = three(ui, ["Auto", "Clair", "Sombre"], w, true) { change(&s, move || set_wall(p)) } } else if button(ui, "", "Suivre le thème", w == Pick::Auto, t).clicked() { change(&s, || set_wall(Pick::Auto)) });
                }
                if c.sun { line(ui, t, "Horaires", "Lever et coucher du soleil, ou les heures que tu fixes dans KDE.", |ui| if button(ui, "", "Régler", false, t).clicked() { open_sun() }) }
                if c.changed { line(ui, t, "Remettre comme avant", "Thème, couleurs et fond d'avant Lucarne.", |ui| if button(ui, "", "Remettre", false, t).clicked() { change(&s, restore) }) }
            });
        });
    }
    /// Contenu commun à la fenêtre et au panneau de la barre.
    pub fn body(&mut self, ui: &mut Ui, panel: bool) {
        let mut t = theme(&self.s);
        if panel && self.s.get().cfg.frost { t = t.frost(1.0) }
        // Repart toujours de l'état courant : la barre épingle aussi des applications.
        self.c = self.s.get().cfg.clone();
        let before = self.c.clone();
        ui.label(RichText::new("Réglages").font(display(20.0)));
        ui.add_space(4.0);
        if let Some(i) = segments(ui, &t, &[0, 1, 2, 3].map(|i| (PAGES[i], i == self.page)), true) { self.page = i }
        if let Some((m, bad)) = &self.msg { ui.add_space(4.0); ui.label(RichText::new(m).color(if *bad { t.warn } else { t.accent })); }
        ui.add_space(8.0);
        // Chaque page garde sa propre hauteur de lecture.
        ScrollArea::vertical().id_salt(self.page).auto_shrink(false).show(ui, |ui| {
            if panel { ui.set_max_width(ui.available_width() - 8.0) }
            match self.page { 0 => self.bar_page(ui, &t), 1 => self.look_page(ui, &t), 2 => self.use_page(ui, &t), _ => self.data_page(ui, &t) }
        });
        if self.c != before {
            let mut d = self.s.get();
            if self.c.roots != before.roots { d.index_at = None }
            d.cfg = self.c.clone();
            drop(d);
            save_config(&self.c);
            ui.ctx().request_repaint();
        }
    }
    fn bar_page(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Tout prêt", |ui| {
            preset_tiles(ui, t, &mut self.c);
            if self.c.mine.is_some() && (0..4).any(|i| self.c.is_preset(i)) { line(ui, t, "Ma barre", "Celle que tu avais avant d'essayer.", |ui| if button(ui, "", "Reprendre", false, t).clicked() { self.c.back() }) }
            line(ui, t, "Économe", "Ni flou, ni animation, ni miniature : le moins de travail pour l'ordinateur.", |ui| { let mut on = self.c.frugal(); if toggle(ui, &mut on, t).changed() { self.c.set_frugal(on) } });
        });
        card(ui, t, "Disposition", |ui| {
            if let Some(i) = segments(ui, t, &LAYOUTS.map(|l| (l.1, l.0 == self.c.layout())), true) { self.c.set_layout(LAYOUTS[i].0) }
            line(ui, t, "Fond", "Des îlots séparés, ou une barre d'un bord à l'autre.", |ui| if let Some(i) = choice(ui, t, &[("Îlots", !self.c.solid), ("Barre pleine", self.c.solid)]) { self.c.solid = i == 1 });
            if self.c.split {
                line(ui, t, "Icônes", "", |ui| if let Some(i) = choice(ui, t, &[("Au centre", self.c.center), ("À gauche", !self.c.center)]) { self.c.center = i == 0 });
                line(ui, t, "Hauteur de la barre", "", |ui| if let Some(i) = choice(ui, t, &[("Fine", !self.c.thick), ("Confort", self.c.thick)]) { self.c.thick = i == 1 });
            }
        });
        card(ui, t, "Contenu de la barre", |ui| {
            line(ui, t, "Applications", "Clic droit : fenêtres, volume, épingler. Molette : volume de l'application. Glisser : ranger.", |ui| { toggle(ui, &mut self.c.show_apps, t); });
            line(ui, t, "Titres des fenêtres", "Un bouton par fenêtre, jamais regroupées.", |ui| { toggle(ui, &mut self.c.labels, t); });
            line(ui, t, "Clic du milieu", "Sur une application ouverte.", |ui| if let Some(i) = choice(ui, t, &[("Fermer", self.c.middle_close), ("Rouvrir", !self.c.middle_close)]) { self.c.middle_close = i == 0 });
            if cfg!(target_os = "linux") {
                line(ui, t, "Miniatures des fenêtres", "Au survol d'une icône et dans le sélecteur.", |ui| { toggle(ui, &mut self.c.previews, t); });
                line(ui, t, "Icônes de notification", "Celles des applications en arrière-plan. Clic droit : leur menu.", |ui| { toggle(ui, &mut self.c.tray, t); });
                line(ui, t, "Menus des applications", "Façon Mac (KDE) : le nom de l'application active ouvre Fichier, Édition… Ils quittent les fenêtres ; relance les applications déjà ouvertes.", |ui| { toggle(ui, &mut self.c.app_menu, t); });
            }
            line(ui, t, "Infos système", if self.c.info_in_pill() { "Dans l'encoche, onglet Système. Elle ne signale que les vrais soucis." } else { "Processeur, mémoire, disque… affichés en permanence." }, |ui| {
                let (p, h) = (self.c.info_in_pill(), self.c.info_top());
                if self.c.split { if let Some(i) = choice(ui, t, &[("Encoche", p), ("En haut", h), ("En bas", !p && !h)]) { self.c.info = ["encoche", "haut", "barre"][i].into() } }
                else if let Some(i) = choice(ui, t, &[("Encoche", p), ("Barre", !p)]) { self.c.info = ["encoche", "barre"][i].into() }
            });
            if !self.c.info_in_pill() { line(ui, t, "Courbe et anneaux", "À côté de chaque mesure, s'il y a la place.", |ui| { toggle(ui, &mut self.c.gauges, t); }) }
            if cfg!(target_os = "linux") { line(ui, t, "Micro et caméra utilisés", "L'encoche dit quelle application écoute ou filme.", |ui| { toggle(ui, &mut self.c.live, t); }) }
            line(ui, t, "Date", "", |ui| { toggle(ui, &mut self.c.show_date, t); });
        });
        card(ui, t, "Réseau, son et autres boutons", |ui| {
            line(ui, t, "Où les mettre", if self.c.status_in_pill() { "Dans l'encoche seulement : la barre se réduit à la recherche et aux applications." } else { "L'onglet Contrôles de l'encoche les garde aussi, quel que soit ce choix." }, |ui| {
                let (p, h) = (self.c.status_in_pill(), self.c.status_top());
                if self.c.split { if let Some(i) = choice(ui, t, &[("Encoche", p), ("En haut", h), ("En bas", !p && !h)]) { self.c.status = ["encoche", "haut", "barre"][i].into() } }
                else if let Some(i) = choice(ui, t, &[("Encoche", p), ("Barre", !p)]) { self.c.status = ["encoche", "barre"][i].into() }
            });
            if !self.c.status_in_pill() {
                let is = |v: &[&str]| self.c.buttons.len() == v.len() && v.iter().all(|x| self.c.buttons.iter().any(|b| b == x));
                let all = BUTTONS.map(|b| b.0);
                let (few, full) = (is(&MINIMAL), is(&all));
                line(ui, t, "Lesquels", "Micro coupé, silence et PC éveillé s'ajoutent tant qu'ils durent.", |ui| if let Some(i) = choice(ui, t, &[("L'essentiel", few), ("Tous", full)]) { self.c.buttons = if i == 0 { MINIMAL.map(String::from).to_vec() } else { all.map(String::from).to_vec() } });
                ui.horizontal_wrapped(|ui| for (id, n) in BUTTONS {
                    let on = self.c.buttons.iter().any(|b| b == id);
                    if button(ui, "", n, on, t).clicked() { if on { self.c.buttons.retain(|b| b != id) } else { self.c.buttons.push(id.into()) } }
                });
            }
            if self.c.status_in_pill() || (self.c.split && !self.c.status_top()) { line(ui, t, "Visibles dans l'encoche fermée", "Un clic ouvre l'onglet Contrôles, la molette règle le volume.", |ui| { toggle(ui, &mut self.c.pill_status, t); }) }
        });
        if !self.c.info_in_pill() { card(ui, t, "Widgets de la barre", |ui| ui.horizontal_wrapped(|ui| {
            for (id, n, g) in [("cpu", "Processeur", ic::CPU), ("ram", "Mémoire", ic::MEMORY), ("net", "Réception", ic::ARROW_DOWN), ("up", "Envoi", ic::ARROW_UP), ("temp", "Température", ic::THERMOMETER), ("disk", "Disque libre", ic::HARD_DRIVE), ("weather", "Météo", ic::CLOUD_SUN), ("todo", "À faire", ic::CHECK_CIRCLE), ("event", "Prochain rendez-vous", ic::CALENDAR_BLANK), ("uptime", "Durée d'allumage", ic::HOURGLASS)] {
                let on = self.c.widgets.iter().any(|w| w == id);
                if button(ui, g, n, on, t).clicked() { if on { self.c.widgets.retain(|w| w != id) } else { self.c.widgets.push(id.into()) } }
            }
        }).inner); }
    }
    fn look_page(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Thèmes", |ui| { let seed = self.s.get().seed; theme_tiles(ui, t, seed, &mut self.c) });
        card(ui, t, "Apparence", |ui| {
            let m = &mut self.c.theme;
            line(ui, t, "Clair ou sombre", "Pour Lucarne seule. Auto suit le bureau.", |ui| { let o = ["auto", "sombre", "clair"]; if let Some(i) = choice(ui, t, &[("Auto", m == o[0]), ("Sombre", m == o[1]), ("Clair", m == o[2])]) { *m = o[i].into() } });
            line(ui, t, "Couleur d'accent", "« A » garde celle du thème.", |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for h in ["300", "250", "200", "150", "95", "55", "20", "auto"] {
                    let on = self.c.accent == h;
                    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    let c = h.parse().map_or_else(|_| palette(&self.c.palette).map_or_else(|| Theme::from_seed(self.s.get().seed, t.dark), |p| Theme::from_palette(p, t.dark)).accent, |h| t.accented(h).accent);
                    ui.painter().circle_filled(r.center(), 8.0, c);
                    if on || resp.hovered() { ui.painter().circle_stroke(r.center(), 10.5, Stroke::new(1.5, if on { t.text } else { t.dim })); }
                    if h == "auto" { text(ui.painter(), r.center(), Align2::CENTER_CENTER, "A", semi(10.0), t.on_accent); }
                    if resp.clicked() { self.c.accent = h.into() }
                }
            });
            line(ui, t, "Taille", "", |ui| { let z = [1.0, 1.2, 1.4, 1.6]; let on = |i: usize| (self.c.zoom - z[i]).abs() < 0.05; if let Some(i) = choice(ui, t, &[("Petite", on(0)), ("Normale", on(1)), ("Grande", on(2)), ("Très grande", on(3))]) { self.c.zoom = z[i] } });
            line(ui, t, "Matière", if self.c.frost { "Ce qui est derrière se devine, flouté et teinté." } else { "" }, |ui| if let Some(i) = choice(ui, t, &[("Unie", !self.c.frost), ("Verre", self.c.frost)]) { self.c.frost = i == 1 });
            if self.c.frost { line(ui, t, "Densité", "À gauche plus transparent, à droite plus lisible.", |ui| { let (r, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover()); if let Some(v) = slider(ui, r, self.c.tint, ic::EYE, t, "verre") { self.c.tint = v } }); }
            else { line(ui, t, "Opacité de la barre", "", |ui| { let (r, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover()); if let Some(v) = slider(ui, r, (self.c.opacity - 0.3) / 0.7, ic::EYE, t, "opacite") { self.c.opacity = 0.3 + 0.7 * v } }); }
        });
        card(ui, t, "Animations", |ui| {
            let k = self.c.pace(self.s.get().still).kind;
            let say = match k { Motion::Off if self.c.motion == "auto" => "Coupées, comme dans les réglages du système.", Motion::Off => "Tout apparaît d'un coup.", Motion::Calm => "Mêmes mouvements, sans rebond ni lumière au clic.", _ => "La barre sort depuis la souris, un clic s'éclaire, les icônes rebondissent." };
            line(ui, t, "Style", say, |ui| if let Some(i) = choice(ui, t, &[("Vives", k == Motion::Lively), ("Calmes", k == Motion::Calm), ("Aucune", k == Motion::Off)]) { self.c.motion = ["vives", "calmes", "aucune"][i].into() });
            if k != Motion::Off { let v = [0.7, 1.0, 1.5]; let cur = self.c.pace; let on = |i: usize| (cur - v[i]).abs() < 0.05; line(ui, t, "Vitesse", "", |ui| if let Some(i) = choice(ui, t, &[("Lente", on(0)), ("Normale", on(1)), ("Rapide", on(2))]) { self.c.pace = v[i] }); }
        });
        #[cfg(target_os = "linux")]
        self.cycle_card(ui, t);
    }
    fn use_page(&mut self, ui: &mut Ui, t: &Theme) {
        card(ui, t, "Présence à l'écran", |ui| {
            line(ui, t, if self.c.split { "Barre des tâches" } else { "Devant une application" }, match self.c.mode.as_str() { "fixe" => "Toujours visible. Les fenêtres s'arrêtent sous la barre.", "cachee" => "Toujours cachée. Le curseur au bord de l'écran la fait venir.", _ => "Visible sur le bureau, elle s'efface dès qu'une fenêtre la touche. Le curseur au bord la fait venir par-dessus." }, |ui| { let o = ["esquive", "cachee", "fixe"]; let m = &mut self.c.mode; if let Some(i) = choice(ui, t, &[("Auto", m == o[0]), ("Cachée", m == o[1]), ("Fixe", m == o[2])]) { *m = o[i].into() } });
            if self.c.split { line(ui, t, if self.c.info_top() || self.c.status_top() { "Barre du haut" } else { "Encoche" }, match self.c.pill_mode.as_str() { "fixe" => "Toujours visible, posée par-dessus les fenêtres.", "cachee" => "Toujours cachée, sauf alerte. Le milieu du bord haut la fait venir.", _ => "Elle s'efface dès qu'une fenêtre touche le haut." }, |ui| { let o = ["esquive", "cachee", "fixe"]; let m = &mut self.c.pill_mode; if let Some(i) = choice(ui, t, &[("Auto", m == o[0]), ("Cachée", m == o[1]), ("Toujours", m == o[2])]) { *m = o[i].into() } }) }
            line(ui, t, "Tout cacher", "Meta+Ctrl+B, pour un vrai plein écran. Le bord rappelle les barres un instant.", |ui| { let mut z = self.s.get().zen; if toggle(ui, &mut z, t).changed() { self.s.get().zen = z; ui.ctx().request_repaint() } });
            if self.c.mode != "fixe" || self.c.split {
                line(ui, t, "Délai au bord", &format!("{:.0} ms avant l'apparition.", self.c.delay * 1000.0), |ui| { let (r, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover()); if let Some(v) = slider(ui, r, self.c.delay / 0.8, ic::HOURGLASS, t, "delai") { self.c.delay = (v * 16.0).round() / 16.0 * 0.8 } });
                line(ui, t, "Pousser contre le bord", match self.c.edge.as_str() { "large" => "Toute la largeur du bord appelle la barre, même dans un navigateur.", "jamais" => "Le bord n'appelle jamais la barre. Restent le bureau et les raccourcis.", _ => "Dans un navigateur, seul le milieu du bord l'appelle : les onglets restent libres." }, |ui| { let o = ["malin", "large", "jamais"]; if let Some(i) = choice(ui, t, &[("Malin", self.c.edge == o[0]), ("Partout", self.c.edge == o[1]), ("Jamais", self.c.edge == o[2])]) { self.c.edge = o[i].into() } });
                line(ui, t, "Alertes par-dessus", "La pilule surgit seule pour un code, une notification ou la fin d'un minuteur.", |ui| { toggle(ui, &mut self.c.peek, t); });
            }
            if cfg!(target_os = "linux") { line(ui, t, "Une barre sur chaque écran", "Coupé : une seule, sur l'écran actif au lancement.", |ui| { toggle(ui, &mut self.c.screens, t); }) }
            line(ui, t, "Forme de la pilule", "", |ui| if let Some(i) = choice(ui, t, &[("Encoche", self.c.notch), ("Flottante", !self.c.notch)]) { self.c.notch = i == 0 });
            line(ui, t, "Déplier la pilule au survol", "", |ui| { toggle(ui, &mut self.c.hub_hover, t); });
            if cfg!(windows) { line(ui, t, "Masquer la barre des tâches", "Elle revient dès que Lucarne se ferme.", |ui| { toggle(ui, &mut self.c.hide_taskbar, t); }) }
            if cfg!(target_os = "linux") { line(ui, t, "Remplacer la barre de KDE", "La range hors de l'écran et reprend Meta et Meta+1 à 9. Tout revient en coupant ce réglage, ou quand Lucarne se ferme.", |ui| { toggle(ui, &mut self.c.hide_taskbar, t); }) }
            line(ui, t, "Lancer au démarrage", "", |ui| if toggle(ui, &mut self.auto, t).changed() && let Err(e) = crate::sys::autostart(Some(self.auto)) { self.msg = Some((e.to_string(), true)); self.auto = false });
        });
        if cfg!(target_os = "linux") { card(ui, t, "Bureaux", |ui| {
            line(ui, t, "Bureaux automatiques", "Un bureau vide t'attend toujours à droite ; ceux que tu vides disparaissent. Meta+Ctrl+→ y va, avec Maj en plus la fenêtre te suit.", |ui| { toggle(ui, &mut self.c.desks_auto, t); });
        }); }
    }
    /// Google Agenda et les autres : une adresse à coller, puis plus rien à faire.
    fn agendas_card(&mut self, ui: &mut Ui, t: &Theme) {
        let s = self.s.clone();
        let feeds = s.get().feeds.clone();
        card(ui, t, "Agendas en ligne", |ui| {
            ui.label(RichText::new("Tes rendez-vous s'affichent dans Lucarne, en lecture seule. Relus tous les quarts d'heure, sans rien envoyer.").font(regular(12.0)).color(t.dim));
            for f in &feeds {
                let r = s.get().feed_reads.get(&f.key()).cloned().unwrap_or_default();
                let when = r.at.map(|a| if a.date_naive() == chrono::Local::now().date_naive() { format!("Lu à {}", a.format("%H:%M")) } else { format!("Lu le {}", a.format("%d/%m à %H:%M")) });
                let say = if !f.on { "Masqué".into() } else if r.busy { "Lecture…".into() } else { match (r.err, when) { (Some(e), Some(w)) => format!("{e}. {w}"), (Some(e), None) => e, (None, Some(w)) => w, _ => "En attente de la première lecture".into() } };
                ui.horizontal(|ui| {
                    let (q, _) = ui.allocate_exact_size(vec2(12.0, 32.0), Sense::hover());
                    ui.painter().circle_filled(q.center(), 5.0, feed_color(f.hue, t));
                    line(ui, t, if f.name.is_empty() { "Agenda" } else { &f.name }, &say, |ui| {
                        let (mut on, mut gone) = (f.on, false);
                        gone |= button(ui, ic::TRASH, "", false, t).on_hover_text("Retirer de Lucarne").clicked();
                        if toggle(ui, &mut on, t).changed() || gone {
                            { let mut d = s.get(); if gone { d.feeds.retain(|x| x.url != f.url) } else if let Some(x) = d.feeds.iter_mut().find(|x| x.url == f.url) { x.on = on } }
                            crate::agendas::changed(&s);
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                let e = ui.add(TextEdit::singleline(&mut self.feed).password(true).desired_width(300.0).margin(Margin::symmetric(10, 8)).background_color(t.raised).hint_text("Colle ici l'adresse iCal"));
                let go = button(ui, ic::PLUS, "Ajouter", false, t).clicked() || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                if go && !self.feed.trim().is_empty() {
                    self.msg = match crate::agendas::add(&s, &self.feed) { Ok(()) => { self.feed.clear(); None } Err(e) => Some((e, true)) };
                }
            });
            line(ui, t, "Google Agenda", "Sur la page qui s'ouvre : ton agenda dans la colonne de gauche, « Intégrer l'agenda », puis copie l'« Adresse secrète au format iCal ». Elle vaut un mot de passe : ne la donne à personne.", |ui| if button(ui, "", "Ouvrir la page", false, t).clicked() {
                if let Err(e) = crate::sys::open(std::path::Path::new("https://calendar.google.com/calendar/u/0/r/settings")) { self.msg = Some((e, true)) }
            });
            line(ui, t, "Les autres", "iCloud, Outlook, Nextcloud… : partage ou publie l'agenda, et colle son lien iCal (webcal:// ou .ics).", |_| {});
        });
    }
    fn data_page(&mut self, ui: &mut Ui, t: &Theme) {
        self.agendas_card(ui, t);
        card(ui, t, "Recherche", |ui| {
            let told = self.wait.as_ref().and_then(|w| w.lock().unwrap().take());
            if let Some((k, m)) = told { (self.key, self.wait) = (k, None); if m.is_some() { self.msg = m } }
            let busy = self.wait.is_some();
            if busy { ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)) }
            line(ui, t, "Raccourci", &if busy { "Le bureau répond…".to_owned() } else if self.key.is_empty() { "Aucun raccourci actif.".to_owned() } else { format!("Actuel : {}", self.key) }, |ui| {
                let mine = self.key == "Alt+Espace";
                if !busy && !(cfg!(windows) && mine) && button(ui, "", if mine { "Rendre Alt+Espace au bureau" } else { "Utiliser Alt+Espace" }, !mine, t).clicked() {
                    self.key_job(Some(!mine));
                }
            });
            let roots = self.c.roots();
            for r in &roots {
                ui.horizontal(|ui| { ui.label(RichText::new(ic::FOLDER).font(icon(18.0)).color(t.accent)); ui.label(r.display().to_string());
                    if roots.len() > 1 && button(ui, ic::X, "", false, t).clicked() { self.c.roots = roots.iter().filter(|x| *x != r).cloned().collect() } });
            }
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut self.root).desired_width(300.0).margin(Margin::symmetric(10, 8)).background_color(t.raised).hint_text("Autre dossier à indexer"));
                if button(ui, ic::PLUS, "Ajouter", false, t).clicked() { let p = std::path::PathBuf::from(self.root.trim()); if p.is_dir() && p.is_absolute() { let mut v = roots.clone(); if !v.contains(&p) { v.push(p) } self.c.roots = v; self.root.clear() } else { self.msg = Some(("Dossier introuvable (chemin complet attendu)".into(), true)) } }
            });
        });
        card(ui, t, "Fichiers", |ui| {
            line(ui, t, "Taille des dossiers", "Calculée en tâche de fond. À couper sur un disque réseau lent.", |ui| { toggle(ui, &mut self.c.files_sizes, t); });
            if cfg!(target_os = "linux") { line(ui, t, "Explorateur par défaut", "Les dossiers s'ouvrent dans Lucarne, même depuis un navigateur. Coupé, celui d'avant reprend sa place.", |ui| if toggle(ui, &mut self.c.files_default, t).changed() {
                self.c.files_asked = true;
                if let Err(e) = crate::sys::desk::manager(Some(self.c.files_default)) { self.msg = Some((e, true)); self.c.files_default ^= true }
            }) }
        });
        card(ui, t, "Version", |ui| {
            let title = format!("Lucarne {}", crate::update::VERSION);
            #[cfg(target_os = "linux")]
            line(ui, t, &title, if crate::sys::appimage::source().is_some() { "Ton gestionnaire d'AppImage installe les nouvelles versions ; relance ensuite Lucarne." } else { "Compilée sur ce PC : git pull, puis ./install.sh." }, |_| {});
            #[cfg(windows)]
            {
                use crate::update::{self, Update as U};
                if !update::installed() { line(ui, t, &title, "Lancée sans installation. Lucarne-Setup.exe apporte les mises à jour.", |_| {}); return }
                let u = self.s.get().update.clone();
                let say = match &u { U::Idle => String::new(), U::Busy(m) => (*m).into(), U::Latest => "C'est la dernière.".into(), U::Ready(v, _) => format!("La version {v} est disponible. Lucarne se relancera."), U::Failed(e) => e.clone() };
                line(ui, t, &title, &say, |ui| match u {
                    U::Busy(_) => {}
                    U::Ready(_, url) => if button(ui, "", "Installer", true, t).clicked() { update::install(&self.s, url) },
                    _ => if button(ui, "", "Chercher", false, t).clicked() { update::look(&self.s) },
                });
                line(ui, t, "Chercher les mises à jour", "Demande à GitHub une fois par jour, sans rien envoyer sur toi.", |ui| { toggle(ui, &mut self.c.updates, t); });
            }
        });
        card(ui, t, "Services en ligne", |ui| {
            line(ui, t, "Météo", "Envoie le nom de la ville à Open-Meteo.", |ui| { toggle(ui, &mut self.c.weather, t); });
            if self.c.weather { ui.add(TextEdit::singleline(&mut self.c.city).desired_width(300.0).margin(Margin::symmetric(10, 8)).background_color(t.raised).hint_text("Ta ville")); }
            line(ui, t, "Paroles synchronisées", "Envoie le titre et l'artiste en cours à LRCLIB.", |ui| { toggle(ui, &mut self.c.lyrics, t); });
        });
        card(ui, t, "Sur cet ordinateur seulement", |ui| {
            line(ui, t, "Historique du presse-papiers", "En mémoire vive. Les mots de passe signalés comme tels sont ignorés.", |ui| { toggle(ui, &mut self.c.clipboard, t); });
            if cfg!(target_os = "linux") { line(ui, t, "Notifications dans la pilule", "Repère aussi les codes de connexion.", |ui| { toggle(ui, &mut self.c.notifications, t); }) }
        });
    }
}
