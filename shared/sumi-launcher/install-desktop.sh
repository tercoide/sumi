#!/bin/sh
# Installs the launcher in the applications menu (and so, pinnable to Ubuntu's dock):
#   shared/sumi-launcher/install-desktop.sh [--no-build]
# It writes ~/.local/share/applications/sumi-launcher.desktop and the icon, pointing at this checkout's
# target/release/sumi-launcher (built here unless --no-build). Remove those two files to uninstall.
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
[ "$1" = "--no-build" ] || (cd "$root" && cargo build --release -p sumi-launcher)
icons=${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps
apps=${XDG_DATA_HOME:-$HOME/.local/share}/applications
mkdir -p "$icons" "$apps"
cp "$here/data/sumi-launcher.png" "$icons/sumi-launcher.png"
cat > "$apps/sumi-launcher.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=sumi
Comment=Abrir los programas de la suite sumi
Comment[en]=Open the sumi suite's programs
Exec=env SUMI_ROOT=$root $root/target/release/sumi-launcher
Icon=$icons/sumi-launcher.png
Terminal=false
Categories=Development;Engineering;
StartupWMClass=sumi-launcher
DESK
update-desktop-database "$apps" 2>/dev/null || true
gtk-update-icon-cache -q "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" 2>/dev/null || true
echo "Listo: buscá «sumi» en las aplicaciones, abrilo y con clic derecho en el dock > Añadir a favoritos."
