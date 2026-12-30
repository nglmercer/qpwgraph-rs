<script setup lang="ts">
import { computed } from "vue"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"

const graph = useGraphStore()
const app = useAppStore()
const status = computed(() => {
  if (graph.statusKind === "demo") return app.t("status.browser_mock")
  if (graph.statusKind === "connected") return app.t("status.backend_connected", { backend: graph.snapshot.backend })
  return graph.status
})
const counts = computed(() => app.t("status.graph_counts", {
  nodes: graph.snapshot.nodes.length,
  ports: graph.snapshot.nodes.reduce((count, node) => count + node.ports.length, 0),
  links: graph.snapshot.links.length,
}))
</script>

<template>
  <footer v-if="app.showStatusbar" class="flex h-[34px] shrink-0 items-center justify-between border-t border-[#36414c] bg-[#20262d] px-3 text-[11px] text-[#8798a7]">
    <div class="flex min-w-0 items-center gap-3">
      <span role="status" class="truncate text-[#aebdca]">{{ status }}</span>
      <span class="hidden text-[#8798a7] sm:inline">{{ app.t("status.canvas_hint") }}</span>
    </div>
    <div class="flex shrink-0 items-center gap-3">
      <span>{{ counts }}</span>
      <span v-if="graph.connected">{{ graph.snapshot.backend }}</span>
      <span v-else-if="graph.statusKind === 'demo'">{{ app.t("status.browser_mock") }}</span>
    </div>
  </footer>
</template>
