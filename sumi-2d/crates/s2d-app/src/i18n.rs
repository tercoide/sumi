//! Translations (Gambas' `.lang`): the texts are written in English and shown in the system's language, as
//! GambasCAD does. GambasCAD's own .po files (`lang/`: the 10 of its 27 that have translations) give most texts; sumi-2d's
//! additions (`lang/sumi-2d/`) give those Gambas doesn't have (Spanish so far). The language is `SUMI_LANG`
//! if set, else the system's (LC_ALL, LC_MESSAGES, LANG): "es_AR" takes es_AR.po, else es.po; English, C or
//! a language without a file shows the texts as written.

use std::collections::HashMap;
use std::sync::OnceLock;

/// GambasCAD's translations, by language.
const GAMBAS: &[(&str, &str)] = &[
    ("cs", include_str!("../lang/cs.po")),
    ("de", include_str!("../lang/de.po")),
    ("es", include_str!("../lang/es.po")),
    ("es_AR", include_str!("../lang/es_AR.po")),
    ("es_ES", include_str!("../lang/es_ES.po")),
    ("fr", include_str!("../lang/fr.po")),
    ("it", include_str!("../lang/it.po")),
    ("pl", include_str!("../lang/pl.po")),
    ("pt", include_str!("../lang/pt.po")),
    ("ru", include_str!("../lang/ru.po")),
];

/// sumi-2d's own additions, by language.
const OWN: &[(&str, &str)] = &[("es", include_str!("../lang/sumi-2d/es.po"))];

/// Reads a .po file: each text and its translation. Untranslated and fuzzy entries are left out, as gettext;
/// obsolete ones (`#~`, texts GambasCAD's code no longer has, such as its menus') are kept when no other entry
/// has the text.
pub fn parse(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let (mut id, mut value) = (String::new(), String::new());
    // the entry being read is fuzzy; the next one is (its flag comes before it)
    let (mut fuzzy, mut next_fuzzy) = (false, false);
    let mut obsolete = false;
    // which of the two the quoted lines that follow go to
    let mut into_value = false;
    let mut obsolete_ones = HashMap::new();
    let mut keep = |id: &str, value: &str, fuzzy: bool, obsolete: bool| {
        if !id.is_empty() && !value.is_empty() && !fuzzy {
            let into = if obsolete { &mut obsolete_ones } else { &mut out };
            into.insert(id.to_string(), value.to_string());
        }
    };
    for line in text.lines() {
        let mut line = line.trim();
        let old = line.starts_with("#~ ");
        if old {
            line = line[3..].trim();
        }
        if let Some(rest) = line.strip_prefix("msgid ") {
            keep(&id, &value, fuzzy, obsolete);
            obsolete = old;
            id = unquote(rest);
            value.clear();
            fuzzy = next_fuzzy;
            next_fuzzy = false;
            into_value = false;
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            value = unquote(rest);
            into_value = true;
        } else if line.starts_with('"') {
            let part = unquote(line);
            if into_value {
                value.push_str(&part);
            } else {
                id.push_str(&part);
            }
        } else if line.starts_with("#,") && line.contains("fuzzy") {
            next_fuzzy = true;
        }
    }
    keep(&id, &value, fuzzy, obsolete);
    for (k, v) in obsolete_ones {
        out.entry(k).or_insert(v);
    }
    out
}

/// A quoted .po string, its escapes undone.
fn unquote(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s);
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The language asked for: "es_AR", "fr"...; "" for English (always, in the tests).
pub fn language() -> String {
    if cfg!(test) {
        return String::new();
    }
    let var = ["SUMI_LANG", "LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default();
    // "es_AR.UTF-8" -> "es_AR"; C and POSIX are English
    let code = var.split(['.', '@']).next().unwrap_or("").to_string();
    if code == "C" || code == "POSIX" || code.starts_with("en") {
        return String::new();
    }
    code
}

/// A file by its language's name.
fn file_named<'a>(files: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
    files.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

/// The translations of a language: Gambas' for it ("es_AR"), then Gambas' for its base language ("es") for the
/// texts the first lacks, then sumi-2d's the same way.
pub fn table_for(code: &str) -> HashMap<String, String> {
    let mut t = HashMap::new();
    if code.is_empty() {
        return t;
    }
    let base = code.split('_').next().unwrap_or(code);
    let files = [file_named(GAMBAS, code), file_named(GAMBAS, base), file_named(OWN, code), file_named(OWN, base)];
    for text in files.into_iter().flatten() {
        for (k, v) in parse(text) {
            t.entry(k).or_insert(v);
        }
    }
    t
}

fn table() -> &'static HashMap<String, String> {
    static T: OnceLock<HashMap<String, String>> = OnceLock::new();
    T.get_or_init(|| table_for(&language()))
}

/// A text in the user's language; as written when there is no translation. "…" and a final ":" are found
/// as Gambas writes them ("...", without the colon).
pub fn tr(s: &str) -> String {
    lookup(table(), s).unwrap_or_else(|| s.to_string())
}

/// As `tr`, with `{0}`, `{1}`... replaced by the values (the translation may put them elsewhere).
pub fn tf(s: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = tr(s);
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &a.to_string());
    }
    out
}

/// As `tr` for Gambas' own texts with `&1`, `&2`... (`Subst`)
pub fn subst(s: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = tr(s);
    // from the last, so that &1 doesn't take the start of &10
    for (i, a) in args.iter().enumerate().rev() {
        out = out.replace(&format!("&{}", i + 1), &a.to_string());
    }
    out
}

pub fn lookup(t: &HashMap<String, String>, s: &str) -> Option<String> {
    if let Some(v) = t.get(s) {
        return Some(v.clone());
    }
    if let Some(stem) = s.strip_suffix('…') {
        if let Some(v) = t.get(&format!("{stem}...")).or_else(|| t.get(stem)) {
            return Some(format!("{}…", v.trim_end_matches("...").trim_end_matches('…')));
        }
    }
    if let Some(stem) = s.strip_suffix(':') {
        if let Some(v) = t.get(stem) {
            return Some(format!("{v}:"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn po_files_read_and_texts_found() {
        let t = parse("msgid \"\"\nmsgstr \"header\"\n\n#: a\nmsgid \"Open\"\nmsgstr \"Abrir\"\n\nmsgid \"\"\n\"Two \"\n\"lines\"\nmsgstr \"\"\n\"Dos \\\"líneas\\\"\"\n\n#, fuzzy\nmsgid \"Unsure\"\nmsgstr \"Dudoso\"\n\nmsgid \"Empty\"\nmsgstr \"\"\n");
        assert_eq!(t.get("Open").map(String::as_str), Some("Abrir"));
        assert_eq!(t.get("Two lines").map(String::as_str), Some("Dos \"líneas\""));
        assert!(!t.contains_key("Unsure") && !t.contains_key("Empty") && !t.contains_key(""));
        assert_eq!(lookup(&t, "Open…").as_deref(), Some("Abrir…"));
        assert_eq!(lookup(&t, "Open:").as_deref(), Some("Abrir:"));

        // every file reads, and Spanish has the menus
        for (name, text) in GAMBAS {
            assert!(parse(text).len() > 50, "{name}");
        }
        let es = table_for("es_AR");
        assert_eq!(lookup(&es, "File").as_deref(), Some("Archivo"));
        assert!(table_for("").is_empty());
        assert!(!table_for("de").is_empty());
    }
}
