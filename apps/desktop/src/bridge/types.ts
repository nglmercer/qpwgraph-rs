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
  volumeMax: number
  meterRms?: number
  meterPeak?: number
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
  videoPreviewTarget?: string
  name: string
  nodeType: string
  x: number
  y: number
  iconName: string | null
  iconDataUrl?: string | null
  applicationName?: string | null
  processBinary?: string | null
  processId?: number | null
  collapsed?: boolean
  customName?: string
  customColor?: string
  audio: UiAudioState
  ports: UiPort[]
}

export interface UiLink {
  id: string
  outputPort: string
  inputPort: string
  mutable: boolean
}

export interface UiEffectParameter {
  id: string
  name: string
  minimum: number
  maximum: number
  default: number
  unit: string
}

export interface UiEffectDescriptor {
  id: string
  name: string
  vendor: string
  version: string
  parameters: UiEffectParameter[]
}

export interface UiEffectInstance {
  instanceId: string
  effectId: string
  nodeId: string
  enabled: boolean
  parameters: Record<string, number>
  lifecycle: string
  health: string
  error?: string | null
  diagnostics?: string | null
}

export interface UiRecoveredRecording {
  path: string
  sampleRate: number
  channels: number
  frames: number
  fileBytes: number
  modifiedUnixMs?: number
}

export interface UiRecorder {
  id: string
  nodeId: string
  state: string
  writerState: string
  elapsedFrames: number
  sampleRate: number
  channels: number
  droppedFrames: number
  framesWritten: number
  fileBytes: number
  temporaryPath?: string | null
  finalPath?: string | null
  error?: string | null
}

export interface UiPatchbayRule {
  index: number
  outputNode: string
  outputPort: string
  inputNode: string
  inputPort: string
  pinned: boolean
  status: string
  statusKey?: string
  detail?: string
}

export interface UiPatchbayReconcile {
  connected: number
  alreadyPresent: number
  disconnected: number
  warnings: string[]
}

export interface UiSettings {
  language: string
  thumbnailView: boolean
  minimapVisible: boolean
  zoom: number
  uiTextScale: number
  panelTextScale: number
  nodeTextScale: number
  mediaFilter: string
  graphSearch: string
  sortType: string
  sortOrder: string
  audioMeters: string
  repelOverlappingNodes: boolean
  connectThroughNodes: boolean
  connectMode: string
  statusbar: boolean
  toolbar: boolean
  patchbayToolbar: boolean
  patchbayAutoPin: boolean
  patchbayAutoDisconnect: boolean
  patchbayExclusive: boolean
  recordingSaveMode: string
  recordingFilenameTemplate: string
  recordingFormat: string
  recordingDir?: string | null
}

export interface UiVideoFilter {
  instanceId: string
  nodeId: string
  filterId: string
  enabled: boolean
  state: string
  previewState: string
  summary?: string | null
}

export interface UiScreenCastStatus {
  state: string
  nodeId?: string | null
  source?: string | null
  error?: string | null
}

export interface UiVirtualDisplayStatus {
  supported?: boolean | null
  active: boolean
  error?: string | null
}


export interface UiRelayPeer {
  id: string
  name: string
  kind: string
  address: string
  trusted: boolean
  connected: boolean
}

export interface UiRelaySession {
  id: string
  peerId: string
  peerName: string
  peerKind: string
  peerAddress: string
  sending: boolean
  receiving: boolean
  trusted: boolean
  transport: string
  link: string
  localAddress?: string | null
  remoteAddress: string
  controlState: string
  audioChannelState: string
  mode?: string | null
  level: number
}

export interface UiRelayLocalLink {
  kind: string
  address: string
  interface: string
}

export interface UiRelayTrustedPeer {
  peerId: string
  name: string
  address: string
}

export interface UiRelayEnrollment {
  transactionId: string
  peerId: string
  peerName: string
  peerAddress: string
}

export interface UiRelayEndpoint {
  id: string
  name: string
  description: string
}

export interface UiRelayPlaybackStatus {
  state: string
  sinkName?: string | null
  gain: number
  muted: boolean
  enabled: boolean
  inputRms: number
  inputPeak: number
  outputRms: number
  outputPeak: number
  inputDbfs: number
  outputDbfs: number
  peakDbfs: number
}

export interface UiRelayConnectionAttempt {
  target: string
  session: string
  peerId?: string | null
  trusted: boolean
}

export interface UiRelayReconnectPending {
  peerId: string
  peerName: string
  peerAddress: string
  retryInMs: number
}

export interface UiRelayDirectionSwitch {
  from: string
  target: string
  generation: number
  pendingSessions: string[]
  resolvedSessions: string[]
}

export interface UiRelayStatus {
  available: boolean
  devicesActive: boolean
  discoveryActive: boolean
  hostActive: boolean
  hostPort?: number | null
  hostAddress?: string | null
  deviceName: string
  autoConnectTrusted: boolean
  clientTarget: string
  codec: string
  frameMs: number
  transport: string
  mode: string
  hostPin?: string
  qrPayload?: string | null
  qrImageDataUrl?: string | null
  localLinks: UiRelayLocalLink[]
  peers: UiRelayPeer[]
  sessions: UiRelaySession[]
  trustedPeers: UiRelayTrustedPeer[]
  pendingEnrollment?: UiRelayEnrollment | null
  sendSource: string
  receiveSink: string
  sendSources: UiRelayEndpoint[]
  receiveSinks: UiRelayEndpoint[]
  playback: UiRelayPlaybackStatus
  connecting?: UiRelayConnectionAttempt | null
  reconnectPending?: UiRelayReconnectPending | null
  directionSwitch?: UiRelayDirectionSwitch | null
}

export interface UiSnapshot {
  protocolVersion: number
  backend: string
  capabilities: UiCapabilities
  nodes: UiNode[]
  links: UiLink[]
  effectDescriptors: UiEffectDescriptor[]
  effectInstances: UiEffectInstance[]
  recorders: UiRecorder[]
  patchbayActivated: boolean
  patchbayPath?: string | null
  patchbayActiveProfile?: string
  patchbayProfiles?: string[]
  patchbayRecentPaths?: string[]
  patchbayReconcile?: UiPatchbayReconcile
  patchbayRules: UiPatchbayRule[]
  videoFilters: UiVideoFilter[]
  screenCast: UiScreenCastStatus
  virtualDisplay: UiVirtualDisplayStatus
  settings: UiSettings
  recoveredRecordings: UiRecoveredRecording[]
  relay: UiRelayStatus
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
