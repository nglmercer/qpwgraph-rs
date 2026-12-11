<script setup lang="ts">
import { onBeforeUnmount, reactive, ref } from "vue"
import { useGraphStore } from "@/stores/graph"
import type { UiNode, UiPort } from "@/bridge/types"
import GraphNode from "./GraphNode.vue"

const store = useGraphStore()
const viewport = ref<HTMLElement | null>(null)
const NODE_WIDTH = 232
const NODE_BORDER = 1
const HEADER_HEIGHT = 44
const ROW_STRIDE = 28
const CONTROLS_HEIGHT = 41
const PORT_LIST_PADDING_Y = 8
const PORT_ROW_CENTER = 12
const PORT_CENTER_X_INSET = 15

type PanDrag = { kind: "pan"; startX: number; startY: number; panX: number; panY: number }
type NodeDrag = { kind: "node"; node: string; offsetX: number; offsetY: number; x: number; y: number }
const drag = reactive<{ current: PanDrag | NodeDrag | null }>({ current: null })

function nodes() {
  return store.nodes
}

function links() {
  return store.links
}

function portPosition(portId: string) {
  const port = store.portById(portId)
  if (!port) return { x: 0, y: 0 }
  const node = store.nodeById(port.nodeId)
  if (!node) return { x: 0, y: 0 }
  const sameDirection = node.ports.filter((candidate) => candidate.direction === port.direction)
  const index = Math.max(0, sameDirection.findIndex((candidate) => candidate.id === port.id))
  const controls = node.audio.volumeWritable ? CONTROLS_HEIGHT : 0
  return {
    x: node.x + (port.direction === "Source" ? NODE_WIDTH - PORT_CENTER_X_INSET : PORT_CENTER_X_INSET),
    y: node.y + NODE_BORDER + HEADER_HEIGHT + controls + PORT_LIST_PADDING_Y + index * ROW_STRIDE + PORT_ROW_CENTER,
  }
}


function geometryForPoints(from: { x: number; y: number }, to: { x: number; y: number }) {
  const dx = to.x - from.x
  const dy = to.y - from.y
  return {
    x: from.x,
    y: from.y,
    width: Math.max(1, Math.hypot(dx, dy)),
    angle: Math.atan2(dy, dx) * 180 / Math.PI,
  }
}

function lineGeometry(fromPort: string, toPort: string) {
  return geometryForPoints(portPosition(fromPort), portPosition(toPort))
}

function pendingGeometry() {
  if (!store.pendingPortId) return geometryForPoints({ x: 0, y: 0 }, { x: 0, y: 0 })
  const port = store.portById(store.pendingPortId)
  const portPoint = portPosition(store.pendingPortId)
  const outputFirst = port?.direction === "Source"
  return geometryForPoints(outputFirst ? portPoint : store.pointerWorld, outputFirst ? store.pointerWorld : portPoint)
}


function distanceToSegment(point: { x: number; y: number }, from: { x: number; y: number }, to: { x: number; y: number }) {
  const dx = to.x - from.x
  const dy = to.y - from.y
  const lengthSquared = dx * dx + dy * dy
  const ratio = lengthSquared === 0 ? 0 : Math.max(0, Math.min(1, ((point.x - from.x) * dx + (point.y - from.y) * dy) / lengthSquared))
  const x = from.x + ratio * dx
  const y = from.y + ratio * dy
  return Math.hypot(point.x - x, point.y - y)
}

function hitLink(point: { x: number; y: number }) {
  return links().find((link) => {
    const from = portPosition(link.outputPort)
    const to = portPosition(link.inputPort)
    return distanceToSegment(point, from, to) <= 8 / store.zoom
  })
}

function screenToWorld(clientX: number, clientY: number) {
  const rect = viewport.value?.getBoundingClientRect()
  const left = rect?.left ?? 0
  const top = rect?.top ?? 0
  return {
    x: (clientX - left - store.pan.x) / store.zoom,
    y: (clientY - top - store.pan.y) / store.zoom,
  }
}

function updatePointer(event: PointerEvent) {
  store.pointerWorld = screenToWorld(event.clientX, event.clientY)
}

function startPan(event: PointerEvent) {
  if (event.button !== 0) return
  const link = hitLink(screenToWorld(event.clientX, event.clientY))
  if (link) {
    store.selectLink(link)
    return
  }
  store.clearSelection()
  drag.current = { kind: "pan", startX: event.clientX, startY: event.clientY, panX: store.pan.x, panY: store.pan.y }
  // nglmercer/gpuijs#35: delegated document listeners are reliable in native gpuijs.
  document.addEventListener("pointermove", onPointerMove)
  document.addEventListener("pointerup", endDrag, { once: true })
}

function startNodeDrag(event: PointerEvent, node: UiNode) {
  if (event.button !== 0) return
  const point = screenToWorld(event.clientX, event.clientY)
  drag.current = { kind: "node", node: node.id, offsetX: point.x - node.x, offsetY: point.y - node.y, x: node.x, y: node.y }
  document.addEventListener("pointermove", onPointerMove)
  document.addEventListener("pointerup", endDrag, { once: true })
}

function onPointerMove(event: PointerEvent) {
  updatePointer(event)
  if (!drag.current) return
  if (drag.current.kind === "pan") {
    store.pan.x = drag.current.panX + event.clientX - drag.current.startX
    store.pan.y = drag.current.panY + event.clientY - drag.current.startY
  } else {
    const point = screenToWorld(event.clientX, event.clientY)
    drag.current.x = Math.round(point.x - drag.current.offsetX)
    drag.current.y = Math.round(point.y - drag.current.offsetY)
    const node = store.nodeById(drag.current.node)
    if (node) {
      node.x = drag.current.x
      node.y = drag.current.y
    }
  }
}

function endDrag() {
  if (drag.current?.kind === "node") {
    void store.moveNode(drag.current.node, drag.current.x, drag.current.y)
  }
  drag.current = null
  document.removeEventListener("pointermove", onPointerMove)
}

function zoomAt(event: WheelEvent) {
  const before = screenToWorld(event.clientX, event.clientY)
  const factor = event.deltaY < 0 ? 1.1 : 1 / 1.1
  store.zoom = Math.min(2.5, Math.max(0.35, store.zoom * factor))
  const rect = viewport.value?.getBoundingClientRect()
  if (!rect) return
  store.pan.x = event.clientX - rect.left - before.x * store.zoom
  store.pan.y = event.clientY - rect.top - before.y * store.zoom
}

function selectNode(event: PointerEvent, node: UiNode) {
  store.selectNode(node, event.shiftKey)
}

function startConnection(event: PointerEvent, port: UiPort) {
  updatePointer(event)
  store.pendingPortId = port.id
  document.addEventListener("pointermove", updatePointer)
  document.addEventListener("pointerup", cancelConnection, { once: true })
}

function finishConnection(_event: PointerEvent, port: UiPort) {
  const start = store.pendingPortId ? store.portById(store.pendingPortId) : undefined
  if (!start || start.id === port.id) return
  const output = start.direction === "Source" ? start : port.direction === "Source" ? port : undefined
  const input = start.direction === "Sink" ? start : port.direction === "Sink" ? port : undefined
  if (!output || !input || output.portType !== input.portType) return
  void store.connectPorts(output.id, input.id)
  store.pendingPortId = null
  document.removeEventListener("pointermove", updatePointer)
}

function cancelConnection() {
  store.pendingPortId = null
  document.removeEventListener("pointermove", updatePointer)
}

onBeforeUnmount(() => {
  document.removeEventListener("pointermove", onPointerMove)
  document.removeEventListener("pointermove", updatePointer)
})
</script>

<template>
  <section
    ref="viewport"
    class="relative h-full overflow-hidden bg-slate-950"
    @pointerdown="startPan"
    @wheel.prevent="zoomAt"
  >
    <div
      class="absolute left-0 top-0 h-[4000px] w-[4000px] origin-top-left"
      :style="{ transform: `translate(${store.pan.x}px, ${store.pan.y}px) scale(${store.zoom})` }"
    >
      <div
        v-for="link in links()"
        :key="`${link.id}-hit`"
        class="absolute h-3 cursor-pointer"
        :style="{
          left: `${lineGeometry(link.outputPort, link.inputPort).x}px`,
          top: `${lineGeometry(link.outputPort, link.inputPort).y - 5}px`,
          width: `${lineGeometry(link.outputPort, link.inputPort).width}px`,
          transform: `rotate(${lineGeometry(link.outputPort, link.inputPort).angle}deg)`,
          transformOrigin: '0 50%',
        }"
        @pointerdown.stop="store.selectLink(link)"
      >
        <div
          class="mt-[5px] h-0.5 rounded-full"
          :class="store.selectedLinkId === link.id ? 'bg-sky-400' : 'bg-slate-500'"
        />
      </div>
      <div
        v-if="store.pendingPortId"
        class="pointer-events-none absolute h-0.5 rounded-full bg-sky-400"
        :style="{
          left: `${pendingGeometry().x}px`,
          top: `${pendingGeometry().y}px`,
          width: `${pendingGeometry().width}px`,
          transform: `rotate(${pendingGeometry().angle}deg)`,
          transformOrigin: '0 50%',
        }"
      />
      <GraphNode
        v-for="node in nodes()"
        :key="node.id"
        :node="node"
        :selected="store.selectedNodeIds.has(node.id)"
        @drag-start="startNodeDrag"
        @select="selectNode"
        @port-start="startConnection"
        @port-end="finishConnection"
        @volume="store.setVolume"
        @mute="store.setMuted"
      />
    </div>

    <div class="absolute bottom-4 right-4 h-32 w-48 rounded-lg border border-slate-700 bg-slate-900/90 p-2 shadow-xl">
      <div class="relative h-full w-full overflow-hidden rounded bg-slate-950">
        <div
          v-for="node in nodes()"
          :key="`mini-${node.id}`"
          class="absolute rounded-sm bg-sky-500/60"
          :style="{ left: `${node.x / 12}px`, top: `${node.y / 12}px`, width: `${NODE_WIDTH / 12}px`, height: '8px' }"
        />
      </div>
    </div>
  </section>
</template>
