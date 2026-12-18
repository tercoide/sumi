//! Las filas de la tabla de propiedades de una entidad y cómo la cambia un valor escrito allí (el `fProps` de Gambas
//! con `Cmd.DoSet`). Las comunes (capa, color, tipo de línea, ancho) son del panel; éstas son las que dependen del
//! género: puntos, centro, radio, ángulos, texto, altura, rotación, escalas, atributos.

use glam::{DVec2, DVec3};

use crate::blocks;
use crate::transform::{self, Similarity};
use crate::{Drawing, Entity, EntityKind};

/// Una fila: su clave (lo que se edita), lo que lee la gente, el valor como se muestra, y si se puede editar.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub key: String,
    pub label: String,
    pub value: String,
    pub editable: bool,
}

/// Un número como lo muestra la tabla: hasta 4 decimales, sin ceros al final.
pub fn number(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// Un punto como "x, y".
pub fn point(p: DVec2) -> String {
    format!("{}, {}", number(p.x), number(p.y))
}

/// Lee "x, y" (o "x y", "x;y"); se toma una coma decimal cuando las partes se separan de otro modo.
pub fn parse_point(s: &str) -> Result<DVec2, String> {
    let parts: Vec<&str> = if s.contains(';') { s.split(';').collect() } else if s.contains(',') && !s.contains(' ') && s.matches(',').count() == 1 { s.split(',').collect() } else if s.contains(',') { s.split(',').collect() } else { s.split_whitespace().collect() };
    let nums: Vec<f64> = parts.iter().filter(|p| !p.trim().is_empty()).map(|p| parse_number(p)).collect::<Result<_, _>>()?;
    match nums.as_slice() {
        [x, y] | [x, y, _] => Ok(DVec2::new(*x, *y)),
        _ => Err("Write the point as x, y".into()),
    }
}

/// Un número con punto o con coma.
pub fn parse_number(s: &str) -> Result<f64, String> {
    s.trim().replace(',', ".").parse::<f64>().map_err(|_| format!("{} is not a number", s.trim()))
}

// Arma una fila de la tabla.
fn row(key: &str, label: &str, value: String, editable: bool) -> Row {
    Row { key: key.into(), label: label.into(), value, editable }
}

/// Las filas de una entidad además de las comunes (`FillProperties`).
pub fn rows(drw: &Drawing, e: &Entity) -> Vec<Row> {
    let mut v = Vec::new();
    match &e.kind {
        EntityKind::Line(l) => {
            v.push(row("point 0", "Start point", point(l.start.truncate()), true));
            v.push(row("point 1", "End point", point(l.end.truncate()), true));
            v.push(row("length", "Length", number(l.start.distance(l.end)), false));
        }
        EntityKind::LwPolyline(p) => {
            // Gambas muestra todos los puntos en una fila; aquí una fila por vértice, los primeros 100
            for (i, vx) in p.vertices.iter().enumerate().take(100) {
                v.push(row(&format!("point {i}"), &format!("Point {}", i + 1), point(vx.at), true));
            }
            v.push(row("closed", "Closed", (if p.closed { "Yes" } else { "No" }).into(), false));
        }
        EntityKind::Point(p) => v.push(row("point 0", "Point", point(p.at.truncate()), true)),
        EntityKind::Circle(c) => {
            v.push(row("center", "Center", point(c.center.truncate()), true));
            v.push(row("radius", "Radius", number(c.radius), true));
        }
        EntityKind::Arc(a) => {
            v.push(row("center", "Center", point(a.center.truncate()), true));
            v.push(row("radius", "Radius", number(a.radius), true));
            v.push(row("start", "Start angle", number(a.start_angle.to_degrees()), true));
            v.push(row("end", "End angle", number(a.end_angle.to_degrees()), true));
        }
        EntityKind::Ellipse(el) => {
            v.push(row("center", "Center", point(el.center.truncate()), true));
            v.push(row("major", "Major axis", point(el.major_axis.truncate()), false));
            v.push(row("ratio", "Ratio", number(el.ratio), false));
        }
        EntityKind::MText(m) => {
            v.push(row("base point", "Base point", point(m.at.truncate()), true));
            let font = drw.text_styles.get(&m.content.style).map_or(String::new(), |s| s.font_name.clone());
            v.push(row("text", "Text", m.content.to_codes(&font), true));
            v.push(row("style", "Style", m.content.style.clone(), false));
            v.push(row("height", "Height", number(m.content.height), true));
            v.push(row("rotation", "Rotation", number(m.content.rotation.to_degrees()), true));
        }
        EntityKind::Insert(i) => {
            v.push(row("base point", "Base point", point(i.at.truncate()), true));
            v.push(row("block", "Block", i.block.clone(), false));
            v.push(row("scalex", "X scale", number(i.scale.x), true));
            v.push(row("scaley", "Y scale", number(i.scale.y), true));
            v.push(row("rotation", "Rotation", number(i.rotation.to_degrees()), true));
            for a in &i.attribs {
                if let EntityKind::Attrib(at) = &a.kind {
                    v.push(row(&format!("attrib {}", at.tag), &format!("Attribute {}", at.tag), at.text.clone(), true));
                }
            }
        }
        EntityKind::Dimension(d) => {
            v.push(row("style", "Style", d.style.clone(), false));
        }
        EntityKind::Spline(s) => v.push(row("points", "Control points", s.control_points.len().to_string(), false)),
        EntityKind::Polyline(p) => v.push(row("points", "Vertices", p.vertices.len().to_string(), false)),
        _ => {}
    }
    v
}

/// Gira una entidad `degrees` alrededor de `base` (`RotateAtBase`).
fn rotate_at(e: &mut Entity, base: DVec2, degrees: f64) {
    if degrees != 0.0 {
        transform::transform(e, &Similarity::rotation(base, degrees.to_radians()));
    }
}

/// Pone el valor escrito en la fila `key` dentro de `e`; las entidades sin esa fila no cambian (`DoSet`).
pub fn set(drw: &Drawing, e: &mut Entity, key: &str, value: &str) -> Result<(), String> {
    let num = || parse_number(value);
    let positive = |what: &str| -> Result<f64, String> {
        let x = parse_number(value)?;
        if x > 0.0 { Ok(x) } else { Err(format!("The {what} must be greater than 0")) }
    };
    // las filas "point N": un vértice o extremo
    if let Some(i) = key.strip_prefix("point ").and_then(|n| n.parse::<usize>().ok()) {
        let p = parse_point(value)?;
        match &mut e.kind {
            EntityKind::Line(l) if i == 0 => l.start = p.extend(l.start.z),
            EntityKind::Line(l) if i == 1 => l.end = p.extend(l.end.z),
            EntityKind::LwPolyline(pl) => {
                if let Some(v) = pl.vertices.get_mut(i) {
                    v.at = p;
                }
            }
            EntityKind::Point(pt) if i == 0 => pt.at = p.extend(pt.at.z),
            _ => {}
        }
        return Ok(());
    }
    if let Some(tag) = key.strip_prefix("attrib ") {
        // `SetAttribs`
        if let EntityKind::Insert(i) = &mut e.kind {
            for a in &mut i.attribs {
                if let EntityKind::Attrib(at) = &mut a.kind {
                    if at.tag == tag {
                        at.text = value.replace('\n', " ");
                    }
                }
            }
        }
        return Ok(());
    }
    match key {
        // el centro o el punto base mueven la entidad hasta ahí
        "center" | "base point" => {
            let p = parse_point(value)?;
            let from = match &e.kind {
                EntityKind::Circle(c) => c.center.truncate(),
                EntityKind::Arc(a) => a.center.truncate(),
                EntityKind::Ellipse(el) => el.center.truncate(),
                EntityKind::MText(m) => m.at.truncate(),
                EntityKind::Insert(i) => i.at.truncate(),
                _ => return Ok(()),
            };
            transform::transform(e, &Similarity::translation(p - from));
        }
        // el radio, los ángulos, el texto y la altura
        "radius" => {
            let r = positive("radius")?;
            match &mut e.kind {
                EntityKind::Circle(c) => c.radius = r,
                EntityKind::Arc(a) => a.radius = r,
                _ => {}
            }
        }
        "start" | "end" => {
            let deg = num()?;
            if let EntityKind::Arc(a) = &mut e.kind {
                if key == "start" {
                    a.start_angle = deg.to_radians();
                } else {
                    a.end_angle = deg.to_radians();
                }
            }
        }
        "text" => {
            if let EntityKind::MText(m) = &mut e.kind {
                m.content.load(value, false);
            }
        }
        "height" => {
            let h = positive("height")?;
            if let EntityKind::MText(m) = &mut e.kind {
                m.content.height = h;
            }
        }
        // la rotación se aplica como un giro alrededor del punto base, por la diferencia con la actual
        "rotation" => {
            let deg = num()?;
            match &e.kind {
                EntityKind::MText(m) => {
                    let (base, now) = (m.at.truncate(), m.content.rotation.to_degrees());
                    rotate_at(e, base, deg - now);
                }
                EntityKind::Insert(i) => {
                    let (base, now) = (i.at.truncate(), i.rotation.to_degrees());
                    rotate_at(e, base, deg - now);
                }
                _ => {}
            }
        }
        "scalex" | "scaley" => {
            let s = num()?;
            if s == 0.0 {
                return Err("The scale can't be 0".into());
            }
            if let EntityKind::Insert(i) = &e.kind {
                // en los ejes propios del bloque; sus ATTRIB van con él
                let base = drw.blocks.get(&i.block).map_or(DVec2::ZERO, |b| b.base.truncate());
                let old = blocks::insert_matrix(base, i.at.truncate(), i.scale.truncate(), i.rotation);
                let mut scale = i.scale;
                if key == "scalex" {
                    scale.x = s;
                } else {
                    scale.y = s;
                }
                let new = blocks::insert_matrix(base, i.at.truncate(), scale.truncate(), i.rotation);
                let t = Similarity { m: new * old.inverse() };
                if let EntityKind::Insert(i) = &mut e.kind {
                    i.scale = DVec3::new(scale.x, scale.y, scale.z);
                    for a in &mut i.attribs {
                        transform::transform(a, &t);
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Arc, Insert, Line};

    fn ent(kind: EntityKind) -> Entity {
        Entity {
            handle: crate::Handle(1),
            layer: "0".into(),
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
    fn numbers_and_points() {
        assert_eq!(number(2.50000), "2.5");
        assert_eq!(number(-0.00001), "0");
        assert_eq!(parse_point("1.5, 2").unwrap(), DVec2::new(1.5, 2.0));
        assert_eq!(parse_point("1,5; 2").unwrap(), DVec2::new(1.5, 2.0));
        assert_eq!(parse_point("3 4").unwrap(), DVec2::new(3.0, 4.0));
        assert!(parse_point("3").is_err());
    }

    #[test]
    fn lines_arcs_and_inserts() {
        let drw = Drawing::blank();
        let mut l = ent(EntityKind::Line(Line { start: DVec3::ZERO, end: DVec3::X }));
        assert_eq!(rows(&drw, &l)[1].value, "1, 0");
        set(&drw, &mut l, "point 1", "5, 6").unwrap();
        assert!(matches!(&l.kind, EntityKind::Line(x) if x.end == DVec3::new(5.0, 6.0, 0.0)));

        let mut a = ent(EntityKind::Arc(Arc { center: DVec3::ZERO, radius: 2.0, start_angle: 0.0, end_angle: 1.0 }));
        set(&drw, &mut a, "end", "90").unwrap();
        set(&drw, &mut a, "center", "10, 0").unwrap();
        assert!(set(&drw, &mut a, "radius", "0").is_err());
        assert!(set(&drw, &mut a, "radius", "x").is_err());
        let EntityKind::Arc(x) = &a.kind else { panic!() };
        assert!((x.end_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(x.center, DVec3::new(10.0, 0.0, 0.0));
        // lo que le falta a un arco lo deja como está
        set(&drw, &mut a, "height", "3").unwrap();

        let mut i = ent(EntityKind::Insert(blocks::new_insert("B", DVec2::new(1.0, 1.0), 1.0, 0.0, false)));
        set(&drw, &mut i, "rotation", "90").unwrap();
        set(&drw, &mut i, "scalex", "2").unwrap();
        let EntityKind::Insert(Insert { at, scale, rotation, .. }) = &i.kind else { panic!() };
        assert_eq!((*at, scale.x), (DVec3::new(1.0, 1.0, 0.0), 2.0));
        assert!((rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(rows(&drw, &i).iter().find(|r| r.key == "rotation").unwrap().value, "90");
    }
}
