import { defineStore } from "pinia"
import { useGraphStore } from "@/stores/graph"
import type { UiSettings, UiSnapshot } from "@/bridge/types"
import { translate } from "@/i18n/catalogs"

type HistoryEntry = {
  description: string
  undo: () => void | Promise<void>
  redo: () => void | Promise<void>
}

type NodePosition = { id: string; x: number; y: number }

export type DialogName =
  | "preferences"
  | "history"
  | "shortcuts"
  | "effects"
  | "effectDiagnostics"
  | "nodeEditor"
  | "nodeDiagnostics"
  | "patchbayDiagnostics"
  | "qr"
  | "recovery"
  | "videoPreview"

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))

export const useAppStore = defineStore("app", {
  state: () => ({
    searchText: "",
    mediaFilter: "all" as "all" | "audio" | "video" | "midi",
    connectMode: "advanced" as "advanced" | "easy",
    sortType: "id" as "id" | "name",
    sortOrder: "ascending" as "ascending" | "descending",
    showStatusbar: true,
    showCommonActions: true,
    showPatchbayToolbar: true,
    showMinimap: false,
    repelOverlaps: true,
    connectThrough: false,
    thumbnailView: false,
    patchbayExclusive: false,
    patchbayAutoDisconnect: false,
    patchbayAutoPin: false,
    preferencesTab: 0,
    languageIndex: 0,
    meterPolicyIndex: 1,
    recordingSaveModeIndex: 0,
    recordingDirectory: "",
    recordingFormat: "wav-f32",
    uiTextScale: 1.1,
    panelTextScale: 1.2,
    nodeTextScale: 1.15,
    profileName: "default",
    openDialog: null as DialogName | null,
    showRelay: false,
    relayTab: 0,
    toastMessage: "",
    toastError: false,
    toastVisible: false,
    toastTimer: null as ReturnType<typeof setTimeout> | null,
    undoStack: [] as HistoryEntry[],
    redoStack: [] as HistoryEntry[],
    collapsedNodeIds: new Set<string>(),
    customNodeNames: new Map<string, string>(),
    customNodeColors: new Map<string, string>(),
    nodeEditorNodeId: null as string | null,
    nodeEditorName: "",
    nodeEditorColor: "",
    effectDiagnosticsId: null as string | null,
    videoPreviewTitle: "",
    videoPreviewStatus: "",
    videoPreviewTarget: "capture",
    videoPreviewImage: "",
    settingsHydrated: false,
    recoveryAutoOpened: false,
  }),
  getters: {
    modalOpen: (state) => state.openDialog !== null,
    languageCode: (state) => state.languageIndex === 1 ? "es" : state.languageIndex === 2 ? "fr" : "en",
    undoHistory: (state) => state.undoStack.map((entry) => entry.description).reverse(),
    redoHistory: (state) => state.redoStack.map((entry) => entry.description).reverse(),
    canUndo: (state) => state.undoStack.length > 0,
    canRedo: (state) => state.redoStack.length > 0,
  },
  actions: {
    t(key: string, variables: Record<string, string | number> = {}) {
      return translate(this.languageCode, key, variables)
    },
    notify(message: string, error = false) {
      this.toastMessage = message
      this.toastError = error
      this.toastVisible = true
      if (this.toastTimer) clearTimeout(this.toastTimer)
      this.toastTimer = setTimeout(() => {
        this.toastVisible = false
        this.toastTimer = null
      }, 3800)
    },
    open(dialog: DialogName) {
      this.openDialog = dialog
    },
    closeDialog() {
      this.openDialog = null
    },
    toggleDialog(dialog: DialogName) {
      this.openDialog = this.openDialog === dialog ? null : dialog
    },
    toggleRelay() {
      this.showRelay = !this.showRelay
    },
    pushHistory(entry: HistoryEntry) {
      this.undoStack.push(entry)
      this.redoStack = []
    },
    async undo() {
      const entry = this.undoStack.pop()
      if (!entry) return
      try {
        await entry.undo()
        this.redoStack.push(entry)
      } catch (error) {
        this.undoStack.push(entry)
        this.notify(error instanceof Error ? error.message : String(error), true)
      }
    },
    async redo() {
      const entry = this.redoStack.pop()
      if (!entry) return
      try {
        await entry.redo()
        this.undoStack.push(entry)
      } catch (error) {
        this.redoStack.push(entry)
        this.notify(error instanceof Error ? error.message : String(error), true)
      }
    },
    async recordNodeMoves(before: NodePosition[], after: NodePosition[], describe: (count: number) => string) {
      const graph = useGraphStore()
      const move = ({ id, x, y }: NodePosition) => graph.moveNode(id, x, y)
      const results = await Promise.all(after.map(move))
      const confirmed = after.filter((_, index) => results[index])
      if (confirmed.length) {
        const ids = new Set(confirmed.map(({ id }) => id))
        const replay = async (positions: NodePosition[]) => {
          const applied = await Promise.all(positions.map(move))
          if (applied.includes(false)) throw new Error(graph.status)
        }
        this.pushHistory({
          description: describe(confirmed.length),
          undo: () => replay(before.filter(({ id }) => ids.has(id))),
          redo: () => replay(confirmed),
        })
      }
      return confirmed.length
    },
    async arrange() {
      const graph = useGraphStore()
      const before = graph.nodes.map(({ id, x, y }) => ({ id, x, y }))
      const positions = computeArrangedPositions(graph.nodes, graph.links, this.sortType, this.sortOrder)
      const after = [...positions].map(([id, position]) => ({ id, ...position }))
      const count = await this.recordNodeMoves(before, after, (count) => this.t("history.arrange_graph", { count }))
      if (count === after.length) this.notify(this.t("status.arranged", { count }))
    },
    async deleteSelectedLink() {
      const graph = useGraphStore()
      const selected = graph.links.find((link) => link.id === graph.selectedLinkId)
      if (!selected || !await graph.disconnectLink(selected.id)) return
      const { outputPort, inputPort } = selected
      this.pushHistory({
        description: this.t("history.disconnect_ports"),
        undo: async () => {
          if (!await graph.connectPorts(outputPort, inputPort)) throw new Error(graph.status)
        },
        redo: async () => {
          const link = graph.links.find((link) => link.outputPort === outputPort && link.inputPort === inputPort)
          if (link && !await graph.disconnectLink(link.id)) throw new Error(graph.status)
        },
      })
    },
    refresh() {
      const graph = useGraphStore()
      void graph.refresh().then(() => this.notify(this.t("status.refreshed", { count: graph.snapshot.nodes.length }))).catch((error: unknown) => {
        this.notify(error instanceof Error ? error.message : String(error), true)
      })
    },
    zoomAtCenter(factor: number) {
      const graph = useGraphStore()
      graph.zoomAt(factor)
    },
    panBy(dx: number, dy: number) {
      const graph = useGraphStore()
      graph.panX += dx
      graph.panY += dy
    },
    cycleFilter() {
      this.mediaFilter = this.mediaFilter === "all" ? "audio" : this.mediaFilter === "audio" ? "video" : this.mediaFilter === "video" ? "midi" : "all"
    },
    setFilter(filter: "all" | "audio" | "video" | "midi") {
      this.mediaFilter = filter
    },
    toggleThumbnail() {
      this.thumbnailView = !this.thumbnailView
    },
    toggleMinimap() {
      this.showMinimap = !this.showMinimap
    },
    toggleCollapse(nodeId: string) {
      if (this.collapsedNodeIds.has(nodeId)) this.collapsedNodeIds.delete(nodeId)
      else this.collapsedNodeIds.add(nodeId)
      this.persistNodeAppearance(nodeId)
    },
    isCollapsed(nodeId: string) {
      return this.collapsedNodeIds.has(nodeId)
    },
    hydrateSettings(settings: UiSettings) {
      if (this.settingsHydrated) return
      const graph = useGraphStore()
      this.settingsHydrated = true
      this.mediaFilter = (["all", "audio", "video", "midi"].includes(settings.mediaFilter) ? settings.mediaFilter : "all") as typeof this.mediaFilter
      this.connectMode = settings.connectMode === "easy" ? "easy" : "advanced"
      this.sortType = settings.sortType === "id" ? "id" : "name"
      this.sortOrder = settings.sortOrder === "descending" ? "descending" : "ascending"
      this.showStatusbar = settings.statusbar
      this.showCommonActions = settings.toolbar
      this.showPatchbayToolbar = settings.patchbayToolbar
      this.showMinimap = settings.minimapVisible
      this.repelOverlaps = settings.repelOverlappingNodes
      this.connectThrough = settings.connectThroughNodes
      this.thumbnailView = settings.thumbnailView
      this.patchbayExclusive = settings.patchbayExclusive
      this.patchbayAutoDisconnect = settings.patchbayAutoDisconnect
      this.patchbayAutoPin = settings.patchbayAutoPin
      this.languageIndex = settings.language === "es" ? 1 : settings.language === "fr" ? 2 : 0
      this.meterPolicyIndex = settings.audioMeters === "off" ? 0 : settings.audioMeters === "always" ? 2 : 1
      this.recordingSaveModeIndex = settings.recordingSaveMode === "auto-save" ? 1 : 0
      this.recordingDirectory = settings.recordingDir ?? ""
      this.recordingFormat = settings.recordingFormat ?? "wav-f32"
      this.searchText = settings.graphSearch ?? ""
      this.uiTextScale = settings.uiTextScale || 1.1
      this.panelTextScale = settings.panelTextScale || 1.2
      this.nodeTextScale = settings.nodeTextScale || 1.15
      graph.zoom = clamp(settings.zoom || 1, 0.35, 2.5)
    },
    syncNodeAppearance(snapshot: UiSnapshot) {
      const collapsed = new Set<string>()
      const names = new Map<string, string>()
      const colors = new Map<string, string>()
      for (const node of snapshot.nodes) {
        if (node.collapsed) collapsed.add(node.id)
        if (node.customName) names.set(node.id, node.customName)
        if (node.customColor) colors.set(node.id, node.customColor)
      }
      this.collapsedNodeIds = collapsed
      this.customNodeNames = names
      this.customNodeColors = colors
    },
    settingsPayload(): UiSettings {
      const graph = useGraphStore()
      const language = this.languageIndex === 1 ? "es" : this.languageIndex === 2 ? "fr" : "en"
      return {
        language,
        thumbnailView: this.thumbnailView,
        minimapVisible: this.showMinimap,
        zoom: graph.zoom,
        uiTextScale: this.uiTextScale,
        panelTextScale: this.panelTextScale,
        nodeTextScale: this.nodeTextScale,
        mediaFilter: this.mediaFilter,
        graphSearch: this.searchText,
        sortType: this.sortType,
        sortOrder: this.sortOrder,
        audioMeters: this.meterPolicyIndex === 0 ? "off" : this.meterPolicyIndex === 2 ? "always" : "on-demand",
        repelOverlappingNodes: this.repelOverlaps,
        connectThroughNodes: this.connectThrough,
        connectMode: this.connectMode,
        statusbar: this.showStatusbar,
        toolbar: this.showCommonActions,
        patchbayToolbar: this.showPatchbayToolbar,
        patchbayAutoPin: this.patchbayAutoPin,
        patchbayAutoDisconnect: this.patchbayAutoDisconnect,
        patchbayExclusive: this.patchbayExclusive,
        recordingSaveMode: this.recordingSaveModeIndex === 1 ? "auto-save" : "ask-on-stop",
        recordingFilenameTemplate: graph.snapshot.settings?.recordingFilenameTemplate ?? "",
        recordingFormat: this.recordingFormat,
        recordingDir: this.recordingDirectory || null,
      }
    },
    saveConfiguration() {
      const graph = useGraphStore()
      void graph.saveConfig(this.settingsPayload()).then(() => this.notify(this.t("status.config_saved"))).catch((error: unknown) => {
        this.notify(error instanceof Error ? error.message : String(error), true)
      })
    },
    persistNodeAppearance(nodeId: string) {
      const graph = useGraphStore()
      void graph.setNodeAppearance(
        nodeId,
        this.customNodeNames.get(nodeId) ?? "",
        this.customNodeColors.get(nodeId) ?? "",
        this.collapsedNodeIds.has(nodeId),
      ).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
    },
    openNodeEditor(nodeId: string) {
      const graph = useGraphStore()
      const node = graph.nodeById(nodeId)
      if (!node) return
      this.nodeEditorNodeId = nodeId
      this.nodeEditorName = this.customNodeNames.get(nodeId) ?? ""
      this.nodeEditorColor = this.customNodeColors.get(nodeId) ?? ""
      this.open("nodeEditor")
    },
    applyNodeEditor() {
      if (!this.nodeEditorNodeId) return
      const id = this.nodeEditorNodeId
      const name = this.nodeEditorName.trim()
      if (name) this.customNodeNames.set(id, name)
      else this.customNodeNames.delete(id)
      if (this.nodeEditorColor) this.customNodeColors.set(id, this.nodeEditorColor)
      else this.customNodeColors.delete(id)
      this.persistNodeAppearance(id)
      this.closeDialog()
      this.notify(this.t("status.node_appearance_saved"))
    },
    unsupported(action: string) {
      this.notify(this.t("status.action_not_wired", { action }), true)
    },
    action(name: string) {
      const graph = useGraphStore()
      switch (name) {
        case "arrange": void this.arrange(); break
        case "save-config": this.saveConfiguration(); break
        case "refresh": this.refresh(); break
        case "undo": void this.undo(); break
        case "redo": void this.redo(); break
        case "preferences": this.toggleDialog("preferences"); break
        case "history": this.toggleDialog("history"); break
        case "shortcuts": this.toggleDialog("shortcuts"); break
        case "effects": this.toggleDialog("effects"); break
        case "recovery": this.toggleDialog("recovery"); break
        case "node-editor": {
          const node = [...graph.selectedNodeIds][0]
          if (node) this.openNodeEditor(node)
          break
        }
        case "patchbay-diagnostics": this.toggleDialog("patchbayDiagnostics"); break
        case "relay": this.toggleRelay(); break
        case "minimap": this.toggleMinimap(); break
        case "toggle-thumbnail": this.toggleThumbnail(); break
        case "cycle-filter": this.cycleFilter(); break
        case "toggle-connect-mode":
          this.connectMode = this.connectMode === "advanced" ? "easy" : "advanced"
          break
        case "toggle-sort-type":
          this.sortType = this.sortType === "id" ? "name" : "id"
          break
        case "toggle-sort-order":
          this.sortOrder = this.sortOrder === "ascending" ? "descending" : "ascending"
          break
        case "filter-all": this.setFilter("all"); break
        case "filter-audio": this.setFilter("audio"); break
        case "filter-video": this.setFilter("video"); break
        case "filter-midi": this.setFilter("midi"); break
        case "zoom-in": this.zoomAtCenter(1.1); break
        case "zoom-out": this.zoomAtCenter(1 / 1.1); break
        case "delete-selection": void this.deleteSelectedLink(); break
        case "disconnect-all": void graph.disconnectAll(); break
        case "disconnect-node": {
          const node = [...graph.selectedNodeIds][0]
          if (node) void graph.disconnectNode(node)
          break
        }
        case "save-patchbay":
          void graph.patchbayAction("savePatchbay").then(() => this.notify(this.t("status.patchbay_saved"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "load-patchbay":
          void graph.patchbayAction("loadPatchbay").then(() => this.notify(this.t("status.patchbay_loaded"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "snapshot-patchbay":
          void graph.patchbayAction("snapshotPatchbay", this.patchbayAutoPin).then(() => this.notify(this.t("status.patchbay_snapshot_saved"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "activate-patchbay":
          void graph.setPatchbayActivated(!graph.snapshot.patchbayActivated)
          break
        case "add-recorder":
          void graph.createRecorder().then(() => this.notify(this.t("status.recorder_created_generic"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "capture-monitor":
          void graph.startScreenCast("monitor").then(() => this.notify(this.t("status.capture_active"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "capture-window":
          void graph.startScreenCast("window").then(() => this.notify(this.t("status.capture_active"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "virtual-display-create":
          void graph.createVirtualDisplay().then(() => this.notify(this.t("status.virtual_active"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "virtual-display-stop":
          void graph.stopVirtualDisplay().then(() => this.notify(this.t("status.virtual_stopped"))).catch((error: unknown) => this.notify(error instanceof Error ? error.message : String(error), true))
          break
        case "escape":
          if (this.openDialog) this.closeDialog()
          else if (this.showRelay) this.showRelay = false
          else graph.clearSelection()
          break
        default: this.unsupported(name)
      }
    },
  },
})

function computeArrangedPositions(nodes: Array<{ id: string; name: string; x: number; y: number; ports: Array<{ id: string; direction: string }> }>, links: Array<{ outputPort: string; inputPort: string }>, sortType: "id" | "name" = "id", sortOrder: "ascending" | "descending" = "ascending") {
  const portNode = new Map<string, string>()
  const incoming = new Map<string, Set<string>>()
  const outgoing = new Map<string, Set<string>>()
  for (const node of nodes) {
    incoming.set(node.id, new Set())
    outgoing.set(node.id, new Set())
    for (const port of node.ports) portNode.set(port.id, node.id)
  }
  for (const link of links) {
    const output = portNode.get(link.outputPort)
    const input = portNode.get(link.inputPort)
    if (!output || !input || output === input) continue
    outgoing.get(output)?.add(input)
    incoming.get(input)?.add(output)
  }

  const layer = new Map<string, number>()
  const roots = nodes.filter((node) => (incoming.get(node.id)?.size ?? 0) === 0).map((node) => node.id)
  const queue = roots.length ? [...roots] : nodes.slice(0, 1).map((node) => node.id)
  for (const id of queue) layer.set(id, 0)
  while (queue.length) {
    const current = queue.shift()!
    const currentLayer = layer.get(current) ?? 0
    for (const target of outgoing.get(current) ?? []) {
      const candidate = currentLayer + 1
      if ((layer.get(target) ?? -1) < candidate) {
        layer.set(target, candidate)
        queue.push(target)
      }
    }
  }
  for (const node of nodes) if (!layer.has(node.id)) layer.set(node.id, 0)

  const lanes = new Map<number, typeof nodes>()
  for (const node of nodes) {
    const key = layer.get(node.id) ?? 0
    lanes.set(key, [...(lanes.get(key) ?? []), node])
  }
  const positions = new Map<string, { x: number; y: number }>()
  for (const [key, laneNodes] of [...lanes.entries()].sort(([a], [b]) => a - b)) {
    let y = 40
    for (const node of [...laneNodes].sort((a, b) => {
      const order = sortType === "name" ? a.name.localeCompare(b.name) : Number(a.id) - Number(b.id)
      return sortOrder === "ascending" ? order : -order
    })) {
      positions.set(node.id, { x: 40 + key * 360, y })
      y += 150 + Math.max(0, node.ports.length - 1) * 25
    }
  }
  return positions
}
