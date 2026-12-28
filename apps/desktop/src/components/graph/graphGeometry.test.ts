import { expect, it } from "vitest"
import { mockSnapshot } from "@/bridge/mock"
import { hasVideoPanel, nodeHeight, portPosition, portRowTop, VIDEO_BLOCK_HEIGHT, PORT_LIST_TOP } from "./graphGeometry"

it("offers native previews only for a published stream", () => {
  const sample = mockSnapshot().nodes.find((n) => n.ports.length > 0)!
  const ports = sample.ports.map((port) => ({ ...port, portType: "Video" }))
  const idle = { ...sample, ports, nodeType: "NativeMedia", videoPreviewTarget: undefined }
  const active = { ...idle, videoPreviewTarget: "camera:18446744073709551614" }
  expect(hasVideoPanel(idle)).toBe(false)
  expect(hasVideoPanel(active)).toBe(true)
  expect(hasVideoPanel({ ...idle, nodeType: "VideoFilter" })).toBe(true)
  expect(nodeHeight(active) - nodeHeight(idle)).toBe(VIDEO_BLOCK_HEIGHT)
  expect(portRowTop(active, 0) - portRowTop(idle, 0)).toBe(VIDEO_BLOCK_HEIGHT - PORT_LIST_TOP)
})

it("anchors a preview link to the drag position and the latest native panel height", () => {
  const sample = mockSnapshot().nodes[0]
  const ports = sample.ports.map(port => ({ ...port, portType: "Video" }))
  const idle = { ...sample, nodeType: "NativeMedia", ports }
  const published = { ...idle, videoPreviewTarget: "camera:504403158265495557" }
  const anchor = portPosition(idle, ports[0].id)
  const position = { x: idle.x + 175, y: idle.y - 9 }
  expect(portPosition(published, ports[0].id, position)).toEqual({
    x: anchor.x + 175,
    y: anchor.y - 9 + VIDEO_BLOCK_HEIGHT - PORT_LIST_TOP,
  })
  expect(published.x).toBe(sample.x)
  expect(published.y).toBe(sample.y)
})
