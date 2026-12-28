//! Le Wi-Fi de ce PC en QR code : le téléphone le vise avec son appareil photo et se connecte, sans taper le mot de passe.
//! La clé se demande au système quand on ouvre le QR code, reste en mémoire vive et s'oublie quand le panneau se ferme.
use crate::vault::Hush;

/// Un réseau à partager : son nom et sa clé, vide s'il est ouvert.
pub struct Wifi {
    pub name: String,
    pub key: Hush,
    pub wep: bool,
    pub hidden: bool,
}
/// Le texte que lisent iOS et Android.
fn line(w: &Wifi) -> Hush {
    let safe = |s: &str| {
        s.chars().fold(String::new(), |mut o, c| {
            if "\\;,:\"".contains(c) {
                o.push('\\')
            }
            o.push(c);
            o
        })
    };
    let kind = match w.key.show() {
        "" => "nopass",
        _ if w.wep => "WEP",
        _ => "WPA", // WPA3 compris : les téléphones essaient les deux
    };
    let mut o = format!("WIFI:T:{kind};S:{};", safe(&w.name));
    if !w.key.show().is_empty() {
        o += &format!("P:{};", safe(w.key.show()))
    }
    if w.hidden {
        o += "H:true;"
    }
    Hush::new(o + ";")
}
/// Le profil que Windows garde pour un réseau.
#[cfg(any(windows, test))]
pub fn from_xml(x: &str) -> Result<Wifi, String> {
    let tag = |x: &str, t: &str| -> Option<String> {
        let (_, r) = x.split_once(&format!("<{t}>"))?;
        let s = r.split_once(&format!("</{t}>"))?.0;
        Some(
            s.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&amp;", "&"),
        )
    };
    // Le premier <name> est celui du profil ; celui du réseau est dans <SSID>.
    let name = tag(x, "SSID")
        .and_then(|s| tag(&s, "name"))
        .or_else(|| tag(x, "name"))
        .ok_or("Réseau sans nom")?;
    let auth = tag(x, "authentication").unwrap_or_default();
    let wep = tag(x, "encryption").is_some_and(|e| e == "WEP");
    let open = !wep && matches!(auth.as_str(), "open" | "OWE");
    if !open && !wep && !auth.ends_with("PSK") && auth != "WPA3SAE" {
        return Err("Ce réseau demande un compte : il ne se partage pas".into());
    }
    let key = if open {
        String::new()
    } else {
        if tag(x, "protected").as_deref() == Some("true") {
            return Err("Windows ne donne cette clé qu'à un administrateur".into());
        }
        tag(x, "keyMaterial").ok_or("La clé de ce réseau n'est pas gardée sur ce PC")?
    };
    Ok(Wifi {
        name,
        key: Hush::new(key),
        wep,
        hidden: tag(x, "nonBroadcast").as_deref() == Some("true"),
    })
}
/// Le réseau en cours, ou le dernier utilisé quand le PC est au câble. Attend le système : jamais depuis l'interface.
pub fn card() -> Result<(String, crate::qr::Qr), String> {
    let w = crate::sys::wifi()?;
    let q = crate::qr::encode(line(&w).show()).ok_or("Ce réseau ne tient pas dans un QR code")?;
    Ok((w.name, q))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wifi(name: &str, key: &str) -> Wifi {
        Wifi {
            name: name.into(),
            key: Hush::new(key.into()),
            wep: false,
            hidden: false,
        }
    }
    #[test]
    fn texte_du_qr() {
        let say = |w: &Wifi| line(w).show().to_owned();
        assert_eq!(
            say(&wifi("Maison", "secret12")),
            "WIFI:T:WPA;S:Maison;P:secret12;;"
        );
        assert_eq!(say(&wifi("Café", "")), "WIFI:T:nopass;S:Café;;");
        assert_eq!(
            say(&wifi("a;b", r#"x\y:"z,"#)),
            r#"WIFI:T:WPA;S:a\;b;P:x\\y\:\"z\,;;"#
        );
        let w = Wifi {
            wep: true,
            hidden: true,
            ..wifi("Vieux", "abcde")
        };
        assert_eq!(say(&w), "WIFI:T:WEP;S:Vieux;P:abcde;H:true;;");
        // Le profil de Windows : clé lisible, protégée, réseau ouvert, réseau d'entreprise.
        let x = |auth: &str, prot: &str| {
            format!(
                "<WLANProfile><name>Profil</name><SSIDConfig><SSID><hex>41</hex><name>A &amp; B</name></SSID><nonBroadcast>false</nonBroadcast></SSIDConfig><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>AES</encryption></authEncryption><sharedKey><protected>{prot}</protected><keyMaterial>clé&lt;1</keyMaterial></sharedKey></security></MSM></WLANProfile>"
            )
        };
        let w = from_xml(&x("WPA2PSK", "false")).ok().map(|w| say(&w));
        assert_eq!(w.as_deref(), Some("WIFI:T:WPA;S:A & B;P:clé<1;;"));
        assert!(from_xml(&x("WPA2PSK", "true")).is_err());
        assert!(from_xml(&x("WPA2", "false")).is_err());
        let w = from_xml(&x("open", "false")).ok().map(|w| say(&w));
        assert_eq!(w.as_deref(), Some("WIFI:T:nopass;S:A & B;;"));
        assert!(crate::qr::encode(&say(&wifi(&"é".repeat(16), &"x".repeat(63)))).is_some());
    }
}
