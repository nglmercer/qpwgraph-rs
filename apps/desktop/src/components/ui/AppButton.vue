<script setup lang="ts">
withDefaults(defineProps<{
  selected?: boolean
  enabled?: boolean
  compact?: boolean
}>(), { enabled: true, compact: false })

const emit = defineEmits<{ click: [] }>()
</script>

<template>
  <button
    class="flex h-[31px] items-center justify-center rounded border px-2.5 text-[12px] text-[#e7edf2] transition-colors"
    :class="[
      selected ? 'border-[#68a8d5] bg-[#2b6187]' : 'border-[#455464] bg-[#27313c] hover:bg-[#344252]',
      !enabled && 'cursor-default opacity-45 hover:bg-[#27313c]',
      compact && 'h-[24px] px-1.5 text-[10px]'
    ]"
    :disabled="!enabled"
    @click="emit('click')"
  >
    <slot />
  </button>
</template>
