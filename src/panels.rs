//! The panels docked on the right, in two groups: Cuts / Layers, Move, Console, Properties and Shapes above,
//! Laser, Materials and Camera below. Also the layer settings window and the project tabs.

use crate::actions::Action;
use crate::app::{fmt_time, App, SideTab, Tool};
use crate::canvas::display_color;
use crate::geom::*;
use crate::icons::Icon;
use crate::laser::{Cmd, Laser};
use crate::model::*;
use crate::theme::{self, ACCENT};
use egui::{pos2, vec2, Align2, Color32, RichText, Sense, Stroke, StrokeKind, Ui};

fn swatch(ui: &mut Ui, layer: usize, size: f32, selected: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let [cr, cg, cb] = layer_rgb(layer);
    ui.painter().rect_filled(r, 3.0, Color32::from_rgb(cr, cg, cb));
    if selected {
        ui.painter().rect_stroke(r.expand(2.0), 4.0, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
    } else {
        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, Color32::from_black_alpha(80)), StrokeKind::Inside);
    }
    resp
}

fn shapes_list(ui: &mut Ui, app: &mut App) {
    ui.label(RichText::new("Top of the list burns first").size(11.0).color(theme::colors(ui.visuals().dark_mode).weak));
    ui.separator();
    let mut select: Option<(usize, bool)> = None;
    let mut toggle_lock: Option<usize> = None;
    if app.doc.shapes.is_empty() {
        ui.label(RichText::new("Nothing here yet. Draw a shape or import an image.").italics());
    }
    let mut sel_mask = vec![false; app.doc.shapes.len()];
    for &i in &app.sel {
        if let Some(m) = sel_mask.get_mut(i) {
            *m = true;
        }
    }
    // only the rows on screen are built, so a project with thousands of shapes stays quick
    let row_h = ui.spacing().interact_size.y.max(18.0);
    let n = app.doc.shapes.len();
    let now = ui.input(|i| i.time);
    // renaming: (shape index, new name; empty = back to the usual name)
    let mut renamed: Option<(usize, String)> = None;
    let mut start_rename: Option<usize> = None;
    let only_selected = if app.sel.len() == 1 { app.sel.first().copied() } else { None };
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, rows| {
        for i in rows {
            let s = &app.doc.shapes[i];
            let selected = sel_mask[i];
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, display_color(s.layer, ui.visuals().dark_mode));
                // the name turns into a text box: Enter or clicking elsewhere keeps it, Escape cancels
                if let Some((_, buf)) = app.rename.as_mut().filter(|(id, _)| *id == s.id) {
                    let te = ui.add(egui::TextEdit::singleline(buf).desired_width(150.0).hint_text(s.display_name()));
                    if !te.has_focus() && !te.lost_focus() {
                        te.request_focus();
                    }
                    if ui.input(|k| k.key_pressed(egui::Key::Escape)) {
                        app.rename = None;
                    } else if te.lost_focus() {
                        renamed = Some((i, buf.trim().to_string()));
                    }
                    return;
                }
                let resp = ui.selectable_label(selected, format!("{}  ·  {}", s.display_name(), layer_name(s.layer))).on_hover_text("Right-click to rename, or click a selected name again and wait");
                if resp.clicked() {
                    let adding = ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl);
                    select = Some((i, adding));
                    // a second, slower click on the selected row renames it (like a file manager)
                    app.rename_click = if !adding && only_selected == Some(i) { Some((i, now + 0.5)) } else { None };
                }
                if resp.double_clicked() {
                    // a quick double-click isn't a rename
                    app.rename_click = None;
                }
                resp.context_menu(|ui| {
                    if ui.button("Rename…").clicked() {
                        start_rename = Some(i);
                        ui.close();
                    }
                    if ui.add_enabled(!s.name.is_empty(), egui::Button::new("Use the usual name")).on_hover_text("Forget the name you gave it").clicked() {
                        renamed = Some((i, String::new()));
                        ui.close();
                    }
                });
                if icon_button(ui, if s.locked { Icon::Lock } else { Icon::Unlock }, 14.0).on_hover_text("Lock / unlock (locked shapes can't move)").clicked() {
                    toggle_lock = Some(i);
                }
            });
        }
    });
    if let Some((i, t)) = app.rename_click {
        if app.sel != [i] || app.rename.is_some() {
            app.rename_click = None;
        } else if now >= t {
            app.rename_click = None;
            start_rename = Some(i);
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(t - now));
        }
    }
    if let Some(i) = start_rename {
        if let Some(s) = app.doc.shapes.get(i) {
            app.rename = Some((s.id, s.name.clone()));
            app.sel = vec![i];
        }
    }
    if let Some((i, name)) = renamed {
        app.rename = None;
        if app.doc.shapes.get(i).is_some_and(|s| s.name != name) {
            app.checkpoint();
            app.doc.shapes[i].name = name;
            app.touch();
        }
    }
    if let Some((i, add)) = select {
        if add {
            if let Some(p) = app.sel.iter().position(|x| *x == i) {
                app.sel.remove(p);
            } else {
                app.sel.push(i);
            }
        } else {
            app.sel = vec![i];
        }
    }
    if let Some(i) = toggle_lock {
        app.checkpoint();
        app.doc.shapes[i].locked = !app.doc.shapes[i].locked;
    }
}

/// The console is for lasers that take typed commands.
pub fn has_console(app: &App) -> bool {
    app.settings.device.controller.family() == crate::gcode::Family::GCode
}

/// Both groups of docked panels, one above the other with a divider to drag between them.
pub fn docks(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    if app.top_tab == SideTab::Console && !has_console(app) {
        app.top_tab = SideTab::Layers;
    }
    let h = ui.available_height();
    let c = theme::colors(ui.visuals().dark_mode);
    let r = egui::Panel::top("dock_upper").resizable(true).default_size(h * 0.52).size_range(150.0..=(h - 150.0).max(151.0)).frame(egui::Frame::NONE.fill(c.panel)).show(ui, |ui| {
        dock(ui, app, run, true);
    });
    app.ui_rects.insert("dock_upper", r.response.rect);
    let r = egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.panel)).show(ui, |ui| {
        dock(ui, app, run, false);
    });
    app.ui_rects.insert("dock_lower", r.response.rect);
}

/// One group: a heading, the chosen panel, and the tabs to choose another along the bottom.
fn dock(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>, upper: bool) {
    let c = theme::colors(ui.visuals().dark_mode);
    let id = if upper { "upper" } else { "lower" };
    let now_on = if upper { app.top_tab } else { app.low_tab };
    let bar = egui::Frame::NONE.fill(c.head).inner_margin(egui::Margin::symmetric(8, 4));
    egui::Panel::top(egui::Id::unique(("dock_head", id))).show_separator_line(false).frame(bar).show(ui, |ui| {
        ui.label(RichText::new(now_on.label()).strong());
    });
    let tabs = egui::Frame::NONE.fill(c.head).inner_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: 2 });
    egui::Panel::bottom(egui::Id::unique(("dock_tabs", id))).show_separator_line(false).frame(tabs).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let list: &[SideTab] = if upper { &SideTab::UPPER } else { &SideTab::LOWER };
            let typed = has_console(app);
            for t in list.iter().copied().filter(|t| *t != SideTab::Console || typed) {
                let on = t == now_on;
                let galley = ui.painter().layout_no_wrap(t.label().to_string(), egui::FontId::proportional(12.5), if on { c.text } else { c.weak });
                let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 13.0, 25.0), Sense::click());
                if on {
                    ui.painter().rect_filled(r, 0.0, c.panel);
                    ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2(r.width(), 2.0)), 0.0, ACCENT);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, c.hover);
                }
                ui.painter().galley(r.center() - galley.size() / 2.0, galley, c.text);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, t.label()));
                if resp.clicked() {
                    app.open_panel(t);
                }
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.panel).inner_margin(8)).show(ui, |ui| {
        if now_on == SideTab::Shapes {
            // (scrolls by itself, drawing only the rows on screen)
            shapes_list(ui, app);
            return;
        }
        if now_on == SideTab::Laser {
            laser_head(ui, app, run);
        }
        egui::ScrollArea::vertical().id_salt(("dock_scroll", id, now_on.label())).auto_shrink([false, false]).show(ui, |ui| match now_on {
            SideTab::Layers => layers(ui, app),
            SideTab::Boards => crate::boardui::panel(ui, app, run),
            SideTab::Move => move_panel(ui, app, run),
            SideTab::Console => console(ui, app),
            SideTab::Properties => properties(ui, app),
            SideTab::Laser => laser(ui, app, run),
            SideTab::Materials => crate::matwin::materials_panel(ui, app),
            SideTab::Camera => crate::dialogs::camera_panel(ui, app),
            SideTab::Shapes => {}
        });
    });
}

fn layers(ui: &mut Ui, app: &mut App) {
    // bring the layer list up to date only after something changed, not every frame
    if app.cuts_synced_rev != app.rev {
        app.doc.sync_cuts();
        app.cuts_synced_rev = app.rev;
    }
    if app.doc.cuts.is_empty() {
        ui.label("Layers appear here when you draw. Each color in the bottom palette is a layer with its own speed and power.");
        return;
    }
    let col = theme::colors(ui.visuals().dark_mode);
    let mut changed = false;
    let mut choose: Option<usize> = None;
    let mut edit = false;
    // listed in burn order (top first); drag a layer by its number to move it, or use the arrows
    let order = app.doc.layer_order();
    let mut moved: Option<(usize, usize)> = None;
    let here = order.iter().position(|ci| app.doc.cuts[*ci].index == app.current_layer);
    ui.horizontal_top(|ui| {
        let side = 26.0;
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - side - 8.0);
            let mut row_y: Vec<(f32, f32)> = Vec::new();
            let grid = egui::Frame::NONE.fill(col.bg).stroke(Stroke::new(1.0, col.border)).inner_margin(6).show(ui, |ui| {
                ui.set_min_height(118.0);
                ui.set_min_width(ui.available_width());
                egui::Grid::new("cuts").num_columns(7).min_col_width(0.0).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                    for (name, tip) in [("#", "The layer's name"), ("Layer", "Drag to change the burn order (the top one burns first). Double-click for all of its settings"), ("Mode", "Cut along the lines, or fill shapes in"), ("Spd / Pwr", "Speed and highest power"), ("Output", "Send this layer to the laser"), ("Show", "Show this layer on the bed"), ("Air", "Air assist")] {
                        ui.label(RichText::new(name).size(11.0).color(col.weak)).on_hover_text(tip);
                    }
                    ui.end_row();
                    for (pos, &ci) in order.iter().enumerate() {
                        let speed = app.settings.units;
                        let c = &mut app.doc.cuts[ci];
                        let cur = app.current_layer == c.index;
                        let name = if c.name.chars().count() > 9 { format!("{}…", c.name.chars().take(8).collect::<String>()) } else { c.name.clone() };
                        let first = ui.selectable_label(cur, name).on_hover_text(&c.name);
                        let chip = ui
                            .dnd_drag_source(egui::Id::unique(("layer_drag", pos)), pos, |ui| {
                                crate::workbench::chip(ui, c.index, vec2(34.0, 18.0), false);
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_text("Click to choose, double-click for all settings, drag to change the burn order (top burns first)");
                        for r in [&first, &chip] {
                            if r.clicked() {
                                choose = Some(c.index);
                            }
                            if r.double_clicked() {
                                choose = Some(c.index);
                                edit = true;
                            }
                        }
                        row_y.push((first.rect.top() - 2.0, first.rect.bottom() + 2.0));
                        let before = c.mode;
                        egui::ComboBox::from_id_salt(("row_mode", c.index)).selected_text(c.mode.label()).width(78.0).truncate().show_ui(ui, |ui| {
                            for m in CutMode::ALL {
                                ui.selectable_value(&mut c.mode, m, m.label());
                            }
                        });
                        if c.mode != before {
                            c.material.clear();
                            changed = true;
                        }
                        ui.label(format!("{} / {}", fmt_num(speed.round(c.speed)), fmt_num(c.max_power)));
                        changed |= ui.checkbox(&mut c.output, "").changed();
                        let mut show = !c.hide;
                        if ui.checkbox(&mut show, "").changed() {
                            c.hide = !show;
                            changed = true;
                        }
                        changed |= ui.checkbox(&mut c.air_assist, "").changed();
                        ui.end_row();
                    }
                })
            });
            // dropping a dragged layer on a row puts it there
            for (to, (y0, y1)) in row_y.iter().enumerate() {
                let r = egui::Rect::from_x_y_ranges(grid.response.rect.x_range(), *y0..=*y1);
                let resp = ui.interact(r, egui::Id::unique(("layer_drop", to)), Sense::hover());
                if let Some(from) = resp.dnd_hover_payload::<usize>() {
                    if *from != to {
                        let y = if *from < to { r.bottom() } else { r.top() };
                        ui.painter().hline(r.x_range(), y, Stroke::new(2.0, ACCENT));
                    }
                }
                if let Some(from) = resp.dnd_release_payload::<usize>() {
                    moved = Some((*from, to));
                }
            }
        });
        // the buttons beside the list act on the chosen layer
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let idx = app.current_layer;
            let known = here.is_some();
            let b = |ui: &mut Ui, icon: Icon, on: bool, tip: &str| -> bool { ui.add_enabled_ui(on, |ui| icon_button(ui, icon, 16.0).on_hover_text(tip).clicked()).inner && on };
            if b(ui, Icon::ArrowUp, here.is_some_and(|k| k > 0), "Burn this layer earlier") {
                moved = here.map(|k| (k, k - 1));
            }
            if b(ui, Icon::ArrowDown, here.is_some_and(|k| k + 1 < order.len()), "Burn this layer later") {
                moved = here.map(|k| (k, k + 1));
            }
            if b(ui, Icon::Copy, known, "Copy this layer's settings") {
                app.cut_clip = app.doc.cut(idx).cloned();
            }
            if b(ui, Icon::Paste, known && app.cut_clip.is_some(), "Give this layer the copied settings") {
                if let Some(clip) = app.cut_clip.clone() {
                    app.checkpoint();
                    let c = app.doc.cut_mut(idx);
                    *c = CutSetting { index: c.index, name: c.name.clone(), priority: c.priority, ..clip };
                    app.touch();
                }
            }
            if b(ui, Icon::Delete, known, "Delete this layer and every shape on it (Undo brings them back)") {
                let gone: Vec<usize> = app.doc.shapes.iter().enumerate().filter(|(_, s)| s.layer == idx).map(|(i, _)| i).collect();
                app.checkpoint();
                crate::ops::delete(&mut app.doc, &gone);
                app.sel.clear();
                app.doc.cuts.retain(|c| c.index != idx);
                app.doc.sync_cuts();
                app.touch();
            }
        });
    });
    if let Some((from, to)) = moved {
        app.checkpoint();
        app.doc.move_layer(from, to);
        app.touch();
    }
    if let Some(i) = choose {
        app.current_layer = i;
    }
    if edit {
        app.win_cut = true;
    }
    ui.add_space(4.0);
    let idx = app.current_layer;
    if app.doc.cut(idx).is_some() {
        let before = app.doc.cut(idx).cloned();
        let u = app.settings.units;
        let c = app.doc.cut_mut(idx);
        egui::Grid::new("cut_quick").num_columns(4).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
            ui.label("Speed");
            ui.add_sized([92.0, 22.0], u.speed(&mut c.speed, 0.1, 2000.0, 1.0));
            ui.label("Passes");
            ui.add_sized([62.0, 22.0], crate::settings::num(&mut c.passes).range(1..=100));
            ui.end_row();
            ui.label("Max power");
            ui.add_sized([92.0, 22.0], crate::settings::num(&mut c.max_power).range(0.0..=100.0).speed(0.5).max_decimals(1).suffix(" %"));
            ui.label("Min power");
            ui.add_sized([62.0, 22.0], crate::settings::num(&mut c.min_power).range(0.0..=100.0).speed(0.5).max_decimals(1).suffix(" %")).on_hover_text("Power at the slowest parts, such as corners");
            ui.end_row();
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::OffsetFill | CutMode::Image) {
                ui.label("Interval");
                ui.add_sized([92.0, 22.0], u.len(&mut c.interval, 0.01, 5.0, 0.005).max_decimals(if u == crate::settings::Units::Mm { 3 } else { 5 })).on_hover_text("The distance between scan lines");
                ui.end_row();
            }
        });
        if ui.button("All settings…").on_hover_text("Everything about this layer: angle, overscan, kerf, tabs, material… (or double-click the layer)").clicked() {
            app.win_cut = true;
        }
        changed |= settings_changed(app, idx, before);
    }
    if changed {
        app.touch();
    }
    if !app.warnings.is_empty() {
        ui.separator();
        ui.label(RichText::new("Notes from opening the project").strong());
        for w in &app.warnings {
            ui.label(RichText::new(format!("• {w}")).size(11.5));
        }
    }
}

/// Did a layer's settings change? If so (and not just its name), they no longer match the material they came
/// from.
fn settings_changed(app: &mut App, idx: usize, before: Option<CutSetting>) -> bool {
    let after = app.doc.cut(idx).cloned();
    if before.as_ref().map(|b| format!("{:?}", b)) == after.as_ref().map(|a| format!("{:?}", a)) {
        return false;
    }
    let key = |c: &CutSetting| format!("{:?}", CutSetting { name: String::new(), ..c.clone() });
    if let (Some(b), Some(a)) = (&before, &after) {
        if !a.material.is_empty() && key(b) != key(a) {
            app.doc.cut_mut(idx).material.clear();
        }
    }
    true
}

/// The layer settings window (LightBurn's Cut Settings Editor): everything about the chosen layer.
pub fn cut_window(ctx: &egui::Context, app: &mut App) {
    if !app.win_cut {
        return;
    }
    let mut open = app.doc.cut(app.current_layer).is_some();
    let title = format!("Cut settings: {}", layer_name(app.current_layer));
    egui::Window::new(title).id(egui::Id::unique("cut_window")).open(&mut open).resizable(false).default_pos([70.0, 190.0]).show(ctx, |ui| {
        ui.set_width(400.0f32.min(crate::dialogs::fit_w(ctx)));
        egui::ScrollArea::vertical().max_height(crate::dialogs::fit_h(ctx)).min_scrolled_height(crate::dialogs::fit_h(ctx)).show(ui, |ui| cut_settings(ui, app));
    });
    if !open {
        app.win_cut = false;
    }
}

fn cut_settings(ui: &mut Ui, app: &mut App) {
    let mut changed = false;
    let idx = app.current_layer;
    if app.doc.cut(idx).is_some() {
        ui.horizontal(|ui| {
            crate::workbench::chip(ui, idx, vec2(34.0, 20.0), false);
            ui.label(RichText::new(format!("{} settings", layer_name(idx))).strong());
        });
        // the material preset these settings came from, or apply one
        {
            let now = ui.input(|i| i.time);
            let linked = app.doc.cut(idx).map(|c| c.material.clone()).unwrap_or_default();
            let linked_title = app.materials.get(&linked).map(|m| m.title());
            let mut pick: Option<crate::materials::Material> = None;
            let mut unlink = false;
            let mut save = false;
            ui.horizontal(|ui| {
                ui.label("Material");
                let shown = match (&linked_title, linked.is_empty()) {
                    (Some(t), _) => t.clone(),
                    (None, false) => "(not in your library)".into(),
                    (None, true) => "None".into(),
                };
                let laser = app.settings.device.name.clone();
                egui::ComboBox::from_id_salt("layer_material").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                    let mut ms: Vec<&crate::materials::Material> = app.materials.materials.iter().filter(|m| m.for_laser(&laser)).collect();
                    ms.sort_by_key(|m| m.title().to_lowercase());
                    if ms.is_empty() {
                        ui.label(RichText::new("No materials for this laser yet").italics());
                    }
                    for m in ms {
                        if ui.selectable_label(m.id == linked, m.title()).on_hover_text(m.summary()).clicked() {
                            pick = Some(m.clone());
                        }
                    }
                });
                if !linked.is_empty() && ui.small_button("Unlink").on_hover_text("Keep these settings, but no longer as that material").clicked() {
                    unlink = true;
                }
                if ui.small_button("Save as material…").on_hover_text("Keep this layer's settings in your material library").clicked() {
                    save = true;
                }
            });
            if let Some(m) = pick {
                app.checkpoint();
                m.apply(app.doc.cut_mut(idx));
                app.touch();
                app.toast(format!("{} applied", m.title()), now);
            }
            if unlink {
                app.checkpoint();
                app.doc.cut_mut(idx).material.clear();
                app.touch();
            }
            if save {
                let c = app.doc.cut(idx).cloned().unwrap_or_else(|| CutSetting::new(idx));
                app.ask_save_material(c, None, Some(idx));
            }
            // this color's default: what new projects (and its first use in a project) start with
            let default = app.settings.layer_defaults.iter().find(|d| d.index == idx).cloned();
            let about = match &default {
                Some(d) => format!("This color's default: {} · {} mm/s · {}% · {} pass(es){}", d.mode.label(), fmt_num(d.speed), fmt_num(d.max_power), d.passes, app.materials.get(&d.material).map(|m| format!(" · {}", m.title())).unwrap_or_default()),
                None => "This color has no saved default yet: it starts with LaserCraft's own settings.".into(),
            };
            let (mut make, mut reset) = (false, false);
            ui.horizontal(|ui| {
                ui.label("Default");
                make = ui.small_button("Use for this color").on_hover_text(format!("Start this color with these settings in new projects, and the first time it's used in any project. Your other colors keep theirs.\n\n{about}")).clicked();
                reset = ui.small_button("Reset to default").on_hover_text(format!("Put this layer back to this color's default settings.\n\n{about}")).clicked();
            });
            if make {
                app.save_color_default(idx, now);
            }
            if reset {
                app.reset_to_color_default(idx, now);
            }
        }
        let before = app.doc.cut(idx).cloned();
        let u = app.settings.units;
        let c = app.doc.cut_mut(idx);
        egui::Grid::new("cut_edit").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut c.name);
            ui.end_row();
            ui.label("Mode");
            egui::ComboBox::from_id_salt("mode").selected_text(c.mode.label()).show_ui(ui, |ui| {
                for m in CutMode::ALL {
                    ui.selectable_value(&mut c.mode, m, m.label());
                }
            });
            ui.end_row();
            ui.label("Speed");
            ui.add(u.speed(&mut c.speed, 0.1, 2000.0, 1.0));
            ui.end_row();
            ui.label("Max power");
            ui.add(egui::Slider::new(&mut c.max_power, 0.0..=100.0).suffix(" %"));
            ui.end_row();
            ui.label("Min power");
            ui.add(egui::Slider::new(&mut c.min_power, 0.0..=100.0).suffix(" %"));
            ui.end_row();
            ui.label("Passes");
            ui.add(crate::settings::num(&mut c.passes).range(1..=100));
            ui.end_row();
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::OffsetFill | CutMode::Image) {
                ui.label("Line interval");
                ui.add(u.len(&mut c.interval, 0.01, 5.0, 0.005).max_decimals(if u == crate::settings::Units::Mm { 3 } else { 5 }));
                ui.end_row();
                ui.label("");
                ui.label(RichText::new(format!("≈ {:.0} lines per inch", 25.4 / c.interval.max(0.001))).size(11.0));
                ui.end_row();
                ui.label("Bi-directional");
                ui.checkbox(&mut c.bidir, "");
                ui.end_row();
            }
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::OffsetFill) {
                ui.label("Scan angle");
                ui.add(crate::settings::num(&mut c.angle).range(-180.0..=180.0).suffix("°"));
                ui.end_row();
                ui.label("Cross-hatch");
                ui.checkbox(&mut c.cross_hatch, "");
                ui.end_row();
                ui.label("Fill shapes individually");
                ui.checkbox(&mut c.fill_individually, "").on_hover_text("Finish each shape before moving on, instead of sweeping across every shape on the layer. Much faster when shapes are far apart.");
                ui.end_row();
                ui.label("Constant Power Mode");
                ui.checkbox(&mut c.force_constant_power, "").on_hover_text("Burn this layer at constant power (M3) instead of dynamic power (M4), as LightBurn's option of the same name. Useful for cutting thick material evenly.");
                ui.end_row();
                if c.mode == CutMode::OffsetFill {
                    ui.label("");
                    ui.label(RichText::new("Offset Fill engraves as a regular fill in this version.").size(11.0));
                    ui.end_row();
                }
            }
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::OffsetFill | CutMode::Image) {
                ui.label("Overscan");
                ui.add(crate::settings::num(&mut c.overscan_percent).range(0.0..=50.0).speed(0.1).suffix(" %")).on_hover_text("The head runs on past each end of a scan line with the laser off, so it burns at full speed (even edges). It's a percentage of the speed: 2.5% at 100 mm/s is 2.5 mm. It stays on the bed.");
                ui.end_row();
            }
            if matches!(c.mode, CutMode::Line | CutMode::FillLine) {
                ui.label("Kerf offset");
                ui.add(u.len(&mut c.kerf, -5.0, 5.0, 0.005).max_decimals(if u == crate::settings::Units::Mm { 3 } else { 4 }))
                    .on_hover_text("Moves cuts outward on outer edges and inward on holes, so parts come out at their drawn size. Use half the width of the cut line (measure a test cut). A negative value does the opposite, for inlays.");
                ui.end_row();
                ui.label("Tabs");
                ui.checkbox(&mut c.tabs.on, "").on_hover_text("Leave short uncut places on each closed shape so parts stay in the sheet until you snap them out. Tabs you place by hand (Tools → Tabs) are always used.");
                ui.end_row();
                ui.label("Tab width");
                ui.add(u.len(&mut c.tabs.width, 0.0, 20.0, 0.01)).on_hover_text("How long each tab is along the outline (also for tabs placed by hand)");
                ui.end_row();
                if c.tabs.on {
                    ui.label("Tabs per shape");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut c.tabs.by_count, true, "Count");
                        ui.selectable_value(&mut c.tabs.by_count, false, "Every");
                        if c.tabs.by_count {
                            ui.add(crate::settings::num(&mut c.tabs.count).range(1..=100));
                        } else {
                            ui.add(u.len(&mut c.tabs.spacing, 1.0, 10_000.0, 0.5));
                        }
                    });
                    ui.end_row();
                    ui.label("Skip holes");
                    ui.checkbox(&mut c.tabs.skip_inner, "").on_hover_text("No tabs on shapes inside other shapes, so their scrap falls out");
                    ui.end_row();
                }
            }
            ui.label("Air assist");
            ui.checkbox(&mut c.air_assist, "");
            ui.end_row();
            ui.label("Frequency");
            ui.add(crate::settings::num(&mut c.frequency).range(1.0..=1_000_000.0).speed(100.0).suffix(" Hz")).on_hover_text("Pulse frequency, for fiber and PWM sources that use it");
            ui.end_row();
        });
        changed |= settings_changed(app, idx, before);
    }
    if changed {
        app.touch();
    }
}

/// The selection's box as shown to the person: the chosen reference point, size and angle, in their units
/// and counted the way the laser counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxEdit {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rot: f64,
}

/// X / Y are the chosen reference point of the selection's box (bottom-left unless changed).
fn anchor_at(app: &App, b: &BBox) -> P2 {
    let [ax, ay] = app.settings.anchor;
    p2(b.min.x + b.width() * ax as f64 / 2.0, b.min.y + b.height() * ay as f64 / 2.0)
}

impl BoxEdit {
    pub fn of(app: &App) -> BoxEdit {
        if app.sel.is_empty() {
            return BoxEdit { x: 0.0, y: 0.0, w: 0.0, h: 0.0, rot: 0.0 };
        }
        let f = app.settings.units.factor();
        let bb = app.selection_box();
        // shown the way the laser counts (Settings → Laser → Origin)
        let p = crate::gcode::Axes::of(&app.settings.device, false).to_laser(anchor_at(app, &bb) + app.to_bed());
        BoxEdit { x: p.x * f, y: p.y * f, w: bb.width() * f, h: bb.height() * f, rot: if app.sel.len() == 1 { app.doc.shapes[app.sel[0]].xform.rotation_deg() } else { 0.0 } }
    }
}

/// Make the selection match the numbers typed (`old` is what was shown). `busy`: still being dragged, so it
/// all counts as one step to undo.
pub fn apply_box(app: &mut App, old: &BoxEdit, new: &BoxEdit, busy: bool) {
    let f = app.settings.units.factor();
    let bb = app.selection_box();
    let axes = crate::gcode::Axes::of(&app.settings.device, false);
    let (mut w, mut h) = (new.w, new.h);
    let moved = new.x != old.x || new.y != old.y;
    let mut resized = w != old.w || h != old.h;
    // (both changed at once, as with two typed percentages: leave them as typed)
    if resized && app.lock_aspect && old.w > 0.0 && old.h > 0.0 {
        if h == old.h {
            h = old.h * w / old.w;
        } else if w == old.w {
            w = old.w * h / old.h;
        }
    }
    resized = resized && bb.width() > 0.0 && bb.height() > 0.0;
    if moved || resized || new.rot != old.rot {
        if !app.canvas.prop_drag {
            app.checkpoint();
            app.canvas.prop_drag = busy;
        }
        let sel = app.sel.clone();
        if resized {
            // resize from the reference point, so it stays put
            let t = Xform::about(anchor_at(app, &bb), Xform::scale((w / f) / bb.width().max(1e-9), (h / f) / bb.height().max(1e-9)));
            crate::ops::transform_selection(&mut app.doc, &sel, t);
        }
        if new.rot != old.rot {
            // around the chosen point (the middle unless changed in Properties)
            let pivot = if app.rotate_about == [1, 1] { bb.center() } else { crate::gcode::anchor_point(&bb, app.rotate_about) };
            crate::ops::transform_selection(&mut app.doc, &sel, Xform::about(pivot, Xform::rotate((new.rot - old.rot).to_radians())));
        }
        if moved {
            let now_at = anchor_at(app, &app.selection_box());
            let to = axes.to_bed(p2(new.x / f, new.y / f)) - app.to_bed();
            crate::ops::transform_selection(&mut app.doc, &sel, Xform::translate(to.x - now_at.x, to.y - now_at.y));
        }
        app.touch();
    }
}

fn properties(ui: &mut Ui, app: &mut App) {
    app.canvas.font_hover = None;
    let u = app.settings.units;
    if app.sel.is_empty() {
        ui.label(RichText::new("Select a shape to see its size, position and options.").italics());
        ui.add_space(8.0);
        ui.label(RichText::new("Current tool").strong());
        ui.label(app.tool.hint());
        return;
    }
    let old = BoxEdit::of(app);
    let mut now = old;
    ui.label(RichText::new(if app.sel.len() == 1 { app.doc.shapes[app.sel[0]].display_name() } else { format!("{} shapes", app.sel.len()) }).strong());
    // part of an array: say so, and offer to change it
    if let Some(ai) = app.sel.iter().find_map(|i| app.doc.shapes.get(*i).and_then(|s| crate::relations::array_of(&app.doc, s.id))) {
        let a = &app.doc.arrays[ai];
        let what = match &a.kind {
            crate::relations::ArrayKind::Grid { cols, rows, .. } => format!("Grid array, {cols} × {rows}"),
            crate::relations::ArrayKind::Circular { count, .. } => format!("Circular array, {count} copies"),
            crate::relations::ArrayKind::Path { .. } => "Pattern on path".to_string(),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(what).color(ACCENT));
            if ui.button("Edit array…").on_hover_text("Change the number of copies, spacing or angle (or double-click any copy)").clicked() {
                app.edit_array();
            }
        });
    }
    let mut any_drag = false;
    let step = if u == crate::settings::Units::Inch { 0.01 } else { 1.0 };
    egui::Grid::new("xf").num_columns(2).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
        let sfx = format!(" {}", u.suffix());
        ui.label("X");
        any_drag |= num_field(ui, "px", &mut now.x, step, &sfx, None);
        ui.end_row();
        ui.label("Y");
        any_drag |= num_field(ui, "py", &mut now.y, step, &sfx, None);
        ui.end_row();
        ui.label("W");
        any_drag |= num_field(ui, "pw", &mut now.w, step, &sfx, Some(0.001));
        ui.end_row();
        ui.label("H");
        any_drag |= num_field(ui, "ph", &mut now.h, step, &sfx, Some(0.001));
        ui.end_row();
        ui.label("Rotate");
        any_drag |= num_field(ui, "pr", &mut now.rot, 15.0, "°", None);
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut app.lock_aspect, "Lock ratio");
        ui.end_row();
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("X / Y point").size(11.5));
        if anchor_picker(ui, &mut app.settings.anchor, "X / Y set the {} of the selection") {
            let now = ui.input(|i| i.time);
            app.save_settings(now);
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Rotate around").size(11.5));
        anchor_picker(ui, &mut app.rotate_about, "Rotating turns around the selection's {} (Properties, the rotate handle, and Rotate 90°)");
    });
    // skew: type an angle and press the button
    ui.horizontal(|ui| {
        ui.label(RichText::new("Skew").size(11.5));
        let id = egui::Id::unique("skew_amounts");
        let (mut sx, mut sy): (f64, f64) = ui.data(|d| d.get_temp(id).unwrap_or((10.0, 0.0)));
        ui.add(crate::settings::num(&mut sx).range(-80.0..=80.0).suffix("°")).on_hover_text("Lean sideways: the top moves right (negative: left)");
        ui.add(crate::settings::num(&mut sy).range(-80.0..=80.0).suffix("°")).on_hover_text("Tilt: the right side moves up (negative: down)");
        ui.data_mut(|d| d.insert_temp(id, (sx, sy)));
        if ui.small_button("Apply").on_hover_text("Slant the selection by these angles (Alt-drag a side handle on the canvas to skew by hand)").clicked() {
            app.checkpoint();
            let sel = app.sel.clone();
            crate::ops::skew(&mut app.doc, &sel, sx, sy);
            app.touch();
        }
    });
    ui.label(RichText::new("Use − / +, the mouse wheel, or ↑ ↓ (Shift = ×10, Ctrl = ÷10)").size(10.5).color(theme::colors(ui.visuals().dark_mode).weak));
    apply_box(app, &old, &now, any_drag);
    if !any_drag && !ui.input(|i| i.pointer.any_down()) {
        app.canvas.prop_drag = false;
    }
    if app.sel.len() != 1 {
        return;
    }
    ui.separator();
    let i = app.sel[0];
    let mut kind = app.doc.shapes[i].kind.clone();
    let mut changed = false;
    let mut add_word: Option<String> = None;
    let mut layer = app.doc.shapes[i].layer;
    ui.horizontal(|ui| {
        ui.label("Layer");
        egui::ComboBox::from_id_salt("shape_layer").selected_text(layer_name(layer)).show_ui(ui, |ui| {
            for l in 0..COLOR_LAYERS + 2 {
                ui.horizontal(|ui| {
                    swatch(ui, l, 12.0, false);
                    if ui.selectable_label(layer == l, layer_name(l)).clicked() {
                        layer = l;
                    }
                });
            }
        });
    });
    let mut realign = None;
    match &mut kind {
        ShapeKind::Rect { cr, w, h } => {
            ui.horizontal(|ui| {
                ui.label("Corner radius");
                changed |= ui.add(u.len(cr, 0.0, w.min(*h) / 2.0, 0.2)).changed();
            });
        }
        ShapeKind::Polygon { n, .. } => {
            ui.horizontal(|ui| {
                ui.label("Sides");
                changed |= ui.add(crate::settings::num(n).range(3..=crate::sketch::POLYGON_MAX_SIDES)).changed();
            });
        }
        ShapeKind::Text { text, height, backup, font, style } => {
            ui.label("Text");
            let wrong = if app.settings.spell.on { app.spell.wrong(text, style.variable, &app.settings.spell) } else { Vec::new() };
            let seen = text.clone();
            let resp = crate::spell::text_box(ui, text, &wrong, &seen);
            if app.canvas.focus_text {
                resp.request_focus();
                app.canvas.focus_text = false;
            }
            let mut redraw = resp.changed();
            if !redraw && crate::spell::under_box(ui, text, &wrong, &mut app.spell, &app.settings, &mut add_word) {
                redraw = true;
            }
            let mut spec = crate::fonts::FontSpec::parse(font);
            let before = spec.clone();
            ui.horizontal(|ui| {
                ui.label("Font");
                if ui.button(format!("{} …", spec.label())).on_hover_text("Choose from the fonts installed on this computer").clicked() {
                    app.canvas.font_list_open = !app.canvas.font_list_open;
                    app.canvas.font_cursor = None;
                    app.canvas.font_list_new = true;
                }
                ui.toggle_value(&mut spec.bold, RichText::new(" B ").strong()).on_hover_text("Bold");
                ui.toggle_value(&mut spec.italic, RichText::new(" I ").italics()).on_hover_text("Italic");
                let (fb, fi) = crate::fonts::simulated(&spec);
                if (spec.bold && fb) || (spec.italic && fi) {
                    ui.label(RichText::new("(simulated)").size(10.5).weak()).on_hover_text("This font has no real bold or italic, so LaserCraft thickens or slants the letters");
                }
            });
            if app.canvas.font_list_open {
                // the search box keeps the keyboard: typing finds fonts, ↑ / ↓ try them on the bed, Enter keeps
                // one, Escape goes back to the font you had
                let search = ui.add(egui::TextEdit::singleline(&mut app.canvas.font_filter).hint_text("Search fonts… (↑ ↓ to try, Enter to keep)").desired_width(f32::INFINITY));
                if std::mem::take(&mut app.canvas.font_list_new) {
                    search.request_focus();
                }
                let filter = app.canvas.font_filter.to_lowercase();
                let fams = crate::fonts::families();
                let mut entries: Vec<(&str, &str)> = vec![("", "Default (built-in)")];
                entries.extend(fams.iter().filter(|f| filter.is_empty() || f.to_lowercase().contains(&filter)).map(|f| (f.as_str(), f.as_str())));
                if search.changed() {
                    app.canvas.font_cursor = None;
                }
                let mut moved = false;
                let mut keep: Option<usize> = None;
                if search.has_focus() {
                    let (up, down, enter, esc) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                    let here = app.canvas.font_cursor.or_else(|| entries.iter().position(|(f, _)| *f == spec.family));
                    if up || down {
                        let n = entries.len();
                        let k = match here {
                            None => 0,
                            Some(k) if down => (k + 1).min(n - 1),
                            Some(k) => k.saturating_sub(1),
                        };
                        app.canvas.font_cursor = Some(k);
                        moved = true;
                    }
                    if enter {
                        keep = app.canvas.font_cursor.or(here);
                    }
                    if esc {
                        app.canvas.font_cursor = None;
                        app.canvas.font_list_open = false;
                    }
                } else if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    // Escape: back to the font you had
                    app.canvas.font_cursor = None;
                    app.canvas.font_list_open = false;
                } else if search.lost_focus() {
                    // Enter, or clicking away, keeps the font tried with the arrow keys
                    keep = app.canvas.font_cursor;
                }
                if let Some(k) = keep.filter(|k| *k < entries.len()) {
                    spec.family = entries[k].0.to_string();
                    app.canvas.font_cursor = None;
                    app.canvas.font_list_open = false;
                }
                if let Some(k) = app.canvas.font_cursor.filter(|k| *k < entries.len()) {
                    app.canvas.font_hover = Some(crate::fonts::FontSpec { family: entries[k].0.to_string(), ..spec.clone() }.to_qt());
                }
                let cursor = app.canvas.font_cursor;
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("fontlist").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (k, (fam, label)) in entries.iter().copied().enumerate() {
                            let r = ui.selectable_label(cursor.map(|c| c == k).unwrap_or(spec.family == fam), label);
                            if moved && cursor == Some(k) {
                                r.scroll_to_me(None);
                            }
                            if r.hovered() {
                                let hs = crate::fonts::FontSpec { family: fam.to_string(), ..spec.clone() };
                                app.canvas.font_hover = Some(hs.to_qt());
                            }
                            if r.clicked() {
                                spec.family = fam.to_string();
                                app.canvas.font_list_open = false;
                            }
                        }
                        if fams.is_empty() {
                            ui.label("No installed fonts were found.");
                        }
                    });
                });
                ui.label(RichText::new("Point at a font, or use ↑ / ↓, to preview it on the bed.").size(11.0));
            }
            if spec != before {
                *font = spec.to_qt();
                redraw = true;
            }
            egui::Grid::new("textopts").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Height");
                redraw |= ui.add(u.len(height, 0.5, 500.0, 0.2)).changed();
                ui.end_row();
                ui.label("Letter spacing");
                redraw |= ui.add(u.len(&mut style.letter_spacing, -50.0, 200.0, 0.1)).changed();
                ui.end_row();
                ui.label("Line spacing");
                redraw |= ui.add_enabled(style.path.is_none(), u.len(&mut style.line_spacing, -200.0, 200.0, 0.1)).on_hover_text("Extra space between lines. Less than zero brings them closer").changed();
                ui.end_row();
                ui.label("Line up");
                ui.add_enabled_ui(style.path.is_none() && style.flow != crate::model::TextFlow::Stacked, |ui| {
                    ui.horizontal(|ui| {
                        let (mut s, mut l) = (style.side, style.level);
                        align_buttons(ui, &mut s, &mut l);
                        if (s, l) != (style.side, style.level) {
                            realign = Some((s, l));
                        }
                    });
                });
                ui.end_row();
                ui.label("Case");
                egui::ComboBox::from_id_salt("textcase").selected_text(style.case.label()).show_ui(ui, |ui| {
                    for c in crate::model::TextCase::ALL {
                        redraw |= ui.selectable_value(&mut style.case, c, c.label()).changed();
                    }
                });
                ui.end_row();
                ui.label("Direction");
                redraw |= ui.add_enabled_ui(style.path.is_none(), |ui| {
                    let was = style.flow;
                    egui::ComboBox::from_id_salt("textflow").selected_text(style.flow.label()).show_ui(ui, |ui| {
                        for f in crate::model::TextFlow::ALL {
                            ui.selectable_value(&mut style.flow, f, f.label());
                        }
                    });
                    style.flow != was
                }).inner;
                ui.end_row();
                ui.label("Weld letters");
                redraw |= ui.checkbox(&mut style.weld, "").on_hover_text("Merge overlapping letters into one outline so the laser doesn't burn the overlaps twice").changed();
                ui.end_row();
                ui.label("Variable text");
                ui.horizontal(|ui| {
                    redraw |= ui
                        .checkbox(&mut style.variable, "")
                        .on_hover_text("Fill in %0, %1… / {Column} from a .csv or .txt row, {serial}, {date} and {time}")
                        .changed();
                    if ui.small_button("Rows…").on_hover_text("Load the rows and choose the current one").clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("run_action"), crate::actions::Action::VariableText));
                    }
                });
                ui.end_row();
            });
            if style.variable {
                ui.label(RichText::new(format!("Burns as: {}", crate::vartext::resolve(text))).size(11.0));
            }
            // along a curve or around a circle
            let mut drop_path = false;
            if let Some(tp) = &mut style.path {
                ui.separator();
                ui.label(RichText::new(if tp.curve.len() < 2 { "Around a circle" } else { "Along a curve" }).strong());
                egui::Grid::new("textpath").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    if tp.curve.len() < 2 {
                        ui.label("Radius");
                        redraw |= ui.add(u.len(&mut tp.radius, 0.5, 5000.0, 0.1)).changed();
                        ui.end_row();
                    }
                    ui.label("Shift along");
                    redraw |= ui.add(u.len(&mut tp.offset, -10_000.0, 10_000.0, 0.1)).on_hover_text("Move the text along the curve from its middle").changed();
                    ui.end_row();
                    ui.label(if tp.curve.len() < 2 { "Inside" } else { "Below the curve" });
                    redraw |= ui.checkbox(&mut tp.inside, "").on_hover_text("Circle: letters inside it, along the bottom. Curve: letters hang below it").changed();
                    ui.end_row();
                    ui.label("Flip");
                    redraw |= ui.checkbox(&mut tp.flip, "").on_hover_text("Run the other way round, on the other side").changed();
                    ui.end_row();
                });
                if ui.button("Straighten").on_hover_text("Put the text back on a straight line").clicked() {
                    drop_path = true;
                }
            }
            if drop_path {
                style.path = None;
                redraw = true;
            }
            // bent with the Warp tool: still text, the warp is redone as it changes
            if let Some(kind) = style.warp.as_ref().map(|w| w.kind) {
                ui.horizontal(|ui| {
                    ui.label(format!("Warp: {}", kind.label()));
                    if ui.button("Remove warp").on_hover_text("Put the text back straight").clicked() {
                        style.warp = None;
                        redraw = true;
                    }
                });
                ui.label(RichText::new("To change the warp, choose Tools → Warp with this text selected.").size(11.0).weak());
            }
            if redraw {
                *backup = None;
                changed = true;
            }
            if backup.is_some() {
                ui.label(RichText::new("Showing the outline saved in the project. Change any option to redraw it with the chosen font.").size(11.0));
            }
        }
        ShapeKind::Bitmap { adjust, data, w, h } => {
            let sx = p2(app.doc.shapes[i].xform.a, app.doc.shapes[i].xform.b).len();
            let own_dpi = data.width as f64 / (*w * sx / 25.4).max(1e-6);
            ui.label(RichText::new(format!("Image {} × {} px  ·  {:.0} DPI", data.width, data.height, own_dpi)).size(11.5));
            let _ = h;
            // it burns at the layer's line interval: say so, and warn when the picture has far fewer dots
            if let Some(c) = app.doc.cut(app.doc.shapes[i].layer).filter(|c| c.mode == CutMode::Image) {
                let burn_dpi = 25.4 / c.interval.max(0.001);
                ui.label(RichText::new(format!("Burns at {:.0} DPI (the layer's line interval)", burn_dpi)).size(11.5));
                if own_dpi < burn_dpi / 2.0 {
                    ui.label(RichText::new(format!("This picture has only {:.0} DPI at this size, so it's enlarged to burn and may look soft or blocky. Use a bigger picture, burn it smaller, or use a wider line interval.", own_dpi)).size(11.0).color(Color32::from_rgb(220, 140, 40)));
                }
            }
            egui::Grid::new("img").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Brightness");
                changed |= ui.add(egui::Slider::new(&mut adjust.brightness, -100.0..=100.0)).changed();
                ui.end_row();
                ui.label("Contrast");
                changed |= ui.add(egui::Slider::new(&mut adjust.contrast, -100.0..=100.0)).changed();
                ui.end_row();
                ui.label("Gamma");
                changed |= ui.add(egui::Slider::new(&mut adjust.gamma, 0.2..=3.0)).changed();
                ui.end_row();
                ui.label("Invert");
                changed |= ui.checkbox(&mut adjust.invert, "").changed();
                ui.end_row();
                ui.label("Dithering");
                egui::ComboBox::from_id_salt("dither").selected_text(adjust.dither.label()).show_ui(ui, |ui| {
                    for d in Dither::ALL {
                        changed |= ui.selectable_value(&mut adjust.dither, d, d.label()).on_hover_text(d.hint()).changed();
                    }
                });
                ui.end_row();
                if adjust.dither == Dither::Halftone {
                    ui.label("Lines per inch");
                    changed |= ui.add(crate::settings::num(&mut adjust.halftone_lpi).range(1.0..=300.0).speed(0.5)).on_hover_text("How many dots per inch along each line of the screen: fewer gives bigger, bolder dots").changed();
                    ui.end_row();
                    ui.label("Screen angle");
                    changed |= ui.add(crate::settings::num(&mut adjust.halftone_angle).range(-90.0..=90.0).suffix("°")).on_hover_text("The angle of the rows of dots (45° is usual)").changed();
                    ui.end_row();
                }
                if adjust.dither == Dither::Slice3D {
                    ui.label("Depth steps");
                    changed |= ui.add(crate::settings::num(&mut adjust.slices).range(1..=255)).on_hover_text("How many passes: each one burns the places dark enough for it, so black gets every pass and burns deepest").changed();
                    ui.end_row();
                }
            });
            ui.label(RichText::new(adjust.dither.hint()).size(11.0));
            if adjust.dither == Dither::Slice3D {
                ui.label(RichText::new("Each step burns at the layer's max power. Try a small test first: depth depends on the laser and the material, and diode lasers on wood mostly darken rather than carve.").size(11.0));
            }
            ui.horizontal(|ui| {
                if ui.button("Trace Image…").clicked() {
                    app.trace.target = Some(app.doc.shapes[i].id);
                    app.trace.preview_for = None;
                    app.trace.layer = app.current_layer_for_vectors();
                    app.win_trace = true;
                }
                if ui.button("AI Outline (MCP)…").clicked() {
                    app.trace.target = Some(app.doc.shapes[i].id);
                    app.win_mcp = true;
                }
            });
        }
        ShapeKind::Group(ch) => {
            ui.label(format!("{} shapes inside. Ungroup to edit them one by one.", ch.len()));
        }
        ShapeKind::Path(pd) => {
            ui.label(format!("{} points, {} segments", pd.verts.len(), pd.prims.len()));
            if ui.button("Edit points").clicked() {
                app.tool = Tool::Nodes;
            }
        }
        _ => {}
    }
    if let Some(w) = add_word {
        let now = ui.input(|i| i.time);
        app.add_word(&w, now);
    }
    if changed {
        if !app.canvas.prop_drag {
            app.checkpoint();
            app.canvas.prop_drag = true;
        }
        app.doc.shapes[i].kind = kind;
        app.touch();
    }
    if let Some((side, level)) = realign {
        app.checkpoint();
        app.doc.shapes[i].align_text(side, level);
        app.touch();
    }
    if layer != app.doc.shapes[i].layer {
        app.checkpoint();
        app.doc.shapes[i].set_layer(layer);
        app.doc.sync_cuts();
    }
    // a test square's own settings (in place of some of its layer's)
    let own = app.doc.shapes[i].cut;
    if !own.is_empty() {
        ui.separator();
        ui.label(RichText::new("Own settings").strong());
        ui.label(RichText::new(format!("{} (the rest from layer {})", own.summary(), layer_name(app.doc.shapes[i].layer))).size(11.5));
        ui.horizontal(|ui| {
            if ui.button("Save as material…").on_hover_text("This square burned the way you wanted? Keep its settings in your material library").clicked() {
                let l = app.doc.shapes[i].layer;
                let base = app.doc.cut(l).cloned().unwrap_or_else(|| CutSetting::new(l));
                app.ask_save_material(own.apply(&base), own.pulse_width, None);
            }
            if ui.button("Use the layer's").on_hover_text("Forget this shape's own settings: it burns like the rest of its layer").clicked() {
                app.checkpoint();
                app.doc.shapes[i].cut = CutOverride::default();
                app.touch();
            }
        });
    }
}

/// The top of the Laser panel: what the laser is doing, which artboard burns, and the three buttons that run it.
/// It doesn't scroll, and nothing that appears during a job comes above it, so Stop is always in the same place.
fn laser_head(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    let now = ui.input(|i| i.time);
    status_line(ui, app);
    crate::boardui::burn_choice(ui, app);
    let w = ((ui.available_width() - 16.0) / 3.0).max(60.0);
    ui.horizontal(|ui| {
        for (a, name, fill, ink) in [(Action::LaserPause, if app.laser.state.starts_with("Hold") { "Resume" } else { "Pause" }, theme::PAUSE, Color32::from_rgb(43, 29, 0)), (Action::LaserStop, "Stop", theme::STOP, Color32::WHITE), (Action::LaserStart, "Start", theme::START, Color32::WHITE)] {
            // always in color, so they're found at once; pressing one that can't work says why
            let r = ui.add(egui::Button::new("").fill(fill).min_size(vec2(w, 42.0))).on_hover_text(app.tooltip(a));
            let board = (a == Action::LaserStart && app.doc.boards.len() > 1).then(|| app.job_name());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, match &board {
                Some(b) => format!("{name}: {b}"),
                None => name.to_string(),
            }));
            let c = r.rect.center();
            let up = if board.is_some() { 7.0 } else { 0.0 };
            ui.painter().text(c - vec2(0.0, up), Align2::CENTER_CENTER, name, egui::FontId::proportional(15.0), ink);
            if let Some(b) = board {
                // what Start burns
                let g = crate::boardui::fitted(ui, &b, egui::FontId::proportional(11.5), ink, r.rect.width() - 10.0);
                ui.painter().galley(pos2(c.x - g.size().x / 2.0, c.y + 3.0), g, ink);
            }
            if r.clicked() {
                match app.why_not(a) {
                    Some(why) => app.error(why, now),
                    None => run.push(a),
                }
            }
        }
    });
}

fn laser(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    use crate::gcode::{Controller, Family};
    let col = theme::colors(ui.visuals().dark_mode);
    let kind = app.settings.device.controller;
    let w = ((ui.available_width() - 16.0) / 3.0).max(60.0);
    if let Some((a, b)) = app.work.sending {
        let p = a as f32 / b.max(1) as f32;
        ui.add(egui::ProgressBar::new(p).text(format!("Sending the job to the laser {:.0}%", p * 100.0)));
    }
    let (sent, total) = app.laser.progress;
    let now = ui.input(|i| i.time);
    if let Some((est, elapsed, remaining, frac)) = crate::app::job_timing(app, now) {
        let done = total > 0 && sent >= total;
        ui.add(egui::ProgressBar::new(frac as f32).text(format!("{:.0}%", frac * 100.0)));
        egui::Grid::new("job_time").num_columns(2).spacing(vec2(10.0, 2.0)).show(ui, |ui| {
            ui.label("Estimated");
            ui.label(fmt_time(est));
            ui.end_row();
            ui.label("Elapsed time");
            ui.label(fmt_time(elapsed));
            ui.end_row();
            ui.label("Remaining");
            ui.label(if done { "finishing…".to_string() } else { format!("about {}", fmt_time(remaining)) });
            ui.end_row();
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    } else if let Some(t) = app.job_finished_after {
        ui.label(RichText::new(format!("Last job finished in {}", fmt_time(t))).color(Color32::from_rgb(70, 200, 110)));
    } else if total > 0 {
        ui.add(egui::ProgressBar::new(sent as f32 / total as f32).text(format!("{sent} / {total} lines")));
    }
    #[cfg(usb_lasers)]
    if let Some(r) = &app.usb_job {
        let p = r.progress.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
        ui.add(egui::ProgressBar::new(p).text(if p < 1.0 { format!("Sending {:.0}%", p * 100.0) } else { "Working…".to_string() }));
    }
    // a Ruida counts from its home corner: ask for it first
    if kind == Controller::Ruida && !app.settings.device.home_set {
        let mut save = false;
        home_corner(ui, app, &mut save);
        if save {
            app.save_settings(now);
        }
    }
    // job summary / preview
    if app.preview_on {
        if app.job.is_none() {
            app.job = Some(app.design_job());
        }
        if let Some(job) = &app.job {
            ui.label(RichText::new("Preview").strong());
            // same summary as LightBurn's preview window
            ui.label(format!("Cut distance: {} (~{})", long_len(app.settings.units, job.cut_length), fmt_time(job.cut_seconds)));
            ui.label(format!("Rapid moves: {} (~{})", long_len(app.settings.units, job.travel_length), fmt_time(job.travel_seconds)));
            ui.label(RichText::new(format!("Total time estimated: {}", fmt_time(job.seconds))).strong());
            if job.skipped_outside > 0 {
                ui.label(RichText::new(format!("{} shape(s) outside the bed are left out of the job.", job.skipped_outside)).color(Color32::from_rgb(235, 90, 80)));
            }
            ui.horizontal(|ui| {
                let label = if app.preview_playing { "Pause preview" } else { "Play preview" };
                if ui.add(egui::Button::new(RichText::new(label).strong()).min_size(vec2(64.0, 26.0))).on_hover_text("Animate the laser path on screen: nothing burns").clicked() {
                    if !app.preview_playing && app.preview_t >= 0.999 {
                        app.preview_t = 0.0;
                    }
                    app.preview_playing = !app.preview_playing;
                }
                ui.add(egui::Slider::new(&mut app.preview_t, 0.0..=1.0).show_value(false));
            });
            ui.horizontal(|ui| {
                ui.label("Speed");
                for s in [1.0f32, 10.0, 50.0, 200.0] {
                    ui.selectable_value(&mut app.preview_speed, s, format!("{}×", s));
                }
            });
            ui.label(RichText::new(format!("{} of {}", fmt_time(job.seconds * app.preview_t as f64), fmt_time(job.seconds))).size(11.0));
            ui.horizontal(|ui| {
                if ui.button("Close preview").clicked() {
                    app.preview_on = false;
                }
                if ui.button(format!("{}…", app.job_file_label())).clicked() {
                    run.push(Action::ExportGcode);
                }
            });
        }
        ui.separator();
    }
    let ruida = kind == Controller::Ruida;
    // the last chance to see a spelling mistake before it is burned
    let bad = app.misspelled_here();
    if bad > 0 && ui.link(RichText::new(format!("{bad} word{} may be misspelled. Check spelling\u{2026}", if bad == 1 { "" } else { "s" })).color(crate::spell::WRONG)).clicked() {
        run.push(Action::CheckSpelling);
    }
    // places marked to be cut again
    if !app.marks().is_empty() {
        let label = match app.recut_plan() {
            Some(p) if !p.lines.is_empty() => format!("Recut marked places ({})\u{2026}", long_len(app.settings.units, app.recut_plan.as_ref().map(|p| p.length).unwrap_or(0.0))),
            _ => "Recut marked places\u{2026}".to_string(),
        };
        if ui.add(egui::Button::new(RichText::new(label).strong()).min_size(vec2(ui.available_width(), 28.0))).on_hover_text(app.tooltip(Action::LaserRecut)).clicked() {
            run.push(Action::LaserRecut);
        }
    }
    let rows: &[&[Action]] = if ruida {
        &[&[Action::LaserFrame, Action::LaserFrameShape, Action::LaserHome], &[Action::LaserSend, Action::LaserFiles, Action::ExportGcode], &[Action::LaserGoOrigin, Action::ToolPosition]]
    } else if kind.family() == Family::GCode {
        &[&[Action::LaserFrame, Action::LaserFrameShape, Action::LaserHome], &[Action::LaserGoOrigin, Action::ToolPosition, Action::ExportGcode]]
    } else {
        &[&[Action::LaserFrame, Action::LaserHome, Action::ExportGcode]]
    };
    for row in rows {
        ui.horizontal(|ui| {
            for a in *row {
                let r = ui.add_enabled(app.enabled(*a), egui::Button::new(app.label(*a)).min_size(vec2(w, 26.0))).on_hover_text(app.tooltip(*a));
                let r = match app.why_not(*a) {
                    Some(why) => r.on_disabled_hover_text(why),
                    None => r,
                };
                if r.clicked() {
                    run.push(*a);
                }
            }
        });
    }
    // (other lasers always burn at the design's position on the bed)
    if kind.family() == Family::GCode || ruida {
        job_start(ui, app);
    }
    ui.horizontal(|ui| {
        if ui.checkbox(&mut app.cut_selected, "Cut Selected Graphics").on_hover_text("Send only the shapes that are selected (also for Preview and saved job files)").changed() {
            app.job = None;
        }
        let from = app.settings.job_start.from;
        if app.cut_selected && from != crate::gcode::StartFrom::Absolute {
            let mut on = app.settings.job_start.selection_origin;
            if ui.checkbox(&mut on, "Use Selection Origin").on_hover_text("On: the job's anchor point is taken from the selected shapes alone.\nOff: from everything on the artboard, so the selected shapes burn where they would in the whole job").changed() {
                app.settings.job_start.selection_origin = on;
                app.job = None;
                app.save_settings(ui.input(|i| i.time));
            }
        } else {
            ui.add_enabled(false, egui::Checkbox::new(&mut false, "Use Selection Origin")).on_disabled_hover_text("For Cut Selected Graphics with Start from User origin or Current position");
        }
    });
    ui.horizontal(|ui| {
        let mut on = app.settings.device.opt.on;
        if ui.checkbox(&mut on, "Optimize Cut Path").on_hover_text("Put the shapes in a better order (Optimization Settings). Off: they are cut in the order they were drawn").changed() {
            app.settings.device.opt.on = on;
            app.job = None;
            app.save_settings(ui.input(|i| i.time));
        }
        ui.menu_button("Optimization Settings", |ui| {
            if !app.settings.device.opt.on {
                ui.label("Optimize Cut Path is off, so these wait.");
            }
            let o = &mut app.settings.device.opt;
            let mut save = ui.checkbox(&mut o.reduce_travel, "Reduce travel moves").on_hover_text("Go to the nearest shape next").changed();
            save |= ui.checkbox(&mut o.inner_first, "Cut inner shapes first").changed();
            save |= ui.checkbox(&mut o.best_direction, "Choose best direction").on_hover_text("Open lines from either end").changed();
            save |= ui.checkbox(&mut o.best_start, "Choose best starting point").on_hover_text("Closed shapes").changed();
            if save {
                app.job = None;
                app.save_settings(ui.input(|i| i.time));
            }
        })
        .response
        .on_hover_text("The order shapes on the same layer are cut in");
    });
    if app.cut_selected && app.sel.is_empty() {
        ui.label(RichText::new("Nothing is selected, so there's nothing to cut.").size(11.0).color(col.weak));
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Devices").on_hover_text("Choose the laser's controller, work area and origin").clicked() {
            app.win_settings = true;
        }
        ui.label(format!("{} · {} × {} mm", app.settings.device.name, fmt_num(app.settings.device.width), fmt_num(app.settings.device.height)));
    });
    match kind {
        Controller::Ruida => ruida_connection(ui, app),
        Controller::EzCad2 => {
            let g = &app.settings.device.galvo;
            ui.label(format!("{} galvo, {} {} lens, over USB", g.source.label(), fmt_num(app.settings.units.round(g.lens)), app.settings.units.suffix()));
            #[cfg(not(usb_lasers))]
            ui.colored_label(egui::Color32::from_rgb(200, 110, 20), "USB lasers aren't supported on this system yet.");
            ui.label(RichText::new("The work area is the lens field. Layer speed, power and frequency (Hz) are used. Set the source, lens, orientation and correction file in Settings. Not yet tested on a real machine: start at low power.").size(11.0).color(col.weak));
        }
        Controller::K40Nano => {
            ui.horizontal(|ui| {
                ui.label(format!("K40 with a {} board, over USB", app.settings.device.board));
                #[cfg(usb_lasers)]
                if ui.button("Unlock rail").on_hover_text("Let the head be moved by hand").clicked() {
                    app.usb_job = Some(crate::k40::usb::command("IS2P", "Rail unlocked: the head can be moved by hand".into()));
                }
            });
            #[cfg(not(usb_lasers))]
            ui.colored_label(egui::Color32::from_rgb(200, 110, 20), "USB lasers aren't supported on this system yet; Save EGV File still works.");
            ui.label(RichText::new("Home before the first job: jobs start from the back-left corner. Set the power with the knob on the laser; layer speeds are used, layer power isn't.").size(11.0).color(col.weak));
        }
        _ if kind.family() == Family::GCode => connection(ui, app),
        _ => {}
    }
}

/// A colored dot and what the laser says it's doing.
fn status_line(ui: &mut Ui, app: &mut App) {
    let col = theme::colors(ui.visuals().dark_mode);
    let green = if ui.visuals().dark_mode { Color32::from_rgb(70, 200, 110) } else { Color32::from_rgb(20, 120, 60) };
    let (text, on) = if app.can_move() {
        let l = &app.laser;
        (if l.connected { format!("{}   X {:.2}  Y {:.2}", if l.state == "Hold" { "Paused" } else { &l.state }, l.reported.0, l.reported.1) } else { l.state.clone() }, l.connected)
    } else {
        ("Opened for each job".to_string(), false)
    };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.5, if on { green } else { col.weak });
        ui.label(RichText::new(text).color(if on { green } else { col.weak }));
        if app.can_move() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let busy = app.laser.state.starts_with("Connecting");
                if ui.add_enabled(!busy, egui::Button::new(RichText::new(if on { "Disconnect" } else { "Connect" }).strong())).on_hover_text("Connect to the laser, or disconnect").clicked() {
                    let now = ui.input(|i| i.time);
                    app.connect_laser(now);
                    app.save_settings(now);
                }
            });
        }
    });
}

/// A Ruida: USB or network, the corner it counts from, and Connect.
fn ruida_connection(ui: &mut Ui, app: &mut App) {
    let col = theme::colors(ui.visuals().dark_mode);
    let now = ui.input(|i| i.time);
    let mut save = false;
    #[cfg(not(target_arch = "wasm32"))]
    let mut find = false;
    #[cfg(not(target_arch = "wasm32"))]
    ui.horizontal(|ui| {
        let busy = app.laser.connected || app.laser.state.starts_with("Connecting");
        ui.add_enabled_ui(!busy, |ui| {
            let d = &mut app.settings.device;
            egui::ComboBox::from_id_salt("ruida_by").width(92.0).selected_text(if d.by_network { "Network" } else { "USB cable" }).show_ui(ui, |ui| {
                save |= ui.selectable_value(&mut d.by_network, false, "USB cable").changed();
                save |= ui.selectable_value(&mut d.by_network, true, "Network").changed();
            });
            if d.by_network {
                save |= ui.add(egui::TextEdit::singleline(&mut d.ip).hint_text("192.168.1.100").desired_width(110.0)).on_hover_text("The laser's network address, shown on its own screen").lost_focus();
                find = ui.button("Find").on_hover_text("Look for the laser on your home network and on every network cable").clicked();
            } else {
                let shown = if d.port.is_empty() { "find it for me".to_string() } else { d.port.clone() };
                egui::ComboBox::from_id_salt("ruida_port").width(118.0).selected_text(shown).show_ui(ui, |ui| {
                    save |= ui.selectable_value(&mut d.port, String::new(), "find it for me").changed();
                    for p in &app.ports {
                        save |= ui.selectable_value(&mut d.port, p.clone(), p).changed();
                    }
                });
            }
        });
        if !app.settings.device.by_network && !app.laser.connected && icon_button(ui, Icon::Refresh, 16.0).on_hover_text("Look for USB ports again").clicked() {
            app.ports = Laser::ports();
        }
    });
    #[cfg(not(target_arch = "wasm32"))]
    {
        if find {
            app.find_laser();
        }
        if app.settings.device.by_network && !app.settings.device.cable.is_empty() && !app.laser.connected {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Reached through {}, set up by LaserCraft.", app.settings.device.cable)).size(11.0).color(col.weak));
                if ui.small_button("Undo").on_hover_text("Give the computer's network socket its own settings back").clicked() {
                    let socket = std::mem::take(&mut app.settings.device.cable);
                    std::thread::spawn(move || crate::link::undo_cable(&socket));
                    save = true;
                }
            });
        }
    }
    #[cfg(target_arch = "wasm32")]
    ui.label("A Ruida laser can't be connected from the browser. Use Save RD File, or the desktop program.");
    if app.settings.device.home_set {
        home_corner(ui, app, &mut save);
    }
    if let Some((w, h)) = app.work.bed.filter(|(w, h)| (w - app.settings.device.width).abs() > 1.0 || (h - app.settings.device.height).abs() > 1.0) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("The laser says its bed is {} × {} mm.", fmt_num(w.round()), fmt_num(h.round()))).color(Color32::from_rgb(200, 110, 20)));
            if ui.button("Use that size").clicked() {
                (app.settings.device.width, app.settings.device.height) = (w.round(), h.round());
                app.job = None;
                save = true;
            }
        });
    }
    ui.label(RichText::new("New: not yet tested on a real Ruida laser. Keep a hand near the laser's own stop button.").size(11.0).color(col.weak));
    if save {
        app.save_settings(now);
    }
}

/// The corner a Ruida counts from.
fn home_corner(ui: &mut Ui, app: &mut App, save: &mut bool) {
    let col = theme::colors(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        let d = &mut app.settings.device;
        let missing = !d.home_set;
        ui.label(if missing { RichText::new("Home corner").strong().color(if ui.visuals().dark_mode { Color32::from_rgb(255, 140, 130) } else { theme::STOP }) } else { RichText::new("Home corner") });
        let corners = [([0, 2], "Back left"), ([2, 2], "Back right"), ([0, 0], "Front left"), ([2, 0], "Front right")];
        let shown = if missing { "choose…" } else { corners.iter().find(|(o, _)| *o == d.origin).map(|(_, n)| *n).unwrap_or("choose…") };
        egui::ComboBox::from_id_salt("ruida_corner").width(110.0).selected_text(shown).show_ui(ui, |ui| {
            for (o, name) in corners {
                if ui.selectable_label(!missing && d.origin == o, name).clicked() {
                    (d.origin, d.home_set) = (o, true);
                    app.job = None;
                    *save = true;
                }
            }
        })
        .response
        .on_hover_text("The corner the head goes to when you turn the laser on, seen from where you stand in front of it. Jobs are placed from this corner.");
    });
    if !app.settings.device.home_set {
        ui.label(RichText::new("Choose the corner the head goes to when you turn the laser on. Jobs are placed from there.").size(11.5).color(col.weak));
    }
}

/// The serial port, speed and Connect button of a G-code laser.
fn connection(ui: &mut Ui, app: &mut App) {
    let dev = &mut app.settings.device;
    ui.horizontal(|ui| {
        ui.label("Port");
        #[cfg(not(target_arch = "wasm32"))]
        {
            egui::ComboBox::from_id_salt("port").selected_text(if dev.port.is_empty() { "choose…".to_string() } else { dev.port.clone() }).show_ui(ui, |ui| {
                if app.ports.is_empty() {
                    ui.label("No serial ports found");
                }
                for p in &app.ports {
                    ui.selectable_value(&mut dev.port, p.clone(), p);
                }
            });
            if icon_button(ui, Icon::Refresh, 16.0).on_hover_text("Look for ports again").clicked() {
                app.ports = Laser::ports();
            }
        }
        // The browser has no port names: ask it which USB serial adapter to use, then remember that one.
        #[cfg(target_arch = "wasm32")]
        {
            let chosen = crate::laser_web::port_label();
            ui.label(if chosen.is_empty() { "none chosen".to_string() } else { chosen });
            if ui.button("Choose port…").on_hover_text("Pick the laser's USB serial adapter (Chrome or Edge)").clicked() {
                crate::laser_web::choose_port();
            }
        }
    });
    #[cfg(target_arch = "wasm32")]
    if !crate::laser_web::supported() {
        ui.colored_label(Color32::from_rgb(230, 150, 60), "This browser has no Web Serial: connect from Chrome or Edge on a computer.");
    } else {
        ui.colored_label(Color32::from_rgb(230, 150, 60), "Experimental: controlling a laser from the browser is new and little tested. Stay with the laser and keep its emergency stop or power switch within reach.")
            .on_hover_text("If this tab is closed or reloaded, the browser crashes, or the computer goes to sleep during a job, the laser stops getting commands and may stop with the beam still on. Keep the tab open and the computer awake until the job ends, and be ready to switch the laser off. For long jobs, the desktop app is the safer choice.");
    }
    ui.horizontal(|ui| {
        ui.label("Baud");
        egui::ComboBox::from_id_salt("baud").selected_text(dev.baud.to_string()).show_ui(ui, |ui| {
            for b in [9600, 57600, 115200, 230400, 250000] {
                ui.selectable_value(&mut dev.baud, b, b.to_string());
            }
        });
        let label = if app.laser.connected { "Disconnect" } else { "Connect" };
        #[cfg(target_arch = "wasm32")]
        let can_connect = app.laser.connected || !crate::laser_web::port_label().is_empty();
        #[cfg(not(target_arch = "wasm32"))]
        let can_connect = app.laser.connected || !dev.port.is_empty();
        if ui.add_enabled(can_connect, egui::Button::new(label)).clicked() {
            if app.laser.connected {
                app.laser.send(Cmd::Disconnect);
            } else {
                app.laser.send(Cmd::Connect { port: dev.port.clone(), baud: dev.baud });
            }
        }
    });
}

/// Move the head by hand, and set where jobs start from.
fn move_panel(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    let col = theme::colors(ui.visuals().dark_mode);
    status_line(ui, app);
    if !app.can_move() {
        ui.label("Moving the head from here doesn't work with this kind of laser.");
        return;
    }
    if !app.laser.connected {
        ui.label(RichText::new("Connect in the Laser panel first.").color(col.weak));
    }
    let step = app.jog_step;
    let mut jog: Option<(f64, f64)> = None;
    egui::Grid::new("jog").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
        ui.label("");
        if jog_button(ui, Icon::ArrowUp).clicked() {
            jog = Some((0.0, step));
        }
        ui.label("");
        ui.end_row();
        if jog_button(ui, Icon::ArrowLeft).clicked() {
            jog = Some((-step, 0.0));
        }
        if jog_button(ui, Icon::Home).on_hover_text(app.tooltip(Action::LaserHome)).clicked() {
            run.push(Action::LaserHome);
        }
        if jog_button(ui, Icon::ArrowRight).clicked() {
            jog = Some((step, 0.0));
        }
        ui.end_row();
        ui.label("");
        if jog_button(ui, Icon::ArrowDown).clicked() {
            jog = Some((0.0, -step));
        }
        ui.label("");
        ui.end_row();
    });
    ui.horizontal(|ui| {
        ui.label("Step");
        for s in [0.1, 1.0, 10.0, 50.0] {
            ui.selectable_value(&mut app.jog_step, s, fmt_num(s));
        }
        ui.label("mm");
    });
    if let Some((dx, dy)) = jog {
        let now = ui.input(|i| i.time);
        app.jog(dx, dy, now);
    }
    ui.horizontal(|ui| {
        for a in [Action::ToolPosition, Action::LaserGoOrigin] {
            if ui.add_enabled(app.laser.connected, egui::Button::new(app.label(a))).on_hover_text(app.tooltip(a)).clicked() {
                run.push(a);
            }
        }
    });
    if !has_console(app) {
        return;
    }
    ui.horizontal(|ui| {
        if ui.button("Set origin here").on_hover_text("G92 X0 Y0: jobs start from where the head is now. LaserCraft still keeps them on the bed if the laser was homed first.").clicked() {
            app.set_origin_here(ui.input(|i| i.time));
        }
        if app.laser.g92 && ui.button("Clear origin").on_hover_text("G92.1: back to the laser's own zero (Settings → Laser → Origin)").clicked() {
            app.laser.send(Cmd::Send(vec!["G92.1".into()]));
            app.laser.origin = Some((0.0, 0.0));
            app.laser.g92 = false;
        }
        if ui.button("Unlock").on_hover_text("$X — clear an alarm").clicked() {
            app.laser.send(Cmd::Send(vec!["$X".into()]));
        }
    });
}

/// What the laser says, and a line to type commands to it.
fn console(ui: &mut Ui, app: &mut App) {
    egui::ScrollArea::vertical().id_salt("console").max_height((ui.available_height() - 34.0).max(80.0)).stick_to_bottom(true).show(ui, |ui| {
        for l in &app.laser.console {
            ui.label(RichText::new(l).monospace().size(11.0));
        }
    });
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut app.console_input).hint_text("Type a command, e.g. $$").desired_width(180.0));
        if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button("Send").clicked() {
            let cmd = std::mem::take(&mut app.console_input);
            if !cmd.trim().is_empty() {
                app.laser.log(format!("> {cmd}"));
                app.laser.send(Cmd::Send(vec![cmd]));
            }
        }
    });
}

/// Start from: where Frame, Start and Save G-code put the job on the laser.
fn job_start(ui: &mut Ui, app: &mut App) {
    use crate::gcode::{Family, StartFrom};
    let gcode_laser = app.settings.device.controller.family() == Family::GCode || app.is_ruida();
    let mut js = app.settings.job_start;
    ui.horizontal(|ui| {
        ui.label("Start from");
        ui.add_enabled_ui(gcode_laser, |ui| {
            egui::ComboBox::from_id_salt("start_from").selected_text(js.from.label()).show_ui(ui, |ui| {
                for f in StartFrom::ALL {
                    ui.selectable_value(&mut js.from, f, f.label());
                }
            });
        })
        .response
        .on_hover_text(
            "Absolute coordinates: the job burns where it sits on the bed in LaserCraft.\nUser origin: the job's anchor point goes to a point you save.\nCurrent position: the job's anchor point goes where the head is now (a saved G-code file starts from wherever the head is when it runs).",
        );
    });
    if !gcode_laser {
        ui.label(RichText::new("This laser always burns at the design's position on the bed.").size(11.0));
    } else if js.from != StartFrom::Absolute {
        ui.horizontal(|ui| {
            ui.label("Job anchor");
            anchor_picker(ui, &mut js.anchor, "The job's {} goes to the start point");
        });
        if js.from == StartFrom::UserOrigin {
            let u = app.settings.units;
            ui.horizontal(|ui| {
                ui.label("X");
                ui.add(u.len(&mut js.user_origin.0, -10_000.0, 10_000.0, 0.1));
                ui.label("Y");
                ui.add(u.len(&mut js.user_origin.1, -10_000.0, 10_000.0, 0.1));
                let homed = app.laser.connected && app.laser.homed && app.laser.origin.is_some();
                let r = ui.add_enabled(homed, egui::Button::new("Here")).on_hover_text("Save the head's position as the user origin").on_disabled_hover_text("Connect and home the laser first, so LaserCraft knows where the head is on the bed");
                if r.clicked() {
                    let o = app.laser.origin.unwrap_or((0.0, 0.0));
                    let pos = app.laser.pos;
                    js.user_origin = if app.laser.machine_pos { pos } else { (pos.0 + o.0, pos.1 + o.1) };
                }
            });
        }
        if js.from == StartFrom::CurrentPosition && !(app.laser.homed && app.laser.origin.is_some()) {
            ui.label(RichText::new("Not homed: LaserCraft can only check that the job is no bigger than the bed. Frame it first.").size(11.0).color(Color32::from_rgb(220, 140, 40)));
        }
    }
    if app.is_ruida() {
        use crate::gcode::Finish;
        ui.horizontal(|ui| {
            ui.label("When finished");
            egui::ComboBox::from_id_salt("finish").width(150.0).selected_text(js.finish.label()).show_ui(ui, |ui| {
                for f in Finish::ALL {
                    ui.selectable_value(&mut js.finish, f, f.label());
                }
            })
            .response
            .on_hover_text("Where the head goes after a job, laser off. The laser parks it in its own way first; then LaserCraft moves it.\nLeave it to the laser: it stays where the laser's own Return position setting puts it.");
        });
        if js.finish == Finish::Point {
            let u = app.settings.units;
            ui.horizontal(|ui| {
                ui.label("X");
                ui.add(u.len(&mut js.finish_at.0, 0.0, app.settings.device.width, 0.1));
                ui.label("Y");
                ui.add(u.len(&mut js.finish_at.1, 0.0, app.settings.device.height, 0.1));
                if ui.add_enabled(app.laser.connected, egui::Button::new("Here")).on_hover_text("Use the head's position now").on_disabled_hover_text("Connect to the laser first").clicked() {
                    js.finish_at = app.laser.pos;
                }
            });
        }
    }
    // saved once a drag or typing has finished, not on every frame of it
    let dirty_id = egui::Id::unique("job_start_unsaved");
    if js != app.settings.job_start {
        app.settings.job_start = js;
        app.job = None;
        ui.data_mut(|d| d.insert_temp(dirty_id, true));
    }
    if ui.data(|d| d.get_temp::<bool>(dirty_id).unwrap_or(false)) && !ui.input(|i| i.pointer.any_down()) && !ui.ctx().egui_wants_keyboard_input() {
        ui.data_mut(|d| d.insert_temp(dirty_id, false));
        app.save_settings(ui.input(|i| i.time));
    }
}

/// Project tabs above the bed. Returns a tab to close, if asked.
pub fn project_tabs(ui: &mut Ui, app: &mut App) -> Option<usize> {
    let col = theme::colors(ui.visuals().dark_mode);
    let mut switch = None;
    let mut close = None;
    let mut dup = None;
    let mut new_tab = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for i in 0..app.tabs.len() {
            let (name, dirty) = app.tab_title(i);
            let active = i == app.active_tab;
            let text = format!("{}{}", if dirty { "• " } else { "" }, name);
            let fill = if active { col.bar } else { col.head };
            egui::Frame::NONE.fill(fill).corner_radius(egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    // renaming happens right in the tab: Rename… (right-click) or double-click turns the name into a
                    // text box; Enter or clicking elsewhere keeps it, Escape cancels
                    if let Some((j, buf)) = app.tab_rename.as_mut().filter(|(j, _)| *j == i) {
                        let _ = j;
                        let te = ui.add(egui::TextEdit::singleline(buf).desired_width(140.0).font(egui::TextStyle::Body));
                        if !te.has_focus() && !te.lost_focus() {
                            te.request_focus();
                        }
                        let esc = ui.input(|k| k.key_pressed(egui::Key::Escape));
                        if esc {
                            app.tab_rename = None;
                        } else if te.lost_focus() {
                            let name = buf.clone();
                            app.rename_tab(i, &name);
                            app.tab_rename = None;
                        }
                        return;
                    }
                    let r = ui.add(egui::Label::new(RichText::new(text).color(if active { col.text } else { col.weak })).sense(Sense::click())).on_hover_text("Double-click or right-click to rename");
                    if r.clicked() {
                        switch = Some(i);
                    }
                    if r.double_clicked() {
                        app.tab_rename = Some((i, app.tab_title(i).0));
                    }
                    // the same menu as LightBurn's page tabs: Insert, Duplicate, Rename…, —, Remove
                    r.context_menu(|ui| {
                        if ui.button("New Tab").clicked() {
                            new_tab = true;
                            ui.close();
                        }
                        if ui.button("Duplicate Tab").clicked() {
                            dup = Some(i);
                            ui.close();
                        }
                        if ui.button("Rename Tab…").on_hover_text("Leave blank for the file name / default name").clicked() {
                            app.tab_rename = Some((i, app.tab_title(i).0));
                            ui.close();
                        }
                        ui.separator();
                        if ui.add_enabled(app.tabs.len() > 1, egui::Button::new("Close Tab")).clicked() {
                            close = Some(i);
                            ui.close();
                        }
                    });
                    if app.tabs.len() > 1 && ui.add(egui::Button::new(RichText::new("×").size(12.0)).frame(false)).on_hover_text("Close tab").clicked() {
                        close = Some(i);
                    }
                });
            });
        }
        if ui.add(egui::Button::new(RichText::new("+").size(14.0)).frame(false)).on_hover_text("New project tab (copy and paste works between tabs)").clicked() {
            app.new_tab(None);
        }
    });
    if new_tab {
        app.new_tab(None);
    }
    if let Some(i) = switch {
        app.switch_tab(i);
    }
    if let Some(i) = dup {
        app.switch_tab(i);
        let d = app.doc.clone();
        app.new_tab(Some(d));
    }
    close
}

pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size + 6.0, size + 6.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, theme::colors(ui.visuals().dark_mode).hover);
    }
    crate::icons::paint(ui.painter(), r.shrink(3.0), icon, &crate::toolbar::pal(ui, false, true));
    resp
}

fn jog_button(ui: &mut Ui, icon: Icon) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(44.0, 34.0), Sense::click());
    let c = theme::colors(ui.visuals().dark_mode);
    ui.painter().rect_filled(r, 6.0, if resp.hovered() { c.hover } else { ui.visuals().widgets.inactive.bg_fill });
    crate::icons::paint(ui.painter(), egui::Rect::from_center_size(r.center(), vec2(20.0, 20.0)), icon, &crate::toolbar::pal(ui, false, true));
    resp
}

/// A number field with − / + buttons; the mouse wheel over it and ↑/↓ while it has focus also step it.
/// Shift = 10× steps, Ctrl = ÷10. Returns true while it's being changed continuously (drag/scroll).
fn num_field(ui: &mut Ui, id: &str, v: &mut f64, step: f64, suffix: &str, min: Option<f64>) -> bool {
    let mut busy = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mods = ui.input(|i| i.modifiers);
        let k = if mods.shift { 10.0 } else if mods.ctrl || mods.command { 0.1 } else { 1.0 };
        let st = step * k;
        let lo = min.unwrap_or(f64::NEG_INFINITY);
        if ui.add(egui::Button::new("−").min_size(vec2(22.0, 22.0)).sense(Sense::CLICK)).clicked() {
            *v = (*v - st).max(lo);
        }
        let resp = ui.add(crate::settings::num(v).speed(st * 0.5).max_decimals(3).suffix(suffix).range(lo..=f64::INFINITY)).on_hover_text("Scroll or use ↑/↓ to adjust");
        ui.push_id(id, |_| {});
        if ui.add(egui::Button::new("+").min_size(vec2(22.0, 22.0)).sense(Sense::CLICK)).clicked() {
            *v += st;
        }
        if resp.hovered() {
            let sc = ui.input(|i| i.smooth_scroll_delta.y);
            if sc.abs() > 0.0 {
                // one step per notch of the wheel (smooth scrolling arrives spread over frames)
                let acc_id = egui::Id::unique(("num_scroll", id));
                let acc = ui.ctx().data_mut(|d| {
                    let a = d.get_temp_mut_or_default::<f32>(acc_id);
                    *a += sc;
                    let out = *a;
                    if out.abs() >= 30.0 {
                        *a = 0.0;
                    }
                    out
                });
                if acc.abs() >= 30.0 {
                    *v = (*v + st * acc.signum() as f64).max(lo);
                }
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
                busy = true;
            }
        }
        if resp.has_focus() {
            let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
            if up {
                *v += st;
            }
            if down {
                *v = (*v - st).max(lo);
            }
        }
        busy |= resp.dragged();
    });
    busy
}

/// The vertical text button: a small menu with the ways a text can run.
pub fn align_buttons(ui: &mut Ui, side: &mut crate::model::TextSide, level: &mut Option<crate::model::TextSide>) {
    use crate::model::TextSide;
    let col = theme::colors(ui.visuals().dark_mode);
    let mut one = |ui: &mut Ui, on: bool, name: &str, tip: &str, draw: &dyn Fn(egui::Rect) -> Vec<[egui::Pos2; 2]>| {
        let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, name));
        let edge = if on { Some(theme::ACCENT) } else if resp.hovered() { Some(col.weak) } else { None };
        if let Some(c) = edge {
            ui.painter().rect_stroke(r, 4.0, egui::Stroke::new(if on { 1.5 } else { 1.0 }, c), egui::StrokeKind::Inside);
        }
        let ink = if ui.is_enabled() { col.text } else { col.weak };
        for l in draw(r.shrink(5.0)) {
            ui.painter().line_segment(l, egui::Stroke::new(1.5, ink));
        }
        resp.on_hover_text(tip).clicked()
    };
    ui.spacing_mut().item_spacing.x = 2.0;
    for (k, s) in TextSide::ALL.into_iter().enumerate() {
        let (name, tip) = [("Align left", "Lines start at the left, and the text grows to the right"), ("Align middle", "Lines are centered, and the text grows to both sides"), ("Align right", "Lines end at the right, and the text grows to the left")][k];
        let bars = |r: egui::Rect| {
            [1.0, 0.55, 0.8]
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    let (y, x) = (r.top() + r.height() * (i as f32 * 0.42 + 0.08), r.left() + r.width() * (1.0 - w) * k as f32 / 2.0);
                    [egui::pos2(x, y), egui::pos2(x + r.width() * w, y)]
                })
                .collect()
        };
        if one(ui, *side == s, name, tip, &bars) {
            *side = s;
        }
    }
    ui.add_space(6.0);
    for (k, s) in TextSide::ALL.into_iter().enumerate() {
        let (name, tip) = [("Align top", "The top stays put when lines are added"), ("Align center height", "The middle stays put when lines are added"), ("Align bottom", "The bottom stays put when lines are added")][k];
        // a line, and the text against it
        let bars = |r: egui::Rect| {
            let y = r.top() + r.height() * k as f32 / 2.0;
            let (t, b) = match k {
                0 => (r.top() + 3.0, r.bottom()),
                1 => (r.top() + 1.0, r.bottom() - 1.0),
                _ => (r.top(), r.bottom() - 3.0),
            };
            vec![[egui::pos2(r.left(), y), egui::pos2(r.right(), y)], [egui::pos2(r.left() + r.width() * 0.3, t), egui::pos2(r.left() + r.width() * 0.3, b)], [egui::pos2(r.left() + r.width() * 0.7, t), egui::pos2(r.left() + r.width() * 0.7, b)]]
        };
        if one(ui, *level == Some(s), name, tip, &bars) {
            // pressed again: as it was before it could be chosen
            *level = if *level == Some(s) { None } else { Some(s) };
        }
    }
}

/// Vertical text: stacked letters, or the text on its side.
pub fn flow_button(ui: &mut Ui, flow: &mut crate::model::TextFlow) {
    use crate::model::TextFlow;
    let on = *flow != TextFlow::Across;
    let r = icon_button(ui, crate::icons::Icon::TextFlow, 16.0);
    if on {
        ui.painter().rect_stroke(r.rect, 4.0, egui::Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Inside);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Vertical text"));
    egui::Popup::menu(&r).show(|ui| {
        for f in TextFlow::ALL {
            let tip = match f {
                TextFlow::Across => "Normal text",
                TextFlow::Stacked => "Upright letters, one below the other, like a shop sign",
                TextFlow::Turned => "Read from top to bottom, like the back of a book",
            };
            if ui.selectable_label(*flow == f, f.label()).on_hover_text(tip).clicked() {
                *flow = f;
                ui.close();
            }
        }
    });
    r.on_hover_text("Vertical text: stack the letters, or turn the text on its side");
}

/// A long distance (a job's cut length) in the chosen units, whole mm or inches to one decimal.
pub fn long_len(u: crate::settings::Units, mm: f64) -> String {
    match u {
        crate::settings::Units::Mm => format!("{mm:.0} mm"),
        crate::settings::Units::Inch => format!("{:.1} in", mm / 25.4),
    }
}

/// A small 3 × 3 grid of dots to choose a point of a box. `what` says what it's for, with `{}` for the
/// point's name. True when changed.
pub fn anchor_picker(ui: &mut Ui, anchor: &mut [u8; 2], what: &str) -> bool {
    let size = 13.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(size * 3.0, size * 3.0), Sense::click());
    let col = theme::colors(ui.visuals().dark_mode);
    ui.painter().rect_stroke(rect.shrink(size / 2.0 - 1.0), 0.0, Stroke::new(1.0, col.weak), egui::StrokeKind::Middle);
    let mut changed = false;
    for gx in 0..3u8 {
        for gy in 0..3u8 {
            // gy 0 = bottom, drawn at the bottom
            let c = rect.min + vec2((gx as f32 + 0.5) * size, (2.0 - gy as f32 + 0.5) * size);
            let on = *anchor == [gx, gy];
            ui.painter().circle_filled(c, if on { 4.5 } else { 2.5 }, if on { ACCENT } else { col.weak });
            if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| (p - c).abs().max_elem() <= size / 2.0) && !on {
                *anchor = [gx, gy];
                changed = true;
            }
        }
    }
    let names = [["bottom-left", "left middle", "top-left"], ["bottom middle", "center", "top middle"], ["bottom-right", "right middle", "top-right"]];
    resp.on_hover_text(format!("{}. Click a dot to change.", what.replace("{}", names[anchor[0] as usize][anchor[1] as usize])));
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gcode::Controller;

    fn app_with(shapes: &[(f64, f64, usize)]) -> App {
        let mut app = App::new(crate::settings::Settings::default());
        for (x, y, layer) in shapes {
            app.doc.shapes.push(Shape::new(ShapeKind::Rect { w: 20.0, h: 10.0, cr: 0.0 }, Xform::translate(*x, *y), *layer));
        }
        app.doc.sync_cuts();
        app
    }

    #[test]
    fn typed_numbers_change_the_selection_and_undo_in_one_step() {
        let mut app = app_with(&[(50.0, 40.0, 0)]);
        app.sel = vec![0];
        app.lock_aspect = true;
        let old = BoxEdit::of(&app);
        assert!((old.x - 40.0).abs() < 1e-9 && (old.y - 35.0).abs() < 1e-9 && (old.w - 20.0).abs() < 1e-9);
        // wider, keeping the proportions, from the bottom-left corner
        apply_box(&mut app, &old, &BoxEdit { w: 40.0, ..old }, false);
        let b = app.selection_box();
        assert!((b.width() - 40.0).abs() < 1e-6 && (b.height() - 20.0).abs() < 1e-6 && (b.min.x - 40.0).abs() < 1e-6 && (b.min.y - 35.0).abs() < 1e-6);
        assert_eq!(app.undo.len(), 1);
        // moved
        let old = BoxEdit::of(&app);
        apply_box(&mut app, &old, &BoxEdit { x: 0.0, ..old }, false);
        assert!(app.selection_box().min.x.abs() < 1e-6);
        // nothing typed: nothing to undo
        let n = app.undo.len();
        let old = BoxEdit::of(&app);
        apply_box(&mut app, &old, &old.clone(), false);
        assert_eq!(app.undo.len(), n);
    }

    #[test]
    fn cut_selected_sends_only_the_selection() {
        let mut app = app_with(&[(50.0, 40.0, 0), (150.0, 100.0, 0)]);
        let all = app.machine_job();
        app.cut_selected = true;
        app.sel = vec![1];
        let one = app.machine_job();
        assert!((one.cut_length - all.cut_length / 2.0).abs() < 0.01, "{} of {}", one.cut_length, all.cut_length);
        assert!(one.moves.iter().filter(|m| m.power > 0.0).all(|m| m.to.x > 100.0), "only the second shape");
        assert!(app.enabled(Action::LaserStart));
        // with nothing selected there's nothing to send
        app.sel.clear();
        assert!(!app.enabled(Action::LaserStart) && !app.enabled(Action::ExportGcode) && !app.enabled(Action::Preview));
    }

    #[test]
    fn a_ruida_offers_only_what_works() {
        let mut app = app_with(&[(50.0, 40.0, 0)]);
        app.laser.connected = true;
        for a in [Action::LaserStop, Action::LaserPause, Action::LaserHome, Action::LaserFrame] {
            assert!(app.enabled(a), "{a:?} with a connected G-code laser");
        }
        app.settings.device.controller = Controller::Ruida;
        for a in [Action::LaserStop, Action::LaserPause, Action::LaserHome, Action::LaserFrame, Action::LaserFrameShape, Action::LaserConnect, Action::LaserSend, Action::LaserFiles, Action::LaserGoOrigin, Action::ToolPosition] {
            assert!(app.enabled(a), "{a:?} works with a connected Ruida");
        }
        // nothing connected: the buttons stay in color, and say why they can't do anything
        app.laser.connected = false;
        assert!(app.why_not(Action::LaserStop).unwrap().contains("No laser is connected"));
        assert!(app.why_not(Action::LaserStart).is_none(), "shows the preview");
        app.doc.shapes.clear();
        assert!(app.why_not(Action::LaserStart).unwrap().contains("nothing to burn"));
        app.settings.device.controller = Controller::Trocen;
        assert!(!app.enabled(Action::LaserStop));
        app.settings.device.controller = Controller::Ruida;
        app.doc.shapes.push(Shape::new(ShapeKind::Rect { w: 10.0, h: 10.0, cr: 0.0 }, Xform::translate(50.0, 40.0), 0));
        assert!(app.enabled(Action::LaserStart) && app.enabled(Action::ExportGcode));
        assert_eq!(app.label(Action::ExportGcode), "Save RD File");
        assert!(!has_console(&app));
    }

    #[test]
    fn light_is_the_default_and_dark_is_remembered() {
        use crate::settings::{Settings, Theme};
        assert!(Settings::default().theme == Theme::Light);
        assert!(Settings::from_json(&serde_json::json!({})).theme == Theme::Light);
        let s = Settings { theme: Theme::Dark, ..Default::default() };
        assert!(Settings::from_json(&s.to_json()).theme == Theme::Dark);
    }
}
