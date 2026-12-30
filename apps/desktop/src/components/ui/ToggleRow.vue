<script setup lang="ts">
import { useId } from "vue"

const descriptionId = useId()
defineProps<{
  disabled?: boolean
  label: string
  description?: string
  modelValue: boolean
}>()
const emit = defineEmits<{ "update:modelValue": [boolean] }>()
</script>

<template>
  <button
    type="button"
    role="switch"
    :aria-label="label"
    :aria-checked="modelValue"
    :aria-describedby="description ? descriptionId : undefined"
    :disabled="disabled"
    class="flex min-h-[42px] w-full items-center justify-between gap-4 rounded px-2 py-1.5 text-left"
    :class="disabled ? 'opacity-45' : 'hover:bg-[#29323c]'"
    @click="emit('update:modelValue', !modelValue)"
  >
    <span class="min-w-0">
      <span class="block text-[12px] text-[#e8eef3]">{{ label }}</span>
      <span v-if="description" :id="descriptionId" class="mt-0.5 block text-[10px] leading-4 text-[#8798a7]">{{ description }}</span>
    </span>
    <span class="relative h-5 w-9 shrink-0 rounded-full border transition-colors" :class="modelValue ? 'border-[#68a8d5] bg-[#2b6187]' : 'border-[#455464] bg-[#1b222a]'">
      <span class="absolute top-[2px] h-3.5 w-3.5 rounded-full bg-[#d8e2ea] transition-all" :class="modelValue ? 'left-[19px]' : 'left-[3px]'" />
    </span>
  </button>
</template>
