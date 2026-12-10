//! Isolate (`Isolation`): an extra view that shows only what was chosen, to edit it without what is around it. It is
//! not a copy: it is the same Model with the other entities not drawn, so the tools, Undo and saving work the same.
//! What is drawn meanwhile stays in the Model. Closing it: Keep leaves what was done as one Undo step, Discard undoes
//! back to where it was opened. Undo can't go back past the opening while it is open.

use std::collections::HashSet;

use sumi_cad::History;

use crate::Design;

#[derive(Debug, Clone, PartialEq)]
pub struct Isolation {
    /// Ids of what isn't drawn: what is new isn't in it, so it shows.
    pub hidden: HashSet<String>,
    /// Undo steps when it was opened: the floor.
    pub mark: usize,
    /// What was isolated, for the button and the messages.
    pub title: String,
}

impl Isolation {
    /// `Open`: isolates the entities (indices in the current Model). Why not, if it can't.
    pub fn open(d: &Design, which: &[usize], hist: &History) -> Result<Isolation, String> {
        if which.is_empty() {
            return Err("Nothing to isolate".into());
        }
        let ents = d.entities();
        let keep: HashSet<usize> = which.iter().copied().filter(|&i| i < ents.len()).collect();
        if keep.is_empty() {
            return Err("Nothing to isolate".into());
        }
        let hidden = ents.iter().enumerate().filter(|(i, _)| !keep.contains(i)).map(|(_, e)| e.id.clone()).collect();
        let title = if keep.len() == 1 {
            let e = &ents[*keep.iter().next().unwrap()];
            format!("{} {}", e.entity, e.id)
        } else {
            format!("{} entities", keep.len())
        };
        Ok(Isolation { hidden, mark: hist.len(), title })
    }

    /// Whether the entity isn't drawn now.
    pub fn hides(&self, id: &str) -> bool {
        self.hidden.contains(id)
    }

    /// Whether Undo may take another step.
    pub fn can_undo(&self, hist: &History) -> bool {
        hist.len() > self.mark
    }

    /// Steps done since it was opened.
    pub fn changes(&self, hist: &History) -> usize {
        hist.len().saturating_sub(self.mark)
    }

    /// `Close`: Keep merges what was done into one step; Discard undoes it.
    pub fn close(self, keep: bool, hist: &mut History, d: &mut Design) {
        if keep {
            hist.merge_from(self.mark);
        } else {
            let n = self.changes(hist);
            for _ in 0..n {
                hist.undo(d);
            }
            // what was undone isn't to be redone into a view that is gone
            if n > 0 {
                d.dirty = true;
            }
        }
        d.rebuild = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sumi_cad::Change;

    #[test]
    fn isolating_hides_the_rest_and_discard_undoes() {
        let text = json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": [
            {"entity": "LINE", "id": "A", "layer": "0", "pts": [0,0,0, 1,1,1]},
            {"entity": "LINE", "id": "B", "layer": "0", "pts": [0,0,0, 2,2,2]}]}]});
        let mut d = Design::load_bytes(text.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap();
        let mut h = History::default();
        assert!(Isolation::open(&d, &[], &h).is_err());
        let iso = Isolation::open(&d, &[1], &h).unwrap();
        assert!(iso.hides("A") && !iso.hides("B") && !iso.hides("NEW"));
        assert_eq!(iso.title, "LINE B");
        assert!(!iso.can_undo(&h));
        // two steps inside: removing the isolated line twice over (an insert and a remove)
        let e = d.entities()[1].clone();
        h.push(vec![Change::Remove { at: 1, e: Box::new(e.clone()) }]);
        d.project.models[0].entities.remove(1);
        h.push(vec![Change::Insert { at: 1, e: Box::new(e) }]);
        let first = d.project.models[0].entities[0].clone();
        d.project.models[0].entities.insert(1, first);
        assert_eq!(iso.changes(&h), 2);
        assert!(iso.can_undo(&h));
        iso.clone().close(false, &mut h, &mut d);
        assert_eq!(d.entities().len(), 2);
        assert_eq!(d.entities()[1].id, "B");
        assert_eq!(h.len(), 0);
    }
}
