<script setup lang="ts">
import DialogShell from "@/components/ui/DialogShell.vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
const app = useAppStore()
</script>

<template>
  <DialogShell title="Recovered recordings" width="min(720px, calc(100% - 48px))" height="min(430px, calc(100% - 48px))" @close="app.closeDialog()">
    <div class="flex h-full flex-col p-4">
      <div class="rounded border border-[#3f4c59] bg-[#1d242c] p-4 text-[12px] leading-5 text-[#aebdca]">
        No recovered recordings are currently exposed by the UI service. Recorder recovery files will appear here when recorder support is wired through the protocol.
      </div>
    </div>
    <template #footer><AppButton selected @click="app.closeDialog()">Close</AppButton></template>
  </DialogShell>
</template>
