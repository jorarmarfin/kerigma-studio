#!/usr/bin/env bash
# Diagnóstico de solo lectura. Un plugin "OK" solo indica que existe: los
# encoders se prueban codificando de verdad, en un proceso aparte.
set -uo pipefail
. /etc/os-release
echo "$PRETTY_NAME | kernel $(uname -r) | sesión ${XDG_SESSION_TYPE:-?}"
for c in rustc cargo node gst-launch-1.0 docker; do
  command -v "$c" >/dev/null && "$c" --version 2>&1 | head -1 || echo "$c NO"
done
echo "== plugins"
for e in v4l2src pulsesrc pipewiresrc ximagesrc compositor textoverlay avenc_aac h264parse flvmux matroskamux rtmp2sink; do
  gst-inspect-1.0 "$e" >/dev/null 2>&1 && echo "$e OK" || echo "$e NO"
done
echo "== encoders (codificando 60 frames)"
for e in x264enc nvh264enc vah264enc qsvh264enc; do
  timeout 20 gst-launch-1.0 -q videotestsrc num-buffers=60 \
    ! video/x-raw,width=1280,height=720,framerate=30/1 ! videoconvert ! "$e" ! fakesink >/dev/null 2>&1 \
    && echo "$e OK" || echo "$e FALLA"
done
echo "== cámaras"
ls /dev/v4l/by-id/ 2>/dev/null || echo "ninguna"
echo "== micrófonos"
pactl list short sources 2>/dev/null | awk '!/monitor/{print $2}'
