// @vitest-environment jsdom
import { mount } from "@vue/test-utils"
import { createPinia, setActivePinia } from "pinia"
import { beforeEach, expect, it, vi } from "vitest"
import { nextTick } from "vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import AppToast from "./AppToast.vue"
import NavigationRail from "./NavigationRail.vue"
import StatusBar from "./StatusBar.vue"

beforeEach(() => {
  setActivePinia(createPinia())
})

it("labels rail buttons, prevents unavailable actions and shows keyboard tooltips", async () => {
  const app = useAppStore()
  const action = vi.spyOn(app, "action")
  const rail = mount(NavigationRail)
  const undo = rail.get<HTMLButtonElement>(`button[aria-label="${app.t("toolbar.undo")}"]`)
  expect(undo.element.disabled).toBe(true)
  undo.element.click()
  expect(action).not.toHaveBeenCalled()
  const label = app.t("toolbar.minimap")
  const minimap = rail.get(`button[aria-label="${label}"]`)
  expect(minimap.attributes("aria-pressed")).toBe("false")
  expect(minimap.get("svg").attributes("aria-hidden")).toBe("true")
  await minimap.trigger("focus")
  expect(rail.text()).toContain(label)
  await minimap.trigger("keydown", { key: "Escape" })
  expect(rail.text()).not.toContain(label)
  await minimap.trigger("click")
  expect(action).toHaveBeenCalledWith("minimap")
  expect(minimap.attributes("aria-pressed")).toBe("true")
})

it("localizes connection states and preserves arbitrary status messages", async () => {
  const graph = useGraphStore()
  const app = useAppStore()
  Object.assign(graph, { statusKind: "demo" })
  const bar = mount(StatusBar)
  const status = bar.get('[role="status"]')
  expect(status.text()).toBe(app.t("status.browser_mock"))
  Object.assign(graph, { statusKind: "connected" })
  await nextTick()
  expect(status.text()).toBe(app.t("status.backend_connected", { backend: graph.snapshot.backend }))
  Object.assign(graph, { statusKind: "message", status: "connected · custom message" })
  await nextTick()
  expect(status.text()).toBe(graph.status)
})

it("announces normal notifications politely and errors immediately", async () => {
  const app = useAppStore()
  const toast = mount(AppToast)
  expect(toast.text()).toBe("")
  app.toastVisible = true
  app.toastMessage = "Saved"
  await nextTick()
  expect(toast.attributes("role")).toBe("status")
  expect(toast.attributes("aria-live")).toBe("polite")
  expect(toast.text()).toBe("Saved")
  app.toastError = true
  app.toastMessage = "Failed"
  await nextTick()
  expect(toast.attributes("role")).toBe("alert")
  expect(toast.attributes("aria-live")).toBe("assertive")
  expect(toast.text()).toContain("Failed")
})
