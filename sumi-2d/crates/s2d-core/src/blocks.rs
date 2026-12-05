//! Making and inserting blocks (Gambas' `FBlocks.CreateBlock`, `cadBlocks`, `cadInsert.AddAttribs`).

use glam::{DAffine2, DVec2, DVec3};

use crate::drawing::Block;
use crate::entity::Insert;
use crate::transform::{self, Similarity};
use crate::{explode, geometry, Drawing, Entity, EntityKind};

/// The blocks people insert: not the sheets' blocks, nor anonymous (`*`) or internal (`_`) ones
/// (`fBlocks2.ListedBlocks`).
pub fn insertable(drw: &Drawing) -> Vec<String> {
    let sheets: Vec<&str> = drw.sheets.iter().map(|s| s.block.as_str()).collect();
    drw.blocks.keys().filter(|n| !n.starts_with('*') && !n.starts_with('_') && !sheets.contains(&n.as_str())).cloned().collect()
}

/// The box of what a block draws, in its own coordinates.
pub fn local_bounds(drw: &Drawing, name: &str) -> Option<(DVec2, DVec2)> {
    geometry::bounds(&geometry::shapes(drw, name).strokes)
}

/// Where a block is held while it is placed (`GrabPoint`): its base point, unless that is far from what it
/// draws (blocks from AutoCAD can have it kilometres away), then the middle of its contents. Far: outside the
/// contents' box grown by twice its larger side each way.
pub fn grab_point(drw: &Drawing, name: &str) -> DVec2 {
    let base = drw.blocks.get(name).map_or(DVec2::ZERO, |b| b.base.truncate());
    let Some((lo, hi)) = local_bounds(drw, name) else { return base };
    let grow = 2.0 * (hi - lo).max_element();
    let (lo, hi) = (lo - DVec2::splat(grow), hi + DVec2::splat(grow));
    if base.x >= lo.x && base.x <= hi.x && base.y >= lo.y && base.y <= hi.y { base } else { (lo + hi) / 2.0 }
}

/// What places a block's contents in the drawing: base point to `at`, scaled (X negative: mirrored), turned
/// `rotation` radians.
pub fn insert_matrix(base: DVec2, at: DVec2, scale: DVec2, rotation: f64) -> DAffine2 {
    DAffine2::from_translation(at) * DAffine2::from_angle(rotation) * DAffine2::from_scale(scale) * DAffine2::from_translation(-base)
}

/// The insertion point that leaves the block's grab point under `mouse` (`PlaceInsert`).
pub fn insertion_point(drw: &Drawing, name: &str, mouse: DVec2, scale: DVec2, rotation: f64) -> DVec2 {
    let base = drw.blocks.get(name).map_or(DVec2::ZERO, |b| b.base.truncate());
    let grab = grab_point(drw, name);
    // the grab point as the insert would place it with `at` at the origin
    let m = insert_matrix(base, DVec2::ZERO, scale, rotation);
    mouse - m.transform_point2(grab)
}

/// An INSERT of the block (no ATTRIBs yet).
pub fn new_insert(name: &str, at: DVec2, scale: f64, rotation: f64, mirror: bool) -> Insert {
    let sx = if mirror { -scale } else { scale };
    Insert {
        block: name.to_string(),
        at: at.extend(0.0),
        scale: DVec3::new(sx, scale, scale),
        rotation,
        attribs: vec![],
        columns: 1,
        rows: 1,
        column_spacing: 0.0,
        row_spacing: 0.0,
    }
}

/// The ATTDEFs of a block that ask for a value: not the constant ones (`BlockAttdefs`).
pub fn attdefs(drw: &Drawing, name: &str) -> Vec<Entity> {
    let Some(b) = drw.blocks.get(name) else { return vec![] };
    b.entities.values().filter(|e| matches!(&e.kind, EntityKind::Attdef(a) if a.flags & 2 == 0)).cloned().collect()
}

/// An ATTRIB for each ATTDEF with its value, placed as the block's other parts; on layer 0 they take the
/// insert's (`AddAttribs`). Handles are the caller's to give.
pub fn make_attribs(drw: &Drawing, insert: &Entity, attdefs: &[Entity], values: &[String]) -> Vec<Entity> {
    let EntityKind::Insert(i) = &insert.kind else { return vec![] };
    let base = drw.blocks.get(&i.block).map_or(DVec2::ZERO, |b| b.base.truncate());
    let t = Similarity { m: insert_matrix(base, i.at.truncate(), i.scale.truncate(), i.rotation) };
    attdefs
        .iter()
        .enumerate()
        .filter_map(|(n, d)| {
            let EntityKind::Attdef(a) = &d.kind else { return None };
            let mut a = a.clone();
            if let Some(v) = values.get(n) {
                a.text = v.clone();
            }
            let mut e = d.clone();
            e.kind = EntityKind::Attrib(a);
            if e.layer.is_empty() || e.layer == "0" {
                e.layer = insert.layer.clone();
            }
            e.paper_space = insert.paper_space;
            transform::transform(&mut e, &t);
            Some(e)
        })
        .collect()
}

/// Where the block is inserted: a sheet's or another block's name; None when nothing uses it
/// (`RemoveBlock`'s check).
pub fn used_in(drw: &Drawing, name: &str) -> Option<String> {
    drw.blocks
        .iter()
        .filter(|(n, _)| *n != name)
        .find(|(_, b)| b.entities.values().any(|e| matches!(&e.kind, EntityKind::Insert(i) | EntityKind::Table(i) if i.block == name)))
        .map(|(n, _)| drw.sheets.iter().find(|s| &s.block == n).map_or(n.clone(), |s| s.name.clone()))
}

/// What the block creator keeps of the entities.
#[derive(Debug, Clone, Copy, Default)]
pub struct MakeOptions {
    /// Their layer, line type and colour; else layer 0, ByBlock colour, the first line type (Gambas' "Include
    /// layer, line and colors")
    pub include_data: bool,
    /// Inserts exploded into their parts
    pub explode: bool,
}

/// A new block of copies of `entities`, `base` its insertion point (`CreateBlock`). The drawing's entities stay.
pub fn make_block(drw: &mut Drawing, name: &str, entities: &[Entity], base: DVec2, opts: MakeOptions) -> Result<Block, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Block name is empty".into());
    }
    if drw.blocks.contains_key(name) {
        return Err("Block name is in use".into());
    }
    if entities.is_empty() {
        return Err("The block has no entities".into());
    }
    let mut parts = Vec::new();
    let mut new_blocks = Vec::new();
    for e in entities {
        if opts.explode && matches!(e.kind, EntityKind::Insert(_)) {
            if let Ok(x) = explode::explode(drw, e) {
                parts.extend(x.parts);
                new_blocks.extend(x.blocks);
                continue;
            }
        }
        let (copy, own) = drw.duplicate(e);
        parts.push(copy);
        new_blocks.extend(own);
    }
    let first_line_type = drw.line_types.keys().next().cloned().unwrap_or_else(|| "CONTINUOUS".into());
    let t = Similarity::translation(-base);
    let mut block = Block { name: name.to_string(), layer: "0".into(), explodable: true, scale_uniformly: false, ..Default::default() };
    block.handle = drw.new_handle();
    block.record = drw.new_handle();
    for mut p in parts {
        if !opts.include_data {
            p.layer = "0".into();
            p.color = 0;
            p.line_type = first_line_type.clone();
        }
        p.paper_space = false;
        transform::transform(&mut p, &t);
        block.entities.insert(p.handle, p);
    }
    // the own blocks of copied dimensions move with them
    for mut b in new_blocks {
        for x in b.entities.values_mut() {
            transform::transform(x, &t);
        }
        drw.blocks.insert(b.name.clone(), b);
    }
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Attribute, Line};
    use crate::Handle;

    fn ent(drw: &mut Drawing, layer: &str, kind: EntityKind) -> Entity {
        Entity {
            handle: drw.new_handle(),
            layer: layer.into(),
            color: 3,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        }
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> EntityKind {
        EntityKind::Line(Line { start: DVec3::new(a.0, a.1, 0.0), end: DVec3::new(b.0, b.1, 0.0) })
    }

    #[test]
    fn make_place_and_attribs() {
        let mut drw = Drawing::blank();
        drw.layers.insert("Walls".into(), crate::tables::Layer { name: "Walls".into(), ..drw.layers["0"].clone() });
        let a = ent(&mut drw, "Walls", line((10.0, 10.0), (20.0, 10.0)));
        let b = ent(&mut drw, "Walls", line((20.0, 10.0), (20.0, 15.0)));
        let blk = make_block(&mut drw, "Corner", &[a.clone(), b], DVec2::new(10.0, 10.0), MakeOptions::default()).unwrap();
        assert!(make_block(&mut drw, "", &[a.clone()], DVec2::ZERO, MakeOptions::default()).is_err());
        let first = blk.entities.values().next().unwrap();
        assert_eq!((first.layer.as_str(), first.color), ("0", 0));
        let EntityKind::Line(l) = &first.kind else { panic!() };
        assert_eq!(l.start, DVec3::ZERO);
        drw.blocks.insert(blk.name.clone(), blk);
        assert!(insertable(&drw).contains(&"Corner".to_string()));
        assert_eq!(grab_point(&drw, "Corner"), DVec2::ZERO);
        // placed turned 90°, the grab point under the mouse
        let at = insertion_point(&drw, "Corner", DVec2::new(5.0, 5.0), DVec2::ONE, std::f64::consts::FRAC_PI_2);
        assert!((at - DVec2::new(5.0, 5.0)).length() < 1e-12);
        // a base far away: held by the middle of its contents
        drw.blocks.get_mut("Corner").unwrap().base = DVec3::new(1000.0, 0.0, 0.0);
        assert!((grab_point(&drw, "Corner") - DVec2::new(5.0, 2.5)).length() < 1e-9);
        drw.blocks.get_mut("Corner").unwrap().base = DVec3::ZERO;

        // an ATTDEF that asks, and a constant one
        let att = |flags: i32, tag: &str| Attribute {
            at: DVec3::new(1.0, 0.0, 0.0),
            align_at: None,
            text: "default".into(),
            style: "standard".into(),
            height: 2.0,
            rotation: 0.0,
            width_factor: 1.0,
            oblique: 0.0,
            h_justify: 0,
            v_justify: 0,
            generation_flags: 0,
            tag: tag.into(),
            prompt: String::new(),
            flags,
        };
        let d1 = ent(&mut drw, "0", EntityKind::Attdef(att(0, "NAME")));
        let d2 = ent(&mut drw, "0", EntityKind::Attdef(att(2, "FIXED")));
        let corner = drw.blocks.get_mut("Corner").unwrap();
        corner.entities.insert(d1.handle, d1);
        corner.entities.insert(d2.handle, d2);
        let defs = attdefs(&drw, "Corner");
        assert_eq!(defs.len(), 1);
        let mut ins = ent(&mut drw, "Walls", EntityKind::Insert(new_insert("Corner", DVec2::new(100.0, 0.0), 2.0, 0.0, false)));
        ins.handle = Handle(999);
        let attribs = make_attribs(&drw, &ins, &defs, &["Kitchen".to_string()]);
        let EntityKind::Attrib(a) = &attribs[0].kind else { panic!() };
        assert_eq!((a.text.as_str(), a.at, a.height, attribs[0].layer.as_str()), ("Kitchen", DVec3::new(102.0, 0.0, 0.0), 4.0, "Walls"));
        // in use
        assert_eq!(used_in(&drw, "Corner"), None);
        let model = drw.sheets[0].block.clone();
        drw.blocks.get_mut(&model).unwrap().entities.insert(ins.handle, ins);
        assert_eq!(used_in(&drw, "Corner").as_deref(), Some(drw.sheets[0].name.as_str()));
    }
}
