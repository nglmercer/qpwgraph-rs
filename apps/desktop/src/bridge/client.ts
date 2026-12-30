import { checkVersion, normalizeSnapshot } from "./snapshot"
import { needsHello, openTransport, pollDesktop, type GraphTransport, type TransportMode } from "./transports"
import type { Payload, ServerMessage, UiCommand, UiSnapshot } from "./types"
import { GraphError } from "./errors"

export { GraphError } from "./errors"

const TIMEOUT_MS = 5000
const PORTAL_TIMEOUT_MS = 120_000
const MAX_QUEUED = 1024
const RECONNECT_MS = 2000

type Success = Extract<ServerMessage, { type: "response"; ok: true }>
type Reply<K extends UiCommand> = K extends "getVideoPreview"
  ? Extract<Success, { preview: unknown }>
  : K extends "getNodeDiagnostics" | "getPatchbayDiagnostics" | "getEffectDiagnostics"
    ? Extract<Success, { diagnostics: unknown }>
    : Extract<Success, { snapshot: unknown }>

interface Job {
  id: number
  type: UiCommand
  data: string
  key?: string
  resolve: (message: Success) => void
  reject: (error: Error) => void
  timer?: ReturnType<typeof setTimeout>
}

function responseField(type: UiCommand) {
  if (type === "getVideoPreview") return "preview"
  return type.endsWith("Diagnostics") ? "diagnostics" : "snapshot"
}

export class GraphClient {
  private transport?: GraphTransport
  private ready = false
  private nextId = 1
  private active?: Job
  private queue: Job[] = []
  private reconnectTimer?: ReturnType<typeof setTimeout>
  private handshakeTimer?: ReturnType<typeof setTimeout>
  onSnapshot: ((snapshot: UiSnapshot) => void) | null = null
  onStatus: ((status: string) => void) | null = null
  onConnection: ((connected: boolean) => void) | null = null

  constructor(private mode: TransportMode = import.meta.env.VITE_GRAPH_TRANSPORT ?? "auto") {}

  connect(url = "ws://127.0.0.1:48124") {
    if (this.transport) return
    clearTimeout(this.reconnectTimer)
    try {
      const transport = openTransport(this.mode, url, {
        receive: (batch) => {
          if (transport === this.transport) this.receive(batch)
        },
        status: (message) => this.onStatus?.(message),
        close: (error, reconnect) => {
          if (transport !== this.transport) return
          this.disconnect(error)
          if (reconnect) this.reconnectTimer = setTimeout(() => this.connect(url), RECONNECT_MS)
        },
      })
      this.transport = transport
      if (needsHello(transport)) {
        this.onStatus?.(`connecting to ${url}`)
        this.handshakeTimer = setTimeout(() => {
          this.disconnect(new GraphError("timeout", "Graph handshake timed out"))
          this.reconnectTimer = setTimeout(() => this.connect(url), RECONNECT_MS)
        }, TIMEOUT_MS)
      } else {
        this.start()
        pollDesktop(transport)
      }
    } catch (error) {
      this.disconnect(new GraphError("transport", String(error)))
    }
  }

  private start() {
    if (this.ready) return
    clearTimeout(this.handshakeTimer)
    this.ready = true
    const transport = this.transport
    void this.request("getSnapshot", {}).catch((error: Error) => {
      if (this.transport === transport) this.onStatus?.(error.message)
    })
    this.onConnection?.(true)
  }

  disconnect(error = new GraphError("offline", "service disconnected")) {
    this.ready = false
    clearTimeout(this.reconnectTimer)
    clearTimeout(this.handshakeTimer)
    const transport = this.transport
    this.transport = undefined
    transport?.close()
    if (this.active) this.queue.unshift(this.active)
    this.active = undefined
    for (const job of this.queue.splice(0)) {
      clearTimeout(job.timer)
      job.reject(error)
    }
    this.onConnection?.(false)
    this.onStatus?.(error.message)
  }

  private receive(batch: string[]) {
    if (!Array.isArray(batch)) return
    let latest: UiSnapshot | undefined
    let response: Success | GraphError | undefined
    for (const data of batch) {
      try {
        const message: ServerMessage = JSON.parse(data)
        if (message.type === "hello") {
          checkVersion(message.protocolVersion)
          this.start()
        } else if (this.ready && message.type === "event" && message.event === "snapshot") {
          latest = normalizeSnapshot(message.snapshot)
        } else if (message.type === "response" && this.active && this.active.id === message.id && !response) {
          if (message.ok === false) {
            const error = message.error
            response =
              typeof error === "string"
                ? new GraphError("service", error, message.id)
                : new GraphError(error.code, error.message, message.id)
          } else if (message.ok !== true || !(responseField(this.active.type) in message)) {
            response = new GraphError("response", "Unexpected graph response", message.id)
          } else {
            if ("snapshot" in message) {
              latest = normalizeSnapshot(message.snapshot)
              response = { ...message, snapshot: latest }
            } else if ("diagnostics" in message && typeof message.diagnostics === "string") {
              response = message
            } else if (
              "preview" in message &&
              typeof message.preview?.status === "string" &&
              (message.preview.image === null || typeof message.preview.image === "string")
            ) {
              response = message
            } else {
              response = new GraphError("response", "Invalid graph response", message.id)
            }
          }
        }
      } catch (error) {
        if (error instanceof GraphError && error.code === "protocol") {
          this.disconnect(error)
          return
        }
        console.warn("Ignoring invalid graph message", error)
      }
    }
    // Preserve IPC batching: publish the newest state before completing the command.
    if (latest) this.onSnapshot?.(latest)
    if (response && this.active) this.settle(this.active, response)
  }

  private settle(job: Job, result: Success | GraphError) {
    clearTimeout(job.timer)
    if (job === this.active) this.active = undefined
    else this.queue = this.queue.filter((item) => item !== job)
    if (result instanceof GraphError) job.reject(result)
    else job.resolve(result)
    this.sendNext()
  }

  private sendNext() {
    if (!this.transport || this.active) return
    const job = this.queue.shift()
    if (!job) return
    this.active = job
    // Portal-backed commands wait for the user to select a source or grant access.
    const interactive = job.type === "startScreenCast" || job.type === "createVirtualDisplay"
    job.timer = setTimeout(() => {
      this.settle(job, new GraphError("timeout", `Graph request timed out: ${job.type}`, job.id))
    }, interactive ? PORTAL_TIMEOUT_MS : TIMEOUT_MS)
    try {
      this.transport.send(job.data)
    } catch (error) {
      this.settle(job, new GraphError("transport", String(error), job.id))
    }
  }

  request<K extends UiCommand>(type: K, payload: Payload<K>): Promise<Reply<K>> {
    if (!this.ready) return Promise.reject(new GraphError("offline", "service is not connected"))
    const id = this.nextId++
    return new Promise<Reply<K>>((resolve, reject) => {
      const data = JSON.stringify({ ...payload, id, type })
      const key =
        (type === "moveNode" || type === "setVolume") && "node" in payload ? type + ":" + payload.node : undefined
      // Only compact adjacent unsent updates. Never cross an intervening command.
      const previous = this.queue.at(-1)
      if (key && previous?.key === key) {
        this.settle(previous, new GraphError("superseded", "Replaced by newer edit", previous.id))
      }
      if (this.queue.length >= MAX_QUEUED) {
        reject(new GraphError("busy", "Graph request queue is full", id))
        return
      }
      const job: Job = {
        id,
        type,
        data,
        key,
        reject,
        resolve: (message) => resolve(message as Reply<K>),
      }
      this.queue.push(job)
      this.sendNext()
    })
  }
}
