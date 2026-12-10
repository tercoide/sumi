//! The Materials tab (`fMaterials`): `sumi_ui::materials`, shared with sumi-designer, on this program's design.

use std::path::{Path, PathBuf};

use se_core::Design;
use serde_json::Value;
use sumi_file::model::Project;
use sumi_i18n::{t, tf};

use crate::edit::Editor;
use crate::textures::Textures;

/// The tab's design: its tables, and the textures to redraw with when one changes.
pub struct MatHost<'a> {
    pub design: &'a mut Design,
    pub textures: &'a mut Textures,
    pub path: Option<&'a Path>,
    pub status: &'a mut String,
    /// The selection and the Undo history.
    pub editor: &'a mut Editor,
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// The entities of the Models that aren't auxiliary.
fn entities(p: &Project) -> impl Iterator<Item = &sumi_file::Entity> {
    p.models.iter().filter(|m| !m.is_auxiliar).flat_map(|m| m.entities.iter())
}

/// The finishes that use a coat (`Coats.CoatUsers`).
fn coat_users<'a>(p: &'a Project, name: &str) -> Vec<&'a str> {
    p.finishes.iter().filter(|f| f.layers.iter().any(|l| l == name)).map(|f| f.name.as_str()).collect()
}

/// The faces that have a finish (`Coats.FinishUsers`).
fn finish_faces(p: &Project, name: &str) -> usize {
    entities(p)
        .filter_map(|e| e.extra.get("face_finishes").and_then(Value::as_array))
        .flatten()
        .filter(|f| f.as_str() == Some(name))
        .count()
}

/// The entities that have a material (`Materials.Users`), and the coats made of it.
fn material_users(p: &Project, name: &str) -> (usize, usize) {
    let els = entities(p).filter(|e| e.props.as_ref().and_then(|x| x.get("material")).and_then(Value::as_str) == Some(name)).count();
    (els, p.coats.iter().filter(|c| text(c, "Material") == name).count())
}

impl sumi_ui::materials::Host for MatHost<'_> {
    fn project(&mut self) -> &mut Project {
        &mut self.design.project
    }

    fn textures(&self) -> Vec<(String, Option<PathBuf>)> {
        self.textures.looks().iter().map(|l| (l.name.clone(), l.base_color.clone())).collect()
    }

    fn users(&self, g: u8, name: &str) -> (usize, String) {
        let p = &self.design.project;
        match g {
            0 => {
                let (els, coats) = material_users(p, name);
                (els + coats, tf("Used by {0} elements", &[&els]))
            }
            1 => {
                let f = coat_users(p, name);
                let s = if f.is_empty() { t("In no finish").to_string() } else { format!("{} {}", t("In the finishes"), f.join(", ")) };
                (f.len(), s)
            }
            _ => {
                let n = finish_faces(p, name);
                (n, tf("On {0} faces", &[&n]))
            }
        }
    }

    fn changed(&mut self) {
        self.design.dirty = true;
        self.textures.find(&self.design.project, self.path.and_then(Path::parent));
        self.design.rebuild = true;
    }

    fn can_apply(&self, g: u8) -> bool {
        g == 0 || g == 2
    }

    /// `SetOnSelection`: what happened, as the status line says it.
    fn apply(&mut self, g: u8, name: &str) -> String {
        let which = self.editor.selection.clone();
        if g == 2 {
            // `PaintSelection`
            let r = self.design.paint_on(&mut self.editor.history, &which, name);
            let mut said = if r.faces == 0 {
                t("No meshes selected").to_string()
            } else if name.is_empty() {
                tf("{0} faces lost their finish", &[&r.faces])
            } else {
                tf("{0} faces got {1}", &[&r.faces, &name])
            };
            if r.skipped > 0 {
                said += &format!("; {}", tf("{0} skipped (only meshes; to pick faces, use the Paint tool)", &[&r.skipped]));
            }
            self.textures.find(&self.design.project, self.path.and_then(Path::parent));
            return said;
        }
        let r = self.design.set_material_on(&mut self.editor.history, &which, name);
        let mut said = if name.is_empty() {
            tf("{0} meshes lost their material", &[&r.done])
        } else {
            tf("{0} elements got {1}", &[&r.done, &name])
        };
        if r.skipped > 0 {
            said += &format!("; {}", tf("{0} skipped ({1})", &[&r.skipped, &r.why]));
        }
        self.textures.find(&self.design.project, self.path.and_then(Path::parent));
        said
    }

    fn refuse(&mut self, text: String) {
        self.editor.message = text;
    }

    fn tell(&mut self, text: String) {
        *self.status = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_ui::materials::{Host, MaterialsTab};

    fn design() -> Design {
        let text = r#"{"format":"sumi-e","version":30,
            "materials":[{"Name":"Brick","Colour":8421504},{"Name":"Unused","Colour":255}],
            "coats":[{"Name":"Paint","Kind":"paint","Material":"Brick","Colour":16777215}],
            "finishes":[{"Name":"Painted","Layers":["Paint"]}],
            "Models":[{"name":"Model","entities":[
            {"entity":"MESH","id":"A1","layer":"0","faces":[[0,0,0,1,0,0,0,0,1],[0,0,0,1,0,0,0,0,2]],"props":{"material":"Brick"},"face_finishes":["Painted",""]},
            {"entity":"MESH","id":"A2","layer":"0","faces":[[0,0,0,1,0,0,0,0,1]]}]}]}"#;
        Design::load_bytes(text.as_bytes(), &sumi_file::library::defaults()).unwrap()
    }

    /// Who uses what, as `fMaterials` says it; the tab draws on this design; an edit marks it changed.
    #[test]
    fn users_delete_and_library() {
        sumi_i18n::set(sumi_i18n::Lang::En);
        let mut d = design();
        let mut textures = Textures::default();
        let mut status = String::new();
        let mut editor = Editor::default();
        let mut host = MatHost { design: &mut d, textures: &mut textures, path: None, status: &mut status, editor: &mut editor };
        // the entity names Brick, and the coat Paint is made of it; the coat is in a finish; the finish is on a face
        assert_eq!(host.users(0, "Brick"), (2, "Used by 1 elements".to_string()));
        assert_eq!(host.users(0, "Unused").0, 0);
        assert_eq!(host.users(1, "Paint"), (1, "In the finishes Painted".to_string()));
        assert_eq!(host.users(2, "Painted"), (1, "On 1 faces".to_string()));
        // the tab draws with a design material chosen
        let mut tab = MaterialsTab::new(None);
        tab.sel = Some((0, false, "Brick".into()));
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| tab.show(ui, &mut host));
        out.textures_delta.clear();
        assert!(host.design.project.materials.iter().any(|m| m.name == "Brick"));
        // an edit marks the design changed and has it drawn again
        host.changed();
        assert!(host.design.dirty && host.design.rebuild);
    }
}
