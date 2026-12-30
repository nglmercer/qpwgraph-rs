<script setup lang="ts">
import { computed } from "vue"
import { useGraphStore } from "@/stores/graph"
import AppButton from "@/components/ui/AppButton.vue"
import type { RelayController } from "@/composables/useRelay"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const props = defineProps<{ controller: RelayController }>()
const { relay, canUseRelay, modeLabel, enabledFor, cancelConnect, respondToEnrollment } = props.controller
const graph = useGraphStore()
const directionSwitching = computed(() => relay.value.directionSwitch)
</script>

<template>
  <div
    v-if="!canUseRelay"
    class="mb-3 rounded border border-[#4d6070] bg-[var(--surface-dark)] p-3 text-[11px] leading-5 text-[var(--text-secondary)]"
  >
    {{ graph.connected ? app.t("relay.unavailable") : app.t("status.backend_unavailable") }}
  </div>
  <div
    v-if="directionSwitching"
    class="mb-3 rounded border border-[#526b85] bg-[#1e2d3a] p-3 text-[11px] leading-5 text-[#b8d4ea]"
  >
    {{
      app.t("relay.direction_switch_progress", {
        from: modeLabel(directionSwitching.from),
        target: modeLabel(directionSwitching.target),
        generation: directionSwitching.generation,
        resolved: directionSwitching.resolvedSessions.length,
        pending: directionSwitching.pendingSessions.length,
      })
    }}
  </div>
  <div
    v-if="relay.connecting"
    class="mb-3 flex items-center justify-between gap-3 rounded border border-[#526b85] bg-[#1e2d3a] p-3 text-[11px] text-[#b8d4ea]"
  >
    <span>
      {{
        app.t("relay.connecting_target", {
          target: relay.connecting.target,
          session: relay.connecting.session,
          auth: relay.connecting.trusted ? app.t("relay.trusted") : app.t("relay.pin"),
        })
      }}
    </span>
    <AppButton size="compact" :enabled="enabledFor('connect')" @click="cancelConnect">{{ app.t("app.cancel") }}</AppButton>
  </div>
  <div
    v-else-if="relay.reconnectPending"
    class="mb-3 flex items-center justify-between gap-3 rounded border border-[#8b7440] bg-[#342c1c] p-3 text-[11px] text-[#d9c28b]"
  >
    <span>
      {{
        app.t("relay.reconnecting_target", {
          name: relay.reconnectPending.peerName,
          seconds: Math.ceil(relay.reconnectPending.retryInMs / 1000),
        })
      }}
    </span>
    <AppButton size="compact" :enabled="enabledFor('connect')" @click="cancelConnect">{{ app.t("app.cancel") }}</AppButton>
  </div>
  <div v-if="relay.pendingEnrollment" class="mb-3 rounded border border-[#8b7440] bg-[#342c1c] p-3">
    <div class="text-[12px] font-semibold text-[#f2dc9e]">{{ app.t("relay.pairing_title") }}</div>
    <div class="mt-1 text-[11px] leading-4 text-[#d9c28b]">
      {{ relay.pendingEnrollment.peerName }} · {{ relay.pendingEnrollment.peerAddress }}
    </div>
    <div class="mt-3 flex justify-end gap-2">
      <AppButton size="compact" :enabled="enabledFor('enrollment')" @click="respondToEnrollment(false)">
        {{ app.t("relay.enrollment_decline") }}
      </AppButton>
      <AppButton size="compact" selected :enabled="enabledFor('enrollment')" @click="respondToEnrollment(true)">
        {{ app.t("relay.enrollment_accept") }}
      </AppButton>
    </div>
  </div>
</template>
