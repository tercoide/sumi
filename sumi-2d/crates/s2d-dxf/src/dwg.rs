//! DWG mediante un conversor externo, como hace GambasCAD (`gcd.ODA_DWGtoDXF`, `ODA_DXFtoDWG`, `LibreDWGtoDXF`, la
//! elección de conversor de `main.module`): un DWG se convierte a DXF y se lee; guardar como DWG escribe un DXF y lo
//! convierte (AutoCAD 2010, sólo ODA, como Gambas).
//!
//! - **ODA File Converter** trabaja con carpetas: el archivo entra solo en una carpeta propia y el resultado sale
//!   por otra. Abre su ventana incluso desde la línea de comandos: en Linux, con Xvfb instalado, corre en una
//!   pantalla virtual privada (`Xvfb -displayfd`, como el `OdaCommand` de Gambas) y no se ve nada.
//! - **LibreDWG**: `dwgread -O DXF -o out.dxf in.dwg`.
//!
//! Las carpetas son las de Gambas: `dwgin`, `dxfin`, `dwgout`, `dxfout` en la carpeta de configuración del programa.
//! Un DWG convertido antes y sin cambios desde entonces (misma ruta, tamaño y hora) se lee desde su DXF en `dxfin`
//! sin convertirlo otra vez (la marca `.src` a su lado dice de qué DWG vino).

use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Qué conversor
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Oda,
    LibreDwg,
}

impl Kind {
    /// El nombre en el `FileConversion` de config.json
    pub fn name(self) -> &'static str {
        match self {
            Kind::Oda => "ODA",
            Kind::LibreDwg => "LibreDWG",
        }
    }
}

/// Un conversor hallado, y su programa
#[derive(Debug, Clone, PartialEq)]
pub struct Converter {
    pub kind: Kind,
    pub program: PathBuf,
}

const ODA: &str = "ODAFileConverter";
const DWGREAD: &str = "dwgread";

/// Un programa en las carpetas de `path` (un PATH del entorno), con .exe en Windows
fn in_path(name: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path).find_map(|dir| {
        [name.to_string(), format!("{name}.exe")].into_iter().map(|n| dir.join(n)).find(|p| p.is_file())
    })
}

/// Dónde se instala ODA fuera del PATH: `Program Files\ODA\ODAFileConverter <versión>` de Windows (la más nueva),
/// las Aplicaciones de macOS.
fn oda_installed() -> Option<PathBuf> {
    let mut found = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        let Some(pf) = std::env::var_os(var) else { continue };
        if let Ok(rd) = std::fs::read_dir(Path::new(&pf).join("ODA")) {
            found.extend(rd.flatten().map(|e| e.path().join("ODAFileConverter.exe")).filter(|p| p.is_file()));
        }
    }
    found.sort();
    if let Some(p) = found.pop() {
        return Some(p);
    }
    let mac = Path::new("/Applications/ODAFileConverter.app/Contents/MacOS/ODAFileConverter");
    mac.is_file().then(|| mac.to_path_buf())
}

/// El conversor a usar: el elegido (`FileConversion`: "ODA" o "LibreDWG") si está instalado, si no el otro, si no
/// ninguno (`main.module`). `oda` es un programa dado en la configuración (`OdaCommandLine`), usado si existe.
pub fn find(preferred: &str, oda: Option<&Path>) -> Option<Converter> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let oda = oda.filter(|p| p.is_file()).map(Path::to_path_buf).or_else(|| in_path(ODA, &path)).or_else(oda_installed);
    find_among(preferred, oda, in_path(DWGREAD, &path))
}

// Elige entre los dos conversores hallados según la preferencia.
fn find_among(preferred: &str, oda: Option<PathBuf>, libredwg: Option<PathBuf>) -> Option<Converter> {
    let oda = oda.map(|program| Converter { kind: Kind::Oda, program });
    let libre = libredwg.map(|program| Converter { kind: Kind::LibreDwg, program });
    if preferred.eq_ignore_ascii_case("LibreDWG") { libre.or(oda) } else { oda.or(libre) }
}

/// Lo que dice de qué DWG vino un DXF convertido: su ruta, tamaño y hora
fn stamp(dwg: &Path) -> Result<String, String> {
    let m = std::fs::metadata(dwg).map_err(|e| format!("{}: {e}", dwg.display()))?;
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    Ok(format!("{}\n{}\n{t}", dwg.display(), m.len()))
}

/// Una carpeta propia de este proceso dentro de `dir`, vacía
fn own_folder(dir: &Path) -> Result<PathBuf, String> {
    let d = dir.join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    Ok(d)
}

// El nombre del archivo sin extensión ("drawing" si no tiene).
fn file_stem(p: &Path) -> String {
    p.file_stem().map_or("drawing".into(), |s| s.to_string_lossy().into_owned())
}

/// Convierte un DWG a DXF (`ODA_DWGtoDXF`, `LibreDWGtoDXF`); `work` es la carpeta de configuración (dwgin, dxfin). El
/// DXF escrito, o por qué no.
pub fn dwg_to_dxf(c: &Converter, dwg: &Path, work: &Path) -> Result<PathBuf, String> {
    let first = convert(c, dwg, work);
    // si ODA no puede con el archivo (un nombre de tabla inválido, por ejemplo), se prueba con LibreDWG si está
    if first.is_err() && c.kind == Kind::Oda {
        if let Some(l) = find("LibreDWG", None).filter(|l| l.kind == Kind::LibreDwg) {
            if let Ok(dxf) = convert(&l, dwg, work) {
                return Ok(dxf);
            }
        }
    }
    first
}

// Una conversión con el conversor dado.
fn convert(c: &Converter, dwg: &Path, work: &Path) -> Result<PathBuf, String> {
    let dxf_dir = work.join("dxfin");
    std::fs::create_dir_all(&dxf_dir).map_err(|e| format!("{}: {e}", dxf_dir.display()))?;
    let dxf = dxf_dir.join(format!("{}.dxf", file_stem(dwg)));
    let src = dxf.with_extension("dxf.src");
    let st = stamp(dwg)?;
    // el DXF de una conversión anterior sirve si el DWG no cambió (ODA tarda segundos en un archivo grande)
    if dxf.is_file() && std::fs::read_to_string(&src).is_ok_and(|s| s == st) {
        return Ok(dxf);
    }
    // una conversión fallida no debe abrir una vieja
    let _ = std::fs::remove_file(&dxf);
    let _ = std::fs::remove_file(&src);
    // el DWG se copia solo a una carpeta de entrada propia, que se borra al terminar
    let input = own_folder(&work.join("dwgin"))?;
    let copy = input.join(dwg.file_name().unwrap_or(OsStr::new("drawing.dwg")));
    std::fs::copy(dwg, &copy).map_err(|e| format!("{}: {e}", dwg.display()))?;
    let out = match c.kind {
        Kind::Oda => run_oda(&c.program, &input, &dxf_dir, "ACAD2018", "DXF"),
        Kind::LibreDwg => run(Command::new(&c.program).args(["-O", "DXF", "-o"]).arg(&dxf).arg(&copy)),
    };
    let _ = std::fs::remove_dir_all(&input);
    let said = out?;
    if !dxf.is_file() || std::fs::metadata(&dxf).map_or(0, |m| m.len()) == 0 {
        let _ = std::fs::remove_file(&dxf);
        return Err(if said.trim().is_empty() { "The converter wrote no DXF".into() } else { format!("The converter wrote no DXF: {}", said.trim()) });
    }
    // ODA puede terminar "bien" y dejar un DXF cortado: el error va en `<dxf>.err` y al archivo le falta el EOF final
    // (un DWG con un nombre de tabla de símbolos inválido se corta en TABLES, sin entidades): no se abre un dibujo vacío
    let err = dxf.with_extension("dxf.err");
    let cut = !ends_with_eof(&dxf);
    if err.is_file() || cut {
        let why = std::fs::read_to_string(&err).unwrap_or_default();
        let _ = std::fs::remove_file(&dxf);
        let _ = std::fs::remove_file(&err);
        return Err(format!("The converter could not write the whole DXF (the DWG may be damaged): {}", why.split_whitespace().collect::<Vec<_>>().join(" ")));
    }
    let _ = std::fs::write(&src, st);
    Ok(dxf)
}

// Si el DXF termina con su par "0 / EOF" (se mira sólo el final del archivo).
fn ends_with_eof(p: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(p) else { return false };
    let Ok(len) = f.metadata().map(|m| m.len()) else { return false };
    let mut tail = Vec::new();
    if f.seek(SeekFrom::Start(len.saturating_sub(64))).is_err() || f.read_to_end(&mut tail).is_err() {
        return false;
    }
    String::from_utf8_lossy(&tail).trim_end().ends_with("EOF")
}

/// Convierte un DXF a un DWG de AutoCAD 2010 en `dwg` (`ODA_DXFtoDWG`); `work` es la carpeta de configuración (dxfout,
/// dwgout). Sólo ODA escribe DWG, como en Gambas.
pub fn dxf_to_dwg(c: &Converter, dxf: &Path, dwg: &Path, work: &Path) -> Result<(), String> {
    if c.kind != Kind::Oda {
        return Err("Saving as DWG needs the ODA File Converter".into());
    }
    let input = own_folder(&work.join("dxfout"))?;
    let output = own_folder(&work.join("dwgout"))?;
    let stem = file_stem(dwg);
    std::fs::copy(dxf, input.join(format!("{stem}.dxf"))).map_err(|e| format!("{}: {e}", dxf.display()))?;
    let said = run_oda(&c.program, &input, &output, "ACAD2010", "DWG");
    let made = output.join(format!("{stem}.dwg"));
    let result = match said {
        Err(e) => Err(e),
        Ok(_) if made.is_file() => std::fs::rename(&made, dwg).or_else(|_| std::fs::copy(&made, dwg).map(|_| ())).map_err(|e| format!("{}: {e}", dwg.display())),
        Ok(s) => Err(if s.trim().is_empty() { "The converter wrote no DWG".into() } else { format!("The converter wrote no DWG: {}", s.trim()) }),
    };
    let _ = std::fs::remove_dir_all(&input);
    let _ = std::fs::remove_dir_all(&output);
    result
}

/// Corre un conversor: lo que escribió, o por qué falló
fn run(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.stdin(Stdio::null()).output().map_err(|e| format!("Could not run the converter: {e}"))?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(said) } else { Err(format!("The converter failed ({}): {}", out.status, said.trim())) }
}

/// ODA: `ODAFileConverter <carpeta de entrada> <carpeta de salida> <versión> <tipo> 0 0` (sin recursión, sin
/// auditoría). En Linux corre en un Xvfb privado si lo hay (`OdaCommand`); si Xvfb no arranca en 5 segundos, tal cual.
fn run_oda(program: &Path, input: &Path, output: &Path, version: &str, kind: &str) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.arg(input).arg(output).args([version, kind, "0", "0"]);
    let mut xvfb = None;
    if cfg!(all(unix, not(target_os = "macos"))) {
        if let Some((child, display)) = private_xvfb() {
            cmd.env("DISPLAY", format!(":{display}")).env_remove("WAYLAND_DISPLAY").env("QT_QPA_PLATFORM", "xcb");
            xvfb = Some(child);
        }
    }
    let out = run(&mut cmd);
    if let Some(mut x) = xvfb {
        let _ = x.kill();
        let _ = x.wait();
    }
    out
}

/// Una pantalla virtual propia: Xvfb elige un display libre y dice cuál (`-displayfd`); su proceso y su número
fn private_xvfb() -> Option<(std::process::Child, String)> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let xvfb = in_path("Xvfb", &path)?;
    let mut child = Command::new(xvfb).args(["-displayfd", "1", "-nolisten", "tcp"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let stdout = child.stdout.take()?;
    // un hilo lee el número de display de la salida de Xvfb, con un límite de espera
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send(line.trim().to_string());
    });
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(d) if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) => Some((child, d)),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("s2d-dwg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_converter_chosen_else_the_other() {
        let (o, l) = (Some(PathBuf::from("/o")), Some(PathBuf::from("/l")));
        assert_eq!(find_among("ODA", o.clone(), l.clone()).unwrap().kind, Kind::Oda);
        assert_eq!(find_among("LibreDWG", o.clone(), l.clone()).unwrap().kind, Kind::LibreDwg);
        assert_eq!(find_among("", o.clone(), l.clone()).unwrap().kind, Kind::Oda);
        assert_eq!(find_among("ODA", None, l.clone()).unwrap().kind, Kind::LibreDwg);
        assert_eq!(find_among("LibreDWG", o, None).unwrap().kind, Kind::Oda);
        assert!(find_among("ODA", None, None).is_none());
    }

    /// Un dwgread de mentira que escribe el nombre de su entrada como DXF, contando sus corridas
    #[cfg(unix)]
    #[test]
    fn converted_once_while_the_dwg_is_the_same() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("cache");
        let prog = d.join("dwgread");
        std::fs::write(&prog, "#!/bin/sh\necho run >> \"$(dirname \"$0\")/runs\"\nprintf '0\\nEOF\\n' > \"$4\"\n").unwrap();
        std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
        let c = Converter { kind: Kind::LibreDwg, program: prog };
        let dwg = d.join("plan.dwg");
        std::fs::write(&dwg, "a").unwrap();
        let work = d.join("cfg");
        let dxf = dwg_to_dxf(&c, &dwg, &work).unwrap();
        assert_eq!(dxf, work.join("dxfin/plan.dxf"));
        assert!(std::fs::read_to_string(&dxf).unwrap().contains("EOF"));
        dwg_to_dxf(&c, &dwg, &work).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("runs")).unwrap().lines().count(), 1);
        // cambiado: se convierte otra vez; la carpeta de entrada ya no está
        std::fs::write(&dwg, "ab").unwrap();
        dwg_to_dxf(&c, &dwg, &work).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("runs")).unwrap().lines().count(), 2);
        assert!(!work.join("dwgin").join(std::process::id().to_string()).exists());
        // LibreDWG no escribe DWG
        assert!(dxf_to_dwg(&c, &dxf, &d.join("x.dwg"), &work).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Con ODA instalado: un dibujo guardado como DWG y leído de vuelta (se omite sin él)
    #[test]
    fn oda_round_trip() {
        let Some(c) = find("ODA", None).filter(|c| c.kind == Kind::Oda) else { return };
        let d = temp("oda");
        let mut drw = s2d_core::Drawing::blank();
        let model = drw.sheets.iter().find(|s| s.is_model).unwrap().block.clone();
        let h = drw.new_handle();
        drw.blocks.get_mut(&model).unwrap().entities.insert(h, s2d_core::Entity {
            handle: h,
            layer: "0".into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: glam::DVec3::Z,
            kind: s2d_core::EntityKind::Line(s2d_core::entity::Line { start: glam::DVec3::ZERO, end: glam::DVec3::new(10.0, 5.0, 0.0) }),
        });
        let dxf = d.join("plan.dxf");
        crate::write_dxf(&dxf, &drw).unwrap();
        let dwg = d.join("plan.dwg");
        dxf_to_dwg(&c, &dxf, &dwg, &d.join("cfg")).unwrap();
        assert!(std::fs::read(&dwg).unwrap().starts_with(b"AC1024"), "AutoCAD 2010");
        let back = dwg_to_dxf(&c, &dwg, &d.join("cfg")).unwrap();
        let l = crate::read_dxf(&back).unwrap();
        let model = l.drawing.sheets.iter().find(|s| s.is_model).unwrap().block.clone();
        let lines: Vec<_> = l.drawing.blocks[&model].entities.values().filter(|e| matches!(e.kind, s2d_core::EntityKind::Line(_))).collect();
        assert_eq!(lines.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
