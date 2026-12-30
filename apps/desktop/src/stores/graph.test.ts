import { createPinia } from "pinia"
import { afterEach, beforeEach, expect, it, vi } from "vitest"
import { mockSnapshot } from "@/bridge/mock"
import type { UiSnapshot } from "@/bridge/types"
import { useGraphStore } from "./graph"

// Adjacent ALSA namespace IDs that would be identical as JavaScript numbers.
const a = "144115188075855873"
const b = "144115188075855874"

function snapshot(ax = 80, bx = 520) {
  const data = mockSnapshot()
  data.nodes = [a, b].map((id, index) => {
    const node = data.nodes[index]
    const ports = node.ports.map((port) => ({ ...port, nodeId: id, portType: "MidiAlsa" }))
    return { ...node, id, nodeType: "AlsaMidi", x: id === a ? ax : bx, y: 360, ports }
  })
  return data
}

// Exercise the real GraphClient JSON path without opening a network connection.
class TestSocket {
  static CONNECTING = 0
  static OPEN = 1
  readyState = TestSocket.OPEN
  onopen!: () => void
  onmessage!: (event: { data: string }) => void
  sent: Array<{ id: number; type: string; node?: string }> = []

  constructor() { socket = this }
  send(data: string) { this.sent.push(JSON.parse(data)) }
  emit(message: unknown) { this.onmessage({ data: JSON.stringify(message) }) }
  reply(result: UiSnapshot | string) {
    const id = this.sent.shift()!.id
    const body = typeof result === "string" ? { ok: false, error: result } : { ok: true, snapshot: result }
    this.emit({ type: "response", id, ...body })
  }
  publish(snapshot: UiSnapshot) { this.emit({ type: "event", event: "snapshot", snapshot }) }
}

let socket: TestSocket
let graph: ReturnType<typeof useGraphStore>

beforeEach(() => {
  vi.stubGlobal("WebSocket", TestSocket)
  graph = useGraphStore(createPinia())
  graph.connectService("ws://example.invalid")
  socket.onopen()
  socket.reply(snapshot())
})

afterEach(() => {
  socket.readyState = 3
  vi.unstubAllGlobals()
})

it("keeps the whole group in place while the service acknowledges one move at a time", async () => {
  const first = graph.moveNode(a, 180, 360)
  const second = graph.moveNode(b, 620, 360)
  expect(socket.sent.map((request) => request.node)).toEqual([a, b])
  const partial = snapshot(180)
  partial.nodes[1].name = "Renamed endpoint"
  socket.reply(partial)
  await first
  expect(graph.nodeById(b)).toMatchObject({ name: "Renamed endpoint", x: 620, y: 360 })
  socket.reply(snapshot(180, 620))
  await second
  socket.publish(snapshot(190, 630))
  expect(graph.nodes.map((node) => node.x)).toEqual([190, 630])
})

it("keeps the latest drop when a previous move of the same node finishes", async () => {
  const first = graph.moveNode(a, 120, 360)
  const latest = graph.moveNode(a, 200, 360)
  socket.reply(snapshot(120))
  await first
  socket.publish(snapshot(120))
  expect(graph.nodeById(a)?.x).toBe(200)
  socket.reply(snapshot(200))
  await latest
})

it("restores the latest service coordinates if the move is rejected", async () => {
  const move = graph.moveNode(a, 200, 450)
  socket.publish(snapshot(105))
  expect(graph.nodeById(a)).toMatchObject({ x: 200, y: 450 })
  socket.reply("move rejected")
  await move
  expect(graph.nodeById(a)).toMatchObject({ x: 105, y: 360 })
  expect(graph.status).toContain("move rejected")
})

it("does not recreate a removed node or apply its failed move to a replacement", async () => {
  const move = graph.moveNode(a, 200, 450)
  const removed = snapshot()
  removed.nodes = removed.nodes.filter((node) => node.id !== a)
  socket.publish(removed)
  expect(graph.nodeById(a)).toBeUndefined()
  socket.reply("device gone")
  await move
  expect(graph.nodeById(a)).toBeUndefined()
  socket.publish(snapshot(45))
  expect(graph.nodeById(a)?.x).toBe(45)
})

it("keeps the zoom anchor fixed at the pointer or viewport center and respects limits", () => {
  graph.viewportWidth = 1000
  graph.viewportHeight = 600
  graph.panX = 80
  graph.panY = -20
  graph.zoomAt(2)
  expect([graph.panX, graph.panY, graph.zoom]).toEqual([-340, -340, 2])
  graph.zoomAt(4, 100, 200)
  expect([graph.panX, graph.panY, graph.zoom]).toEqual([-450, -475, 2.5])
  graph.zoomAt(0.01)
  expect(graph.zoom).toBe(0.35)
})
