<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue"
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
import { resolveShortcut } from "@/shortcuts"

const app = useAppStore()
const graph = useGraphStore()
const nativeMenuSlot = ref<HTMLElement | null>(null)
let unmountNativeMenu: (() => void) | undefined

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
  const result = resolveShortcut(event, {
    editingText: editingText(event.target),
    modalOpen: app.modalOpen,
    shortcutsOpen: app.openDialog === "shortcuts",
    macOS: navigator.platform.toLowerCase().includes("mac"),
  })
  if (!result) return
  event.preventDefault()
  if (result.kind === "action") {
    app.action(result.action)
  } else if (result.kind === "pan") {
    graph.panX += result.dx
    graph.panY += result.dy
  } else {
    (document.querySelector(".shortcut-search-input") as { focus?: () => void } | null)?.focus?.()
  }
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

function onNativeMenuAction(event: Event) {
  const action = (event as CustomEvent<string>).detail
  if (typeof action === "string" && action) app.action(action)
}

onMounted(() => {
  void graph.connectService()
  window.addEventListener("keydown", onKeydown)
  window.addEventListener("qpwgraph:menu-action", onNativeMenuAction)
  const native = (window as unknown as {
    gpuijsNative?: {
      mountApplicationMenu?: (container: HTMLElement) => (() => void) | undefined
      setTrayLanguage?: (language: string) => void
      setMenuLanguage?: (language: string) => void
    }
  }).gpuijsNative
  native?.setTrayLanguage?.(app.languageCode)
  native?.setMenuLanguage?.(app.languageCode)
  const platform = (globalThis as { process?: { platform?: string } }).process?.platform ?? navigator.platform
  if (platform.toLowerCase().includes("linux") && nativeMenuSlot.value) {
    unmountNativeMenu = native?.mountApplicationMenu?.(nativeMenuSlot.value)
  }
})
watch(() => app.languageCode, (language) => {
  const native = (window as unknown as { gpuijsNative?: { setTrayLanguage?: (language: string) => void; setMenuLanguage?: (language: string) => void } }).gpuijsNative
  native?.setTrayLanguage?.(language)
  native?.setMenuLanguage?.(language)
})
onBeforeUnmount(() => {
  unmountNativeMenu?.()
  window.removeEventListener("keydown", onKeydown)
  window.removeEventListener("qpwgraph:menu-action", onNativeMenuAction)
})
</script>

<template>
  <main class="flex h-screen w-screen flex-col overflow-hidden bg-[#191d24] text-[#e8eef3]" :style="{ fontSize: `${12 * app.uiTextScale}px` }">
    <div ref="nativeMenuSlot" class="relative z-50 shrink-0 overflow-visible"></div>
    <div class="flex min-h-0 flex-1">
      <NavigationRail />
      <section class="relative min-w-0 flex-1 overflow-hidden bg-[#191d24]">
        <GraphCanvas />
        <div class="absolute left-4 top-3 z-20" :style="{ width: `min(280px, calc(100% - ${app.showRelay ? '50%' : '0px'} - 32px))` }">
          <input
            v-model="app.searchText"
            class="h-[30px] w-full rounded border border-[#455464] bg-[#1b222ae6] px-3 text-[12px] text-[#e8eef3] shadow-lg shadow-black/20 outline-none backdrop-blur placeholder:text-[#687789] focus:border-[#62a8ff]"
            :placeholder="app.t('search.placeholder')"
          />
        </div>
        <RelayPanel v-if="app.showRelay" />
        <PreferencesDialog v-if="app.openDialog === 'preferences'" />
        <HistoryDialog v-if="app.openDialog === 'history'" />
        <ShortcutsDialog v-if="app.openDialog === 'shortcuts'" />
        <EffectsDialog v-if="app.openDialog === 'effects'" />
        <DiagnosticsDialog v-if="app.openDialog === 'effectDiagnostics'" kind="effect" />
        <DiagnosticsDialog v-if="app.openDialog === 'patchbayDiagnostics'" kind="patchbay" />
        <DiagnosticsDialog v-if="app.openDialog === 'nodeDiagnostics'" kind="node" />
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
