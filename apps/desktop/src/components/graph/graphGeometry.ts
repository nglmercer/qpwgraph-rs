import type { UiNode } from "@/bridge/types"

export const NODE_WIDTH = 244
export const HEADER_H = 40
export const COLLAPSED_NODE_HEIGHT = 50
export const THUMBNAIL_NODE_HEIGHT = 62
export const BODY_TOP = HEADER_H
export const AUDIO_BLOCK_HEIGHT = 45
export const RECORDER_BLOCK_HEIGHT = 68
export const VIDEO_BLOCK_HEIGHT = 38
export const PORT_LIST_TOP = 0
export const PORT_ROW_PITCH = 25
export const MAX_CURVE_OFFSET = 320
const BORDER = 1
const PIN_INSET = BORDER + 4 + 11 / 2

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
  const audio = node.audio
  return !!audio && node.ports.some((port) => port.portType === "Audio") && (audio.volumeReadable || audio.volumeWritable || audio.muteReadable || audio.muteWritable)
}

export type Point = { x: number; y: number }
export type Rect = Point & { width: number; height: number }
export type NodeMode = "full" | "collapsed" | "thumbnail"
export type NodeLayout = ReturnType<typeof nodeLayout>

function panel(node: UiNode, mode: NodeMode) {
  if (mode !== "full") return null
  if (isRecorder(node)) return "recorder"
  if (hasAudioPanel(node)) return "audio"
  if (hasVideoPanel(node)) return "video"
  return null
}

const panelHeights = { recorder: RECORDER_BLOCK_HEIGHT, audio: AUDIO_BLOCK_HEIGHT, video: VIDEO_BLOCK_HEIGHT }

export function nodeLayout(node: UiNode, mode: NodeMode, easy = false) {
  const ports = splitPorts(node)
  const parts = easy ? {
    sources: ports.sources.slice(0, 1),
    sinks: ports.sinks.slice(0, 1),
    rows: Math.min(1, ports.rows),
  } : ports
  const panelKind = panel(node, mode)
  const panelH = panelKind ? panelHeights[panelKind] : PORT_LIST_TOP
  const rowTop = BORDER + BODY_TOP + panelH
  const height = mode === "thumbnail" ? THUMBNAIL_NODE_HEIGHT
    : mode === "collapsed" ? COLLAPSED_NODE_HEIGHT
    : rowTop + parts.rows * PORT_ROW_PITCH + 14 + BORDER
  const anchors = new Map<string, Point>()
  for (const column of [ports.sources, ports.sinks]) {
    column.forEach((port, index) => anchors.set(port.id, {
      x: port.direction === "Source" ? NODE_WIDTH - PIN_INSET : PIN_INSET,
      y: mode === "full" ? rowTop + ((easy ? 0 : index) + 0.5) * PORT_ROW_PITCH : BORDER + HEADER_H / 2,
    }))
  }
  return { ...parts, mode, width: NODE_WIDTH, height, headerH: HEADER_H, panelKind, panelH,
    rowTop, rowPitch: PORT_ROW_PITCH, anchors }
}

export function nodeHeight(node: UiNode, thumbnail = false, collapsed = node.collapsed) {
  return nodeLayout(node, thumbnail ? "thumbnail" : collapsed ? "collapsed" : "full").height
}

export function portRowTop(node: UiNode, index: number) {
  return nodeLayout(node, "full").rowTop + index * PORT_ROW_PITCH
}

export function portPosition(node: UiNode, portId: string, position: Point = node) {
  const offset = nodeLayout(node, node.collapsed ? "collapsed" : "full").anchors.get(portId)
  return { x: position.x + (offset?.x ?? 0), y: position.y + (offset?.y ?? 0) }
}

export function cubicControlPoints(start: Point, end: Point, startOutgoing = true, endOutgoing = false) {
  const span = Math.max(Math.abs(end.x - start.x), Math.abs(end.y - start.y) * 0.5)
  const offset = Math.min(MAX_CURVE_OFFSET, Math.max(45, span * 0.5))
  const c1 = { x: start.x + (startOutgoing ? offset : -offset), y: start.y }
  const c2 = { x: end.x + (endOutgoing ? offset : -offset), y: end.y }
  return { start, c1, c2, end }
}

export function cubicPath(start: Point, end: Point, startOutgoing = true, endOutgoing = false) {
  const { c1, c2 } = cubicControlPoints(start, end, startOutgoing, endOutgoing)
  return `M ${start.x} ${start.y} C ${c1.x} ${c1.y}, ${c2.x} ${c2.y}, ${end.x} ${end.y}`
}

function sampleCurve({ start, c1, c2, end }: ReturnType<typeof cubicControlPoints>, t: number) {
  const mt = 1 - t
  return {
    x: mt ** 3 * start.x + 3 * mt ** 2 * t * c1.x + 3 * mt * t ** 2 * c2.x + t ** 3 * end.x,
    y: mt ** 3 * start.y + 3 * mt ** 2 * t * c1.y + 3 * mt * t ** 2 * c2.y + t ** 3 * end.y,
  }
}

export function pointOnCubic(start: Point, end: Point, t: number, startOutgoing = true, endOutgoing = false) {
  return sampleCurve(cubicControlPoints(start, end, startOutgoing, endOutgoing), t)
}

export function distanceToCubic(point: Point, start: Point, end: Point, startOutgoing = true, endOutgoing = false) {
  const curve = cubicControlPoints(start, end, startOutgoing, endOutgoing)
  let minimum = Number.POSITIVE_INFINITY
  for (let index = 0; index <= 48; index += 1) {
    const sample = sampleCurve(curve, index / 48)
    minimum = Math.min(minimum, Math.hypot(point.x - sample.x, point.y - sample.y))
  }
  return minimum
}

export function nodeAccent(node: UiNode) {
  if (node.customColor) return node.customColor
  if (node.nodeType === "Effect") return "#5275b0"
  if (isRecorder(node)) return "#b87741"
  if (node.nodeType === "AlsaMidi" || node.ports.some((port) => port.portType.includes("Midi"))) return "#8a5d9f"
  return "#3f5265"
}

// Keep a dragged selection together. Each fixed card excludes an interval
// of horizontal and vertical shifts for each moving card.
export function dropCorrection(moving: Rect[], fixed: Rect[], bounds: Rect): Point {
  type Interval = { start: number; end: number }
  const horizontal: Interval[] = []
  const vertical: Interval[] = []
  const contains = ({ start, end }: Interval, value: number) => start < value && value < end

  for (const card of moving) {
    for (const other of fixed) {
      const x = { start: other.x - card.x - card.width, end: other.x + other.width - card.x }
      const y = { start: other.y - card.y - card.height, end: other.y + other.height - card.y }
      if (contains(y, 0)) horizontal.push(x)
      if (contains(x, 0)) vertical.push(y)
    }
  }

  if (!horizontal.some(interval => contains(interval, 0))) return { x: 0, y: 0 }

  function shifts(intervals: Interval[]) {
    const gap = 12
    let positive = 0
    let negative = 0
    for (const interval of intervals.sort((a, b) => a.start - b.start)) {
      if (contains(interval, positive)) positive = Math.ceil(interval.end + gap)
    }
    for (const interval of intervals.sort((a, b) => b.end - a.end)) {
      if (contains(interval, negative)) negative = Math.floor(interval.start - gap)
    }
    return [positive, negative]
  }

  const candidates = [
    ...shifts(horizontal).map(x => ({ x, y: 0 })),
    ...shifts(vertical).map(y => ({ x: 0, y })),
  ]
  candidates.sort((a, b) => Math.hypot(a.x, a.y) - Math.hypot(b.x, b.y))
  return candidates.find(({ x, y }) => moving.every(card =>
    card.x + x >= bounds.x && card.x + x + card.width <= bounds.x + bounds.width &&
    card.y + y >= bounds.y && card.y + y + card.height <= bounds.y + bounds.height
  )) ?? candidates[0]
}
