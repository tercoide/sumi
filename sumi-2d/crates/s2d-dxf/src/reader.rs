//! Reading a DXF: the sections in file order (`dxf.LoadFile`), then the second pass that places what had
//! nowhere to go while reading (`FinishEntities`, `LinkSheets`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use s2d_core::{Block, Drawing, Entity, EntityKind, Handle, Sheet};

use crate::entities::{self, Read};
use crate::tags::{self, records, Record, Tag};
use crate::objects::{self, Layout, Objects};
use crate::{header, tables, Loaded};

pub const MODEL: &str = "*Model_Space";
pub const PAPER: &str = "*Paper_Space";

/// Where an entity was put: a block (by name) or the orphans.
#[derive(Clone)]
enum Place {
    Block(String),
    Orphan,
}

/// The POLYLINE or INSERT whose VERTEX or ATTRIB records may follow.
#[derive(Clone)]
struct Open {
    handle: Handle,
    place: Place,
    attribs: bool,
}

/// The state of one read.
struct Reader {
    drw: Drawing,
    /// Block name by its BLOCK_RECORD handle: entities name their block by it (330)
    by_record: HashMap<u64, String>,
    /// Entities without a block yet
    orphans: Vec<Entity>,
    /// What OBJECTS gave: the sheets waiting for their blocks, the image files
    objects: Objects,
    /// Where each POLYLINE and INSERT went, by handle: their VERTEX and ATTRIB records find them by 330
    containers: HashMap<u64, Place>,
    unsupported: BTreeMap<String, usize>,
    warnings: Vec<String>,
}

/// `dir`: the DXF's folder, where image files are looked for when they aren't where the file says.
pub fn read(tags: &[Tag], dir: Option<&Path>) -> Loaded {
    let mut rd = Reader {
        drw: Drawing::new(),
        by_record: HashMap::new(),
        orphans: Vec::new(),
        containers: HashMap::new(),
        objects: Objects::default(),
        unsupported: BTreeMap::new(),
        warnings: Vec::new(),
    };
    let mut max_handle = 0;
    let mut entities_started = false;
    let mut block_records: Vec<Record> = Vec::new();
    for (name, section) in sections(tags) {
        match name {
            "HEADER" => header::read(section, &mut rd.drw.settings),
            "TABLES" => block_records = tables::read(section, &mut rd.drw),
            "BLOCKS" | "ENTITIES" => {
                if !entities_started {
                    entities_started = true;
                    // a DXF with only ENTITIES: the entities need at least a layer and a line type
                    if rd.drw.layers.is_empty() {
                        tables::read(&[], &mut rd.drw);
                    }
                    rd.block_shells(&block_records);
                }
                if name == "BLOCKS" {
                    rd.blocks(section);
                } else {
                    rd.entities(section, None);
                }
            }
            "OBJECTS" => rd.objects = objects::read(section, &mut rd.drw, &mut rd.warnings),
            // CLASSES are written anew from what the drawing has; THUMBNAILIMAGE and others aren't used
            _ => {}
        }
        max_handle = max_handle.max(highest_handle(section));
    }
    rd.finish();
    rd.resolve_images(dir);
    // handles asked for from now on are above every handle in the file
    rd.drw.next_handle = rd.drw.next_handle.max(max_handle);
    for (gender, n) in rd.unsupported {
        rd.warnings.push(format!("{n} {gender} not read (GambasCAD doesn't use this entity)"));
    }
    Loaded { drawing: rd.drw, warnings: rd.warnings }
}

impl Reader {
    /// An empty block for each BLOCK_RECORD, so that an INSERT or a dimension can name a block defined further
    /// on, and the entities of ENTITIES find their sheet by the record's handle (`StartEntities`).
    fn block_shells(&mut self, records: &[Record]) {
        for r in records {
            let (Some(name), Some(h)) = (r.get(2), r.get(5)) else { continue };
            let record = Handle(tags::handle(h));
            let block = Block {
                name: name.to_string(),
                record,
                layout: Handle(tags::handle(r.str(340))),
                ..Default::default()
            };
            self.by_record.insert(record.0, block.name.clone());
            self.drw.blocks.insert(block.name.clone(), block);
        }
    }

    /// Each BLOCK header and its entities up to ENDBLK (`Load4Blocks`, `StartBlock`).
    fn blocks(&mut self, section: &[Tag]) {
        let recs = records(section);
        let mut i = 0;
        while i < recs.len() {
            if recs[i].kind != "BLOCK" {
                i += 1;
                continue;
            }
            let name = self.start_block(&recs[i]);
            let mut end = i + 1;
            while end < recs.len() && recs[end].kind != "ENDBLK" && recs[end].kind != "BLOCK" {
                end += 1;
            }
            self.add_entities(&recs[i + 1..end], Some(&name));
            // a block without its ENDBLK (some old files): the next BLOCK starts a new one. Gambas read the
            // next block's entities into this one and lost its header.
            if end < recs.len() && recs[end].kind == "BLOCK" {
                self.warnings.push(format!("The block {name} has no ENDBLK"));
                i = end;
            } else {
                i = end + 1;
            }
        }
    }

    /// The block of a BLOCK header: the shell made for its BLOCK_RECORD, or a new one (R12, no record).
    fn start_block(&mut self, h: &Record) -> String {
        let name = h.str(2).to_string();
        let record = tags::handle(h.str(330));
        let mut block = match self.by_record.get(&record).cloned() {
            // the record and the block may write the name differently (case): the block's wins
            Some(shell_name) => {
                let b = self.drw.blocks.shift_remove(&shell_name).unwrap_or_default();
                self.by_record.insert(record, name.clone());
                b
            }
            None => Block { record: Handle(record), ..Default::default() },
        };
        block.name = name.clone();
        block.handle = Handle(tags::handle(h.str(5)));
        block.layer = h.str(8).to_string();
        block.base = entities::point(h, 10);
        block.flags = h.i32(70);
        block.description = h.str(4).to_string();
        // a block repeated in the file replaces the earlier one, as a Gambas Collection does
        self.drw.blocks.insert(name.clone(), block);
        name
    }

    fn entities(&mut self, section: &[Tag], block: Option<&str>) {
        let recs = records(section);
        self.add_entities(&recs, block);
    }

    /// Reads each record and puts the entity in its block: the one being read (BLOCKS), else the one its 330
    /// names; without either it waits for `finish` (`AddDxfEntity`). VERTEX and ATTRIB records go into the
    /// POLYLINE or INSERT (with 66 = 1) they follow, or the one their 330 names.
    fn add_entities(&mut self, recs: &[Record], block: Option<&str>) {
        let mut open: Option<Open> = None;
        for r in recs {
            let owner_handle = tags::handle(r.str(330));
            let e = match entities::read(r, &mut self.drw, &mut self.warnings) {
                Read::Entity(e) => *e,
                Read::Vertex(v) => {
                    let target = open.clone().filter(|o| !o.attribs).or_else(|| self.container(owner_handle));
                    match target.and_then(|o| self.entity_mut(&o)) {
                        Some(Entity { kind: EntityKind::Polyline(p), .. }) => p.vertices.push(v),
                        _ => self.warnings.push(format!("A VERTEX without its POLYLINE (handle {}) was not read", r.str(5))),
                    }
                    continue;
                }
                Read::SeqEnd => {
                    open = None;
                    continue;
                }
                Read::Unsupported => {
                    *self.unsupported.entry(r.kind.to_string()).or_default() += 1;
                    continue;
                }
                Read::Invalid(why) => {
                    self.warnings.push(format!("{why} (handle {}) was not read", r.str(5)));
                    continue;
                }
            };
            if let EntityKind::Attrib(_) = e.kind {
                let target = open.clone().filter(|o| o.attribs).or_else(|| self.container(owner_handle));
                if let Some(Entity { kind: EntityKind::Insert(ins), .. }) = target.and_then(|o| self.entity_mut(&o)) {
                    ins.attribs.push(e);
                    continue;
                }
            }
            let owner = match block {
                Some(name) => Some(name.to_string()),
                None => self.by_record.get(&owner_handle).cloned(),
            };
            let place = match owner.filter(|name| self.drw.blocks.contains_key(name)) {
                Some(name) => Place::Block(name),
                None => Place::Orphan,
            };
            open = match &e.kind {
                EntityKind::Polyline(_) => Some(Open { handle: e.handle, place: place.clone(), attribs: false }),
                EntityKind::Insert(_) if r.i32(66) == 1 => Some(Open { handle: e.handle, place: place.clone(), attribs: true }),
                _ => None,
            };
            if matches!(e.kind, EntityKind::Polyline(_) | EntityKind::Insert(_)) {
                self.containers.insert(e.handle.0, place.clone());
            }
            match place {
                Place::Block(name) => {
                    self.drw.blocks.get_mut(&name).unwrap().entities.insert(e.handle, e);
                }
                Place::Orphan => self.orphans.push(e),
            }
        }
    }

    /// The POLYLINE or INSERT a 330 names.
    fn container(&self, handle: u64) -> Option<Open> {
        let place = self.containers.get(&handle)?.clone();
        Some(Open { handle: Handle(handle), place, attribs: false })
    }

    fn entity_mut(&mut self, o: &Open) -> Option<&mut Entity> {
        match &o.place {
            Place::Block(name) => self.drw.blocks.get_mut(name)?.entities.get_mut(&o.handle),
            Place::Orphan => self.orphans.iter_mut().rev().find(|e| e.handle == o.handle),
        }
    }

    /// The second pass: records without a BLOCK aren't blocks, the Model exists, entities without a block go to
    /// their sheet (`FinishEntities`, `LinkSheets`).
    fn finish(&mut self) {
        self.drw.blocks.retain(|_, b| b.handle.0 != 0 || !b.entities.is_empty() || b.name == MODEL);
        if !self.drw.blocks.contains_key(MODEL) {
            let handle = self.drw.new_handle();
            let record = self.drw.new_handle();
            self.drw.blocks.insert(MODEL.into(), Block { name: MODEL.into(), handle, record, ..Default::default() });
        }
        self.link_sheets();
        for e in std::mem::take(&mut self.orphans) {
            // paper space without an owner (old DXF): the paper sheet's block, if there is one
            let name = if e.paper_space && self.drw.blocks.contains_key(PAPER) { PAPER } else { MODEL };
            self.drw.blocks.get_mut(name).unwrap().entities.insert(e.handle, e);
        }
    }
}

impl Reader {
    /// Each IMAGE holds its IMAGEDEF's handle until here: now its file (`FinishEntities`, `ResolveImagePath`).
    fn resolve_images(&mut self, dir: Option<&Path>) {
        let defs = &self.objects.image_defs;
        let images = self.drw.blocks.values_mut().flat_map(|b| b.entities.values_mut());
        for e in images {
            if let EntityKind::Image(img) = &mut e.kind {
                let written = defs.get(&tags::handle(&img.path)).cloned().unwrap_or_default();
                img.path = resolve_image_path(&written, dir);
            }
        }
    }

    /// `*Paper_Space`, else the first free `*Paper_SpaceN`.
    fn free_paper_block_name(&self) -> String {
        std::iter::once(PAPER.to_string())
            .chain((0..).map(|n| format!("{PAPER}{n}")))
            .find(|n| !self.drw.blocks.contains_key(n))
            .unwrap()
    }

    /// Each sheet gets its block: the one whose BLOCK_RECORD names its LAYOUT (340), or the record its LAYOUT
    /// names (330). Then the Model first, the paper sheets in tab order (`LinkSheets`).
    fn link_sheets(&mut self) {
        let mut unlinked = Vec::new();
        for Layout { mut sheet, record } in std::mem::take(&mut self.objects.layouts) {
            let block = self.drw.blocks.values().find(|b| b.layout == sheet.handle || (record != 0 && b.record.0 == record));
            match block {
                Some(b) => {
                    sheet.block = b.name.clone();
                    self.drw.sheets.push(sheet);
                }
                None => unlinked.push(sheet),
            }
        }
        // no block names them (broken files): the Model's; a paper block no sheet took; else an empty one, as
        // Gambas keeps the sheet
        for mut sheet in unlinked {
            let taken = |name: &str, sheets: &[Sheet]| sheets.iter().any(|s| s.block == name);
            sheet.block = if sheet.is_model {
                MODEL.to_string()
            } else if self.drw.blocks.contains_key(PAPER) && !taken(PAPER, &self.drw.sheets) {
                PAPER.to_string()
            } else {
                let name = self.free_paper_block_name();
                let (handle, record) = (self.drw.new_handle(), self.drw.new_handle());
                let b = Block { name: name.clone(), handle, record, layout: sheet.handle, ..Default::default() };
                self.drw.blocks.insert(name.clone(), b);
                self.warnings.push(format!("The sheet {} had no block; it got an empty one", sheet.name));
                name
            };
            self.drw.sheets.push(sheet);
        }
        if !self.drw.sheets.iter().any(|s| s.is_model) {
            let model = Sheet { name: "Model".into(), is_model: true, block: MODEL.into(), layout_flags: 1, ..Default::default() };
            self.drw.sheets.push(model);
        }
        self.drw.sheets.sort_by_key(|s| (!s.is_model, s.tab_order));
    }
}

/// The file as written (with `\` turned into `/`) if it exists; else relative to the DXF's folder; else the
/// file name alone in that folder; else as written.
fn resolve_image_path(written: &str, dir: Option<&Path>) -> String {
    let path = written.replace('\\', "/");
    if path.is_empty() || Path::new(&path).exists() {
        return path;
    }
    if let Some(dir) = dir {
        let relative = dir.join(&path);
        if !path.starts_with('/') && relative.exists() {
            return relative.to_string_lossy().into_owned();
        }
        if let Some(name) = Path::new(&path).file_name() {
            let beside = dir.join(name);
            if beside.exists() {
                return beside.to_string_lossy().into_owned();
            }
        }
    }
    path
}

/// Each section's name and its tags between `2 <name>` and `0 ENDSEC`.
fn sections(tags: &[Tag]) -> Vec<(&str, &[Tag])> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < tags.len() {
        if !(tags[i].is(0, "SECTION") && tags[i + 1].code == 2) {
            i += 1;
            continue;
        }
        let name = tags[i + 1].value.trim();
        let start = i + 2;
        let mut end = start;
        while end < tags.len() && !tags[end].is(0, "ENDSEC") {
            end += 1;
        }
        out.push((name, &tags[start..end]));
        i = end + 1;
    }
    out
}

/// The highest handle (codes 5 and 105) of a section. In the HEADER a variable's code 5 (`$HANDSEED`) isn't a
/// handle.
fn highest_handle(tags: &[Tag]) -> u64 {
    let mut max = 0;
    let mut after_variable = false;
    for t in tags {
        if (t.code == 5 || t.code == 105) && !after_variable {
            max = max.max(tags::handle(&t.value));
        }
        after_variable = t.code == 9;
    }
    max
}

#[cfg(test)]
mod tests {
    use s2d_core::EntityKind;

    fn dxf(body: &str) -> String {
        let mut s = String::new();
        for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (code, value) = line.split_once(' ').unwrap_or((line, ""));
            s += &format!("{code}\n{value}\n");
        }
        s
    }

    #[test]
    fn entities_without_tables_go_to_the_model() {
        let text = dxf("
            0 SECTION
            2 ENTITIES
            0 LINE
            5 2A
            8 WALLS
            10 1
            20 2
            11 3
            21 4
            0 ARC
            5 2B
            10 0
            20 0
            40 2
            50 90
            51 180
            0 CIRCLE
            5 2C
            10 0
            20 0
            0 LWPOLYLINE
            5 2D
            70 1
            10 0
            20 0
            42 0.5
            10 1
            20 0
            10 0
            20 0
            0 ENDSEC
            0 EOF");
        let loaded = crate::read_dxf_bytes(text.as_bytes()).unwrap();
        let d = &loaded.drawing;
        let model = &d.blocks["*Model_Space"].entities;
        assert_eq!(model.len(), 3, "the CIRCLE without radius is left out");
        assert!(loaded.warnings.iter().any(|w| w.contains("CIRCLE without radius")));
        // a layer that isn't in the table is created
        assert!(d.layers.contains_key("WALLS"));
        let line = model.values().find(|e| e.handle.0 == 0x2A).unwrap();
        assert_eq!(line.color, 256);
        assert_eq!(line.line_width, s2d_core::lineweights::BY_LAYER);
        let EntityKind::Arc(a) = &model.values().find(|e| e.handle.0 == 0x2B).unwrap().kind else { panic!() };
        assert!((a.start_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let EntityKind::LwPolyline(p) = &model.values().find(|e| e.handle.0 == 0x2D).unwrap().kind else { panic!() };
        assert!(p.closed);
        assert_eq!(p.vertices.len(), 2, "the repeated first vertex is dropped");
        assert_eq!(p.vertices[0].bulge, 0.5);
        // new handles start above every handle in the file
        assert!(d.next_handle >= 0x2D);
    }

    #[test]
    fn a_block_without_endblk_ends_at_the_next_block() {
        let text = dxf("
            0 SECTION
            2 BLOCKS
            0 BLOCK
            5 10
            2 A
            0 LINE
            5 11
            0 BLOCK
            5 12
            2 B
            0 POINT
            5 13
            0 ENDBLK
            0 ENDSEC
            0 EOF");
        let loaded = crate::read_dxf_bytes(text.as_bytes()).unwrap();
        let d = &loaded.drawing;
        assert_eq!(d.blocks["A"].entities.len(), 1);
        assert_eq!(d.blocks["B"].entities.len(), 1);
        assert!(loaded.warnings.iter().any(|w| w.contains("no ENDBLK")));
    }

    #[test]
    fn vertices_and_attribs_go_to_their_owner() {
        let text = dxf("
            0 SECTION
            2 ENTITIES
            0 POLYLINE
            5 20
            70 1
            0 VERTEX
            10 0
            20 0
            0 VERTEX
            10 5
            20 0
            42 1
            0 SEQEND
            0 INSERT
            5 30
            2 DOOR
            66 1
            50 90
            0 ATTRIB
            1 D-1
            2 MARK
            0 SEQEND
            0 ENDSEC
            0 EOF");
        let loaded = crate::read_dxf_bytes(text.as_bytes()).unwrap();
        let model = &loaded.drawing.blocks["*Model_Space"].entities;
        assert_eq!(model.len(), 2, "VERTEX, ATTRIB and SEQEND aren't entities of their own");
        let EntityKind::Polyline(p) = &model[&s2d_core::Handle(0x20)].kind else { panic!() };
        assert!(p.closed());
        assert_eq!(p.vertices.len(), 2);
        assert_eq!(p.vertices[1].bulge, 1.0);
        let EntityKind::Insert(ins) = &model[&s2d_core::Handle(0x30)].kind else { panic!() };
        assert!((ins.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let EntityKind::Attrib(a) = &ins.attribs[0].kind else { panic!() };
        // R12: no subclass markers, the tag is read anyway
        assert_eq!((a.tag.as_str(), a.text.as_str()), ("MARK", "D-1"));
    }

    #[test]
    fn text_becomes_mtext() {
        let text = dxf("
            0 SECTION
            2 ENTITIES
            0 TEXT
            5 40
            10 0
            20 0
            40 3
            1 %%c12 {plain}
            72 1
            73 1
            11 10
            21 0
            0 TEXT
            5 41
            10 0
            20 0
            40 2
            1 fit
            72 5
            11 8
            21 0
            0 MTEXT
            5 42
            10 1
            20 1
            40 2
            41 30
            71 5
            3 first \\Ppart,
            1 {\\H0.5x; second}
            0 ENDSEC
            0 EOF");
        let loaded = crate::read_dxf_bytes(text.as_bytes()).unwrap();
        let model = &loaded.drawing.blocks["*Model_Space"].entities;
        let mtext = |h: u64| match &model[&s2d_core::Handle(h)].kind {
            EntityKind::MText(m) => m.clone(),
            _ => panic!("not an MTEXT"),
        };
        // bottom center: anchored at the second point, a third of the height up, on the baseline row
        let m = mtext(0x40);
        assert_eq!((m.at.x, m.at.y), (10.0, 1.0));
        assert_eq!(m.content.attachment(), 8);
        assert_eq!(m.content.plain(), "\u{2205}12 {plain}", "a TEXT has no MTEXT codes");
        let m = mtext(0x41);
        assert!(matches!(m.content.frame, s2d_core::text::TextFrame::Fit { end } if end.x == 8.0));
        // MTEXT: 3 comes before 1; the box width and attachment
        let m = mtext(0x42);
        assert_eq!(m.content.plain(), "first \npart, second");
        assert_eq!(m.content.attachment(), 5);
        assert!(matches!(m.content.frame, s2d_core::text::TextFrame::Box { width } if width == 30.0));
        assert_eq!(m.content.paragraphs[1].runs[1].format.size, 0.5);
    }

    #[test]
    fn layouts_become_sheets_with_their_viewports() {
        let text = dxf("
            0 SECTION
            2 TABLES
            0 TABLE
            2 BLOCK_RECORD
            0 BLOCK_RECORD
            5 1F
            2 *Paper_Space
            340 22
            0 ENDTAB
            0 ENDSEC
            0 SECTION
            2 ENTITIES
            0 VIEWPORT
            5 30
            330 1F
            67 1
            10 100
            20 50
            40 200
            41 100
            68 1
            69 2
            12 10
            22 20
            45 50
            0 ENDSEC
            0 SECTION
            2 OBJECTS
            0 LAYOUT
            5 22
            100 AcDbPlotSettings
            7 monochrome.ctb
            100 AcDbLayout
            1 Plano
            71 1
            10 0
            20 0
            11 420
            21 297
            330 1F
            0 ENDSEC
            0 EOF");
        let loaded = crate::read_dxf_bytes(text.as_bytes()).unwrap();
        let d = &loaded.drawing;
        assert_eq!(d.sheets.len(), 2);
        assert!(d.sheets[0].is_model, "the Model is made when the file has no LAYOUT for it, and goes first");
        let paper = &d.sheets[1];
        assert_eq!((paper.name.as_str(), paper.block.as_str()), ("Plano", "*Paper_Space"));
        assert_eq!(d.settings.plot_color_style, 0);
        let EntityKind::Viewport(v) = &d.blocks["*Paper_Space"].entities[&s2d_core::Handle(0x30)].kind else { panic!() };
        // 100 paper units show 50 model units: scale 2; the view center (10, 20) lands on the rectangle's center
        assert_eq!(v.scale, 2.0);
        assert_eq!(v.pan, glam::DVec2::new(100.0 - 20.0, 50.0 - 40.0));
        assert!(v.visible());
    }

    #[test]
    fn dimensions_types_overrides_and_angular_by_two_lines() {
        let text = dxf("
            0 SECTION
            2 ENTITIES
            0 DIMENSION
            5 50
            2 *D1
            3 NOSUCHSTYLE
            70 2
            13 10
            23 0
            14 5
            24 0
            15 0
            25 5
            10 0
            20 10
            16 3
            26 3
            1001 ACAD
            1000 DSTYLE
            1002 {
            1070 41
            1040 0.25
            1070 999
            1040 7
            1070 340
            1005 11
            1002 }
            0 ENDSEC
            0 EOF");
        let loaded = crate::read_dxf_bytes(text.as_bytes()).unwrap();
        let model = &loaded.drawing.blocks["*Model_Space"].entities;
        let EntityKind::Dimension(d) = &model[&s2d_core::Handle(0x50)].kind else { panic!() };
        assert_eq!(d.kind, s2d_core::entity::DimensionKind::Angular3Point);
        // the lines 13-14 and 15-10 meet at the origin: 15 is the vertex, 13 and 14 the far ends, 10 the arc's place
        assert_eq!(d.points[5].truncate(), glam::DVec2::ZERO);
        assert_eq!(d.points[3].truncate(), glam::DVec2::new(10.0, 0.0));
        assert_eq!(d.points[4].truncate(), glam::DVec2::new(0.0, 10.0));
        assert_eq!(d.points[0].truncate(), glam::DVec2::new(3.0, 3.0));
        // an unknown style is the drawing's first; only known variables become overrides; the block doesn't exist
        assert_eq!(d.style, "standard");
        assert_eq!(d.overrides, vec![("dimasz".to_string(), "0.25".to_string())]);
        assert!(d.block.is_empty() && !d.keep_file_block);
    }

    #[test]
    fn tables_images_and_mline_styles() {
        let text = dxf("
            0 SECTION
            2 ENTITIES
            0 ACAD_TABLE
            5 60
            100 AcDbBlockReference
            2 *T1
            10 5
            20 6
            100 AcDbTable
            2 NOT_THE_BLOCK
            10 99
            0 IMAGE
            5 61
            10 0
            20 0
            11 0.1
            21 0
            12 0
            22 0.1
            13 640
            23 480
            340 70
            0 ENDSEC
            0 SECTION
            2 OBJECTS
            0 IMAGEDEF
            5 70
            1 C:\\pics\\photo.png
            0 MLINESTYLE
            5 71
            2 TWO
            70 1
            62 3
            71 2
            49 0.5
            62 1
            6 BYLAYER
            49 -0.5
            62 5
            6 DASHED
            0 ENDSEC
            0 EOF");
        let loaded = crate::read_dxf_bytes(text.as_bytes()).unwrap();
        let d = &loaded.drawing;
        let model = &d.blocks["*Model_Space"].entities;
        let EntityKind::Table(t) = &model[&s2d_core::Handle(0x60)].kind else { panic!() };
        assert_eq!((t.block.as_str(), t.at.x), ("*T1", 5.0), "only what comes before AcDbTable");
        let EntityKind::Image(i) = &model[&s2d_core::Handle(0x61)].kind else { panic!() };
        // not found anywhere: the path as written, with / instead of \\
        assert_eq!(i.path, "C:/pics/photo.png");
        let m = &d.mline_styles["TWO"];
        assert!(m.fill_on);
        assert_eq!(m.fill_color, 3);
        assert_eq!(m.elements.len(), 2);
        assert_eq!((m.elements[1].offset, m.elements[1].color, m.elements[1].line_type.as_str()), (-0.5, 5, "DASHED"));
    }
}
