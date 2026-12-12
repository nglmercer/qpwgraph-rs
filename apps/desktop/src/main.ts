// @gpuijs/core/vue must come first: it installs the host document before Vue loads.
import * as gpuiVue from "@gpuijs/core/vue"
const { Window, render } = gpuiVue
type NativeMenuItem = {
  label?: string
  type?: string
  sublabel?: string
  accelerator?: string
  click?: () => void
  submenu?: NativeMenuItem[]
}
type NativeTray = {
  setToolTip: (tooltip: string) => void
  setContextMenu: (menu: unknown) => void
  isAvailable: () => boolean
  on: (event: string, listener: () => void) => void
}
const native = gpuiVue as unknown as {
  dialog: unknown
  app: { quit: () => void }
  Menu: {
    buildFromTemplate: (template: NativeMenuItem[]) => unknown
    setApplicationMenu: (menu: unknown) => void
    mountApplicationMenu?: (container: HTMLElement) => () => void
  }
  Tray?: new (icon: string) => NativeTray
}
const dialog = native.dialog
const nativeMenu = native.Menu
const nativeApp = native.app
import "./app.css"
import { translate } from "./i18n/catalogs"

const win = new Window({ width: 1180, height: 780, title: "QPWGraph" })
;(window as unknown as {
  gpuijsNative?: {
    dialog: unknown
    window: InstanceType<typeof Window>
    mountApplicationMenu?: (container: HTMLElement) => (() => void) | undefined
    setTrayLanguage?: (language: string) => void
  }
}).gpuijsNative = {
  dialog,
  window: win,
  mountApplicationMenu: (container) => nativeMenu.mountApplicationMenu?.(container),
}


function trayMenu(language: string) {
  return nativeMenu.buildFromTemplate([
    { label: translate(language, "tray.show"), click: () => win.show() },
    { label: translate(language, "tray.hide"), click: () => win.hide() },
    { type: "separator" },
    { label: translate(language, "tray.quit"), click: () => nativeApp.quit() },
  ])
}
const tray = native.Tray ? new native.Tray("/tray.png") : null
if (tray) {
  tray.setToolTip("QPWGraph")
  tray.setContextMenu(trayMenu("en"))
  tray.on("click", () => win.show())
  tray.on("unavailable", () => {
    if (!win.isVisible()) win.show()
  })
  win.on("close", (event: { preventDefault: () => void }) => {
    if (!tray.isAvailable()) return
    event.preventDefault()
    win.hide()
  })
  const nativeShell = (window as unknown as { gpuijsNative?: { setTrayLanguage?: (language: string) => void } }).gpuijsNative
  if (nativeShell) nativeShell.setTrayLanguage = (language) => tray.setContextMenu(trayMenu(language))
}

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
