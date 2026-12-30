<script setup lang="ts">
import { computed, ref } from "vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

type RailAction = {
  icon: string
  label: string
  action: string
  active?: boolean
  enabled?: boolean
  visible?: boolean
}

const app = useAppStore()
const graph = useGraphStore()
const hover = ref<{ action: string; y: number } | null>(null)

const topActions = computed<RailAction[]>(() => [
  { icon: "settings", label: app.t("nav.preferences"), action: "preferences", active: app.openDialog === "preferences" },
  { icon: "appearance", label: app.t("inspector.node_appearance"), action: "node-editor", active: app.openDialog === "nodeEditor", enabled: graph.selectedNodeIds.size > 0 },
  { icon: "relay", label: app.t("nav.relay"), action: "relay", active: app.showRelay },
  { icon: "help", label: app.t("nav.shortcuts"), action: "shortcuts", active: app.openDialog === "shortcuts" },
  { icon: "diagnostics", label: app.t("inspector.patchbay_debug"), action: "patchbay-diagnostics" },
])

const actions = computed<RailAction[]>(() => [
  { icon: "minimap", label: app.t("toolbar.minimap"), action: "minimap", active: app.showMinimap },
  { icon: "refresh", label: app.t("toolbar.refresh"), action: "refresh", visible: app.showCommonActions },
  { icon: "undo", label: app.t("toolbar.undo"), action: "undo", enabled: app.canUndo, visible: app.showCommonActions },
  { icon: "redo", label: app.t("toolbar.redo"), action: "redo", enabled: app.canRedo, visible: app.showCommonActions },
  { icon: "timer", label: app.t("toolbar.history"), action: "history", active: app.openDialog === "history", visible: app.showCommonActions },
  { icon: "connect", label: app.connectMode === "easy" ? app.t("toolbar.connect_mode_easy") : app.t("toolbar.connect_mode_advanced"), action: "toggle-connect-mode", active: app.connectMode === "easy", enabled: graph.snapshot.capabilities.connect, visible: app.showCommonActions },
  { icon: "repel", label: app.t("inspector.arrange_nodes"), action: "arrange", visible: app.showCommonActions },
  { icon: "sort", label: app.sortType === "name" ? app.t("sort.name") : app.t("sort.id"), action: "toggle-sort-type", active: app.sortType === "name", visible: app.showCommonActions },
  { icon: "sort_direction", label: app.sortOrder === "ascending" ? app.t("sort.ascending") : app.t("sort.descending"), action: "toggle-sort-order", active: app.sortOrder === "ascending", visible: app.showCommonActions },
  { icon: "disconnect_link", label: app.t("shortcuts.delete_link"), action: "delete-selection", visible: app.showCommonActions && Boolean(graph.selectedLinkId), enabled: graph.snapshot.capabilities.disconnect },
  { icon: "disconnect_all", label: app.t("toolbar.disconnect_all"), action: "disconnect-all", visible: app.showCommonActions && graph.snapshot.links.length > 0, enabled: graph.snapshot.capabilities.disconnect },
  { icon: "disconnect_node", label: app.t("canvas.disconnect_node"), action: "disconnect-node", visible: app.showCommonActions && graph.selectedNodeIds.size > 0, enabled: graph.snapshot.capabilities.disconnect },
  { icon: "effects", label: app.t("effects.title"), action: "effects", active: app.openDialog === "effects", visible: app.showCommonActions },
  { icon: "volume", label: app.t("toolbar.add_recorder"), action: "add-recorder", visible: app.showCommonActions },
  { icon: "video", label: app.t("video.capture_monitor"), action: "capture-monitor", visible: app.showCommonActions && graph.snapshot.capabilities.video && graph.snapshot.screenCast.state !== "Active" },
  { icon: "device_desktop", label: app.t("video.capture_window"), action: "capture-window", visible: app.showCommonActions && graph.snapshot.capabilities.video && graph.snapshot.screenCast.state !== "Active" },
  { icon: "device_generic", label: app.t("video.virtual_create"), action: "virtual-display-create", visible: app.showCommonActions && graph.snapshot.capabilities.video && !graph.snapshot.virtualDisplay.active },
  { icon: "close", label: app.t("video.virtual_stop"), action: "virtual-display-stop", visible: app.showCommonActions && graph.snapshot.capabilities.video && graph.snapshot.virtualDisplay.active },
  { icon: "save", label: app.t("toolbar.save_patchbay"), action: "save-patchbay", visible: app.showPatchbayToolbar },
  { icon: "load", label: app.t("toolbar.load_patchbay"), action: "load-patchbay", visible: app.showPatchbayToolbar },
  { icon: "snapshot", label: app.t("toolbar.snapshot"), action: "snapshot-patchbay", visible: app.showPatchbayToolbar },
  { icon: "activate", label: app.t("toolbar.activate"), action: "activate-patchbay", active: graph.snapshot.patchbayActivated, visible: app.showPatchbayToolbar },
  { icon: "filter", label: app.t("inspector.media_filter"), action: "cycle-filter", active: app.mediaFilter !== "all", visible: app.showCommonActions },
])

const hoveredAction = computed(() => {
  const action = hover.value?.action
  if (!action) return
  return topActions.value.find(item => item.action === action)
    ?? actions.value.find(item => item.action === action && item.visible !== false)
})

function run(item: RailAction) {
  if (item.enabled === false) return
  app.action(item.action)
}

function showTooltip(item: RailAction, event: MouseEvent) {
  hover.value = { action: item.action, y: (event.currentTarget as HTMLElement).getBoundingClientRect().top }
}
</script>

<template>
  <aside class="relative flex w-[76px] shrink-0 flex-col border-r border-[#36414c] bg-[#20262d]">
    <div class="flex h-[54px] items-center justify-center">
      <img src="/icons/brand.svg" alt="QPWGraph" class="h-8 w-8" />
    </div>
    <div class="min-h-0 flex-1 overflow-y-auto pb-2 [scrollbar-width:thin]">
      <div class="flex flex-col items-center gap-1.5">
        <div class="h-0.5" />
        <template v-for="item in topActions" :key="item.icon">
          <button
            class="flex h-[42px] w-[42px] items-center justify-center rounded border border-transparent transition-colors"
            :class="[
              item.active ? 'bg-[#245777]' : item.enabled !== false ? 'hover:bg-[#2d3844]' : '',
              item.enabled === false && 'opacity-40'
            ]"
            @click="run(item)"
            @mouseenter="showTooltip(item, $event)"
            @mouseleave="hover = null"
          >
            <img :src="`/icons/${item.icon}.svg`" :alt="item.label" class="h-[22px] w-[22px]" />
          </button>
        </template>
        <div class="my-1.5 h-px w-[52px] bg-[#35414d]" />
        <template v-for="item in actions" :key="item.action">
          <button
            v-if="item.visible !== false"
            class="flex h-[42px] w-[42px] items-center justify-center rounded border border-transparent transition-colors"
            :class="[
              item.active ? 'bg-[#245777]' : item.enabled !== false ? 'hover:bg-[#2d3844]' : '',
              item.enabled === false && 'opacity-40'
            ]"
            @click="run(item)"
            @mouseenter="showTooltip(item, $event)"
            @mouseleave="hover = null"
          >
            <img :src="`/icons/${item.icon}.svg`" :alt="item.label" class="h-[22px] w-[22px]" />
          </button>
        </template>
        <div class="flex h-[29px] w-[42px] items-center justify-center rounded border border-[#394653] bg-[#182029] text-[11px] text-[#a9b7c3]">
          {{ app.mediaFilter === "audio" ? "1" : app.mediaFilter === "video" ? "2" : app.mediaFilter === "midi" ? "3" : "0" }}
        </div>
      </div>
    </div>
    <div
      v-if="hover && hoveredAction"
      class="pointer-events-none fixed left-[82px] z-50 whitespace-nowrap rounded border border-[#455464] bg-[#182029f5] px-2 py-1 text-[11px] text-[#dce7ee] shadow-lg"
      :style="{ top: `${hover.y + 8}px` }"
    >
      {{ hoveredAction?.label }}
    </div>
  </aside>
</template>
