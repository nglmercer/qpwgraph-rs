// @gpuijs/core/vue must come first: it installs the host document before Vue loads.
import * as gpuiVue from "@gpuijs/core/vue"
const { Window, render } = gpuiVue
const dialog = (gpuiVue as unknown as { dialog: unknown }).dialog
import "./app.css"

const win = new Window({ width: 1180, height: 780, title: "QPWGraph" })
;(window as unknown as { gpuijsNative?: { dialog: unknown; window: InstanceType<typeof Window> } }).gpuijsNative = { dialog, window: win }

const [{ createPinia }, { createApp }, { default: App }] = await Promise.all([
  import("pinia"),
  import("vue"),
  import("./App.vue"),
])

render(createApp(App).use(createPinia()), win)
