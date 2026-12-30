import type { UiLink, UiNode } from "@/bridge/types"
import { NODE_WIDTH, nodeLayout } from "./graphGeometry"

export function computeArrangedPositions(
  nodes: UiNode[],
  links: UiLink[],
  sortType: "name" | "id" = "id",
  sortOrder: "ascending" | "descending" = "ascending",
  thumbnail = false,
  collator = new Intl.Collator("en", { numeric: true }),
) {
  const owners = new Map(nodes.flatMap((node) => node.ports.map((port) => [port.id, node.id] as const)))
  const outgoing = new Map(nodes.map((node) => [node.id, new Set<string>()]))
  const incoming = new Map(nodes.map((node) => [node.id, 0]))
  for (const link of links) {
    const source = owners.get(link.outputPort)
    const target = owners.get(link.inputPort)
    if (!source || !target || source === target || outgoing.get(source)!.has(target)) continue
    outgoing.get(source)!.add(target)
    incoming.set(target, incoming.get(target)! + 1)
  }

  const layers = new Map(nodes.map((node) => [node.id, 0]))
  const ready = nodes.filter((node) => !incoming.get(node.id)).map((node) => node.id)
  const unplaced = new Set(layers.keys())
  let cursor = 0
  for (const id of unplaced) {
    // A cycle has no root. Treat its first remaining node as a source
    // and ignore back edges so every node is processed exactly once.
    if (cursor === ready.length && incoming.get(id)) ready.push(id)
    while (cursor < ready.length) {
      const current = ready[cursor++]
      unplaced.delete(current)
      for (const target of outgoing.get(current)!) {
        if (!unplaced.has(target)) continue
        layers.set(target, Math.max(layers.get(target)!, layers.get(current)! + 1))
        incoming.set(target, incoming.get(target)! - 1)
        if (!incoming.get(target)) ready.push(target)
      }
    }
  }

  const order = sortOrder === "ascending" ? 1 : -1
  const sorted = [...nodes].sort((a, b) => order * collator.compare(a[sortType], b[sortType]))
  const positions = new Map<string, { x: number; y: number }>()
  const nextY = new Map<number, number>()
  for (const node of sorted) {
    const layer = layers.get(node.id)!
    const y = nextY.get(layer) ?? 40
    const mode = thumbnail ? "thumbnail" : node.collapsed ? "collapsed" : "full"
    positions.set(node.id, { x: 40 + layer * (NODE_WIDTH + 116), y })
    // Positions persist when Easy mode expands to individual channels.
    nextY.set(layer, y + nodeLayout(node, mode).height + 32)
  }
  return positions
}
