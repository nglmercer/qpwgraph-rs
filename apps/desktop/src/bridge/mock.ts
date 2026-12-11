import type { UiSnapshot } from "./types"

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
      relay: false,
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
        iconName: null,
        applicationName: "Capture",
        audio: { volume: 1, muted: false, volumeReadable: true, volumeWritable: true, muteReadable: true, muteWritable: true },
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
        iconName: null,
        applicationName: "Playback",
        audio: { volume: 1, muted: false, volumeReadable: true, volumeWritable: true, muteReadable: true, muteWritable: true },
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
        iconName: null,
        applicationName: "MIDI Controller",
        audio: { volume: 1, muted: false, volumeReadable: true, volumeWritable: true, muteReadable: true, muteWritable: true },
        ports: [{ id: "5", nodeId: "3", name: "midi_out", channel: null, direction: "Source", portType: "MidiJack", color: "#e35d6a" }],
      },
      {
        id: "4",
        name: "MIDI Monitor",
        nodeType: "PipeWire",
        x: 520,
        y: 360,
        iconName: null,
        applicationName: "MIDI Monitor",
        audio: { volume: 1, muted: false, volumeReadable: true, volumeWritable: true, muteReadable: true, muteWritable: true },
        ports: [{ id: "6", nodeId: "4", name: "midi_in", channel: null, direction: "Sink", portType: "MidiJack", color: "#e35d6a" }],
      },
    ],
    links: [],
  }
}
