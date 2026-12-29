//! Pieces shared by the menus and toolbars: icon buttons, the active tool's options bar, the logo and the
//! window's own title-bar buttons.

use crate::actions::Action;
use crate::app::{App, ArcMode, Tool};
use crate::icons::{self, Pal};
use crate::theme::{self, ACCENT};
use egui::{vec2, Color32, Id, Rect, Sense, Stroke, Ui};

pub fn pal(ui: &Ui, active: bool, enabled: bool) -> Pal {
    let dark = ui.visuals().dark_mode;
    let c = theme::colors(dark);
    let mut fg = if active { ACCENT } else { c.icon };
    let mut accent = ACCENT;
    if !enabled {
        fg = fg.gamma_multiply(0.35);
        accent = accent.gamma_multiply(0.35);
    }
    Pal { fg, accent, soft: if enabled { c.accent_soft } else { Color32::TRANSPARENT } }
}

pub fn small_icon_button(ui: &mut Ui, app: &App, a: Action, size: f32) -> bool {
    let enabled = app.enabled(a);
    let (rect, resp) = ui.allocate_exact_size(vec2(size + 8.0, size + 8.0), if enabled { Sense::click() } else { Sense::hover() });
    let c = theme::colors(ui.visuals().dark_mode);
    if resp.hovered() && enabled {
        ui.painter().rect_filled(rect, 6.0, c.hover);
    }
    icons::paint(ui.painter(), rect.shrink(4.0), a.icon(), &pal(ui, app.is_active(a), enabled));
    resp.on_hover_text(app.tooltip(a)).clicked()
}

/// Does this tool have an options bar?
pub fn has_options(tool: Tool) -> bool {
    matches!(tool, Tool::Rect | Tool::Polygon | Tool::Star | Tool::Arc | Tool::Fillet | Tool::Wand | Tool::Lasso | Tool::Nodes | Tool::Line | Tool::Pen | Tool::Trim | Tool::Relate | Tool::MirrorLine | Tool::Warp | Tool::Recut)
}

/// Options for the active tool, in a slim bar under the toolbars.
pub fn tool_options(ui: &mut Ui, app: &mut App) {
    let tool = app.tool;
    if !has_options(tool) {
        return;
    }
    let c = theme::colors(ui.visuals().dark_mode);
    // wraps onto more rows when the window is narrow, so no control is ever cut off (the most used ones come
    // first)
    ui.horizontal_wrapped(|ui| {
        let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        icons::paint(ui.painter(), ir, tool.action().icon(), &pal(ui, true, true));
        ui.label(egui::RichText::new(tool.action().label()).strong());
        ui.separator();
        let u = app.settings.units;
        let o = &mut app.opts;

        match tool {
            Tool::Rect => {
                ui.label("Corner radius");
                ui.add(mm(u, &mut o.rect_radius, 500.0));
                ui.label(egui::RichText::new("Shift = square · Ctrl = from center").color(c.weak).size(11.0));
            }
            Tool::Polygon => {
                ui.label("Sides");
                ui.add(crate::settings::num(&mut o.poly_sides).range(3..=crate::sketch::POLYGON_MAX_SIDES));
                ui.label("Corner radius");
                ui.add(mm(u, &mut o.poly_radius, 500.0));
            }
            Tool::Star => {
                ui.label("Points");
                ui.add(crate::settings::num(&mut o.star_points).range(3..=crate::sketch::STAR_MAX_POINTS));
                ui.label("Ratio");
                ui.add(crate::settings::num(&mut o.star_ratio).range(0.05..=1.0).speed(0.05).max_decimals(2));
                ui.label("Bulge");
                ui.add(crate::settings::num(&mut o.star_bulge).range(0.0..=1.0).speed(0.05).max_decimals(2));
                ui.label("Corner radius");
                ui.add(mm(u, &mut o.star_radius, 200.0));
            }
            Tool::Arc => {
                for m in ArcMode::ALL {
                    ui.selectable_value(&mut o.arc_mode, m, m.label());
                }
                if o.arc_mode == ArcMode::Center {
                    ui.checkbox(&mut o.arc_ccw, "Counter-clockwise");
                }
                let hint = match o.arc_mode {
                    ArcMode::ThreePoint => "Click start, end, then a point the arc passes through",
                    ArcMode::Center => "Click center, start, then end",
                    ArcMode::Tangent => "Click the end of a line to continue it smoothly, then the arc end",
                };
                ui.label(egui::RichText::new(hint).color(c.weak).size(11.0));
            }
            Tool::Fillet => {
                egui::ComboBox::from_id_salt("fillet_kind").selected_text(o.fillet.kind.label()).show_ui(ui, |ui| {
                    for k in crate::sketch::FilletKind::ALL {
                        ui.selectable_value(&mut o.fillet.kind, k, k.label());
                    }
                });
                use crate::sketch::FilletKind::*;
                match o.fillet.kind {
                    Round => {
                        ui.label("Radius");
                        ui.add(mm(u, &mut o.fillet.d1, 500.0));
                    }
                    Conic => {
                        ui.label("Size");
                        ui.add(mm(u, &mut o.fillet.d1, 500.0));
                        ui.label("Shape (ρ)");
                        ui.add(egui::Slider::new(&mut o.fillet.rho, 0.05..=0.95));
                    }
                    ChamferEqual => {
                        ui.label("Distance");
                        ui.add(mm(u, &mut o.fillet.d1, 500.0));
                    }
                    ChamferTwo => {
                        ui.label("Distance 1");
                        ui.add(mm(u, &mut o.fillet.d1, 500.0));
                        ui.label("Distance 2");
                        ui.add(mm(u, &mut o.fillet.d2, 500.0));
                    }
                    ChamferAngle => {
                        ui.label("Distance");
                        ui.add(mm(u, &mut o.fillet.d1, 500.0));
                        ui.label("Angle");
                        ui.add(crate::settings::num(&mut o.fillet.angle_deg).range(1.0..=89.0).suffix("°"));
                    }
                }
            }
            Tool::Wand | Tool::Lasso => {
                for m in crate::wand::SelMode::ALL {
                    ui.selectable_value(&mut o.sel_mode, m, m.label());
                }
                ui.separator();
                // the actions first, so they're always in reach
                let has_sel = app.image_sel.is_some();
                if ui.add_enabled(has_sel, egui::Button::new(egui::RichText::new("Selection to Outline").strong())).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(Id::unique("run_action"), Action::SelectionToPath));
                }
                if ui.add_enabled(has_sel, egui::Button::new("Clear")).clicked() {
                    app.image_sel = None;
                }
                ui.separator();
                let o = &mut app.opts;
                if tool == Tool::Wand {
                    keep_together(ui, 280.0);
                    ui.label("Tolerance");
                    ui.add(egui::Slider::new(&mut o.wand_tol, 0..=255));
                    ui.checkbox(&mut o.wand_contiguous, "Contiguous");
                } else {
                    ui.checkbox(&mut o.lasso_magnetic, "Magnetic (snap to edges)");
                }
                ui.separator();
                // edge clean-up, applied live to the selection you see and to Selection to Outline
                let before = o.wand_refine;
                ui.spacing_mut().slider_width = 70.0;
                let r = &mut o.wand_refine;
                keep_together(ui, 215.0);
                ui.label("Smooth").on_hover_text("Round off ragged, noisy edges (blur radius in pixels)");
                ui.add(egui::Slider::new(&mut r.smooth, 0.0..=12.0).step_by(1.0).max_decimals(0));
                keep_together(ui, 215.0);
                ui.label("Grow").on_hover_text("Grow (+) or shrink (−) the selection, in pixels");
                ui.add(egui::Slider::new(&mut r.grow, -20..=20));
                keep_together(ui, 215.0);
                ui.label("Specks").on_hover_text("Ignore islands and fill holes smaller than this many pixels across");
                ui.add(egui::Slider::new(&mut r.speckle, 0.0..=40.0).step_by(1.0).max_decimals(0));
                keep_together(ui, 215.0);
                ui.label("Curves").on_hover_text("Smooth the outline into curves (0 = pixel steps)");
                ui.add(egui::Slider::new(&mut r.curves, 0.0..=4.0).step_by(1.0).max_decimals(0));
                if ui.small_button("Reset").on_hover_text("Back to the default clean-up").clicked() {
                    *r = Default::default();
                }
                if ui.small_button("Raw").on_hover_text("Exactly the selected pixels, no clean-up").clicked() {
                    *r = crate::wand::Refine::RAW;
                }
                if o.wand_refine != before {
                    let refine = o.wand_refine;
                    if let Some(sel) = app.image_sel.as_mut() {
                        sel.update_outline(&refine);
                    }
                }
            }
            Tool::Nodes => {
                for a in [Action::NodeSmooth, Action::NodeCorner, Action::NodeLine, Action::NodeCurve, Action::NodeInsert, Action::NodeBreak, Action::Delete] {
                    if small_icon_button(ui, app, a, 16.0) {
                        ui.ctx().data_mut(|d| d.insert_temp(Id::unique("run_action"), a));
                    }
                }
                ui.label(egui::RichText::new(format!("{} selected · Shift-click adds · Alt-drag lasso · scroll over a point to grow", app.canvas.nodes.len())).color(c.weak).size(11.0));
            }
            Tool::Line | Tool::Pen => {
                let on = app.current_layer == crate::model::CONSTRUCTION_LAYER;
                if ui.selectable_label(on, "Construction").on_hover_text("Draw construction lines: used for sketching, snaps, relations and mirror lines, never burned (Q)").clicked() {
                    app.toggle_construction();
                }
                ui.label(egui::RichText::new("Shift locks horizontal / 45° / vertical · smart-guide snaps become relations · Enter or double-click finishes").color(c.weak).size(11.0));
            }
            Tool::Relate => {
                let picks = app.canvas.rel_picks.clone();
                let names: Vec<&str> = picks
                    .iter()
                    .map(|e| match e {
                        crate::relations::Ent::Pt { .. } => "node",
                        crate::relations::Ent::Center { .. } => "center",
                        crate::relations::Ent::Line { .. } => "line",
                        crate::relations::Ent::Circle { .. } => "circle",
                    })
                    .collect();
                ui.label(if names.is_empty() { "Pick one or two items".to_string() } else { format!("Picked: {}", names.join(" + ")) });
                let kinds = crate::relations::applicable(&picks);
                for k in crate::relations::RelKind::ALL.into_iter().filter(|k| !k.is_dimension()) {
                    if ui.add_enabled(kinds.contains(&k), egui::Button::new(format!("{} {}", k.glyph(), k.label()))).clicked() {
                        app.add_relation(k);
                    }
                }
                if !picks.is_empty() && ui.button("Clear").clicked() {
                    app.canvas.rel_picks.clear();
                }
                ui.label(egui::RichText::new(format!("{} relation(s) in this project", app.doc.relations.len())).color(c.weak).size(11.0));
            }
            Tool::MirrorLine => {
                ui.label(egui::RichText::new(if app.sel.is_empty() { "Select the shapes to mirror first (Select tool), then come back and click the mirror line" } else { "Click a straight edge or construction line to make mirrored copies (or, like LightBurn, select the shapes and then the line last before pressing Mirror Line)" }).color(c.weak).size(11.0));
            }
            Tool::Trim => {
                ui.label(egui::RichText::new("The red piece is what will be removed").color(c.weak).size(11.0));
            }
            Tool::Recut => {
                if crate::recut::options(ui, app) {
                    let ctx = ui.ctx().clone();
                    app.run(Action::LaserRecut, &ctx);
                }
            }
            Tool::Warp => {
                use crate::warp::WarpKind;
                let w = &mut app.warp;
                for k in WarpKind::ALL {
                    if ui.selectable_label(w.kind == k, k.label()).clicked() {
                        w.kind = k;
                    }
                }
                if w.kind.uses_amount() {
                    keep_together(ui, 200.0);
                    ui.label("Amount");
                    ui.add(egui::Slider::new(&mut w.amount, -1.0..=1.0).show_value(true));
                }
                if ui.button("Reset").clicked() {
                    *w = crate::warp::Warp { kind: w.kind, ..Default::default() };
                }
                let apply = ui.button(egui::RichText::new("Apply").strong()).clicked();
                ui.label(egui::RichText::new(if matches!(w.kind, WarpKind::Perspective | WarpKind::Mesh) { "Drag the handles" } else { "Drag the handle or the slider" }).color(c.weak).size(11.0));
                if apply {
                    let now = ui.input(|i| i.time);
                    let sel = app.sel.clone();
                    let warp = app.warp.clone();
                    app.checkpoint();
                    let (n, texts) = crate::warp::apply(&mut app.doc, &sel, &warp);
                    app.touch();
                    app.set_tool(Tool::Select);
                    if n == 1 && texts == 0 && crate::warp::editable_text(&app.doc, &sel).is_some() {
                        app.toast("Text warped. It's still text: change the words or font in Properties, or remove the warp there.", now);
                    } else if texts > 0 {
                        app.toast(format!("Warped {n} shape(s). {texts} text(s) became outlines: the words can't be edited any more (Undo brings them back). Warp one text on its own to keep it editable."), now);
                    } else {
                        app.toast(format!("Warped {n} shape(s)."), now);
                    }
                }
            }
            _ => {}
        }
    });
}

/// In the wrapping options bar: start a new row unless `w` points still fit, so a label stays with its slider.
fn keep_together(ui: &mut Ui, w: f32) {
    if ui.available_size_before_wrap().x < w {
        ui.end_row();
    }
}

fn mm(u: crate::settings::Units, v: &mut f64, max: f64) -> egui::DragValue<'_> {
    u.len(v, 0.0, max, 0.1)
}

/// The LaserCraft icon (packaging/icons), loaded once as a texture.
pub fn logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = Id::unique("lasercraft_logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let img = image::load_from_memory(include_bytes!("../packaging/icons/lasercraft-64.png")).map(|i| i.to_rgba8()).ok();
    let color = match img {
        Some(i) => egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()),
        None => egui::ColorImage::new([1, 1], vec![crate::theme::ACCENT_DEEP]),
    };
    let t = ctx.load_texture("lasercraft_logo", color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Window icon for the title bar / taskbar.
pub fn window_icon() -> Option<egui::IconData> {
    let i = image::load_from_memory(include_bytes!("../packaging/icons/lasercraft-256.png")).ok()?.to_rgba8();
    Some(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() })
}

/// Is LaserCraft drawing its own title row (desktop, unless "Use the system title bar" is on)?
pub fn own_title_bar(app: &App) -> bool {
    !cfg!(target_arch = "wasm32") && !app.settings.system_title_bar
}

/// Minimize, maximize / restore and close, at the right end of the tab row.
pub fn window_buttons(ui: &mut Ui) {
    let c = theme::colors(ui.visuals().dark_mode);
    let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    // right to left: close, maximize, minimize
    for kind in 0..3 {
        let (r, resp) = ui.allocate_exact_size(vec2(38.0, 26.0), Sense::click());
        let hover = resp.hovered();
        if hover {
            let fill = if kind == 0 { Color32::from_rgb(200, 40, 50) } else { c.hover };
            ui.painter().rect_filled(r, 4.0, fill);
        }
        let ink = if hover && kind == 0 { Color32::WHITE } else { c.text };
        let s = Stroke::new(1.2, ink);
        let m = r.center();
        let p = ui.painter();
        match kind {
            0 => {
                p.line_segment([m + vec2(-5.0, -5.0), m + vec2(5.0, 5.0)], s);
                p.line_segment([m + vec2(-5.0, 5.0), m + vec2(5.0, -5.0)], s);
            }
            1 if maximized => {
                p.rect_stroke(Rect::from_center_size(m + vec2(-1.5, 1.5), vec2(8.0, 8.0)), 0.0, s, egui::StrokeKind::Middle);
                p.line_segment([m + vec2(-2.5, -4.5), m + vec2(5.5, -4.5)], s);
                p.line_segment([m + vec2(5.5, -4.5), m + vec2(5.5, 3.5)], s);
            }
            1 => {
                p.rect_stroke(Rect::from_center_size(m, vec2(10.0, 10.0)), 0.0, s, egui::StrokeKind::Middle);
            }
            _ => {
                p.line_segment([m + vec2(-5.0, 0.0), m + vec2(5.0, 0.0)], s);
            }
        }
        let tip = ["Close", if maximized { "Restore" } else { "Maximize" }, "Minimize"][kind];
        if resp.on_hover_text(tip).clicked() {
            let cmd = match kind {
                0 => egui::ViewportCommand::Close,
                1 => egui::ViewportCommand::Maximized(!maximized),
                _ => egui::ViewportCommand::Minimized(true),
            };
            ui.ctx().send_viewport_cmd(cmd);
        }
    }
}

/// Without the system's window frame, the window is resized by dragging its edges (a few pixels wide).
pub fn edge_resize(ctx: &egui::Context, app: &App) {
    if !own_title_bar(app) || cfg!(target_os = "macos") {
        return;
    }
    use egui::viewport::ResizeDirection as D;
    let (maximized, pos, pressed) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false), i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let Some(p) = pos else { return };
    if maximized {
        return;
    }
    let r = ctx.content_rect();
    let e = 5.0;
    let (l, rt, t, b) = (p.x - r.left() < e, r.right() - p.x < e, p.y - r.top() < e, r.bottom() - p.y < e);
    let dir = match (l, rt, t, b) {
        (true, _, true, _) => D::NorthWest,
        (_, true, true, _) => D::NorthEast,
        (true, _, _, true) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        (true, ..) => D::West,
        (_, true, ..) => D::East,
        (_, _, true, _) => D::North,
        (_, _, _, true) => D::South,
        _ => return,
    };
    let icon = match dir {
        D::North | D::South => egui::CursorIcon::ResizeVertical,
        D::East | D::West => egui::CursorIcon::ResizeHorizontal,
        D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
    };
    ctx.set_cursor_icon(icon);
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}
