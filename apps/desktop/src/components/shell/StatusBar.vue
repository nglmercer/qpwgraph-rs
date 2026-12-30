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
  ports: graph.nodes.reduce((count, node) => count + (app.connectMode === "easy"
    ? new Set(node.ports.map(port => port.direction)).size : node.ports.length), 0),
  links: app.linkGroups.length,
}))
</script>

<template>
  <footer v-if="app.showStatusbar" class="flex h-[34px] shrink-0 items-center justify-between border-t border-[var(--footer-border)] bg-[var(--footer)] px-3 text-[11px] text-[var(--text-muted)]">
    <div class="flex min-w-0 items-center gap-3">
      <span role="status" class="truncate text-[var(--text-secondary)]">{{ status }}</span>
      <span class="hidden text-[var(--text-muted)] sm:inline">{{ app.t("status.canvas_hint") }}</span>
    </div>
    <div class="flex shrink-0 items-center gap-3">
      <span>{{ counts }}</span>
      <span v-if="graph.connected">{{ graph.snapshot.backend }}</span>
      <span v-else-if="graph.statusKind === 'demo'">{{ app.t("status.browser_mock") }}</span>
    </div>
  </footer>
</template>
