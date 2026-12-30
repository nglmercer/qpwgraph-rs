import { mockSnapshot } from "@/bridge/mock"
import type { UiLink, UiNode, UiPort, UiSnapshot } from "@/bridge/types"

export function makePort(overrides: Partial<UiPort> = {}): UiPort {
  return { ...mockSnapshot().nodes[0].ports[0], ...overrides }
}

export function makeNode(overrides: Partial<UiNode> = {}): UiNode {
  const node = mockSnapshot().nodes[0]
  const id = overrides.id ?? node.id
  const ports = node.ports.map((port) => ({ ...port, nodeId: id, id: id + ":" + port.id }))
  return { ...node, ports, ...overrides }
}

export function makeLink(overrides: Partial<UiLink> = {}): UiLink {
  return { id: "link", outputPort: "1", inputPort: "3", mutable: true, ...overrides }
}

export function makeSnapshot(overrides: Partial<UiSnapshot> = {}): UiSnapshot {
  return { ...mockSnapshot(), ...overrides }
}
