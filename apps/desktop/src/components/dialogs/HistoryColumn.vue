<script setup lang="ts">
import { useAppStore } from "@/stores/app"

defineProps<{ title: string; entries: { id: number; description: string }[] }>()
const app = useAppStore()
</script>

<template>
  <section class="flex min-h-0 flex-col">
    <header class="flex h-9 items-center justify-between border-b border-[var(--divider)] px-3 text-[12px] font-semibold text-[var(--text)]">
      <span>{{ title }}</span><span class="text-[var(--text-muted)]">{{ entries.length }}</span>
    </header>
    <div class="min-h-0 flex-1 overflow-y-auto p-2">
      <div v-if="!entries.length" class="rounded bg-[var(--surface)] p-3 text-[11px] text-[var(--text-muted)]">{{ app.t("history.empty") }}</div>
      <div v-for="entry in entries" :key="entry.id" class="mb-1 rounded border border-[var(--border-muted)] bg-[var(--surface)] px-2 py-1.5 text-[11px] text-[var(--text-label)]">{{ entry.description }}</div>
    </div>
  </section>
</template>
