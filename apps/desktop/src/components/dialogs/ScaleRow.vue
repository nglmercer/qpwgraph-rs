<script setup lang="ts">
import { useAppStore } from "@/stores/app"

const app = useAppStore()
defineProps<{ label: string }>()
const scale = defineModel<number>({ required: true })
</script>

<template>
  <label class="block rounded px-2 py-2 hover:bg-[var(--surface-raised)]">
    <span class="flex justify-between text-[12px] text-[var(--text)]">
      <span>{{ label }}</span>
      <span class="text-[var(--text-muted)]">{{ app.numberFormat(scale, 2) }}×</span>
    </span>
    <input v-model.number="scale" type="range" min="0.8" max="1.6" step="0.05" class="mt-2 w-full accent-[var(--accent)]" />
  </label>
</template>
