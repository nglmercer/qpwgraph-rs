<script setup lang="ts">
import { iconShapes, type IconName } from "./icons"

defineProps<{ name: IconName; alt: string }>()
</script>

<template>
  <svg
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    focusable="false"
    :role="alt ? 'img' : undefined"
    :aria-label="alt || undefined"
    :aria-hidden="alt ? undefined : true"
    v-html="iconShapes(name)"
  />
</template>
