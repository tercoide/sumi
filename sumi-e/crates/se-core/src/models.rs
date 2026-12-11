//! The Models of a design as the Models tab shows them (`fModels.ShowModels`): one button each, "+" to add one, right
//! click to rename or delete. The auxiliary ones are views of the main Model and have no button.

use serde_json::Value;

use crate::project::new_row;
use crate::Design;

impl Design {
    /// The Models that have a button: their indices in `project.models`.
    pub fn model_tabs(&self) -> Vec<usize> {
        self.project.models.iter().enumerate().filter(|(_, m)| !m.is_auxiliar).map(|(i, _)| i).collect()
    }

    /// Makes `i` the Model on view (`SelectModel`); false if it can't be.
    pub fn select_model(&mut self, i: usize) -> bool {
        if self.project.models.get(i).is_some_and(|m| !m.is_auxiliar) {
            self.current = i;
            self.rebuild = true;
            true
        } else {
            false
        }
    }

    /// A new empty Model ("Model n"), made the current one; its index.
    pub fn add_model(&mut self) -> usize {
        let id = self.new_id();
        let mut n = self.project.models.len();
        while self.project.models.iter().any(|m| m.name == format!("Model {n}")) {
            n += 1;
        }
        let row = new_row("model", &[("id", id.into()), ("Name", format!("Model {n}").into()), ("IsModel", false.into())]);
        self.project.models.push(serde_json::from_value(Value::Object(row)).expect("model template"));
        self.dirty = true;
        let i = self.project.models.len() - 1;
        self.select_model(i);
        i
    }

    pub fn rename_model(&mut self, i: usize, name: &str) {
        let name = name.trim();
        if let (Some(m), false) = (self.project.models.get_mut(i), name.is_empty()) {
            m.name = name.to_string();
            self.dirty = true;
        }
    }

    /// Deletes a Model, and what the scenes placed of it; the last one can't go.
    pub fn delete_model(&mut self, i: usize) -> Result<(), String> {
        let tabs = self.model_tabs();
        if !tabs.contains(&i) {
            return Err("No such Model".into());
        }
        if tabs.len() < 2 {
            return Err("A design keeps at least one Model".into());
        }
        let id = self.project.models[i].id.clone();
        let was_main = self.project.models[i].extra.get("IsModel") == Some(&Value::Bool(true));
        self.project.models.remove(i);
        for sc in &mut self.scenes.scenes {
            sc.placements.retain(|p| p.model != id);
        }
        // the auxiliary ones went with the main's entities; one that is not is the main now
        if was_main {
            if let Some(m) = self.project.models.iter_mut().find(|m| !m.is_auxiliar) {
                m.extra.insert("IsModel".into(), true.into());
            }
        }
        self.current = self.current.saturating_sub(usize::from(self.current >= i && self.current > 0));
        if self.project.models.get(self.current).is_none_or(|m| m.is_auxiliar) {
            self.current = self.model_index().unwrap_or(0);
        }
        self.dirty = true;
        self.rebuild = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design() -> Design {
        let text = r#"{"format":"sumi-e","version":30,"Models":[{"name":"Model","entities":[{"entity":"LINE","id":"A1","layer":"0","pts":[0,0,0,1,0,0]}]}]}"#;
        Design::load_bytes(text.as_bytes(), &sumi_file::library::defaults()).unwrap()
    }

    #[test]
    fn models_are_added_selected_renamed_and_deleted() {
        let mut d = design();
        let n = d.model_tabs().len();
        let a = d.add_model();
        assert_eq!(d.model_tabs().len(), n + 1);
        assert_eq!(d.model_index(), Some(a), "the new one is the Model on view");
        assert!(d.entities().is_empty());
        d.rename_model(a, "Garden");
        assert_eq!(d.project.models[a].name, "Garden");
        assert!(d.select_model(0) && d.model_index() == Some(0));
        d.delete_model(a).unwrap();
        assert_eq!(d.model_tabs().len(), n);
        assert_eq!(d.model_index(), Some(0));
        while d.model_tabs().len() > 1 {
            let last = *d.model_tabs().last().unwrap();
            d.delete_model(last).unwrap();
        }
        assert!(d.delete_model(d.model_tabs()[0]).is_err(), "the last one stays");
    }
}
