//! Notifications de Windows, avec l'accord que Windows demande pour les lire.
use super::win::*;
use crate::state::*;
use std::{collections::HashSet, time::Duration};
use windows::{
    Foundation::TypedEventHandler,
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds, UserNotification,
    },
    core::Result as R,
};

/// Titre et texte : la première ligne d'une notification est son titre.
fn read(n: &UserNotification) -> R<(String, String)> {
    let v: Vec<String> = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?
        .GetTextElements()?
        .into_iter()
        .filter_map(|t| Some(t.Text().ok()?.to_string_lossy()))
        .collect();
    let mut v = v.into_iter();
    Ok((
        v.next().unwrap_or_default(),
        v.collect::<Vec<_>>().join("\n"),
    ))
}
fn list(l: &Listener) -> R<Vec<UserNotification>> {
    Ok(l.GetNotificationsAsync(NotificationKinds::Toast)?
        .join()?
        .into_iter()
        .collect())
}
/// Attend que le réglage soit allumé et que Windows donne son accord. Il se donne aussi plus tard, dans ses paramètres.
fn agreed(s: &S, l: &Listener) {
    let no = |x: bool| {
        s.update(|d| {
            let c = d.notif_no != x;
            d.notif_no = x;
            c
        })
    };
    loop {
        // Elles ne se lisent que si le réglage est allumé : l'accord n'est pas demandé avant.
        while !s.get().cfg.notifications {
            no(false);
            s.pause(Duration::from_secs(3600), |d| d.cfg.notifications)
        }
        // Sans réponse, la question se repose ; un refus, lui, ne se redemande pas.
        let now = match l.GetAccessStatus() {
            Ok(Access::Unspecified) => l.RequestAccessAsync().and_then(|a| a.join()),
            x => x,
        };
        if matches!(now, Ok(Access::Allowed)) {
            return no(false);
        }
        no(true);
        s.pause(Duration::from_secs(15), |d| !d.cfg.notifications)
    }
}
pub(super) fn notif_loop(s: &S) {
    let Ok(l) = Listener::Current() else { return };
    agreed(s, &l);
    // Une application sans paquet du Store n'est pas toujours prévenue : dans ce cas, un coup d'œil de temps en temps.
    let told = l
        .NotificationChanged(&TypedEventHandler::new(|_, _| {
            NOTIFS.ring();
            Ok(())
        }))
        .is_ok();
    // Celles d'avant le lancement sont déjà connues.
    let mut seen: HashSet<u32> = list(&l)
        .unwrap_or_default()
        .iter()
        .filter_map(|n| n.Id().ok())
        .collect();
    loop {
        NOTIFS.wait(Duration::from_secs(if told { 600 } else { 3 }));
        if !matches!(l.GetAccessStatus(), Ok(Access::Allowed)) {
            agreed(s, &l); // l'accord vient d'être retiré
        }
        let Ok(v) = list(&l) else { continue };
        for n in v
            .iter()
            .filter(|n| n.Id().is_ok_and(|i| !seen.contains(&i)))
        {
            if let Ok((title, body)) = read(n) {
                let from = n
                    .AppInfo()
                    .and_then(|a| a.DisplayInfo()?.DisplayName())
                    .map_or(String::new(), |x| x.to_string_lossy());
                super::notified(s, &from, &from, title, body, None)
            }
        }
        seen = v.iter().filter_map(|n| n.Id().ok()).collect();
    }
}
