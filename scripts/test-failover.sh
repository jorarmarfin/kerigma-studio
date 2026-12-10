#!/usr/bin/env bash
# Tumba el receptor 2 en plena emisión y lo levanta de nuevo.
# El destino 1 y la grabación no deben descartar frames. Uso: test-failover.sh [carpeta]
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-out}
mkdir -p "$out"
stamp=$(date +%Y%m%d-%H%M%S)
./scripts/receivers.sh down
./scripts/receivers.sh up
trap './scripts/receivers.sh down' EXIT
sleep 2
cargo build -q
./target/debug/kerygma-cli --record "$out/failover-$stamp.mkv" \
  --rtmp rtmp://127.0.0.1:1935/live/a --rtmp rtmp://127.0.0.1:1936/live/b \
  --duration 45 </dev/null 2>"$out/failover-$stamp.log" &
cli=$!
sleep 12
docker rm -f kerygma-rx2 >/dev/null
sleep 12
docker run -d --rm --name kerygma-rx2 -p 127.0.0.1:1936:1935 bluenviron/mediamtx:1 >/dev/null
wait $cli
cat "$out/failover-$stamp.log"
