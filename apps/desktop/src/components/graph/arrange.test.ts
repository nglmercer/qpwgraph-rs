import { expect, it } from "vitest"
import { mockSnapshot } from "@/bridge/mock"
import { computeArrangedPositions } from "./arrange"
import { nodeLayout } from "./graphGeometry"

it("places cyclic and disconnected components once without overlapping nodes", () => {
  const { nodes } = mockSnapshot()
  const links = [0, 1].map(index => ({
    id: String(index), mutable: true,
    outputPort: nodes[index].ports[0].id, inputPort: nodes[1-index].ports[0].id,
  }))
  const positions = computeArrangedPositions(nodes, links)
  expect(positions.size).toBe(nodes.length)
  for (const node of nodes) {
    const { x, y } = positions.get(node.id)!
    const bottom = y + nodeLayout(node, node.collapsed ? "collapsed" : "full").height
    for (const [other, position] of positions) {
      if (node.id !== other && position.x === x && position.y >= y) expect(position.y).toBeGreaterThan(bottom)
    }
  }
})

it("reserves every channel row when arranging automatic routes", () => {
  const { nodes } = mockSnapshot()
  const first = nodes[0]
  first.ports = Array.from({ length: 8 }, (_, index) => ({
    ...first.ports[0], id: String(index + 100),
  }))
  const positions = computeArrangedPositions(nodes.slice(0, 2), [])
  const top = positions.get(first.id)!
  const below = positions.get(nodes[1].id)!
  expect(below.x).toBe(top.x)
  expect(below.y).toBeGreaterThan(top.y + nodeLayout(first, "full").height)
})
