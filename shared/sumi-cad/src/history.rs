//! El Deshacer: cada paso son los cambios que hizo una acción a las entidades de un Modelo, deshechos en orden inverso.
//! Movido aquí desde sumi-designer (`tools.rs`); el programa dice qué significa un cambio para él ([`Target`]).

use sumi_file::Entity;

/// Sobre qué se aplican los cambios: las entidades, y qué hacer una vez que cambiaron (rehacer la geometría...).
pub trait Target {
    fn entities_mut(&mut self) -> &mut Vec<Entity>;
    /// Tras los cambios: `structural` si se insertaron o quitaron entidades (los índices se movieron), si no `touched` son
    /// las que se modificaron.
    fn changed(&mut self, structural: bool, touched: &[usize]);
}

/// Un cambio a las entidades del Modelo principal.
#[derive(Debug, Clone)]
pub enum Change {
    Insert { at: usize, e: Box<Entity> },
    Remove { at: usize, e: Box<Entity> },
    Set { at: usize, old: Box<Entity>, new: Box<Entity> },
}

// Las pilas de pasos hechos y de pasos deshechos (cada paso, una lista de cambios).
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

    /// Los pasos desde el k-ésimo en adelante pasan a ser uno (el pedido de un asistente)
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

// El cambio que deshace a `c` (insertar <-> quitar, y el cambio de valor al revés).
fn invert(c: &Change) -> Change {
    match c {
        Change::Insert { at, e } => Change::Remove { at: *at, e: e.clone() },
        Change::Remove { at, e } => Change::Insert { at: *at, e: e.clone() },
        Change::Set { at, old, new } => Change::Set { at: *at, old: new.clone(), new: old.clone() },
    }
}

/// Aplica los cambios en orden, luego dice al destino qué tocaron.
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

/// Borra entidades (por índice) en un solo paso; el Deshacer las devuelve donde estaban. Cuántas.
pub fn delete<T: Target + ?Sized>(d: &mut T, hist: &mut History, mut which: Vec<usize>) -> usize {
    which.sort_unstable();
    which.dedup();
    // desde el final, para que los índices sigan valiendo; el Deshacer las devuelve desde el principio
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
