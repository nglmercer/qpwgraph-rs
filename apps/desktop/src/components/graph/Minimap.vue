<script setup lang="ts">
import { toRef } from "vue"
import { useMinimap } from "@/composables/useMinimap"
import type { NodeView } from "@/composables/useVisibleGraph"
import type { Point, Rect } from "./graphGeometry"

const props = defineProps<{ views: Map<string, NodeView>; bounds: Rect; disabled: boolean }>()
const emit = defineEmits<{ navigate: [point: Point] }>()
const { map, position } = useMinimap(toRef(props, "views"), toRef(props, "bounds"))

function start(event: PointerEvent) {
  if (props.disabled || event.button !== 0) return
  const element = event.currentTarget as HTMLElement
  element.setPointerCapture(event.pointerId)
  emit("navigate", position(event))
}

function move(event: PointerEvent) {
  const element = event.currentTarget as HTMLElement
  if (!props.disabled && element.hasPointerCapture(event.pointerId)) emit("navigate", position(event))
}
</script>

<template>
  <div
    class="absolute bottom-[22px] right-[22px] h-[140px] w-[190px] overflow-hidden rounded-[5px] border border-[#3c4956] bg-[#12171deb]"
    @pointerdown.stop="start"
    @pointermove="move"
  >
    <div v-for="node in map.nodes" :key="node.id" class="absolute rounded-[1px]" :style="node.style" />
    <div class="absolute border border-[#8fc3ff] bg-[#62a8ff1a]" :style="map.viewport" />
  </div>
</template>
