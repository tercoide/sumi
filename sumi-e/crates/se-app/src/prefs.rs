//! Preferences (`fSettings`): the settings of `config.json` that this program uses, each with its help text, kept
//! apart until Apply or OK. The other keys of the file are kept as they are. Folders and the log level are read at
//! start, so those take effect the next time.

use serde_json::{json, Value};

use crate::app::{config_dir, App};

/// The values being edited.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    pub snap_pixels: i64,
    pub asset_folders: String,
    pub texture_folders: String,
    pub issues_url: String,
    pub log_level: usize,
}

pub const LEVELS: [&str; 4] = ["debug", "info", "warning", "error"];
pub const DEFAULT_SNAP: i64 = 10;

fn path() -> Option<std::path::PathBuf> {
    config_dir().map(|d| d.join("config.json"))
}

fn read() -> Value {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

fn lines(v: &Value) -> String {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

impl Prefs {
    pub fn load() -> Prefs {
        Prefs::from_config(&read())
    }

    pub fn from_config(c: &Value) -> Prefs {
        Prefs {
            snap_pixels: c["SnapDistancePix"].as_i64().unwrap_or(DEFAULT_SNAP).clamp(2, 100),
            asset_folders: lines(&c["AssetFolders"]),
            texture_folders: lines(&c["TextureFolders"]),
            issues_url: c["IssuesUrl"].as_str().unwrap_or("").to_string(),
            log_level: LEVELS.iter().position(|l| Some(*l) == c["LogLevel"].as_str()).unwrap_or(1),
        }
    }

    /// The file's JSON with these values put in; what else it holds stays.
    pub fn into_config(&self, mut c: Value) -> Value {
        if !c.is_object() {
            c = json!({});
        }
        let folders = |t: &str| -> Value { json!(t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>()) };
        c["SnapDistancePix"] = json!(self.snap_pixels);
        c["AssetFolders"] = folders(&self.asset_folders);
        c["TextureFolders"] = folders(&self.texture_folders);
        c["IssuesUrl"] = json!(self.issues_url.trim());
        c["LogLevel"] = json!(LEVELS[self.log_level.min(3)]);
        c
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path().ok_or("There is no configuration folder")?;
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&self.into_config(read())).map_err(|e| e.to_string())?;
        std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))
    }
}

/// The window's state.
#[derive(Debug, Clone)]
pub struct Window {
    pub saved: Prefs,
    pub edit: Prefs,
    pub message: String,
}

impl App {
    pub(crate) fn prefs_window(&mut self, ctx: &egui::Context) {
        let Some(w) = self.prefs.as_mut() else { return };
        let mut done: Option<bool> = None;
        let mut apply = false;
        egui::Window::new("Preferences").collapsible(false).default_width(480.0).show(ctx, |ui| {
            let e = &mut w.edit;
            ui.strong("Snap and selection");
            ui.horizontal(|ui| {
                ui.label("Snap distance (pixels)");
                ui.add(egui::DragValue::new(&mut e.snap_pixels).range(2..=100));
            });
            ui.weak("How close the cursor must be to snap to a point.");
            ui.separator();
            ui.strong("Files (next start)");
            ui.label("Asset folders, one per line");
            ui.add(egui::TextEdit::multiline(&mut e.asset_folders).desired_rows(2).desired_width(f32::INFINITY));
            ui.label("Texture folders, one per line");
            ui.add(egui::TextEdit::multiline(&mut e.texture_folders).desired_rows(2).desired_width(f32::INFINITY));
            ui.separator();
            ui.strong("Reports (next start)");
            ui.horizontal(|ui| {
                ui.label("Log level");
                egui::ComboBox::from_id_salt("loglevel").selected_text(LEVELS[e.log_level.min(3)]).show_ui(ui, |ui| {
                    for (i, l) in LEVELS.iter().enumerate() {
                        ui.selectable_value(&mut e.log_level, i, *l);
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Issues page");
                ui.add(egui::TextEdit::singleline(&mut e.issues_url).desired_width(f32::INFINITY));
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Restore defaults").clicked() {
                    *e = Prefs::from_config(&Value::Null);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
                if ui.add_enabled(*e != w.saved, egui::Button::new("Apply")).clicked() {
                    apply = true;
                }
                if ui.button("OK").clicked() {
                    apply = true;
                    done = Some(true);
                }
            });
            if !w.message.is_empty() {
                ui.label(&w.message);
            }
        });
        if apply {
            match w.edit.save() {
                Ok(()) => {
                    w.saved = w.edit.clone();
                    self.snap_pixels = w.edit.snap_pixels as f64;
                    w.message = "Saved".into();
                }
                Err(e) => {
                    w.message = e;
                    done = None;
                }
            }
        }
        if done.is_some() {
            self.prefs = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_set_is_kept_and_the_rest_of_the_file_too() {
        let c = json!({"IssuesUrl": "https://example.org/new", "Other": [1, 2], "AssetFolders": ["/a", "/b"]});
        let mut p = Prefs::from_config(&c);
        assert_eq!((p.snap_pixels, p.asset_folders.as_str(), p.log_level), (10, "/a\n/b", 1));
        p.snap_pixels = 14;
        p.texture_folders = " /t \n\n".into();
        let out = p.into_config(c);
        assert_eq!(out["SnapDistancePix"], 14);
        assert_eq!(out["TextureFolders"], json!(["/t"]));
        assert_eq!(out["AssetFolders"], json!(["/a", "/b"]));
        assert_eq!(out["Other"], json!([1, 2]));
        assert_eq!(Prefs::from_config(&out), Prefs { texture_folders: "/t".into(), ..p.clone() });
    }
}
