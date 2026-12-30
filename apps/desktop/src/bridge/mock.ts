import { defaultRelayStatus } from "./relay"
import type { UiAudioState, UiSnapshot } from "./types"

export function defaultAudioState(): UiAudioState {
  return {
    volume: null,
    muted: null,
    volumeReadable: false,
    volumeWritable: false,
    muteReadable: false,
    muteWritable: false,
    meterRms: 0,
    meterPeak: 0,
    volumeMax: 1,
  }
}

function demoAudioState(): UiAudioState {
  return { volume: 1, muted: false, volumeReadable: true, volumeWritable: true, muteReadable: true, muteWritable: true, volumeMax: 1.5, meterRms: 0.48, meterPeak: 0.72 }
}

// Rust DemoDriver exposes controls even on its synthetic MIDI nodes.
export function mockSnapshot(): UiSnapshot {
  return {
    protocolVersion: 1,
    backend: "browser-mock",
    capabilities: {
      topology: true,
      connect: true,
      disconnect: true,
      volume: true,
      mute: true,
      meters: true,
      effects: true,
      relay: true,
      recorders: true,
      video: true,
    },
    nodes: [
      {
        id: "1",
        name: "Audio Capture",
        nodeType: "PipeWire",
        x: 80,
        y: 100,
        collapsed: false,
        iconName: null,
        applicationName: "Capture",
        audio: demoAudioState(),
        ports: [
          { id: "1", nodeId: "1", name: "capture_FL", channel: "FL", direction: "Source", portType: "Audio", color: "#57c785" },
          { id: "2", nodeId: "1", name: "capture_FR", channel: "FR", direction: "Source", portType: "Audio", color: "#57c785" },
        ],
      },
      {
        id: "2",
        name: "Audio Playback",
        nodeType: "PipeWire",
        x: 520,
        y: 100,
        collapsed: false,
        iconName: null,
        applicationName: "Playback",
        audio: demoAudioState(),
        ports: [
          { id: "3", nodeId: "2", name: "playback_FL", channel: "FL", direction: "Sink", portType: "Audio", color: "#57c785" },
          { id: "4", nodeId: "2", name: "playback_FR", channel: "FR", direction: "Sink", portType: "Audio", color: "#57c785" },
        ],
      },
      {
        id: "3",
        name: "MIDI Controller",
        nodeType: "PipeWire",
        x: 80,
        y: 360,
        collapsed: false,
        iconName: null,
        applicationName: "MIDI Controller",
        audio: demoAudioState(),
        ports: [{ id: "5", nodeId: "3", name: "midi_out", channel: null, direction: "Source", portType: "MidiJack", color: "#e35d6a" }],
      },
      {
        id: "4",
        name: "MIDI Monitor",
        nodeType: "PipeWire",
        x: 520,
        y: 360,
        collapsed: false,
        iconName: null,
        applicationName: "MIDI Monitor",
        audio: demoAudioState(),
        ports: [{ id: "6", nodeId: "4", name: "midi_in", channel: null, direction: "Sink", portType: "MidiJack", color: "#e35d6a" }],
      },
    ],
    links: [],
    effectDescriptors: [
      {
        id: "builtin.gain",
        name: "Gain",
        vendor: "qpw-media",
        version: "1.0.0",
        parameters: [
          { id: "gain-db", name: "Gain", minimum: -60, maximum: 24, default: 0, unit: "dB" },
          { id: "bypass", name: "Bypass", minimum: 0, maximum: 1, default: 0, unit: "boolean" },
        ],
      },
      {
        id: "builtin.noise-gate",
        name: "Noise Gate",
        vendor: "qpwgraph-rs",
        version: "1.0.0",
        parameters: [
          { id: "threshold-db", name: "Threshold", minimum: -80, maximum: 0, default: -45, unit: "dB" },
          { id: "attack-ms", name: "Attack", minimum: 0, maximum: 500, default: 5, unit: "ms" },
          { id: "hold-ms", name: "Hold", minimum: 0, maximum: 2000, default: 40, unit: "ms" },
          { id: "release-ms", name: "Release", minimum: 0, maximum: 2000, default: 120, unit: "ms" },
          { id: "bypass", name: "Bypass", minimum: 0, maximum: 1, default: 0, unit: "boolean" },
        ],
      },
    ],
    effectInstances: [],
    recorders: [],
    recoveredRecordings: [],
    patchbayActivated: false,
    patchbayActiveProfile: "default",
    patchbayProfiles: ["default"],
    patchbayRules: [],
    patchbayRecentPaths: [],
    patchbayReconcile: { connected: 0, alreadyPresent: 0, disconnected: 0, warnings: [] },
    videoFilters: [],
    relay: { ...defaultRelayStatus(), available: true },
    screenCast: { state: "Idle" },
    virtualDisplay: { active: false },
    settings: {
      language: "en",
      thumbnailView: false,
      minimapVisible: false,
      zoom: 1,
      uiTextScale: 1.1,
      panelTextScale: 1.2,
      nodeTextScale: 1.15,
      mediaFilter: "all",
      graphSearch: "",
      sortType: "name",
      sortOrder: "ascending",
      audioMeters: "on-demand",
      repelOverlappingNodes: true,
      connectThroughNodes: false,
      connectMode: "advanced",
      statusbar: true,
      toolbar: true,
      patchbayToolbar: true,
      patchbayAutoPin: false,
      patchbayAutoDisconnect: false,
      patchbayExclusive: false,
      recordingSaveMode: "ask-on-stop",
      recordingFilenameTemplate: "",
      recordingFormat: "wav-f32",
    },
  }
}

// PipeWire MIDI-only nodes have no volume, mute or meter controls.
export function realisticMidiSnapshot(): UiSnapshot {
  const snapshot = mockSnapshot()
  snapshot.backend = "pipewire"
  for (const node of snapshot.nodes) {
    if (node.ports.every((port) => port.portType.startsWith("Midi"))) node.audio = defaultAudioState()
  }
  return snapshot
}
