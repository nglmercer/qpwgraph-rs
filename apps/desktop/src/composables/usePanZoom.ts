import { primaryModifier } from "@/shortcuts"
import { computed, onBeforeUnmount, onMounted, shallowRef } from "vue"
import { useGraphStore } from "@/stores/graph"

export function usePanZoom() {
  const graph = useGraphStore()
  const viewport = shallowRef<HTMLElement | null>(null)
  let observer: ResizeObserver | undefined

  function resize(width: number, height: number) {
    graph.viewportWidth = width
    graph.viewportHeight = height
  }

  onMounted(() => {
    const element = viewport.value
    if (!element) return
    resize(element.clientWidth, element.clientHeight)
    observer = new ResizeObserver(([entry]) => resize(entry.contentRect.width, entry.contentRect.height))
    observer.observe(element)
  })
  onBeforeUnmount(() => observer?.disconnect())

  const bounds = computed(() => ({
    x: -graph.panX / graph.zoom,
    y: -graph.panY / graph.zoom,
    width: graph.viewportWidth / graph.zoom,
    height: graph.viewportHeight / graph.zoom,
  }))

  const gridStyle = computed(() => {
    const spacing = 24 * graph.zoom
    return {
      backgroundImage: "linear-gradient(to right, #27313a 1px, transparent 1px), linear-gradient(to bottom, #27313a 1px, transparent 1px)",
      backgroundSize: `${spacing}px ${spacing}px`,
      backgroundPosition: `${graph.panX % spacing}px ${graph.panY % spacing}px`,
    }
  })

  function relative(event: MouseEvent) {
    const rect = viewport.value?.getBoundingClientRect()
    return { x: event.clientX - (rect?.left ?? 0), y: event.clientY - (rect?.top ?? 0) }
  }

  function screenToWorld(event: MouseEvent) {
    const { x, y } = relative(event)
    return { x: (x - graph.panX) / graph.zoom, y: (y - graph.panY) / graph.zoom }
  }

  function onWheel(event: WheelEvent) {
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? graph.viewportHeight : 1
    const dx = event.deltaX * unit
    const dy = event.deltaY * unit
    if (primaryModifier(event)) {
      const { x, y } = relative(event)
      graph.zoomAt(Math.exp(-dy * 0.002), x, y)
    } else if (event.shiftKey) {
      graph.panBy(-(Math.abs(dx) > Math.abs(dy) ? dx : dy), 0)
    } else {
      graph.panBy(-dx, -dy)
    }
  }

  return { viewport, bounds, gridStyle, screenToWorld, onWheel }
}
