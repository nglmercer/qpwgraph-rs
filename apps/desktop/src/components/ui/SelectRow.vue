<script setup lang="ts">
defineProps<{
  label: string
  options: string[]
  modelValue: number
  description?: string
}>()
const emit = defineEmits<{ "update:modelValue": [number] }>()
</script>

<template>
  <label class="flex min-h-[42px] items-center justify-between gap-4 rounded px-2 py-1.5 hover:bg-[#29323c]">
    <span class="min-w-0">
      <span class="block text-[12px] text-[#e8eef3]">{{ label }}</span>
      <span v-if="description" class="mt-0.5 block text-[10px] leading-4 text-[#8798a7]">{{ description }}</span>
    </span>
    <select
      class="h-8 min-w-36 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"
      :value="modelValue"
      @change="emit('update:modelValue', Number(($event.target as HTMLSelectElement).value))"
    >
      <option v-for="(option, index) in options" :key="option" :value="index">{{ option }}</option>
    </select>
  </label>
</template>
