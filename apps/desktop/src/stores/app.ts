import { computed } from "vue"
import { groupLinks } from "@/components/graph/connections"
import { defineStore, storeToRefs } from "pinia"
import { computeArrangedPositions } from "@/components/graph/arrange"
import type { TranslationKey } from "@/i18n/catalogs"
import { useGraphStore } from "./graph"
import { useHistoryStore } from "./history"
import { useSettingsStore } from "./settings"
import { useUiStore } from "./ui"

export type { DialogName } from "./ui"
type NodePosition = { id: string; x: number; y: number }
export type AppAction =
  | "arrange"
  | "save-config"
  | "refresh"
  | "undo"
  | "redo"
  | "preferences"
  | "history"
  | "shortcuts"
  | "effects"
  | "recovery"
  | "node-editor"
  | "patchbay-diagnostics"
  | "relay"
  | "minimap"
  | "toggle-thumbnail"
  | "cycle-filter"
  | "toggle-connect-mode"
  | "toggle-sort-type"
  | "toggle-sort-order"
  | "filter-all"
  | "filter-audio"
  | "filter-video"
  | "filter-midi"
  | "zoom-in"
  | "zoom-out"
  | "delete-selection"
  | "disconnect-all"
  | "disconnect-node"
  | "save-patchbay"
  | "load-patchbay"
  | "snapshot-patchbay"
  | "activate-patchbay"
  | "add-recorder"
  | "capture-monitor"
  | "capture-window"
  | "virtual-display-create"
  | "virtual-display-stop"
  | "escape"

export const useAppStore = defineStore("app", () => {
  const graph = useGraphStore()
  const ui = useUiStore()
  const settings = useSettingsStore()
  const history = useHistoryStore()

  async function recordNodeMoves(before: NodePosition[], after: NodePosition[], describe: (count: number) => string) {
    const move = ({ id, x, y }: NodePosition) => graph.moveNode(id, x, y)
    const results = await Promise.all(after.map(move))
    const confirmed = after.filter((_, index) => results[index])
    if (confirmed.length) {
      const ids = new Set(confirmed.map(({ id }) => id))
      const replay = async (positions: NodePosition[]) => {
        const applied = await Promise.all(positions.map(move))
        if (applied.includes(false)) throw new Error(graph.status)
      }
      history.pushHistory({
        description: describe(confirmed.length),
        undo: () => replay(before.filter(({ id }) => ids.has(id))),
        redo: () => replay(confirmed),
      })
    }
    return confirmed.length
  }

  async function arrange() {
    const before = graph.nodes.map(({ id, x, y }) => ({ id, x, y }))
    const positions = computeArrangedPositions(
      graph.nodes,
      graph.links,
      settings.sortType,
      settings.sortOrder,
      settings.thumbnailView,
      settings.collator,
      settings.connectMode === "easy",
    )
    const after = [...positions].map(([id, position]) => ({ id, ...position }))
    const count = await recordNodeMoves(before, after, (count) => settings.t("history.arrange_graph", { count }))
    if (count === after.length) ui.notify(settings.t("status.arranged", { count }))
  }

  const linkGroups = computed(() => groupLinks(graph.links, graph.portById, settings.connectMode === "easy"))

  async function deleteSelectedLink() {
    const group = linkGroups.value.find(links => links.some(link => link.id === graph.selectedLinkId))
    if (!group) return
    const removed: typeof group = []
    for (const link of group) {
      if (link.mutable && await graph.disconnectLink(link.id)) removed.push(link)
    }
    if (!removed.length) return
    history.pushHistory({
      description: settings.t("history.disconnect_ports"),
      undo: async () => {
        for (const { outputPort, inputPort, patchbayPinned } of removed) {
          if (!(await graph.connectPorts(outputPort, inputPort, patchbayPinned ?? false))) throw new Error(graph.status)
        }
      },
      redo: async () => {
        for (const { outputPort, inputPort } of removed) {
          const link = graph.links.find(item => item.outputPort === outputPort && item.inputPort === inputPort)
          if (link && !(await graph.disconnectLink(link.id))) throw new Error(graph.status)
        }
      },
    })
  }

  function openNodeEditor(id: string) {
    if (!graph.nodeById(id)) return
    ui.nodeEditorNodeId = id
    ui.open("nodeEditor")
  }

  function toggleCollapse(id: string) {
    const node = graph.nodeById(id)
    if (node) {
      void graph
        .setNodeAppearance(id, node.customName ?? "", node.customColor ?? "", !node.collapsed)
        .catch(ui.notifyError)
    }
  }

  async function confirm(request: Promise<unknown>, key: TranslationKey) {
    await request
    ui.notify(settings.t(key))
  }

  function forSelected(run: (id: string) => void | Promise<void>) {
    const first = graph.selectedNodeIds.values().next().value
    if (first) return run(first)
  }

  const commands: Record<AppAction, () => void | Promise<void>> = {
    arrange,
    "save-config": () => confirm(graph.saveConfig(settings.settingsPayload()), "status.config_saved"),
    refresh: async () => {
      await graph.refresh()
      ui.notify(settings.t("status.refreshed", { count: graph.nodes.length }))
    },
    undo: history.undo,
    redo: history.redo,
    preferences: () => ui.toggleDialog("preferences"),
    history: () => ui.toggleDialog("history"),
    shortcuts: () => ui.toggleDialog("shortcuts"),
    effects: () => ui.toggleDialog("effects"),
    recovery: () => ui.toggleDialog("recovery"),
    "node-editor": () => forSelected(openNodeEditor),
    "patchbay-diagnostics": () => ui.toggleDialog("patchbayDiagnostics"),
    relay: ui.toggleRelay,
    minimap: settings.toggleMinimap,
    "toggle-thumbnail": settings.toggleThumbnail,
    "cycle-filter": settings.cycleFilter,
    "toggle-connect-mode": () => {
      settings.connectMode = settings.connectMode === "advanced" ? "easy" : "advanced"
    },
    "toggle-sort-type": () => {
      settings.sortType = settings.sortType === "id" ? "name" : "id"
    },
    "toggle-sort-order": () => {
      settings.sortOrder = settings.sortOrder === "ascending" ? "descending" : "ascending"
    },
    "filter-all": () => settings.setFilter("all"),
    "filter-audio": () => settings.setFilter("audio"),
    "filter-video": () => settings.setFilter("video"),
    "filter-midi": () => settings.setFilter("midi"),
    "zoom-in": () => graph.zoomAt(1.1),
    "zoom-out": () => graph.zoomAt(1 / 1.1),
    "delete-selection": deleteSelectedLink,
    "disconnect-all": () => graph.disconnectAll(),
    "disconnect-node": () => forSelected(graph.disconnectNode),
    "save-patchbay": () => confirm(graph.patchbayAction("savePatchbay"), "status.patchbay_saved"),
    "load-patchbay": () => confirm(graph.patchbayAction("loadPatchbay"), "status.patchbay_loaded"),
    "snapshot-patchbay": () =>
      confirm(graph.patchbayAction("snapshotPatchbay", settings.patchbayAutoPin), "status.patchbay_snapshot_saved"),
    "activate-patchbay": () => graph.setPatchbayActivated(!graph.snapshot.patchbayActivated),
    "add-recorder": () => confirm(graph.createRecorder(), "status.recorder_created_generic"),
    "capture-monitor": () => confirm(graph.startScreenCast("monitor"), "status.capture_active"),
    "capture-window": () => confirm(graph.startScreenCast("window"), "status.capture_active"),
    "virtual-display-create": () => confirm(graph.createVirtualDisplay(), "status.virtual_active"),
    "virtual-display-stop": () => confirm(graph.stopVirtualDisplay(), "status.virtual_stopped"),
    escape: () => {
      if (ui.openDialog) ui.closeDialog()
      else if (ui.showRelay) ui.showRelay = false
      else graph.clearSelection()
    },
  }

  async function action(id: AppAction) {
    try {
      await commands[id]()
    } catch (error) {
      ui.notifyError(error)
    }
  }

  return {
    linkGroups,
    ...storeToRefs(ui),
    ...storeToRefs(settings),
    ...storeToRefs(history),
    open: ui.open,
    closeDialog: ui.closeDialog,
    toggleDialog: ui.toggleDialog,
    toggleRelay: ui.toggleRelay,
    notify: ui.notify,
    notifyError: ui.notifyError,
    t: settings.t,
    translateDynamic: settings.translateDynamic,
    hydrateSettings: settings.hydrateSettings,
    settingsPayload: settings.settingsPayload,
    undo: history.undo,
    redo: history.redo,
    pushHistory: history.pushHistory,
    withHistory: history.withHistory,
    openNodeEditor,
    toggleCollapse,
    recordNodeMoves,
    arrange,
    deleteSelectedLink,
    action,
  }
})
