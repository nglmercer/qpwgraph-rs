import { computed, type Ref } from "vue"
import { nodeAccent, type Rect } from "@/components/graph/graphGeometry"
import type { NodeView } from "./useVisibleGraph"

export function useMinimap(views: Ref<Map<string, NodeView>>, bounds: Ref<Rect>) {
  const map = computed(() => {
    const visible = bounds.value
    let minX = Math.min(visible.x, 0)
    let minY = Math.min(visible.y, 0)
    let maxX = Math.max(visible.x + visible.width, 1600)
    let maxY = Math.max(visible.y + visible.height, 1200)
    for (const { rect } of views.value.values()) {
      minX = Math.min(minX, rect.x)
      minY = Math.min(minY, rect.y)
      maxX = Math.max(maxX, rect.x + rect.width)
      maxY = Math.max(maxY, rect.y + rect.height)
    }
    const inset = 8
    const scale = Math.min((190 - inset * 2) / (maxX - minX), (140 - inset * 2) / (maxY - minY))
    function style(rect: Rect) {
      return {
        left: `${inset + (rect.x - minX) * scale}px`,
        top: `${inset + (rect.y - minY) * scale}px`,
        width: `${Math.max(2, rect.width * scale)}px`,
        height: `${Math.max(2, rect.height * scale)}px`,
      }
    }
    const nodes = [...views.value.values()].map(({ node, rect }) => ({
      id: node.id, style: { ...style(rect), background: nodeAccent(node) },
    }))
    return { nodes, viewport: style(visible), minX, minY, scale, inset }
  })

  function position(event: PointerEvent) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
    const { minX, minY, scale, inset } = map.value
    return {
      x: minX + (event.clientX - rect.left - inset) / scale,
      y: minY + (event.clientY - rect.top - inset) / scale,
    }
  }
  return { map, position }
}
