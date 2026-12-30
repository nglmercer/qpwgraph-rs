import { computed, type Ref } from "vue"
import type { UiLink, UiNode, UiRecorder } from "@/bridge/types"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { cubicPath, MAX_CURVE_OFFSET, nodeLayout, type NodeLayout, type Point, type Rect } from "@/components/graph/graphGeometry"
import type { PortRef } from "@/components/graph/connections"

export type NodeView = {
  node: UiNode
  layout: NodeLayout
  rect: Rect
  recorder?: UiRecorder
  isCaptureNode: boolean
}

export type RenderedLink = {
  link: UiLink
  start: Point
  end: Point
  path: string
  stroke: string
}

export type NodeMotion = { origins: Map<string, Point>; offset: Point }

export function intersects(a: Rect, b: Rect) {
  return a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

export function useVisibleGraph(bounds: Ref<Rect>, motion: Ref<NodeMotion | null>) {
  const graph = useGraphStore()
  const app = useAppStore()
  const searchable = computed(() => graph.nodes.map(node => ({
    node,
    text: [node.name, node.customName, node.applicationName, node.processBinary, node.nodeType,
      ...node.ports.map(port => port.name)].join(" ").toLowerCase(),
    media: node.ports.map(port => port.portType.toLowerCase()),
  })))
  const layouts = computed(() => {
    const query = app.searchText.trim().toLowerCase()
    return searchable.value
      .filter(({ text, media }) => text.includes(query)
        && (app.mediaFilter === "all" || media.some(type => type.includes(app.mediaFilter))))
      .map(({ node }) => {
        const layout = nodeLayout(node, app.thumbnailView ? "thumbnail" : node.collapsed ? "collapsed" : "full", app.connectMode === "easy")
        return {
          node, layout,
          recorder: layout.panelKind === "recorder" ? graph.recorderForNode(node.id) : undefined,
          isCaptureNode: graph.snapshot.screenCast.nodeId === node.id,
        }
      })
  })
  const views = computed(() => {
    const result = new Map<string, NodeView>()
    const active = motion.value
    for (const view of layouts.value) {
      const { node, layout } = view
      const origin = active?.origins.get(node.id)
      const x = origin && active ? origin.x + active.offset.x : node.x
      const y = origin && active ? origin.y + active.offset.y : node.y
      result.set(node.id, { ...view, rect: { x, y, width: layout.width, height: layout.height } })
    }
    return result
  })

  function anchor({ nodeId, portId }: PortRef) {
    const view = views.value.get(nodeId)
    const offset = view?.layout.anchors.get(portId)
    if (view && offset) return { x: view.rect.x + offset.x, y: view.rect.y + offset.y }
  }

  const viewport = computed(() => {
    const { x, y, width, height } = bounds.value
    const margin = 160 / graph.zoom
    return { x: x - margin, y: y - margin, width: width + 2 * margin, height: height + 2 * margin }
  })
  const renderedNodes = computed(() => [...views.value.values()].filter(view => intersects(view.rect, viewport.value)))

  let cache = new Map<string, RenderedLink>()
  const renderedLinks = computed(() => {
    const next = new Map<string, RenderedLink>()
    for (const group of app.linkGroups) {
      const link = group.find(item => item.id === graph.selectedLinkId) ?? group.find(item => item.mutable) ?? group[0]
      const output = graph.portById(link.outputPort)
      const input = graph.portById(link.inputPort)
      if (!output || !input) continue
      const start = anchor({ nodeId: output.nodeId, portId: output.id })
      const end = anchor({ nodeId: input.nodeId, portId: input.id })
      if (!start || !end) continue
      // Backward curves can extend beyond both endpoint x coordinates.
      if (!intersects(viewport.value, {
        x: Math.min(start.x, end.x) - MAX_CURVE_OFFSET, width: Math.abs(start.x - end.x) + 2 * MAX_CURVE_OFFSET,
        y: Math.min(start.y, end.y) - 32, height: Math.abs(start.y - end.y) + 64,
      })) continue
      const old = cache.get(link.id)
      const path = old && old.start.x === start.x && old.start.y === start.y
        && old.end.x === end.x && old.end.y === end.y ? old.path : cubicPath(start, end)
      next.set(link.id, { link, start, end, path, stroke: output.color || "#8fa3b8" })
    }
    cache = next
    return [...next.values()]
  })

  return { views, renderedNodes, renderedLinks, anchor }
}
