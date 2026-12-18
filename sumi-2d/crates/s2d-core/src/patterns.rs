//! Patrones de achurado: los archivos `.pat` de GambasCAD (`patterns`, de sus recursos), leídos como los lee
//! `gcd.ImportPAT` y puestos a una escala y un ángulo como los pone `cadHatchBuilder.MakePattern`.
//!
//! Un archivo `.pat`: comentarios con `;`, `*NOMBRE, descripción` empieza un patrón, y luego una familia de
//! líneas por renglón: `ángulo, base x, base y, desplazamiento x, desplazamiento y, trazo, trazo...` (el
//! desplazamiento a lo largo y a lo ancho de la dirección de la familia; trazos > 0 se dibujan, < 0 son
//! huecos, 0 son puntos).

use glam::DVec2;

use crate::entity::PatternLine;

/// Los archivos incluidos en el programa, cada uno con un patrón o más.
const FILES: &[&str] = &[
    include_str!("../patterns/Acoustic_Ceiling_Tile.pat"),
    include_str!("../patterns/Batt_Insulation_Fill.pat"),
    include_str!("../patterns/Chain_Link_Fence_Fill.pat"),
    include_str!("../patterns/Cross_Hatch_Fine.pat"),
    include_str!("../patterns/Firebrick_Refractory.pat"),
    include_str!("../patterns/Glass_Block_Grid.pat"),
    include_str!("../patterns/Parquet_Wood_Floor.pat"),
    include_str!("../patterns/Perforated_Metal_Sheet.pat"),
    include_str!("../patterns/Plywood_End_Grain.pat"),
    include_str!("../patterns/Rigid_Insulation_X.pat"),
    include_str!("../patterns/Sand_Fine_Grain.pat"),
    include_str!("../patterns/Stipple_Gradient.pat"),
    include_str!("../patterns/Terrazzo_Speckle.pat"),
    include_str!("../patterns/Wire_Mesh_Expanded.pat"),
];

/// Un patrón como lo define su archivo (ángulos en grados).
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub description: String,
    pub families: Vec<Family>,
}

/// Una familia de líneas paralelas del patrón: ángulo, punto base, desplazamiento entre líneas y los trazos.
#[derive(Debug, Clone, PartialEq)]
pub struct Family {
    pub angle: f64,
    pub base: DVec2,
    pub offset: DVec2,
    pub dashes: Vec<f64>,
}

/// Todos los patrones incluidos, en el orden de los archivos (los nombres como están escritos).
pub fn all() -> Vec<Pattern> {
    FILES.iter().flat_map(|f| read(f)).collect()
}

/// El patrón de este nombre (sin distinguir mayúsculas).
pub fn find(name: &str) -> Option<Pattern> {
    all().into_iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

/// Los patrones de un texto `.pat`. Un renglón que no es números se salta (Gambas paraba con un error).
pub fn read(text: &str) -> Vec<Pattern> {
    let mut out: Vec<Pattern> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // se saltan los renglones vacíos y los comentarios
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        // `*NOMBRE, descripción`: empieza un patrón nuevo
        if let Some(head) = line.strip_prefix('*') {
            let (name, description) = head.split_once(',').unwrap_or((head, ""));
            out.push(Pattern { name: name.trim().to_string(), description: description.trim().to_string(), families: Vec::new() });
            continue;
        }
        // los renglones de antes del primer `*` no pertenecen a ningún patrón
        let Some(p) = out.last_mut() else { continue };
        // una familia son al menos cinco números; el resto son los trazos
        let v: Option<Vec<f64>> = line.split(',').map(|x| x.trim().parse::<f64>().ok()).collect();
        match v {
            Some(v) if v.len() >= 5 => p.families.push(Family {
                angle: v[0],
                base: DVec2::new(v[1], v[2]),
                offset: DVec2::new(v[3], v[4]),
                dashes: v[5..].to_vec(),
            }),
            _ => {}
        }
    }
    out
}

impl Pattern {
    /// Las líneas del achurado a `scale`, giradas `angle` grados (`MakePattern`): el ángulo de cada familia crece
    /// en `angle`, su punto base gira con el patrón, su desplazamiento (a lo largo y a lo ancho de la familia)
    /// gira a la dirección de la familia; las longitudes se escalan.
    pub fn lines(&self, scale: f64, angle: f64) -> Vec<PatternLine> {
        let turn = |v: DVec2, deg: f64| DVec2::from_angle(deg.to_radians()).rotate(v);
        self.families
            .iter()
            .map(|f| {
                // el ángulo final de la familia: el suyo más el del achurado
                let a = f.angle + angle;
                PatternLine {
                    angle: a.to_radians(),
                    base: turn(f.base * scale, angle),
                    offset: turn(f.offset * scale, a),
                    dashes: f.dashes.iter().map(|d| d * scale).collect(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_patterns_read() {
        let all = all();
        assert_eq!(all.len(), 14);
        assert!(all.iter().all(|p| !p.families.is_empty()));
        let p = find("cross_hatch_fine").unwrap();
        assert_eq!(p.families.len(), 2);
        // 45° girado 45 más, desplazamiento 0.1 a lo ancho a escala 2: 0.2 a lo ancho de la familia de 90°, es decir
        // a lo largo de -X
        let l = p.lines(2.0, 45.0);
        assert!((l[0].angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((l[0].offset - DVec2::new(-0.2, 0.0)).length() < 1e-12, "{:?}", l[0].offset);
    }
}
