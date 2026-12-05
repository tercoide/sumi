//! GambasCAD's own `.gcd` files (`JsonFile.module`): one JSON object, `"format": "GambasCAD"`.
//!
//! Tables, blocks and sheets are saved by reflection, under their Gambas field names (`ObjectToJson`); entities
//! as Gambas holds them in memory after loading: `pts` (x, y, z…), `fparam`, `iparam`, `sparam` by each class's
//! slot constants, plus the extras some classes add. This module turns each of them into the typed data. What
//! Gambas loses when it saves (each hatch loop's own flags, a POLYLINE's elevation, an MLINE's per-vertex
//! parameters, LWPOLYLINE widths) can't come back.

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use serde_json::Value;

use s2d_core::entity::*;
use s2d_core::tables::{DimStyle, Layer, LineType, MLineElement, MLineStyle, TextStyle};
use s2d_core::text::{RichText, TextFrame};
use s2d_core::{lineweights, Block, Drawing, Entity, EntityKind, Handle, Sheet};

use crate::{header, tags, Error, Loaded};

pub const FORMAT: &str = "GambasCAD";

/// Reads a `.gcd` from memory. Text that isn't UTF-8 (Gambas passes a DXF's bytes through) is read as
/// Windows-1252, as the DXF reader does.
pub fn read(bytes: &[u8]) -> Result<Loaded, Error> {
    let text = decode(bytes);
    let root: Value = serde_json::from_str(&text).map_err(|e| Error::Gcd(e.to_string()))?;
    if root.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(Error::Gcd("not a GambasCAD drawing".into()));
    }
    let mut rd = Reader { drw: Drawing::new(), warnings: Vec::new(), skipped: HashMap::new() };
    rd.read(&root);
    let Reader { drw, mut warnings, skipped } = rd;
    let mut skipped: Vec<_> = skipped.into_iter().collect();
    skipped.sort();
    for (g, n) in skipped {
        warnings.push(format!("{n} {g} not read"));
    }
    Ok(Loaded { drawing: drw, warnings })
}

fn decode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(chunk.invalid().iter().map(|&b| tags::windows_1252(b)));
    }
    out
}

// --- reading values -------------------------------------------------------------------------------------------

fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(num).unwrap_or(0.0)
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(*b as i32 as f64),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn i(v: &Value, key: &str) -> i32 {
    f(v, key) as i32
}

fn b(v: &Value, key: &str) -> bool {
    v.get(key).and_then(num).is_some_and(|x| x != 0.0)
}

/// A text; JSON null (Gambas' empty string) is "".
fn s(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn floats(v: &Value, key: &str) -> Vec<f64> {
    v.get(key).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(|x| num(x).unwrap_or(0.0)).collect())
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(Vec::new(), |a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn handle(v: &Value, key: &str) -> Handle {
    Handle(tags::handle(&s(v, key)))
}

/// `n`-th value of an array, 0 when it is shorter.
fn at(a: &[f64], n: usize) -> f64 {
    a.get(n).copied().unwrap_or(0.0)
}

/// Points from x, y, z triples.
fn xyz(a: &[f64]) -> Vec<DVec3> {
    a.chunks(3).map(|c| DVec3::new(at(c, 0), at(c, 1), at(c, 2))).collect()
}

fn xy(a: &[f64]) -> Vec<DVec2> {
    a.chunks(2).map(|c| DVec2::new(at(c, 0), at(c, 1))).collect()
}

struct Reader {
    drw: Drawing,
    warnings: Vec<String>,
    skipped: HashMap<String, usize>,
}

impl Reader {
    fn read(&mut self, root: &Value) {
        if let Some(settings) = root.get("settings") {
            self.settings(settings);
        } else if let Some(Value::Object(headers)) = root.get("headers") {
            // an old .gcd: the AutoCAD header names (`FromOldHeaders`)
            for (name, value) in headers {
                let text = match value {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => (*b as i32).to_string(),
                    _ => continue,
                };
                header::set(&mut self.drw.settings, name, &crate::tags::Tag { code: 0, value: text });
            }
        }
        self.tables(root);
        self.current(root.get("current"));

        for c in list(root, "blocks") {
            let name = s(c, "name");
            if name.is_empty() || self.drw.blocks.contains_key(&name) {
                continue;
            }
            let block = self.block(c);
            self.drw.blocks.insert(name, block);
        }
        for c in list(root, "sheets") {
            self.sheet(c);
        }
        if !self.drw.sheets.iter().any(|s| s.is_model) {
            self.drw.blocks.entry("*Model_Space".into()).or_insert_with(|| Block { name: "*Model_Space".into(), ..Default::default() });
            self.drw.sheets.push(Sheet { name: "Model".into(), is_model: true, block: "*Model_Space".into(), layout_flags: 1, ..Default::default() });
        }
        self.drw.sheets.sort_by_key(|s| (!s.is_model, s.tab_order));
        // the plot pens: colour -> mm, only those set (`PlotPens.FromJson`)
        if let Some(d) = root.get("drawing") {
            if let Some(pens) = d.get("plotpens").and_then(|p| p.as_object()) {
                let mut all = vec![0.0; 256];
                for (k, v) in pens {
                    if let (Ok(i @ 1..=255), Some(mm)) = (k.parse::<usize>(), v.as_f64()) {
                        all[i] = mm;
                    }
                }
                self.drw.plot_pens = all;
            }
            self.drw.plot_pens_file = d.get("plotpensfile").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        }
        let seed = root.get("drawing").map_or(0.0, |d| f(d, "HandSeed")) as u64;
        let max = self.max_handle();
        self.drw.next_handle = self.drw.next_handle.max(seed).max(max);
    }

    fn max_handle(&self) -> u64 {
        let d = &self.drw;
        let tables = d.layers.values().map(|x| x.handle.0).chain(d.line_types.values().map(|x| x.handle.0));
        let blocks = d.blocks.values().flat_map(|b| [b.handle.0, b.record.0].into_iter().chain(b.entities.keys().map(|h| h.0)));
        tables.chain(blocks).max().unwrap_or(0)
    }

    /// `DrawingSettings`, saved by its field names.
    fn settings(&mut self, c: &Value) {
        let st = &mut self.drw.settings;
        let has = |k: &str| c.get(k).is_some();
        if has("Units") { st.units = i(c, "Units"); }
        if has("Metric") { st.metric = b(c, "Metric"); }
        if has("TextHeight") { st.text_height = f(c, "TextHeight"); }
        if has("LinetypeScale") { st.line_type_scale = f(c, "LinetypeScale"); }
        if has("ShowLineWidths") { st.show_line_widths = b(c, "ShowLineWidths"); }
        if has("FilletRadius") { st.fillet_radius = f(c, "FilletRadius"); }
        if has("ChamferDistance1") { st.chamfer_distance1 = f(c, "ChamferDistance1"); }
        if has("ChamferDistance2") { st.chamfer_distance2 = f(c, "ChamferDistance2"); }
        if has("MLineStyle") { st.mline_style = s(c, "MLineStyle"); }
        if has("MLineScale") { st.mline_scale = f(c, "MLineScale"); }
        if has("MLineJustification") { st.mline_justification = i(c, "MLineJustification"); }
        if has("DimArrow") { st.dim_arrow = s(c, "DimArrow"); }
        if has("PlotColorStyle") { st.plot_color_style = i(c, "PlotColorStyle"); }
        if has("CurrentLayer") { st.current_layer = s(c, "CurrentLayer"); }
        if has("CurrentLineType") { st.current_line_type = s(c, "CurrentLineType"); }
        if has("CurrentTextStyle") { st.current_text_style = s(c, "CurrentTextStyle"); }
        if has("CurrentDimStyle") { st.current_dim_style = s(c, "CurrentDimStyle"); }
        if has("CurrentColor") { st.current_color = i(c, "CurrentColor"); }
        if has("CurrentLineWidth") { st.current_line_width = lineweights::snap(i(c, "CurrentLineWidth")); }
        if has("Guid") { st.guid = s(c, "Guid"); }
    }

    /// `"current"`: what was chosen when the file was saved (`LoadCurrent`), over the settings.
    fn current(&mut self, c: Option<&Value>) {
        let Some(c) = c else { return };
        let st = &mut self.drw.settings;
        if self.drw.layers.contains_key(&s(c, "layer")) { st.current_layer = s(c, "layer"); }
        if self.drw.line_types.contains_key(&s(c, "linetype")) { st.current_line_type = s(c, "linetype"); }
        if self.drw.text_styles.contains_key(&s(c, "textstyle")) { st.current_text_style = s(c, "textstyle"); }
        if self.drw.dim_styles.contains_key(&s(c, "dimstyle")) { st.current_dim_style = s(c, "dimstyle"); }
        if c.get("color").is_some() { st.current_color = i(c, "color"); }
        if c.get("linewidth").is_some() { st.current_line_width = lineweights::snap(i(c, "linewidth")); }
    }

    fn tables(&mut self, root: &Value) {
        // tables skip empty or repeated names (`AddToTable`)
        for c in list(root, "linetypes") {
            let name = s(c, "Name");
            if name.is_empty() || self.drw.line_types.contains_key(&name) { continue; }
            let mut dashes = floats(c, "Pattern");
            if dashes.is_empty() {
                // old files kept the dashes already scaled (`TrameLength`)
                let scale = self.drw.settings.line_type_scale;
                if scale != 0.0 {
                    dashes = floats(c, "TrameLength").iter().map(|d| d / scale).collect();
                }
            }
            let shapes = vec![None; dashes.len()];
            self.drw.line_types.insert(name.clone(), LineType {
                handle: handle(c, "id"),
                name,
                description: s(c, "Description"),
                flags: i(c, "Flags"),
                dashes,
                shapes,
            });
        }
        if self.drw.line_types.is_empty() {
            let h = self.drw.new_handle();
            self.drw.line_types.insert("CONTINUOUS".into(), LineType { handle: h, name: "CONTINUOUS".into(), description: String::new(), flags: 0, dashes: vec![], shapes: vec![] });
        }
        let first_lt = self.drw.line_types.keys().next().cloned().unwrap_or_default();
        for c in list(root, "layers") {
            let name = s(c, "Name");
            if name.is_empty() || self.drw.layers.contains_key(&name) { continue; }
            let lt = s(c, "LineType");
            self.drw.layers.insert(name.clone(), Layer {
                handle: handle(c, "id"),
                name,
                color: if c.get("Colour").is_some() { i(c, "Colour") } else { 7 },
                line_type: if self.drw.line_types.contains_key(&lt) { lt } else { first_lt.clone() },
                line_width: if c.get("LineWt").is_some() { lineweights::snap(i(c, "LineWt")) } else { lineweights::BY_DEFAULT },
                visible: c.get("Visible").is_none() || b(c, "Visible"),
                frozen: b(c, "Frozen"),
                locked: b(c, "Locked"),
                printable: c.get("Printable").is_none() || b(c, "Printable"),
            });
        }
        if self.drw.layers.is_empty() {
            let h = self.drw.new_handle();
            self.drw.layers.insert("0".into(), Layer { handle: h, name: "0".into(), color: 7, line_type: first_lt, line_width: lineweights::BY_DEFAULT, visible: true, frozen: false, locked: false, printable: true });
        }
        for c in list(root, "textstyles") {
            let font_file = s(c, "sFont_3");
            let name = s(c, "name");
            // without a name, the font's (as the DXF reader)
            let key = if name.is_empty() { file_stem(&font_file).to_string() } else { name.clone() };
            if key.is_empty() || self.drw.text_styles.contains_key(&key) { continue; }
            self.drw.text_styles.insert(key, TextStyle {
                handle: handle(c, "Id"),
                name,
                font_file,
                big_font: s(c, "sBigFont_4"),
                font_name: s(c, "FontName"),
                fixed_height: f(c, "FixedH_40"),
                last_height: f(c, "fLastHeightUsed_42"),
                width_factor: f(c, "WIdthFactor"),
                oblique: f(c, "ObliqueAngle"),
                flags: i(c, "Flags"),
                generation: i(c, "iDirection"),
                bold: b(c, "Bold"),
                italic: b(c, "Italic"),
            });
        }
        if self.drw.text_styles.is_empty() {
            let h = self.drw.new_handle();
            self.drw.text_styles.insert("standard".into(), TextStyle {
                handle: h, name: "standard".into(), font_file: "romans".into(), big_font: String::new(), font_name: "romans".into(),
                fixed_height: 0.10, last_height: 0.0, width_factor: 1.0, oblique: 0.0, flags: 0, generation: 0, bold: false, italic: false,
            });
        }
        for c in list(root, "dimstyles") {
            let name = s(c, "name");
            if name.is_empty() || self.drw.dim_styles.contains_key(&name) { continue; }
            let mut ds = DimStyle { handle: handle(c, "id"), name: name.clone(), flags: i(c, "Flags"), ..Default::default() };
            if let Value::Object(fields) = c {
                for (k, v) in fields {
                    if !k.starts_with("DIM") { continue; }
                    let text = match v {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        Value::Bool(b) => (*b as i32).to_string(),
                        _ => String::new(),
                    };
                    ds.set_text(k, &text);
                }
            }
            for m in [&mut ds.dimblk, &mut ds.dimblk1, &mut ds.dimblk2] {
                *m = DimStyle::normalize_marker(m);
            }
            self.drw.dim_styles.insert(name, ds);
        }
        if self.drw.dim_styles.is_empty() {
            let h = self.drw.new_handle();
            self.drw.dim_styles.insert("standard".into(), DimStyle { handle: h, name: "standard".into(), ..Default::default() });
        }
        for c in list(root, "mlinestyles") {
            let name = s(c, "Name");
            if name.is_empty() || self.drw.mline_styles.contains_key(&name) { continue; }
            let (offsets, colors, lts) = (floats(c, "ElemOffset"), floats(c, "ElemColor"), strings(c, "ElemLinetype"));
            let elements = offsets
                .iter()
                .enumerate()
                .map(|(n, o)| MLineElement { offset: *o, color: at(&colors, n) as i32, line_type: lts.get(n).cloned().unwrap_or_default() })
                .collect();
            self.drw.mline_styles.insert(name.clone(), MLineStyle {
                handle: Handle(0),
                name,
                description: s(c, "Description"),
                fill_on: b(c, "FillOn"),
                fill_color: i(c, "FillColor"),
                show_miters: b(c, "ShowMiters"),
                start_square_cap: b(c, "StartSquareCap"),
                start_inner_arc: b(c, "StartInnerArc"),
                start_round: b(c, "StartRound"),
                end_square_cap: b(c, "EndSquareCap"),
                end_inner_arc: b(c, "EndInnerArc"),
                end_round: b(c, "EndRound"),
                start_angle: f(c, "StartAngle").to_radians(),
                end_angle: f(c, "EndAngle").to_radians(),
                elements,
            });
        }
    }

    /// A block's data (`Block.ImportJson`) and its entities.
    fn block(&mut self, c: &Value) -> Block {
        let mut b = Block {
            handle: handle(c, "id"),
            record: handle(c, "idContainer"),
            layout: handle(c, "idAsociatedLayout"),
            name: s(c, "name"),
            description: s(c, "description"),
            base: DVec3::new(f(c, "x0"), f(c, "y0"), f(c, "z0")),
            flags: i(c, "Flags"),
            layer: s(c, "layer"),
            units: i(c, "InsertUnits"),
            explodable: b(c, "Explotability"),
            scale_uniformly: b(c, "Scalability"),
            entities: Default::default(),
        };
        for e in list(c, "entities") {
            if let Some(mut ent) = self.entity(e) {
                if b.entities.contains_key(&ent.handle) {
                    ent.handle = self.drw.new_handle();
                }
                b.entities.insert(ent.handle, ent);
            }
        }
        b
    }

    /// A sheet and its block (`SheetFromJson`). Auxiliary sheets use the Model's block and aren't kept.
    fn sheet(&mut self, c: &Value) {
        if b(c, "IsAuxiliar") {
            return;
        }
        let mut name = s(c, "Name");
        if name.is_empty() {
            name = format!("Sheet {}", self.drw.sheets.len());
        }
        let block_json = c.get("block").cloned().unwrap_or(Value::Null);
        let mut block = self.block(&block_json);
        if block.name.is_empty() {
            block.name = name.clone();
        }
        let lim = floats(c, "PaperLimits");
        let limits = (lim.len() == 4 && lim[2] > lim[0] && lim[3] > lim[1]).then(|| (DVec2::new(lim[0], lim[1]), DVec2::new(lim[2], lim[3])));
        let sheet = Sheet {
            name,
            handle: handle(c, "id"),
            is_model: b(c, "IsModel"),
            block: block.name.clone(),
            tab_order: i(c, "TabOrder"),
            layout_flags: 1,
            paper_width: f(c, "PaperSizeW"),
            paper_height: f(c, "PaperSizeH"),
            limits,
            plot_settings: Vec::new(),
        };
        self.drw.blocks.insert(block.name.clone(), block);
        self.drw.sheets.push(sheet);
    }

    // --- entities ---------------------------------------------------------------------------------------------

    /// One entity: the common data (`JsonToEntity`) and its own (`ImportJson` of its class).
    fn entity(&mut self, c: &Value) -> Option<Entity> {
        let gender = s(c, "entity");
        let Some(kind) = self.kind(&gender, c) else {
            *self.skipped.entry(gender).or_default() += 1;
            return None;
        };
        let mut layer = s(c, "layer");
        if !self.drw.layers.contains_key(&layer) {
            layer = self.drw.layers.keys().next().cloned().unwrap_or_default();
        }
        let mut line_type = s(c, "linetype");
        if !self.drw.line_types.contains_key(&line_type) {
            line_type = self.drw.line_types.keys().next().cloned().unwrap_or_default();
        }
        let ex = floats(c, "extrusion");
        let mut h = handle(c, "id");
        if h.0 == 0 {
            h = self.drw.new_handle();
        }
        // Gambas turned the Model's entities seen from below at loading (`DeExtrude`); block definitions kept
        // their extrusion
        let mut e = Entity {
            handle: h,
            layer,
            color: if c.get("color").is_some() { i(c, "color") } else { 256 },
            line_width: if c.get("linewidth").is_some() { lineweights::snap(i(c, "linewidth")) } else { lineweights::BY_DEFAULT },
            line_type,
            line_type_scale: 1.0,
            paper_space: b(c, "paperspace"),
            visible: c.get("visible").is_none() || b(c, "visible"),
            extrusion: if ex.len() == 3 { DVec3::new(ex[0], ex[1], ex[2]) } else { DVec3::Z },
            kind,
        };
        e.to_world();
        Some(e)
    }

    fn kind(&mut self, gender: &str, c: &Value) -> Option<EntityKind> {
        let p = xyz(&floats(c, "pts"));
        let fp = floats(c, "fparam");
        let ip = floats(c, "iparam");
        let sp = strings(c, "sparam");
        let pt = |n: usize| p.get(n).copied().unwrap_or(DVec3::ZERO);
        Some(match gender {
            "LINE" => EntityKind::Line(Line { start: pt(0), end: pt(1) }),
            "RAY" => EntityKind::Ray(Ray { base: pt(0), through: pt(1) }),
            "POINT" => EntityKind::Point(Point { at: pt(0), thickness: at(&fp, 0) }),
            "CIRCLE" => EntityKind::Circle(Circle { center: pt(0), radius: at(&fp, 0) }),
            // fparam: radius, start and end in degrees
            "ARC" => EntityKind::Arc(Arc { center: pt(0), radius: at(&fp, 0), start_angle: at(&fp, 1).to_radians(), end_angle: at(&fp, 2).to_radians() }),
            // the second point is the end of the major axis (absolute); fparam: ratio, start and end in degrees
            "ELLIPSE" => EntityKind::Ellipse(Ellipse {
                center: pt(0),
                major_axis: pt(1) - pt(0),
                ratio: at(&fp, 0),
                start_param: at(&fp, 1).to_radians(),
                end_param: at(&fp, 2).to_radians(),
            }),
            "LWPOLYLINE" => EntityKind::LwPolyline(lwpolyline(&p, &fp, &ip)),
            "SOLID" => EntityKind::Solid(Solid { corners: [pt(0), pt(1), pt(2), pt(3)] }),
            "3DFACE" => EntityKind::Face3d(Face3d { corners: [pt(0), pt(1), pt(2), pt(3)], invisible_edges: at(&ip, 0) as i32 }),
            "POLYLINE" | "POLYLINE_2D" => EntityKind::Polyline(Polyline {
                flags: at(&ip, 0) as i32,
                elevation: 0.0,
                mesh_size: [0, 0],
                vertices: list(c, "vertices").iter().map(vertex).collect(),
            }),
            "SPLINE" => EntityKind::Spline(spline(c.get("spline").unwrap_or(&Value::Null))?),
            "INSERT" => EntityKind::Insert(self.insert(c, &p, &fp)),
            "TABLE" => EntityKind::Table(self.insert(c, &p, &fp)),
            "ATTDEF" => EntityKind::Attdef(attribute(&p, &fp, &sp)),
            "ATTRIB" => EntityKind::Attrib(attribute(&p, &fp, &sp)),
            "MTEXT" => EntityKind::MText(mtext(c, &p, &fp, &sp)),
            "TEXT" => EntityKind::MText(text_to_mtext(&p, &fp, &sp)),
            "LEADER" => EntityKind::Leader(Leader {
                points: p.clone(),
                style: sp.get(1).cloned().unwrap_or_default(),
                arrow: at(&ip, 0) != 0.0,
                spline: at(&ip, 1) != 0.0,
                creation: at(&ip, 2) as i32,
                hook_direction: at(&ip, 3) as i32,
                hook: at(&ip, 4) as i32,
                text_height: at(&fp, 0),
                text_width: at(&fp, 1),
                annotation: Handle(tags::handle(sp.first().map_or("", String::as_str))),
            }),
            "MULTILEADER" => EntityKind::MultiLeader(multileader(c.get("mleader").unwrap_or(&Value::Null), &p)?),
            // pts: the vertices; fparam: scale, justification, flags; sparam: the style
            "MLINE" => EntityKind::MLine(MLine {
                style: sp.first().cloned().unwrap_or_default(),
                scale: if at(&fp, 0) > 0.0 { at(&fp, 0) } else { 1.0 },
                justification: at(&fp, 1) as i32,
                flags: at(&fp, 2) as i32,
                vertices: p.iter().map(|&a| MLineVertex { at: a, direction: DVec3::ZERO, miter: DVec3::ZERO, element_params: vec![], fill_params: vec![] }).collect(),
            }),
            // pts: the corner, the ends of U and V over the whole image; iparam: width, height, flags
            "IMAGE" => {
                let (w, h) = (at(&ip, 0), at(&ip, 1));
                EntityKind::Image(Image {
                    at: pt(0),
                    u: if w > 0.0 { (pt(1) - pt(0)) / w } else { DVec3::ZERO },
                    v: if h > 0.0 { (pt(2) - pt(0)) / h } else { DVec3::ZERO },
                    width_px: w as i32,
                    height_px: h as i32,
                    path: sp.first().cloned().unwrap_or_default(),
                    flags: at(&ip, 2) as i32,
                })
            }
            "VIEWPORT" => EntityKind::Viewport(self.viewport(c.get("viewport").unwrap_or(&Value::Null))),
            "HATCH" => EntityKind::Hatch(self.hatch(c, &fp, &sp)),
            g if g.starts_with("DIMENSION") || g == "ARC_DIMENSION" || g == "LARGE_RADIAL_DIMENSION" => {
                EntityKind::Dimension(self.dimension(g, c, &p))
            }
            _ => return None,
        })
    }

    /// fparam: scale X, Y, Z, rotation in degrees; the block by name; its ATTRIBs.
    fn insert(&mut self, c: &Value, p: &[DVec3], fp: &[f64]) -> Insert {
        let scale = |n: usize| if fp.len() > n { fp[n] } else { 1.0 };
        let attribs = list(c, "attribs").iter().filter_map(|a| self.entity(a)).collect();
        Insert {
            block: s(c, "block"),
            at: p.first().copied().unwrap_or(DVec3::ZERO),
            scale: DVec3::new(scale(0), scale(1), if scale(2) == 0.0 { 1.0 } else { scale(2) }),
            rotation: at(fp, 3).to_radians(),
            attribs,
            columns: 1,
            rows: 1,
            column_spacing: 0.0,
            row_spacing: 0.0,
        }
    }

    /// Gambas' `Viewport`: its rectangle, pan and zoom already worked out, and the layers it shows.
    fn viewport(&self, v: &Value) -> Viewport {
        let shown = strings(v, "visiblelayers");
        let frozen_layers = if v.get("visiblelayers").is_some() {
            self.drw.layers.keys().filter(|l| !shown.contains(l)).cloned().collect()
        } else {
            Vec::new()
        };
        Viewport {
            id: i(v, "VportId"),
            min: DVec2::new(f(v, "X0"), f(v, "Y0")),
            max: DVec2::new(f(v, "X1"), f(v, "Y1")),
            pan: DVec2::new(f(v, "PanX"), f(v, "PanY")),
            scale: if v.get("ScaleZoom").is_some() { f(v, "ScaleZoom") } else { 1.0 },
            status: if v.get("Status").is_some() { i(v, "Status") } else { 1 },
            flags: if v.get("Visibile").is_none() || b(v, "Visibile") { 0 } else { 0x20000 },
            frozen_layers,
        }
    }

    /// fparam: solid, associative, loops, rotation (degrees), scale, style, pattern type; sparam: the pattern;
    /// `loops` of edge entities, `seedpoints`, `patterns`. Each loop's own flags aren't saved: only the last one's.
    fn hatch(&mut self, c: &Value, fp: &[f64], sp: &[String]) -> Hatch {
        let flag = i(c, "flag");
        let loops = list(c, "loops")
            .iter()
            .map(|l| {
                let edges: Vec<HatchEdge> = l.as_array().map_or(&[][..], Vec::as_slice).iter().filter_map(hatch_edge).collect();
                let polyline = matches!(edges.as_slice(), [HatchEdge::Polyline { .. }]);
                HatchLoop { flags: if polyline { flag | 2 } else { flag & !2 }, edges, sources: Vec::new() }
            })
            .collect();
        let pattern_lines = list(c, "patterns")
            .iter()
            .map(|p| PatternLine {
                angle: f(p, "AngleDeg").to_radians(),
                base: DVec2::new(f(p, "BaseX"), f(p, "BaseY")),
                offset: DVec2::new(f(p, "OffsetX"), f(p, "OffsetY")),
                dashes: floats(p, "DashLength"),
            })
            .collect();
        Hatch {
            pattern: sp.first().cloned().unwrap_or_default(),
            solid: at(fp, 0) != 0.0,
            associative: at(fp, 1) != 0.0,
            angle: at(fp, 3).to_radians(),
            // a solid hatch has no scale (0 in the file); 1 as the DXF reader
            scale: if at(fp, 4) == 0.0 { 1.0 } else { at(fp, 4) },
            style: at(fp, 5) as i32,
            pattern_type: at(fp, 6) as i32,
            loops,
            pattern_lines,
            seed_points: xy(&floats(c, "seedpoints")),
        }
    }

    /// The dimension's points, `rdim` (`dim`), its overrides and, when the file's block is kept, the block
    /// itself (`blockdata`), which goes into the drawing's blocks.
    fn dimension(&mut self, gender: &str, c: &Value, p: &[DVec3]) -> Dimension {
        let kind = match gender {
            "DIMENSION_ALIGNED" => DimensionKind::Aligned,
            "DIMENSION_ANG3PT" => DimensionKind::Angular3Point,
            "DIMENSION_DIAMETER" => DimensionKind::Diameter,
            "DIMENSION_RADIUS" => DimensionKind::Radius,
            "DIMENSION_ORDINATE" => DimensionKind::Ordinate,
            "ARC_DIMENSION" => DimensionKind::Arc,
            "LARGE_RADIAL_DIMENSION" => DimensionKind::LargeRadial,
            _ => DimensionKind::Linear,
        };
        let r = c.get("dim").unwrap_or(&Value::Null);
        let mut points = [DVec3::ZERO; 8];
        for (n, q) in p.iter().take(8).enumerate() {
            points[n] = *q;
        }
        let mut style = s(c, "dimstyle");
        if !self.drw.dim_styles.contains_key(&style) {
            let cur = &self.drw.settings.current_dim_style;
            style = if self.drw.dim_styles.contains_key(cur) { cur.clone() } else { self.drw.dim_styles.keys().next().cloned().unwrap_or_default() };
        }
        let mut overrides = Vec::new();
        if let Some(Value::Object(o)) = c.get("overrides") {
            let mut check = self.drw.dim_styles.get(&style).cloned().unwrap_or_default();
            for (k, v) in o {
                let text = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => (*b as i32).to_string(),
                    _ => continue,
                };
                if check.set_text(k, &text) {
                    overrides.push((k.to_lowercase(), text));
                }
            }
        }
        let mut block = String::new();
        if let Some(bd) = c.get("blockdata") {
            let b = self.block(bd);
            block = b.name.clone();
            if !block.is_empty() {
                self.drw.blocks.insert(block.clone(), b);
            }
        }
        let regen = if r.get("regen").is_some() { i(r, "regen") } else { 1 };
        Dimension {
            kind,
            style,
            keep_file_block: !block.is_empty() && regen != 1,
            block,
            points,
            rotation: f(r, "rotation").to_radians(),
            oblique: f(r, "oblique").to_radians(),
            measure: f(r, "measure"),
            text_rotation: f(r, "textrotation").to_radians(),
            horizontal_direction: f(r, "horizdir").to_radians(),
            leader_length: f(r, "leaderlength"),
            arc_start: f(r, "arcstart"),
            arc_end: f(r, "arcend"),
            jog_angle: f(r, "jogangle"),
            attachment: if r.get("attachpoint").is_some() { i(r, "attachpoint") } else { 5 },
            text_override: s(r, "textoverride"),
            user_text_position: b(r, "usertext"),
            ordinate_x: b(r, "ordinatex"),
            overrides,
        }
    }
}

fn file_stem(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// pts with the first point repeated at the end when closed; fparam: each vertex's bulge; iparam: closed, bulged.
fn lwpolyline(p: &[DVec3], fp: &[f64], ip: &[f64]) -> LwPolyline {
    // iparam 0 is DXF 70 whole: only bit 1 means closed
    let closed = at(ip, 0) as i32 & 1 != 0;
    let mut vertices: Vec<LwVertex> = p.iter().enumerate().map(|(n, q)| LwVertex { at: q.truncate(), bulge: at(fp, n), ..Default::default() }).collect();
    // Gambas repeats the first point at the end of a closed one, and of any with flags (it took 128 for closed)
    if at(ip, 0) != 0.0 && vertices.len() > 1 && vertices.last().unwrap().at == vertices[0].at {
        vertices.pop();
    }
    LwPolyline { vertices, closed, elevation: p.first().map_or(0.0, |q| q.z), constant_width: 0.0 }
}

/// VERTEX: fparam start width, end width, bulge, flags, curve direction (degrees), the faces' 4 indexes.
fn vertex(c: &Value) -> PolyVertex {
    let p = xyz(&floats(c, "pts"));
    let fp = floats(c, "fparam");
    PolyVertex {
        at: p.first().copied().unwrap_or(DVec3::ZERO),
        start_width: at(&fp, 0),
        end_width: at(&fp, 1),
        bulge: at(&fp, 2),
        flags: at(&fp, 3) as i32,
        curve_direction: at(&fp, 4).to_radians(),
        face: [at(&fp, 5) as i32, at(&fp, 6) as i32, at(&fp, 7) as i32, at(&fp, 8) as i32],
    }
}

/// Gambas' `SPline` object; points as x, y, z (or x, y when `Dims` is 2). `Periodic` holds DXF 70 whole.
fn spline(c: &Value) -> Option<Spline> {
    let dims = if i(c, "Dims") == 2 { 2 } else { 3 };
    let pts = |key: &str| -> Vec<DVec3> {
        let a = floats(c, key);
        a.chunks(dims).map(|q| DVec3::new(at(q, 0), at(q, 1), if dims == 3 { at(q, 2) } else { 0.0 })).collect()
    };
    let control_points = pts("ControlPoints");
    if control_points.is_empty() {
        return None;
    }
    let tangent = |key: &str| pts(key).first().copied();
    // one weight per control point or none: Gambas' hatch reader took the next edges' bulges as weights
    let mut weights = floats(c, "Weigths");
    if weights.len() != control_points.len() {
        weights.clear();
    }
    Some(Spline {
        degree: i(c, "Degree"),
        flags: i(c, "Periodic"),
        knots: floats(c, "KnotValues"),
        knot_tolerance: f(c, "KnotTolerance"),
        control_points,
        control_tolerance: f(c, "ControlTolerance"),
        weights,
        fit_points: pts("FitPoints"),
        fit_tolerance: f(c, "FitTolerance"),
        start_tangent: tangent("TangentInitial"),
        end_tangent: tangent("TangentFinal"),
    })
}

/// A hatch edge as Gambas keeps it: an entity. ARC fparam radius, start, end (as the DXF had them) and iparam 1
/// when clockwise; ELLIPSE center and absolute axis end, fparam ratio, start, end; LWPOLYLINE as above.
fn hatch_edge(c: &Value) -> Option<HatchEdge> {
    let p = xyz(&floats(c, "pts"));
    let fp = floats(c, "fparam");
    let ip = floats(c, "iparam");
    let pt = |n: usize| p.get(n).copied().unwrap_or(DVec3::ZERO).truncate();
    Some(match s(c, "entity").as_str() {
        "LINE" => HatchEdge::Line { start: pt(0), end: pt(1) },
        "ARC" => HatchEdge::Arc {
            center: pt(0),
            radius: at(&fp, 0),
            start_angle: at(&fp, 1).to_radians(),
            end_angle: at(&fp, 2).to_radians(),
            ccw: at(&ip, 0) == 0.0,
        },
        "ELLIPSE" => HatchEdge::Ellipse {
            center: pt(0),
            major_axis: pt(1) - pt(0),
            ratio: at(&fp, 0),
            start_angle: at(&fp, 1),
            end_angle: at(&fp, 2),
            ccw: true,
        },
        "SPLINE" => HatchEdge::Spline(spline(c.get("spline")?)?),
        "LWPOLYLINE" => {
            let l = lwpolyline(&p, &fp, &ip);
            HatchEdge::Polyline { vertices: l.vertices, closed: l.closed }
        }
        _ => return None,
    })
}

/// `cadDxfText` slots: fparam height, angle (degrees), generation flags, horizontal and vertical justification,
/// width factor, oblique (degrees), flags; sparam text, style, tag, prompt; pts the point and the alignment one.
fn attribute(p: &[DVec3], fp: &[f64], sp: &[String]) -> Attribute {
    let st = |n: usize| sp.get(n).cloned().unwrap_or_default();
    Attribute {
        at: p.first().copied().unwrap_or(DVec3::ZERO),
        align_at: p.get(1).copied(),
        text: st(0),
        style: if st(1).is_empty() { "standard".into() } else { st(1) },
        height: at(fp, 0),
        rotation: at(fp, 1).to_radians(),
        generation_flags: at(fp, 2) as i32,
        h_justify: at(fp, 3) as i32,
        v_justify: at(fp, 4) as i32,
        width_factor: if at(fp, 5) > 0.0 { at(fp, 5) } else { 1.0 },
        oblique: at(fp, 6).to_radians(),
        flags: at(fp, 7) as i32,
        tag: st(2),
        prompt: st(3),
    }
}

/// MTEXT: two points and a mode (0 box: P0 is the box's left, P1 its right end; 1 free: P0; 5 fit: from P0 to
/// P1), the text with its codes, height, angle (radians), attachment. Old files kept them in fparam / sparam.
fn mtext(c: &Value, p: &[DVec3], fp: &[f64], sp: &[String]) -> MText {
    let mut t = RichText::new();
    let (text, mode);
    if c.get("text").is_some() {
        t.style = s(c, "textstyle");
        t.height = f(c, "height");
        t.rotation = f(c, "angle");
        t.set_attachment(i(c, "attach"));
        t.draw_direction = i(c, "direction");
        t.background_fill = i(c, "backfill");
        t.background_color = i(c, "backcolor");
        mode = i(c, "mode");
        text = s(c, "text");
    } else {
        t.style = sp.get(1).cloned().unwrap_or_default();
        t.height = at(fp, 0);
        t.rotation = at(fp, 1);
        mode = at(fp, 3) as i32;
        t.set_attachment(at(fp, 8) as i32);
        text = sp.first().cloned().unwrap_or_default();
    }
    if t.height <= 0.0 {
        t.height = 1.0;
    }
    t.load(&text, false);
    let p0 = p.first().copied().unwrap_or(DVec3::ZERO);
    let p1 = p.get(1).copied().unwrap_or(p0);
    let mut at_point = p0;
    match mode {
        0 => {
            t.frame = TextFrame::Box { width: p0.truncate().distance(p1.truncate()) };
            at_point = p0 + (p1 - p0) * t.attach_col as f64 / 2.0;
            at_point.z = p0.z;
        }
        5 => t.frame = TextFrame::Fit { end: p1 },
        _ => {}
    }
    MText { at: at_point, content: t }
}

/// GambasCAD's own TEXT becomes an MTEXT (`cadText.ToMText`): its lines as paragraphs, width factor and oblique
/// in every run, the font around all of it. fparam height, angle, thickness, width factor, oblique (radians),
/// horizontal and vertical justification; sparam text, font ("Family,Bold,Italic").
fn text_to_mtext(p: &[DVec3], fp: &[f64], sp: &[String]) -> MText {
    let mut t = RichText::new();
    t.height = if at(fp, 0) > 0.0 { at(fp, 0) } else { 1.0 };
    t.rotation = at(fp, 1);
    let col = (at(fp, 5) as i32).clamp(0, 2);
    let row = match at(fp, 6) as i32 {
        3 => 0,
        2 => 1,
        _ => 2,
    };
    t.set_attachment(row * 3 + col + 1);
    let text = sp.first().cloned().unwrap_or_default();
    let escaped: String = text.replace('\\', "\u{1}").replace('{', "\\{").replace('}', "\\}").replace('\u{1}', "\\\\").replace("\\\\P", "\\P").replace('\n', "\\P");
    t.load(&escaped, false);
    let width = at(fp, 3);
    t.scale_chars(if width > 0.0 { width } else { 1.0 }, at(fp, 4));
    let font = sp.get(1).cloned().unwrap_or_default();
    let mut parts = font.split(',').map(str::trim);
    let family = parts.next().unwrap_or("").to_string();
    let (bold, italic) = parts.fold((false, false), |(b, i), x| (b || x.eq_ignore_ascii_case("bold"), i || x.eq_ignore_ascii_case("italic")));
    for r in t.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
        r.format.font = family.clone();
        r.format.bold = bold;
        r.format.italic = italic;
    }
    MText { at: p.first().copied().unwrap_or(DVec3::ZERO), content: t }
}

/// Gambas' `MLeader`; pts: the text's point, then each leader line's points with its branch's connection at the
/// end (`LeaderCounts` per line, `LineBranch` its branch; dogleg per branch).
fn multileader(m: &Value, p: &[DVec3]) -> Option<MultiLeader> {
    let counts = floats(m, "LeaderCounts");
    let line_branch = floats(m, "LineBranch");
    let (dx, dy, dl) = (floats(m, "DoglegX"), floats(m, "DoglegY"), floats(m, "DoglegLengths"));
    let mut branches: Vec<LeaderBranch> = (0..dx.len())
        .map(|n| LeaderBranch { connection: DVec3::ZERO, dogleg_direction: DVec2::new(at(&dx, n), at(&dy, n)), dogleg_length: at(&dl, n), lines: Vec::new() })
        .collect();
    let mut next = 1;
    for (n, count) in counts.iter().enumerate() {
        let count = *count as usize;
        let pts = p.get(next..next + count)?;
        next += count;
        let br = branches.get_mut(at(&line_branch, n) as usize)?;
        let (conn, line) = pts.split_last()?;
        br.connection = *conn;
        if !line.is_empty() {
            br.lines.push(line.to_vec());
        }
    }
    if branches.is_empty() {
        return None;
    }
    let dir = DVec2::new(f(m, "TextDirX"), f(m, "TextDirY"));
    Some(MultiLeader {
        style: s(m, "StyleName"),
        text_at: p.first().copied().unwrap_or(DVec3::ZERO),
        text: s(m, "Text"),
        text_height: f(m, "TextHeight"),
        text_attachment: i(m, "TextAttach"),
        text_direction: if dir == DVec2::ZERO { DVec2::X } else { dir },
        arrow_size: f(m, "ArrowSize"),
        landing_gap: f(m, "LandingGap"),
        dogleg_length: f(m, "DoglegLength"),
        scale: f(m, "Scale"),
        has_dogleg: b(m, "HasDogleg"),
        has_landing: b(m, "HasLanding"),
        leader_type: i(m, "LeaderType"),
        branches,
    })
}

/// Entities of GambasCAD's JSON (`JsonToEntity`), as the clipboard brings them, read for `drw` (its layers,
/// line types and styles): one that names a layer `drw` hasn't comes with an empty layer, for the caller to put
/// on the current one. Handles are new; the blocks of dimensions that bring theirs come apart.
pub fn read_entities(drw: &Drawing, list: &[Value]) -> (Vec<Entity>, Vec<Block>) {
    let mut base = Drawing::new();
    base.layers = drw.layers.clone();
    base.line_types = drw.line_types.clone();
    base.dim_styles = drw.dim_styles.clone();
    base.text_styles = drw.text_styles.clone();
    base.settings = drw.settings.clone();
    let mut rd = Reader { drw: base, warnings: Vec::new(), skipped: HashMap::new() };
    let mut out = Vec::new();
    for v in list {
        let Some(mut e) = rd.entity(v) else { continue };
        if !drw.layers.contains_key(&s(v, "layer")) {
            e.layer.clear();
        }
        out.push(e);
    }
    let blocks = rd.drw.blocks.into_values().filter(|b| !drw.blocks.contains_key(&b.name)).collect();
    (out, blocks)
}
