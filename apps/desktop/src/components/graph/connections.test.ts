import { expect, it } from "vitest"
import { mockSnapshot } from "@/bridge/mock"
import { connectionPairs } from "./connections"

it("matches both stereo channels in either drag direction even if inputs are reversed", () => {
  const [source, sink] = mockSnapshot().nodes
  sink.ports.reverse()
  const expected = [{ output: "1", input: "3" }, { output: "2", input: "4" }]
  expect(connectionPairs(source, sink)).toEqual(expected)
  expect(connectionPairs(sink, source)).toEqual(expected)
  expect(connectionPairs(source, sink, source.ports[1], sink.ports[1])).toEqual(expected)
  expect(connectionPairs(source, sink, source.ports[0])).toEqual(expected)
})

it("keeps named channel groups separate and never reuses a mono input", () => {
  const [source, sink, midi] = mockSnapshot().nodes
  source.ports.push({ ...source.ports[0], name: "monitor_FL", id: "7" })
  expect(connectionPairs(source, sink, source.ports[2])).toEqual([{ output: "7", input: "3" }])
  sink.ports.splice(1)
  sink.ports[0].channel = "MONO"
  expect(connectionPairs(source, sink)).toEqual([{ output: "1", input: "3" }])
  expect(connectionPairs(source, midi)).toEqual([])
  expect(connectionPairs(source, source)).toEqual([])
})
