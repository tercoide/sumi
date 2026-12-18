//! Las hojas de papel que crea y cambia el diálogo de hoja (el `fSheet` de Gambas): una hoja nueva con su tamaño
//! de papel, y el nombre y tamaño de papel de una hoja cambiados.

use glam::DVec2;

use crate::{Block, Drawing, EntityKind, Sheet};

/// Los ajustes de trazado (códigos AcDbPlotSettings del LAYOUT) que tiene una hoja cuando su archivo no dio
/// ninguno: A3, `w` × `h` mm.
pub fn default_plot_settings(w: f64, h: f64, model: bool) -> crate::RawRecord {
    let mut rec: crate::RawRecord = [(1, ""), (2, ""), (4, "A3"), (6, ""), (40, "7.5"), (41, "20"), (42, "7.5"), (43, "20")].iter().map(|(c, v)| (*c, v.to_string())).collect();
    rec.push((44, w.to_string()));
    rec.push((45, h.to_string()));
    let rest = [(46, "0"), (47, "0"), (48, "0"), (49, "0"), (140, "0"), (141, "0"), (142, "1"), (143, "1"), (70, if model { "1024" } else { "0" }), (72, "1"), (73, "0"), (74, "5"), (7, "monochrome.ctb"), (75, "16"), (147, "1"), (76, "0"), (77, "2"), (78, "300"), (148, "0"), (149, "0")];
    rec.extend(rest.iter().map(|(c, v)| (*c, v.to_string())));
    rec
}

/// El valor de un código en un registro ("" si no está).
pub fn code(rec: &crate::RawRecord, c: i32) -> &str {
    rec.iter().find(|(k, _)| *k == c).map_or("", |(_, v)| v.as_str())
}

/// Fija el valor de un código, agregándolo si no está.
pub fn set_code(rec: &mut crate::RawRecord, c: i32, value: String) {
    match rec.iter_mut().find(|(k, _)| *k == c) {
        Some(x) => x.1 = value,
        None => rec.push((c, value)),
    }
}

/// Si otra hoja (distinta de `except`) ya tiene este nombre, sin distinguir mayúsculas (`SheetNameUsed`).
pub fn name_used(drw: &Drawing, name: &str, except: Option<usize>) -> bool {
    drw.sheets.iter().enumerate().any(|(i, s)| Some(i) != except && s.name.eq_ignore_ascii_case(name))
}

/// Por qué un nombre no puede ser el de una hoja de papel, si no puede (`btnSave_Click`).
pub fn check_name(drw: &Drawing, name: &str, except: Option<usize>) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("The sheet needs a name".into());
    }
    if name_used(drw, name, except) || drw.blocks.contains_key(name) {
        return Err("There is already a sheet or a block with that name".into());
    }
    if name.to_ascii_lowercase().starts_with("model") {
        return Err("A paper sheet name can't start with Model".into());
    }
    Ok(())
}

/// El nombre que toma una hoja nueva: el escrito, o si está usado "Nombre (2)"..., o "HojaN" cuando no se
/// escribió ninguno (`btnCreate_Click`).
pub fn free_name(drw: &Drawing, written: &str) -> String {
    let written = written.trim();
    let count = drw.sheets.len();
    let mut name = if written.is_empty() { format!("Sheet{count}") } else { written.to_string() };
    let mut i = 1;
    // mientras el nombre choque con una hoja, un bloque o "Model", se prueba el siguiente
    while name_used(drw, &name, None) || drw.blocks.contains_key(&name) || name.to_ascii_lowercase().starts_with("model") {
        i += 1;
        name = if written.is_empty() { format!("Sheet{}", count + i - 1) } else { format!("{written} ({i})") };
    }
    name
}

/// Pone un tamaño de papel (mm) en los ajustes de trazado que vinieron del archivo, para que el DXF diga lo
/// mismo (44, 45; sin rotación, 73 = 0, como Gambas: ancho y alto son los de la hoja tal como se ve; el nombre
/// del papel en 4).
fn set_plot_paper(s: &mut Sheet, w: f64, h: f64, paper_name: &str) {
    if s.plot_settings.is_empty() {
        return;
    }
    for (code, value) in &mut s.plot_settings {
        match *code {
            4 if !paper_name.is_empty() => *value = paper_name.to_string(),
            44 => *value = w.to_string(),
            45 => *value = h.to_string(),
            73 => *value = "0".into(),
            _ => {}
        }
    }
}

/// Una hoja de papel nueva después de las otras, con un bloque vacío propio; da su índice.
pub fn new_sheet(drw: &mut Drawing, name: &str, w: f64, h: f64) -> usize {
    // el bloque se llama *Paper_Space0, 1, 2...: el primer nombre libre
    let mut n = 0;
    let block = loop {
        let b = format!("*Paper_Space{n}");
        if !drw.blocks.contains_key(&b) {
            break b;
        }
        n += 1;
    };
    // la hoja nueva va al final en el orden de las pestañas
    let tab_order = drw.sheets.iter().map(|s| s.tab_order).max().unwrap_or(0) + 1;
    let (bh, rec, layout) = (drw.new_handle(), drw.new_handle(), drw.new_handle());
    drw.blocks.insert(block.clone(), Block { handle: bh, record: rec, layout, name: block.clone(), layer: "0".into(), ..Default::default() });
    drw.sheets.push(Sheet {
        name: name.to_string(),
        handle: layout,
        is_model: false,
        block,
        tab_order,
        layout_flags: 1,
        paper_width: w,
        paper_height: h,
        limits: Some((DVec2::ZERO, DVec2::new(w, h))),
        plot_settings: Vec::new(),
    });
    drw.sheets.len() - 1
}

/// Cambia el nombre y el tamaño de papel de una hoja (`btnSave_Click`); su borde conserva su esquina y toma el
/// nuevo tamaño (en las unidades del papel: pulgadas cuando los ajustes de trazado lo dicen).
pub fn change_sheet(drw: &mut Drawing, index: usize, name: &str, w: f64, h: f64, paper_name: &str) -> Result<(), String> {
    // renombrar con otras mayúsculas a sí misma se permite; a otra hoja, no
    let name = name.trim();
    if !drw.sheets[index].name.eq_ignore_ascii_case(name) {
        check_name(drw, name, Some(index))?;
    } else if name.to_ascii_lowercase().starts_with("model") {
        return Err("A paper sheet name can't start with Model".into());
    }
    if !(w > 0.0 && h > 0.0) {
        return Err("The paper size is not valid".into());
    }
    let s = &mut drw.sheets[index];
    s.name = name.to_string();
    s.paper_width = w;
    s.paper_height = h;
    // ajustes de trazado 72: 0 pulgadas, 1 mm (el PlotUnits de Gambas)
    let inches = s.plot_settings.iter().any(|(c, v)| *c == 72 && v.trim() == "0");
    let k = if inches { 1.0 / 25.4 } else { 1.0 };
    if let Some((lo, _)) = s.limits {
        s.limits = Some((lo, lo + DVec2::new(w, h) * k));
    }
    set_plot_paper(s, w, h, paper_name);
    // el viewport propio del papel (id 1), cuando el archivo tiene uno, toma el borde nuevo
    let (lo, hi) = s.limits.unwrap_or((DVec2::ZERO, DVec2::new(w, h) * k));
    let block = s.block.clone();
    if let Some(b) = drw.blocks.get_mut(&block) {
        for e in b.entities.values_mut() {
            if let EntityKind::Viewport(v) = &mut e.kind {
                if v.id == 1 {
                    v.min = lo;
                    v.max = hi;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_named_and_resized() {
        let mut drw = Drawing::blank();
        assert_eq!(free_name(&drw, ""), "Sheet1");
        let i = new_sheet(&mut drw, "Plan", 420.0, 297.0);
        assert_eq!(drw.sheets[i].block, "*Paper_Space0");
        assert!(drw.blocks.contains_key("*Paper_Space0"));
        assert_eq!(free_name(&drw, "plan"), "plan (2)");
        assert!(check_name(&drw, "PLAN", None).is_err());
        assert!(check_name(&drw, "Model 2", None).is_err());
        assert!(check_name(&drw, " ", None).is_err());
        let name = free_name(&drw, "");
        let j = new_sheet(&mut drw, &name, 210.0, 297.0);
        assert_eq!(drw.sheets[j].block, "*Paper_Space1");
        assert!(drw.sheets[j].tab_order > drw.sheets[i].tab_order);

        // renombrar a sí misma con otras mayúsculas se permite, al nombre de otra hoja no
        change_sheet(&mut drw, i, "PLAN", 594.0, 420.0, "A2").unwrap();
        assert_eq!(drw.sheets[i].limits, Some((DVec2::ZERO, DVec2::new(594.0, 420.0))));
        assert!(change_sheet(&mut drw, j, "plan", 1.0, 1.0, "").is_err());
        assert!(change_sheet(&mut drw, j, "B", 0.0, 1.0, "").is_err());

        // los ajustes de trazado del archivo siguen al cambio
        drw.sheets[j].plot_settings = vec![(4, "A4".into()), (44, "210".into()), (45, "297".into()), (72, "1".into()), (73, "1".into())];
        change_sheet(&mut drw, j, "B", 297.0, 210.0, "A4").unwrap();
        assert_eq!(drw.sheets[j].plot_settings[1].1, "297");
        assert_eq!(drw.sheets[j].plot_settings[4].1, "0");
    }
}
