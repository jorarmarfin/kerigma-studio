#!/usr/bin/env bash
# Prueba local de Kerygma Studio. No publica nada en internet.
#
#   ./run.sh app        aplicación de escritorio
#   ./run.sh            motor en terminal, fuente sintética
#   ./run.sh camara     webcam y micrófono reales
#
# Abre una ventana con lo que recibe el destino 1 y graba en out/.
# En esta terminal: 1, 2, 3 (escenas), m (silenciar), q (salir); cada una con Enter.
#
# Variables: CAMERA=/dev/videoN  MIC=<fuente de pactl>  PREVIEW=0
set -euo pipefail
cd "$(dirname "$0")"

mode=${1:-sintetico}
[ $# -gt 0 ] && shift
if [ "$mode" = app ]; then
  cd apps/desktop
  [ -d node_modules ] || npm ci
  exec npm run tauri dev
fi
source_args=()
case "$mode" in
  sintetico) ;;
  camara)
    camera=${CAMERA:-$(find /dev/v4l/by-id -name '*-video-index0' 2>/dev/null | head -1)}
    [ -n "$camera" ] || { echo "No se encontró ninguna cámara." >&2; exit 1; }
    source_args=(--camera "$camera" --mic "${MIC:-default}")
    ;;
  *) echo "uso: $0 [app|sintetico|camara] [opciones de kerygma-cli]" >&2; exit 1 ;;
esac

cargo build -q --release
mkdir -p out

viewer=
cleanup() {
  [ -n "$viewer" ] && kill "$viewer" 2>/dev/null || true
  ./scripts/receivers.sh down
}
trap cleanup EXIT
./scripts/receivers.sh down
./scripts/receivers.sh up

if [ "${PREVIEW:-1}" = 1 ] && command -v ffplay >/dev/null; then
  (
    sleep 5
    exec ffplay -loglevel error -fflags nobuffer -window_title "Kerygma - destino 1" \
      -x 960 -y 540 rtmp://127.0.0.1:1935/live/a </dev/null
  ) &
  viewer=$!
fi

file=out/prueba-$(date +%Y%m%d-%H%M%S).mkv
./target/release/kerygma-cli "${source_args[@]}" --record "$file" \
  --rtmp rtmp://127.0.0.1:1935/live/a --rtmp rtmp://127.0.0.1:1936/live/b "$@"
echo "Grabación: $file"
