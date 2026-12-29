//! The window around the bed, laid out like LightBurn's: menus, the main toolbar, a bar for size, position and
//! text, the tools down the left side, and the color palette and status bar along the bottom. (The panels
//! docked on the right are in `panels.rs`.)

use crate::actions::Action;
use crate::app::{fmt_time, App, SideTab};
use crate::model::*;
use crate::settings::Theme;
use crate::theme::{self, ACCENT};
use crate::toolbar::{self, logo_texture, own_title_bar, small_icon_button, window_buttons};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};

/// One line of a menu.
pub enum Item {
    Do(Action),
    Line,
    Sub(&'static str, &'static [Item]),
    /// Recently opened projects.
    Recent,
    /// Light or dark.
    Display,
    /// The docked panels, ticked when showing.
    Panels,
    ResetLayout,
}
use Item::*;

/// Every command is in one of these (checked by a test), so nothing needs a toolbar button to be found.
pub const MENUS: &[(&str, &[Item])] = &[
    (
        "File",
        &[
            Do(Action::New),
            Do(Action::NewTab),
            Do(Action::DuplicateTab),
            Recent,
            Do(Action::Open),
            Do(Action::Import),
            Do(Action::Notes),
            Line,
            Do(Action::Save),
            Do(Action::SaveAs),
            Do(Action::ExportGcode),
            Do(Action::Export),
            Line,
            Do(Action::CloseTab),
            Do(Action::Exit),
        ],
    ),
    (
        "Edit",
        &[
            Do(Action::Undo),
            Do(Action::Redo),
            Line,
            Do(Action::SelectAll),
            Do(Action::Cut),
            Do(Action::Copy),
            Do(Action::CopyPicture),
            Do(Action::Duplicate),
            Do(Action::Paste),
            Do(Action::PasteInPlace),
            Do(Action::Delete),
            Line,
            Do(Action::ConvertToPath),
            Do(Action::JoinPaths),
            Line,
            Do(Action::Settings),
            Do(Action::Shortcuts),
        ],
    ),
    (
        "Tools",
        &[
            Do(Action::ToolSelect),
            Do(Action::ToolLine),
            Do(Action::ToolPen),
            Do(Action::ToolArc),
            Do(Action::ToolRect),
            Do(Action::ToolEllipse),
            Do(Action::ToolPolygon),
            Do(Action::ToolStar),
            Do(Action::ToolNodes),
            Do(Action::ToolTrim),
            Do(Action::ToolTabs),
            Do(Action::ToolStartPoint),
            Do(Action::ToolText),
            Do(Action::ToolMeasure),
            Line,
            Do(Action::Barcode),
            Do(Action::Generators),
            Line,
            Do(Action::Offset),
            Do(Action::Weld),
            Do(Action::BoolUnion),
            Do(Action::BoolSubtract),
            Do(Action::BoolIntersect),
            Do(Action::ToolFillet),
            Do(Action::ToolWarp),
            Sub(
                "Text",
                &[Do(Action::TextOnPath), Do(Action::TextOnCircle), Do(Action::VariableText), Do(Action::CheckSpelling), Do(Action::Bolden), Do(Action::StencilBridges)],
            ),
            Sub(
                "Image",
                &[
                    Do(Action::TraceImage),
                    Do(Action::TraceMcp),
                    Line,
                    Do(Action::ToolWand),
                    Do(Action::ToolLasso),
                    Do(Action::SelectionToPath),
                    Do(Action::ClearSelection),
                    Line,
                    Do(Action::ImageMask),
                    Do(Action::ImageMaskOut),
                    Do(Action::ImageInvert),
                    Do(Action::ImageReset),
                ],
            ),
            Sub(
                "Points",
                &[Do(Action::NodeSmooth), Do(Action::NodeCorner), Do(Action::NodeLine), Do(Action::NodeCurve), Do(Action::NodeInsert), Do(Action::NodeBreak)],
            ),
            Sub("Sketch", &[Do(Action::ToolDimension), Do(Action::ToolRelate), Do(Action::ToggleConstruction)]),
        ],
    ),
    (
        "Arrange",
        &[
            Do(Action::Group),
            Do(Action::Ungroup),
            Line,
            Do(Action::FlipH),
            Do(Action::FlipV),
            Do(Action::ToolMirrorLine),
            Do(Action::RotateCW),
            Do(Action::RotateCCW),
            Line,
            Do(Action::ToolDistance),
            Sub(
                "Align",
                &[Do(Action::AlignLeft), Do(Action::AlignVCenter), Do(Action::AlignRight), Line, Do(Action::AlignTop), Do(Action::AlignHCenter), Do(Action::AlignBottom)],
            ),
            Sub("Distribute", &[Do(Action::DistributeH), Do(Action::DistributeV)]),
            Sub("Dock", &[Do(Action::DockLeft), Do(Action::DockRight), Do(Action::DockUp), Do(Action::DockDown)]),
            Do(Action::PageCenter),
            Do(Action::Nest),
            Line,
            Do(Action::GridArray),
            Do(Action::CircularArray),
            Do(Action::PathPattern),
            Do(Action::AlignToPath),
            Do(Action::EditArray),
            Line,
            Do(Action::BreakApart),
            Do(Action::PushFront),
            Do(Action::PushBack),
        ],
    ),
    (
        "Artboards",
        &[
            Do(Action::NewBoard),
            Do(Action::DuplicateBoard),
            Do(Action::AddBoards),
            Line,
            Do(Action::NextBoard),
            Do(Action::PreviousBoard),
            Do(Action::TidyBoards),
            Line,
            Do(Action::DeleteBoard),
        ],
    ),
    (
        "Laser Tools",
        &[
            Do(Action::LaserConnect),
            Do(Action::LaserHome),
            Do(Action::LaserFrame),
            Do(Action::LaserFrameShape),
            Do(Action::LaserGoOrigin),
            Do(Action::ToolPosition),
            Line,
            Do(Action::LaserStart),
            Do(Action::LaserPause),
            Do(Action::LaserStop),
            Line,
            Do(Action::ToolRecut),
            Do(Action::LaserRecut),
            Line,
            Do(Action::LaserSend),
            Do(Action::LaserFiles),
            Line,
            Do(Action::Camera),
            Do(Action::Rotary),
            Do(Action::TestCalibrate),
            Do(Action::Materials),
            Do(Action::SaveLayerDefaults),
        ],
    ),
    (
        "Window",
        &[
            ResetLayout,
            Line,
            Do(Action::Preview),
            Do(Action::PreviewPlay),
            Sub("Zoom", &[Do(Action::ZoomPage), Do(Action::ZoomBoards), Do(Action::ZoomSelection), Do(Action::ZoomIn), Do(Action::ZoomOut), Do(Action::ToolPan)]),
            Do(Action::ToggleFilled),
            Do(Action::ToggleGrid),
            Do(Action::InvertBed),
            Line,
            Display,
            Line,
            Do(Action::SidePanels),
            Panels,
        ],
    ),
    ("Help", &[Do(Action::Help), Do(Action::WelcomeTour), Do(Action::CommandSearch), Line, Do(Action::CheckUpdates), Do(Action::GitHubPage)]),
];

/// The main toolbar: file, clipboard, view and settings, then arranging. `None` is a gap with a line.
const MAIN_BAR: &[Option<Action>] = &[
    Some(Action::New),
    Some(Action::Open),
    Some(Action::Save),
    Some(Action::Import),
    None,
    Some(Action::Undo),
    Some(Action::Redo),
    None,
    Some(Action::Copy),
    Some(Action::Cut),
    Some(Action::Paste),
    Some(Action::Delete),
    None,
    Some(Action::ToolPan),
    Some(Action::ZoomPage),
    Some(Action::ZoomIn),
    Some(Action::ZoomOut),
    Some(Action::ZoomSelection),
    None,
    Some(Action::Camera),
    Some(Action::Preview),
    None,
    Some(Action::Settings),
    None,
    Some(Action::Group),
    Some(Action::Ungroup),
    None,
    Some(Action::FlipH),
    Some(Action::FlipV),
    Some(Action::ToolMirrorLine),
    None,
    Some(Action::AlignLeft),
    Some(Action::AlignVCenter),
    Some(Action::AlignRight),
    Some(Action::AlignTop),
    Some(Action::AlignHCenter),
    Some(Action::AlignBottom),
    None,
    Some(Action::DistributeH),
    Some(Action::DistributeV),
    Some(Action::PageCenter),
    None,
    Some(Action::DockLeft),
    Some(Action::DockRight),
    Some(Action::DockUp),
    Some(Action::DockDown),
    None,
    Some(Action::PushFront),
    Some(Action::PushBack),
];

/// Down the left side: drawing tools, then the ones that change shapes.
const DRAW_TOOLS: &[Action] = &[
    Action::ToolSelect,
    Action::ToolLine,
    Action::ToolPen,
    Action::ToolRect,
    Action::ToolEllipse,
    Action::ToolPolygon,
    Action::ToolNodes,
    Action::ToolTrim,
    Action::ToolTabs,
    Action::ToolRecut,
    Action::ToolText,
    Action::ToolMeasure,
    Action::ToolDistance,
];
const SHAPE_TOOLS: &[Action] = &[
    Action::Offset,
    Action::Weld,
    Action::BoolUnion,
    Action::BoolSubtract,
    Action::BoolIntersect,
    Action::GridArray,
    Action::CircularArray,
    Action::ToolFillet,
];

fn menu_items(ui: &mut Ui, app: &mut App, items: &'static [Item], run: &mut Vec<Action>) {
    for it in items {
        match it {
            Do(a) => {
                // things that are on or off have a tick box
                if matches!(a, Action::ToggleFilled | Action::ToggleGrid | Action::InvertBed | Action::SidePanels | Action::Preview) {
                    let (mut on, key) = (app.is_active(*a), app.settings.keymap.label(*a));
                    let name = if key.is_empty() { a.label().to_string() } else { format!("{}  ({key})", a.label()) };
                    if ui.add_enabled(app.enabled(*a), egui::Checkbox::new(&mut on, name)).on_hover_text(a.tip()).clicked() {
                        run.push(*a);
                        ui.close();
                    }
                    continue;
                }
                let b = egui::Button::new(app.label(*a)).shortcut_text(app.settings.keymap.label(*a));
                if ui.add_enabled(app.enabled(*a), b).on_hover_text(a.tip()).clicked() {
                    run.push(*a);
                    ui.close();
                }
            }
            Line => {
                ui.separator();
            }
            Sub(name, items) => {
                ui.menu_button(*name, |ui| menu_items(ui, app, items, run));
            }
            Recent => {
                let list = app.settings.recent.clone();
                ui.add_enabled_ui(!list.is_empty(), |ui| {
                    ui.menu_button("Recent Projects", |ui| {
                        for p in &list {
                            let path = std::path::Path::new(p);
                            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
                            if ui.button(name).on_hover_text(p).clicked() {
                                ui.close();
                                if !app.dirty || crate::app::confirm_discard() {
                                    let now = ui.input(|i| i.time);
                                    app.open_path(path.to_path_buf(), now);
                                }
                            }
                        }
                    });
                });
            }
            Display => {
                for (t, name) in [(Theme::Light, "Light display"), (Theme::Dark, "Dark display")] {
                    if ui.radio(app.settings.theme == t, name).clicked() {
                        app.settings.theme = t;
                        app.apply_theme(ui.ctx());
                        let now = ui.input(|i| i.time);
                        app.save_settings(now);
                        ui.close();
                    }
                }
            }
            Panels => {
                for t in SideTab::UPPER.into_iter().chain(SideTab::LOWER) {
                    if t == SideTab::Console && !crate::panels::has_console(app) {
                        continue;
                    }
                    let mut on = app.panel_open(t);
                    if ui.checkbox(&mut on, t.label()).clicked() {
                        app.open_panel(t);
                        ui.close();
                    }
                }
            }
            ResetLayout => {
                if ui.button("Reset to Default Layout").on_hover_text("Put the panels back to their first sizes and places").clicked() {
                    ui.ctx().data_mut(|d| d.remove_by_type::<egui::PanelState>());
                    app.open_panel(SideTab::Layers);
                    app.open_panel(SideTab::Laser);
                    ui.close();
                }
            }
        }
    }
}

/// The top row: logo, menus, the project's name, and (without the system's title bar) the window's buttons.
pub fn menu_row(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    let c = theme::colors(ui.visuals().dark_mode);
    let own_bar = own_title_bar(app);
    let mac = cfg!(target_os = "macos");
    if own_bar {
        // empty space drags the window; double-click maximizes (added first, so the menus on it win)
        let row = Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), 28.0));
        let r = ui.interact(row, egui::Id::unique("title_row"), Sense::click_and_drag());
        if r.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if r.double_clicked() {
            let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
    }
    egui::MenuBar::new().ui(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if own_bar && mac {
            // room for the window buttons macOS draws at the top left
            ui.add_space(70.0);
        }
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
        let logo = logo_texture(ui.ctx());
        ui.painter().image(logo.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.add_space(6.0);
        let start = ui.cursor().left();
        ui.spacing_mut().button_padding.x = 8.0;
        // once a menu is open, pointing at another name opens that one instead (as menus usually do)
        let ctx = ui.ctx().clone();
        let any_open = MENUS.iter().any(|(name, _)| egui::Popup::is_id_open(&ctx, egui::Id::unique(("menu", *name))));
        for (name, items) in MENUS {
            let id = egui::Id::unique(("menu", *name));
            let open = egui::Popup::is_id_open(&ctx, id);
            let r = ui.add(egui::Button::new(*name).selected(open).frame_when_inactive(false));
            if r.hovered() && any_open && !open {
                egui::Popup::open_id(&ctx, id);
            }
            egui::Popup::menu(&r).id(id).gap(2.0).show(|ui| {
                ui.set_min_width(240.0);
                // a long menu scrolls on a small screen
                let room = ctx.content_rect().height() - 60.0;
                if room < 700.0 {
                    egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, |ui| menu_items(ui, app, items, run));
                } else {
                    menu_items(ui, app, items, run);
                }
            });
        }
        let end = ui.cursor().left();
        app.ui_rects.insert("menus", Rect::from_x_y_ranges(start..=end, r.y_range()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if own_bar && !mac {
                window_buttons(ui);
                ui.add_space(8.0);
            }
            for a in [Action::Help, Action::CommandSearch] {
                if small_icon_button(ui, app, a, 16.0) {
                    run.push(a);
                }
            }
            ui.add_space(8.0);
            if ui.available_width() > 120.0 {
                ui.add(egui::Label::new(RichText::new(app.title()).color(c.weak)).truncate().selectable(false));
            }
        });
    });
}

fn gap(ui: &mut Ui) {
    let c = theme::colors(ui.visuals().dark_mode);
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range().shrink(3.0), Stroke::new(1.0, c.border));
}

pub fn main_toolbar(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
        for a in MAIN_BAR {
            match a {
                Some(a) => {
                    if small_icon_button(ui, app, *a, 18.0) {
                        run.push(*a);
                    }
                    if *a == Action::DockDown {
                        dock_options(ui, app);
                    }
                }
                None => gap(ui),
            }
        }
    });
}

/// The small arrow after the Dock buttons.
fn dock_options(ui: &mut Ui, app: &mut App) {
    let u = app.settings.units;
    let mut d = app.settings.dock;
    let r = ui.add_sized([16.0, 24.0], egui::Button::new("").frame(false));
    let (c, ink) = (r.rect.center(), if r.hovered() { theme::ACCENT } else { theme::colors(ui.visuals().dark_mode).text });
    ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)], ink, Stroke::NONE));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Dock options"));
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.label(RichText::new("Dock").strong());
        ui.checkbox(&mut d.as_group, "Move as group").on_hover_text("All selected parts stop together, as soon as one of them touches something.\nOff: each goes on until it touches something itself");
        ui.checkbox(&mut d.inner, "Lock inner objects").on_hover_text("What lies inside a part goes along with it: holes stay where they are in their part");
        ui.horizontal(|ui| {
            ui.label("Gap");
            ui.add(u.len(&mut d.gap, 0.0, 1000.0, 0.1)).on_hover_text("Stop this far before touching. Handy for the width of the cut");
        });
    });
    r.on_hover_text("Dock options: move as group, lock inner objects, gap");
    if d != app.settings.dock {
        app.settings.dock = d;
        let now = ui.input(|i| i.time);
        app.save_settings(now);
    }
}

/// The tools down the left side; in two columns when the window is too short for one.
pub fn tool_strip(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>, columns: usize) {
    let c = theme::colors(ui.visuals().dark_mode);
    ui.spacing_mut().item_spacing = vec2(2.0, STRIP_GAP);
    for (k, group) in [DRAW_TOOLS, SHAPE_TOOLS].into_iter().enumerate() {
        if k > 0 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().hline(r.x_range().shrink(4.0), r.center().y, Stroke::new(1.0, c.border));
        }
        for row in group.chunks(columns) {
            ui.horizontal(|ui| {
                for a in row {
                    if tool_button(ui, app, *a) {
                        run.push(*a);
                    }
                }
            });
        }
    }
}

const STRIP_BUTTON: f32 = 30.0;
const STRIP_GAP: f32 = 2.0;

/// How many columns the tool strip needs in a window this high.
pub fn strip_columns(height: f32) -> usize {
    let n = (DRAW_TOOLS.len() + SHAPE_TOOLS.len()) as f32;
    if n * (STRIP_BUTTON + STRIP_GAP) + 9.0 + STRIP_GAP + 12.0 <= height { 1 } else { 2 }
}

pub fn strip_width(columns: usize) -> f32 {
    columns as f32 * (STRIP_BUTTON + 2.0) + 8.0
}

fn tool_button(ui: &mut Ui, app: &App, a: Action) -> bool {
    let c = theme::colors(ui.visuals().dark_mode);
    let enabled = app.enabled(a);
    let active = app.is_active(a);
    let (r, resp) = ui.allocate_exact_size(vec2(STRIP_BUTTON, STRIP_BUTTON), if enabled { Sense::click() } else { Sense::hover() });
    if active {
        ui.painter().rect_filled(r, 4.0, c.accent_soft);
        ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    } else if resp.hovered() && enabled {
        ui.painter().rect_filled(r, 4.0, c.hover);
    }
    crate::icons::paint(ui.painter(), r.shrink(6.0), a.icon(), &toolbar::pal(ui, active, enabled));
    resp.on_hover_text(app.tooltip(a)).clicked()
}

/// Size, position and rotation of the selection, then font and spacing for text.
pub fn edit_bar(ui: &mut Ui, app: &mut App) {
    egui::ScrollArea::horizontal().id_salt("edit_bar").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        // two lines of boxes; single things sit halfway down (see `halfway`)
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.spacing_mut().interact_size.y = 22.0;
            size_and_position(ui, app);
            gap_tall(ui);
            text_options(ui, app);
        });
    });
}

/// Something one line high, centered on the two lines of boxes beside it.
fn halfway<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.add_space((48.0 - height) / 2.0);
        ui.horizontal(add).inner
    })
    .inner
}

fn gap_tall(ui: &mut Ui) {
    let c = theme::colors(ui.visuals().dark_mode);
    let (r, _) = ui.allocate_exact_size(vec2(5.0, 50.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, c.border));
}

fn size_and_position(ui: &mut Ui, app: &mut App) {
    let on = !app.sel.is_empty();
    let old = crate::panels::BoxEdit::of(app);
    let mut b = old;
    let u = app.settings.units;
    let step = if u == crate::settings::Units::Inch { 0.01 } else { 1.0 };
    let (mut pw, mut ph) = (100.0f64, 100.0f64);
    let mut busy = false;
    ui.add_enabled_ui(on, |ui| {
        let sfx = format!(" {}", u.suffix());
        let mut field = |ui: &mut Ui, v: &mut f64, lo: f64, sfx: &str, tip: &str| {
            let r = ui.add_sized([84.0, 22.0], crate::settings::num(v).speed(step * 0.5).max_decimals(3).range(lo..=f64::INFINITY).suffix(sfx)).on_hover_text(tip);
            busy |= r.dragged();
        };
        egui::Grid::new("bar_xy").num_columns(2).min_col_width(0.0).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
            ui.label("X");
            field(ui, &mut b.x, f64::NEG_INFINITY, &sfx, "Where the marked point of the selection is, left to right");
            ui.end_row();
            ui.label("Y");
            field(ui, &mut b.y, f64::NEG_INFINITY, &sfx, "Where the marked point of the selection is, front to back");
            ui.end_row();
        });
        let icon = if app.lock_aspect { crate::icons::Icon::Lock } else { crate::icons::Icon::Unlock };
        let tip = if app.lock_aspect { "Width and height change together. Click to change them separately" } else { "Width and height change separately. Click to keep the proportions" };
        if halfway(ui, 21.0, |ui| crate::panels::icon_button(ui, icon, 15.0).on_hover_text(tip).clicked()) {
            app.lock_aspect = !app.lock_aspect;
        }
        egui::Grid::new("bar_wh").num_columns(3).min_col_width(0.0).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
            // a percentage scales by that much when you press Enter, then reads 100 again
            let pct = |ui: &mut Ui, v: &mut f64| {
                ui.add_sized([62.0, 22.0], crate::settings::num(v).speed(0.0).max_decimals(2).range(0.01..=100_000.0).suffix(" %")).on_hover_text("Type a percentage to scale by, then press Enter");
            };
            ui.label("Width");
            field(ui, &mut b.w, 0.001, &sfx, "Width of the selection");
            pct(ui, &mut pw);
            ui.end_row();
            ui.label("Height");
            field(ui, &mut b.h, 0.001, &sfx, "Height of the selection");
            pct(ui, &mut ph);
            ui.end_row();
        });
    });
    if halfway(ui, 39.0, |ui| crate::panels::anchor_picker(ui, &mut app.settings.anchor, "X / Y set the {} of the selection, and it stays put when you change the size")) {
        let now = ui.input(|i| i.time);
        app.save_settings(now);
        return; // the numbers above were for the old point
    }
    ui.add_enabled_ui(on, |ui| {
        halfway(ui, 22.0, |ui| {
            ui.label("Rotate");
            busy |= ui.add_sized([70.0, 22.0], crate::settings::num(&mut b.rot).speed(1.0).max_decimals(3).suffix("°")).dragged();
        });
    });
    if halfway(ui, 22.0, |ui| ui.button(u.suffix()).on_hover_text("Switch between millimeters and inches").clicked()) {
        app.settings.units = if u == crate::settings::Units::Mm { crate::settings::Units::Inch } else { crate::settings::Units::Mm };
        let now = ui.input(|i| i.time);
        app.save_settings(now);
        return;
    }
    if pw != 100.0 {
        b.w = old.w * pw / 100.0;
    }
    if ph != 100.0 {
        b.h = old.h * ph / 100.0;
    }
    if on {
        crate::panels::apply_box(app, &old, &b, busy);
    }
}

/// Font, height and spacing: of the selected text, or for the next text you place.
fn text_options(ui: &mut Ui, app: &mut App) {
    let texts: Vec<usize> = app.sel.iter().copied().filter(|i| app.doc.shapes.get(*i).is_some_and(|s| matches!(s.kind, ShapeKind::Text { .. }))).collect();
    let (font, height, style) = match texts.first().map(|i| &app.doc.shapes[*i].kind) {
        Some(ShapeKind::Text { font, height, style, .. }) => (font.clone(), *height, style.clone()),
        _ => (app.new_font.clone(), app.new_text_height, app.new_text_style.clone()),
    };
    let u = app.settings.units;
    let mut spec = crate::fonts::FontSpec::parse(&font);
    let (spec0, h0) = (spec.clone(), height);
    let mut height = height;
    let mut spacing = style.letter_spacing;
    let mut weld = style.weld;
    let mut case = style.case;
    let mut flow = style.flow;
    let mut lines = style.line_spacing;
    let (mut side, mut level) = (style.side, style.level);
    let mut busy = false;
    egui::Grid::new("bar_text").num_columns(6).min_col_width(0.0).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        ui.label("Font");
        egui::ComboBox::from_id_salt("bar_font").selected_text(if spec.family.is_empty() { "Default (built-in)".to_string() } else { spec.family.clone() }).width(170.0).truncate().height(360.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
            let id = egui::Id::unique("bar_font_filter");
            let mut filter: String = ui.data(|d| d.get_temp(id).unwrap_or_default());
            ui.add(egui::TextEdit::singleline(&mut filter).hint_text("Search fonts…").desired_width(220.0));
            let f = filter.to_lowercase();
            if f.is_empty() && ui.selectable_label(spec.family.is_empty(), "Default (built-in)").clicked() {
                spec.family.clear();
                ui.close();
            }
            for fam in crate::fonts::families().iter().filter(|n| f.is_empty() || n.to_lowercase().contains(&f)) {
                if ui.selectable_label(spec.family == *fam, fam).clicked() {
                    spec.family = fam.clone();
                    ui.close();
                }
            }
            ui.data_mut(|d| d.insert_temp(id, filter));
        });
        ui.label("Height");
        busy |= ui.add_sized([76.0, 22.0], u.len(&mut height, 0.5, 500.0, 0.2)).dragged();
        ui.label("Lines");
        busy |= ui.add_enabled_ui(style.path.is_none(), |ui| ui.add_sized([76.0, 22.0], u.len(&mut lines, -200.0, 200.0, 0.1)).on_hover_text("Extra space between lines. Less than zero brings them closer").dragged()).inner;
        ui.end_row();
        ui.label("Style");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.toggle_value(&mut spec.bold, RichText::new(" B ").strong()).on_hover_text("Bold");
            ui.toggle_value(&mut spec.italic, RichText::new(" I ").italics()).on_hover_text("Italic");
            crate::panels::flow_button(ui, &mut flow);
            egui::ComboBox::from_id_salt("bar_case").selected_text(case.label()).width(92.0).show_ui(ui, |ui| {
                for k in TextCase::ALL {
                    ui.selectable_value(&mut case, k, k.label());
                }
            });
        });
        ui.label("Spacing");
        ui.horizontal(|ui| {
            busy |= ui.add_sized([76.0, 22.0], u.len(&mut spacing, -50.0, 200.0, 0.1)).on_hover_text("Extra space between letters").dragged();
            ui.checkbox(&mut weld, "Weld").on_hover_text("Merge overlapping letters into one outline, so overlaps aren't burned twice");
        });
        ui.label("Line up");
        ui.add_enabled_ui(style.path.is_none() && style.flow != crate::model::TextFlow::Stacked, |ui| ui.horizontal(|ui| crate::panels::align_buttons(ui, &mut side, &mut level)));
        ui.end_row();
    });
    let changed = spec != spec0 || height != h0 || spacing != style.letter_spacing || weld != style.weld || case != style.case || flow != style.flow || lines != style.line_spacing || (side, level) != (style.side, style.level);
    if !changed {
        return;
    }
    if texts.is_empty() {
        app.new_font = spec.to_qt();
        app.new_text_height = height;
        app.new_text_style.letter_spacing = spacing;
        app.new_text_style.weld = weld;
        app.new_text_style.case = case;
        app.new_text_style.flow = flow;
        app.new_text_style.line_spacing = lines;
        (app.new_text_style.side, app.new_text_style.level) = (side, level);
        return;
    }
    if !app.canvas.prop_drag {
        app.checkpoint();
        app.canvas.prop_drag = busy;
    }
    for i in texts {
        if (side, level) != (style.side, style.level) {
            app.doc.shapes[i].align_text(side, level);
        }
        if let ShapeKind::Text { font, height: h, style: st, backup, .. } = &mut app.doc.shapes[i].kind {
            // only what was changed, so several texts keep their other differences
            if spec != spec0 {
                let mut s = crate::fonts::FontSpec::parse(font);
                if spec.family != spec0.family {
                    s.family = spec.family.clone();
                }
                if spec.bold != spec0.bold {
                    s.bold = spec.bold;
                }
                if spec.italic != spec0.italic {
                    s.italic = spec.italic;
                }
                *font = s.to_qt();
            }
            if height != h0 {
                *h = height;
            }
            if spacing != style.letter_spacing {
                st.letter_spacing = spacing;
            }
            if weld != style.weld {
                st.weld = weld;
            }
            if case != style.case {
                st.case = case;
            }
            if flow != style.flow {
                st.flow = flow;
            }
            if lines != style.line_spacing {
                st.line_spacing = lines;
            }
            *backup = None;
        }
    }
    app.touch();
}

/// Black or white, whichever reads better on a layer's color.
pub fn ink_on([r, g, b]: [u8; 3]) -> Color32 {
    let l = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    if 0.2126 * l(r) + 0.7152 * l(g) + 0.0722 * l(b) > 0.179 { Color32::BLACK } else { Color32::WHITE }
}

/// A layer's number on its color ("00" … "29", "T1", "T2").
pub fn chip(ui: &mut Ui, layer: usize, size: egui::Vec2, selected: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let rgb = layer_rgb(layer);
    let c = theme::colors(ui.visuals().dark_mode);
    ui.painter().rect_filled(r, 3.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, c.weak.gamma_multiply(0.5)), StrokeKind::Inside);
    if selected {
        ui.painter().rect_stroke(r.expand(1.0), 4.0, Stroke::new(2.0, theme::SELECT), StrokeKind::Outside);
    }
    if size.x >= 18.0 {
        let name = layer_name(layer);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, name.trim_start_matches('C'), FontId::proportional(11.0), ink_on(rgb));
    }
    resp
}

/// The color palette along the bottom: each color is a layer.
pub fn palette(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let n = (COLOR_LAYERS + 2) as f32;
        let w = ((ui.available_width() - 5.0 * n) / n).clamp(12.0, 28.0).floor();
        egui::ScrollArea::horizontal().id_salt("palette").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(3.0);
                for l in 0..COLOR_LAYERS + 2 {
                    let resp = chip(ui, l, vec2(w, 21.0), app.current_layer == l);
                    if resp.on_hover_text(format!("{}: click to put the selection on this layer, and draw with it next", layer_name(l))).clicked() {
                        app.assign_layer(l);
                    }
                }
            });
        });
    });
}

pub fn status_bar(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    let col = theme::colors(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.checkbox(&mut app.allow.moving, "Move").on_hover_text("Off: dragging on the bed and the arrow keys don't move shapes");
        ui.checkbox(&mut app.allow.size, "Size").on_hover_text("Off: the handles don't change the size");
        ui.checkbox(&mut app.allow.rotate, "Rotate").on_hover_text("Off: the round handle doesn't rotate");
        ui.checkbox(&mut app.allow.shear, "Shear").on_hover_text("Off: Alt and a side handle don't slant shapes");
        // right to left: the snap buttons sit at the far right so they never move; the zoom and the cursor
        // position (which comes and goes) are to their left
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut sg = app.settings.snap_grid;
            if ui.toggle_value(&mut sg, "Grid snap").changed() {
                app.settings.snap_grid = sg;
            }
            let mut sp = app.settings.snap_points;
            if ui.toggle_value(&mut sp, "Smart guides").on_hover_text("Snap to endpoints, midpoints and centers; line up horizontally/vertically with points you rest on; parallel/perpendicular to lines you rest on").changed() {
                app.settings.snap_points = sp;
            }
            ui.label(RichText::new(format!("{:.0}%", app.view.zoom / 3.78 * 100.0)).color(col.weak)).on_hover_text("Zoom (100% ≈ real size on a 96 DPI screen)");
            let u = app.settings.units;
            if let Some(w) = app.canvas.hover_world {
                // counted from the laser's zero (Settings → Laser → Origin)
                let w = crate::gcode::Axes::of(&app.settings.device, false).to_laser(w + app.to_bed());
                ui.label(RichText::new(format!("X {:>8.2}  Y {:>8.2} {}", w.x * u.factor(), w.y * u.factor(), u.suffix())).monospace().color(col.weak));
            }
            // what's left of the row: a running job, or a hint for the tool
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let now = ui.input(|i| i.time);
                // a second Stop, for when another panel is open
                if app.job_started.is_some() || app.work.sending.is_some() {
                    let b = egui::Button::new(RichText::new("Stop").strong().color(egui::Color32::WHITE)).fill(theme::STOP);
                    if ui.add_enabled(app.enabled(Action::LaserStop), b).on_hover_text(app.tooltip(Action::LaserStop)).clicked() {
                        run.push(Action::LaserStop);
                    }
                }
                if let Some((_, elapsed, remaining, frac)) = crate::app::job_timing(app, now) {
                    ui.label(RichText::new(format!("Burning {:.0}% · {} elapsed · about {} left", frac * 100.0, fmt_time(elapsed), fmt_time(remaining))).color(ACCENT));
                }
                ui.add(egui::Label::new(RichText::new(app.tool.hint()).color(col.weak)).truncate()).on_hover_text(app.tool.hint());
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(items: &[Item], out: &mut Vec<Action>) {
        for i in items {
            match i {
                Do(a) => out.push(*a),
                Sub(_, s) => collect(s, out),
                _ => {}
            }
        }
    }

    #[test]
    fn every_command_is_in_the_menus_once() {
        let mut all = Vec::new();
        for (_, items) in MENUS {
            collect(items, &mut all);
        }
        for a in Action::ALL {
            let n = all.iter().filter(|x| *x == a).count();
            assert_eq!(n, 1, "{} is in the menus {n} times", a.label());
        }
    }

    #[test]
    fn layer_numbers_can_be_read_on_their_colors() {
        assert_eq!(ink_on([0, 0, 0]), Color32::WHITE);
        assert_eq!(ink_on([255, 255, 255]), Color32::BLACK);
        assert_eq!(ink_on([0, 224, 0]), Color32::BLACK);
        assert_eq!(ink_on([0, 0, 255]), Color32::WHITE);
    }

    #[test]
    fn the_tools_fit_beside_the_bed() {
        assert_eq!(strip_columns(700.0), 1);
        assert_eq!(strip_columns(420.0), 2);
    }
}
