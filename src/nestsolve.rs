//! Nest with the solver in `pack.rs`: turns the parts into simple outlines, fills one sheet after the other, and
//! pushes what is on the last sheet together so the piece that's left is as large as possible.

use crate::geom::*;
use crate::nest::{now_secs, Job, NestResult, NestSettings, Placement, Progress, Rotations, SheetChoice};
use crate::ops::{buffer, to_multipolygon, OffsetJoin};
use crate::pack::{self, Effort, Sheet, FIXED};
use geo::{Area, BooleanOps, Coord, LineString, MultiPolygon, Polygon, Rect};
use jagua_rs::entities::Item;
use jagua_rs::geometry::geo_enums::RotationRange;
use jagua_rs::geometry::AllowedOrientations;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Parts may come this much closer than asked (mm): far less than any laser sees, but it lets parts that fit
/// exactly really fit, whatever the rounding.
const SLACK: f64 = 0.01;
/// Outlines with more points than this are made simpler (and a little larger).
const MANY_POINTS: usize = 48;
const FILL_LIMIT: usize = 2000;

/// A sheet with the parts laid down on it.
struct Laid {
    filled: f64,
    length: f32,
    /// Which copies are on it, by part.
    on: Vec<Vec<u32>>,
    rest: Vec<(usize, u32)>,
    next: Vec<u32>,
    sheet: Option<Sheet>,
}

struct Part {
    item: Arc<Item>,
    /// The point of the outline the solver turns the part about.
    mid: P2,
    area: f64,
    /// Its area with the gap around it.
    grown: f64,
}

fn ls(r: &[P2]) -> LineString<f64> {
    LineString::from(r.iter().map(|p| Coord { x: p.x, y: p.y }).collect::<Vec<_>>())
}

/// The ground a part covers: its closed outlines filled (`holes`: except for their holes), and its open lines a
/// hair wide.
fn ground(lines: &[Vec<P2>], holes: bool) -> MultiPolygon<f64> {
    let closed: Vec<Vec<P2>> = lines.iter().filter(|l| is_closed(l) && l.len() > 3).cloned().collect();
    let mut mp = if holes {
        to_multipolygon(&closed)
    } else {
        // outlines inside others add nothing
        let boxes: Vec<BBox> = closed.iter().map(|r| BBox::from_points(r)).collect();
        let outer: Vec<Polygon<f64>> = (0..closed.len())
            .filter(|&i| !(0..closed.len()).any(|j| j != i && (boxes[j].width() * boxes[j].height(), j) > (boxes[i].width() * boxes[i].height(), i) && boxes[j].contains_box(&boxes[i]) && closed[i].iter().all(|p| point_in_rings(*p, std::slice::from_ref(&closed[j])))))
            .map(|i| Polygon::new(ls(&closed[i]), vec![]))
            .collect();
        // (a union also puts right outlines that cross themselves)
        geo::algorithm::bool_ops::unary_union(outer.iter())
    };
    // Outlines that cross themselves can lose a piece (a bow tie one of its halves). They're added again as a line,
    // and what they enclose is filled.
    let covers = |mp: &MultiPolygon<f64>, l: &[P2]| {
        let rings: Vec<Vec<Vec<P2>>> = mp.0.iter().map(|p| crate::ops::from_multipolygon(&MultiPolygon(vec![p.clone()]))).collect();
        l.iter().all(|p| rings.iter().any(|r| point_in_rings(*p, r) || r.iter().flat_map(|r| r.windows(2)).any(|e| dist_to_segment(*p, e[0], e[1]) < 0.02)))
    };
    let odd: Vec<&Vec<P2>> = closed.iter().filter(|l| !covers(&mp, l)).collect();
    let open: Vec<&Vec<P2>> = lines.iter().filter(|l| !(is_closed(l) && l.len() > 3) && l.len() > 1).collect();
    if !open.is_empty() || !odd.is_empty() {
        use geo::Buffer;
        let thin: Vec<Polygon<f64>> = open.iter().chain(&odd).flat_map(|l| ls(&simplify(l, 0.02)).buffer(0.05).0).collect();
        mp = mp.union(&geo::algorithm::bool_ops::unary_union(thin.iter()));
        if !odd.is_empty() {
            mp = without_holes(mp);
        }
    }
    mp
}

fn without_holes(mp: MultiPolygon<f64>) -> MultiPolygon<f64> {
    MultiPolygon(mp.0.into_iter().map(|p| Polygon::new(p.exterior().clone(), vec![])).collect())
}

/// One piece out of several: grown until they meet, then shrunk back.
fn joined(mp: MultiPolygon<f64>, holes: bool) -> Polygon<f64> {
    use geo::{BoundingRect, ConvexHull};
    if mp.0.len() == 1 {
        return mp.0.into_iter().next().unwrap();
    }
    let size = mp.bounding_rect().map(|r| r.width().max(r.height())).unwrap_or(1.0);
    let mut d = 0.5;
    while d < size {
        let big = buffer(&mp, d, OffsetJoin::Round);
        if big.0.len() == 1 {
            let mut back = buffer(&big, -d, OffsetJoin::Round).union(&mp);
            if !holes {
                back = without_holes(back);
            }
            if back.0.len() == 1 {
                return back.0.into_iter().next().unwrap();
            }
        }
        d *= 1.6;
    }
    mp.convex_hull()
}

/// Holes a part can lie in are opened to the outside with a cut as thin as a hair, because the solver only knows
/// outlines without holes. Smaller holes are filled.
fn open_holes(mut p: Polygon<f64>, least: f64) -> Polygon<f64> {
    use geo::BoundingRect;
    let keep: Vec<LineString<f64>> = p.interiors().iter().filter(|h| Polygon::new((*h).clone(), vec![]).unsigned_area() >= least).cloned().collect();
    p = Polygon::new(p.exterior().clone(), keep);
    let size = p.bounding_rect().map(|r| r.width().hypot(r.height())).unwrap_or(1.0);
    let half = (size * 4e-5).max(0.04);
    for _ in 0..200 {
        let Some(h) = p.interiors().first().cloned() else { break };
        // the shortest way from the hole to the outside
        let mut way = (f64::MAX, P2::default(), P2::default());
        for a in &h.0 {
            let a = p2(a.x, a.y);
            for s in p.exterior().lines() {
                let (u, v) = (p2(s.start.x, s.start.y), p2(s.end.x, s.end.y));
                let l = (v - u).dot(v - u);
                let t = if l > 0.0 { ((a - u).dot(v - u) / l).clamp(0.0, 1.0) } else { 0.0 };
                let q = u.lerp(v, t);
                if a.dist(q) < way.0 {
                    way = (a.dist(q), a, q);
                }
            }
        }
        let (_, a, b) = way;
        let along = if a.dist(b) > 1e-9 { (b - a).normalized() } else { p2(1.0, 0.0) };
        let (a, b, side) = (a - along * (half * 2.0), b + along * (half * 2.0), along.perp() * half);
        let cut = MultiPolygon(vec![Polygon::new(ls(&[a + side, b + side, b - side, a - side, a + side]), vec![])]);
        let left = MultiPolygon(vec![p.clone()]).difference(&cut);
        let n = p.interiors().len();
        match left.0.into_iter().max_by(|x, y| x.unsigned_area().total_cmp(&y.unsigned_area())) {
            Some(q) if q.interiors().len() < n => p = q,
            // no way out: fill it
            _ => p = Polygon::new(p.exterior().clone(), p.interiors()[1..].to_vec()),
        }
    }
    p
}

/// The outline as the solver gets it: not too many points.
fn points(p: &Polygon<f64>) -> Vec<P2> {
    let mut v: Vec<P2> = p.exterior().0.iter().map(|c| p2(c.x, c.y)).collect();
    if v.len() > 1 && v[0].dist(v[v.len() - 1]) < 1e-9 {
        v.pop();
    }
    v
}

fn turns(set: &NestSettings) -> AllowedOrientations {
    let r = match set.rotations {
        Rotations::None => RotationRange::None,
        Rotations::Any => RotationRange::Continuous,
        _ => RotationRange::Discrete(set.angles().iter().map(|a| a.to_radians() as f32).collect()),
    };
    let flip = if set.mirror { vec![0.0] } else { vec![] };
    AllowedOrientations::new(r, flip).unwrap_or_else(|_| AllowedOrientations::new(RotationRange::None, vec![]).unwrap())
}

fn make_item(idx: usize, v: &[P2], mid: P2, turns: AllowedOrientations) -> Option<Arc<Item>> {
    pack::item(idx, &v.iter().map(|p| ((p.x - mid.x) as f32, (p.y - mid.y) as f32)).collect::<Vec<_>>(), turns)
}

/// A part for the solver: its outline with half the gap around it. `None` only for a part without any size.
fn part(idx: usize, lines: &[Vec<P2>], set: &NestSettings, least_hole: f64) -> Option<Part> {
    use geo::ConvexHull;
    let bb = BBox::from_points(lines.iter().flatten());
    let mid = bb.center();
    let g = ground(lines, set.in_holes);
    let area = g.unsigned_area();
    let half = set.spacing.max(0.0) / 2.0 - SLACK / 2.0;
    let hull = |mp: &MultiPolygon<f64>| mp.convex_hull();
    let mut tries: Vec<Polygon<f64>> = Vec::new();
    let shape = |mp: MultiPolygon<f64>| if set.in_holes { open_holes(joined(mp, true), least_hole) } else { joined(without_holes(mp), false) };
    let whole = buffer(&g, half, OffsetJoin::Corner);
    if whole.0.is_empty() {
        // thinner than the slack
        tries.push(hull(&buffer(&g, 0.02, OffsetJoin::Corner)));
    } else {
        let p = shape(whole.clone());
        let n = p.exterior().0.len();
        if n > MANY_POINTS {
            // simpler, but never smaller than it is: grown first by as much as simplifying can take off
            let tol = (bb.width().hypot(bb.height()) * 0.0004).clamp(0.02, 0.25);
            let q = shape(buffer(&g, half + tol, OffsetJoin::Corner));
            tries.push(Polygon::new(ls(&simplify(&q.exterior().0.iter().map(|c| p2(c.x, c.y)).collect::<Vec<_>>(), tol)), vec![]));
        }
        tries.push(p);
        tries.push(hull(&whole));
    }
    // a box always works
    let b = bb.expand(half.max(0.02));
    tries.push(Rect::new(Coord { x: b.min.x, y: b.min.y }, Coord { x: b.max.x, y: b.max.y }).to_polygon());
    let t = turns(set);
    tries.iter().find_map(|p| make_item(idx, &points(p), mid, t.clone()).map(|item| Part { item, mid, area, grown: p.unsigned_area() }))
}

/// The sheet as a box, and what is taken in it: the outside of an odd-shaped sheet, its holes, and other shapes.
struct Ground {
    min: P2,
    max: P2,
    taken: Vec<Arc<Item>>,
    /// What can be used of it, for the first sheet and for the others.
    usable: (f64, f64),
}

fn ground_of(job: &Job) -> Option<Ground> {
    let set = &job.settings;
    let still = AllowedOrientations::new(RotationRange::None, vec![]).ok()?;
    // parts carry half the gap with them, so they may come that much closer to the edge
    let inset = set.margin.max(0.0) - set.spacing.max(0.0) / 2.0;
    let rect = |b: BBox| Rect::new(Coord { x: b.min.x, y: b.min.y }, Coord { x: b.max.x, y: b.max.y }).to_polygon();
    let (b, mut no) = if set.sheet == SheetChoice::WorkArea {
        (BBox::from_points(job.sheet.iter().flatten()).expand(-inset), MultiPolygon(vec![]))
    } else {
        let inner = buffer(&to_multipolygon(&job.sheet), -inset, OffsetJoin::Corner);
        let mut b = BBox::EMPTY;
        inner.0.iter().flat_map(|p| p.exterior().0.iter()).for_each(|c| b.add(p2(c.x, c.y)));
        if b.is_empty() {
            return None;
        }
        // (a hair larger, so the outside is one piece per corner and never a thin film)
        (b, MultiPolygon(vec![rect(b)]).difference(&inner))
    };
    if b.is_empty() || b.width() <= 0.0 || b.height() <= 0.0 {
        return None;
    }
    let half = set.spacing.max(0.0) / 2.0;
    for t in &job.taken {
        no = no.union(&buffer(&without_holes(ground(t, false)), half, OffsetJoin::Corner));
    }
    no = no.intersection(&MultiPolygon(vec![rect(b)]));
    let mut taken = Vec::new();
    for p in &no.0 {
        if p.unsigned_area() < 0.01 {
            continue;
        }
        // a piece all around the sheet has a hole: the sheet itself
        let p = open_holes(p.clone(), 0.01);
        let v = simplify(&p.exterior().0.iter().map(|c| p2(c.x, c.y)).collect::<Vec<_>>(), 0.02);
        let v: Vec<P2> = v[..v.len().saturating_sub(1)].to_vec();
        let item = make_item(FIXED + taken.len(), &v, P2::default(), still.clone()).or_else(|| make_item(FIXED + taken.len(), &points(&p), P2::default(), still.clone()))?;
        taken.push(item);
    }
    let whole = b.width() * b.height();
    Some(Ground { min: b.min, max: b.max, taken, usable: (whole - no.unsigned_area(), whole) })
}

/// How many threads to work with: all but one, so the window stays quick.
fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).saturating_sub(1).clamp(2, 8)
}

/// `None` when the solver can't handle it: the older way takes over then.
pub fn run(job: &Job, stop: &AtomicBool, progress: &dyn Fn(Progress)) -> Option<NestResult> {
    // (it checks itself as it goes; should a check ever fail, that must not take the program down)
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| solve(job, stop, progress))).ok().flatten()
}

fn solve(job: &Job, stop: &AtomicBool, progress: &dyn Fn(Progress)) -> Option<NestResult> {
    let set = &job.settings;
    let start = now_secs();
    let limit = set.time_limit.max(0.1);
    let end = start + limit;
    let stopped = || stop.load(Ordering::Relaxed);
    let ground = ground_of(job)?;
    let pool = Arc::new(rayon::ThreadPoolBuilder::new().num_threads(threads()).build().ok()?);

    // the parts
    let least = job.parts.iter().map(|(_, l)| {
        let b = BBox::from_points(l.iter().flatten());
        b.width() * b.height()
    });
    let least = least.fold(f64::MAX, f64::min) * 0.5;
    let mut parts: Vec<Part> = Vec::new();
    for (i, (_, lines)) in job.parts.iter().enumerate() {
        progress(Progress { preparing: Some((i * 1000 / job.parts.len()) as u32), ..Default::default() });
        parts.push(part(i, lines, set, least)?);
        if stopped() {
            return Some(NestResult { parts: job.parts.iter().map(|p| p.0.clone()).collect(), not_placed: job.parts.len(), sheets: 1, partial: true, ..Default::default() });
        }
    }
    // the awkward ones first: large and long
    let mut order: Vec<usize> = (0..parts.len()).collect();
    let bulk = |i: usize| parts[i].item.shape_cd().surrogate().convex_hull_area * parts[i].item.shape_cd().diameter();
    order.sort_by(|a, b| bulk(*b).total_cmp(&bulk(*a)));
    let copies = set.copies.max(1);
    // (part, copy), and how many there are in all
    let mut todo: Vec<(usize, u32)> = if set.fill { Vec::new() } else { order.iter().flat_map(|i| (0..copies).map(move |c| (*i, c))).collect() };
    let total = todo.len();
    let mut next_copy = vec![0u32; parts.len()];

    let container = || pack::sheet(ground.min.x as f32, ground.min.y as f32, ground.max.x as f32, ground.max.y as f32);
    let near = (job.near.0 as f32, job.near.1 as f32);
    let mut out: Vec<Placement> = Vec::new();
    let (mut used, mut sheets, mut attempts) = (0.0, 0usize, 0usize);
    let mut partial = false;
    let mut too_big = vec![false; parts.len()];
    while sheets < job.max_sheets && (set.fill || !todo.is_empty()) && !(sheets > 0 && stopped()) {
        let first = sheets == 0;
        let room = if first { ground.usable.0 } else { ground.usable.1 };
        let empty = || Some(Sheet::new(container()?, if first { &ground.taken } else { &[] }, near, pool.clone(), 0x9E37_79B9 + sheets as u64));
        let tell = |n: usize, attempts: usize| {
            progress(Progress { preparing: None, placed: if set.fill { 1000 } else { ((total - n) * 1000 / total.max(1)) as u32 }, attempts: attempts as u32, sheet: sheets as u32 + 1 })
        };
        // 1. lay the parts down one by one, in a few ways, and go on with the best of them
        let more = (job.max_sheets - sheets) as f64;
        let left = (todo.iter().map(|(i, _)| parts[*i].grown).sum::<f64>() / (ground.usable.1 * 0.85)).ceil().max(1.0).min(more);
        let lay_until = now_secs() + (end - now_secs()).max(0.0) * 0.35 / left;
        let mut best: Option<Laid> = None;
        for (n, pull) in [(10.0, 1.0), (1.0, 10.0), (1.0, 1.0), (3.0, 1.0), (1.0, 3.0)].into_iter().enumerate() {
            // (however little time there is, one layout is finished)
            let halt = || stopped() || (n > 0 && now_secs() >= lay_until);
            if halt() && n > 0 {
                break;
            }
            let mut sheet = empty()?;
            let mut l = Laid { filled: 0.0, length: 0.0, on: vec![Vec::new(); parts.len()], rest: Vec::new(), next: next_copy.clone(), sheet: None };
            let mut full = vec![false; parts.len()];
            if set.fill {
                while !full.iter().all(|f| *f) && l.next.iter().sum::<u32>() < FILL_LIMIT as u32 && !halt() {
                    for &i in &order {
                        // (filling could go on for ever: the first layout has a limit too)
                        if !full[i] && !halt() && now_secs() < end && l.filled + parts[i].grown <= room + 1.0 && sheet.lay(&parts[i].item, pull, 40) {
                            l.filled += parts[i].grown;
                            l.on[i].push(l.next[i]);
                            l.next[i] += 1;
                        } else {
                            full[i] = true;
                        }
                    }
                    tell(0, attempts);
                }
            } else {
                for &(i, c) in &todo {
                    if !full[i] && !too_big[i] && !halt() && l.filled + parts[i].grown <= room + 1.0 && sheet.lay(&parts[i].item, pull, 40) {
                        l.filled += parts[i].grown;
                        l.on[i].push(c);
                    } else {
                        full[i] = true;
                        l.rest.push((i, c));
                    }
                    if n == 0 {
                        tell(l.rest.len(), attempts);
                    }
                }
            }
            attempts += 1;
            l.length = sheet.length();
            l.sheet = Some(sheet);
            if best.as_ref().is_none_or(|b| (l.filled, -l.length) > (b.filled, -b.length)) {
                best = Some(l);
            }
            // nothing better to be had
            if best.as_ref().is_some_and(|b| b.filled >= room * 0.995 || b.on.iter().all(|o| o.is_empty())) {
                break;
            }
        }
        let Laid { mut filled, mut on, rest, next, sheet, .. } = best?;
        let mut sheet = sheet?;
        todo = rest;
        next_copy = next;
        // 2. make room for more
        let need: f64 = todo.iter().map(|(i, _)| parts[*i].grown).sum();
        let sheets_left = ((need / (ground.usable.1 * 0.85)).ceil().max(0.0) + 1.0).min(more);
        let until = if set.fill { end } else { now_secs() + (end - now_secs()).max(0.0) * 0.9 / sheets_left };
        let halt = || stopped() || now_secs() >= until;
        let mut misses = vec![0usize; parts.len()];
        'more: while !halt() && (set.fill || !todo.is_empty()) {
            let mut tried = false;
            for &i in &order {
                let at = todo.iter().position(|t| t.0 == i);
                if misses[i] >= 6 || too_big[i] || filled + parts[i].grown > room || (!set.fill && at.is_none()) || (set.fill && next_copy.iter().sum::<u32>() >= FILL_LIMIT as u32) {
                    continue;
                }
                tried = true;
                attempts += 1;
                if sheet.squeeze(&parts[i].item, Effort { no_gain: 25 + 25 * misses[i], strikes: 1 + misses[i] / 2 }, &halt) {
                    filled += parts[i].grown;
                    match at {
                        Some(k) => on[i].push(todo.remove(k).1),
                        None => {
                            on[i].push(next_copy[i]);
                            next_copy[i] += 1;
                        }
                    }
                    tell(todo.len(), attempts);
                    continue 'more;
                }
                misses[i] += 1;
                if halt() {
                    break 'more;
                }
                tell(todo.len(), attempts);
            }
            if !tried {
                break;
            }
        }
        // what doesn't fit on an empty sheet never will
        if sheet.parts().is_empty() {
            let mut any = false;
            for (i, _) in &todo {
                any |= !too_big[*i];
                too_big[*i] = true;
            }
            // the first sheet may only be full of other things
            let try_next = first && !ground.taken.is_empty() && any && job.max_sheets > 1;
            if !try_next {
                break;
            }
            too_big = vec![false; parts.len()];
            sheets += 1;
            continue;
        }
        // 3. the last sheet: push it all together, to leave a large piece over
        if todo.is_empty() && !set.fill {
            let least_len = (filled / if sheet_is_wide(&ground) { ground.max.y - ground.min.y } else { ground.max.x - ground.min.x }) as f32;
            let halt = || stopped() || now_secs() >= end;
            let (mut step, mut fails, mut rounds) = (0.02f32, 0usize, 0usize);
            while !halt() && rounds < 8 {
                let len = sheet.length();
                let to = len * (1.0 - step);
                attempts += 1;
                if to > least_len && sheet.shorten(to, fails % 3 == 2, Effort { no_gain: 30 + 20 * rounds, strikes: 1 + rounds / 2 }, &halt) {
                    fails = 0;
                } else {
                    fails += 1;
                    step *= 0.6;
                    if step < 0.0015 {
                        step = 0.006;
                        rounds += 1;
                    }
                }
                tell(0, attempts);
            }
        }
        // 4. write it down
        for (item, at) in sheet.parts() {
            let i = item.idx();
            let Some(copy) = on[i].pop() else { continue };
            let angle = nearest_angle(at.rotation() as f64, set);
            let (x, y) = at.translation();
            let c = parts[i].mid;
            let flip = Xform::scale(1.0, if at.reflected { -1.0 } else { 1.0 });
            let delta = Xform::translate(x as f64, y as f64).then_after(Xform::rotate(angle.to_radians())).then_after(flip).then_after(Xform::translate(-c.x, -c.y));
            used += parts[i].area;
            out.push(Placement { part: i, copy, sheet: sheets, delta, angle, mirrored: at.reflected });
        }
        sheets += 1;
        if stopped() && !todo.is_empty() {
            partial = true;
            break;
        }
    }
    let area = BBox::from_points(job.sheet.iter().flatten());
    let sheet_area = if set.sheet == SheetChoice::WorkArea { area.width() * area.height() } else { to_multipolygon(&job.sheet).unsigned_area() };
    let last = out.iter().map(|p| p.sheet + 1).max().unwrap_or(1);
    Some(NestResult { parts: job.parts.iter().map(|p| p.0.clone()).collect(), placed: out, not_placed: todo.len(), used_area: used, sheet_area, sheets: last, attempts, partial })
}

fn sheet_is_wide(g: &Ground) -> bool {
    g.max.x - g.min.x >= g.max.y - g.min.y
}

/// The solver works with rounded numbers: give back exactly the angle that was asked for.
fn nearest_angle(r: f64, set: &NestSettings) -> f64 {
    let deg = r.to_degrees().rem_euclid(360.0);
    if set.rotations == Rotations::Any {
        return deg;
    }
    let off = |a: f64| {
        let d = (deg - a).rem_euclid(360.0);
        d.min(360.0 - d)
    };
    set.angles().into_iter().min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(0.0)
}
