<script setup lang="ts">
import DialogShell from "@/components/ui/DialogShell.vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()

function formatSeconds(recording: { frames: number; sampleRate: number }) {
  return `${(recording.frames / Math.max(1, recording.sampleRate)).toFixed(1)}s`
}
function formatBytes(bytes: number) {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MiB`
  return `${Math.max(1, Math.round(bytes / 1024))} KiB`
}
function fileName(path: string) {
  return path.split(/[\\/]/).pop()?.replace(/\.part$/, "") ?? "recovered.wav"
}
async function chooseSavePath(index: number) {
  const recording = graph.snapshot.recoveredRecordings[index]
  if (!recording) return
  const native = (window as unknown as {
    gpuijsNative?: {
      dialog: { showSaveDialog: (window: unknown, options: Record<string, unknown>) => Promise<{ canceled: boolean; filePath?: string }> }
      window: unknown
    }
  }).gpuijsNative
  let destination: string | null | undefined
  if (native) {
    const result = await native.dialog.showSaveDialog(native.window, {
      title: "Save recovered recording",
      defaultPath: `${app.recordingDirectory || ""}/${fileName(recording.path)}`,
      filters: [{ name: "WAV audio", extensions: ["wav"] }],
    })
    destination = result.canceled ? null : result.filePath
  } else {
    destination = window.prompt("Save recovered recording as", fileName(recording.path))
  }
  if (!destination) return
  if (!destination.toLowerCase().endsWith(".wav")) destination += ".wav"
  try {
    await graph.saveRecoveredRecording(index, destination)
    app.notify("Recovered recording saved")
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function discard(index: number) {
  try {
    await graph.discardRecoveredRecording(index)
    app.notify("Recovered recording discarded")
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
</script>

<template>
  <DialogShell title="Recovered recordings" width="min(720px, calc(100% - 48px))" height="min(430px, calc(100% - 48px))" @close="app.closeDialog()">
    <div class="flex h-full flex-col overflow-y-auto p-4">
      <div v-if="!graph.snapshot.recoveredRecordings.length" class="rounded border border-[#3f4c59] bg-[#1d242c] p-4 text-[12px] leading-5 text-[#aebdca]">
        No interrupted recordings are pending recovery.
      </div>
      <div v-for="(recording, index) in graph.snapshot.recoveredRecordings" :key="recording.path" class="mb-2 rounded border border-[#3f4c59] bg-[#242a31] p-3">
        <div class="flex items-center justify-between gap-3">
          <div class="min-w-0">
            <div class="truncate text-[12px] font-semibold text-[#e8eef3]" :title="recording.path">{{ fileName(recording.path) }}</div>
            <div class="mt-1 text-[10px] text-[#8798a7]">{{ formatSeconds(recording) }} · {{ recording.sampleRate }} Hz · {{ recording.channels }}ch · {{ formatBytes(recording.fileBytes) }}</div>
            <div class="truncate text-[9px] text-[#687789]" :title="recording.path">{{ recording.path }}</div>
          </div>
          <div class="flex shrink-0 gap-2">
            <AppButton compact :enabled="graph.connected" @click="chooseSavePath(index)">Save</AppButton>
            <AppButton compact :enabled="graph.connected" @click="discard(index)">Discard</AppButton>
          </div>
        </div>
      </div>
    </div>
    <template #footer><AppButton selected @click="app.closeDialog()">Close</AppButton></template>
  </DialogShell>
</template>
