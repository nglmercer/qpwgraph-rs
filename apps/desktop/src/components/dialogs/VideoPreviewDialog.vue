<script setup lang="ts">
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"
import { useVideoPreview } from "@/composables/useVideoPreview"

const open = defineModel<boolean>("open", { required: true })
const props = defineProps<{ target: string; title?: string; initialStatus?: string }>()
const app = useAppStore()
const { image, status } = useVideoPreview(() => open.value ? props.target : null, () => props.initialStatus ?? "")
</script>

<template>
  <DialogShell :title="title || app.t('video.preview_title')" v-model:open="open" :close-label="app.t('app.close')" size="lg">
    <div class="flex h-full flex-col">
      <div class="flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-black">
        <img v-if="image" :src="image" class="max-h-full max-w-full object-contain" :alt="app.t('video.preview_alt')" />
        <div v-else class="rounded border border-[var(--border-muted)] bg-[#111820] px-4 py-3 text-[12px] text-[var(--text-muted)]">{{ app.t("video.preview_idle") }}</div>
      </div>
      <div class="flex h-9 items-center border-t border-[var(--divider)] px-3 text-[11px] text-[var(--text-muted)]">{{ status }}</div>
    </div>
  </DialogShell>
</template>
