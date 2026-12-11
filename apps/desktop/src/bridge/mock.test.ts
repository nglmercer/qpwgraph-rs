import { describe, expect, it } from "vitest"
import { mockSnapshot } from "./mock"

describe("mockSnapshot", () => {
  it("uses unique node and port ids", () => {
    const snapshot = mockSnapshot()
    const nodeIds = snapshot.nodes.map((node) => node.id)
    const portIds = snapshot.nodes.flatMap((node) => node.ports.map((port) => port.id))
    expect(new Set(nodeIds).size).toBe(nodeIds.length)
    expect(new Set(portIds).size).toBe(portIds.length)
  })

  it("contains compatible audio and midi endpoint pairs", () => {
    const snapshot = mockSnapshot()
    const ports = snapshot.nodes.flatMap((node) => node.ports)
    for (const portType of ["Audio", "MidiJack"]) {
      expect(ports.some((port) => port.portType === portType && port.direction === "Source")).toBe(true)
      expect(ports.some((port) => port.portType === portType && port.direction === "Sink")).toBe(true)
    }
  })
})
