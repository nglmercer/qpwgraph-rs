<script setup lang="ts">
defineProps<{
  tabs: string[]
  disabled?: boolean[]
  modelValue: number
}>()
const emit = defineEmits<{ "update:modelValue": [number] }>()
</script>

<template>
  <div class="flex h-9 items-end gap-1 border-b border-[#42505e] px-3">
    <button
      v-for="(tab, index) in tabs"
      :key="index"
      type="button"
      :disabled="disabled?.[index]"
      :aria-pressed="index === modelValue"
      class="h-8 disabled:opacity-50 rounded-t border border-b-0 px-3 text-[12px]"
      :class="index === modelValue ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7] hover:text-[#aebdca]'"
      @click="emit('update:modelValue', index)"
    >
      {{ tab }}
    </button>
  </div>
</template>
