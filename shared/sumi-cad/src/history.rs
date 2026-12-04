//! The Undo: each step is the changes one action made to the entities of a Model, undone in reverse.
//! Moved here from sumi-designer (`tools.rs`); the program says what a change means for it ([`Target`]).

use sumi_file::Entity;

/// What changes are applied to: the entities, and what to do once they changed (rebuild the geometry...).
pub trait Target {
    fn entities_mut(&mut self) -> &mut Vec<Entity>;
    /// After changes: `structural` if entities were inserted or removed (indices moved), else `touched` are the
    /// ones set.
    fn changed(&mut self, structural: bool, touched: &[usize]);
}

/// One change to the entities of the main Model.
#[derive(Debug, Clone)]
pub enum Change {
    Insert { at: usize, e: Box<Entity> },
    Remove { at: usize, e: Box<Entity> },
    Set { at: usize, old: Box<Entity>, new: Box<Entity> },
}

#[derive(Default)]
pub struct History {
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
}

impl History {
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    /// The steps from the k-th on become one (an assistant's request)
    pub fn merge_from(&mut self, k: usize) {
        if self.undo.len() > k + 1 {
            let merged: Vec<Change> = self.undo.drain(k..).flatten().collect();
            self.undo.push(merged);
        }
    }

    pub fn push(&mut self, step: Vec<Change>) {
        if !step.is_empty() {
            self.undo.push(step);
            self.redo.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo<T: Target + ?Sized>(&mut self, d: &mut T) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        let inverse: Vec<Change> = step.iter().rev().map(invert).collect();
        apply(d, &inverse);
        self.redo.push(step);
        true
    }

    pub fn redo<T: Target + ?Sized>(&mut self, d: &mut T) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        apply(d, &step);
        self.undo.push(step);
        true
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

fn invert(c: &Change) -> Change {
    match c {
        Change::Insert { at, e } => Change::Remove { at: *at, e: e.clone() },
        Change::Remove { at, e } => Change::Insert { at: *at, e: e.clone() },
        Change::Set { at, old, new } => Change::Set { at: *at, old: new.clone(), new: old.clone() },
    }
}

/// Applies changes in order, then tells the target what they touched.
pub fn apply<T: Target + ?Sized>(d: &mut T, changes: &[Change]) {
    let mut structural = false;
    let mut touched = Vec::new();
    let ents = d.entities_mut();
    for c in changes {
        match c {
            Change::Insert { at, e } => {
                ents.insert((*at).min(ents.len()), (**e).clone());
                structural = true;
            }
            Change::Remove { at, .. } => {
                if *at < ents.len() {
                    ents.remove(*at);
                }
                structural = true;
            }
            Change::Set { at, new, .. } => {
                if let Some(slot) = ents.get_mut(*at) {
                    *slot = (**new).clone();
                    touched.push(*at);
                }
            }
        }
    }
    d.changed(structural, &touched);
}

/// Deletes entities (by index) in one step; the Undo puts them back where they were. How many.
pub fn delete<T: Target + ?Sized>(d: &mut T, hist: &mut History, mut which: Vec<usize>) -> usize {
    which.sort_unstable();
    which.dedup();
    // from the end, so indices stay valid; the Undo puts them back from the start
    let mut step = Vec::new();
    let ents = d.entities_mut();
    for &i in which.iter().rev() {
        if i < ents.len() {
            let e = ents.remove(i);
            step.push(Change::Remove { at: i, e: Box::new(e) });
        }
    }
    let n = step.len();
    d.changed(true, &[]);
    hist.push(step);
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Doc {
        ents: Vec<Entity>,
        structural: usize,
    }

    impl Target for Doc {
        fn entities_mut(&mut self) -> &mut Vec<Entity> {
            &mut self.ents
        }
        fn changed(&mut self, structural: bool, _: &[usize]) {
            self.structural += structural as usize;
        }
    }

    fn e(id: &str) -> Entity {
        Entity { entity: "LINE".into(), id: id.into(), ..Default::default() }
    }

    #[test]
    fn delete_undo_redo() {
        let mut d = Doc { ents: vec![e("a"), e("b"), e("c")], ..Default::default() };
        let mut h = History::default();
        assert_eq!(delete(&mut d, &mut h, vec![2, 0, 2]), 2);
        assert_eq!(d.ents.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert!(h.undo(&mut d));
        assert_eq!(d.ents.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert!(h.redo(&mut d) && d.ents.len() == 1);
        let step = vec![Change::Set { at: 0, old: Box::new(e("b")), new: Box::new(e("B")) }];
        apply(&mut d, &step);
        h.push(step);
        assert!(!h.can_redo(), "a new step drops what could be redone");
        h.undo(&mut d);
        assert_eq!(d.ents[0].id, "b");
    }
}
