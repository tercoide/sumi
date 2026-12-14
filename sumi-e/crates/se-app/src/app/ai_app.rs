//! The assistant's tools for what belongs to the window: tabs and views, the Models (each with its own Undo), files,
//! import and export, rendering, playing the scene and Poly Haven. The design's own tools are in `ai_tools` and
//! `ai_design`. Not given to the assistant: its own key and settings, and "Report a problem" (it sends to outside).

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde_json::{json, Value};

use super::*;
use crate::ai_design::Env;
use crate::ai_tools::ToolSpec;

pub const TOOLS: &[ToolSpec] = &[
    ("set_view", "Show a tab and set how it is seen.", "tab:s:Models, Scenes, Renders, Textures, Materials, Assets, Environment, Sounds or Sprites;view:s:top, front, back, left, right, iso or fit;mode:s:wireframe, color, material or texture;parallel:b;grid:b;ortho:b;orbit:b;dyn:b;dxy:b;snaps:a:Of end, mid, center, nearest, intersection, perpendicular, quadrant, tangent, node", ""),
    ("set_model", "Create, rename, delete or make current a Model. Entities are added to the current one.", "name:s;create:b;rename:s;delete:b;current:b", "name"),
    ("isolate", "Edit some entities alone, in their own view, or close it keeping or discarding what was done.", "ids:ids:To isolate, default the selection;close:s:save or discard", ""),
    ("save_design", "Save the design.", "file:s:Full path of a .sumi-proj, default the design's own", ""),
    ("open_design", "Open a design, or with new a new one from the starter project.", "file:s;new:b", ""),
    ("import_file", "Bring a glb, gltf, obj or stl in as a new Model, or also put it in the current scene.", "file:s;into_scene:b", "file"),
    ("export_stl", "Write the closed solids for 3D printing.", "file:s:The .stl;ids:ids:Default, the selection or everything;all:b;scale:s:As 20 or 1:20;flip:b;overlap:n:mm per side;min_size:n:mm", "file"),
    ("render_scene", "Ray trace a scene to a .png, or a sequence into a folder. It runs on in the background.", "file:s:A .png, a still;folder:s:For a sequence;sequence:s:cameras, path or turntable;frames:i;camera:s:A saved camera, default the scene's view;samples:i:Default 64;resolution:s:As 1920x1080", ""),
    ("play", "The scene's clock (people walking) and the sounds.", "play:b:Run or pause the clock;time:n:Seconds;listen:b:The scene's sounds are heard;sound:s:Play one sound of the design;stop_sound:b", ""),
    ("search_polyhaven", "Search Poly Haven's free models (CC0) on the internet.", "query:s;limit:i", "query"),
    ("download_polyhaven", "Download one into the asset library. It runs on in the background.", "asset:s:Its id or name;resolution:s:1k, 2k, 4k or 8k, default 1k", "asset"),
    ("set_preference", "A setting of the program.", "name:s:snap_pixels, asset_folders, texture_folders, issues_url or log_level;value:s:Folders one per line", "name,value"),
];

const SNAPS: [(&str, u16); 9] = [
    ("end", snaps::END),
    ("mid", snaps::MID),
    ("center", snaps::CENTER),
    ("nearest", snaps::NEAREST),
    ("intersection", snaps::INTERSECTION),
    ("perpendicular", snaps::PERPENDICULAR),
    ("quadrant", snaps::QUADRANT),
    ("tangent", snaps::TANGENT),
    ("node", snaps::NODE),
];

pub fn is_app_tool(tool: &str) -> bool {
    TOOLS.iter().any(|t| t.0 == tool)
}

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// A full path ending in one of `ext`.
fn file_of(input: &Value, key: &str, ext: &[&str]) -> Result<PathBuf, String> {
    let p = PathBuf::from(text(input, key).ok_or_else(|| format!("{key} is missing"))?);
    if !p.is_absolute() {
        return Err(format!("{key} must be a full path"));
    }
    if !p.extension().is_some_and(|e| ext.iter().any(|x| e.eq_ignore_ascii_case(x))) {
        return Err(format!("{key} must end in .{}", ext.join(" or .")));
    }
    Ok(p)
}

fn done(message: impl Into<String>) -> Result<Value, String> {
    Ok(json!({"ok": true, "message": message.into()}))
}

impl App {
    /// Where the libraries are, for the tools.
    pub(crate) fn ai_env(&self) -> Env {
        let mut at = places();
        at.assets = self.asset_folders();
        Env { places: at, project_dir: self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf), library: Self::library() }
    }

    pub(crate) fn ai_scene(&mut self) -> &mut usize {
        &mut self.scenes.scene
    }

    /// What the window adds to the request's context.
    pub(crate) fn ai_window_context(&self, j: &mut Value) {
        j["file"] = json!(self.path);
        j["tab"] = json!(TABS.iter().find(|t| t.0 == self.tab).map(|t| t.1));
        j["current_scene"] = json!(self.design.as_ref().and_then(|d| d.scenes.scenes.get(self.scenes.scene)).map(|s| &s.name));
        j["isolated"] = json!(self.isolation.is_some());
    }

    /// After a script: what the tools changed is read and drawn again.
    pub(crate) fn ai_refresh(&mut self) {
        if let Some(d) = &mut self.design {
            self.textures.find(&d.project, self.path.as_deref().and_then(Path::parent));
            d.rebuild = true;
        }
        self.scenes.dirty = true;
        self.sounds.people = None;
        self.assets_tab.stale();
        self.marks_dirty = true;
    }

    /// What the user must allow before a step of these runs.
    pub(crate) fn ai_app_question(&self, tool: &str, input: &Value) -> Option<String> {
        let over = |p: &str| Path::new(p).exists() && self.path.as_deref() != Some(Path::new(p));
        match tool {
            "set_model" if input["delete"] == json!(true) => Some(format!("The assistant wants to delete the Model {}. Allow it?", text(input, "name").unwrap_or(""))),
            "save_design" => text(input, "file").filter(|f| over(f)).map(|f| format!("The assistant wants to write over {f}. Allow it?")),
            "export_stl" | "render_scene" => text(input, "file").filter(|f| over(f)).map(|f| format!("The assistant wants to write over {f}. Allow it?")).or_else(|| {
                text(input, "folder").filter(|f| Path::new(f).read_dir().is_ok_and(|mut d| d.next().is_some())).map(|f| format!("The assistant wants to write images into {f}, which is not empty. Allow it?"))
            }),
            "open_design" if self.design.as_ref().is_some_and(|d| d.dirty) => Some("The assistant wants to open another design, and this one has changes that are not saved. Allow it?".into()),
            "download_polyhaven" => Some(format!("The assistant wants to download {} from Poly Haven into your library. Allow it?", text(input, "asset").unwrap_or("a model"))),
            "set_preference" => Some(format!("The assistant wants to set {} to {}. Allow it?", text(input, "name").unwrap_or(""), input["value"])),
            _ => None,
        }
    }

    pub(crate) fn ai_app_tool(&mut self, ctx: &egui::Context, tool: &str, input: &Value) -> Value {
        self.ai_app_run(ctx, tool, input).unwrap_or_else(|e| json!({"ok": false, "error": e}))
    }

    /// The items of the Models tab (the scene's are in their place after a render or the Scenes tab).
    fn ai_model_items(&mut self) {
        if self.items_are_scene {
            self.build();
        }
    }

    fn ai_app_run(&mut self, ctx: &egui::Context, tool: &str, input: &Value) -> Result<Value, String> {
        match tool {
            "set_view" => self.ai_set_view(input),
            "set_model" => self.ai_set_model(input),
            "isolate" => self.ai_isolate(input),
            "save_design" => {
                let file = match text(input, "file") {
                    Some(_) => file_of(input, "file", &["sumi-proj"])?,
                    None => self.path.clone().filter(|_| !self.template).ok_or("This design has no file yet: give one")?,
                };
                self.save_as(&file);
                if self.design.as_ref().is_some_and(|d| d.dirty) {
                    return Err(self.status.clone());
                }
                done(self.status.clone())
            }
            "open_design" => {
                if input["new"] == json!(true) {
                    let base = base_project().ok_or("There is no starter project")?;
                    self.open(&base);
                    self.path = None;
                    self.set_template();
                } else {
                    let file = file_of(input, "file", &["sumi-proj"])?;
                    self.open(&file);
                    if self.path.as_deref() != Some(&file) {
                        return Err(self.status.clone());
                    }
                }
                self.model_history.clear();
                self.isolation = None;
                self.scenes.scene = 0;
                done("Opened")
            }
            "import_file" => {
                let file = file_of(input, "file", &se_core::asset_lib::EXTENSIONS)?;
                let d = self.design.as_mut().ok_or("No design open")?;
                let (_, id) = d.import_model(&file)?;
                if input["into_scene"] == json!(true) {
                    if let Some(sc) = d.scenes.scenes.get_mut(self.scenes.scene) {
                        sc.placements.push(se_core::scene::Placement { model: id, ..Default::default() });
                    }
                }
                let name = d.project.models.last().map(|m| m.name.clone()).unwrap_or_default();
                d.dirty = true;
                done(format!("Model {name}"))
            }
            "export_stl" => self.ai_export_stl(input),
            "render_scene" => self.ai_render(input),
            "play" => {
                if let Some(b) = input["play"].as_bool() {
                    self.scenes.playing = b;
                }
                if let Some(t) = input["time"].as_f64() {
                    self.scenes.clock = t.max(0.0);
                }
                if let Some(b) = input["listen"].as_bool() {
                    self.scenes.listening = b;
                }
                if input["stop_sound"] == json!(true) {
                    self.audio.stop_clip();
                }
                if let Some(name) = text(input, "sound") {
                    let d = self.design.as_ref().ok_or("No design open")?;
                    let clip = d.scenes.sounds.iter().find(|s| s.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("No sound {name}"))?;
                    self.audio.play_clip(clip, &d.scenes.sound_mix, self.path.as_deref().and_then(Path::parent))?;
                }
                done("Done")
            }
            "search_polyhaven" => {
                let q = text(input, "query").unwrap_or("").to_lowercase();
                let cache = config_dir().ok_or("No configuration folder")?;
                let list = crate::polyhaven::load_index(&cache)?;
                let limit = input["limit"].as_u64().unwrap_or(15).min(60) as usize;
                let found: Vec<Value> = list
                    .iter()
                    .filter(|m| format!("{} {} {}", m.name, m.category, m.tags.join(" ")).to_lowercase().contains(&q))
                    .take(limit)
                    .map(|m| json!({"id": m.id, "name": m.name, "category": m.category, "triangles": m.triangles}))
                    .collect();
                Ok(json!({"ok": true, "assets": found}))
            }
            "download_polyhaven" => {
                let key = text(input, "asset").ok_or("asset is missing")?;
                let res = text(input, "resolution").unwrap_or("1k").to_lowercase();
                if !["1k", "2k", "4k", "8k"].contains(&res.as_str()) {
                    return Err("resolution is 1k, 2k, 4k or 8k".into());
                }
                let cache = config_dir().ok_or("No configuration folder")?;
                let list = crate::polyhaven::load_index(&cache)?;
                let m = list.into_iter().find(|m| m.id.eq_ignore_ascii_case(key) || m.name.eq_ignore_ascii_case(key)).ok_or_else(|| format!("Poly Haven has no {key}: see search_polyhaven"))?;
                let dir = self.asset_folders().into_iter().next().ok_or("There is no asset folder")?;
                let name = m.name.clone();
                self.assets_tab.download(m, res, dir, ctx)?;
                done(format!("Downloading {name}: it shows in the library when it is done (Assets tab, Poly Haven)"))
            }
            "set_preference" => {
                let name = text(input, "name").ok_or("name is missing")?;
                let value = match &input["value"] {
                    Value::String(s) => s.clone(),
                    v => v.to_string(),
                };
                let mut p = prefs::Prefs::load();
                match name {
                    "snap_pixels" => {
                        p.snap_pixels = value.parse::<i64>().map_err(|_| "A number of pixels")?.clamp(2, 100);
                        self.snap_pixels = p.snap_pixels as f64;
                    }
                    "asset_folders" => p.asset_folders = value,
                    "texture_folders" => p.texture_folders = value,
                    "issues_url" => p.issues_url = value,
                    "log_level" => p.log_level = prefs::LEVELS.iter().position(|l| l.eq_ignore_ascii_case(&value)).ok_or("debug, info, warning or error")?,
                    _ => return Err(format!("No setting {name}")),
                }
                p.save()?;
                done("Saved; folders and the log level take effect the next time the program starts")
            }
            _ => Err(format!("No tool {tool}")),
        }
    }

    fn ai_set_view(&mut self, input: &Value) -> Result<Value, String> {
        if let Some(tab) = text(input, "tab") {
            if !TABS.iter().any(|t| t.1.eq_ignore_ascii_case(tab)) {
                return Err(format!("No tab {tab}"));
            }
            self.tab_named(tab);
        }
        if let Some(view) = text(input, "view") {
            let view = view.to_lowercase();
            let scenes = matches!(self.tab, Tab::Scenes | Tab::Renders);
            match view.as_str() {
                "fit" if scenes => {
                    self.scenes.fit_next = true;
                    self.scenes.dirty = true;
                }
                "fit" => self.needs_fit = true,
                "top" | "front" | "back" | "left" | "right" | "iso" => {
                    if scenes {
                        if let Some(o) = self.scenes.orbit.as_mut() {
                            o.standard(&view);
                        }
                    } else {
                        self.orbit.standard(&view);
                    }
                }
                _ => return Err("view is top, front, back, left, right, iso or fit".into()),
            }
        }
        if let Some(m) = text(input, "mode") {
            self.mode = match m.to_lowercase().as_str() {
                "wireframe" => Mode::Wireframe,
                "color" => Mode::Hidden,
                "material" => Mode::Textured,
                "texture" => Mode::Shadows,
                _ => return Err("mode is wireframe, color, material or texture".into()),
            };
        }
        for (key, v) in [("parallel", &mut self.toggles.parallel), ("ortho", &mut self.toggles.ortho), ("orbit", &mut self.toggles.orbit), ("dyn", &mut self.toggles.dyn_input), ("dxy", &mut self.toggles.dxy)] {
            if let Some(b) = input[key].as_bool() {
                *v = b;
            }
        }
        if let Some(b) = input["grid"].as_bool() {
            self.toggles.no_grid = !b;
        }
        if let Some(on) = input["snaps"].as_array() {
            self.snaps = SNAPS.iter().filter(|(n, _)| on.iter().any(|x| x.as_str().is_some_and(|x| x.eq_ignore_ascii_case(n)))).fold(0, |a, (_, bit)| a | bit);
        }
        self.vp = self.view_proj();
        done("View set")
    }

    fn ai_set_model(&mut self, input: &Value) -> Result<Value, String> {
        if self.isolation.is_some() {
            return Err("Close the isolated view first".into());
        }
        let name = text(input, "name").ok_or("name is missing")?.to_string();
        let d = self.design.as_mut().ok_or("No design open")?;
        let found = d.model_tabs().into_iter().find(|&i| d.project.models[i].name.eq_ignore_ascii_case(&name));
        let i = match found {
            Some(i) => i,
            None if input["create"] == json!(true) => {
                let before = d.model_index().unwrap_or(0);
                let i = d.add_model();
                d.rename_model(i, &name);
                // shown by `show_model`, which keeps the Undo of the one left
                d.select_model(before);
                self.show_model(i);
                return done(format!("Model {name}"));
            }
            None => return Err(format!("No Model {name}: use create")),
        };
        if input["delete"] == json!(true) {
            let current = d.model_index();
            if current == Some(i) {
                let other = d.model_tabs().into_iter().find(|&k| k != i).ok_or("A design keeps at least one Model")?;
                self.show_model(other);
            }
            let d = self.design.as_mut().ok_or("No design open")?;
            d.delete_model(i)?;
            return done(format!("Model {name} deleted"));
        }
        if let Some(n) = text(input, "rename") {
            d.rename_model(i, n);
        }
        if input["current"] == json!(true) {
            self.show_model(i);
        }
        done(format!("Model {name}"))
    }

    fn ai_isolate(&mut self, input: &Value) -> Result<Value, String> {
        if let Some(close) = text(input, "close") {
            if self.isolation.is_none() {
                return Err("Nothing is isolated".into());
            }
            let keep = match close {
                "save" => true,
                "discard" => false,
                _ => return Err("close is save or discard".into()),
            };
            self.close_isolation(keep);
            return done("Closed");
        }
        let d = self.design.as_ref().ok_or("No design open")?;
        if self.isolation.is_some() {
            return Err("Something is isolated already".into());
        }
        let ids: Vec<usize> = input["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|id| d.entities().iter().position(|e| e.id.eq_ignore_ascii_case(id))).collect();
        if !ids.is_empty() {
            self.editor.selection = ids;
        }
        let iso = se_core::isolation::Isolation::open(d, &self.editor.selection, &self.editor.history)?;
        self.editor.floor = iso.mark;
        self.isolation = Some(iso);
        self.build();
        self.needs_fit = true;
        done("Isolated")
    }

    fn ai_export_stl(&mut self, input: &Value) -> Result<Value, String> {
        let file = file_of(input, "file", &["stl"])?;
        self.ai_model_items();
        let d = self.design.as_ref().ok_or("No design open")?;
        let mut only: std::collections::HashSet<usize> = input["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|id| d.entities().iter().position(|e| e.id.eq_ignore_ascii_case(id))).collect();
        if only.is_empty() && input["all"] != json!(true) {
            only = self.editor.selection.iter().copied().collect();
        }
        let scale = se_core::stl::parse_scale(text(input, "scale").unwrap_or("1"));
        let (bytes, r) = se_core::stl::export(&self.stl_pieces(&only), scale, input["flip"] == json!(true), input["overlap"].as_f64().unwrap_or(0.05), input["min_size"].as_f64().unwrap_or(0.8))?;
        std::fs::write(&file, bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(json!({"ok": true, "message": format!("{} pieces, {} x {} x {} mm in {}", r.pieces, r.size[0], r.size[1], r.size[2], file.display()), "not_closed": r.open, "thin": r.thin, "without_triangles": r.skipped}))
    }

    fn ai_render(&mut self, input: &Value) -> Result<Value, String> {
        if self.renders.batch.as_ref().is_some_and(|(d, total)| d.load(Ordering::Relaxed) < *total as u32) {
            return Err("A render is running".into());
        }
        let sequence = text(input, "sequence");
        let (file, dir) = match sequence {
            Some(_) => {
                let dir = PathBuf::from(text(input, "folder").ok_or("folder is missing")?);
                if !dir.is_absolute() {
                    return Err("folder must be a full path".into());
                }
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                (None, dir)
            }
            None => (Some(file_of(input, "file", &["png"])?), PathBuf::new()),
        };
        let size = match text(input, "resolution") {
            Some(r) => r.split_once(['x', 'X']).and_then(|(w, h)| Some((w.trim().parse::<usize>().ok()?, h.trim().parse::<usize>().ok()?))).ok_or("resolution is as 1920x1080")?,
            None => (1280, 720),
        };
        let size = (size.0.clamp(64, 4096), size.1.clamp(64, 4096));
        let d = self.design.as_ref().ok_or("No design open")?;
        let sc = d.scenes.scenes.get(self.scenes.scene).ok_or("The design has no scenes")?;
        let camera = match text(input, "camera") {
            Some(n) => 1 + sc.cameras.iter().position(|c| c.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("No camera {n}"))?,
            None => 0,
        };
        let frames = input["frames"].as_u64().unwrap_or(match sequence {
            Some("path") => 120,
            _ => 72,
        });
        let samples = input["samples"].as_u64().unwrap_or(64).clamp(1, 1024) as u32;
        let message = self.render_to_files(camera, sequence, frames.clamp(2, 1800) as usize, samples, size, file, dir)?;
        // back to what the tab on view draws
        if !matches!(self.tab, Tab::Scenes | Tab::Renders | Tab::Environment) {
            self.ai_model_items();
        }
        done(message)
    }
}
