# ADR 0001 — Encoder

**Estado:** aceptada · **Fecha:** 2026-12-10

## Decisión
x264 por defecto (veryfast, zerolatency, GOP 2 s). NVENC y VAAPI opcionales con `--encoder`. QSV excluido.

## Motivo y consecuencias
En el equipo de desarrollo `qsvh264enc` aborta el proceso, así que la existencia del plugin no basta: cualquier autodetección futura debe probar el encoder en un proceso aparte. Falta comparar calidad y consumo con vídeo real.
