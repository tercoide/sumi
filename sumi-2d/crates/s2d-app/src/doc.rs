//! The open drawing: its file, what each sheet draws (cached until something changes), the selection, and the
//! undo history.
//!
//! Every edit is a command: the entities it changed, as they were and as they are (one undo step per command, as
//! Gambas' `Cmd`). Undo puts back the "before" copies, redo the "after" ones.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use glam::DVec2;
use s2d_core::geometry::{self, Shapes};
use s2d_core::snap::{self, SnapPoint};
use s2d_core::dimension;
use s2d_core::drawing::Block;
use s2d_core::transform::{self, Similarity};
use s2d_core::{Drawing, Entity, EntityKind, Handle};
use s2d_render::View;

/// One entity changed by a command: its block, its place there, and the entity before and after (None: it
/// didn't exist / doesn't any more).
#[derive(Clone)]
pub struct Change {
    pub block: String,
    pub index: usize,
    pub before: Option<Entity>,
    pub after: Option<Entity>,
}

pub struct Command {
    pub name: String,
    pub changes: Vec<Change>,
    /// Blocks the command adds (a copied dimension's own block): removed by undo
    pub blocks: Vec<Block>,
}

pub struct Doc {
    pub path: Option<PathBuf>,
    pub drawing: Drawing,
    /// Saved since the last change
    pub saved: bool,
    /// The sheet shown (index in `drawing.sheets`)
    pub sheet: usize,
    /// Each sheet's view, once shown
    pub views: HashMap<usize, View>,
    /// What each block draws, built when needed
    shapes: HashMap<String, Shapes>,
    /// Each block's fixed snap points, built when needed
    snaps: HashMap<String, Vec<SnapPoint>>,
    /// Selected entities of the shown sheet's block
    pub selection: BTreeSet<Handle>,
    undo: Vec<Command>,
    redo: Vec<Command>,
    /// Counts changes, so that the screen knows when to upload again
    pub revision: u64,
    pub load_seconds: f64,
}

impl Doc {
    pub fn new(mut drawing: Drawing, path: Option<PathBuf>) -> Doc {
        // a drawing opened or new starts with ByLayer line type (`UpdateLTypeButton`)
        drawing.settings.current_line_type = "BYLAYER".into();
        let sheet = drawing.sheets.iter().position(|s| s.is_model).unwrap_or(0);
        Doc {
            path,
            drawing,
            saved: true,
            sheet,
            views: HashMap::new(),
            shapes: HashMap::new(),
            snaps: HashMap::new(),
            selection: BTreeSet::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            load_seconds: 0.0,
        }
    }

    pub fn model_block(&self) -> String {
        self.drawing.sheets.iter().find(|s| s.is_model).map_or("*Model_Space".to_string(), |s| s.block.clone())
    }

    pub fn sheet_block(&self) -> String {
        self.drawing.sheets.get(self.sheet).map_or_else(|| self.model_block(), |s| s.block.clone())
    }

    pub fn is_paper(&self) -> bool {
        self.drawing.sheets.get(self.sheet).is_some_and(|s| !s.is_model)
    }

    /// What a block draws (built the first time, or after a change).
    pub fn shapes(&mut self, block: &str) -> &Shapes {
        if !self.shapes.contains_key(block) {
            let s = geometry::shapes(&self.drawing, block);
            self.shapes.insert(block.to_string(), s);
        }
        &self.shapes[block]
    }

    /// Where the mouse snaps on a block (the shown sheet's), with the modes that are on.
    pub fn snap(&mut self, block: &str, p: DVec2, tolerance: f64, modes: u32, from: Option<DVec2>) -> Option<SnapPoint> {
        if !self.snaps.contains_key(block) {
            let pts = snap::points(&self.drawing, block);
            self.snaps.insert(block.to_string(), pts);
        }
        self.shapes(block);
        snap::find(&self.snaps[block], &self.shapes[block], p, tolerance, modes, from)
    }

    /// What the Model draws without some layers (a viewport's frozen ones), cached by that list.
    pub fn shapes_hiding(&mut self, block: &str, hidden: &[String]) -> &Shapes {
        if hidden.is_empty() {
            return self.shapes(block);
        }
        let key = format!("{block}\u{0}{}", hidden.join("\u{0}"));
        if !self.shapes.contains_key(&key) {
            let s = geometry::shapes_hiding(&self.drawing, block, hidden);
            self.shapes.insert(key.clone(), s);
        }
        &self.shapes[&key]
    }

    /// Whether an entity of the shown sheet can be selected: not on a locked layer.
    pub fn selectable(&self, h: &Handle) -> bool {
        let block = self.sheet_block();
        self.drawing.blocks.get(&block).and_then(|b| b.entities.get(h)).is_some_and(|e| self.drawing.layers.get(&e.layer).is_none_or(|l| !l.locked))
    }

    /// Selects every entity of the shown sheet that is not on a locked layer.
    pub fn select_all(&mut self) {
        let block = self.sheet_block();
        let all: Vec<Handle> = self.drawing.blocks.get(&block).map_or_else(Vec::new, |b| b.entities.keys().copied().collect());
        self.selection = all.into_iter().filter(|h| self.selectable(h)).collect();
    }

    /// The drawing changed in a way that alters what is drawn (a layer, a style): draw everything again.
    pub fn redraw_all(&mut self) {
        self.shapes.clear();
        self.snaps.clear();
        self.revision += 1;
    }

    /// Box around what a block draws.
    pub fn bounds(&mut self, block: &str) -> Option<(DVec2, DVec2)> {
        let s = self.shapes(block);
        let mut all = s.strokes.clone();
        all.extend(s.fills.iter().map(|f| geometry::Stroke { points: f.triangles.iter().flatten().copied().collect(), rgb: f.rgb, owner: f.owner, width: 0.0, pen: 0.0 }));
        all.extend(s.dots.iter().map(|d| geometry::Stroke { points: vec![d.at], rgb: d.rgb, owner: d.owner, width: 0.0, pen: 0.0 }));
        geometry::bounds(&all)
    }

    /// Applies a command and keeps it for undo.
    pub fn run(&mut self, cmd: Command) {
        if cmd.changes.is_empty() {
            return;
        }
        add_blocks(&mut self.drawing, &cmd.blocks);
        apply(&mut self.drawing, &cmd.changes, false);
        self.undo.push(cmd);
        self.redo.clear();
        self.changed();
    }

    pub fn undo(&mut self) -> Option<String> {
        let cmd = self.undo.pop()?;
        apply(&mut self.drawing, &cmd.changes, true);
        for b in &cmd.blocks {
            self.drawing.blocks.shift_remove(&b.name);
        }
        let name = cmd.name.clone();
        self.redo.push(cmd);
        self.changed();
        Some(name)
    }

    pub fn redo(&mut self) -> Option<String> {
        let cmd = self.redo.pop()?;
        add_blocks(&mut self.drawing, &cmd.blocks);
        apply(&mut self.drawing, &cmd.changes, false);
        let name = cmd.name.clone();
        self.undo.push(cmd);
        self.changed();
        Some(name)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn changed(&mut self) {
        self.saved = false;
        let block = self.sheet_block();
        self.selection.retain(|h| self.drawing.blocks.get(&block).is_some_and(|b| b.entities.contains_key(h)));
        self.redraw_all();
    }

    /// Deletes the selected entities (one command).
    pub fn delete_selection(&mut self) {
        let block = self.sheet_block();
        let Some(b) = self.drawing.blocks.get(&block) else { return };
        // from the last so that each index is still right when undone in reverse
        let mut changes: Vec<Change> = b
            .entities
            .iter()
            .enumerate()
            .filter(|(_, (h, _))| self.selection.contains(h))
            .map(|(i, (_, e))| Change { block: block.clone(), index: i, before: Some(e.clone()), after: None })
            .collect();
        changes.reverse();
        let n = changes.len();
        self.selection.clear();
        self.run(Command { name: format!("Delete {n}"), changes, blocks: vec![] });
    }

    /// Adds an entity at the end of the shown sheet (one command).
    pub fn add_entity(&mut self, name: &str, e: Entity) {
        let block = self.sheet_block();
        let index = self.drawing.blocks.get(&block).map_or(0, |b| b.entities.len());
        self.run(Command { name: name.to_string(), changes: vec![Change { block, index, before: None, after: Some(e) }], blocks: vec![] });
    }

    /// One command on the shown sheet: entities changed (in place, by handle), deleted and added (at the end).
    pub fn edit(&mut self, name: &str, changed: Vec<Entity>, deleted: Vec<Handle>, added: Vec<Entity>) {
        self.edit_with_blocks(name, changed, deleted, added, vec![]);
    }

    /// As `edit`, adding blocks too (copied dimensions' own blocks), which undo takes away.
    pub fn edit_with_blocks(&mut self, name: &str, changed: Vec<Entity>, deleted: Vec<Handle>, added: Vec<Entity>, blocks: Vec<Block>) {
        let block = self.sheet_block();
        let Some(b) = self.drawing.blocks.get(&block) else { return };
        let mut changes = Vec::new();
        for e in changed {
            if let Some((index, _, before)) = b.entities.get_full(&e.handle) {
                if *before != e {
                    changes.push(Change { block: block.clone(), index, before: Some(before.clone()), after: Some(e) });
                }
            }
        }
        // deleted from the last, so that each index is still right when undone in reverse
        let mut gone: Vec<(usize, Entity)> = deleted.iter().filter_map(|h| b.entities.get_full(h).map(|(i, _, e)| (i, e.clone()))).collect();
        gone.sort_by_key(|g| std::cmp::Reverse(g.0));
        let end = b.entities.len() - gone.len();
        for (index, e) in gone {
            changes.push(Change { block: block.clone(), index, before: Some(e), after: None });
        }
        for (k, e) in added.into_iter().enumerate() {
            changes.push(Change { block: block.clone(), index: end + k, before: None, after: Some(e) });
        }
        self.run(Command { name: name.to_string(), changes, blocks });
    }

    /// Changes every entity kept for undo and redo, after a rename in the tables (a layer, a dimension style):
    /// undoing brings back entities that name what exists.
    pub fn rename_in_history(&mut self, f: impl Fn(&mut Entity)) {
        for cmd in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            for c in &mut cmd.changes {
                c.before.iter_mut().chain(c.after.iter_mut()).for_each(&f);
            }
            for b in &mut cmd.blocks {
                b.entities.values_mut().for_each(&f);
            }
        }
    }

    /// The dimensions of every block (that can be built), with their block; only those of `style` when given.
    pub fn dimensions(&self, style: Option<&str>) -> Vec<(String, Entity)> {
        let mut out = Vec::new();
        for (name, b) in &self.drawing.blocks {
            for e in b.entities.values() {
                if let EntityKind::Dimension(d) = &e.kind {
                    if style.is_none_or(|s| d.style == s) && dimension::can_build(d) && !d.keep_file_block {
                        out.push((name.clone(), e.clone()));
                    }
                }
            }
        }
        out
    }

    /// Dimensions as they will be (each in its block), their blocks built again from them (one undo step):
    /// the parts of each one's block are replaced.
    pub fn rebuild_dimensions(&mut self, name: &str, dims: Vec<(String, Entity)>) {
        let mut changes = Vec::new();
        let mut blocks = Vec::new();
        for (block, mut e) in dims {
            let Some((index, _, before)) = self.drawing.blocks.get(&block).and_then(|b| b.entities.get_full(&e.handle)) else { continue };
            let before = before.clone();
            let Some((d, parts)) = dimension::build(&self.drawing, &e) else { continue };
            let own = self.drawing.blocks.get(&d.block).filter(|_| d.block.starts_with('*')).cloned();
            match own {
                Some(db) => {
                    // the old parts out, from the last, then the new ones
                    for (i, x) in db.entities.values().enumerate().rev() {
                        changes.push(Change { block: db.name.clone(), index: i, before: Some(x.clone()), after: None });
                    }
                    for (k, mut p) in parts.into_iter().enumerate() {
                        p.handle = self.drawing.new_handle();
                        p.paper_space = e.paper_space;
                        changes.push(Change { block: db.name.clone(), index: k, before: None, after: Some(p) });
                    }
                    e.kind = EntityKind::Dimension(d);
                }
                // without a block of its own yet: a new one
                None => blocks.extend(dimension::new_block(&mut self.drawing, &mut e)),
            }
            changes.push(Change { block, index, before: Some(before), after: Some(e) });
        }
        self.run(Command { name: name.to_string(), changes, blocks });
    }

    /// Copies of the selection, each moved by one of `moves` (one command; Array).
    pub fn copy_selection(&mut self, name: &str, moves: &[Similarity]) {
        let chosen = self.selected();
        let (mut added, mut blocks) = (Vec::new(), Vec::new());
        for t in moves {
            for e in &chosen {
                let (mut dup, blk) = self.drawing.duplicate(e);
                transform::transform(&mut dup, t);
                if let Some(mut blk) = blk {
                    blk.entities.values_mut().for_each(|x| transform::transform(x, t));
                    blocks.push(blk);
                }
                added.push(dup);
            }
        }
        self.edit_with_blocks(name, vec![], vec![], added, blocks);
    }

    /// Stretch: the selected entities' points `caught` move by `d` (one command). An entity that moves whole takes
    /// its dimension block along.
    pub fn stretch_selection(&mut self, caught: &dyn Fn(DVec2) -> bool, d: DVec2) {
        let block = self.sheet_block();
        let Some(b) = self.drawing.blocks.get(&block) else { return };
        let t = Similarity::translation(d);
        let mut changes = Vec::new();
        for (index, e) in b.entities.values().enumerate().filter(|(_, e)| self.selection.contains(&e.handle)) {
            let after = match transform::stretch(e, caught, d) {
                transform::Stretched::Unchanged => continue,
                transform::Stretched::Changed(x) => x,
                transform::Stretched::Whole => {
                    let mut x = e.clone();
                    transform::transform(&mut x, &t);
                    if let EntityKind::Dimension(dim) = &e.kind {
                        if let Some(db) = self.drawing.blocks.get(&dim.block).filter(|_| dim.block.starts_with('*')) {
                            for (i, y) in db.entities.values().enumerate() {
                                let mut z = y.clone();
                                transform::transform(&mut z, &t);
                                changes.push(Change { block: dim.block.clone(), index: i, before: Some(y.clone()), after: Some(z) });
                            }
                        }
                    }
                    x
                }
            };
            changes.push(Change { block: block.clone(), index, before: Some(e.clone()), after: Some(after) });
        }
        self.run(Command { name: "Stretch entities".into(), changes, blocks: vec![] });
    }

    /// The selected entities of the shown sheet, in the sheet's order.
    pub fn selected(&self) -> Vec<Entity> {
        let Some(b) = self.drawing.blocks.get(&self.sheet_block()) else { return vec![] };
        b.entities.values().filter(|e| self.selection.contains(&e.handle)).cloned().collect()
    }

    /// The layer new entities go on: the current one, if it exists.
    pub fn current_layer(&self) -> String {
        let l = &self.drawing.settings.current_layer;
        if self.drawing.layers.contains_key(l) { l.clone() } else { self.drawing.layers.keys().next().cloned().unwrap_or("0".into()) }
    }

    /// A new entity as the user makes it (`EntityBase.NewEntity`, `cadEntityBuilder`): on the current layer, with
    /// the current colour, line type and line width.
    pub fn new_entity(&self, handle: Handle, kind: EntityKind) -> Entity {
        let st = &self.drawing.settings;
        let mut e = crate::tools::new_entity(handle, &self.current_layer(), self.is_paper(), kind);
        if (0..=256).contains(&st.current_color) {
            e.color = st.current_color;
        }
        let lt = st.current_line_type.to_uppercase();
        if lt == "BYBLOCK" || (!lt.is_empty() && lt != "BYLAYER" && self.drawing.line_types.contains_key(&st.current_line_type)) {
            e.line_type = if lt == "BYBLOCK" { lt } else { st.current_line_type.clone() };
        }
        e.line_width = s2d_core::lineweights::snap(st.current_line_width);
        e
    }

    /// Changes the selected entities with `f` (one command).
    pub fn modify_selection(&mut self, name: &str, f: impl Fn(&mut Entity)) {
        let block = self.sheet_block();
        let Some(b) = self.drawing.blocks.get(&block) else { return };
        let changes: Vec<Change> = b
            .entities
            .iter()
            .enumerate()
            .filter(|(_, (h, _))| self.selection.contains(h))
            .map(|(i, (_, e))| {
                let mut after = e.clone();
                f(&mut after);
                Change { block: block.clone(), index: i, before: Some(e.clone()), after: Some(after) }
            })
            .filter(|c| c.before != c.after)
            .collect();
        self.run(Command { name: name.to_string(), changes, blocks: vec![] });
    }

    /// Hides an entity of the shown sheet while it is being edited, or shows it again (not a change of the
    /// drawing: no undo step).
    pub fn set_hidden(&mut self, h: Handle, hidden: bool) {
        let block = self.sheet_block();
        if let Some(e) = self.drawing.blocks.get_mut(&block).and_then(|b| b.entities.get_mut(&h)) {
            e.visible = !hidden;
            self.redraw_all();
        }
    }

    /// Puts an edited entity of the shown sheet in place of the one with its handle (one command).
    pub fn replace_entity(&mut self, name: &str, e: Entity) {
        let block = self.sheet_block();
        let Some((index, _, before)) = self.drawing.blocks.get(&block).and_then(|b| b.entities.get_full(&e.handle)) else { return };
        let before = before.clone();
        if before == e {
            return;
        }
        self.run(Command { name: name.to_string(), changes: vec![Change { block, index, before: Some(before), after: Some(e) }], blocks: vec![] });
    }

    /// Moves, turns, scales or mirrors the selection (one command); with `copy`, copies it so and selects the
    /// copies. A dimension's own block goes with it.
    pub fn transform_selection(&mut self, name: &str, t: &Similarity, copy: bool) {
        let block = self.sheet_block();
        let Some(b) = self.drawing.blocks.get(&block) else { return };
        let chosen: Vec<(usize, Entity)> =
            b.entities.iter().enumerate().filter(|(_, (h, _))| self.selection.contains(h)).map(|(i, (_, e))| (i, e.clone())).collect();
        let mut end = b.entities.len();
        let mut changes = Vec::new();
        let mut blocks = Vec::new();
        let mut copies = Vec::new();
        for (index, e) in chosen {
            if copy {
                let (mut dup, blk) = self.drawing.duplicate(&e);
                transform::transform(&mut dup, t);
                if let Some(mut blk) = blk {
                    for x in blk.entities.values_mut() {
                        transform::transform(x, t);
                    }
                    blocks.push(blk);
                }
                copies.push(dup.handle);
                changes.push(Change { block: block.clone(), index: end, before: None, after: Some(dup) });
                end += 1;
            } else {
                let mut after = e.clone();
                transform::transform(&mut after, t);
                if let EntityKind::Dimension(d) = &e.kind {
                    if let Some(db) = self.drawing.blocks.get(&d.block).filter(|_| d.block.starts_with('*')) {
                        for (i, x) in db.entities.values().enumerate() {
                            let mut y = x.clone();
                            transform::transform(&mut y, t);
                            changes.push(Change { block: d.block.clone(), index: i, before: Some(x.clone()), after: Some(y) });
                        }
                    }
                }
                changes.push(Change { block: block.clone(), index, before: Some(e), after: Some(after) });
            }
        }
        self.run(Command { name: name.to_string(), changes, blocks });
        if copy {
            self.selection = copies.into_iter().collect();
        }
    }
}

fn add_blocks(drw: &mut Drawing, blocks: &[Block]) {
    for b in blocks {
        drw.blocks.insert(b.name.clone(), b.clone());
    }
}

/// Puts the "after" of each change in the drawing, or with `undo` the "before", in reverse order.
fn apply(drw: &mut Drawing, changes: &[Change], undo: bool) {
    let order: Box<dyn Iterator<Item = &Change>> = if undo { Box::new(changes.iter().rev()) } else { Box::new(changes.iter()) };
    for c in order {
        let (from, to) = if undo { (&c.after, &c.before) } else { (&c.before, &c.after) };
        let Some(block) = drw.blocks.get_mut(&c.block) else { continue };
        match (from, to) {
            (Some(old), None) => {
                block.entities.shift_remove(&old.handle);
            }
            (None, Some(new)) => {
                let index = c.index.min(block.entities.len());
                block.entities.shift_insert(index, new.handle, new.clone());
            }
            (Some(_), Some(new)) => {
                if let Some(e) = block.entities.get_mut(&new.handle) {
                    *e = new.clone();
                }
            }
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_entities_take_the_current_colour_type_and_width() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let kind = || EntityKind::Point(s2d_core::entity::Point { at: glam::DVec3::ZERO, thickness: 1.0 });
        let e = doc.new_entity(Handle(1), kind());
        assert_eq!((e.color, e.line_type.as_str(), e.line_width), (256, "BYLAYER", -1));
        let st = &mut doc.drawing.settings;
        st.current_color = 1;
        st.current_line_type = "BYBLOCK".into();
        st.current_line_width = 50;
        let e = doc.new_entity(Handle(1), kind());
        assert_eq!((e.color, e.line_type.as_str(), e.line_width), (1, "BYBLOCK", 50));
        // a line type the drawing doesn't have: ByLayer
        doc.drawing.settings.current_line_type = "NOSUCH".into();
        assert_eq!(doc.new_entity(Handle(1), kind()).line_type, "BYLAYER");
    }
}
