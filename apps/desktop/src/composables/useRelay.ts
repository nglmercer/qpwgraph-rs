import { computed, reactive, shallowRef, watch } from "vue"
import { RELAY_DEFAULT_PORT, type RelayCodec, type RelayMode, type RelayTransport } from "@/bridge/relay"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { parseRelayTarget, validPin, validPort } from "./relayValidation"

export const transportChoices: readonly RelayTransport[] = ["auto", "usb", "wifi", "bluetooth", "lan", "adb"]

type RelayAction =
  | "host"
  | "connect"
  | "discovery"
  | "enrollment"
  | "sendSource"
  | "receiveSink"
  | "enabled"
  | "muted"
  | "gain"
  | `disconnect:${string}`
  | `forget:${string}`

// Follow new snapshots until the user edits a field. Once the service echoes
// that value, the next snapshot can update it again.
function draftField<T>(read: () => T) {
  const field = shallowRef(read())
  watch(read, (value, previous) => {
    if (field.value === previous) field.value = value
  })
  return field
}

export function useRelay() {
  const app = useAppStore()
  const graph = useGraphStore()
  const relay = computed(() => graph.snapshot.relay)
  const canUseRelay = computed(() => graph.connected && graph.snapshot.capabilities.relay && relay.value.available)
  const connectPending = computed(() => Boolean(relay.value.connecting || relay.value.reconnectPending))
  const draft = reactive({
    deviceName: draftField(() => relay.value.deviceName || "qpwgraph-rs"),
    hostPin: draftField(() => relay.value.hostPin ?? ""),
    hostPort: draftField(() => String(relay.value.hostPort ?? RELAY_DEFAULT_PORT)),
    target: draftField(() => relay.value.clientTarget ?? ""),
    clientPin: "",
    autoConnectTrusted: draftField(() => relay.value.autoConnectTrusted),
    codec: draftField<RelayCodec>(() => (relay.value.codec?.toLowerCase() === "pcm" ? "pcm" : "opus")),
    frameMs: draftField(() => relay.value.frameMs || 10),
    transport: draftField<RelayTransport>(
      () => transportChoices.find((value) => value === relay.value.transport) ?? "auto",
    ),
  })
  // An active host owns its PIN and bound port, including generated values.
  watch(
    [() => relay.value.hostActive, () => relay.value.hostPin, () => relay.value.hostPort],
    ([active, pin, port]) => {
      if (!active) return
      draft.hostPin = pin ?? ""
      if (port != null) draft.hostPort = String(port)
    },
  )

  const parsedTarget = computed(() => parseRelayTarget(draft.target))
  const validClientPin = computed(() => validPin(parsedTarget.value?.pin || draft.clientPin.trim()))
  const validHostPin = computed(() => validPin(draft.hostPin.trim()))
  const validHostPort = computed(() => validPort(draft.hostPort))
  const validDeviceName = computed(() => Boolean(draft.deviceName.trim()))
  const pending = reactive(new Set<RelayAction>())

  function enabledFor(action: RelayAction) {
    if (!canUseRelay.value || pending.has(action)) return false
    // Hosting and connecting both change the local direction. Cancellation
    // must remain available even during a direction switch.
    if (action === "connect" && connectPending.value) return true
    if (action === "host" || action === "connect") {
      if (relay.value.directionSwitch || pending.has("host") || pending.has("connect")) return false
      if (action === "connect") return Boolean(parsedTarget.value) && validClientPin.value
      return relay.value.hostActive || (validDeviceName.value && validHostPin.value && validHostPort.value)
    }
    return true
  }

  function errorMessage(cause: unknown, target: string) {
    const error = cause instanceof Error ? cause.message : String(cause)
    if (/not connected/i.test(error)) return app.t("status.backend_unavailable")
    if (/relay is not available/i.test(error)) return app.t("relay.unavailable")
    if (/adb transport requires.*localhost/i.test(error)) return app.t("relay.error_adb_requires_localhost", { target })
    if (/no route to host|unreachable|os error (101|113|10051|10065)\b/i.test(error))
      return app.t("relay.error_no_route")
    if (/refused|os error (111|10061)\b/i.test(error)) return app.t("relay.error_tcp_refused")
    if (/invalid relay target/i.test(error)) return app.t("relay.invalid_target", { target })
    if (/relay PIN is required/i.test(error)) return app.t("relay.pin_help")
    return app.t("relay.error", { error })
  }

  async function run(action: RelayAction, request: () => Promise<void>) {
    if (!enabledFor(action)) return
    pending.add(action)
    const target = parsedTarget.value?.target ?? ""
    try {
      await request()
    } catch (cause) {
      app.notifyError(errorMessage(cause, target))
    } finally {
      pending.delete(action)
    }
  }

  function toggleHost() {
    return run("host", () => {
      if (relay.value.hostActive) return graph.stopRelayHost()
      draft.deviceName = draft.deviceName.trim()
      draft.hostPin = draft.hostPin.trim()
      return graph.startRelayHost({
        deviceName: draft.deviceName,
        pin: draft.hostPin,
        port: Number(draft.hostPort),
        codec: draft.codec,
        frameMs: draft.frameMs,
        transport: draft.transport,
        autoConnectTrusted: draft.autoConnectTrusted,
      })
    })
  }

  function connect(mode: RelayMode) {
    const parsed = parsedTarget.value
    if (!parsed || connectPending.value) return
    return run("connect", () => {
      draft.target = parsed.target
      draft.clientPin = parsed.pin || draft.clientPin.trim()
      return graph.connectRelay(parsed.target, draft.clientPin, mode)
    })
  }

  function respondToEnrollment(accept: boolean) {
    const enrollment = relay.value.pendingEnrollment
    if (!enrollment) return
    return run("enrollment", () =>
      accept
        ? graph.acceptRelayEnrollment(enrollment.transactionId)
        : graph.rejectRelayEnrollment(enrollment.transactionId),
    )
  }

  function modeLabel(mode?: string | null) {
    if (mode === "emitter") return app.t("relay.mode_emitter")
    if (mode === "receiver") return app.t("relay.mode_receiver")
    return mode ?? app.t("relay.session_negotiating")
  }

  return {
    relay,
    draft,
    canUseRelay,
    connectPending,
    parsedTarget,
    validClientPin,
    validHostPin,
    validHostPort,
    validDeviceName,
    enabledFor,
    modeLabel,
    toggleHost,
    connect,
    respondToEnrollment,
    cancelConnect: () => run("connect", () => graph.cancelRelayConnect()),
    toggleDiscovery: () =>
      run("discovery", () => (relay.value.discoveryActive ? graph.stopRelayDiscovery() : graph.startRelayDiscovery())),
    disconnect: (id: string) => run(`disconnect:${id}`, () => graph.disconnectRelay(id)),
    forget: (id: string) => run(`forget:${id}`, () => graph.removeRelayTrustedPeer(id)),
    setSendSource: (id: string) => run("sendSource", () => graph.setRelaySendSource(id)),
    setReceiveSink: (id: string) => run("receiveSink", () => graph.setRelayReceiveSink(id)),
    setPlaybackEnabled: (value: boolean) => run("enabled", () => graph.setRelayPlaybackEnabled(value)),
    setPlaybackMuted: (value: boolean) => run("muted", () => graph.setRelayPlaybackMuted(value)),
    setPlaybackGain: (value: number) => run("gain", () => graph.setRelayPlaybackGain(value)),
  }
}

export type RelayController = ReturnType<typeof useRelay>
