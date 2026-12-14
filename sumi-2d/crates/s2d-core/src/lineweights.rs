//! Line widths (Gambas' `Lineweights`): one meaning everywhere, DXF code 370's: hundredths of a mm, only the
//! standard values, or -1 ByLayer, -2 ByBlock, -3 Default.

pub const BY_LAYER: i32 = -1;
pub const BY_BLOCK: i32 = -2;
pub const BY_DEFAULT: i32 = -3;
/// What "Default" means unless the program's settings say another: 0.25 mm (AutoCAD's $LWDEFAULT)
pub const DEFAULT: i32 = 25;

static DEFAULT_WIDTH: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(DEFAULT);

/// What "Default" means now (the program's `LwDefault`), hundredths of a mm.
pub fn default_width() -> i32 {
    DEFAULT_WIDTH.load(std::sync::atomic::Ordering::Relaxed)
}

/// Sets what "Default" means, in mm (0 to 2.11): the nearest standard width.
pub fn set_default_mm(mm: f64) {
    DEFAULT_WIDTH.store(snap((mm.clamp(0.0, 2.11) * 100.0).round() as i32), std::sync::atomic::Ordering::Relaxed);
}
/// Up to this width (hundredths of a mm) a line is one pixel on screen, as AutoCAD (Gambas' ThinMM)
pub const THIN: i32 = 25;

/// The standard values, hundredths of a mm.
pub const VALUES: [i32; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

/// The nearest standard value; the special ones stay as they are. Every width that comes from outside goes
/// through here.
pub fn snap(value: i32) -> i32 {
    if value == BY_LAYER || value == BY_BLOCK || value == BY_DEFAULT {
        return value;
    }
    if value < 0 {
        return BY_DEFAULT;
    }
    // old GambasCAD versions wrote ByLayer as 1
    if value == 1 {
        return BY_LAYER;
    }
    // the first of two equally near values wins, as in Gambas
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
