import { bridgeWindow } from "@/test/bridgeWindow"
import { TestSocket, socket } from "@/test/fakeSocket"
import { afterEach, expect, it, vi } from "vitest"
import { GraphClient } from "./client"
import { mockSnapshot } from "./mock"

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

it("delivers desktop responses and graph events through the WebView bridge", async () => {
  vi.useFakeTimers()
  const { postMessage, requests, receive } = bridgeWindow()
  const client = new GraphClient()
  client.onSnapshot = vi.fn()
  client.connect("ws://localhost")
  const initial = requests().find(request => request.params.type === "getSnapshot")
  expect(initial).toMatchObject({ method: "graph", params: { type: "getSnapshot" } })
  const response = client.request("getSnapshot", {})
  expect(requests()).toHaveLength(1)
  const snapshot = mockSnapshot()

  const warn = vi.spyOn(console, "warn").mockImplementation(() => {})
  receive([
    JSON.stringify({ type: "response", id: initial.id, ok: true, snapshot }),
    "{invalid",
    JSON.stringify({ type: "event", event: "snapshot", snapshot: {} }),
  ])
  const next = requests().find(request => request.id !== initial.id)
  receive([
    JSON.stringify({ type: "response", id: next.id, ok: true, snapshot }),
    JSON.stringify({ type: "event", event: "snapshot", snapshot: { ...snapshot, backend: "newest" } }),
  ])
  await expect(response).resolves.toMatchObject({ ok: true })
  expect(client.onSnapshot).toHaveBeenCalledTimes(2)
  expect(client.onSnapshot).toHaveBeenLastCalledWith(expect.objectContaining({ backend: "newest" }))
  expect(warn).toHaveBeenCalledTimes(2)
  warn.mockRestore()
  vi.advanceTimersByTime(32)
  expect(postMessage).toHaveBeenLastCalledWith("poll")
  client.disconnect()
})

it("times out lost desktop requests and rejects outstanding requests on page hide", async () => {
  vi.useFakeTimers()
  bridgeWindow()
  const client = new GraphClient()
  client.connect("ws://localhost")

  const timedOut = expect(client.request("moveNode", { node: "n", x: 1, y: 2 })).rejects.toThrow("Graph request timed out: moveNode")
  // The initial snapshot times out first, then the move gets its own deadline.
  await vi.advanceTimersByTimeAsync(10000)
  await timedOut

  const closed = expect(client.request("getSnapshot", {})).rejects.toThrow("service disconnected")
  window.dispatchEvent(new Event("pagehide"))
  await closed
  expect(vi.getTimerCount()).toBe(0)
})

it("requires a matching hello and reconnects after socket loss", async () => {
  vi.useFakeTimers()
  vi.stubGlobal("WebSocket", TestSocket)
  const client = new GraphClient("ws")
  client.connect()
  expect(socket.sent).toHaveLength(0)
  socket.hello(2)
  expect(socket.readyState).toBe(3)
  expect(socket.sent).toHaveLength(0)
  client.connect()
  socket.hello()
  socket.reply(mockSnapshot())
  const first = socket
  const lost = client.request("getSnapshot", {})
  socket.close()
  await expect(lost).rejects.toMatchObject({ code: "offline" })
  vi.advanceTimersByTime(2000)
  expect(socket).not.toBe(first)
  socket.hello()
  expect(socket.sent).toHaveLength(1)
  client.disconnect()
})

it("keeps only the latest adjacent unsent volume and ignores unrelated replies", async () => {
  vi.stubGlobal("WebSocket", TestSocket)
  const client = new GraphClient("ws")
  client.connect()
  socket.hello()
  const old = client.request("setVolume", { node: "1", value: 0.2 })
  const latest = client.request("setVolume", { node: "1", value: 0.6 })
  await expect(old).rejects.toMatchObject({ code: "superseded" })
  socket.emit({ type: "response", id: 99, ok: false, error: "unknown" })
  expect(socket.sent).toHaveLength(1)
  socket.reply(mockSnapshot())
  expect(socket.sent).toMatchObject([{ type: "setVolume", value: 0.6 }])
  socket.reply("unsupported")
  await expect(latest).rejects.toThrow("unsupported")
  client.disconnect()
})

it("gives a queued edit its full response window after transmission", async () => {
  vi.useFakeTimers()
  vi.stubGlobal("WebSocket", TestSocket)
  const client = new GraphClient("ws")
  client.connect()
  socket.hello()
  const edit = client.request("moveNode", { node: "1", x: 2, y: 3 })
  vi.advanceTimersByTime(4900)
  socket.reply(mockSnapshot())
  vi.advanceTimersByTime(4900)
  socket.reply(mockSnapshot())
  await expect(edit).resolves.toMatchObject({ ok: true })
  client.disconnect()
})

it.each(["startScreenCast", "createVirtualDisplay"] as const)("waits for portal approval for %s", async type => {
  vi.useFakeTimers()
  vi.stubGlobal("WebSocket", TestSocket)
  const client = new GraphClient("ws")
  client.connect()
  socket.hello()
  socket.reply(mockSnapshot())
  const capture = type === "startScreenCast" ? client.request(type, { source: "monitor" }) : client.request(type, {})
  vi.advanceTimersByTime(30000)
  socket.reply(mockSnapshot())
  await expect(capture).resolves.toMatchObject({ ok: true })
  client.disconnect()
})
