# P1 — estado (2026-12-10)

## Hecho y probado (Ubuntu, fuente de prueba, receptor local)
Vista previa, cuatro escenas (la 4 es pantalla con la cámara en una esquina, monitor o
ventana, solo X11; probada en un servidor X anidado, grabando desde la interfaz), confirmación antes de emitir, emisión, grabación
simultánea, silencio por teclado con aviso, detener ambas y MKV legible. Título, nombre del invitado, texto del aviso y logo
(PNG/JPG, elegido por diálogo, a escala, máximo 240x120).

## Hecho sin probar desde la interfaz
Selección de cámara/micrófono reales, cambio de codificador, medidor con voz,
«Quitar logo», confirmación al cerrar la ventana, captura de un segundo monitor.

## Falta
Fuente de imagen, pantalla en Wayland y Windows, composición (posición, tamaño, recorte),
crear/duplicar escenas, ganancia, atajos configurables, persistencia en SQLite
(hoy `localStorage`, sin claves), eventos `destination:state`, `recording:state`,
`engine:state` y `engine:error` por separado, instalador y Windows.
