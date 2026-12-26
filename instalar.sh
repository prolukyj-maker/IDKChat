#!/usr/bin/env bash
# Instala o actualiza IDKChat para tu usuario, sin sudo.
#
#   curl -fsSL https://raw.githubusercontent.com/prolukyj-maker/IDKChat/main/instalar.sh | bash
#
# Para quitarlo (tus datos se conservan):
#
#   curl -fsSL https://raw.githubusercontent.com/prolukyj-maker/IDKChat/main/instalar.sh | bash -s -- --quitar
#
# Desde una copia del código, ./instalar.sh lo compila en vez de bajarlo.
set -euo pipefail

falla() {
  echo "$*" >&2
  exit 1
}

# Con qué se instala lo que falte: depende de la distribución.
con_que() {
  if command -v pacman >/dev/null; then echo "sudo pacman -S --needed ffmpeg libpulse libxkbcommon-x11"
  elif command -v apt-get >/dev/null; then echo "sudo apt install ffmpeg pulseaudio-utils libxkbcommon-x11-0"
  elif command -v dnf >/dev/null; then echo "sudo dnf install ffmpeg-free pulseaudio-utils libxkbcommon-x11"
  elif command -v zypper >/dev/null; then echo "sudo zypper install ffmpeg pulseaudio-utils libxkbcommon-x11-0"
  else echo "instala ffmpeg y las herramientas de PulseAudio (pacat y parec)"
  fi
}

# Todo dentro de una función: si la descarga del guion se corta, no corre a medias.
principal() {
  local datos="${XDG_DATA_HOME:-$HOME/.local/share}"
  local bin="$HOME/.local/bin/idkchat"
  local acceso="$datos/applications/idkchat.desktop"
  local icono="$datos/icons/hicolor/256x256/apps/idkchat.png"

  case "${1:-}" in
    --quitar)
      rm -f -- "$bin" "$acceso" "$icono" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/idkchat.desktop"
      echo "Quitado. Tus datos siguen en $datos/idkchat-rs"
      return ;;
    "") ;;
    *) falla "Uso: instalar.sh [--quitar]" ;;
  esac

  local aqui="" programa dibujo
  # Por una tubería no hay archivo: entonces se baja.
  if [[ -f "${BASH_SOURCE[0]:-}" ]]; then
    aqui=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
  fi
  if [[ -n "$aqui" && -f "$aqui/app/Cargo.toml" ]]; then
    command -v cargo >/dev/null || falla "Falta Rust. En CachyOS: sudo pacman -S --needed rustup base-devel && rustup default stable"
    (cd -- "$aqui" && cargo build --release --locked)
    programa="$aqui/target/release/idkchat"
    dibujo="$aqui/app/recursos/icono.png"
  else
    [[ "$(uname -sm)" == "Linux x86_64" ]] || falla "Solo hay versión para Linux de 64 bits (x86_64), y esto es $(uname -sm)."
    local p
    for p in curl tar sha256sum; do
      command -v "$p" >/dev/null || falla "Falta $p."
    done
    local origen="${IDKCHAT_ORIGEN:-https://github.com/prolukyj-maker/IDKChat/releases/latest/download}"
    local paquete=idkchat-linux-x86_64.tar.gz
    # Sin «local»: la limpieza corre cuando la función ya terminó.
    TEMPORAL=$(mktemp -d)
    trap 'rm -rf -- "$TEMPORAL"' EXIT
    echo "Bajando IDKChat…"
    for p in "$paquete" SHA256SUMS; do
      curl -fsSL --retry 2 -o "$TEMPORAL/$p" "$origen/$p" || falla "No se pudo bajar $p. Revisa la conexión y vuelve a intentarlo."
    done
    (cd -- "$TEMPORAL" && grep -F "  $paquete" SHA256SUMS | sha256sum -c --quiet -) >/dev/null 2>&1 || falla "La descarga llegó dañada: no se instaló nada."
    tar -xzf "$TEMPORAL/$paquete" -C "$TEMPORAL" --no-same-owner idkchat idkchat.png
    programa="$TEMPORAL/idkchat"
    dibujo="$TEMPORAL/idkchat.png"
    # Se prueba antes de cambiar el que ya hubiera.
    "$programa" --version >/dev/null || falla "El programa no arranca en este sistema: hace falta glibc 2.35 o más nueva (Ubuntu 22.04, Debian 12, Fedora 36…). No se cambió nada."
  fi

  mkdir -p -- "$(dirname "$bin")" "$(dirname "$acceso")" "$(dirname "$icono")"
  install -m755 -- "$programa" "$bin"
  install -m644 -- "$dibujo" "$icono"

  # Accesos de instalaciones anteriores, para que no salga dos veces en el menú.
  rm -f -- "$HOME/.local/bin/idkchat-rs" "$datos/applications/idkchat-rs.desktop" "$datos/applications/idkchat-portable.desktop" "$datos/icons/hicolor/256x256/apps/idkchat-rs.png"
  # El de Electron se llama igual en el menú. Solo se quita si de verdad es ese.
  if grep -qi '^Exec=.*electron' "$datos/applications/IDKChat.desktop" 2>/dev/null; then
    rm -f -- "$datos/applications/IDKChat.desktop"
  fi

  # Entre comillas, estos signos van escapados; y «%» se escribe doble.
  local ruta
  ruta=$(printf '%s' "$bin" | sed 's/%/%%/g; s/["`$\\]/\\\\&/g')
  cat > "$acceso" <<ACCESO
[Desktop Entry]
Type=Application
Name=IDKChat
Comment=WhatsApp de escritorio
Exec="$ruta"
Icon=idkchat
Terminal=false
Categories=Network;InstantMessaging;
StartupWMClass=idkchat
ACCESO

  local falta=()
  command -v ffmpeg >/dev/null || falta+=(ffmpeg)
  command -v pacat >/dev/null || command -v pw-cat >/dev/null || falta+=(pacat)
  command -v parec >/dev/null || command -v pw-cat >/dev/null || falta+=(parec)
  if [[ ${#falta[@]} -gt 0 ]]; then
    echo "Para oír audios, ver videos y grabar notas de voz falta: ${falta[*]}"
    echo "  $(con_que)"
  fi
  echo "Listo. Abre IDKChat desde el menú o con: $bin"
  echo "Si ya estaba abierto, elige Salir y ábrelo otra vez."
}

principal "$@"
