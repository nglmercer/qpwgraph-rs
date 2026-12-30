<script setup lang="ts">
import { computed, ref, watch } from "vue"
import AppButton from "@/components/ui/AppButton.vue"
import ToggleRow from "@/components/ui/ToggleRow.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()
const relay = computed(() => graph.snapshot.relay)
const deviceName = ref(relay.value.deviceName || "qpwgraph-rs")
const hostPin = ref(relay.value.hostPin || "")
const hostPort = ref(String(relay.value.hostPort ?? 48123))
const validHostPort = computed(() => /^\d+$/.test(hostPort.value.trim()) && Number(hostPort.value) <= 65535)
const target = ref(relay.value.clientTarget || "")
const clientPin = ref("")
const autoConnectTrusted = ref(relay.value.autoConnectTrusted)
const codec = ref(relay.value.codec || "opus")
const frameMs = ref(String(relay.value.frameMs || 10))
const transport = ref(relay.value.transport || "auto")
const busy = ref(false)
const error = ref("")

watch(() => relay.value.hostPin, (value) => {
  if (value && value !== hostPin.value) hostPin.value = value
})
watch(() => relay.value.clientTarget, (value) => {
  if (value && !target.value) target.value = value
})

const activeCount = computed(() => relay.value.sessions.length)
const canUseRelay = computed(() => graph.snapshot.capabilities.relay && relay.value.available)
const directionSwitching = computed(() => relay.value.directionSwitch)
const connectPending = computed(() => Boolean(relay.value.connecting || relay.value.reconnectPending))
const inputMeter = computed(() => Math.round(Math.max(0, Math.min(1, relay.value.playback.inputRms)) * 100))
const outputMeter = computed(() => Math.round(Math.max(0, Math.min(1, relay.value.playback.outputRms)) * 100))

function playbackStateLabel(state: string) {
  const key = state.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`)
  return app.t(`relay.playback_state.${key}`)
}

function endpointName(endpoint: { id: string; name: string }) {
  if (endpoint.id === "default-input") return app.t("relay.default_input")
  if (endpoint.id === "default-output") return app.t("relay.default_output")
  return endpoint.name
}

function relayModeLabel(mode: string | null | undefined) {
  if (mode === "emitter") return app.t("relay.mode_emitter")
  if (mode === "receiver") return app.t("relay.mode_receiver")
  return mode ?? app.t("relay.session_negotiating")
}

async function run(action: () => Promise<void>) {
  busy.value = true
  error.value = ""
  try {
    await action()
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause)
    graph.status = error.value
  } finally {
    busy.value = false
  }
}

function selectValue(event: Event) {
  return (event.target as HTMLSelectElement).value
}

function numberValue(event: Event) {
  return (event.target as HTMLInputElement).valueAsNumber
}

function startHost() {
  if (!validHostPort.value) return
  void run(() => graph.startRelayHost({
    deviceName: deviceName.value,
    pin: hostPin.value,
    port: Number(hostPort.value),
    codec: codec.value,
    frameMs: Number(frameMs.value) || 10,
    transport: transport.value,
    autoConnectTrusted: autoConnectTrusted.value,
  }))
}

function connect() {
  if (relay.value.connecting || relay.value.reconnectPending) {
    void run(() => graph.cancelRelayConnect())
  } else {
    void run(() => graph.connectRelay(target.value, clientPin.value, "emitter"))
  }
}

function fillTarget(address: string) {
  app.relayTab = 0
  target.value = address
}

function updateSendSource(event: Event) {
  void run(() => graph.setRelaySendSource(selectValue(event)))
}

function updateReceiveSink(event: Event) {
  void run(() => graph.setRelayReceiveSink(selectValue(event)))
}

function updatePlaybackGain(event: Event) {
  void run(() => graph.setRelayPlaybackGain(numberValue(event)))
}
</script>

<template>
  <aside class="absolute inset-y-0 right-0 z-30 flex w-[50%] min-w-[430px] flex-col border-l border-[#42505e] bg-[#202833fa] shadow-2xl shadow-black/50">
    <header class="flex h-11 shrink-0 items-center justify-between border-b border-[#42505e] bg-[#29323c] px-4">
      <div>
        <h2 class="text-[13px] font-semibold text-[#f0f4f7]">{{ app.t("relay.title") }}</h2>
        <div class="text-[9px] text-[#8798a7]">
          {{ relay.hostActive ? app.t("relay.hosting_at", { address: relay.hostAddress ?? "0.0.0.0", port: relay.hostPort ?? 48123 }) : activeCount ? app.t("relay.active_sessions", { count: activeCount }) : app.t("relay.remote_routing") }}
        </div>
      </div>
      <button class="flex h-7 w-7 items-center justify-center rounded hover:bg-[#344252]" @click="app.toggleRelay()"><img src="/icons/close.svg" class="h-4 w-4" :alt="app.t('relay.close_panel')" /></button>
    </header>

    <div class="flex h-11 shrink-0 items-end gap-1 border-b border-[#42505e] px-3">
      <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.relayTab === 0 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.relayTab = 0">{{ app.t("relay.mode_emitter") }}</button>
      <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.relayTab === 1 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.relayTab = 1">{{ app.t("relay.mode_receiver") }}</button>
      <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.relayTab === 2 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.relayTab = 2">{{ app.t("relay.tab_advanced") }}</button>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto p-3">
      <div v-if="!canUseRelay" class="mb-3 rounded border border-[#4d6070] bg-[#1d252e] p-3 text-[11px] leading-5 text-[#aebdca]">
        {{ app.t("relay.unavailable") }}
      </div>
      <div v-if="error" class="mb-3 rounded border border-[#83504f] bg-[#392426] p-2.5 text-[11px] text-[#f0b8b5]">{{ error }}</div>
      <div v-if="directionSwitching" class="mb-3 rounded border border-[#526b85] bg-[#1e2d3a] p-3 text-[11px] leading-5 text-[#b8d4ea]">
        {{ app.t("relay.direction_switch_progress", { from: relayModeLabel(directionSwitching.from), target: relayModeLabel(directionSwitching.target), generation: directionSwitching.generation, resolved: directionSwitching.resolvedSessions.length, pending: directionSwitching.pendingSessions.length }) }}
      </div>
      <div v-if="relay.connecting" class="mb-3 flex items-center justify-between gap-3 rounded border border-[#526b85] bg-[#1e2d3a] p-3 text-[11px] text-[#b8d4ea]">
        <span>{{ app.t("relay.connecting_target", { target: relay.connecting.target, session: relay.connecting.session, auth: relay.connecting.trusted ? app.t("relay.trusted") : "PIN" }) }}</span>
        <AppButton compact :enabled="!busy" @click="run(() => graph.cancelRelayConnect())">{{ app.t("app.cancel") }}</AppButton>
      </div>
      <div v-else-if="relay.reconnectPending" class="mb-3 flex items-center justify-between gap-3 rounded border border-[#8b7440] bg-[#342c1c] p-3 text-[11px] text-[#d9c28b]">
        <span>{{ app.t("relay.reconnecting_target", { name: relay.reconnectPending.peerName, seconds: Math.ceil(relay.reconnectPending.retryInMs / 1000) }) }}</span>
        <AppButton compact :enabled="!busy" @click="run(() => graph.cancelRelayConnect())">{{ app.t("app.cancel") }}</AppButton>
      </div>
      <div v-if="relay.pendingEnrollment" class="mb-3 rounded border border-[#8b7440] bg-[#342c1c] p-3">
        <div class="text-[12px] font-semibold text-[#f2dc9e]">{{ app.t("relay.pairing_title") }}</div>
        <div class="mt-1 text-[11px] leading-4 text-[#d9c28b]">{{ relay.pendingEnrollment.peerName }} · {{ relay.pendingEnrollment.peerAddress }}</div>
        <div class="mt-3 flex justify-end gap-2">
          <AppButton compact :enabled="!busy" @click="run(() => graph.rejectRelayEnrollment(relay.pendingEnrollment!.transactionId))">{{ app.t("relay.enrollment_decline") }}</AppButton>
          <AppButton compact selected :enabled="!busy" @click="run(() => graph.acceptRelayEnrollment(relay.pendingEnrollment!.transactionId))">{{ app.t("relay.enrollment_accept") }}</AppButton>
        </div>
      </div>

      <section v-if="app.relayTab === 0" class="rounded border border-[#42505e] bg-[#252e38] p-3">
        <div class="flex items-start justify-between gap-3">
          <div>
            <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("relay.mode_emitter") }}</h3>
            <div class="mt-1 text-[10px] text-[#8798a7]">{{ app.t("relay.emitter_summary", { mode: relayModeLabel(relay.mode) }) }}</div>
          </div>
          <span class="rounded border px-2 py-0.5 text-[10px]" :class="canUseRelay ? 'border-[#476a55] text-[#9bd9b3]' : 'border-[#665050] text-[#d4a2a2]'">{{ canUseRelay ? app.t("relay.state_available") : app.t("relay.state_unavailable") }}</span>
        </div>
        <div class="mt-3 space-y-3">
          <label class="block">
            <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.send_source") }}</span>
            <select :value="relay.sendSource" :disabled="!canUseRelay || busy" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3] disabled:opacity-50" @change="updateSendSource">
              <option v-for="endpoint in relay.sendSources" :key="endpoint.id" :value="endpoint.id">{{ endpointName(endpoint) }}</option>
            </select>
            <span v-if="relay.sendSources.find((endpoint) => endpoint.id === relay.sendSource)?.description" class="mt-1 block text-[9px] text-[#708190]">{{ relay.sendSources.find((endpoint) => endpoint.id === relay.sendSource)?.description }}</span>
          </label>
          <label class="block">
            <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.target") }}</span>
            <input v-model="target" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" :placeholder="app.t('relay.target_help')" />
          </label>
          <div class="grid grid-cols-[1fr_150px] gap-3">
            <label><span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.pin") }}</span><input v-model="clientPin" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" /></label>
            <div class="flex items-end"><AppButton class="w-full" :selected="!connectPending" :enabled="graph.connected && !busy && !directionSwitching && (connectPending || Boolean(target.trim()))" @click="connect">{{ connectPending ? app.t("app.cancel") : app.t("relay.connect") }}</AppButton></div>
          </div>
          <div class="flex items-center justify-between rounded border border-[#3d4a58] bg-[#1d252e] px-2 py-2">
            <span class="text-[11px] text-[#aebdca]">{{ app.t("relay.discovery_state", { state: app.t(relay.discoveryActive ? "relay.state_active" : "relay.state_inactive") }) }}</span>
            <AppButton compact :enabled="graph.connected && !busy" @click="relay.discoveryActive ? run(() => graph.stopRelayDiscovery()) : run(() => graph.startRelayDiscovery())">{{ relay.discoveryActive ? app.t("relay.stop_discovery") : app.t("relay.start_discovery") }}</AppButton>
          </div>
        </div>
      </section>

      <section v-else-if="app.relayTab === 1" class="rounded border border-[#42505e] bg-[#252e38] p-3">
        <div class="flex items-start justify-between gap-3">
          <div>
            <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("relay.mode_receiver") }}</h3>
            <div class="mt-1 text-[10px] text-[#8798a7]">{{ app.t("relay.receiver_summary", { state: app.t(relay.devicesActive ? "relay.state_active" : "relay.state_inactive") }) }}</div>
          </div>
          <span class="rounded border px-2 py-0.5 text-[10px]" :class="canUseRelay ? 'border-[#476a55] text-[#9bd9b3]' : 'border-[#665050] text-[#d4a2a2]'">{{ canUseRelay ? app.t("relay.state_available") : app.t("relay.state_unavailable") }}</span>
        </div>
        <div class="mt-3 space-y-3">
          <label class="block">
            <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.receive_sink") }}</span>
            <select :value="relay.receiveSink" :disabled="!canUseRelay || busy" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3] disabled:opacity-50" @change="updateReceiveSink">
              <option v-for="endpoint in relay.receiveSinks" :key="endpoint.id" :value="endpoint.id">{{ endpointName(endpoint) }}</option>
            </select>
            <span v-if="relay.receiveSinks.find((endpoint) => endpoint.id === relay.receiveSink)?.description" class="mt-1 block text-[9px] text-[#708190]">{{ relay.receiveSinks.find((endpoint) => endpoint.id === relay.receiveSink)?.description }}</span>
          </label>
          <label class="block">
            <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.device_name") }}</span>
            <input v-model="deviceName" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3] outline-none" />
          </label>
          <div class="grid grid-cols-2 gap-3">
            <label><span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.pin") }}</span><input v-model="hostPin" :disabled="relay.hostActive" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" :placeholder="app.t('relay.pin_generated_placeholder')" /></label>
            <label>
              <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.port") }}</span>
              <input v-model="hostPort" inputmode="numeric" :disabled="relay.hostActive" :aria-invalid="!validHostPort" :aria-describedby="validHostPort ? undefined : 'relay-host-port-error'" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]" />
              <span v-if="!validHostPort" id="relay-host-port-error" class="mt-1 block text-[10px] text-[#ff8888]">{{ app.t("relay.invalid_port") }}</span>
            </label>
          </div>
          <div class="rounded border border-[#3d4a58] bg-[#1d252e] p-2">
            <div class="mb-2 flex items-center justify-between text-[11px] text-[#aebdca]">
              <span>{{ app.t("relay.local_playback_state", { state: playbackStateLabel(relay.playback.state) }) }}</span>
              <span>{{ relay.playback.sinkName || app.t("relay.default_output") }}</span>
            </div>
            <ToggleRow :model-value="relay.playback.enabled" :label="app.t('relay.playback_enabled')" :description="app.t('relay.playback_enabled_help')" @update:model-value="run(() => graph.setRelayPlaybackEnabled($event))" />
            <ToggleRow :model-value="relay.playback.muted" :label="app.t('relay.playback_muted')" :description="app.t('relay.playback_muted_help')" @update:model-value="run(() => graph.setRelayPlaybackMuted($event))" />
            <label class="mt-2 block px-2">
              <span class="mb-1 flex justify-between text-[10px] text-[#8798a7]"><span>{{ app.t("relay.playback_gain") }}</span><span>{{ Math.round(relay.playback.gain * 100) }}%</span></span>
              <input type="range" min="0" max="2" step="0.01" :value="relay.playback.gain" :disabled="!canUseRelay || busy" class="w-full accent-[#68a8d5]" @change="updatePlaybackGain" />
            </label>
            <div class="mt-2 grid grid-cols-2 gap-2 px-2 pb-1">
              <div><div class="mb-1 text-[9px] text-[#708190]">{{ app.t("patchbay.input") }}</div><div class="h-1.5 overflow-hidden rounded bg-[#151b22]"><div class="h-full bg-[#57c785]" :style="{ width: `${inputMeter}%` }" /></div></div>
              <div><div class="mb-1 text-[9px] text-[#708190]">{{ app.t("patchbay.output") }}</div><div class="h-1.5 overflow-hidden rounded bg-[#151b22]"><div class="h-full bg-[#48a8d8]" :style="{ width: `${outputMeter}%` }" /></div></div>
            </div>
          </div>
          <div class="flex justify-end gap-2 pt-1">
            <AppButton :enabled="Boolean(relay.qrPayload)" @click="app.open('qr')">{{ app.t("relay.show_qr") }}</AppButton>
            <AppButton v-if="relay.hostActive" :enabled="graph.connected && !busy && !directionSwitching" @click="run(() => graph.stopRelayHost())">{{ app.t("relay.stop_host") }}</AppButton>
            <AppButton v-else selected :enabled="graph.connected && !busy && !directionSwitching && validHostPort" @click="startHost">{{ app.t("relay.start_host") }}</AppButton>
          </div>
          <div class="text-[10px] leading-4" :class="relay.hostActive ? 'text-[#9bd9b3]' : 'text-[#8798a7]'">
            {{ relay.hostActive ? app.t("relay.listening_with_pin", { address: relay.hostAddress ?? "0.0.0.0", port: relay.hostPort ?? 48123, pin: relay.hostPin ?? "" }) : app.t("relay.host_stopped") }}
          </div>
        </div>
      </section>

      <section v-else class="rounded border border-[#42505e] bg-[#252e38] p-3">
        <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("relay.tab_advanced") }}</h3>
        <div class="mt-3 grid grid-cols-3 gap-3">
          <label><span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.codec") }}</span><select v-model="codec" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"><option value="opus">{{ app.t("relay.codec_opus") }}</option><option value="pcm">{{ app.t("relay.codec_pcm") }}</option></select></label>
          <label><span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.frame_ms") }}</span><select v-model="frameMs" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"><option value="5">5 ms</option><option value="10">10 ms</option><option value="20">20 ms</option><option value="40">40 ms</option><option value="60">60 ms</option></select></label>
          <label><span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.transport") }}</span><select v-model="transport" class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"><option value="auto">{{ app.t("relay.transport_auto") }}</option><option value="usb">USB</option><option value="wifi">{{ app.t("relay.transport_wifi") }}</option><option value="bluetooth">{{ app.t("relay.transport_bluetooth_pan") }}</option><option value="lan">{{ app.t("relay.transport_lan") }}</option><option value="adb">{{ app.t("relay.transport_adb") }}</option></select></label>
        </div>
        <div class="mt-3">
          <ToggleRow v-model="autoConnectTrusted" :label="app.t('relay.auto_connect_trusted')" :description="app.t('relay.auto_connect_trusted_help')" />
        </div>
        <div class="mt-3 rounded border border-[#3d4a58] bg-[#1d252e] p-3 text-[10px] leading-5 text-[#8798a7]">
          {{ app.t("relay.advanced_help") }}
        </div>
      </section>

      <section class="mt-3 rounded border border-[#42505e] bg-[#252e38]">
        <header class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]"><span>{{ app.t("relay.group_connected") }}</span><span class="text-[#8798a7]">{{ app.t("relay.active_count", { count: activeCount }) }}</span></header>
        <div v-if="!relay.sessions.length" class="p-4 text-[11px] text-[#8798a7]">{{ app.t("relay.no_peers") }}</div>
        <div v-for="session in relay.sessions" :key="session.id" class="flex items-center gap-3 border-b border-[#34404c] px-3 py-2 last:border-b-0">
          <span class="h-2.5 w-2.5 rounded-full" :class="session.controlState === 'Active' || session.controlState === 'active' ? 'bg-[#63c983]' : 'bg-[#d4aa55]'" />
          <div class="min-w-0 flex-1">
            <div class="truncate text-[12px] text-[#e8eef3]">{{ session.peerName }} <span class="text-[#8798a7]">{{ session.peerAddress }}</span></div>
            <div class="text-[10px] text-[#8798a7]">{{ relayModeLabel(session.mode) }} · {{ session.transport }} · {{ session.controlState }} · {{ session.trusted ? app.t("relay.trusted") : app.t("relay.pin") }}</div>
          </div>
          <div class="h-1.5 w-16 overflow-hidden rounded bg-[#151b22]"><div class="h-full bg-[#48a8d8]" :style="{ width: `${Math.round(session.level * 100)}%` }" /></div>
          <AppButton compact @click="run(() => graph.disconnectRelay(session.id))">{{ app.t("relay.disconnect") }}</AppButton>
        </div>
      </section>

      <section class="mt-3 rounded border border-[#42505e] bg-[#252e38]">
        <header class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]"><span>{{ app.t("relay.group_available") }}</span><span class="text-[#8798a7]">{{ relay.peers.length }}</span></header>
        <div v-if="!relay.peers.length" class="p-4 text-[11px] text-[#8798a7]">{{ app.t("relay.no_peers") }}</div>
        <button v-for="peer in relay.peers" :key="`${peer.id}-${peer.address}`" class="flex w-full items-center gap-3 border-b border-[#34404c] px-3 py-2 text-left last:border-b-0 hover:bg-[#2b3540]" @click="fillTarget(peer.address)">
          <div class="min-w-0 flex-1">
            <div class="truncate text-[12px] text-[#e8eef3]">{{ peer.name }} <span class="text-[#8798a7]">{{ peer.address }}</span></div>
            <div class="text-[10px] text-[#8798a7]">{{ peer.kind }} · {{ peer.trusted ? app.t("relay.trusted") : app.t("relay.state_unavailable") }} · {{ peer.connected ? app.t("relay.direction_connected") : app.t("relay.state_available") }}</div>
          </div>
        </button>
      </section>

      <section class="mt-3 rounded border border-[#42505e] bg-[#252e38]">
        <header class="flex h-9 items-center justify-between border-b border-[#42505e] px-3 text-[12px] font-semibold text-[#e8eef3]"><span>{{ app.t("relay.trusted") }}</span><span class="text-[#8798a7]">{{ relay.trustedPeers.length }}</span></header>
        <div v-if="!relay.trustedPeers.length" class="p-4 text-[11px] text-[#8798a7]">{{ app.t("relay.no_peers") }}</div>
        <div v-for="peer in relay.trustedPeers" :key="peer.peerId" class="flex items-center gap-3 border-b border-[#34404c] px-3 py-2 last:border-b-0">
          <div class="min-w-0 flex-1">
            <div class="truncate text-[12px] text-[#e8eef3]">{{ peer.name || peer.peerId }}</div>
            <div class="truncate text-[10px] text-[#8798a7]">{{ peer.address || peer.peerId }}</div>
          </div>
          <AppButton compact @click="run(() => graph.removeRelayTrustedPeer(peer.peerId))">{{ app.t("relay.forget") }}</AppButton>
        </div>
      </section>
    </div>
  </aside>
</template>
