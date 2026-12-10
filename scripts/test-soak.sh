#!/usr/bin/env bash
# Prueba de estabilidad: ruido 720p30 a archivo y dos receptores locales.
# Muestrea memoria y CPU y compara el final del audio y del vídeo grabados.
# Usa puertos propios (1945, 1946). Uso: test-soak.sh [minutos] [encoder]
set -euo pipefail
cd "$(dirname "$0")/.."
minutes=${1:-60}
encoder=${2:-x264}
dir=out/soak-$(date +%Y%m%d-%H%M%S)
mkdir -p "$dir"
cargo build -q --release
cp target/release/kerygma-cli "$dir/kerygma-cli"

cleanup() { docker rm -f kerygma-soak1 kerygma-soak2 >/dev/null 2>&1 || true; }
trap cleanup EXIT
cleanup
for n in 1 2; do
  docker run -d --rm --name kerygma-soak$n -p 127.0.0.1:$((1944 + n)):1935 bluenviron/mediamtx:1 >/dev/null
done
sleep 2

"$dir/kerygma-cli" --noise --encoder "$encoder" --record "$dir/soak.mkv" \
  --rtmp rtmp://127.0.0.1:1945/live/a --rtmp rtmp://127.0.0.1:1946/live/b \
  --scene-every 60 --duration $((minutes * 60)) </dev/null 2>"$dir/cli.log" &
pid=$!

echo "segundos,rss_kb,cpu_pct" >"$dir/recursos.csv"
start=$SECONDS
while kill -0 $pid 2>/dev/null; do
  sleep 15
  sample=$(ps -o rss=,%cpu= -p $pid) || break
  echo "$((SECONDS - start)) $sample" | awk -v OFS=, '{print $1,$2,$3}' >>"$dir/recursos.csv"
done
status=0
wait $pid || status=$?

last_pts() {
  ffprobe -v error -select_streams "$1" -show_entries packet=pts_time -of csv=p=0 "$dir/soak.mkv" | tail -1
}
{
  echo "carpeta=$dir encoder=$encoder minutos=$minutes salida=$status"
  tail -6 "$dir/cli.log"
  echo "mensajes de fallo: $(grep -cE 'reconectando|reintentando' "$dir/cli.log" || true)"
  echo "último pts vídeo=$(last_pts v) audio=$(last_pts a)"
  ffprobe -v error -show_entries format=duration,size,bit_rate -of compact "$dir/soak.mkv"
  # El primer 10% es calentamiento.
  awk -F, 'NR>1 {r[++n]=$2; c+=$3} END {s=int(n/10)+1; printf "rss tras calentar=%d KB final=%d KB cpu media=%.0f%%\n", r[s], r[n], c/n}' "$dir/recursos.csv"
} | tee "$dir/resumen.txt"
rm "$dir/kerygma-cli"
