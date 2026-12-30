//! QR codes : ceux qu'on montre au téléphone, écrits ici, et ceux qu'on lit à l'écran ou sur une photo (`rqrr`).
use egui::{Color32, CornerRadius, Painter, Rect, pos2, vec2};

/// Matrice carrée d'un QR Code (`true` = module sombre).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qr {
    pub size: usize,
    pub dark: Vec<bool>,
}
impl Qr {
    pub fn at(&self, x: usize, y: usize) -> bool {
        self.dark.get(y * self.size + x).copied().unwrap_or(false)
    }
}

/// Dessine un QR code sur fond blanc avec sa marge de calme (« quiet zone ») pour un scan instantané.
pub fn draw(p: &Painter, rect: Rect, qr: &Qr) {
    let side = rect.width().min(rect.height());
    let box_r = Rect::from_center_size(rect.center(), vec2(side, side));
    p.rect_filled(box_r, CornerRadius::same(10), Color32::WHITE);
    let quiet = 2usize;
    let total = qr.size + quiet * 2;
    let cell = (side - 8.0) / total as f32;
    let origin = pos2(
        box_r.center().x - (total as f32 * cell) / 2.0,
        box_r.center().y - (total as f32 * cell) / 2.0,
    );
    let ink = Color32::from_rgb(16, 18, 22);
    for y in 0..qr.size {
        for x in 0..qr.size {
            if qr.at(x, y) {
                let x0 = origin.x + (x + quiet) as f32 * cell;
                let y0 = origin.y + (y + quiet) as f32 * cell;
                let x1 = origin.x + (x + quiet + 1) as f32 * cell;
                let y1 = origin.y + (y + quiet + 1) as f32 * cell;
                p.rect_filled(
                    Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)),
                    CornerRadius::ZERO,
                    ink,
                );
            }
        }
    }
}

// ---------- tables ISO/IEC 18004 (Versions 1..=6, niveau L : 1 bloc jusqu'à v2, 1..2 blocs jusqu'à v6) ----------
// (version, total_data_codewords, ec_per_block, num_blocks, align_centers)
struct Spec {
    ver: usize,
    data_cw: usize,
    ec_cw: usize,
    blocks: usize,
    align: &'static [usize],
}
const SPECS_L: [Spec; 6] = [
    Spec {
        ver: 1,
        data_cw: 19,
        ec_cw: 7,
        blocks: 1,
        align: &[],
    },
    Spec {
        ver: 2,
        data_cw: 34,
        ec_cw: 10,
        blocks: 1,
        align: &[6, 18],
    },
    Spec {
        ver: 3,
        data_cw: 55,
        ec_cw: 15,
        blocks: 1,
        align: &[6, 22],
    },
    Spec {
        ver: 4,
        data_cw: 80,
        ec_cw: 20,
        blocks: 1,
        align: &[6, 26],
    },
    Spec {
        ver: 5,
        data_cw: 108,
        ec_cw: 26,
        blocks: 1,
        align: &[6, 30],
    },
    Spec {
        ver: 6,
        data_cw: 136,
        ec_cw: 18,
        blocks: 2,
        align: &[6, 34],
    },
];

// ---------- arithmétique GF(256) (polynôme 0x11D) pour Reed-Solomon ----------
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0u8;
    for _ in 0..8 {
        if b & 1 != 0 {
            r ^= a;
        }
        let hi = a & 0x80 != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    r
}
fn rs_gen(degree: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    let mut root = 1u8;
    for _ in 0..degree {
        let mut next = vec![0u8; poly.len() + 1];
        for (i, &c) in poly.iter().enumerate() {
            next[i] ^= c;
            next[i + 1] ^= gf_mul(c, root);
        }
        poly = next;
        root = gf_mul(root, 2);
    }
    poly
}
fn rs_remainder(data: &[u8], degree: usize) -> Vec<u8> {
    let poly = rs_gen(degree);
    let mut rem = vec![0u8; degree];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[degree - 1] = 0;
        for (r, &g) in rem.iter_mut().zip(&poly[1..]) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

fn format_bits(ec_bits: usize, mask: usize) -> u16 {
    let data = ((ec_bits << 3) | mask) as u16;
    let mut rem = data << 10;
    for i in (0..5).rev() {
        if (rem >> (i + 10)) & 1 != 0 {
            rem ^= 0x537 << i;
        }
    }
    ((data << 10) | rem) ^ 0x5412
}

fn mask_bit(mask: usize, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => (y / 2 + x / 3).is_multiple_of(2),
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3).is_multiple_of(2),
        _ => ((x + y) % 2 + (x * y) % 3).is_multiple_of(2),
    }
}

fn mark_functions(size: usize, align: &[usize]) -> (Vec<bool>, Vec<bool>) {
    let mut dark = vec![false; size * size];
    let mut func = vec![false; size * size];
    let mut set = |x: isize, y: isize, d: bool| {
        if x >= 0 && y >= 0 && (x as usize) < size && (y as usize) < size {
            let idx = y as usize * size + x as usize;
            dark[idx] = d;
            func[idx] = true;
        }
    };
    // 3 motifs de recherche (7×7) + séparateurs blancs
    for (ox, oy) in [
        (0isize, 0isize),
        (size as isize - 7, 0),
        (0, size as isize - 7),
    ] {
        for dy in -1..=7 {
            for dx in -1..=7 {
                let d = (0..=6).contains(&dx)
                    && (0..=6).contains(&dy)
                    && (dx == 0
                        || dx == 6
                        || dy == 0
                        || dy == 6
                        || ((2..=4).contains(&dx) && (2..=4).contains(&dy)));
                set(ox + dx, oy + dy, d);
            }
        }
    }
    // Motifs de synchronisation (timing patterns)
    for i in 8..size.saturating_sub(8) {
        set(i as isize, 6, i % 2 == 0);
        set(6, i as isize, i % 2 == 0);
    }
    // Motifs d'alignement (5×5)
    for &cy in align {
        for &cx in align {
            let near_finder =
                (cx <= 8 && cy <= 8) || (cx >= size - 9 && cy <= 8) || (cx <= 8 && cy >= size - 9);
            if near_finder {
                continue;
            }
            for dy in -2..=2isize {
                for dx in -2..=2isize {
                    let dist = dx.abs().max(dy.abs());
                    set(cx as isize + dx, cy as isize + dy, dist != 1);
                }
            }
        }
    }
    // Zones réservées au format + module sombre fixe
    for i in 0..=8 {
        if i != 6 {
            set(8, i as isize, false);
            set(i as isize, 8, false);
        }
    }
    for i in 0..8 {
        set(size as isize - 1 - i, 8, false);
        set(8, size as isize - 1 - i, false);
    }
    set(8, size as isize - 8, true);
    // Zones réservées à la version (v7+)
    if size >= 45 {
        for i in 0..6 {
            for j in 0..3 {
                set(size as isize - 11 + j, i, false);
                set(i, size as isize - 11 + j, false);
            }
        }
    }
    (dark, func)
}

fn write_format(dark: &mut [bool], size: usize, bits: u16) {
    let bit = |i: usize| ((bits >> i) & 1) != 0;
    let c1 = [
        (8, 0),
        (8, 1),
        (8, 2),
        (8, 3),
        (8, 4),
        (8, 5),
        (8, 7),
        (8, 8),
        (7, 8),
        (5, 8),
        (4, 8),
        (3, 8),
        (2, 8),
        (1, 8),
        (0, 8),
    ];
    for (i, &(x, y)) in c1.iter().enumerate() {
        dark[y * size + x] = bit(i);
    }
    for i in 0..8 {
        dark[8 * size + (size - 1 - i)] = bit(i);
    }
    for i in 8..15 {
        dark[(size - 15 + i) * size + 8] = bit(i);
    }
    dark[(size - 8) * size + 8] = true;
}

fn penalty(dark: &[bool], size: usize) -> usize {
    let mut score = 0usize;
    let at = |x: usize, y: usize| dark[y * size + x];
    // Lignes et colonnes de même couleur
    for y in 0..size {
        let (mut run_r, mut run_c) = (1usize, 1usize);
        for x in 1..size {
            if at(x, y) == at(x - 1, y) {
                run_r += 1;
            } else {
                if run_r >= 5 {
                    score += run_r - 2;
                }
                run_r = 1;
            }
            if at(y, x) == at(y, x - 1) {
                run_c += 1;
            } else {
                if run_c >= 5 {
                    score += run_c - 2;
                }
                run_c = 1;
            }
        }
        if run_r >= 5 {
            score += run_r - 2;
        }
        if run_c >= 5 {
            score += run_c - 2;
        }
    }
    // Blocs 2×2
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = at(x, y);
            if c == at(x + 1, y) && c == at(x, y + 1) && c == at(x + 1, y + 1) {
                score += 3;
            }
        }
    }
    score
}

/// Encode un texte UTF-8 (jusqu'à 134 octets) en QR Code niveau L.
pub fn encode(text: &str) -> Option<Qr> {
    let bytes = text.as_bytes();
    let spec = SPECS_L.iter().find(|s| bytes.len() + 2 <= s.data_cw)?;
    let size = spec.ver * 4 + 17;

    // 1. Flux binaire Byte mode (0100) + longueur sur 8 bits + octets + terminaison + bourrage.
    let mut bits = Vec::with_capacity(spec.data_cw * 8);
    let push = |bits: &mut Vec<bool>, val: usize, n: usize| {
        for i in (0..n).rev() {
            bits.push((val >> i) & 1 != 0);
        }
    };
    push(&mut bits, 0b0100, 4);
    push(&mut bits, bytes.len(), 8);
    for &b in bytes {
        push(&mut bits, b as usize, 8);
    }
    let cap = spec.data_cw * 8;
    let term = (cap - bits.len()).min(4);
    push(&mut bits, 0, term);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut pad_idx = 0usize;
    while bits.len() < cap {
        push(
            &mut bits,
            if pad_idx.is_multiple_of(2) {
                0xEC
            } else {
                0x11
            },
            8,
        );
        pad_idx += 1;
    }
    let data: Vec<u8> = bits
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| c.iter().fold(0u8, |a, &b| (a << 1) | b as u8))
        .collect();

    // 2. Découpe en blocs + Reed-Solomon + entrelacement.
    let per_block = spec.data_cw / spec.blocks;
    let mut d_blocks = Vec::with_capacity(spec.blocks);
    let mut e_blocks = Vec::with_capacity(spec.blocks);
    for b in 0..spec.blocks {
        let slice = &data[b * per_block..(b + 1) * per_block];
        d_blocks.push(slice.to_vec());
        e_blocks.push(rs_remainder(slice, spec.ec_cw));
    }
    let mut codewords = Vec::with_capacity(spec.data_cw + spec.blocks * spec.ec_cw);
    for i in 0..per_block {
        for blk in &d_blocks {
            codewords.push(blk[i]);
        }
    }
    for i in 0..spec.ec_cw {
        for blk in &e_blocks {
            codewords.push(blk[i]);
        }
    }

    // 3. Placement zigzag des données sur la matrice.
    let (base, func) = mark_functions(size, spec.align);
    let mut placed = base.clone();
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut right = size as isize - 1;
    let mut up = true;
    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..size {
            let y = if up { size - 1 - step } else { step };
            for dx in 0..2 {
                let x = (right - dx) as usize;
                if !func[y * size + x] {
                    let b = if bit_idx < total_bits {
                        (codewords[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1 != 0
                    } else {
                        false
                    };
                    placed[y * size + x] = b;
                    bit_idx += 1;
                }
            }
        }
        right -= 2;
        up = !up;
    }

    // 4. Choix du meilleur masque parmi les 8.
    let mut best = None;
    let mut best_score = usize::MAX;
    for m in 0..8 {
        let mut cand = placed.clone();
        for y in 0..size {
            for x in 0..size {
                if !func[y * size + x] && mask_bit(m, x, y) {
                    cand[y * size + x] = !cand[y * size + x];
                }
            }
        }
        write_format(&mut cand, size, format_bits(0b01, m));
        let sc = penalty(&cand, size);
        if sc < best_score {
            best_score = sc;
            best = Some(cand);
        }
    }
    Some(Qr { size, dark: best? })
}

// ---------- lecture ----------
fn grids(w: usize, h: usize, px: &[u8]) -> Vec<String> {
    let mut p = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| px[y * w + x]);
    let mut v: Vec<String> = vec![];
    for (_, t) in p.detect_grids().iter().filter_map(|g| g.decode().ok()) {
        if !v.contains(&t) {
            v.push(t)
        }
    }
    v
}
/// Tous les QR codes d'une image en niveaux de gris. Une photo de travers se lit aussi.
pub fn read(w: u32, h: u32, luma: &[u8]) -> Vec<String> {
    use image::imageops::{FilterType, resize};
    if w < 21 || h < 21 {
        return vec![];
    }
    let Some(img) = image::ImageBuffer::<image::Luma<u8>, _>::from_raw(w, h, luma) else {
        return vec![];
    };
    // Une image tordue peut faire tomber le lecteur : elle passe alors pour une image sans code.
    let look = |w: u32, h: u32, px: &[u8]| {
        crate::guard::catch(|| grids(w as usize, h as usize, px)).unwrap_or_default()
    };
    let v = look(w, h, luma);
    if !v.is_empty() {
        return v;
    }
    // Petit et dense, un QR code de travers se lit une fois agrandi ; très fin, une fois réduit.
    let (w, h) = if w.max(h) <= 1600 {
        (w * 3, h * 3)
    } else {
        (w / 2, h / 2)
    };
    look(w, h, resize(&img, w, h, FilterType::Triangle).as_raw())
}
#[cfg(target_os = "linux")]
fn read_file(path: &std::path::Path) -> Vec<String> {
    image::open(path)
        .map(|i| i.to_luma8())
        .map(|i| read(i.width(), i.height(), i.as_raw()))
        .unwrap_or_default()
}
/// Cet ordinateur sait photographier l'écran, pas en choisir un morceau.
const NO_ZONE: &str = "pas de cadre";
/// Les QR codes que l'écran montre. L'écran entier d'abord : si `good` y reconnaît le sien, il n'y a rien à cadrer.
/// Sinon on demande une zone ; `None` si l'on y renonce. Ne jamais appeler sur le thread UI.
pub fn scan_screen(good: impl Fn(&str) -> bool) -> Result<Option<Vec<String>>, String> {
    let mut all = capture(false)?.unwrap_or_default();
    all.retain(|t| good(t));
    if !all.is_empty() {
        return Ok(Some(all));
    }
    const NONE: &str = "Aucun QR code de connexion à l'écran : affiche-le en grand, puis réessaie";
    if cfg!(windows) {
        return Err(NONE.into());
    }
    match capture(true) {
        Err(e) if e == NO_ZONE => Err(NONE.into()),
        r => r,
    }
}

#[cfg(target_os = "linux")]
fn capture(zone: bool) -> Result<Option<Vec<String>>, String> {
    use std::process::Command;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    // L'image montre une clé secrète : dans le dossier de la session, que les autres comptes ne lisent pas.
    let tmp = dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("lucarne-qr-{stamp}.png"));
    let have = |cmd: &str| {
        std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
    };
    let ok = if have("spectacle") {
        Command::new("spectacle")
            .args(["-b", "-n", if zone { "-r" } else { "-f" }, "-o"])
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success())
            && tmp.is_file()
    } else if zone && have("grim") && have("slurp") {
        let geom = Command::new("slurp")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|s| !s.is_empty());
        match geom {
            Some(g) => {
                Command::new("grim")
                    .args(["-g", &g])
                    .arg(&tmp)
                    .status()
                    .is_ok_and(|s| s.success())
                    && tmp.is_file()
            }
            None => false,
        }
    } else if zone && !have("gnome-screenshot") && have("grim") {
        return Err(NO_ZONE.into());
    } else if !zone && have("grim") {
        Command::new("grim")
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success())
            && tmp.is_file()
    } else if have("gnome-screenshot") {
        Command::new("gnome-screenshot")
            .args(if zone { &["-a", "-f"][..] } else { &["-f"] })
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success())
            && tmp.is_file()
    } else {
        return Err(
            "Aucun outil de capture trouvé (installe Spectacle sur KDE ou grim/slurp).".into(),
        );
    };
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        return Ok(None);
    }
    let all = read_file(&tmp);
    let _ = std::fs::remove_file(&tmp);
    Ok(Some(all))
}

#[cfg(windows)]
fn capture(_: bool) -> Result<Option<Vec<String>>, String> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw <= 0 || vh <= 0 {
            return Err("Impossible de lire l'écran.".into());
        }
        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return Err("Impossible d'accéder à l'écran.".into());
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        let hbm = CreateCompatibleBitmap(hdc_screen, vw, vh);
        let old = SelectObject(hdc_mem, hbm.into());
        let _ = BitBlt(hdc_mem, 0, 0, vw, vh, Some(hdc_screen), vx, vy, SRCCOPY);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw,
                biHeight: -vh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (vw as usize) * (vh as usize) * 4];
        let _ = GetDIBits(
            hdc_mem,
            hbm,
            0,
            vh as u32,
            Some(buf.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );
        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm.into());
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);
        let luma: Vec<u8> = buf
            .chunks_exact(4)
            .map(|px| ((px[2] as u32 * 77 + px[1] as u32 * 150 + px[0] as u32 * 29) >> 8) as u8)
            .collect();
        Ok(Some(read(vw as u32, vh as u32, &luma)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_luma(qr: &Qr, scale: usize, quiet: usize) -> (u32, u32, Vec<u8>) {
        let total = (qr.size + quiet * 2) * scale;
        let mut buf = vec![245u8; total * total];
        for y in 0..qr.size {
            for x in 0..qr.size {
                if qr.at(x, y) {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = (x + quiet) * scale + sx;
                            let py = (y + quiet) * scale + sy;
                            buf[py * total + px] = 18;
                        }
                    }
                }
            }
        }
        (total as u32, total as u32, buf)
    }

    #[test]
    fn encodage_et_decodage_aller_retour() {
        for sample in [
            "https://localsend.org/download",
            "https://kdeconnect.kde.org/download.html",
            "otpauth://totp/GitHub:alex@exemple.fr?secret=JBSWY3DPEHPK3PXP&issuer=GitHub",
        ] {
            let qr = encode(sample).expect("encodage QR");
            assert!(qr.size >= 21);
            let (w, h, luma) = render_luma(&qr, 6, 4);
            let got = read(w, h, &luma);
            assert_eq!(got, [sample], "aller-retour échoué pour {sample}");
        }
    }
}
