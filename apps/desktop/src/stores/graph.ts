import { defineStore } from "pinia"
import { GraphClient } from "@/bridge/client"
import { mockSnapshot } from "@/bridge/mock"
import type { UiLink, UiNode, UiSnapshot } from "@/bridge/types"

const client = new GraphClient()

export const useGraphStore = defineStore("graph", {
  state: () => ({
    snapshot: mockSnapshot() as UiSnapshot,
    status: "browser mock",
    selectedNodeIds: new Set<string>(),
    selectedLinkId: null as string | null,
    pendingPortId: null as string | null,
    pointerWorld: { x: 0, y: 0 },
    pan: { x: 24, y: 24 },
    zoom: 1,
    connected: false,
  }),
  getters: {
    nodes: (state) => state.snapshot.nodes,
    links: (state) => state.snapshot.links,
    nodeById: (state) => (id: string) => state.snapshot.nodes.find((node) => node.id === id),
    portById: (state) => (id: string) => {
      for (const node of state.snapshot.nodes) {
        const port = node.ports.find((candidate) => candidate.id === id)
        if (port) return port
      }
      return undefined
    },
  },
  actions: {
    connectService(url = "ws://127.0.0.1:48124") {
      client.onSnapshot = (snapshot) => {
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
    async connectPorts(outputPort: string, inputPort: string) {
      const exists = this.snapshot.links.some((link) => link.outputPort === outputPort && link.inputPort === inputPort)
      if (exists) return
      if (!this.connected) {
        this.addLocalLink(outputPort, inputPort)
        return
      }
      try {
        await client.request("connect", { outputPort, inputPort })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
      }
    },
    async disconnectSelected() {
      if (!this.selectedLinkId) return
      if (!this.connected) {
        this.snapshot.links = this.snapshot.links.filter((link) => link.id !== this.selectedLinkId)
        this.selectedLinkId = null
        return
      }
      const link = this.selectedLinkId
      this.selectedLinkId = null
      try {
        await client.request("disconnect", { link })
      } catch (error) {
        this.status = error instanceof Error ? error.message : String(error)
      }
    },
    async moveNode(node: string, x: number, y: number) {
      const target = this.nodeById(node)
      if (target) {
        target.x = x
        target.y = y
      }
      if (this.connected) {
        try {
          await client.request("moveNode", { node, x, y })
        } catch (error) {
          this.status = error instanceof Error ? error.message : String(error)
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
          id: `local-${Date.now()}`,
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
