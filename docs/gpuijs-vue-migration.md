> Archivo histórico. La aplicación actual usa [Vue y WebView](ui-components.md).

# Plan de migración a Vue + Tailwind + gpuijs

Estado: el slice Vue ya cubre el shell visual, canvas avanzado, efectos,
patchbay, grabación, vídeo, persistencia principal y el primer slice real de
relay (host/cliente, PIN/QR, discovery, sesiones, trusted peers, cancelación,
reconexión automática y negociación modo/dirección cuando el backend nativo lo
soporta). Todavía no debe considerarse sustitución completa de Slint:
validación en vivo, tray Linux y empaquetado multiplataforma siguen
pendientes; Windows ya tiene una validación nativa inicial contra el backend
demo. La internacionalización runtime ya usa los catálogos canónicos de
Rust en inglés/español/francés.

## Estado actual del slice

Ya existe una implementación funcional en esta rama:

- `crates/pw-graph-ui-protocol`: contrato serializable con IDs de grafo como
  strings para no perder precisión en JavaScript.
- `crates/pw-graph-ui-service`: servicio local WebSocket/JSON con backend demo
  o vivo. Expone grafo, volumen/mute, efectos, grabadores, patchbay con
  reconciliación persistente, vídeo/captura/preview, apariencia de nodos,
  posiciones, preferencias de configuración y relay host/cliente con PIN/QR,
  discovery, sesiones, enrollment, trusted peers, endpoints de envío/recepción,
  playback local con gain/mute/meters, cancelación de intentos, reconexión de
  trusted peers y conmutación modo/dirección en dos fases.
- `apps/desktop`: app Vue 3 + Pinia + Tailwind con iteración Vite en navegador
  y entrada nativa gpuijs.
- Canvas con pan, zoom, selección múltiple/box-select, arrastre de nodos,
  conexión y reconexión de extremos, modo easy-connect, historial undo/redo,
  volume/mute, minimapa, filtro por medio y búsqueda.
- Shell con navigation rail, status bar, tooltips, toast, atajos y diálogos de
  preferencias, historial, shortcuts, efectos/vídeo, apariencia, diagnósticos,
  relay y preview de vídeo.

Persistencia implementada en el servicio:

- `Ctrl+S` guarda posiciones usando claves estables de nodo (`node_layout_key`),
  zoom, filtros, escalas de texto, opciones de patchbay y preferencias de
  grabación.
- El panel de apariencia persiste nombre/color/collapse por clave estable, no
  por ID transitorio.
- Los perfiles patchbay pueden guardarse/cargarse desde la UI y las reglas se
  pueden añadir, editar, fijar y eliminar. `addPatchbayRule`/`setPatchbayRule`
  resuelven endpoints vivos por nombre y guardan selectores estables; errores
  de endpoint usan claves `status.*` traducibles en la UI.

La UI ya mitiga dos fallos upstream mientras gpuijs los corrige: Shortcuts
fuerza focus explícito además de `autofocus`, y el editor de reglas Patchbay se
mueve al inicio ocultando temporalmente secciones no esenciales para no depender
del scroll nativo roto.

Performance ya tiene un modo de estrés reproducible:
`qpwgraph-ui-service --demo --demo-nodes 100|500`. El canvas Vue aplica
viewport culling para nodos/links y en navegador 500 nodos quedó alrededor de
60 fps en pan/zoom; gpuijs nativo sobrevive 500 nodos, aunque repaint,
compositing y scrolling nativo siguen bloqueados upstream.

Restos conocidos antes de borrar Slint:

1. Relay ya tiene endpoints/playback, UI avanzada por tabs, cancelación,
   reconexión automática con backoff/candidatos rechazados, hotplug USB y
   negociación modo/dirección en dos fases, pero falta validarlo contra
   PipeWire/Windows vivo. Demo no emula pairing de red.
2. Recovery de recordings, recent files y file pickers de patchbay/recording ya
   están expuestos; patchbay diagnostics incluye contadores/warnings/detalle de
   reconcile. i18n runtime ya retraduce la superficie principal sin recargar,
   comparte los JSON canónicos con Rust y cubre los estados visibles de
   patchbay/relay/canvas en español y francés; algunos errores textuales que
   llegan desde backends externos o enums de diagnóstico pueden seguir en
   inglés. Los diagnósticos de identidad de nodo, efectos y patchbay ya se
   generan en el servicio backend con selector resolution/metadata completos
   en vez de usar solo resúmenes locales. Empaquetado sigue incompleto. Atajos
   ya están en `shortcuts.ts` testeable;
   el menú Linux ya usa `Menu.mountApplicationMenu` de gpuijs y cambia de
   idioma en runtime junto con la app; el tray ya usa la nueva API `Tray`,
   aunque el tray real requiere validación Linux en un escritorio con
   StatusNotifierHost. Windows ya pasó una validación runtime inicial del
   grafo con backend demo y del close-to-tray portable; DPI y empaquetado
   multiplataforma final siguen pendientes.
3. La publicación npm de gpuijs sigue siendo un bloqueo de plataforma: los
   hosts Windows ya compilan/empaquetan en CI, pero el paquete publicado
   antiguo no los incluye y el desarrollo Windows requiere enlazar el checkout
   local de gpuijs.

Desarrollo local:

```sh
cargo run -p pw-graph-ui-service -- --demo
# estrés reproducible de renderizado:
cargo run -p pw-graph-ui-service -- --demo --demo-nodes 500
# backend vivo Linux (requiere dependencias PipeWire compatibles):
cargo run -p pw-graph-ui-service --features pipewire
cd apps/desktop
bun install --os='*'  # workaround de desarrollo si se usa el checkout local gpuijs
bun run dev:web       # navegador/Vite
bun run dev:native    # gpuijs, cuando el host npm esté disponible
```

En Linux, gpuijs ya puede instalarse desde una revisión Git pineada con host y
CLI sincronizados. Para desarrollo en este repo también vale un checkout local:
compila su host, enlaza su paquete JS local para que el protocolo coincida con
ese host y exporta `GPUIJS_HOST`:

```sh
cd /ruta/a/gpuijs
bun scripts/install-from-git.ts --git "$(git remote get-url origin)" --rev "$(git rev-parse HEAD)"
# alternativa de desarrollo: cargo build
cd /ruta/a/qpwgraph-rs/apps/desktop
ln -sfn /ruta/a/gpuijs/js node_modules/@gpuijs/core
env GPUIJS_HOST=/ruta/a/gpuijs/target/debug/gpuijs bun x gpuijs dev .
```

El enlace local es solo un workaround de desarrollo; la instalación pineada es
la vía preferida mientras no exista un paquete npm Linux publicado.

Los bloqueos confirmados de gpuijs están documentados en
[`gpuijs-upstream-issues.md`](./gpuijs-upstream-issues.md). Los blockers de
startup/grid/eventos fueron corregidos en gpuijs; siguen abiertos
[#32](https://github.com/nglmercer/gpuijs/issues/32),
[#47](https://github.com/nglmercer/gpuijs/issues/47),
[#52](https://github.com/nglmercer/gpuijs/issues/52),
[#53](https://github.com/nglmercer/gpuijs/issues/53),
[#55](https://github.com/nglmercer/gpuijs/issues/55),
[#56](https://github.com/nglmercer/gpuijs/issues/56),
[#57](https://github.com/nglmercer/gpuijs/issues/57),
[#58](https://github.com/nglmercer/gpuijs/issues/58) y
[#59](https://github.com/nglmercer/gpuijs/issues/59).

## Objetivo

Reemplazar la interfaz Slint de `qpwgraph-rs` por una interfaz escrita en Vue 3
y Tailwind CSS, renderizada nativamente por gpuijs, sin mover la lógica de audio
en tiempo real a JavaScript.

El resultado esperado es poder iterar la UI con el flujo habitual de frontend:

```text
Vue SFC + Tailwind + Vite en navegador para iteración rápida
                         +
              gpuijs para validación nativa
                         +
       Rust conserva PipeWire/ALSA/Windows Audio, efectos,
       patchbay, relay, grabación, vídeo y persistencia
```

## Hallazgos que condicionan el plan

1. **La UI actual no es solo `.slint`.** Hay unas 3.800 líneas de Slint, pero
   también unas 21.000 líneas Rust en `crates/pw-graph-slint/src` que mezclan
   coordinación de aplicación, proyección de modelos, acciones, eventos,
   atajos, relay, efectos, grabación, vídeo e internacionalización.
2. **`pw-graph-app-core` ya es la frontera correcta**, pero hoy no contiene
   toda la orquestación que una segunda UI necesita. Gran parte vive en
   `src/bridge/`. Migrar la UI sin extraer esa capa produciría una segunda
   copia de la lógica.
3. **gpuijs soporta Vue 3 y Tailwind v4**, compila `.vue` y su host compila en
   Linux, macOS y Windows. Los paquetes npm Linux/Windows todavía no están
   publicados; en Windows el transporte ya usa named pipes y la validación
   nativa inicial funciona, aunque upstream mantiene gaps de presentación,
   scrolling y algunos casos SVG/DOM.
4. **gpuijs no ejecuta Vite como servidor de desarrollo.** El CLI usa Bun para
   empaquetar y Tailwind CLI para CSS, aunque reproduce convenciones de Vite
   (estructura `src/main.ts`, imports CSS, SVG como componente, orden de
   cascada). Por eso el plan usa Vite para iteración en navegador y gpuijs para
   ejecución nativa. Hacer HMR dentro de gpuijs sería una mejora posterior en
   gpuijs, no un requisito del primer corte.
5. **El canvas es el componente de mayor riesgo.** Hoy Rust posee geometría e
   hit-testing (`src/canvas.rs`). Para iterar la UI cómodamente, la geometría de
   interacción debe pasar a TypeScript/Vue; Rust solo debe seguir siendo la
   fuente autoritativa del grafo, posiciones persistidas y comandos.

## Arquitectura objetivo

```text
┌──────────────────────── proceso Vue/Bun ────────────────────────┐
│ apps/desktop                                                     │
│  Vue 3 + Pinia + Tailwind                                        │
│  cliente del protocolo qpwgraph                                  │
│  canvas, paneles, diálogos, atajos, estado visual efímero         │
└──────────────┬──────────────────────────────────────────────────┘
               │ DOM ops/eventos nativos
               ▼
┌──────────────────────── gpuijs host Rust ───────────────────────┐
│ ventanas, input, CSS, layout, render GPU, menús y diálogos       │
└──────────────────────────────────────────────────────────────────┘

               │ WebSocket/JSON-RPC local, comandos y eventos
               ▼
┌──────────────────────── qpwgraph-rs service ────────────────────┐
│ pw-graph-app-core + backend + command + patchbay + config        │
│ PipeWire/ALSA/Windows Audio, efectos, relay, grabación, vídeo     │
└──────────────────────────────────────────────────────────────────┘
```

La aplicación tiene tres procesos en desarrollo nativo: host gpuijs, app Bun y
servicio Rust. Es aceptable durante la migración porque desacopla la UI y
permite probarla también en navegador. Si el coste operativo resulta alto, la
fase final evaluará incrustar el núcleo de qpwgraph-rs como extensión del host
gpuijs.

### Decisión recomendada

No usar FFI directo desde Bun como primera opción. Un servicio Rust con
protocolo explícito es más seguro, testeable, portable y permite reutilizar el
mismo cliente desde:

- Vite en navegador;
- gpuijs/Bun;
- herramientas CLI y tests;
- un futuro host embebido.

## Reparto de responsabilidades

### Rust conserva

- Enumeración y mutación de grafos PipeWire/ALSA/Windows Audio/WinMM.
- Router de audio, efectos, metering, grabación, vídeo y relay.
- Undo/redo y comandos de grafo.
- Persistencia de configuración, patchbay, posiciones, nombres y colores.
- Reconciliación de patchbay y resolución de endpoints duraderos.
- Diagnósticos nativos y reportes de soporte.
- Validación de comandos y protección de invariantes.

### Vue/TypeScript pasa a poseer

- Render e interacción del canvas: pan, zoom, selección, box-select, drag,
  conexión visual, minimapa y geometría de hit-testing.
- Estado visual efímero: selección actual, filtros, paneles/diálogos abiertos,
  borradores de formularios y estado de focus.
- Presentación de nodos, puertos, enlaces, medidores, badges, menús y diálogos.
- Internacionalización de etiquetas puramente visuales, de forma incremental.
- Atajos, preservando exactamente el contrato documentado en `docs/keyboard.md`.

### Frontera explícita

Los comandos nunca deben usar índices de filas Slint. El protocolo usa IDs
duraderos serializados como strings para evitar pérdida de precisión de `u64`
en JSON:

```ts
type NodeId = string
type PortId = string
type LinkId = string

type Command =
  | { type: "graph.refresh" }
  | { type: "graph.connect"; outputPort: PortId; inputPort: PortId }
  | { type: "graph.disconnect"; link: LinkId }
  | { type: "graph.reroute"; link: LinkId; newPort: PortId }
  | { type: "graph.moveNodes"; positions: Array<{ node: NodeId; x: number; y: number }> }
  | { type: "node.setVolume"; node: NodeId; value: number }
  | { type: "node.setMuted"; node: NodeId; muted: boolean }
  | { type: "effect.create"; descriptor: string; enabled: boolean; parameters: Record<string, number> }
  | { type: "effect.setParameter"; instance: string; parameter: string; value: number }
  | { type: "patchbay.activate"; path?: string }
  | { type: "relay.host.start"; config: RelayHostConfig }

type ServerEvent =
  | { type: "graph.snapshot"; snapshot: GraphSnapshot }
  | { type: "graph.delta"; delta: GraphDelta }
  | { type: "meters"; readings: MeterReading[] }
  | { type: "effects"; state: EffectState }
  | { type: "relay"; state: RelayState }
  | { type: "recorders"; state: RecorderState[] }
  | { type: "status"; messageKey: string; params?: Record<string, string>; error?: boolean }
```

## Trabajo por fases

### Fase 0 — Congelar contratos y métricas

**PR pequeño de documentación/instrumentación.**

- Documentar la matriz de funciones actuales: grafo, patchbay, efectos, relay,
  grabación, vídeo, preferencias, historial, tray, i18n, atajos y packaging.
- Inventariar `action(...)` y callbacks de Slint y asignar cada uno a un
  comando/evento del futuro protocolo.
- Crear escenarios de aceptación con backend demo:
  - conectar/desconectar en modo Advanced;
  - conectar en Easy mode;
  - box-select y drag múltiple;
  - undo/redo;
  - activar patchbay;
  - crear/editar efecto;
  - medidores en movimiento;
  - relay host/cliente simulado.
- Registrar métricas base: tiempo de arranque, memoria, frame latency,
  sincronización de grafo y comportamiento con 100/500 nodos.

**Criterio de salida:** se puede responder “¿la nueva UI ya tiene paridad?” con
una tabla objetiva.

### Fase 1 — Extraer el controlador de aplicación de Slint

**Refactor interno, sin cambiar comportamiento visible.**

Crear/ampliar una capa framework-neutral en `pw-graph-app-core` o un crate
nuevo `pw-graph-controller`:

```text
crates/pw-graph-app-core/      composición de backends existente
crates/pw-graph-controller/    estado de aplicación y comandos, opcional
crates/pw-graph-ui-protocol/   DTOs serde compartidos, opcional pero recomendado
```

Mover desde `crates/pw-graph-slint/src/bridge/`:

- `Application` → `AppController` framework-neutral;
- `UiEvent` → comandos tipados;
- acciones de `actions.rs`;
- máquinas de estado de efectos, relay, grabación y vídeo;
- coalescing de eventos de volumen/parámetros;
- polling/pump independiente de Slint;
- proyección de snapshots.

Dejar en el shell Slint solo:

- adaptadores de callbacks Slint → comandos;
- adaptadores snapshot/proyección → `NodeRow`, `LinkRow`, `VecModel`;
- diálogos nativos, tray y ventana.

Este es el refactor más importante. Debe hacerse en varios PRs pequeños:

1. mover tipos de eventos/comandos;
2. mover selección/estado de vista no visual cuando sea necesario;
3. mover efectos;
4. mover grabación/vídeo;
5. mover relay;
6. mover patchbay/config/history;
7. introducir snapshot serializable.

No renombrar crates ni mover carpetas masivamente en los primeros PRs; eso
mezclaría churn mecánico con cambios semánticos.

**Criterio de salida:** `cargo xtask test --workspace --all-features --locked`
pasa, la UI Slint sigue funcionando y existe una proyección serializable que no
depende de tipos Slint.

### Fase 2 — Definir protocolo versionado y servicio headless

Crear `pw-graph-ui-protocol` con:

- DTOs `serde` para snapshot, comandos y eventos;
- versión de protocolo (`protocolVersion`);
- errores estructurados con código, mensaje y contexto;
- IDs duraderos en strings;
- generación de tipos TypeScript (`ts-rs`, `typeshare` o generador propio);
- contrato JSON documentado.

Añadir modo servicio:

```bash
qpwgraph-rs --service --demo --listen 127.0.0.1:49170
qpwgraph-rs --service --listen 127.0.0.1:49170
```

Recomendación inicial: WebSocket JSON-RPC local. Es portable, funciona igual en
Vite/navegador y Bun/gpuijs, y evita depender de Unix sockets en Windows. La
instancia debe escuchar solo en loopback y exigir token por sesión cuando no sea
una sesión de desarrollo local explícita.

Canales separados:

- comandos request/response;
- eventos de estado;
- stream de meters con throttle y coalescing;
- frames/previews de vídeo solo cuando haya consumidor activo.

**Criterio de salida:** un cliente de prueba TypeScript puede conectarse al
backend demo, recibir snapshot/meters y ejecutar connect/disconnect/undo.

### Fase 3 — Crear `apps/desktop` Vue + Tailwind + Vite

Nueva app sin reemplazar todavía el binario Slint:

```text
apps/desktop/
├── package.json
├── vite.config.ts          # solo iteración web
├── index.html
├── public/
└── src/
    ├── main.ts             # entrada compartida gpuijs/web
    ├── app.css             # @import "tailwindcss"
    ├── App.vue
    ├── bridge/
    │   ├── client.ts       # WebSocket JSON-RPC
    │   ├── mock.ts         # backend demo para Vite sin Rust
    │   └── types.ts        # generado desde Rust
    ├── stores/
    │   ├── graph.ts
    │   ├── effects.ts
    │   ├── relay.ts
    │   └── preferences.ts
    ├── components/
    │   ├── graph/
    │   ├── panels/
    │   ├── dialogs/
    │   └── ui/
    └── styles/
```

Scripts:

```json
{
  "dev:web": "vite",
  "dev:native": "gpuijs dev .",
  "build:native": "gpuijs build .",
  "test": "vitest run"
}
```

`src/main.ts` debe importar primero `@gpuijs/core/vue` en ejecución nativa.
Como Vite/navegador no debe cargar esa ruta, conviene tener entradas envueltas:

```text
src/main.web.ts      # createApp(App).mount(...)
src/main.native.ts   # import "@gpuijs/core/vue"; render(App)
```

Si gpuijs exige exactamente `src/main.ts`, se puede generar/seleccionar la
entrada nativa en el empaquetado o mantener `main.ts` nativo y `main.web.ts`
para Vite. Esta decisión se resuelve en el primer spike.

Tailwind v4:

```css
@import "tailwindcss";
```

**Criterio de salida:** la shell inicial (rail, toolbar, statusbar, paneles
vacíos y sistema de diálogos) se ve en navegador con Vite y en ventana gpuijs
con el mismo código de componentes.

### Fase 4 — Canvas MVP contra backend demo

Implementar primero solo el núcleo del producto:

- `GraphCanvas.vue`;
- `GraphNode.vue`;
- `GraphPort.vue`;
- `GraphLinks.vue` con SVG;
- pan/zoom con CSS transforms;
- selección simple, multi-selección y box-select;
- drag de nodos y persistencia de posiciones;
- hit-testing de puertos/enlaces en TypeScript;
- connect/disconnect/reroute;
- minimapa.

Diseño recomendado: nodos como DOM/Vue para accesibilidad y estilo; enlaces y
minimapa como SVG. Evitar `<canvas>` 2D salvo que el benchmark demuestre que
DOM+SVG no alcanza. gpuijs soporta canvas, pero enviar píxeles por RPC reduce
la ventaja de iteración visual y complica texto/accesibilidad.

Reglas de estado:

- Vue decide qué está seleccionado y envía IDs explícitos en comandos.
- Rust valida siempre la mutación.
- Rust devuelve la topología autoritativa; Vue no “corrige” el grafo localmente.
- Las posiciones se optimizan localmente durante drag y se confirman/persisten
  al terminar el gesto.

**Criterio de salida:** los escenarios demo de conexión/selección/undo son
utilizables en gpuijs y navegador sin depender de Slint.

### Fase 5 — Controles de nodo, metering, grabación y vídeo

Migrar tarjetas de nodo completas:

- nombre/color/colapso;
- volumen/mute con actualizaciones coalescidas;
- medidores peak/RMS;
- grabador por nodo;
- badges/acciones de vídeo;
- previews bajo demanda.

Presupuestos de rendimiento:

- meters no más rápido que 20–30 Hz hacia Vue;
- coalescing de sliders por `(node, parameter)`;
- actualizaciones de Pinia por batches;
- listas virtualizadas o culling para grafos grandes.

**Criterio de salida:** 100 nodos con medidores activos sigue siendo fluido en
gpuijs; no hay pérdida de captura de pointer al arrastrar sliders.

### Fase 6 — Efectos, patchbay, historial y preferencias

Migrar los diálogos grandes como rutas/componentes Vue:

- Effects dialog, tabs audio/vídeo, setup draft, parámetros y diagnostics;
- Patchbay/rules/profiles/recent files/activation/diagnostics;
- History undo/redo;
- Preferences incluyendo escalas de texto y comportamiento del canvas;
- Recovery dialog.

Estas pantallas son las que más se benefician de Vue/Tailwind y deben servir
para validar el sistema de diseño:

- tokens de color en Tailwind/CSS variables;
- `Button`, `IconButton`, `DialogShell`, `FormRow`, `Toast`, `Tooltip`;
- foco visible, navegación por teclado y Escape por capas.

**Criterio de salida:** paridad funcional visible con la tabla de la fase 0,
exceptuando relay/tray/plataforma.

### Fase 7 — Relay, QR y flujos de confianza

Migrar el panel relay completo:

- host/cliente;
- discovery;
- pairing PIN;
- trusted peers;
- QR;
- estados connecting/switching;
- niveles de audio;
- recuperación/errores.

El payload QR puede venir del backend; el render QR puede hacerse en frontend
con una librería JS o seguir llegando como imagen inicialmente. No bloquear la
migración por cambiar esa implementación.

**Criterio de salida:** pairing demo/local funciona end-to-end y los estados
transitorios no quedan atascados al cerrar paneles o cambiar tabs.

### Fase 8 — Atajos, i18n, menús, tray y detalles nativos

Portar `docs/keyboard.md` literalmente a un `keyboard.ts` testeable:

- Ctrl significa Command en macOS;
- Meta/Super no es modifier de aplicación;
- Alt queda excluido;
- edición de texto gana;
- modales suprimen canvas;
- Escape cierra una capa por pulsación;
- solo navegación/zoom repiten.

Migración de i18n en dos pasos:

1. inicialmente el backend sigue devolviendo mensajes localizados o claves con
   fallback, para no retrasar la UI;
2. después las etiquetas visuales se mueven a catálogos frontend; errores y
   diagnósticos backend pueden seguir llegando como texto.

Usar las APIs nativas de gpuijs (`Window`, `Menu`, `dialog`, `Notification`)
para menús/diálogos. El tray es una brecha probable: evaluar si gpuijs necesita
API de tray o si el servicio Rust conserva esa integración.

**Criterio de salida:** tests de teclado equivalentes a los actuales pasan en
la nueva implementación; F1 muestra la misma tabla generada desde una única
fuente.

### Fase 9 — Plataforma y packaging

Linux/macOS:

- empaquetar con `gpuijs build`;
- integrar el servicio Rust como recurso/sidecar supervisado;
- actualizar AppImage/tarball/desktop entries;
- mantener `--demo` y flags de backend.

Windows — decisión obligatoria:

| Opción | Resultado | Coste/riesgo |
| --- | --- | --- |
| Mantener Slint solo en Windows | Migración parcial, dos UIs temporales | Bajo riesgo, alta deuda temporal |
| Portar gpuijs a Windows | Una sola UI completa | Alto: transporte Unix/FIFO, proceso sidecar, integración GPUI/Windows, packaging |
| Usar WebView solo en Windows | Una UI Vue compartida pero no “todo gpuijs” | Medio, contradice la motivación nativa de gpuijs |

Recomendación: no bloquear Linux/macOS por Windows. Lanzar la nueva UI primero
donde gpuijs ya es viable, mantener Slint como fallback Windows y abrir un
workstream explícito de gpuijs Windows. Eliminar Slint solo cuando exista
paridad real en Windows.

**Criterio de salida:** binarios Linux/macOS nativos empaquetados; decisión de
Windows documentada y aprobada.

### Fase 10 — Cutover y retirada de Slint

Orden de corte recomendado:

1. `--ui=vue` experimental, Slint sigue por defecto.
2. `--ui=slint` fallback explícito, Vue por defecto en Linux/macOS.
3. Una release completa de dogfooding.
4. Retirar Slint solo cuando:
   - la matriz de paridad esté completa;
   - Windows tenga respuesta definitiva;
   - packaging y recuperación de errores sean estables;
   - tests de teclado/canvas/relay estén automatizados.

## Estrategia de testing

### Rust

- Mantener todos los tests existentes durante la extracción.
- Añadir tests de protocolo con backend demo.
- Serialización round-trip de DTOs.
- Tests de comandos inválidos: IDs inexistentes, cross-backend, ambiguos.
- Tests de coalescing de meters/sliders.

### TypeScript/Vue

- Vitest para geometría del canvas, selección, hit-testing y reducers.
- Component tests para sliders/dialogs/focus.
- Cliente mock con eventos deterministas.

### End-to-end

- Vite + Playwright para navegador.
- gpuijs en Linux con backend demo y capturas/sondas visuales.
- Comparación visual navegador/gpuijs para componentes críticos.
- Benchmarks con 100/500 nodos y meters activos.

## Riesgos y mitigaciones

| Riesgo | Impacto | Mitigación |
| --- | --- | --- |
| gpuijs no tiene paridad Windows | No se puede retirar Slint globalmente | fallback Windows o workstream de port desde el inicio |
| gpuijs no usa Vite/HMR | Iteración nativa más lenta | Vite navegador con mock/service; añadir watch/restart o HMR upstream después |
| Canvas DOM/SVG lento | UI principal insuficiente | benchmark temprano en fase 4; culling/virtualización; canvas solo como contingencia |
| Doble fuente de verdad | Bugs de sincronización | Rust autoritativo para grafo/config; Vue solo estado visual efímero |
| Meters saturan IPC | UI congelada | deltas, throttle, coalescing y streams separados |
| Tray/menús/plataforma incompletos en gpuijs | Pérdida de integración | inventario temprano; extender gpuijs o conservar integración en servicio |
| Migración big-bang | Alto riesgo de regresión | extracción interna primero, UI nueva paralela, cutover por flag |

## Primer spike recomendado

Antes de comprometer la migración completa, hacer un spike de 3–5 días:

1. Crear servicio demo mínimo con snapshot/connect/disconnect.
2. Crear `apps/desktop` Vue/Tailwind con 6–10 nodos mock.
3. Implementar pan/zoom/drag/connect en canvas.
4. Ejecutarlo en Vite y gpuijs Linux.
5. Medir 100 nodos + meters simulados.

El spike responde las dos preguntas críticas:

- ¿DOM+SVG en gpuijs es suficientemente fluido para el grafo?
- ¿La experiencia de iteración Vue/Tailwind justifica la migración sin exigir
  cambios grandes en gpuijs?

## PRs iniciales sugeridos

1. `docs: add gpuijs Vue migration plan` — este documento y matriz de paridad.
2. `refactor: introduce framework-neutral app command types`.
3. `refactor: extract effect application state from Slint bridge`.
4. `refactor: extract recorder/video state from Slint bridge`.
5. `refactor: extract relay state machine from Slint bridge`.
6. `feat: add serializable UI snapshot projection`.
7. `feat: add local UI service mode with demo backend`.
8. `feat: scaffold Vue/Tailwind desktop app`.
9. `feat: implement Vue graph canvas MVP`.
10. `feat: connect Vue app to qpwgraph service`.

Ningún PR anterior elimina la UI Slint. La eliminación es una decisión posterior,
no un requisito para empezar.
