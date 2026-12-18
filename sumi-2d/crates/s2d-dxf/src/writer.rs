//! Escritura de un DXF (`dxf.SaveFile`): AutoCAD 2010 (AC1024), dispuesto como lo escribe GambasCAD, para que la
//! auditoría de ezdxf no encuentre nada que arreglar.
//!
//! Las entidades conservan sus handles (las guías y achurados se refieren a entidades por ellos); todo lo demás
//! (tablas, sus registros, registros de bloque, diccionarios, layouts, objetos de los estilos) recibe handles nuevos
//! por encima de todos los de las entidades. Las entidades del Model y las de la primera hoja de papel van en
//! ENTITIES; las de las otras hojas, en sus bloques, llamados `*Paper_Space0`, `*Paper_Space1`... en el orden de las
//! pestañas.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use glam::{DVec2, DVec3};

use s2d_core::entity::*;
use s2d_core::tables::DimStyle;
use s2d_core::text::TextFrame;
use s2d_core::{Drawing, Entity, EntityKind};

// Los nombres de los bloques del espacio modelo y papel.
const MODEL: &str = "*Model_Space";
const PAPER: &str = "*Paper_Space";

/// Un número como lo quiere el DXF: tan corto como para leerse de vuelta exacto, sin NaN ni −0.
fn num(x: f64) -> String {
    if !x.is_finite() || x == 0.0 {
        return "0".into();
    }
    let a = x.abs();
    if !(1e-6..1e15).contains(&a) {
        return format!("{x:e}");
    }
    format!("{x}")
}

// Un handle en hexadecimal.
fn hex(h: u64) -> String {
    format!("{h:X}")
}

// El escritor: acumula el texto del DXF; `handle` es el de la entidad que se está escribiendo.
struct Out {
    s: String,
    /// El handle de la entidad que se está escribiendo
    handle: u64,
}

impl Out {
    // Escritores de pares (código, valor): texto, entero, real, punto 2D y 3D, handle.
    fn tag(&mut self, code: i32, value: impl AsRef<str>) {
        let _ = write!(self.s, "{code:>3}\n{}\n", value.as_ref());
    }
    fn int(&mut self, code: i32, v: i64) {
        self.tag(code, v.to_string());
    }
    fn f(&mut self, code: i32, v: f64) {
        self.tag(code, num(v));
    }
    fn xy(&mut self, code: i32, p: DVec2) {
        self.f(code, p.x);
        self.f(code + 10, p.y);
    }
    fn xyz(&mut self, code: i32, p: DVec3) {
        self.f(code, p.x);
        self.f(code + 10, p.y);
        self.f(code + 20, p.z);
    }
    fn h(&mut self, code: i32, h: u64) {
        self.tag(code, hex(h));
    }
    /// Un texto largo en trozos de 250: el 3 para todos menos el último, el 1 para el último.
    fn long_text(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let mut pieces: Vec<String> = chars.chunks(250).map(|c| c.iter().collect()).collect();
        let last = pieces.pop().unwrap_or_default();
        for p in pieces {
            self.tag(3, p);
        }
        self.tag(1, last);
    }
}

/// Los handles de todo lo que no es entidad, y de las entidades que no tenían o tenían uno repetido.
struct Handles {
    next: u64,
    /// Handles de entidades ya escritos: uno repetido (el mismo handle en dos bloques) recibe uno nuevo
    written: HashSet<u64>,
}

impl Handles {
    fn take(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// El handle propio de la entidad, a menos que sea 0 o ya se haya escrito.
    fn entity(&mut self, h: u64) -> u64 {
        if h != 0 && self.written.insert(h) {
            h
        } else {
            self.take()
        }
    }
}

/// A qué se refieren las entidades al escribirse.
struct Ctx {
    /// Nombre de bloque en el dibujo → el handle del registro y el nombre escrito
    records: HashMap<String, (u64, String)>,
    text_styles: HashMap<String, u64>,
    layers: HashMap<String, u64>,
    mline_styles: HashMap<String, u64>,
    mleader_style: u64,
    /// ruta de imagen → handle del IMAGEDEF; y el reactor de cada IMAGE: handle de la imagen → handle del reactor
    image_defs: Vec<(String, u64, (i32, i32))>,
    image_reactors: HashMap<u64, u64>,
    /// las cotas sin bloque propio reciben uno vacío: handle de la entidad → nombre del bloque
    dim_blocks: HashMap<u64, String>,
}

/// El dibujo como texto DXF.
// El orden de las secciones: HEADER, CLASSES, TABLES, BLOCKS, ENTITIES, OBJECTS, EOF.
pub fn write(drw: &Drawing) -> String {
    let mut out = Out { s: String::with_capacity(1 << 20), handle: 0 };
    let max_entity = all_entities(drw).map(|e| e.handle.0).max().unwrap_or(0);
    let mut hs = Handles { next: max_entity.max(drw.next_handle).max(0x20), written: HashSet::new() };
    let (ctx, layout) = prepare(drw, &mut hs);

    header(&mut out, drw);
    classes(&mut out, drw);
    let tables = Tables::new(&mut hs);
    write_tables(&mut out, drw, &ctx, &layout, &tables, &mut hs);
    blocks(&mut out, drw, &ctx, &layout, &mut hs);
    entities_section(&mut out, drw, &ctx, &layout, &mut hs);
    objects(&mut out, drw, &ctx, &layout, &mut hs);
    out.tag(0, "EOF");
    // $HANDSEED: por encima de todos los handles escritos
    let seed = format!("{:X}", hs.next + 1);
    out.s.replacen("HANDSEED_PLACEHOLDER", &seed, 1)
}

// Todas las entidades de todos los bloques.
fn all_entities(drw: &Drawing) -> impl Iterator<Item = &Entity> {
    drw.blocks.values().flat_map(|b| b.entities.values())
}

/// Las hojas como se escriben: el Model, luego las hojas de papel en el orden de las pestañas con sus registros, bloques y layouts.
struct Layout {
    model_record: u64,
    model_block_handle: u64,
    model_layout: u64,
    /// (índice de la hoja, handle del registro, handle del bloque, handle del layout, nombre escrito para su bloque)
    papers: Vec<(usize, u64, u64, u64, String)>,
    root_dict: u64,
    layout_dict: u64,
    mline_dict: u64,
    mleader_dict: u64,
    image_dict: u64,
}

// Reparte los handles de registros, bloques, layouts, diccionarios, estilos e imágenes antes de escribir nada.
fn prepare(drw: &Drawing, hs: &mut Handles) -> (Ctx, Layout) {
    let model_sheet = drw.sheets.iter().position(|s| s.is_model);
    let mut papers = Vec::new();
    let mut paper_ix: Vec<usize> = (0..drw.sheets.len()).filter(|&i| Some(i) != model_sheet).collect();
    paper_ix.sort_by_key(|&i| drw.sheets[i].tab_order);
    for (n, i) in paper_ix.into_iter().enumerate() {
        let name = if n == 0 { PAPER.to_string() } else { format!("{PAPER}{}", n - 1) };
        papers.push((i, hs.take(), hs.take(), hs.take(), name));
    }
    let layout = Layout {
        model_record: hs.take(),
        model_block_handle: hs.take(),
        model_layout: hs.take(),
        papers,
        root_dict: hs.take(),
        layout_dict: hs.take(),
        mline_dict: hs.take(),
        mleader_dict: hs.take(),
        image_dict: hs.take(),
    };
    let mut records = HashMap::new();
    let model_block = model_sheet.map_or(MODEL.to_string(), |i| drw.sheets[i].block.clone());
    records.insert(model_block, (layout.model_record, MODEL.to_string()));
    for (i, rec, _, _, name) in &layout.papers {
        records.insert(drw.sheets[*i].block.clone(), (*rec, name.clone()));
    }
    let sheet_blocks: HashSet<&str> = drw.sheets.iter().map(|s| s.block.as_str()).collect();
    for b in drw.blocks.values() {
        // un bloque *Paper_Space… que no es de ninguna hoja sería un layout huérfano
        let stray_sheet = b.name.to_ascii_lowercase().starts_with("*paper_space") || b.name.eq_ignore_ascii_case(MODEL);
        if !sheet_blocks.contains(b.name.as_str()) && !b.name.is_empty() && !stray_sheet {
            records.insert(b.name.clone(), (hs.take(), b.name.clone()));
        }
    }
    // las cotas sin bloque reciben uno anónimo vacío, *D<n>
    let mut dim_blocks = HashMap::new();
    let mut n = 0;
    for e in all_entities(drw) {
        if let EntityKind::Dimension(d) = &e.kind {
            if d.block.is_empty() || !drw.blocks.contains_key(&d.block) {
                let name = loop {
                    let name = format!("*D{n}");
                    n += 1;
                    if !records.contains_key(&name) {
                        break name;
                    }
                };
                records.insert(name.clone(), (hs.take(), name.clone()));
                dim_blocks.insert(e.handle.0, name);
            }
        }
    }
    let text_styles = drw.text_styles.keys().map(|k| (k.clone(), hs.take())).collect();
    let layers = drw.layers.keys().map(|k| (k.clone(), hs.take())).collect();
    let mut mline_styles: HashMap<String, u64> = drw.mline_styles.keys().map(|k| (k.clone(), hs.take())).collect();
    mline_styles.entry("Standard".into()).or_insert_with(|| hs.take());
    let mut image_defs: Vec<(String, u64, (i32, i32))> = Vec::new();
    let mut image_reactors = HashMap::new();
    for e in all_entities(drw) {
        if let EntityKind::Image(img) = &e.kind {
            if !image_defs.iter().any(|(p, _, _)| *p == img.path) {
                image_defs.push((img.path.clone(), hs.take(), (img.width_px, img.height_px)));
            }
            image_reactors.insert(e.handle.0, hs.take());
        }
    }
    let ctx = Ctx { records, text_styles, layers, mline_styles, mleader_style: hs.take(), image_defs, image_reactors, dim_blocks };
    (ctx, layout)
}

// La sección HEADER: sólo las variables que GambasCAD usa (las que lee `header::read`).
fn header(out: &mut Out, drw: &Drawing) {
    let s = &drw.settings;
    out.tag(999, "GambasCAD");
    out.tag(0, "SECTION");
    out.tag(2, "HEADER");
    let var = |out: &mut Out, name: &str| out.tag(9, format!("${name}"));
    var(out, "ACADVER");
    out.tag(1, "AC1024");
    var(out, "DWGCODEPAGE");
    out.tag(3, "ANSI_1252");
    var(out, "HANDSEED");
    out.tag(5, "HANDSEED_PLACEHOLDER");
    var(out, "INSBASE");
    out.xyz(10, DVec3::ZERO);
    var(out, "INSUNITS");
    out.int(70, s.units as i64);
    var(out, "MEASUREMENT");
    out.int(70, s.metric as i64);
    var(out, "TEXTSIZE");
    out.f(40, s.text_height);
    var(out, "LTSCALE");
    out.f(40, s.line_type_scale);
    var(out, "LWDISPLAY");
    out.int(290, s.show_line_widths as i64);
    var(out, "FILLETRAD");
    out.f(40, s.fillet_radius);
    var(out, "CHAMFERA");
    out.f(40, s.chamfer_distance1);
    var(out, "CHAMFERB");
    out.f(40, s.chamfer_distance2);
    var(out, "CMLSTYLE");
    out.tag(2, &s.mline_style);
    var(out, "CMLSCALE");
    out.f(40, s.mline_scale);
    var(out, "CMLJUST");
    out.int(70, s.mline_justification as i64);
    if !s.dim_arrow.is_empty() {
        var(out, "DIMBLK");
        out.tag(1, &s.dim_arrow);
    }
    let layer = if drw.layers.contains_key(&s.current_layer) { s.current_layer.clone() } else { drw.layers.keys().next().cloned().unwrap_or("0".into()) };
    var(out, "CLAYER");
    out.tag(8, layer);
    if !s.current_line_type.is_empty() {
        var(out, "CELTYPE");
        out.tag(6, &s.current_line_type);
    }
    if !s.current_text_style.is_empty() {
        var(out, "TEXTSTYLE");
        out.tag(7, &s.current_text_style);
    }
    if !s.current_dim_style.is_empty() {
        var(out, "DIMSTYLE");
        out.tag(2, &s.current_dim_style);
    }
    if (0..=257).contains(&s.current_color) {
        var(out, "CECOLOR");
        out.int(62, s.current_color as i64);
    }
    var(out, "CELWEIGHT");
    out.int(370, s2d_core::lineweights::snap(s.current_line_width) as i64);
    if !s.guid.is_empty() {
        var(out, "FINGERPRINTGUID");
        out.tag(2, &s.guid);
    }
    out.tag(0, "ENDSEC");
}

/// MULTILEADER e IMAGE no son tipos fijos del DXF: necesitan su CLASS.
fn classes(out: &mut Out, drw: &Drawing) {
    let count = |f: fn(&EntityKind) -> bool| all_entities(drw).filter(|e| f(&e.kind)).count() as i64;
    let mleaders = count(|k| matches!(k, EntityKind::MultiLeader(_)));
    let images = count(|k| matches!(k, EntityKind::Image(_)));
    out.tag(0, "SECTION");
    out.tag(2, "CLASSES");
    let class = |out: &mut Out, name: &str, cpp: &str, app: &str, proxy: i64, n: i64, entity: i64| {
        out.tag(0, "CLASS");
        out.tag(1, name);
        out.tag(2, cpp);
        out.tag(3, app);
        out.int(90, proxy);
        out.int(91, n);
        out.int(280, 0);
        out.int(281, entity);
    };
    if mleaders > 0 {
        class(out, "MULTILEADER", "AcDbMLeader", "ACDB_MLEADER_CLASS", 3071, mleaders, 1);
        class(out, "MLEADERSTYLE", "AcDbMLeaderStyle", "ACDB_MLEADERSTYLE_CLASS", 4095, 0, 0);
    }
    if images > 0 {
        class(out, "IMAGE", "AcDbRasterImage", "ISM", 127, images, 1);
        class(out, "IMAGEDEF", "AcDbRasterImageDef", "ISM", 0, 0, 0);
        class(out, "IMAGEDEF_REACTOR", "AcDbRasterImageDefReactor", "ISM", 1, 0, 0);
    }
    out.tag(0, "ENDSEC");
}

/// Los handles de las tablas mismas.
struct Tables {
    vport: u64,
    ltype: u64,
    layer: u64,
    style: u64,
    view: u64,
    appid: u64,
    ucs: u64,
    dimstyle: u64,
    block_record: u64,
}

impl Tables {
    fn new(hs: &mut Handles) -> Tables {
        Tables {
            vport: hs.take(),
            ltype: hs.take(),
            layer: hs.take(),
            style: hs.take(),
            view: hs.take(),
            appid: hs.take(),
            ucs: hs.take(),
            dimstyle: hs.take(),
            block_record: hs.take(),
        }
    }
}

// El encabezado de una tabla y de uno de sus registros (el DIMSTYLE usa el código 105 para su handle).
fn table_head(out: &mut Out, name: &str, handle: u64, count: usize) {
    out.tag(0, "TABLE");
    out.tag(2, name);
    out.h(5, handle);
    out.tag(330, "0");
    out.tag(100, "AcDbSymbolTable");
    out.int(70, count as i64);
}

fn record_head(out: &mut Out, kind: &str, handle: u64, owner: u64, subclass: &str) {
    out.tag(0, kind);
    out.h(if kind == "DIMSTYLE" { 105 } else { 5 }, handle);
    out.h(330, owner);
    out.tag(100, "AcDbSymbolTableRecord");
    out.tag(100, subclass);
}

// La sección TABLES: VPORT, LTYPE, LAYER, STYLE, VIEW, APPID, UCS, DIMSTYLE y BLOCK_RECORD.
fn write_tables(out: &mut Out, drw: &Drawing, ctx: &Ctx, layout: &Layout, t: &Tables, hs: &mut Handles) {
    out.tag(0, "SECTION");
    out.tag(2, "TABLES");
    table_head(out, "VPORT", t.vport, 0);
    out.tag(0, "ENDTAB");

    // LTYPE: BYBLOCK, BYLAYER y CONTINUOUS siempre, luego los del dibujo
    let mut ltypes: Vec<(&str, &str, Vec<f64>, i32)> = Vec::new();
    for n in ["BYBLOCK", "BYLAYER", "CONTINUOUS"] {
        if !drw.line_types.contains_key(n) {
            ltypes.push((n, if n == "CONTINUOUS" { "Solid line" } else { "" }, vec![], 0));
        }
    }
    for lt in drw.line_types.values() {
        ltypes.push((&lt.name, &lt.description, lt.dashes.clone(), lt.flags));
    }
    table_head(out, "LTYPE", t.ltype, ltypes.len());
    for (name, desc, dashes, flags) in ltypes {
        record_head(out, "LTYPE", hs.take(), t.ltype, "AcDbLinetypeTableRecord");
        out.tag(2, name);
        out.int(70, flags as i64);
        out.tag(3, desc);
        out.int(72, 65);
        out.int(73, dashes.len() as i64);
        out.f(40, dashes.iter().map(|d| d.abs()).sum());
        for d in dashes {
            out.f(49, d);
            out.int(74, 0);
        }
    }
    out.tag(0, "ENDTAB");

    table_head(out, "LAYER", t.layer, drw.layers.len());
    for l in drw.layers.values() {
        record_head(out, "LAYER", ctx.layers[&l.name], t.layer, "AcDbLayerTableRecord");
        out.tag(2, &l.name);
        out.int(70, (l.frozen as i64) | if l.locked { 4 } else { 0 });
        out.int(62, if l.visible { l.color as i64 } else { -(l.color as i64) });
        out.tag(6, if l.line_type.is_empty() { "CONTINUOUS" } else { &l.line_type });
        out.int(290, l.printable as i64);
        out.int(370, l.line_width as i64);
    }
    out.tag(0, "ENDTAB");

    table_head(out, "STYLE", t.style, drw.text_styles.len());
    for (key, ts) in &drw.text_styles {
        record_head(out, "STYLE", ctx.text_styles[key], t.style, "AcDbTextStyleTableRecord");
        out.tag(2, if ts.name.is_empty() { key } else { &ts.name });
        out.int(70, ts.flags as i64);
        out.f(40, ts.fixed_height);
        out.f(41, if ts.width_factor > 0.0 { ts.width_factor } else { 1.0 });
        out.f(50, ts.oblique);
        out.int(71, ts.generation as i64);
        out.f(42, if ts.last_height > 0.0 { ts.last_height } else { 2.5 });
        out.tag(3, &ts.font_file);
        out.tag(4, &ts.big_font);
    }
    out.tag(0, "ENDTAB");

    table_head(out, "VIEW", t.view, 0);
    out.tag(0, "ENDTAB");
    // ACAD: las sobrescrituras de las cotas son su XDATA
    table_head(out, "APPID", t.appid, 1);
    record_head(out, "APPID", hs.take(), t.appid, "AcDbRegAppTableRecord");
    out.tag(2, "ACAD");
    out.int(70, 0);
    out.tag(0, "ENDTAB");
    table_head(out, "UCS", t.ucs, 0);
    out.tag(0, "ENDTAB");

    table_head(out, "DIMSTYLE", t.dimstyle, drw.dim_styles.len());
    for ds in drw.dim_styles.values() {
        record_head(out, "DIMSTYLE", hs.take(), t.dimstyle, "AcDbDimStyleTableRecord");
        out.tag(2, &ds.name);
        out.int(70, ds.flags as i64);
        for (var, code) in DimStyle::VARS {
            if *code == 0 {
                continue;
            }
            match ds.get(var) {
                Some(s2d_core::tables::DimValue::Int(v)) => out.int(*code, v as i64),
                Some(s2d_core::tables::DimValue::Float(v)) => out.f(*code, v),
                Some(s2d_core::tables::DimValue::Text(v)) => out.tag(*code, v),
                None => {}
            }
        }
        if let Some(h) = ctx.text_styles.get(&ds.dimtxsty.to_lowercase()).or_else(|| ctx.text_styles.get(&ds.dimtxsty)) {
            out.h(340, *h);
        }
    }
    out.tag(0, "ENDTAB");

    // BLOCK_RECORD: el Model, las hojas de papel, los otros bloques y los nuevos de las cotas
    let mut recs: Vec<(&String, &(u64, String))> = ctx.records.iter().collect();
    recs.sort_by_key(|(_, (h, _))| *h);
    table_head(out, "BLOCK_RECORD", t.block_record, recs.len());
    for (block, (h, name)) in recs {
        record_head(out, "BLOCK_RECORD", *h, t.block_record, "AcDbBlockTableRecord");
        out.tag(2, name);
        let lay = if *h == layout.model_record {
            layout.model_layout
        } else {
            layout.papers.iter().find(|p| p.1 == *h).map_or(0, |p| p.3)
        };
        out.h(340, lay);
        let b = drw.blocks.get(block);
        out.int(70, b.map_or(0, |b| b.units) as i64);
        out.int(280, b.is_none_or(|b| b.explodable) as i64);
        out.int(281, b.is_some_and(|b| b.scale_uniformly) as i64);
    }
    out.tag(0, "ENDTAB");
    out.tag(0, "ENDSEC");
}

// La sección BLOCKS: cada bloque con su BLOCK … ENDBLK y sus entidades.
fn blocks(out: &mut Out, drw: &Drawing, ctx: &Ctx, layout: &Layout, hs: &mut Handles) {
    out.tag(0, "SECTION");
    out.tag(2, "BLOCKS");
    let mut recs: Vec<(&String, &(u64, String))> = ctx.records.iter().collect();
    recs.sort_by_key(|(_, (h, _))| *h);
    for (block, (rec, name)) in recs {
        let b = drw.blocks.get(block);
        // las entidades del Model y de la primera hoja de papel van en ENTITIES
        let in_entities = *rec == layout.model_record || layout.papers.first().is_some_and(|p| p.1 == *rec);
        let paper = layout.papers.iter().any(|p| p.1 == *rec);
        let handle = if *rec == layout.model_record {
            layout.model_block_handle
        } else {
            layout.papers.iter().find(|p| p.1 == *rec).map_or_else(|| hs.take(), |p| p.2)
        };
        out.tag(0, "BLOCK");
        out.h(5, handle);
        out.h(330, *rec);
        out.tag(100, "AcDbEntity");
        if paper {
            out.int(67, 1);
        }
        out.tag(8, b.map_or("0", |b| if b.layer.is_empty() { "0" } else { &b.layer }));
        out.tag(100, "AcDbBlockBegin");
        out.tag(2, name);
        let anonymous = name.starts_with('*') && !name.starts_with("*Model") && !name.starts_with("*Paper");
        out.int(70, b.map_or(if anonymous { 1 } else { 0 }, |b| b.flags) as i64);
        out.xyz(10, b.map_or(DVec3::ZERO, |b| b.base));
        out.tag(3, name);
        out.tag(1, "");
        if let (Some(b), false) = (b, in_entities) {
            for e in b.entities.values() {
                entity(out, e, *rec, paper, drw, ctx, hs);
            }
        }
        out.tag(0, "ENDBLK");
        out.h(5, hs.take());
        out.h(330, *rec);
        out.tag(100, "AcDbEntity");
        if paper {
            out.int(67, 1);
        }
        out.tag(8, "0");
        out.tag(100, "AcDbBlockEnd");
    }
    out.tag(0, "ENDSEC");
}

// La sección ENTITIES: las del Model, las de la primera hoja de papel y su viewport principal.
fn entities_section(out: &mut Out, drw: &Drawing, ctx: &Ctx, layout: &Layout, hs: &mut Handles) {
    out.tag(0, "SECTION");
    out.tag(2, "ENTITIES");
    let model_block = drw.sheets.iter().find(|s| s.is_model).map_or(MODEL, |s| s.block.as_str());
    if let Some(b) = drw.blocks.get(model_block) {
        for e in b.entities.values() {
            entity(out, e, layout.model_record, false, drw, ctx, hs);
        }
    }
    if let Some((i, rec, ..)) = layout.papers.first() {
        if let Some(b) = drw.blocks.get(&drw.sheets[*i].block) {
            for e in b.entities.values() {
                entity(out, e, *rec, true, drw, ctx, hs);
            }
        }
        main_viewport(out, drw, ctx, *i, *rec, hs);
    }
    out.tag(0, "ENDSEC");
}

/// Una hoja de papel necesita su viewport 1 (el papel mismo), como `SaveMainViewport`.
fn main_viewport(out: &mut Out, drw: &Drawing, ctx: &Ctx, sheet: usize, rec: u64, hs: &mut Handles) {
    let s = &drw.sheets[sheet];
    let has_one = drw.blocks.get(&s.block).is_some_and(|b| b.entities.values().any(|e| matches!(&e.kind, EntityKind::Viewport(v) if v.id == 1)));
    if has_one {
        return;
    }
    let (w, h) = (if s.paper_width > 0.0 { s.paper_width } else { 420.0 }, if s.paper_height > 0.0 { s.paper_height } else { 297.0 });
    let v = Viewport {
        id: 1,
        min: DVec2::ZERO,
        max: DVec2::new(w, h),
        pan: DVec2::ZERO,
        scale: 1.0,
        status: 1,
        flags: 32864,
        frozen_layers: vec![],
    };
    out.tag(0, "VIEWPORT");
    out.h(5, hs.take());
    out.h(330, rec);
    out.tag(100, "AcDbEntity");
    out.int(67, 1);
    out.tag(8, "0");
    viewport(out, &v, ctx);
}

// Los datos comunes de toda entidad: tipo, handle, dueño, capa, tipo de línea, color, ancho, escala y visibilidad.
fn common(out: &mut Out, kind: &str, e: &Entity, owner: u64, paper: bool) {
    out.tag(0, kind);
    out.h(5, out.handle);
    out.h(330, owner);
    out.tag(100, "AcDbEntity");
    if paper || e.paper_space {
        out.int(67, 1);
    }
    out.tag(8, if e.layer.is_empty() { "0" } else { &e.layer });
    out.tag(6, if e.line_type.is_empty() { "BYLAYER" } else { &e.line_type });
    out.int(62, e.color as i64);
    out.int(370, e.line_width as i64);
    if e.line_type_scale != 1.0 {
        out.f(48, e.line_type_scale);
    }
    if !e.visible {
        out.int(60, 1);
    }
}

/// Los datos que el DXF no puede guardar se omiten: un ATTRIB fuera de su INSERT, un INSERT de un bloque que no
/// existe, una SPLINE cuyo grado o nudos no forman una curva.
fn writable(e: &Entity, ctx: &Ctx) -> bool {
    match &e.kind {
        EntityKind::Attrib(_) => false,
        EntityKind::Insert(i) | EntityKind::Table(i) => ctx.records.contains_key(&i.block),
        EntityKind::Spline(sp) => valid_spline(sp),
        _ => true,
    }
}

// Una spline es válida si tiene grado, puntos de control suficientes y la cantidad de nudos que corresponde.
fn valid_spline(sp: &Spline) -> bool {
    sp.degree >= 1 && sp.control_points.len() > sp.degree as usize && sp.knots.len() == sp.control_points.len() + sp.degree as usize + 1
}

// Escribe una entidad con su handle propio (o uno nuevo si falta o está repetido), según su tipo.
fn entity(out: &mut Out, e: &Entity, owner: u64, paper: bool, drw: &Drawing, ctx: &Ctx, hs: &mut Handles) {
    if !writable(e, ctx) {
        return;
    }
    out.handle = hs.entity(e.handle.0);
    let me = out.handle;
    match &e.kind {
        EntityKind::Line(l) => {
            common(out, "LINE", e, owner, paper);
            out.tag(100, "AcDbLine");
            out.xyz(10, l.start);
            out.xyz(11, l.end);
        }
        EntityKind::Ray(r) => {
            common(out, "RAY", e, owner, paper);
            out.tag(100, "AcDbRay");
            out.xyz(10, r.base);
            out.xyz(11, (r.through - r.base).normalize_or(DVec3::X));
        }
        EntityKind::Point(p) => {
            common(out, "POINT", e, owner, paper);
            out.tag(100, "AcDbPoint");
            out.xyz(10, p.at);
            if p.thickness != 0.0 && p.thickness != 1.0 {
                out.f(39, p.thickness);
            }
        }
        EntityKind::Circle(c) => {
            common(out, "CIRCLE", e, owner, paper);
            out.tag(100, "AcDbCircle");
            out.xyz(10, c.center);
            out.f(40, c.radius);
        }
        EntityKind::Arc(a) => {
            common(out, "ARC", e, owner, paper);
            out.tag(100, "AcDbCircle");
            out.xyz(10, a.center);
            out.f(40, a.radius);
            out.tag(100, "AcDbArc");
            out.f(50, a.start_angle.to_degrees());
            out.f(51, a.end_angle.to_degrees());
        }
        EntityKind::Ellipse(el) => {
            common(out, "ELLIPSE", e, owner, paper);
            out.tag(100, "AcDbEllipse");
            out.xyz(10, el.center);
            out.xyz(11, el.major_axis);
            out.f(40, el.ratio);
            out.f(41, el.start_param);
            out.f(42, el.end_param);
        }
        EntityKind::LwPolyline(p) => {
            common(out, "LWPOLYLINE", e, owner, paper);
            out.tag(100, "AcDbPolyline");
            out.int(90, p.vertices.len() as i64);
            out.int(70, p.closed as i64);
            out.f(43, p.constant_width);
            if p.elevation != 0.0 {
                out.f(38, p.elevation);
            }
            for v in &p.vertices {
                out.xy(10, v.at);
                if v.start_width != 0.0 || v.end_width != 0.0 {
                    out.f(40, v.start_width);
                    out.f(41, v.end_width);
                }
                out.f(42, v.bulge);
            }
        }
        EntityKind::Polyline(p) => polyline(out, e, me, p, owner, paper, hs),
        EntityKind::Spline(sp) => {
            common(out, "SPLINE", e, owner, paper);
            spline(out, sp);
        }
        EntityKind::Solid(s) => {
            common(out, "SOLID", e, owner, paper);
            out.tag(100, "AcDbTrace");
            for (n, c) in s.corners.iter().enumerate() {
                out.xyz(10 + n as i32, *c);
            }
        }
        EntityKind::Face3d(f) => {
            common(out, "3DFACE", e, owner, paper);
            out.tag(100, "AcDbFace");
            for (n, c) in f.corners.iter().enumerate() {
                out.xyz(10 + n as i32, *c);
            }
            out.int(70, f.invisible_edges as i64);
        }
        EntityKind::MText(m) => mtext(out, e, m, owner, paper, drw),
        EntityKind::Attdef(a) => {
            common(out, "ATTDEF", e, owner, paper);
            attribute(out, a, "AcDbAttributeDefinition");
        }
        EntityKind::Attrib(a) => {
            common(out, "ATTRIB", e, owner, paper);
            attribute(out, a, "AcDbAttribute");
        }
        EntityKind::Insert(i) | EntityKind::Table(i) => {
            common(out, "INSERT", e, owner, paper);
            out.tag(100, "AcDbBlockReference");
            if !i.attribs.is_empty() {
                out.int(66, 1);
            }
            let name = ctx.records.get(&i.block).map_or(i.block.as_str(), |r| r.1.as_str());
            out.tag(2, name);
            out.xyz(10, i.at);
            out.f(41, i.scale.x);
            out.f(42, i.scale.y);
            out.f(43, i.scale.z);
            out.f(50, i.rotation.to_degrees());
            out.int(70, i.columns.max(1) as i64);
            out.int(71, i.rows.max(1) as i64);
            out.f(44, i.column_spacing);
            out.f(45, i.row_spacing);
            if !i.attribs.is_empty() {
                for a in &i.attribs {
                    if let EntityKind::Attrib(att) = &a.kind {
                        out.handle = hs.entity(a.handle.0);
                        common(out, "ATTRIB", a, me, paper);
                        attribute(out, att, "AcDbAttribute");
                    }
                }
                seqend(out, me, paper, hs);
            }
        }
        EntityKind::Dimension(d) => dimension(out, e, d, owner, paper, ctx),
        EntityKind::Leader(l) => {
            common(out, "LEADER", e, owner, paper);
            out.tag(100, "AcDbLeader");
            out.tag(3, &l.style);
            out.int(71, l.arrow as i64);
            out.int(72, l.spline as i64);
            out.int(73, l.creation as i64);
            out.int(74, l.hook_direction as i64);
            if l.hook >= 0 {
                out.int(75, l.hook as i64);
            }
            out.f(40, l.text_height);
            out.f(41, l.text_width);
            out.int(76, l.points.len() as i64);
            for p in &l.points {
                out.xyz(10, *p);
            }
            if l.annotation.0 != 0 {
                out.h(340, l.annotation.0);
            }
            out.xyz(210, DVec3::Z);
            out.xyz(211, DVec3::X);
            out.xyz(212, DVec3::ZERO);
        }
        EntityKind::MultiLeader(m) => multileader(out, e, m, owner, paper, ctx, drw),
        EntityKind::Hatch(h) => hatch(out, e, h, owner, paper),
        EntityKind::MLine(m) => mline(out, e, m, owner, paper, ctx, drw),
        EntityKind::Image(img) => {
            common(out, "IMAGE", e, owner, paper);
            out.tag(100, "AcDbRasterImage");
            out.int(90, 0);
            out.xyz(10, img.at);
            out.xyz(11, img.u);
            out.xyz(12, img.v);
            out.f(13, img.width_px as f64);
            out.f(23, img.height_px as f64);
            let def = ctx.image_defs.iter().find(|d| d.0 == img.path).map_or(0, |d| d.1);
            out.h(340, def);
            out.int(70, img.flags as i64);
            out.int(280, 0);
            out.int(281, 50);
            out.int(282, 50);
            out.int(283, 0);
            out.h(360, ctx.image_reactors.get(&e.handle.0).copied().unwrap_or(0));
            out.int(71, 1);
            out.int(91, 2);
            out.xy(14, DVec2::new(-0.5, -0.5));
            out.xy(14, DVec2::new(img.width_px as f64 - 0.5, img.height_px as f64 - 0.5));
        }
        EntityKind::Viewport(v) => {
            common(out, "VIEWPORT", e, owner, paper);
            viewport(out, v, ctx);
        }
    }
}

// El fin de secuencia que cierra los vértices de un POLYLINE o los atributos de un INSERT.
fn seqend(out: &mut Out, owner: u64, paper: bool, hs: &mut Handles) {
    out.tag(0, "SEQEND");
    out.h(5, hs.take());
    out.h(330, owner);
    out.tag(100, "AcDbEntity");
    if paper {
        out.int(67, 1);
    }
    out.tag(8, "0");
}

// Un POLYLINE (2D, 3D o malla) con sus VERTEX y su SEQEND.
fn polyline(out: &mut Out, e: &Entity, me: u64, p: &Polyline, owner: u64, paper: bool, hs: &mut Handles) {
    common(out, "POLYLINE", e, owner, paper);
    let (sub, vsub) = if p.flags & 64 != 0 {
        ("AcDbPolyFaceMesh", "AcDbPolyFaceMeshVertex")
    } else if p.flags & 16 != 0 {
        ("AcDbPolygonMesh", "AcDbPolygonMeshVertex")
    } else if p.flags & 8 != 0 {
        ("AcDb3dPolyline", "AcDb3dPolylineVertex")
    } else {
        ("AcDb2dPolyline", "AcDb2dVertex")
    };
    out.tag(100, sub);
    out.int(66, 1);
    out.xyz(10, DVec3::new(0.0, 0.0, p.elevation));
    out.int(70, p.flags as i64);
    if p.flags & (16 | 64) != 0 {
        out.int(71, p.mesh_size[0] as i64);
        out.int(72, p.mesh_size[1] as i64);
    }
    for v in &p.vertices {
        out.tag(0, "VERTEX");
        out.h(5, hs.take());
        out.h(330, me);
        out.tag(100, "AcDbEntity");
        if paper || e.paper_space {
            out.int(67, 1);
        }
        out.tag(8, if e.layer.is_empty() { "0" } else { &e.layer });
        out.tag(100, "AcDbVertex");
        // el registro de cara de una polyface no tiene posición propia
        let face_record = p.flags & 64 != 0 && v.flags & 64 == 0;
        out.tag(100, if face_record { "AcDbFaceRecord" } else { vsub });
        out.xyz(10, v.at);
        if v.start_width != 0.0 || v.end_width != 0.0 {
            out.f(40, v.start_width);
            out.f(41, v.end_width);
        }
        if v.bulge != 0.0 {
            out.f(42, v.bulge);
        }
        out.int(70, v.flags as i64);
        if v.curve_direction != 0.0 {
            out.f(50, v.curve_direction.to_degrees());
        }
        for (n, f) in v.face.iter().enumerate() {
            if *f != 0 {
                out.int(71 + n as i32, *f as i64);
            }
        }
    }
    seqend(out, me, paper || e.paper_space, hs);
}

// Una SPLINE: flags, grado, cantidades, tolerancias, tangentes, nudos, pesos, puntos de control y de ajuste.
fn spline(out: &mut Out, sp: &Spline) {
    out.tag(100, "AcDbSpline");
    out.int(70, sp.flags as i64);
    out.int(71, sp.degree as i64);
    out.int(72, sp.knots.len() as i64);
    out.int(73, sp.control_points.len() as i64);
    out.int(74, sp.fit_points.len() as i64);
    out.f(42, sp.knot_tolerance);
    out.f(43, sp.control_tolerance);
    out.f(44, sp.fit_tolerance);
    if let Some(t) = sp.start_tangent {
        out.xyz(12, t);
    }
    if let Some(t) = sp.end_tangent {
        out.xyz(13, t);
    }
    for k in &sp.knots {
        out.f(40, *k);
    }
    if sp.weights.len() == sp.control_points.len() {
        for w in &sp.weights {
            out.f(41, *w);
        }
    }
    for p in &sp.control_points {
        out.xyz(10, *p);
    }
    for p in &sp.fit_points {
        out.xyz(11, *p);
    }
}

/// Un MTEXT; un TEXT del DXF que era Alineado o Ajustado vuelve como ese TEXT (sus anchos necesitan la fuente).
fn mtext(out: &mut Out, e: &Entity, m: &MText, owner: u64, paper: bool, drw: &Drawing) {
    let t = &m.content;
    let style_font = drw.text_styles.get(&t.style).map_or(String::new(), |s| file_stem(&s.font_file).to_string());
    if let TextFrame::Fit { end } | TextFrame::Aligned { end } = t.frame {
        common(out, "TEXT", e, owner, paper);
        out.tag(100, "AcDbText");
        out.xyz(10, m.at);
        out.f(40, t.height);
        out.tag(1, t.plain());
        out.f(50, t.rotation.to_degrees());
        out.tag(7, &t.style);
        out.int(72, if matches!(t.frame, TextFrame::Fit { .. }) { 5 } else { 3 });
        out.xyz(11, end);
        out.tag(100, "AcDbText");
        return;
    }
    common(out, "MTEXT", e, owner, paper);
    out.tag(100, "AcDbMText");
    out.xyz(10, m.at);
    out.f(40, t.height);
    out.f(41, if let TextFrame::Box { width } = t.frame { width } else { 0.0 });
    out.int(71, t.attachment() as i64);
    out.int(72, t.draw_direction as i64);
    out.long_text(&t.to_codes(&style_font));
    out.tag(7, &t.style);
    out.f(50, t.rotation.to_degrees());
    if t.line_spacing != 1.0 {
        out.f(44, t.line_spacing);
    }
    out.int(90, t.background_fill as i64);
    if t.background_fill != 0 {
        out.int(63, t.background_color as i64);
    }
}

// El nombre de un archivo sin carpeta ni extensión.
fn file_stem(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

// ATTDEF / ATTRIB: los campos de un TEXT y luego los propios del atributo (tag, prompt, flags).
fn attribute(out: &mut Out, a: &Attribute, own: &str) {
    if a.flags & 1 != 0 {
        out.int(60, 1);
    }
    out.tag(100, "AcDbText");
    out.xyz(10, a.at);
    out.f(40, a.height);
    out.tag(1, &a.text);
    out.f(50, a.rotation.to_degrees());
    out.f(41, a.width_factor);
    out.f(51, a.oblique.to_degrees());
    out.tag(7, &a.style);
    out.int(71, a.generation_flags as i64);
    out.int(72, a.h_justify.max(0) as i64);
    out.xyz(11, a.align_at.unwrap_or(DVec3::ZERO));
    out.tag(100, own);
    if own == "AcDbAttributeDefinition" {
        out.tag(3, &a.prompt);
    }
    out.tag(2, &a.tag);
    out.int(70, a.flags as i64);
    out.int(74, a.v_justify as i64);
}

// Una DIMENSION: puntos, tipo (bits bajos del 70), medida, texto y la subclase propia de cada tipo; las sobrescrituras van como XDATA.
fn dimension(out: &mut Out, e: &Entity, d: &Dimension, owner: u64, paper: bool, ctx: &Ctx) {
    common(out, "DIMENSION", e, owner, paper);
    out.tag(100, "AcDbDimension");
    let block = ctx.dim_blocks.get(&e.handle.0).cloned().unwrap_or_else(|| d.block.clone());
    let block = ctx.records.get(&block).map_or(block.clone(), |r| r.1.clone());
    out.tag(2, block);
    let p = &d.points;
    out.xyz(10, p[0]);
    out.xyz(11, p[1]);
    if p[2] != DVec3::ZERO {
        out.xyz(12, p[2]);
    }
    let kind = match d.kind {
        DimensionKind::Linear => 0,
        DimensionKind::Aligned => 1,
        DimensionKind::Angular3Point => 5,
        DimensionKind::Diameter => 3,
        DimensionKind::Radius => 4,
        DimensionKind::Ordinate => 6,
        DimensionKind::Arc | DimensionKind::LargeRadial => 0,
    };
    let flags = kind | 32 | if d.ordinate_x { 64 } else { 0 } | if d.user_text_position { 128 } else { 0 };
    out.int(70, flags as i64);
    out.int(71, d.attachment as i64);
    out.f(42, d.measure);
    out.tag(1, &d.text_override);
    if d.text_rotation != 0.0 {
        out.f(53, d.text_rotation.to_degrees());
    }
    if d.horizontal_direction != 0.0 {
        out.f(51, d.horizontal_direction.to_degrees());
    }
    out.tag(3, &d.style);
    match d.kind {
        DimensionKind::Linear | DimensionKind::Aligned => {
            out.tag(100, "AcDbAlignedDimension");
            out.xyz(13, p[3]);
            out.xyz(14, p[4]);
            if d.kind == DimensionKind::Linear {
                out.f(50, d.rotation.to_degrees());
                if d.oblique != 0.0 {
                    out.f(52, d.oblique.to_degrees());
                }
                out.tag(100, "AcDbRotatedDimension");
            } else if d.oblique != 0.0 {
                out.f(52, d.oblique.to_degrees());
            }
        }
        DimensionKind::Angular3Point => {
            out.tag(100, "AcDb3PointAngularDimension");
            out.xyz(13, p[3]);
            out.xyz(14, p[4]);
            out.xyz(15, p[5]);
        }
        DimensionKind::Diameter => {
            out.tag(100, "AcDbDiametricDimension");
            out.xyz(15, p[5]);
            out.f(40, d.leader_length);
        }
        DimensionKind::Radius => {
            out.tag(100, "AcDbRadialDimension");
            out.xyz(15, p[5]);
            out.f(40, d.leader_length);
        }
        DimensionKind::Ordinate => {
            out.tag(100, "AcDbOrdinateDimension");
            out.xyz(13, p[3]);
            out.xyz(14, p[4]);
        }
        DimensionKind::Arc => {
            out.tag(100, "AcDbArcDimension");
            out.xyz(13, p[3]);
            out.xyz(14, p[4]);
            out.xyz(15, p[5]);
            out.f(40, d.arc_start);
            out.f(41, d.arc_end);
        }
        DimensionKind::LargeRadial => {
            out.tag(100, "AcDbRadialDimensionLarge");
            out.xyz(13, p[3]);
            out.xyz(14, p[4]);
            out.xyz(15, p[5]);
            out.f(40, d.jog_angle);
        }
    }
    if !d.overrides.is_empty() {
        out.tag(1001, "ACAD");
        out.tag(1000, "DSTYLE");
        out.tag(1002, "{");
        let check = DimStyle::default();
        for (var, value) in &d.overrides {
            let Some(code) = DimStyle::VARS.iter().find(|(n, _)| n == var).map(|(_, c)| *c) else { continue };
            if code == 0 {
                continue;
            }
            out.int(1070, code as i64);
            match check.get(var) {
                Some(s2d_core::tables::DimValue::Float(_)) => out.f(1040, value.trim().parse().unwrap_or(0.0)),
                Some(s2d_core::tables::DimValue::Int(_)) => out.int(1070, value.trim().parse::<f64>().unwrap_or(0.0) as i64),
                _ => out.tag(1000, value),
            }
        }
        out.tag(1002, "}");
    }
}

// Un HATCH: lazos de aristas (polilínea o aristas sueltas), estilo, patrón y puntos semilla.
fn hatch(out: &mut Out, e: &Entity, h: &Hatch, owner: u64, paper: bool) {
    common(out, "HATCH", e, owner, paper);
    out.tag(100, "AcDbHatch");
    out.xyz(10, DVec3::ZERO);
    out.xyz(210, DVec3::Z);
    out.tag(2, &h.pattern);
    out.int(70, h.solid as i64);
    // la asociatividad necesita reactores en las fuentes: se escribe como no asociativo
    out.int(71, 0);
    out.int(91, h.loops.len() as i64);
    for l in &h.loops {
        let polyline = matches!(l.edges.as_slice(), [HatchEdge::Polyline { .. }]);
        out.int(92, if polyline { l.flags | 2 } else { l.flags & !2 } as i64);
        if let [HatchEdge::Polyline { vertices, closed }] = l.edges.as_slice() {
            let bulges = vertices.iter().any(|v| v.bulge != 0.0);
            out.int(72, bulges as i64);
            out.int(73, *closed as i64);
            out.int(93, vertices.len() as i64);
            for v in vertices {
                out.xy(10, v.at);
                if bulges {
                    out.f(42, v.bulge);
                }
            }
        } else {
            out.int(93, l.edges.len() as i64);
            for edge in &l.edges {
                match edge {
                    HatchEdge::Line { start, end } => {
                        out.int(72, 1);
                        out.xy(10, *start);
                        out.xy(11, *end);
                    }
                    HatchEdge::Arc { center, radius, start_angle, end_angle, ccw } => {
                        out.int(72, 2);
                        out.xy(10, *center);
                        out.f(40, *radius);
                        out.f(50, start_angle.to_degrees());
                        out.f(51, end_angle.to_degrees());
                        out.int(73, *ccw as i64);
                    }
                    HatchEdge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => {
                        out.int(72, 3);
                        out.xy(10, *center);
                        out.xy(11, *major_axis);
                        out.f(40, *ratio);
                        out.f(50, start_angle.to_degrees());
                        out.f(51, end_angle.to_degrees());
                        out.int(73, *ccw as i64);
                    }
                    HatchEdge::Spline(sp) => {
                        out.int(72, 4);
                        out.int(94, sp.degree as i64);
                        out.int(73, sp.rational() as i64);
                        out.int(74, sp.periodic() as i64);
                        out.int(95, sp.knots.len() as i64);
                        out.int(96, sp.control_points.len() as i64);
                        for k in &sp.knots {
                            out.f(40, *k);
                        }
                        let weights = sp.weights.len() == sp.control_points.len();
                        for (n, p) in sp.control_points.iter().enumerate() {
                            out.xy(10, p.truncate());
                            if weights {
                                out.f(42, sp.weights[n]);
                            }
                        }
                        out.int(97, sp.fit_points.len() as i64);
                        for p in &sp.fit_points {
                            out.xy(11, p.truncate());
                        }
                        if let (Some(a), Some(b)) = (sp.start_tangent, sp.end_tangent) {
                            out.xy(12, a.truncate());
                            out.xy(13, b.truncate());
                        }
                    }
                    HatchEdge::Polyline { .. } => {}
                }
            }
        }
        out.int(97, 0);
    }
    out.int(75, h.style as i64);
    out.int(76, h.pattern_type as i64);
    if !h.solid {
        out.f(52, h.angle.to_degrees());
        out.f(41, h.scale);
        out.int(77, 0);
        out.int(78, h.pattern_lines.len() as i64);
        for p in &h.pattern_lines {
            out.f(53, p.angle.to_degrees());
            out.f(43, p.base.x);
            out.f(44, p.base.y);
            out.f(45, p.offset.x);
            out.f(46, p.offset.y);
            out.int(79, p.dashes.len() as i64);
            for d in &p.dashes {
                out.f(49, *d);
            }
        }
    }
    out.int(98, h.seed_points.len() as i64);
    for p in &h.seed_points {
        out.xy(10, *p);
    }
}

/// Una MLINE leída de un .gcd tiene sólo sus vértices: la dirección, el inglete y los parámetros de elemento de cada
/// uno salen de los vértices y de su estilo (justificada arriba, al centro o abajo), como los escribe Gambas.
fn mline(out: &mut Out, e: &Entity, m: &MLine, owner: u64, paper: bool, ctx: &Ctx, drw: &Drawing) {
    let computed;
    let vertices = if m.vertices.iter().all(|v| v.direction == DVec3::ZERO) && m.vertices.len() > 1 {
        computed = s2d_core::geometry::mline_vertices(m, drw);
        &computed
    } else {
        &m.vertices
    };
    common(out, "MLINE", e, owner, paper);
    out.tag(100, "AcDbMline");
    let style = if ctx.mline_styles.contains_key(&m.style) { m.style.as_str() } else { "Standard" };
    out.tag(2, style);
    out.h(340, ctx.mline_styles.get(style).copied().unwrap_or(0));
    out.f(40, m.scale);
    out.int(70, m.justification as i64);
    out.int(71, m.flags as i64);
    out.int(72, vertices.len() as i64);
    let elements = vertices.first().map_or(0, |v| v.element_params.len());
    out.int(73, elements as i64);
    out.xyz(10, vertices.first().map_or(DVec3::ZERO, |v| v.at));
    out.xyz(210, DVec3::Z);
    for v in vertices {
        out.xyz(11, v.at);
        out.xyz(12, v.direction);
        out.xyz(13, v.miter);
        for n in 0..elements {
            let params = v.element_params.get(n).map_or(&[][..], Vec::as_slice);
            out.int(74, params.len() as i64);
            for p in params {
                out.f(41, *p);
            }
            let fill = v.fill_params.get(n).map_or(&[][..], Vec::as_slice);
            out.int(75, fill.len() as i64);
            for p in fill {
                out.f(42, *p);
            }
        }
    }
}

// Un MULTILEADER: los datos de contexto (texto, guías y sus líneas) entre CONTEXT_DATA{ … }, luego sus propiedades.
fn multileader(out: &mut Out, e: &Entity, m: &MultiLeader, owner: u64, paper: bool, ctx: &Ctx, drw: &Drawing) {
    common(out, "MULTILEADER", e, owner, paper);
    let text_style = ctx.text_styles.get("standard").or_else(|| drw.text_styles.keys().next().and_then(|k| ctx.text_styles.get(k))).copied().unwrap_or(0);
    out.tag(100, "AcDbMLeader");
    out.int(270, 2);
    out.tag(300, "CONTEXT_DATA{");
    out.f(40, m.scale);
    let first = m.branches.first();
    let land = first.map_or(m.text_at, |b| b.connection + (b.dogleg_direction * b.dogleg_length).extend(0.0));
    out.xyz(10, land);
    out.f(41, m.text_height);
    out.f(140, m.arrow_size);
    out.f(145, m.landing_gap);
    for (c, v) in [(174, 1), (175, 1), (176, 0), (177, 0)] {
        out.int(c, v);
    }
    out.int(290, !m.text.is_empty() as i64);
    if !m.text.is_empty() {
        out.tag(304, &m.text);
        out.xyz(11, DVec3::Z);
        out.h(340, text_style);
        out.xyz(12, m.text_at);
        out.xyz(13, m.text_direction.extend(0.0));
        for (c, v) in [(42, "0"), (43, "0"), (44, "0"), (45, "1"), (170, "1"), (90, "-1056964608")] {
            out.tag(c, v);
        }
        out.int(171, m.text_attachment as i64);
        for (c, v) in [(172, "1"), (91, "-939524096"), (141, "1.5"), (92, "0"), (291, "0"), (292, "0"), (173, "0"), (293, "0"), (142, "0"), (143, "0"), (294, "0"), (295, "1")] {
            out.tag(c, v);
        }
    }
    out.int(296, 0);
    out.xyz(110, DVec3::ZERO);
    out.xyz(111, DVec3::X);
    out.xyz(112, DVec3::Y);
    out.int(297, 0);
    let mut line_no = 0;
    for (n, b) in m.branches.iter().enumerate() {
        out.tag(302, "LEADER{");
        out.int(290, 1);
        out.int(291, 1);
        out.xyz(10, b.connection);
        out.xyz(11, b.dogleg_direction.extend(0.0));
        out.int(90, n as i64);
        out.f(40, b.dogleg_length);
        for l in &b.lines {
            out.tag(304, "LEADER_LINE{");
            for p in l {
                out.xyz(10, *p);
            }
            out.int(91, line_no);
            out.tag(92, "-1056964608");
            out.tag(305, "}");
            line_no += 1;
        }
        out.int(271, 0);
        out.tag(303, "}");
    }
    out.int(272, 9);
    out.int(273, 9);
    out.tag(301, "}");
    out.h(340, ctx.mleader_style);
    out.tag(90, "2147483647");
    out.int(170, m.leader_type as i64);
    out.tag(91, "-1056964608");
    out.int(171, -2);
    out.int(290, m.has_landing as i64);
    out.int(291, m.has_dogleg as i64);
    out.f(41, m.dogleg_length);
    out.f(42, m.arrow_size);
    out.int(172, if m.text.is_empty() { 0 } else { 2 });
    out.h(343, text_style);
    for (c, v) in [(173, "1"), (95, "1"), (174, "1"), (175, "0"), (92, "-1056964608"), (292, "0"), (93, "-1056964608"), (10, "1"), (20, "1"), (30, "1"), (43, "0"), (176, "0"), (293, "0"), (294, "0"), (178, "0")] {
        out.tag(c, v);
    }
    out.int(179, m.text_attachment as i64);
    out.f(45, m.scale);
    out.int(271, 0);
    out.int(272, 9);
    out.int(273, 9);
}

/// Papel = modelo × escala + desplazamiento, así que el centro de la vista es (centro − desplazamiento) / escala y su
/// altura la de la ventana sobre la escala.
fn viewport(out: &mut Out, v: &Viewport, ctx: &Ctx) {
    out.tag(100, "AcDbViewport");
    let center = (v.min + v.max) / 2.0;
    let size = v.max - v.min;
    let scale = if v.scale != 0.0 { v.scale } else { 1.0 };
    out.xyz(10, center.extend(0.0));
    out.f(40, size.x);
    out.f(41, size.y);
    out.int(68, v.status as i64);
    out.int(69, v.id as i64);
    out.xy(12, (center - v.pan) / scale);
    out.xy(13, DVec2::ZERO);
    out.xy(14, DVec2::splat(10.0));
    out.xy(15, DVec2::splat(10.0));
    out.xyz(16, DVec3::Z);
    out.xyz(17, DVec3::ZERO);
    out.f(42, 50.0);
    out.f(43, 0.0);
    out.f(44, 0.0);
    out.f(45, size.y / scale);
    out.f(50, 0.0);
    out.f(51, 0.0);
    out.int(72, 1000);
    for name in &v.frozen_layers {
        if let Some(h) = ctx.layers.get(name) {
            out.h(331, *h);
        }
    }
    out.int(90, if v.flags == 0 { 32864 } else { v.flags as i64 });
    out.int(281, 0);
}

// La sección OBJECTS: diccionarios, estilos de multilínea y de multiguía, imágenes y layouts.
fn objects(out: &mut Out, drw: &Drawing, ctx: &Ctx, layout: &Layout, hs: &mut Handles) {
    out.tag(0, "SECTION");
    out.tag(2, "OBJECTS");
    let has_mleaders = all_entities(drw).any(|e| matches!(e.kind, EntityKind::MultiLeader(_)));
    // el diccionario raíz
    out.tag(0, "DICTIONARY");
    out.h(5, layout.root_dict);
    out.tag(330, "0");
    out.tag(100, "AcDbDictionary");
    out.int(280, 0);
    out.int(281, 1);
    let mut entries = vec![("ACAD_LAYOUT", layout.layout_dict), ("ACAD_MLINESTYLE", layout.mline_dict)];
    if has_mleaders {
        entries.push(("ACAD_MLEADERSTYLE", layout.mleader_dict));
    }
    if !ctx.image_defs.is_empty() {
        entries.push(("ACAD_IMAGE_DICT", layout.image_dict));
    }
    for (name, h) in &entries {
        out.tag(3, name);
        out.h(350, *h);
    }
    let dict = |out: &mut Out, h: u64, items: &[(String, u64)]| {
        out.tag(0, "DICTIONARY");
        out.h(5, h);
        out.h(330, layout.root_dict);
        out.tag(100, "AcDbDictionary");
        out.int(281, 1);
        for (name, h) in items {
            out.tag(3, name);
            out.h(350, *h);
        }
    };
    let mut layouts = vec![("Model".to_string(), layout.model_layout)];
    for (i, _, _, lay, _) in &layout.papers {
        layouts.push((drw.sheets[*i].name.clone(), *lay));
    }
    dict(out, layout.layout_dict, &layouts);
    let mut mls: Vec<(String, u64)> = ctx.mline_styles.iter().map(|(k, v)| (k.clone(), *v)).collect();
    mls.sort_by_key(|x| x.1);
    dict(out, layout.mline_dict, &mls);
    if has_mleaders {
        dict(out, layout.mleader_dict, &[("Standard".to_string(), ctx.mleader_style)]);
    }
    if !ctx.image_defs.is_empty() {
        let items: Vec<(String, u64)> = ctx.image_defs.iter().map(|(p, h, _)| (file_stem(p).to_string(), *h)).collect();
        dict(out, layout.image_dict, &items);
    }
    for (name, h) in mls {
        mline_style(out, drw, &name, h, layout.mline_dict);
    }
    if has_mleaders {
        out.tag(0, "MLEADERSTYLE");
        out.h(5, ctx.mleader_style);
        out.h(330, layout.mleader_dict);
        out.tag(100, "AcDbMLeaderStyle");
        let text_style = ctx.text_styles.get("standard").copied();
        for (c, v) in [(179, "2"), (170, "2"), (171, "1"), (172, "0"), (90, "2"), (40, "0.0"), (41, "0.0"), (173, "1"), (91, "-1056964608"), (92, "-2"), (290, "1"), (42, "2.0"), (291, "1"), (43, "8.0"), (3, "Standard"), (44, "4.0"), (300, "")] {
            out.tag(c, v);
        }
        if let Some(h) = text_style {
            out.h(342, h);
        }
        for (c, v) in [(174, "1"), (175, "1"), (176, "0"), (178, "1"), (93, "-1056964608"), (45, "4.0"), (292, "0"), (297, "0"), (46, "4.0"), (94, "-1056964608"), (47, "1.0"), (49, "1.0"), (140, "1.0"), (294, "1"), (141, "0.0"), (177, "0"), (142, "1.0"), (295, "0"), (296, "0"), (143, "3.75"), (271, "0"), (272, "9"), (273, "9")] {
            out.tag(c, v);
        }
    }
    // imágenes: cada IMAGEDEF con sus reactores (uno por cada IMAGE que la usa)
    for (path, h, (w, hh)) in &ctx.image_defs {
        let users: Vec<(u64, u64)> = all_entities(drw)
            .filter(|e| matches!(&e.kind, EntityKind::Image(i) if i.path == *path))
            .map(|e| (e.handle.0, ctx.image_reactors[&e.handle.0]))
            .collect();
        out.tag(0, "IMAGEDEF");
        out.h(5, *h);
        out.tag(102, "{ACAD_REACTORS");
        out.h(330, layout.image_dict);
        for (_, r) in &users {
            out.h(330, *r);
        }
        out.tag(102, "}");
        out.h(330, layout.image_dict);
        out.tag(100, "AcDbRasterImageDef");
        out.int(90, 0);
        out.tag(1, path);
        out.f(10, *w as f64);
        out.f(20, *hh as f64);
        out.f(11, 1.0);
        out.f(21, 1.0);
        out.int(280, 1);
        out.int(281, 0);
        for (img, r) in users {
            out.tag(0, "IMAGEDEF_REACTOR");
            out.h(5, r);
            out.h(330, img);
            out.tag(100, "AcDbRasterImageDefReactor");
            out.int(90, 2);
            out.h(330, img);
        }
    }
    // los layouts
    let model_sheet = drw.sheets.iter().find(|s| s.is_model);
    layout_object(out, model_sheet, "Model", layout.model_layout, layout.layout_dict, layout.model_record, 0, hs);
    for (i, rec, _, lay, _) in &layout.papers {
        let s = &drw.sheets[*i];
        layout_object(out, Some(s), &s.name, *lay, layout.layout_dict, *rec, s.tab_order.max(1), hs);
    }
    out.tag(0, "ENDSEC");
}

// Un MLINESTYLE: banderas (bits como los del lector), relleno, ángulos y sus elementos.
fn mline_style(out: &mut Out, drw: &Drawing, name: &str, h: u64, owner: u64) {
    out.tag(0, "MLINESTYLE");
    out.h(5, h);
    out.h(330, owner);
    out.tag(100, "AcDbMlineStyle");
    out.tag(2, name);
    match drw.mline_styles.get(name) {
        Some(m) => {
            let bits = [m.fill_on, m.show_miters, false, false, m.start_square_cap, m.start_inner_arc, m.start_round, false, m.end_square_cap, m.end_inner_arc, m.end_round];
            let flags: i64 = bits.iter().enumerate().map(|(n, b)| (*b as i64) << n).sum();
            out.int(70, flags);
            out.tag(3, &m.description);
            out.int(62, m.fill_color as i64);
            out.f(51, if m.start_angle == 0.0 { 90.0 } else { m.start_angle.to_degrees() });
            out.f(52, if m.end_angle == 0.0 { 90.0 } else { m.end_angle.to_degrees() });
            out.int(71, m.elements.len() as i64);
            for el in &m.elements {
                out.f(49, el.offset);
                out.int(62, el.color as i64);
                out.tag(6, if el.line_type.is_empty() { "BYLAYER" } else { &el.line_type });
            }
        }
        // el estilo Standard al que toda MLINE puede recurrir (`EnsureMLineStyles`)
        None => {
            out.int(70, 0);
            out.tag(3, "");
            out.int(62, 256);
            out.f(51, 90.0);
            out.f(52, 90.0);
            out.int(71, 2);
            for off in [0.5, -0.5] {
                out.f(49, off);
                out.int(62, 256);
                out.tag(6, "BYLAYER");
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
// Un LAYOUT: sus ajustes de trazado (AcDbPlotSettings), tamaño de papel, límites y el registro de bloque que lo dueña.
fn layout_object(out: &mut Out, sheet: Option<&s2d_core::Sheet>, name: &str, h: u64, owner: u64, record: u64, tab: i32, _hs: &mut Handles) {
    out.tag(0, "LAYOUT");
    out.h(5, h);
    out.tag(102, "{ACAD_REACTORS");
    out.h(330, owner);
    out.tag(102, "}");
    out.h(330, owner);
    out.tag(100, "AcDbPlotSettings");
    let (w, hh) = sheet.map_or((420.0, 297.0), |s| (if s.paper_width > 0.0 { s.paper_width } else { 420.0 }, if s.paper_height > 0.0 { s.paper_height } else { 297.0 }));
    match sheet.filter(|s| !s.plot_settings.is_empty()) {
        Some(s) => {
            for (c, v) in &s.plot_settings {
                // los archivos rotos tienen números vacíos aquí
                let numeric = matches!(*c, 10..=59 | 60..=99 | 140..=149 | 170..=179 | 270..=289);
                if numeric && v.trim().parse::<f64>().is_err() {
                    continue;
                }
                out.tag(*c, v);
            }
        }
        None => {
            for (c, v) in s2d_core::sheets::default_plot_settings(w, hh, name == "Model") {
                if c == 44 || c == 45 {
                    out.f(c, if c == 44 { w } else { hh });
                } else {
                    out.tag(c, &v);
                }
            }
        }
    }
    out.tag(100, "AcDbLayout");
    out.tag(1, name);
    out.int(70, sheet.map_or(1, |s| s.layout_flags) as i64);
    out.int(71, tab as i64);
    let (a, b) = sheet.and_then(|s| s.limits).unwrap_or((DVec2::ZERO, DVec2::new(w, hh)));
    out.xy(10, a);
    out.xy(11, b);
    out.xyz(12, DVec3::ZERO);
    out.xyz(14, DVec3::splat(1e20));
    out.xyz(15, DVec3::splat(-1e20));
    out.f(146, 0.0);
    out.xyz(13, DVec3::ZERO);
    out.xyz(16, DVec3::X);
    out.xyz(17, DVec3::Y);
    out.int(76, 0);
    out.h(330, record);
}

#[cfg(test)]
mod tests {
    /// Pares de código y valor, uno por línea ("código valor"), como un DXF.
    fn dxf(body: &str) -> String {
        body.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| {
                let (c, v) = l.split_once(' ').unwrap_or((l, ""));
                format!("{c}\n{v}\n")
            })
            .collect()
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let text = dxf("
            0 SECTION
            2 ENTITIES
            0 LINE
            5 30
            8 WALLS
            62 1
            10 1
            20 2
            11 3
            21 4
            0 ARC
            5 31
            10 0
            20 0
            40 2
            50 30
            51 300
            0 LWPOLYLINE
            5 32
            70 1
            10 0
            20 0
            42 0.5
            10 4
            20 0
            10 4
            20 3
            0 MTEXT
            5 33
            10 5
            20 5
            40 2.5
            41 20
            71 5
            1 {\\\\H0.5x;small}\\\\Pnext \\\\S1/2;
            0 HATCH
            5 34
            2 ANSI31
            70 0
            71 0
            91 1
            92 2
            72 0
            73 1
            93 3
            10 0
            20 0
            10 5
            20 0
            10 0
            20 5
            75 0
            76 1
            52 45
            41 2
            77 0
            78 1
            53 45
            43 1
            44 2
            45 -1
            46 1
            79 2
            49 3
            49 -1
            98 0
            0 ENDSEC
            0 EOF");
        let first = crate::read_dxf_bytes(text.as_bytes()).unwrap().drawing;
        let written = super::write(&first);
        let second = crate::read_dxf_bytes(written.as_bytes()).unwrap().drawing;
        let ents = |d: &s2d_core::Drawing| d.blocks["*Model_Space"].entities.values().map(|e| (e.handle, e.layer.clone(), e.color, e.kind.clone())).collect::<Vec<_>>();
        assert_eq!(ents(&first), ents(&second));
        assert!(written.contains("$HANDSEED"));
        assert!(!written.contains("HANDSEED_PLACEHOLDER"));
    }
}
