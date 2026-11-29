//! The Settings window (`fSettings`): what this program keeps (language, hover inspector, the .glb with every Save)
//! and what it shares with the Gambas sumi-designer in its `config.json` (the texture and asset folders, the
//! assistant's model, key, effort and offline mode), kept as Gambas writes it.

use serde_json::{json, Value};
use sumi_i18n::t;

use super::{config_dir, App};

#[derive(Default)]
pub struct SettingsWin {
    pub open: bool,
    /// Gambas' config.json, as read when the window opened
    cfg: Option<Value>,
    folders: String,
    assets: String,
    key: String,
    model: String,
    effort: String,
    offline: bool,
    note: String,
}

fn cfg_path() -> Option<std::path::PathBuf> {
    config_dir().map(|c| c.join("config.json"))
}

impl App {
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_win.open {
            return;
        }
        if self.settings_win.cfg.is_none() {
            let c: Value = cfg_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
            let list = |k: &str| c[k].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")).unwrap_or_default();
            let w = &mut self.settings_win;
            w.folders = list("TextureFolders");
            w.assets = list("AssetFolders");
            w.key = c["AIApiKey"].as_str().unwrap_or("").into();
            w.model = c["AIModel"].as_str().unwrap_or("claude-opus-5-5").into();
            w.effort = c["AIEffort"].as_str().unwrap_or("medium").into();
            w.offline = c["AIOffline"].as_bool().unwrap_or(false);
            w.cfg = Some(c);
        }
        let mut open = true;
        let mut save = false;
        egui::Window::new(t("Settings")).open(&mut open).default_width(520.0).show(ctx, |ui| {
            ui.heading(t("Display"));
            ui.horizontal(|ui| {
                ui.label(t("Language"));
                if ui.radio(sumi_i18n::get() == sumi_i18n::Lang::Es, "Español").clicked() {
                    sumi_i18n::set(sumi_i18n::Lang::Es);
                    self.settings.language = "es".into();
                    self.settings.save();
                }
                if ui.radio(sumi_i18n::get() == sumi_i18n::Lang::En, "English").clicked() {
                    sumi_i18n::set(sumi_i18n::Lang::En);
                    self.settings.language = "en".into();
                    self.settings.save();
                }
            });
            ui.checkbox(&mut self.inspector, t("Hover inspector"));
            ui.separator();
            ui.heading(t("Files"));
            if ui.checkbox(&mut self.settings.glb_on_save, t("Write the .glb for sumi-e with every Save")).changed() {
                self.settings.save();
            }
            let w = &mut self.settings_win;
            ui.label(t("Texture folders (one per line; the first gets the new ones)"));
            ui.add(egui::TextEdit::multiline(&mut w.folders).desired_rows(2).desired_width(f32::INFINITY));
            ui.label(t("Asset folders (one per line)"));
            ui.add(egui::TextEdit::multiline(&mut w.assets).desired_rows(2).desired_width(f32::INFINITY));
            ui.separator();
            ui.heading(t("Assistant"));
            egui::Grid::new("ai-settings").num_columns(2).show(ui, |ui| {
                ui.label(t("Model"));
                ui.text_edit_singleline(&mut w.model);
                ui.end_row();
                ui.label(t("API key"));
                ui.add(egui::TextEdit::singleline(&mut w.key).password(true));
                ui.end_row();
                ui.label(t("Effort"));
                egui::ComboBox::from_id_salt("effort").selected_text(t(&w.effort)).show_ui(ui, |ui| {
                    for e in ["low", "medium", "high"] {
                        ui.selectable_value(&mut w.effort, e.to_string(), t(e));
                    }
                });
                ui.end_row();
            });
            ui.checkbox(&mut w.offline, t("Offline: requests and replies through files (for another program to answer)"));
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(t("Save")).clicked() {
                    save = true;
                }
                ui.label(&w.note);
            });
        });
        if save {
            let w = &mut self.settings_win;
            let mut c = w.cfg.clone().unwrap_or(json!({}));
            let lines = |s: &str| s.lines().map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>();
            c["TextureFolders"] = json!(lines(&w.folders));
            c["AssetFolders"] = json!(lines(&w.assets));
            c["AIApiKey"] = json!(w.key);
            c["AIModel"] = json!(w.model);
            c["AIEffort"] = json!(w.effort);
            c["AIOffline"] = json!(w.offline);
            w.note = match cfg_path().map(|p| {
                let part = p.with_extension("json.part");
                std::fs::write(&part, serde_json::to_string_pretty(&c).unwrap_or_default()).and_then(|_| std::fs::rename(&part, &p))
            }) {
                Some(Ok(())) => t("Saved").to_string(),
                Some(Err(e)) => e.to_string(),
                None => t("No settings folder").to_string(),
            };
            w.cfg = Some(c);
        }
        if !open {
            self.settings_win = SettingsWin::default();
        }
    }
}
