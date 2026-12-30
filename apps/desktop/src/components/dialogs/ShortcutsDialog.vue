<script setup lang="ts">
import { computed, ref } from "vue"
import { shortcutRows } from "@/shortcuts"
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"

const open = defineModel<boolean>("open", { required: true })
const app = useAppStore()
const search = ref("")
const rows = computed(() => shortcutRows(app.t))
const filtered = computed(() => rows.value.filter(([keys, description]) => `${keys} ${description}`.toLowerCase().includes(search.value.toLowerCase())))
</script>

<template>
  <DialogShell :title="app.t('shortcuts.title')" v-model:open="open" :close-label="app.t('app.close')" size="lg">
    <div class="flex h-full flex-col">
      <div class="border-b border-[#42505e] p-3">
        <input v-model="search" data-autofocus class="shortcut-search-input h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3] outline-none placeholder:text-[#687789]" :placeholder="app.t('shortcuts.search_hint')" />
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
