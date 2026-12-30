// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest"
import { GraphClient } from "@/bridge/client"
import { createPinia } from "pinia"
import { nextTick } from "vue"
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"
import GraphCanvas from "./GraphCanvas.vue"
import Minimap from "./Minimap.vue"

enableAutoUnmount(afterEach)
afterEach(() => {
  vi.unstubAllGlobals()
  document.body.replaceChildren()
})

async function canvas() {
  vi.stubGlobal("ResizeObserver", class {
    constructor(private callback: (entries: { contentRect: { width: number; height: number } }[]) => void) {}
    observe() {
      this.callback([{ contentRect: { width: 1000, height: 800 } }])
    }
    disconnect() {}
  })
  const pinia = createPinia()
  const graph = useGraphStore(pinia)
  const app = useAppStore(pinia)
  const client = new GraphClient("mock")
  graph.connectService(undefined, () => client)
  await flushPromises()
  const wrapper = mount(GraphCanvas, { attachTo: document.body, global: { plugins: [pinia] } })
  await nextTick()
  return { graph, app, wrapper, publish: client.onSnapshot! }
}

async function pointer(target: EventTarget, type: string, options: MouseEventInit = {}, id = 1) {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, ...options })
  Object.defineProperty(event, "pointerId", { value: id })
  target.dispatchEvent(event)
  await nextTick()
}

const source = '[title="capture_FL"]'
const sink = '[title="playback_FL"]'
const pending = 'path[stroke-dasharray]'

it("uses snapshot appearance and moves both SVG paths to hidden header anchors", async () => {
  const { wrapper, graph, app } = await canvas()
  await graph.connectPorts("1", "3")
  await graph.setNodeAppearance("1", "Monitor", "#ffffff", true)
  await nextTick()
  expect(wrapper.text()).toContain("Monitor")
  expect(wrapper.find(source).exists()).toBe(false)
  const paths = wrapper.findAll("path")
  expect(paths).toHaveLength(2)
  expect(paths[0].attributes("d")).toEqual(paths[1].attributes("d"))
  expect(paths[0].attributes("d")).toMatch(/^M 313.5 121 /)
  app.thumbnailView = true
  await nextTick()
  expect(wrapper.get("path").attributes("d")).toMatch(/530.5 121$/)
  app.searchText = "monitor"
  await nextTick()
  expect(wrapper.find("path").exists()).toBe(false)
})

it("ignores other pointer IDs and cancels the local connection when its port disappears", async () => {
  const { wrapper, graph, publish } = await canvas()
  await pointer(wrapper.get(source).element, "pointerdown")
  await pointer(wrapper.get(sink).element, "pointerup", {}, 2)
  expect(wrapper.find(pending).exists()).toBe(true)
  const next = structuredClone(graph.snapshot)
  next.nodes[0].ports.shift()
  publish(next)
  await nextTick()
  expect(wrapper.find(pending).exists()).toBe(false)
  expect(wrapper.classes()).not.toContain("cursor-crosshair")
  expect(graph.links).toHaveLength(0)
})

it("connects Unknown to audio in advanced mode and retains history after failed undo", async () => {
  const { wrapper, graph, app, publish } = await canvas()
  const next = structuredClone(graph.snapshot)
  next.nodes[0].ports[0].portType = "Unknown"
  publish(next)
  await nextTick()
  await pointer(wrapper.get(sink).element, "pointerdown")
  await pointer(wrapper.get(source).element, "pointerup")
  await flushPromises()
  expect(graph.links).toMatchObject([{ outputPort: "1", inputPort: "3" }])
  expect(app.undoStack).toHaveLength(1)
  vi.spyOn(graph, "disconnectLink").mockResolvedValueOnce(false)
  await app.undo()
  expect(app.undoStack).toHaveLength(1)
  await app.undo()
  expect(graph.links).toHaveLength(0)
  await app.redo()
  expect(graph.links).toHaveLength(1)
})

it("records only successful links from a partial easy drop", async () => {
  const { wrapper, graph, app } = await canvas()
  app.connectMode = "easy"
  await nextTick()
  const notifyError = vi.fn()
  Object.assign(app, { notifyError })
  const connect = graph.connectPorts
  vi.spyOn(graph, "connectPorts").mockImplementation(async (outputPort, inputPort) => {
    if (outputPort === "2") return false
    return connect(outputPort, inputPort)
  })
  await pointer(wrapper.get('[data-graph-node="1"]').element, "pointerdown")
  await pointer(wrapper.get('[data-graph-node="2"]').element, "pointerup")
  await flushPromises()
  expect(notifyError).toHaveBeenCalledOnce()
  expect(graph.links).toHaveLength(1)
  await app.undo()
  expect(graph.links).toHaveLength(0)
  await app.redo()
  expect(graph.connectPorts).toHaveBeenCalledTimes(3)
})

it("finishes node drags in capture phase over a port and cancels on blur", async () => {
  const { wrapper, graph, app } = await canvas()
  const header = wrapper.get("header").element
  const record = vi.spyOn(app, "recordNodeMoves").mockResolvedValue(1)
  await pointer(header, "pointerdown")
  await pointer(wrapper.get(sink).element, "pointerup", { clientX: 50, clientY: 25 })
  expect(record).toHaveBeenCalledWith([{ id: "1", x: 80, y: 100 }], [{ id: "1", x: 130, y: 125 }], expect.any(Function))
  await pointer(header, "pointerdown")
  window.dispatchEvent(new Event("blur"))
  await pointer(window, "pointerup", { clientX: 80 })
  expect(record).toHaveBeenCalledOnce()
  expect(graph.links).toHaveLength(0)
})

it("routes wheel, additive selection and captured minimap movement through store actions", async () => {
  const { wrapper, graph, app } = await canvas()
  const panBy = vi.fn()
  const setPan = vi.fn()
  const setNodes = vi.fn()
  Object.assign(graph, { panBy, setPan, setNodes })
  await wrapper.trigger("wheel", { deltaX: 10, deltaY: 30 })
  expect(panBy).toHaveBeenCalledWith(-10, -30)
  graph.selectNode(graph.nodes[3])
  await pointer(wrapper.element, "pointerdown", { shiftKey: true })
  await pointer(window, "pointerup", { clientX: 180, clientY: 200 })
  expect(setNodes).toHaveBeenCalledWith(new Set(["4", "1"]))
  app.showMinimap = true
  await nextTick()
  const mini = wrapper.getComponent(Minimap).element
  const capture = vi.fn()
  Object.assign(mini, { setPointerCapture: capture, hasPointerCapture: () => true })
  await pointer(mini, "pointerdown")
  await pointer(mini, "pointermove", { buttons: 1, clientX: 200 })
  expect(capture).toHaveBeenCalledWith(1)
  expect(setPan).toHaveBeenCalledTimes(2)
})

it("reroutes only mutable live links and undoes the replacement as one change", async () => {
  const { graph, app, wrapper } = await canvas()
  await graph.connectPorts("1", "3")
  await nextTick()
  const atInput = { clientX: graph.panX + 531, clientY: graph.panY + 199 }
  await pointer(wrapper.get("path").element, "pointerdown", atInput)
  expect(wrapper.find(pending).exists()).toBe(true)
  await graph.disconnectLink(graph.links[0].id)
  await nextTick()
  expect(wrapper.find(pending).exists()).toBe(false)
  await graph.connectPorts("1", "3")
  await graph.setPatchbayRulePinned(0, true)
  await nextTick()
  await pointer(wrapper.get("path").element, "pointerdown", atInput)
  await pointer(wrapper.get('[title="playback_FR"]').element, "pointerup")
  await flushPromises()
  expect(graph.links).toMatchObject([{ outputPort: "1", inputPort: "4" }])
  await app.undo()
  expect(graph.links).toMatchObject([{ outputPort: "1", inputPort: "3", patchbayPinned: true }])
  expect(graph.snapshot.patchbayRules).toMatchObject([{ inputPort: "playback_FL", pinned: true }])
  await app.redo()
  expect(graph.links).toMatchObject([{ outputPort: "1", inputPort: "4" }])
})

it("allows connecting distinct ports on the same node manually in advanced mode", async () => {
  const { graph, app, wrapper } = await canvas()
  await graph.createEffect(graph.snapshot.effectDescriptors[0].id)
  await nextTick()
  const effect = graph.snapshot.effectInstances[0]
  const ports = graph.nodeById(effect.nodeId)!.ports
  const output = ports.find(port => port.direction === "Source")!
  const input = ports.find(port => port.direction === "Sink")!
  const node = wrapper.get(`[data-graph-node="${effect.nodeId}"]`)
  app.connectMode = "easy"
  await nextTick()
  const automatic = node.findAll('[title="Automatic"]')
  expect(automatic).toHaveLength(2)
  await pointer(automatic[1].element, "pointerdown")
  await pointer(automatic[0].element, "pointerup")
  expect(graph.links).toHaveLength(0)
  app.connectMode = "advanced"
  await nextTick()
  await pointer(node.get(`[title="${output.name}"]`).element, "pointerdown")
  await pointer(node.get(`[title="${input.name}"]`).element, "pointerup")
  await flushPromises()
  expect(graph.links).toMatchObject([{ outputPort: output.id, inputPort: input.id }])
  await app.undo()
  expect(graph.links).toHaveLength(0)
})

it("restores the original volume and mute values on undo", async () => {
  const { graph, app, wrapper } = await canvas()
  await wrapper.get("input").setValue("0.5")
  await wrapper.get('img[alt="mute"]').trigger("click")
  await flushPromises()
  expect(app.undoStack).toHaveLength(2)
  expect(graph.nodes[0].audio).toMatchObject({ volume: 0.5, muted: true })
  await app.undo()
  await app.undo()
  expect(graph.nodes[0].audio).toMatchObject({ volume: 1, muted: false })
})

it("requires connect-through for advanced body drops and creates only the first pair", async () => {
  const { graph, app, wrapper } = await canvas()
  const target = wrapper.get('[data-graph-node="2"]').element
  await pointer(wrapper.get(source).element, "pointerdown")
  await pointer(target, "pointerup")
  expect(graph.links).toHaveLength(0)
  app.connectThrough = true
  await pointer(wrapper.get(source).element, "pointerdown")
  await pointer(target, "pointerup")
  await flushPromises()
  expect(graph.links).toMatchObject([{ outputPort: "1", inputPort: "3" }])
})

it("coalesces moves, renders the last offset and discards a cancelled frame", async () => {
  const { wrapper, app } = await canvas()
  const request = vi.fn<(callback: FrameRequestCallback) => number>(() => 5)
  const cancel = vi.fn()
  vi.stubGlobal("requestAnimationFrame", request)
  vi.stubGlobal("cancelAnimationFrame", cancel)
  await pointer(wrapper.get("header").element, "pointerdown")
  await pointer(window, "pointermove", { buttons: 1, clientX: 20 })
  await pointer(window, "pointermove", { buttons: 1, clientX: 45 })
  expect(request).toHaveBeenCalledOnce()
  request.mock.calls[0][0](0)
  await nextTick()
  expect(wrapper.get("article").attributes("style")).toContain("translate(125px, 100px)")
  await pointer(window, "pointermove", { buttons: 1, clientX: 50 })
  await pointer(window, "pointercancel")
  expect(cancel).toHaveBeenCalledWith(5)
  expect(wrapper.get("article").attributes("style")).toContain("translate(80px, 100px)")
  expect(app.undoStack).toHaveLength(0)
})

it("switches between a precise port row and whole-node stereo connections", async () => {
  const { wrapper, graph, app } = await canvas()
  const right = wrapper.get('[title="capture_FR"]').element.parentElement!
  const left = wrapper.get(sink).element.parentElement!
  await pointer(right, "pointerdown")
  await pointer(left, "pointerup")
  await flushPromises()
  expect(graph.links).toMatchObject([{ outputPort: "2", inputPort: "3" }])
  await app.undo()
  await app.action("toggle-connect-mode")
  expect(app.settingsPayload().connectMode).toBe("easy")
  app.languageCode = "es"
  await nextTick()
  expect(wrapper.text()).not.toMatch(/_(FL|FR)/)
  const automatic = wrapper.findAll('[data-graph-node="1"] [title="Automático"], [data-graph-node="2"] [title="Automático"]')
  expect(automatic).toHaveLength(2)
  await pointer(automatic[0].element, "pointerdown")
  await pointer(automatic[1].element, "pointerup")
  await flushPromises()
  expect(graph.links).toMatchObject([{ outputPort: "1", inputPort: "3" }, { outputPort: "2", inputPort: "4" }])
  await app.undo()
  expect(graph.links).toHaveLength(0)
  await app.action("toggle-connect-mode")
  expect(app.settingsPayload().connectMode).toBe("advanced")
})

it("selects and deletes the whole automatic route and restores both channels on undo", async () => {
  const { wrapper, graph, app } = await canvas()
  await graph.connectPorts("1", "3", true)
  await graph.connectPorts("2", "4")
  graph.selectLink(graph.links[1])
  app.connectMode = "easy"
  await nextTick()
  expect(wrapper.findAll('path[stroke-linecap="round"]')).toHaveLength(1)
  expect(wrapper.get('path[stroke-linecap="round"]').attributes("stroke-width")).toBe("3")
  await pointer(wrapper.get('path[stroke="transparent"]').element, "pointerdown")
  await app.action("delete-selection")
  expect(graph.links).toHaveLength(0)
  expect(app.undoStack).toHaveLength(1)
  await app.undo()
  expect(graph.links).toHaveLength(2)
  expect(graph.links[0].patchbayPinned).toBe(true)
  await app.action("toggle-connect-mode")
  expect(wrapper.findAll('path[stroke-linecap="round"]')).toHaveLength(2)
  expect(wrapper.find(source).exists()).toBe(true)
  await app.redo()
  expect(graph.links).toHaveLength(0)
})

it.each([["capture_FR", "2"], ["playback_FR", "1"]])(
  "preserves the selected channel on a connect-through drop from %s",
  async (port, target) => {
    const { wrapper, graph, app } = await canvas()
    app.connectThrough = true
    await pointer(wrapper.get('[title="' + port + '"]').element, "pointerdown")
    await pointer(wrapper.get('[data-graph-node="' + target + '"]').element, "pointerup")
    await flushPromises()
    expect(graph.links).toMatchObject([{ outputPort: "2", inputPort: "4" }])
  },
)

it("settles a header drop beside visible nodes only when repulsion is enabled", async () => {
  const { wrapper, graph, app } = await canvas()
  const header = wrapper.get("header").element
  const drop = async () => {
    await pointer(header, "pointerdown")
    await pointer(window, "pointerup", { clientX: 440 })
    await flushPromises()
  }
  await drop()
  expect(graph.nodes[0].y).toBeGreaterThanOrEqual(0)
  expect(graph.nodes[0]).not.toMatchObject({ x: 520, y: 100 })
  expect(graph.nodes[1]).toMatchObject({ x: 520, y: 100 })
  await app.undo()
  expect(graph.nodes[0]).toMatchObject({ x: 80, y: 100 })
  app.repelOverlaps = false
  await drop()
  expect(graph.nodes[0]).toMatchObject({ x: 520, y: 100 })
})

it("connects one pair on an advanced header drop with connect-through enabled", async () => {
  const { wrapper, graph, app } = await canvas()
  app.connectThrough = true
  const target = wrapper.get('[data-graph-node="2"]').element
  Object.defineProperty(document, "elementsFromPoint", { configurable: true, value: () => [target] })
  try {
    await pointer(wrapper.get("header").element, "pointerdown")
    await pointer(window, "pointerup", { clientX: 440 })
    await flushPromises()
    expect(graph.links).toMatchObject([{ outputPort: "1", inputPort: "3" }])
    expect(graph.nodes[0]).toMatchObject({ x: 80, y: 100 })
  } finally {
    Reflect.deleteProperty(document, "elementsFromPoint")
  }
})

it("distinguishes signal, silence and missing readings at full volume", async () => {
  const { wrapper, graph, publish } = await canvas()
  const node = wrapper.get('[data-graph-node="1"]')
  const next = structuredClone(graph.snapshot)
  const audio = next.nodes[0].audio
  Object.assign(audio, { meterAvailable: true, meterPeak: 0.1, volume: 1 })
  publish(structuredClone(next))
  await nextTick()
  expect(node.text()).toContain("-20 dBFS")
  audio.meterPeak = 0
  publish(structuredClone(next))
  await nextTick()
  expect(node.text()).toContain("−∞ dBFS")
  audio.meterAvailable = false
  publish(structuredClone(next))
  await nextTick()
  expect(node.text()).toContain("No data")
  expect(node.find('[role="meter"]').exists()).toBe(false)
})
