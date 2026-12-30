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
    class="flex items-center justify-center rounded border text-[var(--text-button)] transition-colors"
    :class="[
      isCompact ? 'h-[24px] px-1.5 text-[10px]' : 'h-[31px] px-2.5 text-[12px]',
      appearance === 'primary' && 'border-[var(--primary-border)] bg-[var(--primary)]',
      appearance === 'default' && 'border-[var(--border)] bg-[var(--button)]',
      appearance === 'danger' && 'border-[var(--danger-border)] bg-[var(--danger)]',
      !isDisabled && appearance === 'default' && 'hover:bg-[var(--hover)]',
      !isDisabled && appearance === 'danger' && 'hover:bg-[var(--danger-hover)]',
      isDisabled && 'cursor-default opacity-45'
    ]"
    @click="emit('click', $event)"
  >
    <slot />
  </button>
</template>
