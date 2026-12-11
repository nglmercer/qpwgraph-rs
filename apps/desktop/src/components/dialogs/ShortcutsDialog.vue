<script setup lang="ts">
import { computed, ref } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const search = ref("")
const rows = [
  ["F1", "Open shortcuts"],
  ["Escape", "Close dialog / cancel gesture / clear selection"],
  ["Ctrl+F", "Search shortcuts while this dialog is open"],
  ["Ctrl+Z", "Undo"],
  ["Ctrl+Shift+Z / Ctrl+Y", "Redo"],
  ["Ctrl+S", "Save configuration"],
  ["Ctrl+Shift+S", "Save patchbay"],
  ["Ctrl+O", "Load patchbay"],
  ["Delete / Backspace", "Disconnect selected link"],
  ["R", "Refresh graph"],
  ["A", "Arrange nodes"],
  ["T", "Toggle thumbnail view"],
  ["0", "Show all media"],
  ["1", "Show audio only"],
  ["2", "Show video only"],
  ["3", "Show MIDI only"],
  ["Arrow keys", "Pan canvas"],
  ["Ctrl+Arrow keys", "Pan canvas faster"],
  ["+ / -", "Zoom in / out"],
  ["Ctrl+mouse wheel", "Zoom at pointer"],
  ["Middle mouse drag", "Pan canvas"],
  ["Left drag empty canvas", "Box-select nodes"],
]
const filtered = computed(() => rows.filter(([keys, description]) => `${keys} ${description}`.toLowerCase().includes(search.value.toLowerCase())))
</script>

<template>
  <DialogShell title="Keyboard shortcuts" width="min(680px, calc(100% - 48px))" height="min(560px, calc(100% - 48px))" @close="app.closeDialog()">
    <div class="flex h-full flex-col">
      <div class="border-b border-[#42505e] p-3">
        <input v-model="search" autofocus class="shortcut-search-input h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3] outline-none placeholder:text-[#687789]" placeholder="Search shortcuts…" />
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
