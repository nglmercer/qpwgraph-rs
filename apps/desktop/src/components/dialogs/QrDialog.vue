<script setup lang="ts">
import { computed } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()
const relay = computed(() => graph.snapshot.relay)
</script>

<template>
  <DialogShell title="Relay QR" width="min(430px, calc(100% - 48px))" height="auto" @close="app.closeDialog()">
    <div class="flex flex-col items-center gap-4 p-5">
      <div v-if="relay.qrImageDataUrl" class="rounded border border-[#455464] bg-white p-3">
        <img :src="relay.qrImageDataUrl" class="h-56 w-56 [image-rendering:pixelated]" alt="Relay pairing QR code" />
      </div>
      <div v-else class="flex h-48 w-48 items-center justify-center rounded border border-[#455464] bg-[#edf3f7] p-4 text-center text-[11px] text-[#344252]">
        Start the relay host to generate a pairing QR code.
      </div>
      <div class="w-full text-center">
        <p class="text-[11px] leading-4 text-[#aebdca]">Scan with a qpwgraph relay client. The payload contains the current ephemeral PIN.</p>
        <code v-if="relay.qrPayload" class="mt-2 block break-all rounded bg-[#151b22] p-2 text-[9px] text-[#8798a7]">{{ relay.qrPayload }}</code>
      </div>
    </div>
  </DialogShell>
</template>
