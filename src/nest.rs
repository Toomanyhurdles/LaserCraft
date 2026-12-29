//! Nest: move and rotate the selected shapes so they fit tightly on a sheet (the work area, or any closed
//! shape such as an offcut, whose holes are avoided). What doesn't fit goes on more artboards.
//!
//! This file has the settings, the parts, and what comes of it. The nesting itself is in `nestsolve.rs` (which works
//! out the outlines and the sheets) and `pack.rs` (the solver). The older way, below, is still here: it takes over
//! when the solver can't handle a shape, and in the browser.
//!
//! How the older way works: the sheet and every part are laid on a fine grid. A grid cell counts as part of a shape when
//! the shape's outline touches it at all, so cells never under-cover the real outline, and a sheet cell is
//! usable only when it lies wholly inside the sheet. Parts are placed one at a time at the lowest, then
//! leftmost, free position (bottom-left fill), trying every allowed rotation and mirror. Placed parts are grown
//! by the spacing, so no two outlines come closer than that. Several orders are tried within the time limit and
//! the best layout is kept. Written for LaserCraft (GPL-3.0-or-later); no other nesting code was used.

use crate::geom::*;
use crate::model::{Document, Shape, ShapeKind};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Rotations {
    /// Keep each part as it is.
    None,
    /// 0°, 90°, 180° and 270°.
    #[default]
    Quarter,
    /// Every `step` degrees.
    Every,
    /// Any angle at all.
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SheetChoice {
    #[default]
    WorkArea,
    /// The last selected closed shape (it stays where it is; its holes are avoided).
    LastSelected,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NestSettings {
    pub sheet: SheetChoice,
    /// Gap between parts (mm).
    pub spacing: f64,
    /// Gap from the sheet's edge (mm).
    pub margin: f64,
    pub rotations: Rotations,
    pub step: f64,
    pub mirror: bool,
    /// Small parts may go inside bigger parts' holes.
    pub in_holes: bool,
    /// Copies of the selection to place (1 = just the selection).
    pub copies: u32,
    /// Keep adding copies until the sheet is full.
    pub fill: bool,
    /// A finer grid: tighter, slower.
    pub fine: bool,
    /// Seconds to spend looking for a better layout.
    pub time_limit: f64,
    /// What doesn't fit goes on other artboards; new ones are added when needed.
    pub more_sheets: bool,
    /// A shape inside another selected one belongs to it: they move as one part.
    pub together: bool,
    /// A shape made of separate pieces (an imported drawing is one for each color) is taken apart first.
    pub pieces: bool,
}

impl Default for NestSettings {
    fn default() -> Self {
        NestSettings { sheet: SheetChoice::WorkArea, spacing: 2.0, margin: 2.0, rotations: Rotations::Quarter, step: 15.0, mirror: false, in_holes: false, copies: 1, fill: false, fine: false, time_limit: 10.0, more_sheets: true, together: true, pieces: true }
    }
}

impl NestSettings {
    /// The allowed rotations, in degrees.
    pub fn angles(&self) -> Vec<f64> {
        match self.rotations {
            Rotations::None => vec![0.0],
            Rotations::Quarter => vec![0.0, 90.0, 180.0, 270.0],
            Rotations::Every => {
                let step = self.step.clamp(1.0, 180.0);
                let n = (360.0 / step).floor().max(1.0) as usize;
                (0..n).map(|i| i as f64 * step).collect()
            }
            // (only the older way asks: it needs a list)
            Rotations::Any => (0..24).map(|i| i as f64 * 15.0).collect(),
        }
    }
}

/// Where one part ends up: `delta` is applied after the shapes' own transforms. `copy` > 0 means a new copy.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    /// Which part (`NestResult::parts`).
    pub part: usize,
    pub copy: u32,
    /// 0 is the sheet it was started on, then the artboards after it. `delta` is as if it lay on the first one.
    pub sheet: usize,
    pub delta: Xform,
    pub angle: f64,
    pub mirrored: bool,
}

#[derive(Clone, Debug, Default)]
pub struct NestResult {
    /// The shapes each part is made of.
    pub parts: Vec<Vec<usize>>,
    pub placed: Vec<Placement>,
    /// Parts (counting copies) that didn't fit.
    pub not_placed: usize,
    /// Area covered by the placed parts and the usable area of one sheet (mm²).
    pub used_area: f64,
    pub sheet_area: f64,
    /// How many sheets it takes.
    pub sheets: usize,
    /// Time ran out (or Stop was pressed) before even one layout was finished: this one is part-done.
    pub partial: bool,
}

impl NestResult {
    pub fn usage(&self) -> f64 {
        if self.sheet_area > 0.0 {
            100.0 * self.used_area / (self.sheet_area * self.sheets.max(1) as f64)
        } else {
            0.0
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Grid of cells as bits (1 = blocked)

#[derive(Clone)]
struct Grid {
    w: usize,
    h: usize,
    words: usize,
    bits: Vec<u64>,
    /// For each cell: how many free cells start there, going right (0 = blocked). Lets the search jump over
    /// blocked stretches instead of testing every position.
    run: Vec<u32>,
    /// The longest free stretch in each row.
    row_max: Vec<u32>,
}

impl Grid {
    fn new(w: usize, h: usize, blocked: bool) -> Grid {
        let words = w.div_ceil(64).max(1);
        let mut g = Grid { w, h, words, bits: vec![if blocked { !0 } else { 0 }; words * h], run: vec![0; w * h], row_max: vec![0; h] };
        // bits past the right edge are always blocked
        if !blocked && w % 64 != 0 {
            for y in 0..h {
                g.bits[y * words + words - 1] |= !0u64 << (w % 64);
            }
        }
        g.refresh(0, h);
        g
    }
    fn get(&self, x: usize, y: usize) -> bool {
        self.bits[y * self.words + x / 64] >> (x % 64) & 1 == 1
    }
    fn set(&mut self, x: usize, y: usize, v: bool) {
        let i = y * self.words + x / 64;
        if v {
            self.bits[i] |= 1 << (x % 64);
        } else {
            self.bits[i] &= !(1 << (x % 64));
        }
    }
    /// Recount the free stretches of rows `y0..y1`.
    fn refresh(&mut self, y0: usize, y1: usize) {
        for y in y0..y1.min(self.h) {
            let mut n = 0u32;
            let mut best = 0u32;
            for x in (0..self.w).rev() {
                n = if self.get(x, y) { 0 } else { n + 1 };
                self.run[y * self.w + x] = n;
                best = best.max(n);
            }
            self.row_max[y] = best;
        }
    }
}

/// A shape's cells: `rows[y]` are bit masks, `w × h` cells from `origin` (mm) upward and rightward.
#[derive(Clone)]
struct Footprint {
    w: usize,
    h: usize,
    rows: Vec<Vec<u64>>,
    /// Cells counted for the used area (center inside a closed outline).
    area_cells: usize,
    /// The row with the longest stretch of cells: (row, first cell, length). A position can only fit where
    /// the grid has a free stretch at least that long under it.
    pivot: (usize, usize, usize),
}

impl Footprint {
    fn from_cells(w: usize, h: usize, on: &dyn Fn(usize, usize) -> bool) -> Footprint {
        let words = w.div_ceil(64).max(1);
        let mut rows = vec![vec![0u64; words]; h];
        let mut pivot = (0, 0, 0);
        for (y, row) in rows.iter_mut().enumerate() {
            let mut run_start = 0;
            let mut run = 0;
            for x in 0..w {
                if on(x, y) {
                    row[x / 64] |= 1 << (x % 64);
                    if run == 0 {
                        run_start = x;
                    }
                    run += 1;
                    if run > pivot.2 {
                        pivot = (y, run_start, run);
                    }
                } else {
                    run = 0;
                }
            }
        }
        Footprint { w, h, rows, area_cells: 0, pivot }
    }

    fn cell(&self, x: usize, y: usize) -> bool {
        self.rows[y][x / 64] >> (x % 64) & 1 == 1
    }

    /// Grown by `s` cells in every direction (a square around each cell).
    fn dilate(&self, s: usize) -> Footprint {
        if s == 0 {
            return self.clone();
        }
        let (w, h) = (self.w + 2 * s, self.h + 2 * s);
        // grow along the rows first: original row y, new column x is on when an original cell lies within s
        let mut horiz = vec![vec![false; w]; self.h];
        for (y, row) in horiz.iter_mut().enumerate() {
            for x in 0..self.w {
                if self.cell(x, y) {
                    for c in row.iter_mut().skip(x).take(2 * s + 1) {
                        *c = true;
                    }
                }
            }
        }
        // then along the columns: new row y covers original rows y − 2s ..= y
        Footprint::from_cells(w, h, &|x, y| {
            let lo = y.saturating_sub(2 * s);
            let hi = y.min(self.h - 1);
            lo <= hi && (lo..=hi).any(|oy| horiz[oy][x])
        })
    }
}

/// Does the cell [x0, x1] × [y0, y1] meet the segment a–b?
fn seg_hits_cell(a: P2, b: P2, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    // Liang–Barsky clipping
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a.x - x0), (dx, x1 - a.x), (-dy, a.y - y0), (dy, y1 - a.y)] {
        if p.abs() < 1e-15 {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Cells within `pad` of the outline's edges, and cells whose center is inside it (`even_odd`: holes stay
/// empty; otherwise every closed ring is filled solid). The inside test goes row by row (where each row's
/// center line crosses the edges), so detailed outlines stay quick.
fn rasterize(lines: &[Vec<P2>], even_odd: bool, cell: f64, origin: P2, w: usize, h: usize, pad: f64) -> (Vec<bool>, Vec<bool>) {
    let mut edge = vec![false; w * h];
    let eps = cell * 1e-6 + pad;
    for l in lines {
        for s in l.windows(2) {
            let (a, b) = (s[0], s[1]);
            let i0 = (((a.x.min(b.x) - pad - origin.x) / cell).floor() as i64 - 1).max(0);
            let i1 = (((a.x.max(b.x) + pad - origin.x) / cell).floor() as i64 + 1).min(w as i64 - 1);
            let j0 = (((a.y.min(b.y) - pad - origin.y) / cell).floor() as i64 - 1).max(0);
            let j1 = (((a.y.max(b.y) + pad - origin.y) / cell).floor() as i64 + 1).min(h as i64 - 1);
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let x0 = origin.x + i as f64 * cell - eps;
                    let y0 = origin.y + j as f64 * cell - eps;
                    if seg_hits_cell(a, b, x0, y0, x0 + cell + 2.0 * eps, y0 + cell + 2.0 * eps) {
                        edge[j as usize * w + i as usize] = true;
                    }
                }
            }
        }
    }
    let closed: Vec<&Vec<P2>> = lines.iter().filter(|l| is_closed(l)).collect();
    let groups: Vec<Vec<&Vec<P2>>> = if even_odd { vec![closed] } else { closed.into_iter().map(|r| vec![r]).collect() };
    let mut inside = vec![false; w * h];
    let mut xs: Vec<f64> = Vec::new();
    for grp in &groups {
        for j in 0..h {
            let cy = origin.y + (j as f64 + 0.5) * cell;
            xs.clear();
            for r in grp {
                for s in r.windows(2) {
                    let (a, b) = (s[0], s[1]);
                    if (a.y > cy) != (b.y > cy) {
                        xs.push(a.x + (cy - a.y) * (b.x - a.x) / (b.y - a.y));
                    }
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for pair in xs.chunks(2) {
                if pair.len() < 2 {
                    break;
                }
                // cells whose center lies between the two crossings
                let i0 = ((pair[0] - origin.x) / cell - 0.5).ceil().max(0.0) as usize;
                let i1 = ((pair[1] - origin.x) / cell - 0.5).floor();
                if i1 < 0.0 {
                    continue;
                }
                for i in i0..=(i1 as usize).min(w.saturating_sub(1)) {
                    inside[j * w + i] = true;
                }
            }
        }
    }
    (edge, inside)
}

/// One way to place a part: rotated / mirrored about its middle, rasterized.
struct Variant {
    angle: f64,
    mirrored: bool,
    /// part outline → variant: mirror and rotate about the part's middle
    local: Xform,
    /// bottom-left corner of the variant's cells, in variant space
    origin: P2,
    raw: Footprint,
    grown: Footprint,
}

struct Part {
    shape: usize,
    copy: u32,
    variants: std::rc::Rc<Vec<Variant>>,
    area_cells: usize,
}

/// Every allowed rotation / mirroring of one part. None if stopped part-way.
fn variants(lines: &[Vec<P2>], set: &NestSettings, cell: f64, grow: usize, halted: &dyn Fn() -> bool) -> Option<Vec<Variant>> {
    // very detailed outlines (traced pictures) are simplified first; the cells are grown by the same amount,
    // so they still cover the real outline
    let tol = cell * 0.4;
    let lines: Vec<Vec<P2>> = lines
        .iter()
        .map(|l| {
            let closed = is_closed(l);
            let mut s = simplify(l, tol);
            if closed && s.first() != s.last() {
                s.push(s[0]);
            }
            s
        })
        .collect();
    let mut bb = BBox::EMPTY;
    for l in &lines {
        for p in l {
            bb.add(*p);
        }
    }
    let c0 = bb.center();
    let mut out = Vec::new();
    for mirrored in if set.mirror { vec![false, true] } else { vec![false] } {
        for angle in set.angles() {
            if halted() {
                return None;
            }
            let local = Xform::rotate(angle.to_radians()).then_after(Xform::scale(if mirrored { -1.0 } else { 1.0 }, 1.0)).then_after(Xform::translate(-c0.x, -c0.y));
            let t: Vec<Vec<P2>> = lines.iter().map(|l| l.iter().map(|p| local.apply(*p)).collect()).collect();
            let mut b = BBox::EMPTY;
            for l in &t {
                for p in l {
                    b.add(*p);
                }
            }
            let origin = p2(b.min.x - tol, b.min.y - tol);
            let w = ((b.max.x + tol - origin.x) / cell).floor() as usize + 1;
            let h = ((b.max.y + tol - origin.y) / cell).floor() as usize + 1;
            let (edge, inside) = rasterize(&t, set.in_holes, cell, origin, w, h, tol);
            let mut raw = Footprint::from_cells(w, h, &|x, y| edge[y * w + x] || inside[y * w + x]);
            raw.area_cells = inside.iter().zip(&edge).filter(|(i, e)| **i || **e).count();
            let grown = raw.dilate(grow);
            out.push(Variant { angle, mirrored, local, origin, raw, grown });
        }
    }
    Some(out)
}

fn fits(g: &Grid, f: &Footprint, gx: usize, gy: usize) -> bool {
    let (wi, s) = (gx / 64, gx % 64);
    for (r, row) in f.rows.iter().enumerate() {
        let base = (gy + r) * g.words;
        for (k, &bits) in row.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            let i = wi + k;
            if i < g.words && g.bits[base + i] & (bits << s) != 0 {
                return false;
            }
            if s > 0 && i + 1 < g.words && g.bits[base + i + 1] & (bits >> (64 - s)) != 0 {
                return false;
            }
            if s > 0 && i + 1 >= g.words && bits >> (64 - s) != 0 {
                return false;
            }
        }
    }
    true
}

/// Block the footprint's cells (without recounting the free stretches: call `refresh` after).
fn mark_cells(g: &mut Grid, f: &Footprint, gx: i64, gy: i64) {
    for y in 0..f.h {
        let yy = gy + y as i64;
        if yy < 0 || yy >= g.h as i64 {
            continue;
        }
        for x in 0..f.w {
            let xx = gx + x as i64;
            if xx >= 0 && (xx as usize) < g.w && f.cell(x, y) {
                g.set(xx as usize, yy as usize, true);
            }
        }
    }
}

fn mark(g: &mut Grid, f: &Footprint, gx: i64, gy: i64) {
    mark_cells(g, f, gx, gy);
    let y0 = gy.max(0) as usize;
    g.refresh(y0, (gy + f.h as i64).max(0) as usize);
}

struct Halted;

/// The lowest, then leftmost, place where any variant fits: (variant, gx, gy). Checks `halted` every row.
fn best_spot(g: &Grid, vs: &[Variant], halted: &dyn Fn() -> bool) -> Result<Option<(usize, usize, usize)>, Halted> {
    let mut best: Option<(usize, usize, usize, usize)> = None; // (top, gx, variant, gy)
    for (vi, v) in vs.iter().enumerate() {
        let f = &v.raw;
        if f.w > g.w || f.h > g.h {
            continue;
        }
        let (pr, pa, plen) = f.pivot;
        let xmax = pa + (g.w - f.w);
        'rows: for gy in 0..=g.h - f.h {
            if let Some(b) = best {
                if gy + f.h > b.0 {
                    break 'rows;
                }
            }
            if halted() {
                return Err(Halted);
            }
            let row = gy + pr;
            if (g.row_max[row] as usize) < plen {
                continue;
            }
            // walk the pivot row's free stretches; only those long enough can hold the part
            let mut x = pa;
            while x <= xmax {
                let r = g.run[row * g.w + x] as usize;
                if r >= plen {
                    let gx = x - pa;
                    if fits(g, f, gx, gy) {
                        let top = gy + f.h;
                        if best.map(|b| (top, gx) < (b.0, b.1)).unwrap_or(true) {
                            best = Some((top, gx, vi, gy));
                        }
                        break 'rows;
                    }
                    x += 1;
                } else {
                    x += r + 1;
                }
            }
        }
    }
    Ok(best.map(|b| (b.2, b.1, b.3)))
}

/// What to nest, gathered from the document (so the search can run on another thread).
pub struct Job {
    /// The shapes of each part, and their closed or open outline lines in world space.
    pub parts: Vec<(Vec<usize>, Vec<Vec<P2>>)>,
    pub sheet: Vec<Vec<P2>>,
    /// Outlines of what already lies on the sheet and stays there.
    pub taken: Vec<Vec<Vec<P2>>>,
    /// The most sheets it may take.
    pub max_sheets: usize,
    /// Parts gather at this side of the sheet, along x and y: +1 the low side, −1 the high side.
    pub near: (f64, f64),
    pub settings: NestSettings,
}

/// Gather the parts (the selection, minus the sheet shape) and the sheet outline.
#[cfg(test)]
pub fn prepare(doc: &Document, sel: &[usize], bed_w: f64, bed_h: f64, settings: &NestSettings) -> Result<Job, String> {
    prepare_on(doc, sel, BBox { min: P2::default(), max: p2(bed_w, bed_h) }, [0, 0], settings)
}

/// The same, on a sheet lying anywhere (the selected artboard). `home` is the laser's home corner, as in
/// `Device::origin`: the parts gather there, so what's left of the sheet is one large piece.
pub fn prepare_on(doc: &Document, sel: &[usize], bed: BBox, home: [u8; 2], settings: &NestSettings) -> Result<Job, String> {
    let mut sel: Vec<usize> = sel.iter().copied().filter(|i| *i < doc.shapes.len()).collect();
    let mut on = None;
    let sheet = match settings.sheet {
        SheetChoice::WorkArea => vec![vec![bed.min, p2(bed.max.x, bed.min.y), bed.max, p2(bed.min.x, bed.max.y), bed.min]],
        SheetChoice::LastSelected => {
            let last = sel.pop().ok_or("Select the parts, then the sheet shape last.")?;
            on = Some(last);
            let s: &Shape = &doc.shapes[last];
            let rings: Vec<Vec<P2>> = s.world_outline(0.1).into_iter().filter(|l| is_closed(l)).collect();
            if rings.is_empty() {
                return Err("The last selected shape isn't closed, so it can't be the sheet.".into());
            }
            rings
        }
    };
    let parts = gather(doc, &sel, settings.together);
    if parts.is_empty() {
        return Err("Select the shapes to nest first.".into());
    }
    let area = BBox::from_points(sheet.iter().flatten());
    let burns = |s: &Shape| doc.cuts.iter().find(|c| c.index == s.layer).is_none_or(|c| c.output);
    let taken = (0..doc.shapes.len())
        .filter(|i| Some(*i) != on && !sel.contains(i) && burns(&doc.shapes[*i]) && doc.shapes[*i].bbox().intersects(&area))
        .map(|i| doc.shapes[i].world_outline(0.2))
        .filter(|l| {
            // a rectangle drawn around the whole sheet isn't something lying on it
            let b = BBox::from_points(l.iter().flatten());
            l.iter().any(|x| x.len() >= 2) && b.width() * b.height() < 0.8 * area.width() * area.height()
        })
        .collect();
    let max_sheets = if settings.more_sheets && !settings.fill && settings.sheet == SheetChoice::WorkArea { MAX_SHEETS } else { 1 };
    let near = |k: u8| if k == 2 { -1.0 } else { 1.0 };
    Ok(Job { parts, sheet, taken, max_sheets, near: (near(home[0]), near(home[1])), settings: settings.clone() })
}

/// Take apart the selected shapes that are made of separate pieces, so each piece can be nested by itself. Holes and
/// lines inside an outline stay with it, and so do open lines that touch. A filled drawing (engraving) stays whole,
/// except for what lies on different panels when it goes `together` with them. Returns the new selection and how many
/// shapes were taken apart.
pub fn take_apart(doc: &mut Document, sel: &[usize], together: bool) -> (Vec<usize>, usize) {
    // pieces of one path, as lists of the numbers of its outlines
    const MOST: usize = 3000;
    let tied = |doc: &Document, id: u64| doc.offsets.iter().any(|o| o.source == id || o.result == id) || crate::relations::array_of(doc, id).is_some();
    let is_line = |doc: &Document, s: &Shape| doc.cuts.iter().find(|c| c.index == s.layer).is_none_or(|c| c.mode == crate::model::CutMode::Line);
    let mut count = 0;
    let mut sel = sel.to_vec();
    for line in [true, false] {
        // where engraving can lie: the outlines there are by now
        let hosts: Vec<(usize, Vec<P2>, BBox)> = if line || !together {
            Vec::new()
        } else {
            sel.iter().filter(|i| is_line(doc, &doc.shapes[**i])).flat_map(|&i| doc.shapes[i].world_outline(0.1).into_iter().filter(|l| is_closed(l)).map(move |l| (i, l))).map(|(i, l)| {
                let b = BBox::from_points(&l);
                (i, l, b)
            }).collect()
        };
        let mut todo = sel.clone();
        todo.sort_unstable();
        for i in todo.into_iter().rev() {
            let s = &doc.shapes[i];
            let ShapeKind::Path(pd) = &s.kind else { continue };
            if is_line(doc, s) != line || s.locked || tied(doc, s.id) || (!line && hosts.is_empty()) {
                continue;
            }
            let comps = pd.components();
            if comps.len() < 2 || comps.len() > MOST {
                continue;
            }
            let outs: Vec<(Vec<Vec<P2>>, BBox, bool)> = comps
                .iter()
                .map(|c| {
                    let l = Shape::new(ShapeKind::Path(c.clone()), s.xform, s.layer).world_outline(0.1);
                    let b = BBox::from_points(l.iter().flatten());
                    let closed = l.iter().any(|l| is_closed(l));
                    (l, b, closed)
                })
                .collect();
            let inside = |a: usize, ring: &[P2], b: &BBox| b.contains_box(&outs[a].1) && outs[a].0.iter().flatten().all(|p| point_in_rings(*p, std::slice::from_ref(&ring.to_vec())));
            let mut of: Vec<usize> = (0..comps.len()).collect();
            if line {
                fn root(of: &[usize], mut a: usize) -> usize {
                    while of[a] != a {
                        a = of[a];
                    }
                    a
                }
                for a in 0..comps.len() {
                    for b in 0..comps.len() {
                        if a == b || root(&of, a) == root(&of, b) || !outs[a].1.expand(0.1).intersects(&outs[b].1) {
                            continue;
                        }
                        let within = outs[b].2 && outs[b].0.iter().filter(|r| is_closed(r)).any(|r| inside(a, r, &outs[b].1));
                        let touch = !outs[a].2 && crate::distance::gap(&outs[a].0, &outs[b].0, crate::distance::From::Edges, crate::distance::Along::Straight, None).is_some_and(|g| g.size <= 0.1);
                        if within || touch {
                            let (ra, rb) = (root(&of, a), root(&of, b));
                            of[ra] = rb;
                        }
                    }
                }
                of = (0..comps.len()).map(|a| root(&of, a)).collect();
            } else {
                // by the panel they lie on; what lies on none stays one drawing
                of = (0..comps.len()).map(|a| hosts.iter().find(|h| h.0 != i && inside(a, &h.1, &h.2)).map(|h| h.0 + 1).unwrap_or(0)).collect();
            }
            let mut keys: Vec<usize> = Vec::new();
            of.iter().for_each(|k| {
                if !keys.contains(k) {
                    keys.push(*k);
                }
            });
            if keys.len() < 2 {
                continue;
            }
            // tabs and start points go with the piece they're on
            let near = |p: &P2| {
                let q = s.xform.apply(*p);
                (0..comps.len()).min_by(|a, b| {
                    let d = |k: usize| outs[k].0.iter().filter(|l| l.len() > 1).map(|l| crate::toolpath::project(l, q).1).fold(f64::MAX, f64::min);
                    d(*a).total_cmp(&d(*b))
                })
            };
            let own = |list: &[P2], k: usize| list.iter().filter(|p| near(p).is_some_and(|c| of[c] == k)).copied().collect::<Vec<P2>>();
            let made: Vec<Shape> = keys
                .iter()
                .map(|k| {
                    let mut path = crate::model::PathData::default();
                    for c in (0..comps.len()).filter(|c| of[*c] == *k) {
                        let base = path.verts.len();
                        path.verts.extend(comps[c].verts.iter().cloned());
                        path.prims.extend(comps[c].prims.iter().map(|p| crate::model::Prim { a: p.a + base, b: p.b + base, ..p.clone() }));
                    }
                    let mut n = Shape { kind: ShapeKind::Path(path), tabs: own(&s.tabs, *k), starts: own(&s.starts, *k), ..s.clone() };
                    n.renew_ids();
                    n
                })
                .collect();
            count += 1;
            let n = made.len();
            doc.shapes.splice(i..=i, made);
            let mut new: Vec<usize> = Vec::new();
            for &k in &sel {
                match k.cmp(&i) {
                    std::cmp::Ordering::Less => new.push(k),
                    std::cmp::Ordering::Equal => new.extend(i..i + n),
                    std::cmp::Ordering::Greater => new.push(k + n - 1),
                }
            }
            sel = new;
        }
    }
    (sel, count)
}

/// The most artboards one nest fills.
pub const MAX_SHEETS: usize = 100;

/// The shapes as parts. With `together`, what lies wholly inside another shape goes along with it: the holes and
/// the engraving of a panel stay where they are on the panel.
pub fn gather(doc: &Document, sel: &[usize], together: bool) -> Vec<(Vec<usize>, Vec<Vec<P2>>)> {
    let all: Vec<(usize, Vec<Vec<P2>>, BBox)> = sel
        .iter()
        .map(|&i| (i, doc.shapes[i].world_outline(0.1)))
        .filter(|(_, l)| l.iter().any(|x| x.len() >= 2))
        .map(|(i, l)| {
            let b = BBox::from_points(l.iter().flatten());
            (i, l, b)
        })
        .collect();
    let mut by_size: Vec<usize> = (0..all.len()).collect();
    let size = |k: usize| all[k].2.width() * all[k].2.height();
    by_size.sort_by(|a, b| size(*b).total_cmp(&size(*a)));
    // the largest shape each one lies in
    let mut host: Vec<usize> = (0..all.len()).collect();
    if together {
        for (n, &k) in by_size.iter().enumerate() {
            let inside = |h: usize| {
                all[h].2.contains_box(&all[k].2) && all[h].1.iter().filter(|r| is_closed(r)).any(|r| all[k].1.iter().flatten().all(|p| point_in_rings(*p, std::slice::from_ref(r))))
            };
            if let Some(&h) = by_size[..n].iter().filter(|h| host[**h] == **h).find(|h| inside(**h)) {
                host[k] = h;
            }
        }
    }
    let mut parts: Vec<(Vec<usize>, Vec<Vec<P2>>)> = Vec::new();
    for k in (0..all.len()).filter(|k| host[*k] == *k) {
        let mut shapes = vec![all[k].0];
        let mut lines = all[k].1.clone();
        for m in (0..all.len()).filter(|m| *m != k && host[*m] == k) {
            shapes.push(all[m].0);
            lines.extend(all[m].1.iter().cloned());
        }
        parts.push((shapes, lines));
    }
    parts
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

const FILL_LIMIT: usize = 2000;

/// A layout being built: the grid so far and what's on it.
#[derive(Clone)]
struct Attempt {
    g: Grid,
    placed: Vec<Placement>,
    area: usize,
    top: usize,
    /// next part in `order`
    next: usize,
    /// filling: which copy number, which part next, and whether this round placed any
    fill_copy: u32,
    fill_k: usize,
    fill_any: bool,
}

/// The nest, worked out a step at a time so it can be stopped at any moment, and so the browser can run it a
/// slice per frame without freezing the page.
pub struct Nester {
    set: NestSettings,
    job_parts: Vec<(Vec<usize>, Vec<Vec<P2>>)>,
    cell: f64,
    origin: P2,
    grow: usize,
    usable: usize,
    sheet: Option<Grid>,
    by_shape: Vec<(usize, std::rc::Rc<Vec<Variant>>, usize)>,
    parts: Vec<Part>,
    order: Vec<usize>,
    rng: Rng,
    attempts: usize,
    cur: Option<Attempt>,
    /// (placed, area cells, top, list)
    best: Option<(usize, usize, usize, Vec<Placement>)>,
    start: f64,
    done: bool,
    partial: bool,
}

/// How far a nest has got.
#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    /// Still turning the parts into cells (0..1000), or None once placing has begun.
    pub preparing: Option<u32>,
    /// Parts placed in the layout being tried, out of the parts to place (0..1000).
    pub placed: u32,
    /// The sheet being filled (1, 2, …), when there can be more than one.
    pub sheet: u32,
}

impl Nester {
    pub fn new(job: &Job) -> Nester {
        let set = job.settings.clone();
        let mut sb = BBox::EMPTY;
        for l in &job.sheet {
            for p in l {
                sb.add(*p);
            }
        }
        let target_cells = if set.fine { 800_000.0 } else { 200_000.0 };
        let cell = ((sb.width() * sb.height()) / target_cells).sqrt().max(0.1);
        let (gw, gh) = ((sb.width() / cell).floor() as usize, (sb.height() / cell).floor() as usize);
        let mut n = Nester {
            grow: (set.spacing.max(0.0) / cell).ceil() as usize,
            set,
            job_parts: job.parts.clone(),
            cell,
            origin: sb.min,
            usable: 0,
            sheet: None,
            by_shape: Vec::new(),
            parts: Vec::new(),
            order: Vec::new(),
            rng: Rng(0x9E37_79B9_7F4A_7C15),
            attempts: 0,
            cur: None,
            best: None,
            start: now_secs(),
            done: false,
            partial: false,
        };
        if gw == 0 || gh == 0 || sb.is_empty() {
            n.done = true;
            return n;
        }
        // usable sheet cells: wholly inside the sheet, then pulled in by the margin
        let (edge, inside) = rasterize(&job.sheet, true, cell, sb.min, gw, gh, 0.0);
        let mut sheet = Grid::new(gw, gh, false);
        for y in 0..gh {
            for x in 0..gw {
                let ok = inside[y * gw + x] && !edge[y * gw + x];
                sheet.set(x, y, !ok);
                n.usable += inside[y * gw + x] as usize;
            }
        }
        let m = (n.set.margin.max(0.0) / cell).ceil() as usize;
        if m > 0 {
            let blocked: Vec<(usize, usize)> = (0..gh).flat_map(|y| (0..gw).map(move |x| (x, y))).filter(|&(x, y)| sheet.get(x, y)).collect();
            let fp = Footprint::from_cells(1, 1, &|_, _| true).dilate(m);
            for (x, y) in blocked {
                mark_cells(&mut sheet, &fp, x as i64 - m as i64, y as i64 - m as i64);
            }
        }
        // what lies on it already
        for t in &job.taken {
            let (edge, inside) = rasterize(t, false, cell, sb.min, gw, gh, n.set.spacing.max(0.0));
            for y in 0..gh {
                for x in 0..gw {
                    if edge[y * gw + x] || inside[y * gw + x] {
                        sheet.set(x, y, true);
                    }
                }
            }
        }
        sheet.refresh(0, gh);
        n.sheet = Some(sheet);
        n
    }

    pub fn progress(&self) -> Progress {
        let total = self.job_parts.len().max(1);
        if self.by_shape.len() < self.job_parts.len() && !self.done {
            return Progress { preparing: Some((self.by_shape.len() * 1000 / total) as u32), placed: 0, sheet: 1 };
        }
        let placed = self.cur.as_ref().map(|a| a.placed.len()).unwrap_or(0);
        let want = if self.set.fill { placed.max(1) } else { self.parts.len().max(1) };
        Progress { preparing: None, placed: (placed.min(want) * 1000 / want) as u32, sheet: 1 }
    }

    fn new_attempt(&self) -> Attempt {
        Attempt { g: self.sheet.clone().unwrap(), placed: Vec::new(), area: 0, top: 0, next: 0, fill_copy: self.set.copies.max(1), fill_k: 0, fill_any: false }
    }

    /// Place one part on the attempt's grid (or not, when it doesn't fit).
    fn place(&self, a: &mut Attempt, shape: usize, copy: u32, vs: &[Variant], halted: &dyn Fn() -> bool) -> Result<bool, Halted> {
        let Some((vi, gx, gy)) = best_spot(&a.g, vs, halted)? else { return Ok(false) };
        let v = &vs[vi];
        mark(&mut a.g, &v.grown, gx as i64 - self.grow as i64, gy as i64 - self.grow as i64);
        let t = p2(self.origin.x + gx as f64 * self.cell - v.origin.x, self.origin.y + gy as f64 * self.cell - v.origin.y);
        a.placed.push(Placement { part: shape, copy, sheet: 0, delta: Xform::translate(t.x, t.y).then_after(v.local), angle: v.angle, mirrored: v.mirrored });
        a.area += v.raw.area_cells;
        a.top = a.top.max(gy + v.raw.h);
        Ok(true)
    }

    fn keep(&mut self, a: Attempt) {
        let score = (a.placed.len(), a.area, usize::MAX - a.top);
        if self.best.as_ref().map(|b| score > (b.0, b.1, usize::MAX - b.2)).unwrap_or(true) {
            self.best = Some((a.placed.len(), a.area, a.top, a.placed));
        }
    }

    /// Stopped or out of time: keep the best finished layout, or else the one being built.
    fn finish(&mut self) {
        if let Some(a) = self.cur.take() {
            if self.best.is_none() {
                self.partial = true;
                self.keep(a);
            }
        }
        self.done = true;
    }

    /// Work until `slice_end` (seconds, as `now_secs`), Stop or the time limit. True when finished.
    pub fn step(&mut self, stop: &AtomicBool, slice_end: f64) -> bool {
        let deadline = self.start + self.set.time_limit.max(0.1);
        let halted = || stop.load(Ordering::Relaxed) || now_secs() >= deadline;
        while !self.done {
            if halted() {
                self.finish();
                break;
            }
            // 1. turn each part into cells, one part per step
            if self.by_shape.len() < self.job_parts.len() {
                let shape = self.by_shape.len();
                let lines = &self.job_parts[shape].1;
                let Some(vs) = variants(lines, &self.set, self.cell, self.grow, &halted) else {
                    self.finish();
                    break;
                };
                let vs = std::rc::Rc::new(vs);
                let area = vs.first().map(|v| v.raw.area_cells).unwrap_or(0);
                self.by_shape.push((shape, vs.clone(), area));
                for copy in 0..self.set.copies.max(1) {
                    self.parts.push(Part { shape, copy, variants: vs.clone(), area_cells: area });
                }
                if self.by_shape.len() == self.job_parts.len() {
                    self.order = (0..self.parts.len()).collect();
                    self.order.sort_by_key(|&i| std::cmp::Reverse(self.parts[i].area_cells));
                    self.cur = Some(self.new_attempt());
                }
            } else {
                // 2. place the next part of the current layout
                let mut a = self.cur.take().unwrap_or_else(|| self.new_attempt());
                let res = if a.next < self.order.len() {
                    let p = &self.parts[self.order[a.next]];
                    a.next += 1;
                    self.place(&mut a, p.shape, p.copy, &p.variants, &halted).map(|_| false)
                } else if self.set.fill && a.placed.len() < FILL_LIMIT && !self.by_shape.is_empty() {
                    let (shape, vs, _) = &self.by_shape[a.fill_k];
                    let (shape, vs) = (*shape, vs.clone());
                    let copy = a.fill_copy;
                    let r = self.place(&mut a, shape, copy, &vs, &halted);
                    if let Ok(true) = r {
                        a.fill_any = true;
                    }
                    a.fill_k += 1;
                    let mut finished = false;
                    if a.fill_k == self.by_shape.len() {
                        a.fill_k = 0;
                        a.fill_copy += 1;
                        finished = !std::mem::take(&mut a.fill_any);
                    }
                    r.map(|_| finished)
                } else {
                    Ok(true)
                };
                match res {
                    Err(Halted) => {
                        self.cur = Some(a);
                        self.finish();
                        break;
                    }
                    Ok(false) => self.cur = Some(a),
                    Ok(true) => {
                        // a layout is finished: keep it if it's the best, then try another order
                        self.attempts += 1;
                        self.keep(a);
                        if self.parts.len() <= 1 && !self.set.fill {
                            self.done = true;
                            break;
                        }
                        self.rng.shuffle(&mut self.order);
                        // keep big parts early most of the time
                        if self.attempts % 2 == 0 {
                            let parts = &self.parts;
                            let rng = &mut self.rng;
                            self.order.sort_by_cached_key(|&i| std::cmp::Reverse(parts[i].area_cells / 4 + (rng.next() % 3) as usize));
                        }
                        self.cur = Some(self.new_attempt());
                    }
                }
            }
            if now_secs() >= slice_end {
                break;
            }
        }
        self.done
    }

    pub fn result(&self) -> NestResult {
        let (n, area, placed) = self.best.as_ref().map(|b| (b.0, b.1, b.3.clone())).unwrap_or((0, 0, Vec::new()));
        let total = if self.set.fill { n } else { self.job_parts.len() * self.set.copies.max(1) as usize };
        NestResult {
            parts: self.job_parts.iter().map(|p| p.0.clone()).collect(),
            sheets: 1,
            not_placed: total.saturating_sub(n),
            used_area: area as f64 * self.cell * self.cell,
            sheet_area: self.usable as f64 * self.cell * self.cell,
            placed,
            partial: self.partial,
        }
    }
}

/// Run the nest to the end. `stop` ends it early (the best layout so far is kept); `progress` is told how
/// far it has got now and then.
pub fn run(job: &Job, stop: &AtomicBool, progress: &dyn Fn(Progress)) -> NestResult {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(r) = crate::nestsolve::run(job, stop, progress) {
        return r;
    }
    run_grid(job, stop, progress)
}

/// The older way, on one sheet.
pub fn run_grid(job: &Job, stop: &AtomicBool, progress: &dyn Fn(Progress)) -> NestResult {
    let mut n = Nester::new(job);
    while !n.step(stop, now_secs() + 0.05) {
        progress(n.progress());
    }
    n.result()
}

pub fn now_secs() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() / 1000.0
    }
}

/// The artboards for sheets 1, 2, 3… of a result (sheet 0 is the selected one): empty ones of the same size and
/// with the same settings that come after it, then new ones. Returns where each one lies, and the artboards as they
/// will be.
pub fn boards_for(doc: &Document, sheets: usize) -> (Vec<usize>, Vec<crate::boards::Artboard>) {
    // only the artboards: nothing here looks at the shapes any more
    let mut d = Document { boards: doc.boards.clone(), board: doc.board, ..Document::default() };
    let Some(b) = doc.active().cloned() else { return (vec![0; sheets.max(1)], Vec::new()) };
    let mut busy = vec![false; doc.boards.len()];
    for s in &doc.shapes {
        if let Some(i) = doc.board_of(&s.bbox()) {
            busy[i] = true;
        }
    }
    let own = b.own.as_ref().map(|_| doc.cuts.clone());
    let free: Vec<usize> = (doc.board + 1..doc.boards.len())
        .filter(|i| {
            let o = &doc.boards[*i];
            !busy[*i] && !o.done && o.own.is_none() && own.is_none() && (o.w - b.w).abs() < 0.01 && (o.h - b.h).abs() < 0.01
        })
        .collect();
    let mut out = vec![doc.board];
    for k in 1..sheets {
        out.push(match free.get(k - 1) {
            Some(i) => *i,
            None => {
                let n = d.add_board(Some(&b.name), b.w, b.h, b.fits_bed);
                d.boards[n].own = own.clone();
                n
            }
        });
    }
    (out, d.boards)
}

/// Apply a result to the document: moves the shapes, and adds the copies and artboards. (The caller saves an undo
/// step first.)
pub fn apply(doc: &mut Document, r: &NestResult) -> Vec<usize> {
    let (sheets, boards) = boards_for(doc, r.sheets);
    let first = doc.active().map(|b| b.at).unwrap_or_default();
    if !boards.is_empty() {
        doc.boards = boards;
    }
    let mut new_sel = Vec::new();
    let originals: Vec<Shape> = doc.shapes.clone();
    for p in &r.placed {
        let to = sheets.get(p.sheet).and_then(|i| doc.boards.get(*i)).map(|b| b.at - first).unwrap_or_default();
        let delta = Xform::translate(to.x, to.y).then_after(p.delta);
        for &i in r.parts.get(p.part).into_iter().flatten().filter(|i| **i < originals.len()) {
            if p.copy == 0 {
                doc.shapes[i].xform = delta.then_after(originals[i].xform);
                new_sel.push(i);
            } else {
                let mut s = originals[i].clone();
                s.renew_ids();
                s.xform = delta.then_after(originals[i].xform);
                doc.shapes.push(s);
                new_sel.push(doc.shapes.len() - 1);
            }
        }
    }
    new_sel
}

/// Run on a background thread (desktop); the browser works a slice of each frame (`tick`).
pub mod running {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    pub struct Running {
        pub progress: Arc<Mutex<Progress>>,
        pub stop: Arc<AtomicBool>,
        pub result: Arc<Mutex<Option<NestResult>>>,
        /// The document revision it was started for.
        pub rev: u64,
        #[cfg(target_arch = "wasm32")]
        nester: std::rc::Rc<std::cell::RefCell<Nester>>,
    }

    impl Running {
        pub fn progress(&self) -> Progress {
            self.progress.lock().map(|p| *p).unwrap_or_default()
        }
        /// Is Stop pressed but the nest not finished yet?
        pub fn stopping(&self) -> bool {
            self.stop.load(Ordering::Relaxed)
        }
        /// The browser: work for a few milliseconds each frame, so the page stays responsive. (Desktop: nothing
        /// to do, the work runs on its own thread.)
        pub fn tick(&self) {
            #[cfg(target_arch = "wasm32")]
            {
                let mut n = self.nester.borrow_mut();
                if n.step(&self.stop, now_secs() + 0.03) {
                    *self.result.lock().unwrap() = Some(n.result());
                } else {
                    *self.progress.lock().unwrap() = n.progress();
                }
            }
        }
    }

    pub fn start(job: Job, rev: u64) -> Running {
        let progress = Arc::new(Mutex::new(Progress::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let result = Arc::new(Mutex::new(None));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (p, s, r) = (progress.clone(), stop.clone(), result.clone());
            std::thread::spawn(move || {
                let res = run(&job, &s, &|v| *p.lock().unwrap() = v);
                *r.lock().unwrap() = Some(res);
            });
            Running { progress, stop, result, rev }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let nester = std::rc::Rc::new(std::cell::RefCell::new(Nester::new(&job)));
            Running { progress, stop, result, rev, nester }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CutSetting, ShapeKind};

    fn rect(doc: &mut Document, w: f64, h: f64, x: f64, y: f64) {
        doc.shapes.push(Shape::new(ShapeKind::Rect { w, h, cr: 0.0 }, Xform::translate(x, y), 0));
    }

    fn seg_dist(a: P2, b: P2, c: P2, d: P2) -> f64 {
        if segments_cross(a, b, c, d) {
            return 0.0;
        }
        let pt = |p: P2, a: P2, b: P2| {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let l = dx * dx + dy * dy;
            let t = if l > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
            p.dist(p2(a.x + t * dx, a.y + t * dy))
        };
        pt(a, c, d).min(pt(b, c, d)).min(pt(c, a, b)).min(pt(d, a, b))
    }

    fn segments_cross(a: P2, b: P2, c: P2, d: P2) -> bool {
        let o = |p: P2, q: P2, r: P2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
        let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
        d1 * d2 < 0.0 && d3 * d4 < 0.0
    }

    /// Smallest gap between two sets of outlines (0 if they cross or one is inside the other).
    fn gap(a: &[Vec<P2>], b: &[Vec<P2>]) -> f64 {
        let closed_a: Vec<Vec<P2>> = a.iter().filter(|l| is_closed(l)).cloned().collect();
        let closed_b: Vec<Vec<P2>> = b.iter().filter(|l| is_closed(l)).cloned().collect();
        if b.iter().flatten().any(|p| point_in_rings(*p, &closed_a)) || a.iter().flatten().any(|p| point_in_rings(*p, &closed_b)) {
            return 0.0;
        }
        let mut m = f64::MAX;
        for la in a {
            for sa in la.windows(2) {
                for lb in b {
                    for sb in lb.windows(2) {
                        m = m.min(seg_dist(sa[0], sa[1], sb[0], sb[1]));
                    }
                }
            }
        }
        m
    }

    fn check(doc: &Document, set: &NestSettings, sheet: &[Vec<P2>], moved: &[usize]) {
        let outs: Vec<Vec<Vec<P2>>> = moved.iter().map(|&i| doc.shapes[i].world_outline(0.1)).collect();
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let g = gap(&outs[i], &outs[j]);
                assert!(g >= set.spacing - 0.02, "parts {i} and {j} are {g:.3} mm apart (spacing {})", set.spacing);
            }
            // inside the sheet, at least the margin from its edge
            for p in outs[i].iter().flatten() {
                let off = sheet.iter().flat_map(|r| r.windows(2)).map(|e| dist_to_segment(*p, e[0], e[1])).fold(f64::MAX, f64::min);
                assert!(point_in_rings(*p, sheet) || off < 0.02, "a part sticks out of the sheet at {p:?}");
            }
            let edge: Vec<Vec<P2>> = sheet.to_vec();
            let m = outs[i].iter().flat_map(|l| l.windows(2)).flat_map(|s| edge.iter().flat_map(|e| e.windows(2)).map(move |t| seg_dist(s[0], s[1], t[0], t[1]))).fold(f64::MAX, f64::min);
            assert!(m >= set.margin - 0.02, "part {i} is {m:.3} mm from the sheet edge");
        }
    }

    /// Many detailed parts, every 15° with mirroring, Fine, fill the sheet: far more work than fits in the
    /// time, so it must stop on time (or on Stop) and still give a valid layout.
    fn slow_job() -> (Document, NestSettings, Job) {
        let mut doc = Document::default();
        for i in 0..40 {
            let kind = if i % 2 == 0 { ShapeKind::Ellipse { rx: 9.0 + (i % 5) as f64, ry: 4.0 + (i % 3) as f64 } } else { ShapeKind::Polygon { n: 7 + i % 5, rx: 8.0, ry: 6.0 } };
            doc.shapes.push(Shape::new(kind, Xform::translate(600.0 + i as f64, 600.0), 0));
        }
        let set = NestSettings { spacing: 1.0, margin: 1.0, rotations: Rotations::Every, step: 15.0, mirror: true, fine: true, fill: true, time_limit: 1.0, together: false, ..Default::default() };
        let sel: Vec<usize> = (0..doc.shapes.len()).collect();
        let job = prepare(&doc, &sel, 400.0, 400.0, &set).unwrap();
        (doc, set, job)
    }

    fn valid(doc: &Document, set: &NestSettings, job: &Job, r: &NestResult) {
        assert!(!r.placed.is_empty(), "something was placed");
        // check the first few parts exactly (all of them would take too long here)
        let mut d2 = doc.clone();
        let moved = apply(&mut d2, &NestResult { parts: r.parts.clone(), placed: r.placed.iter().take(12).cloned().collect(), sheets: 1, ..Default::default() });
        check(&d2, set, &job.sheet, &moved);
        for p in &r.placed {
            assert!((p.angle / 15.0).fract().abs() < 1e-9);
        }
    }

    #[test]
    fn a_slow_nest_stops_at_the_time_limit() {
        let (doc, set, job) = slow_job();
        let t = std::time::Instant::now();
        let r = run(&job, &AtomicBool::new(false), &|_| {});
        let took = t.elapsed().as_secs_f64();
        assert!(r.placed.len() >= 10, "only {} placed in {took:.2} s", r.placed.len());
        assert!(took < set.time_limit + 0.5, "took {took:.2} s with a {} s limit", set.time_limit);
        valid(&doc, &set, &job, &r);
    }

    #[test]
    fn a_slow_nest_stops_when_stop_is_pressed() {
        let (doc, mut set, _) = slow_job();
        set.time_limit = 600.0;
        let sel: Vec<usize> = (0..doc.shapes.len()).collect();
        let job = prepare(&doc, &sel, 400.0, 400.0, &set).unwrap();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let presser = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(800));
            s2.store(true, Ordering::Relaxed);
            std::time::Instant::now()
        });
        let r = run(&job, &stop, &|_| {});
        let ended = std::time::Instant::now();
        let pressed = presser.join().unwrap();
        let after = ended.saturating_duration_since(pressed).as_secs_f64();
        assert!(after < 0.5, "kept going {after:.2} s after Stop");
        valid(&doc, &set, &job, &r);
    }

    #[test]
    fn rectangles_fill_the_work_area_without_overlap() {
        let mut doc = Document::default();
        for i in 0..12 {
            rect(&mut doc, 40.0, 20.0, 300.0 + i as f64 * 3.0, 300.0);
        }
        let set = NestSettings { spacing: 1.0, margin: 2.0, time_limit: 0.5, ..Default::default() };
        let sel: Vec<usize> = (0..12).collect();
        let job = prepare(&doc, &sel, 200.0, 100.0, &set).unwrap();
        let r = run(&job, &AtomicBool::new(false), &|_| {});
        assert_eq!(r.not_placed, 0, "all 12 fit on a 200 × 100 sheet");
        assert!(r.usage() >= 45.0, "usage {:.1}%", r.usage());
        let before: Vec<Xform> = doc.shapes.iter().map(|s| s.xform).collect();
        let mut d2 = doc.clone();
        let moved = apply(&mut d2, &r);
        check(&d2, &set, &job.sheet, &moved);
        // rotations are only the allowed ones
        for p in &r.placed {
            assert!([0.0, 90.0, 180.0, 270.0].contains(&p.angle));
        }
        // undo = the untouched original (apply works on a copy here; the app saves an undo step first)
        assert_eq!(doc.shapes.iter().map(|s| s.xform).collect::<Vec<_>>(), before);
    }

    #[test]
    fn odd_shapes_rotations_holes_and_a_custom_sheet() {
        let mut doc = Document::default();
        // the sheet: a 150 × 120 offcut with a 40 × 40 hole in the middle
        let outer = vec![p2(0.0, 0.0), p2(150.0, 0.0), p2(150.0, 120.0), p2(0.0, 120.0), p2(0.0, 0.0)];
        let hole = vec![p2(55.0, 40.0), p2(95.0, 40.0), p2(95.0, 80.0), p2(55.0, 80.0), p2(55.0, 40.0)];
        doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::from_polylines(&[outer.clone(), hole.clone()])), Xform::translate(400.0, 0.0), 0));
        // parts: triangles and an L shape
        for i in 0..6 {
            let tri = vec![p2(0.0, 0.0), p2(30.0, 0.0), p2(0.0, 25.0), p2(0.0, 0.0)];
            doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::polyline(&tri[..3], true)), Xform::translate(10.0 * i as f64, 200.0), 0));
        }
        let l = vec![p2(0.0, 0.0), p2(50.0, 0.0), p2(50.0, 10.0), p2(10.0, 10.0), p2(10.0, 40.0), p2(0.0, 40.0)];
        doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::polyline(&l, true)), Xform::translate(0.0, 300.0), 0));
        let mut sel: Vec<usize> = (1..doc.shapes.len()).collect();
        sel.push(0); // the sheet last
        let set = NestSettings { sheet: SheetChoice::LastSelected, spacing: 2.0, margin: 1.5, rotations: Rotations::Every, step: 45.0, time_limit: 0.5, ..Default::default() };
        let job = prepare(&doc, &sel, 0.0, 0.0, &set).unwrap();
        let r = run(&job, &AtomicBool::new(false), &|_| {});
        assert_eq!(r.not_placed, 0);
        let mut d2 = doc.clone();
        let moved = apply(&mut d2, &r);
        check(&d2, &set, &job.sheet, &moved);
        for p in &r.placed {
            assert!((p.angle / 45.0).fract().abs() < 1e-9, "angle {} isn't a 45° step", p.angle);
        }
        // the sheet itself didn't move
        assert_eq!(d2.shapes[0].xform, doc.shapes[0].xform);
    }

    #[test]
    fn copies_fill_and_nothing_fits() {
        let mut doc = Document::default();
        rect(&mut doc, 30.0, 30.0, 500.0, 500.0);
        let set = NestSettings { spacing: 0.0, margin: 0.0, rotations: Rotations::None, fill: true, time_limit: 0.0, ..Default::default() };
        let job = prepare(&doc, &[0], 100.0, 100.0, &set).unwrap();
        let r = run(&job, &AtomicBool::new(false), &|_| {});
        // a 30 mm square: 3 × 3 fit in 100 × 100 (the grid can cost a little, so at least 2 × 3)
        assert!(r.placed.len() >= 6 && r.placed.len() <= 9, "{} copies", r.placed.len());
        let mut d2 = doc.clone();
        let moved = apply(&mut d2, &r);
        assert_eq!(d2.shapes.len(), r.placed.len());
        check(&d2, &set, &job.sheet, &moved);
        // too big for the sheet: nothing placed, nothing moved
        let big = prepare(&doc, &[0], 20.0, 20.0, &NestSettings { time_limit: 0.0, ..Default::default() }).unwrap();
        let r = run(&big, &AtomicBool::new(false), &|_| {});
        assert!(r.placed.is_empty() && r.not_placed == 1);
        assert!(prepare(&doc, &[], 100.0, 100.0, &set).is_err());
    }

    fn boarded(doc: &mut Document, w: f64, h: f64, n: usize) {
        doc.boards.push(crate::boards::Artboard { fits_bed: false, ..crate::boards::Artboard::new("Panels", P2::default(), w, h) });
        for _ in 1..n {
            doc.add_board(None, w, h, false);
        }
    }

    #[test]
    fn what_does_not_fit_goes_on_more_artboards() {
        let mut doc = Document::default();
        boarded(&mut doc, 200.0, 100.0, 3);
        // the second artboard isn't empty: it stays as it is
        let at = doc.boards[1].at;
        rect(&mut doc, 30.0, 30.0, at.x + 50.0, at.y + 50.0);
        let kept = doc.shapes[0].xform;
        // 14 parts of which 4 fit on a sheet: four sheets
        for i in 0..14 {
            rect(&mut doc, 90.0, 45.0, 30.0 + i as f64, 20.0);
        }
        let set = NestSettings { spacing: 2.0, margin: 2.0, rotations: Rotations::Quarter, time_limit: 0.6, together: false, ..Default::default() };
        let sel: Vec<usize> = (1..15).collect();
        let job = prepare_on(&doc, &sel, doc.boards[0].rect(), [0, 0], &set).unwrap();
        let r = run(&job, &AtomicBool::new(false), &|_| {});
        assert_eq!((r.not_placed, r.sheets), (0, 4), "{} placed", r.placed.len());
        let (sheets, boards) = boards_for(&doc, r.sheets);
        assert_eq!(sheets, vec![0, 2, 3, 4], "the empty third artboard is used, then two new ones");
        assert_eq!(boards.len(), 5);
        let mut d2 = doc.clone();
        apply(&mut d2, &r);
        assert_eq!(d2.boards.len(), 5);
        assert!(d2.boards[3].name.starts_with("Panels"), "{}", d2.boards[3].name);
        assert_eq!(d2.shapes[0].xform, kept);
        let count: Vec<usize> = (0..5).map(|i| d2.on_board(i).len()).collect();
        assert_eq!(count, vec![4, 1, 4, 4, 2]);
        for i in [0, 2, 3, 4] {
            let b = d2.boards[i].rect();
            check(&d2, &set, &[vec![b.min, p2(b.max.x, b.min.y), b.max, p2(b.min.x, b.max.y), b.min]], &d2.on_board(i));
        }
        // the original is as it was, and with the setting off what doesn't fit stays put
        assert_eq!(doc.boards.len(), 3);
        let one = NestSettings { more_sheets: false, ..set };
        let r = run(&prepare_on(&doc, &sel, doc.boards[0].rect(), [0, 0], &one).unwrap(), &AtomicBool::new(false), &|_| {});
        assert_eq!((r.placed.len(), r.not_placed, r.sheets), (4, 10, 1));
    }

    #[test]
    fn an_artboard_with_its_own_settings_passes_them_on() {
        let mut doc = Document::default();
        boarded(&mut doc, 100.0, 100.0, 2);
        doc.cuts = vec![CutSetting::new(0)];
        doc.set_own(0, true);
        doc.cuts[0].speed = 7.0;
        for i in 0..2 {
            rect(&mut doc, 80.0, 80.0, 50.0 + i as f64, 50.0);
        }
        let set = NestSettings { time_limit: 0.2, together: false, ..Default::default() };
        let r = run(&prepare_on(&doc, &[0, 1], doc.boards[0].rect(), [0, 0], &set).unwrap(), &AtomicBool::new(false), &|_| {});
        apply(&mut doc, &r);
        // the empty second artboard has other settings (another material): a new one is made
        assert_eq!((r.sheets, doc.boards.len()), (2, 3));
        assert_eq!(doc.on_board(1).len(), 0);
        assert_eq!(doc.on_board(2).len(), 1);
        assert_eq!(doc.cuts_of(2)[0].speed, 7.0);
    }

    #[test]
    fn other_shapes_on_the_sheet_are_kept_clear() {
        let mut doc = Document::default();
        boarded(&mut doc, 200.0, 100.0, 1);
        rect(&mut doc, 60.0, 60.0, 70.0, 45.0);
        // a line around the whole sheet is no obstacle
        rect(&mut doc, 196.0, 96.0, 100.0, 50.0);
        for i in 0..8 {
            rect(&mut doc, 30.0, 25.0, 400.0 + 40.0 * i as f64, 50.0);
        }
        let set = NestSettings { spacing: 1.0, margin: 0.0, time_limit: 0.4, ..Default::default() };
        let sel: Vec<usize> = (2..10).collect();
        let r = run(&prepare_on(&doc, &sel, doc.boards[0].rect(), [2, 2], &set).unwrap(), &AtomicBool::new(false), &|_| {});
        assert_eq!((r.not_placed, r.sheets), (0, 1));
        apply(&mut doc, &r);
        let all: Vec<usize> = std::iter::once(0).chain(2..10).collect();
        check(&doc, &set, &[vec![p2(0.0, 0.0), p2(200.0, 0.0), p2(200.0, 100.0), p2(0.0, 100.0), p2(0.0, 0.0)]], &all);
    }

    #[test]
    fn holes_and_engraving_go_along_with_their_panel() {
        let mut doc = Document::default();
        boarded(&mut doc, 300.0, 200.0, 1);
        // two panels lying askew, each with a hole and a line on it
        for i in 0..2 {
            let x = 500.0 + 200.0 * i as f64;
            rect(&mut doc, 120.0, 80.0, x, 0.0);
            doc.shapes.push(Shape::new(ShapeKind::Ellipse { rx: 10.0, ry: 10.0 }, Xform::translate(x + 30.0, 10.0), 0));
            doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::polyline(&[p2(0.0, 0.0), p2(40.0, 5.0)], false)), Xform::translate(x - 50.0, -20.0), 1));
        }
        let sel: Vec<usize> = (0..6).collect();
        assert_eq!(gather(&doc, &sel, true).iter().map(|p| p.0.clone()).collect::<Vec<_>>(), vec![vec![0, 1, 2], vec![3, 4, 5]]);
        assert_eq!(gather(&doc, &sel, false).len(), 6);
        let set = NestSettings { time_limit: 0.3, copies: 2, ..Default::default() };
        let r = run(&prepare_on(&doc, &sel, doc.boards[0].rect(), [0, 0], &set).unwrap(), &AtomicBool::new(false), &|_| {});
        assert_eq!((r.placed.len(), r.not_placed), (4, 0));
        let before = doc.clone();
        apply(&mut doc, &r);
        assert_eq!(doc.shapes.len(), 12);
        // everything on a panel is where it was on the panel
        let from = |d: &Document, a: usize, b: usize| d.shapes[a].bbox().center().dist(d.shapes[b].bbox().center());
        for (panel, hole) in [(0, 1), (3, 4)] {
            assert!((from(&doc, panel, hole) - from(&before, panel, hole)).abs() < 1e-6);
        }
    }

    #[test]
    fn an_imported_drawing_is_taken_apart_into_its_parts() {
        use crate::model::PathData;
        let ring = |x: f64, y: f64, w: f64, h: f64| vec![p2(x, y), p2(x + w, y), p2(x + w, y + h), p2(x, y + h), p2(x, y)];
        let mut doc = Document::default();
        boarded(&mut doc, 400.0, 300.0, 1);
        doc.cuts = vec![CutSetting::new(0), CutSetting { mode: crate::model::CutMode::Fill, ..CutSetting::new(1) }];
        // as an SVG import makes it: all red outlines in one shape, all blue ones in another
        let red = [
            ring(0.0, 0.0, 100.0, 60.0),
            ring(10.0, 10.0, 8.0, 8.0), // a hole in the first panel
            ring(120.0, 0.0, 100.0, 60.0),
            // a part drawn as two open lines that meet
            vec![p2(240.0, 0.0), p2(280.0, 0.0), p2(280.0, 40.0)],
            vec![p2(280.0, 40.0), p2(240.0, 40.0), p2(240.0, 0.0)],
        ];
        // engraving on both panels, and a drawing of two pieces that lies on neither
        let blue = [ring(30.0, 20.0, 20.0, 5.0), ring(60.0, 20.0, 20.0, 5.0), ring(140.0, 20.0, 20.0, 5.0), ring(300.0, 100.0, 10.0, 10.0), ring(320.0, 100.0, 10.0, 10.0)];
        let mut r = Shape::new(ShapeKind::Path(PathData::from_polylines(&red)), Xform::translate(5.0, 5.0), 0);
        r.tabs = vec![p2(170.0, 0.0)];
        doc.shapes = vec![r, Shape::new(ShapeKind::Path(PathData::from_polylines(&blue)), Xform::translate(5.0, 5.0), 1)];
        let before: Vec<BBox> = doc.shapes.iter().map(|s| s.bbox()).collect();
        let (sel, n) = take_apart(&mut doc, &[0, 1], true);
        assert_eq!(n, 2);
        assert_eq!(doc.shapes.len(), 6, "two panels and a part, engraving for each panel, and a drawing");
        assert_eq!(sel.len(), 6);
        // nothing moved, and the tab is on the second panel only
        let all = |r: std::ops::Range<usize>| r.map(|i| doc.shapes[i].bbox()).fold(BBox::EMPTY, |a, b| a.union(&b));
        assert!(all(0..3).min.dist(before[0].min) < 1e-9 && all(3..6).max.dist(before[1].max) < 1e-9);
        assert_eq!(doc.shapes.iter().filter(|s| !s.tabs.is_empty()).map(|s| s.bbox().min.x).collect::<Vec<_>>(), [125.0]);
        let parts = gather(&doc, &sel, true);
        let mut sizes: Vec<usize> = parts.iter().map(|p| p.0.len()).collect();
        sizes.sort();
        assert_eq!(sizes, [1, 1, 2, 2], "each panel with its engraving, the part, the drawing");
        // once apart, there is nothing more to do
        assert_eq!(take_apart(&mut doc, &sel, true).1, 0);
    }

    #[test]
    fn small_parts_go_into_the_holes_of_large_ones() {
        let mut doc = Document::default();
        boarded(&mut doc, 104.0, 104.0, 1);
        let sq = |s: f64| vec![p2(-s, -s), p2(s, -s), p2(s, s), p2(-s, s), p2(-s, -s)];
        doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::from_polylines(&[sq(50.0), sq(40.0)])), Xform::translate(300.0, 0.0), 0));
        for i in 0..4 {
            rect(&mut doc, 36.0, 36.0, 500.0 + 50.0 * i as f64, 0.0);
        }
        let sel: Vec<usize> = (0..5).collect();
        let set = NestSettings { spacing: 1.0, margin: 1.0, time_limit: 2.0, more_sheets: false, in_holes: true, ..Default::default() };
        let r = run(&prepare_on(&doc, &sel, doc.boards[0].rect(), [0, 0], &set).unwrap(), &AtomicBool::new(false), &|_| {});
        assert_eq!(r.not_placed, 0, "all four fit in the frame's hole");
        let r = run(&prepare_on(&doc, &sel, doc.boards[0].rect(), [0, 0], &NestSettings { in_holes: false, time_limit: 0.2, ..set }).unwrap(), &AtomicBool::new(false), &|_| {});
        assert_eq!(r.placed.len(), 1, "without the setting the hole stays empty");
    }

    #[test]
    fn letters_open_lines_and_crooked_outlines_are_nested_too() {
        let mut doc = Document::default();
        boarded(&mut doc, 200.0, 200.0, 1);
        // a group of separate pieces, an open line, an outline that crosses itself
        let bits = (0..5).map(|i| Shape::new(ShapeKind::Rect { w: 8.0, h: 20.0, cr: 0.0 }, Xform::translate(14.0 * i as f64, 0.0), 0)).collect();
        doc.shapes.push(Shape::new(ShapeKind::Group(bits), Xform::translate(300.0, 0.0), 0));
        doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::polyline(&[p2(0.0, 0.0), p2(60.0, 0.0), p2(60.0, 40.0)], false)), Xform::translate(300.0, 60.0), 0));
        doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::polyline(&[p2(0.0, 0.0), p2(50.0, 50.0), p2(50.0, 0.0), p2(0.0, 50.0)], true)), Xform::translate(300.0, 160.0), 0));
        doc.shapes.push(Shape::new(ShapeKind::Path(crate::model::PathData::polyline(&[p2(0.0, 0.0), p2(80.0, 0.0)], false)), Xform::translate(300.0, 260.0), 0));
        let sel: Vec<usize> = (0..4).collect();
        for any in [false, true] {
            let set = NestSettings { time_limit: 0.5, rotations: if any { Rotations::Any } else { Rotations::Quarter }, mirror: any, ..Default::default() };
            let job = prepare_on(&doc, &sel, doc.boards[0].rect(), [0, 2], &set).unwrap();
            let r = crate::nestsolve::run(&job, &AtomicBool::new(false), &|_| {}).expect("the solver takes them all");
            assert_eq!((r.not_placed, r.sheets), (0, 1));
            let mut d2 = doc.clone();
            let moved = apply(&mut d2, &r);
            check(&d2, &set, &job.sheet, &moved);
        }
    }

    #[test]
    fn parts_that_fill_the_sheet_exactly_all_fit() {
        let mut doc = Document::default();
        boarded(&mut doc, 900.0, 600.0, 1);
        for i in 0..90 {
            rect(&mut doc, 100.0, 60.0, 3000.0 + 200.0 * i as f64, 0.0);
        }
        let sel: Vec<usize> = (0..90).collect();
        for home in [[0, 0], [2, 2], [0, 2]] {
            let set = NestSettings { spacing: 0.0, margin: 0.0, time_limit: 3.0, rotations: Rotations::Every, step: 45.0, ..Default::default() };
            let r = run(&prepare_on(&doc, &sel, doc.boards[0].rect(), home, &set).unwrap(), &AtomicBool::new(false), &|_| {});
            if r.sheets != 1 {
                let mut at: Vec<(i64, i64, i64)> = r.placed.iter().map(|p| { let c = p.delta.apply(doc.shapes[r.parts[p.part][0]].bbox().center()); ((c.x * 100.0) as i64, (c.y * 100.0) as i64, p.angle as i64) }).collect();
                at.sort();
                println!("{at:?}");
            }
            assert_eq!((r.not_placed, r.sheets), (0, 1), "home {home:?}");
        }
    }

    /// Not a test: how long a large project takes. `cargo test --release large_nest -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn large_nest() {
        for n in [150, 500] {
            let mut doc = Document::default();
            boarded(&mut doc, 900.0, 600.0, 1);
            for i in 0..n {
                let k = i as f64;
                let kind = match i % 4 {
                    0 => ShapeKind::Ellipse { rx: 20.0 + k % 23.0, ry: 20.0 + k % 23.0 },
                    1 => ShapeKind::Rect { w: 60.0 + k % 71.0, h: 30.0 + k % 37.0, cr: 5.0 },
                    2 => ShapeKind::Path(crate::model::PathData::polyline(&[p2(0.0, 0.0), p2(90.0, 0.0), p2(90.0, 25.0), p2(30.0, 25.0), p2(30.0, 70.0), p2(0.0, 70.0)], true)),
                    _ => ShapeKind::Polygon { n: 5, rx: 35.0, ry: 35.0 },
                };
                doc.shapes.push(Shape::new(kind, Xform::translate(3000.0 + 200.0 * k, 0.0), 0));
            }
            let sel: Vec<usize> = (0..n).collect();
            let set = NestSettings { rotations: Rotations::Every, step: 45.0, ..Default::default() };
            let t = std::time::Instant::now();
            let r = run(&prepare_on(&doc, &sel, doc.boards[0].rect(), [0, 2], &set).unwrap(), &AtomicBool::new(false), &|_| {});
            println!("{n} parts: {} sheets, {} left, {:.1}% used, {:.1} s", r.sheets, r.not_placed, r.usage(), t.elapsed().as_secs_f64());
            apply(&mut doc, &r);
            for i in 0..r.sheets {
                let b = doc.boards[i].rect();
                check(&doc, &set, &[vec![b.min, p2(b.max.x, b.min.y), b.max, p2(b.min.x, b.max.y), b.min]], &doc.on_board(i));
            }
        }
    }

    /// Not a test: how the two ways compare. `cargo test --release compare_nesting -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn compare_nesting() {
        let path = |v: &[(f64, f64)]| ShapeKind::Path(crate::model::PathData::polyline(&v.iter().map(|p| p2(p.0, p.1)).collect::<Vec<_>>(), true));
        let ell = path(&[(0.0, 0.0), (120.0, 0.0), (120.0, 30.0), (30.0, 30.0), (30.0, 90.0), (0.0, 90.0)]);
        let tri = path(&[(0.0, 0.0), (110.0, 0.0), (20.0, 80.0)]);
        let cee = path(&[(0.0, 0.0), (100.0, 0.0), (100.0, 25.0), (25.0, 25.0), (25.0, 75.0), (100.0, 75.0), (100.0, 100.0), (0.0, 100.0)]);
        let arc: Vec<(f64, f64)> = (0..=24).map(|i| (i as f64 / 24.0 * 3.0, 90.0)).chain((0..=24).rev().map(|i| (i as f64 / 24.0 * 3.0, 55.0))).map(|(a, r)| (r * f64::cos(a), r * f64::sin(a))).collect();
        let arc = path(&arc);
        let rc = |w: f64, h: f64| ShapeKind::Rect { w, h, cr: 0.0 };
        let sets: Vec<(&str, Vec<(ShapeKind, u32)>)> = vec![
            ("90 rectangles that fit exactly", vec![(rc(100.0, 60.0), 90)]),
            ("mixed rectangles", vec![(rc(180.0, 95.0), 14), (rc(120.0, 60.0), 20), (rc(75.0, 40.0), 30), (rc(300.0, 35.0), 8)]),
            ("L, C, triangle", vec![(ell.clone(), 24), (cee.clone(), 20), (tri.clone(), 30)]),
            ("arcs and circles", vec![(arc.clone(), 26), (ShapeKind::Ellipse { rx: 40.0, ry: 40.0 }, 20), (ShapeKind::Ellipse { rx: 18.0, ry: 30.0 }, 30)]),
            ("everything", vec![(ell, 14), (cee, 10), (tri, 16), (arc, 12), (rc(150.0, 50.0), 12), (ShapeKind::Ellipse { rx: 30.0, ry: 30.0 }, 20), (ShapeKind::Polygon { n: 6, rx: 35.0, ry: 35.0 }, 14)]),
        ];
        for (name, list) in &sets {
            for limit in [3.0, 10.0] {
                let mut doc = Document::default();
                for (row, (k, n)) in list.iter().enumerate() {
                    for i in 0..*n {
                        doc.shapes.push(Shape::new(k.clone(), Xform::translate(3000.0 + 400.0 * i as f64, 400.0 * row as f64), 0));
                    }
                }
                let sel: Vec<usize> = (0..doc.shapes.len()).collect();
                let gap = if name.contains("exactly") { 0.0 } else { 2.0 };
                let set = NestSettings { spacing: gap, margin: gap, rotations: Rotations::Every, step: 45.0, time_limit: limit, ..Default::default() };
                let job = prepare(&doc, &sel, 900.0, 600.0, &set).unwrap();
                let t = std::time::Instant::now();
                let one = NestSettings { more_sheets: false, ..set.clone() };
                let j1 = prepare(&doc, &sel, 900.0, 600.0, &one).unwrap();
                let old = run_grid(&j1, &AtomicBool::new(false), &|_| {});
                let t_old = t.elapsed().as_secs_f64();
                let new1 = crate::nestsolve::run(&j1, &AtomicBool::new(false), &|_| {}).expect("solver");
                let t = std::time::Instant::now();
                let new = crate::nestsolve::run(&job, &AtomicBool::new(false), &|_| {}).expect("solver");
                let t_new = t.elapsed().as_secs_f64();
                let mut d2 = doc.clone();
                // one sheet: check it really fits
                let moved = apply(&mut d2, &new1);
                check(&d2, &one, &j1.sheet, &moved);
                println!("{name:32} {limit:>4} s | before: {:3} of {:3} parts, {:4.1}% ({t_old:.1} s) | now: {:3} parts, {:4.1}% | on more sheets: {} left, {} sheets ({t_new:.1} s)", old.placed.len(), sel.len(), old.usage(), new1.placed.len(), new1.usage(), new.not_placed, new.sheets);
            }
        }
    }
}
