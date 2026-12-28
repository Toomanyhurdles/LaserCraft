//! LaserCraft look: neutral grays with a red "laser" accent, compact controls. Light by default, or dark.

use egui::{Color32, CornerRadius, Stroke};

/// The beam's red (from the app icon): a deep one for fills under white text, a brighter one for lines and text.
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(184, 35, 27);
pub const ACCENT: Color32 = Color32::from_rgb(214, 52, 42);
pub const ACCENT_SOFT_DARK: Color32 = Color32::from_rgb(82, 40, 38);
pub const ACCENT_SOFT_LIGHT: Color32 = Color32::from_rgb(251, 226, 223);
/// The buttons that run the laser.
pub const START: Color32 = Color32::from_rgb(29, 122, 62);
pub const STOP: Color32 = Color32::from_rgb(201, 36, 27);
pub const PAUSE: Color32 = Color32::from_rgb(255, 194, 71);
pub const SELECT: Color32 = Color32::from_rgb(64, 156, 255);

#[derive(Clone, Copy)]
pub struct Colors {
    /// Behind lists and text boxes.
    pub bg: Color32,
    pub panel: Color32,
    /// Behind the menus and toolbars.
    pub bar: Color32,
    /// Panel headings and the tabs under them.
    pub head: Color32,
    pub canvas: Color32,
    pub bed: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub icon: Color32,
    pub accent_soft: Color32,
    pub hover: Color32,
    pub border: Color32,
}

pub fn colors(dark: bool) -> Colors {
    if dark {
        Colors {
            bg: Color32::from_rgb(27, 31, 37),
            panel: Color32::from_rgb(42, 48, 56),
            bar: Color32::from_rgb(35, 40, 47),
            head: Color32::from_rgb(54, 61, 71),
            canvas: Color32::from_rgb(20, 23, 27),
            bed: Color32::from_rgb(32, 37, 44),
            grid_minor: Color32::from_rgb(42, 48, 55),
            grid_major: Color32::from_rgb(58, 66, 76),
            text: Color32::from_rgb(237, 240, 244),
            weak: Color32::from_rgb(174, 183, 194),
            icon: Color32::from_rgb(226, 230, 236),
            accent_soft: ACCENT_SOFT_DARK,
            hover: Color32::from_rgb(64, 72, 83),
            border: Color32::from_rgb(69, 78, 90),
        }
    } else {
        Colors {
            bg: Color32::from_rgb(255, 255, 255),
            panel: Color32::from_rgb(245, 246, 248),
            bar: Color32::from_rgb(255, 255, 255),
            head: Color32::from_rgb(227, 231, 236),
            canvas: Color32::from_rgb(213, 218, 224),
            bed: Color32::from_rgb(255, 255, 255),
            grid_minor: Color32::from_rgb(236, 239, 242),
            grid_major: Color32::from_rgb(211, 217, 224),
            text: Color32::from_rgb(28, 35, 44),
            weak: Color32::from_rgb(86, 97, 110),
            icon: Color32::from_rgb(40, 48, 58),
            accent_soft: ACCENT_SOFT_LIGHT,
            hover: Color32::from_rgb(230, 234, 239),
            border: Color32::from_rgb(203, 209, 217),
        }
    }
}

pub fn apply(ctx: &egui::Context, dark: bool, scale: f32) {
    let c = colors(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = c.panel;
    v.window_fill = c.panel;
    v.extreme_bg_color = if dark { c.bg } else { Color32::WHITE };
    v.faint_bg_color = if dark { Color32::from_rgb(47, 53, 62) } else { Color32::from_rgb(238, 241, 244) };
    v.selection.bg_fill = if dark { ACCENT_DEEP } else { Color32::from_rgb(248, 208, 204) };
    // text on selected items: white on deep red (dark), deep red on pale red (light)
    v.selection.stroke = Stroke::new(1.0, if dark { Color32::WHITE } else { Color32::from_rgb(138, 22, 16) });
    v.hyperlink_color = ACCENT;
    let r = CornerRadius::same(4);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c.border);
    // light: white buttons with a thin outline, on the pale gray panels
    if !dark {
        v.widgets.inactive.weak_bg_fill = Color32::WHITE;
        v.widgets.inactive.bg_fill = Color32::from_rgb(224, 229, 235);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, c.border);
        v.widgets.inactive.fg_stroke.color = c.text;
        v.widgets.noninteractive.fg_stroke.color = c.text;
    } else {
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(52, 59, 69);
        v.widgets.inactive.bg_fill = Color32::from_rgb(62, 70, 82);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, c.border);
        v.widgets.inactive.fg_stroke.color = c.text;
        v.widgets.noninteractive.fg_stroke.color = c.text;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.bg_fill = ACCENT;
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0, c.border);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.slider_width = 140.0;
    });
    ctx.set_zoom_factor(scale);
}
