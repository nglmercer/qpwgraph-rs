<script setup lang="ts">
import { computed } from "vue"

const props = withDefaults(defineProps<{
  type?: "button" | "submit" | "reset"
  variant?: "default" | "primary" | "danger"
  size?: "default" | "compact"
  disabled?: boolean
  selected?: boolean
  enabled?: boolean
  compact?: boolean
}>(), { type: "button", enabled: true, selected: undefined })

const emit = defineEmits<{ click: [event: MouseEvent] }>()
const isDisabled = computed(() => props.disabled || !props.enabled)
const isCompact = computed(() => props.size ? props.size === "compact" : props.compact)
const appearance = computed(() => props.variant ?? (props.selected ? "primary" : "default"))
</script>

<template>
  <button
    :type="type"
    :disabled="isDisabled"
    :aria-pressed="selected"
    class="flex items-center justify-center rounded border text-[#e7edf2] transition-colors"
    :class="[
      isCompact ? 'h-[24px] px-1.5 text-[10px]' : 'h-[31px] px-2.5 text-[12px]',
      appearance === 'primary' && 'border-[#68a8d5] bg-[#2b6187]',
      appearance === 'default' && 'border-[#455464] bg-[#27313c]',
      appearance === 'danger' && 'border-[#6b3f45] bg-[#39272b]',
      !isDisabled && appearance === 'default' && 'hover:bg-[#344252]',
      !isDisabled && appearance === 'danger' && 'hover:bg-[#4a3035]',
      isDisabled && 'cursor-default opacity-45'
    ]"
    @click="emit('click', $event)"
  >
    <slot />
  </button>
</template>
