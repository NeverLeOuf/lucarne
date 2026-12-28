//! Les fenêtres que le bureau ouvre pour nous (xdg-desktop-portal) : choisir un fichier, prélever une couleur.
//! Elles attendent la personne : ne jamais appeler depuis l'interface.
use std::{collections::HashMap, path::PathBuf};
use zbus::{
    blocking::{Connection, MessageIterator, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

pub type Reply = HashMap<String, OwnedValue>;
/// Appelle `method` et attend sa réponse. Rien : la personne a fermé la fenêtre.
pub fn ask(
    iface: &str,
    method: &str,
    title: Option<&str>,
    more: &[(&'static str, Value)],
) -> Result<Option<Reply>, String> {
    const DOWN: &str = "Le bureau ne répond pas";
    let conn = Connection::session().map_err(|_| DOWN)?;
    let token = format!(
        "lucarne_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let me = conn
        .unique_name()
        .map(|n| n.as_str().trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    // On écoute avant de demander : la réponse ne peut pas passer entre les deux.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .and_then(|b| b.member("Response"))
        .and_then(|b| {
            b.path(format!(
                "/org/freedesktop/portal/desktop/request/{me}/{token}"
            ))
        })
        .map_err(|_| DOWN)?
        .build();
    let answers = MessageIterator::for_match_rule(rule, &conn, None).map_err(|_| DOWN)?;
    let proxy = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        iface,
    )
    .map_err(|_| DOWN)?;
    let mut opts = HashMap::from([("handle_token", Value::from(token.as_str()))]);
    for (k, v) in more {
        opts.insert(k, v.try_clone().map_err(|_| DOWN)?);
    }
    let sent: zbus::Result<OwnedObjectPath> = match title {
        Some(t) => proxy.call(method, &("", t, opts)),
        None => proxy.call(method, &("", opts)),
    };
    sent.map_err(|_| "Ce bureau n'offre pas cette fenêtre")?;
    for m in answers.flatten() {
        if let Ok((code, r)) = m.body().deserialize::<(u32, Reply)>() {
            return Ok((code == 0).then_some(r));
        }
    }
    Err(DOWN.into())
}
/// Fait choisir un fichier. Rien : renoncé.
pub fn pick_file(title: &str) -> Result<Option<PathBuf>, String> {
    choose("OpenFile", title, &[])
}
/// Fait choisir un dossier.
pub fn pick_dir(title: &str) -> Result<Option<PathBuf>, String> {
    choose("OpenFile", title, &[("directory", true.into())])
}
/// Fait choisir où enregistrer ; le bureau demande lui-même avant de remplacer un fichier.
pub fn pick_save(title: &str, name: &str) -> Result<Option<PathBuf>, String> {
    choose("SaveFile", title, &[("current_name", name.into())])
}
fn choose(
    method: &str,
    title: &str,
    more: &[(&'static str, Value)],
) -> Result<Option<PathBuf>, String> {
    let r = ask(
        "org.freedesktop.portal.FileChooser",
        method,
        Some(title),
        more,
    )?;
    let Some(uris) = r.and_then(|mut r| r.remove("uris")) else {
        return Ok(None);
    };
    let uris = Vec::<String>::try_from(uris).unwrap_or_default();
    Ok(uris.first().and_then(|u| super::desk::from_uri(u)))
}
