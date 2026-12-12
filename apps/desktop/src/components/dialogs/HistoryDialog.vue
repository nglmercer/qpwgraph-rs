<script setup lang="ts">
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"
const app = useAppStore()
</script>

<template>
  <DialogShell :title="app.t('history.title')" width="min(560px, calc(100% - 48px))" height="min(430px, calc(100% - 48px))" @close="app.closeDialog()">
    <div class="grid h-full grid-cols-2">
      <section class="flex min-h-0 flex-col border-r border-[#42505e]">
        <header class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]">
          <span>{{ app.t("history.undoable") }}</span><span class="text-[#8798a7]">{{ app.undoStack.length }}</span>
        </header>
        <div class="min-h-0 flex-1 overflow-y-auto p-2">
          <div v-if="!app.undoHistory.length" class="rounded bg-[#252e38] p-3 text-[11px] text-[#8798a7]">{{ app.t("history.empty") }}</div>
          <div v-for="entry in app.undoHistory" :key="entry" class="mb-1 rounded border border-[#3f4c59] bg-[#252e38] px-2 py-1.5 text-[11px] text-[#d7e1e8]">{{ entry }}</div>
        </div>
      </section>
      <section class="flex min-h-0 flex-col">
        <header class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]">
          <span>{{ app.t("history.redoable") }}</span><span class="text-[#8798a7]">{{ app.redoStack.length }}</span>
        </header>
        <div class="min-h-0 flex-1 overflow-y-auto p-2">
          <div v-if="!app.redoHistory.length" class="rounded bg-[#252e38] p-3 text-[11px] text-[#8798a7]">{{ app.t("history.empty") }}</div>
          <div v-for="entry in app.redoHistory" :key="entry" class="mb-1 rounded border border-[#3f4c59] bg-[#252e38] px-2 py-1.5 text-[11px] text-[#d7e1e8]">{{ entry }}</div>
        </div>
      </section>
    </div>
  </DialogShell>
</template>
