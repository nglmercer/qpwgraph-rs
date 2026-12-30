import { expect, it } from "vitest"
import { mockSnapshot } from "@/bridge/mock"
import { canConnect, connectionPairs, matchPorts } from "./connections"
import { cubicPath, distanceToCubic, nodeLayout, pointOnCubic } from "./graphGeometry"

it("reserves exact channels before unlabelled outputs and Unknown types", () => {
  const [source, sink] = mockSnapshot().nodes
  source.ports.unshift({ ...source.ports[0], id: "unknown", portType: "Unknown" })
  source.ports[2] = { ...source.ports[1], name: "any", channel: null, id: "any" }
  source.ports.reverse()
  expect(connectionPairs(source, sink)).toEqual([{ output: "1", input: "3" }, { output: "any", input: "4" }])
  sink.ports.pop()
  source.ports.reverse()
  expect(connectionPairs(source, sink)).toEqual([{ output: "1", input: "3" }])
})

it("reassigns wildcard sinks to keep a constrained channel connected", () => {
  const [source, sink] = mockSnapshot().nodes
  Object.assign(source.ports[0], { channel: null, name: "any" })
  Object.assign(sink.ports[0], { channel: null, name: "any" })
  sink.ports[1].channel = "FL"
  expect(connectionPairs(source, sink)).toEqual([{ output: "1", input: "4" }, { output: "2", input: "3" }])
})

it("allows explicit same-node connections while excluding them from automatic matching", () => {
  const [source, sink] = mockSnapshot().nodes
  const output = source.ports[0]
  const input = sink.ports[0]
  expect(canConnect(input, output)).toBe(false)
  const localInput = { ...input, nodeId: source.id }
  expect(canConnect(output, localInput)).toBe(true)
  expect(matchPorts([output], [localInput])).toEqual([])
  expect(canConnect(output, { ...input, portType: "Video" })).toBe(false)
  expect(canConnect(output, { ...input, portType: "Unknown" })).toBe(true)
})

it("places hidden rows in the header and uses the actual row center without audio", () => {
  const [source] = mockSnapshot().nodes
  Reflect.deleteProperty(source, "audio")
  const full = nodeLayout(source, "full")
  expect(full.panelKind).toBeNull()
  expect(full.anchors.get("2")?.y).toBe(1 + full.headerH + 1.5 * full.rowPitch)
  for (const mode of ["collapsed", "thumbnail"] as const) {
    const layout = nodeLayout(source, mode)
    expect(layout.anchors.get("1")).toEqual(layout.anchors.get("2"))
    expect(layout.anchors.get("2")?.y).toBe(1 + layout.headerH / 2)
  }
})

it("samples and hit-tests reversed cubic controls using the rendered direction", () => {
  const start = { x: 100, y: 0 }
  const end = { x: 0, y: 100 }
  expect(cubicPath(start, end, false, true)).toBe("M 100 0 C 50 0, 50 100, 0 100")
  const point = pointOnCubic(start, end, 0.25, false, true)
  expect(distanceToCubic(point, start, end, false, true)).toBe(0)
  expect(distanceToCubic(point, start, end)).toBeGreaterThan(5)
})
