<script setup lang="ts">
import type { UiNode, UiPort } from "@/bridge/types"

const props = defineProps<{
  node: UiNode
  selected: boolean
}>()

const emit = defineEmits<{
  dragStart: [event: PointerEvent, node: UiNode]
  select: [event: PointerEvent, node: UiNode]
  portStart: [event: PointerEvent, port: UiPort]
  portEnd: [event: PointerEvent, port: UiPort]
  volume: [node: string, value: number]
  mute: [node: string, muted: boolean]
}>()

function sinks() {
  return props.node.ports.filter((port) => port.direction === "Sink")
}

function sources() {
  return props.node.ports.filter((port) => port.direction === "Source")
}

function portDot(port: UiPort) {
  return { backgroundColor: port.color }
}
</script>

<template>
  <article
    class="absolute w-[232px] overflow-hidden rounded-xl border shadow-xl shadow-black/30"
    :class="selected ? 'border-sky-400 bg-slate-800' : 'border-slate-700 bg-slate-900/95'"
    :style="{ transform: `translate(${node.x}px, ${node.y}px)` }"
    @pointerdown.stop="emit('select', $event, node)"
  >
    <header
      class="flex h-11 cursor-grab items-center justify-between gap-2 border-b border-slate-700 bg-slate-800/90 px-3 active:cursor-grabbing"
      @pointerdown.stop="emit('dragStart', $event, node)"
    >
      <div class="min-w-0">
        <div class="truncate text-sm font-semibold text-slate-100">{{ node.name }}</div>
        <div class="text-[10px] uppercase tracking-wide text-slate-500">{{ node.nodeType }}</div>
      </div>
      <button
        v-if="node.audio.muteWritable"
        class="rounded-md px-2 py-1 text-xs font-bold"
        :class="node.audio.muted ? 'bg-red-500/20 text-red-300' : 'bg-slate-700 text-slate-300'"
        @pointerdown.stop
        @click.stop="emit('mute', node.id, !node.audio.muted)"
      >
        M
      </button>
    </header>

    <div v-if="node.audio.volumeWritable" class="border-b border-slate-800 px-3 py-2" @pointerdown.stop>
      <input
        class="h-1.5 w-full accent-sky-400"
        type="range"
        min="0"
        max="1.5"
        step="0.01"
        :value="node.audio.volume ?? 1"
        @input="emit('volume', node.id, Number(($event.target as HTMLInputElement).value))"
      />
    </div>

    <div class="grid grid-cols-2 gap-2 px-1 py-2 text-xs">
      <div class="flex flex-col gap-1">
        <div
          v-for="port in sinks()"
          :key="port.id"
          class="flex h-6 items-center gap-1.5 rounded px-1 text-slate-300 hover:bg-slate-800"
        >
          <button
            class="h-3 w-3 rounded-full border border-white/30"
            :style="portDot(port)"
            @pointerdown.stop="emit('portStart', $event, port)"
            @pointerup.stop="emit('portEnd', $event, port)"
          />
          <span class="truncate">{{ port.name }}</span>
        </div>
      </div>
      <div class="flex flex-col gap-1">
        <div
          v-for="port in sources()"
          :key="port.id"
          class="flex h-6 items-center justify-end gap-1.5 rounded px-1 text-slate-300 hover:bg-slate-800"
        >
          <span class="truncate">{{ port.name }}</span>
          <button
            class="h-3 w-3 rounded-full border border-white/30"
            :style="portDot(port)"
            @pointerdown.stop="emit('portStart', $event, port)"
            @pointerup.stop="emit('portEnd', $event, port)"
          />
        </div>
      </div>
    </div>
  </article>
</template>
