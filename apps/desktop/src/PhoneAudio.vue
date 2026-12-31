<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue"
import { parseRelayTarget, validPin, validPort } from "./composables/relayValidation"

interface Peer {
  id: string
  name: string
  address: string
}
interface AudioState {
  active: boolean
  awaitingCapture: boolean
  mode: "receiver" | "emitter"
  source: "mic" | "playback"
  addresses: string[]
  qr: string[]
  pin: string
  message: string
  volume: number
  peers: Peer[]
  saved: Peer[]
  sessions: { name: string; address: string; link: string; audio: string; control: string }[]
}
interface Bridge {
  postMessage(data: string): void
  onmessage: ((event: MessageEvent<string>) => void) | null
}
const bridge = (window as Window & { phoneAudio?: Bridge }).phoneAudio
const es = navigator.language.startsWith("es")
const t = (spanish: string, english: string) => (es ? spanish : english)
const state = ref<AudioState>()
const dialog = ref<HTMLDialogElement>()
const mode = ref<AudioState["mode"]>("receiver")
const source = ref<AudioState["source"]>("mic")
const pin = ref("")
const target = ref("")
const peerId = ref("")
const port = ref("48123")
const adb = ref(false)
const busy = ref(false)
const error = ref("")
const parsed = computed(() => parseRelayTarget(target.value))
const ready = computed(() => {
  if (busy.value || !state.value || !validPin(pin.value.trim())) return false
  if (mode.value === "receiver") return validPort(port.value) && Number(port.value) > 0
  return !!parsed.value && Boolean(parsed.value.pin || pin.value || peerId.value)
})

function send(action: string, params = {}) {
  bridge?.postMessage(JSON.stringify({ action, ...params }))
}
function browse() {
  send("browse", {
    enabled: Boolean(dialog.value?.open && !document.hidden && mode.value === "emitter" && !state.value?.active),
  })
}
function open() {
  dialog.value?.showModal()
  browse()
}
function reset() {
  pin.value = ""
  target.value = ""
  peerId.value = ""
  error.value = ""
}
function select(peer: Peer) {
  reset()
  peerId.value = state.value?.saved.find((item) => item.id === peer.id)?.id ?? ""
  target.value = peer.address
}
function resetAndBrowse() {
  reset()
  browse()
}
function clearPairing() {
  peerId.value = ""
}
function forget(peer: Peer) {
  send("forget", { id: peer.id })
  reset()
}
function useSaved(peer: Peer) {
  mode.value = "emitter"
  select(peer)
  browse()
}
function start() {
  if (!ready.value) return
  busy.value = true
  error.value = ""
  send("start", {
    mode: mode.value,
    source: source.value,
    transport: adb.value ? "adb" : "auto",
    port: Number(port.value),
    target: parsed.value?.target,
    peerId: peerId.value,
    pin: parsed.value?.pin ?? pin.value.trim(),
  })
  reset()
}
function receive(event: MessageEvent<string>) {
  const data = JSON.parse(event.data)
  if (data.error) {
    busy.value = false
    error.value =
      (
        {
          microphone: t("Se necesita permiso de audio.", "Audio permission required."),
          projection: t(
            "La captura requiere Android 10 y tu autorización.",
            "Capture requires Android 10 and your consent.",
          ),
          qr: t("No se pudo leer el QR.", "Could not read the QR code."),
        } as Record<string, string>
      )[data.error] ?? t("Función no disponible.", "Feature unavailable.")
  } else if (data.complete) {
    busy.value = false
  } else if (typeof data.scan === "string") {
    reset()
    const qr = parseRelayTarget(data.scan)
    if (!qr) error.value = t("QR inválido", "Invalid QR")
    else {
      target.value = qr.target
      pin.value = qr.pin ?? ""
    }
  } else if (typeof data.active === "boolean") {
    if (data.awaitingCapture && !data.active && state.value?.active) {
      mode.value = "emitter"
      reset()
    }
    const changed = data.active !== state.value?.active
    state.value = data
    if (data.active) {
      mode.value = data.mode
      source.value = data.source
    }
    if (changed) browse()
  }
}
const qrPath = computed(() =>
  state.value?.qr
    .map((row, y) => Array.from(row, (bit, x) => (bit === "1" ? `M${x} ${y}h1v1h-1z` : "")).join(""))
    .join(""),
)
onMounted(() => {
  if (!bridge) return
  bridge.onmessage = receive
  send("subscribe")
  document.addEventListener("visibilitychange", browse)
})
onBeforeUnmount(() => {
  if (bridge) bridge.onmessage = null
  document.removeEventListener("visibilitychange", browse)
})
defineExpose({ open, active: computed(() => state.value?.active) })
</script>

<template>
  <dialog
    ref="dialog"
    aria-labelledby="phone-heading"
    @keydown.stop
    @close="resetAndBrowse"
  >
    <header>
      <h2 id="phone-heading">{{ t("Este teléfono", "This phone") }}</h2>
      <button @click="dialog?.close()">{{ t("Cerrar", "Close") }}</button>
    </header>
    <p v-if="!bridge">{{ t("Actualiza Android System WebView.", "Update Android System WebView.") }}</p>
    <template v-else-if="state?.active">
      <strong>{{
        mode === "receiver"
          ? t("Receptor", "Receiver")
          : source === "mic"
            ? t("Micrófono", "Microphone")
            : t("Audio de aplicaciones", "App audio")
      }}</strong>
      <p v-if="!state.sessions.length">{{ t("Esperando conexión…", "Waiting for connection…") }}</p>
      <p v-for="session in state.sessions" :key="session.address">
        {{ session.name }} · {{ session.link }} {{ session.control }} {{ session.audio }}
      </p>
      <p v-if="state.awaitingCapture" role="status">
        {{ t(
          "Un PC cambió a receptor. Para transmitir, detén primero la recepción de todos los PC.",
          "A desktop switched to receiver. To transmit, first stop receiving from all desktops.",
        ) }}
      </p>
      <button id="phone-stop" class="primary" @click="send('stop')">{{ t("Detener", "Stop") }}</button>
      <template v-if="mode === 'receiver'">
        <label
          >{{ t("Volumen", "Volume") }} {{ state.volume }}%
          <input
            type="range"
            min="0"
            max="100"
            :value="state.volume"
            @input="send('volume', { value: Number(($event.target as HTMLInputElement).value) })"
          />
        </label>
        <p>{{ t("Conecta el transmisor del PC a", "Connect the desktop transmitter to") }}</p>
        <div v-for="address in state.addresses" :key="address">{{ address }}</div>
        <strong>PIN {{ state.pin }}</strong>
        <svg
          v-if="state.qr.length"
          :viewBox="`0 0 ${state.qr.length} ${state.qr.length}`"
          shape-rendering="crispEdges"
          aria-label="QR"
        >
          <path :d="qrPath" fill="black" />
        </svg>
      </template>
    </template>
    <form v-else @submit.prevent="start">
      <fieldset :disabled="busy">
        <label
          >{{ t("Modo", "Mode") }}
          <select
            v-model="mode"
            @change="resetAndBrowse"
          >
            <option value="receiver">{{ t("Receptor · PC → teléfono", "Receiver · PC → phone") }}</option>
            <option value="emitter">{{ t("Transmisor · teléfono → PC", "Transmitter · phone → PC") }}</option>
          </select>
        </label>
        <label v-if="mode === 'receiver'">{{ t("Puerto", "Port") }}<input v-model="port" inputmode="numeric" /></label>
        <template v-else>
          <label
            >{{ t("Fuente", "Source") }}
            <select v-model="source">
              <option value="mic">{{ t("Micrófono", "Microphone") }}</option>
              <option value="playback">{{ t("Apps que permiten captura", "Apps that allow capture") }}</option>
            </select>
          </label>
          <button v-for="peer in state?.peers" :key="peer.id + peer.address" type="button" @click="select(peer)">
            {{ peer.name }} · {{ peer.address }}
          </button>
          <label
            >{{ t("Receptor del PC", "Desktop receiver") }}
            <input
              v-model="target"
              type="text"
              placeholder="192.168.1.10:48123"
              autocomplete="off"
              autocapitalize="none"
              @input="clearPairing"
            />
          </label>
          <button type="button" @click="send('scan')">{{ t("Fotografiar QR", "Take QR photo") }}</button>
        </template>
        <label v-if="!peerId && !parsed?.pin"
          >PIN
          <input
            v-model="pin"
            type="password"
            autocomplete="off"
            :placeholder="
              mode === 'receiver'
                ? t('Generar automáticamente', 'Generate automatically')
                : t('Mínimo 6 bytes', 'At least 6 bytes')
            "
          />
        </label>
        <label><input v-model="adb" type="checkbox" /> USB (ADB)</label>
        <button id="phone-start" class="primary" :disabled="!ready">{{ t("Iniciar audio", "Start audio") }}</button>
      </fieldset>
    </form>
    <p v-if="state?.awaitingCapture && mode === 'emitter'" role="status">
      {{ t(
        "El PC cambió a receptor. Elige el PC y pulsa Iniciar audio para transmitir.",
        "The desktop switched to receiver. Select it and tap Start audio to transmit.",
      ) }}
    </p>
    <p v-if="error || state?.message" role="alert">{{ error || state?.message }}</p>
    <details v-if="state?.saved.length && !state.active">
      <summary>{{ t("Dispositivos vinculados", "Paired devices") }}</summary>
      <div v-for="peer in state.saved" :key="peer.id">
        <button
          :disabled="!peer.address"
          @click="useSaved(peer)"
        >
          {{ peer.name || peer.id }}
        </button>
        <button
          @click="forget(peer)"
        >
          {{ t("Olvidar", "Forget") }}
        </button>
      </div>
    </details>
  </dialog>
</template>

<style scoped>
dialog {
  margin: auto;
  width: min(92vw, 410px);
  max-height: 90vh;
  overflow: auto;
  padding: 22px;
  border: 1px solid var(--border);
  border-radius: 16px;
  background: var(--surface);
  color: var(--text);
  font: 16px/1.5 system-ui;
  overflow-wrap: anywhere;
}
dialog::backdrop {
  background: #000a;
}
header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 16px;
}
h2 {
  font-size: 20px;
  font-weight: 650;
}
label,
strong,
details {
  display: block;
  margin-top: 14px;
}
select,
input:not([type="checkbox"]) {
  display: block;
  width: 100%;
  min-height: 44px;
  padding: 8px;
  border-radius: 8px;
  background: var(--field);
  color: var(--text);
}
input {
  accent-color: var(--accent);
}
button {
  color: var(--accent);
  min-height: 44px;
  padding: 6px;
}
.primary {
  background: var(--accent);
  color: #101923;
  width: 100%;
  font-weight: 600;
  margin: 16px 0;
  border-radius: 8px;
}
button:disabled {
  opacity: 0.55;
}
svg {
  width: min(100%, 240px);
  margin: 16px auto;
  background: white;
}
[role="alert"] {
  color: #ff9999;
}
</style>
