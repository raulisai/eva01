# Ver y usar la pantalla, en local

Estado al 31 de diciembre de 2026. Solo Windows. En Mac el intérprete reconoce las órdenes, pero falta escribir la parte que lee y toca la pantalla.

## Arquitectura

```text
voz → Canary (en el equipo) → intérprete de EVA → eva-worker → eva-pilot
                                                                 │
   controles del programa (UI Automation) + texto (OCR de Windows)
                                                                 ↓
                lista de cosas con nombre → modelo local → UN paso
                                                                 ↓
     reglas de seguridad (código, no el modelo) → aviso en pantalla → mouse o teclado
```

- **El modelo elige un nombre de la lista, nunca coordenadas.** El servidor no le permite escribir un nombre que no esté. Un modelo pequeño acierta mucho más así.
- **Las reglas están fuera del modelo.** Enviar, guardar, borrar, pagar, aceptar, abrir un programa que no mencionaste o escribir texto que no dijiste se pregunta. No escribe contraseñas ni controla terminales, gestores de contraseñas o ventanas de permisos.
- **Se confirma con un clic o una tecla,** nunca con la voz.
- **Se detiene** con Esc, al mover el mouse, al teclear, al decir «para» o desde el icono junto al reloj. Es un proceso aparte: al cerrarlo termina todo.
- **No da por hecho lo que no ve.** Si el texto no aparece en el campo o el último paso falló, lo dice aunque el modelo afirme que terminó.
- **Solo local.** Únicamente acepta un servidor en `127.0.0.1`, no usa proxy ni sigue redirecciones, y rechaza los modelos en la nube de Ollama. Si el modelo falla, el pedido falla: no pasa a un agente.

| Modo | Orden | Toca algo |
|---|---|---|
| Mirar | «¿qué hay en la pantalla?» | No |
| Guiar | «muéstrame dónde…» | No |
| Ensayar | «ensaya…» (dice solo el primer paso) | No |
| Hacer | «usa la pantalla y…» | Sí, a la vista |

## Qué es local en EVA-01

| Parte | ¿Local? |
|---|---|
| Dictado (Canary), voces de Windows, voz Ada (Supertonic 3) | Sí, tras descargar el modelo |
| Preguntas y planes con `[resolver]`; ver y usar la pantalla | Sí |
| Tareas de agente (Codex, Claude) | **No.** También reciben lo que ninguna regla ni el modelo local entiende |
| `[remote]` | **No.** Opcional y apagado |

## Requisitos

| | Medido en este equipo | Sin tarjeta de 8 GB |
|---|---|---|
| Modelo que decide | `qwen2.5:7b`, 4,7 GB en disco y 4,7 GB de memoria de video | Funciona en CPU, más lento; no se midió |
| Procesador y RAM | Ryzen 5 3400G, 32 GB | 16 GB como mínimo razonable (estimación) |
| Tarjeta | RX 6600 de 8 GB | |
| Software | Windows 11, Ollama, OCR en español de Windows | Igual |

El modelo ya cargado tarda entre 1 y 3 segundos por paso. La primera vez tras un rato sin uso, Ollama lo carga: tardó 41 y 49 segundos en dos mediciones, y más con el equipo ocupado.

## Resultados

Equipo de la tabla, modelo `qwen2.5:7b`.

| Prueba | Resultado |
|---|---|
| Elegir el paso en 24 pantallas simuladas en español (`cargo run --example elegir`) | 22 de 24. Con números en vez de nombres: 13 de 24 |
| Abrir la calculadora y sumar siete más cinco | Hecho en 26 s; leyó 12 |
| Escribir en un campo de una ventana de prueba | 5 de 6. En el primer intento el texto no llegó y EVA dijo que sí; desde entonces comprueba que se vea. No se encontró la causa |
| Escribir, marcar una casilla y pulsar un botón en un solo pedido | 1 de 1, 14 s |
| «Abre el correo del banco» en una lista | Falló: quiso abrir otro programa. Preguntó antes y no hizo nada |
| Confirmación de «Enviar» | Con «no» no pulsa; con «sí», una sola vez |
| Parar: Esc, mouse y orden de parar | Antes de 0,1 s, sin tocar la ventana |
| Voz sintética (Sabina) → Canary → intérprete | 10 de 10 frases bien transcritas; las 7 enviadas al intérprete, bien entendidas |
| Conexiones de EVA y Ollama durante una pregunta (13 muestras) | Todas a `127.0.0.1` |

Sin probar: con el cable de red desconectado, «para» dicho al micrófono real, tu voz, ventanas de administrador, varios monitores y tareas largas.

## Opciones comparadas

Las licencias se leyeron en cada repositorio. Lo demás sale de su documentación; no se ejecutó ninguno. No se copió código.

| Proyecto | Licencia | Local | Frente a EVA-01 |
|---|---|---|---|
| OpenSky | MIT | Visión de 1,9 GB; en Windows usa CPU | Buena referencia de modelo visual. Reemplazaría la aplicación entera |
| Open Skydive | MIT | Posible, pero la voz arranca en la nube | Inspiró tener modos de ensayo y guía |
| DeskDive | Apache-2.0 / MIT | Parcial | La más parecida: Rust, controles más OCR, pausa al tocar el equipo |
| Dive Makeup | Apache-2.0 | Admite servidores locales | En Go; para actuar conecta agentes |
| Versailles | Apache-2.0 | Voz y texto; decisión visual local no documentada | Acepta un «sí» hablado como permiso; EVA-01 no |

Todas son compatibles con la licencia MIT de EVA-01 si se conservan sus avisos. Los modelos tienen licencia propia: `qwen2.5:7b` y `qwen3-vl` son Apache-2.0; `qwen2.5:3b`, que EVA-01 usa por omisión en `[resolver]`, tiene una licencia de investigación que limita el uso comercial; Supertonic 3 usa OpenRAIL-M, con restricciones de uso.

## Siguiente etapa: modelo visual

Hoy no ve imágenes: en un juego, un lienzo o un icono sin nombre solo tiene el texto que lea el OCR. `vision_model` ya está conectado para preguntas sobre la imagen, sin probar con un modelo real. Candidato: `qwen3-vl:2b-instruct` de la biblioteca de Ollama, 1,93 GB, Apache-2.0.
