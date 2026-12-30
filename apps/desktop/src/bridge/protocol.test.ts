import { expect, expectTypeOf, it } from "vitest"
import { messages, requests } from "./fixtures/protocol"
import { PROTOCOL_VERSION, type Payload, type UiCommand } from "./types"

it("covers every command with one Rust-serialized request", () => {
  expectTypeOf<(typeof requests)[number]["type"]>().toEqualTypeOf<UiCommand>()
  expectTypeOf<Payload<"moveNode">>().toEqualTypeOf<{ node: string; x: number; y: number }>()
  expect(requests).toHaveLength(57)
  expect(new Set(requests.map(request => request.type)).size).toBe(requests.length)
})

it("pins the version, snapshot defaults and all response bodies", () => {
  expect(messages).toContainEqual({ type: "hello", protocolVersion: PROTOCOL_VERSION, backend: "demo" })
  const event = messages.find(message => message.type === "event")
  expect(event?.snapshot).toMatchObject({
    protocolVersion: PROTOCOL_VERSION,
    patchbayRecentPaths: [],
    patchbayReconcile: { warnings: [] },
    patchbayRules: [{ statusKey: "", detail: "" }],
    nodes: [{ collapsed: false, iconName: null, audio: { meterRms: 0, meterPeak: 0 } }],
  })
  const responses = messages.filter(message => message.type === "response")
  expect(responses.filter(response => response.ok)).toEqual([
    { type: "response", id: 1, ok: true, snapshot: event?.snapshot },
    { type: "response", id: 2, ok: true, diagnostics: "report" },
    { type: "response", id: 57, ok: true, preview: { image: null, status: "waiting" } },
  ])
  const failures = responses.filter(response => !response.ok)
  expect(failures.map(response => response.error.code)).toEqual(["backend", "invalid_request", "service_stopped"])
  for (const failure of failures) expect(failure.error.requestId).toBe(failure.id)
})
