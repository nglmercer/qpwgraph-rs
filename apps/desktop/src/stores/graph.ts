import { defineStore } from "pinia"
import { markRaw } from "vue"
import { GraphClient } from "@/bridge/client"
import { mockSnapshot } from "@/bridge/mock"
import type { UiLink, UiNode, UiPort, UiSettings, UiSnapshot } from "@/bridge/types"

const client = new GraphClient()
type Position = Pick<UiNode, "x" | "y">
type PendingMove = { position: Position; confirmed: Position }

export const useGraphStore = defineStore("graph", {
  state: () => ({
    viewportWidth: 0,
    viewportHeight: 0,
    panX: 48,
    panY: 48,
    zoom: 1,
    snapshot: mockSnapshot() as UiSnapshot,
    status: "browser mock",
    selectedNodeIds: new Set<string>(),
    // The map is bookkeeping only. Each request has a distinct identity.
    pendingMoves: markRaw(new Map<string, PendingMove>()),
    selectedLinkId: null as string | null,
    pendingPortId: null as string | null,
    pointerWorld: { x: 0, y: 0 },
    connected: false,
  }),
  getters: {
    nodes: (state) => state.snapshot.nodes,
    links: (state) => state.snapshot.links,
    nodeById: (state) => {
      const nodes = new Map(state.snapshot.nodes.map(node => [node.id, node]))
      return (id: string) => nodes.get(id)
    },
    portById: (state) => {
      const ports = new Map<string, UiPort>()
      for (const node of state.snapshot.nodes) {
        for (const port of node.ports) ports.set(port.id, port)
      }
      return (id: string) => ports.get(id)
    },
  },
  actions: {
    zoomAt(factor: number, atX?: number, atY?: number) {
      const x = atX ?? this.viewportWidth / 2
      const y = atY ?? this.viewportHeight / 2
      const target = Math.min(2.5, Math.max(0.35, this.zoom * factor))
      const ratio = target / this.zoom
      this.panX = x - (x - this.panX) * ratio
      this.panY = y - (y - this.panY) * ratio
      this.zoom = target
    },
    connectService(url = "ws://127.0.0.1:48124") {
      client.onSnapshot = (snapshot) => {
        // A group drop produces one full snapshot per moved node. Preserve
        // only unacknowledged coordinates, accepting all other live changes.
        if (this.pendingMoves.size) {
          const missing = new Set(this.pendingMoves.keys())
          snapshot.nodes = snapshot.nodes.map(node => {
            const move = this.pendingMoves.get(node.id)
            if (!move) return node
            missing.delete(node.id)
            move.confirmed = { x: node.x, y: node.y }
            return { ...node, ...move.position }
          })
          for (const id of missing) this.pendingMoves.delete(id)
        }
        this.snapshot = snapshot
        this.connected = true
        this.status = `connected · ${snapshot.backend}`
      }
      client.onStatus = (status) => {
        this.status = status
      }
      client.onConnection = (connected) => {
        this.connected = connected
      }
      client.connect(url)
    },
    disconnectService() {
      client.disconnect()
    },
    async refresh() {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("getSnapshot", {})
    },
    async connectPorts(outputPort: string, inputPort: string) {
      const exists = this.snapshot.links.some((link) => link.outputPort === outputPort && link.inputPort === inputPort)
      if (exists) return true
      if (!this.connected) {
        this.addLocalLink(outputPort, inputPort)
        return true
      }
      try {
        await client.request("connect", { outputPort, inputPort })
        return true
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
        return false
      }
    },
    async disconnectLink(link: string) {
      if (!this.connected) {
        this.snapshot.links = this.snapshot.links.filter((candidate) => candidate.id !== link)
        if (this.selectedLinkId === link) this.selectedLinkId = null
        return true
      }
      try {
        await client.request("disconnect", { link })
        if (this.selectedLinkId === link) this.selectedLinkId = null
        return true
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
        return false
      }
    },
    async disconnectSelected() {
      if (!this.selectedLinkId) return
      await this.disconnectLink(this.selectedLinkId)
    },
    async disconnectAll() {
      const links = this.snapshot.links.filter((link) => link.mutable).map((link) => link.id)
      for (const link of links) await this.disconnectLink(link)
    },
    async disconnectNode(nodeId: string) {
      const node = this.nodeById(nodeId)
      if (!node) return
      const portIds = new Set(node.ports.map((port) => port.id))
      const links = this.snapshot.links.filter((link) => portIds.has(link.outputPort) || portIds.has(link.inputPort)).map((link) => link.id)
      for (const link of links) await this.disconnectLink(link)
    },
    async moveNode(node: string, x: number, y: number) {
      const target = this.nodeById(node)
      if (!target) return false
      const confirmed = this.pendingMoves.get(node)?.confirmed ?? { x: target.x, y: target.y }
      const move = { position: { x, y }, confirmed }
      Object.assign(target, move.position)
      if (!this.connected) return true
      this.pendingMoves.set(node, move)
      try {
        await client.request("moveNode", { node, x, y })
        return true
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
        return false
      } finally {
        // GraphClient delivers the service snapshot before resolving. On
        // rejection the last confirmed position is the rollback target.
        if (this.pendingMoves.get(node) === move) {
          this.pendingMoves.delete(node)
          const current = this.nodeById(node)
          if (current) Object.assign(current, move.confirmed)
        }
      }
    },
    async setVolume(node: string, value: number) {
      const target = this.nodeById(node)
      if (target) target.audio.volume = value
      if (this.connected) {
        try {
          await client.request("setVolume", { node, value })
        } catch (error) {
          this.status = error instanceof Error ? error.message : String(error)
        }
      }
    },
    async createEffect(effectId: string, x?: number, y?: number) {
      if (!this.connected) throw new Error("service is not connected")
      try {
        await client.request("createEffect", { effectId, ...(x === undefined ? {} : { x }), ...(y === undefined ? {} : { y }) })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
        throw error
      }
    },
    async setEffectEnabled(instanceId: string, enabled: boolean) {
      if (!this.connected) return
      try {
        await client.request("setEffectEnabled", { instanceId, enabled })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
      }
    },
    async setEffectParameter(instanceId: string, parameter: string, value: number) {
      const instance = this.snapshot.effectInstances.find((candidate) => candidate.instanceId === instanceId)
      if (instance) instance.parameters[parameter] = value
      if (!this.connected) return
      try {
        await client.request("setEffectParameter", { instanceId, parameter, value })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
      }
    },
    async removeEffect(instanceId: string) {
      if (!this.connected) return
      try {
        await client.request("removeEffect", { instanceId })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
      }
    },
    recorderForNode(nodeId: string) {
      return this.snapshot.recorders.find((recorder) => recorder.nodeId === nodeId)
    },
    async createRecorder(x?: number, y?: number) {
      if (!this.connected) throw new Error("service is not connected")
      try {
        await client.request("createRecorder", { ...(x === undefined ? {} : { x }), ...(y === undefined ? {} : { y }) })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
        throw error
      }
    },
    async recorderAction(action: "removeRecorder" | "startRecording" | "stopRecording" | "discardRecording" | "saveRecording", recorder: string, path?: string) {
      if (!this.connected) return
      try {
        await client.request(action, { recorder, ...(path === undefined ? {} : { path }) })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
      }
    },
    async patchbayAction(action: "savePatchbay" | "loadPatchbay" | "snapshotPatchbay", pinned?: boolean, path?: string) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request(action, {
        ...(pinned === undefined ? {} : { pinned }),
        ...(path === undefined ? {} : { path }),
      })
    },
    async setPatchbayDirectory(path: string) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("setPatchbayDirectory", { path })
    },
    async setPatchbayActivated(activated: boolean) {
      if (!this.connected) return
      await client.request("setPatchbayActivated", { activated })
    },
    async setPatchbayRulePinned(index: number, pinned: boolean) {
      if (!this.connected) return
      await client.request("setPatchbayRulePinned", { index, pinned })
    },
    async removePatchbayRule(index: number) {
      if (!this.connected) return
      await client.request("removePatchbayRule", { index })
    },
    async addPatchbayRule(outputNode: string, outputPort: string, inputNode: string, inputPort: string) {
      if (!this.connected) return
      await client.request("addPatchbayRule", { outputNode, outputPort, inputNode, inputPort })
    },
    async setPatchbayRule(index: number, outputNode: string, outputPort: string, inputNode: string, inputPort: string) {
      if (!this.connected) return
      await client.request("setPatchbayRule", { index, outputNode, outputPort, inputNode, inputPort })
    },
    async savePatchbayProfile(name: string) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("savePatchbayProfile", { name })
    },
    async loadPatchbayProfile(name: string) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("loadPatchbayProfile", { name })
    },
    videoFilterForNode(nodeId: string) {
      return this.snapshot.videoFilters.find((filter) => filter.nodeId === nodeId)
    },
    async createVideoFilter(filterId: string, x?: number, y?: number) {
      if (!this.connected) throw new Error("service is not connected")
      const payload: Record<string, unknown> = { filterId, ...(x === undefined ? {} : { x }), ...(y === undefined ? {} : { y }) }
      if (filterId === "crop") payload.crop = [0, 0, 640, 480]
      if (filterId === "scale") payload.scale = [640, 480]
      await client.request("createVideoFilter", payload)
    },
    async removeVideoFilter(instanceId: string) {
      if (!this.connected) return
      await client.request("removeVideoFilter", { instanceId })
    },
    async setVideoFilterEnabled(instanceId: string, enabled: boolean) {
      if (!this.connected) return
      await client.request("setVideoFilterEnabled", { instanceId, enabled })
    },
    async saveRecoveredRecording(index: number, path: string) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("saveRecoveredRecording", { index, path })
    },
    async discardRecoveredRecording(index: number) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("discardRecoveredRecording", { index })
    },
    async saveConfig(settings: UiSettings) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("saveConfig", { settings })
    },
    async setNodeAppearance(node: string, customName: string, color: string, collapsed: boolean) {
      const target = this.nodeById(node)
      if (target) {
        target.collapsed = collapsed
        target.customName = customName || undefined
        target.customColor = color || undefined
      }
      if (!this.connected) return
      try {
        await client.request("setNodeAppearance", { node, customName, color, collapsed })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
        throw error
      }
    },
    async getNodeDiagnostics(node: string) {
      if (!this.connected) throw new Error("service is not connected")
      return client.request<{ diagnostics?: string }>("getNodeDiagnostics", { node })
    },
    async getEffectDiagnostics(instanceId: string) {
      if (!this.connected) throw new Error("service is not connected")
      return client.request<{ diagnostics?: string }>("getEffectDiagnostics", { instanceId })
    },
    async getPatchbayDiagnostics() {
      if (!this.connected) throw new Error("service is not connected")
      return client.request<{ diagnostics?: string }>("getPatchbayDiagnostics", {})
    },
    async getVideoPreview(target: string) {
      if (!this.connected) throw new Error("service is not connected")
      return client.request<{ preview?: { image?: string | null; status?: string } }>("getVideoPreview", { target })
    },
    async startScreenCast(source: "monitor" | "window" | "virtual") {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("startScreenCast", { source })
    },
    async stopScreenCast() {
      if (!this.connected) return
      await client.request("stopScreenCast", {})
    },
    async createVirtualDisplay() {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("createVirtualDisplay", {})
    },
    async stopVirtualDisplay() {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("stopVirtualDisplay", {})
    },
    async startRelayHost(options: { deviceName: string; pin: string; port: number; codec: string; frameMs: number; transport: string; autoConnectTrusted: boolean }) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("startRelayHost", options)
    },
    async stopRelayHost() {
      if (!this.connected) return
      await client.request("stopRelayHost", {})
    },
    async connectRelay(target: string, pin: string, mode?: string) {
      if (!this.connected) throw new Error("service is not connected")
      await client.request("connectRelay", { target, pin, mode })
    },
    async cancelRelayConnect() {
      if (!this.connected) return
      await client.request("cancelRelayConnect", {})
    },
    async disconnectRelay(session: string) {
      if (!this.connected) return
      await client.request("disconnectRelay", { session })
    },
    async startRelayDiscovery() {
      if (!this.connected) return
      await client.request("startRelayDiscovery", {})
    },
    async stopRelayDiscovery() {
      if (!this.connected) return
      await client.request("stopRelayDiscovery", {})
    },
    async acceptRelayEnrollment(transactionId: string) {
      if (!this.connected) return
      await client.request("acceptRelayEnrollment", { transactionId })
    },
    async rejectRelayEnrollment(transactionId: string) {
      if (!this.connected) return
      await client.request("rejectRelayEnrollment", { transactionId })
    },
    async removeRelayTrustedPeer(peerId: string) {
      if (!this.connected) return
      await client.request("removeRelayTrustedPeer", { peerId })
    },
    async setRelaySendSource(source: string) {
      if (!this.connected) return
      await client.request("setRelaySendSource", { source })
    },
    async setRelayReceiveSink(sink: string) {
      if (!this.connected) return
      await client.request("setRelayReceiveSink", { sink })
    },
    async setRelayPlaybackEnabled(enabled: boolean) {
      if (!this.connected) return
      await client.request("setRelayPlaybackEnabled", { enabled })
    },
    async setRelayPlaybackGain(gain: number) {
      if (!this.connected) return
      await client.request("setRelayPlaybackGain", { gain })
    },
    async setRelayPlaybackMuted(muted: boolean) {
      if (!this.connected) return
      await client.request("setRelayPlaybackMuted", { muted })
    },
    async setMuted(node: string, muted: boolean) {
      const target = this.nodeById(node)
      if (target) target.audio.muted = muted
      if (this.connected) {
        try {
          await client.request("setMuted", { node, muted })
        } catch (error) {
          this.status = error instanceof Error ? error.message : String(error)
        }
      }
    },
    addLocalLink(outputPort: string, inputPort: string) {
      const exists = this.snapshot.links.some((link) => link.outputPort === outputPort && link.inputPort === inputPort)
      if (!exists) {
        this.snapshot.links.push({
          id: `local-${outputPort}-${inputPort}`,
          outputPort,
          inputPort,
          mutable: true,
        })
      }
    },
    selectNode(node: UiNode, additive = false) {
      if (!additive) this.selectedNodeIds.clear()
      if (additive && this.selectedNodeIds.has(node.id)) this.selectedNodeIds.delete(node.id)
      else this.selectedNodeIds.add(node.id)
      this.selectedLinkId = null
    },
    selectLink(link: UiLink) {
      this.selectedLinkId = link.id
      this.selectedNodeIds.clear()
    },
    clearSelection() {
      this.selectedNodeIds.clear()
      this.selectedLinkId = null
    },
  },
})
