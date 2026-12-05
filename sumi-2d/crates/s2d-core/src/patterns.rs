//! Hatch patterns: GambasCAD's `.pat` files (`patterns`, from its resources), read as `gcd.ImportPAT` reads them,
//! and laid at a scale and an angle as `cadHatchBuilder.MakePattern` lays them.
//!
//! A `.pat` file: `;` comments, `*NAME, description` starts a pattern, then one line family a line:
//! `angle, base x, base y, offset x, offset y, dash, dash...` (the offset along and across the family's own
//! direction; dashes > 0 drawn, < 0 gaps, 0 dots).

use glam::DVec2;

use crate::entity::PatternLine;

/// The files bundled, each with one pattern or more.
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

/// A pattern as its file defines it (angles in degrees).
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub description: String,
    pub families: Vec<Family>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Family {
    pub angle: f64,
    pub base: DVec2,
    pub offset: DVec2,
    pub dashes: Vec<f64>,
}

/// Every bundled pattern, in the files' order (names as written).
pub fn all() -> Vec<Pattern> {
    FILES.iter().flat_map(|f| read(f)).collect()
}

/// The pattern of this name (any case).
pub fn find(name: &str) -> Option<Pattern> {
    all().into_iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

/// The patterns of a `.pat` text. A line that isn't numbers is skipped (Gambas stopped with an error).
pub fn read(text: &str) -> Vec<Pattern> {
    let mut out: Vec<Pattern> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(head) = line.strip_prefix('*') {
            let (name, description) = head.split_once(',').unwrap_or((head, ""));
            out.push(Pattern { name: name.trim().to_string(), description: description.trim().to_string(), families: Vec::new() });
            continue;
        }
        let Some(p) = out.last_mut() else { continue };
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
    /// The HATCH's pattern lines at `scale`, turned `angle` degrees (`MakePattern`): each family's angle grows by
    /// `angle`, its base point turns with the pattern, its offset (along and across the family) turns to the
    /// family's direction; lengths scale.
    pub fn lines(&self, scale: f64, angle: f64) -> Vec<PatternLine> {
        let turn = |v: DVec2, deg: f64| DVec2::from_angle(deg.to_radians()).rotate(v);
        self.families
            .iter()
            .map(|f| {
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
        // 45° turned 45 more, offset 0.1 across at scale 2: 0.2 across the 90° family, i.e. along -X
        let l = p.lines(2.0, 45.0);
        assert!((l[0].angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((l[0].offset - DVec2::new(-0.2, 0.0)).length() < 1e-12, "{:?}", l[0].offset);
    }
}
