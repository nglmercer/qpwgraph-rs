<script setup lang="ts">
import { computed } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const open = defineModel<boolean>("open", { required: true })
const app = useAppStore()
const graph = useGraphStore()
const relay = computed(() => graph.snapshot.relay)
</script>

<template>
  <DialogShell :title="app.t('relay.qr_title')" v-model:open="open" :close-label="app.t('app.close')" size="auto">
    <div class="flex flex-col items-center gap-4 p-5">
      <div v-if="relay.qrImageDataUrl" class="rounded border border-[var(--border)] bg-white p-3">
        <img :src="relay.qrImageDataUrl" class="h-56 w-56 [image-rendering:pixelated]" :alt="app.t('relay.qr_alt')" />
      </div>
      <div v-else class="flex h-48 w-48 items-center justify-center rounded border border-[var(--border)] bg-[#edf3f7] p-4 text-center text-[11px] text-[var(--hover)]">
        {{ app.t("relay.qr_unavailable") }}
      </div>
      <div class="w-full text-center">
        <p class="text-[11px] leading-4 text-[var(--text-secondary)]">{{ app.t("relay.qr_hint") }}</p>
        <code v-if="relay.qrPayload" class="mt-2 block break-all rounded bg-[#151b22] p-2 text-[9px] text-[var(--text-muted)]">{{ relay.qrPayload }}</code>
      </div>
    </div>
  </DialogShell>
</template>
