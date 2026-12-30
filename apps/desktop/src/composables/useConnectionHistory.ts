import type { UiLink } from "@/bridge/types"
import { canConnect, type PortPair, type PortRef } from "@/components/graph/connections"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"

export function useConnectionHistory() {
  const graph = useGraphStore()
  const app = useAppStore()

  function resolve(ref: PortRef) {
    const port = graph.portById(ref.portId)
    return port?.nodeId === ref.nodeId ? port : undefined
  }

  function findLink({ output, input }: PortPair) {
    return graph.links.find(link => link.outputPort === output.portId && link.inputPort === input.portId)
  }

  function stillPresent(original: UiLink) {
    return graph.links.some(link => link.mutable && link.id === original.id
      && link.outputPort === original.outputPort && link.inputPort === original.inputPort)
  }

  async function connect(pair: PortPair, patchbayPinned?: boolean) {
    const output = resolve(pair.output)
    const input = resolve(pair.input)
    if (!output || !input || !canConnect(output, input)) throw new Error(app.t("status.easy_connect_no_pairs"))
    if (findLink(pair)) return false
    if (!await graph.connectPorts(output.id, input.id, patchbayPinned)) throw new Error(graph.status)
    return true
  }

  async function disconnect(pair: PortPair) {
    const link = findLink(pair)
    if (!link) return
    if (!link.mutable || !resolve(pair.output) || !resolve(pair.input) || !await graph.disconnectLink(link.id)) {
      throw new Error(graph.status)
    }
  }

  async function connectPairs(pairs: PortPair[], original?: { link: UiLink; pair: PortPair }) {
    if (!pairs.length) {
      app.notify(app.t("status.easy_connect_no_pairs"), true)
      return
    }
    const created: PortPair[] = []
    let removed: { pair: PortPair; patchbayPinned: boolean } | undefined
    try {
      for (const pair of pairs) {
        if (await connect(pair)) created.push(pair)
      }
      const link = original && findLink(original.pair)
      if (original && link?.id === original.link.id && link.mutable) {
        const patchbayPinned = link.patchbayPinned ?? false
        if (!await graph.disconnectLink(link.id)) throw new Error(graph.status)
        removed = { pair: original.pair, patchbayPinned }
      } else if (!created.length) {
        app.notify(app.t("status.easy_connect_existing", { existing: pairs.length }))
      }
    } catch (error) {
      app.notifyError(error)
    }
    // Even a partial batch must be undoable without touching pre-existing links.
    if (!created.length && !removed) return
    app.pushHistory({
      description: app.t("history.connect_ports"),
      undo: async () => {
        if (removed) await connect(removed.pair, removed.patchbayPinned)
        for (const pair of created) await disconnect(pair)
      },
      redo: async () => {
        for (const pair of created) await connect(pair)
        if (removed) await disconnect(removed.pair)
      },
    })
  }

  return { resolve, stillPresent, connectPairs }
}
