//! El aspecto de GambasCAD en su escritorio habitual (el tema oscuro Yaru de Ubuntu, que toma el Qt de Gambas):
//! paneles gris oscuro, dibujo negro y el acento naranja de la pestaña elegida y de la selección.

use egui::{Color32, Stroke};

/// El acento: la pestaña elegida, la selección (el naranja de Yaru)
pub const ACCENT: Color32 = Color32::from_rgb(0xE9, 0x54, 0x20);
/// Un botón de alternancia presionado
pub const PRESSED: Color32 = Color32::from_rgb(0x4a, 0x4a, 0x4a);
/// Los paneles
pub const PANEL: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x2c);
/// Campos y listas
pub const FIELD: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
/// Las líneas de los marcos y los separadores
pub const LINE: Color32 = Color32::from_rgb(0x48, 0x48, 0x48);
/// El cuadro junto al cursor con el aviso de lo que se dibuja (`DrawCursorInfo`: oscuro, texto claro)
pub const TIP_FILL: Color32 = Color32::from_rgb(50, 50, 50);
pub const TIP_TEXT: Color32 = Color32::from_rgb(230, 230, 230);
/// El cuadro junto al cursor con lo que se escribe (amarillo claro, texto negro)
pub const INPUT_FILL: Color32 = Color32::from_rgb(255, 255, 225);

/// Aplica el aspecto
pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals(visuals());
}

// Los colores de los widgets de egui: parte del tema oscuro, con los paneles y el acento de arriba.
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
