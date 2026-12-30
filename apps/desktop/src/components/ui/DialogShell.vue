<script setup lang="ts">
import { useAppStore } from "@/stores/app"

const app = useAppStore()
defineProps<{
  title: string
  width?: string
  height?: string
}>()
const emit = defineEmits<{ close: [] }>()
</script>

<template>
  <div class="absolute inset-0 z-40 flex items-center justify-center bg-[#05070a99]" @pointerdown.self="emit('close')">
    <section
      class="relative flex max-h-[calc(100%_-_48px)] max-w-[calc(100%_-_48px)] flex-col overflow-hidden rounded-lg border border-[#617080] bg-[#222a33fa] shadow-2xl shadow-black/60"
      :style="{ width: width ?? 'min(720px, calc(100% - 48px))', height: height ?? 'min(520px, calc(100% - 48px))' }"
      @pointerdown.stop
    >
      <header class="flex h-11 shrink-0 items-center justify-between border-b border-[#42505e] bg-[#29323c] px-4">
        <h2 class="text-[13px] font-semibold text-[#f0f4f7]">{{ title }}</h2>
        <button class="flex h-7 w-7 items-center justify-center rounded hover:bg-[#344252]" :aria-label="app.t('app.close')" @click="emit('close')">
          <img src="/icons/close.svg" alt="" class="h-4 w-4" />
        </button>
      </header>
      <div class="min-h-0 flex-1">
        <slot />
      </div>
      <footer v-if="$slots.footer" class="flex h-12 shrink-0 items-center justify-end gap-2 border-t border-[#42505e] bg-[#202833] px-3">
        <slot name="footer" />
      </footer>
    </section>
  </div>
</template>
