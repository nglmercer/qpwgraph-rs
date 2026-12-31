<script setup lang="ts">
import { computed, watch, ref } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const props = defineProps<{
  kind: "effect" | "node" | "patchbay"
  nodeId?: string
  instanceId?: string | null
}>()
const open = defineModel<boolean>("open", { required: true })
const app = useAppStore()
const graph = useGraphStore()
const title = computed(() => {
  if (props.kind === "patchbay") return app.t("inspector.patchbay_debug")
  if (props.kind === "node") return app.t("debug.node_diagnostics")
  return app.t("debug.effect_diagnostics")
})
const backendReport = ref("")
const effectId = computed(() => props.kind === "effect" ? props.instanceId ?? graph.snapshot.effectInstances[0]?.instanceId : undefined)

async function requestReport() {
  if (props.kind === "patchbay") return graph.getPatchbayDiagnostics()
  if (props.kind === "node") return props.nodeId ? graph.getNodeDiagnostics(props.nodeId) : undefined
  if (effectId.value) return graph.getEffectDiagnostics(effectId.value)
}

watch([open, () => graph.connected, () => props.kind, () => props.nodeId, effectId], async (_, __, onCleanup) => {
  backendReport.value = ""
  if (!open.value || !graph.connected) return
  let active = true
  onCleanup(() => { active = false })
  try {
    const response = await requestReport()
    if (active) backendReport.value = response?.diagnostics ?? ""
  } catch (error) {
    if (active) app.notifyError(error)
  }
}, { immediate: true })

// Use protocol field names in the copyable offline report, like the backend.
const text = computed(() => {
  if (backendReport.value) return backendReport.value
  const snapshot = graph.snapshot
  const base = {
    backend: snapshot.backend,
    connected: graph.connected,
    protocolVersion: snapshot.protocolVersion,
    nodes: snapshot.nodes.length,
    links: snapshot.links.length,
    capabilities: snapshot.capabilities,
  }
  if (props.kind === "patchbay") {
    const { patchbayActivated, patchbayActiveProfile, patchbayPath, patchbayReconcile, patchbayRules } = snapshot
    return JSON.stringify({ ...base, patchbayActivated, patchbayActiveProfile, patchbayPath, patchbayReconcile, patchbayRules }, null, 2)
  }
  if (props.kind === "node") {
    const node = props.nodeId && graph.nodeById(props.nodeId)
    return JSON.stringify({ ...base, node: node || app.t("inspector.no_node_selected") }, null, 2)
  }
  const { effectDescriptors, effectInstances, videoFilters, screenCast, virtualDisplay } = snapshot
  return JSON.stringify({
    ...base,
    effectDescriptors: effectDescriptors.length,
    effectInstances,
    videoFilters: videoFilters.length,
    screenCast: { state: screenCast.state, error: screenCast.error },
    virtualDisplay: { active: virtualDisplay.active },
  }, null, 2)
})

const report = ref<HTMLElement>()
async function copy() {
  try {
    if (navigator.clipboard) {
      await navigator.clipboard.writeText(text.value)
    } else {
      // Android serves the bundled page over HTTP for local WS connections.
      const selection = window.getSelection()
      if (!selection || !report.value) throw new Error("Clipboard unavailable")
      try {
        selection.selectAllChildren(report.value)
        if (!document.execCommand("copy")) throw new Error("Copy failed")
      } finally {
        selection.removeAllRanges()
      }
    }
    app.notify(app.t("status.diagnostics_copied"))
  } catch (error) {
    app.notifyError(error)
  }
}
</script>

<template>
  <DialogShell :title="title" v-model:open="open" :close-label="app.t('app.close')" size="lg">
    <pre ref="report" style="user-select: text" class="h-full overflow-auto whitespace-pre-wrap break-words p-4 font-mono text-[11px] leading-5 text-[#c8d5de]">{{ text }}</pre>
    <template #footer>
      <AppButton @click="copy">{{ app.t("app.copy") }}</AppButton>
      <AppButton selected @click="open = false">{{ app.t("app.close") }}</AppButton>
    </template>
  </DialogShell>
</template>
