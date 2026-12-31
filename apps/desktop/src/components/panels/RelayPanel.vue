<script setup lang="ts">
import { computed, ref } from "vue"
import { RELAY_DEFAULT_PORT } from "@/bridge/relay"
import TabStrip from "@/components/ui/TabStrip.vue"
import { useRelay } from "@/composables/useRelay"
import { useAppStore } from "@/stores/app"
import RelayAdvancedTab from "./RelayAdvancedTab.vue"
import RelayEmitterTab from "./RelayEmitterTab.vue"
import RelayPeerList from "./RelayPeerList.vue"
import RelayReceiverTab from "./RelayReceiverTab.vue"
import RelaySessionList from "./RelaySessionList.vue"
import RelayStatusBanners from "./RelayStatusBanners.vue"

const app = useAppStore()
const controller = useRelay()
const { relay, draft } = controller
const tab = ref(0)
const tabs = computed(() => [app.t("relay.mode_emitter"), app.t("relay.mode_receiver"), app.t("relay.tab_advanced")])
const summary = computed(() => {
  if (relay.value.hostActive) {
    return app.t("relay.hosting_at", {
      address: relay.value.hostAddress ?? "0.0.0.0",
      port: relay.value.hostPort ?? RELAY_DEFAULT_PORT,
    })
  }
  const count = relay.value.sessions.length
  return count ? app.t("relay.active_sessions", { count }) : app.t("relay.remote_routing")
})

function fillTarget(address: string) {
  draft.target = address
  tab.value = 0
}
</script>

<template>
  <aside
    style="min-width: min(430px, 100%)"
    class="absolute inset-y-0 right-0 z-30 flex w-[50%] flex-col border-l border-[var(--divider)] bg-[#202833fa] shadow-2xl shadow-black/50"
  >
    <header class="flex min-h-11 py-2 shrink-0 items-center justify-between border-b border-[var(--divider)] bg-[var(--surface-raised)] px-4">
      <div>
        <h2 class="m-0 text-[13px] font-semibold text-[var(--text-title)]">{{ app.t("relay.title") }}</h2>
        <div class="text-[9px] text-[var(--text-muted)]">
          {{ summary }}
        </div>
      </div>
      <button class="flex h-7 w-7 items-center justify-center rounded hover:bg-[var(--hover)]" @click="app.toggleRelay()">
        <img src="/icons/close.svg" class="h-4 w-4" :alt="app.t('relay.close_panel')" />
      </button>
    </header>
    <TabStrip v-model="tab" class="shrink-0 overflow-x-auto" :tabs="tabs" />
    <div class="min-h-0 flex-1 overflow-y-auto p-3">
      <RelayStatusBanners :controller="controller" />
      <RelayEmitterTab v-if="tab === 0" :controller="controller" />
      <RelayReceiverTab v-else-if="tab === 1" :controller="controller" />
      <RelayAdvancedTab v-else :controller="controller" />
      <RelaySessionList :controller="controller" />
      <RelayPeerList :controller="controller" @select="fillTarget" />
    </div>
  </aside>
</template>
