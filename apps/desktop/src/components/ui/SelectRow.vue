<script setup lang="ts" generic="T extends string">
defineProps<{
  label: string
  options: { label: string; value: T }[]
  description?: string
}>()
const value = defineModel<T>({ required: true })
</script>

<template>
  <label class="flex min-h-[42px] items-center justify-between gap-4 rounded px-2 py-1.5 hover:bg-[var(--surface-raised)]">
    <span class="min-w-0">
      <span class="block text-[12px] text-[var(--text)]">{{ label }}</span>
      <span v-if="description" class="mt-0.5 block text-[10px] leading-4 text-[var(--text-muted)]">{{ description }}</span>
    </span>
    <select
      class="h-8 min-w-36 rounded border border-[var(--border)] bg-[var(--field)] px-2 text-[12px] text-[var(--text)]"
      v-model="value"
    >
      <option v-for="option in options" :key="option.value" :value="option.value">{{ option.label }}</option>
    </select>
  </label>
</template>
