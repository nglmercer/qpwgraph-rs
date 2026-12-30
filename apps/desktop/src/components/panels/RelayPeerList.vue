<script setup lang="ts">
import AppButton from "@/components/ui/AppButton.vue"
import type { RelayController } from "@/composables/useRelay"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const props = defineProps<{ controller: RelayController }>()
const { relay, enabledFor, forget } = props.controller
const emit = defineEmits<{ select: [address: string] }>()
</script>

<template>
  <section class="mt-3 rounded border border-[#42505e] bg-[#252e38]">
    <header
      class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]"
    >
      <span>{{ app.t("relay.group_available") }}</span>
      <span class="text-[#8798a7]">{{ app.numberFormat(relay.peers.length, 0) }}</span>
    </header>
    <div v-if="!relay.peers.length" class="p-4 text-[11px] text-[#8798a7]">{{ app.t("relay.no_peers") }}</div>
    <button
      v-for="peer in relay.peers"
      :key="`${peer.id}-${peer.address}`"
      class="flex w-full items-center gap-3 border-b border-[#34404c] px-3 py-2 text-left last:border-b-0 hover:bg-[#2b3540]"
      @click="emit('select', peer.address)"
    >
      <div class="min-w-0 flex-1">
        <div class="truncate text-[12px] text-[#e8eef3]">
          {{ peer.name }}
          <span class="text-[#8798a7]">{{ peer.address }}</span>
        </div>
        <div class="text-[10px] text-[#8798a7]">
          {{ peer.kind }} · {{ peer.trusted ? app.t("relay.trusted") : app.t("relay.state_unavailable") }} ·
          {{ peer.connected ? app.t("relay.direction_connected") : app.t("relay.state_available") }}
        </div>
      </div>
    </button>
  </section>

  <section class="mt-3 rounded border border-[#42505e] bg-[#252e38]">
    <header
      class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]"
    >
      <span>{{ app.t("relay.trusted") }}</span>
      <span class="text-[#8798a7]">{{ app.numberFormat(relay.trustedPeers.length, 0) }}</span>
    </header>
    <div v-if="!relay.trustedPeers.length" class="p-4 text-[11px] text-[#8798a7]">{{ app.t("relay.no_peers") }}</div>
    <div
      v-for="peer in relay.trustedPeers"
      :key="peer.peerId"
      class="flex items-center gap-3 border-b border-[#34404c] px-3 py-2 last:border-b-0"
    >
      <div class="min-w-0 flex-1">
        <div class="truncate text-[12px] text-[#e8eef3]">{{ peer.name || peer.peerId }}</div>
        <div class="truncate text-[10px] text-[#8798a7]">{{ peer.address || peer.peerId }}</div>
      </div>
      <AppButton compact :enabled="enabledFor(`forget:${peer.peerId}`)" @click="forget(peer.peerId)">
        {{ app.t("relay.forget") }}
      </AppButton>
    </div>
  </section>
</template>
