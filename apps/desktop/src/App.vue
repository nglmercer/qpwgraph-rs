<script setup lang="ts">
import { onBeforeUnmount, onMounted, watch } from "vue"
import GraphCanvas from "@/components/graph/GraphCanvas.vue"
import HistoryDialog from "@/components/dialogs/HistoryDialog.vue"
import ShortcutsDialog from "@/components/dialogs/ShortcutsDialog.vue"
import PreferencesDialog from "@/components/dialogs/PreferencesDialog.vue"
import EffectsDialog from "@/components/dialogs/EffectsDialog.vue"
import DiagnosticsDialog from "@/components/dialogs/DiagnosticsDialog.vue"
import NodeAppearancePanel from "@/components/dialogs/NodeAppearancePanel.vue"
import RecoveryDialog from "@/components/dialogs/RecoveryDialog.vue"
import QrDialog from "@/components/dialogs/QrDialog.vue"
import VideoPreviewDialog from "@/components/dialogs/VideoPreviewDialog.vue"
import RelayPanel from "@/components/panels/RelayPanel.vue"
import NavigationRail from "@/components/shell/NavigationRail.vue"
import StatusBar from "@/components/shell/StatusBar.vue"
import AppToast from "@/components/shell/AppToast.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()

function editableElement(target: EventTarget | null) {
  // gpuijs host nodes are DOM-compatible objects but do not always satisfy the
  // browser's HTMLElement/HTMLInputElement instanceof constructors.
  const element = target as { tagName?: string; isContentEditable?: boolean } | null
  const tag = element?.tagName?.toLowerCase()
  return tag === "input" || tag === "textarea" || tag === "select" || element?.isContentEditable === true
}

function editingText(target: EventTarget | null) {
  // Native gpuijs keyboard events can arrive with a broader/window-ish target
  // while `document.activeElement` still tracks the focused editing control.
  return editableElement(target) || editableElement(document.activeElement)
}

function onKeydown(event: KeyboardEvent) {
  if (editingText(event.target)) return
  const key = event.key
  if (key === "F1") {
    event.preventDefault()
    app.action("shortcuts")
    return
  }
  if (key === "Escape") {
    event.preventDefault()
    if (app.openDialog) app.closeDialog()
    else graph.clearSelection()
    return
  }
  if (app.modalOpen) return

  const ctrl = event.ctrlKey || event.metaKey
  const shift = event.shiftKey
  if (ctrl && key.toLowerCase() === "z" && shift) {
    event.preventDefault(); app.action("redo"); return
  }
  if (ctrl && key.toLowerCase() === "y") {
    event.preventDefault(); app.action("redo"); return
  }
  if (ctrl && key.toLowerCase() === "z") {
    event.preventDefault(); app.action("undo"); return
  }
  if (ctrl && key.toLowerCase() === "s" && shift) {
    event.preventDefault(); app.action("save-patchbay"); return
  }
  if (ctrl && key.toLowerCase() === "s") {
    event.preventDefault(); app.action("save-config"); return
  }
  if (ctrl && key.toLowerCase() === "o") {
    event.preventDefault(); app.action("load-patchbay"); return
  }
  const step = ctrl ? 192 : shift ? 96 : 48
  if (key === "ArrowLeft") { event.preventDefault(); graph.panX += step; return }
  if (key === "ArrowRight") { event.preventDefault(); graph.panX -= step; return }
  if (key === "ArrowUp") { event.preventDefault(); graph.panY += step; return }
  if (key === "ArrowDown") { event.preventDefault(); graph.panY -= step; return }
  if (ctrl) return

  if (key === "Delete" || key === "Backspace") { event.preventDefault(); app.action("delete-selection"); return }
  if (key.toLowerCase() === "r") { event.preventDefault(); app.action("refresh"); return }
  if (key.toLowerCase() === "a") { event.preventDefault(); app.action("arrange"); return }
  if (key.toLowerCase() === "t") { event.preventDefault(); app.action("toggle-thumbnail"); return }
  if (key === "0") { event.preventDefault(); app.action("filter-all"); return }
  if (key === "1") { event.preventDefault(); app.action("filter-audio"); return }
  if (key === "2") { event.preventDefault(); app.action("filter-video"); return }
  if (key === "3") { event.preventDefault(); app.action("filter-midi"); return }
  if (key === "+" || key === "=") { event.preventDefault(); app.action("zoom-in"); return }
  if (key === "-") { event.preventDefault(); app.action("zoom-out"); return }
}

watch(() => graph.snapshot.settings, (settings) => {
  if (settings && graph.connected) app.hydrateSettings(settings)
})
watch(() => graph.snapshot.nodes, () => {
  if (graph.connected) app.syncNodeAppearance(graph.snapshot)
}, { deep: true })
watch(() => graph.snapshot.recoveredRecordings?.length ?? 0, (count) => {
  if (count > 0 && graph.connected && !app.recoveryAutoOpened) {
    app.recoveryAutoOpened = true
    app.open("recovery")
  }
})

onMounted(() => {
  void graph.connectService()
  window.addEventListener("keydown", onKeydown)
})
onBeforeUnmount(() => window.removeEventListener("keydown", onKeydown))
</script>

<template>
  <main class="flex h-screen w-screen flex-col overflow-hidden bg-[#191d24] text-[#e8eef3]" :style="{ fontSize: `${12 * app.uiTextScale}px` }">
    <div class="flex min-h-0 flex-1">
      <NavigationRail />
      <section class="relative min-w-0 flex-1 overflow-hidden bg-[#191d24]">
        <GraphCanvas />
        <div class="absolute left-4 top-3 z-20" :style="{ width: `min(280px, calc(100% - ${app.showRelay ? '50%' : '0px'} - 32px))` }">
          <input
            v-model="app.searchText"
            class="h-[30px] w-full rounded border border-[#455464] bg-[#1b222ae6] px-3 text-[12px] text-[#e8eef3] shadow-lg shadow-black/20 outline-none backdrop-blur placeholder:text-[#687789] focus:border-[#62a8ff]"
            placeholder="Search nodes…"
          />
        </div>
        <RelayPanel v-if="app.showRelay" />
        <PreferencesDialog v-if="app.openDialog === 'preferences'" />
        <HistoryDialog v-if="app.openDialog === 'history'" />
        <ShortcutsDialog v-if="app.openDialog === 'shortcuts'" />
        <EffectsDialog v-if="app.openDialog === 'effects'" />
        <DiagnosticsDialog v-if="app.openDialog === 'effectDiagnostics'" title="Effect diagnostics" />
        <DiagnosticsDialog v-if="app.openDialog === 'patchbayDiagnostics'" title="Patchbay diagnostics" />
        <DiagnosticsDialog v-if="app.openDialog === 'nodeDiagnostics'" title="Node diagnostics" />
        <NodeAppearancePanel v-if="app.openDialog === 'nodeEditor'" />
        <RecoveryDialog v-if="app.openDialog === 'recovery'" />
        <QrDialog v-if="app.openDialog === 'qr'" />
        <VideoPreviewDialog v-if="app.openDialog === 'videoPreview'" />
      </section>
    </div>
    <StatusBar />
    <AppToast />
  </main>
</template>
