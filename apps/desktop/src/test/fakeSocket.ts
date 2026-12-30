import type { UiSnapshot } from "@/bridge/types"

export let socket: TestSocket
// Exercise the real GraphClient JSON path without opening a network connection.
export class TestSocket {
  static CONNECTING = 0
  static OPEN = 1
  readyState = TestSocket.OPEN
  static CLOSING = 2
  hello(protocolVersion = 1) {
    this.emit({ type: "hello", protocolVersion, backend: "test" })
  }
  onclose!: () => void
  onmessage!: (event: { data: string }) => void
  sent: Array<{ id: number; type: string; node?: string }> = []

  constructor() {
    // Expose the most recently opened test socket, including reconnects.
    // eslint-disable-next-line @typescript-eslint/no-this-alias
    socket = this
  }
  send(data: string) {
    this.sent.push(JSON.parse(data))
  }
  close() {
    this.readyState = 3
    this.onclose?.()
  }
  emit(message: unknown) {
    this.onmessage({ data: JSON.stringify(message) })
  }
  reply(result: UiSnapshot | string) {
    const id = this.sent.shift()!.id
    const body = typeof result === "string" ? { ok: false, error: result } : { ok: true, snapshot: result }
    this.emit({ type: "response", id, ...body })
  }
  publish(snapshot: UiSnapshot) {
    this.emit({ type: "event", event: "snapshot", snapshot })
  }
}
