//! The Environment tab (`fEnvironment`): the environments scenes share (what is behind the scene, its light, ground,
//! weather and grass). The view in the middle shows the chosen environment around one of the scenes, the buttons under it
//! are the design's environments, the fields are at the right.
//!
//! Not yet: the ground texture (a design texture by name), choosing the photo is by file name only, no grass in the view.

use se_core::scene::Environment;

use super::scenes_tab::colour_edit;
use super::*;

#[derive(Default)]
pub struct EnvState {
    /// The environment being edited (its id).
    pub sel: Option<String>,
}

impl App {
    pub(super) fn environment_tab(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if self.design.is_none() {
            ui.label("File > Open a sumi-e project (.sumi-proj)");
            return;
        }
        // the choice: the one the scene uses, until another is picked
        {
            let d = self.design.as_ref().unwrap();
            let ok = self.env.sel.as_ref().is_some_and(|id| d.scenes.environments.iter().any(|e| &e.id == id));
            if !ok {
                self.env.sel = d.scenes.scenes.get(self.scenes.scene).map(|s| s.environment.clone()).filter(|id| d.scenes.environments.iter().any(|e| &e.id == id)).or_else(|| d.scenes.environments.first().map(|e| e.id.clone()));
            }
        }
        if self.scenes.env_override != self.env.sel {
            self.scenes.env_override = self.env.sel.clone();
            self.scenes.dirty = true;
        }
        self.prepare_scene();
        let mut changed = false;
        egui::Panel::right("env_fields").default_size(330.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let (Some(d), Some(sel)) = (self.design.as_mut(), self.env.sel.clone()) else { return };
                let Some(e) = d.scenes.environments.iter_mut().find(|e| e.id == sel) else {
                    ui.label("No environment");
                    return;
                };
                changed |= fields(ui, e);
            });
        });
        egui::Panel::bottom("env_list").show(ui, |ui| {
            ui.horizontal(|ui| {
                let Some(d) = self.design.as_mut() else { return };
                for e in &d.scenes.environments {
                    if ui.selectable_label(self.env.sel.as_deref() == Some(e.id.as_str()), &e.name).clicked() {
                        self.env.sel = Some(e.id.clone());
                    }
                }
                if ui.button("+").on_hover_text("Add an environment").clicked() {
                    let id = d.new_id();
                    let name = format!("Environment {}", d.scenes.environments.len() + 1);
                    d.scenes.environments.push(Environment { id: id.clone(), name, ..Environment::default() });
                    self.env.sel = Some(id);
                    changed = true;
                }
                let used = d.scenes.scenes.iter().any(|s| Some(&s.environment) == self.env.sel.as_ref());
                let can = d.scenes.environments.len() > 1 && !used;
                if ui.add_enabled(can, egui::Button::new("Delete")).on_hover_text("An environment a scene uses can't be deleted").clicked() {
                    d.scenes.environments.retain(|e| Some(&e.id) != self.env.sel.as_ref());
                    self.env.sel = None;
                    changed = true;
                }
            });
        });
        egui::Panel::top("env_preview").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Seen around the scene");
                let Some(d) = &self.design else { return };
                let names: Vec<String> = d.scenes.scenes.iter().map(|s| s.name.clone()).collect();
                let cur = names.get(self.scenes.scene).cloned().unwrap_or_default();
                egui::ComboBox::from_id_salt("env_preview_scene").selected_text(cur).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut self.scenes.scene, i, n);
                    }
                });
            });
        });
        self.scene_view(ui, frame.wgpu_render_state());
        if changed {
            if let Some(d) = self.design.as_mut() {
                d.dirty = true;
            }
            self.scenes.dirty = true;
        }
    }
}

fn slider(ui: &mut egui::Ui, label: &str, v: &mut f64, r: std::ops::RangeInclusive<f64>, tip: &str) -> bool {
    let mut c = false;
    ui.horizontal(|ui| {
        ui.label(label).on_hover_text(tip);
        c = ui.add(egui::Slider::new(v, r)).changed();
    });
    c
}

/// The fields, in the order of the Gambas form. True if one changed.
fn fields(ui: &mut egui::Ui, e: &mut Environment) -> bool {
    let mut c = false;
    ui.horizontal(|ui| {
        ui.label("Name");
        c |= ui.text_edit_singleline(&mut e.name).changed();
    });
    ui.heading("Behind the scene");
    ui.horizontal(|ui| {
        ui.label("Shows");
        egui::ComboBox::from_id_salt("env_kind").selected_text(["Color", "Sky with clouds", "Photo"][e.kind.clamp(0, 2) as usize]).show_ui(ui, |ui| {
            for (k, n) in ["Color", "Sky with clouds", "Photo"].iter().enumerate() {
                c |= ui.selectable_value(&mut e.kind, k as i64, *n).changed();
            }
        });
    });
    c |= colour_edit(ui, "Background color", &mut e.background);
    ui.horizontal(|ui| {
        ui.label("360 photo");
        if ui.button("Choose…").on_hover_text("Choose a 360 degree photo (equirectangular JPG, PNG or EXR)").clicked() {
            if let Some(f) = rfd::FileDialog::new().add_filter("Photo", &["jpg", "jpeg", "png", "exr", "hdr"]).pick_file() {
                e.photo = f.to_string_lossy().into_owned();
                c = true;
            }
        }
        ui.label(std::path::Path::new(&e.photo).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    });
    c |= slider(ui, "Photo rotation", &mut e.rotation, 0.0..=360.0, "Degrees the photo is turned");
    c |= slider(ui, "Photo width", &mut e.span, 10.0..=360.0, "How many degrees the photo's width covers. 360 for a 360 degree photo; less for an ordinary photo, which repeats mirrored around");
    let mut hz = e.horizon * 100.0;
    if slider(ui, "Photo horizon", &mut hz, 0.0..=100.0, "Which height of the photo is at eye level: 50 is its middle, more is lower in the photo") {
        e.horizon = hz / 100.0;
        c = true;
    }
    ui.heading("Light");
    c |= colour_edit(ui, "Ambient light", &mut e.ambient_color);
    c |= slider(ui, "Ambient intensity", &mut e.ambient, 0.0..=1.0, "");
    c |= slider(ui, "Sky light", &mut e.light, 0.0..=3.0, "How much the sky or photo lights, instead of the ambient light");
    c |= slider(ui, "Exposure", &mut e.exposure, -5.0..=5.0, "Steps: each doubles the light");
    ui.heading("Ground");
    c |= ui.checkbox(&mut e.ground, "Draw a ground").changed();
    c |= colour_edit(ui, "Ground color", &mut e.ground_color);
    c |= slider(ui, "Ground fade", &mut e.ground_fade, 0.0..=100.0, "With a photo: in how many meters past the grass area the ground fades away, so the photo's own ground shows. 0: it doesn't");
    ui.heading("Weather");
    c |= slider(ui, "Clouds", &mut e.clouds, 0.0..=1.0, "");
    c |= slider(ui, "Rain", &mut e.rain, 0.0..=1.0, "");
    c |= slider(ui, "Snow", &mut e.snow, 0.0..=1.0, "");
    c |= slider(ui, "Fog", &mut e.fog, 0.0..=1.0, "What is far fades into the sky");
    c |= slider(ui, "Wind", &mut e.wind, 0.0..=100.0, "km/h");
    c |= slider(ui, "Wind direction", &mut e.wind_direction, 0.0..=360.0, "Degrees, where it blows: 0 = +X, 90 = +Z");
    c |= slider(ui, "Wind gusts", &mut e.wind_gust, 0.0..=1.0, "");
    ui.heading("Grass");
    c |= ui.checkbox(&mut e.grass, "Grass on the ground").changed();
    c |= colour_edit(ui, "Grass color", &mut e.grass_color);
    c |= slider(ui, "Grass density", &mut e.grass_density, 0.0..=1000.0, "Blades per m², near the camera");
    c |= slider(ui, "Grass height", &mut e.grass_height, 0.0..=1.0, "Meters");
    c
}
