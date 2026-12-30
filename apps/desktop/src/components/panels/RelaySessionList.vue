<script setup lang="ts">
import AppButton from "@/components/ui/AppButton.vue"
import type { RelayController } from "@/composables/useRelay"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const props = defineProps<{ controller: RelayController }>()
const { relay, enabledFor, modeLabel, disconnect } = props.controller
</script>

<template>
  <section class="mt-3 rounded border border-[var(--divider)] bg-[var(--surface)]">
    <header
      class="flex h-9 items-center justify-between border-b border-[var(--divider)] px-3 text-[12px] font-semibold text-[var(--text)]"
    >
      <span>{{ app.t("relay.group_connected") }}</span>
      <span class="text-[var(--text-muted)]">{{ app.t("relay.active_count", { count: relay.sessions.length }) }}</span>
    </header>
    <div v-if="!relay.sessions.length" class="p-4 text-[11px] text-[var(--text-muted)]">{{ app.t("relay.no_peers") }}</div>
    <div
      v-for="session in relay.sessions"
      :key="session.id"
      class="flex items-center gap-3 border-b border-[#34404c] px-3 py-2 last:border-b-0"
    >
      <span
        class="h-2.5 w-2.5 rounded-full"
        :class="
          session.controlState === 'Active' || session.controlState === 'active' ? 'bg-[#63c983]' : 'bg-[#d4aa55]'
        "
      />
      <div class="min-w-0 flex-1">
        <div class="truncate text-[12px] text-[var(--text)]">
          {{ session.peerName }}
          <span class="text-[var(--text-muted)]">{{ session.peerAddress }}</span>
        </div>
        <div class="text-[10px] text-[var(--text-muted)]">
          {{ modeLabel(session.mode) }} · {{ session.transport }} · {{ session.controlState }} ·
          {{ session.trusted ? app.t("relay.trusted") : app.t("relay.pin") }}
        </div>
      </div>
      <div class="h-1.5 w-16 overflow-hidden rounded bg-[#151b22]">
        <div class="h-full bg-[#48a8d8]" :style="{ width: `${Math.round(session.level * 100)}%` }" />
      </div>
      <AppButton size="compact" :enabled="enabledFor(`disconnect:${session.id}`)" @click="disconnect(session.id)">
        {{ app.t("relay.disconnect") }}
      </AppButton>
    </div>
  </section>
</template>
