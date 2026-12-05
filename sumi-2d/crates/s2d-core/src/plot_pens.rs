//! Plot pens (Gambas' `PlotPens`): a width in mm for each CAD colour 1..255, used on paper sheets instead of the
//! entities' own widths; 0 = the entity's. Read from the .gcd or from an AutoCAD colour plot style table (.ctb).
//!
//! A .ctb: 48 bytes of header ("PIAFILEVERSION_2.0,CTBVER1,compress\r\npmzlibcodec"), 12 bytes (adler32,
//! length unpacked, length packed) and zlib-packed text:
//!   plot_style{ 0{ ... lineweight=8 ... } 1{ ... } ... }     style N is colour N+1
//!   custom_lineweight_table{ 0=0.00 1=0.05 ... }             lineweight is an index in this table

use std::io::Read;

/// A style's lineweight that means "the object's own"
const OBJECT_LINEWEIGHT: i32 = 255;

/// The pen of a colour (1..255) in `pens`, 0 when it has none.
pub fn pen(pens: &[f64], color: i32) -> f64 {
    if (1..=255).contains(&color) {
        pens.get(color as usize).copied().unwrap_or(0.0)
    } else {
        0.0
    }
}

/// Whether any pen is set (`HasPens`).
pub fn has_pens(pens: &[f64]) -> bool {
    pens.iter().any(|f| *f > 0.0)
}

/// The 256 widths of a .ctb file (`LoadCtb`).
pub fn load_ctb(data: &[u8]) -> Result<Vec<f64>, String> {
    if !data.starts_with(b"PIAFILEVERSION_") {
        return Err("Not an AutoCAD plot style file".into());
    }
    let head = &data[..data.len().min(60)];
    if !head.windows(6).any(|w| w == b"CTBVER") {
        return Err("Only color dependent plot styles (.ctb) are supported".into());
    }
    let text = inflate(data).ok_or("Could not decompress the file")?;

    let mut table: Vec<f64> = Vec::new();
    let mut style_weight = [-1i32; 256];
    let mut style: i32 = -1;
    let mut section = String::new();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    for line in text.replace('\r', "").lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "}" {
            // closes a style or a section
            if style >= 0 {
                style = -1;
            } else {
                section.clear();
            }
            continue;
        }
        if let Some(key) = line.strip_suffix('{') {
            if section == "plot_style" && digits(key) {
                style = key.parse().unwrap_or(-1);
            } else {
                section = key.to_string();
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if section == "custom_lineweight_table" && digits(key) {
            if let Ok(v) = value.trim().parse::<f64>() {
                let i: usize = key.parse().unwrap_or(0);
                if table.len() <= i {
                    table.resize(i + 1, 0.0);
                }
                table[i] = v;
            }
        } else if section == "plot_style" && (0..255).contains(&style) && key == "lineweight" {
            if let Ok(v) = value.trim().parse() {
                style_weight[style as usize] = v;
            }
        }
    }
    let mut pens = vec![0.0; 256];
    for i in 0..255 {
        let w = style_weight[i];
        if w < 0 || w == OBJECT_LINEWEIGHT {
            continue;
        }
        if let Some(v) = table.get(w as usize) {
            pens[i + 1] = *v;
        }
    }
    Ok(pens)
}

/// The text of a .ctb / .stb: the zlib data starts after 60 bytes; some programs (ezdxf on 64 bits) write a
/// longer header, so failing that the start of the zlib data is looked for.
fn inflate(data: &[u8]) -> Option<String> {
    let unpack = |from: usize| -> Option<String> {
        let mut out = String::new();
        flate2::read::ZlibDecoder::new(data.get(from..)?).read_to_string(&mut out).ok()?;
        (!out.is_empty()).then_some(out)
    };
    if let Some(t) = unpack(60) {
        return Some(t);
    }
    (48..data.len().min(200)).filter(|&i| data[i] == 0x78 && matches!(data.get(i + 1), Some(0x9C | 0xDA | 0x01 | 0x5E))).find_map(unpack)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_a_ctb() {
        let text = "description=\"\"\nplot_style{\n 0{\n  name=\"Color_1\"\n  lineweight=3\n }\n 1{\n  lineweight=255\n }\n 2{\n  lineweight=1\n }\n}\ncustom_lineweight_table{\n 0=0.00\n 1=0.05\n 2=0.09\n 3=0.35\n}\n";
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(text.as_bytes()).unwrap();
        let packed = z.finish().unwrap();
        let mut file = b"PIAFILEVERSION_2.0,CTBVER1,compress\r\npmzlibcodec".to_vec();
        file.extend([0u8; 12]);
        file.extend(&packed);
        let pens = load_ctb(&file).unwrap();
        assert_eq!((pens[1], pens[2], pens[3]), (0.35, 0.0, 0.05));
        assert!(has_pens(&pens));
        assert_eq!(pen(&pens, 1), 0.35);
        assert_eq!(pen(&pens, 256), 0.0);
        assert!(load_ctb(b"nonsense").is_err());
    }
}
