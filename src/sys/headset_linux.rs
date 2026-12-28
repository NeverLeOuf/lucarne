//! Le Bluetooth sous Linux : BlueZ annonce les connexions et les batteries, on dort entre deux.
use super::linux::*;
use crate::{
    headset::{Headset, Part, seen},
    state::S,
};
use std::{collections::HashMap, time::Duration};
use zbus::{
    Message,
    blocking::{MessageIterator, connection, fdo::DBusProxy},
    zvariant::{OwnedObjectPath, Value},
};

const DEV: &str = "org.bluez.Device1";
const BAT: &str = "org.bluez.Battery1";
const RADIO: &str = "org.bluez.Adapter1";

/// Un appareil qui se cherche fait parler BlueZ sans arrêt (puissance du signal) : seul ce qu'on montre compte.
fn matters(m: &Message) -> bool {
    let (h, b) = (m.header(), m.body());
    match h.member().map(|x| x.as_str()) {
        Some("NameOwnerChanged") => true,
        Some("PropertiesChanged") => b
            .deserialize::<(String, HashMap<String, Value>, Vec<String>)>()
            .is_ok_and(|(i, c, _)| match i.as_str() {
                BAT => true,
                RADIO => c.contains_key("Powered"),
                DEV => ["Connected", "Alias", "Icon"]
                    .iter()
                    .any(|k| c.contains_key(*k)),
                _ => false,
            }),
        Some("InterfacesAdded") => b
            .deserialize::<(OwnedObjectPath, HashMap<String, Props>)>()
            .is_ok_and(|(_, i)| {
                i.contains_key(BAT)
                    || i.contains_key(RADIO)
                    || i.get(DEV).is_some_and(|p| yes(p, "Connected"))
            }),
        Some("InterfacesRemoved") => b
            .deserialize::<(OwnedObjectPath, Vec<String>)>()
            .is_ok_and(|(_, i)| i.iter().any(|i| [BAT, RADIO, DEV].contains(&i.as_str()))),
        _ => false,
    }
}
/// Une puce Bluetooth dans ce PC, que le service tourne ou non.
fn radio() -> bool {
    sysfs("bluetooth").iter().any(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("hci"))
    })
}
/// Allume ou éteint. Si le service du système est arrêté, le démarre d'abord : c'est lui qui demande le mot de passe.
pub fn power(on: bool) -> Result<(), String> {
    let find = || {
        bluez()
            .into_iter()
            .find(|(_, i)| i.contains_key(RADIO))
            .map(|x| x.0)
    };
    let mut path = find();
    if path.is_none() && on && radio() {
        let ok = std::process::Command::new("systemctl")
            .args(["enable", "--now", "bluetooth.service"])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err("Le service Bluetooth n'a pas démarré".into());
        }
        for _ in 0..20 {
            path = find();
            if path.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250))
        }
    }
    let path = path.ok_or("Aucun adaptateur Bluetooth")?;
    proxy(
        system().ok_or("Le système ne répond pas")?,
        "org.bluez",
        path.as_str(),
        RADIO,
    )
    .ok_or("Le Bluetooth ne répond pas")?
    .set_property("Powered", on)
    .map_err(|e| e.to_string())
}
fn yes(p: &Props, k: &str) -> bool {
    p.get(k).is_some_and(|v| b_of(v))
}
fn word(p: &Props, k: &str) -> String {
    p.get(k).and_then(|v| s_of(v)).unwrap_or_default()
}
fn percent(p: &Props) -> Option<u8> {
    p.get("Percentage")
        .and_then(|v| n_of(v))
        .map(|x| x.clamp(0.0, 100.0) as u8)
}
/// Casque, écouteurs ou enceinte. Un téléphone joue aussi du son, mais c'est lui qui l'envoie.
fn sounds(d: &Props) -> bool {
    let i = word(d, "Icon");
    // 110b : reçoit de la musique.
    i.starts_with("audio") || (i.is_empty() && word(d, "UUIDs").contains("0000110b-"))
}
fn headsets(o: &Objects) -> Vec<Headset> {
    let mut v: Vec<Headset> = o
        .iter()
        .filter_map(|(path, i)| {
            let d = i.get(DEV).filter(|d| yes(d, "Connected") && sounds(d))?;
            // Chaque écouteur et le boîtier : des batteries à part, reliées à l'appareil (BlueZ récent, expérimental).
            let mut parts: Vec<(Part, u8)> = o
                .values()
                .filter_map(|i| i.get(BAT))
                .filter(|b| word(b, "Device") == path.as_str())
                .filter_map(|b| {
                    let p = match word(b, "Identifier").as_str() {
                        "left" => Part::Left,
                        "right" => Part::Right,
                        "case" => Part::Case,
                        _ => return None,
                    };
                    Some((p, percent(b)?))
                })
                .collect();
            parts.sort_by_key(|p| p.0 as u8);
            Some(Headset {
                id: word(d, "Address").replace(':', "_"),
                name: word(d, "Alias"),
                speaker: matches!(word(d, "Icon").as_str(), "audio-card" | "audio-speakers"),
                level: i.get(BAT).and_then(percent),
                parts,
                out: None,
            })
        })
        .collect();
    // L'ordre de BlueZ change d'une lecture à l'autre.
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}
fn read(s: &S) {
    let o = bluez();
    let chip = o.values().find_map(|i| i.get(RADIO));
    // La puce est là mais personne ne s'en occupe : éteint, et un clic suffit à l'allumer.
    let off = chip.is_none() && radio();
    let bt = chip.map(|p| yes(p, "Powered")).or(off.then_some(false));
    let heads = headsets(&o);
    let dev = heads
        .first()
        .map(|h| (h.name.clone(), h.left()))
        .or_else(|| {
            // Une souris ou une manette, faute de casque.
            o.values()
                .filter_map(|i| {
                    Some((
                        word(i.get(DEV).filter(|d| yes(d, "Connected"))?, "Alias"),
                        i.get(BAT).and_then(percent),
                    ))
                })
                .min()
        });
    s.update(|d| {
        let c = (d.status.bt, d.status.bt_off) != (bt, off);
        (d.status.bt, d.status.bt_off) = (bt, off);
        c
    });
    seen(s, dev, heads)
}
/// Une liaison à part : ce qui arrive pendant une lecture attend son tour sans la bloquer.
fn listen(s: &S) -> zbus::Result<()> {
    let c = connection::Builder::system()?.build()?;
    let news = MessageIterator::from(&c);
    let bus = DBusProxy::new(&c)?;
    for r in [
        "type='signal',sender='org.bluez'",
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
    ] {
        bus.add_match_rule(r.try_into()?)?
    }
    read(s);
    for m in news {
        if matters(&m?) {
            read(s)
        }
    }
    Ok(())
}
pub fn follow(s: &S) {
    loop {
        let _ = listen(s);
        std::thread::sleep(Duration::from_secs(30))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::OwnedValue;
    fn props(v: &[(&str, Value)]) -> Props {
        v.iter()
            .map(|(k, x)| ((*k).into(), OwnedValue::try_from(x.clone()).unwrap()))
            .collect()
    }
    fn obj(p: &str, i: Vec<(&str, Props)>) -> (OwnedObjectPath, HashMap<String, Props>) {
        (
            OwnedObjectPath::try_from(p).unwrap(),
            i.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        )
    }
    fn dev(addr: &str, icon: &str, on: bool) -> Props {
        props(&[
            ("Address", addr.into()),
            ("Alias", icon.into()),
            ("Icon", icon.into()),
            ("Connected", on.into()),
        ])
    }
    #[test]
    fn casques_et_batteries() {
        let bat = |n: u8| props(&[("Percentage", n.into())]);
        let part = |n: u8, who: &str| {
            props(&[
                ("Percentage", n.into()),
                ("Identifier", who.into()),
                (
                    "Device",
                    Value::from(zbus::zvariant::ObjectPath::try_from("/b/1").unwrap()),
                ),
            ])
        };
        let o: Objects = [
            obj(
                "/b/1",
                vec![(DEV, dev("AA:BB", "audio-headset", true)), (BAT, bat(80))],
            ),
            obj("/b/1/x", vec![(BAT, part(75, "right"))]),
            obj("/b/1/y", vec![(BAT, part(70, "left"))]),
            obj("/b/1/z", vec![(BAT, part(20, "case"))]),
            obj(
                "/b/2",
                vec![(DEV, dev("CC:DD", "phone", true)), (BAT, bat(50))],
            ),
            obj("/b/3", vec![(DEV, dev("EE:FF", "audio-headphones", false))]),
        ]
        .into_iter()
        .collect();
        let v = headsets(&o);
        assert_eq!(v.len(), 1, "ni le téléphone, ni le casque éteint");
        assert_eq!(
            (v[0].id.as_str(), v[0].level, v[0].left()),
            ("AA_BB", Some(80), Some(70))
        );
        assert_eq!(
            v[0].parts,
            [(Part::Left, 70), (Part::Right, 75), (Part::Case, 20)]
        );
    }
    /// À lancer à la main, avec un faux BlueZ et un vrai serveur de son : packaging/essai-casque.sh.
    #[test]
    #[ignore]
    fn casque_reel() {
        let s = crate::state::Shared::demo();
        s.get().cfg.headset = true;
        let (tx, rx) = std::sync::mpsc::channel();
        *s.tx.lock().unwrap() = Some(tx);
        for f in [
            follow as fn(&S),
            crate::sys::sound::follow,
            crate::headset::follow,
        ] {
            let c = s.clone();
            std::thread::spawn(move || f(&c));
        }
        let (mut old, t) = (String::new(), std::time::Instant::now());
        while t.elapsed() < Duration::from_secs(14) {
            while let Ok(crate::state::Action::Output(o)) = rx.try_recv() {
                println!("{:5.1} -> {o}", t.elapsed().as_secs_f32());
                crate::sys::sound::output(&o).unwrap()
            }
            let d = s.get();
            let now = format!(
                "bt {:?} | {:?} | son : {:?}",
                d.status.bt,
                d.headsets
                    .iter()
                    .flat_map(|v| v.iter())
                    .map(|h| (&h.name, h.left()))
                    .collect::<Vec<_>>(),
                d.outputs.iter().find(|o| o.2).map(|o| &o.0)
            );
            drop(d);
            if now != old {
                println!("{:5.1} {now}", t.elapsed().as_secs_f32());
                old = now
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
