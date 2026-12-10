# ADR 0004 — Grabación

**Estado:** aceptada · **Fecha:** 2026-12-10

## Decisión
Matroska, como una salida más; no se sobrescriben archivos.

## Motivo y consecuencias
MKV tolera cortes mejor que MP4 sin fragmentar. Pendiente: probar recuperación ante cierre abrupto, aviso de espacio en disco y remux a MP4.
