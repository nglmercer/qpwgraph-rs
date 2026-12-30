import { computed, type Ref } from "vue"
import type { UiLink } from "@/bridge/types"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"
import { canConnect, matchPorts, nodePairs, portRef, type PortPair, type PortRef } from "@/components/graph/connections"
import { cubicPath, type Point } from "@/components/graph/graphGeometry"
import { useConnectionHistory } from "./useConnectionHistory"
import type { useVisibleGraph } from "./useVisibleGraph"

export type ConnectionOrigin =
  | { type: "new"; port: PortRef }
  | { type: "node"; nodeId: string }
  | { type: "reroute"; link: UiLink; pair: PortPair; end: "output" | "input" }

export type ConnectionDrag = { kind: "connection"; origin: ConnectionOrigin; pointerWorld: Point }

export function useConnectionDrag(session: Ref<ConnectionDrag | null>, visible: ReturnType<typeof useVisibleGraph>) {
  const graph = useGraphStore()
  const app = useAppStore()
  const { resolve, stillPresent, connectPairs } = useConnectionHistory()
  const easy = computed(() => app.connectMode === "easy")

  function valid(origin: ConnectionOrigin) {
    if (origin.type === "node") return !!graph.nodeById(origin.nodeId)
    if (origin.type === "new") return !!resolve(origin.port)
    return stillPresent(origin.link) && !!resolve(origin.pair.output) && !!resolve(origin.pair.input)
  }

  const pendingPath = computed(() => {
    if (!session.value) return ""
    const { origin, pointerWorld } = session.value
    let anchor: Point | undefined
    let outgoing: boolean
    if (origin.type === "node") {
      const view = visible.views.value.get(origin.nodeId)
      if (!view) return ""
      const { x, y, width, height } = view.rect
      anchor = { x: x + width / 2, y: y + height / 2 }
      outgoing = view.node.ports.some(port => port.direction === "Source")
    } else {
      const fixed = origin.type === "new" ? origin.port : origin.pair[origin.end === "output" ? "input" : "output"]
      anchor = visible.anchor(fixed)
      outgoing = resolve(fixed)?.direction === "Source"
    }
    if (!anchor) return ""
    return outgoing ? cubicPath(anchor, pointerWorld) : cubicPath(pointerWorld, anchor)
  })

  function hitEndpoint(point: Point): ConnectionOrigin | undefined {
    if (easy.value) return
    for (const { link, start, end } of visible.renderedLinks.value) {
      if (!link.mutable) continue
      const near = (p: Point) => Math.hypot(point.x - p.x, point.y - p.y) <= 12 / graph.zoom
      const side = near(start) ? "output" : near(end) ? "input" : undefined
      if (!side) continue
      const output = graph.portById(link.outputPort)
      const input = graph.portById(link.inputPort)
      if (output && input) {
        return { type: "reroute", link: { ...link }, end: side, pair: { output: portRef(output), input: portRef(input) } }
      }
    }
  }

  function connectNodes(from: string, to: string) {
    const start = graph.nodeById(from)
    const end = graph.nodeById(to)
    if ((!easy.value && !app.connectThrough) || !start || !end || from === to) return false
    const pairs = nodePairs(start, end)
    void connectPairs(easy.value ? pairs : pairs.slice(0, 1))
    return true
  }

  function finish(origin: ConnectionOrigin, nodeId: string, portId?: string) {
    if (!valid(origin)) return
    const target = portId ? resolve({ nodeId, portId }) : undefined
    if (portId && !target) return
    if (origin.type === "reroute") {
      if (!target || target.id === origin.pair[origin.end].portId) return
      const output = origin.end === "output" ? target : resolve(origin.pair.output)
      const input = origin.end === "input" ? target : resolve(origin.pair.input)
      if (output && input && canConnect(output, input)) {
        void connectPairs([{ output: portRef(output), input: portRef(input) }], origin)
      }
      return
    }
    if (origin.type === "node") {
      connectNodes(origin.nodeId, nodeId)
      return
    }
    const start = resolve(origin.port)
    if (!start) return
    if (easy.value) {
      const end = graph.nodeById(nodeId)
      const from = graph.nodeById(start.nodeId)
      if (!from || !end || target?.direction === start.direction) return
      // An automatic row fixes direction only. Match all compatible channels.
      void connectPairs(start.direction === "Source"
        ? matchPorts(from.ports, end.ports)
        : matchPorts(end.ports, from.ports))
      return
    }
    if (!target) {
      const end = graph.nodeById(nodeId)
      if (app.connectThrough && end && start.nodeId !== nodeId) {
        // Keep the exact dragged channel, even when it belongs to a stereo group.
        const pairs = start.direction === "Source"
          ? matchPorts([start], end.ports)
          : matchPorts(end.ports, [start])
        void connectPairs(pairs)
      }
      return
    }
    const [output, input] = start.direction === "Source" ? [start, target] : [target, start]
    if (canConnect(output, input)) void connectPairs([{ output: portRef(output), input: portRef(input) }])
  }

  return { pendingPath, valid, easy, hitEndpoint, connectNodes, finish }
}
