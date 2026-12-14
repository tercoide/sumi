//! The block library (Gambas' `BlockLibrary`): a folder of DXF files, one block each, in folders by family and
//! subfamily. A file's Model becomes a block of the drawing; a block is saved as a drawing of its own.

use std::path::{Path, PathBuf};

use crate::drawing::Block;
use crate::transform::{self, Similarity};
use crate::{explode, Drawing, Entity, EntityKind};

/// The characters a name can't have, as a file or folder name.
const BAD: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// `name` with what a file name can't have replaced by "_" (`SafeName`).
pub fn safe_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if BAD.contains(&c) { '_' } else { c }).collect();
    match s.strip_prefix('.') {
        Some(rest) => format!("_{rest}"),
        None => s,
    }
}

/// A name that can be a file or folder name as it is (`IsValidName`).
pub fn is_valid_name(name: &str) -> bool {
    !name.trim().is_empty() && safe_name(name) == name
}

/// `name`, or `name1`, `name2`... the first the drawing has no block with (`FreeName`).
pub fn free_name(drw: &Drawing, name: &str) -> String {
    let mut i = 0;
    let mut out = name.to_string();
    while drw.blocks.contains_key(&out) {
        i += 1;
        out = format!("{name}{i}");
    }
    out
}

/// Whether a file can be a block (`IsBlockFile`): a DXF or an SVG.
pub fn is_block_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf") || e.eq_ignore_ascii_case("svg"))
}

/// The folders in `dir`, sorted (`Folders`).
pub fn folders(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|r| r.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

/// The block files in `dir`, and in its folders too with `deep` (`Files`).
pub fn files(dir: &Path, deep: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect(dir, deep, &mut out);
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}

fn collect(dir: &Path, deep: bool, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            if deep {
                collect(&p, deep, out);
            }
        } else if is_block_file(&p) {
            out.push(p);
        }
    }
}

/// The library's files whose name has `text` (any case), at most `max` (`Search`).
pub fn search(root: &Path, text: &str, max: usize) -> Vec<PathBuf> {
    let text = text.to_lowercase();
    let mut v: Vec<PathBuf> =
        files(root, true).into_iter().filter(|p| p.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().contains(&text))).collect();
    v.truncate(max);
    v
}

/// The blocks an entity uses: an insert's, a table's, a dimension's.
fn block_of(e: &Entity) -> Option<&str> {
    match &e.kind {
        EntityKind::Insert(i) | EntityKind::Table(i) => Some(&i.block),
        EntityKind::Dimension(d) if !d.block.is_empty() => Some(&d.block),
        _ => None,
    }
}

fn set_block_of(e: &mut Entity, name: &str) {
    match &mut e.kind {
        EntityKind::Insert(i) | EntityKind::Table(i) => i.block = name.to_string(),
        EntityKind::Dimension(d) => d.block = name.to_string(),
        _ => {}
    }
}

/// The text style an entity names, if any.
fn text_style_of(e: &Entity) -> Option<&str> {
    match &e.kind {
        EntityKind::MText(m) => Some(&m.content.style),
        EntityKind::Attdef(a) | EntityKind::Attrib(a) => Some(&a.style),
        _ => None,
    }
}

/// The dimension style an entity names, if any.
fn dim_style_of(e: &Entity) -> Option<&str> {
    match &e.kind {
        EntityKind::Dimension(d) => Some(&d.style),
        EntityKind::Leader(l) => Some(&l.style),
        _ => None,
    }
}

/// Copies into `to` the line type, text style and dimension style `e` names, from `from`, when `to` lacks them
/// (`AdoptStyles`, `AddToFile`). A layer `to` lacks becomes layer 0, or is copied with `copy_layers`.
fn adopt(to: &mut Drawing, from: &Drawing, e: &mut Entity, copy_layers: bool) {
    let lt = e.line_type.clone();
    if !to.line_types.contains_key(&lt) {
        if let Some(t) = from.line_types.get(&lt) {
            let mut t = t.clone();
            t.handle = to.new_handle();
            to.line_types.insert(lt, t);
        } else if !matches!(lt.to_uppercase().as_str(), "BYLAYER" | "BYBLOCK") {
            e.line_type = "BYLAYER".into();
        }
    }
    if let Some(s) = text_style_of(e).map(str::to_string) {
        if !to.text_styles.contains_key(&s) {
            if let Some(t) = from.text_styles.get(&s) {
                let mut t = t.clone();
                t.handle = to.new_handle();
                to.text_styles.insert(s, t);
            }
        }
    }
    if let Some(s) = dim_style_of(e).map(str::to_string) {
        if !to.dim_styles.contains_key(&s) {
            if let Some(t) = from.dim_styles.get(&s) {
                let mut t = t.clone();
                t.handle = to.new_handle();
                to.dim_styles.insert(s, t);
            }
        }
    }
    if !to.layers.contains_key(&e.layer) {
        match (copy_layers, from.layers.get(&e.layer)) {
            (true, Some(l)) => {
                let mut l = l.clone();
                l.handle = to.new_handle();
                if !to.line_types.contains_key(&l.line_type) {
                    if let Some(t) = from.line_types.get(&l.line_type) {
                        let mut t = t.clone();
                        t.handle = to.new_handle();
                        to.line_types.insert(l.line_type.clone(), t);
                    }
                }
                to.layers.insert(l.name.clone(), l);
            }
            _ => e.layer = "0".into(),
        }
    }
}

/// Copies block `name` of `from` into `to` with its nested blocks, unless `to` has a named block by that name
/// already (then that one is used). Anonymous blocks (`*D`...) get a free name. Returns the name in `to`.
fn copy_block(to: &mut Drawing, from: &Drawing, name: &str, depth: usize) -> Option<String> {
    let b = from.blocks.get(name)?;
    if !name.starts_with('*') && to.blocks.contains_key(name) {
        return Some(name.to_string());
    }
    if depth > 32 {
        return None;
    }
    let new_name = if name.starts_with('*') { to.anonymous_name(&name[..name.len().min(2)]) } else { name.to_string() };
    // reserve the name before the nested ones are copied
    let mut copy = Block { name: new_name.clone(), base: b.base, flags: b.flags, layer: "0".into(), explodable: b.explodable, ..Default::default() };
    copy.handle = to.new_handle();
    copy.record = to.new_handle();
    to.blocks.insert(new_name.clone(), copy.clone());
    for e in b.entities.values() {
        let mut x = e.clone();
        x.handle = to.new_handle();
        if let EntityKind::Insert(i) = &mut x.kind {
            for a in &mut i.attribs {
                a.handle = to.new_handle();
            }
        }
        if let Some(inner) = block_of(e).map(str::to_string) {
            match copy_block(to, from, &inner, depth + 1) {
                Some(n) => set_block_of(&mut x, &n),
                None => continue,
            }
        }
        adopt(to, from, &mut x, false);
        copy.entities.insert(x.handle, x);
    }
    to.blocks.insert(new_name.clone(), copy);
    Some(new_name)
}

/// Adds the Model of `file` (a drawing read from the library) to `drw` as block `name` (`AddBlock`): its entities
/// on layer 0, their styles and blocks brought along. Not undoable, as in Gambas.
pub fn add_block(drw: &mut Drawing, file: &Drawing, name: &str) -> Result<(), String> {
    let model = file.sheets.iter().find(|s| s.is_model).map(|s| s.block.clone()).ok_or("The file has no Model")?;
    let entities: Vec<Entity> = file.blocks.get(&model).map(|b| b.entities.values().cloned().collect()).unwrap_or_default();
    if entities.is_empty() {
        return Err("The file draws nothing".into());
    }
    if drw.blocks.contains_key(name) {
        return Err(format!("The drawing already has a block named {name}"));
    }
    let mut block = Block { name: name.to_string(), layer: "0".into(), explodable: true, ..Default::default() };
    block.handle = drw.new_handle();
    block.record = drw.new_handle();
    drw.blocks.insert(name.to_string(), block.clone());
    for e in entities {
        let mut x = e.clone();
        x.handle = drw.new_handle();
        x.layer = "0".into();
        x.paper_space = false;
        if let EntityKind::Insert(i) = &mut x.kind {
            for a in &mut i.attribs {
                a.handle = drw.new_handle();
            }
        }
        if let Some(inner) = block_of(&e).map(str::to_string) {
            match copy_block(drw, file, &inner, 0) {
                Some(n) => set_block_of(&mut x, &n),
                None => continue,
            }
        }
        adopt(drw, file, &mut x, false);
        block.entities.insert(x.handle, x);
    }
    drw.blocks.insert(name.to_string(), block);
    Ok(())
}

/// A drawing of its own with block `name` in its Model (`SaveBlock`): inserts in it exploded into their parts,
/// what is hidden left out, moved so that its base point is the origin, with the layers, line types and styles
/// it uses.
pub fn block_drawing(drw: &Drawing, name: &str) -> Result<Drawing, String> {
    let b = drw.blocks.get(name).ok_or_else(|| format!("No block {name}"))?;
    let mut out = Drawing::blank();
    out.settings.units = drw.settings.units;
    out.settings.metric = drw.settings.metric;
    let model = out.sheets[0].block.clone();
    let back = Similarity::translation(-b.base.truncate());
    let mut parts: Vec<Entity> = Vec::new();
    // exploding takes handles: on a copy, the drawing stays as it is
    let mut scratch = drw.clone();
    for e in b.entities.values().filter(|e| e.visible) {
        if matches!(e.kind, EntityKind::Insert(_)) {
            if let Ok(x) = explode::explode(&mut scratch, e) {
                parts.extend(x.parts);
                for nb in x.blocks {
                    scratch.blocks.insert(nb.name.clone(), nb);
                }
                continue;
            }
        }
        parts.push(e.clone());
    }
    for mut e in parts {
        e.handle = out.new_handle();
        // a dimension's own block goes with it
        if let Some(inner) = block_of(&e).map(str::to_string) {
            match copy_block(&mut out, &scratch, &inner, 0) {
                Some(n) => set_block_of(&mut e, &n),
                None => continue,
            }
        }
        adopt(&mut out, &scratch, &mut e, true);
        transform::transform(&mut e, &back);
        out.blocks.get_mut(&model).map(|m| m.entities.insert(e.handle, e));
    }
    // the dimensions' blocks move with them
    for n in out.blocks.keys().filter(|n| n.starts_with("*D")).cloned().collect::<Vec<_>>() {
        if let Some(blk) = out.blocks.get_mut(&n) {
            for x in blk.entities.values_mut() {
                transform::transform(x, &back);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Insert, Line};
    use glam::DVec3;

    fn ent(drw: &mut Drawing, layer: &str, kind: EntityKind) -> Entity {
        Entity {
            handle: drw.new_handle(),
            layer: layer.into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        }
    }

    #[test]
    fn names() {
        assert_eq!(safe_name("a/b:c"), "a_b_c");
        assert_eq!(safe_name(".x"), "_x");
        assert!(is_valid_name("Door 90"));
        assert!(!is_valid_name("a?") && !is_valid_name("  "));
    }

    #[test]
    fn a_block_saved_and_brought_back() {
        let mut drw = Drawing::blank();
        let mut walls = drw.layers["0"].clone();
        walls.name = "Walls".into();
        drw.layers.insert("Walls".into(), walls);
        // block "Leaf" (a line), inside block "Door" with a line of its own; Door's base at (10, 0)
        let l = ent(&mut drw, "Walls", EntityKind::Line(Line { start: DVec3::new(10.0, 0.0, 0.0), end: DVec3::new(10.0, 5.0, 0.0) }));
        let mut leaf = Block { name: "Leaf".into(), layer: "0".into(), ..Default::default() };
        leaf.entities.insert(l.handle, l);
        drw.blocks.insert("Leaf".into(), leaf);
        let own = ent(&mut drw, "Walls", EntityKind::Line(Line { start: DVec3::new(10.0, 0.0, 0.0), end: DVec3::new(20.0, 0.0, 0.0) }));
        let ins = ent(
            &mut drw,
            "0",
            EntityKind::Insert(Insert { block: "Leaf".into(), at: DVec3::ZERO, scale: DVec3::ONE, rotation: 0.0, attribs: vec![], columns: 1, rows: 1, column_spacing: 0.0, row_spacing: 0.0 }),
        );
        let mut door = Block { name: "Door".into(), layer: "0".into(), base: DVec3::new(10.0, 0.0, 0.0), ..Default::default() };
        door.entities.insert(own.handle, own);
        door.entities.insert(ins.handle, ins);
        drw.blocks.insert("Door".into(), door);

        // saved: the insert exploded, moved to the origin, with its layer
        let file = block_drawing(&drw, "Door").unwrap();
        let model = &file.blocks[&file.sheets[0].block];
        assert_eq!(model.entities.len(), 2);
        assert!(file.layers.contains_key("Walls"));
        let starts: Vec<DVec3> = model.entities.values().filter_map(|e| if let EntityKind::Line(l) = &e.kind { Some(l.start) } else { None }).collect();
        assert!(starts.iter().all(|p| *p == DVec3::ZERO), "{starts:?}");

        // brought into another drawing: on layer 0
        let mut other = Drawing::blank();
        add_block(&mut other, &file, "Door").unwrap();
        assert!(add_block(&mut other, &file, "Door").is_err());
        assert_eq!(free_name(&other, "Door"), "Door1");
        let b = &other.blocks["Door"];
        assert_eq!(b.entities.len(), 2);
        assert!(b.entities.values().all(|e| e.layer == "0"));
        // an insert inside a library file brings its block
        let mut lib = Drawing::blank();
        let m = lib.sheets[0].block.clone();
        let l = ent(&mut lib, "0", EntityKind::Line(Line { start: DVec3::ZERO, end: DVec3::X }));
        let mut inner = Block { name: "Inner".into(), layer: "0".into(), ..Default::default() };
        inner.entities.insert(l.handle, l);
        lib.blocks.insert("Inner".into(), inner);
        let i = ent(
            &mut lib,
            "0",
            EntityKind::Insert(Insert { block: "Inner".into(), at: DVec3::ZERO, scale: DVec3::ONE, rotation: 0.0, attribs: vec![], columns: 1, rows: 1, column_spacing: 0.0, row_spacing: 0.0 }),
        );
        lib.blocks.get_mut(&m).unwrap().entities.insert(i.handle, i);
        add_block(&mut other, &lib, "Outer").unwrap();
        assert!(other.blocks.contains_key("Inner"));
    }
}
