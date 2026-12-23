# sumi-launcher

Launcher of the suite: lists the programs, shows when each one's **latest build** is from, and opens it.

Why a small egui/eframe app: it is the same toolkit as the rest of the suite, runs on Linux, Windows and macOS with no extra files, and can show the build output.

```
cargo run --release -p sumi-launcher     # or target/release/sumi-launcher
```

Each row: name, date and time of the latest build, **al día** / **desactualizado** / **sin compilar**, the profile it comes from, and the buttons:

- **Abrir** starts the latest build without blocking the launcher. The latest build is the newer, by modification time, of `target/release/<bin>` and `target/debug/<bin>`.
- **Compilar** runs `cargo build --release -p <package>` in the background and shows cargo's output at the bottom. The dates refresh by themselves when the window is activated and with the *Actualizar* button, so a build made in a terminal shows up too.
- *Out of date*: a source is newer than the binary. The sources are those cargo recorded in the binary's dep-info (`target/<profile>/<bin>.d`, every file of every crate it uses, shared ones included); without it, the newest file in the program's folder.

## The list of programs

`apps.json` (next to this README; compiled in). A file of the same name in the repository's root is used instead if it exists. One object per program:

```json
{ "name": "sumi-2d", "package": "s2d-app", "bin": "sumi-2d", "dir": "sumi-2d",
  "description": "CAD 2D", "description_en": "2D CAD", "gui": true }
```

`package` is the cargo package, `bin` the binary's name, `dir` the program's folder from the root; `gui: false` (command-line programs) hides Abrir. To add a program, add a line.

The repository is found going up from the executable, then from the current folder (`SUMI_ROOT=<path>` forces it). The language is Spanish; `SUMI_LANG=en` for English.

`cargo test -p sumi-launcher` tests the discovery (latest of release and debug, missing, up to date and stale, dep-info parsing, the list file).

## En la barra de Ubuntu

```
shared/sumi-launcher/install-desktop.sh
```

Compila el launcher en release, instala el ícono (`data/sumi-launcher.png`) y `~/.local/share/applications/sumi-launcher.desktop` apuntando a este checkout. Después buscá «sumi» en Actividades, abrilo y clic derecho en su ícono del dock > *Añadir a favoritos*. Para desinstalar, borrá esos dos archivos.
