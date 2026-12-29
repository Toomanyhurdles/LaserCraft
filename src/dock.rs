//! Dock: slide the selected parts left, right, up or down until they touch another part or the artboard's edge,
//! like LightBurn's Dock buttons. It goes by the real outlines, so a round part goes into a round gap.

use crate::app::App;
use crate::geom::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DockSettings {
    /// All selected parts stop together, as soon as one of them touches something.
    pub as_group: bool,
    /// What lies inside a selected part goes along with it.
    pub inner: bool,
    /// Stop this far before touching, mm.
    pub gap: f64,
}

impl Default for DockSettings {
    fn default() -> Self {
        DockSettings { as_group: false, inner: true, gap: 0.0 }
    }
}

/// Overlaps smaller than this don't count: parts that slide along each other's side.
const TOUCH: f64 = 0.01;

/// A piece of outline, turned so the movement goes toward larger `u`: from (u0, v0) to (u1, v1), v0 <= v1.
#[derive(Clone, Copy)]
struct Bit {
    u0: f64,
    v0: f64,
    u1: f64,
    v1: f64,
}

impl Bit {
    fn at(&self, v: f64) -> f64 {
        let h = self.v1 - self.v0;
        if h > 1e-12 { self.u0 + (self.u1 - self.u0) * ((v - self.v0) / h).clamp(0.0, 1.0) } else { self.u0 }
    }
}

/// The outline's pieces that something moving along `dir` can run into (not the ones along the movement).
fn bits(lines: &[Vec<P2>], dir: P2) -> Vec<Bit> {
    let turn = |p: P2| (p.dot(dir), p.x * -dir.y + p.y * dir.x);
    lines
        .iter()
        .flat_map(|l| l.windows(2))
        .map(|w| {
            let (a, b) = (turn(w[0]), turn(w[1]));
            let (a, b) = if a.1 <= b.1 { (a, b) } else { (b, a) };
            Bit { u0: a.0, v0: a.1, u1: b.0, v1: b.1 }
        })
        .filter(|b| b.v1 - b.v0 > 1e-9)
        .collect()
}

/// Do these two pieces that touch at height `v` face each other: the part's front, the other's near side? By
/// counting what lies beyond them: nothing or an even number beyond a front, an odd number beyond a near side.
fn meets(a: &[Bit], b: &[Bit], x: &Bit, y: &Bit, v: f64) -> bool {
    let beyond = |all: &[Bit], u: f64| all.iter().filter(|o| o.v0 <= v && v < o.v1 && o.at(v) > u + 1e-9).count();
    beyond(a, x.at(v)) % 2 == 0 && beyond(b, y.at(v)) % 2 == 1
}

/// How far `part` can go along `dir` (a unit step) before it touches `other`. `None`: it never does, or they lie
/// over each other already.
pub fn free_way(part: &[Vec<P2>], other: &[Vec<P2>], dir: P2) -> Option<f64> {
    let (a, b) = (bits(part, dir), bits(other, dir));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let low = |v: &[Bit]| v.iter().map(|x| x.v0).fold(f64::MAX, f64::min);
    let high = |v: &[Bit]| v.iter().map(|x| x.v1).fold(f64::MIN, f64::max);
    let (lo, hi) = (low(&a).max(low(&b)), high(&a).min(high(&b)));
    if hi - lo <= TOUCH {
        return None;
    }
    // the other part's pieces in strips, so each piece only meets the ones at its own height
    let n = (b.len() / 4).clamp(1, 2048);
    let strip = |v: f64| (((v - lo) / (hi - lo) * n as f64).max(0.0) as usize).min(n - 1);
    let mut strips: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, x) in b.iter().enumerate().filter(|(_, x)| x.v1 > lo && x.v0 < hi) {
        strips[strip(x.v0)..=strip(x.v1)].iter_mut().for_each(|s| s.push(i));
    }
    let mut best: Option<f64> = None;
    for x in a.iter().filter(|x| x.v1 > lo && x.v0 < hi) {
        for y in strips[strip(x.v0)..=strip(x.v1)].iter().flatten().map(|i| &b[*i]) {
            let (v0, v1) = (x.v0.max(y.v0), x.v1.min(y.v1));
            // (short pieces of a curve still count: what matters is that they face each other at all)
            if v1 - v0 <= TOUCH.min((x.v1 - x.v0).min(y.v1 - y.v0) * 0.5) {
                continue;
            }
            let (g0, g1) = (y.at(v0) - x.at(v0), y.at(v1) - x.at(v1));
            if g0.max(g1) < -1e-6 {
                continue; // behind it
            }
            if g0.min(g1) < -TOUCH {
                return None; // they cross
            }
            let g = g0.min(g1).max(0.0);
            // touching now: only in the way when the front of the one meets the near side of the other (a part
            // can always leave what it touches)
            if g < TOUCH && !meets(&a, &b, x, y, (v0 + v1) / 2.0) {
                continue;
            }
            if best.is_none_or(|b| g < b) {
                best = Some(g);
            }
        }
    }
    best
}

/// Does `outer` go all the way around `part`?
fn around(outer: &[Vec<P2>], part: &[Vec<P2>]) -> bool {
    let closed = |l: &Vec<P2>| l.len() > 2 && l[0].dist(l[l.len() - 1]) < 1e-3;
    outer.iter().filter(|l| closed(l)).any(|r| part.iter().flatten().all(|p| point_in_rings(*p, std::slice::from_ref(r))))
}

/// Do two parts lie over each other already? Then neither stops the other.
fn overlap(a: &[Vec<P2>], b: &[Vec<P2>]) -> bool {
    let (ba, bb) = (BBox::from_points(a.iter().flatten()), BBox::from_points(b.iter().flatten()));
    let over = |lo: f64, hi: f64| hi - lo > TOUCH;
    if !over(ba.min.x.max(bb.min.x), ba.max.x.min(bb.max.x)) || !over(ba.min.y.max(bb.min.y), ba.max.y.min(bb.max.y)) {
        return false;
    }
    let closed = |l: &[Vec<P2>]| -> Vec<Vec<P2>> { l.iter().filter(|l| l.len() > 2 && l[0].dist(l[l.len() - 1]) < 1e-3).cloned().collect() };
    let (ra, rb) = (closed(a), closed(b));
    // well inside: a point on the other's edge is only touching
    let deep = |p: P2, rings: &[Vec<P2>]| !rings.is_empty() && [p2(TOUCH, TOUCH), p2(-TOUCH, TOUCH), p2(TOUCH, -TOUCH), p2(-TOUCH, -TOUCH)].iter().all(|d| point_in_rings(p + *d, rings));
    a.iter().flatten().any(|p| deep(*p, &rb)) || b.iter().flatten().any(|p| deep(*p, &ra))
}

impl App {
    /// Can a part be stopped by this shape? One that shows, on the selected artboard, and isn't a sketch line.
    fn docks_against(&self, i: usize) -> bool {
        let s = &self.doc.shapes[i];
        s.layer != crate::model::CONSTRUCTION_LAYER && !self.doc.cut(s.layer).is_some_and(|c| c.hide) && (self.doc.boards.is_empty() || self.doc.board_of(&self.shape_box(i)) == Some(self.doc.board))
    }

    /// Slide the selected parts along `dir`. What stopped them, in words, when nothing moved.
    pub fn dock(&mut self, dir: P2) -> Result<(), String> {
        let how = self.settings.dock;
        let sel: Vec<usize> = self.sel.iter().copied().filter(|i| self.doc.shapes.get(*i).is_some_and(|s| !s.locked)).collect();
        if sel.is_empty() {
            return Err("The selected parts are locked, so they can't be moved.".into());
        }
        let outline = |i: usize| self.doc.shapes[i].world_outline(0.02);
        // the parts that move: each with what lies inside it
        let mut parts: Vec<(Vec<usize>, Vec<Vec<P2>>)> = if how.inner {
            let all: Vec<usize> = (0..self.doc.shapes.len()).filter(|i| sel.contains(i) || (!self.doc.shapes[*i].locked && self.docks_against(*i))).collect();
            let mut v: Vec<(Vec<usize>, Vec<Vec<P2>>)> = Vec::new();
            for (shapes, _) in crate::nest::gather(&self.doc, &all, true) {
                if sel.contains(&shapes[0]) {
                    let l = shapes.iter().flat_map(|i| outline(*i)).collect();
                    v.push((shapes, l));
                } else {
                    // selected parts that lie in one that isn't move by themselves
                    v.extend(shapes.iter().filter(|i| sel.contains(i)).map(|i| (vec![*i], outline(*i))));
                }
            }
            v
        } else {
            sel.iter().map(|i| (vec![*i], outline(*i))).collect()
        };
        if how.as_group && parts.len() > 1 {
            let whole = parts.iter().fold((Vec::new(), Vec::new()), |mut w, p| {
                w.0.extend(&p.0);
                w.1.extend(p.1.iter().cloned());
                w
            });
            parts = vec![whole];
        }
        // the one in front goes first, so the others can come up against it
        let front = |l: &[Vec<P2>]| l.iter().flatten().map(|p| p.dot(dir)).fold(f64::MIN, f64::max);
        parts.sort_by(|a, b| front(&b.1).total_cmp(&front(&a.1)));
        let moving: Vec<usize> = parts.iter().flat_map(|p| p.0.iter().copied()).collect();
        let mut still: Vec<Vec<Vec<P2>>> = (0..self.doc.shapes.len()).filter(|i| !moving.contains(i) && self.docks_against(*i)).map(outline).collect();
        let edge = self.board_rect();
        let wall = [edge.min, edge.max].iter().map(|p| p.dot(dir)).fold(f64::MIN, f64::max);
        let mut moves: Vec<(Vec<usize>, P2)> = Vec::new();
        for (shapes, mut lines) in parts {
            let first = front(&lines);
            // (a part that is over the edge already isn't stopped by it)
            let mut way = (first <= wall + TOUCH).then_some((wall - first).max(0.0));
            for o in &still {
                // like in LightBurn, a part leaves the shape it lies in: only outer edges stop it
                // (and what lies inside it stays behind)
                if around(o, &lines) || around(&lines, o) || overlap(o, &lines) {
                    continue;
                }
                if let Some(d) = free_way(&lines, o, dir) {
                    way = Some(way.map_or(d, |w| w.min(d)));
                }
            }
            if let Some(d) = way.map(|w| w - how.gap).filter(|d| *d > 1e-6) {
                lines.iter_mut().flatten().for_each(|p| *p = *p + dir * d);
                moves.push((shapes, dir * d));
            }
            still.push(lines);
        }
        if moves.is_empty() {
            return Err("Nothing moved: the selected parts are up against something already.".into());
        }
        self.checkpoint();
        for (shapes, d) in moves {
            self.doc.shift(&shapes, d);
        }
        self.touch();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Shape, ShapeKind};

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Shape {
        Shape::new(ShapeKind::Rect { w, h, cr: 0.0 }, Xform::translate(x + w / 2.0, y + h / 2.0), 0)
    }
    fn app(shapes: Vec<Shape>, sel: &[usize]) -> App {
        let mut a = App::new(crate::settings::Settings::default());
        (a.settings.device.width, a.settings.device.height) = (400.0, 300.0);
        a.doc = Default::default();
        a.doc.shapes = shapes;
        a.sel = sel.to_vec();
        a.touch();
        a
    }
    fn left(a: &App) -> Vec<f64> {
        a.doc.shapes.iter().map(|s| (s.bbox().min.x * 100.0).round() / 100.0).collect()
    }
    const LEFT: P2 = P2 { x: -1.0, y: 0.0 };

    #[test]
    fn parts_slide_until_they_touch() {
        // against another part, against the edge, and past one that is only beside the way
        let mut a = app(vec![rect(10.0, 10.0, 20.0, 20.0), rect(100.0, 15.0, 20.0, 20.0), rect(200.0, 30.0, 20.0, 20.0)], &[1]);
        a.dock(LEFT).unwrap();
        assert_eq!(left(&a), [10.0, 30.0, 200.0]);
        a.sel = vec![2];
        a.dock(LEFT).unwrap();
        assert_eq!(left(&a), [10.0, 30.0, 50.0], "the second part reaches up to 35");
        a.settings.dock.gap = 2.0;
        a.dock(P2 { x: 1.0, y: 0.0 }).unwrap();
        assert_eq!(left(&a)[2], 378.0, "2 mm from the edge");
        assert!(a.dock(P2 { x: 1.0, y: 0.0 }).is_err());
        // up is up
        a.settings.dock.gap = 0.0;
        a.dock(P2 { x: 0.0, y: 1.0 }).unwrap();
        assert!((a.doc.shapes[2].bbox().max.y - 300.0).abs() < 1e-6);
    }

    #[test]
    fn many_parts_follow_each_other_or_stay_together() {
        let row = || vec![rect(10.0, 0.0, 20.0, 20.0), rect(100.0, 0.0, 20.0, 20.0), rect(200.0, 0.0, 20.0, 20.0)];
        let mut a = app(row(), &[2, 1]);
        a.dock(LEFT).unwrap();
        assert_eq!(left(&a), [10.0, 30.0, 50.0]);
        let mut a = app(row(), &[1, 2]);
        a.settings.dock.as_group = true;
        a.dock(LEFT).unwrap();
        assert_eq!(left(&a), [10.0, 30.0, 130.0]);
    }

    #[test]
    fn holes_go_along_and_outlines_count() {
        // a panel with a hole, next to a part
        let shapes = || vec![rect(0.0, 0.0, 10.0, 50.0), rect(100.0, 0.0, 50.0, 50.0), rect(110.0, 10.0, 10.0, 10.0)];
        let mut a = app(shapes(), &[1]);
        a.dock(LEFT).unwrap();
        assert_eq!(left(&a), [0.0, 10.0, 20.0]);
        let mut a = app(shapes(), &[1]);
        a.settings.dock.inner = false;
        a.dock(LEFT).unwrap();
        assert_eq!(left(&a), [0.0, 10.0, 110.0]);
        // the hole by itself leaves the panel, and stops at the part's outside
        let mut a = app(shapes(), &[2]);
        a.dock(LEFT).unwrap();
        assert_eq!(left(&a), [0.0, 100.0, 10.0]);
        // two circles of 20 mm, one 12 mm higher: the middles end up 16 mm apart, not 20
        let circle = |x: f64, y: f64| Shape::new(ShapeKind::Ellipse { rx: 10.0, ry: 10.0 }, Xform::translate(x, y), 0);
        let mut a = app(vec![circle(50.0, 50.0), circle(200.0, 62.0)], &[1]);
        a.dock(LEFT).unwrap();
        assert!((a.doc.shapes[1].bbox().center().x - 66.0).abs() < 0.05, "{:?}", a.doc.shapes[1].bbox().center());
    }
}
