//! El flujo de tags del DXF: pares de líneas, un código de grupo y su valor (el `ReadData` de Gambas).

use crate::Error;

// Un tag: código de grupo y valor en texto.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub code: i32,
    pub value: String,
}

impl Tag {
    // El valor como número real (0 si no se entiende).
    pub fn f64(&self) -> f64 {
        self.value.trim().parse().unwrap_or(0.0)
    }

    /// Los enteros a veces vienen escritos como reales ("1.0"), como acepta el `CInt(CFloat(...))` de Gambas.
    pub fn i32(&self) -> i32 {
        let v = self.value.trim();
        v.parse::<i32>().unwrap_or_else(|_| v.parse::<f64>().map_or(0, |f| f as i32))
    }

    // Si el tag tiene ese código y ese valor.
    pub fn is(&self, code: i32, value: &str) -> bool {
        self.code == code && self.value.trim() == value
    }
}

/// Parte un DXF ASCII en sus tags. Las líneas de código se recortan y las vacías se saltan, como hace Gambas; los
/// valores conservan sus espacios (un texto puede empezar o terminar con ellos) y pierden sólo el CR de Windows.
/// Gambas también recortaba los valores y perdía esos espacios. El texto que no es UTF-8 se lee como Windows-1252,
/// la página de códigos de los archivos viejos de AutoCAD.
pub fn read(bytes: &[u8]) -> Result<Vec<Tag>, Error> {
    // el DXF binario no se soporta
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err(Error::Binary);
    }
    let mut tags = Vec::with_capacity(bytes.len() / 12);
    // se lee de a pares de líneas: código y valor
    let mut lines = bytes.split(|&b| b == b'\n');
    while let Some(code_line) = lines.next() {
        let code_line = text(code_line);
        let code_line = code_line.trim();
        if code_line.is_empty() {
            continue;
        }
        let Some(value_line) = lines.next() else { break };
        let code = code_line.parse::<i32>().map_err(|_| Error::BadCode(code_line.to_string(), tags.len()))?;
        let value = text(value_line);
        tags.push(Tag { code, value: value.strip_suffix('\r').unwrap_or(&value).to_string() });
    }
    Ok(tags)
}

// Una línea como texto: UTF-8 si lo es; si no, Windows-1252.
fn text(line: &[u8]) -> std::borrow::Cow<'_, str> {
    match std::str::from_utf8(line) {
        Ok(s) => std::borrow::Cow::Borrowed(s),
        Err(_) => std::borrow::Cow::Owned(line.iter().map(|&b| windows_1252(b)).collect()),
    }
}

// Un byte de Windows-1252 como carácter (0x80..0x9f difieren de Latin-1).
pub(crate) fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“',
        '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// Los tags de un registro (una entrada de tabla, una entidad, un objeto): el valor de su tag `0` y lo que sigue
/// hasta el próximo `0`.
#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    pub kind: &'a str,
    pub tags: &'a [Tag],
}

impl<'a> Record<'a> {
    /// El primer valor con ese código.
    pub fn get(&self, code: i32) -> Option<&'a str> {
        self.tags.iter().find(|t| t.code == code).map(|t| t.value.as_str())
    }

    // Los accesos tipados: texto, real, entero y existencia (con 0 o vacío si falta).
    pub fn str(&self, code: i32) -> &'a str {
        self.get(code).unwrap_or("")
    }

    pub fn f64(&self, code: i32) -> f64 {
        self.tags.iter().find(|t| t.code == code).map_or(0.0, Tag::f64)
    }

    pub fn i32(&self, code: i32) -> i32 {
        self.tags.iter().find(|t| t.code == code).map_or(0, Tag::i32)
    }

    pub fn has(&self, code: i32) -> bool {
        self.tags.iter().any(|t| t.code == code)
    }
}

/// Parte los tags en registros en cada tag `0`.
pub fn records(tags: &[Tag]) -> Vec<Record<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < tags.len() {
        if tags[i].code != 0 {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while end < tags.len() && tags[end].code != 0 {
            end += 1;
        }
        out.push(Record { kind: tags[i].value.trim(), tags: &tags[start..end] });
        i = end;
    }
    out
}

/// Un handle como viene en el archivo (hexadecimal); 0 si no lo es.
pub fn handle(value: &str) -> u64 {
    u64::from_str_radix(value.trim(), 16).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pairs_keeps_value_spaces_and_skips_blank_codes() {
        let tags = read(b"  0\r\nSECTION\r\n\n  1\n  two spaces  \n").unwrap();
        assert_eq!(tags, vec![Tag { code: 0, value: "SECTION".into() }, Tag { code: 1, value: "  two spaces  ".into() }]);
    }

    #[test]
    fn reads_windows_1252() {
        let tags = read(b"1\nCa\xf1o \x80\n").unwrap();
        assert_eq!(tags[0].value, "Caño €");
    }

    #[test]
    fn refuses_binary() {
        assert!(matches!(read(b"AutoCAD Binary DXF\r\n\x1a\0"), Err(Error::Binary)));
    }
}
