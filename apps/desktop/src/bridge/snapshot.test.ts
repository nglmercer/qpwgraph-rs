import { expect, it } from "vitest"
import { makeLink, makeNode, makePort, makeSnapshot } from "@/test/factories"
import { normalizeSnapshot, validateSnapshot } from "./snapshot"
import { defaultAudioState } from "./mock"

it("rejects incompatible versions, repeated IDs and dangling references", () => {
  const first = makeNode()
  const duplicate = makeNode({ id: "other", ports: [makePort({ id: first.ports[0].id, nodeId: "other" })] })
  expect(() => validateSnapshot(makeSnapshot({ protocolVersion: 2 }))).toThrow(/protocol/)
  expect(() => validateSnapshot(makeSnapshot({ nodes: [first, first] }))).toThrow(/node/)
  expect(() => validateSnapshot(makeSnapshot({ nodes: [first, duplicate] }))).toThrow(/port/)
  expect(() => validateSnapshot(makeSnapshot({ nodes: [makeNode({ ports: [makePort({ nodeId: "missing" })] })] }))).toThrow(/port/)
  expect(() => validateSnapshot(makeSnapshot({ links: [makeLink({ inputPort: "missing" })] }))).toThrow(/link/)
  expect(() => validateSnapshot(makeSnapshot({ links: [makeLink(), makeLink()] }))).toThrow(/link/)
})

it("normalizes missing audio without modifying the incoming snapshot", () => {
  const incoming = makeSnapshot()
  Reflect.deleteProperty(incoming.nodes[0], "audio")
  const normalized = normalizeSnapshot(incoming)
  expect(normalized.nodes[0].audio).toEqual(defaultAudioState())
  expect(incoming.nodes[0].audio).toBeUndefined()
})
