//! The assistant's tools for what is not the entities of a Model: the scenes and what is put in them, environments,
//! people, sounds, materials, coats, finishes, textures and the asset library. What the tabs of the window do, done
//! on the design; none of it is in Undo, as in the window, so deleting asks first (`question`).

use std::path::{Path, PathBuf};

use glam::DVec3;
use se_core::figure::Person;
use se_core::scene::{Billboard, Environment, Light, LightKind, PlacedFigure, PlacedSound, Placement, SavedCamera, Scene, SoundClip, SoundMix, Sprite};
use se_core::scene_rows::{self as rows, Names, Row};
use se_core::texture::{self, Texture, Val};
use se_core::Design;
use serde_json::{json, Map, Value};
use sumi_file::library::Library;
use sumi_file::model::{Finish, Material};
use sumi_file::pack::Places;

use crate::ai_tools::{index, need, point, round, strings, Session, ToolSpec};

/// Where the libraries are, for the tools that read or write them.
pub struct Env {
    pub places: Places,
    pub project_dir: Option<PathBuf>,
    pub library: Library,
}

impl Default for Env {
    fn default() -> Self {
        Env { places: Places::default(), project_dir: None, library: sumi_file::library::defaults() }
    }
}

pub const TOOLS: &[ToolSpec] = &[
    // scenes
    ("list_scenes", "Every scene with its settings and what is put in it (each item with its number, type, name and properties), and the environments.", "scene:s:Only this one", ""),
    ("set_scene", "Create, rename, delete, make current or set up a scene.", "name:s:Default, the current scene;create:b;rename:s;delete:b;current:b;shadows:b;reflections:b;emissive:b;lines:b:Lines and edges are drawn;ground_height:n;grass_area:a:[x0, z0, x1, z1], empty for everywhere;environment:s:Name of the environment it uses;section:o:{on, axis X Y or Z, at, flip}", ""),
    ("add_scene_item", "Put something in a scene. props are the properties list_scenes shows (x, y, z, rx, ry, rz, sx, sy, sz, color #rrggbb, intensity, height, path as \"x z; x z\", speed, loop, heading, reach, kind everywhere/point/zone, cone, conegain...).", "scene:s;type:s:model, sun, point_light, camera, billboard, sound or person;what:s:The Model, sound, person or picture file it is;name:s;props:o;eye:p:For a camera, default the view;target:p;lens:n:mm", "type"),
    ("set_scene_item", "Change an item of a scene by its name or number: any property list_scenes shows.", "scene:s;item:s:Name or number;props:o;eye:p:For a camera;target:p;lens:n;view:b:For a camera, make the scene's view this camera", "item"),
    ("remove_scene_item", "Take an item out of a scene.", "scene:s;item:s:Name or number", "item"),
    ("set_scene_view", "Where a scene's own view looks from.", "scene:s;eye:p;target:p;lens:n:mm, 8 to 300", ""),
    ("set_sun", "Place the scene's sun by solar time and date.", "scene:s;light:s:Name of the sun, default the one that is on;hour:n:0 to 24;day:s:day/month;latitude:n:South negative;north:n:Degrees clockwise from -Z;preset:s:morning, noon, dusk or night", ""),
    ("set_environment", "Create, rename, delete or change an environment (what surrounds the scenes that use it).", "name:s:Default, the current scene's;create:b;rename:s;delete:b;kind:s:color, sky or photo;background:s:#rrggbb;photo:s:File;rotation:n;span:n;horizon:n;light:n;ambient:n;ambient_color:s;exposure:n;clouds:n;rain:n;snow:n;fog:n;wind:n:km/h;wind_direction:n;wind_gust:n;ground:b;ground_color:s;ground_texture:s;ground_fade:n;grass:b;grass_color:s;grass_density:n;grass_height:n", ""),
    // people and sounds
    ("list_people", "The people of the asset library (.person files), and the design's sprites.", "", ""),
    ("set_person", "Create, change or delete a person of the asset library. Put them in a scene with add_scene_item type person.", "name:s;create:b;rename:s;delete:b;height:n:Meters;skin:s:#rrggbb;shirt:s;trousers:s;shoes:s", "name"),
    ("set_sprite", "Add, rename or delete an entry of the design's sprite list.", "name:s;create:b;rename:s;delete:b", "name"),
    ("list_sounds", "The design's sounds and the mix.", "", ""),
    ("set_sound", "Add (with file), change or delete a sound of the design. Put it in a scene with add_scene_item type sound.", "name:s;file:s:A wav, ogg, mp3 or flac;rename:s;delete:b;group:s:Ambience, Music, Effects or Voices;loop:b;volume:n:0 to 1;fade_in:n:Seconds;fade_out:n", "name"),
    ("set_mix", "The master volume and the four groups.", "master:n;volumes:a:4 numbers;mutes:a:4 booleans", ""),
    // materials
    ("list_materials", "The design's materials, coats and finishes, and the names in the library.", "", ""),
    ("set_material", "Create, change or delete a material of the design; a library name comes with its values. With ids, give it to those closed meshes (empty name takes it away).", "name:s;create:b;rename:s;delete:b;category:s;density:n;conductivity:n;specificheat:n;e:n;g:n;strength:n;texture:s;color:s:#rrggbb;ids:ids", "name"),
    ("set_coat", "Create, change or delete a coat (one layer applied on faces).", "name:s;create:b;rename:s;delete:b;kind:s:render, screed, tiles, membrane, insulation, paint, primer, paper, varnish, cladding or other;material:s;thickness:n;texture:s;color:s", "name"),
    ("set_finish", "Create, change or delete a finish: coats listed from the face outward.", "name:s;create:b;rename:s;delete:b;layers:a:Coat names", "name"),
    // textures
    ("list_textures", "The design's textures and the ones in the library.", "query:s", ""),
    ("set_texture", "A texture of the design: create one, bring one from the library by name, change it, rename, duplicate, delete, keep it in the library, or give it to entities (ids, or all).", "name:s;create:b;rename:s;duplicate:b;delete:b;save_to_library:b;set:o:{baseColorFactor [r,g,b,a], roughnessFactor, metallicFactor, emissiveFactor [r,g,b], alphaMode, tileSize, tileRotation, effect WATER/FIRE/NONE, flameHeight, baseColorTexture file...};ids:ids:Entities that get it;all:b;remove:b:With ids, they go back to their color", ""),
    ("import_textures", "Bring textures into the library from a folder of maps, a zip, a glTF or an .mtl.", "file:s:Full path", "file"),
    // assets
    ("search_assets", "Search the asset library (furniture, lamps, trees, people).", "query:s;category:s;limit:i", ""),
    ("insert_asset", "Place an asset of the library in the current Model.", "asset:s:Its name or path;at:p;rotation:n:Degrees around the vertical;scale:n", "asset"),
    ("set_asset", "Change what the library says about an asset.", "asset:s;name:s;description:s;tags:a;license:s;author:s;unit:s:m, cm, mm, in or ft;up_axis:s:Y or Z;placement:s", "asset"),
    ("import_assets", "Copy model files (glb, gltf, obj, stl) into the asset library.", "files:a:Full paths;category:s:Folder, as Furniture/Seating", "files"),
    ("export_pack", "A zip of the assets that match, with their files.", "file:s:The .zip to write;query:s;category:s", "file"),
];

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// "#rrggbb" or a number.
fn colour(v: &Value) -> Option<i64> {
    match v {
        Value::String(s) => i64::from_str_radix(s.trim().trim_start_matches('#'), 16).ok().map(|c| c & 0xFF_FFFF),
        _ => v.as_i64(),
    }
}

fn hex(c: i64) -> String {
    format!("#{:06X}", c & 0xFF_FFFF)
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn scene_at(t: &Session, input: &Value) -> Result<usize, String> {
    let n = t.d.scenes.scenes.len();
    match text(input, "scene") {
        Some(name) => t.d.scenes.scenes.iter().position(|s| same(&s.name, name)).ok_or_else(|| format!("No scene {name}")),
        None if n > 0 => Ok((*t.scene).min(n - 1)),
        None => Err("The design has no scenes".into()),
    }
}

/// The people in the asset folders: their files and what is in them.
pub fn people(places: &Places) -> Vec<(PathBuf, Person)> {
    se_core::asset_lib::scan(&places.assets).into_iter().filter_map(|i| Person::load(&i.path).ok().map(|p| (i.path, p))).collect()
}

struct NameLists {
    models: Vec<(String, String)>,
    sounds: Vec<(String, String)>,
    people: Vec<(String, String)>,
}

impl NameLists {
    fn of(d: &Design, places: &Places) -> Self {
        NameLists {
            models: d.project.models.iter().map(|m| (m.id.clone(), m.name.clone())).collect(),
            sounds: d.scenes.sounds.iter().map(|c| (c.id.clone(), c.name.clone())).collect(),
            people: people(places).into_iter().map(|(f, p)| (f.to_string_lossy().into_owned(), p.name)).collect(),
        }
    }

    fn names(&self) -> Names<'_> {
        Names { models: &self.models, sounds: &self.sounds, people: &self.people }
    }
}

fn scene_json(d: &Design, sc: &Scene, n: &Names) -> Value {
    let items: Vec<Value> = rows::rows(sc)
        .into_iter()
        .enumerate()
        .map(|(k, row)| {
            let props: Map<String, Value> = rows::props(sc, row, n).into_iter().filter(|p| p.key != "name").map(|p| (p.key.to_string(), json!(p.value))).collect();
            json!({"number": k, "type": rows::kind_name(sc, row), "name": rows::name(sc, row, n), "props": props})
        })
        .collect();
    let env = d.scenes.environment(&sc.environment).map(|e| e.name.clone());
    json!({"name": sc.name, "environment": env, "shadows": sc.shadows, "reflections": sc.reflections, "emissive": sc.emissive,
        "lines": sc.show_lines, "ground_height": sc.ground_height, "grass_area": sc.grass_area,
        "section": {"on": sc.section_on, "axis": (["X", "Y", "Z"][sc.section_axis.clamp(0, 2) as usize]), "at": sc.section_at, "flip": sc.section_flip},
        "view": {"eye": rows::eye(&sc.camera).map(round), "target": sc.camera.target.map(round), "lens": round(sc.camera.lens_mm())},
        "items": items})
}

fn environment_json(e: &Environment) -> Value {
    json!({"name": e.name, "kind": (["color", "sky", "photo"][e.kind.clamp(0, 2) as usize]), "background": hex(e.background), "photo": e.photo,
        "clouds": e.clouds, "rain": e.rain, "snow": e.snow, "fog": e.fog, "wind": e.wind, "ambient": e.ambient, "exposure": e.exposure,
        "ground": e.ground, "ground_color": hex(e.ground_color), "ground_texture": e.ground_texture, "grass": e.grass})
}

/// The item of a scene by its number in `list_scenes` or its name.
fn item(sc: &Scene, input: &Value, n: &Names) -> Result<Row, String> {
    let list = rows::rows(sc);
    let v = &input["item"];
    let by_number = v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
    if let Some(k) = by_number {
        return list.get(k as usize).copied().ok_or_else(|| format!("No item {k}"));
    }
    let name = v.as_str().ok_or("item is missing")?;
    list.into_iter().find(|&r| same(&rows::name(sc, r, n), name)).ok_or_else(|| format!("No item {name} in the scene"))
}

/// Sets `props` on an item; what was refused.
fn set_props(sc: &mut Scene, row: Row, props: &Value) -> Vec<String> {
    let mut refused = Vec::new();
    for (k, v) in props.as_object().into_iter().flatten() {
        let value = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => (if *b { "Yes" } else { "No" }).to_string(),
            other => other.to_string(),
        };
        if rows::set_prop(sc, row, k, &value).is_none() {
            refused.push(format!("{k} = {value}"));
        }
    }
    refused
}

fn camera_of(o: &mut se_core::scene::Orbit, input: &Value) {
    let eye = point(&input["eye"]).map(|p| p.to_array()).unwrap_or_else(|| rows::eye(o));
    let target = point(&input["target"]).map(|p| p.to_array()).unwrap_or(o.target);
    rows::aim(o, eye, target);
    if let Some(l) = input["lens"].as_f64() {
        o.fov = rows::fov_of(l.clamp(8.0, 300.0)).clamp(5.0, 120.0);
    }
}

fn result_with(refused: Vec<String>, mut r: Value) -> Value {
    if !refused.is_empty() {
        r["problems"] = json!(format!("Refused: {}", refused.join(", ")));
    }
    r
}

fn add_item(t: &mut Session, input: &Value) -> Result<Value, String> {
    let si = scene_at(t, input)?;
    let lists = NameLists::of(t.d, &t.env.places);
    let kind = text(input, "type").ok_or("type is missing")?.to_lowercase();
    let what = text(input, "what");
    let need_what = || what.ok_or_else(|| format!("what is missing: which {kind}"));
    let find = |list: &[(String, String)], w: &str| list.iter().find(|x| same(&x.1, w)).map(|x| x.0.clone()).ok_or_else(|| format!("No {kind} {w}"));
    let sc = &mut t.d.scenes.scenes[si];
    let at = sc.camera.target;
    let at = [at[0], sc.ground_height, at[2]];
    let name = text(input, "name").map(String::from);
    let row = match kind.as_str() {
        "model" => {
            let model = find(&lists.models, need_what()?)?;
            sc.placements.push(Placement { model, ..Placement::default() });
            Row::Placement(sc.placements.len() - 1)
        }
        "sun" | "point_light" => {
            let sun = kind == "sun";
            let n = sc.lights.len() + 1;
            sc.lights.push(Light {
                name: name.clone().unwrap_or_else(|| format!("{} {n}", if sun { "Sun" } else { "Light" })),
                kind: if sun { LightKind::Sun } else { LightKind::Omni },
                position: if sun { [0.4, 1.0, 0.7] } else { [at[0], at[1] + 2.4, at[2]] },
                ..Light::default()
            });
            Row::Light(sc.lights.len() - 1)
        }
        "camera" => {
            let mut view = sc.camera;
            camera_of(&mut view, input);
            let n = sc.cameras.len() + 1;
            sc.cameras.push(SavedCamera { name: name.clone().unwrap_or_else(|| format!("Camera {n}")), view });
            Row::Camera(sc.cameras.len() - 1)
        }
        "billboard" => {
            let file = need_what()?;
            if !Path::new(file).is_file() {
                return Err(format!("No file {file}"));
            }
            let stem = Path::new(file).file_stem().map_or("Picture".to_string(), |s| s.to_string_lossy().into_owned());
            sc.billboards.push(Billboard { name: stem, image: file.to_string(), position: at, ..Billboard::default() });
            Row::Billboard(sc.billboards.len() - 1)
        }
        "sound" => {
            let w = need_what()?;
            let id = find(&lists.sounds, w)?;
            sc.sounds.push(PlacedSound { name: w.to_string(), sound: id, position: at, ..PlacedSound::default() });
            Row::Sound(sc.sounds.len() - 1)
        }
        "person" => {
            let w = need_what()?;
            let file = find(&lists.people, w)?;
            let n = sc.figures.len() + 1;
            sc.figures.push(PlacedFigure { name: format!("{w} {n}"), person: file, position: at, ..PlacedFigure::default() });
            Row::Figure(sc.figures.len() - 1)
        }
        _ => return Err("type is model, sun, point_light, camera, billboard, sound or person".into()),
    };
    let mut refused = Vec::new();
    if let Some(n) = &name {
        if rows::set_prop(sc, row, "name", n).is_none() {
            refused.push(format!("name = {n}"));
        }
    }
    refused.extend(set_props(sc, row, &input["props"]));
    // a walking person stands at the first point of its path
    if let Row::Figure(i) = row {
        if let Some(first) = sc.figures[i].path.first().copied() {
            sc.figures[i].position = first;
        }
    }
    let n = lists.names();
    let added = rows::name(sc, row, &n);
    t.d.dirty = true;
    Ok(result_with(refused, json!({"ok": true, "message": format!("{added} is in the scene")})))
}

fn set_scene(t: &mut Session, input: &Value) -> Result<Value, String> {
    let create = input["create"] == json!(true);
    let si = match text(input, "name") {
        Some(name) => match t.d.scenes.scenes.iter().position(|s| same(&s.name, name)) {
            Some(i) => i,
            None if create => {
                let mut ids: Vec<String> = (0..4).map(|_| t.d.new_id()).collect();
                ids.reverse();
                let i = t.d.scenes.add_scene(&mut || ids.pop().unwrap_or_default());
                t.d.scenes.scenes[i].name = name.to_string();
                i
            }
            None => return Err(format!("No scene {name}: use create")),
        },
        None => scene_at(t, &json!({}))?,
    };
    if input["delete"] == json!(true) {
        if t.d.scenes.scenes.len() < 2 {
            return Err("A design keeps at least one scene".into());
        }
        let gone = t.d.scenes.scenes.remove(si);
        *t.scene = (*t.scene).min(t.d.scenes.scenes.len() - 1);
        t.d.dirty = true;
        return Ok(json!({"ok": true, "message": format!("Scene {} deleted", gone.name)}));
    }
    let environment = match text(input, "environment") {
        Some(n) => Some(t.d.scenes.environments.iter().find(|e| same(&e.name, n)).map(|e| e.id.clone()).ok_or_else(|| format!("No environment {n}"))?),
        None => None,
    };
    let sc = &mut t.d.scenes.scenes[si];
    if let Some(n) = text(input, "rename") {
        sc.name = n.to_string();
    }
    let flag = |k: &str, v: &mut bool| {
        if let Some(b) = input[k].as_bool() {
            *v = b;
        }
    };
    flag("shadows", &mut sc.shadows);
    flag("reflections", &mut sc.reflections);
    flag("emissive", &mut sc.emissive);
    flag("lines", &mut sc.show_lines);
    if let Some(g) = input["ground_height"].as_f64() {
        sc.ground_height = g;
    }
    if let Some(a) = input["grass_area"].as_array() {
        sc.grass_area = (a.len() == 4).then(|| a.iter().filter_map(Value::as_f64).collect());
    }
    if let Some(id) = environment {
        sc.environment = id;
    }
    let s = &input["section"];
    if let Some(b) = s["on"].as_bool() {
        sc.section_on = b;
    }
    if let Some(a) = s["axis"].as_str().and_then(|a| ["X", "Y", "Z"].iter().position(|x| same(x, a))) {
        sc.section_axis = a as i64;
    }
    if let Some(at) = s["at"].as_f64() {
        sc.section_at = at;
    }
    if let Some(b) = s["flip"].as_bool() {
        sc.section_flip = b;
    }
    let name = sc.name.clone();
    if input["current"] == json!(true) || create {
        *t.scene = si;
    }
    t.d.dirty = true;
    Ok(json!({"ok": true, "message": format!("Scene {name}")}))
}

fn set_sun(t: &mut Session, input: &Value) -> Result<Value, String> {
    let si = scene_at(t, input)?;
    let sc = &mut t.d.scenes.scenes[si];
    let sun = match text(input, "light") {
        Some(n) => sc.lights.iter().position(|l| l.kind == LightKind::Sun && same(&l.name, n)).ok_or_else(|| format!("No sun {n}"))?,
        None => rows::the_sun(sc).ok_or("The scene has no sun: add one with add_scene_item")?,
    };
    let mut refused = Vec::new();
    for key in ["latitude", "north", "day", "hour"] {
        let value = match &input[key] {
            Value::Null => continue,
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        if rows::set_prop(sc, Row::Light(sun), key, &value).is_none() {
            refused.push(format!("{key} = {value}"));
        }
    }
    if let Some(p) = text(input, "preset") {
        let hour = match p.to_lowercase().as_str() {
            "morning" => Some(9.0),
            "noon" => Some(12.0),
            "night" => Some(22.0),
            "dusk" => rows::dusk_hour(sc),
            _ => return Err("preset is morning, noon, dusk or night".into()),
        };
        if let Some(h) = hour {
            rows::set_sun_time(sc, h, None);
        }
    }
    let said = rows::sun_text(sc);
    t.d.dirty = true;
    Ok(result_with(refused, json!({"ok": true, "message": said})))
}

fn set_environment(t: &mut Session, input: &Value) -> Result<Value, String> {
    let create = input["create"] == json!(true);
    let at = match text(input, "name") {
        Some(name) => match t.d.scenes.environments.iter().position(|e| same(&e.name, name)) {
            Some(i) => i,
            None if create => {
                let id = t.d.new_id();
                t.d.scenes.environments.push(Environment { id, name: name.to_string(), ..Environment::default() });
                t.d.scenes.environments.len() - 1
            }
            None => return Err(format!("No environment {name}: use create")),
        },
        None => {
            let si = scene_at(t, input)?;
            let id = t.d.scenes.scenes[si].environment.clone();
            t.d.scenes.environments.iter().position(|e| e.id == id).ok_or("The scene has no environment")?
        }
    };
    if input["delete"] == json!(true) {
        let id = t.d.scenes.environments[at].id.clone();
        if t.d.scenes.environments.len() < 2 || t.d.scenes.scenes.iter().any(|s| s.environment == id) {
            return Err("An environment a scene uses, or the last one, can't be deleted".into());
        }
        let gone = t.d.scenes.environments.remove(at);
        t.d.dirty = true;
        return Ok(json!({"ok": true, "message": format!("Environment {} deleted", gone.name)}));
    }
    let e = &mut t.d.scenes.environments[at];
    if let Some(n) = text(input, "rename") {
        e.name = n.to_string();
    }
    if let Some(k) = text(input, "kind") {
        e.kind = ["color", "sky", "photo"].iter().position(|x| same(x, k)).ok_or("kind is color, sky or photo")? as i64;
    }
    if let Some(p) = input["photo"].as_str() {
        e.photo = p.to_string();
    }
    if let Some(s) = input["ground_texture"].as_str() {
        e.ground_texture = s.to_string();
    }
    for (key, v) in [
        ("rotation", &mut e.rotation), ("span", &mut e.span), ("horizon", &mut e.horizon), ("light", &mut e.light), ("ambient", &mut e.ambient),
        ("exposure", &mut e.exposure), ("clouds", &mut e.clouds), ("rain", &mut e.rain), ("snow", &mut e.snow), ("fog", &mut e.fog),
        ("wind", &mut e.wind), ("wind_direction", &mut e.wind_direction), ("wind_gust", &mut e.wind_gust), ("ground_fade", &mut e.ground_fade),
        ("grass_density", &mut e.grass_density), ("grass_height", &mut e.grass_height),
    ] {
        if let Some(x) = input[key].as_f64() {
            *v = x;
        }
    }
    for (key, v) in [("background", &mut e.background), ("ambient_color", &mut e.ambient_color), ("ground_color", &mut e.ground_color), ("grass_color", &mut e.grass_color)] {
        if let Some(c) = colour(&input[key]) {
            *v = c;
        }
    }
    if let Some(b) = input["ground"].as_bool() {
        e.ground = b;
    }
    if let Some(b) = input["grass"].as_bool() {
        e.grass = b;
    }
    let name = e.name.clone();
    t.d.dirty = true;
    Ok(json!({"ok": true, "message": format!("Environment {name}")}))
}

fn set_person(t: &mut Session, input: &Value) -> Result<Value, String> {
    let name = text(input, "name").ok_or("name is missing")?;
    let found = people(&t.env.places).into_iter().find(|p| same(&p.1.name, name));
    if input["delete"] == json!(true) {
        let (file, _) = found.ok_or_else(|| format!("No person {name}"))?;
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        return Ok(json!({"ok": true, "message": format!("Person {name} deleted")}));
    }
    let new = found.is_none();
    let (file, mut p) = match found {
        Some(f) => f,
        None if input["create"] == json!(true) => (PathBuf::new(), Person { name: name.to_string(), ..Person::default() }),
        None => return Err(format!("No person {name}: use create")),
    };
    if let Some(n) = text(input, "rename") {
        p.name = n.to_string();
    }
    if let Some(h) = input["height"].as_f64() {
        p.height = h.clamp(0.3, 3.0);
    }
    for (key, v) in [("skin", &mut p.skin), ("shirt", &mut p.shirt), ("trousers", &mut p.trousers), ("shoes", &mut p.shoes)] {
        if let Some(c) = colour(&input[key]) {
            *v = c;
        }
    }
    let file = if new {
        let dir = t.env.places.assets.first().ok_or("There is no asset folder")?.join("People");
        p.save_new(&dir)?
    } else {
        p.save(&file)?;
        file
    };
    Ok(json!({"ok": true, "message": format!("Person {} ({})", p.name, file.display())}))
}

fn set_sound(t: &mut Session, input: &Value) -> Result<Value, String> {
    let name = text(input, "name").ok_or("name is missing")?;
    let file = text(input, "file");
    if let Some(f) = file.filter(|f| !Path::new(f).is_file()) {
        return Err(format!("No file {f}"));
    }
    let at = match t.d.scenes.sounds.iter().position(|s| same(&s.name, name)) {
        Some(i) => i,
        None if file.is_some() => {
            let id = t.d.new_id();
            t.d.scenes.sounds.push(SoundClip { id, name: name.to_string(), ..SoundClip::default() });
            t.d.scenes.sounds.len() - 1
        }
        None => return Err(format!("No sound {name}: give its file to add it")),
    };
    if input["delete"] == json!(true) {
        let gone = t.d.scenes.sounds.remove(at);
        for sc in &mut t.d.scenes.scenes {
            sc.sounds.retain(|s| s.sound != gone.id);
        }
        t.d.dirty = true;
        return Ok(json!({"ok": true, "message": format!("Sound {name} deleted")}));
    }
    let s = &mut t.d.scenes.sounds[at];
    if let Some(f) = file {
        s.path = f.to_string();
    }
    if let Some(n) = text(input, "rename") {
        s.name = n.to_string();
    }
    if let Some(g) = text(input, "group") {
        s.group = SoundMix::GROUPS.iter().position(|x| same(x, g)).ok_or("group is Ambience, Music, Effects or Voices")? as i64;
    }
    if let Some(b) = input["loop"].as_bool() {
        s.looped = b;
    }
    if let Some(v) = input["volume"].as_f64() {
        s.volume = v.clamp(0.0, 1.0);
    }
    if let Some(v) = input["fade_in"].as_f64() {
        s.fade_in = v.max(0.0);
    }
    if let Some(v) = input["fade_out"].as_f64() {
        s.fade_out = v.max(0.0);
    }
    t.d.dirty = true;
    Ok(json!({"ok": true, "message": format!("Sound {name}")}))
}

fn material_of(t: &Session, name: &str) -> Option<Material> {
    t.env.library.materials.iter().find(|m| same(&m.name, name)).cloned()
}

fn set_material(t: &mut Session, input: &Value) -> Result<Value, String> {
    let name = input["name"].as_str().map(str::trim).ok_or("name is missing")?;
    let which: Vec<usize> = strings(&input["ids"]).iter().map(|id| index(t.d, id)).collect::<Result<_, _>>()?;
    if name.is_empty() {
        let n = t.d.set_material_on(t.hist, &which, "").done;
        return Ok(json!({"ok": true, "message": format!("{n} lost their material")}));
    }
    let delete = input["delete"] == json!(true);
    let found = t.d.project.materials.iter().position(|m| same(&m.name, name));
    let at = match found {
        Some(i) => i,
        None if delete => return Err(format!("No material {name} in the design")),
        None => {
            let mut m = match material_of(t, name) {
                Some(m) => m,
                None if input["create"] == json!(true) => serde_json::from_value(json!({"Name": name})).map_err(|e| e.to_string())?,
                None => return Err(format!("No material {name}: use create")),
            };
            m.id = t.d.new_id();
            t.d.project.materials.push(m);
            t.d.project.materials.len() - 1
        }
    };
    if delete {
        t.d.project.materials.remove(at);
        t.d.dirty = true;
        t.d.rebuild = true;
        return Ok(json!({"ok": true, "message": format!("Material {name} deleted")}));
    }
    let m = &mut t.d.project.materials[at];
    if let Some(n) = text(input, "rename") {
        m.name = n.to_string();
    }
    if let Some(c) = text(input, "category") {
        m.category = c.to_string();
    }
    for (key, v) in [("density", &mut m.density), ("e", &mut m.e), ("g", &mut m.g), ("strength", &mut m.strength)] {
        if let Some(x) = input[key].as_f64() {
            *v = x;
        }
    }
    for (key, field) in [("conductivity", "Conductivity"), ("specificheat", "SpecificHeat")] {
        if let Some(x) = input[key].as_f64() {
            m.extra.insert(field.into(), json!(x));
        }
    }
    if let Some(s) = input["texture"].as_str() {
        m.texture = s.to_string();
    }
    if let Some(c) = colour(&input["color"]) {
        m.colour = c;
    }
    let real = m.name.clone();
    t.d.dirty = true;
    t.d.rebuild = true;
    if which.is_empty() {
        return Ok(json!({"ok": true, "message": format!("Material {real}")}));
    }
    let r = t.d.set_material_on(t.hist, &which, &real);
    let mut out = json!({"ok": r.done > 0, "message": format!("{} got {real}", r.done)});
    if r.skipped > 0 {
        out["problems"] = json!(format!("{} skipped ({})", r.skipped, r.why));
    }
    if r.done == 0 {
        out["error"] = json!(format!("Nothing took {real}: {}", r.why));
    }
    Ok(out)
}

fn coat_name(c: &Value) -> &str {
    c["Name"].as_str().unwrap_or("")
}

/// A coat of the design, brought from the library if it is only there; its index.
fn coat_at(t: &mut Session, name: &str, create: bool) -> Result<usize, String> {
    if let Some(i) = t.d.project.coats.iter().position(|c| same(coat_name(c), name)) {
        return Ok(i);
    }
    let c = match t.env.library.coats.iter().find(|c| same(coat_name(c), name)) {
        Some(c) => c.clone(),
        None if create => json!({"Name": name, "Kind": "other", "Thickness": 0.01, "Colour": 0x808080}),
        None => return Err(format!("No coat {name}: use create")),
    };
    t.d.project.coats.push(c);
    Ok(t.d.project.coats.len() - 1)
}

fn set_coat(t: &mut Session, input: &Value) -> Result<Value, String> {
    let name = text(input, "name").ok_or("name is missing")?;
    let delete = input["delete"] == json!(true);
    if delete && !t.d.project.coats.iter().any(|c| same(coat_name(c), name)) {
        return Err(format!("No coat {name} in the design"));
    }
    let at = coat_at(t, name, input["create"] == json!(true))?;
    if delete {
        t.d.project.coats.remove(at);
    } else {
        let c = &mut t.d.project.coats[at];
        if let Some(n) = text(input, "rename") {
            c["Name"] = json!(n);
        }
        for (key, field) in [("kind", "Kind"), ("material", "Material"), ("texture", "Texture")] {
            if let Some(s) = input[key].as_str() {
                c[field] = json!(s);
            }
        }
        if let Some(x) = input["thickness"].as_f64() {
            c["Thickness"] = json!(x.max(0.0));
        }
        if let Some(x) = colour(&input["color"]) {
            c["Colour"] = json!(x);
        }
    }
    t.d.dirty = true;
    t.d.rebuild = true;
    Ok(json!({"ok": true, "message": format!("Coat {name}{}", if delete { " deleted" } else { "" })}))
}

/// A finish of the design, brought from the library (with its coats) if it is only there; its index.
pub fn finish_at(t: &mut Session, name: &str, create: bool) -> Result<usize, String> {
    if let Some(i) = t.d.project.finishes.iter().position(|f| same(&f.name, name)) {
        return Ok(i);
    }
    let mut f = match t.env.library.finishes.iter().find(|f| same(&f.name, name)) {
        Some(f) => f.clone(),
        None if create => Finish { name: name.to_string(), ..Finish::default() },
        None => return Err(format!("No finish {name}: use create")),
    };
    for c in f.layers.clone() {
        coat_at(t, &c, false)?;
    }
    f.id = t.d.new_id();
    t.d.project.finishes.push(f);
    Ok(t.d.project.finishes.len() - 1)
}

fn set_finish(t: &mut Session, input: &Value) -> Result<Value, String> {
    let name = text(input, "name").ok_or("name is missing")?;
    let delete = input["delete"] == json!(true);
    if delete && !t.d.project.finishes.iter().any(|f| same(&f.name, name)) {
        return Err(format!("No finish {name} in the design"));
    }
    let layers = input["layers"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>());
    for c in layers.iter().flatten() {
        coat_at(t, c, false)?;
    }
    let at = finish_at(t, name, input["create"] == json!(true))?;
    if delete {
        t.d.project.finishes.remove(at);
    } else {
        let f = &mut t.d.project.finishes[at];
        if let Some(n) = text(input, "rename") {
            f.name = n.to_string();
        }
        if let Some(l) = layers {
            f.layers = l;
        }
    }
    t.d.dirty = true;
    t.d.rebuild = true;
    Ok(json!({"ok": true, "message": format!("Finish {name}{}", if delete { " deleted" } else { "" })}))
}

fn value_of(v: &Value) -> Val {
    match v {
        Value::Bool(b) => Val::Bool(*b),
        Value::Number(n) => Val::Num(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => Val::Text(s.clone()),
        Value::Array(a) => Val::Nums(a.iter().filter_map(Value::as_f64).collect()),
        other => Val::Map(Some(texture::TexMap::import_json(other))),
    }
}

fn design_texture(t: &Session, name: &str) -> Option<Texture> {
    let real = t.d.texture_names().into_iter().find(|n| same(n, name))?;
    t.d.texture(&real, t.env.project_dir.as_deref(), &t.env.places)
}

fn library_texture(t: &Session, name: &str) -> Option<Texture> {
    texture::library(&t.env.places).into_iter().find(|x| same(&x.name, name))
}

fn set_texture(t: &mut Session, input: &Value) -> Result<Value, String> {
    let ids = strings(&input["ids"]);
    let all = input["all"] == json!(true);
    let which: Vec<usize> = if all { (0..t.d.entities().len()).collect() } else { ids.iter().map(|id| index(t.d, id)).collect::<Result<_, _>>()? };
    if input["remove"] == json!(true) {
        let n = t.d.set_texture_on(t.hist, &which, None);
        return Ok(json!({"ok": true, "message": format!("{n} back to their color")}));
    }
    let name = text(input, "name").ok_or("name is missing")?;
    let delete = input["delete"] == json!(true);
    let mut tex = match design_texture(t, name) {
        Some(x) => x,
        None if delete => return Err(format!("No texture {name} in the design")),
        None => match library_texture(t, name) {
            Some(x) => {
                t.d.use_texture(&x);
                x
            }
            None if input["create"] == json!(true) => {
                let made = t.d.new_texture();
                t.d.rename_texture(&made, name);
                design_texture(t, name).ok_or("The texture was not made")?
            }
            None => return Err(format!("No texture {name}: use create")),
        },
    };
    let mut current = tex.name.clone();
    if delete {
        t.d.delete_texture(&current);
        return Ok(json!({"ok": true, "message": format!("Texture {current} deleted")}));
    }
    if input["duplicate"] == json!(true) {
        current = t.d.duplicate_texture(&tex);
        tex = design_texture(t, &current).ok_or("The copy was not made")?;
    }
    if let Some(set) = input["set"].as_object() {
        for (k, v) in set {
            // a map may be given as just its file
            let val = match v.as_str() {
                Some(file) if k.ends_with("Texture") => Val::Map(Some(texture::TexMap::import_json(&json!({"file": file})))),
                _ => value_of(v),
            };
            tex.set(k, val);
        }
        t.d.put_texture(&tex);
    }
    if let Some(new) = text(input, "rename") {
        if !t.d.rename_texture(&current, new) {
            return Err(format!("{current} can't be renamed to {new}"));
        }
        current = new.to_string();
        tex.name = current.clone();
    }
    if input["save_to_library"] == json!(true) {
        let dir = t.env.places.textures.first().ok_or("There is no texture folder")?.clone();
        tex.save_to_library(&dir)?;
    }
    let mut said = format!("Texture {current}");
    if !which.is_empty() {
        let n = t.d.set_texture_on(t.hist, &which, Some(&current));
        said += &format!(", given to {n}");
    }
    Ok(json!({"ok": true, "message": said}))
}

/// The library asset of that name or path.
fn asset(t: &Session, key: &str) -> Result<se_core::asset_lib::Info, String> {
    let lib = se_core::asset_lib::scan(&t.env.places.assets);
    lib.iter().find(|a| same(&a.name, key) || a.path.to_string_lossy() == key).cloned().ok_or_else(|| format!("No asset {key}: see search_assets"))
}

fn found_assets(t: &Session, input: &Value) -> Vec<se_core::asset_lib::Info> {
    let q = text(input, "query").unwrap_or("").to_lowercase();
    let category = text(input, "category").unwrap_or("").to_lowercase();
    se_core::asset_lib::scan(&t.env.places.assets)
        .into_iter()
        .filter(|a| a.category.to_lowercase().starts_with(&category))
        .filter(|a| q.is_empty() || format!("{} {} {} {}", a.name, a.category, a.tags.join(" "), a.description).to_lowercase().contains(&q))
        .collect()
}

pub fn run(t: &mut Session, tool: &str, input: &Value) -> Option<Result<Value, String>> {
    let done = |message: String| Ok(json!({"ok": true, "message": message}));
    Some(match tool {
        "list_scenes" => (|| {
            let lists = NameLists::of(t.d, &t.env.places);
            let n = lists.names();
            let only = text(input, "scene");
            let scenes: Vec<Value> = t.d.scenes.scenes.iter().filter(|s| only.is_none_or(|w| same(w, &s.name))).map(|s| scene_json(t.d, s, &n)).collect();
            let current = t.d.scenes.scenes.get(*t.scene).map(|s| s.name.clone());
            Ok(json!({"ok": true, "current": current, "scenes": scenes, "environments": t.d.scenes.environments.iter().map(environment_json).collect::<Vec<_>>()}))
        })(),
        "set_scene" => set_scene(t, input),
        "add_scene_item" => add_item(t, input),
        "set_scene_item" => (|| {
            let si = scene_at(t, input)?;
            let lists = NameLists::of(t.d, &t.env.places);
            let n = lists.names();
            let sc = &mut t.d.scenes.scenes[si];
            let row = item(sc, input, &n)?;
            let refused = set_props(sc, row, &input["props"]);
            if let Row::Camera(i) = row {
                camera_of(&mut sc.cameras[i].view, input);
                if input["view"] == json!(true) {
                    sc.camera = sc.cameras[i].view;
                }
            }
            let name = rows::name(sc, row, &n);
            t.d.dirty = true;
            Ok(result_with(refused, json!({"ok": true, "message": format!("{name} changed")})))
        })(),
        "remove_scene_item" => (|| {
            let si = scene_at(t, input)?;
            let lists = NameLists::of(t.d, &t.env.places);
            let n = lists.names();
            let sc = &mut t.d.scenes.scenes[si];
            let row = item(sc, input, &n)?;
            let name = rows::name(sc, row, &n);
            rows::remove(sc, row);
            t.d.dirty = true;
            done(format!("{name} removed"))
        })(),
        "set_scene_view" => (|| {
            let si = scene_at(t, input)?;
            camera_of(&mut t.d.scenes.scenes[si].camera, input);
            t.d.dirty = true;
            done("View set".into())
        })(),
        "set_sun" => set_sun(t, input),
        "set_environment" => set_environment(t, input),
        "list_people" => Ok(json!({"ok": true,
            "people": people(&t.env.places).into_iter().map(|(f, p)| json!({"name": p.name, "height": p.height, "skin": hex(p.skin), "shirt": hex(p.shirt), "trousers": hex(p.trousers), "shoes": hex(p.shoes), "file": f})).collect::<Vec<_>>(),
            "sprites": t.d.scenes.sprites.iter().map(|s| s.name.clone()).collect::<Vec<_>>()})),
        "set_person" => set_person(t, input),
        "set_sprite" => (|| {
            let name = text(input, "name").ok_or("name is missing")?;
            match t.d.scenes.sprites.iter().position(|s| same(&s.name, name)) {
                Some(i) if input["delete"] == json!(true) => {
                    t.d.scenes.sprites.remove(i);
                }
                Some(i) => {
                    if let Some(n) = text(input, "rename") {
                        t.d.scenes.sprites[i].name = n.to_string();
                    }
                }
                None if input["create"] == json!(true) => {
                    let id = t.d.new_id();
                    t.d.scenes.sprites.push(Sprite { id, name: name.to_string() });
                }
                None => return Err(format!("No sprite {name}")),
            }
            t.d.dirty = true;
            done(format!("Sprite {name}"))
        })(),
        "list_sounds" => Ok(json!({"ok": true,
            "sounds": t.d.scenes.sounds.iter().map(|s| json!({"name": s.name, "file": s.path, "group": SoundMix::GROUPS[s.group.clamp(0, 3) as usize], "loop": s.looped, "volume": s.volume, "fade_in": s.fade_in, "fade_out": s.fade_out})).collect::<Vec<_>>(),
            "mix": {"master": t.d.scenes.sound_mix.master, "volumes": t.d.scenes.sound_mix.volumes, "mutes": t.d.scenes.sound_mix.mutes}})),
        "set_sound" => set_sound(t, input),
        "set_mix" => {
            let m = &mut t.d.scenes.sound_mix;
            if let Some(v) = input["master"].as_f64() {
                m.master = v.clamp(0.0, 1.0);
            }
            for (k, v) in input["volumes"].as_array().into_iter().flatten().take(4).enumerate() {
                m.volumes[k] = v.as_f64().unwrap_or(m.volumes[k]).clamp(0.0, 1.0);
            }
            for (k, v) in input["mutes"].as_array().into_iter().flatten().take(4).enumerate() {
                m.mutes[k] = v.as_bool().unwrap_or(m.mutes[k]);
            }
            t.d.dirty = true;
            done("Mix set".into())
        }
        "list_materials" => {
            let p = &t.d.project;
            let lib = &t.env.library;
            Ok(json!({"ok": true,
                "materials": p.materials.iter().map(|m| json!({"name": m.name, "category": m.category, "texture": m.texture, "color": hex(m.colour), "density": m.density})).collect::<Vec<_>>(),
                "coats": p.coats, "finishes": p.finishes.iter().map(|f| json!({"name": f.name, "layers": f.layers})).collect::<Vec<_>>(),
                "library": {"materials": lib.materials.iter().map(|m| &m.name).collect::<Vec<_>>(), "coats": lib.coats.iter().map(coat_name).collect::<Vec<_>>(),
                    "finishes": lib.finishes.iter().map(|f| &f.name).collect::<Vec<_>>()}}))
        }
        "set_material" => set_material(t, input),
        "set_coat" => set_coat(t, input),
        "set_finish" => set_finish(t, input),
        "list_textures" => {
            let q = text(input, "query").unwrap_or("").to_lowercase();
            let fits = |n: &String| q.is_empty() || n.to_lowercase().contains(&q);
            Ok(json!({"ok": true, "design": t.d.texture_names().into_iter().filter(fits).collect::<Vec<_>>(),
                "library": texture::library(&t.env.places).into_iter().map(|x| x.name).filter(fits).take(300).collect::<Vec<_>>()}))
        }
        "set_texture" => set_texture(t, input),
        "import_textures" => (|| {
            let file = text(input, "file").ok_or("file is missing")?;
            let dir = t.env.places.textures.first().ok_or("There is no texture folder")?;
            let made = se_core::texture_import::import(Path::new(file), dir)?;
            done(format!("Imported: {}", made.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", ")))
        })(),
        "search_assets" => {
            let found = found_assets(t, input);
            let limit = input["limit"].as_u64().unwrap_or(40).min(200) as usize;
            Ok(json!({"ok": true, "total": found.len(), "assets": found.iter().take(limit).map(|a| json!({"name": a.name, "category": a.category, "size": a.size.map(|s| s.map(round)), "tags": a.tags, "license": a.license})).collect::<Vec<_>>()}))
        }
        "insert_asset" => (|| {
            let info = asset(t, text(input, "asset").ok_or("asset is missing")?)?;
            let at = point(&input["at"]).unwrap_or(DVec3::ZERO);
            let i = t.d.place_asset(t.hist, &info, at.to_array())?;
            let id = t.d.entities()[i].id.clone();
            if let Some(a) = input["rotation"].as_f64() {
                let m = sumi_cad::xform::rotation(at, DVec3::Y, a);
                se_core::edit::transform(t.d, t.hist, &[i], m, false);
            }
            if input["scale"].is_number() {
                let f = need(input, "scale")?;
                if f > 0.0 {
                    se_core::edit::transform(t.d, t.hist, &[i], sumi_cad::xform::scaling(at, f), false);
                }
            }
            Ok(json!({"ok": true, "created": [id]}))
        })(),
        "set_asset" => (|| {
            let mut a = asset(t, text(input, "asset").ok_or("asset is missing")?)?;
            for (key, v) in [("name", &mut a.name), ("description", &mut a.description), ("license", &mut a.license), ("author", &mut a.author), ("unit", &mut a.unit), ("up_axis", &mut a.up_axis), ("placement", &mut a.placement)] {
                if let Some(s) = input[key].as_str() {
                    *v = s.to_string();
                }
            }
            if input["tags"].is_array() {
                a.tags = strings(&input["tags"]);
            }
            let _ = a.measure();
            a.save()?;
            done(format!("{} saved", a.name))
        })(),
        "import_assets" => (|| {
            let root = t.env.places.assets.first().ok_or("There is no asset folder")?;
            let category = text(input, "category").unwrap_or("");
            if Path::new(category).components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                return Err("category is a folder inside the library".to_string());
            }
            let dir = root.join(category);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let mut n = 0;
            let mut missing = Vec::new();
            for f in strings(&input["files"]) {
                let from = Path::new(&f);
                let to = from.file_name().map(|name| dir.join(name));
                match to {
                    Some(to) if from.is_file() && !to.exists() && std::fs::copy(from, &to).is_ok() => n += 1,
                    _ => missing.push(f),
                }
            }
            let mut r = json!({"ok": n > 0, "message": format!("{n} copied into {}", dir.display())});
            if !missing.is_empty() {
                r["problems"] = json!(format!("Not copied (missing, or one of that name is there): {}", missing.join(", ")));
            }
            Ok(r)
        })(),
        "export_pack" => (|| {
            let file = text(input, "file").ok_or("file is missing")?;
            let n = se_core::asset_lib::export_pack(&found_assets(t, input), Path::new(file))?;
            done(format!("{n} assets in {file}"))
        })(),
        _ => return None,
    })
}

/// What the user must allow before a step of these runs.
pub fn question(tool: &str, input: &Value) -> Option<String> {
    let name = input["name"].as_str().or_else(|| input["item"].as_str()).unwrap_or("it");
    let deletes = input["delete"] == json!(true);
    match tool {
        "set_scene" | "set_environment" | "set_person" | "set_sprite" | "set_sound" | "set_material" | "set_coat" | "set_finish" | "set_texture" if deletes => {
            Some(format!("The assistant wants to delete {name} ({}). Allow it?", tool.trim_start_matches("set_")))
        }
        "remove_scene_item" => Some(format!("The assistant wants to take item {} out of the scene. Allow it?", input["item"].to_string().trim_matches('"'))),
        "export_pack" => input["file"].as_str().filter(|f| Path::new(f).exists()).map(|f| format!("The assistant wants to write over {f}. Allow it?")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_tools::run;
    use sumi_cad::history::History;
    use sumi_geom::solids::Plane;

    /// A script across the design's tools: everything it names is there afterwards, and deleting asks.
    #[test]
    fn a_scene_is_set_up_with_people_materials_and_assets() {
        let dir = std::env::temp_dir().join(format!("se-ai-design-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("assets/Furniture")).unwrap();
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        std::fs::write(dir.join("assets/Furniture/chair.obj"), "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        std::fs::write(dir.join("beep.wav"), "not really a sound").unwrap();
        let empty = Path::new(env!("CARGO_MANIFEST_DIR")).join("../se-core/tests/data/empty.sumi-proj");
        let mut d = Design::load(&empty, &sumi_file::library::defaults()).unwrap();
        let env = Env { places: Places { assets: vec![dir.join("assets")], textures: vec![dir.join("textures")] }, ..Env::default() };
        let (mut hist, mut sel, mut plane, mut scene) = (History::default(), Vec::new(), Plane::XZ, 0);
        let mut t = Session { d: &mut d, hist: &mut hist, selection: &mut sel, plane: &mut plane, scene: &mut scene, env: &env };
        let mut ok = |t: &mut Session, tool: &str, input: Value| {
            let r = run(t, tool, &input);
            assert_eq!(r["ok"], true, "{tool} {input}: {r}");
            assert!(r["problems"].is_null(), "{tool} {input}: {r}");
            r
        };
        let r = ok(&mut t, "add_entities", json!({"entities": [{"entity": "PARALLELEPIPED", "pts": [0, 0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 1], "props": {"dy": 1}}]}));
        let cube = r["created"][0].as_str().unwrap().to_string();
        ok(&mut t, "set_scene", json!({"name": "Evening", "create": true, "shadows": true, "section": {"on": true, "axis": "Y", "at": 1.5}}));
        ok(&mut t, "set_person", json!({"name": "Swimmer", "create": true, "height": 1.6, "shirt": "#FF0000"}));
        ok(&mut t, "add_scene_item", json!({"type": "person", "what": "swimmer", "props": {"path": "0 0; 4 0; 4 4", "loop": true, "speed": 1.0}}));
        ok(&mut t, "add_scene_item", json!({"type": "model", "what": "Model"}));
        ok(&mut t, "add_scene_item", json!({"type": "point_light", "name": "Porch", "props": {"y": 2.4, "color": "#FFD9A0"}}));
        ok(&mut t, "add_scene_item", json!({"type": "camera", "name": "Street", "eye": [8, 1.6, 8], "target": [0, 1, 0], "lens": 28}));
        ok(&mut t, "set_scene_item", json!({"item": "Porch", "props": {"intensity": 0.5, "on": false}}));
        ok(&mut t, "set_sound", json!({"name": "Beep", "file": dir.join("beep.wav"), "group": "Effects", "volume": 0.5}));
        ok(&mut t, "add_scene_item", json!({"type": "sound", "what": "Beep"}));
        ok(&mut t, "set_sun", json!({"preset": "noon", "latitude": -34.6}));
        ok(&mut t, "set_environment", json!({"name": "Rainy", "create": true, "kind": "sky", "rain": 0.5}));
        ok(&mut t, "set_scene", json!({"environment": "Rainy"}));
        ok(&mut t, "set_material", json!({"name": "Pine", "ids": [cube]}));
        ok(&mut t, "set_finish", json!({"name": "Painted"}));
        ok(&mut t, "paint_faces", json!({"ids": [cube], "finish": "Painted", "at": [[0.5, 1, 0.5]]}));
        ok(&mut t, "set_texture", json!({"name": "Blue", "create": true, "set": {"baseColorFactor": [0, 0, 1, 1], "tileSize": 0.5}}));
        ok(&mut t, "set_asset", json!({"asset": "chair", "tags": ["seat"], "license": "CC0"}));
        ok(&mut t, "insert_asset", json!({"asset": "chair", "at": [2, 0, 2], "rotation": 90}));
        ok(&mut t, "export_pack", json!({"file": dir.join("pack.zip")}));
        let r = ok(&mut t, "list_scenes", json!({"scene": "Evening"}));
        let items: Vec<&str> = r["scenes"][0]["items"].as_array().unwrap().iter().map(|i| i["type"].as_str().unwrap()).collect();
        for kind in ["Model", "Point light", "Camera", "Figure", "Sound"] {
            assert!(items.contains(&kind), "{kind} in {items:?}");
        }
        assert_eq!(t.d.scenes.scenes[*t.scene].name, "Evening");
        assert_eq!(t.d.scenes.scenes[*t.scene].figures[0].path.len(), 3);
        ok(&mut t, "remove_scene_item", json!({"item": "Porch"}));
        ok(&mut t, "set_person", json!({"name": "Swimmer", "delete": true}));
        assert!(people(&env.places).is_empty());
        assert!(question("set_scene", &json!({"name": "Evening", "delete": true})).is_some());
        assert!(question("set_scene", &json!({"name": "Evening"})).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
