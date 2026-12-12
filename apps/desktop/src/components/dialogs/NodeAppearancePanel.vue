<script setup lang="ts">
import { computed } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()
const node = computed(() => app.nodeEditorNodeId ? graph.nodeById(app.nodeEditorNodeId) : undefined)
const nodeName = computed(() => node.value?.name ?? app.t("inspector.no_node_selected"))
const validColor = computed(() => !app.nodeEditorColor.trim() || /^#[0-9a-fA-F]{6}$/.test(app.nodeEditorColor.trim()))
function save() {
  if (!validColor.value) {
    app.notify(app.t("status.invalid_color"), true)
    return
  }
  app.nodeEditorColor = app.nodeEditorColor.trim()
  app.applyNodeEditor()
}
function debugIdentity() {
  app.closeDialog()
  app.open("nodeDiagnostics")
}
</script>

<template>
  <DialogShell :title="app.t('inspector.node_appearance')" width="min(470px, calc(100% - 48px))" height="300px" @close="app.closeDialog()">
    <div class="relative h-full px-5 pt-4">
      <div class="h-5 truncate text-[10px] text-[#aebdca]" :title="nodeName">{{ nodeName }}</div>
      <label class="mt-1 grid grid-cols-[92px_1fr] items-center gap-3">
        <span class="text-[11px] text-[#aebdca]">{{ app.t("inspector.custom_name") }}</span>
        <input v-model="app.nodeEditorName" class="h-[29px] rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3] outline-none focus:border-[#62a8ff]" :placeholder="nodeName" />
      </label>
      <label class="mt-2 grid grid-cols-[92px_1fr] items-center gap-3">
        <span class="text-[11px] text-[#aebdca]">{{ app.t("inspector.custom_color") }}</span>
        <div class="flex items-center gap-2">
          <input v-model="app.nodeEditorColor" class="h-[29px] min-w-0 flex-1 rounded border bg-[#1b222a] px-2 text-[12px] text-[#e8eef3] outline-none" :class="validColor ? 'border-[#455464] focus:border-[#62a8ff]' : 'border-[#a44f52]'" placeholder="#RRGGBB" />
          <span class="h-5 w-5 rounded-full border border-[#596b7a]" :style="{ background: validColor && app.nodeEditorColor ? app.nodeEditorColor : '#242a31' }" />
        </div>
      </label>
      <div class="absolute left-5 top-[120px] flex gap-2">
        <AppButton class="w-[135px]" compact @click="app.nodeEditorName = ''">{{ app.t("inspector.reset_name") }}</AppButton>
        <AppButton class="w-[135px]" compact @click="app.nodeEditorColor = ''">{{ app.t("inspector.reset_color") }}</AppButton>
      </div>
      <AppButton class="absolute left-5 top-[152px] w-[135px]" compact @click="debugIdentity()">{{ app.t("inspector.debug_identity") }}</AppButton>
      <div class="absolute bottom-3 right-5 flex gap-2">
        <AppButton class="w-[78px]" compact @click="app.closeDialog()">{{ app.t("app.close") }}</AppButton>
        <AppButton class="w-[84px]" compact selected @click="save()">{{ app.t("app.save") }}</AppButton>
      </div>
    </div>
  </DialogShell>
</template>
