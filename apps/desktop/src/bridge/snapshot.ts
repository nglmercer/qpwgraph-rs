import { defaultAudioState } from "./mock"
import { GraphError } from "./errors"
import { defaultRelayStatus } from "./relay"
import { PROTOCOL_VERSION, type UiSnapshot } from "./types"

export function checkVersion(version: number) {
  if (version !== PROTOCOL_VERSION) {
    throw new GraphError("protocol", `Unsupported graph protocol ${version} (expected ${PROTOCOL_VERSION})`)
  }
}

export function validateSnapshot(snapshot: UiSnapshot) {
  if (!snapshot || !Array.isArray(snapshot.nodes) || !Array.isArray(snapshot.links)) {
    throw new GraphError("snapshot", "Invalid graph snapshot")
  }
  checkVersion(snapshot.protocolVersion)
  if (
    !snapshot.settings ||
    !snapshot.capabilities ||
    !snapshot.relay ||
    !snapshot.virtualDisplay ||
    !snapshot.screenCast ||
    ![
      snapshot.effectInstances,
      snapshot.effectDescriptors,
      snapshot.videoFilters,
      snapshot.patchbayRules,
      snapshot.recorders,
      snapshot.recoveredRecordings,
    ].every(Array.isArray)
  ) {
    throw new GraphError("snapshot", "Incomplete graph snapshot")
  }
  const nodes = new Set<string>()
  const ports = new Set<string>()
  const links = new Set<string>()
  for (const node of snapshot.nodes) {
    if (typeof node.id !== "string" || nodes.has(node.id) || !Array.isArray(node.ports)) {
      throw new GraphError("snapshot", "Invalid or duplicate node")
    }
    nodes.add(node.id)
    for (const port of node.ports) {
      if (typeof port.id !== "string" || ports.has(port.id) || port.nodeId !== node.id) {
        throw new GraphError("snapshot", "Invalid or duplicate port")
      }
      ports.add(port.id)
    }
  }
  for (const link of snapshot.links) {
    if (
      typeof link.id !== "string" ||
      links.has(link.id) ||
      !ports.has(link.inputPort) ||
      !ports.has(link.outputPort)
    ) {
      throw new GraphError("snapshot", "Invalid or duplicate link")
    }
    links.add(link.id)
  }
}

export function normalizeSnapshot(snapshot: UiSnapshot): UiSnapshot {
  validateSnapshot(snapshot)
  const relay = snapshot.relay
  const defaults = defaultRelayStatus()
  return {
    ...snapshot,
    nodes: snapshot.nodes.map((node) => (node.audio ? node : { ...node, audio: defaultAudioState() })),
    relay: {
      ...defaults,
      ...relay,
      sendSource: relay.sendSource ?? defaults.sendSource,
      receiveSink: relay.receiveSink ?? defaults.receiveSink,
      sendSources: relay.sendSources ?? defaults.sendSources,
      receiveSinks: relay.receiveSinks ?? defaults.receiveSinks,
      playback: relay.playback ?? defaults.playback,
    },
  }
}
