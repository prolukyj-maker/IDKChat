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
# Con IDKCHAT_SIMPLE=1, sin dibujos.
set -euo pipefail

# ── IDK ──────────────────────────────────────────────────────────────────
# Punto por punto: # contorno, w y g la cabeza, s y l el traje.

declare -A POSE=(
  [quieto]='....###########..../...##wwwwwwwww##.../...#wwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../...#wwwwwwwwwww#.../...##ggggggggg##.../...#############.../...#ssssswsssss#.../...#s##ssgls##s#.../...#s#.#sgl#.#s#.../..##s#.#ssl#.#s##../..#s##.#ssl#.##s#../..#s#..#s#s#..#s#../..#s#..#s#s#..#s#../..#s#.##s#s##.#s#../..###.#s###s#.###../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......###.###....../...................'
  [corre0]='.....###########.../....##wwwwwwwww##../....#wwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#wwwwwwwwwww#../....##ggggggggg##../....#############../....#sssswssssss#../....#s#ssgls###s#../....#s##sgl#.#s##../....##s#ssl###s#.../.....#s#ssl##s##.../.....#s#s#s##s#..../.....#ss###ss##..../.....##s#.#s##...../.....#s##.#s#....../....##s#..#s##...../....#s##..##s#...../....###....#s#...../...........#s#...../...........###...../...................'
  [corre1]='.....###########.../....##wwwwwwwww##../....#wwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#wwwwwwwwwww#../....##ggggggggg##../....#############../....#sssswssssss#../...##s#ssgls#.#s#../...#s###sgl#..#s##./..##s#.#ssl#..##s#./..#s##.#ssl#...#s#./.##s#...#s#....#s#./.#s##...#s#....#s#./.###...##s##...###./.......#s#s#......./.......#s#s#......./.......#s#s#......./.......#s#s#......./.......###s#......./.........###......./...................'
  [corre2]='.....###########.../....##wwwwwwwww##../....#wwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#wwwwwwwwwww#../....##ggggggggg##../....#############../....#sssswssssss#../....#s#ssgls###s#../....#s##sgl#.#s##../....##s#ssl###s#.../.....#s#ssl##s##.../.....#s#s##s#s#..../.....#s#s##ss##..../.....##s###s##...../.....##s#.##s#...../.....#s##..#s#...../.....#s#...#s##..../.....###...##s#..../............#s#..../............###..../...................'
  [corre3]='.....###########.../....##wwwwwwwww##../....#wwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#gwwwwwwwwww#../....#wwwwwwwwwww#../....##ggggggggg##../....#############../....#sssswssssss#../...##s#ssgls#.#s#../...#s###sgl#..#s##./..##s#.#ssl#..##s#./..#s##.#ssl#...#s#./.##s#...#s#....#s#./.#s##...#s#....#s#./.###...##s##...###./.......#s#s#......./.......#s#s#......./.......#s#s#......./.......#s#s#......./.......###s#......./.........###......./...................'
  [saluda0]='....###########..../...##wwwwwwwww##.../...#wwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww####/...#gwwwwwwwwww##s#/...#wwwwwwwwwww#s##/...##ggggggggg##s#./...############s##./...#ssssswsssss##../...#s##ssgls####.../...#s#.#sgl#......./..##s#.#ssl#......./..#s##.#ssl#......./..#s#..#s#s#......./..#s#..#s#s#......./..#s#.##s#s##....../..###.#s###s#....../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......###.###....../...................'
  [saluda1]='....###########..../...##wwwwwwwww##.../...#wwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww###./...#gwwwwwwwwww#s#./...#gwwwwwwwwww#s#./...#wwwwwwwwwww###./...##ggggggggg###../...##############../...#ssssswsssss#.../...#s##ssgls####.../...#s#.#sgl#......./..##s#.#ssl#......./..#s##.#ssl#......./..#s#..#s#s#......./..#s#..#s#s#......./..#s#.##s#s##....../..###.#s###s#....../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......###.###....../...................'
  [arriba]='....###########..../...##wwwwwwwww##.../...#wwwwwwwwwww#.../...#gwwwwwwwwww#.../...#gwwwwwwwwww#.../.###gwwwwwwwwww###./.#s#gwwwwwwwwww#s#./.#s#gwwwwwwwwww#s#./.###wwwwwwwwwww###./..###ggggggggg###../..###############../...#ssssswsssss#.../...####ssgls####.../.......#sgl#......./.......#ssl#......./.......#ssl#......./.......#s#s#......./.......#s#s#......./......##s#s##....../......#s###s#....../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......#s#.#s#....../......###.###....../...................'
)
# Once por cinco, encima de la cabeza.
declare -A CARA=(
  [idk]='.#...#.#.../.....#.#.#./.#.###.##../.#.#.#.#.#./.#.###.#.#.'
  [x]='#.#.....#.#/.#.......#./#.#.....#.#/.........../...###.....'
  [z]='.....####../.......#.../.###..#..../..#..####../.###.......'
  [feliz]='.#.......#./#.#.....#.#/.........../..#.....#../...#####...'
)
# Cada carácter lleva dos puntos: el de arriba es la letra y el de abajo, el fondo.
declare -A DIBUJO=()
color() {
  case "$1" in
    '#') C=233 ;; w) C=231 ;; g) C=250 ;; s) C=242 ;; l) C=250 ;; *) C='' ;;
  esac
}
# dibuja NOMBRE POSE CARA [corrida]: deja las líneas en DIBUJO[NOMBRE,n]
dibuja() {
  local -a p c
  local i j f a b ca cb linea antes ahora
  IFS=/ read -ra p <<<"${POSE[$2]}"
  IFS=/ read -ra c <<<"${CARA[$3]}"
  local x=$((4 + ${4:-0}))
  for j in 0 1 2 3 4; do
    f=${p[j + 3]}
    for ((i = 0; i < 11; i++)); do
      [[ "${c[j]:i:1}" != '#' ]] || f="${f:0:x+i}#${f:x+i+1}"
    done
    p[j + 3]=$f
  done
  for ((j = 0; j < ALTO; j++)); do
    linea='' antes=''
    for ((i = 0; i < ANCHO; i++)); do
      a=${p[j * 2]:i:1} b=${p[j * 2 + 1]:i:1}
      color "$a"; ca=$C
      color "$b"; cb=$C
      if [[ -z "$ca$cb" ]]; then ahora=$'\e[0m' f=' '
      elif [[ -z "$cb" ]]; then ahora=$'\e[0;38;5;'"${ca}m" f='▀'
      elif [[ -z "$ca" ]]; then ahora=$'\e[0;38;5;'"${cb}m" f='▄'
      else ahora=$'\e[38;5;'"$ca;48;5;${cb}m" f='▀'
      fi
      [[ "$ahora" == "$antes" ]] || linea+=$ahora
      linea+=$f antes=$ahora
    done
    DIBUJO[$1,$j]="$linea"$'\e[0m'
  done
}

# ── Pantalla ─────────────────────────────────────────────────────────────

ALTO=13 ANCHO=19
VISUAL='' ABAJO='' CUADRO=0
PASOS=() ESTADO=() DETALLE=()
ACTUAL=-1 CIEN=-1 DICE='' HIJO=''

# Solo con una terminal que dé para tanto. Si no, texto y ya.
se_puede() {
  local bloque='▀' medidas
  [[ -t 1 && -z "${NO_COLOR:-}" && -z "${IDKCHAT_SIMPLE:-}" && ${#bloque} == 1 && ${BASH_VERSINFO[0]} -ge 4 ]] || return 1
  [[ "${COLORTERM:-}" == truecolor || "${COLORTERM:-}" == 24bit || "${TERM:-}" == *256color* || "${TERM:-}" == xterm-kitty ]] || return 1
  # La entrada es la tubería de curl: se le pregunta a la terminal.
  medidas=$(stty size 2>/dev/null </dev/tty) || return 1
  [[ "${medidas% *}" -ge $((ALTO + 3)) && "${medidas#* }" -ge 72 ]]
}
empieza() {
  PASOS=("$@")
  local i
  for i in "${!PASOS[@]}"; do ESTADO[i]=espera DETALLE[i]=''; done
  se_puede || return 0
  VISUAL=1
  dibuja quieto quieto idk
  for i in 0 1 2 3; do dibuja "corre$i" "corre$i" idk 1; done
  dibuja saluda0 saluda0 idk
  dibuja saluda1 saluda1 idk
  dibuja feliz0 quieto feliz
  dibuja feliz1 arriba feliz
  dibuja falla quieto x
  dibuja duerme quieto z
  # Sin cursor y sin partir líneas mientras se dibuja.
  printf '\e[?25l\e[?7l\n'
}
recoge() {
  if [[ -n "$HIJO" ]]; then kill "$HIJO" 2>/dev/null || true; fi
  if [[ -n "$VISUAL" ]]; then printf '\e[0m\e[?7h\e[?25h'; fi
  if [[ -n "${TEMPORAL:-}" ]]; then rm -rf -- "$TEMPORAL"; fi
  if [[ -n "${NUEVO:-}" ]]; then rm -f -- "$NUEVO"; fi
}
trap recoge EXIT
trap 'exit 130' INT TERM HUP

# pinta DIBUJO: IDK a la izquierda y lo demás a la derecha, en el mismo sitio.
pinta() {
  [[ -n "$VISUAL" ]] || return 0
  local n=$'\e[0m' tenue=$'\e[38;5;245m' fuerte=$'\e[1m' i m t lleno hoja
  local -a d=()
  local giro=(⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏)
  d+=('' "${fuerte}█ █▀▄ █▄▀   █▀▀ █ █ ▄▀█ ▀█▀$n" "${fuerte}█ █▄▀ █ █   █▄▄ █▀█ █▀█  █ $n" "${tenue}WhatsApp de escritorio, en tinta y papel$n" '')
  for i in "${!PASOS[@]}"; do
    case "${ESTADO[i]}" in
      espera) d+=("$tenue·  ${PASOS[i]}$n") ;;
      hecho) d+=("✓  ${PASOS[i]}  $tenue${DETALLE[i]}$n") ;;
      falla) d+=("$fuerte✗  ${PASOS[i]}$n") ;;
      *)
        t=${DETALLE[i]}
        if [[ $CIEN -ge 0 ]]; then
          m=$((CIEN * 18 / 100))
          printf -v lleno '%*s' "$m" ''
          printf -v hoja '%*s' $((18 - m)) ''
          t="$n${lleno// /━}$tenue${hoja// /━}  $t"
        fi
        d+=("$fuerte${giro[CUADRO % 10]}  ${PASOS[i]}$n  $tenue$t$n")
        ;;
    esac
  done
  while [[ ${#d[@]} -lt $((ALTO - 2)) ]]; do d+=(''); done
  d+=("${DICE:+«$DICE»}" '')
  local todo=$ABAJO
  for ((i = 0; i < ALTO; i++)); do todo+=$'\e[2K  '"${DIBUJO[$1,$i]}   ${d[i]}$n"$'\n'; done
  printf '%s' "$todo"
  ABAJO=$'\e['"${ALTO}A"
  CUADRO=$((CUADRO + 1))
}
paso() {
  if [[ $ACTUAL -ge 0 ]]; then ESTADO[ACTUAL]=hecho; fi
  ACTUAL=$((ACTUAL + 1)) CIEN=-1
  ESTADO[ACTUAL]=ahora
  if [[ -z "$VISUAL" ]]; then echo "${PASOS[ACTUAL]}…"; return; fi
  # Un instante, para que se alcance a leer.
  if [[ $ACTUAL -gt 0 ]]; then pinta quieto; sleep 0.12; return; fi
  local i
  for i in 0 1 0 1 0; do pinta "saluda$i"; sleep 0.14; done
}
# Espera al programa que corre por detrás; $1 pone al día el detalle.
corriendo() {
  local r=0
  while kill -0 "$HIJO" 2>/dev/null; do
    if [[ -n "$VISUAL" ]]; then
      "$1"
      pinta "corre$((CUADRO % 4))"
    fi
    sleep 0.1
  done
  wait "$HIJO" || r=$?
  HIJO=''
  return "$r"
}
celebra() {
  if [[ $ACTUAL -ge 0 ]]; then ESTADO[ACTUAL]=hecho; fi
  DICE=$1
  [[ -n "$VISUAL" ]] || return 0
  local i
  for i in 1 0 1 0 1; do pinta "feliz$i"; sleep 0.16; done
}
falla() {
  if [[ -n "$VISUAL" ]]; then
    if [[ $ACTUAL -ge 0 ]]; then ESTADO[ACTUAL]=falla; fi
    DICE='idk qué pasó. Abajo te digo lo que sé.'
    pinta falla
  fi
  printf '%s\n' "$*" | sed 's/^/  /' >&2
  exit 1
}

# ── Lo que hace ──────────────────────────────────────────────────────────

# El 2> va antes que el <: si el archivo aún no existe, bash también se calla.
# «23,4 MB», sin decimales de verdad porque bash no tiene.
megas() { M="$(($1 / 1000000)),$(($1 / 100000 % 10))"; }
mira_descarga() {
  local hay total
  hay=$(wc -c 2>/dev/null <"$BAJANDO") || hay=0
  # Con las redirecciones de GitHub llegan varias cabeceras: vale la última.
  total=$(tr -d '\r' 2>/dev/null <"$TEMPORAL/cabeceras" | awk 'tolower($1) == "content-length:" { n = $2 } END { print n + 0 }') || total=0
  megas "$hay"; DETALLE[ACTUAL]="$M MB"
  # Las redirecciones también traen medida, pero de unos pocos bytes.
  if [[ $total -gt 100000 && $hay -le $total ]]; then
    CIEN=$((hay * 100 / total))
    megas "$total"; DETALLE[ACTUAL]="$CIEN%  ${DETALLE[ACTUAL]% MB} de $M MB"
  fi
}
mira_compilacion() {
  local l
  l=$(tail -n 1 "$TEMPORAL/cargo" 2>/dev/null) || l=''
  l=${l#"${l%%[![:space:]]*}"}
  DETALLE[ACTUAL]=${l:0:26}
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
      empieza "Quitar IDKChat"
      DICE='¿Fue algo que dije?'
      paso
      rm -f -- "$bin" "$acceso" "$icono" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/idkchat.desktop"
      ESTADO[0]=hecho DICE='Bueno. Aquí estaré, durmiendo.'
      pinta duerme
      echo "  Quitado. Tus datos siguen en ${datos/#"$HOME"/\~}/idkchat-rs"
      return ;;
    "") ;;
    *) falla "Uso: instalar.sh [--quitar]" ;;
  esac

  local aqui="" programa dibujo p
  # Por una tubería no hay archivo: entonces se baja.
  if [[ -f "${BASH_SOURCE[0]:-}" ]]; then
    aqui=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
  fi
  TEMPORAL=$(mktemp -d)
  if [[ -n "$aqui" && -f "$aqui/app/Cargo.toml" ]]; then
    empieza "Revisar tu equipo" "Compilar" "Instalar"
    DICE='Hola. Soy IDK. Vamos a instalar esto.'
    paso
    command -v cargo >/dev/null || falla "Falta Rust. En CachyOS: sudo pacman -S --needed rustup base-devel && rustup default stable"
    DICE='Esto tarda. ¿Cuánto? idk.'
    paso
    if [[ -n "$VISUAL" ]]; then
      (cd -- "$aqui" && exec cargo build --release --locked) >"$TEMPORAL/cargo" 2>&1 </dev/null &
      HIJO=$!
      corriendo mira_compilacion || falla "No compiló:"$'\n'"$(tail -n 25 "$TEMPORAL/cargo")"
      DETALLE[ACTUAL]=''
    else
      (cd -- "$aqui" && cargo build --release --locked)
    fi
    programa="$aqui/target/release/idkchat"
    dibujo="$aqui/app/recursos/icono.png"
  else
    empieza "Revisar tu equipo" "Bajar IDKChat" "Comprobar que llegó bien" "Instalar"
    DICE='Hola. Soy IDK. Vamos a instalar esto.'
    paso
    [[ "$(uname -sm)" == "Linux x86_64" ]] || falla "Solo hay versión para Linux de 64 bits (x86_64), y esto es $(uname -sm)."
    for p in curl tar sha256sum; do
      command -v "$p" >/dev/null || falla "Falta $p."
    done
    local origen="${IDKCHAT_ORIGEN:-https://github.com/prolukyj-maker/IDKChat/releases/latest/download}"
    local paquete=idkchat-linux-x86_64.tar.gz
    DICE='¿Cuánto falta? idk. Mira la barra.'
    paso
    for p in SHA256SUMS "$paquete"; do
      BAJANDO="$TEMPORAL/$p"
      curl -fsSL --retry 2 --connect-timeout 20 --speed-limit 500 --speed-time 40 -D "$TEMPORAL/cabeceras" -o "$BAJANDO" "$origen/$p" 2>"$TEMPORAL/error" </dev/null &
      HIJO=$!
      corriendo mira_descarga || falla "No se pudo bajar $p. Revisa la conexión y vuelve a intentarlo."$'\n'"$(cat "$TEMPORAL/error")"
    done
    megas "$(wc -c <"$TEMPORAL/$paquete")"
    DETALLE[ACTUAL]="$M MB"
    DICE='Confío, pero reviso.'
    paso
    (cd -- "$TEMPORAL" && grep -F "  $paquete" SHA256SUMS | sha256sum -c --quiet -) >/dev/null 2>&1 || falla "La descarga llegó dañada: no se instaló nada."
    tar -xzf "$TEMPORAL/$paquete" -C "$TEMPORAL" --no-same-owner idkchat idkchat.png
    programa="$TEMPORAL/idkchat"
    dibujo="$TEMPORAL/idkchat.png"
    # Se prueba antes de cambiar el que ya hubiera.
    "$programa" --version >/dev/null 2>&1 || falla "El programa no arranca en este sistema: hace falta glibc 2.35 o más nueva (Ubuntu 22.04, Debian 12, Fedora 36…). No se cambió nada."
  fi

  DICE='Ya casi.'
  paso
  mkdir -p -- "$(dirname "$bin")" "$(dirname "$acceso")" "$(dirname "$icono")"
  # Al lado y luego de golpe: un corte no deja el programa a medias.
  NUEVO="$bin.nuevo"
  install -m755 -- "$programa" "$NUEVO"
  mv -f -- "$NUEVO" "$bin"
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
  celebra 'Listo. No sé cómo, pero funcionó.'
  if [[ ${#falta[@]} -gt 0 ]]; then
    echo "  Para oír audios, ver videos y grabar notas de voz falta: ${falta[*]}"
    echo "    $(con_que)"
  fi
  echo "  Abre IDKChat desde el menú o con: ${bin/#"$HOME"/\~}"
  echo "  Si ya estaba abierto, elige Salir y ábrelo otra vez."
}

principal "$@"
