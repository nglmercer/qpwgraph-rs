# Propuesta de refactor — `apps/desktop` (qpwgraph-desktop)

> Base: 12 auditorías por tema + 1 auditoría crítica de corrección sobre el código actual
> (`src/` en `apps/desktop`). Cuando el crítico corrigió a un auditor, esta propuesta usa
> la versión corregida. Severidad: **P0** = pérdida de datos, promesa colgada o éxito falso;
> **P1** = inconsistencia que obligará a pagarla en cada cambio; **P2** = deuda acotada.

## 1. Resumen ejecutivo

El frontend funciona y hoy no hay drift en los 57 comandos Rust↔TS ni en los catálogos
i18n (874 claves `en=es=fr`), pero el coste está en que casi cada concepto tiene dos o tres
fuentes de verdad: dos god-stores (`app.ts` 456 ln, `graph.ts` 430 ln), tres políticas de
error incompatibles, apariencia duplicada entre store y snapshot, geometría recalculada en
tres sitios y dos copias divergentes de defaults de relay. Encima, el contrato con Rust es
un espejo manual sin codegen que ya diverge en el sobre de respuesta y en `protocolVersion`,
y no hay `MockTransport`: el «mock» es solo el snapshot inicial, así que `dev:web` cae a
WebSocket con reintentos infinitos. La UI tiene primitivas rotas en lo básico
(`v-model` inerte en `ToggleRow`/`SelectRow`/`TabStrip`, `DialogShell` sin foco ni ARIA,
529 hex sin tokens). La propuesta no reescribe: **Fase 0** (<1 día) cierra los P0 baratos,
**Fase 1** una-fuentea stores/grafo/diálogos/UI, **Fase 2** pinea el contrato Rust↔TS y
monta la infraestructura de tests que hoy impide tocar lo anterior con seguridad.
Esfuerzo total estimado: S (Fase 0) + L (Fase 1) + L (Fase 2); riesgo concentrado en
Fase 1, mitigado haciendo Fase 0 y los tests puros de Fase 2 antes que la cirugía de stores.

## 2. Mapa de inconsistencias por tema

### 2.1 Stores (`src/stores/app.ts`, `src/stores/graph.ts`)

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| Persistencia asimétrica: `settingsPayload()` guarda `graphSearch` y `recordingFormat`, pero `hydrateSettings()` nunca los restaura (guard one-shot) → se pierden al recargar | `src/stores/app.ts:248`, `:196-221`, `:262-263` | P0 |
| `arrange()` y `delete-selection` empujan historial sin esperar éxito del RPC (que hace rollback dentro) → undo/redo afirman operaciones fallidas | `src/stores/app.ts:150`, `:148`, `:349-358`; `src/stores/graph.ts:139-148`, `:99-113` | P0 |
| Éxito falso sin conexión (corregido por el crítico): ~31 métodos de `graph.ts` hacen `return` silencioso si `!connected` y `app.ts` encadena `.then(notify éxito)` asumiendo throw | `src/stores/graph.ts:229,318,326,330`; `src/stores/app.ts:383,389,392` | P0 |
| God-store `app`: preferencias + diálogos/toast + historial con closures + apariencia + vídeo/diagnósticos + algoritmo de layout en un solo `defineStore`, `t()` acoplado | `src/stores/app.ts:28-78`, `:87-401`, `:405-456`, `:88-90` | P1 |
| God-store `graph`: viewport + snapshot + conexión + selección + transitorios + 62 acciones de 6 dominios en un state | `src/stores/graph.ts:12-27`, `:44-414` | P1 |
| Apariencia con triple fuente: `collapsed/customName/customColor` en snapshot vs Maps en `app` resync solo si `connected`; `GraphNode` lee solo los Maps, `graph.setNodeAppearance` muta el nodo sin tocar los Maps | `src/bridge/types.ts:48-50`; `src/stores/app.ts:65-67,223-235`; `src/App.vue:56-58`; `src/stores/graph.ts:289-291` | P1 |
| `onSnapshot` no poda `selectedNodeIds/selectedLinkId/pendingPortId` → selección stale de nodos borrados | `src/stores/graph.ts:54-68` | P1 |
| `applyBoxSelection` vacía nodos sin limpiar `selectedLinkId`, rompe la exclusión mutua de `selectNode/clearSelection` | `src/components/graph/GraphCanvas.vue:268-277`; `src/stores/graph.ts:419,425-428` | P1 |
| Mutaciones optimistas sin rollback (`setVolume`, `setEffectParameter`, `setNodeAppearance`, `setMuted`) salvo `moveNode` | `src/stores/graph.ts:129-149` vs `:151-161,179-187,286-299,393-403` | P1 |
| `app.patchbayActivated` espejo muerto: se escribe y nadie lo lee; fuente real `graph.snapshot.patchbayActivated`; mock arranca `true` contra default `false` | `src/stores/app.ts:44`; `src/components/dialogs/PreferencesDialog.vue:122,194`; `src/bridge/mock.ts:76` | P1 |
| `toastTimer` y closures `undo/redo` en state reactivo sin `markRaw` (precedente contrario en `graph.ts:22`) | `src/stores/app.ts:62,6-10,63-64` | P1 |
| `dispatch`: `action(name:string)` + switch ~30 casos; productores string en `shortcuts.ts` y `NavigationRail`; typo → `unsupported()` en runtime | `src/stores/app.ts:306,308-400,399`; `src/shortcuts.ts:17-18`; `src/components/shell/NavigationRail.vue:9,62` | P1 |
| Enums como índices numéricos con codec triplicado (`languageIndex`, `meterPolicyIndex`, `recordingSaveModeIndex`) por `UiSettings` todo-string | `src/stores/app.ts:46-48,81,200,214-216,238,251,261`; `src/bridge/types.ts:136,143-150,157` | P1 |
| Patrón `error instanceof Error ? … : String(error)` ×8 en `app.ts` y ×12 en `graph.ts`, dos canales (toast vs `graph.status`) | `src/stores/app.ts:368-392`; `src/stores/graph.ts:94` y ss. | P1 |
| Pan/zoom por 3 caminos con signos opuestos; `app.panBy +=` vs `App.vue` muta `graph.panX -=` vs asignaciones directas en canvas | `src/App.vue:45-46`; `src/stores/app.ts:173-174`; `src/components/graph/GraphCanvas.vue:304-305,356-359` | P1 |
| Watcher raíz `nodes→syncNodeAppearance` reemplaza Set/Map enteros en cada snapshot → invalida computeds de cada `GraphNode` | `src/App.vue:56`; `src/stores/app.ts:232-234`; `src/components/graph/GraphNode.vue:34-38` | P1 |
| Tipos muertos: `rules` tipo local recortado y nunca leído; `profileIndex` sin referencias en `src/` | `src/stores/app.ts:54-55`; `src/bridge/types.ts:116-126` | P2 |
| `isCollapsed` método de acción invocado por nodo vs getters parametrizados `nodeById/portById`; historial usa el texto como `:key` | `src/stores/app.ts:193-195,82-83`; `src/stores/graph.ts:31-41`; `src/components/dialogs/HistoryDialog.vue:16,25` | P2 |
| `computeArrangedPositions` en el store, con fórmula de geometría propia, en vez de módulo puro `graphGeometry.ts` | `src/stores/app.ts:405-456,451-452`; `src/components/graph/graphGeometry.ts:36-41` | P2 |

### 2.2 Bridge / contrato (`src/bridge/*`, crates `pw-graph-ui-*`)

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| Sin `MockTransport`: el mock es el snapshot inicial; `connectService()` incondicional, sin flag/env; en browser cae a `ws://127.0.0.1:48124` con reintentos cada 2 s infinitos | `src/stores/graph.ts:18,53`; `src/App.vue:67`; `src/bridge/client.ts:80,115-120` | P0 |
| `request()` sin timeout: respuesta perdida (id 0 por WS, error de parseo solo a stderr en desktop) deja la promesa colgada para siempre | `src/bridge/client.ts:144-156,83,97`; `crates/pw-graph-ui-service/src/socket.rs:97-103`; `…/desktop.rs:47,75` | P0 |
| `receive()`: `JSON.parse` sin try/catch y casts `as UiSnapshot`; un mensaje malo aborta el batch desktop y detiene el `poll` (corregido: el poll no está en `finally`) | `src/bridge/client.ts:130,137,140,88-93` | P0 |
| Sobre de respuesta no modelado: TS solo admite `snapshot/error`; Rust envía además `diagnostics` y `preview`, y el `hello` lleva `backend` que TS omite; `ServerMessage` sin importar en ningún sitio | `src/bridge/types.ts:333-347`; `crates/…/service/runtime.rs:63,65-68`; `…/socket.rs:57-59`; `src/stores/graph.ts:303-315` | P0 |
| No existe tipo `UiRequest` en TS: `request(type:string, payload:Record<string,unknown>)` no valida las 57 variantes Rust | `src/bridge/client.ts:144-156`; `crates/pw-graph-ui-protocol/src/lib.rs:477-725` | P0 |
| `protocolVersion` nunca se contrasta: `receive()` ignora el `hello`; `normalizeSnapshot` inventa un relay vacío que enmascara el mismatch | `src/bridge/client.ts:45-60,131-141`; `crates/…/lib.rs:8`; `src/bridge/types.ts:310,347` | P1 |
| Tipos duplicados a mano sin codegen ni pin; el sobre ni siquiera es un tipo Rust (`json!` suelto) | `src/bridge/types.ts:1-331`; `crates/pw-graph-ui-protocol/Cargo.toml`; `crates/…/runtime.rs:76-87` | P1 |
| Drift de opcionalidad: campos `?` en TS que Rust siempre serializa (`patchbay*`, `meterRms/meterPeak`, `collapsed`, `statusKey/detail`) y nulabilidad inconsistente (`iconName: string\|null` vs `iconDataUrl?: string\|null` vs `hostPin?: string`) | `src/bridge/types.ts:22-23,43-44,48,124-125,282-292,320-323`; `crates/…/lib.rs:43-50,87-90,312-315,409-424,444-447` | P1 |
| Errores como `string` desnudo en toda la cadena; el store no puede distinguir validación/transporte/backend | `src/bridge/types.ts:337`; `src/bridge/client.ts:138`; `crates/…/runtime.rs:81-83` | P1 |
| `client.ts` mezcla transporte + defaults de negocio (`emptyRelayStatus`) divergentes del `Default` de Rust + mutación in-place del snapshot | `src/bridge/client.ts:5-60`; `crates/…/lib.rs:67` | P1 |
| Triple copia divergente de defaults relay: `mock.ts` vs `client.ts` vs `crates/pw-graph-config` (`deviceName`, `autoConnectTrusted`, `sendSources`, `playback.enabled`) | `src/bridge/mock.ts:81-115`; `src/bridge/client.ts:5-43`; `crates/pw-graph-config/src/app.rs:331-358` | P1 |
| Drift de defaults del mock: `recordingFormat` inventado vs `wav-f32`; `patchbayActivated:true` vs `false`; MIDI con audio readable inventado (fiel al demo, no al driver real) | `src/bridge/mock.ts:56,67,76,142`; `crates/pw-graph-config/src/app.rs:264-266,316`; `crates/pw-graph-backend/src/demo/demo.rs:348-358` | P1 |
| `nativeDialog` falso (corregido): `window.prompt`, `chooseSavePath` alias de `chooseOpenPath`; se ignoran filtros/`openDirectory` de los callers | `src/bridge/nativeDialog.ts:1-5`; `src/components/dialogs/PreferencesDialog.vue:60-92,109-118`; `src/components/dialogs/RecoveryDialog.vue:21-30` | P1 |
| Orden frágil: `receive()` resuelve antes de entregar el snapshot a `onSnapshot`; `request<T>` resuelve el mensaje completo mintiendo sobre `T` | `src/bridge/client.ts:124-125,135-137,144`; `src/stores/graph.ts:142-148` | P2 |
| Estados como string libre; `direction: 'Source'\|'Sink'\|string` colapsa a `string` | `src/bridge/types.ts:31,85-86,103-104,168-169,190,205-210` | P2 |
| Sin cola: N peticiones concurrentes contra un servidor WS de 1 outstanding por conexión (head-of-line en ráfagas) | `src/bridge/client.ts:144-156`; `crates/…/socket.rs` («One outstanding request per connection») | P2 |
| Singleton `GraphClient` a nivel de módulo sin `close/dispose`; tests comparten cliente entre instancias Pinia | `src/stores/graph.ts:7`; `src/bridge/client.ts:67-157` | P2 |

### 2.3 Grafo / geometría (`GraphCanvas.vue` 683 ln, `GraphNode.vue`, `graphGeometry.ts`, `connections.ts`)

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| `portPosition()` ignora colapsado/thumbnail: ancla Yoff=97 con altura 50/62 → links dibujadas hacia filas invisibles | `src/components/graph/graphGeometry.ts:36-57`; `src/components/graph/GraphNode.vue:34,38`; `src/components/graph/GraphCanvas.vue:76-82,137-139` | P0 |
| Matching greedy first-fit roba canales y un `Source 'Unknown'` roba el único Sink Audio (verificado con probe) | `src/components/graph/connections.ts:24-50,33,36-40` | P0 |
| Triple altura de header divergente: 42 / 40 exportada muerta / 41 frente al `h-10`=40 real → ancla +4,5 px sin panel | `src/components/graph/graphGeometry.ts:4,7,8,40,44-45`; `src/components/graph/GraphNode.vue:92,158`; `src/app.css:32-35` | P1 |
| Template hardcodea `h-[45px]/[68px]/[38px]/[25px]` duplicando constantes de geometría y recalcula el ternario de panel | `src/components/graph/GraphNode.vue:113,141,153,158,160,172`; `src/components/graph/graphGeometry.ts:9-13,39` | P1 |
| Estado de conexión repartido en 4 sitios: `drag.current.kind`, `reroute.current`, `pendingNode.id`, `store.pendingPortId`; `pendingPath()` ramifica los 4 | `src/components/graph/GraphCanvas.vue:17-24,98-118,216,423,431,440-494`; `src/stores/graph.ts:24` | P1 |
| ~11 responsabilidades en un SFC (filtro, culling, drag+RAF, 4 gestos, wheel, negocio+historial, vídeo, grid, minimapa, ResizeObserver, render) | `src/components/graph/GraphCanvas.vue:26-74,155-203,205-415,496-566,583-681` | P1 |
| Doble pasada SVG por link: `linkPath()` ×2 más `linkEndpoints()` en culling, sin memo por `link.id` durante drag | `src/components/graph/GraphCanvas.vue:66-74,76-91,587-606`; `src/components/graph/graphGeometry.ts:48-56` | P1 |
| `GraphNode` híbrido prop/store: 4 props pero lee 5 stores directo; `compact` por prop aunque el hijo ya tiene `useAppStore` | `src/components/graph/GraphNode.vue:8-13,31-50`; `src/components/graph/GraphCanvas.vue:627-629` | P1 |
| Emits heterogéneos: `volume/mute/recorderAction` por id string, resto por `UiNode` entero; el padre ignora el payload en collapse/appearance | `src/components/graph/GraphNode.vue:15-29`; `src/components/graph/GraphCanvas.vue:634-643` | P1 |
| Regla easy/advanced/connectThrough partida entre `GraphNode` (decide por zona) y canvas (redecide al soltar) | `src/components/graph/GraphNode.vue:56-69,160-181`; `src/components/graph/GraphCanvas.vue:182,443,491` | P1 |
| Tres contratos de conexión: wildcard `Unknown` en `connections` vs igualdad exacta de `portType` en canvas vs cero validación en `store.connectPorts` | `src/components/graph/connections.ts:33`; `src/components/graph/GraphCanvas.vue:464,471-472`; `src/stores/graph.ts:84-98` | P1 |
| `cubicPath` y `pointOnCubic/distanceToCubic` duplican la fórmula con signos divergentes (forward-only vs `startOutgoing/endOutgoing`) | `src/components/graph/graphGeometry.ts:59-86`; `src/components/graph/GraphCanvas.vue:103,110,117,133` | P1 |
| `hasAudioPanel` dereferencia `node.audio.*` sin guard (TypeError si falta); fallback en `GraphNode` inalcanzable; `normalizeSnapshot` nunca rellena `audio` | `src/components/graph/graphGeometry.ts:32-33`; `src/components/graph/GraphNode.vue:41-49`; `src/bridge/client.ts:45-60` | P1 |
| Mutación directa de stores desde la vista: `selectedNodeIds.clear()/add()`, `panX/panY`, `pointerWorld`, `pendingPortId`, `viewportWidth/Height` duplicado del `size` local | `src/components/graph/GraphCanvas.vue:14,152,271-276,304-305,431,498-503,555-560` | P1 |
| Funciones puras llamadas en template sin memoizar: `pendingPath()`, `boxRect()` ×4 en un style, `displayPosition()` por nodo y ×2 en minimapa | `src/components/graph/GraphCanvas.vue:98-118,609-626,620,665-666` | P1 |
| Historial embebido en la vista y duplicado por call-site con `await` inconsistente | `src/components/graph/GraphCanvas.vue:320-415,330-338,383-394`; `src/stores/app.ts:150-158,349-356` | P2 |
| Minimapa inline sin rects precomputados ni `setPointerCapture` (perder el gesto al salir) | `src/components/graph/GraphCanvas.vue:519-550,654-681` | P2 |
| Identidad de puerto frágil: `PortPair` con ids pelados (sin `nodeId`), `portById` sobrescribe duplicados en silencio | `src/components/graph/connections.ts:3`; `src/stores/graph.ts:35-41`; `src/bridge/types.ts:26-34` | P2 |
| Código muerto: `HEADER_HEIGHT`, computed `videoFilter` sin uso, `nodeAccent` reimplementa `isRecorder` | `src/components/graph/graphGeometry.ts:7,90,23-25`; `src/components/graph/GraphNode.vue:40` | P2 |
| `beginWindowDrag` re-añade 4 listeners por gesto y captura `kind` al registrar (el cleanup sí existe: no hay leak, hay acoplamiento) | `src/components/graph/GraphCanvas.vue:155-177,563-566` | P2 |

### 2.4 Diálogos (`DialogShell`, 9 diálogos) y `RelayPanel`

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| `DialogShell` sin `role=dialog/aria-modal`, sin Escape propio, sin focus-trap/inicial/restore; Tab escapa al fondo | `src/components/ui/DialogShell.vue:14`; ESC en `src/shortcuts.ts:45-47` → `src/stores/app.ts:394-395` | P1 |
| No todos usan `DialogShell` (corregido): `Effects` y `Preferences` replican overlay/header/botón con colores y márgenes divergentes; `TabStrip` con 0 usos pese a tabs manuales en 3 sitios | `src/components/dialogs/EffectsDialog.vue:88,94-97,149`; `src/components/dialogs/PreferencesDialog.vue:131,138-139`; `src/components/ui/TabStrip.vue:1-21`; `src/components/panels/RelayPanel.vue:125-129` | P1 |
| Sin API de diálogo: 8 de 9 sin props, entrada por campos de store preseteados; `DialogShell` emite `close` y ningún diálogo lo re-emite (7 callers repiten `@close="app.closeDialog()"`) | `src/App.vue:87-97`; `src/components/ui/DialogShell.vue:10`; `src/components/dialogs/EffectsDialog.vue:77-78`; `src/components/dialogs/VideoPreviewDialog.vue:15` | P1 |
| `PreferencesDialog` monolito 246 ln: 4 dominios mezclados, `choose*` ×4 repetido, centinelas mágicos `-2/-1` en reglas | `src/components/dialogs/PreferencesDialog.vue:1-128,16-41,60-119,223-241` | P1 |
| `RelayPanel.vue:79,209` puerto texto libre: `Number(...)||0`, 99999 llega a un `u16` de Rust; sin rango ni `inputmode` | `src/components/panels/RelayPanel.vue:13,79,209`; `crates/pw-graph-ui-protocol/src/lib.rs:668` | P0 |
| Relay: dos canales de error y no-ops silenciosos sin conexión; banner efímero local + `graph.status` crudo en inglés, nunca `app.notify`; keys `relay.error_*` del catálogo sin usar | `src/components/panels/RelayPanel.vue:54-65,135,263,286`; `src/stores/graph.ts:337-392,334,342`; `src/stores/app.ts:91` | P0 |
| `RelayPanel` monolito 291 ln sin composable ni subcomponentes; estado sombra de `snapshot.relay` con resync asimétrico (solo `hostPin` se sobrescribe) | `src/components/panels/RelayPanel.vue:1-111,113-291,11-28,23-28,75-85` | P1 |
| Validación relay casi nula: target sin parsear host:port/`qpw-relay://`, PIN sin chequeo de 6 dígitos, `deviceName` vacío permitido | `src/components/panels/RelayPanel.vue:174,177-178,205,208-209` | P1 |
| `busy` global único con carrera (`finally` baja el flag de otra acción) y habilitación inconsistente entre botones | `src/components/panels/RelayPanel.vue:20,54-65,216-220,263,286` | P1 |
| Tipos stringly del relay: `codec/transport/mode:string`, re-stringificado en el panel, `connect()` hardcodea `"emitter"` | `src/components/panels/RelayPanel.vue:13,18,79,81,91`; `src/stores/graph.ts:333,341`; `src/bridge/types.ts:287-289` | P1 |
| `EffectsDialog`: `setupEnabled` declarado y ligado pero `createEffect` nunca lo lee; sliders de setup sin binding | `src/components/dialogs/EffectsDialog.vue:13,62-72,140,143` | P2 |
| `NodeAppearancePanel`: borrador directo sobre el store → cerrar sin guardar deja el store sucio; trim duplicado | `src/components/dialogs/NodeAppearancePanel.vue:33,38,18`; `src/stores/app.ts:286-294` | P2 |
| `VideoPreviewDialog`: polling 100 ms escribiendo en el store global; cleanup incompleto (`status/target` quedan) | `src/components/dialogs/VideoPreviewDialog.vue:9-10,19-24,34-38`; `src/stores/app.ts:72-75` | P2 |
| `DiagnosticsDialog`: único con props, pero `title/report` muertas (ningún caller las pasa); fallback ~30 literales EN sin traducir | `src/components/dialogs/DiagnosticsDialog.vue:8-15,43-80`; `src/App.vue:91-93` | P2 |
| `HistoryDialog`: dos columnas markup casi idéntico, `:key="entry"` por descripción (colisión con duplicadas) | `src/components/dialogs/HistoryDialog.vue:12,16,21,25`; `src/stores/app.ts:82-83` | P2 |
| Estado de diálogo efímero en el god-store mutado desde 3 componentes | `src/stores/app.ts:72-77`; `src/components/graph/GraphCanvas.vue:498-502`; `src/App.vue:61` | P2 |

### 2.5 UI / CSS / shell

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| `v-model` roto (corregido, afecta a 3 primitivas): `ToggleRow/SelectRow/TabStrip` emiten `update`, nunca `update:modelValue`; callers compensan con `@update` redundante | `src/components/ui/ToggleRow.vue:7`; `src/components/ui/SelectRow.vue:8`; `src/components/ui/TabStrip.vue:6`; `src/components/dialogs/PreferencesDialog.vue:145,153-158,162,167,191-194`; `src/components/panels/RelayPanel.vue:246` | P0 |
| Sin `:focus-visible` en todo el lente y `outline-none` en `SelectRow`: el reset borra el anillo UA → foco invisible por teclado | `src/app.css:1-12`; `src/components/ui/SelectRow.vue:18`; único foco `src/App.vue:82` | P1 |
| 0 tokens CSS: 529 hex hardcodeados en `src/` (21 archivos), casi-duplicados entre componentes | `src/app.css:18-20`; grep en `src/**/*.vue+css` | P1 |
| `ToggleRow` switch sin `role=switch/aria-checked/disabled`; `SelectRow/TabStrip` tampoco tienen `disabled` | `src/components/ui/ToggleRow.vue:11,16-17`; `src/components/ui/SelectRow.vue:5`; `src/components/ui/TabStrip.vue:6` | P1 |
| `AppButton`: prop `enabled` inventada, `selected` sin default ni `aria-pressed`, sin `type`, emit `click` sin payload, sin eje `variant/size` | `src/components/ui/AppButton.vue:2,8,13,19` | P1 |
| `NavigationRail`: `enabled=false` solo opacidad (botón focuseable), markup duplicado literal ×2, `:key` inconsistente | `src/components/shell/NavigationRail.vue:60,78-90,93-106` | P1 |
| Tooltip solo-mouse, sin `aria-label` en el botón; nombre accesible colgando del `alt` del `<img>` | `src/components/shell/NavigationRail.vue:86-87,89,105,113` | P1 |
| Iconos: 51 SVG `public/icons` como `<img>` con `stroke/fill="white"` fijo (ninguno `currentColor`) → imposible tintar estados; carga dinámica sin union ni fallback (corregido) | `src/components/shell/NavigationRail.vue:89,105`; `src/components/graph/GraphNode.vue:97,121`; `src/components/dialogs/EffectsDialog.vue:92` | P1 |
| Triple nombre para lo mismo: `NodeAppearancePanel.vue` / diálogo `nodeEditor` / acción kebab `node-editor` | `src/components/dialogs/NodeAppearancePanel.vue`; `src/App.vue:94`; `src/components/shell/NavigationRail.vue:21`; `src/stores/app.ts:289,306` | P1 |
| `SelectRow`: `modelValue:number` índice posicional sobre `options:string[]` traducidas; `<label>` sin `for/id` | `src/components/ui/SelectRow.vue:5,12,22` | P1 |
| `AppToast` sin `role=status/alert` ni `aria-live` (error solo por color), `absolute` sin ancestro `relative`, transform duplicado | `src/components/shell/AppToast.vue:10-11,22`; `src/App.vue:74,77` | P2 |
| `DialogShell` (primitiva `ui/`) acoplada al store global solo para el aria-label de cerrar; `ui/` presentacional mezclada con contenedores | `src/components/ui/DialogShell.vue:2,22` | P2 |
| Deuda oculta sin TODOs (corregido): grep TODO/FIXME/XXX/HACK = 0; lo no cableado se esconde en `unsupported()/action_not_wired` | `src/stores/app.ts:303-305,399`; `src/stores/app.ts:306` | P2 |

### 2.6 i18n / shortcuts

Verificado positivo hoy (no tocar en Fase 0): conjuntos `en=es=fr` idénticos (874 c/u),
paridad de placeholders completa, 313/313 claves estáticas usadas presentes en `en`,
handler único de teclado en `App.vue:33` (`GraphCanvas` sin `keydown` propio).

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| `t(key:string)` sin union de claves: un typo devuelve la clave cruda en silencio | `src/i18n/catalogs.ts:85,177`; `src/stores/app.ts:88` | P1 |
| Test i18n débil: no garantiza paridad de placeholders, no-vacíos, ni claves dinámicas (`effects.*`, `patchbay.rule_status.*`, `relay.playback_state.*`) | `src/i18n/catalogs.test.ts:5,12,19` | P1 |
| Triple fuente de shortcuts: lógica + filas hardcodeadas con `Ctrl+` (mienten en macOS, donde es Cmd) + dispatch stringly con `unsupported()` | `src/shortcuts.ts:18,24`; `src/components/dialogs/ShortcutsDialog.vue:12,15-20`; `src/stores/app.ts:306`; `src/shortcuts.test.ts:33` | P1 |
| `translate()` sin plurales/ICU: `'{nodes} nodes'` consagrado en test para los 3 locales | `src/i18n/catalogs.ts:178`; `src/i18n/catalogs.test.ts:29` | P1 |
| Cero `Intl` en `src/`: `toFixed(1/2)` siempre punto decimal, contadores sin agrupar, `localeCompare` sin locale | `src/components/dialogs/RecoveryDialog.vue:12`; `src/components/graph/GraphNode.vue:144`; `src/components/dialogs/EffectsDialog.vue:126`; `src/components/dialogs/PreferencesDialog.vue:183`; `src/components/shell/StatusBar.vue:8`; `src/stores/app.ts:448` | P1 |
| Estado crudo del backend visible en inglés (`${recorder.state} · …`) pese a existir `canvas.recorder_recording/unsaved/error` | `src/components/graph/GraphNode.vue:143-150`; `src/components/graph/GraphCanvas.vue:502` | P1 |
| `<html lang="en">` nunca actualizado; sin detección `navigator.language`; `es-ES→en` silencioso | `index.html:2`; `src/stores/app.ts:46,81,214,238`; `src/i18n/catalogs.ts:176` | P2 |
| `status` localizado por string-matching (`browser mock`, `startsWith('connected · ')`) sobre texto en inglés del cliente | `src/components/shell/StatusBar.vue:18`; `src/bridge/client.ts:102,111,122`; `src/stores/graph.ts:19,70` | P1 |
| Conversores a snake_case divergentes: el de `RelayPanel` genera clave con `_` inicial; `EffectsDialog` tiene el correcto | `src/components/panels/RelayPanel.vue:37`; `src/components/dialogs/EffectsDialog.vue:47` | P2 |
| 81 imports JSON eager (~164 KB, 874 claves/locale); secciones sin uso estático en desktop (catálogo compartido con Rust) | `src/i18n/catalogs.ts:3-83` | P2 |
| Strings accesibles hardcodeados: `alt="mute"`, alt con nombre de app, botón collapse `+/−` sin `aria-label` | `src/components/graph/GraphNode.vue:97,109,121` | P2 |
| Matching por `event.key` (layout-dependiente) y dos modelos de modificador (Cmd-only vs `ctrl\|\|meta` en wheel) | `src/shortcuts.ts:23,38,59,75-78`; `src/components/graph/GraphCanvas.vue:349`; `src/shortcuts.test.ts:36` | P2 |
| `ShortcutsDialog` sin estado vacío pese a existir `shortcuts.no_results/result_count` en el catálogo | `src/components/dialogs/ShortcutsDialog.vue:33` | P2 |

### 2.7 Build / tooling

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| Windrust solo escanea `*.vue`: las clases de `index.html` nunca se generan (verificado ausentes en dist/) → 3 fondos distintos | `index.html:8`; `vite.config.ts:38-40`; `src/app.css:29`; `src/App.vue:74` | P1 |
| Doble lockfile: `bun.lock` trackeado manda pero `package-lock.json` sin trackear ya divergió (vue 3.5.47 vs 3.5.48); scripts `dev:native` hardcodean `bun run` | `package.json:9-11`; `bun.lock`; `package-lock.json:2168` | P1 |
| `build:web` no typechequea: `vue-tsc` huérfano, ningún script lo compone | `package.json:8,13` | P1 |
| Plugin windrust: rebuild total del WASM en cada HMR, sin caché incremental; `.vue` nuevo depende de otro cambio para invalidar | `vite.config.ts:10-11,35-51` | P1 |
| Diagnósticos windrust mal reportados: `throw Error(...)` solo el primero, sin posición, warnings descartados | `vite.config.ts:19-21,13-18` | P1 |
| 81 imports i18n escapan la raíz (`../../../../crates/…`) sin alias: el paquete no es autocontenido fuera del monorepo | `src/i18n/catalogs.ts:3-83`; `tsconfig.json:9,12`; `vite.config.ts:57-59` | P1 |
| `@windrust/wasm` desde tarball GitHub sin pin en manifiesto (la integridad hoy depende de conservar ambos locks, que fijan el mismo sha512) | `package.json:26`; `bun.lock:197`; `package-lock.json:2171` | P2 |
| `vite.config.ts` fuera del typecheck (`include` solo `src/**`); sin `vite-env.d.ts` ni declaración de `virtual:windrust.css` | `tsconfig.json:12`; `src/main.ts:2` | P2 |
| Sin lint/format ni `engines`: estilo a ojo (`throw Error`, comillas mezcladas); `@types/node ^26` sin alinear al runtime real | `package.json:6-14,20`; `tsconfig.json:6-7`; `vite.config.ts:11-21` | P2 |
| Puerto 5174 fijo sin `strictPort` (salta a 5175 mudo), host no sobreescribible; sin scripts `dev/build/preview` genéricos; sin favicon pese a `public/icons/brand.svg` | `vite.config.ts:60-63`; `package.json:7`; `index.html:6` | P2 |
| Plugin sin `apply/enforce`: corre también bajo vitest (hoy inofensivo: tests sin imports `.vue`) | `vite.config.ts:28-56`; `package.json:12` | P2 |

### 2.8 Tests

Verificado: `npx vitest run` → 7 ficheros, 24 tests en verde; `src/stores/graph.test.ts`
5/5; `vue-tsc --noEmit` exit 0. Todo es lógica pura: cero componentes montados.

| Problema | Evidencia archivo:línea | Severidad |
|---|---|---|
| Sin `vitest.config.*`, sin jsdom/@vue/test-utils/coverage: imposible montar un `.vue` (hay 20 con `<script>`) | `vite.config.ts:55`; `package.json:12,19-26` | P0 |
| `GraphCanvas.vue` (683 ln) con cero tests directos; solo cubiertos `connections/graphGeometry` puros | `src/components/graph/GraphCanvas.vue:26,39-74,120-135,155-342,344-395,519-561` | P0 |
| `app.ts` (456 ln) sin `app.test.ts`: undo/redo, `notify` timers, hydrate↔payload, mega-switch `action()` | `src/stores/app.ts:91-138,196-266,306,344-400,405-456` | P0 |
| `client.test.ts`: 1 solo caso happy-path desktop, circular (payload = el propio `mockSnapshot()`), índices mágicos `calls[0]/[2]` | `src/bridge/client.test.ts:10-35,19,22-23` | P0 |
| `mockSnapshot()` triple rol (demo + estado inicial producción + fixture de 5 suites) con mutaciones posicionales por test | `src/bridge/mock.ts:3`; `src/stores/graph.ts:18`; `src/components/graph/connections.test.ts:6-7,16,19` | P1 |
| `mock.test.ts` tautológico: unicidad literal e ids que la fixture cumple por construcción; sin invariantes del contrato | `src/bridge/mock.test.ts:5-20`; `src/bridge/mock.ts:30-71` | P1 |
| `graph.test.ts` solo `moveNode`/zoom; ~50 acciones async sin tests y contrato throw/silencioso sin fijar | `src/stores/graph.test.ts:57-117,44-50`; `src/stores/graph.ts:162-392` | P1 |
| `graphGeometry.test.ts` 2 tests: sin cobertura de `cubicPath/pointOnCubic/splitPorts/nodeHeight` ramas thumbnail/collapsed | `src/components/graph/graphGeometry.test.ts:5-30`; `src/components/graph/graphGeometry.ts:17-93` | P1 |
| `connections.test.ts` 2 tests: sin robo `Unknown`/greedy, fallback, pin ajeno al nodo | `src/components/graph/connections.test.ts:5-24`; `src/components/graph/connections.ts:12-19,33,49-50` | P1 |
| Cero tests de componentes: 9 diálogos + `RelayPanel` + `GraphNode` + `App.vue` con lógica no trivial sin montar | `src/components/dialogs/PreferencesDialog.vue:29`; `src/components/panels/RelayPanel.vue:1-291` | P1 |
| Estilo inconsistente: 4 de 7 ficheros sin `describe`, mega-`it` con 10 asserts agrupados | `src/bridge/client.test.ts:10`; `src/shortcuts.test.ts:16-24`; `src/i18n/catalogs.test.ts:19-30` | P2 |
| Harnesses duplicados sin infraestructura común (TestSocket ×1, window stub ×1, factory `key()` ×1) | `src/stores/graph.test.ts:22-39`; `src/bridge/client.test.ts:12-15`; `src/shortcuts.test.ts:4-13` | P2 |

## 3. Plan de refactor por fases

Convención: **antes → después**, esfuerzo **S** ≤½ día, **M** 1-3 días, **L** >3 días.
Riesgo: **A**lto/**M**edio/**B**ajo de romper comportamiento visible.

### Fase 0 — Quick wins (<1 día en total, sin tocar arquitectura)

| # | Paso (antes → después) | Esfuerzo | Riesgo |
|---|---|---|---|
| 0.1 | `ToggleRow/SelectRow/TabStrip`: `emit('update')` → `emit('update:modelValue')`; borrar los ~11 `@update` redundantes en `PreferencesDialog.vue:145-194` y `RelayPanel.vue:246` | S | B — es el P0 de UI; el comportamiento visible no cambia, solo deja de ser decorativo |
| 0.2 | `package.json`: `"build:web": "vue-tsc --noEmit && vite build"`; borrar `package-lock.json` del árbol, añadirlo a `.gitignore`, declarar `"packageManager": "bun@…"` (recomendación: bun es el lock trackeado) | S | B |
| 0.3 | `src/bridge/client.ts:130`: try/catch por mensaje en `receive()` (descartar y registrar el malo, seguir el batch) y `poll` desktop en `finally` (líneas 88-93) para que un mensaje corrupto no congele la UI | S | B |
| 0.4 | `src/bridge/client.ts:144-156`: timeout por `request()` (p. ej. 5 s) con limpieza en `receive()`/`onclose`; rechazar pendientes al cerrar también en ruta desktop | S | B |
| 0.5 | Drift del mock de una línea: `mock.ts:76 patchbayActivated:false`, `mock.ts:142 recordingFormat:'wav-f32'`, omitir `hostPin:''` (`mock.ts:93`) | S | B |
| 0.6 | Borrar muertos verificados: `app.ts:44 patchbayActivated`, `app.ts:54-55 profileIndex/rules`, `graphGeometry.ts:7 HEADER_HEIGHT`, `GraphNode.vue:40 videoFilter`, `EffectsDialog.vue:13 setupEnabled` si se confirma decorativo | S | B |
| 0.7 | `index.html:8` + `vite.config.ts:38-40`: incluir `index.html` en el escaneo de windrust **o** quitar sus clases muertas y unificar el fondo en `app.css:29` (un solo fondo) | S | B |
| 0.8 | `src/app.css`: regla global `:focus-visible{outline:2px solid var(--ring)}`, quitar `outline-none` sin sustituto de `SelectRow.vue:18` | S | B |
| 0.9 | `RelayPanel.vue:13,79,209`: puerto `ref<number>` + `inputmode=numeric` + validación 0..65535 con error inline (vacío explícito ≠ accidental) | S | B |
| 0.10 | `vite.config.ts:19-21`: reportar todos los diagnósticos vía `this.error/this.warn` en vez de `throw Error` del primero | S | B |
| 0.11 | `graphGeometry.ts:32-33`: guard `node.audio?.` + `defaultAudioState` en `normalizeSnapshot` (`client.ts:45`); cambiar `SelectRow` a opciones `{value,label}` si entra en el día, si no queda para Fase 1 | S | B |

### Fase 1 — Estructura (una fuente de verdad por concepto)

**Stores.** Antes: `app.ts`+`graph.ts` monolitos → después:
- `src/stores/settings.ts` (`useSettingsStore`): codec simétrico único `fromUiSettings/toUiSettings`
  (función pura testeable en ambos sentidos, incluye `graphSearch` y `recordingFormat`, adiós
  índices `languageIndex/meterPolicyIndex/recordingSaveModeIndex` → uniones `LanguageCode/MeterPolicy`
  + tabla `const` de codec). Esfuerzo M, riesgo M.
- `src/stores/ui.ts` (`useUiStore`): diálogos/toast/relay; `src/stores/history.ts`:
  stacks `markRaw`, `withHistory(description, apply, revert)` único usado por canvas y `app`
  (push solo tras éxito con `await`, nunca fire-and-forget). Esfuerzo M, riesgo M.
- `src/stores/graph.ts` se parte en facade: `useSessionStore` (snapshot/status/connected/
  `pendingMoves` privado `markRaw`, getters `nodes/links/nodeById/portById/recorderByNodeId/
  videoFilterByNodeId`, `connect/disconnect/refresh`, poda de selección en `onSnapshot`),
  `useViewportStore` (`panX/panY/zoom/width/height`, `panBy/zoomAt/setZoom`, `ZOOM_MIN/ZOOM_MAX`
  únicos), `useSelectionStore` (`setNodes/toggleNode/selectLink/clear` con exclusión mutua;
  `pendingPortId/pointerWorld` salen del store a estado local de `GraphCanvas`, como ya hace
  `pendingNode/reroute` en `GraphCanvas.vue:22-24`), y APIs de dominio sin store propio
  (`createEffectsApi/createPatchbayApi/createRelayApi/createVideoApi(client)`) sobre un
  `rpc()` privado con contrato único corregido: **siempre throw** (o `Result`) + `app.notifyError(cause)`;
  se eliminan los `.then(notify éxito)` optimistas de `app.ts:383,389,392`. Esfuerzo L, riesgo A.
- Apariencia: fuente única = campos del nodo (`collapsed/customName/customColor`); borrar
  `collapsedNodeIds/customNodeNames/customNodeColors` de `app.ts:65-67` y el watcher de
  `App.vue:56-58`; `app` conserva solo el borrador del editor (`nodeEditorName/Color`).
  Añadir rollback generalizando el patrón de `moveNode:129-149` a `setVolume/setMuted/
  setEffectParameter/setNodeAppearance`. Esfuerzo M, riesgo M.
- Dispatch tipado: unión `AppAction`/`RailActionId` + `Record<AppAction, comando>` en vez de
  `action(name:string)`+switch; `unsupported()` desaparece como red (el compilador marca lo no
  cableado). Renombrar de paso `NodeAppearancePanel.vue/nodeEditor/node-editor` → un solo nombre
  (`NodeEditorDialog` + id de acción). Esfuerzo M, riesgo M.
- Cliente inyectable: fuera el singleton `graph.ts:7`; fábrica en `connectService`, con
  `disconnect()/close()` que limpie pending/timers. Esfuerzo M, riesgo B.

**Grafo.** Antes: `GraphCanvas.vue` 683 ln y geometría triplicada → después:
- `src/components/graph/graphGeometry.ts`: `nodeLayout(node, mode:'full'|'collapsed'|'thumbnail'):
  {width,height,headerH,panelKind,panelH,rowPitch,rows,anchors:Map<portId,{x,y}|null>}` calculado
  una vez y pasado como prop `NodeView` a `GraphNode` presentacional puro; `HEADER_H=40` única
  (`BODY_TOP=HEADER_H`), constantes de panel consumidas por template vía `:style`, SVG, minimap
  y `arrange` (mover `computeArrangedPositions` → `graphGeometry.ts` usando `nodeLayout().height+gap`).
  Esfuerzo M, riesgo M. Incluye decidir el ancla colapsado (ver §4.5).
- `src/components/graph/connections.ts`: `canConnect(output,input)` único (port-drop, node-drop
  y guard en `store.connectPorts` con `validatePortPair` + chequeo `snapshot.capabilities`) y
  `matchPorts` bipartito por fases `exacto > wildcard > Unknown al final`; identidad
  `PortRef {nodeId,portId}`. `cubicControlPoints(start,end,dirs)` único del que derivan
  `cubicPath/pointOnCubic/distanceToCubic`. Esfuerzo M, riesgo M.
- Composables nuevos en `src/composables/`: `useWindowDrag.ts` (listeners únicos + RAF,
  despacha por `kind` actual), `usePanZoom.ts` (`size/resize/wheel/grid/screenToWorld/panBy`,
  dueño único — mueren el `size` local duplicado y los 3 escritores de pan), `useVisibleGraph.ts`
  (filtro con haystack precomputado, culling, `displayPositions`, `renderedLinkPaths` memo por
  `link.id`, `rects` compartidos por box-selection/minimap/culling), `useCanvasDrag.ts`,
  `useSelection.ts`, `useConnectionDrag.ts` (sesión única `new|reroute|node` + `pendingPath`/
  `finish/connectPairs`), `useMinimap.ts` + `components/graph/Minimap.vue` y `LinkLayer.vue`.
  `GraphCanvas.vue` queda orquestador ~150 ln. Emits uniformados a `(nodeId:string)`.
  Esfuerzo L, riesgo A.

**Diálogos, relay y UI.**
- `DialogShell.vue`: API `v-model:open` (emite `update:open/close`), `title`, preset `size:
  'sm'|'md'|'lg'|'xl'|'auto'` (muere el literal `min(Xpx,calc(100% - 48px))` ×7), slots
  `default+footer`, `role=dialog aria-modal aria-label=title`, ESC→close, focus-trap simple,
  foco inicial a `[data-autofocus]`, restore de foco al cerrar, prop `closeLabel` (sale el
  store de la primitiva). Migrar `EffectsDialog` y `PreferencesDialog` (hoy con shell propio);
  mapa `DialogName→componente` en `App.vue` con `<component :is v-model:open>`; cada diálogo
  recibe solo sus props reales (`Diagnostics: kind`, `NodeAppearance: nodeId`, `VideoPreview:
  target`) en vez de leer/presetear el store. Esfuerzo M, riesgo M.
- `TabStrip` en uso **o** borrado: adoptar en `Preferences/Effects/Relay` (con `disabled`) y
  pestaña siempre local (hoy `preferencesTab` persiste en store y la de Effects no).
  `PreferencesDialog` se descompone en `PreferencesInterfaceTab.vue`, `PatchbayRulesEditor.vue`
  + `usePatchbayRuleEditor()` (fuera centinelas `-2/-1`), `useNativePathPickers()` (los 4 `choose*`),
  `PatchbayFileSection.vue` y `ScaleRow`; `NodeAppearancePanel` con refs locales y commit en
  `save`; `VideoPreviewDialog` con estado local y `useVideoPreview`; `HistoryColumn{entries,id}`
  con `:key=entry.id`. Esfuerzo L, riesgo M.
- `RelayPanel.vue` → `src/composables/useRelay.ts` (`run/pending por acción/validación/tipos`,
  helper `enabledFor(action)`) + `RelayEmitterTab/RelayReceiverTab/RelayAdvancedTab/
  RelaySessionList/RelayPeerList/RelayStatusBanners/EndpointSelect`; errores siempre vía
  `app.notifyError` mapeando a `relay.error_*` del catálogo (hoy sin usar); uniones
  `RelayCodec/RelayTransport/RelayMode` en `bridge/types.ts`; constantes `RELAY_DEFAULT_PORT`
  e ids default exportadas desde `bridge/types.ts` consumidas por panel/mock/client.
  Esfuerzo M, riesgo M.
- CSS/iconos: tokens en `:root` de `app.css` (`--surface/--border/--accent/--ring/--text-*`,
  vars de nodo `--node-selected/panel/border`) y migración de los 529 hex por oleadas;
  `AppButton` con `disabled/variant/size/type` + `aria-pressed`; `ToggleRow` con
  `role=switch/aria-checked`; `NavigationRail` con un solo `<RailButton>` y `disabled` real;
  tipo `IconName` cerrado + `AppIcon` inline SVG `currentColor` con `alt` obligatorio;
  `AppToast` con `role=status/alert` y ancestro `relative` en `App.vue`. Esfuerzo M-L, riesgo B.

**i18n/shortcuts.**
- Registro único `SHORTCUTS[{id,match,label,action:ActionId}]` en `shortcuts.ts` consumido por
  resolver, `ShortcutsDialog` (fuera literales `Ctrl+`, mueren también sus claves
  `no_results/result_count` sin usar) y dispatch; match por `event.code` para dígitos/zoom;
  helper de modificador compartido canvas/shortcuts. Esfuerzo M, riesgo B.
- `t<K extends keyof typeof en>(k:K)` con `warn` en dev si falta; `Intl.NumberFormat/Collator`
  centralizado en el store sustituyendo `toFixed`/`localeCompare` sin locale; estado del
  recorder mapeado a `canvas.recorder_*`; `watch(languageCode)→document.documentElement.lang` +
  init desde `navigator.language`; `status` tipado por clave en vez de string-matching en
  `StatusBar.vue:18`; util única `toSnakeCase`. Esfuerzo M, riesgo B.

**Build.**
- Caché de compiler/binario a nivel de plugin windrust + recompilación incremental por
  `ctx.file`; `include: ['.vue','index.html']` en el escaneo; `apply` explícito para excluir
  el plugin bajo vitest; alias `@i18n/@locales` en `vite.config.ts`+`tsconfig.json` para los
  81 imports que escapan la raíz; `tsconfig.node` para `vite.config.ts` + `src/vite-env.d.ts`
  (`vite/client` + módulo virtual); eslint flat + prettier/biome único alineando
  `@types/node`/`engines`; `strictPort` o flags `--port/--host` + alias `dev/build/preview`.
  Esfuerzo M, riesgo B.

### Fase 2 — Contratos y tests (red de seguridad ejecutable)

Orden sugerido dentro de la fase: primero lo puro barato, luego el contrato, luego montaje.

1. **Infra de tests (M/B):** `vitest.config.ts` **separado** (plugin vue + alias `@`, **sin**
   windrust — su `load` escanea WASM todos los `.vue`), `environment:'jsdom'` o
   `// @vitest-environment happy-dom` por fichero, `@vue/test-utils`, `@vitest/coverage`.
   `src/test/` compartido: `fakeSocket.ts` (de `graph.test.ts:22-39`), `bridgeWindow.ts` (de
   `client.test.ts:12-15`), `factories.ts` (`makeNode/makePort/makeLink/makeSnapshot(overrides)`,
   `audioState()/port()` para el bloque repetido ×4 de `mock.ts:28-67`). `mock.ts` deja de ser
   fixture canónica: queda etiquetado `demo` y se crean dos fixtures (`demoSnapshot`,
   snapshot con audio `unsupported` MIDI fiel al driver real).
2. **Tests puros inmediatos (S/B, sin tocar producción):** tabla completa de las 8 funciones de
   `graphGeometry.ts` (ramas thumbnail/collapsed, `splitPorts`, `cubicPath/pointOnCubic/
   distanceToCubic`, valores absolutos no solo deltas); `connections.ts` con el robo
   `Unknown`/greedy, fallback `pair(false)`, pin ajeno; matriz completa de `shortcuts.ts`
   (bare `a/t/0-3`, zoom `+/-/=/-`, `Backspace`, repeat, Ctrl+F en macOS);
   `catalogs.test.ts` con paridad de placeholders, claves usadas ⊆ catálogo (scan de
   `.t("…")`) y ramas de `translate`; extraer antes `sanitize/canvasFilter` y `arrange.ts`
   (`computeArrangedPositions` exportada) para poder testearlos.
3. **Stores y cliente fijando el contrato nuevo (M/M):** `app.test.ts` (round-trip
   hydrate↔payload como propiedad, undo/redo con rollback, `notify` con fake timers);
   ampliar `graph.test.ts` parametrizando por dominio; `client.test.ts` de contrato por
   transporte (WS onclose/reconnect, `ok:false→reject`, id desconocido, JSON malformado,
   timeout) buscando llamadas por `id` en vez de `calls[N]`; validador `validateSnapshot()`
   compartido (unicidad de ids de puerto, integridad puerto/link→nodo,
   `protocolVersion===1`).
4. **Contrato Rust↔TS (M/M):**
   - Sobre único discriminado: `ok:true+snapshot|diagnostics|preview / ok:false{error}`
     modelado en **ambos** lados (hoy `runtime.rs:76-87`/`socket.rs:56-60` son `json!` sueltos
     y `types.ts:333-347` no cubre `diagnostics/preview/backend`).
   - `UiRequest` tipado: `request<K extends UiCommand>(cmd:K, payload:Payload<K>)`; errores
     `{code,message,requestId}` en Rust y clase `GraphError(code,…)` en TS.
   - `protocolVersion` gateada en `receive()` antes de pedir snapshot; `hello` gestionado.
   - Opcionalidad exacta: `?` solo donde Rust usa `skip_serializing_if`.
   - Pin ejecutable: fixture JSON serializado del protocolo Rust + test que compara forma y
     `protocolVersion` (mínimo viable si no hay codegen; ver §4.1).
   - Cola de 1 outstanding en el cliente con coalescing de `moveNode/setVolume`.
5. **Montaje de componentes (L/M), por orden de lógica:** `Preferences`, `Diagnostics`,
   `VideoPreview`, `Effects`, `RelayPanel` (sobre el futuro `useRelay`), `GraphCanvas`
   (3-4 tests pointer/wheel con Pinia tras extraer `useCanvasDrag/usePanZoom`), `App`.
6. **Transporte mock (L/M):** interfaz `GraphTransport` (`Desktop/Ws/Mock`), `MockTransport`
   que responda `request()` mutando el snapshot y emita eventos, selección por
   `VITE_GRAPH_TRANSPORT` con auto-detección desktop como fallback; factory única
   `defaultRelayStatus()` derivada de los defaults de config Rust, compartida por mock y
   `emptyRelayStatus`, con test de igualdad; misma normalización para la fixture inicial y
   para snapshots de red (hoy el mock nunca pasa por `normalizeSnapshot`).

## 4. Decisiones abiertas para el usuario (máx. 5)

1. **¿Codegen Rust→TS (`ts-rs`/specta) o pin manual con fixture?**
   Hoy el crate `pw-graph-ui-protocol` solo depende de `serde` y el sobre ni es un tipo Rust.
   *Recomendación:* primero tipar el sobre + `UiRequest` como structs Rust reales y generar
   `types.ts` con `ts-rs` con chequeo en CI; si el coste en el crate es inaceptable, pin con
   fixture JSON + test de contrato (paso 4 de Fase 2) como mínimo.
2. **¿Alcance del transporte mock en `dev:web`?**
   Hoy sin mock real: el navegador reintenta WS cada 2 s para siempre. *Recomendación:*
   `MockTransport` completo tras `GraphTransport` con `VITE_GRAPH_TRANSPORT=mock|auto`
   (Fase 2, paso 6) — es lo que desbloquea desarrollar/demo sin backend; si solo se quiere
   arranque visual, basta la fixture inicial actual corregida (Fase 0.5).
3. **¿Fuente única de apariencia: snapshot o store?**
   Las auditorías proponen el snapshot (`UiNode.collapsed/customName/customColor`) y borrar los
   Maps de `app.ts`. *Recomendación:* snapshot como única verdad con un solo writer
   (`setNodeAppearance` con rollback); el borrador del editor se queda en local del diálogo.
   Alternativa válida (Maps en store) solo si el backend no debe persistir apariencia.
4. **¿Un solo gestor de paquetes (bun) y qué hacer con windrust?**
   `bun.lock` está trackeado, `package-lock.json` ya divergió, y `@windrust/wasm` viene de un
   tarball GitHub sin pin. *Recomendación:* bun único (`packageManager`, `.gitignore` del lock
   npm, `@types/node` alineado a LTS, `engines`); vendorizar el tarball de windrust o publicar
   en npm con hash pineado en el lock canónico. Si el equipo pasa a npm, el cambio es simétrico:
   borrar `bun.lock` y los `bun run` de `package.json:9-11`.
5. **¿Qué hace una link hacia un nodo colapsado/thumbnail?**
   Hoy se dibuja hacia filas invisibles (Yoff=97 con altura 50/62). Opciones: anclar al header,
   ocultar la link, o anclar a un puerto fantasma. *Recomendación:* anclar al header
   (`anchors` en `null` → punto en el borde del header en `nodeLayout`) — conserva la
   conectividad visible sin mentir en geometría; requiere confirmar con producto porque
   también afecta al matching ambiguo (`canConnect` con `Unknown`: ¿se permite conectar
   puertos dont-care o se exige tipo+canal exactos?).

## 5. Qué NO tocar

- **Naming del protocolo:** `snake_case` Rust → `camelCase` TS vía
  `serde rename_all=camelCase` (`crates/pw-graph-ui-protocol/src/lib.rs:11` y ss. + renames
  explícitos en `UiRequest`) está verificado consistente, y los **57 nombres de comando
  coinciden hoy** entre Rust y TS (49 literales + 8 vía uniones `action` en
  `src/stores/graph.ts:209,217`). No renombrar comandos en el refactor.
- **Catálogos i18n:** conjuntos `en=es=fr` idénticos (874 c/u, sin duplicados), paridad de
  placeholders completa y 313/313 claves usadas presentes — verificado. No podar secciones
  (`cli/tray/screen/port/connect/menu`) sin contrato con Rust: son compartidas y su uso
  fuera de desktop no está verificado aquí.
- **Handler único de teclado** en `src/App.vue:33` (no hay `keydown` en `GraphCanvas.vue`) y
  la ubicación de los atajos fuera del canvas: correctos; el problema es el registro y el
  dispatch stringly, no la duplicidad de listeners.
- **Cleanup existente** de drag/ResizeObserver en `GraphCanvas.vue:563-566` y keys estables
  de listas (`node.id`, `link.id`, `hit-${link.id}`, `mini-${node.id}`): verificados correctos.
  El refactor de `useWindowDrag` es por acoplamiento, no por leak.
- **Test/verificaciones verdes actuales:** `vue-tsc --noEmit` exit 0, suite 24/24
  (`graph.test.ts` 5/5). Son la red de Fase 0: no debilitar asserts para pasar un refactor.
- **Alias `@/`** (78 imports cross-dir vs 15 relativos sibling, 0 `../` salvo
  `catalogs.ts`): consistente; solo falta documentarlo/forzarlo con lint.
- **El backend demo como fixture visual:** `mock.ts` es transcripción fiel del demo Rust
  (`fixtures.rs`/`demo.rs`, capabilities idénticas). No «corregirlo» hacia el driver PipeWire
  real: la propuesta es tener **dos** fixtures etiquetadas, no sustituir una por otra.
- Fuera de alcance de esta propuesta: los crates Rust consumidores (`pw-graph-app`,
  ui-service) más allá de tipar el sobre/`UiRequest` que consuma el frontend.
