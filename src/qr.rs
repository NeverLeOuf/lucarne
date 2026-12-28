//! QR Code pur Rust (ISO/IEC 18004) : encodage pour l'appairage téléphone et décodage pour scanner un QR 2FA à l'écran.
//! Zéro dépendance externe : fonctionne hors ligne sur Linux et Windows.
use egui::{Color32, CornerRadius, Painter, Rect, pos2, vec2};
use std::path::Path;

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

// Positions d'alignement pour le décodeur jusqu'à la version 10.
fn align_coords(ver: usize) -> &'static [usize] {
    match ver {
        2 => &[6, 18],
        3 => &[6, 22],
        4 => &[6, 26],
        5 => &[6, 30],
        6 => &[6, 34],
        7 => &[6, 22, 38],
        8 => &[6, 24, 42],
        9 => &[6, 26, 46],
        10 => &[6, 28, 50],
        _ => &[],
    }
}

// Nombre de blocs de données par version (1..=10) et niveau EC (0=M, 1=L, 2=H, 3=Q selon format bits 4..3).
fn ec_blocks(ver: usize, ec_bits: usize) -> Option<(usize, usize, usize)> {
    // Retourne (total_data_codewords, ec_per_block, num_blocks_g1_plus_g2) — simplifié par table ISO exacte.
    // Format bits (MSB..LSB): L=01 (1), M=00 (0), Q=11 (3), H=10 (2).
    const T: [[(usize, usize, usize); 4]; 10] = [
        // v1: M, L, H, Q
        [(16, 10, 1), (19, 7, 1), (9, 17, 1), (13, 13, 1)],
        // v2
        [(28, 16, 1), (34, 10, 1), (16, 28, 1), (22, 22, 1)],
        // v3
        [(44, 26, 1), (55, 15, 1), (26, 22, 2), (34, 18, 2)],
        // v4
        [(64, 18, 2), (80, 20, 1), (36, 16, 4), (48, 26, 2)],
        // v5
        [(86, 24, 2), (108, 26, 1), (46, 22, 4), (62, 18, 4)],
        // v6
        [(108, 16, 4), (136, 18, 2), (60, 28, 4), (76, 24, 4)],
        // v7
        [(124, 18, 4), (156, 20, 2), (66, 26, 5), (88, 18, 6)],
        // v8
        [(154, 22, 4), (194, 24, 2), (86, 26, 6), (110, 22, 6)],
        // v9
        [(182, 22, 5), (232, 30, 2), (100, 24, 8), (132, 20, 8)],
        // v10
        [(216, 26, 5), (274, 18, 4), (122, 28, 8), (154, 24, 8)],
    ];
    T.get(ver.checked_sub(1)?)?.get(ec_bits).copied()
}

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

// ---------- décodeur QR pur Rust (pour scanner un QR code 2FA à l'écran) ----------

#[derive(Clone, Copy)]
struct Finder {
    x: f32,
    y: f32,
    mod_size: f32,
    count: usize,
}

fn check_ratio(counts: &[usize; 5]) -> Option<f32> {
    let total: usize = counts.iter().sum();
    if total < 7 {
        return None;
    }
    let u = total as f32 / 7.0;
    let tol = u * 0.65;
    let ok = (counts[0] as f32 - u).abs() <= tol
        && (counts[1] as f32 - u).abs() <= tol
        && (counts[2] as f32 - 3.0 * u).abs() <= 3.0 * tol
        && (counts[3] as f32 - u).abs() <= tol
        && (counts[4] as f32 - u).abs() <= tol;
    ok.then_some(u)
}

fn cross_check_vert(
    bin: &[bool],
    w: usize,
    h: usize,
    cx: usize,
    sy: usize,
    u_est: f32,
) -> Option<f32> {
    let at = |x: usize, y: usize| bin[y * w + x];
    let mut c = [0usize; 5];
    let mut y = sy as isize;
    while y >= 0 && at(cx, y as usize) {
        c[2] += 1;
        y -= 1;
    }
    if y < 0 {
        return None;
    }
    while y >= 0 && !at(cx, y as usize) && c[1] <= (u_est * 3.0) as usize {
        c[1] += 1;
        y -= 1;
    }
    while y >= 0 && at(cx, y as usize) && c[0] <= (u_est * 3.0) as usize {
        c[0] += 1;
        y -= 1;
    }
    let mut y2 = sy + 1;
    while y2 < h && at(cx, y2) {
        c[2] += 1;
        y2 += 1;
    }
    if y2 >= h {
        return None;
    }
    while y2 < h && !at(cx, y2) && c[3] <= (u_est * 3.0) as usize {
        c[3] += 1;
        y2 += 1;
    }
    while y2 < h && at(cx, y2) && c[4] <= (u_est * 3.0) as usize {
        c[4] += 1;
        y2 += 1;
    }
    check_ratio(&c)?;
    Some(y2 as f32 - (c[4] + c[3]) as f32 - c[2] as f32 / 2.0)
}

fn binarize_adaptive(w: usize, h: usize, luma: &[u8]) -> Vec<bool> {
    let block = (w.min(h) / 16).clamp(8, 32);
    let bw = w.div_ceil(block);
    let bh = h.div_ceil(block);
    let mut avg = vec![128u8; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let (mut sum, mut n, mut lo, mut hi) = (0u64, 0u64, 255u8, 0u8);
            for y in (by * block)..((by + 1) * block).min(h) {
                for x in (bx * block)..((bx + 1) * block).min(w) {
                    let v = luma[y * w + x];
                    sum += v as u64;
                    n += 1;
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            let m = sum.checked_div(n).map_or(128, |v| v as u8);
            // Contraste faible dans ce bloc : garder un seuil neutre.
            avg[by * bw + bx] = if hi.saturating_sub(lo) < 24 { 128 } else { m };
        }
    }
    let mut out = vec![false; w * h];
    for y in 0..h {
        let by = (y / block).min(bh - 1);
        for x in 0..w {
            let bx = (x / block).min(bw - 1);
            // Moyenne des 3×3 blocs voisins pour éviter les coutures.
            let (mut s, mut cnt) = (0u32, 0u32);
            for dy in -1..=1isize {
                for dx in -1..=1isize {
                    let nx = (bx as isize + dx).clamp(0, bw as isize - 1) as usize;
                    let ny = (by as isize + dy).clamp(0, bh as isize - 1) as usize;
                    s += avg[ny * bw + nx] as u32;
                    cnt += 1;
                }
            }
            let th = (s / cnt).saturating_sub(6) as u8;
            out[y * w + x] = luma[y * w + x] < th;
        }
    }
    out
}

fn find_finders(bin: &[bool], w: usize, h: usize) -> Vec<Finder> {
    let mut found: Vec<Finder> = vec![];
    for y in (0..h).step_by(2.min(h.max(1))) {
        let mut counts = [0usize; 5];
        let mut state = 0usize;
        for x in 0..w {
            let dark = bin[y * w + x];
            if dark {
                if state % 2 == 1 {
                    state += 1;
                }
                counts[state] += 1;
            } else if state.is_multiple_of(2) {
                if state == 4 {
                    if let Some(u) = check_ratio(&counts) {
                        let cx = x as f32 - (counts[4] + counts[3]) as f32 - counts[2] as f32 / 2.0;
                        if let Some(cy) = cross_check_vert(bin, w, h, cx.round() as usize, y, u) {
                            let merged = found.iter_mut().find(|f| {
                                (f.x - cx).abs() < f.mod_size * 2.5
                                    && (f.y - cy).abs() < f.mod_size * 2.5
                                    && (f.mod_size - u).abs() <= f.mod_size.max(1.0) * 0.5
                            });
                            if let Some(f) = merged {
                                let n = f.count as f32;
                                f.x = (f.x * n + cx) / (n + 1.0);
                                f.y = (f.y * n + cy) / (n + 1.0);
                                f.mod_size = (f.mod_size * n + u) / (n + 1.0);
                                f.count += 1;
                            } else {
                                found.push(Finder {
                                    x: cx,
                                    y: cy,
                                    mod_size: u,
                                    count: 1,
                                });
                            }
                        }
                    }
                    counts = [counts[2], counts[3], counts[4], 1, 0];
                    state = 3;
                } else {
                    state += 1;
                    counts[state] += 1;
                }
            } else {
                counts[state] += 1;
            }
        }
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.count));
    found
}

fn decode_format(raw: u16) -> Option<(usize, usize)> {
    let mut best = None;
    let mut best_dist = 4u32;
    for ec in 0..4 {
        for m in 0..8 {
            let d = (raw ^ format_bits(ec, m)).count_ones();
            if d < best_dist {
                best_dist = d;
                best = Some((ec, m));
            }
        }
    }
    best
}

fn read_grid(grid: &[bool], size: usize) -> Option<String> {
    if size < 21 || !(size - 17).is_multiple_of(4) {
        return None;
    }
    let ver = (size - 17) / 4;
    if !(1..=10).contains(&ver) {
        return None;
    }
    // Lecture des 15 bits de format (deux copies : on prend celle qui colle le mieux à BCH).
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
    let mut raw1 = 0u16;
    for (i, &(x, y)) in c1.iter().enumerate() {
        if grid[y * size + x] {
            raw1 |= 1 << i;
        }
    }
    let mut raw2 = 0u16;
    for i in 0..8 {
        if grid[8 * size + (size - 1 - i)] {
            raw2 |= 1 << i;
        }
    }
    for i in 8..15 {
        if grid[(size - 15 + i) * size + 8] {
            raw2 |= 1 << i;
        }
    }
    let (ec_bits, mask) = decode_format(raw1).or_else(|| decode_format(raw2))?;
    let (data_cw, _ec_cw, blocks) = ec_blocks(ver, ec_bits)?;
    let (_, func) = mark_functions(size, align_coords(ver));

    // Lecture zigzag des octets démasqués.
    let mut raw_bytes = vec![];
    let mut cur = 0u8;
    let mut nbits = 0u8;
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
                    let b = grid[y * size + x] ^ mask_bit(mask, x, y);
                    cur = (cur << 1) | b as u8;
                    nbits += 1;
                    if nbits == 8 {
                        raw_bytes.push(cur);
                        cur = 0;
                        nbits = 0;
                    }
                }
            }
        }
        right -= 2;
        up = !up;
    }
    if raw_bytes.len() < data_cw {
        return None;
    }

    // Désentrelacement des blocs de données (cas multi-blocs g1 + g2).
    let short_len = data_cw / blocks;
    let num_long = data_cw % blocks;
    let num_short = blocks - num_long;
    let mut stream = Vec::with_capacity(data_cw);
    let mut block_data: Vec<Vec<u8>> = (0..blocks)
        .map(|i| Vec::with_capacity(short_len + usize::from(i >= num_short)))
        .collect();
    let mut pos = 0usize;
    for _ in 0..short_len {
        for blk in &mut block_data {
            if let Some(&b) = raw_bytes.get(pos) {
                blk.push(b);
            }
            pos += 1;
        }
    }
    for blk in block_data.iter_mut().skip(num_short) {
        if let Some(&b) = raw_bytes.get(pos) {
            blk.push(b);
        }
        pos += 1;
    }
    for blk in block_data {
        stream.extend(blk);
    }

    // Extraction des segments (Byte mode 0100 et Alphanumeric 0010).
    let mut bit_pos = 0usize;
    let take = |stream: &[u8], bp: &mut usize, n: usize| -> Option<usize> {
        if *bp + n > stream.len() * 8 {
            return None;
        }
        let mut v = 0usize;
        for _ in 0..n {
            let byte = stream[*bp / 8];
            let bit = (byte >> (7 - (*bp % 8))) & 1;
            v = (v << 1) | bit as usize;
            *bp += 1;
        }
        Some(v)
    };
    let mut out = Vec::new();
    while bit_pos + 4 <= stream.len() * 8 {
        let mode = take(&stream, &mut bit_pos, 4)?;
        match mode {
            0 => break,
            0b0100 => {
                let count_bits = if ver <= 9 { 8 } else { 16 };
                let len = take(&stream, &mut bit_pos, count_bits)?;
                for _ in 0..len {
                    out.push(take(&stream, &mut bit_pos, 8)? as u8);
                }
            }
            0b0010 => {
                const ALNUM: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
                let count_bits = if ver <= 9 { 9 } else { 11 };
                let mut rem = take(&stream, &mut bit_pos, count_bits)?;
                while rem >= 2 {
                    let v = take(&stream, &mut bit_pos, 11)?;
                    out.push(*ALNUM.get(v / 45)?);
                    out.push(*ALNUM.get(v % 45)?);
                    rem -= 2;
                }
                if rem == 1 {
                    let v = take(&stream, &mut bit_pos, 6)?;
                    out.push(*ALNUM.get(v)?);
                }
            }
            _ => return None,
        }
    }
    let text = String::from_utf8(out).ok()?;
    (!text.is_empty()).then_some(text)
}

/// Décode un QR code dans une image en niveaux de gris (capture d'écran ou presse-papiers).
pub fn decode_luma(w: u32, h: u32, luma: &[u8]) -> Option<String> {
    let (w, h) = (w as usize, h as usize);
    if w < 21 || h < 21 || luma.len() < w * h {
        return None;
    }
    let bin = binarize_adaptive(w, h, luma);
    let finders = find_finders(&bin, w, h);
    let n = finders.len().min(8);
    if n < 3 {
        return None;
    }
    // Tester les triplets de finders les plus probables.
    for i in 0..n {
        for j in (i + 1)..n {
            for k in (j + 1)..n {
                let pts = [finders[i], finders[j], finders[k]];
                let d01 = (pts[0].x - pts[1].x).hypot(pts[0].y - pts[1].y);
                let d12 = (pts[1].x - pts[2].x).hypot(pts[1].y - pts[2].y);
                let d20 = (pts[2].x - pts[0].x).hypot(pts[2].y - pts[0].y);
                // Le coin haut-gauche (TL) est opposé au plus grand côté (l'hypoténuse).
                let (tl, mut a, mut b) = if d12 >= d01 && d12 >= d20 {
                    (pts[0], pts[1], pts[2])
                } else if d20 >= d01 && d20 >= d12 {
                    (pts[1], pts[0], pts[2])
                } else {
                    (pts[2], pts[0], pts[1])
                };
                // Produit vectoriel pour distinguer TR (à droite) et BL (en bas).
                let cross = (a.x - tl.x) * (b.y - tl.y) - (a.y - tl.y) * (b.x - tl.x);
                if cross < 0.0 {
                    std::mem::swap(&mut a, &mut b);
                }
                let (tr, bl) = (a, b);
                let u = (tl.mod_size + tr.mod_size + bl.mod_size) / 3.0;
                if u < 1.0 {
                    continue;
                }
                let dist_x = (tr.x - tl.x).hypot(tr.y - tl.y);
                let dist_y = (bl.x - tl.x).hypot(bl.y - tl.y);
                let avg_dist = (dist_x + dist_y) / 2.0;
                let est = ((avg_dist / u).round() as isize) + 7;
                let ver_est = ((est - 17 + 2) / 4).clamp(1, 10) as usize;
                for ver in [
                    ver_est,
                    ver_est.saturating_sub(1).max(1),
                    (ver_est + 1).min(10),
                ] {
                    let size = ver * 4 + 17;
                    let span = (size - 7) as f32;
                    let ux = ((tr.x - tl.x) / span, (tr.y - tl.y) / span);
                    let uy = ((bl.x - tl.x) / span, (bl.y - tl.y) / span);
                    let ox = tl.x - 3.0 * ux.0 - 3.0 * uy.0;
                    let oy = tl.y - 3.0 * ux.1 - 3.0 * uy.1;
                    let mut grid = vec![false; size * size];
                    let mut inside = true;
                    for gy in 0..size {
                        for gx in 0..size {
                            let px = (ox + gx as f32 * ux.0 + gy as f32 * uy.0).round() as isize;
                            let py = (oy + gx as f32 * ux.1 + gy as f32 * uy.1).round() as isize;
                            if px < 0 || py < 0 || px as usize >= w || py as usize >= h {
                                inside = false;
                                break;
                            }
                            grid[gy * size + gx] = bin[py as usize * w + px as usize];
                        }
                        if !inside {
                            break;
                        }
                    }
                    if inside && let Some(txt) = read_grid(&grid, size) {
                        return Some(txt);
                    }
                }
            }
        }
    }
    None
}

/// Décode un QR code depuis un fichier image (PNG, JPEG, WebP…) ; utilise aussi `zbarimg` si présent sous Linux.
#[cfg_attr(windows, allow(dead_code))]
pub fn decode_file(path: &Path) -> Option<String> {
    #[cfg(target_os = "linux")]
    if let Ok(out) = std::process::Command::new("zbarimg")
        .args(["--quiet", "--raw"])
        .arg(path)
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !s.is_empty() {
            return Some(s);
        }
    }
    let img = image::open(path).ok()?.to_luma8();
    decode_luma(img.width(), img.height(), img.as_raw())
}

/// Capture une zone (ou l'écran) et cherche un QR code 2FA (`otpauth://`). Ne jamais appeler sur le thread UI.
pub fn scan_screen_otp() -> Result<String, String> {
    let raw = capture_qr_text()?;
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| l.to_ascii_lowercase().starts_with("otpauth://"))
        .ok_or_else(|| {
            "Un QR code a été lu, mais ce n'est pas une clé de connexion en deux étapes (otpauth://)."
                .to_owned()
        })?;
    Ok(line.to_owned())
}

#[cfg(target_os = "linux")]
fn capture_qr_text() -> Result<String, String> {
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
            .args(["-b", "-n", "-r", "-o"])
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success())
            && tmp.is_file()
    } else if have("grim") && have("slurp") {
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
    } else if have("grim") {
        Command::new("grim")
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success())
            && tmp.is_file()
    } else if have("gnome-screenshot") {
        Command::new("gnome-screenshot")
            .args(["-a", "-f"])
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
        return Err(
            "Capture annulée. Encadre le QR code affiché sur le site puis réessaie.".into(),
        );
    }
    let decoded = decode_file(&tmp);
    let _ = std::fs::remove_file(&tmp);
    decoded.ok_or_else(|| {
        "Aucun QR code reconnu dans cette capture. Rapproche-toi du QR code bien contrasté et réessaie."
            .into()
    })
}

#[cfg(windows)]
fn capture_qr_text() -> Result<String, String> {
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
        decode_luma(vw as u32, vh as u32, &luma).ok_or_else(|| {
            "Aucun QR code trouvé à l'écran. Affiche le QR code bien visible puis réessaie.".into()
        })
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
            let got = decode_luma(w, h, &luma);
            assert_eq!(
                got.as_deref(),
                Some(sample),
                "aller-retour échoué pour {sample}"
            );
        }
    }
}
