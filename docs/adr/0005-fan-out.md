# ADR 0005 — Fan-out

**Estado:** aceptada · **Fecha:** 2026-12-10

## Decisión
Se codifica una vez; los `appsink` entregan paquetes a un pipeline GStreamer independiente por salida (`appsrc` → muxer → sink), en lugar de ramas de un `tee`.

## Motivo y consecuencias
El error de un destino queda en su propio bus. Cola acotada a 3 s; si se llena se descarta hasta el siguiente keyframe. Reconexión con espera 1-2-4-8-10 s. Cada salida empieza en un keyframe con tiempos desde cero.
