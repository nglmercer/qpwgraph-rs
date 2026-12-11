<script setup lang="ts">
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"
const app = useAppStore()
</script>

<template>
  <DialogShell title="Relay QR" width="min(420px, calc(100% - 48px))" height="auto" @close="app.closeDialog()">
    <div class="flex flex-col items-center gap-4 p-5">
      <div class="flex h-48 w-48 items-center justify-center rounded border border-[#455464] bg-[#edf3f7] p-4">
        <div class="grid h-full w-full grid-cols-8 gap-1">
          <div v-for="index in 64" :key="index" class="rounded-[1px]" :class="(index * 7 + Math.floor(index / 8)) % 3 ? 'bg-[#111820]' : 'bg-transparent'" />
        </div>
      </div>
      <p class="text-center text-[11px] leading-4 text-[#8798a7]">Placeholder QR presentation. Relay pairing payloads are not exposed by the UI service yet.</p>
    </div>
  </DialogShell>
</template>
