//! Small windows: About (`fAbout`), the debugging window (`fDebug`) and the entity inspector (`FInspector`).
//!
//! - About: the program, its authors and thanks as GambasCAD's, with its logo, and the DWG
//!   converters (LibreDWG, ODA) too.
//! - The debugging window: the log's recent lines (`AppLog` writes each one to it), white on black, following
//!   the end. View › Debugging window turns it on and off.
//! - The inspector: F5 shows the first selected entity next to the mouse: its handle and type, layer, and for a
//!   LINE its length, for a CIRCLE its radius, with line width and line type; F5 without a selection hides it.

use s2d_core::{Entity, EntityKind};

use crate::app::App;
use crate::i18n::tr;

/// The About window (its logo, made when first shown)
#[derive(Default)]
pub struct About {
    logo: Option<egui::TextureHandle>,
}

/// GambasCAD's logo, read once
fn logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(include_bytes!("../res/logo.png")).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("about-logo", pixels, egui::TextureOptions::LINEAR))
}

/// The inspector's rows (`FInspector.Run`): the title (handle - type), then name and value
pub fn inspect(e: &Entity) -> (String, Vec<(String, String)>) {
    let title = format!("{:X}-{}", e.handle.0, e.kind.gender());
    let mut rows = vec![(tr("Layer"), e.layer.clone())];
    let width = || (tr("Line width"), crate::dialogs::width_name(e.line_width));
    let line_type = || (tr("Line type"), e.line_type.clone());
    // nine characters, as Gambas' Left$(Str$(x), 9)
    let short = |x: f64| x.to_string().chars().take(9).collect::<String>();
    match &e.kind {
        EntityKind::Line(l) => rows.extend([(tr("Length"), short(l.start.truncate().distance(l.end.truncate()))), width(), line_type()]),
        EntityKind::Circle(c) => rows.extend([(tr("Radius"), short(c.radius)), width(), line_type()]),
        _ => {}
    }
    (title, rows)
}

impl App {
    /// About, the debugging window and the inspector, those open
    pub(crate) fn info_windows(&mut self, ctx: &egui::Context) {
        self.about_window(ctx);
        if self.log_window {
            log_window(ctx, &mut self.log_window);
        }
        self.inspector_window(ctx);
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        let Some(about) = self.about.as_mut() else { return };
        if about.logo.is_none() {
            about.logo = logo(ctx);
        }
        let logo = about.logo.clone();
        let mut open = true;
        let mut close = false;
        egui::Window::new(tr("About")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    ui.label(egui::RichText::new("sumi-2d").strong().size(22.0));
                    ui.label(format!("{} {}", tr("Version"), crate::errors::VERSION));
                    ui.label(tr("The port of GambasCAD"));
                    ui.add_space(4.0);
                    ui.label(tr("writen by  Martin Cristia and Martin Belmonte"));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(tr("Many thanks to:")).underline());
                    for s in ["my family for the stolen hours", "Benoit  for the Gambas IDE", "SofiC  for the logo", "and all the linux community"] {
                        ui.label(tr(s));
                    }
                });
                if let Some(t) = &logo {
                    ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(200.0, 200.0)));
                }
            });
            ui.add_space(8.0);
            ui.label(tr("Special thanks  to everyone at the spanish forum:"));
            ui.hyperlink("https://gambas-es.org/");
            ui.label(tr("Please check for updates, report issues and request new features at:"));
            ui.hyperlink("https://github.com/tercoide/GambasCAD");
            ui.label(tr("In order to read DWG files you need one of these libraries installed:"));
            ui.hyperlink("https://github.com/LibreDWG/libredwg");
            ui.hyperlink("https://www.opendesign.com/guestfiles/oda_file_converter");
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                if ui.button(tr("Close")).clicked() {
                    close = true;
                }
            });
        });
        if !open || close {
            self.about = None;
        }
    }

    /// The inspector next to the mouse where F5 was pressed, while its entity is still there
    fn inspector_window(&mut self, ctx: &egui::Context) {
        let Some((h, at)) = self.inspector else { return };
        let Some(e) = self.doc.as_ref().and_then(|d| d.drawing.blocks.get(&d.sheet_block()).and_then(|b| b.entities.values().find(|e| e.handle == h)).cloned())
        else {
            self.inspector = None;
            return;
        };
        let (title, rows) = inspect(&e);
        // above and to the right of the mouse, as Gambas
        egui::Area::new(egui::Id::unique("inspector")).order(egui::Order::Foreground).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(at + egui::vec2(20.0, -20.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.strong(title);
                egui::Grid::new("inspector_rows").striped(true).num_columns(2).show(ui, |ui| {
                    for (k, v) in rows {
                        ui.label(k);
                        ui.label(v);
                        ui.end_row();
                    }
                });
            });
        });
    }
}

/// The debugging window (`fDebug`): the log's last lines
fn log_window(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new(tr("Debugging window")).open(open).default_size([620.0, 320.0]).show(ctx, |ui| {
        egui::Frame::new().fill(egui::Color32::BLACK).inner_margin(4.0).show(ui, |ui| {
            egui::ScrollArea::both().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for line in sumi_report::log::recent(sumi_report::log::RECENT_LINES) {
                    ui.label(egui::RichText::new(line).monospace().color(egui::Color32::WHITE));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use s2d_core::entity::{Circle, Line};
    use s2d_core::Handle;

    fn entity(kind: EntityKind) -> Entity {
        Entity { handle: Handle(0x2A), layer: "Walls".into(), color: 256, line_width: -1, line_type: "BYLAYER".into(), line_type_scale: 1.0, paper_space: false, visible: true, extrusion: DVec3::Z, kind }
    }

    #[test]
    fn inspector_rows() {
        let (title, rows) = inspect(&entity(EntityKind::Line(Line { start: DVec3::ZERO, end: DVec3::new(1.0, 1.0, 0.0) })));
        assert_eq!(title, "2A-LINE");
        assert_eq!(rows[0], ("Layer".to_string(), "Walls".to_string()));
        assert_eq!(rows[1], ("Length".to_string(), "1.4142135".to_string()));
        assert_eq!(rows[3].1, "BYLAYER");
        let (title, rows) = inspect(&entity(EntityKind::Circle(Circle { center: DVec3::ZERO, radius: 2.5 })));
        assert_eq!(title, "2A-CIRCLE");
        assert_eq!(rows[1], ("Radius".to_string(), "2.5".to_string()));
        assert_eq!(rows.len(), 4);
    }
}
