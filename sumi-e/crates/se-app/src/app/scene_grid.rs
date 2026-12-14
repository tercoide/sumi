//! The two tables on the right of the Scenes tab (`fScenes`): "Models and lights" (`gvModels`: a Model placed, a light, a
//! saved camera, a billboard, a sound; the check shows / hides it, a click selects it, a camera goes to its view) and
//! "Properties" (`gvProps`: the selected one's values, typed in place). The rules are in `se_core::scene_rows`.

use se_core::scene::{PlacedSound, Placement};
use se_core::scene_rows::{self as rows, Names, Row};

use super::scenes_tab::{colour_edit, to_orbit};
use super::*;

/// What a row's name needs: the Models and the sounds of the design, by id.
type Names2 = (Vec<(String, String)>, Vec<(String, String)>);

fn names_of(d: &se_core::Design) -> Names2 {
    let models = d.project.models.iter().map(|m| (m.id.clone(), m.name.clone())).collect();
    let sounds = d.scenes.sounds.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
    (models, sounds)
}

impl App {
    /// `frmModels`: the list, with Add / Import / Remove.
    pub(super) fn scene_models_grid(&mut self, ui: &mut egui::Ui) {
        let si = self.scenes.scene;
        let people = self.people_list();
        let Some(d) = self.design.as_mut() else { return };
        let (models, sounds) = names_of(d);
        let view = self.scenes.orbit.as_ref().map(|o| (o.target, o.yaw));
        let addable: Vec<(String, String)> = d.project.models.iter().filter(|m| !m.is_auxiliar).map(|m| (m.id.clone(), m.name.clone())).collect();
        let Some(sc) = d.scenes.scenes.get_mut(si) else { return };
        let list = rows::rows(sc);
        let mut selected = self.scenes.selected.filter(|r| list.contains(r));
        let mut touched = false;
        let mut rebuild = false;
        let mut go: Option<se_core::scene::Orbit> = None;
        let mut remove = false;
        let mut fit = false;
        let mut import: Option<std::path::PathBuf> = None;
        let n = Names { models: &models, sounds: &sounds, people: &people };

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Models and lights").small().weak());
            egui::ScrollArea::vertical().id_salt("scene_rows_scroll").max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("scene_rows").num_columns(3).striped(true).show(ui, |ui| {
                    ui.label("");
                    ui.label(egui::RichText::new("Name").weak());
                    ui.label(egui::RichText::new("Type").weak());
                    ui.end_row();
                    for r in &list {
                        let r = *r;
                        let mut on = rows::shown(sc, r);
                        if !matches!(r, Row::Camera(_)) && ui.checkbox(&mut on, "").changed() {
                            rows::toggle(sc, r);
                            selected = Some(r);
                            touched = true;
                            rebuild = true;
                        } else if matches!(r, Row::Camera(_)) {
                            ui.label("");
                        }
                        if ui.selectable_label(selected == Some(r), rows::name(sc, r, &n)).clicked() {
                            selected = Some(r);
                            if let Row::Camera(i) = r {
                                go = Some(sc.cameras[i].view); // its view: the mouse goes on from there
                            }
                        }
                        ui.label(rows::kind_name(sc, r));
                        ui.end_row();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.menu_button("Add…", |ui| {
                    if addable.is_empty() {
                        ui.label("The design has no Models");
                    }
                    if !people.is_empty() {
                        ui.separator();
                        ui.label(egui::RichText::new("People (Sprites tab)").small().weak());
                    }
                    for (id, name) in &people {
                        if ui.button(name).clicked() {
                            // it walks across the view, 5 m either side of where the view looks
                            let (t, yaw) = view.unwrap_or((glam::DVec3::ZERO, 0.0));
                            let r = glam::DVec3::new(yaw.cos(), 0.0, -yaw.sin());
                            let (a, b) = (t - r * 5.0, t + r * 5.0);
                            let y = sc.ground_height;
                            let n = sc.figures.len() + 1;
                            sc.figures.push(se_core::scene::PlacedFigure {
                                name: format!("{name} {n}"),
                                person: id.clone(),
                                position: [a.x, y, a.z],
                                path: vec![[a.x, y, a.z], [b.x, y, b.z]],
                                ..Default::default()
                            });
                            selected = Some(Row::Figure(sc.figures.len() - 1));
                            touched = true;
                            rebuild = true;
                            ui.close();
                        }
                    }
                    if !people.is_empty() && !addable.is_empty() {
                        ui.separator();
                    }
                    for (id, name) in &addable {
                        if ui.button(name).clicked() {
                            fit = sc.placements.is_empty();
                            sc.placements.push(Placement { model: id.clone(), ..Placement::default() });
                            selected = Some(Row::Placement(sc.placements.len() - 1));
                            touched = true;
                            rebuild = true;
                            ui.close();
                        }
                    }
                });
                if ui.button("Import…").on_hover_text("A mesh file (glb, gltf, obj, stl) becomes a new Model, put in the scene").clicked() {
                    import = rfd::FileDialog::new().set_title("Import a model into the scene").add_filter("3D models", &se_core::asset_lib::EXTENSIONS).pick_file();
                }
                if ui.add_enabled(selected.is_some(), egui::Button::new("Remove")).clicked() {
                    remove = true;
                }
            });
        });
        if remove {
            if let Some(r) = selected.take() {
                rows::remove(sc, r);
                touched = true;
                rebuild = true;
            }
        }
        if let Some(v) = go {
            sc.camera = v;
            self.scenes.orbit = Some(to_orbit(&v));
        }
        if let Some(path) = import {
            match d.import_model(&path) {
                Ok((_, id)) => {
                    if let Some(sc) = d.scenes.scenes.get_mut(si) {
                        fit |= sc.placements.is_empty();
                        sc.placements.push(Placement { model: id, ..Placement::default() });
                        selected = Some(Row::Placement(sc.placements.len() - 1));
                    }
                    touched = true;
                    rebuild = true;
                    self.status = format!("Imported {}", path.display());
                }
                Err(e) => self.status = format!("Nothing could be read from {}: {e}", path.display()),
            }
        }
        self.scenes.selected = selected;
        self.scenes.fit_next |= fit;
        if touched {
            d.dirty = true;
        }
        if rebuild {
            self.scenes.dirty = true;
        }
    }

    /// `frmProps`: which one, and its values.
    pub(super) fn scene_props_table(&mut self, ui: &mut egui::Ui) {
        let si = self.scenes.scene;
        let people = self.people_list();
        let Some(d) = self.design.as_mut() else { return };
        let (models, sounds) = names_of(d);
        let Some(sc) = d.scenes.scenes.get_mut(si) else { return };
        let list = rows::rows(sc);
        let mut selected = self.scenes.selected.filter(|r| list.contains(r));
        let n = Names { models: &models, sounds: &sounds, people: &people };
        let mut touched = false;
        let mut edit = self.scenes.prop_edit.take();
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Properties").small().weak());
            let current = selected.map(|r| rows::name(sc, r, &n)).unwrap_or_default();
            egui::ComboBox::from_id_salt("scene_object").selected_text(current).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
                for r in &list {
                    if ui.selectable_label(selected == Some(*r), rows::name(sc, *r, &n)).clicked() {
                        selected = Some(*r);
                    }
                }
            });
            let Some(row) = selected else { return };
            let props = rows::props(sc, row, &n);
            if edit.as_ref().is_some_and(|e| e.0 != row) {
                edit = None;
            }
            egui::Grid::new("scene_props").num_columns(2).striped(true).show(ui, |ui| {
                for p in &props {
                    ui.label(&p.name);
                    let mut typed: Option<String> = None;
                    if p.fixed {
                        ui.label(&p.value);
                    } else if p.key == "on" || p.key == "shadow" {
                        let mut b = p.value == "Yes";
                        if ui.checkbox(&mut b, "").changed() {
                            typed = Some(if b { "Yes" } else { "No" }.into());
                        }
                    } else if p.key == "color" {
                        let mut c = i64::from_str_radix(p.value.trim_start_matches('#'), 16).unwrap_or(0xFFFFFF);
                        if colour_edit(ui, "", &mut c) {
                            typed = Some(rows::colour_text(c));
                        }
                    } else if p.key == "kind" {
                        egui::ComboBox::from_id_salt("scene_sound_kind").selected_text(&p.value).show_ui(ui, |ui| {
                            for k in 0..3 {
                                let name = rows::sound_kind_name(k);
                                if ui.selectable_label(p.value == name, name).clicked() {
                                    typed = Some(name.into());
                                }
                            }
                        });
                    } else {
                        let mine = edit.as_ref().is_some_and(|e| e.1 == p.key);
                        let mut text = if mine { edit.as_ref().map(|e| e.2.clone()).unwrap_or_default() } else { p.value.clone() };
                        let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY));
                        if r.changed() || (r.has_focus() && !mine) {
                            edit = Some((row, p.key, text.clone()));
                        }
                        if r.lost_focus() {
                            if !escape && edit.as_ref().is_some_and(|e| e.1 == p.key) {
                                typed = Some(text);
                            }
                            edit = None;
                        }
                    }
                    if let Some(t) = typed {
                        // something refused keeps the cell's old text
                        touched |= rows::set_prop(sc, row, p.key, &t).is_some();
                    }
                    ui.end_row();
                }
            });
        });
        self.scenes.prop_edit = edit;
        self.scenes.selected = selected;
        if touched {
            d.dirty = true;
            self.scenes.dirty = true;
        }
    }

    /// `ChooseSound`: the design's sounds, to put one in the scene where the view looks, on the ground.
    pub(super) fn sound_window(&mut self, ctx: &egui::Context) {
        if !self.scenes.sound_menu {
            return;
        }
        let si = self.scenes.scene;
        let at = self.scenes.orbit.as_ref().map(|o| o.target);
        let Some(d) = self.design.as_mut() else { return };
        let clips: Vec<(String, String)> = d.scenes.sounds.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
        let mut open = true;
        let mut chosen: Option<(String, String)> = None;
        egui::Window::new("Put a sound in the scene").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            if clips.is_empty() {
                ui.label("Load a sound in the Sounds tab first.");
            }
            for (id, name) in &clips {
                if ui.button(name).clicked() {
                    chosen = Some((id.clone(), name.clone()));
                }
            }
        });
        if let (Some((id, name)), Some(sc)) = (chosen, d.scenes.scenes.get_mut(si)) {
            let position = at.map_or([0.0; 3], |t| [t.x, sc.ground_height, t.z]);
            sc.sounds.push(PlacedSound { name, sound: id, position, ..PlacedSound::default() });
            self.scenes.selected = Some(Row::Sound(sc.sounds.len() - 1));
            d.dirty = true;
            open = false;
        }
        self.scenes.sound_menu = open;
    }
}
