//! Ce que l'instantané permet de dire : applications de la barre, sons, bureaux, réseau. Rien ici ne dessine ni n'agit.
use super::*;

/// « Micro : Discord ». PipeWire ouvre la caméra pour le compte d'une autre application : son nom n'apprend rien.
fn used(what: &str, by: &[String]) -> String {
    match by.iter().find(|n| *n != "pipewire") {
        Some(n) => format!("{what} : {n}"),
        None => format!("{what} en service"),
    }
}
impl View {
    pub fn bar_h(&self) -> f32 {
        self.cfg.bar_h()
    }
    /// Côté d'une case d'application, quand la place ne manque pas.
    pub fn unit(&self) -> f32 {
        if self.cfg.dock() { 52.0 } else { 46.0 }
    }
    /// Les applications de la barre : celles qu'on y garde, puis celles qui sont ouvertes.
    pub fn dock(&self) -> Vec<DockItem> {
        let new = |app: Option<App>, key: String, name: String| DockItem {
            app,
            key,
            name,
            wins: vec![],
        };
        let mut v: Vec<DockItem> = self
            .cfg
            .pinned
            .iter()
            .filter_map(|id| self.apps.iter().find(|a| a.id == *id))
            .map(|a| new(Some(a.clone()), a.id.clone(), a.name.clone()))
            .collect();
        // Ordre stable : les fenêtres arrivent triées par empilement.
        let mut wins: Vec<&Win> = self.windows.iter().collect();
        wins.sort_by(|a, b| a.app.cmp(&b.app).then(a.id.cmp(&b.id)));
        for w in wins {
            let app = find_app(&self.apps, &w.app);
            let key = app.map_or(w.app.clone(), |a| a.id.clone());
            if let Some(i) = v.iter_mut().find(|i| i.key == key) {
                i.wins.push(w.clone());
                continue;
            }
            let mut it = new(
                app.cloned(),
                key,
                app.map_or_else(|| w.title.clone(), |a| a.name.clone()),
            );
            it.wins.push(w.clone());
            v.push(it);
        }
        v.truncate(14);
        v
    }
    /// Le son d'une application vient de ses processus ; à défaut, du même nom.
    pub fn sound(&self, it: &DockItem) -> Vec<&Stream> {
        let v: Vec<&Stream> = self
            .streams
            .iter()
            .filter(|s| it.wins.iter().any(|w| s.from(w)))
            .collect();
        if !v.is_empty() {
            return v;
        }
        self.streams
            .iter()
            .filter(|s| !it.wins.is_empty() && s.name.eq_ignore_ascii_case(&it.name))
            .collect()
    }
    /// Une ligne par application, même si elle ouvre plusieurs flux.
    pub fn mixer(&self) -> Vec<(String, Vec<String>, f32, bool)> {
        let mut v: Vec<(String, Vec<String>, f32, bool)> = vec![];
        for s in &self.streams {
            if let Some(x) = v.iter_mut().find(|x| x.0 == s.name) {
                x.1.push(s.id.clone());
                x.2 = x.2.max(s.vol);
                x.3 &= s.muted
            } else {
                v.push((s.name.clone(), vec![s.id.clone()], s.vol, s.muted))
            }
        }
        v.truncate(5);
        v
    }
    pub fn sound_icon(&self, name: &str) -> String {
        format!(
            "icon:{}",
            self.apps
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(name) || a.id.eq_ignore_ascii_case(name))
                .or_else(|| find_app(&self.apps, name))
                .map_or(name, |a| &a.icon)
        )
    }
    pub fn badge(&self, it: &DockItem) -> Option<&Badge> {
        let k = it.key.trim_end_matches(".desktop");
        self.badges.get(k).or_else(|| {
            self.badges
                .iter()
                .find(|b| b.0.eq_ignore_ascii_case(k))
                .map(|b| b.1)
        })
    }
    /// Application au premier plan. Nos propres panneaux prennent le clavier : la dernière fenêtre active reste la bonne.
    pub fn track_front(&mut self) {
        if let Some(w) = self.windows.iter().find(|w| w.active) {
            self.front = w.id.clone()
        } else if !self.windows.iter().any(|w| w.id == self.front) {
            self.front.clear()
        }
    }
    pub fn front_name(&self) -> Option<String> {
        let w = self
            .windows
            .iter()
            .find(|w| self.cfg.app_menu() && w.id == self.front)?;
        Some(find_app(&self.apps, &w.app).map_or_else(
            || w.app.rsplit('.').next().unwrap_or_default().to_owned(),
            |a| a.name.clone(),
        ))
        .filter(|n| !n.is_empty())
    }

    // ---------- bureaux ----------
    pub fn desks_width(&self) -> f32 {
        if self.desks.len() > 1 {
            self.desks.len() as f32 * 16.0 + 22.0
        } else {
            0.0
        }
    }
    /// Un bureau porte le nom de ce qu'on y fait : « 2 : Firefox, Fichiers ».
    pub fn desk_label(&self, i: usize) -> String {
        let Some((id, name, _)) = self.desks.get(i) else {
            return String::new();
        };
        let mut v: Vec<(usize, String)> = self
            .dock()
            .into_iter()
            .map(|d| {
                (
                    d.wins.iter().filter(|w| w.desks.contains(id)).count(),
                    d.name,
                )
            })
            .filter(|x| x.0 > 0)
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        let more = if v.len() > 2 {
            format!(" +{}", v.len() - 2)
        } else {
            String::new()
        };
        let apps = v
            .into_iter()
            .take(2)
            .map(|x| x.1)
            .collect::<Vec<_>>()
            .join(", ");
        // Un nom choisi à la main passe avant tout.
        let own = name
            .strip_prefix("Bureau ")
            .or(name.strip_prefix("Desktop "))
            .is_none_or(|n| n.parse::<u32>().is_err());
        let head = if own {
            name.clone()
        } else {
            format!("Bureau {}", i + 1)
        };
        if apps.is_empty() {
            format!("{head}, vide")
        } else {
            format!("{head} : {apps}{more}")
        }
    }
    /// Le dernier bureau vide, que les bureaux automatiques recréent dès qu'il manque.
    pub fn spare(&self, i: usize) -> bool {
        self.cfg.desks_auto
            && i + 1 == self.desks.len()
            && !self
                .windows
                .iter()
                .any(|w| w.desks.contains(&self.desks[i].0))
    }

    // ---------- en ce moment ----------
    /// Icône et mots de l'état du réseau.
    pub fn net(&self) -> (&'static str, String) {
        let s = &self.st;
        match s.wifi {
            Some(false) if s.net_name.is_empty() => (ic::WIFI_SLASH, "Wi-Fi désactivé".into()),
            Some(true) => (
                ic::WIFI_HIGH,
                if s.net_name.is_empty() {
                    "Wi-Fi non connecté".into()
                } else {
                    format!("Wi-Fi : {}", s.net_name)
                },
            ),
            _ if s.net_name.is_empty() => (ic::WIFI_SLASH, "Hors ligne".into()),
            _ => (ic::NETWORK, format!("Réseau : {}", s.net_name)),
        }
    }
    /// Qui écoute ou filme en ce moment. Micro coupé : personne n'entend rien.
    pub fn live(&self) -> Option<(&'static str, String)> {
        let s = &self.st;
        // Plusieurs regards sur l'écran : ce n'est pas que l'enregistrement, on le dit.
        if self.take && s.seen_by.len() < 2 {
            return Some((ic::VIDEO_CAMERA, "Prise en cours".into()));
        }
        // La caméra passe avant : elle suppose presque toujours le micro, et l'inverse surprend plus.
        let (g, what, by) = if !s.seen_by.is_empty() {
            (ic::MONITOR, "Écran partagé", &s.seen_by)
        } else if !s.cam_by.is_empty() {
            (ic::VIDEO_CAMERA, "Caméra", &s.cam_by)
        } else {
            return None;
        };
        Some((g, used(what, by)))
    }
    /// Une application écoute le micro : ce que son compartiment en dit, et s'il est coupé.
    pub fn mic(&self) -> Option<(String, bool)> {
        let s = &self.st;
        (!s.mic_by.is_empty()).then(|| {
            if s.mic_muted {
                ("Micro coupé".into(), true)
            } else {
                (used("Micro", &s.mic_by), false)
            }
        })
    }
    pub fn soon(&self, now: DateTime<Local>) -> Option<(&Event, i64)> {
        self.events
            .iter()
            .filter(|e| !e.all_day)
            .map(|e| (e, (e.at - now).num_seconds()))
            .filter(|(e, s)| {
                let min = if !self.calm && e.join.is_some() {
                    -600
                } else {
                    -300
                };
                (min..=1800).contains(s)
            })
            .min_by_key(|e| e.1.abs())
    }
    /// Lien de visio du prochain rendez-vous, hors prise ou Focus.
    pub fn join_soon(&self, now: DateTime<Local>) -> Option<(&Event, &str)> {
        (!self.calm)
            .then(|| self.soon(now))
            .flatten()
            .and_then(|(e, _)| e.join_now(now).map(|u| (e, u)))
    }
    /// Sous le titre d'un direct : qui parle, ou ce qui retient la reprise.
    pub fn live_line<'a>(&self, artist: &'a str) -> &'a str {
        if self.stuck {
            "Rouvre son onglet pour reprendre"
        } else if self.waking {
            "Reprise du direct…"
        } else {
            artist
        }
    }
    /// Peut-on revenir en arrière, passer au suivant ? Jamais dans un direct.
    pub fn skips(&self) -> (bool, bool) {
        let Some(m) = &self.heard else {
            return (true, true);
        };
        (!m.no_prev && !self.live, !m.no_next && !self.live)
    }
    pub fn media_line(&self) -> (String, String) {
        match (&self.lyric, &self.media) {
            (Some(l), _) if !l.is_empty() => (l.clone(), String::new()),
            (_, Some(m)) => (m.title.clone(), m.artist.clone()),
            _ => Default::default(),
        }
    }
    /// Dans combien de temps la prochaine ligne se chante, `lead` secondes en avance. Le son seul ne réveille pas la barre dans un silence.
    pub fn next_line(&self, lead: f64) -> Option<f32> {
        let m = self.media.as_ref().filter(|m| m.playing)?;
        let pos = self.media_at() + lead;
        let l = self
            .lyrics
            .get(self.lyrics.partition_point(|l| l.0 <= pos))?;
        let on = m.valid_len().is_none_or(|n| pos < n);
        on.then_some((l.0 - pos) as f32 + 0.02)
    }
    /// Où en est le morceau, en secondes (toujours fini et borné).
    pub fn media_at(&self) -> f64 {
        let raw = self.media_pos.0 + self.media_pos.1.map_or(0.0, |t| t.elapsed().as_secs_f64());
        if !raw.is_finite() || raw <= 0.0 {
            return 0.0;
        }
        match self.media.as_ref().and_then(|m| m.valid_len()) {
            Some(len) => raw.min(len),
            None => raw,
        }
    }
}
