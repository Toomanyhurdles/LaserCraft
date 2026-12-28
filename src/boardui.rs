//! Artboards on screen: the panel with the list, their labels and frames in the drawing area, and the choice of
//! which one burns. (What artboards are and do: boards.rs.)

use crate::actions::Action;
use crate::app::App;
use crate::geom::*;
use crate::icons::Icon;
use crate::panels::icon_button;
use crate::geom::fmt_num;
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};

pub const DONE: Color32 = Color32::from_rgb(24, 128, 66);
const DONE_DARK: Color32 = Color32::from_rgb(80, 205, 120);

fn done_ink(dark: bool) -> Color32 {
    if dark {
        DONE_DARK
    } else {
        DONE
    }
}

/// A name cut to a width, with … when it doesn't fit.
pub fn fitted(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

/// The Artboards panel: the list, then the selected one's name, size and settings.
pub fn panel(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    let now = ui.input(|i| i.time);
    let col = theme::colors(ui.visuals().dark_mode);
    let dark = ui.visuals().dark_mode;
    ui.horizontal(|ui| {
        for (a, icon) in [(Action::NewBoard, Icon::NewBoard), (Action::DuplicateBoard, Icon::DuplicateBoard), (Action::DeleteBoard, Icon::Delete), (Action::AddBoards, Icon::AddBoards), (Action::TidyBoards, Icon::TidyBoards)] {
            if ui.add_enabled_ui(app.enabled(a), |ui| icon_button(ui, icon, 18.0)).inner.on_hover_text(app.tooltip(a)).clicked() {
                run.push(a);
            }
        }
        let i = app.doc.board;
        for (icon, up, can) in [(Icon::ArrowUp, true, i > 0), (Icon::ArrowDown, false, i + 1 < app.doc.boards.len())] {
            if ui.add_enabled_ui(can, |ui| icon_button(ui, icon, 18.0)).inner.on_hover_text(if up { "Move the selected artboard up the list" } else { "Move the selected artboard down the list" }).clicked() {
                app.checkpoint();
                app.doc.reorder_board(i, up);
            }
        }
    });
    let done = app.doc.boards.iter().filter(|b| b.done).count();
    let n = app.doc.boards.len();
    ui.label(RichText::new(if n == 1 { "One sheet in this project. Add artboards for more sheets: they are all saved in one .lcab file.".to_string() } else { format!("{done} of {n} done. The laser burns the selected one only.") }).size(11.5).color(col.weak));
    ui.add_space(2.0);

    // ---- the list
    let mut show = None;
    let mut toggle = None;
    let mut rename = None;
    let mut renamed: Option<(usize, Option<String>)> = None;
    let mut menu: Option<(usize, Do)> = None;
    for (i, b) in app.doc.boards.iter().enumerate() {
        let on = i == app.doc.board;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        let p = ui.painter();
        if on {
            p.rect_filled(r, 4.0, theme::STOP.gamma_multiply(if dark { 0.28 } else { 0.12 }));
            p.rect_stroke(r, 4.0, Stroke::new(1.5, theme::STOP), StrokeKind::Inside);
        } else if resp.hovered() {
            p.rect_filled(r, 4.0, col.hover);
        }
        p.text(pos2(r.left() + 20.0, r.center().y), Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(12.0), col.weak);
        // done: a box to tick at the right end
        let tick = Rect::from_center_size(pos2(r.right() - 34.0, r.center().y), vec2(60.0, 24.0));
        let t = ui.interact(tick, ui.scope_id().with(("board_done", b.id)), Sense::click()).on_hover_text("Ticked when the laser has finished this artboard. Click to change it");
        let bx = Rect::from_center_size(pos2(tick.left() + 10.0, r.center().y), vec2(15.0, 15.0));
        let ink = done_ink(dark);
        let p = ui.painter();
        p.rect_stroke(bx, 3.0, Stroke::new(1.3, if b.done { ink } else { col.weak }), StrokeKind::Inside);
        if b.done {
            p.line(vec![pos2(bx.left() + 3.0, bx.center().y), pos2(bx.left() + 6.2, bx.bottom() - 3.8), pos2(bx.right() - 2.8, bx.top() + 3.6)], Stroke::new(2.0, ink));
        }
        p.text(pos2(bx.right() + 5.0, r.center().y), Align2::LEFT_CENTER, "Done", FontId::proportional(12.0), if b.done { ink } else { col.weak });
        if t.clicked() {
            toggle = Some(i);
        }
        let u = app.settings.units;
        let size = format!("{} × {}", fmt_num(u.round(b.w)), fmt_num(u.round(b.h)));
        let size = p.layout_no_wrap(size, FontId::proportional(11.0), col.weak);
        let left = r.left() + 38.0;
        let right = tick.left() - 8.0 - size.size().x;
        if let Some((_, buf)) = app.board_rename.as_mut().filter(|(id, _)| *id == b.id) {
            let field = Rect::from_min_max(pos2(left - 4.0, r.top() + 3.0), pos2(right - 4.0, r.bottom() - 3.0));
            let te = ui.put(field, egui::TextEdit::singleline(buf));
            renamed = finish(ui, &te, buf, i);
        } else {
            let own = b.own.is_some().then(|| ui.painter().layout_no_wrap("own cuts".into(), FontId::proportional(10.5), col.weak));
            let room = right - left - 8.0 - own.as_ref().map(|g| g.size().x + 8.0).unwrap_or(0.0);
            let name = fitted(ui, &b.name, FontId::proportional(13.5), col.text, room);
            let after = left + name.size().x + 8.0;
            ui.painter().galley(pos2(left, r.center().y - name.size().y / 2.0), name, col.text);
            if let Some(g) = own {
                ui.painter().galley(pos2(after, r.center().y - g.size().y / 2.0 + 1.0), g, col.weak);
            }
        }
        ui.painter().galley(pos2(right, r.center().y - size.size().y / 2.0), size, col.weak);
        let resp = resp.on_hover_text("Click to select it for burning · double-click to rename · right-click for more");
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &b.name));
        if resp.double_clicked() {
            rename = Some(i);
        } else if resp.clicked() {
            show = Some(i);
        }
        resp.context_menu(|ui| {
            if let Some(d) = board_menu(ui, b, n) {
                menu = Some((i, d));
            }
        });
        ui.add_space(-3.0);
    }
    ui.add_space(8.0);
    if let Some(i) = toggle {
        app.doc.boards[i].done = !app.doc.boards[i].done;
        app.dirty = true;
    }
    if let Some(i) = show {
        app.show_board(i);
    }
    if let Some(i) = rename {
        app.board_rename = Some((app.doc.boards[i].id, app.doc.boards[i].name.clone()));
    }
    if let Some((i, name)) = renamed {
        app.board_rename = None;
        if let Some(name) = name {
            app.rename_board(i, &name);
        }
    }
    if let Some((i, d)) = menu {
        apply(app, i, d, now);
    }
    details(ui, app);
}

/// The text box of a name being typed: `Some` when it's finished (with the name, or none after Escape).
fn finish(ui: &Ui, te: &egui::Response, buf: &str, i: usize) -> Option<(usize, Option<String>)> {
    if !te.has_focus() && !te.lost_focus() {
        te.request_focus();
    }
    if ui.input(|k| k.key_pressed(egui::Key::Escape)) {
        Some((i, None))
    } else if te.lost_focus() {
        Some((i, Some(buf.to_string())))
    } else {
        None
    }
}

/// The selected artboard: name, size, settings.
fn details(ui: &mut Ui, app: &mut App) {
    let i = app.doc.board;
    let Some(b) = app.doc.boards.get(i).cloned() else { return };
    let u = app.settings.units;
    let (bw, bh) = (app.settings.device.width, app.settings.device.height);
    ui.separator();
    let busy = egui::Id::unique("board_size_busy");
    egui::Grid::new("board_details").num_columns(2).spacing(vec2(10.0, 7.0)).show(ui, |ui| {
        ui.label("Name");
        let id = ui.make_persistent_id(("board_name", b.id));
        let mut name = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| b.name.clone());
        let te = ui.add(egui::TextEdit::singleline(&mut name).desired_width(220.0));
        if te.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, name));
        } else {
            if te.lost_focus() {
                app.rename_board(i, &name);
            }
            ui.data_mut(|d| d.remove_temp::<String>(id));
        }
        ui.end_row();
        ui.label("Size");
        ui.horizontal(|ui| {
            let (mut w, mut h) = (b.w, b.h);
            let a = ui.add(u.len(&mut w, crate::boards::MIN_SIDE, crate::boards::MAX_SIDE, 1.0));
            ui.label("×");
            let c = ui.add(u.len(&mut h, crate::boards::MIN_SIDE, crate::boards::MAX_SIDE, 1.0));
            let used = a.has_focus() || a.dragged() || c.has_focus() || c.dragged();
            if (w, h) != (b.w, b.h) {
                // one undo step for a whole drag or typed number
                if !ui.data(|d| d.get_temp::<bool>(busy).unwrap_or(false)) {
                    app.checkpoint();
                    ui.data_mut(|d| d.insert_temp(busy, true));
                }
                app.doc.boards[i].fits_bed = false;
                app.doc.resize_boards(&[(i, w, h)], crate::gcode::valid_origin(app.settings.device.origin));
                app.touch_xform();
            } else if !used {
                ui.data_mut(|d| d.insert_temp(busy, false));
            }
        });
        ui.end_row();
        ui.label("");
        let mut fits = b.fits_bed;
        if ui.checkbox(&mut fits, format!("Same as the laser bed ({} × {})", fmt_num(u.round(bw)), fmt_num(u.round(bh)))).changed() {
            app.checkpoint();
            app.doc.boards[i].fits_bed = fits;
        }
        ui.end_row();
        ui.label("Cuts");
        let mut own = b.own.is_some();
        if ui.checkbox(&mut own, "Own speed and power").on_hover_text("Off: this artboard uses the project's shared cut settings.\nOn: Cuts / Layers shows settings that belong to this artboard only, for example for another material.").changed() {
            app.checkpoint();
            app.doc.set_own(i, own);
            app.touch();
        }
        ui.end_row();
    });
    if b.w > bw + 0.01 || b.h > bh + 0.01 {
        ui.label(RichText::new("This artboard is larger than the laser bed. Shapes that don't fit on the bed won't burn.").size(11.5).color(Color32::from_rgb(200, 110, 20)));
    }
}

/// What the right-click menu of an artboard can do.
#[derive(Clone, Copy)]
pub enum Do {
    Rename,
    Duplicate,
    Delete,
    Done(bool),
    Own(bool),
}

pub fn board_menu(ui: &mut Ui, b: &crate::boards::Artboard, n: usize) -> Option<Do> {
    let mut out = None;
    let mut item = |ui: &mut Ui, on: bool, text: &str, d: Do| {
        if ui.add_enabled(on, egui::Button::new(text)).clicked() {
            out = Some(d);
            ui.close();
        }
    };
    item(ui, true, "Rename…", Do::Rename);
    item(ui, true, "Duplicate", Do::Duplicate);
    item(ui, true, if b.done { "Mark as not done" } else { "Mark as done" }, Do::Done(!b.done));
    item(ui, true, if b.own.is_some() { "Use the shared cut settings" } else { "Give it its own cut settings" }, Do::Own(b.own.is_none()));
    ui.separator();
    item(ui, n > 1, "Delete", Do::Delete);
    out
}

pub fn apply(app: &mut App, i: usize, d: Do, now: f64) {
    if i >= app.doc.boards.len() {
        return;
    }
    match d {
        Do::Rename => app.board_rename = Some((app.doc.boards[i].id, app.doc.boards[i].name.clone())),
        Do::Duplicate => app.duplicate_board(i),
        Do::Delete => app.delete_board(i, now),
        Do::Done(done) => {
            app.doc.boards[i].done = done;
            app.dirty = true;
        }
        Do::Own(own) => {
            app.checkpoint();
            app.pick_board(i);
            app.doc.set_own(i, own);
            app.touch();
        }
    }
}

/// In the Laser panel: which artboard burns.
pub fn burn_choice(ui: &mut Ui, app: &mut App) {
    let n = app.doc.boards.len();
    if n < 2 {
        return;
    }
    let col = theme::colors(ui.visuals().dark_mode);
    let mut to = None;
    ui.horizontal(|ui| {
        ui.label("Burn");
        if icon_button(ui, Icon::ArrowLeft, 14.0).on_hover_text("The artboard before this one").clicked() {
            to = Some((app.doc.board + n - 1) % n);
        }
        let name = |i: usize| format!("{}  {}{}", i + 1, app.doc.boards[i].name, if app.doc.boards[i].done { "  (done)" } else { "" });
        let w = (ui.available_width() - 100.0).clamp(80.0, 260.0);
        egui::ComboBox::from_id_salt("burn_board").width(w).truncate().selected_text(RichText::new(name(app.doc.board)).strong()).show_ui(ui, |ui| {
            for i in 0..n {
                if ui.selectable_label(i == app.doc.board, name(i)).clicked() {
                    to = Some(i);
                }
            }
        })
        .response
        .on_hover_text("The artboard the laser burns: the one with the red frame");
        if icon_button(ui, Icon::ArrowRight, 14.0).on_hover_text("The next artboard").clicked() {
            to = Some((app.doc.board + 1) % n);
        }
        let done = app.doc.boards.iter().filter(|b| b.done).count();
        ui.label(RichText::new(format!("{done} of {n} done")).size(11.5).color(col.weak));
    });
    if let Some(i) = to {
        app.show_board(i);
    }
}

/// The files in a Ruida's memory.
pub fn files_window(ctx: &egui::Context, app: &mut App) {
    if !app.win_files {
        return;
    }
    let mut open = true;
    let now = ctx.input(|i| i.time);
    egui::Window::new("File List").id(egui::Id::unique("laser_files")).open(&mut open).resizable(false).default_width(340.0).default_pos([420.0, 200.0]).show(ctx, |ui| {
        ui.label("Files in the laser's own memory.");
        ui.horizontal(|ui| {
            if ui.add_enabled(app.laser.connected && !app.work.reading_files, egui::Button::new("Read again")).clicked() {
                app.read_files(now);
            }
            if app.work.reading_files {
                ui.spinner();
                ui.label("Reading…");
            }
        });
        if !app.laser.connected {
            ui.label(RichText::new("Connect to the laser first (Laser panel).").weak());
        }
        let files = app.work.files.clone();
        match files {
            Some(f) if f.is_empty() => {
                ui.label("There are no files in it.");
            }
            Some(f) => {
                egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, name) in f.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}", i + 1));
                            ui.label(RichText::new(name).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if app.work.file_to_run == Some(i) {
                                    if ui.button("Cancel").clicked() {
                                        app.work.file_to_run = None;
                                    }
                                    if ui.add(egui::Button::new(RichText::new("Yes, start it").strong().color(Color32::WHITE)).fill(theme::START)).clicked() {
                                        app.work.file_to_run = None;
                                        app.run_file(i + 1);
                                    }
                                } else if ui.add_enabled(app.laser.connected, egui::Button::new("Start…")).on_hover_text("Asks once more before the laser starts").clicked() {
                                    app.work.file_to_run = Some(i);
                                }
                            });
                        });
                    }
                });
            }
            None => {}
        }
        ui.label(RichText::new("To delete files, use the laser's own control panel.").size(11.0).weak());
    });
    app.win_files = open;
}

/// How tall an artboard's label is, and its gap to the artboard, in screen points.
const LABEL_H: f32 = 22.0;

/// The labels above the artboards (click, drag, rename, right-click), the button for a new one, and the scroll
/// bars. Drawn and handled here, on top of the drawing area.
pub fn on_canvas(ui: &mut Ui, app: &mut App, rect: Rect, now: f64) {
    let dark = ui.visuals().dark_mode;
    let col = theme::colors(dark);
    let zoom = app.view.zoom;
    let center = app.view.center;
    let s = |p: P2| pos2(rect.center().x + ((p.x - center.x) * zoom) as f32, rect.center().y - ((p.y - center.y) * zoom) as f32);
    let n = app.doc.boards.len();
    let clip = ui.clip_rect();
    ui.set_clip_rect(clip.intersect(rect));
    let mut act: Option<(usize, Do)> = None;
    let mut renamed = None;
    let mut pick = None;
    let mut fit = None;
    let mut last_label = None;
    for i in 0..n {
        let b = app.doc.boards[i].clone();
        let r = Rect::from_two_pos(s(b.rect().min), s(b.rect().max));
        let on = i == app.doc.board;
        let hot = on && n > 1;
        let ink = if hot { Color32::WHITE } else { col.text };
        let pad = 8.0;
        let tick = if b.done { 17.0 } else { 0.0 };
        // the name, as wide as the artboard allows
        let text = if n > 1 { format!("{}  {}", i + 1, b.name) } else { b.name.clone() };
        let g = fitted(ui, &text, FontId::proportional(12.5), ink, (r.width() - 2.0 * pad - tick).max(46.0));
        let chip = Rect::from_min_size(pos2(r.left() - if hot { 3.5 } else { 0.0 }, r.top() - LABEL_H - if hot { 3.5 } else { 4.0 }), vec2(g.size().x + 2.0 * pad + tick, LABEL_H));
        last_label = Some(chip);
        if !chip.intersects(rect) {
            continue;
        }
        if let Some((_, buf)) = app.board_rename.as_mut().filter(|(id, _)| *id == b.id && app.top_tab != crate::app::SideTab::Boards) {
            let te = ui.put(Rect::from_min_size(chip.min, vec2(chip.width().max(160.0), LABEL_H)), egui::TextEdit::singleline(buf));
            renamed = finish(ui, &te, buf, i).or(renamed);
            continue;
        }
        let id = ui.scope_id().with(("board_label", b.id));
        let resp = ui.interact(chip, id, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
        let p = ui.painter();
        let fill = if hot {
            theme::STOP
        } else if resp.hovered() {
            col.hover
        } else {
            col.panel
        };
        p.rect_filled(chip, egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, fill);
        if b.done {
            let c = if hot { Color32::WHITE } else { done_ink(dark) };
            let (x, y) = (chip.left() + pad, chip.center().y);
            p.line(vec![pos2(x, y), pos2(x + 4.0, y + 4.0), pos2(x + 11.0, y - 4.5)], Stroke::new(2.2, c));
        }
        p.galley(pos2(chip.left() + pad + tick, chip.center().y - g.size().y / 2.0), g, ink);
        let resp = resp.on_hover_text(if n > 1 { "Click to burn this artboard · drag to move it with everything on it · double-click to rename · right-click for more" } else { "Drag to move the artboard · double-click to rename · right-click for more" });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("Artboard {}: {}", i + 1, b.name)));
        if resp.double_clicked() {
            act = Some((i, Do::Rename));
        } else if resp.clicked() {
            pick = Some(i);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(m) = ui.input(|k| k.pointer.press_origin()) {
                app.checkpoint();
                app.pick_board(i);
                let from = p2(center.x + (m.x - rect.center().x) as f64 / zoom, center.y - (m.y - rect.center().y) as f64 / zoom);
                app.canvas.board_drag = Some((i, app.doc.on_board(i), b.at, from));
            }
        }
        resp.context_menu(|ui| {
            if let Some(d) = board_menu(ui, &b, n) {
                act = Some((i, d));
            }
        });
    }
    // a new one, next to the last label
    if let Some(l) = last_label.filter(|l| l.intersects(rect)) {
        let r = Rect::from_min_size(pos2(l.right() + 6.0, l.top()), vec2(LABEL_H, LABEL_H));
        let resp = ui.interact(r, ui.scope_id().with("board_plus"), Sense::click()).on_hover_text("New artboard: one more sheet in this project");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New artboard"));
        let p = ui.painter();
        p.rect_filled(r, 5.0, if resp.hovered() { col.hover } else { col.panel });
        let c = r.center();
        for d in [vec2(5.0, 0.0), vec2(0.0, 5.0)] {
            p.line_segment([c - d, c + d], Stroke::new(1.8, col.text));
        }
        if resp.clicked() {
            app.new_board();
        }
    }
    drag_board(ui, app, rect, now);
    if let Some((i, name)) = renamed {
        app.board_rename = None;
        if let Some(name) = name {
            app.rename_board(i, &name);
        }
    }
    if let Some(i) = pick {
        // a second click on the selected one brings it into view
        if i == app.doc.board {
            fit = Some(i);
        } else {
            app.pick_board(i);
        }
    }
    if let Some((i, d)) = act {
        apply(app, i, d, now);
    }
    if let Some(i) = fit.filter(|_| n > 1) {
        app.show_board(i);
    }
    scroll_bars(ui, app, rect);
    ui.set_clip_rect(clip);
}

/// An artboard follows the mouse, with what's on it. It lines up with the others when it's nearly there.
fn drag_board(ui: &Ui, app: &mut App, rect: Rect, now: f64) {
    let Some((i, on, was, from)) = app.canvas.board_drag.clone() else { return };
    let zoom = app.view.zoom;
    let Some(b) = app.doc.boards.get(i).cloned() else {
        app.canvas.board_drag = None;
        return;
    };
    let place = |app: &mut App, to: P2| {
        let d = to - app.doc.boards[i].at;
        if d.len() > 1e-9 {
            app.doc.shift(&on, d);
            app.doc.boards[i].at = to;
            app.touch_xform();
        }
    };
    if let Some(m) = ui.input(|k| k.pointer.latest_pos()) {
        let w = p2(app.view.center.x + (m.x - rect.center().x) as f64 / zoom, app.view.center.y - (m.y - rect.center().y) as f64 / zoom);
        let mut to = was + (w - from);
        let near = 9.0 / zoom;
        for o in app.doc.boards.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, o)| o.rect()) {
            for (mine, theirs) in [(to.x, o.min.x), (to.x + b.w, o.max.x)] {
                if (mine - theirs).abs() < near {
                    to.x += theirs - mine;
                }
            }
            for (mine, theirs) in [(to.y, o.min.y), (to.y + b.h, o.max.y)] {
                if (mine - theirs).abs() < near {
                    to.y += theirs - mine;
                }
            }
        }
        place(app, to);
    }
    if !ui.input(|k| k.pointer.primary_down()) {
        app.canvas.board_drag = None;
        let r = app.doc.boards[i].rect();
        if app.doc.boards.iter().enumerate().any(|(k, o)| k != i && overlap(&r, &o.rect())) {
            // shapes under two artboards would belong to both
            place(app, was);
            app.undo.pop();
            app.toast("Artboards can't lie on top of each other, so it went back.", now);
        }
    }
}

/// Do two artboards cover the same place (touching edges are fine)?
pub fn overlap(a: &BBox, b: &BBox) -> bool {
    a.min.x < b.max.x - 1e-6 && b.min.x < a.max.x - 1e-6 && a.min.y < b.max.y - 1e-6 && b.min.y < a.max.y - 1e-6
}

/// Scroll bars along the bottom and the right, when there is more than fits in the window.
fn scroll_bars(ui: &mut Ui, app: &mut App, rect: Rect) {
    const THICK: f32 = 12.0;
    let zoom = app.view.zoom;
    let (hw, hh) = (rect.width() as f64 / zoom / 2.0, rect.height() as f64 / zoom / 2.0);
    let c = app.view.center;
    let view = BBox { min: p2(c.x - hw, c.y - hh), max: p2(c.x + hw, c.y + hh) };
    let all = app.doc.extent().union(&app.board_rect());
    let more = all.width().max(all.height()) * 0.06;
    let col = theme::colors(ui.visuals().dark_mode);
    for across in [true, false] {
        let (lo, hi, a, b) = if across { (view.min.x, view.max.x, all.min.x, all.max.x) } else { (view.min.y, view.max.y, all.min.y, all.max.y) };
        if a >= lo - 1e-6 && b <= hi + 1e-6 {
            continue;
        }
        // from the first thing to the last and a little more, and as far as the view has gone past them
        let (from, to) = ((a - more).min(lo), (b + more).max(hi));
        let track = if across { Rect::from_min_max(pos2(rect.left(), rect.bottom() - THICK), pos2(rect.right() - THICK, rect.bottom())) } else { Rect::from_min_max(pos2(rect.right() - THICK, rect.top()), pos2(rect.right(), rect.bottom() - THICK)) };
        let len = if across { track.width() } else { track.height() };
        let (f0, f1) = (((lo - from) / (to - from)) as f32, ((hi - from) / (to - from)) as f32);
        let grow = (28.0 / len - (f1 - f0)).max(0.0) / 2.0;
        let (f0, f1) = ((f0 - grow).max(0.0), (f1 + grow).min(1.0));
        let grip = if across { Rect::from_min_max(pos2(track.left() + f0 * len, track.top() + 2.0), pos2(track.left() + f1 * len, track.bottom() - 2.0)) } else { Rect::from_min_max(pos2(track.left() + 2.0, track.bottom() - f1 * len), pos2(track.right() - 2.0, track.bottom() - f0 * len)) };
        let resp = ui.interact(track, ui.scope_id().with(("canvas_scroll", across)), Sense::click_and_drag());
        let p = ui.painter();
        p.rect_filled(track, 0.0, col.head.gamma_multiply(0.75));
        p.rect_filled(grip, 4.0, if resp.dragged() { col.text.gamma_multiply(0.6) } else if resp.hovered() { col.text.gamma_multiply(0.45) } else { col.weak.gamma_multiply(0.55) });
        let k = (to - from) / len as f64;
        let mut go = 0.0;
        if resp.dragged_by(egui::PointerButton::Primary) {
            go = if across { resp.drag_delta().x as f64 * k } else { -resp.drag_delta().y as f64 * k };
        } else if resp.clicked() {
            // a click beside the grip goes there
            if let Some(m) = resp.interact_pointer_pos().filter(|m| !grip.contains(*m)) {
                let at = if across { (m.x - track.left()) / len } else { (track.bottom() - m.y) / len } as f64;
                go = from + at * (to - from) - (lo + hi) / 2.0;
            }
        }
        if go != 0.0 {
            app.canvas.auto_fit = false;
            if across {
                app.view.center.x += go;
            } else {
                app.view.center.y += go;
            }
        }
    }
}
