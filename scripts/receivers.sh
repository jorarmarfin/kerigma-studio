#!/usr/bin/env bash
# Dos receptores RTMP locales (MediaMTX) en 1935 y 1936. Uso: receivers.sh up|down
set -euo pipefail
IMAGE=bluenviron/mediamtx:1
for n in 1 2; do
  name=kerygma-rx$n
  case "${1:-up}" in
    up) docker run -d --rm --name "$name" -p "127.0.0.1:$((1934 + n)):1935" "$IMAGE" >/dev/null ;;
    down) docker rm -f "$name" >/dev/null 2>&1 || true ;;
    *) echo "uso: $0 up|down" >&2; exit 1 ;;
  esac
done
