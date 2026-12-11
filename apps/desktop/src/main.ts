// @gpuijs/core/vue must come first: it installs the host document before Vue loads.
import * as gpuiVue from "@gpuijs/core/vue"
const { Window, render } = gpuiVue
const dialog = (gpuiVue as unknown as { dialog: unknown }).dialog
import "./app.css"

// Work around nglmercer/gpuijs#33: Vue's module-time DOM probes open the
// default native window before constructor options can be applied.
const win = new Window()
win.setSize(1180, 780)
win.setTitle("QPWGraph")
;(window as unknown as { gpuijsNative?: { dialog: unknown; window: InstanceType<typeof Window> } }).gpuijsNative = { dialog, window: win }

const [{ createPinia }, { createApp }, { default: App }] = await Promise.all([
  import("pinia"),
  import("vue"),
  import("./App.vue"),
])

render(createApp(App).use(createPinia()), win)
