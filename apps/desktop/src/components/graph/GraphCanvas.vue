<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, shallowRef } from "vue"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"
import type { UiLink, UiNode, UiPort } from "@/bridge/types"
import { NODE_WIDTH, cubicPath, distanceToCubic, nodeAccent, nodeHeight, portPosition as nodePortPosition } from "./graphGeometry"
import { connectionPairs, type PortPair } from "./connections"
import GraphNode from "./GraphNode.vue"

const store = useGraphStore()
const app = useAppStore()
const viewport = shallowRef<HTMLElement | null>(null)
const raisedNodeId = ref<string | null>(null)
const size = reactive({ width: 1, height: 1 })
let resizeObserver: ResizeObserver | null = null

type PanDrag = { kind: "pan"; startX: number; startY: number; panX: number; panY: number }
type BoxDrag = { kind: "box"; startX: number; startY: number; x: number; y: number; active: boolean; additive: boolean }
type Position = { x: number; y: number }
type NodeDrag = { kind: "node"; startX: number; startY: number; offset: Position; origins: Map<string, Position> }
type CanvasDrag = (PanDrag | BoxDrag | NodeDrag | { kind: "connection" }) & { pointerId: number; button: number }
const drag = reactive<{ current: CanvasDrag | null }>({ current: null })
const reroute = reactive<{ current: { link: UiLink; end: "output" | "input" } | null }>({ current: null })
const pendingNode = reactive<{ id: string | null }>({ id: null })

const visibleNodes = computed(() => store.nodes.filter((node) => {
  if (app.mediaFilter !== "all" && !node.ports.some((port) => port.portType.toLowerCase().includes(app.mediaFilter === "midi" ? "midi" : app.mediaFilter))) return false
  if (!app.searchText.trim()) return true
  const query = app.searchText.trim().toLowerCase()
  return [node.name, node.applicationName ?? "", node.processBinary ?? "", node.nodeType, ...node.ports.map((port) => port.name)].join(" ").toLowerCase().includes(query)
}))
const visibleNodeIds = computed(() => new Set(visibleNodes.value.map((node) => node.id)))
const visibleLinks = computed(() => store.links.filter((link) => {
  const output = store.portById(link.outputPort)
  const input = store.portById(link.inputPort)
  return output && input && visibleNodeIds.value.has(output.nodeId) && visibleNodeIds.value.has(input.nodeId)
}))

const viewportWorld = computed(() => {
  const margin = 160 / store.zoom
  const minX = -store.panX / store.zoom - margin
  const minY = -store.panY / store.zoom - margin
  return {
    minX,
    minY,
    maxX: minX + size.width / store.zoom + margin * 2,
    maxY: minY + size.height / store.zoom + margin * 2,
  }
})
function intersectsViewport(minX: number, minY: number, maxX: number, maxY: number) {
  const viewport = viewportWorld.value
  return maxX >= viewport.minX && minX <= viewport.maxX && maxY >= viewport.minY && minY <= viewport.maxY
}
function displayPosition(node: UiNode): Position {
  const active = drag.current
  if (active?.kind !== "node") return node
  const origin = active.origins.get(node.id)
  if (!origin) return node
  return { x: origin.x + active.offset.x, y: origin.y + active.offset.y }
}

const renderedNodes = computed(() => visibleNodes.value.filter((node) => {
  const { x, y } = displayPosition(node)
  return intersectsViewport(x, y, x + NODE_WIDTH, y + nodeHeightFor(node))
}))
const renderedLinks = computed(() => visibleLinks.value.filter((link) => {
  const endpoints = linkEndpoints(link)
  return intersectsViewport(
    Math.min(endpoints.start.x, endpoints.end.x) - 32,
    Math.min(endpoints.start.y, endpoints.end.y) - 32,
    Math.max(endpoints.start.x, endpoints.end.x) + 32,
    Math.max(endpoints.start.y, endpoints.end.y) + 32,
  )
}))

function portPosition(portId: string) {
  const port = store.portById(portId)
  if (!port) return { x: 0, y: 0 }
  const node = store.nodeById(port.nodeId)
  if (!node) return { x: 0, y: 0 }
  return nodePortPosition(node, portId, displayPosition(node))
}

function linkEndpoints(link: UiLink) {
  return { start: portPosition(link.outputPort), end: portPosition(link.inputPort) }
}

function linkPath(link: UiLink) {
  const endpoints = linkEndpoints(link)
  return cubicPath(endpoints.start, endpoints.end, true, false)
}

function linkStroke(link: UiLink) {
  const port = store.portById(link.outputPort) ?? store.portById(link.inputPort)
  return port?.color || "#8fa3b8"
}

function pendingPath() {
  if (reroute.current) {
    const endpoints = linkEndpoints(reroute.current.link)
    const fixed = reroute.current.end === "output" ? endpoints.end : endpoints.start
    const fixedIsInput = reroute.current.end === "output"
    return cubicPath(fixedIsInput ? store.pointerWorld : fixed, fixedIsInput ? fixed : store.pointerWorld, !fixedIsInput, fixedIsInput)
  }
  if (pendingNode.id) {
    const node = store.nodeById(pendingNode.id)
    if (!node) return ""
    const anchor = { x: node.x + NODE_WIDTH / 2, y: node.y + nodeHeightFor(node) / 2 }
    const outputFirst = node.ports.some((port) => port.direction === "Source")
    return cubicPath(outputFirst ? anchor : store.pointerWorld, outputFirst ? store.pointerWorld : anchor, outputFirst, !outputFirst)
  }
  if (!store.pendingPortId) return ""
  const port = store.portById(store.pendingPortId)
  if (!port) return ""
  const anchor = portPosition(store.pendingPortId)
  const outputFirst = port.direction === "Source"
  return cubicPath(outputFirst ? anchor : store.pointerWorld, outputFirst ? store.pointerWorld : anchor, outputFirst, !outputFirst)
}

function hitRerouteEndpoint(point: { x: number; y: number }) {
  for (const link of renderedLinks.value) {
    if (!link.mutable) continue
    const endpoints = linkEndpoints(link)
    if (Math.hypot(point.x - endpoints.start.x, point.y - endpoints.start.y) <= 12 / store.zoom) return { link, end: "output" as const }
    if (Math.hypot(point.x - endpoints.end.x, point.y - endpoints.end.y) <= 12 / store.zoom) return { link, end: "input" as const }
  }
  return null
}

function hitLink(point: { x: number; y: number }) {
  return renderedLinks.value.find((link) => {
    const endpoints = linkEndpoints(link)
    return distanceToCubic(point, endpoints.start, endpoints.end) <= 9 / store.zoom
  })
}

function nodeHeightFor(node: UiNode) {
  return nodeHeight(node, app.thumbnailView, app.isCollapsed(node.id))
}

function screenToWorld(clientX: number, clientY: number) {
  const rect = viewport.value?.getBoundingClientRect()
  const left = rect?.left ?? 0
  const top = rect?.top ?? 0
  return {
    x: (clientX - left - store.panX) / store.zoom,
    y: (clientY - top - store.panY) / store.zoom,
  }
}

function updatePointer(event: PointerEvent) {
  store.pointerWorld = screenToWorld(event.clientX, event.clientY)
}

function beginWindowDrag() {
  window.addEventListener("pointermove", onPointerMove)
  // Port and node targets consume connection drops. Other gestures must
  // finish in capture phase even when released over one of these targets.
  window.addEventListener("pointerup", onDragPointerUp, drag.current?.kind !== "connection")
  window.addEventListener("pointercancel", onDragPointerCancel, true)
  window.addEventListener("blur", clearWindowDrag)
}

function clearWindowDrag() {
  if (moveFrame) cancelAnimationFrame(moveFrame)
  moveFrame = 0
  pendingMove = null
  drag.current = null
  store.pendingPortId = null
  pendingNode.id = null
  reroute.current = null
  window.removeEventListener("pointermove", onPointerMove)
  window.removeEventListener("pointerup", onDragPointerUp, false)
  window.removeEventListener("pointerup", onDragPointerUp, true)
  window.removeEventListener("pointercancel", onDragPointerCancel, true)
  window.removeEventListener("blur", clearWindowDrag)
}

function onDragPointerUp(event: PointerEvent) {
  const active = drag.current
  if (active?.pointerId !== event.pointerId || active.button !== event.button) return
  if (active.kind === "node" && (app.connectMode === "easy" || app.connectThrough)
    && active.origins.size === 1 && Math.hypot(event.clientX - active.startX, event.clientY - active.startY) > 4) {
    const [id] = active.origins.keys()
    const target = document.elementsFromPoint(event.clientX, event.clientY)
      .find(element => element instanceof HTMLElement && element.dataset.graphNode && element.dataset.graphNode !== id)
    const targetId = target?.getAttribute("data-graph-node")
    const start = store.nodeById(id)
    const end = targetId ? store.nodeById(targetId) : undefined
    if (start && end) {
      clearWindowDrag()
      const pairs = connectionPairs(start, end)
      void connectPairs(app.connectMode === "easy" ? pairs : pairs.slice(0, 1))
      return
    }
  }
  updateDragPosition(event)
  endDrag()
}

function onDragPointerCancel(event: PointerEvent) {
  if (drag.current?.pointerId === event.pointerId) clearWindowDrag()
}

function startCanvasPointer(event: PointerEvent) {
  if (drag.current || (event.button !== 0 && event.button !== 1)) return
  updatePointer(event)
  if (event.button === 1) {
    drag.current = { kind: "pan", pointerId: event.pointerId, button: event.button, startX: event.clientX, startY: event.clientY, panX: store.panX, panY: store.panY }
    beginWindowDrag()
    return
  }
  const point = screenToWorld(event.clientX, event.clientY)
  const endpoint = hitRerouteEndpoint(point)
  if (endpoint) {
    reroute.current = endpoint
    beginConnection(event)
    return
  }
  const link = hitLink(point)
  if (link) {
    store.selectLink(link)
    return
  }
  store.clearSelection()
  drag.current = { kind: "box", pointerId: event.pointerId, button: event.button, startX: point.x, startY: point.y, x: point.x, y: point.y, active: false, additive: event.shiftKey }
  beginWindowDrag()
}

function startNodeDrag(event: PointerEvent, node: UiNode) {
  if (drag.current || event.button !== 0) return
  raisedNodeId.value = node.id
  if (!store.selectedNodeIds.has(node.id)) store.selectNode(node, event.shiftKey)
  const origins = new Map<string, Position>()
  for (const id of store.selectedNodeIds) {
    const target = store.nodeById(id)
    if (target) origins.set(id, { x: target.x, y: target.y })
  }
  origins.set(node.id, { x: node.x, y: node.y })
  drag.current = {
    kind: "node",
    pointerId: event.pointerId,
    button: event.button,
    startX: event.clientX,
    startY: event.clientY,
    offset: { x: 0, y: 0 },
    origins,
  }
  beginWindowDrag()
}

function selectNode(event: PointerEvent, node: UiNode) {
  if (drag.current) return
  raisedNodeId.value = node.id
  store.selectNode(node, event.shiftKey)
}

function boxRect() {
  if (drag.current?.kind !== "box") return { x: 0, y: 0, width: 0, height: 0 }
  return {
    x: Math.min(drag.current.startX, drag.current.x),
    y: Math.min(drag.current.startY, drag.current.y),
    width: Math.abs(drag.current.x - drag.current.startX),
    height: Math.abs(drag.current.y - drag.current.startY),
  }
}

function applyBoxSelection() {
  if (drag.current?.kind !== "box") return
  const rect = boxRect()
  if (!drag.current.additive) store.selectedNodeIds.clear()
  for (const node of visibleNodes.value) {
    const width = NODE_WIDTH
    const height = nodeHeightFor(node)
    const intersects = node.x < rect.x + rect.width && node.x + width > rect.x && node.y < rect.y + rect.height && node.y + height > rect.y
    if (intersects) store.selectedNodeIds.add(node.id)
  }
}

function onPointerMove(event: PointerEvent) {
  const active = drag.current
  if (active?.pointerId !== event.pointerId) return
  if ((event.buttons & (active.button === 1 ? 4 : 1)) === 0) {
    // A release outside the window may only be reported on the next move.
    endDrag()
    return
  }
  pendingMove = event
  if (!moveFrame) moveFrame = requestAnimationFrame(() => {
    moveFrame = 0
    if (pendingMove) updateDragPosition(pendingMove)
    pendingMove = null
  })
}

let pendingMove: PointerEvent | null = null
let moveFrame = 0

function updateDragPosition(event: PointerEvent) {
  if (!drag.current) return
  if (drag.current.kind === "connection") {
    updatePointer(event)
  } else if (drag.current.kind === "pan") {
    store.panX = drag.current.panX + event.clientX - drag.current.startX
    store.panY = drag.current.panY + event.clientY - drag.current.startY
  } else if (drag.current.kind === "box") {
    const point = screenToWorld(event.clientX, event.clientY)
    drag.current.x = point.x
    drag.current.y = point.y
    if (Math.abs(point.x - drag.current.startX) > 4 / store.zoom || Math.abs(point.y - drag.current.startY) > 4 / store.zoom) drag.current.active = true
  } else {
    const dx = event.clientX - drag.current.startX
    const dy = event.clientY - drag.current.startY
    drag.current.offset = Math.abs(dx) + Math.abs(dy) > 2
      ? { x: Math.round(dx / store.zoom), y: Math.round(dy / store.zoom) }
      : { x: 0, y: 0 }
  }
}

function endDrag() {
  if (drag.current?.kind === "box") {
    if (drag.current.active) applyBoxSelection()
  } else if (drag.current?.kind === "node") {
    const { offset, origins } = drag.current
    if (offset.x || offset.y) {
      const before = [...origins].filter(([id]) => store.nodeById(id))
        .map(([id, position]) => ({ id, ...position }))
      const after = before.map(({ id, x, y }) => ({ id, x: x + offset.x, y: y + offset.y }))
      for (const moved of after) void store.moveNode(moved.id, moved.x, moved.y)
      if (after.length) app.pushHistory({
        description: after.length === 1 ? app.t("history.move_node") : app.t("history.move_nodes"),
        undo: async () => {
          for (const moved of before) await store.moveNode(moved.id, moved.x, moved.y)
        },
        redo: async () => {
          for (const moved of after) await store.moveNode(moved.id, moved.x, moved.y)
        },
      })
    }
  }
  clearWindowDrag()
}

function onWheel(event: WheelEvent) {
  if (drag.current) return
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? size.height : 1
  const dx = event.deltaX * unit
  const dy = event.deltaY * unit
  if (event.ctrlKey || event.metaKey) {
    const rect = viewport.value?.getBoundingClientRect()
    if (!rect) return
    const atX = event.clientX - rect.left
    const atY = event.clientY - rect.top
    store.zoomAt(Math.exp(-dy * 0.002), atX, atY)
  } else if (event.shiftKey) {
    store.panX -= Math.abs(dx) > Math.abs(dy) ? dx : dy
  } else {
    store.panX -= dx
    store.panY -= dy
  }
}

async function connectPairs(pairs: PortPair[]) {
  if (!pairs.length) {
    app.notify(app.t("status.easy_connect_no_pairs"), true)
    return
  }
  const created: PortPair[] = []
  let existing = 0
  for (const pair of pairs) {
    if (store.links.some(link => link.outputPort === pair.output && link.inputPort === pair.input)) {
      existing++
      continue
    }
    if (!await store.connectPorts(pair.output, pair.input)) {
      app.notify(store.status, true)
      break
    }
    created.push(pair)
  }
  if (existing === pairs.length) app.notify(app.t("status.easy_connect_existing", { existing }))
  if (!created.length) return
  app.pushHistory({
    description: app.t("history.connect_ports"),
    undo: async () => {
      for (const { output, input } of created) {
        const link = store.links.find(link => link.outputPort === output && link.inputPort === input)
        if (link?.mutable) await store.disconnectLink(link.id)
      }
    },
    redo: async () => {
      for (const { output, input } of created) await store.connectPorts(output, input)
    },
  })
}

function setVolumeWithHistory(node: UiNode, value: number) {
  const before = node.audio.volume ?? 1
  void store.setVolume(node.id, value)
  app.pushHistory({
    description: app.t("history.change_volume"),
    undo: () => store.setVolume(node.id, before),
    redo: () => store.setVolume(node.id, value),
  })
}

function setMutedWithHistory(node: UiNode, muted: boolean) {
  const before = node.audio.muted ?? false
  void store.setMuted(node.id, muted)
  app.pushHistory({
    description: app.t(muted ? "history.mute_node" : "history.unmute_node"),
    undo: () => store.setMuted(node.id, before),
    redo: () => store.setMuted(node.id, muted),
  })
}

function beginConnection(event: PointerEvent) {
  // Touch and pen can implicitly capture the pointer on the starting port.
  const origin = event.target
  if (origin instanceof Element && origin.hasPointerCapture(event.pointerId)) {
    origin.releasePointerCapture(event.pointerId)
  }
  drag.current = { kind: "connection", pointerId: event.pointerId, button: event.button }
  updatePointer(event)
  beginWindowDrag()
}

function startConnection(event: PointerEvent, port: UiPort) {
  if (drag.current || event.button !== 0) return
  event.preventDefault()
  store.pendingPortId = port.id
  beginConnection(event)
}

function isConnectionDrop(event: PointerEvent) {
  const active = drag.current
  return active?.kind === "connection" && active.pointerId === event.pointerId && active.button === event.button
}

async function finishConnection(event: PointerEvent, port: UiPort) {
  if (!isConnectionDrop(event)) return
  const active = reroute.current
  if (!active && (app.connectMode === "easy" || pendingNode.id)) {
    const target = store.nodeById(port.nodeId)
    if (target) finishNodeConnection(event, target, port)
    else clearWindowDrag()
    return
  }
  const start = store.pendingPortId ? store.portById(store.pendingPortId) : undefined
  clearWindowDrag()
  if (active) {
    const original = active.link
    const stillPresent = () => store.links.some(link => link.mutable && link.id === original.id
      && link.outputPort === original.outputPort && link.inputPort === original.inputPort)
    if (!stillPresent()) return
    if (active.end === "output" && (port.direction !== "Source" || port.id === original.outputPort)) return
    if (active.end === "input" && (port.direction !== "Sink" || port.id === original.inputPort)) return
    const fixedPortId = active.end === "output" ? active.link.inputPort : active.link.outputPort
    const output = active.end === "output" ? port.id : fixedPortId
    const input = active.end === "output" ? fixedPortId : port.id
    if (output === input) return
    const outputType = store.portById(output)?.portType
    const inputType = store.portById(input)?.portType
    if (!outputType || outputType !== inputType) return
    if (await store.connectPorts(output, input) && stillPresent()) await store.disconnectLink(original.id)
    return
  }
  if (!start || start.id === port.id) return
  const output = start.direction === "Source" ? start : port.direction === "Source" ? port : undefined
  const input = start.direction === "Sink" ? start : port.direction === "Sink" ? port : undefined
  if (!output || !input || output.portType !== input.portType) return
  await connectPairs([{ output: output.id, input: input.id }])
}

function startNodeConnection(event: PointerEvent, node: UiNode) {
  if (drag.current || event.button !== 0) return
  pendingNode.id = node.id
  raisedNodeId.value = node.id
  store.selectNode(node, event.shiftKey)
  beginConnection(event)
}

function finishNodeConnection(event: PointerEvent, node: UiNode, target?: UiPort) {
  if (!isConnectionDrop(event)) return
  if (reroute.current) return clearWindowDrag()
  const pin = store.pendingPortId ? store.portById(store.pendingPortId) : undefined
  const sourceId = pendingNode.id ?? pin?.nodeId
  const start = sourceId ? store.nodeById(sourceId) : undefined
  clearWindowDrag()
  if (!start || start.id === node.id) return
  if (app.connectMode !== "easy" && !app.connectThrough) return
  const pairs = connectionPairs(start, node, pin, target)
  void connectPairs(app.connectMode === "easy" ? pairs : pairs.slice(0, 1))
}

function openVideoPreview(node: UiNode) {
  const filter = store.videoFilterForNode(node.id)
  app.videoPreviewTarget = node.videoPreviewTarget ?? filter?.instanceId ?? "capture"
  app.videoPreviewTitle = node.nodeType === "NativeMedia"
    ? node.customName || node.name
    : filter ? app.t("video.preview_filter_title", { name: filter.instanceId }) : app.t("video.preview_capture_title")
  app.videoPreviewStatus = filter?.summary ?? (store.snapshot.screenCast.nodeId === node.id ? `${store.snapshot.screenCast.state} · ${store.snapshot.screenCast.source ?? "capture"}` : app.t("video.stream_inactive"))
  app.open("videoPreview")
}

function stopNodeVideo(node: UiNode) {
  if (store.snapshot.screenCast.nodeId === node.id) void store.stopScreenCast()
}

const gridStyle = computed(() => {
  const spacing = 24 * store.zoom
  return {
    backgroundImage: "linear-gradient(to right, #27313a 1px, transparent 1px), linear-gradient(to bottom, #27313a 1px, transparent 1px)",
    backgroundSize: `${spacing}px ${spacing}px`,
    backgroundPosition: `${store.panX % spacing}px ${store.panY % spacing}px`,
  }
})

const minimap = computed(() => {
  const nodes = visibleNodes.value
  const visibleMinX = -store.panX / store.zoom
  const visibleMinY = -store.panY / store.zoom
  const visibleWidth = size.width / store.zoom
  const visibleHeight = size.height / store.zoom
  let minX = Math.min(visibleMinX, 0)
  let minY = Math.min(visibleMinY, 0)
  let maxX = Math.max(visibleMinX + visibleWidth, 1600)
  let maxY = Math.max(visibleMinY + visibleHeight, 1200)
  for (const node of nodes) {
    const { x, y } = displayPosition(node)
    minX = Math.min(minX, x)
    minY = Math.min(minY, y)
    maxX = Math.max(maxX, x + NODE_WIDTH)
    maxY = Math.max(maxY, y + nodeHeightFor(node))
  }
  const inset = 8
  const scale = Math.min((190 - inset * 2) / Math.max(1, maxX - minX), (140 - inset * 2) / Math.max(1, maxY - minY))
  return { minX, minY, scale, inset, visibleMinX, visibleMinY, visibleWidth, visibleHeight }
})

function minimapNavigate(event: PointerEvent) {
  if (drag.current) return
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
  const x = event.clientX - rect.left
  const y = event.clientY - rect.top
  const worldX = minimap.value.minX + (x - minimap.value.inset) / minimap.value.scale
  const worldY = minimap.value.minY + (y - minimap.value.inset) / minimap.value.scale
  store.panX = size.width / 2 - worldX * store.zoom
  store.panY = size.height / 2 - worldY * store.zoom
}

onMounted(() => {
  if (!viewport.value) return
  resizeObserver = new ResizeObserver(([entry]) => {
    size.width = store.viewportWidth = entry.contentRect.width
    size.height = store.viewportHeight = entry.contentRect.height
  })
  resizeObserver.observe(viewport.value)
  size.width = store.viewportWidth = viewport.value.clientWidth
  size.height = store.viewportHeight = viewport.value.clientHeight
})

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
  clearWindowDrag()
})
</script>

<template>
  <section
    ref="viewport"
    class="relative h-full touch-none overflow-hidden bg-[#191d24]"
    :class="drag.current?.kind === 'pan' ? 'cursor-grabbing' : store.pendingPortId || pendingNode.id || reroute.current ? 'cursor-crosshair' : ''"
    @pointerdown="startCanvasPointer"
    @wheel.prevent="onWheel"
    @contextmenu.prevent
    :style="gridStyle"
  >
    <svg
      class="absolute left-0 top-0 overflow-hidden"
      :style="{ width: `${size.width}px`, height: `${size.height}px`, pointerEvents: 'none' }"
    >
      <g :transform="`translate(${store.panX} ${store.panY}) scale(${store.zoom})`">
        <path
          v-for="link in renderedLinks"
          :key="`hit-${link.id}`"
          :d="linkPath(link)"
          fill="none"
          stroke="transparent"
          :stroke-width="18 / store.zoom"
          style="pointer-events: stroke"
          @pointerdown.stop="!drag.current && store.selectLink(link)"
        />
        <path
          v-for="link in renderedLinks"
          :key="link.id"
          :d="linkPath(link)"
          fill="none"
          :stroke="store.selectedLinkId === link.id ? '#62a8ff' : linkStroke(link)"
          :stroke-width="store.selectedLinkId === link.id ? 3 : 2"
          stroke-linecap="round"
          :opacity="link.mutable ? 1 : 0.68"
        />
        <path
          v-if="store.pendingPortId || pendingNode.id || reroute.current"
          :d="pendingPath()"
          fill="none"
          stroke="#62a8ff"
          stroke-width="2"
          stroke-dasharray="7 5"
          stroke-linecap="round"
        />
      </g>
    </svg>
    <div
      class="pointer-events-none absolute inset-0 origin-top-left"
      :style="{ transform: `translate(${store.panX}px, ${store.panY}px) scale(${store.zoom})` }"
    >
      <div
        v-if="drag.current?.kind === 'box' && drag.current.active"
        class="pointer-events-none absolute z-30 border border-[#62a8ff] bg-[#62a8ff20]"
        :style="{ left: `${boxRect().x}px`, top: `${boxRect().y}px`, width: `${boxRect().width}px`, height: `${boxRect().height}px` }"
      />
      <GraphNode
        v-for="node in renderedNodes"
        :key="node.id"
        :node="node"
        :position="displayPosition(node)"
        :selected="store.selectedNodeIds.has(node.id)"
        :class="node.id === raisedNodeId ? 'z-20' : store.selectedNodeIds.has(node.id) ? 'z-10' : ''"
        :compact="app.thumbnailView"
        @drag-start="startNodeDrag"
        @select="selectNode"
        @port-start="startConnection"
        @port-end="finishConnection"
        @volume="(nodeId, value) => { const target = store.nodeById(nodeId); if (target) setVolumeWithHistory(target, value) }"
        @mute="(nodeId, muted) => { const target = store.nodeById(nodeId); if (target) setMutedWithHistory(target, muted) }"
        @collapse="app.toggleCollapse(node.id)"
        @open-appearance="app.openNodeEditor(node.id)"
        @node-connect-start="startNodeConnection"
        @node-connect-end="finishNodeConnection"
        @recorder-action="store.recorderAction"
        @video-preview="openVideoPreview"
        @video-stop="stopNodeVideo"
      />
    </div>

    <div v-if="!visibleNodes.length" class="pointer-events-none absolute inset-0 flex items-center justify-center">
      <div class="rounded-lg border border-[#3f4c59] bg-[#202833dd] px-5 py-4 text-center shadow-xl">
        <img src="/icons/brand.svg" class="mx-auto mb-2 h-10 w-10 opacity-80" alt="" />
        <div class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("search.no_nodes") }}</div>
        <div class="mt-1 text-[11px] text-[#8798a7]">{{ app.t("search.no_nodes_hint") }}</div>
      </div>
    </div>

    <div
      v-if="app.showMinimap"
      class="absolute bottom-[22px] right-[22px] h-[140px] w-[190px] overflow-hidden rounded-[5px] border border-[#3c4956] bg-[#12171deb]"
      @pointerdown.stop="minimapNavigate"
      @pointermove="($event.buttons & 1) && minimapNavigate($event)"
    >
      <div
        v-for="node in visibleNodes"
        :key="`mini-${node.id}`"
        class="absolute rounded-[1px]"
        :style="{
          left: `${minimap.inset + (displayPosition(node).x - minimap.minX) * minimap.scale}px`,
          top: `${minimap.inset + (displayPosition(node).y - minimap.minY) * minimap.scale}px`,
          width: `${Math.max(2, NODE_WIDTH * minimap.scale)}px`,
          height: `${Math.max(2, nodeHeightFor(node) * minimap.scale)}px`,
          background: nodeAccent(node),
        }"
      />
      <div
        class="absolute border border-[#8fc3ff] bg-[#62a8ff1a]"
        :style="{
          left: `${minimap.inset + (minimap.visibleMinX - minimap.minX) * minimap.scale}px`,
          top: `${minimap.inset + (minimap.visibleMinY - minimap.minY) * minimap.scale}px`,
          width: `${minimap.visibleWidth * minimap.scale}px`,
          height: `${minimap.visibleHeight * minimap.scale}px`,
        }"
      />
    </div>
  </section>
</template>
