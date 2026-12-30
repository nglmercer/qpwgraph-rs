import { MockTransport } from "./mockTransport"
import { GraphError } from "./errors"

export interface GraphTransport {
  send(data: string): void
  close(): void
}

type DesktopWindow = Window & {
  ipc?: { postMessage(message: string): void }
  receiveGraph?: (batch: string[]) => void
}

export type TransportMode = "auto" | "desktop" | "mock" | "ws"

interface TransportEvents {
  receive: (batch: string[]) => void
  close: (error: GraphError, reconnect: boolean) => void
  status: (message: string) => void
}

class DesktopTransport implements GraphTransport {
  private timer?: ReturnType<typeof setTimeout>

  constructor(
    private desktop: DesktopWindow,
    private ipc: NonNullable<DesktopWindow["ipc"]>,
    private events: TransportEvents,
  ) {
    desktop.receiveGraph = this.receive
    desktop.addEventListener("pagehide", this.onHide)
  }

  private onHide = () => this.events.close(new GraphError("offline", "service disconnected"), false)

  private receive = (batch: string[]) => {
    try {
      this.events.receive(batch)
    } finally {
      clearTimeout(this.timer)
      if (this.desktop.receiveGraph === this.receive) this.timer = setTimeout(this.poll, 32)
    }
  }

  poll = () => {
    try {
      this.ipc.postMessage("poll")
    } catch (error) {
      this.events.close(new GraphError("ipc", String(error)), false)
    }
  }

  send(data: string) {
    const params = JSON.parse(data)
    this.ipc.postMessage(JSON.stringify({ jsonrpc: "2.0", method: "graph", id: params.id, params }))
  }

  close() {
    clearTimeout(this.timer)
    if (this.desktop.receiveGraph === this.receive) delete this.desktop.receiveGraph
    this.desktop.removeEventListener("pagehide", this.onHide)
  }
}

class WsTransport implements GraphTransport {
  private socket: WebSocket

  constructor(url: string, events: TransportEvents) {
    this.socket = new WebSocket(url)
    this.socket.onmessage = (event) => events.receive([String(event.data)])
    this.socket.onerror = () => events.status("connection error")
    this.socket.onclose = () => events.close(new GraphError("offline", "socket disconnected"), true)
  }

  send(data: string) {
    this.socket.send(data)
  }

  close() {
    this.socket.onclose = null
    this.socket.onerror = null
    this.socket.onmessage = null
    if (this.socket.readyState < WebSocket.CLOSING) this.socket.close()
  }
}

export function openTransport(mode: TransportMode, url: string, events: TransportEvents) {
  const desktop = typeof window === "undefined" ? undefined : (window as DesktopWindow)
  const native =
    desktop?.ipc && (location.protocol === "remake-qpwgraph:" || location.hostname === "remake-qpwgraph.app")
  if (mode === "desktop" || (mode === "auto" && native)) {
    if (!native || !desktop?.ipc) throw new GraphError("ipc", "Desktop bridge unavailable")
    return new DesktopTransport(desktop, desktop.ipc, events)
  }
  if (mode === "mock") return new MockTransport((data) => events.receive([data]))
  return new WsTransport(url, events)
}

export function needsHello(transport: GraphTransport) {
  return transport instanceof WsTransport
}

export function pollDesktop(transport: GraphTransport) {
  if (transport instanceof DesktopTransport) transport.poll()
}
