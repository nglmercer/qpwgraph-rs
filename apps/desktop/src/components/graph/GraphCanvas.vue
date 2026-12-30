<script setup lang="ts">
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"
import { useCanvasDrag } from "@/composables/useCanvasDrag"
import { useGraphActions } from "@/composables/useGraphActions"
import { usePanZoom } from "@/composables/usePanZoom"
import type { Point } from "./graphGeometry"
import GraphNode from "./GraphNode.vue"
import LinkLayer from "./LinkLayer.vue"
import Minimap from "./Minimap.vue"

const graph = useGraphStore()
const app = useAppStore()
const panZoom = usePanZoom()
const { viewport, gridStyle, onWheel, bounds } = panZoom
const actions = useGraphActions()
const {
  views, renderedNodes, renderedLinks, drag, easy, raisedNodeId, boxRect, pendingPath,
  startCanvasPointer, startNodeDrag, selectNode, startConnection, finishConnection,
} = useCanvasDrag(panZoom, actions.moveNodes)

function navigate({ x, y }: Point) {
  graph.setPan(graph.viewportWidth / 2 - x * graph.zoom, graph.viewportHeight / 2 - y * graph.zoom)
}
</script>

<template>
  <section
    ref="viewport"
    class="relative h-full touch-none overflow-hidden bg-[var(--canvas)]"
    :class="drag?.kind === 'pan' ? 'cursor-grabbing' : drag?.kind === 'connection' ? 'cursor-crosshair' : ''"
    @pointerdown="startCanvasPointer"
    @wheel.prevent="!drag && onWheel($event)"
    @contextmenu.prevent
    :style="gridStyle"
  >
    <div
      class="pointer-events-none absolute inset-0"
      :style="{ transformOrigin: '0 0', transform: `translate(${graph.panX}px, ${graph.panY}px) scale(${graph.zoom})` }"
    >
      <LinkLayer
        :links="renderedLinks"
        :selected-link-id="graph.selectedLinkId"
        :zoom="graph.zoom"
        :width="graph.viewportWidth"
        :height="graph.viewportHeight"
        :pending-path="pendingPath"
        @select="startCanvasPointer"
      />
      <div
        v-if="boxRect"
        class="pointer-events-none absolute z-30 border border-[var(--accent)] bg-[#62a8ff20]"
        :style="{ left: `${boxRect.x}px`, top: `${boxRect.y}px`, width: `${boxRect.width}px`, height: `${boxRect.height}px` }"
      />
      <GraphNode
        v-for="view in renderedNodes"
        :key="view.node.id"
        :view="view"
        :t="app.t"
        :number-format="app.numberFormat"
        :easy="easy"
        :selected="graph.selectedNodeIds.has(view.node.id)"
        :class="view.node.id === raisedNodeId ? 'z-20' : graph.selectedNodeIds.has(view.node.id) ? 'z-10' : ''"
        @drag-start="startNodeDrag"
        @select="selectNode"
        @port-start="startConnection"
        @port-end="finishConnection"
        @volume="actions.volume"
        @mute="actions.mute"
        @collapse="app.toggleCollapse"
        @open-appearance="app.openNodeEditor"
        @node-connect-start="startConnection"
        @node-connect-end="finishConnection"
        @recorder-action="actions.recorderAction"
        @video-preview="actions.openVideoPreview"
        @video-stop="actions.stopNodeVideo"
      />
    </div>

    <div v-if="!views.size" class="pointer-events-none absolute inset-0 flex items-center justify-center">
      <div class="rounded-lg border border-[var(--border-muted)] bg-[#202833dd] px-5 py-4 text-center shadow-xl">
        <img src="/icons/brand.svg" class="mx-auto mb-2 h-10 w-10 opacity-80" alt="" />
        <div class="text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("search.no_nodes") }}</div>
        <div class="mt-1 text-[11px] text-[var(--text-muted)]">{{ app.t("search.no_nodes_hint") }}</div>
      </div>
    </div>
    <Minimap v-if="app.showMinimap" :views="views" :bounds="bounds" :disabled="!!drag" @navigate="navigate" />
  </section>
</template>
