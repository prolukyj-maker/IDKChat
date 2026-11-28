#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
usage() {
  cat <<'HELP'
Uso: ./idkchat.sh instalar | actualizar | iniciar | codigo [archivo.tar.gz]

  instalar    Instala dependencias del proyecto y compila el backend.
  actualizar  Actualiza una copia Git limpia mediante fast-forward y compila.
  iniciar     Abre IDKChat.
  codigo      Exporta los archivos fuente actuales a un archivo tar.gz.

La sesión y el historial se guardan fuera del proyecto y se conservan.
Para actualizar una copia sin Git, reemplaza primero sus archivos y usa instalar.
HELP
}
require() { command -v "$1" >/dev/null 2>&1 || { printf 'Falta %s. Instálalo y vuelve a ejecutar el script.\n' "$1" >&2; exit 1; }; }
build() {
  require go
  require npm
  printf 'Instalando dependencias de escritorio...\n'
  (cd "$root/desktop" && npm install)
  printf 'Compilando backend...\n'
  (cd "$root/backend" && go build -buildvcs=false -o idkchat-server .)
  printf 'IDKChat está listo. Ejecuta ./idkchat.sh iniciar\n'
}
case "${1:-}" in
  instalar) build ;;
  actualizar)
    require git
    if ! git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
      printf 'Esta copia no tiene un repositorio Git disponible. Actualiza los archivos fuente y ejecuta instalar.\n' >&2
      exit 1
    fi
    if [[ -n $(git -C "$root" status --porcelain) ]]; then
      printf 'Hay cambios locales. Guárdalos antes de actualizar para evitar sobrescribirlos.\n' >&2
      exit 1
    fi
    git -C "$root" pull --ff-only
    build ;;
  iniciar)
    require npm
    [[ -x "$root/backend/idkchat-server" ]] || { printf 'Ejecuta primero ./idkchat.sh instalar\n' >&2; exit 1; }
    cd "$root/desktop"
    exec npm start ;;
  codigo)
    require tar
    destination=${2:-"$PWD/idkchat-codigo.tar.gz"}
    mkdir -p -- "$(dirname -- "$destination")"
    destination=$(cd -- "$(dirname -- "$destination")" && pwd)/$(basename -- "$destination")
    temporary=$(mktemp "${TMPDIR:-/tmp}/idkchat-source.XXXXXX")
    trap 'rm -f -- "$temporary"' EXIT
    tar -C "$root" --exclude='./.git' --exclude='./.agents' --exclude='./.codex' --exclude='./.aws' --exclude='./dist' --exclude='./desktop/node_modules' --exclude='./backend/idkchat-server' --exclude='*.db' --exclude='*.db-wal' --exclude='*.db-shm' --exclude='*.tar.gz' -czf "$temporary" .
    if [[ -e "$destination" ]]; then printf 'El archivo ya existe: %s\n' "$destination" >&2; exit 1; fi
    cp -- "$temporary" "$destination"
    printf 'Código exportado a %s\n' "$destination" ;;
  -h|--help|ayuda|'') usage ;;
  *) usage >&2; exit 1 ;;
esac
