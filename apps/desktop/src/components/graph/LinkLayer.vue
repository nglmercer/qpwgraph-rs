<script setup lang="ts">
import type { UiLink } from "@/bridge/types"
import type { RenderedLink } from "@/composables/useVisibleGraph"

defineProps<{
  links: RenderedLink[]
  selectedLinkId: string | null
  zoom: number
  width: number
  height: number
  pendingPath: string
}>()
const emit = defineEmits<{ select: [event: PointerEvent, link: UiLink] }>()
</script>

<template>
  <svg
    class="absolute left-0 top-0"
    :style="{ width: `${width}px`, height: `${height}px`, pointerEvents: 'none', overflow: 'visible' }"
  >
    <path
      v-for="{ link, path } in links"
      :key="`hit-${link.id}`"
      :d="path"
      fill="none"
      stroke="transparent"
      :stroke-width="18 / zoom"
      style="pointer-events: stroke"
      @pointerdown.stop="emit('select', $event, link)"
    />
    <path
      v-for="{ link, path, stroke } in links"
      :key="link.id"
      :d="path"
      fill="none"
      :stroke="selectedLinkId === link.id ? '#62a8ff' : stroke"
      :stroke-width="selectedLinkId === link.id ? 3 : 2"
      stroke-linecap="round"
      :opacity="link.mutable ? 1 : 0.68"
    />
    <path
      v-if="pendingPath"
      :d="pendingPath"
      fill="none"
      stroke="#62a8ff"
      stroke-width="2"
      stroke-dasharray="7 5"
      stroke-linecap="round"
    />
  </svg>
</template>
