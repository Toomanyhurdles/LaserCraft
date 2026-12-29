#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// builds without USB lasers (the browser, FreeBSD) leave out desktop-only features (USB lasers; in the browser
// also camera capture, AI and MCP), so code only those use would otherwise be reported as unused there
#![cfg_attr(not(usb_lasers), allow(dead_code, unused_imports, unused_mut))]

mod actions;
mod app;
mod autosave;
mod barcode;
mod calibrate;
mod camera;
mod colony;
mod burn;
mod canvas;
mod dialogs;
mod dims;
mod distance;
mod dock;
mod dxf;
mod export;
mod ezd;
mod fonts;
mod galvo;
mod gcode;
mod help;
mod generators;
mod geom;
mod icons;
mod imaging;
mod join;
mod k40;
mod laser;
#[cfg(target_arch = "wasm32")]
mod laser_web;
mod lbrn;
mod link;
mod linkui;
mod mcp;
mod nest;
#[cfg(not(target_arch = "wasm32"))]
mod nestsolve;
#[cfg(not(target_arch = "wasm32"))]
mod pack;
mod nodes;
mod materials;
mod matwin;
mod model;
mod ops;
mod panels;
mod pdf;
mod platform;
mod raster;
mod recut;
mod relations;
mod ruida;
mod lasers;
mod boards;
mod boardui;
mod toolbar;
mod rotary;
mod settings;
mod shortcuts;
mod sketch;
mod snap;
mod spell;
mod wand;
mod ai;
mod text;
mod theme;
mod toolpath;
mod tour;
mod stencil;
mod svg;
mod update;
mod vecio;
mod warp;
mod workbench;
mod vartext;
mod xml;

use app::{App, Screenshot};
use egui::{Event, Key};
use shortcuts::Chord;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const HELP: &str = "LaserCraft — laser design and control

Usage:
  lasercraft [project.lbrn2 | image.png]   open a project or image
  lasercraft --screenshot <file.png>       draw ~120 frames, save a picture of the window, exit
  lasercraft --find-laser [address]        look for a Ruida laser on the network and on every network cable
  lasercraft --mcp                         run as an MCP server on stdin/stdout (for AI assistants)
  lasercraft --vectorize <in.png> <out.svg> turn a color picture into an SVG (VTracer)
  lasercraft --help
";

struct Root {
    app: App,
    started: bool,
    last_title: String,
    open_on_start: Option<PathBuf>,
}

/// The screenshot window switch (LASERCRAFT_WIN) is `name`.
fn t_is(_app: &App, name: &str) -> bool {
    std::env::var("LASERCRAFT_WIN").is_ok_and(|v| v == name)
}

impl Root {
    fn new(screenshot: Option<PathBuf>, open: Option<PathBuf>) -> Root {
        let mut app = App::new(settings::Settings::load());
        if let Some(path) = screenshot {
            app.screenshot = Some(Screenshot { path, frame: 0, requested: false, result: Arc::new(Mutex::new(None)) });
            app.doc = app::demo_document(&app.settings.device);
            app.sel = vec![1];
            // LASERCRAFT_THEME=dark shows the dark display (light otherwise, whatever this computer's settings say)
            app.settings.theme = if std::env::var("LASERCRAFT_THEME").is_ok_and(|v| v == "dark") { settings::Theme::Dark } else { settings::Theme::Light };
            app.settings.ui_scale = 1.0;
            app.settings.filled_view = true;
            // LASERCRAFT_PANELS=move,materials brings those docked panels to the front
            for p in std::env::var("LASERCRAFT_PANELS").unwrap_or_default().split(',') {
                if let Some(t) = app::SideTab::UPPER.into_iter().chain(app::SideTab::LOWER).find(|t| t.label().to_ascii_lowercase().starts_with(p) && !p.is_empty()) {
                    app.open_panel(t);
                }
            }
            // LASERCRAFT_LASER=ruida shows the window as it is with that controller, on a 900 x 600 mm bed
            if let Ok(id) = std::env::var("LASERCRAFT_LASER") {
                app.settings.device.controller = gcode::Controller::from_id(&id);
                app.settings.device.name = app.settings.device.controller.label().to_string();
                (app.settings.device.width, app.settings.device.height) = (900.0, 600.0);
                app.doc = app::demo_document(&app.settings.device);
            }
            app.current_layer = 1;
            // LASERCRAFT_TOUR=<step> shows that tour step, LASERCRAFT_HELP=<topic> the Help window
            app.tour = std::env::var("LASERCRAFT_TOUR").ok().and_then(|v| v.parse().ok());
            // LASERCRAFT_TOOL=wand (lasso, line, rect, text, nodes…) shows that tool's options bar
            if let Ok(t) = std::env::var("LASERCRAFT_TOOL") {
                let tool = match t.as_str() {
                    "wand" => Some(app::Tool::Wand),
                    "lasso" => Some(app::Tool::Lasso),
                    "line" => Some(app::Tool::Line),
                    "rect" => Some(app::Tool::Rect),
                    "text" => Some(app::Tool::Text),
                    "nodes" => Some(app::Tool::Nodes),
                    "polygon" => Some(app::Tool::Polygon),
                    "star" => Some(app::Tool::Star),
                    "fillet" => Some(app::Tool::Fillet),
                    "arc" => Some(app::Tool::Arc),
                    "tabs" => Some(app::Tool::Tabs),
                    "recut" => Some(app::Tool::Recut),
                    _ => None,
                };
                if let Some(tool) = tool {
                    app.tool = tool;
                }
            }
            // LASERCRAFT_SCALE=1.25 shows the interface at that size
            if let Some(s) = std::env::var("LASERCRAFT_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
                app.settings.ui_scale = s;
            }
            // LASERCRAFT_UNITS=in shows the screenshot in inches
            if std::env::var("LASERCRAFT_UNITS").is_ok_and(|v| v == "in") {
                app.settings.units = settings::Units::Inch;
            }
            // LASERCRAFT_UNITS=mm: millimeters, whatever this computer's settings say
            if std::env::var("LASERCRAFT_UNITS").is_ok_and(|v| v == "mm") {
                app.settings.units = settings::Units::Mm;
            }
            // LASERCRAFT_ORIGIN=2,2 shows the laser's zero in another corner (2,2 rear right, 1,1 center)
            if let Some(o) = std::env::var("LASERCRAFT_ORIGIN").ok().and_then(|v| v.split_once(',').and_then(|(x, y)| Some([x.trim().parse().ok()?, y.trim().parse().ok()?]))) {
                app.settings.device.origin = gcode::valid_origin(o);
            }
            // LASERCRAFT_WIN=vartext / camera opens that window in the screenshot
            match std::env::var("LASERCRAFT_WIN").unwrap_or_default().as_str() {
                "vartext" => {
                    app.win_vartext = true;
                    app.doc.vartext.load("names.csv", "Name,Town\nAda Lovelace,London\nGrace Hopper,New York\nAlan Turing,Wilmslow\n");
                    app.sel = vec![2];
                }
                "camera" => app.open_panel(app::SideTab::Camera),
                "cut" => app.win_cut = true,
                // Test & Calibrate, and a power × speed grid with one square selected
                "test" => app.win_test = true,
                // text around a circle, and the Warp tool on the demo's text
                "textcircle" | "warp" => {
                    if let Some(i) = app.doc.shapes.iter().position(|s| matches!(s.kind, model::ShapeKind::Text { .. })) {
                        app.sel = vec![i];
                        if t_is(&app, "textcircle") {
                            let _ = app.text_on_path(true);
                            app.open_panel(app::SideTab::Properties);
                        } else {
                            app.warp = warp::Warp { kind: warp::WarpKind::Arch, amount: 0.5, ..Default::default() };
                            app.tool = app::Tool::Warp;
                        }
                    }
                }
                // a text bent with the Warp tool, still editable (Properties shows the warp)
                "warpedtext" => {
                    if let Some(i) = app.doc.shapes.iter().position(|s| matches!(s.kind, model::ShapeKind::Text { .. })) {
                        let _ = warp::apply(&mut app.doc, &[i], &warp::Warp { kind: warp::WarpKind::Arch, amount: 0.5, ..Default::default() });
                        app.sel = vec![i];
                        app.open_panel(app::SideTab::Properties);
                    }
                }
                // the BurnAnt benchmark, and a Colony tile for a material
                "burnant" => {
                    app.doc = colony::burnant();
                    calibrate::center_on_bed(&mut app.doc, &app.settings.device);
                    app.sel.clear();
                }
                "tile" => {
                    let mut c = model::CutSetting::new(0);
                    (c.speed, c.max_power, c.passes) = (8.0, 85.0, 2);
                    let m = materials::Material::from_cut(&c, "Birch plywood", 3.0, "My diode");
                    app.doc = colony::material_tile(&m, colony::TileSize::Card, 7, "2026-11-23");
                    calibrate::center_on_bed(&mut app.doc, &app.settings.device);
                    app.sel.clear();
                }
                "testgrid" => {
                    app.doc = calibrate::generate(&calibrate::TestParams::default(), &app.settings.device);
                    app.sel = vec![7];
                    app.open_panel(app::SideTab::Properties);
                }
                // a halftone picture selected, with its settings in Properties
                "halftone" => {
                    if let Some(i) = app.doc.shapes.iter().position(|s| s.is_bitmap()) {
                        if let model::ShapeKind::Bitmap { adjust, .. } = &mut app.doc.shapes[i].kind {
                            adjust.dither = model::Dither::Halftone;
                            adjust.halftone_lpi = 20.0;
                        }
                        app.sel = vec![i];
                        app.open_panel(app::SideTab::Properties);
                    }
                }
                // the Laser panel with Start from set to a user origin
                "jobstart" => {
                    app.open_panel(app::SideTab::Laser);
                    app.settings.job_start = gcode::JobStart { from: gcode::StartFrom::UserOrigin, anchor: [1, 1], user_origin: (120.0, 80.0), ..Default::default() };
                }
                // a cut layer's kerf and tabs settings, with tabs placed by hand and the job previewed
                "tabs" => {
                    let c = app.doc.cut_mut(app.current_layer);
                    c.mode = model::CutMode::Line;
                    c.kerf = 0.08;
                    c.tabs = model::Tabs { on: true, ..Default::default() };
                    app.preview_on = true;
                }
                "rotary" => {
                    app.win_rotary = true;
                    app.settings.device.rotary.enabled = true;
                }
                "settings" => app.win_settings = true,
                "boards" => {
                    app.keep_boards();
                    let names = ["Side panels", "Shelf and base", "Door", "Small parts", "Acrylic window"];
                    app.doc.boards[0].name = names[0].into();
                    for name in &names[1..] {
                        let n = app.doc.copy_board(0).unwrap_or(0);
                        app.doc.boards[n].name = (*name).into();
                    }
                    app.doc.boards[0].done = true;
                    app.doc.set_own(4, true);
                    app.doc.select_board(1);
                    app.sel.clear();
                    app.top_tab = app::SideTab::Boards;
                    app.zoom_to_fit_all();
                }
                // places marked to be cut again: the brush, and the question before the recut
                "recut" | "recutask" => {
                    app.keep_boards();
                    app.doc = model::Document::default();
                    app.keep_boards();
                    let b = app.board_rect();
                    app.doc.cuts = vec![model::CutSetting { speed: 20.0, max_power: 60.0, ..model::CutSetting::new(1) }];
                    for i in 0..8 {
                        let at = b.min + geom::p2(b.width() * (0.14 + 0.24 * (i % 4) as f64), b.height() * (0.3 + 0.4 * (i / 4) as f64));
                        let kind = if i % 3 == 1 { model::ShapeKind::Ellipse { rx: b.width() * 0.09, ry: b.width() * 0.09 } } else { model::ShapeKind::Rect { w: b.width() * 0.18, h: b.height() * 0.28, cr: b.width() * 0.02 } };
                        app.doc.shapes.push(model::Shape::new(kind, geom::Xform::translate(at.x, at.y), 1));
                    }
                    let r = b.width() * 0.012;
                    let q = |x: f64, y: f64| b.min + geom::p2(b.width() * x, b.height() * y);
                    app.paint_marks(&[q(0.05, 0.36), q(0.05, 0.25), q(0.07, 0.17)], r, false);
                    app.paint_marks(&[q(0.42, 0.44), q(0.46, 0.42)], r, false);
                    app.paint_marks(&[q(0.62, 0.84), q(0.71, 0.84), q(0.71, 0.7)], r, false);
                    app.sel.clear();
                    app.tool = app::Tool::Recut;
                    app.open_panel(app::SideTab::Laser);
                    app.win_recut = t_is(&app, "recutask");
                }
                // misspelled words: on the artboard, in Properties and in the Check Spelling window
                "spell" | "spelling" => {
                    app.doc = model::Document::default();
                    app.keep_boards();
                    app.settings.spell = spell::SpellSettings { lang: "en_AU".into(), ..Default::default() };
                    let b = app.board_rect();
                    for (k, (t, flow)) in [("Happy Birhtday Grandma", model::TextFlow::Across), ("Wellcome to our colourfull\nworkshop", model::TextFlow::Across), ("Recieved", model::TextFlow::Stacked)].into_iter().enumerate() {
                        let style = model::TextStyle { flow, ..Default::default() };
                        let at = geom::Xform::translate(b.min.x + b.width() * [0.4, 0.4, 0.9][k], b.min.y + b.height() * [0.75, 0.45, 0.8][k]);
                        app.doc.shapes.push(model::Shape::new(model::ShapeKind::Text { text: t.into(), font: fonts::DEFAULT_FONT.into(), height: b.height() * 0.08, style, backup: None }, at, 1));
                    }
                    app.sel = vec![1];
                    app.open_panel(app::SideTab::Properties);
                    app.win_spell = t_is(&app, "spelling");
                }
                // two parts and the distance between them; vertical text
                "distance" | "vertical" => {
                    app.doc = model::Document::default();
                    app.keep_boards();
                    let b = app.board_rect();
                    let q = |x: f64, y: f64| geom::Xform::translate(b.min.x + b.width() * x, b.min.y + b.height() * y);
                    if t_is(&app, "distance") {
                        let r = b.width() * 0.02;
                        app.doc.shapes.push(model::Shape::new(model::ShapeKind::Rect { w: b.width() * 0.5, h: b.height() * 0.5, cr: r }, q(0.4, 0.5), 1));
                        for x in [0.25, 0.5] {
                            app.doc.shapes.push(model::Shape::new(model::ShapeKind::Ellipse { rx: r, ry: r }, q(x, 0.55), 2));
                        }
                        app.start_distance();
                        app.pick_distance(1);
                        app.pick_distance(2);
                    } else {
                        for (k, flow) in model::TextFlow::ALL.into_iter().enumerate() {
                            let style = model::TextStyle { flow, ..Default::default() };
                            let text = if k == 1 { "OPEN\nCafe" } else { "OPEN Cafe" };
                            app.doc.shapes.push(model::Shape::new(model::ShapeKind::Text { text: text.into(), font: fonts::DEFAULT_FONT.into(), height: b.height() * 0.09, style, backup: None }, q(0.25 + 0.25 * k as f64, 0.7), 1));
                        }
                        app.sel = vec![1];
                        app.open_panel(app::SideTab::Properties);
                    }
                }
                // many parts nested over several artboards, before Apply
                "nestmany" => {
                    app.doc = model::Document::default();
                    app.keep_boards();
                    let b = app.board_rect();
                    app.doc.cuts = vec![model::CutSetting::new(1)];
                    let k = b.width() / 900.0;
                    let poly = |v: &[(f64, f64)]| model::ShapeKind::Path(model::PathData::polyline(&v.iter().map(|p| geom::p2(p.0 * k, p.1 * k)).collect::<Vec<_>>(), true));
                    let kinds = [
                        poly(&[(0.0, 0.0), (240.0, 0.0), (240.0, 60.0), (60.0, 60.0), (60.0, 180.0), (0.0, 180.0)]),
                        poly(&[(0.0, 0.0), (220.0, 0.0), (40.0, 160.0)]),
                        poly(&[(0.0, 0.0), (200.0, 0.0), (200.0, 50.0), (50.0, 50.0), (50.0, 150.0), (200.0, 150.0), (200.0, 200.0), (0.0, 200.0)]),
                        model::ShapeKind::Ellipse { rx: 60.0 * k, ry: 60.0 * k },
                        model::ShapeKind::Rect { w: 260.0 * k, h: 90.0 * k, cr: 0.0 },
                    ];
                    for i in 0..45 {
                        app.doc.shapes.push(model::Shape::new(kinds[i % 5].clone(), geom::Xform::translate(b.min.x + (30.0 + 13.0 * i as f64) * k, b.min.y + 120.0 * k), 1));
                    }
                    app.sel = (0..45).collect();
                    app.win_nest = true;
                    let set = nest::NestSettings { time_limit: 4.0, together: false, rotations: nest::Rotations::Every, step: 45.0, ..Default::default() };
                    app.settings.nest = set.clone();
                    if let Ok(job) = nest::prepare_on(&app.doc, &app.sel, app.board_rect(), app.settings.device.origin, &set) {
                        let r = nest::run(&job, &std::sync::atomic::AtomicBool::new(false), &|_| {});
                        app.canvas.pending_fit = Some(nest::boards_for(&app.doc, r.sheets).1.iter().fold(geom::BBox::EMPTY, |x, b| x.union(&b.rect())));
                        app.nest_result = Some((r, app.rev));
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                "update" => {
                    app.win_update = true;
                    update::net::check(app.update.clone());
                }
                "export" => app.win_export = true,
                "recover" => {
                    // sample entries only (nothing is read from or written to the data folder)
                    let t = autosave::wall_secs();
                    for (name, path, ago) in [("Coaster set", Some("/home/me/coasters.lbrn2"), 240.0), ("Untitled 2", None, 600.0)] {
                        app.autosave.found.push(autosave::Found { session: "sample".into(), tab: name.into(), name: name.into(), path: path.map(String::from), time: t - ago });
                    }
                    app.win_recover = true;
                }
                "nest" => {
                    // nest the demo's shapes on the work area and show the preview
                    app.win_nest = true;
                    app.sel = (0..app.doc.shapes.len()).collect();
                    let set = crate::nest::NestSettings { time_limit: 0.5, ..Default::default() };
                    if let Ok(job) = crate::nest::prepare_on(&app.doc, &app.sel, app.board_rect(), app.settings.device.origin, &set) {
                        let r = crate::nest::run(&job, &std::sync::atomic::AtomicBool::new(false), &|_| {});
                        app.nest_result = Some((r, app.rev));
                    }
                }
                "galvo" => {
                    app.settings.device.controller = gcode::Controller::EzCad2;
                    app.win_settings = true;
                }
                _ => {}
            }
            // LASERCRAFT_IMPORT=<file> shows an empty project with that file imported (SVG, pictures…)
            if let Ok(p) = std::env::var("LASERCRAFT_IMPORT") {
                if let Ok(bytes) = std::fs::read(&p) {
                    app.doc.shapes.clear();
                    app.sel.clear();
                    app.import_bytes(&p, bytes, 0.0);
                }
            }
            if let Some(t) = std::env::var("LASERCRAFT_HELP").ok().and_then(|v| v.parse().ok()) {
                app.win_help = true;
                app.help_topic = t;
            }
        } else if !app.settings.tour_done {
            // the first time LaserCraft runs, show the Welcome Tour
            app.tour = Some(0);
        }
        if app.screenshot.is_none() {
            // autosave into the app's data folder; offer back projects from a session that didn't close normally
            app.autosave = autosave::Autosave::new(autosave::Store::app());
            app.autosave.scan();
            app.win_recover = !app.autosave.found.is_empty();
        }
        Root { app, started: false, last_title: String::new(), open_on_start: open }
    }

    fn handle_keys(&mut self, ctx: &egui::Context, run: &mut Vec<actions::Action>) {
        let app = &mut self.app;
        if app.tour.is_some() {
            // the tour has the keyboard (→ next, ← back, Esc skip)
            return;
        }
        // an open menu or list has the keyboard too (Escape closes it)
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        let typing = ctx.egui_wants_keyboard_input();
        for e in events {
            // Ctrl+V with only a picture on the clipboard (browser, screenshot tool): paste it as an image
            if let Event::PasteImage(img) = &e {
                if !typing && !app.win_search && app.capture_for.is_none() {
                    let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                    if let Some(png) = platform::png_bytes(img.size[0] as u32, img.size[1] as u32, rgba) {
                        let now = ctx.input(|i| i.time);
                        let at = app.canvas.pointer_world;
                        app.add_image_bytes(png, "pasted.png", at, now);
                    }
                }
                continue;
            }
            // egui turns Ctrl+C / Ctrl+X / Ctrl+V into clipboard events on most desktops (often without a key
            // event), so treat those as the Copy / Cut / Paste commands when no text field has the keyboard
            // pasted SVG text that LaserCraft didn't copy (the browser hands it over this way): import it
            if let Event::Paste(t) = &e {
                if !typing && !app.win_search && app.capture_for.is_none() && app::is_svg_text(t) && !svg::is_ours(t) {
                    let now = ctx.input(|i| i.time);
                    app.paste_svg(t, now);
                    continue;
                }
            }
            let clip = match &e {
                Event::Copy => Some(actions::Action::Copy),
                Event::Cut => Some(actions::Action::Cut),
                Event::Paste(_) => Some(actions::Action::Paste),
                _ => None,
            };
            if let Some(a) = clip {
                if !typing && !app.win_search && app.capture_for.is_none() && !run.contains(&a) {
                    run.push(a);
                }
                continue;
            }
            let Event::Key { key, pressed: true, repeat, modifiers, .. } = e else { continue };
            let Some(chord) = Chord::from_event(key, &modifiers) else { continue };
            if app.capture_for.is_some() {
                if !repeat {
                    dialogs::capture_key(app, chord);
                    ctx.input_mut(|i| i.consume_key(modifiers, key));
                }
                continue;
            }
            if typing || app.win_search {
                continue;
            }
            // C closes the line or pen shape being drawn (instead of its usual shortcut)
            if key == Key::C && !modifiers.command && !modifiers.ctrl && !modifiers.alt && !modifiers.shift && (repeat || canvas::close_drawing(app)) && matches!(app.tool, app::Tool::Line | app::Tool::Pen) {
                ctx.input_mut(|i| i.consume_key(modifiers, key));
                continue;
            }
            let arrow = matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown);
            let node_key = if app.tool == app::Tool::Nodes && !modifiers.command && !modifiers.ctrl && !modifiers.alt {
                match key {
                    Key::S => Some(actions::Action::NodeSmooth),
                    Key::C => Some(actions::Action::NodeCorner),
                    Key::L => Some(actions::Action::NodeLine),
                    Key::U => Some(actions::Action::NodeCurve),
                    Key::I | Key::M => Some(actions::Action::NodeInsert),
                    Key::B => Some(actions::Action::NodeBreak),
                    Key::D => Some(actions::Action::Delete),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(a) = node_key {
                if !repeat {
                    run.push(a);
                }
                ctx.input_mut(|i| i.consume_key(modifiers, key));
            } else if let Some(a) = app.chord_action(&chord) {
                if run.contains(&a) && matches!(a, actions::Action::Copy | actions::Action::Cut | actions::Action::Paste) {
                    // already queued from the clipboard event this frame
                } else if !repeat || matches!(a, actions::Action::ZoomIn | actions::Action::ZoomOut) {
                    // Escape first cancels whatever is in progress
                    if a == actions::Action::ToolSelect && app.canvas.busy() {
                        app.canvas.cancel();
                    } else {
                        run.push(a);
                    }
                }
                ctx.input_mut(|i| i.consume_key(modifiers, key));
            } else if arrow && app.allow.moving && !app.sel.is_empty() && !modifiers.command && !modifiers.alt {
                let step = if modifiers.shift { 10.0 } else { 1.0 };
                let (dx, dy) = match key {
                    Key::ArrowLeft => (-step, 0.0),
                    Key::ArrowRight => (step, 0.0),
                    Key::ArrowUp => (0.0, step),
                    _ => (0.0, -step),
                };
                if !repeat {
                    app.checkpoint();
                }
                let sel = app.sel.clone();
                ops::transform_selection(&mut app.doc, &sel, geom::Xform::translate(dx, dy));
                app.touch_xform();
            }
        }
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(sh) = self.app.screenshot.as_mut() else { return };
        sh.frame += 1;
        ctx.request_repaint();
        if sh.frame >= 120 && !sh.requested {
            sh.requested = true;
            let slot = sh.result.clone();
            ctx.request_screenshot(move |img| {
                *slot.lock().unwrap() = Some(img);
            });
        }
        let got = sh.result.lock().unwrap().take();
        if let Some(img) = got {
            let [w, h] = img.size;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                rgba.extend_from_slice(&p.to_array());
            }
            if let Some(parent) = sh.path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                Some(im) => match im.save(&sh.path) {
                    Ok(_) => eprintln!("screenshot saved to {}", sh.path.display()),
                    Err(e) => eprintln!("could not save screenshot: {e}"),
                },
                None => eprintln!("screenshot had an unexpected size"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if sh.frame > 600 {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for Root {
    /// Ctrl+C / X / V arrive as plain keys (clipboard_shortcuts is off), so the canvas's Copy / Cut / Paste
    /// run once per key press. In a text box they're turned back into egui's clipboard events, reading the
    /// clipboard ourselves.
    #[cfg(not(target_arch = "wasm32"))]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if !ctx.egui_wants_keyboard_input() {
            return;
        }
        for e in raw.events.iter_mut() {
            if let Event::Key { key, pressed: true, modifiers, .. } = e {
                if modifiers.command_only() || (*key == Key::Insert && modifiers.shift_only()) {
                    match key {
                        Key::C => *e = Event::Copy,
                        Key::X => *e = Event::Cut,
                        Key::V | Key::Insert => {
                            if let Some(t) = platform::clipboard_text() {
                                *e = Event::Paste(t.replace("\r\n", "\n"));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// A normal close: autosave's copies aren't needed any more (unsaved work was confirmed when quitting).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.app.screenshot.is_none() {
            self.app.autosave.end();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.started {
            self.started = true;
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            // the interface font has no arrows (→ ↑ ↓, used in help and hints): fall back to egui's own
            // monospace font, which has them
            let mut fonts = egui::FontDefinitions::default();
            if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                list.push("Hack".into());
            }
            ctx.set_fonts(fonts);
            self.app.apply_theme(&ctx);
            if ctx.content_rect().width() < 900.0 {
                self.app.show_right = false;
            }
            if let Some(p) = self.open_on_start.take() {
                self.app.open_path(p, 0.0);
            }
            self.app.ports = laser::Laser::ports();
            #[cfg(target_arch = "wasm32")]
            laser_web::set_context(&ctx);
            // ask GitHub for a newer version (Settings → About LaserCraft can switch this off)
            #[cfg(not(target_arch = "wasm32"))]
            if self.app.settings.check_updates && self.app.screenshot.is_none() {
                update::net::check(self.app.update.clone());
            }
            app::set_layer_defaults(&self.app.settings.layer_defaults);
        }
        self.screenshot_step(&ctx);
        let mut run = Vec::new();
        self.handle_keys(&ctx, &mut run);
        let app = &mut self.app;
        let now = ctx.input(|i| i.time);
        // the current variable-text row, for the text outlines drawn this frame
        vartext::set_current(&app.doc.vartext);
        // files dropped on the window (the browser hands over their contents)
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            #[cfg(not(target_arch = "wasm32"))]
            app.open_path(f.path().to_path_buf(), now);
            #[cfg(target_arch = "wasm32")]
            {
                let name = f.path().to_string_lossy().to_string();
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(b) = f.bytes_async().await {
                        platform::push_picked(app::Pick::Open as u8, name, b);
                    }
                });
            }
        }
        #[cfg(target_arch = "wasm32")]
        for (purpose, name, bytes) in platform::take_picked() {
            if let Some(p) = app::Pick::from_u8(purpose) {
                app.picked(p, &name, bytes, None, now);
            }
        }
        #[cfg(target_arch = "wasm32")]
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        // camera: start the saved source when the window opens, take in new pictures
        #[cfg(not(target_arch = "wasm32"))]
        {
            if app.panel_open(app::SideTab::Camera) && app.camera.is_none() && app.camera_frame.is_none() && app.camera_error.is_none() && !app.settings.camera.source.is_empty() {
                app.camera = Some(camera::Capture::start(&app.settings.camera.source, app.settings.camera.interval));
                app.camera_tex = None;
            }
            let got = app.camera.as_ref().and_then(|c| c.latest.lock().ok().and_then(|mut g| g.take()));
            match got {
                Some(Ok(f)) => {
                    app.camera_frame = Some(f);
                    app.camera_error = None;
                }
                Some(Err(e)) => app.camera_error = Some(e),
                None => {}
            }
            if app.camera.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        if let Some(f) = &app.camera_frame {
            if app.camera_tex.as_ref().map(|t| t.0) != Some(f.seq) || app.camera_tex.is_none() {
                let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                match &mut app.camera_tex {
                    Some((seq, tex)) => {
                        tex.set(img, egui::TextureOptions::LINEAR);
                        *seq = f.seq;
                    }
                    None => app.camera_tex = Some((f.seq, ctx.load_texture("camera", img, egui::TextureOptions::LINEAR))),
                }
            }
        }

        app.keep_boards();
        let title = app.title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
        let col = theme::colors(ui.visuals().dark_mode);
        let narrow = ctx.content_rect().width() < 900.0;
        // with Cut Selected Graphics on, a job belongs to the selection it was made for
        if app.cut_selected && app.job_sel != app.sel {
            app.job_sel = app.sel.clone();
            app.job = None;
        }

        // no system frame: the window's edges resize it
        toolbar::edge_resize(&ctx, app);
        // laid out like LightBurn: menus, toolbars, the size and text bar; the palette and status bar along the
        // bottom; tools down the left; two groups of panels on the right; the bed in the middle
        let bar = |x: i8, y: i8| egui::Frame::NONE.fill(col.bar).inner_margin(egui::Margin::symmetric(x, y));
        egui::Panel::top("menus").show_separator_line(false).frame(bar(8, 3)).show(ui, |ui| workbench::menu_row(ui, app, &mut run));
        let a = egui::Panel::top("main_toolbar").frame(bar(8, 3)).show(ui, |ui| workbench::main_toolbar(ui, app, &mut run));
        let b = egui::Panel::top("edit_bar").frame(bar(10, 5)).show(ui, |ui| workbench::edit_bar(ui, app));
        app.ui_rects.insert("toolbars", a.response.rect.union(b.response.rect));
        if toolbar::has_options(app.tool) {
            egui::Panel::top("tool_options").frame(bar(10, 4)).show(ui, |ui| toolbar::tool_options(ui, app));
        }
        let a = egui::Panel::bottom("status").frame(bar(8, 3)).show(ui, |ui| workbench::status_bar(ui, app, &mut run));
        let b = egui::Panel::bottom("palette").frame(bar(6, 5)).show(ui, |ui| workbench::palette(ui, app));
        app.ui_rects.insert("status", a.response.rect.union(b.response.rect));
        let columns = workbench::strip_columns(ui.available_height());
        let r = egui::Panel::left("tools").resizable(false).exact_size(workbench::strip_width(columns)).frame(bar(4, 6)).show(ui, |ui| {
            egui::ScrollArea::vertical().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| workbench::tool_strip(ui, app, &mut run, columns));
        });
        app.ui_rects.insert("tools", r.response.rect);
        if app.show_right {
            let r = egui::Panel::right("side").resizable(true).default_size(if narrow { 300.0 } else { 384.0 }).size_range(300.0..=700.0).frame(egui::Frame::NONE.fill(col.panel)).show(ui, |ui| {
                panels::docks(ui, app, &mut run);
            });
            app.ui_rects.insert("side", r.response.rect);
        } else {
            for k in ["side", "dock_upper", "dock_lower"] {
                app.ui_rects.remove(k);
            }
        }
        let mut close_tab = None;
        let tabs = egui::Frame::NONE.fill(col.head).inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 0 });
        let r = egui::Panel::top("project_tabs").show_separator_line(false).frame(tabs).show(ui, |ui| close_tab = panels::project_tabs(ui, app));
        app.ui_rects.insert("project_tabs", r.response.rect);
        if let Some(i) = close_tab {
            let dirty = if i == app.active_tab { app.dirty } else { app.tabs[i].as_ref().map(|t| t.dirty).unwrap_or(false) };
            if !dirty || app::confirm_discard() {
                app.close_tab(i);
            }
        }
        let r = egui::CentralPanel::default().frame(egui::Frame::NONE.fill(col.canvas)).show(ui, |ui| {
            run.extend(canvas::canvas_ui(app, ui));
        });
        app.ui_rects.insert("canvas", r.response.rect);
        panels::cut_window(&ctx, app);
        dialogs::all(&ctx, app, &mut run);
        canvas::dim_editor(&ctx, app);
        tour::show(&ctx, app);

        if let Some(a) = ctx.data_mut(|d| {
            let a = d.get_temp::<actions::Action>(egui::Id::unique("run_action"));
            d.remove::<actions::Action>(egui::Id::unique("run_action"));
            a
        }) {
            run.push(a);
        }
        for a in run {
            app.run(a, &ctx);
        }
        // preview playback: move the laser head along the job
        if app.preview_playing && app.preview_on {
            if let Some(job) = &app.job {
                let dt = ctx.input(|i| i.stable_dt).min(0.1);
                let dur = (job.seconds as f32 / app.preview_speed).max(0.5);
                app.preview_t = (app.preview_t + dt / dur).min(1.0);
                if app.preview_t >= 1.0 {
                    app.preview_playing = false;
                }
                ctx.request_repaint();
            }
        } else if !app.preview_on {
            app.preview_playing = false;
        }
        if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("load_demo"))).unwrap_or(false) {
            app.new_doc();
            app.doc = app::demo_document(&app.settings.device);
            app.dirty = true;
            app.zoom_to_fit_all();
        }
        // autosave: copies of unsaved projects, a few seconds after editing stops
        {
            let now = ctx.input(|i| i.time);
            app.autosave_tick(now);
            if app.dirty && app.settings.autosave {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(autosave::QUIET_SECS + 0.5));
            }
        }
        // a nest finished? (in the browser, work on it for a moment each frame)
        if let Some(j) = &app.nest_job {
            j.tick();
        }
        let nested = app.nest_job.as_ref().and_then(|j| j.result.lock().ok().and_then(|mut g| g.take()).map(|r| (r, j.rev)));
        if let Some(done) = nested {
            app.nest_job = None;
            if app.win_nest {
                if done.0.sheets > 1 {
                    // show every sheet it takes
                    app.canvas.pending_fit = Some(nest::boards_for(&app.doc, done.0.sheets).1.iter().fold(geom::BBox::EMPTY, |x, b| x.union(&b.rect())));
                }
                app.nest_result = Some(done);
            }
        } else if app.nest_job.is_some() {
            // the browser works on it between frames, so keep frames coming
            if cfg!(target_arch = "wasm32") {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
        }
        // update checker: announce a newer version once, keep redrawing while it works
        #[cfg(not(target_arch = "wasm32"))]
        {
            let st = app.update.lock().map(|s| s.clone()).unwrap_or(update::State::Idle);
            match st {
                update::State::Available { release, .. } if !app.update_announced => {
                    app.update_announced = true;
                    let now = ctx.input(|i| i.time);
                    app.toast(format!("LaserCraft {} is available: Help → Check for Updates", release.tag.trim_start_matches('v')), now);
                }
                update::State::Checking | update::State::Downloading { .. } => ctx.request_repaint_after(std::time::Duration::from_millis(250)),
                _ => {}
            }
        }
        // a K40 / galvo job or command finished?
        #[cfg(usb_lasers)]
        {
            let done = app.usb_job.as_ref().and_then(|r| r.result.lock().ok().and_then(|mut g| g.take()));
            if let Some(r) = done {
                app.usb_job = None;
                app.job_started = None;
                let now = ctx.input(|i| i.time);
                match r {
                    Ok(m) => app.toast(m, now),
                    Err(e) if link::refused(&e) => app.help_link.show(link::usb_refused("", &e)),
                    Err(e) => app.error(format!("{}: {e}", if app.settings.device.controller == gcode::Controller::K40Nano { "K40" } else { "Galvo" }), now),
                }
            } else if app.usb_job.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        // reported head positions are turned back into bed positions with the current Origin
        app.laser.axes = app.position_axes();
        if app.laser_tick(ctx.input(|i| i.time)) {
            // show it now, also when nobody moves the mouse
            ctx.request_repaint();
        }
        if app.laser.connected || app.laser.state.starts_with("Connecting") {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        // text copied or cut in a text box: egui's own clipboard isn't built in (see clipboard_shortcuts in
        // main), so put it on the system clipboard ourselves, or it would never leave LaserCraft
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(t) = ctx.output(|o| o.commands.iter().rev().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None })) {
            platform::clipboard_set_text(&t);
        }
        // ask before closing with unsaved work
        if ctx.input(|i| i.viewport().close_requested()) && app.any_dirty() && app.screenshot.is_none() && !app.pending_quit {
            let ok = matches!(
                crate::platform::MessageDialog::new().set_title("Quit LaserCraft?").set_description("You have unsaved changes. Quit anyway?").set_buttons(crate::platform::MessageButtons::YesNo).show(),
                crate::platform::MessageDialogResult::Yes
            );
            if ok {
                app.pending_quit = true;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--mcp") {
        mcp::run_server();
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--find-laser") {
        // the same search as the Find My Laser button, for the terminal
        match link::find(args.get(i + 1).and_then(|a| a.parse().ok()), &|s| println!("{s}")) {
            Ok(v) => v.iter().for_each(|f| println!("Found a Ruida laser at {}{}", f.ip, if f.socket.is_empty() { String::new() } else { format!(" through {}", f.socket) })),
            Err(t) => println!("{}", t.text()),
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--bench") {
        if let Some(p) = args.get(i + 1) {
            canvas::bench(std::path::Path::new(p));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--vectorize") {
        match (args.get(i + 1), args.get(i + 2)) {
            (Some(inp), Some(out)) => {
                let cfg = vtracer::Config { filter_speckle: 6, color_precision: 6, layer_difference: 24, ..Default::default() };
                match vtracer::convert_image_to_svg(std::path::Path::new(inp), std::path::Path::new(out), cfg) {
                    Ok(_) => eprintln!("wrote {out}"),
                    Err(e) => eprintln!("could not vectorize: {e}"),
                }
            }
            _ => eprintln!("usage: lasercraft --vectorize <in.png> <out.svg>"),
        }
        return Ok(());
    }
    let mut screenshot = None;
    let mut open = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--screenshot" {
            screenshot = it.next().map(PathBuf::from);
        } else if !a.starts_with("--") {
            open = Some(PathBuf::from(a));
        }
    }
    let options = eframe::NativeOptions {
        viewport: {
            // LASERCRAFT_SIZE=1366x768 sets the window size (for checking small screens in screenshots)
            let size = std::env::var("LASERCRAFT_SIZE").ok().and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
            });
            let vb = egui::ViewportBuilder::default().with_inner_size(size.unwrap_or([1440.0, 900.0])).with_min_inner_size([360.0, 480.0]).with_title("LaserCraft").with_app_id("org.lasercraft.LaserCraft");
            // LaserCraft's own title row (window buttons on the tab row) unless the system one is chosen. On macOS the
            // title bar turns see-through and the content runs under it, keeping the usual window buttons.
            let own_bar = !settings::Settings::load().system_title_bar;
            let vb = if !own_bar {
                vb
            } else if cfg!(target_os = "macos") {
                vb.with_titlebar_shown(false).with_title_shown(false).with_fullsize_content_view(true)
            } else {
                vb.with_decorations(false)
            };
            match toolbar::window_icon() {
                Some(icon) => vb.with_icon(std::sync::Arc::new(icon)),
                None => vb,
            }
        },
        // LaserCraft handles Ctrl+C / X / V itself (see raw_input_hook): egui's own handling sends nothing when
        // its clipboard reader sees the clipboard as empty (common on Wayland), so pasting shapes did nothing
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native("LaserCraft", options, Box::new(move |_cc| Ok(Box::new(Root::new(screenshot, open)))))
}

/// Browser / PWA entry point: draws into the `<canvas id="lasercraft">` of web/index.html.
#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast;
    let web_options = eframe::WebOptions::default();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().and_then(|w| w.document()).expect("no document");
        let canvas = document.get_element_by_id("lasercraft").expect("no canvas with id lasercraft").dyn_into::<web_sys::HtmlCanvasElement>().expect("not a canvas");
        let _ = eframe::WebRunner::new().start(canvas, web_options, Box::new(|_cc| Ok(Box::new(Root::new(None, None))))).await;
    });
}
