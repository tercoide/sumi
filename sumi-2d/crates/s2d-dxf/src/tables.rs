//! La sección TABLES (`Load3Tables`, `ReadLTypes`, `ReadLayers`, `ReadStyles`).
//!
//! Los nombres se guardan como los guarda Gambas: los tipos de línea en mayúsculas, los estilos de texto en
//! minúsculas, las capas y estilos de cota como vienen.

use std::collections::HashMap;

use s2d_core::tables::{DimStyle, Layer, LineType, LineTypeShape, TextStyle};
use s2d_core::{lineweights, Drawing, Handle};

use crate::tags::{self, records, Record, Tag};

/// Las tablas que el programa no usa: se guardan crudas y se escriben de vuelta.
const RAW_TABLES: [&str; 4] = ["VPORT", "VIEW", "UCS", "APPID"];

/// Llena las tablas del dibujo; devuelve las entradas BLOCK_RECORD, que los bloques necesitan.
pub fn read<'a>(section: &'a [Tag], drw: &mut Drawing) -> Vec<Record<'a>> {
    let mut tables = group(section);
    let empty = Vec::new();
    let table = |name: &str| tables.get(name).unwrap_or(&empty);

    read_line_types(table("LTYPE"), drw);
    read_layers(table("LAYER"), drw);
    read_text_styles(tables.get("STYLE"), drw);
    read_dim_styles(table("DIMSTYLE"), table("BLOCK_RECORD"), table("STYLE"), drw);

    for name in RAW_TABLES {
        if let Some(recs) = tables.get(name) {
            let raw = recs.iter().map(|r| r.tags.iter().map(|t| (t.code, t.value.clone())).collect()).collect();
            drw.raw_tables.push((name.to_string(), raw));
        }
    }
    tables.remove("BLOCK_RECORD").unwrap_or_default()
}

/// Las entradas de cada tabla por el nombre de la tabla.
fn group(section: &[Tag]) -> HashMap<String, Vec<Record<'_>>> {
    let mut out: HashMap<String, Vec<Record>> = HashMap::new();
    let mut current: Option<String> = None;
    for r in records(section) {
        match r.kind {
            "TABLE" => {
                let name = r.str(2).trim().to_string();
                out.entry(name.clone()).or_default();
                current = Some(name);
            }
            "ENDTAB" => current = None,
            _ => {
                if let Some(name) = &current {
                    out.get_mut(name).unwrap().push(r);
                }
            }
        }
    }
    out
}

// El handle (hexadecimal) de un registro en un código.
fn handle(r: &Record, code: i32) -> Handle {
    Handle(tags::handle(r.str(code)))
}

// Tipos de línea: nombre, descripción y trazos (49), cada uno con su forma o texto si lo tiene.
fn read_line_types(recs: &[Record], drw: &mut Drawing) {
    for r in recs {
        let mut lt = LineType {
            handle: handle(r, 5),
            name: r.str(2).to_uppercase(),
            description: r.str(3).to_string(),
            flags: r.i32(70),
            dashes: Vec::new(),
            shapes: Vec::new(),
        };
        // cada trazo (49) va seguido de los códigos de su forma o texto, si tiene
        for t in r.tags {
            match t.code {
                49 => {
                    lt.dashes.push(t.f64());
                    lt.shapes.push(None);
                }
                74 if t.i32() != 0 => {
                    if let Some(last) = lt.shapes.last_mut() {
                        *last = Some(LineTypeShape {
                            kind: t.i32(),
                            shape_number: 0,
                            style: Handle(0),
                            text: String::new(),
                            scale: 1.0,
                            rotation: 0.0,
                            offset_x: 0.0,
                            offset_y: 0.0,
                        });
                    }
                }
                75 | 340 | 46 | 50 | 44 | 45 | 9 => {
                    if let Some(Some(s)) = lt.shapes.last_mut() {
                        match t.code {
                            75 => s.shape_number = t.i32(),
                            340 => s.style = Handle(tags::handle(&t.value)),
                            46 => s.scale = t.f64(),
                            50 => s.rotation = t.f64().to_radians(),
                            44 => s.offset_x = t.f64(),
                            45 => s.offset_y = t.f64(),
                            _ => s.text = t.value.clone(),
                        }
                    }
                }
                _ => {}
            }
        }
        drw.line_types.insert(lt.name.clone(), lt);
    }
    // un dibujo sin tipos de línea recibe CONTINUOUS
    if drw.line_types.is_empty() {
        let h = drw.new_handle();
        drw.line_types.insert(
            "CONTINUOUS".into(),
            LineType { handle: h, name: "CONTINUOUS".into(), description: String::new(), flags: 0, dashes: vec![], shapes: vec![] },
        );
    }
}

// Capas: color (negativo = apagada), tipo de línea, ancho, bloqueada (flag 4 del 70).
fn read_layers(recs: &[Record], drw: &mut Drawing) {
    let first_line_type = drw.line_types.keys().next().cloned().unwrap_or_default();
    for r in recs {
        let color = r.i32(62);
        let line_type = r.str(6).to_uppercase();
        let mut layer = Layer {
            handle: handle(r, 5),
            name: r.str(2).to_string(),
            // un color negativo significa apagada
            visible: color >= 0,
            color: color.abs(),
            line_type: if drw.line_types.contains_key(&line_type) { line_type } else { first_line_type.clone() },
            line_width: if r.has(370) { lineweights::snap(r.i32(370)) } else { lineweights::BY_DEFAULT },
            frozen: false,
            locked: r.i32(70) & 4 != 0,
            printable: true,
        };
        // 0 (PorBloque) y 256 (PorCapa) no son colores de una capa
        if !(1..=255).contains(&layer.color) {
            layer.color = 7;
        }
        if layer.handle.0 == 0 {
            layer.handle = drw.new_handle();
        }
        drw.layers.insert(layer.name.clone(), layer);
    }
    // un dibujo sin capas recibe la capa 0
    if drw.layers.is_empty() {
        let h = drw.new_handle();
        drw.layers.insert(
            "0".into(),
            Layer {
                handle: h,
                name: "0".into(),
                color: 7,
                line_type: first_line_type,
                line_width: lineweights::BY_DEFAULT,
                visible: true,
                frozen: false,
                locked: false,
                printable: true,
            },
        );
    }
}

// Arma un estilo de texto con sus valores por omisión.
fn text_style(name: &str, font_file: &str, fixed_height: f64, handle: Handle) -> TextStyle {
    TextStyle {
        handle,
        name: name.to_string(),
        font_file: font_file.to_string(),
        big_font: String::new(),
        font_name: String::new(),
        fixed_height,
        last_height: 0.0,
        width_factor: 1.0,
        oblique: 0.0,
        flags: 0,
        generation: 0,
        bold: false,
        italic: false,
    }
}

/// Sólo se leen el nombre, el archivo de fuente y la altura fija, como hace Gambas.
fn read_text_styles(recs: Option<&Vec<Record>>, drw: &mut Drawing) {
    let Some(recs) = recs else {
        // ninguna tabla STYLE: el estilo estándar de Gambas
        let mut ts = text_style("standard", "romans", 0.10, Handle(0x50));
        ts.font_name = "romans".into();
        drw.text_styles.insert(ts.name.clone(), ts);
        return;
    };
    for r in recs {
        let name = r.str(2).to_lowercase();
        let font_file = r.str(3).to_lowercase();
        let key = if !name.is_empty() {
            name.clone()
        } else if !font_file.is_empty() {
            file_stem(&font_file).to_string()
        } else {
            continue;
        };
        let mut h = handle(r, 5);
        if h.0 == 0 {
            h = drw.new_handle();
        }
        drw.text_styles.insert(key, text_style(&name, &font_file, r.f64(40), h));
    }
}

// El nombre de un archivo sin carpeta ni extensión.
fn file_stem(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

// Estilos de cota: cada variable por su código de grupo; las flechas y el estilo de texto vienen como handles.
fn read_dim_styles(recs: &[Record], block_records: &[Record], styles: &[Record], drw: &mut Drawing) {
    // las flechas vienen como handles de BLOCK_RECORD, el estilo de texto como el handle de un STYLE
    let block_name = |h: &str| block_records.iter().find(|b| tags::handle(b.str(5)) == tags::handle(h)).map(|b| b.str(2).to_string());
    for r in recs {
        if !r.has(2) {
            continue;
        }
        let mut ds = DimStyle::default();
        ds.set_dxf_defaults();
        ds.name = r.str(2).to_string();
        ds.flags = r.i32(70);
        ds.handle = if r.has(105) { handle(r, 105) } else { drw.new_handle() };
        // un código repetido no es del estilo: sólo cuenta el primero de cada uno
        let mut seen = Vec::new();
        for t in r.tags {
            let var = DimStyle::var_for_code(t.code);
            if var.is_empty() || seen.contains(&t.code) {
                continue;
            }
            seen.push(t.code);
            let value = if var.starts_with("dimblk") { DimStyle::normalize_marker(&t.value) } else { t.value.clone() };
            ds.set_text(var, &value);
        }
        if let Some(name) = r.get(342).and_then(block_name) {
            ds.dimblk = DimStyle::normalize_marker(&name);
        }
        if let Some(name) = r.get(343).and_then(block_name) {
            ds.dimblk1 = DimStyle::normalize_marker(&name);
        }
        if let Some(name) = r.get(344).and_then(block_name) {
            ds.dimblk2 = DimStyle::normalize_marker(&name);
        }
        // ni un handle ni el nombre viejo (5): la flecha del encabezado
        if !r.has(342) && !r.has(5) {
            ds.dimblk = DimStyle::normalize_marker(&format!("_{}", drw.settings.dim_arrow));
        }
        if ds.dimblk == "_" {
            ds.dimblk.clear();
        }
        ds.dimtxsty = "standard".into();
        if let Some(h) = r.get(340) {
            if let Some(s) = styles.iter().find(|s| tags::handle(s.str(5)) == tags::handle(h)) {
                ds.dimtxsty = s.str(2).to_lowercase();
            }
        }
        drw.dim_styles.insert(ds.name.clone(), ds);
    }
    // un dibujo sin estilos de cota recibe "standard"
    if drw.dim_styles.is_empty() {
        let ds = DimStyle { name: "standard".into(), handle: Handle(0x40), ..Default::default() };
        drw.dim_styles.insert(ds.name.clone(), ds);
    }
}
