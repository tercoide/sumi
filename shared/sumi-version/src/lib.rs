//! Los números de compilación de la suite. Cada programa guarda un archivo contador (`VERSION`, una línea,
//! `mayor.menor.parche`); su `build.rs` llama a [`build_script`], que sube en uno el último número cada vez que
//! cambiaron las fuentes del programa (así cada compilación real, no cada llamada a `cargo`), lo reinicia al llegar a 100
//! (`0.0.99` -> `0.1.0`), y se lo pasa al programa como `env!("SUMI_BUILD_VERSION")`.
//!
//! ```ignore
//! // build.rs
//! fn main() { sumi_version::build_script("../VERSION", &["src", "../../shared"]); }
//! ```

use std::path::Path;

/// El número que sigue a `v` (`0.0.99` -> `0.1.0`, `0.1.7` -> `0.1.8`); lo ilegible vuelve a empezar en `0.0.1`.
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

/// Sube el número del archivo contador y lo vuelve a escribir; devuelve el nuevo.
pub fn bump(counter: &Path) -> String {
    let v = next(&std::fs::read_to_string(counter).unwrap_or_default());
    let _ = std::fs::write(counter, format!("{v}\n"));
    v
}

/// Para un `build.rs`: `counter` y cada ruta de `watch` son relativas a la carpeta del paquete. La compilación se repite
/// (y así el número sube) sólo cuando cambió algo en `watch`, o el `build.rs`; el contador no debe estar en ella.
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
