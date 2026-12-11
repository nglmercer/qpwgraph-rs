// @gpuijs/core/vue must come first: it installs the host document before Vue loads.
import { Window, render } from "@gpuijs/core/vue"
import "./app.css"

// gpuijs currently auto-opens a default native window while Vue's module-time
// DOM probes run, before constructor options can be applied. Open it without
// options and configure it before rendering instead.
const win = new Window()
win.setSize(1180, 780)
win.setTitle("QPWGraph")

const [{ createPinia }, { createApp }, { default: App }] = await Promise.all([
  import("pinia"),
  import("vue"),
  import("./App.vue"),
])

render(createApp(App).use(createPinia()))
