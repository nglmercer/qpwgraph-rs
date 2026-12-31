<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from "vue"
import PhoneAudio from "./PhoneAudio.vue"
import App from "./App.vue"
import AppIcon from "@/components/ui/AppIcon.vue"
import { remoteEndpoint } from "@/bridge/remoteEndpoint"

const phone = ref<InstanceType<typeof PhoneAudio>>()
const es = navigator.language.startsWith("es")
const address = ref(localStorage.getItem("remoteAddress") ?? "")
const endpoint = ref("")
const allowCleartext = ref(false)
const needsConsent = computed(() => {
  const url = remoteEndpoint(address.value)
  if (!url) return false
  const { protocol, hostname } = new URL(url)
  return protocol === "ws:" && !["localhost", "127.0.0.1", "[::1]"].includes(hostname)
})
const invalid = ref(false)
const host = computed(() => endpoint.value && new URL(endpoint.value).host)

function connect() {
  const url = remoteEndpoint(address.value)
  invalid.value = !url
  if (!url || (needsConsent.value && !allowCleartext.value)) return
  localStorage.setItem("remoteAddress", address.value.trim())
  history.pushState(null, "", "#graph")
  endpoint.value = url
}

function disconnect() {
  history.back()
}

// Reload to reset every store, including undo history, before switching computers.
function leaveGraph() {
  endpoint.value = ""
  location.reload()
}

window.addEventListener("popstate", leaveGraph)
onBeforeUnmount(() => window.removeEventListener("popstate", leaveGraph))
</script>

<template>
  <div v-if="endpoint" class="remote-session">
    <header>
      <AppIcon name="brand" alt="qpwgraph" />
      <strong>{{ host }}</strong>
      <button type="button" @click="disconnect">{{ es ? "Desconectar" : "Disconnect" }}</button>
      <button type="button" class="phone" @click="phone?.open()">{{ phone?.active ? "● " : "" }}{{ es ? "Este teléfono" : "This phone" }}</button>
    </header>
    <div class="min-h-0 flex-1"><App :endpoint="endpoint" /></div>
  </div>
  <main v-else class="remote-home">
    <form @submit.prevent="connect">
      <div class="brand"><AppIcon name="brand" alt="" />qpwgraph</div>
      <h1>{{ es ? "Control remoto" : "Remote control" }}</h1>
      <label for="address">{{ es ? "Dirección del PC" : "Desktop address" }}</label>
      <input
        id="address" v-model="address" inputmode="url" autocomplete="off" autocapitalize="none"
        :spellcheck="false" placeholder="192.168.1.10:48124" :aria-invalid="invalid"
        aria-describedby="hint" @input="invalid = false; allowCleartext = false"
      />
      <p id="hint" :role="invalid ? 'alert' : undefined">
        {{ invalid
          ? (es ? "Revisa la dirección y el puerto." : "Check the address and port.")
          : (es ? "Introduce una IP o URL WebSocket de tu red privada." : "Enter an IP or WebSocket URL on your private network.") }}
      </p>
      <label v-if="needsConsent" class="consent">
        <input v-model="allowCleartext" type="checkbox" />
        {{ es
          ? "Permitir control sin cifrar en esta red de confianza. Usa wss:// para cifrar la conexión."
          : "Allow unencrypted control on this trusted network. Use wss:// for encryption." }}
      </label>
      <button type="submit" :disabled="!address.trim() || (needsConsent && !allowCleartext)">{{ es ? "Conectar" : "Connect" }}</button>
      <button type="button" class="phone" @click="phone?.open()">{{ phone?.active ? "● " : "" }}{{ es ? "Este teléfono" : "This phone" }}</button>
    </form>
  </main>
  <PhoneAudio ref="phone" />
</template>

<style scoped>
.remote-home, .remote-session {
  height: 100%;
  display: flex;
  flex-direction: column;
  color: var(--text);
  background: var(--canvas);
  font: 16px/1.4 system-ui, sans-serif;
}
.remote-home { overflow: auto; padding: 24px; }
form { margin: auto; width: min(100%, 380px); }
.brand, header { display: flex; align-items: center; gap: 10px; font-weight: 600; }
.brand { font-size: 20px; }
svg { width: 26px; height: 26px; color: var(--accent); }
h1 { font-size: 28px; margin: 28px 0; }
.consent { display: flex; align-items: baseline; gap: 8px; margin-bottom: 16px; }
.consent input { width: auto; }
label { font-size: 14px; }
input, form button { width: 100%; padding: 13px; border-radius: 9px; }
input { margin-top: 8px; background: var(--field); border: 1px solid var(--border); }
p { margin: 8px 0 24px; font-size: 13px; color: var(--text-secondary); }
[role=alert] { color: #ff9999; }
form button { font-weight: 600; background: var(--accent); color: #101923; }
form .phone { background: var(--surface); color: var(--accent); margin-top: 12px; }
button:disabled { opacity: .5; }
header { background: var(--surface); padding: 0 14px; font-size: 14px; }
strong { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
header button { min-height: 48px; color: var(--accent); }
</style>
