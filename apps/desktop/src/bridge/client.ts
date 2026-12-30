import type { UiRelayStatus, UiSnapshot } from "./types"

type CommandPayload = Record<string, unknown>
const REQUEST_TIMEOUT_MS = 5000

type PendingRequest = {
  resolve: (value: unknown) => void
  reject: (error: Error) => void
  timer: ReturnType<typeof setTimeout>
}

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
    sendSource: "default-input",
    receiveSink: "default-output",
    sendSources: [],
    receiveSinks: [],
    connecting: null,
    reconnectPending: null,
    directionSwitch: null,
    playback: {
      state: "disabled",
      gain: 1,
      muted: false,
      enabled: false,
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

function normalizeSnapshot(snapshot: UiSnapshot): UiSnapshot {
  for (const node of snapshot.nodes) {
    node.audio ??= {
      volume: null,
      muted: null,
      volumeReadable: false,
      volumeWritable: false,
      muteReadable: false,
      muteWritable: false,
      volumeMax: 1,
    }
  }
  if (!snapshot.relay) {
    snapshot.relay = emptyRelayStatus()
  } else {
    const fallback = emptyRelayStatus()
    snapshot.relay.sendSource ??= fallback.sendSource
    snapshot.relay.receiveSink ??= fallback.receiveSink
    snapshot.relay.sendSources ??= fallback.sendSources
    snapshot.relay.receiveSinks ??= fallback.receiveSinks
    snapshot.relay.connecting ??= fallback.connecting
    snapshot.relay.reconnectPending ??= fallback.reconnectPending
    snapshot.relay.directionSwitch ??= fallback.directionSwitch
    snapshot.relay.playback ??= fallback.playback
  }
  return snapshot
}

type DesktopWindow = Window & {
  ipc?: { postMessage(message: string): void }
  receiveGraph?: (batch: string[]) => void
}

export class GraphClient {
  private desktopSend?: (params: { id: number; type: string }) => void
  private closeDesktop?: () => void
  private socket: WebSocket | null = null
  private nextId = 1
  private pending = new Map<number, PendingRequest>()
  onSnapshot: ((snapshot: UiSnapshot) => void) | null = null
  onStatus: ((status: string) => void) | null = null
  onConnection: ((connected: boolean) => void) | null = null
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null

  connect(url: string) {
    const desktop = typeof window === "undefined" ? undefined : window as DesktopWindow
    const ipc = desktop?.ipc
    if (desktop && ipc && (location.protocol === "remake-qpwgraph:" || location.hostname === "remake-qpwgraph.app")) {
      if (this.desktopSend) return
      let pollTimer: ReturnType<typeof setTimeout> | undefined
      const poll = () => {
        try {
          ipc.postMessage("poll")
        } catch (error) {
          this.disconnect()
          this.onStatus?.(String(error))
        }
      }
      this.desktopSend = (params) => {
        ipc.postMessage(JSON.stringify({ jsonrpc: "2.0", method: "graph", id: params.id, params }))
      }
      const receiveGraph = (batch: string[]) => {
        try {
          // Resolve every command, but only render the newest full graph in this batch.
          let latest: UiSnapshot | undefined
          for (const message of batch) {
            const snapshot = this.receive(message)
            if (snapshot) latest = snapshot
          }
          if (latest) this.onSnapshot?.(latest)
        } finally {
          clearTimeout(pollTimer)
          if (desktop.receiveGraph === receiveGraph) pollTimer = setTimeout(poll, 32)
        }
      }
      const unload = () => this.disconnect()
      desktop.receiveGraph = receiveGraph
      desktop.addEventListener("pagehide", unload)
      this.closeDesktop = () => {
        clearTimeout(pollTimer)
        if (desktop.receiveGraph === receiveGraph) delete desktop.receiveGraph
        desktop.removeEventListener("pagehide", unload)
      }
      this.onStatus?.("connected")
      this.onConnection?.(true)
      this.requestInitialSnapshot(() => desktop.receiveGraph === receiveGraph)
      poll()
      return
    }
    if (this.socket?.readyState === WebSocket.OPEN || this.socket?.readyState === WebSocket.CONNECTING) return
    this.onStatus?.(`connecting to ${url}`)
    const socket = new WebSocket(url)
    this.socket = socket
    socket.onopen = () => {
      if (this.socket !== socket) return
      this.onStatus?.("connected")
      this.onConnection?.(true)
      this.requestInitialSnapshot(() => this.socket === socket)
    }
    socket.onclose = () => {
      if (this.socket !== socket) return
      this.socket = null
      this.onStatus?.("disconnected")
      this.onConnection?.(false)
      this.rejectPending(new Error("socket disconnected"))
      if (!this.reconnectTimer) {
        this.reconnectTimer = setTimeout(() => {
          this.reconnectTimer = null
          this.connect(url)
        }, 2000)
      }
    }
    socket.onerror = () => {
      if (this.socket === socket) this.onStatus?.("connection error")
    }
    socket.onmessage = (event) => {
      if (this.socket !== socket) return
      const snapshot = this.receive(String(event.data))
      if (snapshot) this.onSnapshot?.(snapshot)
    }
  }

  disconnect() {
    this.closeDesktop?.()
    this.closeDesktop = undefined
    this.desktopSend = undefined
    const socket = this.socket
    this.socket = null
    socket?.close()
    if (this.reconnectTimer) clearTimeout(this.reconnectTimer)
    this.reconnectTimer = null
    this.rejectPending(new Error("service disconnected"))
    this.onConnection?.(false)
    this.onStatus?.("disconnected")
  }

  private requestInitialSnapshot(connected: () => boolean) {
    void this.request("getSnapshot", {}).catch((error: Error) => {
      if (connected()) this.onStatus?.(error.message)
    })
  }

  private takePending(id: number) {
    const pending = this.pending.get(id)
    if (pending) {
      clearTimeout(pending.timer)
      this.pending.delete(id)
    }
    return pending
  }

  private rejectPending(error: Error) {
    for (const id of this.pending.keys()) this.takePending(id)?.reject(error)
  }

  private receive(data: string) {
    try {
      const message = JSON.parse(data)
      if (message.type === "response" && this.pending.has(message.id)) {
        if (message.ok === true) {
          const snapshot = message.snapshot ? normalizeSnapshot(message.snapshot) : undefined
          this.takePending(message.id)?.resolve(message)
          return snapshot
        }
        if (message.ok !== false) throw new Error("invalid response status")
        this.takePending(message.id)?.reject(new Error(message.error ?? "request failed"))
      } else if (message.type === "event" && message.event === "snapshot") {
        return normalizeSnapshot(message.snapshot)
      }
    } catch (error) {
      console.warn("Ignoring invalid graph message", error)
    }
  }

  request<T = void>(type: string, payload: CommandPayload): Promise<T> {
    const socket = this.socket
    if (!this.desktopSend && (!socket || socket.readyState !== WebSocket.OPEN)) {
      return Promise.reject(new Error("service is not connected"))
    }
    const id = this.nextId++
    const data = { ...payload, id, type }
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.takePending(id)?.reject(new Error(`Graph request timed out: ${type}`))
      }, REQUEST_TIMEOUT_MS)
      this.pending.set(id, { resolve: resolve as (value: unknown) => void, reject, timer })
      try {
        if (this.desktopSend) this.desktopSend(data)
        else socket?.send(JSON.stringify(data))
      } catch (error) {
        this.takePending(id)
        reject(error)
      }
    })
  }
}
