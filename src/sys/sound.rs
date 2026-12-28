//! Le son sous Linux : on parle directement au serveur (PipeWire ou PulseAudio) par sa prise locale, sans lancer
//! `pactl` ni `wpctl`. Il prévient de ce qui change ; rien ne tourne entre deux.
use super::probe;
use crate::state::*;
use pulseaudio::protocol::*;
use std::{
    ffi::CString,
    io::{BufReader, Read},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::Mutex,
    time::{Duration, Instant},
};

type Res<T> = Result<T, String>;
fn z(e: impl std::fmt::Display) -> String {
    format!("son : {e}")
}
fn txt(c: &Option<CString>) -> String {
    c.as_ref()
        .map(|c| c.to_string_lossy().into_owned())
        .unwrap_or_default()
}
/// Une propriété, sans son zéro final.
fn prop(p: &Props, k: &str) -> String {
    CString::new(k)
        .ok()
        .and_then(|k| p.get_bytes(k))
        .map(|b| String::from_utf8_lossy(b.strip_suffix(&[0]).unwrap_or(b)).into_owned())
        .unwrap_or_default()
}

struct Link {
    io: BufReader<UnixStream>,
    v: u16,
    seq: u32,
    news: Vec<SubscriptionEvent>,
}
impl Link {
    fn open() -> Res<Link> {
        let io =
            UnixStream::connect(pulseaudio::socket_path_from_env().ok_or("son : aucun serveur")?)
                .map_err(z)?;
        // Un serveur figé ne retient personne.
        io.set_read_timeout(Some(Duration::from_secs(3)))
            .map_err(z)?;
        io.set_write_timeout(Some(Duration::from_secs(3)))
            .map_err(z)?;
        let mut l = Link {
            io: BufReader::new(io),
            v: MAX_VERSION,
            seq: 0,
            news: vec![],
        };
        // Un compte tout neuf n'a pas encore ce fichier. PipeWire refuse alors une réponse vide, mais pas une fausse.
        let cookie = pulseaudio::cookie_path_from_env()
            .and_then(|p| std::fs::read(p).ok())
            .filter(|c| c.len() == 256)
            .unwrap_or(vec![0; 256]);
        let a: AuthReply = l.ask(Command::Auth(AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie,
        }))?;
        l.v = a.version.min(MAX_VERSION);
        let mut p = Props::new();
        p.set(Prop::ApplicationName, c"Lucarne");
        let _: SetClientNameReply = l.ask(Command::SetClientName(p))?;
        Ok(l)
    }
    /// Un message : son genre, son numéro et le reste.
    fn next(&mut self) -> Res<(u32, u32, Vec<u8>)> {
        let d = read_descriptor(&mut self.io).map_err(z)?;
        if d.length > 16 << 20 {
            return Err(z("message trop long"));
        }
        let mut b = vec![0; d.length as usize];
        self.io.read_exact(&mut b).map_err(z)?;
        // Deux entiers, précédés chacun d'un octet qui dit leur type.
        let n = |i: usize| {
            b.get(i..i + 4)
                .and_then(|x| x.try_into().ok())
                .map(u32::from_be_bytes)
                .ok_or_else(|| z("message trop court"))
        };
        let (k, s) = (n(1)?, n(6)?);
        if k == CommandTag::SubscribeEvent as u32 {
            let e = TagStructReader::new(&mut &b[10..], self.v)
                .read()
                .map_err(z)?;
            self.news.push(e)
        }
        Ok((k, s, b.split_off(10)))
    }
    fn send(&mut self, c: Command) -> Res<Vec<u8>> {
        self.seq += 1;
        write_command_message(self.io.get_mut(), self.seq, &c, self.v).map_err(z)?;
        loop {
            let (k, s, b) = self.next()?;
            if s != self.seq {
                continue;
            }
            if k == CommandTag::Reply as u32 {
                return Ok(b);
            }
            if k == CommandTag::Error as u32 {
                return Err(z("refusé par le serveur"));
            }
        }
    }
    fn ask<T: TagStructRead>(&mut self, c: Command) -> Res<T> {
        let (b, v) = (self.send(c)?, self.v);
        TagStructReader::new(&mut &b[..], v).read().map_err(z)
    }
    fn sink(&mut self) -> Res<SinkInfo> {
        self.ask(Command::GetSinkInfo(GetSinkInfo {
            index: None,
            name: Some(DEFAULT_SINK.into()),
        }))
    }
    fn mic(&mut self) -> Res<SourceInfo> {
        self.ask(Command::GetSourceInfo(GetSourceInfo {
            index: None,
            name: Some(DEFAULT_SOURCE.into()),
        }))
    }
    /// Dort jusqu'au prochain changement, puis regroupe la rafale : un curseur en produit des dizaines.
    fn wait(&mut self) -> Res<Vec<SubscriptionEvent>> {
        if self.news.is_empty() {
            self.ready(-1);
            self.next()?;
        }
        std::thread::sleep(Duration::from_millis(60));
        while self.ready(0) {
            self.next()?;
        }
        Ok(std::mem::take(&mut self.news))
    }
    fn ready(&self, ms: i32) -> bool {
        if !self.io.buffer().is_empty() {
            return true;
        }
        let mut p = libc::pollfd {
            fd: self.io.get_ref().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        unsafe { libc::poll(&mut p, 1, ms) > 0 }
    }
}

fn level(v: &ChannelVolume) -> f32 {
    v.channels().iter().map(|c| c.as_u32()).max().unwrap_or(0) as f32 / Volume::NORM.as_u32() as f32
}
/// Le nouveau volume, sans toucher à l'équilibre entre gauche et droite.
fn scaled(old: &ChannelVolume, to: f32) -> ChannelVolume {
    let (now, mut v) = (level(old), ChannelVolume::empty());
    for c in old.channels() {
        v.push(Volume::from_u32_clamped(
            (if now > 0.0 {
                c.as_u32() as f32 * to / now
            } else {
                to * Volume::NORM.as_u32() as f32
            })
            .round() as u32,
        ))
    }
    v
}

fn read_audio(s: &S, l: &mut Link) -> Res<()> {
    // Aucune sortie ou aucun micro : le serveur refuse, et la barre garde ce qu'elle affichait.
    let (out, mic) = (
        l.sink().ok().map(|x| {
            (
                level(&x.cvolume),
                x.muted,
                x.name.to_string_lossy().into_owned(),
            )
        }),
        l.mic().is_ok_and(|x| x.muted),
    );
    let Some((v, m, name)) = out else {
        return Ok(());
    };
    // La même sortie qui change de volume : une touche, une molette. Un casque qu'on branche n'est pas un geste.
    static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let same = {
        let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *l, name.clone()) == name
    };
    s.update(|d| {
        if same && !m && v != d.status.vol && d.cfg.hide_taskbar {
            crate::haptic::volume(v)
        }
        let n = (v, m, mic);
        let c = n != (d.status.vol, d.status.muted, d.status.mic_muted);
        (d.status.vol, d.status.muted, d.status.mic_muted) = n;
        c
    });
    Ok(())
}
/// Sorties et applications qui jouent du son.
fn read_streams(s: &S, l: &mut Link) -> Res<()> {
    let def = txt(&l
        .ask::<ServerInfo>(Command::GetServerInfo)?
        .default_sink_name);
    let sinks: Vec<_> = l
        .ask::<SinkInfoList>(Command::GetSinkInfoList)?
        .iter()
        .map(|x| {
            let n = x.name.to_string_lossy().into_owned();
            (
                n.clone(),
                x.description
                    .as_ref()
                    .map_or(n.clone(), |d| d.to_string_lossy().into_owned()),
                n == def,
            )
        })
        .collect();
    let inputs: SinkInputInfoList = l.ask(Command::GetSinkInputInfoList)?;
    // Les applications PipeWire natives ne disent leur processus que dans la fiche du client.
    let clients: ClientInfoList = if inputs
        .iter()
        .any(|x| prop(&x.props, "application.process.id").is_empty())
    {
        l.ask(Command::GetClientInfoList)?
    } else {
        vec![]
    };
    // Nos propres sons ne sont pas une application à régler.
    let v: Vec<Stream> = inputs
        .iter()
        .filter(|x| prop(&x.props, "media.name") != "Retour haptique")
        .filter_map(|x| stream(x, &clients))
        .collect();
    let mut moved = false;
    s.update(|d| {
        moved = d.outputs != sinks;
        let c = d.streams != v || moved;
        d.streams = v;
        d.outputs = sinks;
        c
    });
    // Le son suit le casque qui arrive ou s'en va (src/headset.rs).
    if moved {
        s.poke()
    }
    Ok(())
}
/// Les filtres internes (égaliseur, son surround) ne sont pas des applications.
fn inner(p: &Props) -> bool {
    prop(p, "node.virtual") == "true"
        || !prop(p, "node.link-group").is_empty()
        || prop(p, "application.id") == "org.pulseaudio.pavucontrol"
}
fn stream(x: &SinkInputInfo, clients: &[ClientInfo]) -> Option<Stream> {
    let p = &x.props;
    if inner(p) {
        return None;
    }
    let name = [
        "application.name",
        "application.process.binary",
        "node.name",
        "media.name",
    ]
    .iter()
    .map(|k| prop(p, k))
    .find(|n| !n.is_empty())?;
    let owner = || {
        let c = &clients
            .iter()
            .find(|c| Some(c.index) == x.client_index)?
            .props;
        prop(c, "application.process.id")
            .parse()
            .ok()
            .or_else(|| prop(c, "pipewire.sec.pid").parse().ok())
    };
    let pid: u32 = prop(p, "application.process.id")
        .parse()
        .ok()
        .or_else(owner)
        .unwrap_or(0);
    Some(Stream {
        id: x.index.to_string(),
        name,
        exe: String::new(),
        pids: probe::ancestors(pid),
        vol: level(&x.cvolume),
        muted: x.muted,
        live: !x.corked,
    })
}
/// Noms techniques de moteurs audio (PipeWire/WebRTC/Chromium) à remplacer par l'application réelle.
fn technical_name(s: &str) -> bool {
    let low = s.trim().to_ascii_lowercase();
    low.is_empty()
        || low.contains("webrtc")
        || low.contains("voiceengine")
        || low.starts_with("alsa plug-in")
        || matches!(
            low.as_str(),
            "chromium"
                | "chrome input"
                | "electron"
                | "libwebrtc"
                | "pipewire"
                | "pulseaudio"
                | "bwrap"
                | "flatpak"
                | "xdg-dbus-proxy"
                | "zygote"
        )
}
/// Rend lisible un nom de binaire ou d'identifiant desktop (« helium-browser » → « Helium », « discord » → « Discord »).
fn prettify_app(raw: &str) -> Option<String> {
    let base = std::path::Path::new(raw.trim())
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(raw.trim())
        .trim_end_matches(".desktop")
        .rsplit('.')
        .next()
        .unwrap_or(raw.trim());
    let low = base.to_ascii_lowercase();
    if technical_name(&low)
        || matches!(
            low.as_str(),
            "sh" | "bash" | "zsh" | "fish" | "env" | "python" | "python3" | "node" | "systemd"
        )
    {
        return None;
    }
    let known = match low.as_str() {
        s if s.contains("helium") => Some("Helium"),
        s if s.contains("discord") || s.contains("vesktop") => Some("Discord"),
        s if s.contains("firefox") => Some("Firefox"),
        s if s.contains("brave") => Some("Brave"),
        s if s.contains("vivaldi") => Some("Vivaldi"),
        s if s.contains("zen") => Some("Zen"),
        s if s.contains("google-chrome") || s == "chrome" => Some("Chrome"),
        s if s.contains("telegram") => Some("Telegram"),
        s if s.contains("slack") => Some("Slack"),
        s if s.contains("teams") => Some("Teams"),
        s if s.contains("zoom") => Some("Zoom"),
        s if s.contains("obs") => Some("OBS"),
        s if s.contains("obsidian") => Some("Obsidian"),
        s if s.contains("element") => Some("Element"),
        s if s.contains("signal") => Some("Signal"),
        _ => None,
    };
    if let Some(k) = known {
        return Some(k.to_owned());
    }
    let clean = base
        .trim_end_matches("-bin")
        .trim_end_matches("-browser")
        .trim_end_matches("-desktop");
    let mut chars = clean.chars();
    let first = chars.next()?;
    Some(format!("{}{}", first.to_uppercase(), chars.as_str()))
}
fn proc_cmdline_bin(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let arg0 = raw.split(|b| *b == 0).next()?;
    let s = String::from_utf8_lossy(arg0);
    prettify_app(&s).or_else(|| {
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        prettify_app(comm.trim())
    })
}
fn human_recorder(
    x: &SourceOutputInfo,
    clients: &[ClientInfo],
    windows: &[Win],
    apps: &[App],
) -> Option<String> {
    let p = &x.props;
    let raw_name = prop(p, "application.name");
    let binary = prop(p, "application.process.binary");
    let node = prop(p, "node.name");
    let owner_pid = || {
        let c = &clients
            .iter()
            .find(|c| Some(c.index) == x.client_index)?
            .props;
        prop(c, "application.process.id")
            .parse::<u32>()
            .ok()
            .or_else(|| prop(c, "pipewire.sec.pid").parse().ok())
    };
    let pid = prop(p, "application.process.id")
        .parse::<u32>()
        .ok()
        .or_else(owner_pid)
        .unwrap_or(0);

    // 1. Si le nom déclaré est déjà humain (ex. « OBS Studio », « Audacity »), on le garde tel quel.
    if !technical_name(&raw_name) {
        return Some(raw_name);
    }
    // 2. Remonter la lignée des processus vers une fenêtre ouverte et son application desktop.
    if pid != 0 {
        let anc = probe::ancestors(pid);
        if let Some(w) = windows.iter().find(|w| w.pid != 0 && anc.contains(&w.pid)) {
            if let Some(a) = apps
                .iter()
                .find(|a| a.id == w.app || a.class.eq_ignore_ascii_case(&w.app))
            {
                return Some(a.name.clone());
            }
            if let Some(nice) = prettify_app(&w.app) {
                return Some(nice);
            }
        }
        // 3. Sinon, regarder le binaire des processus parents dans /proc.
        for &a_pid in &anc {
            if let Some(nice) = proc_cmdline_bin(a_pid) {
                return Some(nice);
            }
        }
    }
    // 4. Binaire déclaré par PipeWire, ou nom de nœud, puis repli sur le nom brut.
    prettify_app(&binary)
        .or_else(|| prettify_app(&node))
        .or_else(|| (!raw_name.is_empty()).then_some(raw_name))
        .or_else(|| (!binary.is_empty()).then_some(binary))
        .or_else(|| (!node.is_empty()).then_some(node))
}

/// Applications qui enregistrent un vrai micro. Écouter la sortie du PC (visualiseurs) ou mesurer un niveau
/// (curseur de volume du bureau) ne compte pas.
fn recorders(
    outputs: &[SourceOutputInfo],
    sources: &[SourceInfo],
    clients: &[ClientInfo],
    windows: &[Win],
    apps: &[App],
) -> Vec<String> {
    let mut v: Vec<String> = outputs
        .iter()
        .filter_map(|x| {
            let (p, src) = (
                &x.props,
                sources.iter().find(|s| s.index == x.source_index)?,
            );
            if x.corked
                || src.name.as_bytes().ends_with(b".monitor")
                || prop(&src.props, "device.class") == "monitor"
                || prop(p, "stream.monitor") == "true"
            {
                return None;
            }
            if inner(p)
                || prop(p, "media.name").to_lowercase().contains("peak")
                || txt(&x.resample_method) == "peaks"
            {
                return None;
            }
            human_recorder(x, clients, windows, apps)
        })
        .collect();
    v.sort();
    v.dedup();
    v
}
fn read_recorders(s: &S, l: &mut Link) -> Res<()> {
    let o: SourceOutputInfoList = l.ask(Command::GetSourceOutputInfoList)?;
    let v = if o.is_empty() {
        vec![]
    } else {
        let sources: SourceInfoList = l.ask(Command::GetSourceInfoList)?;
        let clients: ClientInfoList = l.ask(Command::GetClientInfoList).unwrap_or_default();
        let (windows, apps) = {
            let d = s.get();
            (d.windows.clone(), d.apps.clone())
        };
        recorders(&o, &sources, &clients, &windows, &apps)
    };
    s.update(|d| {
        let c = d.status.mic_by != v;
        d.status.mic_by = v;
        c
    });
    Ok(())
}

/// Suit le son tant que la barre tourne. Un serveur absent ou qui redémarre est retrouvé, de moins en moins souvent.
pub fn follow(s: &S) {
    let mut rest = 1;
    loop {
        if let Ok(mut l) = Link::open() {
            rest = 1;
            let _ = listen(s, &mut l);
        }
        std::thread::sleep(Duration::from_secs(rest));
        rest = (rest * 2).min(30);
    }
}
fn listen(s: &S, l: &mut Link) -> Res<()> {
    use {SubscriptionEventFacility as F, SubscriptionMask as M};
    l.send(Command::Subscribe(
        M::SINK | M::SOURCE | M::SINK_INPUT | M::SOURCE_OUTPUT | M::SERVER,
    ))?;
    read_audio(s, l)?;
    read_streams(s, l)?;
    read_recorders(s, l)?;
    loop {
        let v = l.wait()?;
        let any = |f: &[F]| v.iter().any(|e| f.contains(&e.event_facility));
        if any(&[F::Sink, F::Source, F::Server]) {
            read_audio(s, l)?
        }
        if any(&[F::SinkInput, F::Server])
            || v.iter().any(|e| {
                e.event_facility == F::Sink && e.event_type != SubscriptionEventType::Changed
            })
        {
            read_streams(s, l)?
        }
        if any(&[F::SourceOutput, F::Server]) {
            read_recorders(s, l)?
        }
    }
}

/// Joue les sons de Lucarne tant que `mix` en a. Le serveur demande, on remplit : rien n'est écrit d'avance, un cran part aussitôt.
pub fn play(mix: &mut crate::haptic::Mix) -> Res<()> {
    let mut l = Link::open()?;
    // Une sortie vivante redemande du son toutes les dix millisecondes. Muette si longtemps, elle est perdue : on la rouvre.
    l.io.get_ref()
        .set_read_timeout(Some(Duration::from_millis(1500)))
        .map_err(z)?;
    let mut props = Props::new();
    props.set(Prop::MediaName, c"Retour haptique");
    props.set(Prop::MediaRole, c"event");
    // 20 ms d'avance : assez pour ne jamais craquer, trop peu pour se sentir en retard.
    let ahead = crate::haptic::RATE / 50 * 4;
    let r: CreatePlaybackStreamReply =
        l.ask(Command::CreatePlaybackStream(PlaybackStreamParams {
            sample_spec: SampleSpec {
                format: SampleFormat::Float32Le,
                channels: 1,
                sample_rate: crate::haptic::RATE,
            },
            channel_map: ChannelMap::mono(),
            cvolume: Some(ChannelVolume::norm(1)),
            // Comme tout programme du bureau : PULSE_SINK choisit une autre sortie.
            sink_name: std::env::var("PULSE_SINK")
                .ok()
                .and_then(|x| std::ffi::CString::new(x).ok()),
            props,
            buffer_attr: stream::BufferAttr {
                max_length: u32::MAX,
                target_length: ahead,
                pre_buffering: ahead / 2,
                minimum_request_length: ahead / 4,
                ..Default::default()
            },
            flags: stream::StreamFlags {
                adjust_latency: true,
                ..Default::default()
            },
            ..Default::default()
        }))?;
    let mut want = r.requested_bytes;
    let (mut f, mut b) = (vec![], vec![]);
    loop {
        if want >= 4 {
            f.resize((want / 4).min(crate::haptic::RATE) as usize, 0.0);
            let more = mix.fill(&mut f);
            b.clear();
            b.extend(f.iter().flat_map(|x| x.to_le_bytes()));
            write_memblock(l.io.get_mut(), r.channel, &b, 0).map_err(z)?;
            if !more {
                break;
            }
        }
        let (k, _, m) = l.next()?;
        // Chaque nombre est précédé de l'octet de son type : le flux, puis les octets demandés.
        want = if k == CommandTag::Request as u32 {
            m.get(6..10)
                .and_then(|x| x.try_into().ok())
                .map_or(0, u32::from_be_bytes)
        } else if k == CommandTag::PlaybackStreamKilled as u32 {
            return Err(z("la sortie a disparu"));
        } else {
            0
        }
    }
    l.send(Command::DeletePlaybackStream(r.channel)).map(|_| ())
}

/// Le son qui sort du PC, lu sur l'écho de la sortie en cours : le micro n'est jamais ouvert. Une liaison à part, fermée avec lui.
pub struct Listen {
    l: Link,
    s: S,
    sink: String,
    seen: Instant,
}
impl Listen {
    pub fn open(s: &S) -> Res<Listen> {
        let mut l = Link::open()?;
        let sink = txt(&l
            .ask::<ServerInfo>(Command::GetServerInfo)?
            .default_sink_name);
        if sink.is_empty() {
            return Err(z("aucune sortie"));
        }
        let mut props = Props::new();
        props.set(Prop::MediaName, c"Barres de musique");
        // Une tranche toutes les 33 ms : la carte son n'est pas réveillée plus souvent pour nous.
        let (spec, fragment) = (
            SampleSpec {
                format: SampleFormat::Float32Le,
                channels: 1,
                sample_rate: 48000,
            },
            1600 * 4,
        );
        let _: CreateRecordStreamReply =
            l.ask(Command::CreateRecordStream(RecordStreamParams {
                sample_spec: spec,
                channel_map: ChannelMap::mono(),
                source_name: CString::new(format!("{sink}.monitor")).ok(),
                cvolume: Some(ChannelVolume::norm(1)),
                props,
                buffer_attr: stream::BufferAttr {
                    max_length: u32::MAX,
                    fragment_size: fragment,
                    ..Default::default()
                },
                flags: stream::StreamFlags {
                    adjust_latency: true,
                    ..Default::default()
                },
                ..Default::default()
            }))?;
        Ok(Listen {
            l,
            s: s.clone(),
            sink,
            seen: Instant::now(),
        })
    }
}
impl crate::spectrum::Tap for Listen {
    fn rate(&self) -> f32 {
        48000.0
    }
    fn read(&mut self, out: &mut Vec<f32>, calm: bool) -> Res<()> {
        // Le casque vient d'être branché : on écoute la nouvelle sortie.
        if self.seen.elapsed() > Duration::from_secs(1) {
            self.seen = Instant::now();
            if self.s.get().outputs.iter().any(|o| o.2 && o.0 != self.sink) {
                return Err(z("la sortie a changé"));
            }
        }
        let mut wait = if calm { 1000 } else { 120 };
        while self.l.ready(wait) {
            wait = 0;
            let d = read_descriptor(&mut self.l.io).map_err(z)?;
            if d.length > 16 << 20 {
                return Err(z("message trop long"));
            }
            let mut b = vec![0; d.length as usize];
            self.l.io.read_exact(&mut b).map_err(z)?;
            if d.channel != u32::MAX {
                out.extend(b.as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)))
            } else if b.get(1..5)
                == Some(&(CommandTag::RecordStreamKilled as u32).to_be_bytes()[..])
            {
                return Err(z("écoute coupée par le serveur"));
            }
        }
        Ok(())
    }
}

/// Les réglages passent par une seconde liaison, gardée ouverte : l'autre dort en attendant les nouvelles.
fn with<T>(f: impl Fn(&mut Link) -> Res<T>) -> Res<T> {
    static L: Mutex<Option<Link>> = Mutex::new(None);
    let mut g = L.lock().unwrap_or_else(|e| e.into_inner());
    // Le serveur a pu redémarrer depuis la dernière fois : une liaison morte se rouvre, une fois.
    if let Some(l) = g.as_mut() {
        match f(l) {
            Ok(x) => return Ok(x),
            Err(e) if e.ends_with("refusé par le serveur") => return Err(e),
            Err(_) => *g = None,
        }
    }
    let mut l = Link::open()?;
    let r = f(&mut l);
    *g = Some(l);
    r
}
pub fn volume(to: f32) -> Res<()> {
    with(|l| {
        let v = scaled(&l.sink()?.cvolume, to.clamp(0.0, 1.0));
        l.send(Command::SetSinkVolume(SetDeviceVolumeParams {
            device_index: None,
            device_name: Some(DEFAULT_SINK.into()),
            volume: v,
        }))
        .map(|_| ())
    })
}
pub fn mute() -> Res<()> {
    with(|l| {
        let on = !l.sink()?.muted;
        l.send(Command::SetSinkMute(SetDeviceMuteParams {
            device_index: None,
            device_name: Some(DEFAULT_SINK.into()),
            mute: on,
        }))
        .map(|_| ())
    })
}
pub fn mic_mute() -> Res<()> {
    with(|l| {
        let on = !l.mic()?.muted;
        l.send(Command::SetSourceMute(SetDeviceMuteParams {
            device_index: None,
            device_name: Some(DEFAULT_SOURCE.into()),
            mute: on,
        }))
        .map(|_| ())
    })
}
pub fn output(name: &str) -> Res<()> {
    let n = CString::new(name).map_err(z)?;
    with(|l| l.send(Command::SetDefaultSink(n.clone())).map(|_| ()))
}
fn ids(v: &[String]) -> impl Iterator<Item = u32> + '_ {
    v.iter().filter_map(|i| i.parse().ok())
}
pub fn stream_volume(v: &[String], to: f32) -> Res<()> {
    with(|l| {
        ids(v).try_for_each(|i| {
            let x: SinkInputInfo = l.ask(Command::GetSinkInputInfo(i))?;
            l.send(Command::SetSinkInputVolume(SetStreamVolumeParams {
                index: i,
                volume: scaled(&x.cvolume, to.clamp(0.0, 1.0)),
            }))
            .map(|_| ())
        })
    })
}
pub fn stream_mute(v: &[String], on: bool) -> Res<()> {
    with(|l| {
        ids(v).try_for_each(|i| {
            l.send(Command::SetSinkInputMute(SetStreamMuteParams {
                index: i,
                mute: on,
            }))
            .map(|_| ())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn props(v: &[(&str, &str)]) -> Props {
        let mut p = Props::new();
        for (k, x) in v {
            p.set_bytes(
                CString::new(*k).unwrap(),
                CString::new(*x).unwrap().into_bytes_with_nul(),
            )
        }
        p
    }
    #[test]
    fn micro_ecoute_par_qui() {
        let src: Vec<SourceInfo> = [(1, c"alsa_input.usb"), (2, c"alsa_output.pci.monitor")]
            .map(|(index, n)| SourceInfo {
                index,
                name: n.into(),
                ..Default::default()
            })
            .into();
        let o = |source_index, corked, p: &[(&str, &str)]| SourceOutputInfo {
            source_index,
            corked,
            props: props(p),
            ..Default::default()
        };
        let v = [
            o(1, false, &[("application.name", "Discord")]),
            o(1, false, &[("application.name", "Discord")]),
            o(2, false, &[("application.name", "cava")]),
            o(1, true, &[("application.name", "OBS")]),
            o(
                1,
                false,
                &[
                    ("application.name", "plasmashell"),
                    ("media.name", "Peak detect"),
                ],
            ),
            o(9, false, &[("application.name", "perdu")]),
            o(
                1,
                false,
                &[
                    ("application.name", "WEBRTC VoiceEngine"),
                    ("application.process.binary", "helium-browser"),
                ],
            ),
        ];
        assert_eq!(recorders(&v, &src, &[], &[], &[]), ["Discord", "Helium"]);
        // Un nom technique résolu via la fenêtre parente (ex. PID du navigateur).
        let me = std::process::id();
        let me_s = me.to_string();
        let webrtc = [o(
            1,
            false,
            &[
                ("application.name", "WEBRTC VoiceEngine"),
                ("application.process.id", &me_s),
            ],
        )];
        let wins = [Win {
            id: "1".into(),
            app: "org.helium.browser".into(),
            pid: me,
            ..Default::default()
        }];
        let apps = [App {
            id: "org.helium.browser".into(),
            name: "Helium".into(),
            hint: String::new(),
            exec: String::new(),
            icon: String::new(),
            class: "helium".into(),
            terminal: false,
            acts: vec![],
        }];
        assert_eq!(recorders(&webrtc, &src, &[], &wins, &apps), ["Helium"]);
    }
    #[test]
    fn volume_garde_l_equilibre() {
        let vol = |a: &[u32]| {
            let mut v = ChannelVolume::empty();
            for x in a {
                v.push(Volume::from_u32_clamped(*x))
            }
            v
        };
        let raw = |v: ChannelVolume| v.channels().iter().map(|c| c.as_u32()).collect::<Vec<_>>();
        assert_eq!(raw(scaled(&vol(&[65536, 32768]), 0.5)), [32768, 16384]);
        // Parti de zéro, il n'y a plus d'équilibre à garder.
        assert_eq!(raw(scaled(&vol(&[0, 0]), 0.25)), [16384, 16384]);
        assert_eq!(level(&vol(&[])), 0.0);
    }
    /// À lancer à la main, avec un vrai serveur et du son : `cargo test ecoute_reelle -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ecoute_reelle() {
        let s = Shared::demo();
        let c = s.clone();
        std::thread::spawn(move || crate::spectrum::run(&c, Listen::open));
        let c = s.clone();
        std::thread::spawn(move || follow(&c));
        s.meter.look(1, true);
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(200));
            println!("{:.2?} micro {:?}", s.meter.levels(), s.get().status.mic_by);
        }
        s.meter.look(1, false);
        std::thread::sleep(Duration::from_millis(1200));
        assert!(s.meter.levels().is_none());
    }
    #[test]
    fn flux_audio() {
        let me = std::process::id().to_string();
        let clients = [ClientInfo {
            index: 9,
            props: props(&[("pipewire.sec.pid", &me)]),
            ..Default::default()
        }];
        let f = |p: &[(&str, &str)]| {
            stream(
                &SinkInputInfo {
                    index: 7,
                    client_index: Some(9),
                    muted: true,
                    cvolume: scaled(&ChannelVolume::norm(2), 0.5),
                    props: props(p),
                    ..Default::default()
                },
                &clients,
            )
        };
        let s = f(&[
            ("application.name", "Firefox"),
            ("application.process.id", "1"),
        ])
        .unwrap();
        assert!(
            s.id == "7" && s.name == "Firefox" && s.muted && s.live && (s.vol - 0.5).abs() < 0.01
        );
        assert_eq!(
            f(&[("application.name", "natif")]).unwrap().pids[0],
            std::process::id()
        );
        assert!(
            f(&[
                ("application.name", "Filtre"),
                ("node.link-group", "filter-chain-1")
            ])
            .is_none()
        );
    }
}
