//! Copias de un dibujo con cambios sin guardar, mantenidas mientras sumi-2d corre, y ofrecidas en el próximo inicio si
//! se cerró sin quitarlas (el `AutoSave` y el `ErrorReport.OfferRecovery` de Gambas).
//!
//! Las copias van en la carpeta `recovery` de la carpeta de configuración de sumi-2d, con el nombre
//! `autosave-<id de proceso>-<nombre>.dxf`: el id de proceso distingue la copia de un sumi-2d que sigue corriendo de la
//! dejada por uno que se cerró. Son DXF (Gambas escribe .gcd; sumi-2d sólo escribe DXF).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// El prefijo de los nombres de las copias.
const PREFIX: &str = "autosave-";

/// La carpeta de recuperación.
pub fn recovery_dir() -> PathBuf {
    crate::settings::config_dir().unwrap_or_default().join("recovery")
}

/// El archivo de la copia de un dibujo (`FileOf`): su nombre sólo con letras, dígitos, _ y . ; "new" para uno nuevo.
pub fn file_of(dir: &Path, pid: u32, drawing_path: Option<&Path>) -> PathBuf {
    let stem = drawing_path.and_then(|p| p.file_stem()).map_or(String::new(), |s| s.to_string_lossy().to_string());
    let mut name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '.' { c } else { '_' }).collect();
    if name.is_empty() {
        name = "new".into();
    }
    dir.join(format!("{PREFIX}{pid}-{name}.dxf"))
}

/// El id de proceso en el nombre de una copia, si es de las nuestras.
fn pid_of(file: &Path) -> Option<u32> {
    let name = file.file_name()?.to_str()?;
    name.strip_prefix(PREFIX)?.split('-').next()?.parse().ok()
}

/// Si una copia pertenece a otro sumi-2d todavía corriendo (`BelongsToOther`); donde eso no se puede saber (sin
/// /proc), no.
fn belongs_to_other(file: &Path, me: u32) -> bool {
    match pid_of(file) {
        Some(pid) if pid != me => Path::new("/proc").join(pid.to_string()).exists(),
        _ => false,
    }
}

/// Todas las copias de la carpeta.
fn copies(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| pid_of(p).is_some() && p.extension().is_some_and(|e| e == "dxf")).collect();
    out.sort();
    out
}

/// Las copias dejadas por un sumi-2d que se cerró, para ofrecer al comenzar.
pub fn left_over(dir: &Path, me: u32) -> Vec<PathBuf> {
    copies(dir).into_iter().filter(|p| pid_of(p) != Some(me) && !belongs_to_other(p, me)).collect()
}

/// Las copias de este sumi-2d.
fn mine(dir: &Path, me: u32) -> Vec<PathBuf> {
    copies(dir).into_iter().filter(|p| pid_of(p) == Some(me)).collect()
}

/// Quita las copias de este sumi-2d (`ForgetAll`: en una salida limpia).
pub fn forget_all(dir: &Path, me: u32) {
    for f in mine(dir, me) {
        let _ = std::fs::remove_file(f);
    }
}

/// El temporizador: se revisa una vez por minuto, como el de Gambas.
pub struct AutoSave {
    pub dir: PathBuf,
    pub pid: u32,
    last: Instant,
    last_check: Instant,
}

impl Default for AutoSave {
    fn default() -> Self {
        AutoSave { dir: recovery_dir(), pid: std::process::id(), last: Instant::now(), last_check: Instant::now() }
    }
}

impl AutoSave {
    /// Una vez por minuto (`AutoSaveTimer_Timer`): quita las copias que ya no hacen falta; con `minutes` > 0, cada
    /// `minutes` escribe una copia del dibujo cuando tiene cambios sin guardar y ninguna herramienta está a medio uso
    /// (`idle`). Da un mensaje cuando se escribió una copia o falló.
    pub fn tick(&mut self, drawing: Option<(&s2d_core::Drawing, Option<&Path>, bool)>, minutes: i32, idle: bool) -> Option<String> {
        if self.last_check.elapsed() < Duration::from_secs(60) {
            return None;
        }
        self.last_check = Instant::now();
        self.cleanup(drawing.map(|d| (d.1, d.2)));
        if minutes <= 0 || self.last.elapsed() < Duration::from_secs(minutes as u64 * 60) || !idle {
            return None;
        }
        let (drw, path, saved) = drawing?;
        if saved {
            return None;
        }
        Some(self.save_now(drw, path))
    }

    /// Escribe la copia (`SaveNow`): primero a un .tmp, luego en su lugar, así nunca se ofrece una copia a medio escribir.
    pub fn save_now(&mut self, drw: &s2d_core::Drawing, path: Option<&Path>) -> String {
        self.last = Instant::now();
        let _ = std::fs::create_dir_all(&self.dir);
        let file = file_of(&self.dir, self.pid, path);
        let temp = file.with_extension("dxf.tmp");
        if let Err(e) = s2d_dxf::write_dxf(&temp, drw) {
            let _ = std::fs::remove_file(&temp);
            return format!("Could not autosave: {e}");
        }
        // el dibujo puede haberse guardado con otro nombre desde la última copia
        for f in mine(&self.dir, self.pid).into_iter().filter(|f| *f != file) {
            let _ = std::fs::remove_file(f);
        }
        match std::fs::rename(&temp, &file) {
            Ok(()) => format!("Autosaved to {}", file.display()),
            Err(e) => format!("Could not autosave: {e}"),
        }
    }

    /// Quita las copias de este sumi-2d cuando el dibujo no tiene cambios sin guardar o se cerró (`Cleanup`).
    fn cleanup(&self, drawing: Option<(Option<&Path>, bool)>) {
        let needed = drawing.filter(|d| !d.1).map(|d| file_of(&self.dir, self.pid, d.0));
        for f in mine(&self.dir, self.pid) {
            if Some(&f) != needed.as_ref() {
                let _ = std::fs::remove_file(f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_named_kept_and_offered() {
        let dir = std::env::temp_dir().join(format!("s2d-autosave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(file_of(&dir, 7, Some(Path::new("/x/my plan (2).dxf"))), dir.join("autosave-7-my_plan__2_.dxf"));
        assert_eq!(file_of(&dir, 7, None), dir.join("autosave-7-new.dxf"));

        let mut a = AutoSave { dir: dir.clone(), pid: std::process::id(), ..Default::default() };
        let drw = s2d_core::Drawing::blank();
        assert!(a.save_now(&drw, None).starts_with("Autosaved"));
        assert_eq!(mine(&dir, a.pid).len(), 1);
        // las mías no se ofrecen; una dejada por un proceso que terminó sí (el pid 0 nunca es de un sumi-2d corriendo)
        assert!(left_over(&dir, a.pid).is_empty());
        std::fs::write(dir.join("autosave-0-old.dxf"), "").unwrap();
        std::fs::write(dir.join("other.dxf"), "").unwrap();
        assert_eq!(left_over(&dir, a.pid), vec![dir.join("autosave-0-old.dxf")]);
        // guardado: la copia no hace falta
        a.cleanup(Some((None, true)));
        assert!(mine(&dir, a.pid).is_empty());
        a.save_now(&drw, Some(Path::new("p.dxf")));
        forget_all(&dir, a.pid);
        assert!(mine(&dir, a.pid).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
