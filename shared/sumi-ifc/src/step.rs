//! Un lector de ISO 10303-21 ("archivo físico STEP"): la forma de texto que tiene todo archivo `.ifc`.
//!
//! Sólo lo que necesita una importación: el esquema del encabezado y cada `#id = TIPO(args);` de la sección DATA, con sus
//! argumentos guardados como valores (referencias, números, textos, enumeraciones, listas, valores tipados). Los textos se
//! decodifican desde los escapes del archivo (`''`, `\X2\...\X0\`, `\X\hh`, `\S\c`).

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum V {
    /// `$`
    Null,
    /// `*` (derivado)
    Star,
    Int(i64),
    Real(f64),
    Str(String),
    /// `.NOMBRE.`, sin los puntos
    Enum(String),
    Ref(u32),
    List(Vec<V>),
    /// `IFCLENGTHMEASURE(1.5)`, `IFCLINEINDEX((1,2))`...
    Typed(String, Box<V>),
}

impl V {
    pub fn as_ref(&self) -> Option<u32> {
        match self {
            V::Ref(r) => Some(*r),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            V::Real(f) => Some(*f),
            V::Int(i) => Some(*i as f64),
            V::Typed(_, v) => v.as_f64(),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            V::Int(i) => Some(*i),
            V::Real(f) => Some(*f as i64),
            V::Typed(_, v) => v.as_i64(),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            V::Str(s) => Some(s),
            V::Typed(_, v) => v.as_str(),
            _ => None,
        }
    }
    pub fn as_enum(&self) -> Option<&str> {
        match self {
            V::Enum(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_list(&self) -> &[V] {
        match self {
            V::List(l) => l,
            _ => &[],
        }
    }
    /// Una lista de referencias (se omiten las demás).
    pub fn refs(&self) -> Vec<u32> {
        self.as_list().iter().filter_map(V::as_ref).collect()
    }
    /// Una lista de números.
    pub fn floats(&self) -> Vec<f64> {
        self.as_list().iter().filter_map(V::as_f64).collect()
    }
    pub fn is_null(&self) -> bool {
        matches!(self, V::Null | V::Star)
    }
}

#[derive(Debug, Clone)]
pub struct Ent {
    /// En mayúsculas, como en el archivo: `IFCWALL`
    pub ty: String,
    pub args: Vec<V>,
}

static NULL: V = V::Null;

impl Ent {
    /// El argumento en `i` (`$` cuando no hay).
    pub fn a(&self, i: usize) -> &V {
        self.args.get(i).unwrap_or(&NULL)
    }
}

#[derive(Debug, Default)]
pub struct File {
    /// `IFC2X3`, `IFC4`, `IFC4X3_ADD2`...
    pub schema: String,
    /// El programa que lo escribió (el sistema de origen de FILE_NAME).
    pub origin: String,
    pub ents: HashMap<u32, Ent>,
}

impl File {
    pub fn get(&self, id: u32) -> Option<&Ent> {
        self.ents.get(&id)
    }
    /// La entidad a la que se refiere un valor.
    pub fn at(&self, v: &V) -> Option<&Ent> {
        v.as_ref().and_then(|r| self.ents.get(&r))
    }
    pub fn is(&self, id: u32, ty: &str) -> bool {
        self.ents.get(&id).is_some_and(|e| e.ty == ty)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not an IFC file (no ISO-10303-21 header)")]
    NotStep,
    #[error("IFC: {0} at byte {1}")]
    Syntax(&'static str, usize),
}

pub fn parse(bytes: &[u8]) -> Result<File, Error> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(64)]);
    if !head.trim_start_matches('\u{feff}').trim_start().starts_with("ISO-10303-21") {
        return Err(Error::NotStep);
    }
    let mut p = P { b: bytes, i: 0 };
    let mut f = File::default();
    // el encabezado: FILE_NAME y FILE_SCHEMA son registros como los de los datos, sin ids
    let mut in_data = false;
    loop {
        p.ws();
        if p.i >= p.b.len() {
            break;
        }
        let c = p.b[p.i];
        if c == b'#' {
            p.i += 1;
            let id = p.uint().ok_or(Error::Syntax("bad id", p.i))? as u32;
            p.ws();
            p.expect(b'=')?;
            p.ws();
            if p.peek() == Some(b'(') {
                // una instancia compleja (varios tipos): se conserva como su primera parte
                p.i += 1;
                p.ws();
                let ty = p.word();
                let args = p.args()?;
                p.skip_to_semicolon();
                if in_data {
                    f.ents.insert(id, Ent { ty, args });
                }
                continue;
            }
            let ty = p.word();
            let args = p.args()?;
            p.ws();
            p.expect(b';')?;
            if in_data {
                f.ents.insert(id, Ent { ty, args });
            }
        } else if c.is_ascii_alphabetic() {
            let w = p.word();
            match w.as_str() {
                "DATA" => {
                    in_data = true;
                    p.skip_to_semicolon();
                }
                "ENDSEC" | "HEADER" | "END-ISO-10303-21" | "ISO-10303-21" => p.skip_to_semicolon(),
                "FILE_SCHEMA" => {
                    let a = p.args()?;
                    if let Some(s) = a.first().and_then(|l| l.as_list().first()).and_then(V::as_str) {
                        f.schema = s.to_ascii_uppercase();
                    }
                    p.skip_to_semicolon();
                }
                "FILE_NAME" => {
                    let a = p.args()?;
                    let sys = a.get(5).and_then(V::as_str).unwrap_or("");
                    let app = a.get(4).and_then(V::as_str).unwrap_or("");
                    f.origin = if app.is_empty() { sys.to_string() } else { app.to_string() };
                    p.skip_to_semicolon();
                }
                _ => {
                    // cualquier otra cosa del encabezado (FILE_DESCRIPTION...)
                    if p.peek() == Some(b'(') {
                        p.args()?;
                    }
                    p.skip_to_semicolon();
                }
            }
        } else {
            // carácter suelto: al próximo registro
            p.skip_to_semicolon();
        }
    }
    Ok(f)
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    /// Espacios, fines de línea y `/* comentarios */`.
    fn ws(&mut self) {
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if c.is_ascii_whitespace() || c == 0xEF || c == 0xBB || c == 0xBF {
                self.i += 1;
            } else if c == b'/' && self.b.get(self.i + 1) == Some(&b'*') {
                match self.b[self.i + 2..].windows(2).position(|w| w == b"*/") {
                    Some(k) => self.i += k + 4,
                    None => self.i = self.b.len(),
                }
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), Error> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(Error::Syntax(
                match c {
                    b';' => "expected ';'",
                    b'=' => "expected '='",
                    b'(' => "expected '('",
                    _ => "unexpected character",
                },
                self.i,
            ))
        }
    }

    fn skip_to_semicolon(&mut self) {
        // los textos pueden contener ';'
        while self.i < self.b.len() {
            match self.b[self.i] {
                b';' => {
                    self.i += 1;
                    return;
                }
                b'\'' => {
                    self.i += 1;
                    let _ = self.string_raw();
                }
                _ => self.i += 1,
            }
        }
    }

    fn uint(&mut self) -> Option<u64> {
        let s = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        std::str::from_utf8(&self.b[s..self.i]).ok()?.parse().ok()
    }

    fn word(&mut self) -> String {
        let s = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.b[s..self.i]).to_ascii_uppercase()
    }

    /// `( value, value, ... )`
    fn args(&mut self) -> Result<Vec<V>, Error> {
        self.ws();
        self.expect(b'(')?;
        let mut out = Vec::new();
        loop {
            self.ws();
            match self.peek() {
                Some(b')') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b',') => {
                    self.i += 1;
                }
                None => return Err(Error::Syntax("unexpected end of file", self.i)),
                _ => out.push(self.value()?),
            }
        }
    }

    fn value(&mut self) -> Result<V, Error> {
        self.ws();
        let Some(c) = self.peek() else {
            return Err(Error::Syntax("unexpected end of file", self.i));
        };
        Ok(match c {
            b'$' => {
                self.i += 1;
                V::Null
            }
            b'*' => {
                self.i += 1;
                V::Star
            }
            b'#' => {
                self.i += 1;
                V::Ref(self.uint().ok_or(Error::Syntax("bad reference", self.i))? as u32)
            }
            b'\'' => {
                self.i += 1;
                V::Str(decode(&self.string_raw()))
            }
            b'"' => {
                // binario: se conserva como su texto hexadecimal
                self.i += 1;
                let s = self.i;
                while self.peek().is_some_and(|c| c != b'"') {
                    self.i += 1;
                }
                let t = String::from_utf8_lossy(&self.b[s..self.i]).into_owned();
                self.i += 1;
                V::Str(t)
            }
            b'.' => {
                self.i += 1;
                let s = self.i;
                while self.peek().is_some_and(|c| c != b'.') {
                    self.i += 1;
                }
                let t = String::from_utf8_lossy(&self.b[s..self.i]).into_owned();
                self.i += 1;
                V::Enum(t)
            }
            b'(' => V::List(self.args()?),
            b'-' | b'+' | b'0'..=b'9' => self.number(),
            c if c.is_ascii_alphabetic() => {
                let w = self.word();
                let mut a = self.args()?;
                V::Typed(w, Box::new(if a.len() == 1 { a.remove(0) } else { V::List(a) }))
            }
            _ => return Err(Error::Syntax("unexpected character", self.i)),
        })
    }

    fn number(&mut self) -> V {
        let s = self.i;
        if matches!(self.peek(), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut real = false;
        while let Some(c) = self.peek() {
            match c {
                b'0'..=b'9' => {}
                b'.' | b'E' | b'e' => real = true,
                b'-' | b'+' if real => {}
                _ => break,
            }
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.b[s..self.i]).unwrap_or("0");
        if real {
            // "1." y "1.E-5" se leen en Rust una vez que sigue un 0 al punto
            let fixed;
            let t = if t.contains(".E") || t.contains(".e") || t.ends_with('.') {
                fixed = t.replacen(".E", ".0E", 1).replacen(".e", ".0e", 1);
                if fixed.ends_with('.') {
                    return V::Real(fixed.trim_end_matches('.').parse().unwrap_or(0.0));
                }
                fixed.as_str()
            } else {
                t
            };
            V::Real(t.parse().unwrap_or(0.0))
        } else {
            t.parse().map(V::Int).unwrap_or(V::Real(0.0))
        }
    }

    /// Los bytes de un texto hasta su comilla de cierre (`''` es una comilla), la de apertura ya leída.
    fn string_raw(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'\'' {
                if self.peek() == Some(b'\'') {
                    out.push(b'\'');
                    self.i += 1;
                } else {
                    break;
                }
            } else {
                out.push(c);
            }
        }
        out
    }
}

/// Los escapes del texto: `\X2\0041...\X0\` (UTF-16), `\X4\...\X0\` (UTF-32), `\X\hh` (Latin-1), `\S\c` (c + 128),
/// `\\`; los bytes mismos como UTF-8 (o Latin-1 donde no lo son).
pub fn decode(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    let hex = |s: &[u8]| u32::from_str_radix(std::str::from_utf8(s).unwrap_or(""), 16).ok();
    let mut plain = Vec::new();
    let flush = |plain: &mut Vec<u8>, out: &mut String| {
        if !plain.is_empty() {
            match std::str::from_utf8(plain) {
                Ok(s) => out.push_str(s),
                Err(_) => out.extend(plain.iter().map(|&b| b as char)),
            }
            plain.clear();
        }
    };
    while i < raw.len() {
        if raw[i] == b'\\' {
            let rest = &raw[i..];
            if rest.starts_with(b"\\X2\\") || rest.starts_with(b"\\X4\\") {
                flush(&mut plain, &mut out);
                let w = if rest[2] == b'2' { 4 } else { 8 };
                let mut j = i + 4;
                let mut units = Vec::new();
                while j + w <= raw.len() && !raw[j..].starts_with(b"\\X0\\") {
                    if let Some(u) = hex(&raw[j..j + w]) {
                        units.push(u);
                    }
                    j += w;
                }
                if w == 4 {
                    let u16s: Vec<u16> = units.iter().map(|&u| u as u16).collect();
                    out.push_str(&String::from_utf16_lossy(&u16s));
                } else {
                    out.extend(units.iter().filter_map(|&u| char::from_u32(u)));
                }
                i = (j + 4).min(raw.len());
                continue;
            }
            if rest.starts_with(b"\\X\\") && rest.len() >= 5 {
                flush(&mut plain, &mut out);
                if let Some(c) = hex(&rest[3..5]).and_then(char::from_u32) {
                    out.push(c);
                }
                i += 5;
                continue;
            }
            if rest.starts_with(b"\\S\\") && rest.len() >= 4 {
                flush(&mut plain, &mut out);
                out.push(char::from_u32(rest[3] as u32 + 128).unwrap_or('?'));
                i += 4;
                continue;
            }
            if rest.starts_with(b"\\\\") {
                plain.push(b'\\');
                i += 2;
                continue;
            }
            if rest.starts_with(b"\\P") && rest.len() >= 4 && rest[3] == b'\\' {
                // cambio de página de códigos: se ignora
                i += 4;
                continue;
            }
        }
        plain.push(raw[i]);
        i += 1;
    }
    flush(&mut plain, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_values() {
        let src = b"ISO-10303-21;\nHEADER;\nFILE_NAME('a','b',(''),(''),'x','Revit 2024','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
            #1=IFCCARTESIANPOINT((0.,1.5,-2.E-3));\n/* note; with a semicolon */\n\
            #2=IFCWALL('2O2Fr$t4X7Zf8NOew3FLOH',#1,'Mur \\X2\\00E9\\X0\\ ''A''',$,*,.T.,IFCLENGTHMEASURE(3.),(#1,#2));\n\
            ENDSEC;\nEND-ISO-10303-21;\n";
        let f = parse(src).unwrap();
        assert_eq!(f.schema, "IFC4");
        assert_eq!(f.origin, "x");
        let p = f.get(1).unwrap();
        assert_eq!(p.ty, "IFCCARTESIANPOINT");
        assert_eq!(p.a(0).floats(), vec![0.0, 1.5, -0.002]);
        let w = f.get(2).unwrap();
        assert_eq!(w.a(1), &V::Ref(1));
        assert_eq!(w.a(2).as_str(), Some("Mur é 'A'"));
        assert!(w.a(3).is_null() && w.a(4).is_null());
        assert_eq!(w.a(5).as_enum(), Some("T"));
        assert_eq!(w.a(6).as_f64(), Some(3.0));
        assert_eq!(w.a(7).refs(), vec![1, 2]);
    }

    #[test]
    fn latin1_escapes() {
        assert_eq!(decode(b"Cer\\X\\E1mica \\S\\i"), "Cerámica é");
    }
}
