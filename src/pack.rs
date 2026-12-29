//! The nesting solver: parts are first put down overlapping, and the overlaps are then worked away.
//!
//! Adapted from sparrow (<https://github.com/JeroenGar/sparrow>), "An open-source heuristic to reboot 2D
//! nesting research" by Jeroen Gardeyn, Greet Vanden Berghe and Tony Wauters. sparrow fits everything in a strip
//! as short as possible; here the same steps work on a sheet of a fixed size, with places that are taken (the
//! outside of an offcut, shapes already on the sheet), and parts can be added one at a time.
//!
//! MIT License. Copyright (c) 2025 Jeroen Gardeyn, KU Leuven
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
//! documentation files (the "Software"), to deal in the Software without restriction, including without limitation
//! the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and
//! to permit persons to whom the Software is furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all copies or substantial portions
//! of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO
//! THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
//! CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
//! IN THE SOFTWARE.

use jagua_rs::collision_detection::hazards::collector::{BasicHazardCollector, HazardCollector};
use jagua_rs::collision_detection::hazards::filter::NoFilter;
use jagua_rs::collision_detection::hazards::{BasicHazardEntity, HazKey};
use jagua_rs::collision_detection::CDEConfig;
use jagua_rs::entities::{Container, Item, Layout, LayoutSnapshot, PItemKey};
use jagua_rs::geometry::fail_fast::{SPSurrogate, SPSurrogateConfig};
use jagua_rs::geometry::geo_enums::RotationRange;
use jagua_rs::geometry::geo_traits::{DistanceTo, TransformableFrom};
use jagua_rs::geometry::primitives::{Point, Rect, SPolygon};
use jagua_rs::geometry::shape_modification::{ShapeModifyConfig, ShapeModifyMode};
use jagua_rs::geometry::{AllowedOrientations, DTransformation, OriginalShape};
use rand::rngs::Xoshiro256PlusPlus;
use rand::seq::{IndexedRandom, IteratorRandom, SliceRandom};
use rand::{Rng, RngExt, SeedableRng};
use rayon::prelude::*;
use slotmap::SecondaryMap;
use std::cmp::Ordering;
use std::f32::consts::PI;
use std::sync::Arc;

pub const SURROGATE: SPSurrogateConfig = SPSurrogateConfig { n_pole_limits: [(64, 0.0), (16, 0.8), (8, 0.9)], ff_pole_area_ratio: 0.5 };

/// Items numbered from here on never move: they are places on the sheet that are taken.
pub const FIXED: usize = 1 << 40;

fn is_fixed(item: &Item) -> bool {
    item.idx() >= FIXED
}

/// An outline as an item for the solver. `None` when it isn't a proper simple outline.
pub fn item(idx: usize, outline: &[(f32, f32)], turns: AllowedOrientations) -> Option<Arc<Item>> {
    let shape = SPolygon::new(outline.iter().map(|p| Point(p.0, p.1)).collect()).ok()?;
    let orig = OriginalShape { shape, pre_transform: DTransformation::empty(), modify_mode: ShapeModifyMode::Inflate, modify_config: ShapeModifyConfig::default() };
    Item::new(idx, idx as u64, orig, turns, None, SURROGATE).ok().map(Arc::new)
}

/// A rectangular sheet.
pub fn sheet(x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Container> {
    let shape = SPolygon::new(vec![Point(x0, y0), Point(x1, y0), Point(x1, y1), Point(x0, y1)]).ok()?;
    let orig = OriginalShape { shape, pre_transform: DTransformation::empty(), modify_mode: ShapeModifyMode::Deflate, modify_config: ShapeModifyConfig::default() };
    Container::new(orig, Vec::new(), CDEConfig { item_surrogate_config: SURROGATE }).ok()
}

// ---------------------------------------------------------------------------------------------------------
// How bad an overlap is

/// The overlap of two outlines, estimated from the circles that fill them.
fn overlap_proxy(a: &SPSurrogate, b: &SPSurrogate, eps: f32) -> f32 {
    let mut total = 0.0;
    for p in &a.poles {
        for q in &b.poles {
            let depth = (p.radius + q.radius) - p.center.distance_to(&q.center);
            let depth = if depth >= eps { depth } else { eps * eps / (-depth + 2.0 * eps) };
            total += depth * p.radius.min(q.radius);
        }
    }
    total * PI
}

fn size_penalty(a: &SPolygon, b: &SPolygon) -> f32 {
    (a.surrogate().convex_hull_area.sqrt() * b.surrogate().convex_hull_area.sqrt()).sqrt()
}

fn pair_loss(a: &SPolygon, b: &SPolygon) -> f32 {
    let eps = a.diameter().max(b.diameter()) * 0.01;
    (overlap_proxy(a.surrogate(), b.surrogate(), eps) + eps * eps).sqrt() * size_penalty(a, b)
}

fn edge_loss(s: &SPolygon, sheet: Rect) -> f32 {
    let b = s.bbox();
    let out = match Rect::intersection(b, sheet) {
        Some(r) => (b.area() - r.area()) + 0.0001 * b.area(),
        None => b.area() + b.centroid().distance_to(&sheet.centroid()),
    };
    2.0 * out.sqrt() * size_penalty(s, s)
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    loss: f32,
    weight: f32,
}

const NO_LOSS: Entry = Entry { loss: 0.0, weight: 1.0 };

/// What overlaps what, how badly, and how much each overlap weighs by now: overlaps that stay get heavier until
/// something gives way.
#[derive(Debug, Clone)]
struct Tracker {
    n: usize,
    index: SecondaryMap<PItemKey, usize>,
    /// Upper triangle, row by row.
    pairs: Vec<Entry>,
    edges: Vec<Entry>,
}

impl Tracker {
    fn new(l: &Layout) -> Tracker {
        let n = l.placed_items().len();
        let mut t = Tracker { n, index: l.placed_items().keys().enumerate().map(|(i, k)| (k, i)).collect(), pairs: vec![NO_LOSS; n * (n + 1) / 2], edges: vec![NO_LOSS; n] };
        for k in l.placed_items().keys() {
            t.measure(k, l);
        }
        t
    }
    fn at(&self, a: usize, b: usize) -> usize {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        a * self.n + b - a * (a + 1) / 2
    }
    fn measure(&mut self, k: PItemKey, l: &Layout) {
        let i = self.index[k];
        for j in 0..self.n {
            let at = self.at(i, j);
            self.pairs[at].loss = 0.0;
        }
        self.edges[i].loss = 0.0;
        let me = &l.placed_items()[k];
        let fixed = is_fixed(me.item());
        let mut hits = BasicHazardCollector::with_capacity(self.n + 1);
        l.cde().collect_poly_collisions(me.shape(), &NoFilter, &mut hits);
        hits.remove_by_entity(&BasicHazardEntity::from((k, me)));
        for (_, h) in hits.iter() {
            match h {
                BasicHazardEntity::PlacedItem { pk, .. } => {
                    let other = &l.placed_items()[*pk];
                    if !(fixed && is_fixed(other.item())) {
                        let at = self.at(i, self.index[*pk]);
                        self.pairs[at].loss = pair_loss(me.shape(), other.shape());
                    }
                }
                _ if !fixed => self.edges[i].loss = edge_loss(me.shape(), l.container().outer_cd().bbox()),
                _ => {}
            }
        }
    }
    fn moved(&mut self, l: &Layout, old: PItemKey, new: PItemKey) {
        if let Some(i) = self.index.remove(old) {
            self.index.insert(new, i);
            self.measure(new, l);
        }
    }
    /// Overlaps as they were in `t`, but the weights stay.
    fn restore(&mut self, t: &Tracker) {
        self.index = t.index.clone();
        self.pairs.iter_mut().zip(&t.pairs).for_each(|(a, b)| a.loss = b.loss);
        self.edges.iter_mut().zip(&t.edges).for_each(|(a, b)| a.loss = b.loss);
    }
    fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.pairs.iter().chain(&self.edges)
    }
    fn update_weights(&mut self) {
        let worst = self.entries().map(|e| e.loss).fold(0.0, f32::max).max(f32::MIN_POSITIVE);
        for e in self.pairs.iter_mut().chain(&mut self.edges) {
            let by = if e.loss == 0.0 { 0.95 } else { 1.2 + 0.8 * (e.loss / worst) };
            e.weight = (e.weight * by).clamp(1.0, 1e10);
        }
    }
    fn loss(&self, k: PItemKey) -> f32 {
        let i = self.index[k];
        (0..self.n).map(|j| self.pairs[self.at(i, j)].loss).sum::<f32>() + self.edges[i].loss
    }
    fn total(&self) -> f32 {
        self.entries().map(|e| e.loss).sum()
    }
    fn total_weighted(&self) -> f32 {
        self.entries().map(|e| e.loss * e.weight).sum()
    }
}

// ---------------------------------------------------------------------------------------------------------
// Trying places for one part

#[derive(Clone, Copy, Debug, PartialEq)]
enum Eval {
    Clear(f32),
    Hits(f32),
    Bad,
}

impl Eval {
    fn cmp(&self, o: &Eval) -> Ordering {
        let rank = |e: &Eval| match e {
            Eval::Clear(l) => (0, *l),
            Eval::Hits(l) => (1, *l),
            Eval::Bad => (2, 0.0),
        };
        let (a, b) = (rank(self), rank(o));
        a.0.cmp(&b.0).then_with(|| if (a.1 - b.1).abs() <= 1e-6 * a.1.abs().max(b.1.abs()) { Ordering::Equal } else { a.1.total_cmp(&b.1) })
    }
    fn better(&self, o: &Eval) -> bool {
        self.cmp(o) == Ordering::Less
    }
}

trait Judge {
    fn judge(&mut self, at: DTransformation, limit: Eval) -> Eval;
}

/// Overlaps are fine but cost something.
struct Overlaps<'a> {
    l: &'a Layout,
    item: &'a Item,
    t: &'a Tracker,
    me: usize,
    my_hazard: (HazKey, BasicHazardEntity),
    hits: BasicHazardCollector,
    shape: SPolygon,
}

impl<'a> Overlaps<'a> {
    fn new(l: &'a Layout, k: PItemKey, t: &'a Tracker) -> Option<Overlaps<'a>> {
        let me = &l.placed_items()[k];
        let entity = BasicHazardEntity::from((k, me));
        let key = l.cde().haz_key(&entity)?;
        Some(Overlaps { l, item: me.item(), t, me: t.index[k], my_hazard: (key, entity), hits: BasicHazardCollector::with_capacity(t.n + 1), shape: me.item().shape_cd().as_ref().clone() })
    }
}

impl Judge for Overlaps<'_> {
    fn judge(&mut self, at: DTransformation, limit: Eval) -> Eval {
        let limit = match limit {
            Eval::Hits(l) => l,
            Eval::Clear(_) => 0.0,
            Eval::Bad => f32::INFINITY,
        };
        let shape = self.shape.transform_from(self.item.shape_cd().as_ref(), &at.compose());
        self.hits.clear();
        self.hits.insert(self.my_hazard.0, self.my_hazard.1);
        let mine = self.hits.len();
        let (l, t, me) = (self.l, self.t, self.me);
        let mut loss = 0.0f32;
        let mut stop = |h: BasicHazardEntity| {
            loss += match h {
                BasicHazardEntity::PlacedItem { pk, .. } => pair_loss(l.placed_items()[pk].shape(), shape) * t.pairs[t.at(me, t.index[pk])].weight,
                _ => edge_loss(shape, l.container().outer_cd().bbox()) * t.edges[me].weight,
            };
            loss > limit
        };
        let cde = l.cde();
        if cde.collect_surrogate_collisions_until(shape, &NoFilter, &mut self.hits, &mut stop) || cde.collect_poly_collisions_until(shape, &NoFilter, &mut self.hits, &mut stop) {
            return Eval::Bad;
        }
        if self.hits.len() == mine {
            Eval::Clear(0.0)
        } else {
            Eval::Hits(loss)
        }
    }
}

/// Places right against the parts that are there or the edges of the sheet, where straight parts fit exactly. The
/// ones closest to the corner come first.
fn beside(l: &Layout, item: &Item, pull: (f32, f32)) -> Vec<DTransformation> {
    const HAIR: f32 = 0.001;
    const MOST: usize = 12_000;
    let sheet = l.container().outer_cd().bbox();
    let boxes: Vec<Rect> = l.placed_items().values().map(|p| p.shape().bbox()).collect();
    let (low_x, low_y) = (pull.0 > 0.0, pull.1 > 0.0);
    let mut buf = item.shape_cd().as_ref().clone();
    let mut out: Vec<(f32, DTransformation)> = Vec::new();
    for (flip, r) in poses(item) {
        let s = buf.transform_from(item.shape_cd().as_ref(), &DTransformation::new(r, (0.0, 0.0)).with_reflection(flip).compose()).bbox();
        let (w, h) = (s.width(), s.height());
        if w > sheet.width() || h > sheet.height() {
            continue;
        }
        // (left, bottom) of the part's box
        let mut push = |x: f32, y: f32| {
            if x >= sheet.x_min && y >= sheet.y_min && x + w <= sheet.x_max && y + h <= sheet.y_max {
                let far = |lo: f32, size: f32, low: bool| if low { lo + size } else { -lo };
                let score = pull.0.abs() * far(x, w, low_x) + pull.1.abs() * far(y, h, low_y);
                out.push((score, DTransformation::new(r, (x - s.x_min, y - s.y_min)).with_reflection(flip)));
            }
        };
        let edge = (if low_x { sheet.x_min + HAIR } else { sheet.x_max - w - HAIR }, if low_y { sheet.y_min + HAIR } else { sheet.y_max - h - HAIR });
        let past_x = |b: &Rect| if low_x { b.x_max + HAIR } else { b.x_min - HAIR - w };
        let past_y = |b: &Rect| if low_y { b.y_max + HAIR } else { b.y_min - HAIR - h };
        let with_x = |b: &Rect| if low_x { b.x_min } else { b.x_max - w };
        let with_y = |b: &Rect| if low_y { b.y_min } else { b.y_max - h };
        push(edge.0, edge.1);
        for a in &boxes {
            push(past_x(a), edge.1);
            push(edge.0, past_y(a));
            push(past_x(a), with_y(a));
            push(with_x(a), past_y(a));
            for b in &boxes {
                // next to `a` and on top of `b`, when they're close enough for a part to touch both
                let (x, y) = (past_x(a), past_y(b));
                if x <= b.x_max && x + w >= b.x_min && y <= a.y_max && y + h >= a.y_min {
                    push(x, y);
                }
            }
        }
    }
    // many pairs give the same place
    let key = |d: &DTransformation| (d.reflected, (d.rotation() * 1000.0) as i32, (d.translation().0 * 50.0).round() as i32, (d.translation().1 * 50.0).round() as i32);
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| key(&a.1).cmp(&key(&b.1))));
    out.dedup_by(|a, b| key(&a.1) == key(&b.1));
    out.truncate(MOST);
    out.into_iter().map(|o| o.1).collect()
}

/// Only free places count, and the closer to the corner the better.
struct Corner<'a> {
    l: &'a Layout,
    item: &'a Item,
    shape: SPolygon,
    /// How much closeness counts along x and y; the sign says which side is near.
    pull: (f32, f32),
}

impl Judge for Corner<'_> {
    fn judge(&mut self, at: DTransformation, _: Eval) -> Eval {
        let cde = self.l.cde();
        let tr = at.compose();
        if cde.detect_surrogate_collision(self.item.shape_cd().surrogate(), &tr, &NoFilter) {
            return Eval::Bad;
        }
        self.shape.transform_from(self.item.shape_cd(), &tr);
        if cde.detect_poly_collision(&self.shape, &NoFilter) {
            return Eval::Bad;
        }
        // the far side counts most: it is what makes the taken part of the sheet longer
        let (b, c) = (self.shape.bbox(), self.shape.poi().center);
        let far = |lo: f32, hi: f32, pull: f32| if pull > 0.0 { hi } else { -lo };
        Eval::Clear(self.pull.0.abs() * (far(b.x_min, b.x_max, self.pull.0) + self.pull.0.signum() * c.0) + self.pull.1.abs() * (far(b.y_min, b.y_max, self.pull.1) + self.pull.1.signum() * c.1))
    }
}

/// Random places for a part, in the ways it may be turned, that keep it on the sheet.
struct Spots(Vec<(bool, f32, (f32, f32), (f32, f32))>);

impl Spots {
    fn new(within: Rect, item: &Item, sheet: Rect) -> Spots {
        let mut buf = item.shape_cd().as_ref().clone();
        let mut out = Vec::new();
        for (flip, r) in poses(item) {
            let b = buf.transform_from(item.shape_cd().as_ref(), &DTransformation::new(r, (0.0, 0.0)).with_reflection(flip).compose()).bbox();
            let x = ((sheet.x_min - b.x_min).max(within.x_min), (sheet.x_max - b.x_max).min(within.x_max));
            let y = ((sheet.y_min - b.y_min).max(within.y_min), (sheet.y_max - b.y_max).min(within.y_max));
            if x.0 <= x.1 && y.0 <= y.1 {
                out.push((flip, r, x, y));
            }
        }
        Spots(out)
    }
    fn pick(&self, rng: &mut impl Rng) -> Option<DTransformation> {
        let (flip, r, x, y) = self.0.choose(rng)?;
        let mut on = |a: (f32, f32)| if a.0 < a.1 { rng.random_range(a.0..a.1) } else { a.0 };
        let at = (on(*x), on(*y));
        Some(DTransformation::new(*r, at).with_reflection(*flip))
    }
}

fn poses(item: &Item) -> Vec<(bool, f32)> {
    let o = item.allowed_orientations();
    let list = |r: &RotationRange| match r {
        RotationRange::None => vec![0.0],
        RotationRange::Discrete(v) => v.clone(),
        RotationRange::Continuous => (0..16).map(|i| i as f32 * PI / 8.0).collect(),
    };
    let mut out: Vec<(bool, f32)> = list(o.rotations()).into_iter().map(|r| (false, r)).collect();
    if let Some(r) = o.rotations_after_reflection() {
        out.extend(list(r).into_iter().map(|r| (true, r)));
    }
    out
}

/// The nearest way a part may be turned.
fn allowed(at: DTransformation, item: &Item) -> DTransformation {
    let o = item.allowed_orientations();
    let (flip, range) = match (at.reflected, o.rotations_after_reflection()) {
        (true, Some(r)) => (true, r),
        _ => (false, o.rotations()),
    };
    let off = |a: f32, b: f32| {
        let d = (a - b).rem_euclid(2.0 * PI);
        d.min(2.0 * PI - d)
    };
    let r = match range {
        RotationRange::None => 0.0,
        RotationRange::Discrete(v) => v.iter().copied().min_by(|a, b| off(at.rotation(), *a).total_cmp(&off(at.rotation(), *b))).unwrap_or(0.0),
        RotationRange::Continuous => at.rotation(),
    };
    DTransformation::new(r, at.translation()).with_reflection(flip)
}

fn alike(a: &DTransformation, b: &DTransformation, near: f32) -> bool {
    a.reflected == b.reflected
        && (a.translation().0 - b.translation().0).abs() < near
        && (a.translation().1 - b.translation().1).abs() < near
        && (a.rotation() % (2.0 * PI) - b.rotation() % (2.0 * PI)).abs() < 1f32.to_radians()
}

/// The few best places so far, all different from each other.
struct Best {
    size: usize,
    near: f32,
    list: Vec<(DTransformation, Eval)>,
}

impl Best {
    fn limit(&self) -> Eval {
        if self.list.len() < self.size { Eval::Bad } else { self.list[self.size - 1].1 }
    }
    fn offer(&mut self, at: DTransformation, e: Eval) {
        if !e.better(&self.limit()) {
            return;
        }
        if self.list.iter().any(|(d, v)| alike(d, &at, self.near) && !e.better(v)) {
            return;
        }
        let near = self.near;
        self.list.retain(|(d, _)| !alike(d, &at, near));
        self.list.push((at, e));
        self.list.sort_by(|a, b| a.1.cmp(&b.1));
        self.list.truncate(self.size);
    }
}

/// Step to ever better places close by, with ever smaller steps.
fn refine(from: (DTransformation, Eval), j: &mut impl Judge, steps: (f32, f32), turn: Option<(f32, f32)>, rng: &mut impl Rng) -> (DTransformation, Eval) {
    let (mut at, mut eval) = from;
    let (mut sx, mut sy) = (steps.0, steps.0);
    let mut sr = turn.map(|t| t.0).unwrap_or(0.0);
    let axes = if turn.is_some() { 6 } else { 4 };
    let mut axis = rng.random_range(0..axes);
    for _ in 0..400 {
        if sx < steps.1 && sy < steps.1 && turn.is_none_or(|t| sr < t.1) {
            break;
        }
        let (x, y) = at.translation();
        let r = at.rotation();
        let tries = match axis {
            0 => [(x + sx, y, r), (x - sx, y, r)],
            1 => [(x, y + sy, r), (x, y - sy, r)],
            2 => [(x + sx, y + sy, r), (x - sx, y - sy, r)],
            3 => [(x - sx, y + sy, r), (x + sx, y - sy, r)],
            _ => [(x, y, r + sr), (x, y, r - sr)],
        };
        let [a, b] = tries.map(|(x, y, r)| {
            let d = DTransformation::new(r, (x, y)).with_reflection(at.reflected);
            (d, j.judge(d, eval))
        });
        let new = if b.1.better(&a.1) { b } else { a };
        let better = new.1.better(&eval);
        if !eval.better(&new.1) {
            (at, eval) = new;
        }
        let by = if better { 1.1f32 } else { 0.5 };
        match axis {
            0 => sx *= by,
            1 => sy *= by,
            2 | 3 => {
                sx *= by.sqrt();
                sy *= by.sqrt();
            }
            _ => sr *= by,
        }
        if !better {
            axis = rng.random_range(0..axes);
        }
    }
    (at, eval)
}

/// Look for the best place for a part: here and there on the sheet, near where it is, then closer and closer.
fn search(l: &Layout, item: &Item, now: Option<PItemKey>, j: &mut impl Judge, tries: usize, rng: &mut impl Rng) -> Option<(DTransformation, Eval)> {
    let b = item.shape_cd().bbox();
    let small = b.width().min(b.height());
    let sheet = l.container().outer_cd().bbox();
    let mut best = Best { size: 3, near: small * 0.05, list: Vec::new() };
    if let Some(k) = now {
        let pi = &l.placed_items()[k];
        let at = pi.d_transf();
        best.offer(at, j.judge(at, Eval::Bad));
        let near = Spots::new(pi.shape().bbox(), item, sheet);
        for _ in 0..tries / 2 {
            if let Some(d) = near.pick(rng) {
                let e = j.judge(d, best.limit());
                best.offer(d, e);
            }
        }
    }
    let all = Spots::new(sheet, item, sheet);
    for _ in 0..tries {
        if let Some(d) = all.pick(rng) {
            let e = j.judge(d, best.limit());
            best.offer(d, e);
        }
    }
    let turn = matches!(item.allowed_orientations().rotations(), RotationRange::Continuous);
    let (big, fine) = ((5f32.to_radians(), 1f32.to_radians()), (0.5f32.to_radians(), 0.05f32.to_radians()));
    for s in best.list.clone() {
        let (d, e) = refine(s, j, (small * 0.25, small * 0.02), turn.then_some(big), rng);
        best.offer(d, e);
    }
    let first = *best.list.first()?;
    Some(refine(first, j, (small * 0.01, small * 0.001), turn.then_some(fine), rng))
}

// ---------------------------------------------------------------------------------------------------------
// One sheet

struct Worker {
    l: Layout,
    t: Tracker,
    rng: Xoshiro256PlusPlus,
}

impl Worker {
    /// Give every part that overlaps something a better place, in a random order.
    fn round(&mut self) {
        let mut todo: Vec<PItemKey> = self.l.placed_items().iter().filter(|(k, p)| !is_fixed(p.item()) && self.t.loss(*k) > 0.0).map(|(k, _)| k).collect();
        todo.shuffle(&mut self.rng);
        for k in todo {
            if self.t.loss(k) <= 0.0 {
                continue;
            }
            let item = self.l.placed_items()[k].item().clone();
            let found = Overlaps::new(&self.l, k, &self.t).and_then(|mut j| search(&self.l, &item, Some(k), &mut j, 50, &mut self.rng));
            if let Some((at, _)) = found {
                put(&mut self.l, &mut self.t, k, at);
            }
        }
    }
}

fn put(l: &mut Layout, t: &mut Tracker, k: PItemKey, at: DTransformation) -> PItemKey {
    let item = l.placed_items()[k].item().clone();
    l.remove_item(k);
    let new = l.place_item(&item, at);
    t.moved(l, k, new);
    new
}

/// How hard to try before giving up.
#[derive(Clone, Copy)]
pub struct Effort {
    pub no_gain: usize,
    pub strikes: usize,
}

/// A sheet with parts on it.
pub struct Sheet {
    l: Layout,
    t: Tracker,
    workers: Vec<Worker>,
    rng: Xoshiro256PlusPlus,
    pool: Arc<rayon::ThreadPool>,
    full: Rect,
    /// The overlaps in `t` are of the layout as it is now (laying parts down leaves them for later).
    fresh: bool,
    /// Which side is the near one: +1 the low side, −1 the high side, for x and y.
    near: (f32, f32),
}

pub struct Saved(LayoutSnapshot);

impl Sheet {
    pub fn new(container: Container, taken: &[Arc<Item>], near: (f32, f32), pool: Arc<rayon::ThreadPool>, seed: u64) -> Sheet {
        let mut l = Layout::new(container);
        for f in taken {
            l.place_item(f, DTransformation::empty());
        }
        let t = Tracker::new(&l);
        let full = l.container().outer_cd().bbox();
        Sheet { l, t, workers: Vec::new(), rng: Xoshiro256PlusPlus::seed_from_u64(seed), pool, full, fresh: true, near }
    }

    /// The parts on it and where they lie.
    pub fn parts(&self) -> Vec<(Arc<Item>, DTransformation)> {
        self.l.placed_items().values().filter(|p| !is_fixed(p.item())).map(|p| (p.item().clone(), p.d_transf())).collect()
    }
    pub fn save(&self) -> Saved {
        Saved(self.l.save())
    }
    pub fn restore(&mut self, s: &Saved) {
        self.l = Layout::from_snapshot(&s.0);
        self.look();
    }
    /// Work out the overlaps afresh.
    fn look(&mut self) {
        self.t = Tracker::new(&self.l);
        self.workers.clear();
        self.fresh = true;
    }
    /// Nothing overlaps and nothing sticks out.
    pub fn clean(&mut self) -> bool {
        if !self.fresh {
            self.look();
        }
        self.t.total() == 0.0
    }

    /// Lay a part down on a free place near the corner, if there is one. `pull` is how much closeness counts along
    /// the longer and along the shorter side of the sheet.
    pub fn lay(&mut self, item: &Arc<Item>, pull: (f32, f32), tries: usize) -> bool {
        let wide = self.full.width() >= self.full.height();
        let pull = if wide { (pull.0 * self.near.0, pull.1 * self.near.1) } else { (pull.1 * self.near.0, pull.0 * self.near.1) };
        let seeds: Vec<u64> = (0..self.pool.current_num_threads()).map(|_| self.rng.random()).collect();
        let l = &self.l;
        let judge = || Corner { l, item, shape: item.shape_cd().as_ref().clone(), pull };
        let found = self.pool.install(|| {
            let (snug, loose) = rayon::join(
                || {
                    let mut j = judge();
                    beside(l, item, pull).into_iter().map(|d| (d, j.judge(d, Eval::Bad))).find(|(_, e)| matches!(e, Eval::Clear(_)))
                },
                || {
                    seeds
                        .into_par_iter()
                        .filter_map(|s| search(l, item, None, &mut judge(), tries, &mut Xoshiro256PlusPlus::seed_from_u64(s)).filter(|(_, e)| matches!(e, Eval::Clear(_))))
                        .min_by(|a, b| a.1.cmp(&b.1))
                },
            );
            // in line with the others, unless somewhere else is clearly better: a hair's gain spoils the row
            let b = item.shape_cd().bbox();
            let gain = 0.03 * b.width().min(b.height()) * pull.0.abs().max(pull.1.abs());
            match (snug, loose) {
                (Some((_, Eval::Clear(s))), Some((at, Eval::Clear(o)))) if o < s - gain => Some((at, Eval::Clear(o))),
                (s, o) => s.or(o),
            }
        });
        match found {
            Some((at, _)) => {
                self.l.place_item(item, at);
                self.fresh = false;
                true
            }
            None => false,
        }
    }

    /// Put a part where it overlaps least and work the overlaps away. False (and all as before) if that fails.
    pub fn squeeze(&mut self, item: &Arc<Item>, effort: Effort, stop: &(dyn Fn() -> bool + Sync)) -> bool {
        let before = self.save();
        let Some(start) = Spots::new(self.full, item, self.full).pick(&mut self.rng) else { return false };
        let k = self.l.place_item(item, start);
        self.look();
        let found = Overlaps::new(&self.l, k, &self.t).and_then(|mut j| search(&self.l, item, Some(k), &mut j, 200, &mut self.rng));
        if let Some((at, _)) = found {
            put(&mut self.l, &mut self.t, k, at);
        }
        self.workers.clear();
        if self.separate(effort, stop) {
            return true;
        }
        self.restore(&before);
        false
    }

    /// Swap two of the larger parts: a way out of a layout that won't come right.
    fn shake(&mut self) {
        let parts: Vec<(PItemKey, f32)> = self.l.placed_items().iter().filter(|(_, p)| !is_fixed(p.item())).map(|(k, p)| (k, p.shape().surrogate().convex_hull_area)).collect();
        if parts.len() < 2 {
            return;
        }
        let mut sizes: Vec<f32> = parts.iter().map(|p| p.1).collect();
        sizes.sort_by(|a, b| b.total_cmp(a));
        let least = sizes[(sizes.len() * 3 / 4).max(1).min(sizes.len() - 1)];
        let Some(a) = parts.iter().filter(|p| p.1 >= least).choose(&mut self.rng).copied() else { return };
        let other = parts.iter().filter(|p| p.0 != a.0 && (p.1 - a.1).abs() > a.1 * 0.01 && p.1 >= least).choose(&mut self.rng).or_else(|| parts.iter().filter(|p| p.0 != a.0).choose(&mut self.rng)).copied();
        let Some(b) = other else { return };
        let (pa, pb) = (&self.l.placed_items()[a.0], &self.l.placed_items()[b.0]);
        let (da, db) = (allowed(pb.d_transf(), pa.item()), allowed(pa.d_transf(), pb.item()));
        put(&mut self.l, &mut self.t, a.0, da);
        put(&mut self.l, &mut self.t, b.0, db);
    }

    /// Work the overlaps away. True when nothing overlaps any more.
    pub fn separate(&mut self, effort: Effort, stop: &(dyn Fn() -> bool + Sync)) -> bool {
        if self.clean() {
            return true;
        }
        if self.workers.is_empty() {
            self.workers = (0..self.pool.current_num_threads()).map(|_| Worker { l: self.l.clone(), t: self.t.clone(), rng: Xoshiro256PlusPlus::seed_from_u64(self.rng.random()) }).collect();
        }
        let mut best = (self.l.save(), self.t.clone());
        let mut least = self.t.total();
        let mut strikes = 0;
        while strikes < effort.strikes {
            let at_start = least;
            let mut no_gain = 0;
            while no_gain < effort.no_gain {
                if stop() {
                    return false;
                }
                let (now, t) = (self.l.save(), &self.t);
                let workers = &mut self.workers;
                self.pool.install(|| {
                    workers.par_iter_mut().for_each(|w| {
                        if w.l.restore(&now).is_err() {
                            w.l = Layout::from_snapshot(&now);
                        }
                        w.t = t.clone();
                        w.round();
                    })
                });
                let Some(w) = self.workers.iter().min_by(|a, b| a.t.total_weighted().total_cmp(&b.t.total_weighted())) else { return false };
                let done = w.l.save();
                if self.l.restore(&done).is_err() {
                    self.l = Layout::from_snapshot(&done);
                }
                self.t = w.t.clone();
                let loss = self.t.total();
                if loss == 0.0 {
                    return true;
                }
                if loss < least {
                    if loss < least * 0.98 {
                        no_gain = 0;
                    }
                    least = loss;
                    best = (done, self.t.clone());
                } else {
                    no_gain += 1;
                }
                self.t.update_weights();
            }
            if at_start * 0.98 <= least {
                strikes += 1;
            } else {
                strikes = 0;
            }
            if self.l.restore(&best.0).is_err() {
                self.l = Layout::from_snapshot(&best.0);
            }
            self.t.restore(&best.1);
        }
        false
    }

    /// How long the taken part of the sheet is, along its longer side, from the near side.
    pub fn length(&self) -> f32 {
        let wide = self.full.width() >= self.full.height();
        self.l
            .placed_items()
            .values()
            .filter(|p| !is_fixed(p.item()))
            .map(|p| {
                let b = p.shape().bbox();
                match (wide, self.near.0 > 0.0, self.near.1 > 0.0) {
                    (true, true, _) => b.x_max - self.full.x_min,
                    (true, false, _) => self.full.x_max - b.x_min,
                    (false, _, true) => b.y_max - self.full.y_min,
                    (false, _, false) => self.full.y_max - b.y_min,
                }
            })
            .fold(0.0, f32::max)
    }

    /// Give the sheet only this length (from the near side), then make everything fit on it. `mix` also swaps two
    /// parts first. False (and all as before) if that fails.
    pub fn shorten(&mut self, length: f32, mix: bool, effort: Effort, stop: &(dyn Fn() -> bool + Sync)) -> bool {
        let before = self.save();
        let f = self.full;
        let wide = f.width() >= f.height();
        let by = self.length() - length;
        let r = match (wide, self.near.0 > 0.0, self.near.1 > 0.0) {
            (true, true, _) => (f.x_min, f.y_min, f.x_min + length, f.y_max),
            (true, false, _) => (f.x_max - length, f.y_min, f.x_max, f.y_max),
            (false, _, true) => (f.x_min, f.y_min, f.x_max, f.y_min + length),
            (false, _, false) => (f.x_min, f.y_max - length, f.x_max, f.y_max),
        };
        let Some(c) = sheet(r.0, r.1, r.2, r.3) else { return false };
        // everything past a random line moves along
        let line = self.rng.random_range(0.0..1.0f32) * length;
        let far: Vec<(PItemKey, DTransformation)> = self
            .l
            .placed_items()
            .iter()
            .filter(|(_, p)| !is_fixed(p.item()))
            .filter_map(|(k, p)| {
                let c = p.shape().centroid();
                let d = p.d_transf();
                let (x, y) = d.translation();
                let (pos, to) = match (wide, self.near.0 > 0.0, self.near.1 > 0.0) {
                    (true, true, _) => (c.0 - f.x_min, (x - by, y)),
                    (true, false, _) => (f.x_max - c.0, (x + by, y)),
                    (false, _, true) => (c.1 - f.y_min, (x, y - by)),
                    (false, _, false) => (f.y_max - c.1, (x, y + by)),
                };
                (pos > line).then(|| (k, DTransformation::new(d.rotation(), to).with_reflection(d.reflected)))
            })
            .collect();
        self.l.swap_container(c);
        for (k, at) in far {
            let item = self.l.placed_items()[k].item().clone();
            self.l.remove_item(k);
            self.l.place_item(&item, at);
        }
        self.look();
        if mix {
            self.shake();
        }
        if self.separate(effort, stop) {
            return true;
        }
        self.restore(&before);
        false
    }
}
