<script setup lang="ts">
import { computed } from "vue"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"

const graph = useGraphStore()
const app = useAppStore()
const counts = computed(() => `${graph.snapshot.nodes.length} nodes · ${graph.snapshot.nodes.reduce((count, node) => count + node.ports.length, 0)} ports · ${graph.snapshot.links.length} links`)
</script>

<template>
  <footer v-if="app.showStatusbar" class="flex h-[34px] shrink-0 items-center justify-between border-t border-[#36414c] bg-[#20262d] px-3 text-[11px] text-[#8798a7]">
    <div class="flex min-w-0 items-center gap-3">
      <span class="truncate text-[#aebdca]">{{ graph.status }}</span>
      <span class="hidden text-[#536273] sm:inline">Drag pins to connect · Left-drag empty canvas selects · Middle-drag/scroll pans · Ctrl+scroll zooms</span>
    </div>
    <div class="flex shrink-0 items-center gap-3">
      <span>{{ counts }}</span>
      <span class="text-[#536273]">{{ graph.connected ? graph.snapshot.backend : "browser mock" }}</span>
    </div>
  </footer>
</template>
