import { expect, it, vi } from "vitest"
import * as fixtures from "./mock"
import { MockTransport } from "./mockTransport"
import { defaultRelayStatus, RELAY_DEFAULT_PORT } from "./relay"
import type { UiSnapshot } from "./types"

function client() {
  let id = 0
  const messages: unknown[] = []
  const transport = new MockTransport((data) => messages.push(JSON.parse(data)))
  async function request(type: string, payload = {}, ok = true) {
    messages.length = 0
    transport.send(JSON.stringify({ id: ++id, type, ...payload }))
    await Promise.resolve()
    expect(messages[0]).toMatchObject({ id, type: "response", ok })
    const response = messages[0] as { snapshot?: UiSnapshot; diagnostics?: string; preview?: unknown; error?: { message: string } }
    if (response.snapshot) {
      expect(messages.slice(1)).toEqual([{ type: "event", event: "snapshot", snapshot: response.snapshot }])
    } else {
      expect(messages).toHaveLength(1)
    }
    if (!ok) expect(response.error).toBeTruthy()
    return response
  }
  async function snapshot(type = "getSnapshot", payload = {}) {
    const { snapshot } = await request(type, payload)
    expect(snapshot).toBeDefined()
    return snapshot!
  }
  return { request, snapshot }
}

it("uses fresh Rust defaults and distinguishes demo controls from PipeWire MIDI", () => {
  const demo = fixtures.mockSnapshot()
  expect(demo.capabilities.relay).toBe(true)
  expect(demo.relay).toEqual({ ...defaultRelayStatus(), available: true })
  expect(RELAY_DEFAULT_PORT).toBe(48123)
  expect(demo.relay).toMatchObject({
    deviceName: "qpwgraph-rs",
    autoConnectTrusted: true,
    mode: "receiver",
    codec: "opus",
    frameMs: 10,
    transport: "auto",
    sendSource: "default-input",
    receiveSink: "default-output",
    playback: { enabled: true, gain: 1, muted: false, inputDbfs: 0, outputDbfs: 0, peakDbfs: 0 },
  })
  demo.relay.sendSources.length = 0
  expect(defaultRelayStatus().sendSources).toHaveLength(1)
  const realistic = fixtures.realisticMidiSnapshot()
  expect(realistic.nodes[0].audio).toEqual(demo.nodes[0].audio)
  for (const index of [2, 3]) {
    expect(demo.nodes[index].audio.volumeWritable).toBe(true)
    expect(realistic.nodes[index].audio).toMatchObject({
      volume: null,
      muted: null,
      volumeWritable: false,
      muteWritable: false,
    })
    expect(realistic.nodes[index].audio.meterPeak).toBe(0)
  }
})

it("round trips settings, node and audio edits without sharing state", async () => {
  const { request, snapshot } = client()
  const initial = await snapshot()
  expect(initial).toEqual(fixtures.mockSnapshot())
  await snapshot("moveNode", { node: "1", x: 12, y: 32 })
  await snapshot("setVolume", { node: "1", value: 99 })
  await snapshot("setMuted", { node: "1", muted: true })
  await snapshot("setNodeAppearance", { node: "1", customName: "  Mic ", color: "abc123", collapsed: true })
  await snapshot("saveConfig", { settings: { ...initial.settings, language: "es" } })
  const edited = await snapshot()
  expect(edited.nodes[0]).toMatchObject({
    x: 12,
    y: 32,
    customName: "Mic",
    customColor: "#abc123",
    collapsed: true,
    audio: { volume: 1.5, muted: true },
  })
  expect(edited.settings.language).toBe("es")
  expect((await request("getNodeDiagnostics", { node: "1" })).diagnostics).toContain("Mic")
  await request("setNodeAppearance", { node: "1", color: "bad", customName: "wrong" }, false)
  await request("moveNode", { node: "1", x: 30 }, false)
  await request("setMuted", { node: "missing", muted: true }, false)
  await request("invalidCommand", {}, false)
  expect(await snapshot()).toEqual(edited)
  expect(await client().snapshot()).toEqual(initial)
})

it("rejects invalid routing, restores named profiles and reconciles saved rules", async () => {
  const { request, snapshot } = client()
  const pair = { outputPort: "1", inputPort: "3" }
  const { links } = await snapshot("connect", pair)
  await request("connect", pair, false)
  await request("connect", { outputPort: "3", inputPort: "1" }, false)
  await request("connect", { outputPort: "1", inputPort: "6" }, false)
  const saved = await snapshot("snapshotPatchbay", { pinned: true })
  expect(saved.patchbayRules[0]).toMatchObject({ pinned: true, outputPort: "capture_FL", inputPort: "playback_FL" })
  await snapshot("setPatchbayDirectory", { path: "demo" })
  expect((await snapshot("savePatchbay")).patchbayPath).toBe("demo/default.qpwgraph")
  await snapshot("savePatchbayProfile", { name: "Studio" })
  await snapshot("disconnect", { link: links[0].id })
  expect((await snapshot()).patchbayRules).toEqual([])
  await snapshot("loadPatchbayProfile", { name: "Studio" })
  const active = await snapshot("setPatchbayActivated", { activated: true })
  expect(active.links[0]).toMatchObject(pair)
  expect(active.patchbayReconcile?.connected).toBe(1)
  await snapshot("setPatchbayRulePinned", { index: 0, pinned: false })
  const rule = {
    outputNode: "Audio Capture",
    inputNode: "Audio Playback",
    outputPort: "capture_FR",
    inputPort: "playback_FR",
  }
  await snapshot("addPatchbayRule", rule)
  await snapshot("setPatchbayRule", { ...rule, index: 1, inputPort: "playback_FL" })
  expect((await snapshot("removePatchbayRule", { index: 0 })).patchbayRules[0]).toMatchObject({
    index: 0,
    inputPort: "playback_FL",
    outputPort: "capture_FR",
  })
  expect((await snapshot("loadPatchbay")).patchbayRules[0].pinned).toBe(true)
  expect((await request("getPatchbayDiagnostics")).diagnostics).toContain("capture_FL")
  await request("loadPatchbay", { path: "missing" }, false)
  await request("removePatchbayRule", { index: -1 }, false)
})

it("creates routable effect nodes and removes incident links", async () => {
  const { request, snapshot } = client()
  await request("createEffect", { effectId: "missing" }, false)
  const graph = await snapshot("createEffect", { effectId: "builtin.gain", x: 25, y: 75 })
  const { instanceId, nodeId } = graph.effectInstances[0]
  const node = graph.nodes.find((item) => item.id === nodeId)!
  expect(node).toMatchObject({ x: 25, y: 75, nodeType: "Effect" })
  await snapshot("connect", { outputPort: "1", inputPort: node.ports[0].id })
  await snapshot("setEffectEnabled", { instanceId, enabled: false })
  await snapshot("setEffectParameter", { instanceId, parameter: "gain-db", value: -8 })
  await request("setEffectParameter", { instanceId, parameter: "bad", value: 5 }, false)
  expect((await snapshot()).effectInstances[0]).toMatchObject({ enabled: false, parameters: { "gain-db": -8 } })
  expect((await request("getEffectDiagnostics", { instanceId })).diagnostics).toContain("gain-db")
  const removed = await snapshot("removeEffect", { instanceId })
  expect(removed.nodes).toEqual(fixtures.mockSnapshot().nodes)
  expect(removed.links).toEqual([])
  expect(removed.effectInstances).toEqual([])
})

it("simulates recorder time, save, discard and recovery entirely in memory", async () => {
  const { request, snapshot } = client()
  const now = vi.spyOn(Date, "now").mockReturnValue(1000)
  try {
    const recorder = (await snapshot("createRecorder")).recorders[0].id
    await request("stopRecording", { recorder }, false)
    await snapshot("startRecording", { recorder })
    now.mockReturnValue(2000)
    const stopped = await snapshot("stopRecording", { recorder })
    await request("removeRecorder", { recorder }, false)
    expect(stopped.recorders[0]).toMatchObject({ state: "Unsaved", elapsedFrames: 48000 })
    expect((await snapshot("saveRecording", { recorder, path: "demo.wav" })).recorders[0].finalPath).toBe("demo.wav")
    await snapshot("startRecording", { recorder })
    await snapshot("stopRecording", { recorder })
    expect((await snapshot("discardRecording", { recorder })).recorders[0].state).toBe("Idle")
    await snapshot("removeRecorder", { recorder })
  } finally {
    now.mockRestore()
  }
})

it.each(["saveRecoveredRecording", "discardRecoveredRecording"])(
  "handles %s from a recovery fixture",
  async (action) => {
    const initial = fixtures.mockSnapshot()
    initial.recoveredRecordings.push({
      path: "take.wav.tmp",
      sampleRate: 48000,
      channels: 2,
      frames: 48000,
      fileBytes: 384044,
    })
    const factory = vi.spyOn(fixtures, "mockSnapshot").mockReturnValueOnce(initial)
    try {
      const { snapshot, request } = client()
      expect((await snapshot(action, { index: 0, path: "take.wav" })).recoveredRecordings).toEqual([])
      await request(action, { index: 0, path: "take.wav" }, false)
    } finally {
      factory.mockRestore()
    }
  },
)

it("models display, capture and video filter lifecycles with preview responses", async () => {
  const { request, snapshot } = client()
  await snapshot("createVirtualDisplay")
  const capture = await snapshot("startScreenCast", { source: "virtual" })
  expect(capture.screenCast.state).toBe("Active")
  const { instanceId } = (await snapshot("createVideoFilter", { filterId: "scale", scale: [640, 480] })).videoFilters[0]
  expect((await request("getVideoPreview", { target: instanceId })).preview).toEqual({ image: null, status: "idle" })
  expect((await request("getVideoPreview", { target: "camera:7" }, false)).error?.message).toContain("unsupported")
  expect((await snapshot("setVideoFilterEnabled", { instanceId, enabled: false })).videoFilters[0].enabled).toBe(false)
  await snapshot("removeVideoFilter", { instanceId })
  await snapshot("stopScreenCast")
  const stopped = await snapshot("stopVirtualDisplay")
  expect(stopped.virtualDisplay.active).toBe(false)
  expect(stopped.nodes).toEqual(fixtures.mockSnapshot().nodes)
})

it("simulates host, discovery, enrollment and playback locally", async () => {
  const { request, snapshot } = client()
  const host = await snapshot("startRelayHost", {
    deviceName: "Studio",
    pin: "",
    port: 48123,
    codec: "pcm",
    frameMs: 20,
    transport: "wifi",
    autoConnectTrusted: true,
  })
  expect(host.relay.hostActive).toBe(true)
  await snapshot("stopRelayHost")
  await snapshot("cancelRelayConnect")
  const peer = (await snapshot("startRelayDiscovery")).relay.peers[0]
  for (const action of ["rejectRelayEnrollment", "acceptRelayEnrollment"]) {
    const { relay } = await snapshot("connectRelay", { target: peer.address, pin: "123456" })
    await request(action, { transactionId: "bad" }, false)
    const resolved = await snapshot(action, { transactionId: relay.pendingEnrollment!.transactionId })
    expect(resolved.relay.sessions[0].trusted).toBe(action === "acceptRelayEnrollment")
    await snapshot("disconnectRelay", { session: relay.sessions[0].id })
  }
  expect((await snapshot("removeRelayTrustedPeer", { peerId: peer.id })).relay.trustedPeers).toEqual([])
  await snapshot("stopRelayDiscovery")
  await snapshot("setRelaySendSource", { source: "manual" })
  await snapshot("setRelayReceiveSink", { sink: "output:2" })
  await snapshot("setRelayPlaybackEnabled", { enabled: false })
  await snapshot("setRelayPlaybackMuted", { muted: true })
  await snapshot("setRelayPlaybackGain", { gain: 3 })
  expect((await snapshot()).relay).toMatchObject({
    sendSource: "manual",
    receiveSink: "output:2",
    playback: { enabled: false, muted: true, gain: 2 },
  })
})

it("drops queued responses on close and rejects further sends", async () => {
  const receive = vi.fn()
  const transport = new MockTransport(receive)
  transport.send(JSON.stringify({ id: 1, type: "getSnapshot" }))
  transport.close()
  await Promise.resolve()
  expect(receive).not.toHaveBeenCalled()
  expect(() => transport.send("{}")).toThrow(/closed/)
})
