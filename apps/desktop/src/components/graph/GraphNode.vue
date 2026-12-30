<script setup lang="ts">
import { computed } from "vue"
import type { UiNode, UiPort } from "@/bridge/types"
import { NODE_WIDTH, nodeAccent, nodeHeight, splitPorts, hasAudioPanel, isRecorder, hasVideoPanel } from "./graphGeometry"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const props = defineProps<{
  node: UiNode
  position: { x: number; y: number }
  selected: boolean
  compact: boolean
}>()

const emit = defineEmits<{
  dragStart: [event: PointerEvent, node: UiNode]
  select: [event: PointerEvent, node: UiNode]
  portStart: [event: PointerEvent, port: UiPort]
  portEnd: [event: PointerEvent, port: UiPort]
  volume: [node: string, value: number]
  mute: [node: string, muted: boolean]
  collapse: [node: UiNode]
  openAppearance: [node: UiNode]
  nodeConnectStart: [event: PointerEvent, node: UiNode]
  nodeConnectEnd: [event: PointerEvent, node: UiNode]
  recorderAction: [action: "removeRecorder" | "startRecording" | "stopRecording" | "discardRecording" | "saveRecording", recorder: string]
  videoPreview: [node: UiNode]
  videoStop: [node: UiNode]
}>()

const app = useAppStore()
const graph = useGraphStore()
const parts = computed(() => splitPorts(props.node))
const height = computed(() => nodeHeight(props.node, props.compact, app.isCollapsed(props.node.id)))
const accent = computed(() => app.customNodeColors.get(props.node.id) || nodeAccent(props.node))
const title = computed(() => app.customNodeNames.get(props.node.id) || props.node.name)
const subtitle = computed(() => props.node.applicationName || props.node.processBinary || props.node.nodeType)
const controlsVisible = computed(() => !props.compact && !app.isCollapsed(props.node.id))
const recorder = computed(() => graph.recorderForNode(props.node.id))
const videoFilter = computed(() => graph.videoFilterForNode(props.node.id))
const audio = computed(() => props.node.audio ?? {
  volume: null,
  muted: null,
  volumeReadable: false,
  volumeWritable: false,
  muteReadable: false,
  muteWritable: false,
  volumeMax: 1,
})
const isCaptureNode = computed(() => graph.snapshot.screenCast.nodeId === props.node.id)

function fallbackInitial() {
  return (props.node.applicationName || props.node.name).trim().charAt(0).toUpperCase() || "?"
}

function bodyPointerDown(event: PointerEvent) {
  if (app.connectMode === "easy" && event.button === 0) emit("nodeConnectStart", event, props.node)
  else emit("select", event, props.node)
}

function rowPointerDown(event: PointerEvent, port: UiPort) {
  if (app.connectMode === "easy") emit("portStart", event, port)
  else bodyPointerDown(event)
}

function rowPointerUp(event: PointerEvent, port: UiPort) {
  if (app.connectMode === "easy") emit("portEnd", event, port)
  else emit("nodeConnectEnd", event, props.node)
}

const meterSegments = computed(() => {
  const level = audio.value.meterPeak ?? audio.value.meterRms ?? audio.value.volume ?? 0
  return Array.from({ length: 31 }, (_, index) => {
    const active = audio.value.muted ? false : index / 31 < Math.min(1, level)
    const tone = index < 22 ? (active ? "#39a6e0" : "#183443") : index < 28 ? (active ? "#dca44c" : "#46371f") : active ? "#dd4b48" : "#452423"
    return tone
  })
})
</script>

<template>
  <article
    :data-graph-node="node.id"
    class="pointer-events-auto absolute left-0 top-0 select-none rounded-[7px] border shadow-lg shadow-black/20"
    :class="selected ? 'border-[#62a8ff] bg-[#293d58]' : 'border-[#536273] bg-[#242a31]'"
    :style="{ transform: `translate(${position.x}px, ${position.y}px)`, width: `${NODE_WIDTH}px`, height: `${height}px` }"
    @pointerdown.stop="bodyPointerDown"
    @pointerup.stop="emit('nodeConnectEnd', $event, node)"
    @dblclick.stop="emit('openAppearance', node)"
  >
    <header
      class="relative flex h-10 cursor-move items-center overflow-hidden rounded-t-md border-b border-[#1b2229] bg-[#354456]"
      @pointerdown.stop="emit('dragStart', $event, node)"
    >
      <div class="h-full w-1 shrink-0" :style="{ background: accent }" />
      <div class="ml-[5px] flex min-w-0 flex-1 items-center gap-[5px]">
        <img v-if="node.iconDataUrl" :src="node.iconDataUrl" class="h-5 w-5 shrink-0 object-contain" :alt="subtitle" />
        <div v-else class="flex h-5 w-5 shrink-0 items-center justify-center rounded-sm bg-black/20 text-[9px] font-bold text-[#c6d1da]">{{ fallbackInitial() }}</div>
        <div class="min-w-0 flex-1">
          <div class="truncate text-[12px] leading-[17px] text-[#f0f4f7]" :title="title">{{ title }}</div>
          <div class="truncate text-[8px] leading-[12px] text-[#aebdca]" :title="subtitle">{{ subtitle }}</div>
        </div>
      </div>
      <button
        v-if="!compact"
        class="mr-[7px] flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-sm border border-[#596b7a] bg-[#202933] text-[11px] leading-none text-[#c6d1da] hover:bg-[#2d3844]"
        @pointerdown.stop
        @click.stop="emit('collapse', node)"
      >{{ app.isCollapsed(node.id) ? '+' : '−' }}</button>
    </header>

    <template v-if="controlsVisible">
      <div v-if="hasAudioPanel(node) && !isRecorder(node)" class="relative h-[45px] border-b border-[#1b2229] bg-[#222a32]" @pointerdown.self.stop="bodyPointerDown">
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
            <div class="absolute bottom-[7px] left-2 right-2 top-[7px] flex items-end gap-[1px]">
              <div v-for="(color, index) in meterSegments" :key="index" class="w-[3px] rounded-[1px]" :style="{ background: color, height: `${34 + (index % 5) * 10}%` }" />
            </div>
            <input
              v-if="audio.volumeWritable"
              type="range"
              min="0"
              :max="audio.volumeMax || 1"
              step="0.01"
              :value="audio.volume ?? 1"
              class="absolute inset-x-2 top-[10px] h-1 cursor-pointer appearance-none bg-transparent accent-[#9aa7b2] opacity-90"
              @input="emit('volume', node.id, Number(($event.target as HTMLInputElement).value))"
            />
          </div>
        </div>
      </div>

      <div v-if="isRecorder(node)" class="flex h-[68px] flex-col justify-center gap-2 border-b border-[#1b2229] bg-[#242c34] px-2" @pointerdown.stop>
        <div class="flex min-w-0 items-center gap-2 text-[10px] text-[#aebdca]">
          <span class="h-2 w-2 shrink-0 rounded-full" :class="recorder?.state === 'Recording' ? 'bg-[#dd4b48]' : recorder?.state === 'Unsaved' ? 'bg-[#dca44c]' : recorder?.state === 'Error' ? 'bg-[#ff7b7b]' : 'bg-[#536273]'" />
          <span class="truncate">{{ recorder ? `${recorder.state} · ${(recorder.elapsedFrames / Math.max(1, recorder.sampleRate)).toFixed(1)}s · ${recorder.channels}ch` : app.t('canvas.recorder_unavailable') }}</span>
        </div>
        <div class="flex gap-1">
          <button v-if="recorder?.state !== 'Recording'" class="h-6 flex-1 rounded border border-[#455464] bg-[#27313c] text-[10px] hover:bg-[#344252]" :disabled="!recorder" @click.stop="recorder && emit('recorderAction', 'startRecording', recorder.id)">{{ app.t("canvas.recorder_record") }}</button>
          <button v-else class="h-6 flex-1 rounded border border-[#6b3f45] bg-[#39272b] text-[10px] hover:bg-[#4a3035]" @click.stop="recorder && emit('recorderAction', 'stopRecording', recorder.id)">{{ app.t("canvas.recorder_stop") }}</button>
          <button class="h-6 flex-1 rounded border border-[#455464] bg-[#27313c] text-[10px] hover:bg-[#344252]" :disabled="recorder?.state !== 'Unsaved'" @click.stop="recorder && emit('recorderAction', 'saveRecording', recorder.id)">{{ app.t("canvas.recorder_save") }}</button>
          <button class="h-6 flex-1 rounded border border-[#455464] bg-[#27313c] text-[10px] hover:bg-[#344252]" :disabled="recorder?.state !== 'Unsaved' && recorder?.state !== 'Error'" @click.stop="recorder && emit('recorderAction', 'discardRecording', recorder.id)">{{ app.t("canvas.recorder_discard") }}</button>
        </div>
      </div>
      <div v-else-if="!hasAudioPanel(node) && hasVideoPanel(node)" class="flex h-[38px] items-center gap-1 border-b border-[#1b2229] bg-[#242c34] px-2" @pointerdown.stop>
        <button class="h-6 rounded border border-[#455464] bg-[#27313c] px-3 text-[10px] hover:bg-[#344252]" :class="isCaptureNode ? 'flex-1' : 'ml-auto w-[70px]'" @click.stop="emit('videoPreview', node)">{{ app.t("video.node_preview") }}</button>
        <button v-if="isCaptureNode" class="h-6 flex-1 rounded border border-[#6b3f45] bg-[#39272b] px-3 text-[10px] hover:bg-[#4a3035]" @click.stop="emit('videoStop', node)">{{ app.t("video.node_stop") }}</button>
      </div>

      <div class="grid grid-cols-2 text-[10px] leading-[22px] text-[#d6e0e7]" :style="{ height: `${height - 42 - (hasAudioPanel(node) ? 45 : isRecorder(node) ? 68 : hasVideoPanel(node) ? 38 : 0)}px` }">
        <div>
          <div v-for="port in parts.sinks" :key="port.id" @pointerdown.stop="rowPointerDown($event, port)" @pointerup.stop="rowPointerUp($event, port)" class="group flex h-[25px] items-center rounded-r hover:bg-[#2c3540]">
            <button
              class="mx-[4px] h-[11px] w-[11px] shrink-0 rounded-full border border-[#10151b] shadow-sm"
              :style="{ background: port.color }"
              :title="port.name"
              @pointerdown.stop="emit('portStart', $event, port)"
              @pointerup.stop="emit('portEnd', $event, port)"
            />
            <span class="truncate pr-1">{{ port.name }}</span>
          </div>
        </div>
        <div>
          <div v-for="port in parts.sources" :key="port.id" @pointerdown.stop="rowPointerDown($event, port)" @pointerup.stop="rowPointerUp($event, port)" class="group flex h-[25px] items-center justify-end rounded-l hover:bg-[#2c3540]">
            <span class="truncate pl-1">{{ port.name }}</span>
            <button
              class="mx-[4px] h-[11px] w-[11px] shrink-0 rounded-full border border-[#10151b] shadow-sm"
              :style="{ background: port.color }"
              :title="port.name"
              @pointerdown.stop="emit('portStart', $event, port)"
              @pointerup.stop="emit('portEnd', $event, port)"
            />
          </div>
        </div>
      </div>
    </template>
  </article>
</template>
