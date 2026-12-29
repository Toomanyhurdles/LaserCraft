//! Distance Between Parts: click two parts, type how far apart they should be, and the second one moves there.
//!
//! It measures from middle to middle, or from edge to edge (the smallest gap between the two outlines; for
//! "across" and "up and down", between the sides of their boxes). What lies inside the part that moves goes along.

use crate::app::{App, Tool};
use crate::geom::*;
use crate::theme::{ACCENT, START};
use egui::{vec2, Align2, Color32, FontId, RichText, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum From {
    #[default]
    Middles,
    Edges,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Along {
    /// The straight line between them.
    #[default]
    Straight,
    Across,
    UpDown,
}

/// What the tool is doing: the two parts (by id) and how they're measured.
#[derive(Clone, Debug, Default)]
pub struct Pair {
    pub stays: Option<u64>,
    pub moves: Option<u64>,
    pub from: From,
    pub along: Along,
    /// For a hole in a panel: the sides it was last measured from, so it doesn't jump to the other side.
    side: Option<u8>,
    /// The number in the box while it's being typed.
    typed: Option<String>,
    /// The box takes the keyboard when the second part has just been picked.
    focus: bool,
    /// Worked out for (revision, stays, moves, from, along).
    found: Option<((u64, u64, u64, From, Along), Gap)>,
}

/// A distance and the two points it is measured between (`a` on the part that stays).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    pub a: P2,
    pub b: P2,
    pub size: f64,
    /// For a part inside the other: which sides it's measured between.
    side: Option<u8>,
}

fn closest(p: P2, a: P2, b: P2) -> P2 {
    let d = b - a;
    let l = d.dot(d);
    a + d * if l > 0.0 { ((p - a).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 }
}

/// The two closest points of two sets of lines. Lines that cross are 0 apart.
fn nearest(a: &[Vec<P2>], b: &[Vec<P2>]) -> Option<Gap> {
    let segs = |l: &[Vec<P2>]| -> Vec<(P2, P2, BBox)> { l.iter().flat_map(|l| l.windows(2)).map(|w| (w[0], w[1], BBox::from_points(w))).collect() };
    let (sa, sb) = (segs(a), segs(b));
    let mut best: Option<Gap> = None;
    let mut offer = |p: P2, q: P2, best: &mut Option<Gap>| {
        let d = p.dist(q);
        if best.is_none_or(|g| d < g.size) {
            *best = Some(Gap { a: p, b: q, size: d, side: None });
        }
    };
    for (a0, a1, ab) in &sa {
        for (b0, b1, bb) in &sb {
            // boxes further apart than the best so far can't do better
            if let Some(g) = best {
                let dx = (bb.min.x - ab.max.x).max(ab.min.x - bb.max.x).max(0.0);
                let dy = (bb.min.y - ab.max.y).max(ab.min.y - bb.max.y).max(0.0);
                if dx.hypot(dy) >= g.size {
                    continue;
                }
            }
            if segments_intersect(*a0, *a1, *b0, *b1) {
                let (d, e) = (*a1 - *a0, *b1 - *b0);
                let k = d.cross(e);
                let p = if k.abs() > 1e-12 { *a0 + d * ((*b0 - *a0).cross(e) / k) } else { *a0 };
                return Some(Gap { a: p, b: p, size: 0.0, side: None });
            }
            offer(*a0, closest(*a0, *b0, *b1), &mut best);
            offer(*a1, closest(*a1, *b0, *b1), &mut best);
            offer(closest(*b0, *a0, *a1), *b0, &mut best);
            offer(closest(*b1, *a0, *a1), *b1, &mut best);
        }
    }
    best
}

/// How far apart two parts are.
pub fn gap(a: &[Vec<P2>], b: &[Vec<P2>], from: From, along: Along, keep: Option<u8>) -> Option<Gap> {
    let (ba, bb) = (BBox::from_points(a.iter().flatten()), BBox::from_points(b.iter().flatten()));
    if ba.is_empty() || bb.is_empty() {
        return None;
    }
    let (ca, cb) = (ba.center(), bb.center());
    Some(match (from, along) {
        (From::Middles, Along::Straight) => Gap { a: ca, b: cb, size: ca.dist(cb), side: None },
        (From::Middles, Along::Across) => Gap { a: ca, b: p2(cb.x, ca.y), size: (cb.x - ca.x).abs(), side: None },
        (From::Middles, Along::UpDown) => Gap { a: ca, b: p2(ca.x, cb.y), size: (cb.y - ca.y).abs(), side: None },
        (From::Edges, Along::Straight) => nearest(a, b)?,
        (From::Edges, _) => {
            let across = along == Along::Across;
            let (side, p, q, _) = facing(&ba, &bb, across, keep, None);
            // drawn at the height (or side) where both are, if there is one
            let w = |b: &BBox| if across { (b.min.y, b.max.y) } else { (b.min.x, b.max.x) };
            let (m, n) = (w(&ba), w(&bb));
            let (lo, hi) = (m.0.max(n.0), m.1.min(n.1));
            let at = if lo <= hi { (lo + hi) / 2.0 } else { (n.0 + n.1) / 2.0 };
            let pt = |t: f64| if across { p2(t, at) } else { p2(at, t) };
            // parts that overlap have no gap
            let size = if side.is_none() && overlaps(&ba, &bb, across) { 0.0 } else { (p - q).abs() };
            Gap { a: pt(p), b: pt(q), size, side }
        }
    })
}

fn range(b: &BBox, across: bool) -> (f64, f64) {
    if across { (b.min.x, b.max.x) } else { (b.min.y, b.max.y) }
}

fn overlaps(a: &BBox, b: &BBox, across: bool) -> bool {
    let (u, v) = (range(a, across), range(b, across));
    v.0 < u.1 && v.1 > u.0
}

/// The sides of two boxes that a distance across (or up and down) is measured between: those that face each other,
/// or for a part inside the other the sides that are nearest (`Some(0)` the low ones, `Some(1)` the high ones;
/// `keep` stays with the ones used before). Returns (which, side of `a`, side of `b`, how far `b` must move to be
/// `want` away).
fn facing(a: &BBox, b: &BBox, across: bool, keep: Option<u8>, want: Option<f64>) -> (Option<u8>, f64, f64, f64) {
    let (u, v) = (range(a, across), range(b, across));
    let want = want.unwrap_or(0.0);
    let inside = (v.0 >= u.0 && v.1 <= u.1) || (u.0 >= v.0 && u.1 <= v.1);
    if inside {
        let k = keep.unwrap_or(u8::from((u.1 - v.1).abs() < (u.0 - v.0).abs()));
        let (p, q) = if k == 0 { (u.0, v.0) } else { (u.1, v.1) };
        // on the same side of it as now; a part in the other's corner goes inward
        let inward = if k == 0 { 1.0 } else { -1.0 } * if v.1 - v.0 <= u.1 - u.0 { 1.0 } else { -1.0 };
        let s = if (q - p).abs() > 1e-9 { (q - p).signum() } else { inward };
        return (Some(k), p, q, p + s * want - q);
    }
    if v.0 + v.1 >= u.0 + u.1 {
        (None, u.1, v.0, u.1 + want - v.0)
    } else {
        (None, u.0, v.1, u.0 - want - v.1)
    }
}

/// How the second part must move to be `want` from the first. `None`: it can't be done that way.
pub fn shift(a: &[Vec<P2>], b: &[Vec<P2>], from: From, along: Along, keep: Option<u8>, want: f64) -> Option<P2> {
    let g = gap(a, b, from, along, keep)?;
    let (ba, bb) = (BBox::from_points(a.iter().flatten()), BBox::from_points(b.iter().flatten()));
    if from == From::Edges && along != Along::Straight {
        let across = along == Along::Across;
        let by = facing(&ba, &bb, across, keep, Some(want)).3;
        return Some(if across { p2(by, 0.0) } else { p2(0.0, by) });
    }
    let (ca, cb) = (ba.center(), bb.center());
    // the way it goes: on along the measured line, or else away from the other part's middle
    let away = match along {
        Along::Straight => cb - ca,
        Along::Across => p2(cb.x - ca.x, 0.0),
        Along::UpDown => p2(0.0, cb.y - ca.y),
    };
    let fallback = match along {
        Along::UpDown => p2(0.0, 1.0),
        _ => p2(1.0, 0.0),
    };
    let dir = if g.size > 1e-9 { (g.b - g.a).normalized() } else if away.len() > 1e-9 { away.normalized() } else { fallback };
    if from == From::Middles {
        return Some(dir * (want - g.size));
    }
    // edge to edge: the closest points can change on the way, so close in on it
    let at = |t: f64| -> f64 {
        let moved: Vec<Vec<P2>> = b.iter().map(|l| l.iter().map(|p| *p + dir * t).collect()).collect();
        nearest(a, &moved).map(|g| g.size).unwrap_or(0.0)
    };
    let mut t = want - g.size;
    for _ in 0..40 {
        let off = want - at(t);
        if off.abs() < 1e-7 {
            return Some(dir * t);
        }
        t += off;
    }
    // it swings about: halve the range instead, starting from too near and too far
    let size = BBox::from_points(a.iter().chain(b).flatten());
    let (mut lo, mut hi) = (t.min(0.0), size.width() + size.height() + want + 1.0);
    if at(hi) < want {
        return None;
    }
    for _ in 0..80 {
        let m = (lo + hi) / 2.0;
        if at(m) < want {
            lo = m;
        } else {
            hi = m;
        }
    }
    ((at(hi) - want).abs() < 1e-3).then_some(dir * hi)
}

impl App {
    /// The tool was chosen: two selected parts are used straight away.
    pub fn start_distance(&mut self) {
        let ids: Vec<u64> = self.sel.iter().filter_map(|i| self.doc.shapes.get(*i)).map(|s| s.id).collect();
        let was = std::mem::take(&mut self.pair);
        self.pair = Pair { from: was.from, along: was.along, ..Default::default() };
        if let [a, b] = ids[..] {
            (self.pair.stays, self.pair.moves, self.pair.focus) = (Some(a), Some(b), true);
        }
        self.sel.clear();
        self.set_tool(Tool::Distance);
    }

    /// A part was clicked.
    pub fn pick_distance(&mut self, i: usize) {
        let Some(id) = self.doc.shapes.get(i).map(|s| s.id) else { return };
        let p = &mut self.pair;
        p.typed = None;
        p.side = None;
        if p.stays.is_none() || p.moves.is_some() {
            (p.stays, p.moves) = (Some(id), None);
        } else if p.stays != Some(id) {
            (p.moves, p.focus) = (Some(id), true);
        }
    }

    fn lines_of(&self, id: u64) -> Option<Vec<Vec<P2>>> {
        let s = &self.doc.shapes[self.index_of_id(id)?];
        // very detailed outlines are measured a little more roughly, so it stays quick
        [0.005, 0.05, 0.2].into_iter().map(|t| s.world_outline(t)).find(|l| l.iter().map(|l| l.len()).sum::<usize>() < 3000).or_else(|| Some(s.world_outline(0.5)))
    }

    /// The distance between the two parts now.
    pub fn distance_now(&mut self) -> Option<Gap> {
        let (a, b) = (self.pair.stays?, self.pair.moves?);
        let key = (self.rev, a, b, self.pair.from, self.pair.along);
        if let Some((k, g)) = &self.pair.found {
            if *k == key {
                return Some(*g);
            }
        }
        let g = gap(&self.lines_of(a)?, &self.lines_of(b)?, self.pair.from, self.pair.along, self.pair.side)?;
        self.pair.found = Some((key, g));
        Some(g)
    }

    /// Move the second part (and what lies inside it) so it is `want` mm from the first.
    pub fn set_distance(&mut self, want: f64) -> Result<(), String> {
        let (Some(a), Some(b)) = (self.pair.stays, self.pair.moves) else { return Err("Click two parts first.".into()) };
        let (Some(la), Some(lb)) = (self.lines_of(a), self.lines_of(b)) else { return Err("One of the parts is gone.".into()) };
        let i = self.index_of_id(b).ok_or("One of the parts is gone.")?;
        if self.doc.shapes[i].locked {
            return Err("The second part is locked, so it can't be moved. Use Swap to move the other one.".into());
        }
        let side = self.pair.side.or_else(|| gap(&la, &lb, self.pair.from, self.pair.along, None).and_then(|g| g.side));
        self.pair.side = side;
        let d = shift(&la, &lb, self.pair.from, self.pair.along, side, want.max(0.0)).ok_or("These parts can't be put that far apart in this direction.")?;
        if d.len() < 1e-9 {
            return Ok(());
        }
        // what lies inside it goes along, but never the part that stays
        let all: Vec<usize> = (0..self.doc.shapes.len()).filter(|k| self.doc.shapes[*k].id != a && !self.doc.shapes[*k].locked).collect();
        let along = crate::nest::gather(&self.doc, &all, true).into_iter().find(|p| p.0.first() == Some(&i)).map(|p| p.0).unwrap_or_else(|| vec![i]);
        self.checkpoint();
        self.doc.shift(&along, d);
        self.touch();
        Ok(())
    }
}

/// The two parts and the line between them, and the small window with the number.
pub fn show(app: &mut App, ctx: &egui::Context, painter: &egui::Painter, to: &dyn Fn(P2) -> egui::Pos2, hovered: Option<usize>) {
    if app.tool != Tool::Distance {
        return;
    }
    // parts that were deleted
    if app.pair.stays.is_some_and(|id| app.index_of_id(id).is_none()) {
        app.pair = Pair { from: app.pair.from, along: app.pair.along, ..Default::default() };
    }
    if app.pair.moves.is_some_and(|id| app.index_of_id(id).is_none()) {
        app.pair.moves = None;
    }
    let outline = |id: u64, c: Color32, name: &str, below: bool| {
        let Some(lines) = app.lines_of(id) else { return };
        for l in &lines {
            painter.add(egui::Shape::line(l.iter().map(|p| to(*p)).collect(), Stroke::new(3.0, c)));
        }
        let b = BBox::from_points(lines.iter().flatten());
        // one above and one below its part, so they don't hide each other
        let at = if below { to(p2(b.center().x, b.min.y)) + vec2(0.0, 6.0) } else { to(p2(b.center().x, b.max.y)) - vec2(0.0, 6.0) };
        let g = painter.layout_no_wrap(name.to_string(), FontId::proportional(12.0), Color32::WHITE);
        let r = if below { Align2::CENTER_TOP } else { Align2::CENTER_BOTTOM }.anchor_size(at, g.size() + vec2(10.0, 4.0));
        painter.rect_filled(r, 4.0, c);
        painter.galley(r.min + vec2(5.0, 2.0), g, Color32::WHITE);
    };
    if let Some(h) = hovered.and_then(|i| app.doc.shapes.get(i)).filter(|s| Some(s.id) != app.pair.stays && Some(s.id) != app.pair.moves) {
        for l in h.world_outline(0.1) {
            painter.add(egui::Shape::line(l.iter().map(|p| to(*p)).collect(), Stroke::new(3.0, ACCENT.gamma_multiply(0.5))));
        }
    }
    if let Some(id) = app.pair.stays {
        outline(id, Color32::from_rgb(40, 100, 200), "stays", true);
    }
    if let Some(id) = app.pair.moves {
        outline(id, START, "moves", false);
    }
    let Some(g) = app.distance_now() else { return };
    let u = app.settings.units;
    let (a, b) = (to(g.a), to(g.b));
    painter.line_segment([a, b], Stroke::new(2.0, ACCENT));
    for p in [a, b] {
        painter.circle_filled(p, 4.0, ACCENT);
    }
    let mid = a + (b - a) * 0.5;
    let now = ctx.input(|i| i.time);
    let shown = fmt_num((g.size * u.factor() * 1000.0).round() / 1000.0);
    let mut typed: Option<f64> = None;
    let (mut set, mut close) = (false, false);
    let area = painter.clip_rect();
    let start = egui::pos2((mid.x + 24.0).clamp(area.left() + 8.0, (area.right() - 290.0).max(area.left() + 8.0)), (mid.y + 24.0).clamp(area.top() + 8.0, (area.bottom() - 210.0).max(area.top() + 8.0)));
    egui::Window::new("Distance").id(egui::Id::unique(("distance", app.pair.stays, app.pair.moves))).default_pos(start).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let mut text = app.pair.typed.clone().unwrap_or_else(|| shown.clone());
            let out = egui::TextEdit::singleline(&mut text).desired_width(76.0).font(FontId::proportional(16.0)).margin(egui::Margin::symmetric(8, 5)).show(ui);
            let r = out.response.response;
            if std::mem::take(&mut app.pair.focus) {
                // ready to type over the old number
                r.request_focus();
                let mut st = out.state;
                st.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(&text)));
                st.store(ui.ctx(), r.id);
            }
            if r.changed() {
                app.pair.typed = Some(text.clone());
            }
            ui.label(u.suffix());
            typed = crate::settings::parse_number(&text).map(|v| v / u.factor());
            set = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            set |= ui.add(egui::Button::new(RichText::new("Move it").strong().color(Color32::WHITE)).fill(START).min_size(vec2(80.0, 28.0))).on_hover_text("Move the second part (or press Enter)").clicked();
        });
        ui.horizontal(|ui| {
            for (v, name, tip) in [(From::Middles, "Middle to middle", "From the middle of one part to the middle of the other"), (From::Edges, "Edge to edge", "The gap between them")] {
                if ui.selectable_value(&mut app.pair.from, v, name).on_hover_text(tip).changed() {
                    app.pair.typed = None;
                    app.pair.side = None;
                }
            }
        });
        ui.horizontal(|ui| {
            for (v, name, tip) in [(Along::Straight, "Straight line", "The shortest way between them"), (Along::Across, "Across", "Only left and right"), (Along::UpDown, "Up and down", "Only up and down")] {
                if ui.selectable_value(&mut app.pair.along, v, name).on_hover_text(tip).changed() {
                    app.pair.typed = None;
                    app.pair.side = None;
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Swap").on_hover_text("Move the other part instead").clicked() {
                std::mem::swap(&mut app.pair.stays, &mut app.pair.moves);
                app.pair.typed = None;
                app.pair.side = None;
            }
            close = ui.button("Done").clicked();
        });
    });
    if set {
        app.pair.typed = None;
        app.pair.focus = true;
        match typed.filter(|v| *v >= 0.0) {
            Some(v) => {
                if let Err(e) = app.set_distance(v) {
                    app.error(e, now);
                }
            }
            None => app.error("Type a number, such as 13 or 12.5.", now),
        }
    }
    if close {
        app.pair = Pair { from: app.pair.from, along: app.pair.along, ..Default::default() };
        app.set_tool(Tool::Select);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn app(shapes: Vec<Shape>) -> App {
        let mut app = App::new(Default::default());
        app.doc.shapes = shapes;
        app.touch();
        app
    }
    fn hole(x: f64, y: f64, r: f64) -> Shape {
        Shape::new(ShapeKind::Ellipse { rx: r, ry: r }, Xform::translate(x, y), 0)
    }
    fn rect(x: f64, y: f64, w: f64, h: f64) -> Shape {
        Shape::new(ShapeKind::Rect { w, h, cr: 0.0 }, Xform::translate(x, y), 0)
    }
    fn set(app: &mut App, a: usize, b: usize, from: From, along: Along, v: f64) {
        app.pair = Pair { from, along, ..Default::default() };
        app.pick_distance(a);
        app.pick_distance(b);
        app.set_distance(v).unwrap();
        let now = app.distance_now().unwrap().size;
        assert!((now - v).abs() < 1e-3, "{from:?} {along:?}: {now} instead of {v}");
    }

    #[test]
    fn two_holes_go_exactly_13_mm_apart() {
        // the example people ask for: two mounting holes, 13 mm from middle to middle
        let mut a = app(vec![hole(50.0, 50.0, 2.0), hole(57.0, 54.0, 2.0)]);
        set(&mut a, 0, 1, From::Middles, Along::Straight, 13.0);
        let (p, q) = (a.doc.shapes[0].bbox().center(), a.doc.shapes[1].bbox().center());
        assert!(p.dist(p2(50.0, 50.0)) < 1e-9, "the first one stays");
        assert!((p.dist(q) - 13.0).abs() < 1e-6);
        // it kept its direction
        assert!(((q - p).cross(p2(7.0, 4.0))).abs() < 1e-6);
        // only across: the height doesn't change
        let y = q.y;
        set(&mut a, 0, 1, From::Middles, Along::Across, 20.0);
        let q = a.doc.shapes[1].bbox().center();
        assert!((q.x - 70.0).abs() < 1e-6 && (q.y - y).abs() < 1e-9);
        // and one Undo step each
        assert_eq!(a.undo.len(), 2);
    }

    #[test]
    fn the_gap_between_edges_is_exact_for_boxes_circles_and_odd_shapes() {
        let tri = Shape::new(ShapeKind::Path(PathData::polyline(&[p2(0.0, 0.0), p2(30.0, 5.0), p2(5.0, 25.0)], true)), Xform::translate(120.0, 60.0), 0);
        for other in [rect(140.0, 70.0, 30.0, 20.0), hole(130.0, 90.0, 9.0), tri] {
            for along in [Along::Straight, Along::Across, Along::UpDown] {
                for v in [0.0, 3.0, 25.0] {
                    let mut a = app(vec![rect(50.0, 50.0, 40.0, 40.0), other.clone()]);
                    set(&mut a, 0, 1, From::Edges, along, v);
                }
            }
        }
        // parts that overlap are pulled apart
        let mut a = app(vec![rect(50.0, 50.0, 40.0, 40.0), rect(60.0, 52.0, 40.0, 40.0)]);
        set(&mut a, 0, 1, From::Edges, Along::Straight, 5.0);
        assert!(a.doc.shapes[1].bbox().min.x >= 70.0);
        // parts with the same middle too
        let mut a = app(vec![rect(50.0, 50.0, 40.0, 40.0), rect(50.0, 50.0, 10.0, 10.0)]);
        set(&mut a, 0, 1, From::Middles, Along::UpDown, 5.0);
    }

    #[test]
    fn a_hole_is_set_from_the_side_of_its_panel() {
        let mut a = app(vec![rect(50.0, 50.0, 100.0, 60.0), hole(10.0, 40.0, 3.0)]);
        // 8 mm from the left side of the panel to the hole's edge
        set(&mut a, 0, 1, From::Edges, Along::Across, 8.0);
        assert!((a.doc.shapes[1].bbox().min.x - 8.0).abs() < 1e-3);
        assert!((a.doc.shapes[1].bbox().center().y - 40.0).abs() < 0.01);
        // past the middle it's still counted from the left side
        a.set_distance(60.0).unwrap();
        assert!((a.doc.shapes[1].bbox().min.x - 60.0).abs() < 1e-3);
        assert!((a.distance_now().unwrap().size - 60.0).abs() < 1e-3);
    }

    #[test]
    fn what_lies_inside_moves_along_and_locked_parts_stay() {
        let mut a = app(vec![rect(50.0, 50.0, 40.0, 40.0), rect(120.0, 50.0, 40.0, 40.0), hole(125.0, 55.0, 4.0)]);
        let on_it = a.doc.shapes[2].bbox().center() - a.doc.shapes[1].bbox().center();
        set(&mut a, 0, 1, From::Edges, Along::Across, 10.0);
        assert!((a.doc.shapes[1].bbox().min.x - 80.0).abs() < 1e-6);
        assert!((a.doc.shapes[2].bbox().center() - a.doc.shapes[1].bbox().center()).dist(on_it) < 1e-9, "the hole is where it was on the part");
        a.doc.shapes[1].locked = true;
        assert!(a.set_distance(30.0).unwrap_err().contains("locked"));
        // clicking a third time starts over
        a.pick_distance(2);
        assert!(a.pair.moves.is_none() && a.distance_now().is_none());
    }
}
