// @gpuijs/core/vue must come first: it installs the host document before Vue loads.
import * as gpuiVue from "@gpuijs/core/vue"
const { Window, render } = gpuiVue
const native = gpuiVue as unknown as {
  dialog: unknown
  app: { quit: () => void }
  Menu: {
    buildFromTemplate: (template: unknown[]) => unknown
    setApplicationMenu: (menu: unknown) => void
  }
}
const dialog = native.dialog
const nativeMenu = native.Menu
const nativeApp = native.app
import "./app.css"

const win = new Window({ width: 1180, height: 780, title: "QPWGraph" })
;(window as unknown as { gpuijsNative?: { dialog: unknown; window: InstanceType<typeof Window> } }).gpuijsNative = { dialog, window: win }

function menuAction(action: string) {
  window.dispatchEvent(new CustomEvent("qpwgraph:menu-action", { detail: action }))
}
function menuItem(label: string, action: string, accelerator?: string) {
  return { label, sublabel: accelerator, click: () => menuAction(action) }
}
const applicationMenu = nativeMenu.buildFromTemplate([
  {
    label: "File",
    submenu: [
      menuItem("Save configuration", "save-config", "CmdOrCtrl+S"),
      menuItem("Load patchbay…", "load-patchbay", "CmdOrCtrl+O"),
      menuItem("Save patchbay as…", "save-patchbay", "CmdOrCtrl+Shift+S"),
      { type: "separator" },
      { label: "Quit", accelerator: "CmdOrCtrl+Q", click: () => nativeApp.quit() },
    ],
  },
  {
    label: "Edit",
    submenu: [
      menuItem("Undo", "undo", "CmdOrCtrl+Z"),
      menuItem("Redo", "redo", "CmdOrCtrl+Shift+Z"),
      { type: "separator" },
      menuItem("Delete selection", "delete-selection", "Delete"),
    ],
  },
  {
    label: "View",
    submenu: [
      menuItem("Refresh", "refresh", "R"),
      menuItem("Arrange graph", "arrange", "A"),
      menuItem("Toggle thumbnails", "toggle-thumbnail", "T"),
      { type: "separator" },
      menuItem("Zoom in", "zoom-in", "+"),
      menuItem("Zoom out", "zoom-out", "-"),
      menuItem("Minimap", "minimap"),
      { type: "separator" },
      menuItem("All media", "filter-all", "0"),
      menuItem("Audio", "filter-audio", "1"),
      menuItem("Video", "filter-video", "2"),
      menuItem("MIDI", "filter-midi", "3"),
    ],
  },
  {
    label: "Window",
    submenu: [
      menuItem("Relay", "relay"),
      menuItem("Effects", "effects"),
      menuItem("Preferences", "preferences"),
      menuItem("History", "history"),
      menuItem("Keyboard shortcuts", "shortcuts", "F1"),
    ],
  },
])
nativeMenu.setApplicationMenu(applicationMenu)

const [{ createPinia }, { createApp }, { default: App }] = await Promise.all([
  import("pinia"),
  import("vue"),
  import("./App.vue"),
])

render(createApp(App).use(createPinia()), win)
