//! Pipette couleur express (`/couleur` dans Alt+Espace) : lit la couleur sous le curseur et la copie en HEX / RGB.
//! Sous Linux (KDE Plasma 6 Wayland) : utilise le portail XDG `Screenshot.PickColor` natif (avec loupe système).
//! Sous Windows : lit directement le pixel sous le curseur via GDI (`GetCursorPos` + `GetPixel`).
use crate::{
    services::spawn,
    state::{Action, S},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PickedColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}
impl PickedColor {
    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
    pub fn rgb(self) -> String {
        format!("rgb({}, {}, {})", self.r, self.g, self.b)
    }
    pub fn hsl(self) -> String {
        let (r, g, b) = (
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let l = (max + min) / 2.0;
        let s = if d < 1e-5 {
            0.0
        } else {
            d / (1.0 - (2.0 * l - 1.0).abs())
        };
        let mut h = if d < 1e-5 {
            0.0
        } else if (max - r).abs() < 1e-5 {
            60.0 * (((g - b) / d) % 6.0)
        } else if (max - g).abs() < 1e-5 {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        if h < 0.0 {
            h += 360.0;
        }
        format!("hsl({:.0}, {:.0}%, {:.0}%)", h, s * 100.0, l * 100.0)
    }
    /// Reconnaît un code `#RRGGBB`, `#RGB` ou `rgb(r, g, b)` tapé directement dans la recherche.
    pub fn parse(raw: &str) -> Option<PickedColor> {
        let s = raw.trim();
        if let Some(hex) = s.strip_prefix('#') {
            if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                return Some(PickedColor { r, g, b });
            }
            if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                let dup = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|v| v * 17);
                return Some(PickedColor {
                    r: dup(0)?,
                    g: dup(1)?,
                    b: dup(2)?,
                });
            }
        }
        let low = s.to_ascii_lowercase();
        if let Some(inner) = low.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
            let parts: Vec<u8> = inner
                .split(',')
                .filter_map(|p| p.trim().parse::<u8>().ok())
                .collect();
            if parts.len() == 3 {
                return Some(PickedColor {
                    r: parts[0],
                    g: parts[1],
                    b: parts[2],
                });
            }
        }
        None
    }
}

/// Lance la pipette en arrière-plan (zéro blocage sur le thread UI), enregistre la couleur et la copie en HEX.
pub fn pick(s: &S) {
    let s = s.clone();
    spawn("pipette", move || match pick_screen_color() {
        Ok(c) => {
            s.update(|d| {
                d.picked_color = Some((c.r, c.g, c.b));
                true
            });
            s.act(Action::Copy(c.hex()));
            s.toast(format!("Couleur copiée : {} · {}", c.hex(), c.rgb()));
        }
        Err(e) => s.toast(e),
    });
}

#[cfg(target_os = "linux")]
pub fn pick_screen_color() -> Result<PickedColor, String> {
    if let Ok(c) = pick_via_portal() {
        return Ok(c);
    }
    // Fallback léger : hyprpicker ou kcolorchooser si présents.
    if let Ok(out) = std::process::Command::new("hyprpicker")
        .args(["-n"])
        .output()
        && out.status.success()
        && let Some(c) = PickedColor::parse(&String::from_utf8_lossy(&out.stdout))
    {
        return Ok(c);
    }
    if let Ok(out) = std::process::Command::new("kcolorchooser")
        .arg("--print")
        .output()
        && out.status.success()
        && let Some(c) = PickedColor::parse(&String::from_utf8_lossy(&out.stdout))
    {
        return Ok(c);
    }
    Err("Pipette annulée ou portail de couleur indisponible sur ce bureau.".into())
}

#[cfg(target_os = "linux")]
fn pick_via_portal() -> Result<PickedColor, String> {
    use std::collections::HashMap;
    use zbus::blocking::{Connection, MessageIterator, Proxy};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    let conn = Connection::session().map_err(|_| "Session D-Bus indisponible.".to_owned())?;
    let token = format!(
        "lucarne_color_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis())
    );
    let unique = conn
        .unique_name()
        .map(|n| n.as_str().trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let expected = format!("/org/freedesktop/portal/desktop/request/{unique}/{token}");
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .and_then(|b| b.member("Response"))
        .and_then(|b| b.path(expected.as_str()))
        .map_err(|_| "Filtre D-Bus invalide.".to_owned())?
        .build();
    let iter = MessageIterator::for_match_rule(rule, &conn, None)
        .map_err(|_| "Impossible d'écouter la réponse du portail.".to_owned())?;

    let proxy = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
    )
    .map_err(|_| "Portail Screenshot indisponible.".to_owned())?;
    let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
    opts.insert("handle_token", Value::from(token.as_str()));
    let _req: OwnedObjectPath = proxy
        .call("PickColor", &("", opts))
        .map_err(|_| "Le bureau n'a pas ouvert la pipette couleur.".to_owned())?;
    let _ = ObjectPath::try_from(expected.as_str());

    for msg in iter {
        let Ok(msg) = msg else { continue };
        let Ok((code, results)) = msg
            .body()
            .deserialize::<(u32, HashMap<String, OwnedValue>)>()
        else {
            continue;
        };
        if code != 0 {
            return Err("Pipette annulée.".into());
        }
        if let Some(val) = results.get("color")
            && let Ok((r, g, b)) = <(f64, f64, f64)>::try_from(val.clone())
        {
            return Ok(PickedColor {
                r: (r.clamp(0.0, 1.0) * 255.0).round() as u8,
                g: (g.clamp(0.0, 1.0) * 255.0).round() as u8,
                b: (b.clamp(0.0, 1.0) * 255.0).round() as u8,
            });
        }
        return Err("Couleur illisible depuis le portail.".into());
    }
    Err("Aucune couleur reçue.".into())
}

#[cfg(windows)]
pub fn pick_screen_color() -> Result<PickedColor, String> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return Err("Impossible de lire la position du curseur.".into());
        }
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            return Err("Impossible de lire l'écran.".into());
        }
        let raw = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(None, hdc);
        let v = raw.0;
        if v == u32::MAX {
            return Err("Pixel hors écran.".into());
        }
        Ok(PickedColor {
            r: (v & 0xFF) as u8,
            g: ((v >> 8) & 0xFF) as u8,
            b: ((v >> 16) & 0xFF) as u8,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_et_parse_couleur() {
        let c = PickedColor {
            r: 59,
            g: 130,
            b: 246,
        };
        assert_eq!(c.hex(), "#3B82F6");
        assert_eq!(c.rgb(), "rgb(59, 130, 246)");
        assert_eq!(c.hsl(), "hsl(217, 91%, 60%)");
        assert_eq!(PickedColor::parse("#3b82f6"), Some(c));
        assert_eq!(PickedColor::parse("rgb(59, 130, 246)"), Some(c));
        assert_eq!(
            PickedColor::parse("#0f8"),
            Some(PickedColor {
                r: 0,
                g: 255,
                b: 136
            })
        );
        assert_eq!(PickedColor::parse("bonjour"), None);
    }
}
