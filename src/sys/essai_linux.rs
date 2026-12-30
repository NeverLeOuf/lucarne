//! Pour les tests seulement : un bus de session vide, un dossier personnel jetable et un faux bureau Plasma.
//! Rien de ce qui s'y passe n'atteint la vraie session, ni la vraie barre de KDE.
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
};

/// Vrai dehors : le test nommé vient d'être rejoué, seul, dans son propre bus, et il a réussi. Faux dedans : à lui de jouer.
///
/// `if ailleurs("module::tests::nom") { return; }`
pub(crate) fn ailleurs(name: &str) -> bool {
    const SEUL: &str = "LUCARNE_SEUL";
    if std::env::var(SEUL).is_ok_and(|n| n == name) {
        return false;
    }
    let d = std::env::temp_dir().join(format!(
        "lucarne-{}-{}",
        name.replace("::", "-"),
        std::process::id()
    ));
    let sub = |n: &str| {
        let p = d.join(n);
        std::fs::create_dir_all(&p).unwrap();
        p
    };
    let dirs = [
        ("HOME", sub("home")),
        ("XDG_DATA_HOME", sub("data")),
        ("XDG_CONFIG_HOME", sub("config")),
        ("XDG_CACHE_HOME", sub("cache")),
        ("XDG_RUNTIME_DIR", sub("run")),
    ];
    // Aucun dossier de services : ce bus ne réveille jamais un vrai programme du PC.
    let bus = d.join("bus.conf");
    std::fs::write(
        &bus,
        r#"<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context="default">
<allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#,
    )
    .unwrap();
    let o = Command::new("timeout")
        .args(["60", "dbus-run-session", "--config-file"])
        .arg(&bus)
        .arg("--")
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .envs(dirs)
        .env(SEUL, name)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .output()
        .expect("il faut `dbus-run-session` (paquet dbus)");
    let _ = std::fs::remove_dir_all(&d);
    let said =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(
        o.status.success() && said.contains("1 passed"),
        "{name}, dans son bus :\n{said}"
    );
    true
}

/// Le bureau Plasma, réduit à ce que Lucarne lui demande : il note les scripts reçus.
pub(crate) struct Bureau {
    pub scripts: Arc<Mutex<Vec<String>>>,
    _bus: zbus::blocking::Connection,
}
struct Shell {
    scripts: Arc<Mutex<Vec<String>>>,
    deaf: bool,
}
#[zbus::interface(name = "org.kde.PlasmaShell")]
impl Shell {
    #[zbus(name = "evaluateScript")]
    fn evaluate(&self, js: String) -> zbus::fdo::Result<String> {
        let ask = js.starts_with("print(");
        if !ask {
            self.scripts.lock().unwrap().push(js);
            if self.deaf {
                return Err(zbus::fdo::Error::Failed("sourd".into()));
            }
        }
        Ok(if ask { "[]".into() } else { String::new() })
    }
}
impl Bureau {
    /// `deaf` : il répond aux questions, mais échoue dès qu'on lui demande de changer quelque chose.
    pub fn new(deaf: bool) -> Bureau {
        assert!(
            std::env::var_os("LUCARNE_SEUL").is_some(),
            "jamais sur la vraie session"
        );
        let scripts = Arc::new(Mutex::new(vec![]));
        let shell = Shell {
            scripts: scripts.clone(),
            deaf,
        };
        let bus = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name("org.kde.plasmashell"))
            .and_then(|b| b.serve_at("/PlasmaShell", shell))
            .and_then(|b| b.build())
            .unwrap();
        Bureau { scripts, _bus: bus }
    }
    pub fn count(&self) -> usize {
        self.scripts.lock().unwrap().len()
    }
}
/// Les raccourcis de KDE : retient les touches données à chaque action.
#[derive(Default, Clone)]
pub(crate) struct Touches(pub Arc<Mutex<std::collections::HashMap<String, Vec<i32>>>>);
#[zbus::interface(name = "org.kde.KGlobalAccel")]
impl Touches {
    #[zbus(name = "shortcut")]
    fn shortcut(&self, id: Vec<String>) -> Vec<i32> {
        let g = self.0.lock().unwrap();
        g.get(&id[1]).cloned().unwrap_or_default()
    }
    #[zbus(name = "doRegister")]
    fn register(&self, _id: Vec<String>) {}
    #[zbus(name = "setForeignShortcut")]
    fn set(&self, id: Vec<String>, keys: Vec<i32>) {
        self.0.lock().unwrap().insert(id[1].clone(), keys);
    }
}
/// Les scripts de KWin : retient les noms retirés.
#[derive(Default, Clone)]
pub(crate) struct Scripts(pub Arc<Mutex<Vec<String>>>);
#[zbus::interface(name = "org.kde.kwin.Scripting")]
impl Scripts {
    #[zbus(name = "unloadScript")]
    fn unload(&self, name: String) -> bool {
        self.0.lock().unwrap().push(name);
        true
    }
}
/// Sert un morceau du bureau sous son vrai nom, sur le bus de l'essai.
pub(crate) fn serve<I: zbus::object_server::Interface>(
    name: &'static str,
    path: &'static str,
    i: I,
) -> zbus::blocking::Connection {
    assert!(
        std::env::var_os("LUCARNE_SEUL").is_some(),
        "jamais sur la vraie session"
    );
    zbus::blocking::connection::Builder::session()
        .and_then(|b| b.name(name))
        .and_then(|b| b.serve_at(path, i))
        .and_then(|b| b.build())
        .unwrap()
}
/// L'état d'une barre de KDE rangée, tel que Lucarne l'écrit avant d'y toucher.
pub(crate) fn stowed() -> PathBuf {
    let f = crate::state::data_dir().join("barre-kde.json");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(
        &f,
        r#"{"panels":[[2,"none"]],"shapes":[[2,"fill","center",0,1920,1920]],"keys":[]}"#,
    )
    .unwrap();
    f
}
