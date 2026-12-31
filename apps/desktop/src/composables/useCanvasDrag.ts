import { computed, shallowRef, watchEffect } from "vue"
import type { UiLink } from "@/bridge/types"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"
import { distanceToCubic, dropCorrection, type Point, type Rect } from "@/components/graph/graphGeometry"
import { useConnectionDrag, type ConnectionDrag, type ConnectionOrigin } from "./useConnectionDrag"
import { useSelection, type BoxDrag } from "./useSelection"
import { useVisibleGraph, type NodeMotion } from "./useVisibleGraph"
import { useWindowDrag, type PointerSession } from "./useWindowDrag"
import type { usePanZoom } from "./usePanZoom"

type PanDrag = { kind: "pan"; origin: Point }
type NodeDrag = NodeMotion & { kind: "node"; start: Point }
type Gesture = PanDrag | NodeDrag | BoxDrag | ConnectionDrag
type Drag = PointerSession & Gesture

export function useCanvasDrag({ screenToWorld, bounds }: ReturnType<typeof usePanZoom>, moveNodes: (motion: NodeMotion) => Promise<void>) {
  const graph = useGraphStore()
  const app = useAppStore()
  const drag = shallowRef<Drag | null>(null)
  const visible = useVisibleGraph(bounds, computed(() => drag.value?.kind === "node" ? drag.value : null))
  const selection = useSelection(computed(() => drag.value?.kind === "box" ? drag.value : null), visible.views)
  const connection = useConnectionDrag(computed(() => drag.value?.kind === "connection" ? drag.value : null), visible)
  const { cancel, matches } = useWindowDrag(drag, update, finish)

  watchEffect(() => {
    const active = drag.value
    if (active?.kind === "connection" && !connection.valid(active.origin)) cancel()
    if (active?.kind === "node" && [...active.origins.keys()].some(id => !graph.nodeById(id))) cancel()
  })

  function begin(event: PointerEvent, gesture: Gesture) {
    drag.value = { ...gesture, pointerId: event.pointerId, button: event.button }
  }

  function beginConnection(event: PointerEvent, origin: ConnectionOrigin) {
    // Release implicit touch capture so the actual drop target receives pointerup.
    const target = event.target
    if (target instanceof Element && target.hasPointerCapture?.(event.pointerId)) {
      target.releasePointerCapture(event.pointerId)
    }
    begin(event, { kind: "connection", origin, pointerWorld: screenToWorld(event) })
  }

  function startCanvasPointer(event: PointerEvent, link?: UiLink) {
    if (drag.value || (event.button !== 0 && event.button !== 1)) return
    if (event.button === 1) {
      begin(event, { kind: "pan", origin: { x: graph.panX - event.clientX, y: graph.panY - event.clientY } })
      return
    }
    const point = screenToWorld(event)
    const endpoint = connection.hitEndpoint(point)
    if (endpoint) return beginConnection(event, endpoint)
    if (link) return graph.selectLink(link)
    const hit = visible.renderedLinks.value.find(({ start, end }) => distanceToCubic(point, start, end) <= 9 / graph.zoom)
    if (hit) return graph.selectLink(hit.link)
    if (!event.shiftKey) graph.clearSelection()
    if (event.pointerType === "touch") {
      begin(event, { kind: "pan", origin: { x: graph.panX - event.clientX, y: graph.panY - event.clientY } })
      return
    }
    begin(event, { kind: "box", start: point, point, active: false, additive: event.shiftKey })
  }

  function startNodeDrag(event: PointerEvent, id: string) {
    if (drag.value || event.button !== 0 || !graph.nodeById(id)) return
    selection.selectNode(event, id, true)
    const origins = new Map<string, Point>()
    for (const selected of graph.selectedNodeIds) {
      const target = graph.nodeById(selected)
      if (target) origins.set(selected, { x: target.x, y: target.y })
    }
    begin(event, {
      kind: "node", origins, offset: { x: 0, y: 0 },
      start: { x: event.clientX, y: event.clientY },
    })
  }

  function selectNode(event: PointerEvent, nodeId: string) {
    if (!drag.value) selection.selectNode(event, nodeId)
  }

  function startConnection(event: PointerEvent, nodeId: string, portId?: string) {
    if (drag.value || event.button !== 0) return
    if (portId) {
      event.preventDefault()
      beginConnection(event, { type: "new", port: { nodeId, portId } })
      return
    }
    selection.selectNode(event, nodeId)
    beginConnection(event, { type: "node", nodeId })
  }

  function finishConnection(event: PointerEvent, nodeId: string, portId?: string) {
    const active = drag.value
    if (active?.kind !== "connection" || !matches(event)) return
    cancel()
    connection.finish(active.origin, nodeId, portId)
  }

  function update(active: Drag, event: PointerEvent) {
    switch (active.kind) {
      case "pan":
        graph.setPan(active.origin.x + event.clientX, active.origin.y + event.clientY)
        break
      case "connection":
        drag.value = { ...active, pointerWorld: screenToWorld(event) }
        break
      case "box": {
        const point = screenToWorld(event)
        const distance = Math.max(Math.abs(point.x - active.start.x), Math.abs(point.y - active.start.y))
        drag.value = { ...active, point, active: active.active || distance > 4 / graph.zoom }
        break
      }
      case "node": {
        const dx = event.clientX - active.start.x
        const dy = event.clientY - active.start.y
        const offset = Math.abs(dx) + Math.abs(dy) > 2
          ? { x: Math.round(dx / graph.zoom), y: Math.round(dy / graph.zoom) }
          : { x: 0, y: 0 }
        drag.value = { ...active, offset }
      }
    }
  }

  function finish(active: Drag, event?: PointerEvent) {
    if (active.kind === "box") selection.applyBox()
    if (active.kind !== "node") return
    if (event && (connection.easy.value || app.connectThrough) && active.origins.size === 1
      && Math.hypot(event.clientX - active.start.x, event.clientY - active.start.y) > 4) {
      const [id] = active.origins.keys()
      const target = document.elementsFromPoint(event.clientX, event.clientY)
        .find(element => element instanceof HTMLElement && element.dataset.graphNode && element.dataset.graphNode !== id)
      const targetId = target?.getAttribute("data-graph-node")
      if (targetId && connection.connectNodes(id, targetId)) return
    }
    if (app.repelOverlaps && (active.offset.x || active.offset.y)) {
      const moving: Rect[] = []
      const fixed: Rect[] = []
      for (const [id, view] of visible.views.value) {
        if (active.origins.has(id)) moving.push(view.rect)
        else fixed.push(view.rect)
      }
      const correction = dropCorrection(moving, fixed, bounds.value)
      active.offset = { x: active.offset.x + correction.x, y: active.offset.y + correction.y }
    }
    void moveNodes(active)
  }

  return {
    ...visible, drag, easy: connection.easy, raisedNodeId: selection.raisedNodeId, boxRect: selection.boxRect,
    pendingPath: connection.pendingPath, startCanvasPointer, startNodeDrag, selectNode, startConnection, finishConnection,
  }
}
