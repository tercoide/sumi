//! The Sounds tab (`fSounds`) and the Sprites tab (`fSprites`).
//!
//! Sounds: the design's clips in order, each with a name, file, group, volume, loop and fades, and the mix (a strip per
//! group and a master). Play uses `crate::audio` (WAV, OGG, MP3, FLAC). Where a sound is heard is set in the Scenes tab.
//! Sprites are in `sprites_tab.rs`.

use se_core::scene::{SoundClip, SoundMix};

use super::*;

#[derive(Default)]
pub struct SoundsState {
    pub sel: usize,
    pub sprite: usize,
    pub status: String,
    /// The person chosen in the Sprites tab, and the library's people once read.
    pub person: Option<std::path::PathBuf>,
    pub people: Option<super::sprites_tab::People>,
}

impl App {
    pub(super) fn sounds_tab(&mut self, ui: &mut egui::Ui) {
        if self.design.is_some() {
            self.window_shot(ui.ctx());
        }
        let Some(d) = self.design.as_mut() else {
            ui.label("File > Open a sumi-e project (.sumi-proj)");
            return;
        };
        let st = &mut self.sounds;
        let audio = &mut self.audio;
        let dir = self.path.as_deref().and_then(std::path::Path::parent).map(std::path::Path::to_path_buf);
        let mut changed = false;
        egui::Panel::left("sound_list").default_size(260.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Add…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file() {
                        let id = d.new_id();
                        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        d.scenes.sounds.push(SoundClip { id, name, path: p.to_string_lossy().into_owned(), ..SoundClip::default() });
                        st.sel = d.scenes.sounds.len() - 1;
                        changed = true;
                    }
                }
                let n = d.scenes.sounds.len();
                if ui.add_enabled(n > 0, egui::Button::new("Remove")).clicked() {
                    d.scenes.sounds.remove(st.sel.min(n - 1));
                    st.sel = st.sel.saturating_sub(1);
                    changed = true;
                }
                if ui.add_enabled(st.sel > 0 && n > 0, egui::Button::new("Up")).clicked() {
                    d.scenes.sounds.swap(st.sel, st.sel - 1);
                    st.sel -= 1;
                    changed = true;
                }
                if ui.add_enabled(n > 0 && st.sel + 1 < n, egui::Button::new("Down")).clicked() {
                    d.scenes.sounds.swap(st.sel, st.sel + 1);
                    st.sel += 1;
                    changed = true;
                }
            });
            for (i, s) in d.scenes.sounds.iter().enumerate() {
                if ui.selectable_label(st.sel == i, format!("{}   [{}]", s.name, SoundMix::GROUPS[(s.group.clamp(0, 3)) as usize])).clicked() {
                    st.sel = i;
                }
            }
        });
        egui::Panel::right("sound_mix").default_size(260.0).show(ui, |ui| {
            ui.heading("Mix");
            changed |= ui.add(egui::Slider::new(&mut d.scenes.sound_mix.master, 0.0..=1.0).text("Master")).changed();
            for (g, name) in SoundMix::GROUPS.iter().enumerate() {
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut d.scenes.sound_mix.mutes[g], "").on_hover_text("Mute").changed();
                    changed |= ui.add(egui::Slider::new(&mut d.scenes.sound_mix.volumes[g], 0.0..=1.0).text(*name)).changed();
                });
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            let n = d.scenes.sounds.len();
            if n == 0 {
                ui.label("No sounds: Add… a WAV, OGG, MP3 or FLAC file");
                return;
            }
            let mix = d.scenes.sound_mix.clone();
            let s = &mut d.scenes.sounds[st.sel.min(n - 1)];
            ui.horizontal(|ui| {
                ui.label("Name");
                changed |= ui.text_edit_singleline(&mut s.name).changed();
            });
            ui.horizontal(|ui| {
                ui.label("File");
                changed |= ui.add(egui::TextEdit::singleline(&mut s.path).desired_width(360.0)).changed();
                if ui.button("…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file() {
                        s.path = p.to_string_lossy().into_owned();
                        changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Group");
                egui::ComboBox::from_id_salt("sound_group").selected_text(SoundMix::GROUPS[s.group.clamp(0, 3) as usize]).show_ui(ui, |ui| {
                    for (g, name) in SoundMix::GROUPS.iter().enumerate() {
                        changed |= ui.selectable_value(&mut s.group, g as i64, *name).changed();
                    }
                });
                changed |= ui.checkbox(&mut s.looped, "Loop").changed();
            });
            changed |= ui.add(egui::Slider::new(&mut s.volume, 0.0..=1.0).text("Volume")).changed();
            changed |= ui.add(egui::Slider::new(&mut s.fade_in, 0.0..=10.0).text("Fade in (s)")).changed();
            changed |= ui.add(egui::Slider::new(&mut s.fade_out, 0.0..=10.0).text("Fade out (s)")).changed();
            ui.horizontal(|ui| {
                if ui.button("Play").clicked() {
                    st.status = audio.play_clip(s, &mix, dir.as_deref()).err().unwrap_or_default();
                }
                if ui.button("Stop").clicked() {
                    audio.stop_clip();
                }
            });
            audio.refresh_clip(s, &mix);
            ui.label(&st.status);
        });
        if changed {
            d.dirty = true;
        }
    }
}
