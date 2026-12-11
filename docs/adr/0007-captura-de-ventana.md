# ADR 0007 — Captura de ventana con x11rb

**Estado:** aceptado (2026-12-10)

## Contexto
Con `ximagesrc xid=…`, cerrar la ventana capturada produce `BadWindow` y Xlib
termina el proceso entero: en directo tumbaría el estudio (comprobado).

## Decisión
Leer la ventana con `x11rb` (`GetImage` + puntero con XFixes) e inyectar los
cuadros en la captura aislada del ADR 0006. Los errores de X son valores: la
imagen queda en negro y se avisa. Una ventana cerrada no se reintenta, porque su
número puede pasar a otra. Las ventanas no se recuerdan entre sesiones.

Los monitores siguen con `ximagesrc`.

## Consecuencias
- Cada cuadro viaja por el socket X (sin memoria compartida): más CPU.
- Probado en GNOME: tapada, redimensionada, minimizada y cerrada.
- Wayland y Windows necesitan otra implementación.
