#!/usr/bin/env sh
# Install LogShark for the current user: binary, desktop entry and icons, so it
# appears in your app menu and shows its icon in the taskbar (X11 and Wayland).
# Usage: ./install.sh            (install into ~/.local)
#        ./install.sh --uninstall
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
prefix="${XDG_DATA_HOME:-$HOME/.local/share}"
bindir="$HOME/.local/bin"
id="dev.logshark.LogShark"

if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$bindir/logshark" "$prefix/applications/$id.desktop"
  for s in 16 24 32 48 64 128 256 512; do
    rm -f "$prefix/icons/hicolor/${s}x${s}/apps/$id.png"
  done
  echo "LogShark uninstalled."
  exit 0
fi

mkdir -p "$bindir" "$prefix/applications"
install -m 755 "$here/logshark" "$bindir/logshark"
for s in 16 24 32 48 64 128 256 512; do
  mkdir -p "$prefix/icons/hicolor/${s}x${s}/apps"
  install -m 644 "$here/icons/logshark-$s.png" "$prefix/icons/hicolor/${s}x${s}/apps/$id.png"
done
sed "s|^Exec=logshark|Exec=$bindir/logshark|" "$here/$id.desktop" > "$prefix/applications/$id.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$prefix/applications" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "$prefix/icons/hicolor" 2>/dev/null || true
echo "LogShark installed to $bindir/logshark (make sure it's on your PATH)."
