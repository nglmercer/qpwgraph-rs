// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest"
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils"
import { nextTick, reactive } from "vue"
import App from "@/App.vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import TabStrip from "@/components/ui/TabStrip.vue"
import NodeAppearancePanel from "./NodeAppearancePanel.vue"
import EffectsDialog from "./EffectsDialog.vue"
import PreferencesDialog from "./PreferencesDialog.vue"
import VideoPreviewDialog from "./VideoPreviewDialog.vue"

enableAutoUnmount(afterEach)

const app = reactive({
  languageCode: "en",
  meterPolicy: "off",
  recordingSaveMode: "ask-on-stop",
  showCommonActions: true,
  showStatusbar: true,
  showPatchbayToolbar: true,
  repelOverlaps: true,
  connectThrough: true,
  thumbnailView: false,
  patchbayExclusive: false,
  patchbayAutoDisconnect: false,
  patchbayAutoPin: false,
  uiTextScale: 1,
  panelTextScale: 1,
  nodeTextScale: 1,
  openDialog: null as string | null,
  closeDialog() { app.openDialog = null },
  undoHistory: [{ id: 1, description: "move" }, { id: 2, description: "move" }],
  redoHistory: [],
  t: (key: string) => key,
  translateDynamic: (key: string) => key,
  numberFormat: String,
  notify: vi.fn(),
  notifyError: vi.fn(),
})
const node = { customName: "Original", customColor: "#010203", collapsed: true }
const graph = {
  connected: true,
  snapshot: {
    nodes: [],
    links: [],
    effectInstances: [],
    effectDescriptors: [{ id: "gain", name: "Gain", parameters: [] }],
    capabilities: { effects: true, video: false },
    patchbayActivated: false,
    patchbayRules: [{ index: 0, outputNode: "a", outputPort: "b", inputNode: "c", inputPort: "d" }],
  },
  getPatchbayDiagnostics: vi.fn().mockResolvedValue({ diagnostics: "Report" }),
  connectService: vi.fn(),
  disconnectService: vi.fn(),
  nodeById: () => node,
  createEffect: vi.fn().mockResolvedValue(undefined),
  setNodeAppearance: vi.fn().mockResolvedValue(undefined),
  setPatchbayRule: vi.fn().mockResolvedValue(undefined),
  addPatchbayRule: vi.fn().mockResolvedValue(undefined),
  getVideoPreview: vi.fn(),
}

vi.mock("@/stores/app", () => ({ useAppStore: () => app }))
vi.mock("@/stores/graph", () => ({ useGraphStore: () => graph }))

beforeEach(() => {
  vi.clearAllMocks()
  app.openDialog = null
  app.languageCode = "en"
})
afterEach(() => {
  document.body.replaceChildren()
  vi.useRealTimers()
})

it("focuses the requested control, traps both tab directions and restores focus on close", async () => {
  const opener = document.body.appendChild(document.createElement("button"))
  opener.focus()
  const wrapper = mount(DialogShell, {
    attachTo: document.body,
    props: { open: true, title: "Settings", closeLabel: "Close" },
    slots: { default: "<input data-autofocus>", footer: "<button>Save</button><button disabled>Wait</button>" },
  })
  await nextTick()
  const dialog = wrapper.get('[role="dialog"]')
  expect(dialog.attributes("aria-modal")).toBe("true")
  expect(dialog.attributes("aria-label")).toBe("Settings")
  expect(document.activeElement).toBe(wrapper.get("input").element)
  const first = wrapper.get('[aria-label="Close"]')
  const last = wrapper.get("footer button")
  const saveButton = last.element as HTMLElement
  saveButton.focus()
  await last.trigger("keydown", { key: "Tab" })
  expect(document.activeElement).toBe(first.element)
  await first.trigger("keydown", { key: "Tab", shiftKey: true })
  expect(document.activeElement).toBe(last.element)
  await last.trigger("keydown", { key: "Escape" })
  expect(wrapper.emitted("close")).toHaveLength(1)
  expect(wrapper.emitted("update:open")).toEqual([[false]])
  await wrapper.setProps({ open: false })
  expect(document.activeElement).toBe(opener)
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false)
})

it("selects the active dialog dynamically and propagates language and dismissal", async () => {
  app.openDialog = "history"
  const wrapper = mount(App, {
    attachTo: document.body,
    global: { stubs: { NavigationRail: true, GraphCanvas: true, StatusBar: true, AppToast: true } },
  })
  expect(document.documentElement.lang).toBe("en")
  expect(wrapper.text().match(/move/g)).toHaveLength(2)
  app.languageCode = "fr"
  app.openDialog = "patchbayDiagnostics"
  await nextTick()
  expect(document.documentElement.lang).toBe("fr")
  expect(wrapper.get('[role="dialog"]').attributes("aria-label")).toBe("inspector.patchbay_debug")
  await wrapper.get("header button").trigger("click")
  expect(app.openDialog).toBeNull()
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false)
})

it("disables unavailable tabs and emits numeric indexes", async () => {
  const tabs = mount(TabStrip, { props: { modelValue: 0, tabs: ["Audio", "Video"], disabled: [false, true] } })
  await tabs.findAll("button")[1].trigger("click")
  expect(tabs.emitted("update:modelValue")).toBeUndefined()
  await tabs.setProps({ disabled: [] })
  await tabs.findAll("button")[1].trigger("click")
  expect(tabs.emitted("update:modelValue")).toEqual([[1]])
})

it("keeps appearance drafts local and submits trimmed values only on successful save", async () => {
  const wrapper = mount(NodeAppearancePanel, { props: { open: true, nodeId: "mic" } })
  const [name, color] = wrapper.findAll("input")
  expect(name.element.value).toBe("Original")
  await name.setValue("  Vocal  ")
  await color.setValue("bad")
  const save = wrapper.findAll("footer button")[1]
  await save.trigger("click")
  expect(graph.setNodeAppearance).not.toHaveBeenCalled()
  expect(node.customName).toBe("Original")
  await color.setValue(" #ff0011 ")
  graph.setNodeAppearance.mockRejectedValueOnce("offline")
  await save.trigger("click")
  await flushPromises()
  expect(app.notifyError).toHaveBeenCalledWith("offline")
  expect(wrapper.emitted("update:open")).toBeUndefined()
  await save.trigger("click")
  await flushPromises()
  expect(graph.setNodeAppearance).toHaveBeenCalledWith("mic", "Vocal", "#ff0011", true)
  expect(wrapper.emitted("update:open")).toEqual([[false]])
})

it("binds string preferences and distinguishes editing rule zero from adding a rule", async () => {
  const wrapper = mount(PreferencesDialog, { props: { open: true } })
  const button = (label: string) => wrapper.findAll("button").find(item => item.text() === label)!
  const [language, policy, mode] = wrapper.findAll("select")
  await language.setValue("es")
  await policy.setValue("on-demand")
  await mode.setValue("auto-save")
  expect([app.languageCode, app.meterPolicy, app.recordingSaveMode]).toEqual(["es", "on-demand", "auto-save"])
  await button("preferences.tab.patchbay").trigger("click")
  await button("app.edit").trigger("click")
  await wrapper.get("input").setValue("new")
  await button("patchbay.save_rule").trigger("click")
  await flushPromises()
  expect(graph.setPatchbayRule).toHaveBeenCalledWith(0, "new", "b", "c", "d")
  await button("patchbay.add_rule").trigger("click")
  expect(button("patchbay.save_rule").element.disabled).toBe(true)
  for (const input of wrapper.findAll("input")) await input.setValue("port")
  await button("patchbay.save_rule").trigger("click")
  expect(graph.addPatchbayRule).toHaveBeenCalledWith("port", "port", "port", "port")
})

it("previews effect defaults before creation and prevents unavailable video setup", async () => {
  const wrapper = mount(EffectsDialog, { props: { open: true } })
  expect(wrapper.get('button[disabled]').text()).toBe("filter.video")
  await wrapper.get("footer button").trigger("click")
  expect(wrapper.text()).toContain("effects.initial_settings_backend_defaults")
  expect(graph.createEffect).not.toHaveBeenCalled()
  await wrapper.get("footer button").trigger("click")
  await flushPromises()
  expect(graph.createEffect).toHaveBeenCalledWith("gain")
  expect(wrapper.text()).toContain("effects.no_active_effects")
})

it("ignores stale preview responses and stops polling after closing", async () => {
  vi.useFakeTimers()
  let resolveOld!: (response: unknown) => void
  graph.getVideoPreview.mockReturnValueOnce(new Promise(resolve => { resolveOld = resolve }))
    .mockResolvedValue({ preview: { image: "fresh", status: "live" } })
  const wrapper = mount(VideoPreviewDialog, { props: { open: true, target: "old" } })
  await vi.advanceTimersByTimeAsync(300)
  expect(graph.getVideoPreview).toHaveBeenCalledTimes(1)
  await wrapper.setProps({ target: "new" })
  resolveOld({ preview: { image: "stale" } })
  await vi.advanceTimersByTimeAsync(100)
  expect(wrapper.get("img[alt='video.preview_alt']").attributes("src")).toBe("fresh")
  expect(graph.getVideoPreview).toHaveBeenCalledTimes(3)
  await wrapper.setProps({ open: false })
  await vi.advanceTimersByTimeAsync(300)
  expect(graph.getVideoPreview).toHaveBeenCalledTimes(3)
})
