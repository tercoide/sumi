//! The look of GambasCAD on its usual desktop (Ubuntu's dark Yaru theme, which Gambas' Qt takes): dark grey
//! panels, black drawing, and the orange accent of the tab chosen and the selection.

use egui::{Color32, Stroke};

/// The accent: the tab chosen, the selection (Yaru's orange)
pub const ACCENT: Color32 = Color32::from_rgb(0xE9, 0x54, 0x20);
/// A toggle button pressed
pub const PRESSED: Color32 = Color32::from_rgb(0x4a, 0x4a, 0x4a);
/// The panels
pub const PANEL: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x2c);
/// Fields and lists
pub const FIELD: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
/// Frames' lines and separators
pub const LINE: Color32 = Color32::from_rgb(0x48, 0x48, 0x48);
/// The cursor box with what is being drawn's prompt (`DrawCursorInfo`: dark, light text)
pub const TIP_FILL: Color32 = Color32::from_rgb(50, 50, 50);
pub const TIP_TEXT: Color32 = Color32::from_rgb(230, 230, 230);
/// The cursor box with what is typed (light yellow, black text)
pub const INPUT_FILL: Color32 = Color32::from_rgb(255, 255, 225);

/// Sets the look
pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals(visuals());
}

pub fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = Color32::from_rgb(0x33, 0x33, 0x33);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = Color32::from_rgb(0x6c, 0xa8, 0xf0);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x3a);
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x3a);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x4a, 0x4a, 0x4a);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x70, 0x70, 0x70));
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x55, 0x55, 0x55);
    v
}
