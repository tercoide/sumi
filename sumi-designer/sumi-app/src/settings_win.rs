//! The Settings window, laid out as Gambas' `fSettings`: a search box on top, the sections as vertical tabs on the
//! right, the settings of the chosen section (or every one matching the search) as rows with their title and help on
//! the left and the editor on the right, and Restore defaults, Cancel, Apply and OK below. Changes are kept apart
//! until Apply or OK. What this program keeps goes to its own settings; what it shares with the Gambas
//! sumi-designer (texture and asset folders, the assistant, the log) to Gambas' `config.json`, as Gambas writes it.

use serde_json::{json, Value};
use sumi_i18n::t;

use super::{config_dir, App};

/// The settings being edited
#[derive(Clone, PartialEq)]
struct Draft {
    language: String,
    ui_scale: f32,
    inspector: bool,
    system_icons: bool,
    glb_on_save: bool,
    folders: String,
    assets: String,
    snap_px: f32,
    grip_px: f32,
    model: String,
    key: String,
    effort: String,
    offline: bool,
    log_level: String,
    issues: String,
}

/// Each setting's place in the window: (section, title, help)
#[derive(Clone, Copy, PartialEq)]
enum Key {
    Language,
    UiScale,
    Inspector,
    SystemIcons,
    SnapPx,
    GripPx,
    GlbOnSave,
    Assets,
    Folders,
    Model,
    ApiKey,
    Effort,
    Offline,
    LogLevel,
    Issues,
}

const ROWS: [(Key, &str, &str, &str); 15] = [
    (Key::Language, "Display", "Language", "Language of the program and of the assistant's replies."),
    (Key::UiScale, "Display", "Text and interface size", "The size of the text and the whole interface. Ctrl + and Ctrl - change it too."),
    (Key::SystemIcons, "Display", "Desktop icons", "The common buttons (new, open, save, undo...) take the icons of the desktop's theme; the drawing and BIM tools keep their own."),
    (Key::SnapPx, "Snap and selection", "Snap distance (pixels)", "How close the cursor must be to snap to a point."),
    (Key::GripPx, "Snap and selection", "Grip size (pixels)", "The side of the squares at the points of what is selected, dragged to move them."),
    (Key::Inspector, "Snap and selection", "Inspector on hover", "Next to the cursor, what is under it: its type, name, storey, layer and main properties."),
    (Key::GlbOnSave, "Files", "Write a .glb for sumi-e on save", "Every save also writes <project>.glb next to the project: what sumi-e links to render it, and re-reads when it changes. Off, it is written from the Export button."),
    (Key::Assets, "Files", "Asset folders", "Where the Assets tab looks for asset libraries, one folder per line: category folders with .glb, .gltf, .obj and .stl files. Imported, downloaded and new assets go to the first one."),
    (Key::Folders, "Files", "Texture folders", "Where textures are looked for, one folder per line: one folder per texture, with its texture.json and maps. New textures saved to the library go to the first one."),
    (Key::Model, "AI assistant", "Model", "Claude model that turns your instructions into modeling commands."),
    (Key::ApiKey, "AI assistant", "API key", "The key of your Anthropic account. Empty: the ANTHROPIC_API_KEY variable, else offline."),
    (Key::Effort, "AI assistant", "Effort", "Higher effort thinks longer: better results for complex requests, but slower and more expensive."),
    (Key::Offline, "AI assistant", "Offline test mode", "Do not call the API: the request is written to ~/.config/sumi-designer/ai and the reply is read from reply.json in that folder."),
    (Key::LogLevel, "Reports", "Log level", "How much sumi-designer writes to its log (~/.config/sumi-designer/logs, one file per day, the last 7 kept). Warnings and errors are always written. Debug also keeps the old trace messages."),
    (Key::Issues, "Reports", "Issues page", "Address where a problem report opens a new issue, e.g. https://github.com/user/sumi-designer/issues/new. Empty: the report can only be copied or saved."),
];

const SECTIONS: [&str; 5] = ["Display", "Snap and selection", "Files", "AI assistant", "Reports"];

pub const SNAP_PX: f32 = 10.0;
pub const GRIP_PX: f32 = 8.0;

fn defaults() -> Draft {
    Draft {
        language: "es".into(),
        ui_scale: super::UI_SCALE,
        inspector: true,
        system_icons: true,
        glb_on_save: false,
        folders: String::new(),
        assets: String::new(),
        snap_px: SNAP_PX,
        grip_px: GRIP_PX,
        model: "claude-opus-5-5".into(),
        key: String::new(),
        effort: "medium".into(),
        offline: false,
        log_level: "info".into(),
        issues: String::new(),
    }
}

#[derive(Default)]
pub struct SettingsWin {
    pub open: bool,
    /// Gambas' config.json, as read when the window opened
    cfg: Option<Value>,
    /// As the program has them, and as edited
    applied: Option<Draft>,
    draft: Option<Draft>,
    section: usize,
    search: String,
    note: String,
}

fn cfg_path() -> Option<std::path::PathBuf> {
    config_dir().map(|c| c.join("config.json"))
}

/// One row: the title and its help on the left, the editor on the right
fn row(ui: &mut egui::Ui, title: &str, help: &str, editor: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    let ed = (w * 0.42).clamp(160.0, 300.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(w - ed - 12.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(w - ed - 12.0);
            ui.label(egui::RichText::new(t(title)).strong());
            if !help.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(t(help)).weak().small()).wrap());
            }
        });
        ui.allocate_ui_with_layout(egui::vec2(ed, 0.0), egui::Layout::top_down(egui::Align::Max), |ui| {
            ui.set_width(ed);
            editor(ui);
        });
    });
    ui.add_space(6.0);
}

fn combo(ui: &mut egui::Ui, id: &str, value: &mut String, choices: &[&str], shown: &dyn Fn(&str) -> String) {
    egui::ComboBox::from_id_salt(id).width(ui.available_width()).selected_text(shown(value)).show_ui(ui, |ui| {
        for c in choices {
            ui.selectable_value(value, c.to_string(), shown(c));
        }
    });
}

impl App {
    fn settings_now(&self, c: &Value) -> Draft {
        let list = |k: &str| c[k].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        Draft {
            language: if sumi_i18n::get() == sumi_i18n::Lang::En { "en".into() } else { "es".into() },
            ui_scale: self.settings.ui_scale(),
            inspector: self.inspector,
            system_icons: self.settings.system_icons.unwrap_or(true),
            glb_on_save: self.settings.glb_on_save,
            folders: list("TextureFolders"),
            assets: list("AssetFolders"),
            snap_px: self.settings.snap_px(),
            grip_px: self.settings.grip_px(),
            model: c["AIModel"].as_str().unwrap_or("claude-opus-5-5").into(),
            key: c["AIApiKey"].as_str().unwrap_or("").into(),
            effort: c["AIEffort"].as_str().unwrap_or("medium").into(),
            offline: c["AIOffline"].as_bool().unwrap_or(false),
            log_level: c["LogLevel"].as_str().unwrap_or("info").into(),
            issues: c["IssuesUrl"].as_str().unwrap_or("").into(),
        }
    }

    /// Gives the program the edited settings and writes them
    fn settings_apply(&mut self, ctx: &egui::Context) {
        let Some(d) = self.settings_win.draft.clone() else { return };
        let lang = if d.language == "en" { sumi_i18n::Lang::En } else { sumi_i18n::Lang::Es };
        sumi_i18n::set(lang);
        self.settings.language = d.language.clone();
        if (self.settings.ui_scale() - d.ui_scale).abs() > 1e-4 {
            self.settings.ui_scale = Some(d.ui_scale);
            ctx.set_zoom_factor(d.ui_scale);
        }
        self.inspector = d.inspector;
        self.settings.inspector = Some(d.inspector);
        self.settings.system_icons = Some(d.system_icons);
        sumi_ui::icons::set_system(d.system_icons);
        self.settings.glb_on_save = d.glb_on_save;
        self.settings.snap_px = Some(d.snap_px);
        self.settings.grip_px = Some(d.grip_px);
        self.settings.save();
        let w = &mut self.settings_win;
        let mut c = w.cfg.clone().unwrap_or(json!({}));
        let lines = |s: &str| s.lines().map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>();
        c["TextureFolders"] = json!(lines(&d.folders));
        c["AssetFolders"] = json!(lines(&d.assets));
        c["AIApiKey"] = json!(d.key);
        c["AIModel"] = json!(d.model);
        c["AIEffort"] = json!(d.effort);
        c["AIOffline"] = json!(d.offline);
        c["LogLevel"] = json!(d.log_level);
        c["IssuesUrl"] = json!(d.issues.trim());
        sumi_report::log::set_level(&d.log_level);
        w.note = match cfg_path().map(|p| {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let part = p.with_extension("json.part");
            std::fs::write(&part, serde_json::to_string_pretty(&c).unwrap_or_default()).and_then(|_| std::fs::rename(&part, &p))
        }) {
            Some(Ok(())) => String::new(),
            Some(Err(e)) => e.to_string(),
            None => t("No settings folder").to_string(),
        };
        w.cfg = Some(c);
        w.applied = Some(d);
    }

    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_win.open {
            return;
        }
        if self.settings_win.draft.is_none() {
            let c: Value = cfg_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
            let now = self.settings_now(&c);
            let w = &mut self.settings_win;
            w.applied = Some(now.clone());
            w.draft = Some(now);
            w.cfg = Some(c);
        }
        let mut open = true;
        let (mut ok, mut apply, mut cancel) = (false, false, false);
        let orange = super::shell::ORANGE;
        egui::Window::new(t("Settings"))
            .open(&mut open)
            .default_size([780.0, 520.0])
            .min_width(560.0)
            .collapsible(false)
            .show(ctx, |ui| {
                let w = &mut self.settings_win;
                ui.add(egui::TextEdit::singleline(&mut w.search).hint_text(t("Search settings")).desired_width(f32::INFINITY));
                ui.add_space(4.0);
                let filter = w.search.trim().to_lowercase();
                let bottom = 40.0;
                let h = (ui.available_height() - bottom).max(200.0);
                let tabs_w = 170.0;
                ui.horizontal_top(|ui| {
                    // the rows
                    let rows_w = ui.available_width() - tabs_w - 8.0;
                    ui.allocate_ui_with_layout(egui::vec2(rows_w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_min_size(egui::vec2(rows_w, h));
                        egui::Frame::new().stroke(ui.visuals().widgets.noninteractive.bg_stroke).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                            egui::ScrollArea::vertical().id_salt("settings-rows").auto_shrink([false, false]).max_height(h - 16.0).show(ui, |ui| {
                                let Some(d) = w.draft.as_mut() else { return };
                                let mut shown = 0;
                                let mut last = "";
                                for (key, section, title, help) in ROWS {
                                    if filter.is_empty() {
                                        if section != SECTIONS[w.section] {
                                            continue;
                                        }
                                    } else {
                                        let hay = [section, title, help, t(section), t(title), t(help)].join(" ").to_lowercase();
                                        if !hay.contains(&filter) {
                                            continue;
                                        }
                                    }
                                    if section != last {
                                        ui.label(egui::RichText::new(t(section)).strong().size(16.0));
                                        ui.add_space(4.0);
                                        last = section;
                                    }
                                    shown += 1;
                                    row(ui, title, help, |ui| editor(ui, key, d));
                                }
                                if shown == 0 {
                                    ui.label(t("No setting matches"));
                                }
                            });
                        });
                    });
                    // the sections, as vertical tabs on the right
                    ui.allocate_ui_with_layout(egui::vec2(tabs_w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(tabs_w);
                        ui.add_enabled_ui(filter.is_empty(), |ui| {
                            for (k, s) in SECTIONS.iter().enumerate() {
                                let on = k == w.section && filter.is_empty();
                                let text = egui::RichText::new(t(s)).color(if on { egui::Color32::WHITE } else { ui.visuals().text_color() });
                                let b = egui::Button::new(text)
                                    .fill(if on { orange } else { egui::Color32::TRANSPARENT })
                                    .stroke(if on { egui::Stroke::NONE } else { ui.visuals().widgets.noninteractive.bg_stroke })
                                    .min_size(egui::vec2(tabs_w, 30.0));
                                if ui.add(b).clicked() {
                                    w.section = k;
                                }
                            }
                        });
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let shown_section = SECTIONS[w.section];
                    if ui.button(t("Restore defaults")).on_hover_text(t("Restore the default values of the settings shown")).clicked() {
                        let def = defaults();
                        if let Some(d) = w.draft.as_mut() {
                            for (key, section, title, help) in ROWS {
                                let visible = if filter.is_empty() {
                                    section == shown_section
                                } else {
                                    [section, title, help, t(section), t(title), t(help)].join(" ").to_lowercase().contains(&filter)
                                };
                                if visible {
                                    reset(key, d, &def);
                                }
                            }
                        }
                    }
                    ui.label(&w.note);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let changed = w.draft != w.applied;
                        if ui.button(t("OK")).clicked() {
                            ok = true;
                        }
                        if ui.add_enabled(changed, egui::Button::new(t("Apply"))).on_hover_text(t("Apply the settings without closing")).clicked() {
                            apply = true;
                        }
                        if ui.button(t("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            cancel = true;
                        }
                    });
                });
            });
        if apply || ok {
            self.settings_apply(ctx);
        }
        if !open || cancel || (ok && self.settings_win.note.is_empty()) {
            self.settings_win = SettingsWin::default();
        }
    }
}

/// A setting's editor
fn editor(ui: &mut egui::Ui, key: Key, d: &mut Draft) {
    let full = ui.available_width();
    match key {
        Key::Language => combo(ui, "s-lang", &mut d.language, &["es", "en"], &|v| if v == "en" { "English".into() } else { "Español".into() }),
        Key::UiScale => {
            let now = d.ui_scale;
            egui::ComboBox::from_id_salt("s-scale").width(full).selected_text(format!("{:.0} %", now * 100.0)).show_ui(ui, |ui| {
                for z in [0.9f32, 1.0, 1.1, 1.2, 1.35, 1.5, 1.75, 2.0] {
                    if ui.selectable_label((z - now).abs() < 1e-3, format!("{:.0} %", z * 100.0)).clicked() {
                        d.ui_scale = z;
                    }
                }
            });
        }
        Key::Inspector => {
            ui.checkbox(&mut d.inspector, "");
        }
        Key::SystemIcons => {
            ui.checkbox(&mut d.system_icons, "");
        }
        Key::SnapPx => {
            ui.add(egui::DragValue::new(&mut d.snap_px).range(2.0..=100.0).speed(0.2).suffix(" px"));
        }
        Key::GripPx => {
            ui.add(egui::DragValue::new(&mut d.grip_px).range(3.0..=30.0).speed(0.2).suffix(" px"));
        }
        Key::GlbOnSave => {
            ui.checkbox(&mut d.glb_on_save, "");
        }
        Key::Assets => {
            ui.add(egui::TextEdit::multiline(&mut d.assets).desired_rows(3).desired_width(full));
        }
        Key::Folders => {
            ui.add(egui::TextEdit::multiline(&mut d.folders).desired_rows(3).desired_width(full));
        }
        Key::Model => combo(ui, "s-model", &mut d.model, &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"], &|v| v.to_string()),
        Key::ApiKey => {
            ui.add(egui::TextEdit::singleline(&mut d.key).password(true).desired_width(full));
        }
        Key::Effort => combo(ui, "s-effort", &mut d.effort, &["low", "medium", "high", "xhigh", "max"], &|v| t(v).to_string()),
        Key::Offline => {
            ui.checkbox(&mut d.offline, "");
        }
        Key::LogLevel => combo(ui, "s-log", &mut d.log_level, &["debug", "info", "warning", "error"], &|v| t(v).to_string()),
        Key::Issues => {
            ui.add(egui::TextEdit::singleline(&mut d.issues).hint_text("https://github.com/user/sumi/issues/new").desired_width(full));
        }
    }
}

/// A setting back to its default
fn reset(key: Key, d: &mut Draft, def: &Draft) {
    match key {
        Key::Language => d.language = def.language.clone(),
        Key::UiScale => d.ui_scale = def.ui_scale,
        Key::Inspector => d.inspector = def.inspector,
        Key::SystemIcons => d.system_icons = def.system_icons,
        Key::SnapPx => d.snap_px = def.snap_px,
        Key::GripPx => d.grip_px = def.grip_px,
        Key::GlbOnSave => d.glb_on_save = def.glb_on_save,
        // the libraries are the user's: not forgotten by a reset
        Key::Assets | Key::Folders => {}
        Key::Model => d.model = def.model.clone(),
        Key::ApiKey => {}
        Key::Effort => d.effort = def.effort.clone(),
        Key::Offline => d.offline = def.offline,
        Key::LogLevel => d.log_level = def.log_level.clone(),
        Key::Issues => d.issues = def.issues.clone(),
    }
}
