//! The assistant (`fAI`, `AIClient`): the user asks in words, the model answers with a script
//! `{message, steps: [{tool, input}], continue}` that runs on the current Model (`ai_tools`); with `continue` the
//! results go back for another round (at most six a request). All the rounds of a request are one undo step.
//! Deleting, or changing many entities, asks the user first. Adapted from sumi-2d's `ai.rs`.
//!
//! Online it calls the API with the key of `config.json` (`AIApiKey`, else `ANTHROPIC_API_KEY`), the model
//! `AIModel` and the effort `AIEffort`. Nothing is sent unless the user presses Send. Offline (`AIOffline`, or no
//! key) the request is written to `<settings>/ai` (`request.json`, `prompt.txt`, the attached files in
//! `attachments/`) and the answer read from `reply.json` (then renamed `reply.done.json`), with `say.txt` for news
//! meanwhile, as Gambas. Images, PDFs and text files can be attached, and a picture of the window sent with the
//! message ("Send the view").

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use egui::{Color32, RichText, Vec2};
use serde_json::{json, Map, Value};

use crate::ai_tools;
use crate::app::ai_app;
use crate::app::{config_dir, App};

/// The assistant's name in the window.
pub const AI_NAME: &str = "Assistant";
const API_URL: &str = "https://api.anthropic.com/v1/messages";
/// `AIClient`'s limits
const MAX_TOKENS: u32 = 16_000;
const MAX_ROUNDS: usize = 6;
const MAX_CHAT: usize = 20;
const MAX_RESULT_CHARS: usize = 12_000;
/// Models that take the server's fallbacks (`AIClient.FallbackModels`)
const FALLBACK_MODELS: [&str; 4] = ["claude-fable-5-1", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5"];
/// The program's API for the model (GambasCAD's `ai-api.md`, as it is)
const API_MD: &str = include_str!("../res/ai-api.md");

/// The settings the assistant takes from `config.json` (Gambas' names), read each time: another window may change
/// them.
struct AiSettings {
    model: String,
    key: String,
    effort: String,
    offline: bool,
}

fn config() -> Value {
    config_dir().and_then(|c| std::fs::read_to_string(c.join("config.json")).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

fn settings() -> AiSettings {
    let j = config();
    let s = |k: &str| j.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let key = Some(s("AIApiKey")).filter(|k| !k.is_empty()).or_else(|| std::env::var("ANTHROPIC_API_KEY").ok().filter(|k| !k.trim().is_empty())).unwrap_or_default();
    AiSettings {
        model: Some(s("AIModel")).filter(|m| !m.is_empty()).unwrap_or_else(|| "claude-opus-5-5".into()),
        effort: Some(s("AIEffort")).filter(|m| !m.is_empty()).unwrap_or_else(|| "medium".into()),
        offline: j.get("AIOffline").and_then(Value::as_bool).unwrap_or(false) || key.is_empty(),
        key,
    }
}

/// Keeps one setting in `config.json`, with the rest of the file as it was
fn save_setting(name: &str, value: Value) -> Result<(), String> {
    let dir = config_dir().ok_or("No configuration folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("config.json");
    let mut map = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Map<String, Value>>(&t).ok()).unwrap_or_default();
    map.insert(name.into(), value);
    std::fs::write(&path, serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn offline_dir() -> Option<PathBuf> {
    config_dir().map(|c| c.join("ai"))
}

enum Waiting {
    Online(Receiver<Result<String, String>>),
    Offline,
}

/// Who wrote a line of the window
#[derive(Clone, Copy, PartialEq)]
enum Who {
    User,
    Assistant,
    Step,
    Error,
}

#[derive(Default)]
pub struct Assistant {
    pub open: bool,
    input: String,
    log: Vec<(Option<Who>, String)>,
    /// The conversation as the model reads it (`AIClient.$aChat`)
    chat: Vec<String>,
    /// This request's rounds so far (`$aRounds`)
    rounds: Vec<String>,
    /// The step lines of this request, for the chat
    steps: Vec<String>,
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
    /// The plane the assistant draws in (`set_drawing_plane`)
    plane: sumi_geom::solids::Plane,
    /// The window as the user sees it, sent with the request ("Send the view"): asked for, and when it comes
    with_view: bool,
    shot_rx: Option<Receiver<std::sync::Arc<egui::ColorImage>>>,
    screen: Option<Attachment>,
    /// A script waiting for the user's answer to its questions
    pending: Option<(Value, Vec<String>)>,
    /// Under the log: the round, the time it took
    status: String,
    key_input: String,
    /// The input had the keyboard when the request went: it takes it back when the answer is in
    refocus: bool,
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

/// The extensions the assistant takes
const ATTACH_EXT: [&str; 13] = ["png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "csv", "md", "json", "xml", "dxf", "log"];
/// The API's limits: images 5 MB, a PDF 32 MB (`MaxPdfBytes`), text what fits
const IMAGE_MAX: usize = 5 * 1024 * 1024;
const FILE_MAX: usize = 32 * 1024 * 1024;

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
            _ => return Err(format!("{name}: only images, PDFs and text files can be attached")),
        };
        let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
        let max = if media.starts_with("image/") { IMAGE_MAX } else { FILE_MAX };
        if bytes.len() > max {
            return Err(format!("{name} is too big: up to {} MB", max / 1024 / 1024));
        }
        if media == "text/plain" && std::str::from_utf8(&bytes).is_err() {
            return Err(format!("{name} is not a text file"));
        }
        Ok(Attachment { name, path: path.to_path_buf(), media, bytes: bytes.into() })
    }

    fn png(name: &str, bytes: Vec<u8>) -> Attachment {
        Attachment { name: name.to_string(), path: PathBuf::from(name), media: "image/png", bytes: bytes.into() }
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

/// What the model is told: Gambas' API, what this version has, and the tools' schemas
pub fn system_prompt() -> String {
    let mut s = API_MD.to_string();
    s.push_str("\n\n## Tool schemas\n\n");
    s.push_str(&ai_tools::schemas().to_string());
    s
}

/// The request's body (`AIClient.RequestBody`)
fn request_body(model: &str, effort: &str, content: Value) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "system": system_prompt(),
        "output_config": {"effort": effort},
        "messages": [{"role": "user", "content": content}],
    });
    if FALLBACK_MODELS.contains(&model) {
        body["fallbacks"] = json!("default");
    }
    body
}

impl App {
    fn user_content(&mut self) -> String {
        let ai = &self.ai;
        let mut context = self.design.as_ref().map_or_else(|| json!({"open": false}), |d| ai_tools::context(d, &self.editor.selection, ai.plane));
        self.ai_window_context(&mut context);
        let mut s = String::new();
        if !ai.chat.is_empty() {
            s.push_str("Conversation so far:\n");
            s.push_str(&ai.chat.join("\n"));
            s.push_str("\n\n");
        }
        s.push_str("Design context (JSON):\n");
        s.push_str(&context.to_string());
        s.push_str("\n\nUser request:\n");
        s.push_str(&ai.prompt);
        if !ai.attached.is_empty() {
            let names: Vec<&str> = ai.attached.iter().map(|a| a.name.as_str()).collect();
            s.push_str(&format!("\n\nAttached files (above): {}", names.join(", ")));
        }
        if ai.screen.is_some() {
            s.push_str("\n\nThe image window.png (above) is the program's window as the user sees it now.");
        }
        if !ai.rounds.is_empty() {
            s.push_str("\n\nYour work on this request so far (these steps already ran, do not repeat them):\n");
            s.push_str(&ai.rounds.join("\n"));
            if ai.rounds.len() >= MAX_ROUNDS - 1 {
                s.push_str("\n\nThis is your last round: finish now, without continue.");
            }
        }
        s
    }

    /// What goes with this round: the user's files and the window.
    fn round_files(&self) -> Vec<&Attachment> {
        self.ai.attached.iter().chain(self.ai.screen.as_ref()).collect()
    }

    /// Sends a round: to the API, or to the offline folder.
    fn ai_send(&mut self) {
        let text = self.user_content();
        self.ai.since.get_or_insert_with(Instant::now);
        let files = self.round_files();
        let content = if files.is_empty() {
            json!(text)
        } else {
            let mut blocks: Vec<Value> = files.iter().map(|a| a.block()).collect();
            blocks.push(json!({"type": "text", "text": text}));
            Value::Array(blocks)
        };
        let set = settings();
        let body = request_body(&set.model, &set.effort, content);
        if set.offline {
            let Some(dir) = offline_dir() else { return };
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::remove_file(dir.join("reply.json"));
            let _ = std::fs::write(dir.join("request.json"), serde_json::to_string_pretty(&body).unwrap_or_default());
            let _ = std::fs::write(dir.join("prompt.txt"), &text);
            // the files beside it, as they are, for whoever answers
            let at = dir.join("attachments");
            let _ = std::fs::remove_dir_all(&at);
            if !files.is_empty() {
                let _ = std::fs::create_dir_all(&at);
                for a in files {
                    let _ = std::fs::write(at.join(&a.name), &*a.bytes);
                }
            }
            self.ai.waiting = Some(Waiting::Offline);
            return;
        }
        let (tx, rx) = channel();
        let fallback = FALLBACK_MODELS.contains(&set.model.as_str());
        std::thread::spawn(move || {
            let mut req = ureq::post(API_URL)
                .set("x-api-key", &set.key)
                .set("anthropic-version", "2023-06-01")
                .set("content-type", "application/json")
                .timeout(Duration::from_secs(600));
            if fallback {
                req = req.set("anthropic-beta", "server-side-fallback-2026-07-01");
            }
            let out = match req.send_json(body) {
                Ok(resp) => resp.into_string().map_err(|e| e.to_string()),
                Err(ureq::Error::Status(code, resp)) => {
                    let text = resp.into_string().unwrap_or_default();
                    Err(serde_json::from_str::<Value>(&text)
                        .ok()
                        .and_then(|v| v["error"]["message"].as_str().map(String::from))
                        .unwrap_or_else(|| format!("HTTP error {code}")))
                }
                Err(e) => Err(format!("Connection error: {e}")),
            };
            let _ = tx.send(out);
        });
        self.ai.waiting = Some(Waiting::Online(rx));
    }

    /// Starts a request: what the user wrote, with the files and maybe the window.
    fn ai_ask(&mut self, ctx: &egui::Context) {
        let prompt = self.ai.input.trim().to_string();
        if prompt.is_empty() || self.ai_busy() {
            return;
        }
        let ai = &mut self.ai;
        ai.prompt = prompt;
        ai.attached = std::mem::take(&mut ai.attach);
        ai.note.clear();
        ai.screen = None;
        ai.rounds.clear();
        ai.steps.clear();
        ai.undo_mark = None;
        ai.plane = Default::default();
        ai.since = Some(Instant::now());
        let mut shown = ai.prompt.clone();
        for a in &ai.attached {
            shown.push_str(&format!("\n  + {}", a.name));
        }
        if ai.with_view {
            shown.push_str(&"\n  + the view".to_string());
        }
        ai.log.push((Some(Who::User), shown));
        ai.input.clear();
        let set = settings();
        ai.status = if set.offline {
            format!("Offline: waiting for {}", offline_dir().unwrap_or_default().join("reply.json").display())
        } else {
            format!("Sending to {}, waiting for the answer...", set.model)
        };
        if ai.with_view {
            let (tx, rx) = channel();
            let c = ctx.clone();
            ctx.request_screenshot(move |img| {
                let _ = tx.send(img);
                c.request_repaint();
            });
            ai.shot_rx = Some(rx);
            ctx.request_repaint();
        } else {
            self.ai_send();
        }
    }

    /// What was written elsewhere goes to the assistant.
    pub(crate) fn ai_ask_text(&mut self, ctx: &egui::Context, text: &str) {
        self.ai.open = true;
        self.ai.input = text.to_string();
        self.ai_ask(ctx);
    }

    fn ai_busy(&self) -> bool {
        self.ai.waiting.is_some() || self.ai.shot_rx.is_some() || self.ai.pending.is_some()
    }

    /// Checks for the answer (each frame while waiting).
    pub(crate) fn ai_poll(&mut self, ctx: &egui::Context) {
        // the window's picture: when it comes, the request goes with it
        if let Some(rx) = &self.ai.shot_rx {
            ctx.request_repaint_after(Duration::from_millis(50));
            match rx.try_recv() {
                Ok(img) => {
                    self.ai.shot_rx = None;
                    self.ai.screen = window_png(&img);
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
        ctx.request_repaint_after(Duration::from_millis(500));
        let reply: Option<Result<Value, String>> = match w {
            Waiting::Online(rx) => match rx.try_recv() {
                Ok(r) => Some(r.and_then(|body| parse_api(&body))),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Connection error".to_string())),
            },
            Waiting::Offline => {
                if self.ai.last_poll.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
                    return;
                }
                self.ai.last_poll = Some(Instant::now());
                let dir = offline_dir().unwrap_or_default();
                // news while it works
                if let Ok(say) = std::fs::read_to_string(dir.join("say.txt")) {
                    let _ = std::fs::remove_file(dir.join("say.txt"));
                    let say = say.trim().to_string();
                    if !say.is_empty() {
                        self.ai.log.push((Some(Who::Assistant), format!("{AI_NAME}: {say}")));
                    }
                }
                let f = dir.join("reply.json");
                // a file being written waits for the next look
                let fresh = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|e| e < Duration::from_millis(400));
                if fresh {
                    return;
                }
                match std::fs::read_to_string(&f) {
                    Ok(text) => {
                        let _ = std::fs::remove_file(dir.join("reply.done.json"));
                        let _ = std::fs::rename(&f, dir.join("reply.done.json"));
                        let v: Option<Value> = serde_json::from_str(&text).ok();
                        // a whole API answer is read as the server's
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
                self.ai.log.push((Some(Who::Error), format!("× {e}")));
                self.ai_end_turn("(the answer could not be read)");
            }
            Ok(script) => {
                let message = script["message"].as_str().unwrap_or("").to_string();
                if !message.is_empty() {
                    self.ai.log.push((Some(Who::Assistant), format!("{AI_NAME}: {message}")));
                }
                // what needs the user's yes is asked first; the steps wait for the answer
                let questions: Vec<String> = match &self.design {
                    Some(d) => script["steps"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|s| {
                            let tool = s["tool"].as_str().unwrap_or("");
                            ai_tools::question(d, &self.editor.selection, tool, &s["input"]).or_else(|| self.ai_app_question(tool, &s["input"]))
                        })
                        .collect(),
                    None => vec![],
                };
                if questions.is_empty() {
                    self.ai_run_script(ctx, &script, false);
                } else {
                    self.ai.pending = Some((script, questions));
                    self.ai.status.clear();
                }
            }
        }
    }

    /// Runs the script's steps (`AIClient.RunScript`), then sends the next round or ends the request.
    pub(crate) fn ai_run_script(&mut self, ctx: &egui::Context, script: &Value, allowed: bool) {
        let message = script["message"].as_str().unwrap_or("").to_string();
        let mut results = String::new();
        for s in script["steps"].as_array().cloned().unwrap_or_default() {
            let Some(tool) = s["tool"].as_str() else {
                self.ai.log.push((Some(Who::Step), "  \u{d7} Invalid step".into()));
                continue;
            };
            let input = &s["input"];
            let asks = self.design.as_ref().is_some_and(|d| ai_tools::question(d, &self.editor.selection, tool, input).is_some()) || self.ai_app_question(tool, input).is_some();
            let out = if asks && !allowed {
                json!({"ok": false, "error": "The user did not allow it"})
            } else if ai_app::is_app_tool(tool) {
                // a Model or a design changed has its own Undo: what was done in the one left is grouped there
                if let Some(mark) = self.ai.undo_mark.take() {
                    self.editor.history.merge_from(mark);
                }
                self.ai_app_tool(ctx, tool, input)
            } else {
                let env = self.ai_env();
                let mut scene = *self.ai_scene();
                let out = match self.design.as_mut() {
                    None => json!({"ok": false, "error": "No design open"}),
                    Some(d) => {
                        let editor = &mut self.editor;
                        self.ai.undo_mark.get_or_insert(editor.history.len());
                        let mut t = ai_tools::Session { d, hist: &mut editor.history, selection: &mut editor.selection, plane: &mut self.ai.plane, scene: &mut scene, env: &env };
                        ai_tools::run(&mut t, tool, input)
                    }
                };
                *self.ai_scene() = scene;
                // the next step reads what this one changed
                self.ai_refresh();
                out
            };
            let good = out["ok"] == json!(true);
            let line = format!("{tool}: {}", ai_tools::summary(&out));
            // the screen's font has no check marks: a dot or a cross there, Gambas' marks in the chat
            self.ai.log.push((Some(if good { Who::Step } else { Who::Error }), format!("  {} {line}", if good { "\u{b7}" } else { "\u{d7}" })));
            self.ai.steps.push(format!("{} {line}", if good { "\u{2713}" } else { "\u{2717}" }));
            results.push_str(&format!("{tool}: {}\n", out.to_string().chars().take(MAX_RESULT_CHARS).collect::<String>()));
        }
        // what the request did in this Model: one undo step
        if let Some(mark) = self.ai.undo_mark {
            self.editor.history.merge_from(mark);
        }
        self.ai_refresh();
        if script["continue"].as_bool() == Some(true) && self.ai.rounds.len() + 1 < MAX_ROUNDS {
            self.ai.rounds.push(format!("Round {}: {message}\n{results}", self.ai.rounds.len() + 1));
            self.ai.status = format!("Round {} of {MAX_ROUNDS}", self.ai.rounds.len() + 1);
            self.ai.screen = None;
            self.ai_send();
        } else {
            self.ai_end_turn(&message);
        }
    }

    /// The request is over: its turn goes to the chat (`AddChatTurn`)
    fn ai_end_turn(&mut self, message: &str) {
        let ai = &mut self.ai;
        let files: Vec<&str> = ai.attached.iter().map(|a| a.name.as_str()).collect();
        let with = if files.is_empty() { String::new() } else { format!(" [attached: {}]", files.join(", ")) };
        let mut turn = format!("User: {}{with}\nAssistant: {message}", ai.prompt);
        for s in &ai.steps {
            turn.push_str("\n  ");
            turn.push_str(s);
        }
        ai.chat.push(turn);
        while ai.chat.len() > MAX_CHAT {
            ai.chat.remove(0);
        }
        ai.status = ai.since.map_or(String::new(), |t| format!("Done in {:.1} s", t.elapsed().as_secs_f64()));
        ai.since = None;
        ai.rounds.clear();
        ai.screen = None;
        ai.undo_mark = None;
        ai.steps.clear();
    }

    fn ai_cancel(&mut self) {
        let ai = &mut self.ai;
        ai.shot_rx = None;
        ai.waiting = None;
        ai.pending = None;
        ai.log.push((Some(Who::Error), format!("× {}", "Cancelled".to_string())));
        self.ai_end_turn("(cancelled by the user)");
        self.ai.status = "Cancelled".to_string();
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

    /// The assistant's window (`fAI`), floating over the drawing.
    pub(crate) fn ai_window(&mut self, ctx: &egui::Context) {
        if !self.ai.open {
            return;
        }
        let mut open = true;
        egui::Window::new(format!("{AI_NAME} · Claude"))
            .id(egui::Id::unique("se-ai-window"))
            .open(&mut open)
            .default_size(Vec2::new(420.0, 520.0))
            .default_pos(ctx.content_rect().right_top() + Vec2::new(-760.0, 90.0))
            .show(ctx, |ui| self.ai_contents(ctx, ui));
        self.ai.open = open;
    }

    fn ai_contents(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let set = settings();
        ui.label(
            RichText::new(if set.offline {
                format!("Offline: the request is written to {}, the answer read from reply.json", offline_dir().unwrap_or_default().display())
            } else {
                format!("Model {}", set.model)
            })
            .small()
            .weak(),
        );
        // Gambas keeps this switch in its Preferences; here it is where it matters
        let j = config_dir().and_then(|d| std::fs::read_to_string(d.join("config.json")).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let mut test_mode = j.and_then(|j| j.get("AIOffline").and_then(Value::as_bool)).unwrap_or(false);
        if ui.checkbox(&mut test_mode, "Offline test mode").on_hover_text("Do not call the API: the request and the reply go through files").changed() {
            if let Err(e) = save_setting("AIOffline", json!(test_mode)) {
                self.ai.note = e;
            }
        }
        // no key: it can be given here (`fAI` asks for it)
        if set.key.is_empty() {
            ui.horizontal(|ui| {
                ui.label("API key".to_string()).on_hover_text("Claude API key. It is saved in ~/.config/sumi-e/config.json".to_string());
                ui.add(egui::TextEdit::singleline(&mut self.ai.key_input).password(true).desired_width(200.0));
                if ui.add_enabled(!self.ai.key_input.trim().is_empty(), egui::Button::new("Save".to_string())).clicked() {
                    match save_setting("AIApiKey", json!(self.ai.key_input.trim())) {
                        Ok(()) => self.ai.key_input.clear(),
                        Err(e) => self.ai.note = e,
                    }
                }
            });
        }
        egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (who, text) in &self.ai.log {
                let col = match who {
                    Some(Who::User) => Color32::from_rgb(240, 170, 120),
                    Some(Who::Step) => ui.visuals().weak_text_color(),
                    Some(Who::Error) => Color32::from_rgb(230, 120, 100),
                    _ => ui.visuals().text_color(),
                };
                if *who != Some(Who::Step) {
                    ui.add_space(4.0);
                }
                ui.label(RichText::new(text).color(col));
            }
            if let Some(s) = self.ai.since.filter(|_| self.ai.waiting.is_some() || self.ai.shot_rx.is_some()) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Waiting for the assistant… {} s", s.elapsed().as_secs()));
                });
            }
        });
        if !self.ai.status.is_empty() {
            ui.label(RichText::new(&self.ai.status).small().weak());
        }
        ui.separator();
        // the questions of a script: the steps wait for the answer
        if let Some((_, qs)) = &self.ai.pending {
            let mut answer = None;
            egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(4.0).inner_margin(6).show(ui, |ui| {
                for q in qs {
                    ui.label(RichText::new(q).strong());
                }
                ui.horizontal(|ui| {
                    if ui.button("Allow".to_string()).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Don't allow".to_string()).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                if let Some((script, _)) = self.ai.pending.take() {
                    self.ai_run_script(ctx, &script, a);
                }
            }
        }
        let busy = self.ai_busy();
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
                            ui.label(&a.name).on_hover_text(a.path.display().to_string());
                            if ui.small_button("×").on_hover_text("Remove".to_string()).clicked() {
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
        // Enter sends, Shift+Enter is a new line (`fAI`)
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
        let r = ui.add_enabled(
            !busy,
            egui::TextEdit::multiline(&mut self.ai.input).desired_rows(3).desired_width(f32::INFINITY).hint_text("Write what to model and press Enter".to_string()).id(egui::Id::unique("ai-input")),
        );
        let mut send = false;
        if !busy && self.ai.refocus {
            self.ai.refocus = false;
            r.request_focus();
        }
        if r.has_focus() && enter {
            // the Enter typed went into the text: out again
            if self.ai.input.ends_with('\n') {
                self.ai.input.pop();
            }
            send = true;
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy && !self.ai.input.trim().is_empty(), egui::Button::new("Send".to_string())).clicked() {
                send = true;
            }
            if ui.add_enabled(!busy, egui::Button::new("Attach a file".to_string())).on_hover_text("Images and PDF".to_string()).clicked() {
                let picked = rfd::FileDialog::new().add_filter("Images and PDF".to_string(), &ATTACH_EXT).pick_files().unwrap_or_default();
                for p in picked {
                    self.ai_attach(&p);
                }
            }
            ui.checkbox(&mut self.ai.with_view, "Send the view".to_string())
                .on_hover_text("A picture of the window as you see it goes with your message, so the assistant sees what you mean".to_string());
            if busy && ui.button("Cancel".to_string()).clicked() {
                self.ai_cancel();
            }
            if !busy && ui.button("New chat".to_string()).clicked() {
                let ai = &mut self.ai;
                ai.chat.clear();
                ai.log.clear();
                ai.attach.clear();
                ai.note.clear();
                ai.status.clear();
            }
        });
        if send {
            self.ai.refocus = true;
            self.ai_ask(ctx);
        }
    }
}

/// The window's picture as a PNG for the model: no wider than 1568 px (what the API looks at without scaling).
fn window_png(img: &egui::ColorImage) -> Option<Attachment> {
    let [w, h] = img.size;
    let rgba = image::RgbaImage::from_raw(w as u32, h as u32, img.as_raw().to_vec())?;
    let k = (1568.0 / w.max(h) as f32).min(1.0);
    let rgba = if k < 1.0 { image::imageops::resize(&rgba, (w as f32 * k) as u32, (h as f32 * k) as u32, image::imageops::FilterType::Triangle) } else { rgba };
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba).to_rgb8().write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(Attachment::png("window.png", out.into_inner()))
}

/// The script in a whole API answer (`AIClient.ParseResponse`).
fn parse_api(body: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "Unexpected answer from the server".to_string())?;
    if v["type"] == "error" {
        return Err(v["error"]["message"].as_str().unwrap_or("error").to_string());
    }
    if v["stop_reason"] == "refusal" {
        return Err("The model declined this request.".to_string());
    }
    if v["stop_reason"] == "max_tokens" {
        return Err("The answer was cut off (too long). Try a smaller request.".to_string());
    }
    let text: String = v["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    script_from_text(&text)
}

/// The JSON between the first { and the last } (`ScriptFromText`).
fn script_from_text(text: &str) -> Result<Value, String> {
    let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) else {
        return Err(format!("The answer has no script: {}", text.chars().take(300).collect::<String>()));
    };
    if b < a {
        return Err("The answer has no script".to_string());
    }
    let v: Value = serde_json::from_str(&text[a..=b]).map_err(|_| format!("The script is not valid JSON: {}", text.chars().take(300).collect::<String>()))?;
    if !v["steps"].is_null() && !v["steps"].is_array() {
        return Err("The script steps are not a list".to_string());
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_read_from_answers() {
        let s = script_from_text("Sure:\n```json\n{\"message\": \"ok\", \"steps\": [{\"tool\": \"drawing_info\"}]}\n```").unwrap();
        assert_eq!(s["steps"][0]["tool"], "drawing_info");
        assert!(script_from_text("no script").is_err());
        assert!(script_from_text("{\"steps\": 3}").is_err());
        let api = json!({"type": "message", "stop_reason": "end_turn", "content": [{"type": "text", "text": "{\"message\": \"hi\", \"steps\": []}"}]});
        assert_eq!(parse_api(&api.to_string()).unwrap()["message"], "hi");
        let cut = json!({"type": "message", "stop_reason": "max_tokens", "content": []});
        assert!(parse_api(&cut.to_string()).unwrap_err().contains("cut off"));
    }

    /// The system prompt is Gambas' API with the schemas of the tools there are
    #[test]
    fn the_system_prompt_lists_the_tools() {
        let s = system_prompt();
        assert!(s.contains("modeling assistant of sumi-e"));
        let schemas = &s[s.find("## Tool schemas").unwrap()..];
        let v: Value = serde_json::from_str(schemas.trim_start_matches("## Tool schemas").trim()).unwrap();
        assert!(v.as_array().unwrap().iter().any(|t| t["name"] == "add_entities"));
        let body = request_body("claude-opus-5-5", "medium", json!("hola"));
        assert_eq!((body["fallbacks"].as_str(), body["max_tokens"].as_u64()), (Some("default"), Some(16000)));
        assert!(request_body("other", "low", json!("x"))["fallbacks"].is_null());
    }

    #[test]
    fn attached_files_become_content_blocks() {
        let dir = std::env::temp_dir().join(format!("sumi-e-attach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("plano.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\nxx").unwrap();
        let txt = dir.join("lista.csv");
        std::fs::write(&txt, "a;b\n2;3\n").unwrap();
        let bad = dir.join("x.exe");
        std::fs::write(&bad, b"MZ").unwrap();
        let b = Attachment::read(&png).unwrap().block();
        assert_eq!((b["type"].as_str(), b["source"]["data"].as_str()), (Some("image"), Some("iVBORw0KGgp4eA==")));
        let b = Attachment::read(&txt).unwrap().block();
        assert_eq!(b["source"]["type"], "text");
        assert!(Attachment::read(&bad).unwrap_err().contains("x.exe"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
