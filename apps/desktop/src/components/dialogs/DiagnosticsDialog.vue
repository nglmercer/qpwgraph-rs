<script setup lang="ts">
import { computed, onMounted, ref } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const props = withDefaults(defineProps<{
  title?: string
  kind?: "effect" | "node" | "patchbay"
  report?: string
}>(), { title: "", kind: undefined, report: "" })
const app = useAppStore()
const graph = useGraphStore()
const title = computed(() => props.title || (props.kind === "patchbay" ? app.t("inspector.patchbay_debug") : props.kind === "node" ? app.t("debug.node_diagnostics") : props.kind === "effect" ? app.t("debug.effect_diagnostics") : app.t("debug.diagnostics")))
const backendReport = ref("")
onMounted(async () => {
  if (!graph.connected) return
  try {
    if (props.kind === "node") {
      const nodeId = [...graph.selectedNodeIds][0]
      if (!nodeId) return
      const response = await graph.getNodeDiagnostics(nodeId)
      backendReport.value = response.diagnostics ?? ""
    } else if (props.kind === "effect") {
      const instanceId = app.effectDiagnosticsId ?? graph.snapshot.effectInstances[0]?.instanceId
      if (!instanceId) return
      const response = await graph.getEffectDiagnostics(instanceId)
      backendReport.value = response.diagnostics ?? ""
    } else if (props.kind === "patchbay") {
      const response = await graph.getPatchbayDiagnostics()
      backendReport.value = response.diagnostics ?? ""
    }
  } catch {
    // The local fallback report below still exposes the graph state that is
    // already present in the snapshot.
  }
})
const text = computed(() => {
  if (props.report) return props.report
  if (backendReport.value) return backendReport.value
  const base = [
    `backend: ${graph.snapshot.backend}`,
    `connected: ${graph.connected}`,
    `protocol: ${graph.snapshot.protocolVersion}`,
    `nodes: ${graph.snapshot.nodes.length}`,
    `links: ${graph.snapshot.links.length}`,
    `capabilities: ${Object.entries(graph.snapshot.capabilities).filter(([, value]) => value).map(([key]) => key).join(", ") || "none"}`,
  ]
  if (props.kind === "patchbay") {
    base.push(
      "",
      `patchbay active: ${graph.snapshot.patchbayActivated}`,
      `profile: ${graph.snapshot.patchbayActiveProfile ?? "default"}`,
      `path: ${graph.snapshot.patchbayPath ?? "demo/in-memory"}`,
      `rules: ${graph.snapshot.patchbayRules.length}`,
      `reconcile: connected=${graph.snapshot.patchbayReconcile?.connected ?? 0} already=${graph.snapshot.patchbayReconcile?.alreadyPresent ?? 0} disconnected=${graph.snapshot.patchbayReconcile?.disconnected ?? 0}`,
      ...(graph.snapshot.patchbayReconcile?.warnings.length ? [`warnings: ${graph.snapshot.patchbayReconcile.warnings.join(" · ")}`] : []),
      ...graph.snapshot.patchbayRules.map((rule) => `#${rule.index} ${rule.outputNode}:${rule.outputPort} -> ${rule.inputNode}:${rule.inputPort} · ${rule.status} · ${rule.pinned ? "pinned" : "unpinned"}${rule.detail ? ` · ${rule.detail}` : ""}`),
    )
  } else if (props.kind === "node") {
    const node = [...graph.selectedNodeIds][0] ? graph.nodeById([...graph.selectedNodeIds][0]) : undefined
    base.push("", ...(node ? [
      `node: ${node.name} (${node.id})`,
      `type: ${node.nodeType}`,
      `application: ${node.applicationName ?? "unknown"}`,
      `process: ${node.processBinary ?? "unknown"}${node.processId ? ` #${node.processId}` : ""}`,
      `position: ${Math.round(node.x)}, ${Math.round(node.y)}`,
      `ports: ${node.ports.map((port) => `${port.direction === "Source" ? "out" : "in"}:${port.name}`).join(", ")}`,
    ] : ["no node selected"]))
  } else {
    base.push(
      "",
      `effect descriptors: ${graph.snapshot.effectDescriptors.length}`,
      `effect instances: ${graph.snapshot.effectInstances.length}`,
      ...graph.snapshot.effectInstances.map((effect) => `${effect.instanceId}: ${effect.effectId} · ${effect.lifecycle}/${effect.health} · ${effect.enabled ? "enabled" : "disabled"}`),
      `video filters: ${graph.snapshot.videoFilters.length}`,
      `screen capture: ${graph.snapshot.screenCast.state}${graph.snapshot.screenCast.error ? ` (${graph.snapshot.screenCast.error})` : ""}`,
      `virtual display: ${graph.snapshot.virtualDisplay.active ? "active" : "inactive"}`,
    )
  }
  return base.join("\n")
})
function copy() {
  void navigator.clipboard?.writeText(text.value)
  app.notify(app.t("status.diagnostics_copied"))
}
</script>

<template>
  <DialogShell :title="title" width="min(720px, calc(100% - 48px))" height="min(520px, calc(100% - 48px))" @close="app.closeDialog()">
    <pre class="h-full overflow-auto whitespace-pre-wrap break-words p-4 font-mono text-[11px] leading-5 text-[#c8d5de]">{{ text }}</pre>
    <template #footer>
      <AppButton @click="copy">{{ app.t("app.copy") }}</AppButton>
      <AppButton selected @click="app.closeDialog()">{{ app.t("app.close") }}</AppButton>
    </template>
  </DialogShell>
</template>
