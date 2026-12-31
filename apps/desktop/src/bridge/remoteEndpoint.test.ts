import { expect, it } from "vitest"
import { remoteEndpoint } from "./remoteEndpoint"

it.each([
  [" pc.local ", "ws://pc.local:48124/"],
  ["10.0.2.2:9000", "ws://10.0.2.2:9000/"],
  ["ws://[::1]", "ws://[::1]:48124/"],
  ["ws://host:80", "ws://host/"],
  ["wss://pc.local/graph", "wss://pc.local/graph"],
])("resolves remote address %s", (input, url) => {
  expect(remoteEndpoint(input)).toBe(url)
})

it.each(["", "ws://", "http://pc", "file:///foo", "ws://a@b", "pc#x", "pc?token=1", "bad host", "pc:", "pc:0", "pc:65536", "pc:-1"])("rejects %s", (input) => {
  expect(remoteEndpoint(input)).toBeNull()
})
