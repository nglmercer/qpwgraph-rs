<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const search = ref("")
const searchInput = ref<HTMLInputElement | null>(null)
onMounted(() => {
  void nextTick(() => searchInput.value?.focus())
})
const rows = computed(() => [
  ["F1", app.t("shortcuts.help")],
  [app.t("shortcuts.keys.escape"), app.t("shortcuts.close_cancel")],
  ["Ctrl+F", app.t("shortcuts.search_hint")],
  ["Ctrl+Z", app.t("shortcuts.undo")],
  ["Ctrl+Shift+Z / Ctrl+Y", app.t("shortcuts.redo")],
  ["Ctrl+S", app.t("shortcuts.save_config")],
  ["Ctrl+Shift+S", app.t("shortcuts.save_patchbay")],
  ["Ctrl+O", app.t("shortcuts.load_patchbay")],
  [app.t("shortcuts.keys.delete_backspace"), app.t("shortcuts.delete_link")],
  ["R", app.t("shortcuts.refresh")],
  ["A", app.t("shortcuts.arrange")],
  ["T", app.t("shortcuts.thumbnail")],
  ["0", app.t("shortcuts.filter_all")],
  ["1", app.t("shortcuts.filter_audio")],
  ["2", app.t("shortcuts.filter_video")],
  ["3", app.t("shortcuts.filter_midi")],
  [app.t("shortcuts.keys.arrows"), app.t("shortcuts.pan_keyboard")],
  [app.t("shortcuts.keys.zoom_mouse"), app.t("shortcuts.scroll_zoom")],
  [app.t("shortcuts.keys.middle_mouse_wheel"), app.t("shortcuts.scroll_pan")],
])
const filtered = computed(() => rows.value.filter(([keys, description]) => `${keys} ${description}`.toLowerCase().includes(search.value.toLowerCase())))
</script>

<template>
  <DialogShell :title="app.t('shortcuts.title')" width="min(680px, calc(100% - 48px))" height="min(560px, calc(100% - 48px))" @close="app.closeDialog()">
    <div class="flex h-full flex-col">
      <div class="border-b border-[#42505e] p-3">
        <input ref="searchInput" v-model="search" autofocus class="shortcut-search-input h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3] outline-none placeholder:text-[#687789]" :placeholder="app.t('shortcuts.search_hint')" />
      </div>
      <div class="min-h-0 flex-1 overflow-y-auto p-3">
        <div v-for="[keys, description] in filtered" :key="keys" class="flex min-h-9 items-center justify-between gap-4 border-b border-[#2f3a45] py-1.5 text-[12px]">
          <span class="text-[#d7e1e8]">{{ description }}</span>
          <kbd class="rounded border border-[#455464] bg-[#1b222a] px-2 py-1 font-mono text-[10px] text-[#aebdca]">{{ keys }}</kbd>
        </div>
      </div>
    </div>
  </DialogShell>
</template>
