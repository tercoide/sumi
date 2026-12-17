//! The open drawing: its file, what each sheet draws (cached until something changes), the selection, and the
//! undo history.
//!
//! Every edit is a command: the entities it changed, as they were and as they are (one undo step per command, as
//! Gambas' `Cmd`). Undo puts back the "before" copies, redo the "after" ones.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use glam::DVec2;
use s2d_core::chunks::Chunked;
use s2d_core::geometry::{self, Shapes};
use s2d_core::snap::{self, SnapKind, SnapPoint};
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
    /// What each sheet draws (and without a viewport's frozen layers), in chunks, built when needed and then
    /// kept up to date chunk by chunk
    chunked: HashMap<String, Chunked>,
    /// What a block definition draws, whole (the blocks' previews), built when needed
    shapes: HashMap<String, Shapes>,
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
            chunked: HashMap::new(),
            shapes: HashMap::new(),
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

    /// What a block draws, whole (built the first time, or after a change): for small blocks, as the previews'.
    pub fn shapes(&mut self, block: &str) -> &Shapes {
        if !self.shapes.contains_key(block) {
            let s = geometry::shapes(&self.drawing, block);
            self.shapes.insert(block.to_string(), s);
        }
        &self.shapes[block]
    }

    /// What a sheet draws, in chunks (built the first time, then kept up to date).
    pub fn chunks(&mut self, block: &str) -> &Chunked {
        self.chunks_hiding(block, &[])
    }

    /// What a sheet draws without some layers (a viewport's frozen ones), in chunks, cached by that list.
    pub fn chunks_hiding(&mut self, block: &str, hidden: &[String]) -> &Chunked {
        let key = if hidden.is_empty() { block.to_string() } else { format!("{block}\u{0}{}", hidden.join("\u{0}")) };
        if !self.chunked.contains_key(&key) {
            let c = Chunked::build(&self.drawing, block, hidden);
            self.chunked.insert(key.clone(), c);
        }
        &self.chunked[&key]
    }

    /// Where the mouse snaps on a sheet (the shown one), with the modes that are on: only the chunks near it.
    pub fn snap(&mut self, block: &str, p: DVec2, tolerance: f64, modes: u32, from: Option<DVec2>) -> Option<SnapPoint> {
        let c = self.chunks(block);
        let parts: Vec<(&[SnapPoint], &Shapes)> = c.chunks.iter().filter(|k| k.near(p, tolerance)).map(|k| (k.snaps.as_slice(), &k.shapes)).collect();
        let mut best = snap::find_parts(&parts, p, tolerance, modes, from);
        // tangents: from the last point to the circles and arcs (exact, not on the drawn polygon)
        if let (true, Some(f)) = (modes & SnapKind::Tangent.bit() != 0, from) {
            let mut d_best = best.map_or(f64::MAX, |b| b.at.distance(p));
            if let Some(b) = self.drawing.blocks.get(block) {
                for e in b.entities.values().filter(|e| e.visible && self.drawing.layers.get(&e.layer).is_none_or(|l| l.visible && !l.frozen)) {
                    let (c, r, range) = match &e.kind {
                        EntityKind::Circle(c) => (c.center.truncate(), c.radius, None),
                        EntityKind::Arc(a) => (a.center.truncate(), a.radius, Some((a.start_angle, a.end_angle))),
                        _ => continue,
                    };
                    if (c.distance(p) - r).abs() > tolerance + r {
                        continue;
                    }
                    for q in snap::tangent_points(c, r, range, f) {
                        let d = q.distance(p);
                        if d <= tolerance && d < d_best {
                            d_best = d;
                            best = Some(SnapPoint { at: q, kind: SnapKind::Tangent });
                        }
                    }
                }
            }
        }
        best
    }

    /// The entity of a sheet nearest to `p` within `tolerance` (`pick::nearest` over the chunks near it).
    pub fn pick_nearest(&mut self, block: &str, p: DVec2, tolerance: f64) -> Option<Handle> {
        let c = self.chunks(block);
        let parts: Vec<&Shapes> = c.chunks.iter().filter(|k| k.near(p, tolerance)).map(|k| &k.shapes).collect();
        crate::pick::nearest_in(&parts, p, tolerance)
    }

    /// The strokes and dots of the selection (only the chunks holding it are looked at), up to about
    /// `max_points` points.
    pub fn selected_shapes(&mut self, block: &str, max_points: usize) -> Shapes {
        let selection = self.selection.clone();
        let c = self.chunks(block);
        let mut idx: Vec<usize> = selection.iter().filter_map(|h| c.chunk_of(h)).collect();
        idx.sort_unstable();
        idx.dedup();
        let mut out = Shapes::default();
        let mut left = max_points;
        for i in idx {
            let k = &c.chunks[i];
            for st in k.shapes.strokes.iter().filter(|s| selection.contains(&s.owner)) {
                if left < st.points.len() {
                    return out;
                }
                left -= st.points.len();
                out.strokes.push(st.clone());
            }
            out.dots.extend(k.shapes.dots.iter().filter(|d| selection.contains(&d.owner)).cloned());
        }
        out
    }

    /// What one entity of a sheet draws, from its chunk (up to about `max_points` points)
    pub fn entity_drawn(&mut self, block: &str, h: Handle, max_points: usize) -> Shapes {
        let c = self.chunks(block);
        let mut out = Shapes::default();
        let Some(k) = c.chunk_of(&h).map(|i| &c.chunks[i]) else { return out };
        let mut left = max_points;
        for st in k.shapes.strokes.iter().filter(|s| s.owner == h) {
            if left < st.points.len() {
                break;
            }
            left -= st.points.len();
            out.strokes.push(st.clone());
        }
        out
    }

    /// The entities of a sheet a window selects (`pick::window` over the chunks it touches).
    pub fn pick_window(&mut self, block: &str, lo: DVec2, hi: DVec2, crossing: bool) -> BTreeSet<Handle> {
        let c = self.chunks(block);
        c.chunks.iter().filter(|k| k.touches(lo, hi)).flat_map(|k| crate::pick::window(&k.shapes, lo, hi, crossing)).collect()
    }

    /// What a polygon selects (Select with polyline)
    pub fn pick_polygon(&mut self, block: &str, poly: &[DVec2], crossing: bool) -> BTreeSet<Handle> {
        let Some((lo, hi)) = poly.iter().fold(None, |b: Option<(DVec2, DVec2)>, p| Some(b.map_or((*p, *p), |(a, c)| (a.min(*p), c.max(*p))))) else {
            return BTreeSet::new();
        };
        let c = self.chunks(block);
        c.chunks.iter().filter(|k| k.touches(lo, hi)).flat_map(|k| crate::pick::polygon(&k.shapes, poly, crossing)).collect()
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
        self.chunked.clear();
        self.shapes.clear();
        self.revision += 1;
    }

    /// Box around what a sheet draws.
    pub fn bounds(&mut self, block: &str) -> Option<(DVec2, DVec2)> {
        self.chunks(block).bounds()
    }

    /// Some entities of a sheet changed (and nothing else did): only their chunks are built again.
    pub fn entities_changed(&mut self, block: &str, handles: &[Handle]) {
        for (key, c) in self.chunked.iter_mut() {
            if key.split('\u{0}').next() == Some(block) {
                c.update(&self.drawing, handles);
            }
        }
        // a block's preview could show it (a sheet's own block, seldom): built again when asked
        self.shapes.remove(block);
        self.revision += 1;
    }

    /// Applies a command and keeps it for undo.
    pub fn run(&mut self, cmd: Command) {
        if cmd.changes.is_empty() {
            return;
        }
        add_blocks(&mut self.drawing, &cmd.blocks);
        apply(&mut self.drawing, &cmd.changes, false);
        let touched = self.touched(&cmd);
        self.undo.push(cmd);
        self.redo.clear();
        self.changed(touched);
    }

    pub fn undo(&mut self) -> Option<String> {
        let cmd = self.undo.pop()?;
        apply(&mut self.drawing, &cmd.changes, true);
        for b in &cmd.blocks {
            self.drawing.blocks.shift_remove(&b.name);
        }
        let name = cmd.name.clone();
        let touched = self.touched(&cmd);
        self.redo.push(cmd);
        self.changed(touched);
        Some(name)
    }

    pub fn redo(&mut self) -> Option<String> {
        let cmd = self.redo.pop()?;
        add_blocks(&mut self.drawing, &cmd.blocks);
        apply(&mut self.drawing, &cmd.changes, false);
        let name = cmd.name.clone();
        let touched = self.touched(&cmd);
        self.undo.push(cmd);
        self.changed(touched);
        Some(name)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// How many steps undo has (a mark for `merge_undo`)
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// The commands run since `mark` become one undo step named `name` (the assistant's request, as Gambas'
    /// `uUndo.BeginGroup`): their changes in order, so that undo takes them back in reverse.
    pub fn merge_undo(&mut self, mark: usize, name: &str) {
        if mark >= self.undo.len() {
            return;
        }
        let cmds: Vec<Command> = self.undo.drain(mark..).collect();
        let mut all = Command { name: name.to_string(), changes: vec![], blocks: vec![] };
        for c in cmds {
            all.changes.extend(c.changes);
            all.blocks.extend(c.blocks);
        }
        self.undo.push(all);
    }

    /// The entities a command changes, by sheet; None if it changes more than sheets' entities (blocks: what
    /// INSERTs show, dimensions' own blocks), which needs everything drawn again.
    fn touched(&self, cmd: &Command) -> Option<Vec<(String, Vec<Handle>)>> {
        if !cmd.blocks.is_empty() {
            return None;
        }
        let mut out: Vec<(String, Vec<Handle>)> = Vec::new();
        for c in &cmd.changes {
            if !self.drawing.sheets.iter().any(|s| s.block == c.block) {
                return None;
            }
            let hs = [c.before.as_ref().map(|e| e.handle), c.after.as_ref().map(|e| e.handle)];
            let i = match out.iter().position(|(b, _)| *b == c.block) {
                Some(i) => i,
                None => {
                    out.push((c.block.clone(), Vec::new()));
                    out.len() - 1
                }
            };
            out[i].1.extend(hs.into_iter().flatten());
        }
        Some(out)
    }

    /// After a command: what it touched drawn again (only its chunks if it changed only sheets' entities)
    fn changed(&mut self, touched: Option<Vec<(String, Vec<Handle>)>>) {
        self.saved = false;
        let block = self.sheet_block();
        self.selection.retain(|h| self.drawing.blocks.get(&block).is_some_and(|b| b.entities.contains_key(h)));
        match touched {
            Some(t) => {
                for (block, handles) in t {
                    self.entities_changed(&block, &handles);
                }
            }
            None => self.redraw_all(),
        }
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
            self.entities_changed(&block, &[h]);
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

    /// `SUMI_BENCH=file.dxf cargo test --release -p s2d-app bench_big -- --ignored --nocapture`: what a big
    /// drawing costs to open, draw the first time, edit, undo and pick.
    #[test]
    #[ignore]
    fn bench_big() {
        use std::time::Instant;
        let Some(path) = std::env::var_os("SUMI_BENCH") else { return };
        let t = Instant::now();
        let d = s2d_dxf::read_dxf(std::path::Path::new(&path)).unwrap().drawing;
        let read = t.elapsed();
        let mut doc = Doc::new(d, None);
        let block = doc.model_block();
        let n = doc.drawing.blocks[&block].entities.len();
        let t = Instant::now();
        let whole = geometry::shapes(&doc.drawing, &block);
        let whole_t = t.elapsed();
        let verts = s2d_core::chunks::vertices(&whole);
        drop(whole);
        let t = Instant::now();
        let chunks = doc.chunks(&block).chunks.len();
        let build = t.elapsed();
        let (lo, hi) = doc.bounds(&block).unwrap();
        let mid = (lo + hi) / 2.0;
        // one entity moved: a command as Move makes it
        let h = *doc.drawing.blocks[&block].entities.keys().nth(n / 2).unwrap();
        doc.selection = [h].into();
        let t = Instant::now();
        doc.modify_selection("Move", |e| s2d_core::transform::transform(e, &Similarity::translation(DVec2::new(1.0, 1.0))));
        let edit = t.elapsed();
        let t = Instant::now();
        doc.undo();
        let undo = t.elapsed();
        let t = Instant::now();
        let hit = doc.pick_nearest(&block, mid, (hi - lo).length() / 2000.0);
        let snap = doc.snap(&block, mid, (hi - lo).length() / 2000.0, u32::MAX, None);
        let pick = t.elapsed();
        let t = Instant::now();
        let got = doc.pick_window(&block, mid - (hi - lo) / 20.0, mid + (hi - lo) / 20.0, true);
        let window = t.elapsed();
        eprintln!(
            "{n} entities, {verts} vertices ({} MB on the GPU), {chunks} chunks\nread {read:.2?}; whole shapes {whole_t:.2?}; in chunks {build:.2?}\nedit one entity {edit:.2?}; undo {undo:.2?}\npick + snap at the middle {pick:.2?} ({hit:?}, {:?}); crossing window of 1/10 {window:.2?} ({} entities)",
            verts * 20 / 1_000_000,
            snap.map(|s| s.kind),
            got.len()
        );
    }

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
