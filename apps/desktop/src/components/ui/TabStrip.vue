<script setup lang="ts">
defineProps<{
  tabs: string[]
  disabled?: boolean[]
  modelValue: number
}>()
const emit = defineEmits<{ "update:modelValue": [number] }>()
</script>

<template>
  <div class="flex h-9 items-end gap-1 border-b border-[var(--divider)] px-3">
    <button
      v-for="(tab, index) in tabs"
      :key="index"
      type="button"
      :disabled="disabled?.[index]"
      :aria-pressed="index === modelValue"
      class="h-8 disabled:opacity-50 rounded-t border border-b-0 px-3 text-[12px]"
      :class="index === modelValue ? 'border-[var(--border-strong)] bg-[var(--surface-raised)] text-[var(--text-title)]' : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'"
      @click="emit('update:modelValue', index)"
    >
      {{ tab }}
    </button>
  </div>
</template>
