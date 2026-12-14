//! Poly Haven's models (https://polyhaven.com, all CC0) as a source of assets (`PolyHaven`): the list
//! (`https://api.polyhaven.com/assets?t=models`) is kept in the config folder and renewed after a week; a model is
//! downloaded as its glTF at the resolution asked (or the nearest) with the files it includes, into the library,
//! with a sidecar that says where it came from. Nothing about the user or the design is sent: only the model's id.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub const API: &str = "https://api.polyhaven.com";
const MAX_AGE_DAYS: u64 = 7;

/// A model of the site, as the list gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    pub id: String,
    pub name: String,
    /// The library's category for it.
    pub category: String,
    pub tags: Vec<String>,
    pub author: String,
    pub triangles: usize,
    pub downloads: u64,
}

/// The library's category for one of Poly Haven's ("Furniture/Seating/Chairs" -> "Furniture/Seating").
pub fn map_category(c: &str) -> &'static str {
    const MAP: [(&str, &str); 52] = [
        ("Furniture/Seating", "Furniture/Seating"),
        ("Furniture/Tables", "Furniture/Tables"),
        ("Furniture/Beds", "Furniture/Beds"),
        ("Furniture/Storage", "Furniture/Storage"),
        ("Furniture", "Furniture"),
        ("Lighting/Ceiling", "Lighting/Ceiling"),
        ("Lighting/Wall", "Lighting/Wall"),
        ("Lighting/Floor", "Lighting/Floor & Desk"),
        ("Lighting/Street", "Lighting/Outdoor"),
        ("Lighting", "Lighting"),
        ("Architecture/Doors", "Openings/Doors"),
        ("Architecture/Windows", "Openings/Windows"),
        ("Architecture/Gates", "Openings/Gates"),
        ("Architecture/Fences", "Building Parts/Fences"),
        ("Architecture/Facades", "Building Parts/Facades"),
        ("Architecture/Outdoor", "Building Parts/Outdoor Structures"),
        ("Architecture", "Building Parts"),
        ("Industrial & Infrastructure/Electrical", "Installations/Electrical"),
        ("Industrial & Infrastructure/Plumbing", "Installations/Plumbing"),
        ("Industrial & Infrastructure/Pipes", "Installations/HVAC & Ducts"),
        ("Industrial & Infrastructure/Traffic", "Landscape/Street Furniture"),
        ("Industrial & Infrastructure", "Installations"),
        ("Nature/Trees", "Vegetation/Trees"),
        ("Nature/Plants", "Vegetation/Plants"),
        ("Nature/Ground", "Vegetation/Ground Cover"),
        ("Nature/Logs", "Vegetation/Ground Cover"),
        ("Nature/Rocks", "Landscape/Rocks"),
        ("Nature", "Landscape"),
        ("Food & Kitchen/Cookware", "Kitchen & Bath/Kitchen"),
        ("Food & Kitchen/Tableware", "Kitchen & Bath/Kitchen"),
        ("Food & Kitchen/Utensils", "Kitchen & Bath/Kitchen"),
        ("Electronics & Appliances/Home Appliances", "Kitchen & Bath/Appliances"),
        ("Electronics & Appliances", "Electronics"),
        ("Decor & Art/Wall", "Decor/Art"),
        ("Decor & Art/Sculptures", "Decor/Art"),
        ("Decor & Art/Vases", "Decor/Vases"),
        ("Decor & Art", "Decor/Objects"),
        ("Food & Kitchen", "Decor/Objects"),
        ("Office & Stationery", "Decor/Objects"),
        ("Containers & Storage", "Decor/Objects"),
        ("Apparel", "Decor/Textiles"),
        ("Tools & Equipment", "Tools & Equipment"),
        ("Vehicles", "Vehicles"),
        ("furniture", "Furniture"),
        ("lighting", "Lighting"),
        ("architecture", "Building Parts"),
        ("nature", "Landscape"),
        ("decor", "Decor/Objects"),
        ("industrial", "Installations"),
        ("food", "Decor/Objects"),
        ("electronics", "Electronics"),
        ("vehicles", "Vehicles"),
    ];
    MAP.iter().find(|(p, _)| c.starts_with(p)).map_or("Other", |(_, l)| l)
}

/// The list as the site gives it (id -> data), as models.
pub fn parse_index(json_text: &str) -> Vec<Remote> {
    let Ok(Value::Object(m)) = serde_json::from_str::<Value>(json_text) else { return Vec::new() };
    let mut v: Vec<Remote> = m
        .iter()
        .map(|(id, c)| {
            let strs = |k: &str| -> Vec<String> { c.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
            // its categories go from the general to the specific: the most specific one that is mapped
            let cats = strs("categories");
            let joined = if cats.is_empty() { String::new() } else { cats.iter().map(|c| capitalise(c)).collect::<Vec<_>>().join("/") };
            let mut tags = strs("tags");
            for c in &cats {
                if !tags.contains(c) {
                    tags.push(c.clone());
                }
            }
            Remote {
                id: id.clone(),
                name: c.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or(id).to_string(),
                category: map_category(&joined).to_string(),
                tags,
                author: c.get("authors").and_then(Value::as_object).map(|a| a.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                triangles: c.get("polycount").and_then(Value::as_u64).unwrap_or(0) as usize,
                downloads: c.get("download_count").and_then(Value::as_u64).unwrap_or(0),
            }
        })
        .collect();
    v.sort_by(|a, b| b.downloads.cmp(&a.downloads).then(a.name.cmp(&b.name)));
    v
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// What to download for a model, from its `/files/<id>` list: the .gltf at resolution `res` (or the nearest there
/// is) and the files it includes. (main file, [(url, path relative to the folder)]); None if it has no glTF.
pub fn files_plan(files: &Value, res: &str) -> Option<(String, Vec<(String, String)>)> {
    let g = files.get("gltf")?.as_object()?;
    let pick = [res, "1k", "2k", "4k", "8k"].iter().find_map(|r| g.get(*r)).or_else(|| g.values().next())?;
    let main = pick.get("gltf")?;
    let url = main.get("url")?.as_str()?;
    let name = url.rsplit('/').next()?.to_string();
    let mut out = vec![(url.to_string(), name.clone())];
    if let Some(inc) = main.get("include").and_then(Value::as_object) {
        for (rel, f) in inc {
            // nothing outside the folder
            if rel.contains("..") || rel.starts_with('/') {
                continue;
            }
            if let Some(u) = f.get("url").and_then(Value::as_str) {
                out.push((u.to_string(), rel.clone()));
            }
        }
    }
    Some((name, out))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(60)).user_agent("sumi-e").build()
}

fn get_text(url: &str) -> Result<String, String> {
    agent().get(url).call().map_err(|e| format!("{url}: {e}"))?.into_string().map_err(|e| e.to_string())
}

fn get_file(url: &str, to: &Path) -> Result<(), String> {
    let r = agent().get(url).call().map_err(|e| format!("{url}: {e}"))?;
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let mut f = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
    std::io::copy(&mut r.into_reader(), &mut f).map_err(|e| e.to_string())?;
    Ok(())
}

/// The list: the one kept in `cache_dir` if it is under a week old, else asked for again (the old one if the site can't be reached).
pub fn load_index(cache_dir: &Path) -> Result<Vec<Remote>, String> {
    let file = cache_dir.join("polyhaven-models.json");
    let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(u64::MAX, |d| d.as_secs() / 86400);
    if age < MAX_AGE_DAYS {
        if let Ok(t) = std::fs::read_to_string(&file) {
            let v = parse_index(&t);
            if !v.is_empty() {
                return Ok(v);
            }
        }
    }
    match get_text(&format!("{API}/assets?t=models")) {
        Ok(t) => {
            let v = parse_index(&t);
            if v.is_empty() {
                return Err("Poly Haven's list came empty".into());
            }
            let _ = std::fs::create_dir_all(cache_dir);
            let _ = std::fs::write(&file, t);
            Ok(v)
        }
        Err(e) => match std::fs::read_to_string(&file).map(|t| parse_index(&t)) {
            Ok(v) if !v.is_empty() => Ok(v),
            _ => Err(e),
        },
    }
}

/// Downloads a model into `<library>/<category>/<id>/`, and writes its sidecar (CC0, the author, where it is from).
/// The .gltf's path.
pub fn download(m: &Remote, res: &str, library: &Path) -> Result<PathBuf, String> {
    let files: Value = serde_json::from_str(&get_text(&format!("{API}/files/{}", m.id))?).map_err(|e| e.to_string())?;
    let (main, plan) = files_plan(&files, res).ok_or("That model has no glTF")?;
    let dir = library.join(&m.category).join(&m.id);
    for (url, rel) in &plan {
        get_file(url, &dir.join(rel))?;
    }
    let path = dir.join(&main);
    let mut info = se_core::asset_lib::Info::for_file(&path);
    info.name = m.name.clone();
    info.category = format!("{}/{}", m.category, m.id);
    info.tags = m.tags.clone();
    info.license = "CC0".into();
    info.author = m.author.clone();
    info.unit = "m".into();
    info.up_axis = "Y".into();
    info.rest.insert("site".into(), json!("polyhaven"));
    info.rest.insert("source_id".into(), json!(m.id));
    info.rest.insert("source_url".into(), json!(format!("https://polyhaven.com/a/{}", m.id)));
    info.rest.insert("files".into(), json!(plan.iter().map(|(_, r)| r.clone()).filter(|r| *r != main).collect::<Vec<_>>()));
    let _ = info.measure();
    info.save()?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read_with_its_categories_mapped_and_the_most_downloaded_first() {
        let t = r#"{"ArmChair_01":{"name":"Arm Chair 01","categories":["furniture","seating"],"tags":["wood"],"authors":{"Kirill":"All"},"polycount":9000,"download_count":50},
                    "Rock_9":{"name":"","categories":["nature","rocks"],"authors":{},"download_count":99},
                    "Odd":{"name":"Odd","categories":["weird"],"download_count":1}}"#;
        let v = parse_index(t);
        assert_eq!(v.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["Rock_9", "ArmChair_01", "Odd"]);
        assert_eq!(v[0].name, "Rock_9");
        assert_eq!(v[0].category, "Landscape/Rocks");
        assert_eq!((v[1].category.as_str(), v[1].author.as_str(), v[1].triangles), ("Furniture/Seating", "Kirill", 9000));
        assert!(v[1].tags.contains(&"seating".to_string()) && v[1].tags.contains(&"wood".to_string()));
        assert_eq!(v[2].category, "Other");
        assert!(parse_index("not json").is_empty());
    }

    #[test]
    fn the_files_plan_takes_the_resolution_asked_or_the_nearest() {
        let f = json!({"gltf": {
            "1k": {"gltf": {"url": "https://x/a/chair_1k.gltf", "include": {"textures/d.jpg": {"url": "https://x/a/d.jpg"}, "../evil": {"url": "https://x/e"}, "chair.bin": {"url": "https://x/a/chair.bin"}}}},
            "4k": {"gltf": {"url": "https://x/a/chair_4k.gltf"}}}});
        let (main, plan) = files_plan(&f, "4k").unwrap();
        assert_eq!((main.as_str(), plan.len()), ("chair_4k.gltf", 1));
        let (main, plan) = files_plan(&f, "2k").unwrap();
        assert_eq!(main, "chair_1k.gltf");
        let rels: Vec<&str> = plan.iter().map(|p| p.1.as_str()).collect();
        assert!(rels.contains(&"textures/d.jpg") && rels.contains(&"chair.bin") && !rels.iter().any(|r| r.contains("..")));
        assert!(files_plan(&json!({"fbx": {}}), "1k").is_none());
    }
}
