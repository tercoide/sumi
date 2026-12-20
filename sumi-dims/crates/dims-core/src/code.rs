//! Code sets: the rules of a country as data.
//!
//! Checked against the text of CIRSOC 301-2005 (steel: bolts, welds, edge distances, holes, φ factors) and CIRSOC 201-2005
//! (concrete: chapters 7 and 12), INTI's published PDFs; clause numbers are in the comments. Where the code differs from
//! ACI 318-05 / AISC 360-05 the code wins (development length, hooks, bolt stresses, weld φ...).

use serde::{Deserialize, Serialize};

/// Which set of formulas a code set uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    /// ACI 318-05 based concrete rules (CIRSOC 201-2005) and AISC LRFD based steel rules (CIRSOC 301/304/305).
    AciAisc,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoltGrade {
    pub name: String,
    /// Nominal tensile stress Fnt (MPa).
    pub fnt: f64,
    /// Nominal shear stress, threads in the shear plane (MPa).
    pub fnv_threads: f64,
    /// Nominal shear stress, threads out of the shear plane (MPa).
    pub fnv_clear: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeSet {
    pub id: String,
    pub country: String,
    pub name: String,
    /// The standards the rules come from, one per line of a report ("CIRSOC 201-2005 ...").
    #[serde(default)]
    pub normative: Vec<String>,
    pub family: Family,
    // ---- reinforced concrete
    /// Standard bar diameters (mm).
    pub bar_diameters: Vec<f64>,
    /// Smallest diameter used in beams and in stirrups (mm).
    pub beam_bar_min: f64,
    pub stirrup_diameters: Vec<f64>,
    /// Yield stress of the bars (MPa), ADN 420 in Argentina.
    pub fy: f64,
    /// Yield stress of the stirrups (MPa).
    pub fy_stirrup: f64,
    /// Clear cover to the stirrups (mm): Tabla 7.7.1 (c), beams and columns not exposed to weather or ground (exposure A1, A2); 30 or 35 mm to the air or the ground, +30 % / +50 % in aggressive classes. The main bars need db (20 to 40 mm) to their face.
    pub cover_beam: f64,
    /// Largest diameter of the small-bar column of Tabla 12.2.2 (mm): 16.
    pub small_bar_max: f64,
    /// Smallest clear distance between bars: the larger of this and the diameter (mm), 7.6.1.
    pub min_clear: f64,
    /// Lightweight factor λ.
    pub lambda: f64,
    // ---- steel
    pub bolts: Vec<BoltGrade>,
    /// Standard bolt diameters (mm).
    pub bolt_diameters: Vec<f64>,
    /// φ for bolts, bearing and plate rupture (J.3.2, J.3.10, J.4).
    pub phi_connection: f64,
    /// φ for fillet welds: Tabla J.2.5 prints 0,60 (AISC LRFD 1999 has 0,75).
    pub phi_weld: f64,
    /// φc of bearing on concrete, J.9: 0,60.
    pub phi_concrete: f64,
    /// Weld metal strength FEXX (MPa), E70 (not found in 301's text: CIRSOC 304's Tabla 3.1).
    pub fexx: f64,
    /// Minimum edge distance of a sheared edge by bolt diameter: (d, mm).
    pub edge_min: Vec<(f64, f64)>,
    /// Plate steel: yield and tensile stress (MPa), F-24 / ASTM A36 level.
    pub plate_fy: f64,
    pub plate_fu: f64,
}

impl CodeSet {
    /// Argentina: CIRSOC 201-2005 (concrete), CIRSOC 301-2005 (steel), 304-2007 (welds), 305 (bolts).
    pub fn argentina() -> CodeSet {
        CodeSet {
            id: "ar".into(),
            country: "Argentina".into(),
            name: "CIRSOC 201-2005 / 301-2005 / 304 / 305".into(),
            normative: vec![
                "CIRSOC 201-2005: Reglamento Argentino de Estructuras de Hormigón (reinforced concrete, after ACI 318-05)".into(),
                "CIRSOC 301-2005: Reglamento Argentino de Estructuras de Acero para Edificios (steel, after AISC LRFD)".into(),
                "CIRSOC 304-2007 / 305-2007: welded and bolted joints".into(),
            ],
            family: Family::AciAisc,
            bar_diameters: vec![6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 32.0, 40.0],
            beam_bar_min: 12.0,
            stirrup_diameters: vec![6.0, 8.0, 10.0, 12.0],
            fy: 420.0,
            fy_stirrup: 420.0,
            cover_beam: 20.0,
            small_bar_max: 16.0,
            min_clear: 25.0,
            lambda: 1.0,
            bolts: vec![
                // Tabla J.3.2 (static loads for A307): these are AISC LRFD 1999's values, not 360-05's
                BoltGrade { name: "A307".into(), fnt: 260.0, fnv_threads: 140.0, fnv_clear: 140.0 },
                BoltGrade { name: "A325".into(), fnt: 620.0, fnv_threads: 330.0, fnv_clear: 415.0 },
                BoltGrade { name: "A490".into(), fnt: 778.0, fnv_threads: 414.0, fnv_clear: 517.0 },
            ],
            bolt_diameters: vec![12.0, 16.0, 20.0, 22.0, 24.0, 27.0, 30.0],
            phi_connection: 0.75,
            phi_weld: 0.60,
            phi_concrete: 0.60,
            fexx: 480.0,
            edge_min: vec![(12.0, 22.0), (16.0, 28.0), (20.0, 34.0), (22.0, 38.0), (24.0, 42.0), (27.0, 48.0), (30.0, 52.0)],
            plate_fy: 235.0,
            plate_fu: 370.0,
        }
    }

    /// The built-in sets.
    pub fn builtin() -> Vec<CodeSet> {
        vec![CodeSet::argentina()]
    }

    pub fn by_id(id: &str) -> Option<CodeSet> {
        CodeSet::builtin().into_iter().find(|c| c.id.eq_ignore_ascii_case(id))
    }

    /// A code set from a JSON file (a user's own country or office standards).
    pub fn from_json(s: &str) -> Result<CodeSet, String> {
        serde_json::from_str(s).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// A grade by name; the ISO classes are the same row as their ASTM twins in Tabla J.3.2.
    pub fn bolt(&self, grade: &str) -> Option<&BoltGrade> {
        let g = match grade.to_uppercase().replace(' ', "").as_str() {
            "ISO4.6" => "A307".to_string(),
            "ISO8.8" | "A325M" => "A325".to_string(),
            "ISO10.9" | "A490M" => "A490".to_string(),
            other => other.to_string(),
        };
        self.bolts.iter().find(|b| b.name.eq_ignore_ascii_case(&g))
    }

    /// Standard hole diameter (Tabla J.3.3): d + 2 up to M22, d + 3 from M24.
    pub fn hole(&self, d: f64) -> f64 {
        if d <= 22.0 { d + 2.0 } else { d + 3.0 }
    }

    pub fn edge_distance(&self, d: f64) -> f64 {
        self.edge_min.iter().find(|(db, _)| *db >= d).map(|(_, e)| *e).unwrap_or(1.75 * d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let c = CodeSet::argentina();
        assert_eq!(CodeSet::from_json(&c.to_json()).unwrap(), c);
    }

    #[test]
    fn lookup() {
        assert!(CodeSet::by_id("AR").is_some());
        assert!(CodeSet::by_id("xx").is_none());
        assert_eq!(CodeSet::argentina().edge_distance(20.0), 34.0);
        let c = CodeSet::argentina();
        assert_eq!(c.bolt("iso 8.8").unwrap().name, "A325");
        assert_eq!((c.hole(20.0), c.hole(24.0)), (22.0, 27.0));
    }
}
