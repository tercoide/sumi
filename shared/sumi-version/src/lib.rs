//! The suite's build numbers. Each program keeps a counter file (`VERSION`, one line, `major.minor.patch`); its
//! `build.rs` calls [`build_script`], which raises the last number by one every time the program's sources changed
//! (so each real compile, not each `cargo` call), rolls it over at 100 (`0.0.99` -> `0.1.0`), and hands the result to
//! the program as `env!("SUMI_BUILD_VERSION")`.
//!
//! ```ignore
//! // build.rs
//! fn main() { sumi_version::build_script("../VERSION", &["src", "../../shared"]); }
//! ```

use std::path::Path;

/// The number after `v` (`0.0.99` -> `0.1.0`, `0.1.7` -> `0.1.8`); anything unreadable starts again at `0.0.1`.
pub fn next(v: &str) -> String {
    let mut n = v.trim().split('.').map(|x| x.trim().parse::<u32>().ok());
    let (Some(Some(a)), Some(Some(b)), Some(Some(c))) = (n.next(), n.next(), n.next()) else {
        return "0.0.1".into();
    };
    if c + 1 >= 100 {
        format!("{a}.{}.0", b + 1)
    } else {
        format!("{a}.{b}.{}", c + 1)
    }
}

/// Raises the counter file's number and writes it back; returns the new one.
pub fn bump(counter: &Path) -> String {
    let v = next(&std::fs::read_to_string(counter).unwrap_or_default());
    let _ = std::fs::write(counter, format!("{v}\n"));
    v
}

/// For a `build.rs`: `counter` and every `watch` path are relative to the package's folder. The build runs again (and
/// so the number goes up) only when something in `watch`, or the `build.rs`, changed; leave the counter out of it.
pub fn build_script(counter: &str, watch: &[&str]) {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
    let v = bump(&Path::new(&dir).join(counter));
    println!("cargo:rustc-env=SUMI_BUILD_VERSION={v}");
    println!("cargo:rerun-if-changed=build.rs");
    for w in watch {
        println!("cargo:rerun-if-changed={w}");
    }
}

#[cfg(test)]
mod tests {
    use super::next;

    #[test]
    fn counts_up_and_rolls_over() {
        assert_eq!(next("0.0.1"), "0.0.2");
        assert_eq!(next("0.0.99\n"), "0.1.0");
        assert_eq!(next("0.1.99"), "0.2.0");
        assert_eq!(next("1.99.99"), "1.100.0");
        assert_eq!(next(""), "0.0.1");
        assert_eq!(next("x"), "0.0.1");
    }
}
