import { afterEach, expect, it, vi } from "vitest"
import { GraphClient } from "./client"
import { mockSnapshot } from "./mock"

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

it("delivers desktop responses and graph events through the WebView bridge", async () => {
  vi.useFakeTimers()
  const postMessage = vi.fn()
  const desktop = { ipc: { postMessage }, receiveGraph: undefined as undefined | ((messages: string[]) => void) }
  vi.stubGlobal("window", Object.assign(new EventTarget(), desktop))
  vi.stubGlobal("location", { protocol: "remake-qpwgraph:" })
  const client = new GraphClient()
  client.onSnapshot = vi.fn()
  client.connect("ws://localhost")
  const initial = JSON.parse(postMessage.mock.calls[0][0])
  expect(initial).toMatchObject({ method: "graph", params: { type: "getSnapshot" } })
  const response = client.request("getSnapshot", {})
  const next = JSON.parse(postMessage.mock.calls[2][0])
  const snapshot = mockSnapshot()
  const bridge = window as unknown as typeof desktop
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {})
  bridge.receiveGraph!([
    JSON.stringify({ type: "response", id: initial.id, ok: true, snapshot }),
    "{invalid",
    JSON.stringify({ type: "event", event: "snapshot", snapshot: {} }),
    JSON.stringify({ type: "response", id: next.id, ok: true, snapshot }),
    JSON.stringify({ type: "event", event: "snapshot", snapshot: { ...snapshot, backend: "newest" } }),
  ])
  await expect(response).resolves.toMatchObject({ ok: true })
  expect(client.onSnapshot).toHaveBeenCalledTimes(1)
  expect(client.onSnapshot).toHaveBeenCalledWith(expect.objectContaining({ backend: "newest" }))
  expect(warn).toHaveBeenCalledTimes(2)
  warn.mockRestore()
  vi.advanceTimersByTime(32)
  expect(postMessage).toHaveBeenLastCalledWith("poll")
  client.disconnect()
})

it("times out lost desktop requests and rejects outstanding requests on page hide", async () => {
  vi.useFakeTimers()
  const postMessage = vi.fn()
  const desktop = Object.assign(new EventTarget(), { ipc: { postMessage } })
  vi.stubGlobal("window", desktop)
  vi.stubGlobal("location", { protocol: "remake-qpwgraph:" })
  const client = new GraphClient()
  client.connect("ws://localhost")

  const timedOut = expect(client.request("moveNode", {})).rejects.toThrow("Graph request timed out: moveNode")
  await vi.advanceTimersByTimeAsync(5000)
  await timedOut

  const closed = expect(client.request("getSnapshot", {})).rejects.toThrow("service disconnected")
  desktop.dispatchEvent(new Event("pagehide"))
  await closed
  expect(vi.getTimerCount()).toBe(0)
})
