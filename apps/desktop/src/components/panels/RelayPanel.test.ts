// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils"
import { createPinia, setActivePinia } from "pinia"
import { nextTick } from "vue"
import { afterEach, describe, expect, it, vi } from "vitest"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { GraphClient } from "@/bridge/client"
import { mockSnapshot } from "@/bridge/mock"
import RelayPanel from "./RelayPanel.vue"

enableAutoUnmount(afterEach)

function setup() {
  const pinia = createPinia()
  setActivePinia(pinia)
  const app = useAppStore()
  const graph = useGraphStore()
  const client = new GraphClient()
  vi.spyOn(client, "connect").mockImplementation(() => client.onConnection?.(true))
  graph.connectService(undefined, () => client)
  const snapshot = mockSnapshot()
  function publish() {
    client.onSnapshot!(structuredClone(snapshot))
    return nextTick()
  }
  publish()
  const notify = vi.spyOn(app, "notifyError").mockImplementation(() => {})
  const panel = mount(RelayPanel, { global: { plugins: [pinia] } })

  function button(label: string) {
    const match = panel.findAll("button").find((node) => node.text() === label)
    if (!match) throw new Error(`Button missing: ${label}`)
    return match
  }

  return { panel, button, graph, app, notify, relay: snapshot.relay, publish }
}

describe("RelayPanel", () => {
  it("validates the receiver before sending typed host and advanced settings", async () => {
    const { panel, graph, app, button } = setup()
    const start = vi.spyOn(graph, "startRelayHost").mockResolvedValue()
    await button(app.t("relay.tab_advanced")).trigger("click")
    const [codec, duration, transport] = panel.findAll("select")
    await codec.setValue("pcm")
    await duration.setValue("20")
    await transport.setValue("wifi")
    await button(app.t("relay.mode_receiver")).trigger("click")
    const [name, pin, port] = panel.findAll("input")
    const host = button(app.t("relay.start_host"))
    await name.setValue("   ")
    expect(host.element.disabled).toBe(true)
    await name.setValue(" Mixer ")
    await pin.setValue("12345")
    expect(host.element.disabled).toBe(true)
    await pin.setValue("00123456")
    expect(port.attributes("inputmode")).toBe("numeric")
    for (const invalid of ["", " ", "-1", "0.5", "3e4", "65536", "99999"]) {
      await port.setValue(invalid)
      expect(port.attributes("aria-invalid")).toBe("true")
      expect(panel.text()).toContain(app.t("relay.invalid_port"))
      expect(host.element.disabled).toBe(true)
      await host.trigger("click")
    }
    expect(start).not.toHaveBeenCalled()
    await port.setValue("65535")
    await host.trigger("click")
    expect(start).toHaveBeenCalledWith({
      deviceName: "Mixer",
      pin: "00123456",
      port: 65535,
      codec: "pcm",
      frameMs: 20,
      transport: "wifi",
      autoConnectTrusted: graph.snapshot.relay.autoConnectTrusted,
    })
    await flushPromises()
    await pin.setValue("")
    await port.setValue("0")
    await host.trigger("click")
    expect(start).toHaveBeenLastCalledWith(expect.objectContaining({ port: 0, pin: "" }))
  })

  it("accepts host:port and QR targets, with QR PIN precedence and stored credentials", async () => {
    const { panel, graph, app, button } = setup()
    const connect = vi.spyOn(graph, "connectRelay").mockResolvedValue()
    const [address, pin] = panel.findAll("input")
    const submit = button(app.t("relay.connect"))
    for (const invalid of [
      "",
      "host",
      "host:0",
      "host:65536",
      "host:1.2",
      "host:abc",
      "http://host:12",
      "bad host:12",
      "qpw-relay://host:12?pin=12345",
      "qpw-relay://host:12?pinEncoded=abc%FF123",
    ]) {
      await address.setValue(invalid)
      expect(submit.element.disabled).toBe(true)
    }
    await address.setValue(" studio.local:48123 ")
    await pin.setValue("01234")
    expect(submit.element.disabled).toBe(true)
    await pin.setValue("")
    await submit.trigger("click")
    expect(connect).toHaveBeenCalledWith("studio.local:48123", "", "emitter")
    await flushPromises()
    await pin.setValue("123456")
    await address.setValue("qpw-relay://[::1]:48123/?pinEncoded=abc%26def%3F%25")
    await submit.trigger("click")
    expect(connect).toHaveBeenLastCalledWith("[::1]:48123", "abc&def?%", "emitter")
    expect(address.element.value).toBe("[::1]:48123")
    await flushPromises()
    await address.setValue("qpw-relay://studio:48123?pin=abc%26def")
    await submit.trigger("click")
    expect(connect).toHaveBeenLastCalledWith("studio:48123", "abc%26def", "emitter")
  })

  it("syncs pristine fields and protects unsubmitted edits across snapshots and tabs", async () => {
    const { panel, app, button, relay, publish } = setup()
    await button(app.t("relay.mode_receiver")).trigger("click")
    const [name, pin, port] = panel.findAll("input")
    await name.setValue("Draft")
    await pin.setValue("000012")
    Object.assign(relay, { deviceName: "Remote", hostPin: "654321", hostPort: 4567 })
    await publish()
    expect(name.element.value).toBe("Draft")
    expect(pin.element.value).toBe("000012")
    expect(port.element.value).toBe("4567")
    relay.hostActive = true
    relay.deviceName = "Draft"
    await publish()
    expect(pin.element.value).toBe("654321")
    expect(pin.element.disabled).toBe(true)
    relay.deviceName = "Updated"
    await publish()
    await button(app.t("relay.tab_advanced")).trigger("click")
    await button(app.t("relay.mode_receiver")).trigger("click")
    expect(panel.get("input").element.value).toBe("Updated")
  })

  it("selects peers locally and gates graph commands while disconnected or switching", async () => {
    const { panel, graph, app, button, relay, publish } = setup()
    const cancel = vi.spyOn(graph, "cancelRelayConnect").mockResolvedValue()
    relay.peers = [
      { id: "one", name: "Mixer", address: "studio:48123", kind: "linux", trusted: true, connected: false },
    ]
    await publish()
    await button(app.t("relay.mode_receiver")).trigger("click")
    await panel
      .findAll("button")
      .find((node) => node.text().includes("Mixer"))!
      .trigger("click")
    expect(panel.get("input").element.value).toBe("studio:48123")
    graph.connected = false
    await publish()
    expect(button(app.t("relay.connect")).element.disabled).toBe(true)
    expect(button(app.t("relay.start_discovery")).element.disabled).toBe(true)
    expect(panel.get("select").element.disabled).toBe(true)
    graph.connected = true
    relay.directionSwitch = {
      from: "receiver",
      target: "emitter",
      generation: 1,
      pendingSessions: [],
      resolvedSessions: [],
    }
    await publish()
    expect(button(app.t("relay.connect")).element.disabled).toBe(true)
    relay.connecting = { session: "1", target: "studio:48123", trusted: true }
    await publish()
    await button(app.t("app.cancel")).trigger("click")
    expect(cancel).toHaveBeenCalledOnce()
  })

  it("routes endpoint choices, playback controls and enrollment to their graph actions", async () => {
    const { panel, graph, app, button, relay, publish } = setup()
    const source = vi.spyOn(graph, "setRelaySendSource").mockResolvedValue()
    const gain = vi.spyOn(graph, "setRelayPlaybackGain").mockResolvedValue()
    const accept = vi.spyOn(graph, "acceptRelayEnrollment").mockResolvedValue()
    relay.sendSources.push({ id: "input:1", name: "Mic", description: "Front jack" })
    relay.pendingEnrollment = { transactionId: "42", peerId: "one", peerName: "Mixer", peerAddress: "studio:1234" }
    await publish()
    await panel.get("select").setValue("input:1")
    expect(source).toHaveBeenCalledWith("input:1")
    relay.sendSource = "input:1"
    await publish()
    expect(panel.text()).toContain("Front jack")
    await button(app.t("relay.enrollment_accept")).trigger("click")
    expect(accept).toHaveBeenCalledWith("42")
    relay.playback.state = "waitingForSink"
    await publish()
    await button(app.t("relay.mode_receiver")).trigger("click")
    expect(panel.text()).toContain(app.t("relay.playback_state.waiting_for_sink"))
    await panel.get("input[type=range]").setValue("1.23")
    expect(gain).toHaveBeenCalledWith(1.23)
  })

  it("keeps unrelated requests independent and locks duplicate operations until settlement", async () => {
    const { graph, app, button, relay, publish } = setup()
    let finish!: () => void
    const discovery = vi.spyOn(graph, "startRelayDiscovery").mockReturnValue(
      new Promise<void>((resolve) => {
        finish = resolve
      }),
    )
    const forget = vi.spyOn(graph, "removeRelayTrustedPeer").mockResolvedValue()
    relay.trustedPeers = [{ peerId: "a", name: "Studio", address: "studio:1234" }]
    await publish()
    const discover = button(app.t("relay.start_discovery"))
    await discover.trigger("click")
    await discover.trigger("click")
    expect(discovery).toHaveBeenCalledOnce()
    await button(app.t("relay.forget")).trigger("click")
    await flushPromises()
    expect(forget).toHaveBeenCalledWith("a")
    expect(discover.element.disabled).toBe(true)
    finish()
    await flushPromises()
    expect(discover.element.disabled).toBe(false)
  })

  it.each([
    ["Connection refused (os error 111)", "relay.error_tcp_refused"],
    ["No route to host (os error 113)", "relay.error_no_route"],
    ["ADB transport requires a localhost forwarding target", "relay.error_adb_requires_localhost"],
    ["unexpected failure", "relay.error"],
  ] as const)("reports %s only via notifyError", async (error, key) => {
    const { panel, app, graph, button, notify } = setup()
    const status = graph.status
    vi.spyOn(graph, "connectRelay").mockRejectedValue(new Error(error))
    await panel.get("input").setValue("studio:48123")
    await button(app.t("relay.connect")).trigger("click")
    await flushPromises()
    expect(notify).toHaveBeenCalledExactlyOnceWith(app.t(key, { target: "studio:48123", error }))
    expect(graph.status).toBe(status)
    expect(panel.text()).not.toContain(error)
    expect(button(app.t("relay.connect")).element.disabled).toBe(false)
  })
})
