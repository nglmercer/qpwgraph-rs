import { defineStore } from "pinia"
import type { UiLink, UiNode, UiSnapshot } from "@/bridge/types"

export const useSelectionStore = defineStore("selection", {
  state: () => ({
    selectedNodeIds: new Set<string>(),
    selectedLinkId: null as string | null,
  }),
  actions: {
    prune(snapshot: UiSnapshot) {
      const nodes = new Set(snapshot.nodes.map((node) => node.id))
      for (const id of this.selectedNodeIds) if (!nodes.has(id)) this.selectedNodeIds.delete(id)
      if (!snapshot.links.some((link) => link.id === this.selectedLinkId)) this.selectedLinkId = null
    },
    setNodes(ids: Iterable<string>) {
      this.selectedNodeIds = new Set(ids)
      this.selectedLinkId = null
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
