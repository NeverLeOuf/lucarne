//! Rendu hors écran (EGL sans surface) : aperçus et mesures, sans toucher au bureau.
use crate::{
    shell::Shell,
    state::Event,
    state::{self, *},
    sys::layer::Gfx,
};
use egui::*;
use std::time::Instant;

pub fn demo(s: &S, dark: bool) {
    let apps = crate::sys::apps();
    let now = chrono::Local::now();
    let mut d = s.get();
    d.prefers_dark = Some(dark);
    let pick: Vec<App> = [
        "firefox",
        "dolphin",
        "konsole",
        "kate",
        "steam",
        "spectacle",
    ]
    .iter()
    .filter_map(|n| apps.iter().find(|a| a.id.contains(n)).cloned())
    .collect();
    d.windows = pick
        .iter()
        .enumerate()
        .map(|(i, a)| Win {
            id: i.to_string(),
            title: format!("{} — exemple", a.name),
            app: a.id.clone(),
            active: i == 0,
            ..Default::default()
        })
        .collect();
    d.apps = std::sync::Arc::new(apps);
    d.status = Status {
        vol: 0.62,
        wifi: Some(true),
        net_name: "Maison".into(),
        bt: Some(true),
        bt_dev: Some(("Casque".into(), Some(84))),
        battery: Some((0.84, false)),
        brightness: Some(0.7),
        ..Default::default()
    };
    for i in 0..60 {
        let f = i as f32;
        d.stats
            .cpu
            .push_back(0.25 + 0.18 * (f * 0.35).sin() + 0.1 * (f * 1.7).cos());
        d.stats.down.push_back(2.4e6 * (1.0 + (f * 0.5).sin()));
        d.stats.up.push_back(3e5 * (1.0 + (f * 0.8).cos()));
    }
    (d.stats.ram_used, d.stats.ram_total, d.stats.temp) = (15 << 30, 32 << 30, Some(52.0));
    d.stats.disks = vec![("/".into(), 180 << 30, 500 << 30)];
    d.stats.top = vec![
        ("firefox".into(), 6.2, 1_900_000_000),
        ("rustc".into(), 4.1, 820_000_000),
        ("kwin_wayland".into(), 1.3, 310_000_000),
    ];
    d.stats.effort = Some([5, 7]);
    d.weather = Some(Weather {
        place: "Exemple".into(),
        temp: 9.0,
        code: 2,
        day: true,
        days: [
            ("jeu.", 2, 9.),
            ("ven.", 61, 8.),
            ("sam.", 3, 7.),
            ("dim.", 0, 10.),
            ("lun.", 71, 2.),
        ]
        .map(|(a, b, c)| (a.into(), b, 1.0, c))
        .to_vec(),
    });
    d.store.todos = ["Relire le devis", "Acheter du café"]
        .map(|t| Todo {
            text: t.into(),
            done: false,
        })
        .to_vec();
    d.store.events = vec![
        Event {
            title: "Sport".into(),
            at: now + chrono::Duration::hours(22),
            ..Default::default()
        },
        Event {
            title: "Dîner".into(),
            at: now + chrono::Duration::days(3),
            ..Default::default()
        },
    ];
    d.store.stash = vec!["/tmp/maquette.png".into(), "/tmp/contrat.pdf".into()];
    d.streams = vec![
        Stream {
            id: "1".into(),
            name: "Musique".into(),
            vol: 0.7,
            live: true,
            ..Default::default()
        },
        Stream {
            id: "2".into(),
            name: d
                .apps
                .iter()
                .find(|a| Some(&a.id) == d.windows.first().map(|w| &w.app))
                .map_or(String::new(), |a| a.name.clone()),
            vol: 0.4,
            live: true,
            ..Default::default()
        },
    ];
    d.outputs = vec![
        ("a".into(), "Casque".into(), true),
        ("b".into(), "Enceintes".into(), false),
    ];
    d.clips = [
        "https://example.org/article",
        "fn main() {\n    println!(\"salut\");\n}",
        "12 rue des Lilas",
        "Merci, à demain !",
    ]
    .map(ClipEntry::from)
    .into();
}

/// Trois agents. `kind` : « travaille », « attend », « fini » (avec son annonce) ou « tout ».
fn agents(kind: &str) -> crate::agents::Agents {
    use crate::agents::{Agent, Agents, News, Phase};
    let now = chrono::Local::now();
    let ago = |m: i64| now - chrono::Duration::minutes(m);
    let agent = |who: &str, place: &str, phase, note: &str, m| Agent {
        id: who.into(),
        who: who.into(),
        place: place.into(),
        phase,
        note: note.into(),
        since: ago(m),
        at: now,
        pid: None,
        pids: vec![],
        tab: None,
        t3: matches!(kind, "t3" | "demande"),
    };
    let works = agent("Codex", "/x/site-web", Phase::Works, "", 12);
    let waits = agent(
        "Claude Code",
        "/x/lucarne",
        Phase::Waits,
        "Demande ton accord : Bash",
        1,
    );
    let done = agent("Antigravity", "/x/notes", Phase::Done, "", 3);
    let list = match kind {
        "travaille" => vec![works],
        "attend" | "demande" => vec![waits],
        "fini" => vec![done],
        "t3" => vec![agent("Claude Code", "/x/lucarne", Phase::Done, "", 0)],
        _ => vec![works, done, waits],
    };
    Agents {
        news: match kind {
            "fini" => Some(("Antigravity a terminé", "notes", "Antigravity")),
            "t3" => Some((
                "Livrable prêt dans T3 Code",
                "Claude · lucarne",
                "Claude Code",
            )),
            _ => None,
        }
        .map(|(title, body, from)| News {
            title: title.into(),
            body: body.into(),
            phase: Phase::Done,
            from: from.into(),
        }),
        seq: matches!(kind, "fini" | "t3") as u64,
        asks: if kind == "demande" {
            vec![crate::agents::ask::Ask::sample()]
        } else {
            vec![]
        },
        list,
        awake: true,
    }
}

/// `scene` : nom de panneau (search, hub…), « welcome:fait » (gestes accomplis), « welcome:1 » à « 3 » (étapes de la suite), « welcome:vrai » (toute l'entrée en scène), « search:texte », « media », « files », « tasks:demo »…
/// Options : `--cfg={"split":true}` (réglages), `--mouse=x,y` (curseur posé dès la trentième image), `--film`,
/// `--taille=largeur,hauteur`, `--scroll=pixels`, `--agendas` (deux agendas en ligne), `--foule` (120 notifications), `--appel` (une application demande l'attention), `--copie` (coller impossible), `--zone` (icônes de notification), `--bureaux` (quatre bureaux), `--agents=travaille|attend|fini|t3|demande|tout` (agents IA), `--dit=plan|mail` (ce que propose l'encoche), `--flou` (imite le flou du compositeur), `--fenetre=x,y,largeur,hauteur` (une fenêtre derrière la barre).
pub fn run(args: &[String]) -> Result<(), String> {
    let scene = args.first().map_or("bar", |s| s.as_str());
    let out = args.get(1).cloned().unwrap_or("lucarne.png".into());
    let dark = args.get(2).is_none_or(|a| a != "clair");
    let (name, arg) = scene.split_once(':').unwrap_or((scene, ""));
    let (w, h) = args
        .iter()
        .find_map(|a| a.strip_prefix("--taille=")?.split_once(','))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((1600u32, 900u32));
    let g = Gfx::new(None)?;
    let e = |e: khronos_egl::Error| e.to_string();
    let sf = g
        .egl
        .create_pbuffer_surface(
            g.dpy,
            g.cfg,
            &[
                khronos_egl::WIDTH,
                w as i32,
                khronos_egl::HEIGHT,
                h as i32,
                khronos_egl::NONE,
            ],
        )
        .map_err(e)?;
    g.egl
        .make_current(g.dpy, Some(sf), Some(sf), Some(g.ctx))
        .map_err(e)?;
    let mut painter = g.painter()?;
    let ctx = Context::default();
    let s = Shared::demo();
    demo(&s, dark);
    let opt = |k: &str| args.iter().find_map(|a| a.strip_prefix(k));
    if let Some(j) = opt("--cfg=") {
        s.get().cfg = serde_json::from_str(j).map_err(|e| e.to_string())?
    }
    // L'accueil ne s'invite que si on le demande : « welcome », « welcome:fait ».
    s.get().cfg.welcomed = true;
    if args.iter().any(|a| a == "--zone") {
        s.get().tray = ["Discord", "Nextcloud", "Bitwarden", "Steam"]
            .map(|n| Tray {
                id: n.into(),
                name: n.into(),
                ..Default::default()
            })
            .to_vec()
    }
    if args.iter().any(|a| a == "--notes") {
        let v = [
            "Courses\n- lait\n- pain complet",
            "Idées pour le salon\nUn mur vert ?",
            "Tailles de Léa",
        ];
        s.get().store.notes = Some(v.map(String::from).to_vec())
    }
    let mouse = opt("--mouse=")
        .and_then(|m| m.split_once(','))
        .and_then(|(x, y)| Some(pos2(x.parse().ok()?, y.parse().ok()?)));
    let z = crate::config::UI_SCALE;
    // Un fond neutre, pour juger l'interface et rien d'autre ; « --fond » : celui du bureau.
    let wall = if args.iter().any(|a| a == "--fond") {
        crate::sys::wallpaper()
    } else {
        backdrop(dark)
    };
    if let Some(seed) = wall
        .as_ref()
        .and_then(|w| crate::theme::Seed::from_image(w))
    {
        s.get().seed = seed
    }
    if name == "media" || arg == "media" {
        let mut d = s.get();
        d.media = Some(Media {
            player: "x".into(),
            track_id: String::new(),
            url: String::new(),
            no_prev: false,
            no_next: false,
            // « --fige » : un lecteur qui ne laisse pas choisir sa position.
            no_seek: args.iter().any(|a| a == "--fige"),
            title: if args.iter().any(|a| a == "--direct") {
                "Clair de lune – LIVE".into()
            } else {
                "Clair de lune".into()
            },
            artist: "Claude Debussy".into(),
            album: String::new(),
            playing: true,
            // « --sans-duree » : comme un film dont le lecteur tait la durée.
            len: if args.iter().any(|a| a == "--direct" || a == "--sans-duree") {
                0.0
            } else {
                300.0
            },
            art: opt("--pochette=").map_or(String::new(), |p| format!("file://{p}")),
        });
        s.meter.put([0.95, 0.62, 0.78, 0.45, 0.3]);
        d.media_pos = (120.0, Some(Instant::now()));
        // « --pause », « --reprise » : un direct arrêté, ou qui se reconnecte.
        if let Some(m) = &mut d.media {
            m.playing = !args.iter().any(|a| a == "--pause")
        }
        // « --derriere » : en pause, son onglet caché.
        if args.iter().any(|a| a == "--derriere") {
            if let Some(m) = &mut d.media {
                (m.playing, m.player) = (false, "chromium".into())
            }
            (d.aired, d.twitch) = (d.media.clone(), true)
        }
        if args.iter().any(|a| a == "--reprise") {
            let now = Instant::now();
            if let Some(m) = &mut d.media {
                m.playing = false
            }
            d.press(now);
            d.waking = true
        }
        if args.iter().any(|a| a == "--menus") {
            let v = ["Fichier", "Édition", "Affichage", "Aller", "Outils", "Aide"];
            d.titles = (1..).zip(v.map(String::from)).collect()
        }
        if args.iter().any(|a| a == "--paroles") {
            d.cfg.lyrics = true;
            // Verlaine, dans le domaine public.
            d.lyrics = std::sync::Arc::new(
                "Votre âme est un paysage choisi|Que vont charmant masques et bergamasques|Jouant du luth et dansant et quasi|Tristes sous leurs déguisements fantasques||Tout en chantant sur le mode mineur|L'amour vainqueur et la vie opportune|Ils n'ont pas l'air de croire à leur bonheur|Et leur chanson se mêle au clair de lune"
                    .split('|')
                    .enumerate()
                    .map(|(i, l)| crate::state::LyricLine {
                        at: 100.0 + 6.0 * i as f64,
                        text: l.to_owned(),
                        words: Vec::new(),
                    })
                    .collect(),
            );
        }
    }
    s.get().can_paste = !args.iter().any(|a| a == "--copie");
    if args.iter().any(|a| a == "--appel")
        && let Some(w) = s.get().windows.iter_mut().rfind(|w| !w.active)
    {
        w.urgent = true
    }
    if args.iter().any(|a| a == "--foule") {
        s.get().notifs = (0..120)
            .map(|i| state::Notif {
                title: format!("Message {i}"),
                body: String::new(),
                at: chrono::Local::now(),
                code: None,
                mail: None,
                app: String::new(),
                link: None,
            })
            .collect()
    }
    // Google par un lien, et un rendez-vous qui n'est que dans Lucarne.
    if args.iter().any(|a| a == "--google") {
        let mut d = s.get();
        d.feeds = vec![crate::agendas::Feed {
            url: "https://calendar.google.com/calendar/ical/x/private-0/basic.ics".into(),
            on: true,
            ..Default::default()
        }];
        d.store.events = vec![state::Event {
            title: "Dentiste, contrôle annuel".into(),
            at: chrono::Local::now() + chrono::Duration::minutes(1),
            ..Default::default()
        }]
    }
    if args.iter().any(|a| a == "--agendas") {
        let (mut d, now) = (s.get(), chrono::Local::now());
        let day = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|n| n.and_local_timezone(chrono::Local).earliest())
            .unwrap_or(now);
        let e = |title: &str, h: i64, len: i64, hue: u16| state::Event {
            title: title.into(),
            at: day + chrono::Duration::hours(h),
            end: Some(day + chrono::Duration::hours(h + len)),
            all_day: len >= 24,
            hue: Some(hue),
            locked: hue == 150,
            href: "x".into(),
            series: title == "Réunion",
            ..Default::default()
        };
        d.agenda = std::sync::Arc::new(vec![
            e("Vacances", 0, 96, 150),
            e("Point d'équipe", 9, 1, 250),
            e("Déjeuner avec Paul", 12, 2, 250),
            e("Dentiste", 16, 1, 250),
            e("Cinéma", 23, 1, 150),
            e("Marché", 58, 2, 150),
            e("Réunion", 130, 1, 250),
        ]);
        for (n, h) in [("Perso", 250), ("Famille", 150)] {
            let f = crate::agendas::Feed {
                name: n.into(),
                url: format!("https://exemple.org/{n}.ics"),
                on: true,
                hue: h,
                ..Default::default()
            };
            d.feed_reads.insert(
                f.key(),
                crate::agendas::Read {
                    at: Some(now),
                    ..Default::default()
                },
            );
            d.feeds.push(f);
        }
    }
    match opt("--dit=") {
        Some("plan") => s.copied("Jeudi 15h chez le dentiste".into()),
        Some("got") => {
            s.get().got = Some(std::sync::Arc::new(crate::grab::Got::sample(
                &opt("--quoi=")
                    .unwrap_or("/d/rapport annuel 2026.pdf")
                    .split('|')
                    .collect::<Vec<_>>(),
            )))
        }
        Some("deux") => {
            let t = opt("--quoi=").unwrap_or("https://github.com/NeverLeOuf/lucarne");
            s.get().rates.per = [("USD".to_owned(), 1.17)].into();
            crate::twice::ask(&s, t.into(), false)
        }
        Some("agent") => {
            let mut d = s.get();
            d.go_key = "Meta+Entrée".into();
            d.can_paste = true;
        }
        Some("mail") => {
            let mut d = s.get();
            d.notif_seq += 1;
            d.notifs.insert(
                0,
                state::Notif {
                    title: "Notion".into(),
                    body: "mail.google.com\nVotre code de connexion".into(),
                    at: chrono::Local::now(),
                    code: None,
                    mail: Some(crate::codes::Mail::App("thunderbird".into())),
                    app: String::new(),
                    link: None,
                },
            )
        }
        _ => {}
    }
    if let Some(n) = opt("--agents=") {
        s.get().agents = std::sync::Arc::new(agents(n))
    }
    if args.iter().any(|a| a == "--bureaux") {
        let mut d = s.get();
        d.desks = (0..4)
            .map(|i| (format!("d{i}"), format!("Bureau {}", i + 1), i == 1))
            .collect();
        let n = d.windows.len();
        for (i, w) in d.windows.iter_mut().enumerate() {
            w.desks = vec![format!("d{}", i * 3 / n.max(1))]
        }
    }
    if name == "phone" {
        s.get().cfg.share = arg != "eteint";
        s.get().share = std::sync::Arc::new(crate::share::demo(arg))
    }
    // Un envoi en route, encoche fermée ; et l'aimant avec des appareils à portée.
    if name == "transfert" || (name == "aimant" && arg == "telephone") {
        let what = if name == "aimant" { "" } else { name };
        s.get().share = std::sync::Arc::new(crate::share::demo(what))
    }
    if name == "timer" {
        s.get().store.timer = Some(Timer {
            end: chrono::Local::now() + chrono::Duration::seconds(754),
            total: 1500,
            focus: true,
        })
    }
    // « --vu » : quelqu'un reçoit l'écran. « bluetooth:arret » : la puce sans son service.
    if args.iter().any(|a| a == "--vu") {
        let mut d = s.get();
        d.status.seen_by = vec!["obs".into()];
        d.notifs = ["Banque", "Camille", "Livraison"]
            .map(|n| state::Notif {
                title: n.into(),
                body: "Un contenu privé".into(),
                at: chrono::Local::now(),
                code: None,
                mail: None,
                app: String::new(),
                link: None,
            })
            .into();
        d.notif_seq = 3
    }
    if name == "bluetooth" && arg == "arret" {
        let mut d = s.get();
        (d.status.bt, d.status.bt_off, d.status.bt_dev) = (Some(false), true, None)
    }
    if name == "micro" {
        // « micro:coupe », « micro:camera ».
        let st = &mut s.get().status;
        st.mic_by = vec!["Discord".into()];
        st.mic_muted = arg == "coupe";
        if arg == "camera" {
            st.cam_by = vec!["pipewire".into()]
        }
    }
    if matches!(name, "codes" | "connexion" | "connexion2") {
        let mut d = s.get();
        d.vault = std::sync::Arc::new(if arg == "vide" {
            crate::vault::Vault {
                state: crate::vault::State::Ready,
                list: vec![],
            }
        } else {
            crate::vault::demo()
        });
        if name != "codes" {
            d.windows.insert(
                0,
                Win {
                    id: "page".into(),
                    active: true,
                    title: if name == "connexion" {
                        "Two-factor authentication · GitHub — Mozilla Firefox"
                    } else {
                        "Connexion : comptes Google — Mozilla Firefox"
                    }
                    .into(),
                    ..Default::default()
                },
            )
        }
    }
    if name == "code" {
        let mut d = s.get();
        d.notifs.push(Notif {
            title: "Banque".into(),
            body: "Votre code est 482913".into(),
            at: chrono::Local::now(),
            code: Some("482913".into()),
            mail: None,
            app: String::new(),
            link: None,
        });
        d.notif_seq = 1
    }
    if matches!(name, "search") {
        s.get().index_at = None;
        crate::services::reindex(&s)
    }
    let mut tool = crate::tools::make(name, arg, &ctx, &s);
    let mut shell = Shell::new(&ctx, s.clone());
    if name == "welcome" {
        s.get().cfg.welcomed = false;
        // « vrai » : il vient de lui-même, comme au premier lancement.
        if arg != "vrai" {
            shell.welcome_at(arg)
        }
    }
    let bg = wall
        .as_ref()
        .and_then(|w| crate::services::load_file(w, 1600))
        .map(|i| ctx.load_texture("fond", i, Default::default()));
    // Le flou du compositeur, imité pour juger le verre.
    let soft = wall
        .as_ref()
        .and_then(|w| crate::services::load_file(w, 48))
        .filter(|_| args.iter().any(|a| a == "--flou"))
        .map(|i| ctx.load_texture("flou", i, TextureOptions::LINEAR));
    let behind = opt("--fenetre=").map(|o| {
        let v: Vec<i32> = o.split(',').filter_map(|v| v.parse().ok()).collect();
        [0, 1, 2, 3].map(|i| v.get(i).copied().unwrap_or(0))
    });
    {
        let mut d = s.get();
        d.blur = soft.is_some();
        if let Some(w) = d.windows.first_mut() {
            w.area = behind
        }
    }
    let frames = if arg == "vrai" { 210 } else { 90 };
    let mut times = vec![];
    for f in 0..frames {
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(w as f32, h as f32) / z,
            )),
            time: Some(f as f64 / 60.0),
            focused: true,
            ..Default::default()
        };
        // « --alt » : la touche tenue, qui montre les chiffres.
        if f == 20 && args.iter().any(|a| a == "--alt") {
            raw.events
                .push(egui::Event::ModifiersChanged(Modifiers::ALT))
        }
        raw.viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(z);
        // Après un clic, le curseur attend que le clic soit fini pour prendre sa place.
        if f >= if opt("--clic=").is_some() { 44 } else { 30 }
            && let Some(m) = mouse
        {
            raw.events.push(egui::Event::PointerMoved(m))
        }
        if (40..60).contains(&f)
            && let Some(d) = opt("--scroll=").and_then(|d| d.parse::<f32>().ok())
        {
            raw.events.push(egui::Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, -d / 20.0),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Default::default(),
            })
        }
        if f == 2 && tool.is_none() {
            shell.pose(name, arg)
        }
        if f == 2
            && tool.is_none()
            && let Some(c) = Cmd::parse(name)
        {
            s.get().cmds.push(c)
        }
        // « cle » : un lien otpauth:// copié. « envoi » : des fichiers à envoyer au téléphone.
        if f == 2 && name == "cle" {
            s.copied(ClipEntry::Text(
                "otpauth://totp/GitHub:moi?secret=JBSWY3DPEHPK3PXP".into(),
            ))
        }
        if f == 2 && name == "envoi" {
            s.get().share =
                std::sync::Arc::new(crate::share::demo(if arg == "seul" { arg } else { "" }));
            s.order(Cmd::Send(
                (1..=6)
                    .map(|i| format!("/tmp/vacances-{i}.jpg").into())
                    .collect(),
            ))
        }
        // L'aimant : « aimant » pendant le glisser, « depot:image », « depot:texte », « depot:resume » une fois lâché.
        if f == 2 && name == "aimant" {
            let mut d = s.get();
            d.drag.away = Some(Instant::now());
            d.drag.over = arg == "dessus";
            d.drag.kind = crate::shelf::Kind::Image;
            if arg == "telephone" {
                (d.drag.over, d.drag.pos) = (true, Some(pos2(640.0, 180.0)))
            }
        }
        if f == 2 && name == "depot" {
            let (files, text) = match arg {
                "image" | "image-prete" => (vec!["assets/essai-lecture.png".into()], None),
                f if f.starts_with('/') => (vec![f.into()], None),
                "2fa" | "2fa-fait" => (vec![crate::vault::import::sample()], None),
                _ => (vec![], Some("Bonjour, on se retrouve pour déjeuner demain à 13 h 30 ? Paul apporte les plans du salon, et il faudra choisir la couleur des murs avant vendredi.".to_owned())),
            };
            let mut d = s.get();
            d.drag.land(files, text)
        }
        // Un casque se connecte : « casque », « casque:trio » (chaque écouteur), « casque:faible », « casque:ailleurs ».
        if name == "casque" && (f == 2 || f == 10) {
            use crate::headset::{Headset, Part, seen};
            let heads = vec![Headset {
                id: "a".into(),
                name: "Mes écouteurs".into(),
                level: Some(if arg == "faible" { 12 } else { 84 }),
                parts: if arg == "trio" {
                    vec![(Part::Left, 84), (Part::Right, 79), (Part::Case, 15)]
                } else {
                    vec![]
                },
                out: Some("a".into()),
                ..Default::default()
            }];
            let here = f == 10 && arg != "ailleurs";
            for o in &mut s.get().outputs {
                o.2 = (o.0 == "a") == here
            }
            seen(&s, None, if f == 2 { vec![] } else { heads })
        }
        if f == 24 && name == "depot" && arg == "2fa-fait" {
            std::sync::Arc::make_mut(&mut s.get().shelf).out = Some(crate::shelf::Out::Keys(
                "1 compte ajouté au coffre".into(),
                true,
            ))
        }
        if f == 10 && name == "depot" && arg == "image-prete" {
            let v = vec!["/tmp/vacances-allégée.jpg".into()];
            std::sync::Arc::make_mut(&mut s.get().shelf).out =
                Some(crate::shelf::Out::Files(v, "3,1 Mo de moins".into()))
        }
        if f == 10 && name == "depot" && arg == "resume" {
            let said = "- Déjeuner demain à 13 h 30, avec Paul et ses plans du salon.\n- Couleur des murs à choisir avant vendredi.";
            std::sync::Arc::make_mut(&mut s.get().shelf).out =
                Some(crate::shelf::Out::Text("Résumé", said.into()))
        }
        if f == 30
            && name != "aimant"
            && name != "depot"
            && !matches!(name, "casque" | "net" | "bluetooth")
            && tool.is_none()
            && !arg.is_empty()
            && arg != "media"
            && name != "welcome"
        {
            raw.events.push(egui::Event::Text(arg.into()))
        }
        // Arrêt sur image d'un changement : un clic ou une seconde commande à l'image 40.
        if (40..42).contains(&f)
            && let Some(m) = opt("--clic=")
                .and_then(|m| m.split_once(','))
                .and_then(|(x, y)| Some(pos2(x.parse().ok()?, y.parse().ok()?)))
        {
            raw.events.push(egui::Event::PointerMoved(m));
            raw.events.push(egui::Event::PointerButton {
                pos: m,
                button: PointerButton::Primary,
                pressed: f == 40,
                modifiers: Default::default(),
            });
        }
        // Ce qu'on écrit dans le champ cliqué ; « _ » : espace, « ¶ » : Entrée.
        if f == 46
            && let Some(x) = opt("--tape=")
        {
            raw.events
                .push(egui::Event::Text(x.trim_end_matches('¶').replace('_', " ")))
        }
        if f == 50 && opt("--tape=").is_some_and(|x| x.ends_with('¶')) {
            raw.events.push(egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            })
        }
        if f == 40
            && tool.is_none()
            && let Some(c) = opt("--puis=")
        {
            if let Some(x) = Cmd::parse(c) {
                s.get().cmds.push(x)
            } else {
                s.toast(c)
            }
        }
        if name == "hub" && opt("--clic=").is_none_or(|_| f < 40) {
            raw.events
                .push(egui::Event::PointerMoved(pos2(w as f32 / 2.0 / z, 20.0)))
        }
        let t0 = Instant::now();
        let mut o = ctx.run_ui(raw, |ui| {
            if let Some(t) = &mut tool {
                t.ui(ui)
            } else {
                if let Some(b) = &bg {
                    crate::ui::cover(ui.painter(), ui.ctx().viewport_rect(), 0.0, b, 1.0)
                }
                if let Some([x, y, w, h]) = behind {
                    let r = Rect::from_min_size(
                        pos2(x as f32, y as f32) / z,
                        vec2(w as f32, h as f32) / z,
                    );
                    ui.painter().rect_filled(r, 8.0, Color32::from_gray(245));
                    for i in 0..60 {
                        ui.painter().text(
                            r.min + vec2(20.0, 8.0 + i as f32 * 18.0),
                            Align2::LEFT_TOP,
                            "Du texte dans une fenêtre, derrière la barre. ".repeat(6),
                            FontId::proportional(14.0),
                            Color32::BLACK,
                        );
                    }
                }
                if let Some(b) = &soft {
                    let v = ui.ctx().viewport_rect();
                    for (r, rad) in &shell.panes {
                        ui.painter().add(
                            epaint::RectShape::filled(
                                *r,
                                CornerRadius::same(*rad as u8),
                                Color32::WHITE,
                            )
                            .with_texture(
                                b.id(),
                                Rect::from_min_max(
                                    pos2(r.min.x / v.width(), r.min.y / v.height()),
                                    pos2(r.max.x / v.width(), r.max.y / v.height()),
                                ),
                            ),
                        );
                    }
                }
                shell.ui(ui)
            }
        });
        let prims = ctx.tessellate(o.shapes, o.pixels_per_point);
        times.push(t0.elapsed().as_secs_f32() * 1000.0);
        painter.clear([w, h], [0.1, 0.1, 0.12, 1.0]);
        painter.paint_and_update_textures(
            [w, h],
            o.pixels_per_point,
            &prims,
            &mut o.textures_delta,
        );
        // Laisse aux threads d'images le temps de livrer.
        std::thread::sleep(std::time::Duration::from_millis(if f < 20 {
            12
        } else {
            2
        }));
        // --film, ou --film=première,dernière,pas
        let film = opt("--film=")
            .map(|o| {
                o.split(',')
                    .filter_map(|n| n.parse::<i32>().ok())
                    .collect::<Vec<_>>()
            })
            .or(args.iter().any(|a| a == "--film").then(|| vec![2, 50, 4]));
        if let Some([a, b, n]) = film.as_deref()
            && f >= *a
            && f < *b
            && (f - a) % n.max(&1) == 0
        {
            save(
                &painter,
                w,
                h,
                &out.replace(".png", &format!("-{f:03}.png")),
            )?
        }
    }
    save(&painter, w, h, &out)?;
    times.sort_by(f32::total_cmp);
    println!(
        "{scene} -> {out} | image CPU : médiane {:.2} ms, max {:.2} ms",
        times[times.len() / 2],
        times[times.len() - 1]
    );
    painter.destroy();
    let _ = std::fs::remove_file(backdrop_path());
    Ok(())
}
fn backdrop_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("lucarne-fond-{}.png", std::process::id()))
}
/// Dégradé gris, à peine bleuté, écrit dans le dossier temporaire.
fn backdrop(dark: bool) -> Option<std::path::PathBuf> {
    let (a, b) = if dark {
        ([38.0, 41.0, 47.0], [16.0, 17.0, 20.0])
    } else {
        ([236.0, 238.0, 241.0], [190.0, 196.0, 205.0])
    };
    let img = image::RgbImage::from_fn(1600, 900, |x, y| {
        let k = (x as f32 / 1600.0 + 2.0 * y as f32 / 900.0) / 3.0;
        // Un grain d'un demi-ton : sans lui, le dégradé fait des marches.
        let grain = ((x * 7 + y * 13) % 8) as f32 / 8.0;
        image::Rgb([0, 1, 2].map(|i| (lerp(a[i]..=b[i], k) + grain) as u8))
    });
    let p = backdrop_path();
    img.save(&p).ok()?;
    Some(p)
}
fn save(p: &egui_glow::Painter, w: u32, h: u32, out: &str) -> Result<(), String> {
    let i = p.read_screen_rgba([w, h]);
    let mut b = i.as_raw().to_vec();
    b.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    image::save_buffer(out, &b, w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())
}
