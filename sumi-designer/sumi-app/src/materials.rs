//! The Materials tab (`fMaterials`) is `sumi_ui::materials`, shared with sumi-e; here, what is the designer's: the
//! library's file and who uses a material, coat or finish (elements included).

use serde_json::Value;
use sumi_i18n::{t, tf};

use super::App;

pub use sumi_file::library::Library;

/// The suite's library file (sumi-e's `materials.json`, beside this program's settings folder).
pub fn library_file() -> Option<std::path::PathBuf> {
    super::config_dir().and_then(|c| c.parent().map(|p| p.join("sumi-e").join("materials.json")))
}

/// The library: the suite's file, else the defaults.
pub fn library() -> Library {
    sumi_file::library::load(library_file().as_deref())
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// The tab's design: the open document.
struct MatHost<'a> {
    doc: &'a mut crate::doc::Doc,
    message: &'a mut Option<String>,
    status: &'a mut String,
    scene_dirty: &'a mut bool,
}

impl sumi_ui::materials::Host for MatHost<'_> {
    fn project(&mut self) -> &mut sumi_file::model::Project {
        &mut self.doc.project
    }
    fn textures(&self) -> Vec<(String, Option<std::path::PathBuf>)> {
        self.doc.looks.iter().map(|l| (l.name.clone(), l.base_color.clone())).collect()
    }
    fn users(&self, g: u8, name: &str) -> (usize, String) {
        (uses(self.doc, g, name), users_text(self.doc, g, name))
    }
    fn changed(&mut self) {
        self.doc.dirty = true;
        self.doc.rebuild_all();
        *self.scene_dirty = true;
    }
    fn refuse(&mut self, text: String) {
        *self.message = Some(text);
    }
    fn tell(&mut self, text: String) {
        *self.status = text;
    }
    fn delete_icon(&self) -> Option<egui::ImageSource<'static>> {
        Some(sumi_ui::icons::icon("cad/alter-delete.svg"))
    }
}

impl App {
    /// The Materials tab.
    pub(super) fn materials_tab(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        let mut host = MatHost { doc, message: &mut self.message, status: &mut self.status, scene_dirty: &mut self.scene_dirty };
        self.materials.show(ui, &mut host);
    }

    /// Saves a design's material, coat or finish (part 0, 1, 2) to the suite's library, or takes one out of it
    pub(super) fn library_edit(&mut self, part: u8, name: &str, remove: bool) -> Result<(), String> {
        let Some(doc) = self.doc.as_mut() else { return Err("No design open".into()) };
        if self.materials.library_file.is_none() {
            self.materials.library_file = library_file();
        }
        let mut host = MatHost { doc, message: &mut self.message, status: &mut self.status, scene_dirty: &mut self.scene_dirty };
        let done = if remove { self.materials.delete_named(&mut host, part, name) } else { self.materials.save_named(&mut host, part, name) };
        if done {
            Ok(())
        } else {
            Err(format!("{name} is not in the {}", if remove { "library" } else { "design" }))
        }
    }
}

/// How many elements and tables use it (a material: elements (columns and beams too), coats, wall types; a coat: finishes; a
/// finish: wall and floor types).
fn uses(d: &crate::doc::Doc, g: u8, name: &str) -> usize {
    use sumi_file::ElementData as D;
    let p = &d.project;
    match g {
        0 => {
            let els = d
                .entities()
                .iter()
                .filter(|e| match e.element() {
                    Some(D::Slab(x)) => x.material == name,
                    Some(D::Footing(x)) => x.material == name,
                    Some(D::ShearWall(x)) => x.material == name,
                    Some(D::StripFooting(x)) => x.material == name,
                    Some(D::Stair(x)) => x.material == name,
                    Some(D::Lift(x)) => x.material == name,
                    Some(D::Member(x)) => x.material == name,
                    _ => false,
                })
                .count();
            els + p.coats.iter().filter(|c| s(c, "Material") == name).count() + p.wall_types.iter().filter(|w| w.material == name).count()
        }
        1 => p.finishes.iter().filter(|x| x.layers.iter().any(|l| l == name)).count(),
        _ => {
            p.wall_types.iter().filter(|w| w.finish_a == name || w.finish_b == name).count()
                + p.floor_types.iter().filter(|x| s(x, "FinishTop") == name || s(x, "FinishBottom") == name).count()
        }
    }
}

/// What `fMaterials` says of who uses it (`Structure.Users`: the elements naming it; a
/// coat's finishes; a finish's types).
fn users_text(d: &crate::doc::Doc, g: u8, name: &str) -> String {
    use sumi_file::ElementData as D;
    let p = &d.project;
    match g {
        0 => {
            let els = d
                .entities()
                .iter()
                .filter(|e| match e.element() {
                    Some(D::Slab(x)) => x.material == name,
                    Some(D::Footing(x)) => x.material == name,
                    Some(D::ShearWall(x)) => x.material == name,
                    Some(D::StripFooting(x)) => x.material == name,
                    Some(D::Stair(x)) => x.material == name,
                    Some(D::Lift(x)) => x.material == name,
                    Some(D::Member(x)) => x.material == name,
                    _ => false,
                })
                .count();
            tf("Used by {0} elements", &[&els])
        }
        1 => {
            let f: Vec<&str> = p.finishes.iter().filter(|x| x.layers.iter().any(|l| l == name)).map(|x| x.name.as_str()).collect();
            if f.is_empty() { t("In no finish").to_string() } else { format!("{} {}", t("In the finishes"), f.join(", ")) }
        }
        _ => tf("Used by {0} types", &[&uses(d, 2, name)]),
    }
}

