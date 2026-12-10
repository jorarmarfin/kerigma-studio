# ADR 0002 — Composición y escenas

**Estado:** provisional · **Fecha:** 2026-12-10

## Decisión
`compositor` con una entrada por fuente; la escena cambia `alpha` de los pads y `silent` de `textoverlay` sin reiniciar.

## Motivo y consecuencias
Probado en caliente con grabación y dos destinos. Pendiente: fuentes que se agregan o quitan en ejecución, imagen/logo, pantalla (`ximagesrc` en X11, portal en Wayland) y composición en GPU.
