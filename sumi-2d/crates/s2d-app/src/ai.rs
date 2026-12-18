//! Caddy, el asistente de dibujo (el `fAI` y `AIClient` de GambasCAD): el usuario pide con palabras, el modelo responde
//! con un guion `{message, steps: [{tool, input}], continue}` que se ejecuta sobre el dibujo (`ai_tools`); con
//! `continue` los resultados, y las imágenes que hizo view_drawing, vuelven para otra ronda (a lo sumo seis por
//! pedido). Todas las rondas de un pedido son un solo paso de deshacer. Borrar, o cambiar muchas entidades, pregunta
//! primero al usuario.
//!
//! En línea llama a la API con la clave de `config.json` (`AIApiKey`, si no `ANTHROPIC_API_KEY`), el modelo `AIModel` y
//! el esfuerzo `AIEffort`. Sin conexión (`AIOffline`, o sin clave) el pedido se escribe en `<settings>/ai`
//! (`request.json`, `prompt.txt`, los archivos e imágenes adjuntos en `attachments/`) y la respuesta se lee de
//! `reply.json` (luego renombrado `reply.done.json`), con `say.txt` para novedades mientras tanto, como Gambas.
//! Se pueden adjuntar imágenes, PDF y archivos de texto (Adjuntar…, o soltados en la ventana), y enviar con el mensaje
//! una imagen de la ventana ("Enviar la vista").
//! La ventana flota sobre el dibujo, como la de sumi-designer.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use egui::{Color32, RichText, Vec2};
use serde_json::{json, Map, Value};

use crate::ai_tools;
use crate::app::App;
use crate::i18n::{subst, tf, tr};
use crate::settings::config_dir;

/// El nombre del asistente (`fAI.AIName`)
pub const AI_NAME: &str = "Caddy";
const API_URL: &str = "https://api.anthropic.com/v1/messages";
/// Los límites de `AIClient`
const MAX_TOKENS: u32 = 16_000;
const MAX_ROUNDS: usize = 6;
const MAX_CHAT: usize = 20;
const MAX_RESULT_CHARS: usize = 12_000;
/// Modelos que toman las alternativas del servidor (`AIClient.FallbackModels`)
const FALLBACK_MODELS: [&str; 4] = ["claude-fable-5-1", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5"];
/// La API del programa para el modelo (el `ai-api.md` de GambasCAD, tal cual)
const API_MD: &str = include_str!("../res/ai-api.md");

/// Los ajustes que el asistente toma de `config.json` (los nombres de Gambas), leídos cada vez: otra ventana puede
/// cambiarlos.
struct AiSettings {
    model: String,
    key: String,
    effort: String,
    offline: bool,
}

// El contenido de `config.json` (objeto vacío si falta o no se lee).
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

/// Guarda la clave de la API en `config.json` (`AIApiKey`), con el resto del archivo como estaba
fn save_key(key: &str) -> Result<(), String> {
    let dir = config_dir().ok_or("No configuration folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("config.json");
    let mut map = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Map<String, Value>>(&t).ok()).unwrap_or_default();
    map.insert("AIApiKey".into(), json!(key.trim()));
    std::fs::write(&path, serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

// La carpeta del modo sin conexión: `ai` en la carpeta de configuración.
fn offline_dir() -> Option<PathBuf> {
    config_dir().map(|c| c.join("ai"))
}

// Lo que se espera: la respuesta de la API (por un canal, de otro hilo) o el archivo `reply.json` del modo sin conexión.
enum Waiting {
    Online(Receiver<Result<String, String>>),
    Offline,
}

/// Quién escribió una línea de la ventana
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
    /// La conversación como la lee el modelo (`AIClient.$aChat`)
    chat: Vec<String>,
    /// Las rondas de este pedido hasta ahora (`$aRounds`)
    rounds: Vec<String>,
    /// Las líneas de pasos de este pedido, para el chat
    steps: Vec<String>,
    /// El largo del historial de deshacer cuando empezó este pedido: sus rondas pasan a ser un solo paso de deshacer
    undo_mark: Option<usize>,
    prompt: String,
    waiting: Option<Waiting>,
    since: Option<Instant>,
    last_poll: Option<Instant>,
    /// Archivos para el próximo pedido, y los del pedido en curso (enviados con cada una de sus rondas)
    attach: Vec<Attachment>,
    attached: Vec<Attachment>,
    note: String,
    /// Las imágenes que hizo view_drawing en esta ronda, para la siguiente
    views: Vec<Attachment>,
    /// La ventana como la ve el usuario, enviada con el pedido ("Enviar la vista"): pedida, y cuando llega
    with_view: bool,
    shot_rx: Option<Receiver<std::sync::Arc<egui::ColorImage>>>,
    screen: Option<Attachment>,
    /// Un guion que espera la respuesta del usuario a sus preguntas
    pending: Option<(Value, Vec<String>)>,
    /// Bajo el registro: la ronda, el tiempo que tomó
    status: String,
    key_input: String,
    /// La entrada tenía el teclado cuando salió el pedido: lo recupera cuando llega la respuesta
    refocus: bool,
}

/// Un archivo adjunto a un pedido: una imagen o un PDF que ve el modelo, o un archivo de texto que lee.
#[derive(Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub path: PathBuf,
    /// image/png, image/jpeg, image/gif, image/webp, application/pdf, o text/plain
    pub media: &'static str,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

/// Las extensiones que toma el asistente
const ATTACH_EXT: [&str; 13] = ["png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "csv", "md", "json", "xml", "dxf", "log"];
/// Los límites de la API: imágenes 5 MB, un PDF 32 MB (`MaxPdfBytes`), texto lo que quepa
const IMAGE_MAX: usize = 5 * 1024 * 1024;
const FILE_MAX: usize = 32 * 1024 * 1024;

impl Attachment {
    /// Lee un archivo para adjuntar, o por qué no se puede.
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

    fn png(name: &str, bytes: Vec<u8>) -> Attachment {
        Attachment { name: name.to_string(), path: PathBuf::from(name), media: "image/png", bytes: bytes.into() }
    }

    /// El bloque de contenido que toma la API para él.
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

/// Lo que se le dice al modelo: la API de GambasCAD, lo que tiene esta versión y los esquemas de las herramientas
pub fn system_prompt() -> String {
    let mut s = API_MD.replace("GambasCAD", "sumi-2d");
    s.push_str("\n\n## In this version\n\n");
    s.push_str(
        "Entity data: LWPOLYLINE comes with `closed` and `bulges`, as add_entities takes them (not iparam and fparam); MTEXT with \
         `attachment` (DXF 71: 7 bottom left, 8 bottom center, 9 bottom right...); dimensions with `measure` (degrees for angles) and \
         their definition points 10 to 16 in `p`; INSERT with `block`, `scale`, `rotation` and `attribs`; other types with their `bbox`.\n",
    );
    s.push_str("\n\n## Tool schemas\n\n");
    s.push_str(&ai_tools::schemas().to_string());
    s
}

/// El cuerpo del pedido (`AIClient.RequestBody`)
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
    // El texto del usuario con el contexto del dibujo (qué está abierto, capas, selección) como JSON.
    fn user_content(&mut self) -> String {
        let context = self.doc.as_mut().map_or_else(|| json!({"open": false}), ai_tools::context);
        let ai = &self.ai;
        let mut s = String::new();
        if !ai.chat.is_empty() {
            s.push_str("Conversation so far:\n");
            s.push_str(&ai.chat.join("\n"));
            s.push_str("\n\n");
        }
        s.push_str("Drawing context (JSON):\n");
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
            if !ai.views.is_empty() {
                let names: Vec<&str> = ai.views.iter().map(|a| a.name.as_str()).collect();
                s.push_str(&format!("\n\nThe images {} (above) are what your view_drawing steps showed, in that order.", names.join(", ")));
            }
            if ai.rounds.len() >= MAX_ROUNDS - 1 {
                s.push_str("\n\nThis is your last round: finish now, without continue.");
            }
        }
        s
    }

    /// Lo que va con esta ronda: los archivos del usuario, la ventana, las vistas de la última ronda.
    fn round_files(&self) -> Vec<&Attachment> {
        self.ai.attached.iter().chain(self.ai.screen.as_ref()).chain(self.ai.views.iter()).collect()
    }

    /// Envía una ronda: a la API, o a la carpeta sin conexión.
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
            // los archivos a su lado, tal cual, para quien responda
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
                        .unwrap_or_else(|| subst("HTTP error &1", &[&code])))
                }
                Err(e) => Err(format!("{}: {e}", tr("Connection error"))),
            };
            let _ = tx.send(out);
        });
        self.ai.waiting = Some(Waiting::Online(rx));
    }

    /// Empieza un pedido: lo que escribió el usuario, con los archivos y quizá la ventana.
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
        ai.views.clear();
        ai.rounds.clear();
        ai.steps.clear();
        ai.undo_mark = None;
        ai.since = Some(Instant::now());
        let mut shown = ai.prompt.clone();
        for a in &ai.attached {
            shown.push_str(&format!("\n  + {}", a.name));
        }
        if ai.with_view {
            shown.push_str(&format!("\n  + {}", tr("the view")));
        }
        ai.log.push((Some(Who::User), shown));
        ai.input.clear();
        let set = settings();
        ai.status = if set.offline {
            subst("Offline: waiting for &1", &[&offline_dir().unwrap_or_default().join("reply.json").display()])
        } else {
            subst("Sending to &1, waiting for the answer...", &[&set.model])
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

    fn ai_busy(&self) -> bool {
        self.ai.waiting.is_some() || self.ai.shot_rx.is_some() || self.ai.pending.is_some()
    }

    /// Revisa si llegó la respuesta (cada cuadro mientras se espera).
    pub(crate) fn ai_poll(&mut self, ctx: &egui::Context) {
        // la imagen de la ventana: cuando llega, el pedido sale con ella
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
                Err(_) => Some(Err(tr("Connection error"))),
            },
            Waiting::Offline => {
                if self.ai.last_poll.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
                    return;
                }
                self.ai.last_poll = Some(Instant::now());
                let dir = offline_dir().unwrap_or_default();
                // novedades mientras trabaja
                if let Ok(say) = std::fs::read_to_string(dir.join("say.txt")) {
                    let _ = std::fs::remove_file(dir.join("say.txt"));
                    let say = say.trim().to_string();
                    if !say.is_empty() {
                        self.ai.log.push((Some(Who::Assistant), format!("{AI_NAME}: {say}")));
                    }
                }
                let f = dir.join("reply.json");
                // un archivo que se está escribiendo espera a la próxima revisión
                let fresh = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|e| e < Duration::from_millis(400));
                if fresh {
                    return;
                }
                match std::fs::read_to_string(&f) {
                    Ok(text) => {
                        let _ = std::fs::remove_file(dir.join("reply.done.json"));
                        let _ = std::fs::rename(&f, dir.join("reply.done.json"));
                        let v: Option<Value> = serde_json::from_str(&text).ok();
                        // una respuesta completa de la API se lee como la del servidor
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
                // lo que necesita el sí del usuario se pregunta primero; los pasos esperan la respuesta
                let questions: Vec<String> = match &self.doc {
                    Some(doc) => script["steps"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|s| ai_tools::question(doc, s["tool"].as_str().unwrap_or(""), &s["input"]))
                        .collect(),
                    None => vec![],
                };
                if questions.is_empty() {
                    self.ai_run_script(&script, false);
                } else {
                    self.ai.pending = Some((script, questions));
                    self.ai.status.clear();
                }
            }
        }
    }

    /// Ejecuta los pasos del guion (`AIClient.RunScript`), luego envía la próxima ronda o termina el pedido.
    fn ai_run_script(&mut self, script: &Value, allowed: bool) {
        let message = script["message"].as_str().unwrap_or("").to_string();
        let mut results = String::new();
        self.ai.views.clear();
        let steps = script["steps"].as_array().cloned().unwrap_or_default();
        if !steps.is_empty() {
            match self.doc.as_mut() {
                None => self.ai.log.push((Some(Who::Error), format!("× {}", tr("No drawing open")))),
                Some(doc) => {
                    let mark = *self.ai.undo_mark.get_or_insert(doc.undo_len());
                    let mut n = 0;
                    let mut created = vec![];
                    for s in &steps {
                        let Some(tool) = s["tool"].as_str() else {
                            self.ai.log.push((Some(Who::Step), format!("  × {}", tr("Invalid step"))));
                            continue;
                        };
                        let out = ai_tools::run(doc, tool, &s["input"], allowed);
                        let good = out.result["ok"] == json!(true);
                        let line = format!("{tool}: {}", ai_tools::summary(&out.result));
                        // la fuente de la pantalla no tiene marcas de verificación: un punto o una cruz allí, las marcas de Gambas en el chat
                        self.ai.log.push((Some(if good { Who::Step } else { Who::Error }), format!("  {} {line}", if good { "·" } else { "×" })));
                        self.ai.steps.push(format!("{} {line}", if good { "✓" } else { "✗" }));
                        if let Some(c) = out.result["created"].as_array() {
                            created.extend(c.iter().filter_map(|v| v.as_str().and_then(|h| u64::from_str_radix(h, 16).ok())).map(s2d_core::Handle));
                        }
                        let r = out.result.to_string();
                        results.push_str(&format!("{tool}: {}\n", r.chars().take(MAX_RESULT_CHARS).collect::<String>()));
                        if let Some(png) = out.image {
                            n += 1;
                            self.ai.views.push(Attachment::png(&format!("view-{}.png", self.ai.rounds.len() * 10 + n), png));
                        }
                    }
                    // todo lo que hizo el pedido hasta ahora: un paso de deshacer
                    let mut name: String = self.ai.prompt.replace('\n', " ").trim().chars().take(40).collect();
                    if self.ai.prompt.chars().count() > 40 {
                        name.push_str("...");
                    }
                    doc.merge_undo(mark, &format!("{}: {name}", tr("Assistant")));
                    self.ai_show(&created);
                }
            }
        }
        if script["continue"].as_bool() == Some(true) && self.ai.rounds.len() + 1 < MAX_ROUNDS {
            self.ai.rounds.push(format!("Round {}: {message}\n{results}", self.ai.rounds.len() + 1));
            self.ai.status = subst("Round &1 of &2", &[&(self.ai.rounds.len() + 1), &MAX_ROUNDS]);
            self.ai.screen = None;
            self.ai_send();
        } else {
            self.ai_end_turn(&message);
        }
    }

    /// Lo que el asistente hizo fuera de vista: la vista muestra todo el dibujo
    fn ai_show(&mut self, created: &[s2d_core::Handle]) {
        let size = self.view_size;
        let Some(doc) = self.doc.as_mut() else { return };
        let Some(b) = doc.drawing.blocks.get(&doc.sheet_block()) else { return };
        let made = created.iter().filter_map(|h| b.entities.get(h)).filter_map(|e| ai_tools::entity_box(doc, e)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (Some((lo, hi)), Some(v)) = (made, doc.views.get(&doc.sheet)) else { return };
        let (a, b) = (v.to_world(glam::DVec2::new(0.0, size.y), size), v.to_world(glam::DVec2::new(size.x, 0.0), size));
        let seen = lo.x >= a.x && lo.y >= a.y && hi.x <= b.x && hi.y <= b.y;
        // demasiado chico para verse también está fuera de vista
        let tiny = (hi - lo).max_element() * v.zoom < 4.0;
        if !seen || tiny {
            let sheet = doc.sheet;
            doc.views.remove(&sheet);
            self.window = None;
        }
    }

    /// El pedido terminó: su turno pasa al chat (`AddChatTurn`)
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
        ai.status = ai.since.map_or(String::new(), |t| subst("Done in &1 s", &[&format!("{:.1}", t.elapsed().as_secs_f64())]));
        ai.since = None;
        ai.rounds.clear();
        ai.views.clear();
        ai.screen = None;
        ai.undo_mark = None;
        ai.steps.clear();
    }

    // Cancela el pedido en curso: deja de esperar y cierra la ronda sin cambios nuevos.
    fn ai_cancel(&mut self) {
        let ai = &mut self.ai;
        ai.shot_rx = None;
        ai.waiting = None;
        ai.pending = None;
        ai.log.push((Some(Who::Error), format!("× {}", tr("Cancelled"))));
        self.ai_end_turn("(cancelled by the user)");
        self.ai.status = tr("Cancelled");
    }

    /// Agrega un archivo al próximo pedido (una vez), o dice por qué no se puede.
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

    /// La ventana del asistente (`fAI`), flotando sobre el dibujo.
    pub(crate) fn ai_window(&mut self, ctx: &egui::Context) {
        if !self.ai.open {
            return;
        }
        let mut open = true;
        egui::Window::new(format!("{AI_NAME} · {}", tr("AI assistant")))
            .id(egui::Id::unique("ai-window"))
            .open(&mut open)
            .default_size(Vec2::new(420.0, 520.0))
            .default_pos(ctx.content_rect().right_top() + Vec2::new(-760.0, 90.0))
            .show(ctx, |ui| self.ai_contents(ctx, ui));
        self.ai.open = open;
    }

    // El contenido de la ventana: el registro del chat, las preguntas pendientes, los adjuntos y la entrada de texto.
    fn ai_contents(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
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
        // sin clave: se puede dar aquí (`fAI` la pide)
        if set.key.is_empty() {
            ui.horizontal(|ui| {
                ui.label(tr("API key")).on_hover_text(tr("Claude API key. It is saved in ~/.config/sumi-2d/config.json"));
                ui.add(egui::TextEdit::singleline(&mut self.ai.key_input).password(true).desired_width(200.0));
                if ui.add_enabled(!self.ai.key_input.trim().is_empty(), egui::Button::new(tr("Save"))).clicked() {
                    match save_key(&self.ai.key_input) {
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
                    ui.label(tf("Waiting for the assistant… {0} s", &[&s.elapsed().as_secs()]));
                });
            }
        });
        if !self.ai.status.is_empty() {
            ui.label(RichText::new(&self.ai.status).small().weak());
        }
        ui.separator();
        // las preguntas de un guion: los pasos esperan la respuesta
        if let Some((_, qs)) = &self.ai.pending {
            let mut answer = None;
            egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(4.0).inner_margin(6).show(ui, |ui| {
                for q in qs {
                    ui.label(RichText::new(q).strong());
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Allow")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(tr("Don't allow")).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                if let Some((script, _)) = self.ai.pending.take() {
                    self.ai_run_script(&script, a);
                }
            }
        }
        let busy = self.ai_busy();
        // los archivos soltados en el programa con la ventana abierta se adjuntan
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
                            if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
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
        // Enter envía, Mayús+Enter es una línea nueva (`fAI`)
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
        let r = ui.add_enabled(
            !busy,
            egui::TextEdit::multiline(&mut self.ai.input).desired_rows(3).desired_width(f32::INFINITY).hint_text(tr("Write what to draw and press Enter")).id(egui::Id::unique("ai-input")),
        );
        let mut send = false;
        if !busy && self.ai.refocus {
            self.ai.refocus = false;
            r.request_focus();
        }
        if r.has_focus() && enter {
            // el Enter tecleado entró en el texto: se saca otra vez
            if self.ai.input.ends_with('\n') {
                self.ai.input.pop();
            }
            send = true;
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy && !self.ai.input.trim().is_empty(), egui::Button::new(tr("Send"))).clicked() {
                send = true;
            }
            if ui.add_enabled(!busy, egui::Button::new(tr("Attach a file"))).on_hover_text(tr("Images and PDF")).clicked() {
                let picked = rfd::FileDialog::new().add_filter(tr("Images and PDF"), &ATTACH_EXT).pick_files().unwrap_or_default();
                for p in picked {
                    self.ai_attach(&p);
                }
            }
            ui.checkbox(&mut self.ai.with_view, tr("Send the view"))
                .on_hover_text(tr("A picture of the window as you see it goes with your message, so the assistant sees what you mean"));
            if busy && ui.button(tr("Cancel")).clicked() {
                self.ai_cancel();
            }
            if !busy && ui.button(tr("New chat")).clicked() {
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

/// La imagen de la ventana como PNG para el modelo: no más ancha que 1568 px (lo que la API mira sin escalar).
fn window_png(img: &egui::ColorImage) -> Option<Attachment> {
    let [w, h] = img.size;
    let rgba = image::RgbaImage::from_raw(w as u32, h as u32, img.as_raw().to_vec())?;
    let k = (1568.0 / w.max(h) as f32).min(1.0);
    let rgba = if k < 1.0 { image::imageops::resize(&rgba, (w as f32 * k) as u32, (h as f32 * k) as u32, image::imageops::FilterType::Triangle) } else { rgba };
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba).to_rgb8().write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(Attachment::png("window.png", out.into_inner()))
}

/// El guion de una respuesta completa de la API (`AIClient.ParseResponse`).
fn parse_api(body: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| tr("Unexpected answer from the server"))?;
    if v["type"] == "error" {
        return Err(v["error"]["message"].as_str().unwrap_or("error").to_string());
    }
    if v["stop_reason"] == "refusal" {
        return Err(tr("The model declined this request."));
    }
    if v["stop_reason"] == "max_tokens" {
        return Err(tr("The answer was cut off (too long). Try a smaller request."));
    }
    let text: String = v["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    script_from_text(&text)
}

/// El JSON entre la primera { y la última } (`ScriptFromText`).
fn script_from_text(text: &str) -> Result<Value, String> {
    let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) else {
        return Err(format!("{}: {}", tr("The answer has no script"), text.chars().take(300).collect::<String>()));
    };
    if b < a {
        return Err(tr("The answer has no script"));
    }
    let v: Value = serde_json::from_str(&text[a..=b]).map_err(|_| format!("{}: {}", tr("The script is not valid JSON"), text.chars().take(300).collect::<String>()))?;
    if !v["steps"].is_null() && !v["steps"].is_array() {
        return Err(tr("The script steps are not a list"));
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

    /// El prompt del sistema es la API de Gambas para sumi-2d, con los esquemas de las herramientas que hay
    #[test]
    fn the_system_prompt_names_sumi_2d_and_its_tools() {
        let s = system_prompt();
        assert!(s.contains("drawing assistant of sumi-2d") && !s.contains("GambasCAD"));
        let schemas = &s[s.find("## Tool schemas").unwrap()..];
        let v: Value = serde_json::from_str(schemas.trim_start_matches("## Tool schemas").trim()).unwrap();
        assert!(v.as_array().unwrap().iter().any(|t| t["name"] == "add_entities"));
        let body = request_body("claude-opus-5-5", "medium", json!("hola"));
        assert_eq!((body["fallbacks"].as_str(), body["max_tokens"].as_u64()), (Some("default"), Some(16000)));
        assert!(request_body("other", "low", json!("x"))["fallbacks"].is_null());
    }

    #[test]
    fn attached_files_become_content_blocks() {
        let dir = std::env::temp_dir().join(format!("sumi-2d-attach-{}", std::process::id()));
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
