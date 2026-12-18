//! La sección HEADER: sólo las variables que usa GambasCAD (`DrawingSettings.SetFromDxf`); el resto se descarta.

use s2d_core::{lineweights, Settings};

use crate::tags::Tag;

// Recorre las variables ($NOMBRE) y aplica las conocidas a la configuración del dibujo.
pub fn read(tags: &[Tag], settings: &mut Settings) {
    let mut i = 0;
    while i < tags.len() {
        if tags[i].code != 9 {
            i += 1;
            continue;
        }
        let name = tags[i].value.trim_start_matches('$');
        // los valores hasta la próxima variable (un punto tiene varios)
        let mut end = i + 1;
        while end < tags.len() && tags[end].code != 9 && tags[end].code != 0 {
            end += 1;
        }
        if let Some(first) = tags.get(i + 1).filter(|_| end > i + 1) {
            set(settings, name, first);
        }
        i = end;
    }
}

// Fija una variable del encabezado en la configuración (se ignoran las que no usamos).
pub(crate) fn set(s: &mut Settings, name: &str, v: &Tag) {
    match name.to_ascii_uppercase().as_str() {
        "INSUNITS" => s.units = v.i32(),
        "MEASUREMENT" => s.metric = v.i32() != 0,
        "TEXTSIZE" => s.text_height = v.f64(),
        "LTSCALE" => s.line_type_scale = v.f64(),
        "LWDISPLAY" => s.show_line_widths = v.i32() != 0,
        "FILLETRAD" => s.fillet_radius = v.f64(),
        "CHAMFERA" => s.chamfer_distance1 = v.f64(),
        "CHAMFERB" => s.chamfer_distance2 = v.f64(),
        "CMLSTYLE" => s.mline_style = v.value.clone(),
        "CMLSCALE" => s.mline_scale = v.f64(),
        "CMLJUST" => s.mline_justification = v.i32(),
        "DIMBLK" => s.dim_arrow = v.value.clone(),
        "CLAYER" => s.current_layer = v.value.clone(),
        "CELTYPE" => s.current_line_type = v.value.clone(),
        "TEXTSTYLE" => s.current_text_style = v.value.clone(),
        "DIMSTYLE" => s.current_dim_style = v.value.clone(),
        "CECOLOR" => s.current_color = v.i32(),
        "CELWEIGHT" => s.current_line_width = lineweights::snap(v.i32()),
        "FINGERPRINTGUID" => s.guid = v.value.clone(),
        _ => {}
    }
}
