import type { UiNode } from "@/bridge/types"

export const NODE_WIDTH = 244
export const NODE_HEADER_HEIGHT = 42
export const COLLAPSED_NODE_HEIGHT = 50
export const THUMBNAIL_NODE_HEIGHT = 62
export const HEADER_HEIGHT = 40
export const BODY_TOP = 41
export const AUDIO_BLOCK_HEIGHT = 45
export const RECORDER_BLOCK_HEIGHT = 68
export const VIDEO_BLOCK_HEIGHT = 38
export const PORT_LIST_TOP = 5
export const PORT_ROW_PITCH = 25
export const PORT_ROW_HEIGHT = 22
export const PIN_INSET = 10

export function splitPorts(node: UiNode) {
  const sinks = node.ports.filter((port) => port.direction === "Sink")
  const sources = node.ports.filter((port) => port.direction === "Source")
  return { sinks, sources, rows: Math.max(sinks.length, sources.length) }
}

export function isRecorder(node: UiNode) {
  return node.nodeType === "Recorder" || node.nodeType.toLowerCase().includes("recorder")
}

export function hasVideoPanel(node: UiNode) {
  if (node.nodeType === "NativeMedia") return !!node.videoPreviewTarget
  return node.ports.some((port) => port.portType === "Video")
}

export function hasAudioPanel(node: UiNode) {
  return node.ports.some((port) => port.portType === "Audio") && (node.audio.volumeReadable || node.audio.volumeWritable || node.audio.muteReadable || node.audio.muteWritable)
}

export function nodeHeight(node: UiNode, thumbnail = false, collapsed = false) {
  if (thumbnail) return THUMBNAIL_NODE_HEIGHT
  if (collapsed) return COLLAPSED_NODE_HEIGHT
  const controls = isRecorder(node) ? RECORDER_BLOCK_HEIGHT : hasAudioPanel(node) ? AUDIO_BLOCK_HEIGHT : hasVideoPanel(node) ? VIDEO_BLOCK_HEIGHT : 0
  return NODE_HEADER_HEIGHT + controls + 14 + splitPorts(node).rows * PORT_ROW_PITCH
}

export function portRowTop(node: UiNode, index: number) {
  const controls = isRecorder(node) ? RECORDER_BLOCK_HEIGHT : hasAudioPanel(node) ? AUDIO_BLOCK_HEIGHT : hasVideoPanel(node) ? VIDEO_BLOCK_HEIGHT : PORT_LIST_TOP
  return BODY_TOP + controls + index * PORT_ROW_PITCH
}

export function portPosition(node: UiNode, portId: string, position: { x: number; y: number } = node) {
  const port = node.ports.find((candidate) => candidate.id === portId)
  if (!port) return { x: position.x, y: position.y }
  const sameDirection = node.ports.filter((candidate) => candidate.direction === port.direction)
  const index = Math.max(0, sameDirection.findIndex((candidate) => candidate.id === port.id))
  return {
    x: position.x + (port.direction === "Source" ? NODE_WIDTH - PIN_INSET : PIN_INSET),
    y: position.y + portRowTop(node, index) + PORT_ROW_HEIGHT / 2,
  }
}

export function cubicPath(start: { x: number; y: number }, end: { x: number; y: number }, startOutgoing = true, endOutgoing = false) {
  const span = Math.max(Math.abs(end.x - start.x), Math.abs(end.y - start.y) * 0.5)
  const offset = Math.min(320, Math.max(45, span * 0.5))
  const startSign = startOutgoing ? 1 : -1
  const endSign = endOutgoing ? 1 : -1
  return `M ${start.x} ${start.y} C ${start.x + startSign * offset} ${start.y}, ${end.x + endSign * offset} ${end.y}, ${end.x} ${end.y}`
}

export function pointOnCubic(start: { x: number; y: number }, end: { x: number; y: number }, t: number) {
  const span = Math.max(Math.abs(end.x - start.x), Math.abs(end.y - start.y) * 0.5)
  const offset = Math.min(320, Math.max(45, span * 0.5))
  const c1 = { x: start.x + offset, y: start.y }
  const c2 = { x: end.x - offset, y: end.y }
  const mt = 1 - t
  return {
    x: mt ** 3 * start.x + 3 * mt ** 2 * t * c1.x + 3 * mt * t ** 2 * c2.x + t ** 3 * end.x,
    y: mt ** 3 * start.y + 3 * mt ** 2 * t * c1.y + 3 * mt * t ** 2 * c2.y + t ** 3 * end.y,
  }
}

export function distanceToCubic(point: { x: number; y: number }, start: { x: number; y: number }, end: { x: number; y: number }) {
  let minimum = Number.POSITIVE_INFINITY
  for (let index = 0; index <= 48; index += 1) {
    const sample = pointOnCubic(start, end, index / 48)
    minimum = Math.min(minimum, Math.hypot(point.x - sample.x, point.y - sample.y))
  }
  return minimum
}

export function nodeAccent(node: UiNode) {
  if (node.nodeType === "Effect") return "#5275b0"
  if (node.nodeType === "Recorder" || node.nodeType.toLowerCase().includes("recorder")) return "#b87741"
  if (node.nodeType === "AlsaMidi" || node.ports.some((port) => port.portType.includes("Midi"))) return "#8a5d9f"
  return "#3f5265"
}
