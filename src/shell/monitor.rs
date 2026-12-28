//! L'état du PC, en courbes.
use super::*;

#[derive(Default)]
pub(super) struct Monitor;
impl Panel for Monitor {
    fn size(&self, _: &Look) -> Vec2 {
        vec2(440.0, 520.0)
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, cx: &mut Cx) {
        let t = cx.t;
        let p = ui.painter().clone();
        let (l, w) = (r.left() + 16.0, r.width() - 32.0);
        let (cores, used, total, disks, temp, top) = {
            let d = cx.s.get();
            let s = &d.stats;
            (
                s.cores.clone(),
                s.ram_used,
                s.ram_total,
                s.disks.clone(),
                s.temp,
                s.top.clone(),
            )
        };
        let cw = (w - 8.0) / 2.0;
        let peak = |v: &[f32]| v.iter().copied().fold(64_000.0, f32::max);
        let (mx, last) = (peak(&cx.v.down).max(peak(&cx.v.up)), |v: &[f32]| {
            v.last().copied().unwrap_or(0.0)
        });
        let norm = |v: &[f32]| v.iter().map(|x| x / mx).collect::<Vec<_>>();
        let cards: [(&str, String, String, Vec<f32>); 4] = [
            (
                "Processeur",
                format!("{:.0} %", last(&cx.v.cpu) * 100.0),
                temp.map_or(format!("{} cœurs", cores.len()), |x| format!("{x:.0} °C")),
                cx.v.cpu.clone(),
            ),
            (
                "Mémoire",
                format!("{:.0} %", last(&cx.v.ram) * 100.0),
                {
                    // La même unité n'est dite qu'une fois : la ligne est étroite.
                    let (a, b) = (human(used), human(total));
                    let unit = b.rsplit(' ').next().unwrap_or_default();
                    format!("{} sur {b}", a.strip_suffix(unit).unwrap_or(&a).trim_end())
                },
                cx.v.ram.clone(),
            ),
            (
                "Réception",
                format!("{}/s", human(last(&cx.v.down) as u64)),
                String::new(),
                norm(&cx.v.down),
            ),
            (
                "Envoi",
                format!("{}/s", human(last(&cx.v.up) as u64)),
                String::new(),
                norm(&cx.v.up),
            ),
        ];
        for (i, (n, v, sub, g)) in cards.into_iter().enumerate() {
            let q = Rect::from_min_size(
                pos2(
                    l + (i % 2) as f32 * (cw + 8.0),
                    r.top() + 16.0 + (i / 2) as f32 * 108.0,
                ),
                vec2(cw, 98.0),
            );
            if i % 2 == 1 {
                vrule(
                    &p,
                    q.left() - 5.0,
                    Rangef::new(q.top() + 8.0, q.bottom() - 8.0),
                    &t,
                )
            }
            if i > 1 {
                hrule(&p, q.x_range(), q.top() - 5.0, &t)
            }
            title(&p, q.min + vec2(16.0, 18.0), n, &t);
            text(
                &p,
                q.min + vec2(16.0, 40.0),
                Align2::LEFT_CENTER,
                v,
                display(20.0),
                t.text,
            );
            text(
                &p,
                pos2(q.right() - 16.0, q.top() + 18.0),
                Align2::RIGHT_CENTER,
                sub,
                regular(12.0),
                t.dim,
            );
            sparkline(
                &p,
                Rect::from_min_max(
                    pos2(q.left() + 16.0, q.top() + 56.0),
                    pos2(q.right() - 16.0, q.bottom() - 12.0),
                ),
                &g,
                if i % 2 == 0 { t.fill } else { t.second },
            );
        }
        let mut y = r.top() + 244.0;
        for (m, u, tot) in disks.iter().take(2) {
            text_clip(
                &p,
                pos2(l + 4.0, y),
                Align2::LEFT_CENTER,
                m,
                semi(12.0),
                t.text,
                w - 190.0,
            );
            text(
                &p,
                pos2(l + w - 4.0, y),
                Align2::RIGHT_CENTER,
                format!("{} libres sur {}", human(tot - u), human(*tot)),
                regular(12.0),
                t.dim,
            );
            let b = Rect::from_min_size(pos2(l + 4.0, y + 11.0), vec2(w - 8.0, 5.0));
            rr(&p, b, FULL, t.raised);
            let f = *u as f32 / (*tot).max(1) as f32;
            rr(
                &p,
                b.with_max_x(lerp(b.left()..=b.right(), f)),
                FULL,
                if f > 0.92 { t.warn } else { t.fill },
            );
            y += 34.0;
        }
        y += 8.0;
        p.hline(l + 4.0..=l + w - 4.0, y - 8.0, Stroke::new(1.0, t.line));
        y += 12.0;
        if top.is_empty() {
            text(
                &p,
                pos2(l + 4.0, y),
                Align2::LEFT_CENTER,
                "Mesure en cours…",
                regular(13.0),
                t.dim,
            );
        }
        for (n, c, m) in top
            .iter()
            .take(((r.bottom() - 70.0 - y) / 26.0).max(0.0) as usize + 1)
        {
            text_clip(
                &p,
                pos2(l + 4.0, y),
                Align2::LEFT_CENTER,
                n,
                regular(13.0),
                t.text,
                w - 170.0,
            );
            text(
                &p,
                pos2(l + w - 84.0, y),
                Align2::RIGHT_CENTER,
                format!("{c:.1} %").replace('.', ","),
                semi(12.0),
                t.text,
            );
            text(
                &p,
                pos2(l + w - 4.0, y),
                Align2::RIGHT_CENTER,
                human(*m),
                regular(12.0),
                t.dim,
            );
            y += 26.0;
        }
        let q = Rect::from_min_size(pos2(l, r.bottom() - 52.0), vec2(w, 38.0));
        if cx.chip(ui, q, "Ouvrir le moniteur complet", "complet") {
            meters::watch(crate::tools::mesures::Page::All, cx)
        }
    }
}
