<script setup lang="ts">
import { computed, type Component, onBeforeUnmount, onMounted, watch } from "vue"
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
import { type DialogName, useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { isMac, resolveShortcut } from "@/shortcuts"

const app = useAppStore()
const graph = useGraphStore()

const dialogs = {
  preferences: PreferencesDialog,
  history: HistoryDialog,
  shortcuts: ShortcutsDialog,
  effects: EffectsDialog,
  effectDiagnostics: DiagnosticsDialog,
  patchbayDiagnostics: DiagnosticsDialog,
  nodeDiagnostics: DiagnosticsDialog,
  nodeEditor: NodeAppearancePanel,
  recovery: RecoveryDialog,
  qr: QrDialog,
  videoPreview: VideoPreviewDialog,
} satisfies Record<DialogName, Component>

const dialogOpen = computed({
  get: () => app.openDialog !== null,
  set(open: boolean) {
    if (!open) app.closeDialog()
  },
})
const dialogProps = computed(() => {
  switch (app.openDialog) {
    case "effectDiagnostics": return { kind: "effect", instanceId: app.effectDiagnosticsId }
    case "patchbayDiagnostics": return { kind: "patchbay" }
    case "nodeDiagnostics": return { kind: "node", nodeId: app.nodeEditorNodeId ?? [...graph.selectedNodeIds][0] }
    case "nodeEditor": return { nodeId: app.nodeEditorNodeId }
    case "videoPreview": return {
      target: app.videoPreviewTarget,
      title: app.videoPreviewTitle,
      initialStatus: app.videoPreviewStatus,
    }
    default: return {}
  }
})

function editableElement(target: EventTarget | null) {
  const element = target as { tagName?: string; isContentEditable?: boolean } | null
  const tag = element?.tagName?.toLowerCase()
  return tag === "input" || tag === "textarea" || tag === "select" || element?.isContentEditable === true
}

function editingText(target: EventTarget | null) {
  return editableElement(target) || editableElement(document.activeElement)
}

function onKeydown(event: KeyboardEvent) {
  const result = resolveShortcut(event, {
    editingText: editingText(event.target),
    modalOpen: app.modalOpen,
    shortcutsOpen: app.openDialog === "shortcuts",
    macOS: isMac(),
  })
  if (!result) return
  event.preventDefault()
  if (result.kind === "action") {
    app.action(result.action)
  } else if (result.kind === "pan") {
    graph.panBy(-result.dx, -result.dy)
  } else {
    (document.querySelector(".shortcut-search-input") as { focus?: () => void } | null)?.focus?.()
  }
}

watch(() => app.openDialog, (dialog, previous) => {
  if (previous === "videoPreview" && dialog !== "videoPreview") {
    app.videoPreviewTitle = ""
    app.videoPreviewStatus = ""
    app.videoPreviewTarget = "capture"
  }
})
watch(() => graph.snapshot.settings, (settings) => {
  if (settings && graph.connected) app.hydrateSettings(settings)
})
watch(() => app.languageCode, (language) => {
  document.documentElement.lang = language
}, { immediate: true })
watch(() => graph.snapshot.recoveredRecordings?.length ?? 0, (count) => {
  if (count > 0 && graph.connected && !app.recoveryAutoOpened) {
    app.recoveryAutoOpened = true
    app.open("recovery")
  }
})

const remote = location.hostname === "appassets.androidplatform.net"
const endpoint = remote ? decodeURIComponent(location.hash.slice(1)) : undefined

function syncConnection() {
  if (remote && document.hidden) graph.disconnectService()
  else graph.connectService(endpoint)
}

onMounted(() => {
  syncConnection()
  if (remote) document.addEventListener("visibilitychange", syncConnection)
  window.addEventListener("keydown", onKeydown)
})
onBeforeUnmount(() => {
  document.removeEventListener("visibilitychange", syncConnection)
  window.removeEventListener("keydown", onKeydown)
  graph.disconnectService()
})
</script>

<template>
  <main class="relative flex h-screen w-screen flex-col overflow-hidden bg-[var(--canvas)] text-[var(--text)]" :style="{ fontSize: `${12 * app.uiTextScale}px` }">
    <div v-if="remote && !graph.snapshotReady" role="status" class="m-auto p-4 text-center">
      {{ graph.status }}
    </div>
    <div v-else class="flex min-h-0 flex-1">
      <NavigationRail />
      <section class="relative min-w-0 flex-1 overflow-hidden bg-[var(--canvas)]">
        <GraphCanvas />
        <div v-if="remote" class="remote-zoom">
          <button :aria-label="app.t('menu.zoom_out')" @click="graph.zoomAt(1 / 1.25)">−</button>
          <button :aria-label="app.t('menu.zoom_in')" @click="graph.zoomAt(1.25)">+</button>
        </div>
        <div class="absolute left-4 top-3 z-20" :style="{ width: `min(280px, calc(100% - ${app.showRelay ? '50%' : '0px'} - 32px))` }">
          <input
            v-model="app.searchText"
            :aria-label="app.t('search.placeholder')"
            class="h-[30px] w-full rounded border border-[var(--border)] bg-[var(--search)] px-3 text-[12px] text-[var(--text)] shadow-lg shadow-black/20 outline-none backdrop-blur placeholder:text-[var(--placeholder)] focus:border-[var(--accent)]"
            :placeholder="app.t('search.placeholder')"
          />
        </div>
        <RelayPanel v-if="app.showRelay" />
        <component
          v-if="app.openDialog"
          :is="dialogs[app.openDialog]"
          :key="app.openDialog"
          v-model:open="dialogOpen"
          v-bind="dialogProps"
        />
      </section>
    </div>
    <StatusBar v-if="!remote || graph.snapshotReady" />
    <AppToast />
  </main>
</template>
