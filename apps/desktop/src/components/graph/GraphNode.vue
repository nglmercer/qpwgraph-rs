<script setup lang="ts">
import type { TranslationKey } from "@/i18n/catalogs"
import { computed } from "vue"
import type { NodeView } from "@/composables/useVisibleGraph"
import { nodeAccent } from "./graphGeometry"

const props = defineProps<{
  view: NodeView
  selected: boolean
  easy: boolean
  t: (key: TranslationKey) => string
  numberFormat: (value: number, precision?: number) => string
}>()

const emit = defineEmits<{
  dragStart: [event: PointerEvent, nodeId: string]
  select: [event: PointerEvent, nodeId: string]
  portStart: [event: PointerEvent, nodeId: string, portId: string]
  portEnd: [event: PointerEvent, nodeId: string, portId: string]
  volume: [nodeId: string, value: number]
  mute: [nodeId: string, muted: boolean]
  collapse: [nodeId: string]
  openAppearance: [nodeId: string]
  nodeConnectStart: [event: PointerEvent, nodeId: string]
  nodeConnectEnd: [event: PointerEvent, nodeId: string]
  recorderAction: [nodeId: string, action: "startRecording" | "stopRecording" | "discardRecording" | "saveRecording"]
  videoPreview: [nodeId: string]
  videoStop: [nodeId: string]
}>()

const node = computed(() => props.view.node)
const layout = computed(() => props.view.layout)
const recorder = computed(() => props.view.recorder)
const recorderStates: Record<string, TranslationKey> = {
  Idle: "canvas.recorder_idle",
  Recording: "canvas.recorder_recording",
  Unsaved: "canvas.recorder_unsaved",
  Error: "canvas.recorder_error",
}
const recorderStatus = computed(() => {
  const current = recorder.value
  if (!current) return props.t("canvas.recorder_unavailable")
  const key = recorderStates[current.state]
  const seconds = current.elapsedFrames / Math.max(1, current.sampleRate)
  return `${key ? props.t(key) : current.state} · ${props.numberFormat(seconds, 1)}s · ${current.channels}ch`
})
const title = computed(() => node.value.customName || node.value.name)
const subtitle = computed(() => node.value.applicationName || node.value.processBinary || node.value.nodeType)
const audio = computed(() => node.value.audio)
const panelStyle = computed(() => ({ height: `${layout.value.panelH}px` }))
const rowStyle = computed(() => ({ height: `${layout.value.rowPitch}px` }))

function bodyPointerDown(event: PointerEvent) {
  if (props.easy && event.button === 0) emit("nodeConnectStart", event, node.value.id)
  else emit("select", event, node.value.id)
}

function fallbackInitial() {
  return (node.value.applicationName || node.value.name).trim().charAt(0).toUpperCase() || "?"
}

const peakDb = computed(() => {
  const { meterAvailable, meterPeak, meterRms, muted } = audio.value
  const peak = meterPeak ?? meterRms
  if (meterAvailable === false || !Number.isFinite(peak)) return null
  return muted || peak <= 0 ? -Infinity : Math.min(0, 20 * Math.log10(peak))
})
const meterLabel = computed(() => {
  if (peakDb.value === null) return props.t("meters.unavailable")
  return peakDb.value === -Infinity ? "−∞ dBFS" : `${Math.round(peakDb.value)} dBFS`
})
const meterPercent = computed(() => Math.max(0, ((peakDb.value ?? -60) + 60) / 60 * 100))
</script>

<template>
  <article
    :data-graph-node="node.id"
    class="pointer-events-auto absolute left-0 top-0 select-none rounded-[7px] border shadow-lg shadow-black/20"
    :class="selected ? 'border-[var(--accent)] bg-[var(--node-selected)]' : 'border-[var(--node-border)] bg-[var(--node)]'"
    :style="{ transform: `translate(${view.rect.x}px, ${view.rect.y}px)`, width: `${layout.width}px`, height: `${layout.height}px` }"
    @pointerdown.stop="bodyPointerDown"
    @pointerup.stop="emit('nodeConnectEnd', $event, node.id)"
    @dblclick.stop="emit('openAppearance', node.id)"
  >
    <header
      :style="{ height: `${layout.headerH}px` }"
      class="relative flex cursor-move items-center overflow-hidden rounded-t-md border-b border-[var(--node-divider)] bg-[var(--node-header)]"
      @pointerdown.stop="emit('dragStart', $event, node.id)"
    >
      <div class="h-full w-1 shrink-0" :style="{ background: nodeAccent(node) }" />
      <div class="ml-[5px] flex min-w-0 flex-1 items-center gap-[5px]">
        <img v-if="node.iconDataUrl" :src="node.iconDataUrl" class="h-5 w-5 shrink-0 object-contain" :alt="subtitle" />
        <div v-else class="flex h-5 w-5 shrink-0 items-center justify-center rounded-sm bg-black/20 text-[9px] font-bold text-[#c6d1da]">{{ fallbackInitial() }}</div>
        <div class="min-w-0 flex-1">
          <div class="truncate text-[12px] leading-[17px] text-[var(--text-title)]" :title="title">{{ title }}</div>
          <div class="truncate text-[8px] leading-[12px] text-[var(--text-secondary)]" :title="subtitle">{{ subtitle }}</div>
        </div>
      </div>
      <button
        v-if="layout.mode !== 'thumbnail'"
        class="mr-[7px] flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-sm border border-[#596b7a] bg-[#202933] text-[11px] leading-none text-[#c6d1da] hover:bg-[#2d3844]"
        @pointerdown.stop
        @click.stop="emit('collapse', node.id)"
      >{{ node.collapsed ? '+' : '−' }}</button>
    </header>

    <template v-if="layout.mode === 'full'">
      <div v-if="layout.panelKind === 'audio'" :style="panelStyle" class="relative border-b border-[var(--node-divider)] bg-[var(--node-panel)]" @pointerdown.self.stop="bodyPointerDown">
        <div @pointerdown.stop class="absolute left-[7px] top-[8px] flex h-7 items-center" style="width: calc(100% - 14px)">
          <button
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-l border border-[#3f4b58] bg-[#1f252e]"
            :class="audio.muted && 'border-[#b87741]'"
            :disabled="!audio.muteWritable"
            @click.stop="emit('mute', node.id, !audio.muted)"
          >
            <img :src="audio.muted ? '/icons/volume_muted.svg' : '/icons/volume.svg'" alt="mute" class="h-4 w-4" />
          </button>
          <div class="relative h-7 flex-1 rounded-r border border-l-0 border-[#3f4b58] bg-[#1d232a]">
            <div class="absolute inset-x-2 top-0 flex h-4 items-center gap-2" :title="t('meters.peak')">
              <div class="relative h-2 flex-1 overflow-hidden rounded-[2px] bg-[#37404b]">
                <div
                  v-if="peakDb !== null"
                  role="meter"
                  :aria-label="t('meters.peak')"
                  aria-valuemin="-60"
                  aria-valuemax="0"
                  :aria-valuenow="Math.max(-60, peakDb)"
                  :aria-valuetext="meterLabel"
                  class="absolute inset-0"
                  style="background: linear-gradient(to right, #37d892 70%, #ffd14a 90%, #ff5748)"
                  :style="{ clipPath: `inset(0 ${100 - meterPercent}% 0 0)` }"
                />
              </div>
              <span class="text-[10px] tabular-nums text-[#dfe9f5]">{{ meterLabel }}</span>
            </div>
            <input
              v-if="audio.volumeWritable"
              type="range"
              min="0"
              :max="audio.volumeMax || 1"
              step="0.01"
              :value="audio.volume ?? 1"
              :aria-label="t('canvas.volume')"
              class="absolute inset-x-2 top-[19px] h-1 cursor-pointer accent-[#9aa7b2]"
              style="width: calc(100% - 16px)"
              @input="emit('volume', node.id, Number(($event.target as HTMLInputElement).value))"
            />
          </div>
        </div>
      </div>

      <div v-if="layout.panelKind === 'recorder'" :style="panelStyle" class="flex flex-col justify-center gap-2 border-b border-[var(--node-divider)] bg-[var(--node-controls)] px-2" @pointerdown.stop>
        <div class="flex min-w-0 items-center gap-2 text-[10px] text-[var(--text-secondary)]">
          <span class="h-2 w-2 shrink-0 rounded-full" :class="recorder?.state === 'Recording' ? 'bg-[#dd4b48]' : recorder?.state === 'Unsaved' ? 'bg-[#dca44c]' : recorder?.state === 'Error' ? 'bg-[#ff7b7b]' : 'bg-[var(--node-border)]'" />
          <span class="truncate">{{ recorderStatus }}</span>
        </div>
        <div class="flex gap-1">
          <button v-if="recorder?.state !== 'Recording'" class="h-6 flex-1 rounded border border-[var(--border)] bg-[var(--button)] text-[10px] hover:bg-[var(--hover)]" :disabled="!recorder" @click.stop="recorder && emit('recorderAction', node.id, 'startRecording')">{{ t("canvas.recorder_record") }}</button>
          <button v-else class="h-6 flex-1 rounded border border-[var(--danger-border)] bg-[var(--danger)] text-[10px] hover:bg-[var(--danger-hover)]" @click.stop="recorder && emit('recorderAction', node.id, 'stopRecording')">{{ t("canvas.recorder_stop") }}</button>
          <button class="h-6 flex-1 rounded border border-[var(--border)] bg-[var(--button)] text-[10px] hover:bg-[var(--hover)]" :disabled="recorder?.state !== 'Unsaved'" @click.stop="recorder && emit('recorderAction', node.id, 'saveRecording')">{{ t("canvas.recorder_save") }}</button>
          <button class="h-6 flex-1 rounded border border-[var(--border)] bg-[var(--button)] text-[10px] hover:bg-[var(--hover)]" :disabled="recorder?.state !== 'Unsaved' && recorder?.state !== 'Error'" @click.stop="recorder && emit('recorderAction', node.id, 'discardRecording')">{{ t("canvas.recorder_discard") }}</button>
        </div>
      </div>
      <div v-else-if="layout.panelKind === 'video'" :style="panelStyle" class="flex items-center gap-1 border-b border-[var(--node-divider)] bg-[var(--node-controls)] px-2" @pointerdown.stop>
        <button class="h-6 rounded border border-[var(--border)] bg-[var(--button)] px-3 text-[10px] hover:bg-[var(--hover)]" :class="view.isCaptureNode ? 'flex-1' : 'ml-auto w-[70px]'" @click.stop="emit('videoPreview', node.id)">{{ t("video.node_preview") }}</button>
        <button v-if="view.isCaptureNode" class="h-6 flex-1 rounded border border-[var(--danger-border)] bg-[var(--danger)] px-3 text-[10px] hover:bg-[var(--danger-hover)]" @click.stop="emit('videoStop', node.id)">{{ t("video.node_stop") }}</button>
      </div>

      <div class="grid grid-cols-2 text-[10px] leading-[22px] text-[#d6e0e7]">
        <div v-for="(ports, column) in [layout.sinks, layout.sources]" :key="column">
          <div
            v-for="port in ports"
            :key="port.id"
            :style="rowStyle"
            class="group flex cursor-crosshair items-center hover:bg-[#2c3540]"
            :class="column ? 'justify-end rounded-l' : 'rounded-r'"
            @pointerdown.stop="emit('portStart', $event, node.id, port.id)"
            @pointerup.stop="emit('portEnd', $event, node.id, port.id)"
          >
            <span v-if="column" class="truncate pl-1">{{ easy ? t("port.automatic") : port.name }}</span>
            <button
              class="mx-[4px] h-[11px] w-[11px] shrink-0 rounded-full border border-[#10151b] shadow-sm"
              :style="{ background: port.color }"
              :title="easy ? t('port.automatic') : port.name"
            />
            <span v-if="!column" class="truncate pr-1">{{ easy ? t("port.automatic") : port.name }}</span>
          </div>
        </div>
      </div>
    </template>
  </article>
</template>
