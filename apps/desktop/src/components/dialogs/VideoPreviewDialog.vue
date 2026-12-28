<script setup lang="ts">
import { onBeforeUnmount, onMounted } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()
let timer: ReturnType<typeof setInterval> | null = null
let pending = false

async function poll() {
  if (pending) return
  pending = true
  const target = app.videoPreviewTarget
  try {
    const response = await graph.getVideoPreview(target)
    if (!timer || target !== app.videoPreviewTarget) return
    app.videoPreviewStatus = response.preview?.status || app.t("video.preview_live")
    app.videoPreviewImage = response.preview?.image || ""
  } catch (error) {
    if (!timer || target !== app.videoPreviewTarget) return
    app.videoPreviewImage = ""
    app.videoPreviewStatus = error instanceof Error ? error.message : String(error)
  } finally {
    pending = false
  }
}
onMounted(() => {
  if (!app.videoPreviewStatus) app.videoPreviewStatus = app.t("status.video_preview_disconnected")
  timer = setInterval(() => void poll(), 100)
  void poll()
})
onBeforeUnmount(() => {
  if (timer) clearInterval(timer)
  timer = null
  app.videoPreviewImage = ""
})
</script>

<template>
  <DialogShell :title="app.videoPreviewTitle || app.t('video.preview_title')" width="min(760px, calc(100% - 48px))" height="min(540px, calc(100% - 48px))" @close="app.closeDialog()">
    <div class="flex h-full flex-col">
      <div class="flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-black">
        <img v-if="app.videoPreviewImage" :src="app.videoPreviewImage" class="max-h-full max-w-full object-contain" :alt="app.t('video.preview_alt')" />
        <div v-else class="rounded border border-[#3f4c59] bg-[#111820] px-4 py-3 text-[12px] text-[#8798a7]">{{ app.t("video.preview_idle") }}</div>
      </div>
      <div class="flex h-9 items-center border-t border-[#42505e] px-3 text-[11px] text-[#8798a7]">{{ app.videoPreviewStatus }}</div>
    </div>
  </DialogShell>
</template>
