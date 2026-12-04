//! JSON written as Gambas' `JSON.Encode` writes it (gb.util), for files the Gambas programs compare byte by
//! byte with ours. Checked against the Gambas sumi-e (`docs/port-notes/sumi-e.md`, the oracle):
//! - no spaces; an integer as it is; a Float with 15 significant digits, in scientific form when
//!   |x| <= 1E-4 or |x| >= 1E+10 (`1E-4`, `2.5E+10`, `9.99999974737875E-5`), else fixed (below 1, 15
//!   decimals: `0.000666666666667`), trailing zeros and point dropped (`2400`, `0.3`), zero as `0`;
//! - a text with `"` and `\` escaped, `\n`, `\r`, `\t` by name, other control characters as `\u00XX`
//!   (uppercase hex), everything else (`/`, non-ASCII, DEL) as it is.
//!
//! Known difference: a value exactly halfway at the 16th digit (`100000000000000.5`) is rounded to even here,
//! up in Gambas (`1.00000000000001E+14`); Gambas never makes one from its own 15 digits.

use serde_json::{Map, Value};

pub fn encode(v: &Value) -> String {
    let mut s = String::new();
    write(&mut s, v);
    s
}

pub fn write(out: &mut String, v: &Value) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                out.push_str(&n.to_string());
            } else {
                out.push_str(&float(n.as_f64().unwrap_or(0.0)));
            }
        }
        Value::String(s) => string(out, s),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(out, x);
            }
            out.push(']');
        }
        Value::Object(o) => object(out, o),
    }
}

pub fn object(out: &mut String, o: &Map<String, Value>) {
    out.push('{');
    for (i, (k, x)) in o.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        string(out, k);
        out.push(':');
        write(out, x);
    }
    out.push('}');
}

pub fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A Float as Gambas writes it (`Str`).
pub fn float(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return "0".into();
    }
    let a = x.abs();
    if a <= 1e-4 || a >= 1e10 {
        // 15 significant digits: d.dddddddddddddd
        let s = format!("{:.14e}", x);
        let (m, e) = s.split_once('e').unwrap();
        let e: i32 = e.parse().unwrap();
        let m = trim(m);
        // rounding may carry the mantissa to 10
        if m.trim_start_matches('-') == "10" {
            return format!("{}1E{}{}", if x < 0.0 { "-" } else { "" }, if e + 1 >= 0 { "+" } else { "-" }, (e + 1).abs());
        }
        format!("{m}E{}{}", if e >= 0 { "+" } else { "-" }, e.abs())
    } else {
        let e = a.log10().floor() as i32;
        let prec = if e >= 0 { (14 - e).max(0) as usize } else { 15 };
        trim(&format!("{:.*}", prec, x)).to_string()
    }
}

fn trim(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_as_gambas() {
        // what the Gambas sumi-e wrote for each (the oracle, 2026-12-04)
        for (x, g) in [
            (0.1, "0.1"),
            (0.0001, "1E-4"),
            (0.00012, "0.00012"),
            (0.0005, "0.0005"),
            (0.00010000001, "0.00010000001"),
            (1.234e-5, "1.234E-5"),
            (1.5e-7, "1.5E-7"),
            (-0.0001, "-1E-4"),
            (10000000000.5, "1.00000000005E+10"),
            (99999999999999.9, "9.99999999999999E+13"),
            (12345678901.25, "1.234567890125E+10"),
            (1234567890.5, "1234567890.5"),
            (std::f64::consts::PI, "3.14159265358979"),
            (1.0 / 3.0, "0.333333333333333"),
            (2.0 / 3.0 * 1e-3, "0.000666666666667"),
            (0.30000000000000004, "0.3"),
            (0.7999999999999999, "0.8"),
            (2.0000000000000004, "2"),
            (2400.0, "2400"),
            (1e15, "1E+15"),
            (2.5e10, "2.5E+10"),
            (1e21, "1E+21"),
            (1.23456789012345678e17, "1.23456789012346E+17"),
            (-0.0, "0"),
            (9.99999974737875e-5, "9.99999974737875E-5"),
            (0.100000001490116, "0.100000001490116"),
            (1.4210854715202e-14, "1.4210854715202E-14"),
        ] {
            assert_eq!(float(x), g, "{x:?}");
        }
    }

    #[test]
    fn texts_as_gambas() {
        let s = encode(&Value::from("a/b\"c\\d\te\u{1}ñ\n\u{1f}\u{7f}\u{8}\u{c}\r\u{a0}y"));
        assert_eq!(s, "\"a/b\\\"c\\\\d\\te\\u0001ñ\\n\\u001F\u{7f}\\u0008\\u000C\\r\u{a0}y\"");
    }
}
