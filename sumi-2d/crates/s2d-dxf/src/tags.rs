//! The DXF tag stream: pairs of lines, a group code and its value (Gambas' `ReadData`).

use crate::Error;

#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub code: i32,
    pub value: String,
}

impl Tag {
    pub fn f64(&self) -> f64 {
        self.value.trim().parse().unwrap_or(0.0)
    }

    /// Integers sometimes come written as floats ("1.0"), as Gambas' `CInt(CFloat(...))` accepts.
    pub fn i32(&self) -> i32 {
        let v = self.value.trim();
        v.parse::<i32>().unwrap_or_else(|_| v.parse::<f64>().map_or(0, |f| f as i32))
    }

    pub fn is(&self, code: i32, value: &str) -> bool {
        self.code == code && self.value.trim() == value
    }
}

/// Splits an ASCII DXF into its tags. Code lines are trimmed and empty ones skipped, as Gambas does; values keep
/// their spaces (a text may start or end with them) and lose only Windows' CR. Gambas trimmed values too, and
/// lost those spaces. Text that isn't UTF-8 is read as Windows-1252, the code page
/// of old AutoCAD files.
pub fn read(bytes: &[u8]) -> Result<Vec<Tag>, Error> {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err(Error::Binary);
    }
    let mut tags = Vec::with_capacity(bytes.len() / 12);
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

fn text(line: &[u8]) -> std::borrow::Cow<'_, str> {
    match std::str::from_utf8(line) {
        Ok(s) => std::borrow::Cow::Borrowed(s),
        Err(_) => std::borrow::Cow::Owned(line.iter().map(|&b| windows_1252(b)).collect()),
    }
}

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

/// The tags of one record (a table entry, an entity, an object): its `0` tag's value and what follows up to
/// the next `0`.
#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    pub kind: &'a str,
    pub tags: &'a [Tag],
}

impl<'a> Record<'a> {
    /// The first value with that code.
    pub fn get(&self, code: i32) -> Option<&'a str> {
        self.tags.iter().find(|t| t.code == code).map(|t| t.value.as_str())
    }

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

/// Splits tags into records at each `0` tag.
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

/// A handle as it comes in the file (hexadecimal); 0 if it isn't one.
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
