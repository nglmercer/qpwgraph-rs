<script setup lang="ts">
import AppIcon from "@/components/ui/AppIcon.vue"
import type { IconName } from "@/components/ui/icons"

withDefaults(defineProps<{
  label: string
  icon: IconName
  active?: boolean
  disabled?: boolean
}>(), { active: undefined })
</script>

<template>
  <button
    type="button"
    :disabled="disabled"
    :aria-label="label"
    :aria-pressed="active"
    class="flex h-[42px] w-[42px] items-center justify-center rounded border border-transparent transition-colors"
    :class="[
      active ? 'bg-[#245777]' : !disabled && 'hover:bg-[#2d3844]',
      disabled && 'opacity-40'
    ]"
  >
    <AppIcon :name="icon" alt="" class="h-[22px] w-[22px]" />
  </button>
</template>
