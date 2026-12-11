import type { UiRelayStatus, UiSnapshot } from "./types"

type CommandPayload = Record<string, unknown>

function emptyRelayStatus(): UiRelayStatus {
  return {
    available: false,
    devicesActive: false,
    discoveryActive: false,
    hostActive: false,
    deviceName: "",
    autoConnectTrusted: false,
    clientTarget: "",
    codec: "opus",
    frameMs: 10,
    transport: "auto",
    mode: "receiver",
    localLinks: [],
    peers: [],
    sessions: [],
    trustedPeers: [],
  }
}

function normalizeSnapshot(snapshot: UiSnapshot): UiSnapshot {
  if (!snapshot.relay) snapshot.relay = emptyRelayStatus()
  return snapshot
}

export class GraphClient {
  private socket: WebSocket | null = null
  private nextId = 1
  private pending = new Map<number, { resolve: (value: unknown) => void; reject: (error: Error) => void }>()
  onSnapshot: ((snapshot: UiSnapshot) => void) | null = null
  onStatus: ((status: string) => void) | null = null
  onConnection: ((connected: boolean) => void) | null = null
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null

  connect(url: string) {
    if (this.socket?.readyState === WebSocket.OPEN || this.socket?.readyState === WebSocket.CONNECTING) return
    this.onStatus?.(`connecting to ${url}`)
    const socket = new WebSocket(url)
    this.socket = socket
    socket.onopen = () => {
      this.onStatus?.("connected")
      this.onConnection?.(true)
      void this.request("getSnapshot", {})
    }
    socket.onclose = () => {
      this.onStatus?.("disconnected")
      this.onConnection?.(false)
      for (const pending of this.pending.values()) pending.reject(new Error("socket disconnected"))
      this.pending.clear()
      if (!this.reconnectTimer) {
        this.reconnectTimer = setTimeout(() => {
          this.reconnectTimer = null
          this.connect(url)
        }, 2000)
      }
    }
    socket.onerror = () => this.onStatus?.("connection error")
    socket.onmessage = (event) => {
      const message = JSON.parse(String(event.data))
      if (message.type === "response") {
        const pending = this.pending.get(message.id)
        if (!pending) return
        this.pending.delete(message.id)
        if (message.ok) {
          if (message.snapshot) this.onSnapshot?.(normalizeSnapshot(message.snapshot))
          pending.resolve(message)
        } else pending.reject(new Error(message.error ?? "request failed"))
      } else if (message.type === "event" && message.event === "snapshot") {
        this.onSnapshot?.(normalizeSnapshot(message.snapshot))
      }
    }
  }

  request<T = void>(type: string, payload: CommandPayload): Promise<T> {
    const socket = this.socket
    if (!socket || socket.readyState !== WebSocket.OPEN) {
      return Promise.reject(new Error("service is not connected"))
    }
    const id = this.nextId++
    socket.send(JSON.stringify({ id, type, ...payload }))
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as (value: unknown) => void, reject })
    })
  }
}
