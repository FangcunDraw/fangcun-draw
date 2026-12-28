//! Offline production geometry. Lengths in mm, price per square metre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    pub w: f64,
    pub h: f64,
    pub count: usize,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Placement {
    pub item: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotated: bool,
}
#[derive(Clone, Default, Debug)]
pub(super) struct Sheet {
    pub pieces: Vec<Placement>,
    pub usage: f64,
}
impl Sheet {
    fn put(&mut self, p: Placement, w: f64, h: f64) {
        self.usage += p.w * p.h / (w * h);
        self.pieces.push(p);
    }
}
fn dimension(x: f64) -> bool {
    x.is_finite() && x > 0. && x <= 1e6
}
fn orientations(p: Part) -> [(f64, f64, bool); 2] {
    [(p.w, p.h, false), (p.h, p.w, true)]
}
pub(super) struct Charge {
    pub length: f64,
    pub area: f64,
    pub cost: f64,
    pub rotated: bool,
    pub across: usize,
}
pub(super) fn quote(parts: &[Part], width: f64, bleed: f64, rate: f64) -> Option<Vec<Charge>> {
    if !dimension(width) || !(0.0..=1e6).contains(&bleed) || !(0.0..=1e9).contains(&rate) {
        return None;
    }
    parts
        .iter()
        .map(|&p| {
            if !dimension(p.w) || !dimension(p.h) || p.count == 0 {
                return None;
            }
            orientations(p)
                .into_iter()
                .filter_map(|(w, h, rotated)| {
                    let across = (width / (w + 2. * bleed)).floor() as usize;
                    if across == 0 {
                        return None;
                    }
                    let length = p.count.div_ceil(across) as f64 * (h + 2. * bleed);
                    let area = width * length / 1e6;
                    Some(Charge {
                        length,
                        area,
                        cost: area * rate,
                        rotated,
                        across: across.min(p.count),
                    })
                })
                .min_by(|a, b| a.length.total_cmp(&b.length))
        })
        .collect()
}

fn order(parts: &[Part], w: f64, h: f64) -> Option<Vec<(usize, Part)>> {
    if !dimension(w) || !dimension(h) {
        return None;
    }
    let mut result = Vec::new();
    for (i, &p) in parts.iter().enumerate() {
        if !dimension(p.w) || !dimension(p.h) || p.count == 0 || p.count > 1000 - result.len() {
            return None;
        }
        result.extend(std::iter::repeat_n((i + 1, p), p.count));
    }
    result.sort_by(|(_, a), (_, b)| b.w.max(b.h).total_cmp(&a.w.max(a.h)));
    Some(result)
}
pub(super) fn shelf(parts: &[Part], w: f64, h: f64) -> Option<(Sheet, Vec<usize>)> {
    let mut sheet = Sheet::default();
    let mut rows: Vec<(f64, f64, f64)> = Vec::new();
    let mut bottom = 0.;
    let mut overflow = Vec::new();
    'item: for (item, p) in order(parts, w, h)? {
        for (x, y, height) in &mut rows {
            if let Some((pw, ph, rotated)) = orientations(p)
                .into_iter()
                .filter(|(a, b, _)| *x + a <= w && b <= height)
                .max_by(|a, b| a.1.total_cmp(&b.1))
            {
                sheet.put(
                    Placement {
                        item,
                        x: *x,
                        y: *y,
                        w: pw,
                        h: ph,
                        rotated,
                    },
                    w,
                    h,
                );
                *x += pw;
                continue 'item;
            }
        }
        if let Some((pw, ph, rotated)) = orientations(p)
            .into_iter()
            .filter(|(a, b, _)| *a <= w && bottom + b <= h)
            .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            sheet.put(
                Placement {
                    item,
                    x: 0.,
                    y: bottom,
                    w: pw,
                    h: ph,
                    rotated,
                },
                w,
                h,
            );
            rows.push((pw, bottom, ph));
            bottom += ph;
        } else {
            overflow.push(item)
        }
    }
    Some((sheet, overflow))
}

pub(super) fn cut(parts: &[Part], w: f64, h: f64, kerf: f64) -> Result<Vec<Sheet>, usize> {
    if !(0.0..=1e6).contains(&kerf) {
        return Err(0);
    }
    let mut sheets = Vec::new();
    // Horizontal through cut first, then a vertical cut in the upper strip.
    let mut free: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    for (item, p) in order(parts, w, h).ok_or(0usize)? {
        if !orientations(p).iter().any(|(a, b, _)| *a <= w && *b <= h) {
            return Err(item);
        }
        let best = free
            .iter()
            .enumerate()
            .filter(|(_, (_, _, _, fw, fh))| {
                orientations(p).iter().any(|(a, b, _)| a <= fw && b <= fh)
            })
            .min_by(|(_, a), (_, b)| (a.3 * a.4).total_cmp(&(b.3 * b.4)))
            .map(|(i, _)| i);
        let (index, x, y, fw, fh) = if let Some(i) = best {
            free.swap_remove(i)
        } else {
            sheets.push(Sheet::default());
            (sheets.len() - 1, 0., 0., w, h)
        };
        let (pw, ph, rotated) = orientations(p)
            .into_iter()
            .filter(|(a, b, _)| *a <= fw && *b <= fh)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or(item)?;
        sheets.get_mut(index).ok_or(item)?.put(
            Placement {
                item,
                x,
                y,
                w: pw,
                h: ph,
                rotated,
            },
            w,
            h,
        );
        if fw > pw + kerf {
            free.push((index, x + pw + kerf, y, fw - pw - kerf, ph))
        }
        if fh > ph + kerf {
            free.push((index, x, y + ph + kerf, fw, fh - ph - kerf))
        }
    }
    Ok(sheets)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Tile {
    pub row: usize,
    pub col: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Tile {
    pub fn filename(self, stem: &str, ext: &str) -> String {
        format!("{stem}_片{}x{}.{ext}", self.row, self.col)
    }
}
pub(super) fn tiles(w: f64, h: f64, mw: f64, mh: f64, overlap: f64) -> Option<Vec<Tile>> {
    if ![w, h, mw, mh].into_iter().all(dimension) || !(0.0..mw.min(mh)).contains(&overlap) {
        return None;
    }
    let count = |side: f64, max: f64| ((side - max).max(0.) / (max - overlap)).ceil() as usize;
    let cols = count(w, mw).checked_add(1)?;
    let rows = count(h, mh).checked_add(1)?;
    if cols.checked_mul(rows)? > 1024 {
        return None;
    }
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let x = c as f64 * (mw - overlap);
            let y = r as f64 * (mh - overlap);
            out.push(Tile {
                row: r + 1,
                col: c + 1,
                x,
                y,
                w: mw.min(w - x),
                h: mh.min(h - y),
            });
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part(w: f64, h: f64, count: usize) -> Part {
        Part { w, h, count }
    }
    #[test]
    fn roll_rows_and_bleed() {
        let charges = quote(&[part(40., 20., 4), part(120., 40., 1)], 100., 5., 10.).unwrap();
        assert_eq!(
            (
                charges[0].across,
                charges[0].length,
                charges[0].area,
                charges[0].cost
            ),
            (2, 60., 0.006, 0.06)
        );
        assert!(charges[1].rotated);
        assert_eq!(charges[1].length, 130.);
        for p in [part(0., 1., 1), part(1., 1., 0), part(110., 120., 1)] {
            assert!(quote(&[p], 100., 0., 1.).is_none());
        }
    }
    #[test]
    fn shelf_rotation_overflow_and_empty() {
        let (s, o) = shelf(&[part(10., 20., 1), part(10., 10., 2)], 20., 20.).unwrap();
        assert!(o.is_empty() && s.pieces[0].rotated);
        assert_eq!(s.usage, 1.);
        assert_eq!(shelf(&[part(30., 30., 1)], 20., 20.).unwrap().1, vec![1]);
        assert!(shelf(&[], 10., 10.).unwrap().0.pieces.is_empty());
        assert!(shelf(&[part(1., 1., usize::MAX)], 10., 10.).is_none());
    }
    #[test]
    fn cloned_sheet_owns_its_placements() {
        let (sheet, _) = shelf(&[part(10., 10., 1)], 20., 20.).unwrap();
        let mut copy = sheet.clone();
        assert_eq!(copy.usage, 0.25);
        assert_eq!(copy.pieces[0].item, 1);
        copy.pieces.clear();
        assert_eq!(sheet.pieces.len(), 1);
    }
    #[test]
    fn through_cuts_and_kerf() {
        let parts = [part(10., 10., 4)];
        assert_eq!(cut(&parts, 20., 20., 0.).unwrap()[0].usage, 1.);
        assert_eq!(cut(&parts, 20., 20., 1.).unwrap().len(), 4);
        let sheets = cut(&parts, 21., 21., 1.).unwrap();
        assert_eq!(sheets.len(), 1);
        assert!(sheets[0]
            .pieces
            .iter()
            .any(|p| p.x == 11. && p.y == 11. && p.item == 1 && p.w == p.h));
        assert_eq!(cut(&parts, 9., 10., 0.).unwrap_err(), 1);
    }
    #[test]
    fn tile_edges_and_overlap() {
        assert_eq!(tiles(20., 10., 10., 10., 0.).unwrap().len(), 2);
        assert_eq!(tiles(9., 9., 10., 10., 1.).unwrap().len(), 1);
        let t = tiles(21., 12., 10., 10., 2.).unwrap();
        assert_eq!(t.len(), 6);
        assert_eq!((t[5].x, t[5].y, t[5].w, t[5].h), (16., 8., 5., 4.));
        assert_eq!(t[2].filename("A", "png"), "A_片1x3.png");
        assert!(tiles(10., 10., 10., 8., 8.).is_none());
        assert!(tiles(11., 10., 10., 10., 9.99999).is_none());
    }
}
