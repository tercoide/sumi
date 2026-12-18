//! Anchos de línea (los `Lineweights` de Gambas): un solo significado en todas partes, el del código 370 de DXF:
//! centésimas de mm, sólo los valores estándar, o -1 PorCapa, -2 PorBloque, -3 Por defecto.

// Los valores especiales: no son un ancho sino una regla para encontrarlo.
pub const BY_LAYER: i32 = -1;
pub const BY_BLOCK: i32 = -2;
pub const BY_DEFAULT: i32 = -3;
/// Lo que significa "Por defecto" si los ajustes del programa no dicen otra cosa: 0.25 mm ($LWDEFAULT de AutoCAD)
pub const DEFAULT: i32 = 25;

// El ancho por defecto vigente: se puede cambiar en los ajustes, por eso vive en un atómico global.
static DEFAULT_WIDTH: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(DEFAULT);

/// Lo que significa "Por defecto" ahora (el `LwDefault` del programa), en centésimas de mm.
pub fn default_width() -> i32 {
    DEFAULT_WIDTH.load(std::sync::atomic::Ordering::Relaxed)
}

/// Fija lo que significa "Por defecto", en mm (0 a 2.11): el ancho estándar más cercano.
pub fn set_default_mm(mm: f64) {
    DEFAULT_WIDTH.store(snap((mm.clamp(0.0, 2.11) * 100.0).round() as i32), std::sync::atomic::Ordering::Relaxed);
}
/// Hasta este ancho (centésimas de mm) una línea es de un píxel en pantalla, como AutoCAD (el ThinMM de Gambas)
pub const THIN: i32 = 25;

/// Los valores estándar, en centésimas de mm.
pub const VALUES: [i32; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

/// El valor estándar más cercano; los especiales quedan como están. Todo ancho que viene de afuera pasa por
/// aquí.
pub fn snap(value: i32) -> i32 {
    if value == BY_LAYER || value == BY_BLOCK || value == BY_DEFAULT {
        return value;
    }
    if value < 0 {
        return BY_DEFAULT;
    }
    // las versiones viejas de GambasCAD escribían PorCapa como 1
    if value == 1 {
        return BY_LAYER;
    }
    // si dos valores están igual de cerca gana el primero, como en Gambas
    let mut best = VALUES[0];
    for v in VALUES {
        if (v - value).abs() < (best - value).abs() {
            best = v;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_as_gambas() {
        assert_eq!(snap(-1), BY_LAYER);
        assert_eq!(snap(-7), BY_DEFAULT);
        assert_eq!(snap(1), BY_LAYER);
        assert_eq!(snap(26), 25);
        assert_eq!(snap(14), 13);
        assert_eq!(snap(500), 211);
    }
}
