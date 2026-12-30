import { computed, ref, type Ref } from "vue"
import { useGraphStore } from "@/stores/graph"
import type { Point } from "@/components/graph/graphGeometry"
import { intersects, type NodeView } from "./useVisibleGraph"

export type BoxDrag = { kind: "box"; start: Point; point: Point; active: boolean; additive: boolean }

export function useSelection(box: Ref<BoxDrag | null>, views: Ref<Map<string, NodeView>>) {
  const graph = useGraphStore()
  const raisedNodeId = ref<string | null>(null)

  function selectNode(event: PointerEvent, id: string, preserveGroup = false) {
    const node = graph.nodeById(id)
    if (!node) return
    raisedNodeId.value = id
    if (!preserveGroup || !graph.selectedNodeIds.has(id)) graph.selectNode(node, event.shiftKey)
  }

  const boxRect = computed(() => {
    if (!box.value?.active) return null
    const { start, point } = box.value
    return {
      x: Math.min(start.x, point.x),
      y: Math.min(start.y, point.y),
      width: Math.abs(point.x - start.x),
      height: Math.abs(point.y - start.y),
    }
  })

  function applyBox() {
    const area = boxRect.value
    if (!area) return
    const ids = new Set(box.value?.additive ? graph.selectedNodeIds : [])
    for (const [id, view] of views.value) {
      if (intersects(view.rect, area)) ids.add(id)
    }
    graph.setNodes(ids)
  }

  return { raisedNodeId, selectNode, boxRect, applyBox }
}
