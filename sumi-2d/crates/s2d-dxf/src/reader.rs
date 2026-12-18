//! Lectura de un DXF: las secciones en el orden del archivo (`dxf.LoadFile`), y luego la segunda pasada que ubica lo
//! que no tenía dónde ir mientras se leía (`FinishEntities`, `LinkSheets`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use s2d_core::{Block, Drawing, Entity, EntityKind, Handle, Sheet};

use crate::entities::{self, Read};
use crate::tags::{self, records, Record, Tag};
use crate::objects::{self, Layout, Objects};
use crate::{header, tables, Loaded};

// Los nombres de los bloques de los espacios modelo y papel.
pub const MODEL: &str = "*Model_Space";
pub const PAPER: &str = "*Paper_Space";

/// Dónde se puso una entidad: un bloque (por nombre) o los huérfanos.
#[derive(Clone)]
enum Place {
    Block(String),
    Orphan,
}

/// El POLYLINE o INSERT al que pueden seguir registros VERTEX o ATTRIB.
#[derive(Clone)]
struct Open {
    handle: Handle,
    place: Place,
    attribs: bool,
}

/// El estado de una lectura.
struct Reader {
    drw: Drawing,
    /// Nombre del bloque por el handle de su BLOCK_RECORD: las entidades nombran su bloque con él (330)
    by_record: HashMap<u64, String>,
    /// Entidades que todavía no tienen bloque
    orphans: Vec<Entity>,
    /// Lo que dio OBJECTS: las hojas que esperan sus bloques, los archivos de imagen
    objects: Objects,
    /// Adónde fue cada POLYLINE e INSERT, por handle: sus registros VERTEX y ATTRIB los hallan por el 330
    containers: HashMap<u64, Place>,
    // entidades no soportadas, contadas por tipo, para avisar al final
    unsupported: BTreeMap<String, usize>,
    warnings: Vec<String>,
}

/// `dir`: la carpeta del DXF, donde se buscan los archivos de imagen cuando no están donde dice el archivo.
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
    // el handle más alto del archivo, para que los nuevos queden por encima
    let mut max_handle = 0;
    let mut entities_started = false;
    let mut block_records: Vec<Record> = Vec::new();
    // las secciones, una por una, en el orden del archivo
    for (name, section) in sections(tags) {
        match name {
            "HEADER" => header::read(section, &mut rd.drw.settings),
            "TABLES" => block_records = tables::read(section, &mut rd.drw),
            "BLOCKS" | "ENTITIES" => {
                if !entities_started {
                    entities_started = true;
                    // un DXF con sólo ENTITIES: las entidades necesitan al menos una capa y un tipo de línea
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
            // CLASSES se escriben de nuevo con lo que tiene el dibujo; THUMBNAILIMAGE y otras no se usan
            _ => {}
        }
        max_handle = max_handle.max(highest_handle(section));
    }
    rd.finish();
    rd.resolve_images(dir);
    // los handles que se pidan de ahora en más quedan por encima de todos los del archivo
    rd.drw.next_handle = rd.drw.next_handle.max(max_handle);
    for (gender, n) in rd.unsupported {
        rd.warnings.push(format!("{n} {gender} not read (GambasCAD doesn't use this entity)"));
    }
    Loaded { drawing: rd.drw, warnings: rd.warnings }
}

impl Reader {
    /// Un bloque vacío por cada BLOCK_RECORD, para que un INSERT o una cota pueda nombrar un bloque definido más
    /// adelante, y las entidades de ENTITIES hallen su hoja por el handle del registro (`StartEntities`).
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

    /// Cada encabezado BLOCK y sus entidades hasta ENDBLK (`Load4Blocks`, `StartBlock`).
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
            // un bloque sin su ENDBLK (algunos archivos viejos): el próximo BLOCK empieza uno nuevo. Gambas leía las
            // entidades del bloque siguiente en éste y perdía su encabezado.
            if end < recs.len() && recs[end].kind == "BLOCK" {
                self.warnings.push(format!("The block {name} has no ENDBLK"));
                i = end;
            } else {
                i = end + 1;
            }
        }
    }

    /// El bloque de un encabezado BLOCK: la cáscara hecha para su BLOCK_RECORD, o uno nuevo (R12, sin registro).
    fn start_block(&mut self, h: &Record) -> String {
        let name = h.str(2).to_string();
        let record = tags::handle(h.str(330));
        let mut block = match self.by_record.get(&record).cloned() {
            // el registro y el bloque pueden escribir el nombre distinto (mayúsculas): gana el del bloque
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
        // un bloque repetido en el archivo reemplaza al anterior, como hace una Collection de Gambas
        self.drw.blocks.insert(name.clone(), block);
        name
    }

    // Lee las entidades de una sección y las pone en su bloque.
    fn entities(&mut self, section: &[Tag], block: Option<&str>) {
        let recs = records(section);
        self.add_entities(&recs, block);
    }

    /// Lee cada registro y pone la entidad en su bloque: el que se está leyendo (BLOCKS), si no el que nombra su 330;
    /// sin ninguno espera a `finish` (`AddDxfEntity`). Los registros VERTEX y ATTRIB van al POLYLINE o INSERT (con
    /// 66 = 1) que siguen, o al que nombra su 330.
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

    /// El POLYLINE o INSERT que nombra un 330.
    fn container(&self, handle: u64) -> Option<Open> {
        let place = self.containers.get(&handle)?.clone();
        Some(Open { handle: Handle(handle), place, attribs: false })
    }

    // La entidad abierta (POLYLINE o INSERT) para agregarle vértices o atributos.
    fn entity_mut(&mut self, o: &Open) -> Option<&mut Entity> {
        match &o.place {
            Place::Block(name) => self.drw.blocks.get_mut(name)?.entities.get_mut(&o.handle),
            Place::Orphan => self.orphans.iter_mut().rev().find(|e| e.handle == o.handle),
        }
    }

    /// La segunda pasada: los registros sin BLOCK no son bloques, existe el Model, las entidades sin bloque van a su
    /// hoja (`FinishEntities`, `LinkSheets`).
    fn finish(&mut self) {
        self.drw.blocks.retain(|_, b| b.handle.0 != 0 || !b.entities.is_empty() || b.name == MODEL);
        if !self.drw.blocks.contains_key(MODEL) {
            let handle = self.drw.new_handle();
            let record = self.drw.new_handle();
            self.drw.blocks.insert(MODEL.into(), Block { name: MODEL.into(), handle, record, ..Default::default() });
        }
        self.link_sheets();
        for e in std::mem::take(&mut self.orphans) {
            // espacio papel sin dueño (DXF viejo): el bloque de la hoja de papel, si hay uno
            let name = if e.paper_space && self.drw.blocks.contains_key(PAPER) { PAPER } else { MODEL };
            self.drw.blocks.get_mut(name).unwrap().entities.insert(e.handle, e);
        }
    }
}

impl Reader {
    /// Cada IMAGE tiene hasta aquí el handle de su IMAGEDEF: ahora su archivo (`FinishEntities`, `ResolveImagePath`).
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

    /// `*Paper_Space`, si no el primer `*Paper_SpaceN` libre.
    fn free_paper_block_name(&self) -> String {
        std::iter::once(PAPER.to_string())
            .chain((0..).map(|n| format!("{PAPER}{n}")))
            .find(|n| !self.drw.blocks.contains_key(n))
            .unwrap()
    }

    /// Cada hoja recibe su bloque: el que el BLOCK_RECORD nombra a su LAYOUT (340), o el registro que nombra su
    /// LAYOUT (330). Luego el Model primero, las hojas de papel en el orden de sus pestañas (`LinkSheets`).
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
        // ningún bloque las nombra (archivos rotos): el del Model; un bloque de papel que ninguna hoja tomó; si no
        // uno vacío, como Gambas conserva la hoja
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

/// El archivo como está escrito (con `\` pasada a `/`) si existe; si no relativo a la carpeta del DXF; si no el
/// nombre del archivo solo en esa carpeta; si no como está escrito.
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

/// El nombre de cada sección y sus tags entre `2 <nombre>` y `0 ENDSEC`.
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

/// El handle más alto (códigos 5 y 105) de una sección. En el HEADER el código 5 de una variable (`$HANDSEED`) no es
/// un handle.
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
        // una capa que no está en la tabla se crea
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
        // los handles nuevos empiezan por encima de todos los del archivo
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
        // R12: sin marcadores de subclase, el tag se lee igual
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
        // abajo al centro: anclado en el segundo punto, un tercio de la altura arriba, en la fila de la línea base
        let m = mtext(0x40);
        assert_eq!((m.at.x, m.at.y), (10.0, 1.0));
        assert_eq!(m.content.attachment(), 8);
        assert_eq!(m.content.plain(), "\u{2205}12 {plain}", "a TEXT has no MTEXT codes");
        let m = mtext(0x41);
        assert!(matches!(m.content.frame, s2d_core::text::TextFrame::Fit { end } if end.x == 8.0));
        // MTEXT: el 3 viene antes que el 1; el ancho de la caja y el anclaje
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
        // 100 unidades de papel muestran 50 del modelo: escala 2; el centro de la vista (10, 20) cae en el centro del rectángulo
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
        // las líneas 13-14 y 15-10 se encuentran en el origen: el 15 es el vértice, 13 y 14 los extremos lejanos, 10 el lugar del arco
        assert_eq!(d.points[5].truncate(), glam::DVec2::ZERO);
        assert_eq!(d.points[3].truncate(), glam::DVec2::new(10.0, 0.0));
        assert_eq!(d.points[4].truncate(), glam::DVec2::new(0.0, 10.0));
        assert_eq!(d.points[0].truncate(), glam::DVec2::new(3.0, 3.0));
        // un estilo desconocido es el primero del dibujo; sólo las variables conocidas son sobrescrituras; el bloque no existe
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
        // no se halla en ningún lado: la ruta como está escrita, con / en lugar de \\
        assert_eq!(i.path, "C:/pics/photo.png");
        let m = &d.mline_styles["TWO"];
        assert!(m.fill_on);
        assert_eq!(m.fill_color, 3);
        assert_eq!(m.elements.len(), 2);
        assert_eq!((m.elements[1].offset, m.elements[1].color, m.elements[1].line_type.as_str()), (-0.5, 5, "DASHED"));
    }
}
