//! The pieces of the Gambas window's look: toolbuttons with the SVG icons (`Utils.tbnCreator`, `Utils.SetIcon`),
//! the frames of buttons in columns (`Frame` with `Arrange.Row`, `LoadButtons`), and the row of tab buttons with
//! its "+" (`hbModels`, `hbScenes`).

use sumi_ui::icons::icon;

/// The side of a toolbutton in a panel (`LoadButtons(32, 4)`).
pub const BUTTON: f32 = 32.0;

/// A toolbutton with an SVG icon; `on` pressed (a toggle), `enabled` false greyed.
pub fn tool_button(ui: &mut egui::Ui, path: &str, tip: &str, on: bool, enabled: bool) -> egui::Response {
    let side = BUTTON - 4.0;
    let img = egui::Image::new(icon(path)).fit_to_exact_size(egui::Vec2::splat(side - 8.0));
    ui.add_enabled(enabled, egui::Button::image(img).selected(on).min_size(egui::Vec2::splat(side))).on_hover_text(tip)
}

/// A frame with a title and its buttons in rows of `cols` (a panel's `Frame` of `LoadButtons`). `add` puts the buttons.
pub fn frame(ui: &mut egui::Ui, title: &str, cols: usize, add: impl FnOnce(&mut Buttons)) {
    let side = BUTTON - 4.0;
    let width = cols as f32 * (side + ui.spacing().item_spacing.x) + 8.0;
    egui::Frame::group(ui.style()).inner_margin(4.0).show(ui, |ui| {
        ui.set_width(width);
        ui.label(egui::RichText::new(title).small().weak());
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        ui.horizontal_wrapped(|ui| {
            let mut b = Buttons { ui };
            add(&mut b);
        });
    });
}

/// The buttons of a frame: `add` puts one and says if it was clicked.
pub struct Buttons<'a> {
    ui: &'a mut egui::Ui,
}

impl Buttons<'_> {
    pub fn add(&mut self, path: &str, tip: &str, on: bool, enabled: bool) -> bool {
        tool_button(self.ui, path, tip, on, enabled).clicked()
    }
}

/// What the row of tab buttons did.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum Tabs {
    #[default]
    Nothing,
    Select(usize),
    Add,
    Rename(usize),
    Delete(usize),
}

/// The row of tab buttons under a view (`hbModels`, `hbScenes`): one toggle per name, "+" at the end, right click on
/// one for Rename / Delete. `renaming` is the name being typed, if a tab is being renamed.
pub fn tab_row(ui: &mut egui::Ui, names: &[String], current: usize, add_tip: &str) -> Tabs {
    let mut out = Tabs::Nothing;
    ui.horizontal(|ui| {
        for (i, n) in names.iter().enumerate() {
            let r = ui.add(egui::Button::selectable(i == current, n)).on_hover_text("Right click to rename or delete");
            if r.clicked() {
                out = Tabs::Select(i);
            }
            r.context_menu(|ui| {
                if ui.button("Rename…").clicked() {
                    out = Tabs::Rename(i);
                    ui.close();
                }
                if ui.add_enabled(names.len() > 1, egui::Button::new("Delete")).clicked() {
                    out = Tabs::Delete(i);
                    ui.close();
                }
            });
        }
        if ui.button("+").on_hover_text(add_tip).clicked() {
            out = Tabs::Add;
        }
    });
    out
}
