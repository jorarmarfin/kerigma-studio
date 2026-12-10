# ADR 0006 — Captura aislada

**Estado:** aceptada · **Fecha:** 2026-12-10

## Decisión
Cámara y micrófono corren en pipelines propios y entregan al motor por `appsrc`,
con reloj y base de tiempo compartidos. El audio pasa por `audiomixer` junto a
una pista de silencio; el vídeo cae a negro tras 1 s sin datos.

## Motivo y consecuencias
Un error del dispositivo ya no detiene la codificación. Se reintenta con espera
2-4-8-10 s. El motor añade 200 ms de latencia para absorber la entrega. La
sincronía audio/vídeo con dispositivos reales aún no está medida.
