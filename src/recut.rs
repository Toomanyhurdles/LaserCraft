//! Mark and recut: paint over the places a sheet wasn't cut through, and only those pieces of the cut lines are
//! burned again.
//!
//! What is painted belongs to the artboard it's on, and moves with it. It is kept as outlines (`Artboard::marks`)
//! that count from the artboard's corner. A recut job is made just like the whole one (same order, kerf, tabs and
//! place on the bed), then everything outside the paint is left out (see `gcode::build_job_placed`).

use crate::app::{App, Tool};
use crate::geom::*;
use crate::model::Document;
use crate::ops::{from_multipolygon, to_multipolygon};
use crate::theme;
use egui::{pos2, vec2, Color32, RichText, Stroke};
use geo::{BooleanOps, Buffer, Coord, LineString, MultiPolygon, Polygon};

/// The paint on a job: outlines in the job's own coordinates, and how those places are cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Recut {
    pub area: Vec<Vec<P2>>,
    pub how: How,
}

/// How marked places are cut, next to their layer's settings.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct How {
    pub passes: u32,
    /// Parts of the layer's speed and power (1 = the same).
    pub speed: f64,
    pub power: f64,
}

impl Default for How {
    fn default() -> Self {
        How { passes: 1, speed: 1.0, power: 1.0 }
    }
}

impl How {
    /// Kept sensible after reading the settings.
    pub fn sane(self) -> How {
        let ok = |v: f64| if v.is_finite() { v.clamp(0.1, 2.0) } else { 1.0 };
        How { passes: self.passes.clamp(1, 20), speed: ok(self.speed), power: ok(self.power) }
    }
    /// A layer's settings for a recut.
    pub fn apply(&self, c: &mut crate::model::CutSetting) {
        c.mode = crate::model::CutMode::Line;
        c.passes = self.passes.max(1) as _;
        c.speed *= self.speed;
        c.max_power = (c.max_power * self.power).min(100.0);
        c.min_power = (c.min_power * self.power).min(c.max_power);
    }
}

/// One brush stroke as an area: a line `r` mm to each side, with round ends.
fn stroke(pts: &[P2], r: f64) -> MultiPolygon<f64> {
    let mut line = simplify(pts, r * 0.05);
    if line.len() == 1 || line.iter().all(|p| p.dist(line[0]) < 1e-6) {
        // a click: a dot
        line = vec![line[0], line[0] + p2(r * 0.01, 0.0)];
    }
    LineString::from(line.iter().map(|p| Coord { x: p.x, y: p.y }).collect::<Vec<_>>()).buffer(r)
}

/// Paint with a brush of `r` mm (half its width), or wipe the paint off.
pub fn paint(area: &mut Vec<Vec<P2>>, pts: &[P2], r: f64, wipe: bool) {
    if pts.is_empty() || r <= 0.0 {
        return;
    }
    let (now, s) = (to_multipolygon(area), stroke(pts, r));
    let new = if wipe { now.difference(&s) } else { now.union(&s) };
    // crumbs left by the eraser are too small to see
    use geo::Area;
    let new = MultiPolygon(new.0.into_iter().filter(|p| p.unsigned_area() > r * r * 0.01).collect::<Vec<Polygon<f64>>>());
    *area = from_multipolygon(&new).iter().map(|l| simplify(l, r * 0.01)).filter(|l| l.len() > 3).collect();
}

/// The pieces of a line that lie in the paint. A closed line that's painted all round stays whole.
pub fn inside(line: &[P2], area: &[Vec<P2>]) -> Vec<Vec<P2>> {
    let bb = area.iter().flatten().fold(BBox::EMPTY, |mut b, p| {
        b.add(*p);
        b
    });
    if line.len() < 2 || bb.is_empty() || !BBox::from_points(line).intersects(&bb) {
        return Vec::new();
    }
    let edges: Vec<(P2, P2, BBox)> = area.iter().flat_map(|r| r.windows(2)).map(|w| (w[0], w[1], BBox::from_points(w))).collect();
    let mut out: Vec<Vec<P2>> = Vec::new();
    let mut run: Vec<P2> = Vec::new();
    let mut whole = true;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = b - a;
        if d.len() < 1e-9 {
            continue;
        }
        let sb = BBox::from_points(w);
        // where the edge of the paint crosses this piece of the line
        let mut cuts = vec![0.0, 1.0];
        if sb.intersects(&bb) {
            for (p, q, eb) in edges.iter().filter(|e| e.2.intersects(&sb)) {
                let _ = eb;
                let e = *q - *p;
                let k = d.cross(e);
                if k.abs() > 1e-12 {
                    let (t, u) = ((*p - a).cross(e) / k, (*p - a).cross(d) / k);
                    if (0.0..=1.0).contains(&u) && t > 0.0 && t < 1.0 {
                        cuts.push(t);
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        for t in cuts.windows(2) {
            if t[1] - t[0] < 1e-12 {
                continue;
            }
            if point_in_rings(a.lerp(b, (t[0] + t[1]) / 2.0), area) {
                if run.is_empty() {
                    run.push(a.lerp(b, t[0]));
                }
                run.push(a.lerp(b, t[1]));
            } else {
                whole = false;
                if !run.is_empty() {
                    out.push(std::mem::take(&mut run));
                }
            }
        }
    }
    if !run.is_empty() {
        out.push(run);
    }
    if !whole && is_closed(line) && out.len() > 1 && out[0][0].dist(line[0]) < 1e-9 && out.last().unwrap().last().unwrap().dist(line[0]) < 1e-9 {
        // one piece that goes over the line's own start
        let mut last = out.pop().unwrap();
        last.extend(out[0].iter().skip(1));
        out[0] = last;
    }
    // too short to be worth a burn
    out.retain(|l| polyline_length(l) >= 0.2);
    out
}

/// What a recut will burn, for the picture and the numbers.
pub struct Plan {
    key: (u64, u64, u64, How, usize),
    /// The lines, in the drawing area.
    pub lines: Vec<Vec<P2>>,
    pub length: f64,
    pub seconds: f64,
}

impl App {
    /// The selected artboard's paint.
    pub fn marks(&self) -> &[Vec<P2>] {
        self.doc.active().map(|b| b.marks.as_slice()).unwrap_or_default()
    }

    /// Paint (or wipe) on the artboard under the first point. Points are in the drawing area.
    pub fn paint_marks(&mut self, pts: &[P2], r: f64, wipe: bool) {
        let Some(first) = pts.first() else { return };
        let i = self.doc.board_at(*first).unwrap_or(self.doc.board);
        self.pick_board(i);
        let Some(at) = self.doc.boards.get(i).map(|b| b.at) else { return };
        if wipe && self.doc.boards[i].marks.is_empty() {
            return;
        }
        self.checkpoint();
        let pts: Vec<P2> = pts.iter().map(|p| *p - at).collect();
        paint(&mut self.doc.boards[i].marks, &pts, r, wipe);
    }

    pub fn clear_marks(&mut self) {
        if self.marks().is_empty() {
            return;
        }
        self.checkpoint();
        let i = self.doc.board;
        self.doc.boards[i].marks.clear();
    }

    /// The paint for the job being made (`burn_doc`): on the bed, like the shapes.
    pub fn recut_for(&self, d: &mut Document) {
        if let (true, Some(b)) = (self.recutting, self.doc.active()) {
            let by = b.at + self.to_bed();
            d.recut = Some(Recut { area: b.marks.iter().map(|l| l.iter().map(|p| *p + by).collect()).collect(), how: self.settings.recut.sane() });
        }
    }

    /// Work out what a recut burns, when something changed.
    pub fn recut_plan(&mut self) -> Option<&Plan> {
        if self.marks().is_empty() {
            self.recut_plan = None;
            return None;
        }
        let sum = self.marks().iter().flatten().fold(self.marks().len() as u64, |h, p| (h.rotate_left(5) ^ p.x.to_bits()).wrapping_mul(0x517c_c1b7_2722_0a95) ^ p.y.to_bits());
        let key = (self.rev, self.content_rev, sum, self.settings.recut, self.doc.board);
        if self.recut_plan.as_ref().is_none_or(|p| p.key != key) {
            self.recutting = true;
            let job = self.design_job();
            self.recutting = false;
            let back = P2::default() - self.to_bed();
            let mut lines: Vec<Vec<P2>> = Vec::new();
            for m in job.moves.iter().filter(|m| m.power > 0.0) {
                let (a, b) = (m.from + back, m.to + back);
                match lines.last_mut().filter(|l| l.last().is_some_and(|p| p.dist(a) < 1e-6)) {
                    Some(l) => l.push(b),
                    None => lines.push(vec![a, b]),
                }
            }
            self.recut_plan = Some(Plan { key, lines, length: job.cut_length, seconds: job.seconds });
        }
        self.recut_plan.as_ref()
    }

    /// Why a recut can't be done now. `None`: it can.
    pub fn why_no_recut(&mut self) -> Option<String> {
        if self.marks().is_empty() {
            return Some("Paint over the places that weren't cut through first.".into());
        }
        if self.rotary_on() {
            return Some("Marked places can't be recut with the rotary on.".into());
        }
        if self.recut_plan().is_none_or(|p| p.lines.is_empty()) {
            return Some("There is no cut line under the paint. (Only lines are cut again, not fills or pictures.)".into());
        }
        None
    }

    /// Burn the marked places. The user has said the sheet is where it was.
    pub fn recut(&mut self, ctx: &egui::Context) {
        self.win_recut = false;
        self.recutting = true;
        let selected = std::mem::take(&mut self.cut_selected);
        self.run(crate::actions::Action::LaserStart, ctx);
        self.cut_selected = selected;
        self.recutting = false;
        // a recut doesn't make a sheet done, and doesn't go on to the next one
        self.work.recut = self.work.board.take().is_some();
    }
}

/// The options bar while the tool is on. True when Recut is pressed.
pub fn options(ui: &mut egui::Ui, app: &mut App) -> bool {
    let weak = theme::colors(ui.visuals().dark_mode).weak;
    let o = &mut app.opts;
    ui.selectable_value(&mut o.mark_wipe, false, "Paint").on_hover_text("Paint over the places that weren't cut through");
    ui.selectable_value(&mut o.mark_wipe, true, "Erase").on_hover_text("Wipe paint off (or hold Alt while you paint)");
    ui.label("Brush");
    ui.add(egui::Slider::new(&mut o.mark_brush, 6.0..=80.0).show_value(false)).on_hover_text("How wide the brush is on the screen: zoom in to paint more exactly");
    let any = !app.marks().is_empty();
    if ui.add_enabled(any, egui::Button::new("Clear")).on_hover_text("Take all the paint off this artboard").clicked() {
        app.clear_marks();
    }
    ui.separator();
    let u = app.settings.units;
    let text = match app.recut_plan() {
        None => "Paint over the places that weren't cut through.".to_string(),
        Some(p) if p.lines.is_empty() => "No cut line under the paint.".to_string(),
        Some(p) => format!("{} place{} · {} to cut again", p.lines.len(), if p.lines.len() == 1 { "" } else { "s" }, crate::panels::long_len(u, p.length)),
    };
    ui.label(RichText::new(text).color(weak));
    let ready = app.recut_plan().is_some_and(|p| !p.lines.is_empty());
    ui.add_enabled(ready, egui::Button::new(RichText::new("Recut\u{2026}").strong().color(if ready { Color32::WHITE } else { weak })).fill(if ready { theme::START } else { Color32::TRANSPARENT })).on_hover_text("Cut only the marked places again. You're asked to check first").clicked()
}

/// The question before a recut: is the sheet still where it was, and how should it be cut?
pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if !app.win_recut {
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let (mut go, mut cancel, mut save) = (false, false, false);
    let u = app.settings.units;
    let name = app.doc.active().map(|b| b.name.clone()).unwrap_or_default();
    let many = app.doc.boards.len() > 1;
    let why = app.why_no_recut();
    let plan = app.recut_plan().map(|p| (p.lines.len(), p.length, p.seconds)).unwrap_or((0, 0.0, 0.0));
    let from = app.settings.job_start.from;
    let connected = app.laser.connected || app.settings.device.controller.is_usb_laser();
    egui::Window::new("Recut marked places").open(&mut open).collapsible(false).resizable(false).default_width(400.0).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.set_max_width(400.0);
        ui.label(RichText::new(format!("{}{} place{}, {} in all. About {}.", if many { format!("\u{201c}{name}\u{201d}: ") } else { String::new() }, plan.0, if plan.0 == 1 { "" } else { "s" }, crate::panels::long_len(u, plan.1), crate::app::fmt_time(plan.2))).strong());
        ui.add_space(4.0);
        egui::Frame::new().fill(theme::PAUSE.gamma_multiply(0.22)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
            ui.label(RichText::new("Is the sheet still exactly where it was?").strong());
            ui.label("If the sheet or the loose parts have moved, the cut won't land in the same line.");
            if from == crate::gcode::StartFrom::CurrentPosition {
                ui.label("Your jobs start from the current position: first put the head back where it was when you pressed Start.");
            }
        });
        ui.add_space(6.0);
        let h = &mut app.settings.recut;
        egui::Grid::new("recut_how").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.label("Passes");
            save |= ui.add(crate::settings::num(&mut h.passes).range(1..=20)).on_hover_text("How many times the marked places are cut").changed();
            ui.end_row();
            let mut part = |ui: &mut egui::Ui, name: &str, v: &mut f64, tip: &str| {
                ui.label(name);
                let mut pc = (*v * 100.0).round();
                if ui.add(crate::settings::num(&mut pc).range(10.0..=200.0).speed(1.0).suffix(" %")).on_hover_text(tip).changed() {
                    *v = pc / 100.0;
                    save = true;
                }
                ui.end_row();
            };
            part(ui, "Speed", &mut h.speed, "100 % is the layer's own speed. Lower is slower, and cuts deeper");
            part(ui, "Power", &mut h.power, "100 % is the layer's own power");
        });
        ui.label(RichText::new("Compared with the layer's own settings. Fills and pictures aren't burned again.").size(11.0).weak());
        if let Some(w) = &why {
            ui.colored_label(theme::STOP, w);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let label = if connected { "Start recut" } else { "Show it in the preview" };
            go = ui.add_enabled(why.is_none(), egui::Button::new(RichText::new(label).strong().color(Color32::WHITE)).fill(theme::START).min_size(vec2(130.0, 32.0))).on_hover_text(if connected { "The laser starts now" } else { "No laser is connected" }).clicked();
            cancel = ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 32.0))).clicked();
        });
    });
    if save {
        app.save_settings(now);
    }
    if go {
        app.recut(ctx);
    } else if cancel || !open {
        app.win_recut = false;
    }
}

const PAINT: Color32 = Color32::from_rgb(255, 196, 0);
const AGAIN: Color32 = Color32::from_rgb(230, 60, 20);

/// The paint on every artboard, and on the selected one the lines that will be cut again.
pub fn draw(app: &mut App, painter: &egui::Painter, to: &dyn Fn(P2) -> egui::Pos2) {
    use geo::TriangulateEarcut;
    let on = app.tool == Tool::Recut;
    let color = PAINT.gamma_multiply(if on { 0.45 } else { 0.28 });
    for b in app.doc.boards.iter().filter(|b| !b.marks.is_empty()) {
        let mut mesh = egui::Mesh::default();
        for p in &to_multipolygon(&b.marks).0 {
            for t in p.earcut_triangles_iter() {
                let k = mesh.vertices.len() as u32;
                for c in [t.v1(), t.v2(), t.v3()] {
                    mesh.colored_vertex(to(p2(c.x, c.y) + b.at), color);
                }
                mesh.add_triangle(k, k + 1, k + 2);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    if let Some(p) = app.recut_plan() {
        for l in &p.lines {
            painter.add(egui::Shape::line(l.iter().map(|q| to(*q)).collect(), Stroke::new(if on { 4.0 } else { 2.5 }, AGAIN)));
        }
    }
}

/// The stroke being painted, and the brush under the mouse.
pub fn draw_brush(app: &App, painter: &egui::Painter, at: Option<egui::Pos2>, pts: &[egui::Pos2], wipe: bool) {
    let (w, c) = (app.opts.mark_brush, if wipe { Color32::from_gray(150) } else { PAINT });
    if let Some(first) = pts.first() {
        let c = c.gamma_multiply(0.55);
        if pts.len() > 1 {
            painter.add(egui::Shape::line(pts.to_vec(), Stroke::new(w, c)));
        } else {
            painter.circle_filled(*first, w / 2.0, c);
        }
    }
    if let Some(p) = at {
        painter.circle_stroke(p, w / 2.0, Stroke::new(1.5, c));
        painter.circle_stroke(p, w / 2.0 + 1.0, Stroke::new(1.0, Color32::from_black_alpha(90)));
        if wipe {
            painter.line_segment([pos2(p.x - 4.0, p.y), pos2(p.x + 4.0, p.y)], Stroke::new(1.5, c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::Artboard;
    use crate::model::*;

    fn square(at: P2, s: f64) -> Shape {
        Shape::new(ShapeKind::Rect { w: s, h: s, cr: 0.0 }, Xform::translate(at.x, at.y), 0)
    }

    #[test]
    fn only_the_painted_piece_of_a_line_is_left() {
        let mut area = Vec::new();
        paint(&mut area, &[p2(20.0, 0.0), p2(40.0, 0.0)], 2.0, false);
        let got = inside(&[p2(0.0, 0.0), p2(100.0, 0.0)], &area);
        assert_eq!(got.len(), 1);
        assert!((got[0][0].x - 18.0).abs() < 0.05 && (got[0].last().unwrap().x - 42.0).abs() < 0.05, "{got:?}");
        // wiping the middle leaves two pieces
        paint(&mut area, &[p2(30.0, -5.0), p2(30.0, 5.0)], 1.0, true);
        let got = inside(&[p2(0.0, 0.0), p2(100.0, 0.0)], &area);
        assert_eq!(got.len(), 2);
        assert!((polyline_length(&got[0]) - 11.0).abs() < 0.1);
        // a line that passes beside the paint isn't touched
        assert!(inside(&[p2(0.0, 5.0), p2(100.0, 5.0)], &area).is_empty());
        // wiping everything leaves nothing
        paint(&mut area, &[p2(0.0, 0.0), p2(100.0, 0.0)], 5.0, true);
        assert!(area.is_empty());
    }

    #[test]
    fn a_closed_line_is_joined_over_its_start_or_stays_whole() {
        let sq = vec![p2(0.0, 0.0), p2(10.0, 0.0), p2(10.0, 10.0), p2(0.0, 10.0), p2(0.0, 0.0)];
        let mut corner = Vec::new();
        paint(&mut corner, &[p2(0.0, 0.0)], 3.0, false);
        let got = inside(&sq, &corner);
        assert_eq!(got.len(), 1, "one piece around the corner: {got:?}");
        assert!((polyline_length(&got[0]) - 6.0).abs() < 0.1);
        let mut all = Vec::new();
        paint(&mut all, &[p2(-5.0, 5.0), p2(15.0, 5.0)], 20.0, false);
        let got = inside(&sq, &all);
        assert_eq!(got.len(), 1);
        assert!(is_closed(&got[0]));
        assert!((polyline_length(&got[0]) - 40.0).abs() < 1e-6);
    }

    fn app() -> App {
        let mut app = App::new(Default::default());
        app.settings.device.width = 300.0;
        app.settings.device.height = 200.0;
        app.doc.boards = vec![Artboard::new("One", P2::default(), 300.0, 200.0), Artboard::new("Two", p2(400.0, 0.0), 300.0, 200.0)];
        app.doc.cuts = vec![CutSetting { speed: 20.0, max_power: 50.0, min_power: 40.0, passes: 3, ..CutSetting::new(0) }, CutSetting { mode: CutMode::Fill, ..CutSetting::new(1) }];
        app.doc.shapes = vec![square(p2(450.0, 50.0), 40.0), square(p2(550.0, 50.0), 40.0), Shape { layer: 1, ..square(p2(450.0, 50.0), 20.0) }];
        app
    }

    #[test]
    fn a_recut_burns_the_marked_places_where_they_were() {
        let mut app = app();
        // the left side of the first square on the second artboard
        app.paint_marks(&[p2(430.0, 40.0), p2(430.0, 60.0)], 2.0, false);
        assert_eq!(app.doc.board, 1, "painting selects the artboard");
        let whole = app.design_job();
        assert!(whole.moves.iter().any(|m| m.layer == 1), "the whole job has the fill");
        assert!(whole.moves.iter().filter(|m| m.power > 0.0).count() > 8);
        app.settings.recut = How { passes: 2, speed: 0.5, power: 1.2 };
        app.recutting = true;
        let job = app.design_job();
        app.recutting = false;
        let burned: Vec<_> = job.moves.iter().filter(|m| m.power > 0.0).collect();
        assert_eq!(burned.len(), 2, "one piece, two passes");
        for m in &burned {
            // on the bed: the artboard's corner is the bed's
            assert!((m.from.x - 30.0).abs() < 1e-6 && (m.to.x - 30.0).abs() < 1e-6);
            assert!((m.from.y.min(m.to.y) - 38.0).abs() < 0.05 && (m.from.y.max(m.to.y) - 62.0).abs() < 0.05);
            assert_eq!((m.layer, m.speed), (0, 10.0));
            assert!((m.power - 0.6).abs() < 1e-6);
        }
        let plan = app.recut_plan().unwrap();
        assert!(plan.lines.iter().flatten().all(|p| (p.x - 430.0).abs() < 1e-6), "drawn where the shape is");
        // a normal job isn't changed by the paint
        assert_eq!(app.design_job().moves.len(), whole.moves.len());
    }

    #[test]
    fn a_job_placed_by_its_corner_is_recut_in_the_same_place() {
        let mut app = app();
        app.paint_marks(&[p2(530.0, 50.0)], 3.0, false);
        // "start from" puts the whole job's corner at a point: the recut must use the whole job's corner too
        let place = crate::gcode::Placement { target: Some(p2(10.0, 10.0)), anchor: [0, 0], ..crate::gcode::Placement::absolute(&app.settings.device) };
        let whole = app.machine_job_at(&place);
        app.recutting = true;
        let again = app.machine_job_at(&place);
        app.recutting = false;
        let (a, b) = (crate::lasers::box_of(&whole), crate::lasers::box_of(&again));
        assert!((a[0].x - 10.0).abs() < 1e-6);
        // the marked side lies 100 mm to the right of the whole job's left side
        assert!((b[0].x - 110.0).abs() < 1e-6 && (b[0].y - 27.0).abs() < 0.05, "{b:?}");
    }

    #[test]
    fn paint_is_saved_moves_with_its_artboard_and_can_be_undone() {
        let mut app = app();
        app.paint_marks(&[p2(430.0, 40.0), p2(430.0, 60.0)], 2.0, false);
        let marks = app.doc.boards[1].marks.clone();
        let bytes = crate::burn::save(&app.doc, &[]).unwrap();
        let back = crate::burn::load(&bytes).unwrap().doc;
        assert_eq!(back.boards[1].marks.len(), marks.len());
        assert!(back.boards[1].marks[0].iter().zip(&marks[0]).all(|(a, b)| a.dist(*b) < 1e-3));
        assert!(back.boards[0].marks.is_empty());
        // a wider sheet that grows to the left keeps the paint on the shape
        app.doc.resize_boards(&[(1, 400.0, 200.0)], [2, 0]);
        let at = app.doc.boards[1].at;
        assert_ne!(at.x, 400.0);
        let left = app.doc.boards[1].marks[0].iter().map(|p| p.x + at.x).fold(f64::MAX, f64::min);
        assert!((left - 428.0).abs() < 0.05, "{left}");
        app.clear_marks();
        assert!(app.marks().is_empty() && app.why_no_recut().is_some());
    }

    #[test]
    fn a_recut_needs_a_line_under_the_paint() {
        let mut app = app();
        app.paint_marks(&[p2(650.0, 150.0)], 3.0, false);
        assert!(app.why_no_recut().unwrap().contains("no cut line"));
        // on a fill only
        app.clear_marks();
        app.paint_marks(&[p2(450.0, 50.0)], 3.0, false);
        assert!(app.why_no_recut().unwrap().contains("no cut line"));
        app.paint_marks(&[p2(430.0, 50.0)], 3.0, false);
        assert_eq!(app.why_no_recut(), None);
    }
}
