<script setup lang="ts">
import { useAppStore } from "@/stores/app"

defineProps<{ title: string; entries: { id: number; description: string }[] }>()
const app = useAppStore()
</script>

<template>
  <section class="flex min-h-0 flex-col">
    <header class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]">
      <span>{{ title }}</span><span class="text-[#8798a7]">{{ entries.length }}</span>
    </header>
    <div class="min-h-0 flex-1 overflow-y-auto p-2">
      <div v-if="!entries.length" class="rounded bg-[#252e38] p-3 text-[11px] text-[#8798a7]">{{ app.t("history.empty") }}</div>
      <div v-for="entry in entries" :key="entry.id" class="mb-1 rounded border border-[#3f4c59] bg-[#252e38] px-2 py-1.5 text-[11px] text-[#d7e1e8]">{{ entry.description }}</div>
    </div>
  </section>
</template>
