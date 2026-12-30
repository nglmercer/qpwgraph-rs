import type { UiSettings } from "./types"

// Option fields accept both omission and null when deserializing client input.
export type UiRequest =
  | { type: "getSnapshot"; id: number }
  | { type: "getNodeDiagnostics"; id: number; node: string }
  | { type: "getEffectDiagnostics"; id: number; instanceId: string }
  | { type: "getPatchbayDiagnostics"; id: number }
  | { type: "connect"; id: number; outputPort: string; inputPort: string; patchbayPinned?: boolean | null }
  | { type: "disconnect"; id: number; link: string }
  | { type: "moveNode"; id: number; node: string; x: number; y: number }
  | { type: "setVolume"; id: number; node: string; value: number }
  | { type: "setMuted"; id: number; node: string; muted: boolean }
  | { type: "createEffect"; id: number; effectId: string; x?: number | null; y?: number | null }
  | { type: "setEffectEnabled"; id: number; instanceId: string; enabled: boolean }
  | { type: "setEffectParameter"; id: number; instanceId: string; parameter: string; value: number }
  | { type: "removeEffect"; id: number; instanceId: string }
  | { type: "createRecorder"; id: number; x?: number | null; y?: number | null }
  | { type: "removeRecorder"; id: number; recorder: string }
  | { type: "startRecording"; id: number; recorder: string }
  | { type: "stopRecording"; id: number; recorder: string }
  | { type: "discardRecording"; id: number; recorder: string }
  | { type: "saveRecording"; id: number; recorder: string; path?: string | null }
  | { type: "savePatchbay"; id: number; path?: string | null }
  | { type: "loadPatchbay"; id: number; path?: string | null }
  | { type: "setPatchbayDirectory"; id: number; path: string }
  | { type: "snapshotPatchbay"; id: number; pinned?: boolean | null }
  | { type: "setPatchbayActivated"; id: number; activated: boolean }
  | { type: "setPatchbayRulePinned"; id: number; index: number; pinned: boolean }
  | { type: "addPatchbayRule"; id: number; outputNode: string; outputPort: string; inputNode: string; inputPort: string }
  | { type: "setPatchbayRule"; id: number; index: number; outputNode: string; outputPort: string; inputNode: string; inputPort: string }
  | { type: "removePatchbayRule"; id: number; index: number }
  | { type: "savePatchbayProfile"; id: number; name: string }
  | { type: "loadPatchbayProfile"; id: number; name: string }
  | { type: "saveRecoveredRecording"; id: number; index: number; path: string }
  | { type: "discardRecoveredRecording"; id: number; index: number }
  | { type: "saveConfig"; id: number; settings: UiSettings }
  | { type: "setNodeAppearance"; id: number; node: string; customName: string; color: string; collapsed?: boolean | null }
  | { type: "createVideoFilter"; id: number; filterId: string; crop?: [number, number, number, number] | null; scale?: [number, number] | null; x?: number | null; y?: number | null }
  | { type: "removeVideoFilter"; id: number; instanceId: string }
  | { type: "setVideoFilterEnabled"; id: number; instanceId: string; enabled: boolean }
  | { type: "startScreenCast"; id: number; source: string }
  | { type: "stopScreenCast"; id: number }
  | { type: "createVirtualDisplay"; id: number; width?: number | null; height?: number | null; refreshHz?: number | null }
  | { type: "stopVirtualDisplay"; id: number }
  | { type: "startRelayHost"; id: number; deviceName: string; pin: string; port: number; codec: string; frameMs: number; transport: string; autoConnectTrusted: boolean }
  | { type: "stopRelayHost"; id: number }
  | { type: "connectRelay"; id: number; target: string; pin: string; mode?: string | null }
  | { type: "cancelRelayConnect"; id: number }
  | { type: "disconnectRelay"; id: number; session: string }
  | { type: "startRelayDiscovery"; id: number }
  | { type: "stopRelayDiscovery"; id: number }
  | { type: "acceptRelayEnrollment"; id: number; transactionId: string }
  | { type: "rejectRelayEnrollment"; id: number; transactionId: string }
  | { type: "removeRelayTrustedPeer"; id: number; peerId: string }
  | { type: "setRelaySendSource"; id: number; source: string }
  | { type: "setRelayReceiveSink"; id: number; sink: string }
  | { type: "setRelayPlaybackEnabled"; id: number; enabled: boolean }
  | { type: "setRelayPlaybackGain"; id: number; gain: number }
  | { type: "setRelayPlaybackMuted"; id: number; muted: boolean }
  | { type: "getVideoPreview"; id: number; target: string }

export type UiCommand = UiRequest["type"]

// Distribute over command unions used by actions such as start/stopRecording.
export type Payload<K extends UiCommand> = K extends UiCommand
  ? Omit<Extract<UiRequest, { type: K }>, "id" | "type">
  : never
