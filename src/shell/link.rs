//! Relier un agenda : choisir d'où il vient, suivre le chemin affiché, copier. Lucarne fait le reste.
//! Le panneau reste ouvert pendant qu'on est sur le site d'Apple ou de Google : c'est là que la consigne sert.
use super::*;
use crate::agendas::{self, Guide, Want};
use crate::caldav::Who;

const W: f32 = 440.0;
const PAD: f32 = 24.0;

/// Par où l'on passe.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Way {
    #[default]
    Pick,
    Apple,
    Google,
    GoogleKey,
    Read(Guide), // un lien, en lecture seule
    Other,
}
#[derive(Default)]
pub(super) struct Link {
    way: Way,
    user: String,
    key: String,
    url: String,
    left: bool,  // Échap vient de reculer
    asked: bool, // la page du site est ouverte, on attend
    fault: Option<String>,
    tall: f32,
}
impl Link {
    /// Pour les captures.
    #[cfg(target_os = "linux")]
    pub fn demo(&mut self, arg: &str, cx: &mut Cx) {
        cx.ask(Ask::Open(Open::Link));
        self.go(
            match arg {
                "" | "fait" | "lien" => Way::Pick,
                "google" => Way::Read(Guide::Google),
                "icloud" => Way::Read(Guide::Apple),
                "compte" => Way::Google,
                "essai" | "essai-attente" | "essai-refus" => Way::GoogleKey,
                "autre" => Way::Other,
                _ => Way::Apple,
            },
            cx,
        );
        if ["essai-attente", "essai-refus"].contains(&arg) {
            self.user = "lea@gmail.com".into();
            self.asked = true
        }
        if ["attente", "refus", "relie"].contains(&arg) {
            self.user = "lea@icloud.com".into();
            self.asked = true
        }
        let mut d = cx.s.get();
        d.link.want = Some((Want::Address, std::time::Instant::now()));
        d.link.busy = arg == "relie";
        if arg == "refus" {
            d.link.err = Some("Apple refuse cette adresse ou ce mot de passe".into())
        }
        if arg == "essai-refus" {
            d.link.err = Some(crate::caldav::Fault::Password.say(Who::GoogleKey))
        }
        if arg == "fait" {
            let a = agendas::Account {
                who: Who::Apple,
                user: "lea@icloud.com".into(),
            };
            d.feeds = [
                ("Personnel", 250, true),
                ("Famille", 150, true),
                ("Jours fériés", 55, false),
            ]
            .map(|(n, hue, write)| agendas::Feed {
                name: n.into(),
                url: n.into(),
                on: true,
                hue,
                account: Some(a.clone()),
                write,
                main: hue == 250,
            })
            .to_vec();
            d.link.done = Some(agendas::Done {
                say: "iCloud est relié".into(),
                feeds: d.feeds.iter().map(|f| f.key()).collect(),
            })
        }
    }
    pub fn take(&mut self, way: Way, cx: &mut Cx) {
        agendas::cancel(cx.s);
        self.go(way, cx)
    }
    fn go(&mut self, way: Way, cx: &mut Cx) {
        if way == Way::Pick {
            agendas::cancel(cx.s)
        }
        (self.way, self.asked, self.fault) = (way, false, None);
        self.forget();
        agendas::wait_for(
            cx.s,
            matches!(way, Way::Read(_) | Way::Other).then_some(Want::Address),
        );
        cx.typing = false;
        cx.wave = (
            cx.now,
            vec2(if way == Way::Pick { -24.0 } else { 24.0 }, 0.0),
        )
    }
    fn forget(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
        zeroize::Zeroize::zeroize(&mut self.url)
    }
}

/// Du texte qui va à la ligne. Rend sa hauteur.
fn words(p: &Painter, at: Pos2, s: &str, f: FontId, c: Color32, w: f32) -> f32 {
    // Un guillemet ne passe pas seul à la ligne.
    let s = s.replace("« ", "«\u{a0}").replace(" »", "\u{a0}»");
    let mut job = text::LayoutJob::default();
    job.wrap.max_width = w;
    // Le bouton « trois points » du site, dessiné comme là-bas : la police du texte ne l'a pas.
    for (i, part) in s.split('⋮').enumerate() {
        if i > 0 {
            job.append(
                ic::DOTS_THREE_VERTICAL,
                0.0,
                TextFormat::simple(icon(14.0), c),
            )
        }
        job.append(part, 0.0, TextFormat::simple(f.clone(), c))
    }
    let g = p.layout_job(job);
    let h = g.size().y;
    p.galley(at, g, c);
    h
}
/// Un champ sous son nom.
fn field(
    ui: &mut Ui,
    q: Rect,
    name: &str,
    hint: &str,
    v: &mut String,
    hide: bool,
    cx: &mut Cx,
) -> bool {
    let t = cx.t;
    text(
        ui.painter(),
        q.left_top() - vec2(0.0, 12.0),
        Align2::LEFT_CENTER,
        name,
        semi(12.0),
        t.dim,
    );
    rr(ui.painter(), q, R_CTRL, t.raised);
    let e = ui.put(
        q.shrink2(vec2(12.0, 4.0)),
        TextEdit::singleline(v)
            .id(Id::unique(("relier", name)))
            .char_limit(2000)
            .password(hide)
            .frame(Frame::NONE)
            .font(regular(13.0))
            .align(Align2::LEFT_CENTER)
            .hint_text(RichText::new(hint).color(t.dim)),
    );
    cx.typing |= e.has_focus() || e.clicked();
    if e.has_focus() {
        ui.painter().rect_stroke(
            q,
            CornerRadius::same(R_CTRL as u8),
            Stroke::new(1.5, t.fill),
            StrokeKind::Inside,
        );
    }
    e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

impl Panel for Link {
    fn size(&self, cx: &Look) -> Vec2 {
        let h = if self.tall > 0.0 { self.tall } else { 376.0 };
        vec2(W, h.min(cx.high - 2.0 * cx.band - BACK))
    }
    fn open(&mut self, cx: &mut Cx) {
        // Rouvert pendant qu'une réponse est attendue : on reprend où l'on en était.
        let l = cx.s.get().link.clone();
        if !l.busy && l.want.is_none() {
            agendas::cancel(cx.s);
            (self.way, self.asked, self.fault) = (Way::Pick, false, None)
        }
    }
    fn back(&mut self) -> bool {
        // Échap recule ; il ne ferme que depuis le premier écran.
        self.left = self.way != Way::Pick;
        self.left
    }
    fn shut(&mut self) {
        self.forget()
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        cx.typing = false;
        let t = cx.t;
        let p = ui.painter().clone();
        if std::mem::take(&mut self.left) {
            self.go(Way::Pick, cx)
        }
        let link = cx.s.get().link.clone();
        let done = link.done.clone();
        // Un nouvel essai est parti : le reproche d'avant ne cache pas sa réponse.
        if link.busy {
            self.fault = None
        }
        let (x, w) = (r.left() + PAD, r.width() - 2.0 * PAD);
        let back = self.way != Way::Pick && done.is_none();
        let head = match (&done, self.way) {
            (Some(d), _) => d.say.as_str(),
            (_, Way::Pick) => "Ajouter un agenda",
            (_, Way::Apple) => "Relier iCloud",
            (_, Way::Google | Way::GoogleKey) => "Relier Google",
            (_, Way::Read(Guide::Google)) => "Agenda Google",
            (_, Way::Read(Guide::Apple)) => "Agenda iCloud",
            (_, Way::Other) => "Un autre agenda",
        };
        let top = r.top() + 36.0;
        let shift = fade(ui.ctx(), ui.scope_id().with("retour"), back, 0.16) * 28.0;
        if back
            && icon_btn(
                ui,
                pos2(x + 8.0, top),
                16.0,
                ic::CARET_LEFT,
                &t,
                "relier retour",
            )
            .on_hover_text("Revenir au choix")
            .clicked()
        {
            return self.go(Way::Pick, cx);
        }
        text_clip(
            &p,
            pos2(x + shift, top),
            Align2::LEFT_CENTER,
            head,
            display(20.0),
            t.text,
            w - shift - 32.0,
        );
        if icon_btn(
            ui,
            pos2(r.right() - PAD - 4.0, top),
            14.0,
            ic::X,
            &t,
            "relier fermer",
        )
        .on_hover_text("Fermer")
        .clicked()
        {
            agendas::cancel(cx.s);
            self.way = Way::Pick;
            return cx.go(Open::None);
        }
        let base = ui.opacity();
        let (b, _) = cx.rise(ui, base, r, 0);
        let x = b.left() + PAD;
        let mut y = r.top() + 72.0;
        if done.is_some() {
            y = self.done(ui, x, y, w, &link, cx)
        } else {
            y = match self.way {
                Way::Pick => self.pick(ui, x, y, w, &link, cx),
                Way::Apple => self.key(ui, x, y, w, Who::Apple, &link, cx),
                Way::GoogleKey => self.key(ui, x, y, w, Who::GoogleKey, &link, cx),
                Way::Google => self.google(ui, x, y, w, &link, cx),
                Way::Read(g) => self.read(ui, x, y, w, Some(g), &link, cx),
                Way::Other => self.read(ui, x, y, w, None, &link, cx),
            };
            // Ce qui n'a pas marché, là où l'on regarde déjà.
            if let Some(e) = self
                .fault
                .as_ref()
                .or(link.err.as_ref())
                .filter(|_| !link.busy)
            {
                y += 12.0;
                text(
                    ui.painter(),
                    pos2(x + 8.0, y + 8.0),
                    Align2::CENTER_CENTER,
                    ic::INFO,
                    icon(14.0),
                    t.warn,
                );
                y += words(
                    ui.painter(),
                    pos2(x + 24.0, y),
                    e,
                    regular(13.0),
                    t.warn,
                    w - 24.0,
                )
            }
        }
        let tall = (y + PAD - r.top()).round();
        if (tall - self.tall).abs() > 0.5 {
            self.tall = tall;
            ui.ctx().request_repaint()
        }
        ui.set_opacity(base)
    }
}

impl Link {
    /// D'où vient l'agenda. Chaque ligne dit ce qu'on pourra vraiment y faire.
    fn pick(
        &mut self,
        ui: &mut Ui,
        x: f32,
        mut y: f32,
        w: f32,
        l: &agendas::Link,
        cx: &mut Cx,
    ) -> f32 {
        let t = cx.t;
        let drag = cx.v.drag.over;
        let google = if crate::google::ready() {
            "Voir, ajouter et supprimer sur tous tes appareils"
        } else {
            "Voir. Pour ajouter, Lucarne ouvre Google, déjà rempli"
        };
        for (i, (g, name, say)) in [
            (
                ic::CLOUD,
                "Apple iCloud",
                "Voir, ajouter et supprimer sur tous tes appareils",
            ),
            (ic::CALENDAR_BLANK, "Google Agenda", google),
            (
                ic::FILE,
                if drag {
                    "Lâche-le ici"
                } else {
                    "Un fichier .ics ou .zip"
                },
                "Glisse-le ici ou choisis-le. Une copie, sans mise à jour",
            ),
            (
                ic::LINK,
                "Un lien",
                "Outlook, école, club de sport… Voir seulement",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut q = Rect::from_min_size(pos2(x - 12.0, y), vec2(w + 24.0, 56.0));
            let (resp, h) = tap(ui, &mut q, ("relier", i));
            let k = fade(ui.ctx(), resp.id.with("vise"), drag && i == 2, 0.12);
            let p = ui.painter();
            rr(
                p,
                q,
                R_CARD,
                t.raised
                    .gamma_multiply(0.7 * h)
                    .lerp_to_gamma(t.accent.gamma_multiply(0.18), k),
            );
            text(
                p,
                pos2(q.left() + 24.0, q.center().y),
                Align2::CENTER_CENTER,
                g,
                icon(22.0),
                t.accent,
            );
            text(
                p,
                pos2(q.left() + 48.0, q.center().y - 9.0),
                Align2::LEFT_CENTER,
                name,
                semi(15.0),
                t.text,
            );
            text_clip(
                p,
                pos2(q.left() + 48.0, q.center().y + 11.0),
                Align2::LEFT_CENTER,
                if i == 2 && l.busy {
                    "Ajout de tes rendez-vous…"
                } else {
                    say
                },
                regular(12.0),
                t.dim,
                q.width() - 60.0,
            );
            y += 60.0;
            if resp.clicked() {
                match i {
                    0 => self.go(Way::Apple, cx),
                    1 if crate::google::ready() => self.go(Way::Google, cx),
                    1 => self.go(Way::Read(Guide::Google), cx),
                    2 => agendas::browse(cx.s),
                    _ => self.go(Way::Other, cx),
                }
            }
        }
        y - 4.0
    }
    /// Une étape numérotée, sur autant de lignes qu'il faut.
    fn step(ui: &Ui, x: f32, y: f32, w: f32, n: usize, s: &str, t: &Theme) -> f32 {
        let p = ui.painter();
        let c = pos2(x + 10.0, y + 9.0);
        p.circle_filled(c, 10.0, t.fill);
        text(p, c, Align2::CENTER_CENTER, n, semi(12.0), t.on_accent);
        words(p, pos2(x + 32.0, y), s, regular(13.0), t.text, w - 32.0).max(20.0)
    }
    /// L'attente, ou la connexion en cours.
    fn waiting(ui: &Ui, x: f32, y: f32, say: &str, busy: bool, cx: &Cx) {
        let t = cx.t;
        let k = if pace().kind == Motion::Off || !busy {
            1.0
        } else {
            ui.ctx().request_repaint_after_secs(0.033);
            0.65 + 0.35 * (cx.now * 4.0).sin() as f32
        };
        ui.painter()
            .circle_filled(pos2(x + 10.0, y), 4.0, t.accent.gamma_multiply(k));
        text(
            ui.painter(),
            pos2(x + 32.0, y),
            Align2::LEFT_CENTER,
            say,
            semi(13.0),
            t.text,
        );
    }
    /// Avec un mot de passe réservé à Lucarne, créé sur le site.
    #[allow(clippy::too_many_arguments)]
    fn key(
        &mut self,
        ui: &mut Ui,
        x: f32,
        mut y: f32,
        w: f32,
        who: Who,
        l: &agendas::Link,
        cx: &mut Cx,
    ) -> f32 {
        let t = cx.t;
        let apple = who == Who::Apple;
        let page = agendas::key_page(who);
        if l.busy {
            Self::waiting(
                ui,
                x,
                y + 12.0,
                if apple {
                    "Connexion à iCloud…"
                } else {
                    "Connexion à Google…"
                },
                true,
                cx,
            );
            return y + 24.0;
        }
        let mail = self.user.trim().contains('@');
        y += 20.0;
        let q = Rect::from_min_size(pos2(x, y), vec2(w, 36.0));
        let mut enter = field(
            ui,
            q,
            if apple {
                "L'adresse e-mail de ton compte Apple"
            } else {
                "Ton adresse Gmail"
            },
            if apple {
                "nom@icloud.com"
            } else {
                "nom@gmail.com"
            },
            &mut self.user,
            false,
            cx,
        );
        y += 52.0;
        if !self.asked {
            y += words(
                ui.painter(),
                pos2(x, y),
                if apple {
                    "Apple va te donner un mot de passe réservé à Lucarne. Le tien, Lucarne ne le demande jamais."
                } else {
                    "À essayer : Google ne l'accepte pas pour tous les comptes. S'il refuse, Lucarne te le dit tout de suite, et rien ne change dans ton agenda. Il faut la validation en deux étapes de Google."
                },
                regular(13.0),
                t.dim,
                w,
            ) + 16.0;
            enter |= shelf::act(
                ui,
                Rect::from_min_size(pos2(x, y), vec2(w, 36.0)),
                if apple {
                    "Ouvrir la page d'Apple"
                } else {
                    "Ouvrir la page de Google"
                },
                true,
                cx,
            );
            if enter {
                if mail {
                    (self.asked, self.fault) = (true, None);
                    agendas::wait_for(cx.s, Some(Want::Key(who, self.user.trim().into())));
                    cx.s.act(Action::Url(page.into()));
                    cx.typing = false
                } else {
                    self.fault = Some(
                        if apple {
                            "Écris d'abord l'adresse de ton compte Apple"
                        } else {
                            "Écris d'abord ton adresse Gmail"
                        }
                        .into(),
                    )
                }
            }
            y += 36.0;
        } else {
            // L'adresse a pu être corrigée après coup.
            if let Some((Want::Key(_, u), _)) = &mut cx.s.get().link.want
                && u != self.user.trim()
            {
                *u = self.user.trim().into()
            }
            let copy = if cx.v.cfg.clipboard {
                "Copie le mot de passe affiché : Lucarne se connecte tout seul"
            } else {
                "Copie le mot de passe affiché, puis colle-le ici"
            };
            let steps: &[&str] = if apple {
                &[
                    "Dans « Connexion et sécurité », ouvre « Mots de passe pour applications ». Pas « Mot de passe » : celui-là est le vrai, on n'y touche pas",
                    "Touche + ou « Générer un mot de passe », écris Lucarne, puis Créer",
                    copy,
                ]
            } else {
                &["Écris Lucarne comme nom d'application, puis Créer", copy]
            };
            for (i, s) in steps.iter().enumerate() {
                y += Self::step(ui, x, y, w, i + 1, s, &t) + 12.0
            }
            y += 20.0;
            let q = Rect::from_min_size(pos2(x, y), vec2(w - 112.0, 36.0));
            let go = field(
                ui,
                q,
                if cx.v.cfg.clipboard {
                    "Ou colle-le ici"
                } else {
                    "Colle-le ici"
                },
                if apple {
                    "abcd-efgh-ijkl-mnop"
                } else {
                    "abcd efgh ijkl mnop"
                },
                &mut self.key,
                true,
                cx,
            );
            let b = Rect::from_min_size(pos2(q.right() + 8.0, y), vec2(104.0, 36.0));
            if shelf::act(ui, b, "Se connecter", true, cx) || go {
                self.fault = agendas::connect(cx.s, who, &self.user, &self.key).err();
                if self.fault.is_none() {
                    self.forget()
                }
            }
            y += 44.0;
            if link_word(
                ui,
                pos2(x, y + 10.0),
                if apple {
                    "Rouvrir la page d'Apple"
                } else {
                    "Rouvrir la page de Google"
                },
                cx,
            ) {
                cx.s.act(Action::Url(page.into()))
            }
            // Refusé : l'autre chemin est là, sans avoir à le chercher.
            if apple || l.err.is_none() {
                return y + 20.0;
            }
            y += 20.0
        }
        y += 8.0;
        if link_word(
            ui,
            pos2(x, y + 10.0),
            if apple {
                "Je veux seulement voir un calendrier"
            } else {
                "Voir mon agenda par un lien"
            },
            cx,
        ) {
            self.go(
                Way::Read(if apple { Guide::Apple } else { Guide::Google }),
                cx,
            )
        }
        y + 20.0
    }
    fn google(
        &mut self,
        ui: &mut Ui,
        x: f32,
        mut y: f32,
        w: f32,
        l: &agendas::Link,
        cx: &mut Cx,
    ) -> f32 {
        let t = cx.t;
        let q = |y: f32| Rect::from_min_size(pos2(x, y), vec2(w, 36.0));
        if l.busy {
            Self::waiting(
                ui,
                x,
                y + 12.0,
                "Choisis ton compte dans le navigateur…",
                true,
                cx,
            );
            y += 40.0;
            if shelf::act(ui, q(y), "Annuler", false, cx) {
                agendas::cancel(cx.s)
            }
            return y + 36.0;
        }
        y += words(
            ui.painter(),
            pos2(x, y),
            "Google te demande ton accord dans ton navigateur. Lucarne ne voit jamais ton mot de passe.",
            regular(13.0),
            t.dim,
            w,
        ) + 16.0;
        if shelf::act(ui, q(y), "Se connecter avec Google", true, cx) {
            self.fault = agendas::connect(cx.s, Who::Google, "", "").err()
        }
        y += 44.0;
        if link_word(
            ui,
            pos2(x, y + 10.0),
            "Je veux seulement voir un agenda",
            cx,
        ) {
            self.go(Way::Read(Guide::Google), cx)
        }
        y + 20.0
    }
    /// Un lien à copier sur le site, ou à coller.
    #[allow(clippy::too_many_arguments)]
    fn read(
        &mut self,
        ui: &mut Ui,
        x: f32,
        mut y: f32,
        w: f32,
        g: Option<Guide>,
        l: &agendas::Link,
        cx: &mut Cx,
    ) -> f32 {
        let t = cx.t;
        if l.busy {
            Self::waiting(ui, x, y + 12.0, "Je vérifie le lien…", true, cx);
            return y + 24.0;
        }
        match g {
            Some(g) => {
                let [path, then] = g.steps();
                y += Self::step(ui, x, y, w, 1, path, &t) + 12.0;
                let auto = cx.v.cfg.clipboard;
                y += Self::step(
                    ui,
                    x,
                    y,
                    w,
                    2,
                    if auto {
                        "Dès que c'est copié, Lucarne l'ajoute tout seul"
                    } else {
                        then
                    },
                    &t,
                ) + 16.0;
                let say = match (g, self.asked) {
                    (Guide::Google, false) => "Ouvrir Google Agenda",
                    (Guide::Apple, false) => "Ouvrir iCloud",
                    (Guide::Google, true) => "Rouvrir Google Agenda",
                    (Guide::Apple, true) => "Rouvrir iCloud",
                };
                if shelf::act(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(w, 36.0)),
                    say,
                    !self.asked,
                    cx,
                ) {
                    self.asked = true;
                    cx.s.act(Action::Url(g.url().into()))
                }
                y += 36.0 + 16.0
            }
            None => {
                y += words(
                    ui.painter(),
                    pos2(x, y),
                    "Sur le site de ton agenda, cherche « S'abonner » ou « Publier », et copie le lien.",
                    regular(13.0),
                    t.dim,
                    w,
                ) + 12.0
            }
        }
        y += 20.0;
        let q = Rect::from_min_size(pos2(x, y), vec2(w - 96.0, 36.0));
        let go = field(
            ui,
            q,
            if g.is_some() && cx.v.cfg.clipboard {
                "Ou colle le lien ici"
            } else {
                "Le lien de l'agenda"
            },
            "Colle-le ici",
            &mut self.url,
            true,
            cx,
        );
        let b = Rect::from_min_size(pos2(q.right() + 8.0, y), vec2(88.0, 36.0));
        if shelf::act(ui, b, "Ajouter", g.is_none(), cx) || go {
            if self.url.trim().is_empty() {
                self.fault = Some("Colle d'abord le lien de l'agenda".into())
            } else {
                self.fault = None;
                agendas::add_now(cx.s, std::mem::take(&mut self.url))
            }
        }
        y += 48.0;
        y += words(
            ui.painter(),
            pos2(x, y),
            if g == Some(Guide::Google) {
                "Tu verras ton agenda ici. Pour y ajouter un rendez-vous, Lucarne ouvre Google, déjà rempli."
            } else {
                "Ce lien sert à voir l'agenda. Pour le modifier, Lucarne ouvre le site."
            },
            regular(12.0),
            t.dim,
            w,
        );
        // La voie sûre existe déjà dans cette version : pas besoin de la seconde.
        if g == Some(Guide::Google) && !crate::google::ready() {
            y += 8.0;
            if link_word(
                ui,
                pos2(x, y + 10.0),
                "Essayer aussi de le modifier depuis Lucarne",
                cx,
            ) {
                self.go(Way::GoogleKey, cx)
            }
            y += 20.0
        }
        y
    }
    /// Ce qui est arrivé : les agendas, et où iront les nouveaux rendez-vous.
    fn done(
        &mut self,
        ui: &mut Ui,
        x: f32,
        mut y: f32,
        w: f32,
        l: &agendas::Link,
        cx: &mut Cx,
    ) -> f32 {
        let t = cx.t;
        let ids = l.done.as_ref().map(|d| d.feeds.clone()).unwrap_or_default();
        let (feeds, reads) = {
            let d = cx.s.get();
            let v: Vec<_> = d
                .feeds
                .iter()
                .filter(|f| ids.contains(&f.key()))
                .cloned()
                .collect();
            let r: Vec<_> = v
                .iter()
                .map(|f| d.feed_reads.get(&f.key()).cloned().unwrap_or_default())
                .collect();
            (v, r)
        };
        if feeds.is_empty() {
            y += words(
                ui.painter(),
                pos2(x, y),
                "Il n'est plus dans la liste.",
                regular(13.0),
                t.dim,
                w,
            )
        }
        let choose = feeds.iter().filter(|f| f.writes()).count() > 0;
        if choose {
            y += words(
                ui.painter(),
                pos2(x, y),
                "Où vont tes nouveaux rendez-vous ?",
                regular(13.0),
                t.dim,
                w,
            ) + 8.0
        }
        for (i, (f, r)) in feeds.iter().zip(&reads).enumerate().take(6) {
            let q = Rect::from_min_size(pos2(x - 12.0, y), vec2(w + 24.0, 40.0));
            let base = ui.opacity();
            // Chaque agenda arrive à son tour.
            let (q, _) = cx.rise(ui, base, q, i + 1);
            let p = ui.painter().clone();
            let (resp, h) = hot(ui, q, ("choix", i));
            if f.writes() {
                rr(&p, q, R_CTRL, t.raised.gamma_multiply(0.7 * h))
            }
            p.circle_filled(
                pos2(q.left() + 20.0, q.center().y),
                6.0,
                feed_color(f.hue, &t),
            );
            let say = if !f.writes() {
                match (&r.err, r.busy || r.at.is_none()) {
                    (Some(_), _) => "Pas de réponse pour l'instant".into(),
                    (_, true) if !f.file() => "Lecture…".into(),
                    _ => "Voir seulement".into(),
                }
            } else if f.main {
                "Ici".into()
            } else {
                String::new()
            };
            let e = text(
                &p,
                pos2(q.right() - 36.0, q.center().y),
                Align2::RIGHT_CENTER,
                &say,
                regular(12.0),
                if r.err.is_some() { t.warn } else { t.dim },
            );
            let g = if !f.writes() {
                ic::LOCK
            } else if f.main {
                ic::CHECK_CIRCLE
            } else {
                ic::CIRCLE
            };
            text(
                &p,
                pos2(q.right() - 20.0, q.center().y),
                Align2::CENTER_CENTER,
                g,
                icon(18.0),
                if f.main { t.accent } else { t.dim },
            );
            text_clip(
                &p,
                pos2(q.left() + 40.0, q.center().y),
                Align2::LEFT_CENTER,
                f.label(),
                semi(13.0),
                t.text,
                e.left() - q.left() - 52.0,
            );
            if resp.clicked() && f.writes() && !f.main {
                agendas::aim(cx.s, Some(&f.url))
            }
            ui.set_opacity(base);
            y += 40.0
        }
        if feeds.len() > 6 {
            text(
                ui.painter(),
                pos2(x, y + 12.0),
                Align2::LEFT_CENTER,
                format!("Et {} de plus, dans les réglages", feeds.len() - 6),
                regular(12.0),
                t.dim,
            );
            y += 24.0
        }
        y += 16.0;
        let half = (w - 8.0) / 2.0;
        let b = |i: f32| Rect::from_min_size(pos2(x + i * (half + 8.0), y), vec2(half, 36.0));
        if shelf::act(ui, b(0.0), "Ajouter un autre agenda", false, cx) {
            self.go(Way::Pick, cx)
        }
        if shelf::act(ui, b(1.0), "Terminé", true, cx) {
            agendas::cancel(cx.s);
            self.way = Way::Pick;
            // Pendant l'accueil, c'est lui qui reprend ; sinon, ce qu'on vient d'ajouter.
            if cx.v.cfg.welcomed {
                cx.ask(Ask::Day(cx.clock.date_naive()))
            } else {
                cx.go(Open::None)
            }
        }
        y + 36.0
    }
}
/// Un mot qui se clique, sans fond : le chemin de côté.
fn link_word(ui: &Ui, at: Pos2, s: &str, cx: &Cx) -> bool {
    let w = width(ui.painter(), s, regular(13.0));
    let q = Rect::from_min_size(at - vec2(8.0, 14.0), vec2(w + 16.0, 28.0));
    let (resp, h) = hot(ui, q, s);
    text(
        ui.painter(),
        at,
        Align2::LEFT_CENTER,
        s,
        regular(13.0),
        cx.t.dim.lerp_to_gamma(cx.t.text, h),
    );
    resp.clicked()
}
