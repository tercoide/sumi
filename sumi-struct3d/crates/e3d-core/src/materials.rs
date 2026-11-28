//! Material library: `materiales.estru3d-lib` (gb.settings INI format) and the
//! lookup rules of `e3d.mats_load2`, `GetMaterialByName`, `GetMaterialByHandle`.
//!
//! Values in the library are in kilo/cm2 (E, G, F) and kilo/m3 (D). They are
//! stored here *unconverted*; apply [`crate::units::UnitFactors`] to get user
//! units, as Gambas does in `mats_load2`.

use std::path::Path;

/// `ClsMaterial`
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// "0".."20"
    pub handle: String,
    /// `nombre` – spaces replaced by '_' (Gambas does this on load).
    pub name: String,
    /// `e` elastic modulus (kilo/cm2)
    pub e: f64,
    /// `g` shear modulus (kilo/cm2)
    pub g: f64,
    /// `fluencia` yield stress (kilo/cm2)
    pub yield_stress: f64,
    /// `densidad` (kilo/m3)
    pub density: f64,
}

/// The 21 materials Gambas keeps in `e3d.material` (0 = "Unitario" + 1..=20).
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialLibrary {
    pub materials: Vec<Material>,
}

/// Number of library slots read by `mats_load2`.
pub const LIBRARY_SLOTS: usize = 20;

impl MaterialLibrary {
    /// Parse the INI text exactly like gb.settings + `mats_load2`.
    pub fn parse(text: &str) -> MaterialLibrary {
        let ini = parse_settings(text);
        let get = |slot: &str, key: &str, default: &str| -> String {
            ini.iter()
                .find(|(s, k, _)| s == slot && k == key)
                .map(|(_, _, v)| v.clone())
                .unwrap_or_else(|| default.to_string())
        };
        let num = |s: String| crate::ce5::parse_float(&s);

        // Gambas `material` is a Collection keyed by name. Collection.Add with an
        // existing key REPLACES the value in place (gbx_c_collection.c ->
        // HASH_TABLE_insert). So duplicated names collapse: with the shipped
        // library "Unitario" (slots 0 and 4) keeps position 0 but holds slot 4,
        // and the 16 "<unnamed>" slots collapse into one entry holding slot 20.
        let mut materials: Vec<Material> = Vec::new();
        let mut add = |m: Material| match materials.iter_mut().find(|x| x.name == m.name) {
            Some(existing) => *existing = m,
            None => materials.push(m),
        };
        add(Material { handle: "0".into(), name: "Unitario".into(), e: 1.0, g: 1.0, yield_stress: 1.0, density: 1.0 });
        for a in 1..=LIBRARY_SLOTS {
            let slot = format!("Material{a}");
            add(Material {
                handle: a.to_string(),
                name: get(&slot, "Name", "<unnamed>").replace(' ', "_"),
                e: num(get(&slot, "E", "1")),
                g: num(get(&slot, "G", "1")),
                yield_stress: num(get(&slot, "F", "1")),
                density: num(get(&slot, "D", "1")),
            });
        }
        MaterialLibrary { materials }
    }

    pub fn load(path: &Path) -> std::io::Result<MaterialLibrary> {
        Ok(Self::parse(&std::fs::read_to_string(path)?))
    }

    /// Library shipped in `data/` (a copy of estru3D's `Librerias/`) (embedded copy, used when no file is given).
    pub fn builtin() -> MaterialLibrary {
        Self::parse(include_str!("../../../data/materiales.estru3d-lib"))
    }

    /// Gambas `material.Exist(name)`: the collection is keyed by name.
    pub fn has_exact(&self, name: &str) -> bool {
        self.materials.iter().any(|m| m.name == name)
    }

    /// Resolution used for bars and walls (and v5 slabs) in `cargar5`/`cargar6`:
    /// by name if it exists, otherwise by handle (`GetMaterialByHandle`),
    /// otherwise the first material.
    pub fn resolve(&self, reference: &str) -> &Material {
        self.materials
            .iter()
            .find(|m| m.name == reference)
            .or_else(|| self.materials.iter().find(|m| m.handle == reference))
            .unwrap_or(&self.materials[0])
    }

    /// `GetMaterialByName` alone (used for v6 slabs): by name, else first.
    pub fn by_name_or_first(&self, name: &str) -> &Material {
        self.materials.iter().find(|m| m.name == name).unwrap_or(&self.materials[0])
    }
}

/// Minimal gb.settings reader: returns (slot, key, value) triples.
/// Comments start with '#', ';' or '\''. Lines outside a slot are ignored.
/// Quoted values are unquoted; anything else is kept as the trimmed text.
fn parse_settings(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut slot: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(['#', ';', '\'']) {
            continue;
        }
        if line.starts_with('[') {
            slot = line.strip_suffix(']').map(|s| s[1..].to_string());
            continue;
        }
        let Some(slot) = &slot else { continue };
        let Some(pos) = line.find('=') else { continue };
        let key = line[..pos].trim().to_string();
        let mut val = line[pos + 1..].trim().to_string();
        if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
            val = val[1..val.len() - 1].replace("\\\"", "\"");
        }
        out.push((slot.clone(), key, val));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_library() {
        let lib = MaterialLibrary::builtin();
        let names: Vec<_> = lib.materials.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Unitario", "Acero_ADN420", "Hormigon_H21", "Hard_Wood", "<unnamed>"]);
        assert_eq!(lib.materials[0].handle, "4"); // slot 4 replaced slot 0
        assert_eq!(lib.materials[1].e, 2_100_000.0);
        assert_eq!(lib.materials[4].handle, "20");
        assert_eq!(lib.materials[4].e, 1.0);
    }

    #[test]
    fn resolve_rules() {
        let lib = MaterialLibrary::builtin();
        assert_eq!(lib.resolve("Hard_Wood").handle, "3");
        assert_eq!(lib.resolve("3").name, "Hard_Wood"); // v5 files use handles
        assert_eq!(lib.resolve("0").name, "Unitario"); // handle 0 gone -> first
        assert_eq!(lib.resolve("7").name, "Unitario"); // collapsed slot -> first
        assert_eq!(lib.resolve("nonexistent").name, "Unitario");
    }
}
