//! What the assistant does with the window itself, beyond the design's commands (`cmd.rs`): the files, the
//! selection, the parts' visibility and locks, the Models, the issues, the Assets, the wall editor, the iron
//! profiles, the materials' library and the preferences; and which of its steps the user is asked about first.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use glam::DVec3;
use serde_json::{json, Value};
use sumi_i18n::{t, tf};

use super::{config_dir, shell, App, View};
use crate::ai_tools::ToolSpec;
use crate::doc::Doc;
use crate::tools::Tool;

/// The window's tools
pub const TOOLS: &[ToolSpec] = &[
    (
        "select_entities",
        "Change what the user has selected: by ids or by filters (types, levels, rooms, parts, where, as in special_view). mode set (default) replaces it, add and remove change it, clear empties it. Locked parts can't be selected. Tools without ids work on the selection.",
        "ids:ids;types:ids;levels:ids;rooms:ids;parts:ids;where:o:Data field -> value or values;mode:s:set, add, remove or clear",
        "",
    ),
    ("list_parts", "The parts (Structure, Electrical/Conduits, Plumbing/Water, the layers...) of each storey, with whether each is visible and locked (the Parts panel).", "", ""),
    (
        "set_parts",
        "Show, hide, lock or unlock parts (the Parts panel): parts are part or layer names, or a whole discipline such as Electrical; without levels, on every storey. A locked part is drawn but can't be selected or changed. isolate: true hides every other part; show_all: true shows everything again.",
        "parts:ids;levels:ids:Level names, none = what is on no storey;visible:b;locked:b;isolate:b;show_all:b",
        "",
    ),
    ("set_model", "The design's Models (one is drawn and edited at a time): list them, switch to one by name, or add a new empty one (and switch to it).", "action:s:list, switch or new;name:s", "action"),
    (
        "show_panel",
        "Open a tab of the window so the user sees it: a main tab (Models, Building, Terrain, Materials, Sections, Iron profiles, Walls, Slabs, Rooms, Electrical, Low currents, Plumbing, HVAC, Wiring, Quantities, Issues) and/or the right side's Props, Layer or Parts.",
        "tab:s;side:s:Props, Layer or Parts",
        "",
    ),
    ("new_design", "Start an empty design. The user is asked first if there are unsaved changes.", "", ""),
    ("open_design", "Open a .designer-proj project, or import an .ifc file as a new one. The user is asked first if there are unsaved changes.", "path:s:Absolute path", "path"),
    ("save_design", "Save the project; with path, Save as (the .designer-proj extension is added). A project never saved needs path.", "path:s:Absolute path", ""),
    (
        "export_file",
        "Export the design: glb (what sumi-e renders, written next to the saved project; no path), ifc4 or ifc4x3 (Revit, ArchiCAD...), bcf (the issues with a picture of each, for other BIM tools; closed: true includes the closed ones).",
        "format:s:glb, ifc4, ifc4x3 or bcf;path:s:Absolute path (not for glb);closed:b",
        "format",
    ),
    ("edit_issue", "Close an issue (done or accepted: the check won't open it again), open it again, or add a comment to it. index is the one issues list gives.", "index:i;status:s:Open or Closed;comment:s", "index"),
    ("list_profiles", "The standard iron profiles of a family with their sizes in mm (the Iron profiles tab). Without family, the families.", "family:s", ""),
    ("add_profile_section", "Add a standard iron profile to the design's sections (then set_section or set_properties can use it).", "profile:s:e.g. IPN200 or RHS 100x50x3, as list_profiles names it", "profile"),
    ("list_assets", "The design's Assets (furniture, equipment, any mesh or block placed many times) with their anchors, and how many of each are placed.", "", ""),
    ("import_asset", "Add a .glb, .gltf, .obj or .stl file as an Asset of the design.", "path:s:Absolute path", "path"),
    (
        "place_asset",
        "Place an Asset at a point. host: the id of the wall, slab or other element it sits on (its anchor then goes against that face, turned by the face's direction); without host it stands free at the point. anchor: one of the Asset's (its default otherwise).",
        "asset:s:Its name;at:p;host:s;anchor:s;scale:n;rotation:n:Degrees;mirror:b",
        "asset,at",
    ),
    (
        "edit_wall",
        "The wall editor on one wall: its core, kind, material, thickness, the coats of each side (layers_a, layers_b, from the core outward), which side is exterior, and its openings (the whole list, replacing the ones it has). Changing the construction makes a new wall type for this wall unless all_of_type is true.",
        "id:s;core:s:Core type name, empty = none;kind:s;material:s;thickness:n;layers_a:ids;layers_b:ids;exterior:s:A, B or interior;openings:a:[{type, at, sill}] at = metres from the wall's start;all_of_type:b",
        "id",
    ),
    ("library", "The user's library of materials, coats and finishes, shared with sumi-e: save one of the design to it (action save) or take one out of it (action delete). The user is asked first.", "action:s:save or delete;kind:s:material, coat or finish;name:s", "action,kind,name"),
    ("copy_to_clipboard", "Put the entities of ids (or the selection) on the clipboard, to paste in this or another sumi program.", "ids:ids", ""),
    (
        "set_preference",
        "Change a preference of the program: language (es, en), ui_scale (0.7 to 2.5), inspector (hover inspector), system_icons, glb_on_save, snap_px, grip_px, grid_snap, ortho, snaps (the list of object snaps turned on), ghost_opacity (0.005 to 0.3), log_level (error, warning, info, debug), asset_folders, texture_folders (lists of folders). The user is asked first. The assistant's own settings and API key are the user's to set.",
        "name:s;value:s:A string, number, boolean or list, as the preference takes",
        "name,value",
    ),
];

pub fn is_window_tool(name: &str) -> bool {
    TOOLS.iter().any(|t| t.0 == name)
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

fn names(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn own_path(p: &str) -> PathBuf {
    let p = PathBuf::from(p);
    if sumi_file::io::is_own_file(&p) {
        p
    } else {
        let mut s = p.into_os_string();
        s.push(format!(".{}", sumi_file::FILE_EXTENSION.trim_start_matches('.')));
        PathBuf::from(s)
    }
}

/// The file export_file writes, with its extension
fn export_path(format: &str, path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    if p.extension().is_some() {
        p
    } else {
        p.with_extension(if format == "bcf" { "bcfzip" } else { "ifc" })
    }
}

impl App {
    /// What a script asks the user before any of its steps runs. A step is asked about as the script will find
    /// things then: what it selects itself is not yet selected, and what it changes is not yet unsaved
    pub(super) fn ai_questions(&self, script: &Value) -> Vec<String> {
        let (mut selects, mut before) = (false, false);
        let mut out = Vec::new();
        for s in script["steps"].as_array().into_iter().flatten() {
            let tool = s["tool"].as_str().unwrap_or("");
            let input = &s["input"];
            let q = match tool {
                "delete_entities" if selects && input.get("ids").is_none() && input["all"] != json!(true) => Some(tf("The assistant wants to {0}. Allow it?", &[&t("delete what it selects")])),
                "new_design" | "open_design" if before => Some(tf("The assistant wants to {0}. Allow it?", &[&t("close this design, losing its unsaved changes")])),
                _ => self.ai_question(tool, input),
            };
            out.extend(q);
            selects |= tool == "select_entities";
            before = true;
        }
        out
    }

    /// What to ask the user before this step runs, if it throws away or overwrites something
    pub(super) fn ai_question(&self, tool: &str, input: &Value) -> Option<String> {
        let dirty = self.doc.as_ref().is_some_and(|d| d.dirty);
        let current = self.doc.as_ref().and_then(|d| d.path.clone());
        let over = |p: &Path| p.exists() && current.as_deref() != Some(p);
        let ask = |what: String| Some(tf("The assistant wants to {0}. Allow it?", &[&what]));
        let name = input["name"].as_str().or_else(|| input["id"].as_str()).unwrap_or("?");
        match tool {
            "delete_entities" => {
                let n = input["ids"].as_array().map(Vec::len).unwrap_or(if input["all"] == json!(true) {
                    self.doc.as_ref().map(|d| d.entities().len()).unwrap_or(0)
                } else {
                    self.selection.len()
                });
                ask(tf("delete {0} element(s)", &[&n]))
            }
            // the tables are not in the Undo
            _ if input["delete"] == json!(true) => ask(tf("delete {0}", &[&format!("{name} ({})", tool.trim_start_matches("set_"))])),
            "set_floor" if input["explode"] == json!(true) => ask(tf("separate the storeys of floor {0}", &[&name])),
            "new_design" | "open_design" if dirty => ask(t("close this design, losing its unsaved changes").to_string()),
            "save_design" => input["path"].as_str().map(own_path).filter(|p| over(p)).and_then(|p| ask(tf("write over {0}", &[&p.display()]))),
            "export_file" => input["path"].as_str().map(|p| export_path(&text(input, "format"), p)).filter(|p| p.exists()).and_then(|p| ask(tf("write over {0}", &[&p.display()]))),
            "library" => {
                let what = format!("{} {name}", text(input, "kind"));
                ask(if text(input, "action") == "delete" { tf("delete {0} from your library", &[&what]) } else { tf("save {0} to your library", &[&what]) })
            }
            "set_preference" => ask(tf("set the preference {0} to {1}", &[&name, &input["value"]])),
            _ => None,
        }
    }

    /// One of the window's tools
    pub(super) fn ai_window_tool(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        if !matches!(tool, "new_design" | "open_design" | "set_preference") && self.doc.is_none() {
            return Err("No design open".into());
        }
        match tool {
            "select_entities" => self.ai_select(input),
            "list_parts" => Ok(self.ai_list_parts()),
            "set_parts" => self.ai_set_parts(input),
            "set_model" => self.ai_set_model(input),
            "show_panel" => {
                if let Some(tab) = input["tab"].as_str() {
                    let k = shell::MAIN_TABS.iter().position(|x| x.eq_ignore_ascii_case(tab) || t(x).eq_ignore_ascii_case(tab));
                    self.main_tab = k.ok_or_else(|| format!("No tab {tab}"))?;
                }
                if let Some(side) = input["side"].as_str() {
                    let k = ["props", "layer", "parts"].iter().position(|x| x.eq_ignore_ascii_case(side));
                    self.side_tab = k.ok_or_else(|| format!("No side tab {side}"))?;
                }
                Ok(json!({"ok": true}))
            }
            "new_design" => {
                self.set_doc(Doc::new_empty());
                Ok(json!({"ok": true}))
            }
            "open_design" => {
                let path = PathBuf::from(text(input, "path"));
                if !path.is_file() {
                    return Err(format!("No file {}", path.display()));
                }
                let before = self.message.take();
                self.open(&path);
                if self.doc.as_ref().and_then(|d| d.path.as_deref()) != Some(path.as_path()) {
                    let why = self.message.take().unwrap_or_else(|| "It could not be opened".into());
                    self.message = before;
                    return Err(why);
                }
                self.message = self.message.take().or(before);
                Ok(json!({"ok": true, "entities": self.doc.as_ref().map(|d| d.entities().len()), "notes": self.message}))
            }
            "save_design" => {
                let path = match input["path"].as_str() {
                    Some(p) => own_path(p),
                    None => self.doc.as_ref().and_then(|d| d.path.clone()).filter(|p| sumi_file::io::is_own_file(p)).ok_or("Never saved: give path")?,
                };
                self.save(Some(path.clone()));
                if self.doc.as_ref().is_some_and(|d| d.dirty) {
                    return Err(self.message.take().unwrap_or_else(|| "It could not be saved".into()));
                }
                Ok(json!({"ok": true, "file": path.display().to_string()}))
            }
            "export_file" => self.ai_export(input),
            "edit_issue" => {
                let k = input["index"].as_u64().ok_or("index needed")? as usize;
                let status = match input["status"].as_str() {
                    None => None,
                    Some(s) if s.eq_ignore_ascii_case("open") => Some("Open"),
                    Some(s) if s.eq_ignore_ascii_case("closed") => Some("Closed"),
                    Some(s) => return Err(format!("status is Open or Closed, not {s}")),
                };
                let comment = input["comment"].as_str().filter(|c| !c.trim().is_empty());
                if status.is_none() && comment.is_none() {
                    return Err("Give status or comment".into());
                }
                if !self.edit_issue(k, status, comment) {
                    return Err(format!("No issue {k}"));
                }
                Ok(json!({"ok": true}))
            }
            "list_profiles" => {
                use super::profiles::{make_section, rows, FAMILIES};
                match input["family"].as_str() {
                    None => Ok(json!({"families": FAMILIES})),
                    Some(f) => {
                        let f = FAMILIES.iter().find(|x| x.eq_ignore_ascii_case(f)).ok_or_else(|| format!("No family {f}: {}", FAMILIES.join(", ")))?;
                        let list: Vec<Value> = rows(f)
                            .iter()
                            .map(|r| {
                                let s = make_section(f, r);
                                json!({"profile": s.name, "h": (s.h * 1e4).round() / 10.0, "b": (s.b * 1e4).round() / 10.0})
                            })
                            .collect();
                        Ok(json!({"profiles": list}))
                    }
                }
            }
            "add_profile_section" => {
                use super::profiles::{make_section, rows, FAMILIES};
                let want = text(input, "profile").replace(' ', "");
                let s = FAMILIES.iter().flat_map(|f| rows(f).into_iter().map(move |r| make_section(f, r))).find(|s| s.name.replace(' ', "").eq_ignore_ascii_case(&want));
                let s = s.ok_or_else(|| format!("No profile {} (list_profiles names them)", text(input, "profile")))?;
                let d = self.doc.as_mut().ok_or("No design open")?;
                let name = s.name.clone();
                let had = d.project.sections.iter().any(|x| x.name == name);
                if !had {
                    d.project.sections.push(s);
                    d.dirty = true;
                }
                Ok(json!({"ok": true, "section": name, "already_there": had}))
            }
            "list_assets" => Ok(self.ai_list_assets()),
            "import_asset" => {
                let path = PathBuf::from(text(input, "path"));
                let mesh = path.extension().is_some_and(|e| ["glb", "gltf", "obj", "stl"].iter().any(|x| e.eq_ignore_ascii_case(x)));
                if !mesh || !path.is_file() {
                    return Err("path: an existing .glb, .gltf, .obj or .stl file".into());
                }
                let name = self.add_asset_path(&path).ok_or("It could not be added")?;
                Ok(json!({"ok": true, "asset": name}))
            }
            "place_asset" => self.ai_place_asset(input),
            "edit_wall" => {
                let id = text(input, "id");
                let d = self.doc.as_ref().ok_or("No design open")?;
                let i = d.entities().iter().position(|e| e.id == id).ok_or_else(|| format!("No entity {id}"))?;
                if self.entity_locked(i) {
                    return Err(format!("{id} is locked (set_parts unlocks its part)"));
                }
                self.edit_wall_data(i, input)?;
                self.mark_all();
                let e = self.doc.as_ref().and_then(|d| d.entities().get(i)).map(super::cmd::entity_json);
                Ok(json!({"ok": true, "wall": e}))
            }
            "library" => {
                let part = match text(input, "kind").as_str() {
                    "material" => 0,
                    "coat" => 1,
                    "finish" => 2,
                    k => return Err(format!("kind is material, coat or finish, not {k}")),
                };
                let remove = match text(input, "action").as_str() {
                    "save" => false,
                    "delete" => true,
                    a => return Err(format!("action is save or delete, not {a}")),
                };
                self.library_edit(part, &text(input, "name"), remove)?;
                Ok(json!({"ok": true}))
            }
            "copy_to_clipboard" => {
                if let Some(ids) = input.get("ids") {
                    self.ai_select(&json!({"ids": ids}))?;
                }
                let copied = self.copy_text().ok_or("Nothing to copy: give ids or select something")?;
                self.ai.copy = Some(copied);
                Ok(json!({"ok": true, "copied": self.selection.len()}))
            }
            "set_preference" => self.ai_preference(input),
            _ => Err(format!("unknown tool {tool}")),
        }
    }

    fn ai_select(&mut self, input: &Value) -> Result<Value, String> {
        let mode = input["mode"].as_str().unwrap_or("set");
        let found = if mode == "clear" { vec![] } else { self.ai_find(input) };
        let mut sel: BTreeSet<usize> = self.selection.iter().copied().collect();
        match mode {
            "set" | "clear" => sel = found.iter().copied().collect(),
            "add" => sel.extend(found.iter().copied()),
            "remove" => found.iter().for_each(|i| {
                sel.remove(i);
            }),
            m => return Err(format!("mode is set, add, remove or clear, not {m}")),
        }
        self.selection = sel.into_iter().collect();
        self.drop_locked_selection();
        self.selection_dirty = true;
        let d = self.doc.as_ref().ok_or("No design open")?;
        let ids: Vec<&str> = self.selection.iter().take(200).filter_map(|&i| d.entities().get(i).map(|e| e.id.as_str())).collect();
        Ok(json!({"ok": true, "selected": self.selection.len(), "ids": ids}))
    }

    fn ai_list_parts(&self) -> Value {
        let Some(d) = &self.doc else { return json!([]) };
        let list: Vec<Value> = crate::parts::present(d)
            .into_iter()
            .map(|(s, layers)| {
                let level = s.and_then(|i| d.levels.get(i)).map(|l| l.name.clone()).unwrap_or_else(|| "none".into());
                let parts: Vec<Value> = layers.iter().map(|l| json!({"part": l, "visible": !self.vis.is_off(s, l), "locked": self.vis.is_locked(s, l)})).collect();
                json!({"level": level, "parts": parts})
            })
            .collect();
        json!({"storeys": list})
    }

    fn ai_set_parts(&mut self, input: &Value) -> Result<Value, String> {
        let d = self.doc.as_ref().ok_or("No design open")?;
        let (parts, levels) = (names(&input["parts"]), names(&input["levels"]));
        for l in &levels {
            if l != "none" && !d.levels.iter().any(|x| &x.name == l) {
                return Err(format!("Unknown level {l}"));
            }
        }
        let cells: Vec<(crate::parts::Scope, String)> = crate::parts::present(d).into_iter().flat_map(|(s, ls)| ls.into_iter().map(move |l| (s, l))).collect();
        let wanted = |l: &str| parts.iter().any(|p| l.eq_ignore_ascii_case(p) || l.to_lowercase().starts_with(&format!("{}/", p.to_lowercase())));
        let here = |s: &crate::parts::Scope| levels.is_empty() || levels.iter().any(|n| match s {
            Some(i) => d.levels.get(*i).is_some_and(|x| &x.name == n),
            None => n == "none",
        });
        let show_all = input["show_all"] == json!(true);
        let isolate = input["isolate"] == json!(true);
        let (visible, locked) = (input["visible"].as_bool(), input["locked"].as_bool());
        if !show_all {
            if parts.is_empty() {
                return Err("Give parts (list_parts names them), or show_all".into());
            }
            if let Some(p) = parts.iter().find(|p| !cells.iter().any(|(_, l)| l.eq_ignore_ascii_case(p) || l.to_lowercase().starts_with(&format!("{}/", p.to_lowercase())))) {
                return Err(format!("No part {p} (list_parts names them)"));
            }
            if visible.is_none() && locked.is_none() && !isolate {
                return Err("Give visible, locked or isolate".into());
            }
        }
        let mut changed = 0;
        for (s, l) in &cells {
            let mine = wanted(l) && here(s);
            let see = if show_all { Some(true) } else if isolate { Some(mine) } else { visible.filter(|_| mine) };
            if let Some(v) = see {
                let off = self.vis.off.entry(*s).or_default();
                changed += (if v { off.remove(l) } else { off.insert(l.clone()) }) as usize;
            }
            if let Some(v) = locked.filter(|_| mine) {
                let lock = self.vis.locked.entry(*s).or_default();
                changed += (if v { lock.insert(l.clone()) } else { lock.remove(l) }) as usize;
            }
        }
        self.scene_dirty = true;
        self.drop_locked_selection();
        if let Some(d) = &mut self.doc {
            self.vis.store(d);
        }
        Ok(json!({"ok": true, "changed": changed}))
    }

    fn ai_set_model(&mut self, input: &Value) -> Result<Value, String> {
        let name = text(input, "name");
        match text(input, "action").as_str() {
            "list" => {}
            "new" => self.change_model(true, None),
            "switch" => {
                let d = self.doc.as_ref().ok_or("No design open")?;
                let k = d.project.models.iter().position(|m| m.name == name && !m.is_auxiliar).ok_or_else(|| format!("No Model {name}"))?;
                if k != d.model {
                    self.change_model(false, Some(k));
                }
            }
            a => return Err(format!("action is list, switch or new, not {a}")),
        }
        let d = self.doc.as_ref().ok_or("No design open")?;
        let list: Vec<&str> = d.project.models.iter().filter(|m| !m.is_auxiliar).map(|m| m.name.as_str()).collect();
        Ok(json!({"models": list, "current": d.project.models.get(d.model).map(|m| &m.name)}))
    }

    fn ai_export(&mut self, input: &Value) -> Result<Value, String> {
        let format = text(input, "format");
        let d = self.doc.as_ref().ok_or("No design open")?;
        let path = input["path"].as_str().map(|p| export_path(&format, p));
        let before = self.message.take();
        let written = match format.as_str() {
            "glb" => {
                let p = d.path.clone().filter(|p| sumi_file::io::is_own_file(p)).ok_or("Save the project first (save_design): the .glb goes next to it")?;
                self.export_glb();
                p.with_extension("glb")
            }
            "ifc4" | "ifc4x3" => {
                let p = path.ok_or("Give path")?;
                let schema = if format == "ifc4" { sumi_ifc::export::Schema::Ifc4 } else { sumi_ifc::export::Schema::Ifc4x3 };
                self.export_ifc_to(&p, schema);
                p
            }
            "bcf" => {
                let p = path.ok_or("Give path")?;
                if super::issues::of(&d.project).is_empty() {
                    return Err("There are no issues (issues check finds them)".into());
                }
                // the pictures are of the 3D view, one issue after another
                self.set_view(View::Model);
                self.export_issues_to(p.clone(), input["closed"] == json!(true));
                p
            }
            f => return Err(format!("format is glb, ifc4, ifc4x3 or bcf, not {f}")),
        };
        if let Some(why) = self.message.take() {
            self.message = before;
            return Err(why);
        }
        self.message = before;
        let note = if format == "bcf" { "being written: each issue is shown in turn for its picture" } else { "written" };
        Ok(json!({"ok": true, "file": written.display().to_string(), "note": note}))
    }

    fn ai_list_assets(&mut self) -> Value {
        let names: Vec<String> = self.doc.as_ref().map(|d| d.project.assets.iter().map(|a| a.name.clone()).collect()).unwrap_or_default();
        let list: Vec<Value> = names
            .into_iter()
            .map(|n| {
                let anchors: Vec<String> = self.asset_anchors_of(&n).into_iter().map(|a| a.name).collect();
                let d = self.doc.as_ref();
                let placed = d.map(|d| d.entities().iter().filter(|e| e.sparam.as_ref().and_then(|v| v.first()) == Some(&n) || e.extra.get("Asset").and_then(Value::as_str) == Some(n.as_str())).count());
                json!({"asset": n, "anchors": anchors, "placed": placed})
            })
            .collect();
        json!({"assets": list})
    }

    fn ai_place_asset(&mut self, input: &Value) -> Result<Value, String> {
        let name = text(input, "asset");
        let at = input["at"].as_array().and_then(|a| Some(DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?))).ok_or("at: [x, y, z]")?;
        let d = self.doc.as_ref().ok_or("No design open")?;
        if !d.project.assets.iter().any(|a| a.name == name) {
            return Err(format!("No Asset {name} (list_assets names them; import_asset adds one)"));
        }
        let host = match input["host"].as_str().filter(|h| !h.is_empty()) {
            Some(h) => Some(d.entities().iter().position(|e| e.id == h).ok_or_else(|| format!("No entity {h}"))?),
            None => None,
        };
        let anchor = text(input, "anchor");
        if !anchor.is_empty() && !self.asset_anchors_of(&name).iter().any(|a| a.name == anchor) {
            return Err(format!("{name} has no anchor {anchor}"));
        }
        let was = self.assets_win.take_setup();
        let w = &mut self.assets_win;
        w.asset = name.clone();
        w.anchor = anchor;
        w.scale = input["scale"].as_f64().unwrap_or(1.0);
        w.rot = input["rotation"].as_f64().unwrap_or(0.0);
        w.mirror = input["mirror"] == json!(true);
        let n = self.doc.as_ref().map(|d| d.entities().len()).unwrap_or(0);
        let placed = self.asset_place_at(at, host);
        self.assets_win.put_setup(was);
        placed?;
        let d = self.doc.as_ref().ok_or("No design open")?;
        Ok(json!({"ok": true, "created": d.entities().iter().skip(n).map(|e| e.id.clone()).collect::<Vec<_>>()}))
    }

    fn ai_preference(&mut self, input: &Value) -> Result<Value, String> {
        let name = text(input, "name");
        let v = &input["value"];
        // a value may come as text
        let flag = || v.as_bool().or_else(|| v.as_str().and_then(|s| s.parse().ok())).ok_or(format!("{name} takes true or false"));
        let number = || v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).ok_or(format!("{name} takes a number"));
        let list = || -> Vec<String> {
            match v {
                Value::String(s) if s.trim_start().starts_with('[') => serde_json::from_str(s).unwrap_or_default(),
                Value::String(s) => s.lines().flat_map(|l| l.split(',')).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                _ => names(v),
            }
        };
        let in_range = |x: f64, lo: f64, hi: f64| if (lo..=hi).contains(&x) { Ok(x as f32) } else { Err(format!("{name}: {lo} to {hi}")) };
        match name.as_str() {
            "language" => {
                let l = v.as_str().filter(|l| ["es", "en"].contains(l)).ok_or("language: es or en")?;
                sumi_i18n::set(if l == "es" { sumi_i18n::Lang::Es } else { sumi_i18n::Lang::En });
                self.settings.language = l.into();
            }
            "ui_scale" => {
                self.settings.ui_scale = Some(in_range(number()?, 0.7, 2.5)?);
                // applied again at the next frame
                self.zoom_set = false;
            }
            "inspector" => {
                self.inspector = flag()?;
                self.settings.inspector = Some(self.inspector);
            }
            "system_icons" => {
                let on = flag()?;
                self.settings.system_icons = Some(on);
                sumi_ui::icons::set_system(on);
            }
            "glb_on_save" => self.settings.glb_on_save = flag()?,
            "snap_px" => self.settings.snap_px = Some(in_range(number()?, 2.0, 40.0)?),
            "grip_px" => self.settings.grip_px = Some(in_range(number()?, 4.0, 24.0)?),
            "grid_snap" => self.grid_snap = flag()?,
            "ortho" => self.ortho = flag()?,
            "snaps" => {
                let mut mask = 0;
                for n in list() {
                    let kind = crate::snaps::BUTTONS.iter().map(|b| b.0).find(|&k| crate::snaps::name(k).eq_ignore_ascii_case(&n));
                    let all: Vec<&str> = crate::snaps::BUTTONS.iter().map(|b| crate::snaps::name(b.0)).collect();
                    mask |= kind.ok_or_else(|| format!("No snap {n}: {}", all.join(", ")))?;
                }
                self.settings.snaps = Some(mask);
            }
            "ghost_opacity" => {
                self.settings.ghost_opacity = Some(in_range(number()?, super::GHOST_RANGE.0 as f64, super::GHOST_RANGE.1 as f64)?);
                self.scene_dirty = true;
            }
            // kept in the config.json shared with the Settings window
            "log_level" => {
                let l = v.as_str().filter(|l| ["error", "warning", "info", "debug"].contains(l)).ok_or("log_level: error, warning, info or debug")?;
                write_config("LogLevel", json!(l))?;
                sumi_report::log::set_level(l);
            }
            "asset_folders" | "texture_folders" => {
                let key = if name == "asset_folders" { "AssetFolders" } else { "TextureFolders" };
                write_config(key, json!(list()))?;
                return Ok(json!({"ok": true, "note": "used from the next design opened"}));
            }
            _ => return Err(format!("No preference {name}")),
        }
        self.settings.save();
        Ok(json!({"ok": true}))
    }

    /// Selects nothing that is gone and ends a tool half way, after a step changed what there is
    pub(super) fn ai_refresh(&mut self) {
        let n = self.doc.as_ref().map(|d| d.entities().len()).unwrap_or(0);
        if self.selection.iter().any(|&i| i >= n) {
            self.selection.retain(|&i| i < n);
        }
        if self.tool != Tool::Select {
            self.tool_points.clear();
        }
        self.selection_dirty = true;
    }
}

fn write_config(key: &str, value: Value) -> Result<(), String> {
    let path = config_dir().ok_or("No settings folder")?.join("config.json");
    let mut c: Value = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
    c[key] = value;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = path.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string_pretty(&c).unwrap_or_default()).and_then(|_| std::fs::rename(&part, &path)).map_err(|e| e.to_string())
}
