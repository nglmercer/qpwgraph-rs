import { defineStore } from "pinia"
import { computed, onScopeDispose, ref, shallowReactive, shallowRef } from "vue"
import { GraphClient, GraphError } from "@/bridge/client"
import { mockSnapshot } from "@/bridge/mock"
import { normalizeSnapshot } from "@/bridge/snapshot"
import type { Payload, UiCommand, UiSnapshot } from "@/bridge/types"
import { useSelectionStore } from "./selection"
import { errorText } from "./ui"

type Client = Pick<GraphClient, "connect" | "disconnect" | "request" | "onConnection" | "onSnapshot" | "onStatus">
type Node = UiSnapshot["nodes"][number]
type Effect = UiSnapshot["effectInstances"][number]
type Update<T> = { id: string; apply: (target: T) => T }

// Keep edits separate from the last service snapshot. Removing a rejected
// edit reveals the latest acknowledged value, even after another snapshot.
function pendingUpdates<T>(identify: (item: T) => string) {
  const pending = shallowReactive(new Set<Update<T>>())
  function project(items: T[]) {
    if (!pending.size) return items
    const byId = new Map(items.map((item) => [identify(item), item]))
    for (const { id, apply } of pending) {
      const item = byId.get(id)
      if (item) byId.set(id, apply(item))
    }
    return [...byId.values()]
  }
  function prune(items: T[]) {
    if (!pending.size) return
    const ids = new Set(items.map(identify))
    for (const update of pending) if (!ids.has(update.id)) pending.delete(update)
  }
  async function edit(id: string, apply: Update<T>["apply"], request: () => Promise<unknown>) {
    const update = { id, apply }
    pending.add(update)
    try {
      await request()
    } finally {
      pending.delete(update)
    }
  }
  return { edit, project, prune }
}

export const useSessionStore = defineStore("session", () => {
  const selection = useSelectionStore()
  const confirmed = shallowRef(normalizeSnapshot(mockSnapshot()))
  const nodeUpdates = pendingUpdates<Node>((node) => node.id)
  const effectUpdates = pendingUpdates<Effect>((effect) => effect.instanceId)
  const nodes = computed(() => nodeUpdates.project(confirmed.value.nodes))
  const snapshot = computed(() => ({
    ...confirmed.value,
    nodes: nodes.value,
    effectInstances: effectUpdates.project(confirmed.value.effectInstances),
  }))
  const links = computed(() => confirmed.value.links)
  const nodeById = computed(() => {
    const index = new Map(nodes.value.map((node) => [node.id, node]))
    return (id: string) => index.get(id)
  })
  const portById = computed(() => {
    const index = new Map(confirmed.value.nodes.flatMap((node) => node.ports.map((port) => [port.id, port] as const)))
    return (id: string) => index.get(id)
  })
  const recorderForNode = computed(() => {
    const index = new Map(confirmed.value.recorders.map((recorder) => [recorder.nodeId, recorder]))
    return (id: string) => index.get(id)
  })
  const videoFilterForNode = computed(() => {
    const index = new Map(confirmed.value.videoFilters.map((filter) => [filter.nodeId, filter]))
    return (id: string) => index.get(id)
  })
  const connected = ref(false)
  const snapshotReady = ref(false)
  const statusKind = ref<"demo" | "connected" | "message">("demo")
  const status = ref("")
  let client: Client | undefined

  function report(error: unknown) {
    if (error instanceof GraphError && error.code === "superseded") return
    statusKind.value = "message"
    status.value = errorText(error)
  }

  function disconnectService() {
    client?.disconnect()
    client = undefined
    connected.value = false
  }
  onScopeDispose(disconnectService)

  function connectService(url?: string, createClient: () => Client = () => new GraphClient()) {
    if (client) return
    const active = createClient()
    client = active
    active.onSnapshot = (next) => {
      nodeUpdates.prune(next.nodes)
      effectUpdates.prune(next.effectInstances)
      selection.prune(next)
      confirmed.value = next
      snapshotReady.value = true
      statusKind.value = next.backend === "browser-mock" ? "demo" : "connected"
      status.value = next.backend
    }
    active.onStatus = report
    active.onConnection = (online) => {
      connected.value = online
      if (!online) snapshotReady.value = false
    }
    active.connect(url)
  }

  async function rpc<K extends UiCommand>(type: K, payload: Payload<K>) {
    if (!connected.value || !client) throw new GraphError("offline", "service is not connected")
    return client.request(type, payload)
  }

  return {
    nodes,
    links,
    snapshot,
    nodeById,
    portById,
    recorderForNode,
    videoFilterForNode,
    connected,
    snapshotReady,
    status,
    statusKind,
    connectService,
    disconnectService,
    report,
    rpc,
    editNode: nodeUpdates.edit,
    editEffect: effectUpdates.edit,
  }
})

export type Session = ReturnType<typeof useSessionStore>
