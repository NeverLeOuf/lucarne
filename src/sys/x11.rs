//! Fenêtre de secours sous X11 : découpée au contour des îlots sans compositeur, transparente
//! à la souris hors des îlots avec lui, et qui rend le clavier à la fenêtre d'avant.
use egui::Rect;
use std::sync::Mutex;
use x11rb::{
    connection::Connection,
    protocol::{
        shape::{self, ConnectionExt as _},
        xproto::{
            Atom, AtomEnum, ClientMessageEvent, ClipOrdering, ConnectionExt as _, EventMask,
            Rectangle,
        },
    },
    rust_connection::RustConnection,
};

struct Link {
    conn: RustConnection,
    win: u32,
    root: u32,
    active: Atom,
    cm: Atom,
    last: Option<(bool, Vec<[i32; 4]>)>,
    prev: u32,
}
static LINK: Mutex<Option<Link>> = Mutex::new(None);

fn open(win: u32) -> Option<Link> {
    let (conn, n) = x11rb::connect(None).ok()?;
    let atom = |s: &str| {
        Some(
            conn.intern_atom(false, s.as_bytes())
                .ok()?
                .reply()
                .ok()?
                .atom,
        )
    };
    let (active, cm) = (
        atom("_NET_ACTIVE_WINDOW")?,
        atom(&format!("_NET_WM_CM_S{n}"))?,
    );
    let root = conn.setup().roots.get(n)?.root;
    Some(Link {
        conn,
        win,
        root,
        active,
        cm,
        last: None,
        prev: 0,
    })
}
/// Numéro de la fenêtre, si elle est bien une fenêtre X11.
pub fn attach(f: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle as R};
    let win = match f.window_handle().map(|h| h.as_raw()) {
        Ok(R::Xlib(h)) => h.window as u32,
        Ok(R::Xcb(h)) => h.window.get(),
        _ => return,
    };
    let mut l = LINK.lock().unwrap_or_else(|e| e.into_inner());
    if l.as_ref().is_none_or(|l| l.win != win) {
        *l = open(win)
    }
}
/// `islands` : ce qui se voit ; `mouse` : ce qui reçoit la souris.
pub fn shape(islands: &[(Rect, f32)], mouse: &[Rect], ppp: f32) {
    let mut g = LINK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = g.as_mut() else { return };
    // Sans compositeur, rien n'est transparent : le hors-îlot serait un grand rectangle noir.
    let glass = l
        .conn
        .get_selection_owner(l.cm)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| r.owner != 0);
    let v: Vec<[i32; 4]> = if glass {
        mouse
            .iter()
            .map(|r| *r * ppp)
            .map(|r| {
                [
                    r.left().floor() as i32,
                    r.top().floor() as i32,
                    r.width().ceil() as i32 + 1,
                    r.height().ceil() as i32 + 1,
                ]
            })
            .collect()
    } else {
        islands
            .iter()
            .flat_map(|(r, c)| super::layer::bands(*r * ppp, c * ppp))
            .collect()
    };
    if l.last.as_ref().is_some_and(|o| o.0 == glass && o.1 == v) {
        return;
    }
    let q: Vec<Rectangle> = v
        .iter()
        .map(|&[x, y, w, h]| Rectangle {
            x: x.clamp(-32768, 32767) as i16,
            y: y.clamp(-32768, 32767) as i16,
            width: w.clamp(0, 32767) as u16,
            height: h.clamp(0, 32767) as u16,
        })
        .collect();
    let (cut, free) = if glass {
        (shape::SK::INPUT, shape::SK::BOUNDING)
    } else {
        (shape::SK::BOUNDING, shape::SK::INPUT)
    };
    if l.last.as_ref().is_none_or(|o| o.0 != glass) {
        let _ = l
            .conn
            .shape_mask(shape::SO::SET, free, l.win, 0, 0, x11rb::NONE);
    }
    let _ = l
        .conn
        .shape_rectangles(shape::SO::SET, cut, ClipOrdering::UNSORTED, l.win, 0, 0, &q);
    let _ = l.conn.flush();
    l.last = Some((glass, v));
}
/// Prend le clavier pour un panneau, puis le rend à la fenêtre qui l'avait.
pub fn focus(on: bool) {
    let mut g = LINK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = g.as_mut() else { return };
    let now = l
        .conn
        .get_property(false, l.root, l.active, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32()?.next())
        .unwrap_or(0);
    let to = if on {
        if now != l.win {
            l.prev = now
        }
        l.win
    } else if now == l.win {
        l.prev
    } else {
        0
    };
    if to == 0 {
        return;
    }
    // 2 : demande venue d'une barre, que le gestionnaire de fenêtres accepte sans la discuter.
    let m = ClientMessageEvent::new(32, to, l.active, [2, 0, l.win, 0, 0]);
    let _ = l.conn.send_event(
        false,
        l.root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        m,
    );
    let _ = l.conn.flush();
}
