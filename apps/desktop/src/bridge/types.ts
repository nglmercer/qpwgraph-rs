export interface UiCapabilities {
  topology: boolean
  connect: boolean
  disconnect: boolean
  volume: boolean
  mute: boolean
  meters: boolean
  effects: boolean
  relay: boolean
  recorders: boolean
  video: boolean
}

export interface UiAudioState {
  volume: number | null
  muted: boolean | null
  volumeReadable: boolean
  volumeWritable: boolean
  muteReadable: boolean
  muteWritable: boolean
}

export interface UiPort {
  id: string
  nodeId: string
  name: string
  channel: string | null
  direction: "Source" | "Sink" | string
  portType: string
  color: string
}

export interface UiNode {
  id: string
  name: string
  nodeType: string
  x: number
  y: number
  iconName: string | null
  iconDataUrl?: string | null
  applicationName?: string | null
  processBinary?: string | null
  processId?: number | null
  audio: UiAudioState
  ports: UiPort[]
}

export interface UiLink {
  id: string
  outputPort: string
  inputPort: string
  mutable: boolean
}

export interface UiSnapshot {
  protocolVersion: number
  backend: string
  capabilities: UiCapabilities
  nodes: UiNode[]
  links: UiLink[]
}

type ResponseMessage = {
  type: "response"
  id: number
  ok: boolean
  error?: string
  snapshot?: UiSnapshot
}

type SnapshotEvent = {
  type: "event"
  event: "snapshot"
  snapshot: UiSnapshot
}

export type ServerMessage = ResponseMessage | SnapshotEvent | { type: "hello"; protocolVersion: number }
