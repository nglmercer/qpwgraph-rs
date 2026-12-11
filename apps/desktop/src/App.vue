<script setup lang="ts">
import { onMounted } from "vue"
import GraphCanvas from "@/components/graph/GraphCanvas.vue"
import { useGraphStore } from "@/stores/graph"

const store = useGraphStore()

onMounted(() => {
  store.connectService()
  window.addEventListener("keydown", (event) => {
    if ((event.key === "Delete" || event.key === "Backspace") && store.selectedLinkId) {
      void store.disconnectSelected()
    }
  })
})
</script>

<template>
  <main class="flex h-full flex-col bg-slate-950 text-slate-100">
    <header class="flex h-12 items-center justify-between border-b border-slate-800 bg-slate-900 px-4">
      <div class="flex items-center gap-3">
        <div class="flex h-7 w-7 items-center justify-center rounded-lg bg-sky-500 font-black text-slate-950">Q</div>
        <div>
          <div class="text-sm font-semibold">QPWGraph</div>
          <div class="text-[11px] text-slate-400">Vue + Tailwind migration shell</div>
        </div>
      </div>
      <div class="flex items-center gap-2 text-xs text-slate-400">
        <span class="rounded-md bg-slate-800 px-2 py-1">{{ store.snapshot.nodes.length }} nodes</span>
        <span class="rounded-md bg-slate-800 px-2 py-1">{{ store.snapshot.links.length }} links</span>
        <span class="rounded-md bg-slate-800 px-2 py-1">{{ store.status }}</span>
      </div>
    </header>
    <div class="min-h-0 flex-1">
      <GraphCanvas />
    </div>
    <footer class="flex h-7 items-center justify-between border-t border-slate-800 bg-slate-900 px-3 text-[11px] text-slate-500">
      <span>Drag ports to connect · Click links then Delete to disconnect · Wheel zooms</span>
      <span>{{ store.connected ? "service" : "mock" }}</span>
    </footer>
  </main>
</template>
