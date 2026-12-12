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
    setMenuLanguage?: (language: string) => void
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

function menuAction(action: string) {
  window.dispatchEvent(new CustomEvent("qpwgraph:menu-action", { detail: action }))
}
function menuItem(language: string, key: string, action: string, accelerator?: string): NativeMenuItem {
  return { label: translate(language, key), sublabel: accelerator, click: () => menuAction(action) }
}
function applicationMenu(language: string) {
  return nativeMenu.buildFromTemplate([
    {
      label: translate(language, "menu.file"),
      submenu: [
        menuItem(language, "menu.save_configuration", "save-config", "CmdOrCtrl+S"),
        menuItem(language, "menu.load_patchbay", "load-patchbay", "CmdOrCtrl+O"),
        menuItem(language, "menu.save_patchbay_as", "save-patchbay", "CmdOrCtrl+Shift+S"),
        { type: "separator" },
        { label: translate(language, "menu.quit"), accelerator: "CmdOrCtrl+Q", click: () => nativeApp.quit() },
      ],
    },
    {
      label: translate(language, "menu.edit"),
      submenu: [
        menuItem(language, "menu.undo", "undo", "CmdOrCtrl+Z"),
        menuItem(language, "menu.redo", "redo", "CmdOrCtrl+Shift+Z"),
        { type: "separator" },
        menuItem(language, "menu.delete_selection", "delete-selection", "Delete"),
      ],
    },
    {
      label: translate(language, "menu.view"),
      submenu: [
        menuItem(language, "menu.refresh", "refresh", "R"),
        menuItem(language, "menu.arrange_graph", "arrange", "A"),
        menuItem(language, "menu.toggle_thumbnails", "toggle-thumbnail", "T"),
        { type: "separator" },
        menuItem(language, "menu.zoom_in", "zoom-in", "+"),
        menuItem(language, "menu.zoom_out", "zoom-out", "-"),
        menuItem(language, "menu.minimap", "minimap"),
        { type: "separator" },
        menuItem(language, "menu.all_media", "filter-all", "0"),
        menuItem(language, "menu.audio", "filter-audio", "1"),
        menuItem(language, "menu.video", "filter-video", "2"),
        menuItem(language, "menu.midi", "filter-midi", "3"),
      ],
    },
    {
      label: translate(language, "menu.window"),
      submenu: [
        menuItem(language, "menu.relay", "relay"),
        menuItem(language, "menu.effects", "effects"),
        menuItem(language, "menu.preferences", "preferences"),
        menuItem(language, "menu.history", "history"),
        menuItem(language, "menu.keyboard_shortcuts", "shortcuts", "F1"),
      ],
    },
  ])
}
nativeMenu.setApplicationMenu(applicationMenu("en"))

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
}
const nativeShell = (window as unknown as {
  gpuijsNative?: {
    setTrayLanguage?: (language: string) => void
    setMenuLanguage?: (language: string) => void
  }
}).gpuijsNative
if (nativeShell) {
  if (tray) nativeShell.setTrayLanguage = (language) => tray.setContextMenu(trayMenu(language))
  nativeShell.setMenuLanguage = (language) => nativeMenu.setApplicationMenu(applicationMenu(language))
}

const [{ createPinia }, { createApp }, { default: App }] = await Promise.all([
  import("pinia"),
  import("vue"),
  import("./App.vue"),
])

render(createApp(App).use(createPinia()), win)
