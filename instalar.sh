#!/usr/bin/env bash
# Instala IDKChat para tu usuario.
#   ./instalar.sh             lo compila y lo instala
#   ./instalar.sh --quitar    lo quita (tus datos se conservan)
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
BIN="$HOME/.local/bin/idkchat"
APP="${XDG_DATA_HOME:-$HOME/.local/share}/applications/idkchat.desktop"
ICONO="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps/idkchat.png"

if [[ "${1:-}" == --quitar ]]; then
  rm -f -- "$BIN" "$APP" "$ICONO"
  echo "Quitado. Tus datos siguen en ${XDG_DATA_HOME:-$HOME/.local/share}/idkchat-rs"
  exit 0
fi

command -v cargo >/dev/null || { echo "Falta Rust. En CachyOS: sudo pacman -S --needed rustup base-devel && rustup default stable" >&2; exit 1; }
cargo build --release --locked
ORIGEN=target/release/idkchat
for p in ffmpeg pacat parec; do
  command -v "$p" >/dev/null || echo "Aviso: falta $p, que se usa para audio, video y notas de voz." >&2
done
mkdir -p -- "$(dirname "$BIN")" "$(dirname "$APP")" "$(dirname "$ICONO")"
install -m755 -- "$ORIGEN" "$BIN"
# Accesos de instalaciones anteriores, para que no salga dos veces en el menú.
DATOS="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f -- "$HOME/.local/bin/idkchat-rs" "$DATOS/applications/idkchat-rs.desktop" "$DATOS/applications/idkchat-portable.desktop" "$DATOS/icons/hicolor/256x256/apps/idkchat-rs.png"
install -m644 -- app/recursos/icono.png "$ICONO"
cat > "$APP" <<FIN
[Desktop Entry]
Type=Application
Name=IDKChat
Comment=WhatsApp de escritorio
Exec="$BIN"
Icon=idkchat
Categories=Network;InstantMessaging;
StartupWMClass=idkchat
FIN
echo "Listo. Ábrelo desde el menú o con: $BIN"
