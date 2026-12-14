//! The Sprites tab (`fSprites`): the design's moving things. The Gambas tab is a list to add, rename and delete;
//! here there are also the people of the asset library: `.person` files with a height and the colours of the skin,
//! shirt, trousers and shoes, shown walking on the spot. Where one walks is set in the Scenes tab (Add… > its
//! name), on a path.

use std::path::PathBuf;

use se_core::figure::{self as fg, Person, Pose, Skeleton};
use se_core::scene::Sprite;

use super::scenes_tab::colour_edit;
use super::*;

/// The library's people: their files and what is in them.
pub type People = Vec<(PathBuf, Person)>;

impl App {
    /// The asset folders, the first one where new assets go.
    pub(super) fn asset_folders(&self) -> Vec<PathBuf> {
        let mut folders = self.textures.places.assets.clone();
        if folders.is_empty() {
            folders.extend(config_dir().map(|d| d.join("assets")));
        }
        folders
    }

    /// The people in the asset folders, read again after another tab was shown.
    pub(super) fn people(&mut self) -> &mut People {
        if self.sounds.people.is_none() {
            let found = se_core::asset_lib::scan(&self.asset_folders());
            self.sounds.people = Some(found.into_iter().filter_map(|i| Person::load(&i.path).ok().map(|p| (i.path, p))).collect());
        }
        self.sounds.people.get_or_insert_default()
    }

    /// File and name of each, for the Scenes tab's lists.
    pub(super) fn people_list(&mut self) -> Vec<(String, String)> {
        self.people().iter().map(|(f, p)| (f.to_string_lossy().into_owned(), p.name.clone())).collect()
    }

    pub(super) fn sprites_tab(&mut self, ui: &mut egui::Ui) {
        if self.design.is_some() {
            self.window_shot(ui.ctx());
        }
        let library = self.asset_folders().first().map(|d| d.join("People"));
        let mut people = std::mem::take(self.people());
        let Some(d) = self.design.as_mut() else {
            self.sounds.people = Some(people);
            ui.label("File > Open a sumi-e project (.sumi-proj)");
            return;
        };
        let st = &mut self.sounds;
        let (mut changed, mut looks) = (false, false);
        egui::Panel::left("sprite_list").default_size(240.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Add a sprite").clicked() {
                    let id = d.new_id();
                    let name = format!("Sprite {}", d.scenes.sprites.len() + 1);
                    d.scenes.sprites.push(Sprite { id, name });
                    st.sprite = d.scenes.sprites.len() - 1;
                    st.person = None;
                    changed = true;
                }
                if ui.add_enabled(library.is_some(), egui::Button::new("Add a person")).on_hover_text("A new person in the asset library, to walk a path in the Scenes tab").clicked() {
                    let mut p = Person { name: "Person".into(), ..Person::default() };
                    match library.as_deref().map(|dir| p.save_new(dir)) {
                        Some(Ok(file)) => {
                            st.person = Some(file.clone());
                            people.push((file, p));
                        }
                        Some(Err(e)) => st.status = e,
                        None => {}
                    }
                }
                let have = st.person.is_some() || !d.scenes.sprites.is_empty();
                if ui.add_enabled(have, egui::Button::new("Delete")).on_hover_text("A person's file is deleted from the library").clicked() {
                    match st.person.take() {
                        Some(file) => match std::fs::remove_file(&file) {
                            Ok(()) => {
                                people.retain(|p| p.0 != file);
                                looks = true;
                            }
                            Err(e) => st.status = format!("{}: {e}", file.display()),
                        },
                        None => {
                            d.scenes.sprites.remove(st.sprite.min(d.scenes.sprites.len() - 1));
                            st.sprite = st.sprite.saturating_sub(1);
                            changed = true;
                        }
                    }
                }
            });
            for (i, s) in d.scenes.sprites.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if ui.selectable_label(st.person.is_none() && st.sprite == i, "•").clicked() {
                        st.sprite = i;
                        st.person = None;
                    }
                    changed |= ui.text_edit_singleline(&mut s.name).changed();
                });
            }
            ui.separator();
            ui.label(egui::RichText::new("People (asset library)").small().weak());
            for (file, p) in people.iter_mut() {
                ui.horizontal(|ui| {
                    if ui.selectable_label(st.person.as_ref() == Some(file), "P").clicked() {
                        st.person = Some(file.clone());
                    }
                    if ui.text_edit_singleline(&mut p.name).changed() {
                        st.status = p.save(file).err().unwrap_or_default();
                    }
                });
            }
            if people.is_empty() {
                ui.label("None yet. \"Add a person\" makes one.");
            }
            ui.label(&st.status);
        });
        if let Some((file, s)) = people.iter_mut().find(|p| st.person.as_ref() == Some(&p.0)) {
            egui::Panel::right("sprite_look").default_size(260.0).show(ui, |ui| {
                ui.label(egui::RichText::new(&s.name).strong());
                let mut edited = ui.add(egui::Slider::new(&mut s.height, 0.5..=2.3).text("Height (m)")).changed();
                edited |= colour_edit(ui, "Skin", &mut s.skin);
                edited |= colour_edit(ui, "Shirt", &mut s.shirt);
                edited |= colour_edit(ui, "Trousers", &mut s.trousers);
                edited |= colour_edit(ui, "Shoes and hair", &mut s.shoes);
                if edited {
                    st.status = s.save(file).err().unwrap_or_default();
                    looks = true;
                }
                ui.separator();
                ui.label("Put it in a scene: Scenes tab, Add… under \"People\". It walks the path of that figure at its own speed; Play in the Time frame sets it going.");
                ui.label(egui::RichText::new(file.to_string_lossy()).small().weak());
            });
            let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
            let t = ui.input(|i| i.time);
            preview(ui.painter_at(rect), rect, s, t);
            ui.ctx().request_repaint();
        } else {
            ui.label("A plain sprite is a name for now: it has nothing to show.");
        }
        st.people = Some(people);
        if changed {
            d.dirty = true;
        }
        if changed || looks {
            // a person's look is built into the scene's view
            self.scenes.dirty = true;
        }
    }
}

/// The person walking on the spot, seen a little from the side and above: the boxes' faces sorted far to near and
/// lit by one lamp.
fn preview(painter: egui::Painter, rect: egui::Rect, s: &Person, t: f64) {
    painter.rect_filled(rect, 4.0, egui::Color32::from_gray(38));
    let sk = Skeleton::person();
    let phase = t * 1.3 / fg::cycle_length(s.height);
    let m = fg::mesh(&sk, &Pose::walk(&sk, phase), [0.0; 3], 0.0, s.height);
    let a = 35f32.to_radians();
    let (right, toward) = ([a.cos(), 0.0, -a.sin()], [a.sin(), 0.0, a.cos()]);
    let dot = |p: [f32; 3], q: [f32; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let scale = rect.height() as f64 / (s.height * 1.25);
    let (cx, base) = (rect.center().x, rect.bottom() - rect.height() * 0.08);
    let to = |p: [f32; 3]| egui::pos2(cx + dot(p, right) * scale as f32, base - p[1] * scale as f32);
    let light = {
        let l = [-0.3f32, 0.8, 0.5];
        let n = dot(l, l).sqrt();
        [l[0] / n, l[1] / n, l[2] / n]
    };
    let colours = s.part_colours();
    let mut tris: Vec<(f32, [egui::Pos2; 3], egui::Color32)> = Vec::new();
    for tr in m.chunks_exact(3) {
        let normal = [0, 1, 2].map(|i| (tr[0].normal[i] + tr[1].normal[i] + tr[2].normal[i]) / 3.0);
        if dot(normal, toward) <= 0.0 {
            continue;
        }
        let depth = tr.iter().map(|c| dot(c.pos, toward)).sum::<f32>() / 3.0;
        let k = 0.45 + 0.55 * dot(normal, light).max(0.0);
        let c = colours[tr[0].part.min(3)].map(|x| (x * k).clamp(0.0, 1.0));
        let col = egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
        tris.push((depth, [to(tr[0].pos), to(tr[1].pos), to(tr[2].pos)], col));
    }
    tris.sort_by(|x, y| x.0.total_cmp(&y.0));
    // the ground under its feet
    painter.line_segment([egui::pos2(rect.left() + 10.0, base), egui::pos2(rect.right() - 10.0, base)], egui::Stroke::new(1.0, egui::Color32::from_gray(90)));
    for (_, p, c) in tris {
        painter.add(egui::Shape::convex_polygon(p.to_vec(), c, egui::Stroke::new(0.5, c)));
    }
}
