<script setup lang="ts">
import HistoryColumn from "./HistoryColumn.vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"
const open = defineModel<boolean>("open", { required: true })
const app = useAppStore()
</script>

<template>
  <DialogShell :title="app.t('history.title')" v-model:open="open" :close-label="app.t('app.close')" size="md">
    <div class="grid h-full grid-cols-2">
      <HistoryColumn class="border-r border-[var(--divider)]" :title="app.t('history.undoable')" :entries="app.undoHistory" />
      <HistoryColumn :title="app.t('history.redoable')" :entries="app.redoHistory" />
    </div>
  </DialogShell>
</template>
