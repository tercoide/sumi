//! The AI companion (Gambas `fAI`, `AIClient`, `AssistantBridge`): the user asks in words, the model answers with a
//! script `{message, steps: [{tool, input}], continue}` that the program runs; with `continue` the results go back
//! for another round (at most six a request). Online it calls the API with the key of the settings (`AIApiKey`, else
//! `ANTHROPIC_API_KEY`); offline (`AIOffline`) the request is written to `<settings>/ai` (`request.json`,
//! `prompt.txt`) and the answer read from `reply.json`, as Gambas does, with `say.txt` for news meanwhile.
//! What it can do here, for now: special views (as Gambas' VIEW), the room view, a point of view anywhere, plans,
//! standard views and view modes. It changes nothing in the design.
//! Images, PDFs and text files can be attached to a request (Attach…, or dropped on the window): they go before
//! the text, with each round of that request; offline they are copied to `<settings>/ai/attachments`.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use egui::{Color32, RichText, Vec2};
use glam::DVec3;
use serde_json::{json, Value};
use sumi_file::ElementData;
use sumi_i18n::{t, tf};

use super::{config_dir, App, Focus, View};

const API_URL: &str = "https://api.anthropic.com/v1/messages";
const MAX_ROUNDS: usize = 6;
const MAX_CHAT: usize = 20;

/// The settings the assistant takes from sumi-designer's (Gambas') `config.json`.
struct AiSettings {
    model: String,
    key: String,
    effort: String,
    offline: bool,
}

fn settings() -> AiSettings {
    let j: Value = config_dir()
        .and_then(|c| std::fs::read_to_string(c.join("config.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    let s = |k: &str| j.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let key = Some(s("AIApiKey")).filter(|k| !k.is_empty()).or_else(|| std::env::var("ANTHROPIC_API_KEY").ok()).unwrap_or_default();
    AiSettings {
        model: Some(s("AIModel")).filter(|m| !m.is_empty()).unwrap_or_else(|| "claude-opus-5-5".into()),
        effort: Some(s("AIEffort")).filter(|m| !m.is_empty()).unwrap_or_else(|| "medium".into()),
        offline: j.get("AIOffline").and_then(Value::as_bool).unwrap_or(false) || key.is_empty(),
        key,
    }
}

fn offline_dir() -> Option<PathBuf> {
    config_dir().map(|c| c.join("ai"))
}

enum Waiting {
    Online(Receiver<Result<String, String>>),
    Offline,
}

#[derive(Default)]
pub struct Assistant {
    pub open: bool,
    input: String,
    /// What the window shows: (who, text)
    log: Vec<(bool, String)>,
    /// The conversation as the model reads it (`AIClient.$aChat`)
    chat: Vec<String>,
    /// This request's rounds so far (`$aRounds`)
    rounds: Vec<String>,
    /// The undo history's length when this request began: its rounds become one undo step
    undo_mark: Option<usize>,
    prompt: String,
    waiting: Option<Waiting>,
    since: Option<Instant>,
    last_poll: Option<Instant>,
    /// Files for the next request, and those of the request going on (sent with each of its rounds)
    attach: Vec<Attachment>,
    attached: Vec<Attachment>,
    note: String,
    /// The window as the user sees it, for the model: asked for (the `screenshot` step or "Send the view") and
    /// sent with the next round, which waits for it
    with_view: bool,
    shot_next: bool,
    shot_rx: Option<Receiver<std::sync::Arc<egui::ColorImage>>>,
    view: Option<Attachment>,
}

/// A file attached to a request: an image or a PDF the model sees, or a text file it reads.
#[derive(Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub path: PathBuf,
    /// image/png, image/jpeg, image/gif, image/webp, application/pdf, or text/plain
    pub media: &'static str,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

/// The extensions the assistant takes, and how it sees them.
const ATTACH_EXT: [&str; 14] = ["png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "csv", "md", "json", "xml", "dxf", "ifc", "log"];
/// The API's limits: images 5 MB, a request 32 MB (base64 makes files a third bigger).
const CLIP: &str = "actions/mail-attachment.svg";
const IMAGE_MAX: usize = 5 * 1024 * 1024;
const FILE_MAX: usize = 20 * 1024 * 1024;

impl Attachment {
    /// Reads a file to attach, or why it can't be.
    pub fn read(path: &std::path::Path) -> Result<Attachment, String> {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let media = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "pdf" => "application/pdf",
            e if ATTACH_EXT.contains(&e) => "text/plain",
            _ => return Err(tf("{0}: only images, PDFs and text files can be attached", &[&name])),
        };
        let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
        let max = if media.starts_with("image/") { IMAGE_MAX } else { FILE_MAX };
        if bytes.len() > max {
            return Err(tf("{0} is too big: up to {1} MB", &[&name, &(max / 1024 / 1024)]));
        }
        if media == "text/plain" && std::str::from_utf8(&bytes).is_err() {
            return Err(tf("{0} is not a text file", &[&name]));
        }
        Ok(Attachment { name, path: path.to_path_buf(), media, bytes: bytes.into() })
    }

    /// The content block the API takes for it.
    fn block(&self) -> Value {
        use base64::Engine;
        let b64 = || base64::engine::general_purpose::STANDARD.encode(&*self.bytes);
        match self.media {
            m if m.starts_with("image/") => json!({"type": "image", "source": {"type": "base64", "media_type": m, "data": b64()}}),
            "application/pdf" => json!({"type": "document", "title": self.name, "source": {"type": "base64", "media_type": "application/pdf", "data": b64()}}),
            _ => json!({"type": "document", "title": self.name, "source": {"type": "text", "media_type": "text/plain", "data": String::from_utf8_lossy(&self.bytes)}}),
        }
    }
}

/// What the model is told (the Rust side's counterpart of `ai-api.md`).
/// The Gambas assistant's API (copied by tools/ai-from-gambas.py)
const GAMBAS_API: &str = include_str!("../ai-api.md");

const API: &str = r#"# sumi-designer (Rust): viewing tools

- fixture_model: puts a real product model (glTF or OBJ, mid-poly) in place of a fixture kind's standard shape (all
  toilets, all splits...) or of some fixtures. The fixture stays the same element (its kind, wall, pipes, consumption,
  power); it takes the model's real size, so plans, clashes and fits use the product. The file is copied into the
  project's assets folder, so the team gets it. Without arguments it lists the models in use.

You help the user look at a building design in sumi-designer: a BIM modeler (structure, walls, floors, plumbing,
electrical, low currents, HVAC). Meters, Y up, plans seen from above with +X to the right and -Z up. This version of the
program shows things with the viewing tools below, and changes the design with the tools of the Gambas sumi-designer
that are already in this version (the API above; "In this version" lists them).

Answer ONLY with one JSON object, no other text:
{"message": "what you tell the user, short", "steps": [{"tool": "...", "input": {...}}], "continue": false}
Steps run in order. With "continue": true their results come back to you for another round (at most 6 a request);
use it when you need what a step returns. Without steps, just answer.

The design context (levels, rooms, parts, how many of each type, the view) comes with every request.

## Tools

- special_view: show a special view of anything the user asks to see, in its own View tab: the entities of ids plus
  every entity fitting all the filters given. types (WALL, COLUMN, BEAM, SLAB, CONDUIT, PIPE, ELECBOX, PLUMBFIX,
  DUCT, AIRDUCT...), levels (level names), rooms (room names), parts (part layers like Electrical/Conduits or a whole
  discipline like Electrical), where ({"kind": "light"}, {"system": ["cold", "hot"]}: the elements' data, by the
  names the context gives). ghost: true also draws everything else on the same levels see-through (the usual way to
  show an installation inside the building); ghost_opacity (0.005 to 0.3, 0.055 by default, kept for the next views)
  makes that rest fainter or stronger: "more transparent" is a lower one, such as 0.02. mode: wireframe, hidden, xray, colours, shadows (colours and the sun's
  shadows), textures, rendered (textures without edges). title: the tab's name,
  short. close: true closes it. It returns how many it shows.
- room_view: {"room": name}: the room seen from inside, the eye 1.6 m over its floor in its middle, looking at its
  farthest wall. The user walks with the wheel and the arrows and looks around by dragging.
- look_from: {"eye": [x, y, z], "at": [x, y, z]}: a point of view anywhere (y is the height: a level's elevation
  + 1.6 to stand on it), looking toward at.
- show: {"view": "3D" | a level name (its plan) | "top" | "front" | "back" | "left" | "right" | "iso", "mode": as above}.
- find: {"types", "levels", "rooms", "parts", "where"} as in special_view: returns the ids (up to 200) and how many,
  without showing them.
- screenshot: {}: a picture of the program's window as the user sees it now (the view, the panels, what is
  selected), after the other steps of this round have run (so a show or special_view before it is in the picture).
  It comes with your next round: use continue: true. Use it when the user says "look", "this", "what I'm seeing", or
  to check what a change looks like.
- issues: {"action": "check" | "list" | "open", "index": n, "status": "open" | "closed" | "all", "level": name}.
  Missing voids: installations (pipes, HVAC lines, air ducts, shafts) crossing concrete with no void in the model,
  kept as BCF issues. check runs the check again and says how many; list returns them (index, status, priority,
  title, storey, void in mm); open shows one where it is (its elements selected, the rest see-through, the eye on
  it). Use it for "where are the missing holes", "show me the next issue on Level 2".
- connect_pipe: {"from": id, "to": id, "system": "cold" | "hot" | "drain", "diameter": mm}: one pipe between two
  fixtures (PLUMBFIX) or ducts (DUCT). The program finds its path: inside the walls from a fixture to a duct of its
  storey (hanging under the slab if there is no way through the walls), by the distribution at the top from the roof
  tank, straight for the rest. Leave diameter out for the usual one. Returns the pipe, the way it went and its length.
- connect_plumbing: {}: every pipe the plumbing still needs for the system chosen (drains and water of every fixture,
  the tank, cistern and pump, heaters, the drains on the ground to the chambers and the outlet). Returns what it laid
  and what it skipped, with the reasons.
"#;

fn tool_schemas() -> Value {
    let list = |d: &str| json!({"type": "array", "items": {"type": "string"}, "description": d});
    let filters = json!({
        "ids": list("Entities to show."),
        "types": list("Entity types."),
        "levels": list("Level names."),
        "rooms": list("Room names."),
        "parts": list("Part layers or whole disciplines."),
        "where": {"type": "object", "description": "Data field -> value or list of values."}
    });
    let mut sv = filters.clone();
    sv["ghost"] = json!({"type": "boolean"});
    sv["ghost_opacity"] = json!({"type": "number", "description": "Opacity of the see-through rest, 0.005 to 0.3 (0.055 by default); kept for the next views"});
    sv["mode"] = json!({"type": "string", "enum": ["wireframe", "hidden", "xray", "colours", "shadows", "textures", "rendered"]});
    sv["title"] = json!({"type": "string"});
    sv["close"] = json!({"type": "boolean"});
    json!([
        {"name": "special_view", "input_schema": {"type": "object", "properties": sv}},
        {"name": "room_view", "input_schema": {"type": "object", "properties": {"room": {"type": "string"}}, "required": ["room"]}},
        {"name": "look_from", "input_schema": {"type": "object", "properties": {"eye": {"type": "array", "items": {"type": "number"}}, "at": {"type": "array", "items": {"type": "number"}}}, "required": ["eye"]}},
        {"name": "show", "input_schema": {"type": "object", "properties": {"view": {"type": "string"}, "mode": {"type": "string"}}}},
        {"name": "find", "input_schema": {"type": "object", "properties": filters}},
        {"name": "connect_pipe", "input_schema": {"type": "object", "properties": {
            "from": {"type": "string"}, "to": {"type": "string"},
            "system": {"type": "string", "enum": ["cold", "hot", "drain"]},
            "diameter": {"type": "number"}
        }, "required": ["from", "to"]}},
        {"name": "connect_plumbing", "input_schema": {"type": "object", "properties": {}}},
        {"name": "fixture_model", "input_schema": {"type": "object", "properties": {
            "kind": {"type": "string", "description": "A fixture or HVAC kind (toilet, basin, split...): every one of that kind."},
            "ids": {"type": "array", "items": {"type": "string"}, "description": "Or these fixtures only."},
            "file": {"type": "string", "description": "A .glb, .gltf or .obj path; none = the standard shape; kind (with ids) = back to their kind's model."},
            "scale": {"type": "number", "description": "For files not in meters (0.001 for mm)."}
        }}},
        {"name": "screenshot", "input_schema": {"type": "object", "properties": {}}},
        {"name": "issues", "input_schema": {"type": "object", "properties": {
            "action": {"type": "string", "enum": ["check", "list", "open"]},
            "index": {"type": "integer"},
            "status": {"type": "string", "enum": ["open", "closed", "all"]},
            "level": {"type": "string"}
        }, "required": ["action"]}}
    ])
}

impl App {
    fn system_prompt(&self) -> String {
        // the Gambas assistant's API (the design tools), then this version's viewing tools and which design tools it has
        let mut s = GAMBAS_API.to_string();
        s.push_str("\n\n");
        s.push_str(API);
        let have: Vec<&str> = crate::ai_tools::TOOLS.iter().filter(|t| super::cmd::LIST.iter().any(|c| c.0 == t.1)).map(|t| t.0).collect();
        let not: Vec<&str> = crate::ai_tools::TOOLS.iter().filter(|t| !super::cmd::LIST.iter().any(|c| c.0 == t.1) && !matches!(t.0, "special_view" | "trace_network")).map(|t| t.0).collect();
        // each element type's named properties (what add_entities' props and set_properties take: Gambas' PropsHelp)
        s.push_str("\n\n## Named properties of each element type (props)\n");
        let mut last = "";
        for r in crate::props_table::PROPS {
            if r.0 != last {
                s.push_str(&format!("\n{}:\n", r.0));
                last = r.0;
            }
            s.push_str(&format!("- {}{} ({}{}): {}\n", r.1, if r.6 { " [read only]" } else { "" }, r.2, if r.4.is_empty() { String::new() } else { format!(", default {}", r.4) }, r.5));
        }
        s.push_str(&format!(
            "\n\n## In this version\n\nDesign tools that work here: {}. Not yet in this version (say so if the user needs them): {}.\n",
            have.join(", "),
            not.join(", ")
        ));
        if sumi_i18n::get() == sumi_i18n::Lang::Es {
            s.push_str("\n\n## Language\n\nThe user works in Spanish, as spoken in Argentina: write your `message` in Argentine Spanish. Tool names, entity types and data names stay as this document gives them.");
        }
        s.push_str("\n\n## Tool schemas\n\n");
        s.push_str(&tool_schemas().to_string());
        s
    }

    /// What the model knows of the design (`AssistantBridge.ContextJson`, for viewing).
    fn context_json(&self) -> Value {
        let Some(d) = &self.doc else { return json!({"open": false}) };
        let mut types: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut parts: std::collections::BTreeMap<&str, usize> = Default::default();
        for it in &d.items {
            *types.entry(it.gender.as_str()).or_default() += 1;
            *parts.entry(it.layer.as_str()).or_default() += 1;
        }
        let (lo, hi) = d.bounds(|i| !i.is_2d).unwrap_or((DVec3::ZERO, DVec3::ZERO));
        let view = match (self.view, &self.walk) {
            (View::Plan(l), _) => json!({"plan": d.levels.get(l).map(|x| x.name.clone())}),
            (View::Model, Some((w, room))) => json!({"inside": room, "eye": [w.eye.x, w.eye.y, w.eye.z]}),
            (View::Model, None) => json!("3D"),
        };
        json!({
            "file": d.path.as_ref().map(|p| p.display().to_string()),
            "levels": d.levels.iter().map(|l| json!({"name": l.name, "elevation": l.elevation})).collect::<Vec<_>>(),
            "rooms": d.project.rooms.iter().map(|r| json!({"name": r.name, "use": r.usage, "apartment": r.area})).collect::<Vec<_>>(),
            "types": types,
            "parts": parts,
            "bounds": {"min": [lo.x, lo.y, lo.z], "max": [hi.x, hi.y, hi.z]},
            "view": view,
            "special_view": self.focus.as_ref().map(|f| f.title.clone()),
            "selection": self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect::<Vec<_>>(),
            "data_names": "ELECBOX: kind (outlet, switch, light, junction, secondary, main, meter, storey...), system (power, alarm, fire, cctv, data, intercom, tv, audio, access, automation, low), area, label; CONDUIT: system, tube, diameter, from_id, to_id; PIPE: system (cold, hot, drain), diameter; PLUMBFIX: kind (toilet, basin, shower, sink, heater, tank..., or HVAC units split, condenser...); WALL: type_name, exterior; SLAB: floor_type, destination; COLUMN/BEAM: section"
        })
    }

    fn user_content(&self) -> String {
        let mut s = String::new();
        if !self.ai.chat.is_empty() {
            s.push_str("Conversation so far:\n");
            s.push_str(&self.ai.chat.join("\n"));
            s.push_str("\n\n");
        }
        s.push_str("Design context (JSON):\n");
        s.push_str(&self.context_json().to_string());
        s.push_str("\n\nUser request:\n");
        s.push_str(&self.ai.prompt);
        if !self.ai.attached.is_empty() {
            let names: Vec<&str> = self.ai.attached.iter().map(|a| a.name.as_str()).collect();
            s.push_str(&format!("\n\nAttached files (above): {}", names.join(", ")));
        }
        if self.ai.view.is_some() {
            s.push_str("\n\nThe image view.png (above) is the program's window as the user sees it now.");
        }
        if !self.ai.rounds.is_empty() {
            s.push_str("\n\nYour work on this request so far (these steps already ran, do not repeat them):\n");
            s.push_str(&self.ai.rounds.join("\n"));
            if self.ai.rounds.len() >= MAX_ROUNDS - 1 {
                s.push_str("\n\nThis is your last round: finish now, without continue.");
            }
        }
        s
    }

    /// What goes with this round: the user's files and the last picture of the window.
    fn round_files(&self) -> Vec<&Attachment> {
        self.ai.attached.iter().chain(self.ai.view.as_ref()).collect()
    }

    /// The request's content: the attached files first (as the API advises), then the text.
    fn request_content(&self) -> Value {
        let files = self.round_files();
        if files.is_empty() {
            return json!(self.user_content());
        }
        let mut blocks: Vec<Value> = files.into_iter().map(Attachment::block).collect();
        blocks.push(json!({"type": "text", "text": self.user_content()}));
        Value::Array(blocks)
    }

    /// Sends a round: to the API, or to the offline folder.
    fn ai_send(&mut self) {
        let set = settings();
        let body = json!({
            "model": set.model,
            "max_tokens": 16000,
            "system": self.system_prompt(),
            "output_config": {"effort": set.effort},
            "messages": [{"role": "user", "content": self.request_content()}],
        });
        self.ai.since = Some(Instant::now());
        if set.offline {
            let Some(dir) = offline_dir() else { return };
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::remove_file(dir.join("reply.json"));
            let _ = std::fs::write(dir.join("request.json"), serde_json::to_string_pretty(&body).unwrap_or_default());
            let _ = std::fs::write(dir.join("prompt.txt"), self.user_content());
            // the attached files beside it, as they are, for whoever answers
            let files = dir.join("attachments");
            let _ = std::fs::remove_dir_all(&files);
            if !self.round_files().is_empty() {
                let _ = std::fs::create_dir_all(&files);
                for a in self.round_files() {
                    let _ = std::fs::write(files.join(&a.name), &*a.bytes);
                }
            }
            self.ai.waiting = Some(Waiting::Offline);
            return;
        }
        let (tx, rx) = channel();
        let key = set.key.clone();
        std::thread::spawn(move || {
            let r = ureq::post(API_URL)
                .set("x-api-key", &key)
                .set("anthropic-version", "2023-06-01")
                .set("content-type", "application/json")
                .timeout(Duration::from_secs(600))
                .send_json(body);
            let out = match r {
                Ok(resp) => resp.into_string().map_err(|e| e.to_string()),
                Err(ureq::Error::Status(code, resp)) => {
                    let text = resp.into_string().unwrap_or_default();
                    let msg = serde_json::from_str::<Value>(&text)
                        .ok()
                        .and_then(|v| v["error"]["message"].as_str().map(String::from))
                        .unwrap_or_else(|| format!("HTTP {code}"));
                    Err(msg)
                }
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(out);
        });
        self.ai.waiting = Some(Waiting::Online(rx));
    }

    /// Checks for the answer (called every frame while waiting).
    pub(super) fn ai_poll(&mut self, ctx: &egui::Context) {
        // the picture of the window asked for: when it comes, the round goes with it
        if let Some(rx) = &self.ai.shot_rx {
            ctx.request_repaint_after(Duration::from_millis(50));
            match rx.try_recv() {
                Ok(img) => {
                    self.ai.shot_rx = None;
                    self.ai.view = view_png(&img);
                    self.ai_send();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => {
                    self.ai.shot_rx = None;
                    self.ai_send();
                }
            }
        }
        let Some(w) = &self.ai.waiting else { return };
        ctx.request_repaint_after(Duration::from_millis(400));
        let reply: Option<Result<Value, String>> = match w {
            Waiting::Online(rx) => rx.try_recv().ok().map(|r| r.and_then(|body| parse_api(&body))),
            Waiting::Offline => {
                if self.ai.last_poll.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
                    return;
                }
                self.ai.last_poll = Some(Instant::now());
                let dir = offline_dir().unwrap_or_default();
                // news while it works
                if let Ok(say) = std::fs::read_to_string(dir.join("say.txt")) {
                    let _ = std::fs::remove_file(dir.join("say.txt"));
                    let say = say.trim().to_string();
                    if !say.is_empty() {
                        self.ai.chat.push(format!("Assistant: {say}"));
                        self.ai.log.push((false, say));
                    }
                }
                let f = dir.join("reply.json");
                match std::fs::read_to_string(&f) {
                    Ok(text) => {
                        let _ = std::fs::remove_file(dir.join("reply.done.json"));
                        let _ = std::fs::rename(&f, dir.join("reply.done.json"));
                        let v: Option<Value> = serde_json::from_str(&text).ok();
                        Some(if v.as_ref().and_then(|v| v["type"].as_str()) == Some("message") { parse_api(&text) } else { script_from_text(&text) })
                    }
                    Err(_) => None,
                }
            }
        };
        let Some(reply) = reply else { return };
        self.ai.waiting = None;
        match reply {
            Err(e) => {
                self.ai.log.push((false, format!("{}: {e}", t("Error"))));
            }
            Ok(script) => {
                let message = script["message"].as_str().unwrap_or("").to_string();
                let steps: Vec<Value> = script["steps"].as_array().cloned().unwrap_or_default();
                if self.ai.rounds.is_empty() || self.ai.undo_mark.is_none() {
                    self.ai.undo_mark = Some(self.history.len());
                }
                let mut results = Vec::new();
                for s in &steps {
                    let tool = s["tool"].as_str().unwrap_or("");
                    let r = self.ai_run(tool, &s["input"]);
                    results.push(format!("{tool}: {r}"));
                }
                if !message.is_empty() {
                    self.ai.log.push((false, message.clone()));
                }
                let more = script["continue"].as_bool().unwrap_or(false) && self.ai.rounds.len() + 1 < MAX_ROUNDS;
                if more {
                    self.ai.rounds.push(format!("Round {}: {message}\n  {}", self.ai.rounds.len() + 1, results.join("\n  ")));
                    if std::mem::take(&mut self.ai.shot_next) {
                        self.ai_shoot(ctx);
                    } else {
                        self.ai_send();
                    }
                } else {
                    self.ai.shot_next = false;
                    self.ai.view = None;
                    let files: Vec<&str> = self.ai.attached.iter().map(|a| a.name.as_str()).collect();
                    let with = if files.is_empty() { String::new() } else { format!(" [attached: {}]", files.join(", ")) };
                    let mut turn = format!("User: {}{with}\nAssistant: {message}", self.ai.prompt);
                    if !results.is_empty() {
                        turn.push_str("\n  ");
                        turn.push_str(&results.join("\n  "));
                    }
                    self.ai.chat.push(turn);
                    // all the rounds of a request together are a single undo step
                    if let Some(k) = self.ai.undo_mark.take() {
                        self.history.merge_from(k);
                    }
                    if self.ai.chat.len() > MAX_CHAT {
                        self.ai.chat.remove(0);
                    }
                    self.ai.rounds.clear();
                }
            }
        }
    }

    /// One step; what it returns to the model.
    pub(super) fn ai_run(&mut self, tool: &str, input: &Value) -> String {
        let mode = input["mode"].as_str().map(String::from);
        let out = match tool {
            "special_view" => {
                if input["close"].as_bool() == Some(true) {
                    self.focus = None;
                    self.scene_dirty = true;
                    "closed".to_string()
                } else {
                    let ids = self.ai_find(input);
                    let n = ids.len();
                    let ghost = input["ghost"].as_bool().unwrap_or(false);
                    if let Some(o) = input["ghost_opacity"].as_f64() {
                        self.settings.ghost_opacity = Some((o as f32).clamp(super::GHOST_RANGE.0, super::GHOST_RANGE.1));
                        self.settings.save();
                    }
                    let title = input["title"].as_str().unwrap_or("View").to_string();
                    let Some(d) = &self.doc else { return "no design open".into() };
                    let f = Focus::new(d, ids.into_iter().collect(), ghost, title);
                    self.open_focus(f);
                    if ghost && mode.is_none() {
                        // its own look: the rest see-through is enough, the set keeps its colours
                        self.set_mode("colours");
                    }
                    format!("{{\"shown\": {n}}}")
                }
            }
            "room_view" => {
                let room = input["room"].as_str().unwrap_or("");
                if self.doc.as_ref().is_some_and(|d| d.project.rooms.iter().any(|r| r.name == room)) {
                    self.room_view(room);
                    "ok".into()
                } else {
                    format!("no room {room}")
                }
            }
            "look_from" => {
                let v = |k: &str| -> Option<DVec3> {
                    let a = input[k].as_array()?;
                    Some(DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?))
                };
                match v("eye") {
                    Some(eye) => {
                        let at = v("at").unwrap_or(eye + DVec3::NEG_Z);
                        self.set_view(View::Model);
                        self.walk = Some((crate::camera::Walk::looking(eye, at), format!("{:.2}; {:.2}; {:.2}", eye.x, eye.y, eye.z)));
                        self.scene_dirty = true;
                        "ok".into()
                    }
                    None => "eye: [x, y, z] needed".into(),
                }
            }
            "show" => {
                let v = input["view"].as_str().unwrap_or("");
                let level = self.doc.as_ref().and_then(|d| d.levels.iter().position(|l| l.name == v));
                match (v, level) {
                    (_, Some(l)) => self.set_view(View::Plan(l)),
                    ("3D" | "3d" | "", None) => self.set_view(View::Model),
                    (k, None) => {
                        self.set_view(View::Model);
                        self.standard_view(k);
                    }
                }
                "ok".into()
            }
            "find" => {
                let ids = self.ai_find(input);
                let d = self.doc.as_ref().unwrap();
                let names: Vec<&str> = ids.iter().take(200).filter_map(|&i| d.entities().get(i).map(|e| e.id.as_str())).collect();
                json!({"count": ids.len(), "ids": names}).to_string()
            }
            "connect_pipe" => {
                let Some(d) = &mut self.doc else { return "no design open".into() };
                let idx = |id: &str| d.entities().iter().position(|e| e.id == id);
                let (Some(a), Some(b)) = (idx(input["from"].as_str().unwrap_or("")), idx(input["to"].as_str().unwrap_or(""))) else {
                    return "from and to must be ids of fixtures or ducts".into();
                };
                let system = input["system"].as_str().unwrap_or("cold");
                match crate::tools::pipe(d, a, b, system, input["diameter"].as_f64().unwrap_or(0.0)) {
                    Ok(new) => {
                        let info = match new[0].element() {
                            Some(ElementData::Pipe(c)) => json!({"id": new[0].id, "way": c.way, "length": c.length, "elbows": c.elbows, "diameter": c.diameter, "problem": c.problem}),
                            _ => json!({}),
                        };
                        crate::tools::append(d, &mut self.history, new);
                        self.mark_all();
                        info.to_string()
                    }
                    Err(why) => json!({"error": why}).to_string(),
                }
            }
            "fixture_model" => self.cmd("FIXTUREMODEL", input).to_string(),
            "connect_plumbing" => {
                let Some(d) = &mut self.doc else { return "no design open".into() };
                let (new, skipped) = crate::tools::connect_plumbing(d);
                let laid: Vec<Value> = new
                    .iter()
                    .filter_map(|e| match e.element() {
                        Some(ElementData::Pipe(c)) => Some(json!({"id": e.id, "system": c.system, "from": c.from_id, "to": c.to_id, "way": c.way, "length": c.length})),
                        _ => None,
                    })
                    .collect();
                if !new.is_empty() {
                    crate::tools::append(d, &mut self.history, new);
                    self.mark_all();
                }
                json!({"laid": laid, "skipped": skipped}).to_string()
            }
            "screenshot" => {
                self.ai.shot_next = true;
                "the picture of the window comes with your next round (continue: true)".into()
            }
            "issues" => match input["action"].as_str().unwrap_or("list") {
                "check" => self.check_issues(),
                "open" => {
                    let k = input["index"].as_u64().unwrap_or(0) as usize;
                    let n = self.doc.as_ref().map(|d| super::issues::of(&d.project).len()).unwrap_or(0);
                    if k < n {
                        self.open_issue(k);
                        "ok".into()
                    } else {
                        format!("no issue {k}: there are {n}")
                    }
                }
                _ => {
                    let Some(d) = &self.doc else { return "no design open".into() };
                    let want = input["status"].as_str().unwrap_or("open");
                    let level = input["level"].as_str();
                    let list: Vec<Value> = super::issues::of(&d.project)
                        .iter()
                        .enumerate()
                        .filter(|(_, i)| want == "all" || i.status.eq_ignore_ascii_case(want))
                        .filter(|(_, i)| level.is_none_or(|l| i.level == l))
                        .take(200)
                        .map(|(k, i)| json!({"index": k, "status": i.status, "priority": i.priority, "title": i.title, "storey": i.level, "void_mm": [(i.void[0] * 1000.0).round(), (i.void[1] * 1000.0).round()]}))
                        .collect();
                    json!({"count": list.len(), "issues": list}).to_string()
                }
            },
            _ => match crate::ai_tools::TOOLS.iter().find(|t| t.0 == tool) {
                Some(t) if super::cmd::LIST.iter().any(|c| c.0 == t.1) => {
                    // as Gambas' RunTool: ids default to the selection, all = every entity
                    let mut args = input.clone();
                    if !args.is_object() {
                        args = json!({});
                    }
                    if args.get("ids").is_none() {
                        if let Some(d) = &self.doc {
                            let ids: Vec<String> = if args["all"].as_bool() == Some(true) {
                                d.entities().iter().map(|e| e.id.clone()).collect()
                            } else {
                                self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect()
                            };
                            if !ids.is_empty() && matches!(t.1, "DELETE" | "MOVE" | "COPY" | "ROTATE" | "SCALE" | "MIRROR" | "SET") {
                                args["ids"] = json!(ids);
                            }
                        }
                    }
                    if t.0 == "list_entities" {
                        let lim = args["limit"].as_u64().unwrap_or(200).min(1000);
                        args["limit"] = json!(lim);
                    }
                    let mut r = self.cmd(t.1, &args);
                    // the entities' JSON is long: the model gets what it needs
                    if let Some(a) = r.get_mut("entities").and_then(|v| v.as_array_mut()) {
                        a.truncate(200);
                    }
                    r.to_string()
                }
                Some(t) => format!("{} ({}) is not in this version of sumi-designer yet", t.0, t.1),
                None => format!("unknown tool {tool}"),
            },
        };
        if let Some(m) = mode {
            self.set_mode(&m);
            self.scene_dirty = true;
        }
        out
    }

    /// The entities of ids plus those fitting all the filters (`Views.module`).
    /// Opens a special view of these ids (TRACE's view): how many it shows
    pub(crate) fn ai_view_ids(&mut self, ids: &Value, args: &Value) -> usize {
        let Some(d) = &self.doc else { return 0 };
        let want: std::collections::HashSet<&str> = ids.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let set: std::collections::HashSet<usize> = d.entities().iter().enumerate().filter(|(_, e)| want.contains(e.id.as_str())).map(|(i, _)| i).collect();
        let n = set.len();
        if n == 0 {
            return 0;
        }
        let f = Focus::new(d, set, args["ghost"].as_bool().unwrap_or(true), args["title"].as_str().unwrap_or("Trace").to_string());
        self.open_focus(f);
        if let Some(m) = args["mode"].as_str() {
            self.set_mode(m);
        }
        self.scene_dirty = true;
        n
    }

    fn ai_find(&self, input: &Value) -> Vec<usize> {
        let Some(d) = &self.doc else { return vec![] };
        let strs = |k: &str| -> Option<Vec<String>> { input[k].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()) };
        let ids = strs("ids").unwrap_or_default();
        let (types, levels, rooms, parts) = (strs("types"), strs("levels"), strs("rooms"), strs("parts"));
        let filtered = types.is_some() || levels.is_some() || rooms.is_some() || parts.is_some() || input["where"].is_object();
        let room_members: Option<std::collections::HashSet<&str>> = rooms.as_ref().map(|names| {
            d.project.rooms.iter().filter(|r| names.contains(&r.name)).flat_map(|r| r.members.iter().map(|m| m.as_str())).collect()
        });
        let level_ix: Option<Vec<usize>> = levels.as_ref().map(|names| names.iter().filter_map(|n| d.levels.iter().position(|l| &l.name == n)).collect());
        let mut out = Vec::new();
        for it in &d.items {
            let Some(e) = d.entities().get(it.entity) else { continue };
            if ids.iter().any(|x| *x == e.id) {
                out.push(it.entity);
                continue;
            }
            if !filtered {
                continue;
            }
            if types.as_ref().is_some_and(|t| !t.iter().any(|x| x.eq_ignore_ascii_case(&e.entity))) {
                continue;
            }
            if level_ix.as_ref().is_some_and(|l| !it.level.is_some_and(|x| l.contains(&x))) {
                continue;
            }
            if room_members.as_ref().is_some_and(|m| !m.contains(e.id.split('~').next().unwrap_or(""))) {
                continue;
            }
            if parts.as_ref().is_some_and(|p| !p.iter().any(|x| it.layer == *x || it.layer.starts_with(&format!("{x}/")))) {
                continue;
            }
            if let Some(w) = input["where"].as_object() {
                let data = e.element().map(|x| x.to_json()).unwrap_or_default();
                let fits = w.iter().all(|(k, want)| {
                    // by the data's name in the file (Kind) or as the props name it (kind)
                    let have = data.iter().find(|(dk, _)| dk.eq_ignore_ascii_case(k) || dk.replace('_', "").eq_ignore_ascii_case(&k.replace('_', ""))).map(|x| x.1);
                    let same = |v: &Value| have.is_some_and(|h| h == v || h.as_str().zip(v.as_str()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)));
                    match want {
                        Value::Array(a) => a.iter().any(same),
                        v => same(v),
                    }
                });
                if !fits {
                    continue;
                }
            }
            let _ = ElementData::has_data(&e.entity);
            out.push(it.entity);
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Asks for a picture of the window; the round is sent when it comes (`ai_poll`).
    fn ai_shoot(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let c = ctx.clone();
        ctx.request_screenshot(move |img| {
            let _ = tx.send(img);
            c.request_repaint();
        });
        self.ai.shot_rx = Some(rx);
        self.ai.since = Some(Instant::now());
        ctx.request_repaint();
    }

    /// Adds a file to the next request (once), or says why it can't be.
    fn ai_attach(&mut self, path: &std::path::Path) {
        match Attachment::read(path) {
            Ok(a) => {
                self.ai.note.clear();
                if !self.ai.attach.iter().any(|b| b.path == a.path) {
                    self.ai.attach.push(a);
                }
            }
            Err(e) => self.ai.note = e,
        }
    }

    /// The companion's window (`fAI`).
    pub(super) fn ai_window(&mut self, ctx: &egui::Context) {
        if !self.ai.open {
            return;
        }
        let mut open = true;
        egui::Window::new(t("AI assistant"))
            .open(&mut open)
            .default_size(Vec2::new(420.0, 520.0))
            .default_pos(ctx.content_rect().right_top() + Vec2::new(-460.0, 90.0))
            .show(ctx, |ui| {
                let set = settings();
                ui.label(
                    RichText::new(if set.offline {
                        tf("Offline: the request is written to {0}, the answer read from reply.json", &[&offline_dir().unwrap_or_default().display()])
                    } else {
                        tf("Model {0}", &[&set.model])
                    })
                    .small()
                    .weak(),
                );
                egui::ScrollArea::vertical().max_height(360.0).stick_to_bottom(true).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (user, text) in &self.ai.log {
                        let col = if *user { Color32::from_rgb(240, 170, 120) } else { ui.visuals().text_color() };
                        ui.label(RichText::new(text).color(col));
                        ui.add_space(4.0);
                    }
                    if let Some(s) = self.ai.since.filter(|_| self.ai.waiting.is_some()) {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tf("Waiting for the assistant… {0} s", &[&s.elapsed().as_secs()]));
                        });
                    }
                });
                ui.separator();
                let busy = self.ai.waiting.is_some() || self.ai.shot_rx.is_some();
                // files dropped on the program while the window is open are attached
                let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
                if !busy {
                    for p in dropped {
                        self.ai_attach(&p);
                    }
                }
                if !self.ai.attach.is_empty() {
                    let mut drop = None;
                    ui.horizontal_wrapped(|ui| {
                        for (k, a) in self.ai.attach.iter().enumerate() {
                            egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(egui::Image::new(sumi_ui::icons::icon(CLIP)).fit_to_exact_size(Vec2::splat(14.0)));
                                    ui.label(&a.name).on_hover_text(a.path.display().to_string());
                                    if ui.small_button("✕").on_hover_text(t("Remove")).clicked() {
                                        drop = Some(k);
                                    }
                                });
                            });
                        }
                    });
                    if let Some(k) = drop {
                        self.ai.attach.remove(k);
                    }
                }
                if !self.ai.note.is_empty() {
                    ui.label(RichText::new(&self.ai.note).small().color(Color32::from_rgb(230, 120, 100)));
                }
                let r = ui.add_enabled(
                    !busy,
                    egui::TextEdit::multiline(&mut self.ai.input)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text(t("What would you like to see? (Ctrl+Enter sends)")),
                );
                let send_keys = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command);
                ui.horizontal(|ui| {
                    if (ui.add_enabled(!busy && !self.ai.input.trim().is_empty(), egui::Button::new(t("Send"))).clicked() || send_keys) && !self.ai.input.trim().is_empty() {
                        self.ai.prompt = self.ai.input.trim().to_string();
                        self.ai.attached = std::mem::take(&mut self.ai.attach);
                        self.ai.note.clear();
                        self.ai.view = None;
                        let mut shown = self.ai.prompt.clone();
                        for a in &self.ai.attached {
                            shown.push_str(&format!("\n+ {}", a.name));
                        }
                        if self.ai.with_view {
                            shown.push_str(&format!("\n+ {}", t("the view")));
                        }
                        self.ai.log.push((true, shown));
                        self.ai.input.clear();
                        self.ai.rounds.clear();
                        if self.ai.with_view {
                            self.ai_shoot(ctx);
                        } else {
                            self.ai_send();
                        }
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::image_and_text(egui::Image::new(sumi_ui::icons::icon(CLIP)).fit_to_exact_size(Vec2::splat(16.0)), t("Attach…")))
                        .on_hover_text(t("Attach an image, a PDF or a text file (or drop it on the window): a plan, a sketch, a photo, a list"))
                        .clicked()
                    {
                        let picked = rfd::FileDialog::new()
                            .add_filter(t("Images, PDFs and text"), &ATTACH_EXT)
                            .pick_files()
                            .unwrap_or_default();
                        for p in picked {
                            self.ai_attach(&p);
                        }
                    }
                    ui.checkbox(&mut self.ai.with_view, t("Send the view"))
                        .on_hover_text(t("A picture of the window as you see it goes with your message, so the assistant sees what you mean"));
                    if busy && ui.button(t("Cancel")).clicked() {
                        self.ai.shot_rx = None;
                        self.ai.waiting = None;
                        self.ai.rounds.clear();
                    }
                    if ui.button(t("New chat")).clicked() {
                        self.ai.chat.clear();
                        self.ai.log.clear();
                        self.ai.attach.clear();
                        self.ai.note.clear();
                    }
                });
            });
        self.ai.open = open;
    }
}

/// The window's picture as a PNG for the model: no wider than 1568 px (what the API looks at without scaling).
fn view_png(img: &egui::ColorImage) -> Option<Attachment> {
    let [w, h] = img.size;
    let rgba = image::RgbaImage::from_raw(w as u32, h as u32, img.as_raw().to_vec())?;
    let k = (1568.0 / w.max(h) as f32).min(1.0);
    let rgba = if k < 1.0 {
        image::imageops::resize(&rgba, (w as f32 * k) as u32, (h as f32 * k) as u32, image::imageops::FilterType::Triangle)
    } else {
        rgba
    };
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba).to_rgb8().write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(Attachment { name: "view.png".into(), path: PathBuf::from("view.png"), media: "image/png", bytes: out.into_inner().into() })
}

/// The script in a full API answer (`AIClient.ParseResponse`).
fn parse_api(body: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| t("Unexpected answer from the server").to_string())?;
    if v["type"] == "error" {
        return Err(v["error"]["message"].as_str().unwrap_or("error").to_string());
    }
    if v["stop_reason"] == "refusal" {
        return Err(t("The model declined this request.").into());
    }
    if v["stop_reason"] == "max_tokens" {
        return Err(t("The answer was cut off (too long). Try a smaller request.").into());
    }
    let text: String = v["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    script_from_text(&text)
}

/// The JSON between the first { and the last } (`ScriptFromText`).
fn script_from_text(text: &str) -> Result<Value, String> {
    let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) else {
        return Err(format!("{}: {}", t("The answer has no script"), text.chars().take(300).collect::<String>()));
    };
    if b < a {
        return Err(t("The answer has no script").into());
    }
    let v: Value = serde_json::from_str(&text[a..=b]).map_err(|_| format!("{}: {}", t("The script is not valid JSON"), text.chars().take(300).collect::<String>()))?;
    if !v["steps"].is_null() && !v["steps"].is_array() {
        return Err(t("The script steps are not a list").into());
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image goes as a base64 image block, a PDF as a document, a text file as a text document; anything else
    /// is refused with its name.
    #[test]
    fn attached_files_become_content_blocks() {
        let dir = std::env::temp_dir().join(format!("sumi-attach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("plano.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\nxx").unwrap();
        let txt = dir.join("lista.csv");
        std::fs::write(&txt, "piso;muros\n2;3\n").unwrap();
        let bad = dir.join("modelo.exe");
        std::fs::write(&bad, b"MZ").unwrap();
        let pdf = dir.join("pliego.pdf");
        std::fs::write(&pdf, b"%PDF-1.4").unwrap();

        let b = Attachment::read(&png).unwrap().block();
        assert_eq!(b["type"], "image");
        assert_eq!(b["source"]["media_type"], "image/png");
        assert_eq!(b["source"]["data"], "iVBORw0KGgp4eA==");
        let b = Attachment::read(&pdf).unwrap().block();
        assert_eq!((b["type"].as_str(), b["source"]["media_type"].as_str()), (Some("document"), Some("application/pdf")));
        let b = Attachment::read(&txt).unwrap().block();
        assert_eq!(b["source"]["type"], "text");
        assert!(b["source"]["data"].as_str().unwrap().contains("2;3"));
        assert!(Attachment::read(&bad).unwrap_err().contains("modelo.exe"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The window's picture goes as a PNG, scaled down to the API's size.
    #[test]
    fn the_view_becomes_a_png_no_wider_than_1568() {
        let img = egui::ColorImage::new([3136, 1000], vec![egui::Color32::from_rgb(10, 20, 30); 3136 * 1000]);
        let a = view_png(&img).unwrap();
        assert_eq!(a.media, "image/png");
        let back = image::load_from_memory(&a.bytes).unwrap();
        assert_eq!((back.width(), back.height()), (1568, 500));
    }
}
