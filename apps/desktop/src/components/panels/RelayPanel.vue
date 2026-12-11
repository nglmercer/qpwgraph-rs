<script setup lang="ts">
import { ref } from "vue"
import AppButton from "@/components/ui/AppButton.vue"
import ToggleRow from "@/components/ui/ToggleRow.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()
const deviceName = ref("This machine")
const hostPin = ref("")
const hostPort = ref("48123")
const target = ref("")
const clientPin = ref("")
const trusted = ref(true)
const codec = ref(0)
const frame = ref(0)
const transport = ref(0)
</script>

<template>
  <aside class="absolute inset-y-0 right-0 z-30 flex w-1/2 min-w-[430px] flex-col border-l border-[#42505e] bg-[#202833fa] shadow-2xl shadow-black/50">
    <header class="flex h-11 shrink-0 items-center justify-between border-b border-[#42505e] bg-[#29323c] px-4">
      <div>
        <h2 class="text-[13px] font-semibold text-[#f0f4f7]">Relay</h2>
        <div class="text-[9px] text-[#8798a7]">Remote graph routing</div>
      </div>
      <button class="flex h-7 w-7 items-center justify-center rounded hover:bg-[#344252]" @click="app.toggleRelay()"><img src="/icons/close.svg" class="h-4 w-4" alt="Close" /></button>
    </header>
    <div class="flex h-11 shrink-0 items-end gap-1 border-b border-[#42505e] px-3">
      <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.relayTab === 0 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.relayTab = 0">Host</button>
      <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.relayTab === 1 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.relayTab = 1">Client</button>
    </div>
    <div class="min-h-0 flex-1 overflow-y-auto p-3">
      <div v-if="!graph.snapshot.capabilities.relay" class="mb-3 rounded border border-[#4d6070] bg-[#1d252e] p-3 text-[11px] leading-5 text-[#aebdca]">
        The current UI service does not expose relay state yet. This panel matches the Slint layout and is ready for the relay protocol slice.
      </div>
      <section class="rounded border border-[#42505e] bg-[#252e38] p-3">
        <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.relayTab === 0 ? "Host relay" : "Connect to relay" }}</h3>
        <div class="mt-3 space-y-3">
          <label class="block">
            <span class="mb-1 block text-[10px] text-[#8798a7]">Device name</span>
            <input v-model="deviceName" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3] outline-none" />
          </label>
          <template v-if="app.relayTab === 0">
            <div class="grid grid-cols-2 gap-3">
              <label><span class="mb-1 block text-[10px] text-[#8798a7]">PIN</span><input v-model="hostPin" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" /></label>
              <label><span class="mb-1 block text-[10px] text-[#8798a7]">Port</span><input v-model="hostPort" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" /></label>
            </div>
            <ToggleRow v-model="trusted" label="Auto-connect trusted peers" description="Trusted clients may reconnect without another approval." @update="trusted = $event" />
          </template>
          <template v-else>
            <div class="grid grid-cols-[1fr_150px] gap-3">
              <label><span class="mb-1 block text-[10px] text-[#8798a7]">Target endpoint</span><input v-model="target" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" placeholder="host:port" /></label>
              <label><span class="mb-1 block text-[10px] text-[#8798a7]">PIN</span><input v-model="clientPin" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" /></label>
            </div>
          </template>
          <div class="grid grid-cols-3 gap-3">
            <label><span class="mb-1 block text-[10px] text-[#8798a7]">Codec</span><select v-model="codec" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"><option :value="0">Opus</option><option :value="1">PCM</option></select></label>
            <label><span class="mb-1 block text-[10px] text-[#8798a7]">Frame</span><select v-model="frame" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"><option :value="0">10 ms</option><option :value="1">20 ms</option><option :value="2">40 ms</option></select></label>
            <label><span class="mb-1 block text-[10px] text-[#8798a7]">Transport</span><select v-model="transport" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"><option :value="0">UDP</option><option :value="1">TCP</option></select></label>
          </div>
          <div class="flex justify-end gap-2 pt-1">
            <AppButton :enabled="graph.snapshot.capabilities.relay" @click="app.open('qr')">QR</AppButton>
            <AppButton selected :enabled="graph.snapshot.capabilities.relay" @click="app.unsupported(app.relayTab === 0 ? 'Start relay host' : 'Connect relay client')">{{ app.relayTab === 0 ? "Start host" : "Connect" }}</AppButton>
          </div>
        </div>
      </section>
      <section class="mt-3 rounded border border-[#42505e] bg-[#252e38]">
        <header class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]"><span>Endpoints</span><span class="text-[#8798a7]">0 active</span></header>
        <div class="p-4 text-[11px] text-[#8798a7]">No relay rows are exposed by the service yet.</div>
      </section>
    </div>
  </aside>
</template>
