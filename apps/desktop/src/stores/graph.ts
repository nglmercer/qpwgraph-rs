import { defineStore, storeToRefs } from "pinia"
import type { UiSettings } from "@/bridge/types"
import { canConnect } from "@/components/graph/connections"
import { createEffectsApi } from "./api/effects"
import { createPatchbayApi } from "./api/patchbay"
import { createRelayApi } from "./api/relay"
import { createVideoApi } from "./api/video"
import { useSelectionStore } from "./selection"
import { useSessionStore } from "./session"
import { useViewportStore } from "./viewport"

export const useGraphStore = defineStore("graph", () => {
  const session = useSessionStore()
  const viewport = useViewportStore()
  const selection = useSelectionStore()
  const { rpc, editNode } = session

  // Canvas batch operations need a per-item result to record partial success.
  async function attempt(request: () => Promise<unknown>) {
    try {
      await request()
      return true
    } catch (error) {
      session.report(error)
      return false
    }
  }

  async function connectPorts(outputPort: string, inputPort: string, patchbayPinned?: boolean) {
    if (session.links.some((link) => link.outputPort === outputPort && link.inputPort === inputPort)) return true
    const output = session.portById(outputPort)
    const input = session.portById(inputPort)
    if (!output || !input || !canConnect(output, input) || !session.snapshot.capabilities.connect) {
      session.report("Cannot connect these ports")
      return false
    }
    return attempt(() => rpc("connect", { outputPort, inputPort, patchbayPinned }))
  }

  async function disconnectLink(link: string) {
    if (!session.snapshot.capabilities.disconnect || !session.links.some((item) => item.id === link && item.mutable)) {
      session.report("Cannot disconnect this link")
      return false
    }
    const result = await attempt(() => rpc("disconnect", { link }))
    if (result && selection.selectedLinkId === link) selection.selectedLinkId = null
    return result
  }

  async function disconnectAll(nodeId?: string) {
    const links = session.links.filter(
      (link) =>
        link.mutable &&
        (nodeId === undefined ||
          session.portById(link.outputPort)?.nodeId === nodeId ||
          session.portById(link.inputPort)?.nodeId === nodeId),
    )
    for (const link of links) {
      if (!(await disconnectLink(link.id))) throw new Error(session.status)
    }
  }

  function moveNode(node: string, x: number, y: number) {
    if (!session.nodeById(node)) {
      session.report("Node is no longer available")
      return Promise.resolve(false)
    }
    return attempt(() =>
      editNode(
        node,
        (item) => ({ ...item, x, y }),
        () => rpc("moveNode", { node, x, y }),
      ),
    )
  }

  function setVolume(node: string, value: number) {
    return editNode(
      node,
      (item) => ({
        ...item,
        audio: { ...item.audio, volume: value },
      }),
      () => rpc("setVolume", { node, value }),
    )
  }

  function setMuted(node: string, muted: boolean) {
    return editNode(
      node,
      (item) => ({
        ...item,
        audio: { ...item.audio, muted },
      }),
      () => rpc("setMuted", { node, muted }),
    )
  }

  function setNodeAppearance(node: string, customName: string, color: string, collapsed: boolean) {
    return editNode(
      node,
      (item) => ({
        ...item,
        customName: customName || undefined,
        customColor: color || undefined,
        collapsed,
      }),
      () => rpc("setNodeAppearance", { node, customName, color, collapsed }),
    )
  }

  return {
    ...storeToRefs(session),
    ...storeToRefs(viewport),
    ...storeToRefs(selection),
    ...createEffectsApi(session),
    ...createPatchbayApi(session),
    ...createRelayApi(session),
    ...createVideoApi(session),
    connectService: session.connectService,
    disconnectService: session.disconnectService,
    setPan: viewport.setPan,
    panBy: viewport.panBy,
    zoomAt: viewport.zoomAt,
    setZoom: viewport.setZoom,
    selectNode: selection.selectNode,
    selectLink: selection.selectLink,
    clearSelection: selection.clearSelection,
    setNodes: selection.setNodes,
    connectPorts,
    disconnectLink,
    disconnectAll,
    disconnectNode: (nodeId: string) => disconnectAll(nodeId),
    moveNode,
    setVolume,
    setMuted,
    setNodeAppearance,
    refresh: async () => {
      await rpc("getSnapshot", {})
    },
    saveConfig: async (settings: UiSettings) => {
      await rpc("saveConfig", { settings })
    },
    getNodeDiagnostics: (node: string) => rpc("getNodeDiagnostics", { node }),
    getEffectDiagnostics: (instanceId: string) => rpc("getEffectDiagnostics", { instanceId }),
    getPatchbayDiagnostics: () => rpc("getPatchbayDiagnostics", {}),
  }
})
