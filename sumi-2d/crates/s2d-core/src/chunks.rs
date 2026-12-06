//! A sheet's drawing kept in small chunks of entities, so that big drawings stay quick to work on:
//! - an edit rebuilds only the chunks of the entities it touched (their shapes and snap points), not the whole
//!   drawing;
//! - the screen uploads only the chunks whose version changed (each chunk its own small vertex buffers);
//! - a chunk away from the view, the mouse or a selection window is skipped whole (its box).
//!
//! A chunk takes entities in the block's order until it has `CHUNK_VERTICES` vertices or `CHUNK_ENTITIES`
//! entities, so drawing order is kept. An entity stays in its chunk for good (deleted, it draws nothing there; an
//! undo brings it back to the same place); new ones go to the last chunk, or a new one when it is full.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};

use glam::DVec2;

use crate::geometry::{self, Shapes};
use crate::snap::{self, SnapPoint};
use crate::{Drawing, Handle};

/// The most vertices a chunk takes (one entity larger than this has a chunk of its own). Small chunks make edits
/// and zoomed-in views quick at no cost to the whole view: on an Intel HD 4000 with a 20 M vertex drawing
/// (102 k entities), 4096 / 64 gave 1.7 ms to move an entity and 10 ms a frame at 1/100 of the drawing, against
/// 10 ms and 54 ms with 65536 / 1024; smaller only made the first upload slower.
pub const CHUNK_VERTICES: usize = 4_096;
/// The most entities a chunk takes
pub const CHUNK_ENTITIES: usize = 64;

/// Versions are unique across all chunks ever built: a chunk built again never looks like one already uploaded
static VERSIONS: AtomicU64 = AtomicU64::new(1);

fn next_version() -> u64 {
    VERSIONS.fetch_add(1, Ordering::Relaxed)
}

/// The vertices shapes take on the screen
pub fn vertices(s: &Shapes) -> usize {
    s.strokes.iter().map(|st| st.points.len().saturating_sub(1) * 2).sum::<usize>()
        + s.fills.iter().map(|f| f.triangles.len() * 3).sum::<usize>()
        + s.dots.len()
        + s.pictures.len() * 6
}

#[derive(Debug, Clone)]
pub struct Chunk {
    /// Its entities, in the block's order (some may no longer be in the drawing)
    pub handles: Vec<Handle>,
    pub shapes: Shapes,
    /// Fixed snap points (only for the sheet's own chunks, not for a viewport's with frozen layers)
    pub snaps: Vec<SnapPoint>,
    /// The box around every point drawn (empty: lo > hi)
    pub lo: DVec2,
    pub hi: DVec2,
    /// Its extents for zoom extents: as `geometry::bounds`, leaving out absurd points
    pub extent: Option<(DVec2, DVec2)>,
    /// Changes whenever it is built
    pub version: u64,
}

impl Chunk {
    fn empty() -> Chunk {
        Chunk { handles: Vec::new(), shapes: Shapes::default(), snaps: Vec::new(), lo: DVec2::INFINITY, hi: DVec2::NEG_INFINITY, extent: None, version: next_version() }
    }

    /// Whether its box touches the box `lo`-`hi`
    pub fn touches(&self, lo: DVec2, hi: DVec2) -> bool {
        self.lo.x <= hi.x && self.hi.x >= lo.x && self.lo.y <= hi.y && self.hi.y >= lo.y
    }

    /// Whether something of it may be within `d` of `p`
    pub fn near(&self, p: DVec2, d: f64) -> bool {
        self.touches(p - DVec2::splat(d), p + DVec2::splat(d))
    }

    fn full(&self) -> bool {
        self.handles.len() >= CHUNK_ENTITIES || vertices(&self.shapes) >= CHUNK_VERTICES
    }

    /// Its box, extents and a new version, from its shapes
    fn finish(&mut self) {
        let s = &self.shapes;
        let pts = s
            .strokes
            .iter()
            .flat_map(|st| st.points.iter())
            .chain(s.fills.iter().flat_map(|f| f.triangles.iter().flatten()))
            .chain(s.dots.iter().map(|d| &d.at))
            .chain(s.pictures.iter().flat_map(|p| p.corners.iter()))
            .filter(|p| p.is_finite());
        let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        let mut extent: Option<(DVec2, DVec2)> = None;
        for p in pts {
            lo = lo.min(*p);
            hi = hi.max(*p);
            if p.abs().max_element() < 1e9 {
                extent = Some(extent.map_or((*p, *p), |(a, b)| (a.min(*p), b.max(*p))));
            }
        }
        (self.lo, self.hi, self.extent) = (lo, hi, extent);
        self.version = next_version();
    }
}

/// A block (a sheet's) in chunks, optionally without some layers (a viewport's frozen ones)
#[derive(Debug, Clone, Default)]
pub struct Chunked {
    pub chunks: Vec<Chunk>,
    /// The chunk of each entity
    of: HashMap<Handle, usize>,
    block: String,
    hidden: Vec<String>,
}

impl Chunked {
    /// The block's entities in chunks
    pub fn build(drw: &Drawing, block: &str, hidden: &[String]) -> Chunked {
        let mut out = Chunked { block: block.to_string(), hidden: hidden.to_vec(), ..Default::default() };
        let Some(b) = drw.blocks.get(block) else { return out };
        let mut cur = Chunk::empty();
        for e in b.entities.values() {
            if cur.full() {
                cur.finish();
                out.chunks.push(std::mem::replace(&mut cur, Chunk::empty()));
            }
            geometry::entity_shapes_hiding(drw, e, hidden, &mut cur.shapes);
            if hidden.is_empty() {
                snap::entity_points(drw, e, &mut cur.snaps);
            }
            cur.handles.push(e.handle);
            out.of.insert(e.handle, out.chunks.len());
        }
        if !cur.handles.is_empty() {
            cur.finish();
            out.chunks.push(cur);
        }
        out
    }

    /// These entities changed (added, removed or altered): their chunks are built again.
    pub fn update(&mut self, drw: &Drawing, changed: &[Handle]) {
        let mut dirty = BTreeSet::new();
        for h in changed {
            if let Some(&i) = self.of.get(h) {
                dirty.insert(i);
                continue;
            }
            // new: at the end, as it is in the block
            if self.chunks.last().is_none_or(|c| c.full()) {
                self.chunks.push(Chunk::empty());
            }
            let i = self.chunks.len() - 1;
            self.chunks[i].handles.push(*h);
            self.of.insert(*h, i);
            dirty.insert(i);
        }
        for i in dirty {
            self.rebuild(drw, i);
        }
    }

    fn rebuild(&mut self, drw: &Drawing, i: usize) {
        let block = drw.blocks.get(&self.block);
        let c = &mut self.chunks[i];
        c.handles.sort_by_key(|h| block.and_then(|b| b.entities.get_index_of(h)).unwrap_or(usize::MAX));
        c.handles.dedup();
        c.shapes = Shapes::default();
        c.snaps.clear();
        if let Some(b) = block {
            for h in &c.handles {
                let Some(e) = b.entities.get(h) else { continue };
                geometry::entity_shapes_hiding(drw, e, &self.hidden, &mut c.shapes);
                if self.hidden.is_empty() {
                    snap::entity_points(drw, e, &mut c.snaps);
                }
            }
        }
        c.finish();
    }

    /// The chunk an entity is in
    pub fn chunk_of(&self, h: &Handle) -> Option<usize> {
        self.of.get(h).copied()
    }

    /// The box around what is drawn (as `geometry::bounds`)
    pub fn bounds(&self) -> Option<(DVec2, DVec2)> {
        self.chunks.iter().filter_map(|c| c.extent).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
    }

    /// Everything in one `Shapes` (for small blocks and tests)
    pub fn merged(&self) -> Shapes {
        let mut out = Shapes::default();
        for c in &self.chunks {
            out.strokes.extend(c.shapes.strokes.iter().cloned());
            out.fills.extend(c.shapes.fills.iter().cloned());
            out.dots.extend(c.shapes.dots.iter().cloned());
            out.pictures.extend(c.shapes.pictures.iter().cloned());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Entity, EntityKind, Line};
    use glam::DVec3;

    fn line(h: u64, x: f64) -> Entity {
        Entity {
            handle: Handle(h),
            layer: "0".into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind: EntityKind::Line(Line { start: DVec3::new(x, 0.0, 0.0), end: DVec3::new(x, 1.0, 0.0) }),
        }
    }

    fn drawing(n: u64) -> (Drawing, String) {
        let mut d = Drawing::blank();
        let block = d.sheets.iter().find(|s| s.is_model).unwrap().block.clone();
        let b = d.blocks.get_mut(&block).unwrap();
        for h in 1..=n {
            b.entities.insert(Handle(1000 + h), line(1000 + h, h as f64));
        }
        (d, block)
    }

    #[test]
    fn chunks_hold_the_block_in_order_and_match_the_whole() {
        let (d, block) = drawing(1000);
        let c = Chunked::build(&d, &block, &[]);
        assert_eq!(c.chunks.len(), 1000usize.div_ceil(CHUNK_ENTITIES));
        let whole = geometry::shapes(&d, &block);
        let merged = c.merged();
        assert_eq!(merged.strokes.len(), whole.strokes.len());
        assert!(merged.strokes.iter().zip(&whole.strokes).all(|(a, b)| a.owner == b.owner && a.points == b.points));
        assert_eq!(c.bounds(), geometry::bounds(&whole.strokes));
        assert_eq!(c.chunks[0].snaps.len(), CHUNK_ENTITIES * 3);
        // boxes: the first chunk is the first lines, x = 1, 2...
        assert!(c.chunks[0].near(DVec2::new(10.0, 0.5), 0.1) && !c.chunks[0].near(DVec2::new(900.0, 0.5), 0.1));
    }

    #[test]
    fn an_edit_rebuilds_only_its_chunk() {
        let (mut d, block) = drawing(1000);
        let mut c = Chunked::build(&d, &block, &[]);
        let before: Vec<u64> = c.chunks.iter().map(|k| k.version).collect();
        // move a line of a chunk in the middle
        let h = Handle(1000 + 300);
        d.blocks.get_mut(&block).unwrap().entities.insert(h, line(1300, 5000.0));
        c.update(&d, &[h]);
        let after: Vec<u64> = c.chunks.iter().map(|k| k.version).collect();
        let changed: Vec<usize> = (0..before.len()).filter(|&i| before[i] != after[i]).collect();
        let k = 299 / CHUNK_ENTITIES;
        assert_eq!(changed, vec![k]);
        assert_eq!(c.chunks[k].hi.x, 5000.0);
        // delete it: still in its chunk, drawing nothing; undo brings it back there
        let e = d.blocks.get_mut(&block).unwrap().entities.shift_remove(&h).unwrap();
        c.update(&d, &[h]);
        assert!(c.chunks[k].shapes.strokes.iter().all(|s| s.owner != h));
        d.blocks.get_mut(&block).unwrap().entities.shift_insert(299, h, e);
        c.update(&d, &[h]);
        assert_eq!(c.chunk_of(&h), Some(k));
        assert!(c.chunks[k].shapes.strokes.iter().any(|s| s.owner == h));
        // a new one goes to the last chunk
        let n = Handle(5000);
        d.blocks.get_mut(&block).unwrap().entities.insert(n, line(5000, -3.0));
        c.update(&d, &[n]);
        assert_eq!(c.chunk_of(&n), Some(c.chunks.len() - 1));
        assert_eq!(c.merged().strokes.len(), 1001);
    }
}
