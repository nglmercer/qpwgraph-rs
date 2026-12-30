import type { UiRelayStatus } from "./types"

// pw-graph-config/src/app.rs and modes.rs, before any relay devices start.
export const RELAY_DEFAULT_PORT = 48123
export const DEFAULT_SEND_SOURCE = "default-input"
export const DEFAULT_RECEIVE_SINK = "default-output"
export type RelayMode = "emitter" | "receiver"
export type RelayCodec = "opus" | "pcm"
export type RelayTransport = "auto" | "usb" | "wifi" | "bluetooth" | "lan" | "adb"

export function defaultRelayStatus(): UiRelayStatus {
  return {
    available: false,
    devicesActive: false,
    discoveryActive: false,
    hostActive: false,
    deviceName: "qpwgraph-rs",
    autoConnectTrusted: true,
    clientTarget: "",
    codec: "opus",
    frameMs: 10,
    transport: "auto",
    mode: "receiver",
    hostPin: "",
    connecting: null,
    reconnectPending: null,
    directionSwitch: null,
    localLinks: [],
    peers: [],
    sessions: [],
    trustedPeers: [],
    sendSource: DEFAULT_SEND_SOURCE,
    receiveSink: DEFAULT_RECEIVE_SINK,
    sendSources: [{ id: DEFAULT_SEND_SOURCE, name: "Default input", description: "" }],
    receiveSinks: [{ id: DEFAULT_RECEIVE_SINK, name: "Default output", description: "" }],
    playback: {
      state: "disabled",
      gain: 1,
      muted: false,
      enabled: true,
      inputRms: 0,
      inputPeak: 0,
      outputRms: 0,
      outputPeak: 0,
      inputDbfs: -90,
      outputDbfs: -90,
      peakDbfs: -90,
    },
  }
}
