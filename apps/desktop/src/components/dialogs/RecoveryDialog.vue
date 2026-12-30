<script setup lang="ts">
import DialogShell from "@/components/ui/DialogShell.vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { chooseSavePath as pickSavePath } from "@/bridge/nativeDialog"

const open = defineModel<boolean>("open", { required: true })
const app = useAppStore()
const graph = useGraphStore()

function formatSeconds(recording: { frames: number; sampleRate: number }) {
  return `${app.numberFormat(recording.frames / Math.max(1, recording.sampleRate), 1)}s`
}
function formatBytes(bytes: number) {
  if (bytes >= 1024 * 1024) return `${app.numberFormat(bytes / 1024 / 1024, 1)} MiB`
  return `${Math.max(1, Math.round(bytes / 1024))} KiB`
}
function fileName(path: string) {
  return path.split(/[\\/]/).pop()?.replace(/\.part$/, "") ?? "recovered.wav"
}
async function chooseSavePath(index: number) {
  const recording = graph.snapshot.recoveredRecordings[index]
  if (!recording) return
  try {
    let destination = await pickSavePath({
      title: app.t("recorder.dialog_save_recovered"),
      defaultPath: `${app.recordingDirectory || ""}/${fileName(recording.path)}`,
      filters: [{ name: app.t("recorder.wav_audio"), extensions: ["wav"] }],
    }, app.t("recorder.dialog_save_recovered_as"), fileName(recording.path))
    if (!destination) return
    if (!destination.toLowerCase().endsWith(".wav")) destination += ".wav"
    await graph.saveRecoveredRecording(index, destination)
    app.notify(app.t("status.recorder_saved", { path: destination }))
  } catch (error) {
    app.notifyError(error)
  }
}

async function discard(index: number) {
  try {
    await graph.discardRecoveredRecording(index)
    app.notify(app.t("status.recorder_discarded"))
  } catch (error) {
    app.notifyError(error)
  }
}
</script>

<template>
  <DialogShell :title="app.t('recorder.recovery_title')" v-model:open="open" :close-label="app.t('app.close')" size="lg">
    <div class="flex h-full flex-col overflow-y-auto p-4">
      <div v-if="!graph.snapshot.recoveredRecordings.length" class="rounded border border-[var(--border-muted)] bg-[var(--surface-sunken)] p-4 text-[12px] leading-5 text-[var(--text-secondary)]">
        {{ app.t("recorder.recovery_empty") }}
      </div>
      <div v-for="(recording, index) in graph.snapshot.recoveredRecordings" :key="recording.path" class="mb-2 rounded border border-[var(--border-muted)] bg-[var(--node)] p-3">
        <div class="flex items-center justify-between gap-3">
          <div class="min-w-0">
            <div class="truncate text-[12px] font-semibold text-[var(--text)]" :title="recording.path">{{ fileName(recording.path) }}</div>
            <div class="mt-1 text-[10px] text-[var(--text-muted)]">{{ formatSeconds(recording) }} · {{ recording.sampleRate }} Hz · {{ recording.channels }}ch · {{ formatBytes(recording.fileBytes) }}</div>
            <div class="truncate text-[9px] text-[var(--placeholder)]" :title="recording.path">{{ recording.path }}</div>
          </div>
          <div class="flex shrink-0 gap-2">
            <AppButton size="compact" :disabled="!graph.connected" @click="chooseSavePath(index)">{{ app.t("recorder.recovery_save") }}</AppButton>
            <AppButton size="compact" :disabled="!graph.connected" @click="discard(index)">{{ app.t("recorder.recovery_discard") }}</AppButton>
          </div>
        </div>
      </div>
    </div>
    <template #footer><AppButton selected @click="open = false">{{ app.t("app.close") }}</AppButton></template>
  </DialogShell>
</template>
