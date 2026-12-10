# ADR 0003 — Preview

**Estado:** aceptada para P1 · **Fecha:** 2026-12-10

## Decisión
MJPEG 640x360 a 15 fps servido en `127.0.0.1`, puerto efímero y ruta con token
aleatorio; la interfaz lo muestra con un `<img>`. La rama descarta fotogramas
antes que frenar la codificación.

## Motivo y consecuencias
Sin imágenes por IPC ni superficie nativa dentro de la ventana web, y portable a
Windows en principio (sin probar allí). Cuesta una codificación JPEG extra, aún
no medida. El preview no refleja la calidad real de la emisión.
