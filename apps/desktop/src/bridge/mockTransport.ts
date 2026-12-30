import { canConnect } from "@/components/graph/connections"
import { defaultAudioState, mockSnapshot } from "./mock"
import { RELAY_DEFAULT_PORT } from "./relay"
import type { UiLink, UiNode, UiPatchbayRule, UiPort } from "./types"

type Payload = Record<string, unknown>

function check(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(message)
}

function required<T>(value: T | undefined, label: string): T {
  check(value !== undefined, "Unknown " + label)
  return value
}

function readString(value: unknown, allowEmpty = false) {
  check(typeof value === "string" && (allowEmpty || value.trim()), "Expected a string")
  return value.trim()
}

function readNumber(value: unknown) {
  check(typeof value === "number" && Number.isFinite(value), "Expected a finite number")
  return value
}

function readBoolean(value: unknown) {
  check(typeof value === "boolean", "Expected a boolean")
  return value
}

function position(p: Payload, x: number, y: number) {
  return { x: readNumber(p.x ?? x), y: readNumber(p.y ?? y) }
}

function indexOfItem(items: unknown[], index: unknown) {
  const i = readNumber(index)
  check(Number.isInteger(i) && i >= 0 && i < items.length, "Invalid index")
  return i
}

function clamp(value: unknown, min: number, max: number) {
  return Math.min(max, Math.max(min, readNumber(value)))
}

export class MockTransport {
  private readonly graph = mockSnapshot()
  private readonly profiles = new Map<string, UiPatchbayRule[]>([["default", []]])
  private readonly files = new Map<string, UiPatchbayRule[]>()
  private directory = "."
  private readonly started = new Map<string, number>()
  private nextId =
    Math.max(...this.graph.nodes.flatMap((node) => [Number(node.id), ...node.ports.map((port) => Number(port.id))])) + 1
  private closed = false

  constructor(private readonly receive: (data: string) => void) {}

  close() {
    this.closed = true
  }

  send(data: string) {
    check(!this.closed, "Mock transport closed")
    // Preserve wire ordering even when a response handler sends another command.
    queueMicrotask(() => {
      if (this.closed) return
      let id = 0
      let result
      try {
        const request: Payload = JSON.parse(data)
        const requestId = readNumber(request?.id)
        check(Number.isSafeInteger(requestId) && requestId >= 0, "Invalid request id")
        id = requestId
        result = this.dispatch(readString(request.type), request)
      } catch (error) {
        this.receive(
          JSON.stringify({
            type: "response",
            id,
            ok: false,
            error: { code: "backend", message: error instanceof Error ? error.message : String(error), requestId: id },
          }),
        )
        return
      }
      this.receive(JSON.stringify({ type: "response", id, ok: true, ...result }))
      if (!this.closed && "snapshot" in result) {
        this.receive(JSON.stringify({ type: "event", event: "snapshot", snapshot: this.graph }))
      }
    })
  }

  private node(id: unknown) {
    return required(
      this.graph.nodes.find((node) => node.id === id),
      "node",
    )
  }

  private effect(id: unknown) {
    return required(
      this.graph.effectInstances.find((effect) => effect.instanceId === id),
      "effect instance",
    )
  }

  private dispatch(type: string, p: Payload) {
    const graph = this.graph
    switch (type) {
      case "getSnapshot":
        break
      case "getNodeDiagnostics":
        return { diagnostics: JSON.stringify(this.node(p.node), null, 2) }
      case "getEffectDiagnostics":
        return { diagnostics: JSON.stringify(this.effect(p.instanceId), null, 2) }
      case "getPatchbayDiagnostics":
        return {
          diagnostics: JSON.stringify(
            { activated: graph.patchbayActivated, rules: graph.patchbayRules, reconcile: graph.patchbayReconcile },
            null,
            2,
          ),
        }
      case "getVideoPreview": {
        const target = readString(p.target)
        check(!target.startsWith("camera:"), "Hardware camera preview is unsupported in mock mode")
        check(
          graph.nodes.some((node) => node.videoPreviewTarget === target),
          "Video preview unavailable",
        )
        return { preview: { image: null, status: "idle" } }
      }
      case "moveNode":
        Object.assign(this.node(p.node), { x: readNumber(p.x), y: readNumber(p.y) })
        break
      case "setNodeAppearance": {
        const node = this.node(p.node)
        const color = readString(p.color, true).replace(/^#/, "")
        check(!color || /^[0-9a-f]{6}$/i.test(color), "Invalid color, use #RRGGBB")
        Object.assign(node, {
          customName: readString(p.customName, true) || undefined,
          customColor: color ? "#" + color : undefined,
          collapsed: readBoolean(p.collapsed ?? node.collapsed ?? false),
        })
        break
      }
      case "setVolume": {
        const audio = this.node(p.node).audio
        check(audio.volumeWritable, "Volume unavailable")
        audio.volume = clamp(p.value, 0, audio.volumeMax)
        break
      }
      case "setMuted": {
        const audio = this.node(p.node).audio
        check(audio.muteWritable, "Mute unavailable")
        audio.muted = readBoolean(p.muted)
        break
      }
      case "saveConfig": {
        const settings = p.settings
        check(settings && typeof settings === "object" && !Array.isArray(settings), "Invalid settings")
        const updated = { ...graph.settings }
        for (const [key, value] of Object.entries(settings)) {
          check(
            (key === "recordingDir" || Object.hasOwn(updated, key)) &&
              (key === "recordingDir"
                ? value === null || typeof value === "string"
                : typeof value === typeof graph.settings[key as keyof typeof updated]),
            "Invalid setting " + key,
          )
          Object.assign(updated, { [key]: value })
        }
        if (!("recordingDir" in settings) || updated.recordingDir == null) delete updated.recordingDir
        graph.settings = updated
        if (graph.patchbayActivated) this.reconcile()
        break
      }
      case "connect":
      case "disconnect":
      case "snapshotPatchbay":
      case "setPatchbayActivated":
      case "setPatchbayDirectory":
      case "savePatchbay":
      case "loadPatchbay":
      case "savePatchbayProfile":
      case "loadPatchbayProfile":
      case "setPatchbayRulePinned":
      case "addPatchbayRule":
      case "setPatchbayRule":
      case "removePatchbayRule":
        this.patchbay(type, p)
        this.reconcile()
        break
      case "createEffect": {
        const descriptor = required(
          graph.effectDescriptors.find((d) => d.id === p.effectId),
          "effect",
        )
        const node = this.addNode("Effect", descriptor.name, position(p, 160 + graph.effectInstances.length * 48, 120))
        graph.effectInstances.push({
          instanceId: descriptor.id + "-" + node.id,
          effectId: descriptor.id,
          nodeId: node.id,
          enabled: true,
          lifecycle: "Active",
          health: "Healthy",
          parameters: Object.fromEntries(descriptor.parameters.map((param) => [param.id, param.default])),
        })
        break
      }
      case "setEffectEnabled": {
        const effect = this.effect(p.instanceId)
        effect.enabled = readBoolean(p.enabled)
        effect.health = effect.enabled ? "Healthy" : "Bypassed"
        break
      }
      case "setEffectParameter": {
        const effect = this.effect(p.instanceId)
        const descriptor = graph.effectDescriptors.find((d) => d.id === effect.effectId)
        const param = required(
          descriptor?.parameters.find((item) => item.id === p.parameter),
          "effect parameter",
        )
        effect.parameters[param.id] = clamp(p.value, param.minimum, param.maximum)
        break
      }
      case "removeEffect":
        this.removeNode(this.effect(p.instanceId).nodeId)
        graph.effectInstances = graph.effectInstances.filter((effect) => effect.instanceId !== p.instanceId)
        break
      case "createRecorder":
      case "removeRecorder":
      case "startRecording":
      case "stopRecording":
      case "saveRecording":
      case "discardRecording":
      case "saveRecoveredRecording":
      case "discardRecoveredRecording":
        this.recording(type, p)
        break
      case "createVideoFilter":
      case "removeVideoFilter":
      case "setVideoFilterEnabled":
      case "startScreenCast":
      case "stopScreenCast":
      case "createVirtualDisplay":
      case "stopVirtualDisplay":
        this.video(type, p)
        break
      default:
        this.relay(type, p)
    }
    this.advanceRecordings()
    return { snapshot: graph }
  }

  private addNode(nodeType: string, name: string, point: { x: number; y: number }, videoPreviewTarget?: string) {
    const id = String(this.nextId++)
    const ports: UiPort[] = []
    const node: UiNode = {
      id,
      name: name + " " + id,
      nodeType,
      ...point,
      collapsed: false,
      iconName: null,
      audio: defaultAudioState(),
      ports,
      videoPreviewTarget,
    }
    const addPort = (name: string, direction: "Sink" | "Source") => {
      ports.push({
        id: String(this.nextId++),
        nodeId: id,
        name,
        channel: null,
        direction,
        portType: videoPreviewTarget ? "Video" : "Audio",
        color: videoPreviewTarget ? "#689ae0" : "#57c785",
      })
    }
    if (nodeType === "Recorder") addPort("record", "Sink")
    else if (videoPreviewTarget === "capture") addPort("capture", "Source")
    else {
      addPort(videoPreviewTarget ? "video_in" : "input", "Sink")
      addPort(videoPreviewTarget ? "video_out" : "output", "Source")
    }
    this.graph.nodes.push(node)
    return node
  }

  private removeNode(id: string) {
    const ports = new Set(this.node(id).ports.map((port) => port.id))
    this.graph.nodes = this.graph.nodes.filter((node) => node.id !== id)
    this.graph.links = this.graph.links.filter((link) => !ports.has(link.inputPort) && !ports.has(link.outputPort))
    this.reconcile()
  }

  private rule(link: Pick<UiLink, "outputPort" | "inputPort">, index: number, pinned: boolean): UiPatchbayRule {
    const ports = this.graph.nodes.flatMap((node) => node.ports)
    const output = required(
      ports.find((port) => port.id === link.outputPort && port.direction === "Source"),
      "output port",
    )
    const input = required(
      ports.find((port) => port.id === link.inputPort && port.direction === "Sink"),
      "input port",
    )
    check(canConnect(output, input), "Incompatible ports")
    return {
      index,
      pinned,
      status: "Saved", statusKey: "saved", detail: "",
      outputNode: this.node(output.nodeId).name,
      outputPort: output.name,
      inputNode: this.node(input.nodeId).name,
      inputPort: input.name,
    }
  }

  private endpoints(rule: UiPatchbayRule) {
    const port = (name: string, portName: string, direction: string) =>
      this.graph.nodes
        .find((node) => node.name === name)
        ?.ports.find((item) => item.name === portName && item.direction === direction)
    const output = port(rule.outputNode, rule.outputPort, "Source")
    const input = port(rule.inputNode, rule.inputPort, "Sink")
    if (output && input && canConnect(output, input)) return { outputPort: output.id, inputPort: input.id }
  }

  private patchbay(type: string, p: Payload) {
    const graph = this.graph
    const rules = graph.patchbayRules
    switch (type) {
      case "connect": {
        const pair = { outputPort: readString(p.outputPort), inputPort: readString(p.inputPort) }
        const pinned = readBoolean(p.patchbayPinned ?? graph.settings.patchbayAutoPin)
        const rule = this.rule(pair, rules.length, pinned)
        check(!graph.links.some((link) => samePorts(link, pair)), "Duplicate connection")
        graph.links.push({ ...pair, id: String(this.nextId++), mutable: true })
        const saved = rules.find((item) => samePorts(this.endpoints(item), pair))
        if (saved) saved.pinned ||= pinned
        else rules.push(rule)
        break
      }
      case "disconnect": {
        const link = required(
          graph.links.find((link) => link.id === p.link),
          "link",
        )
        check(link.mutable, "Read-only link")
        graph.links = graph.links.filter((item) => item !== link)
        graph.patchbayRules = rules.filter((item) => !samePorts(this.endpoints(item), link))
        break
      }
      case "snapshotPatchbay":
        graph.patchbayRules = graph.links
          .filter((link) => link.mutable)
          .map((link, i) => this.rule(link, i, readBoolean(p.pinned ?? false)))
        break
      case "setPatchbayActivated":
        graph.patchbayActivated = readBoolean(p.activated)
        break
      case "setPatchbayRulePinned":
        rules[indexOfItem(rules, p.index)].pinned = readBoolean(p.pinned)
        break
      case "setPatchbayRule":
      case "addPatchbayRule": {
        const index = type === "addPatchbayRule" ? rules.length : indexOfItem(rules, p.index)
        const rule = {
          index,
          pinned: rules[index]?.pinned ?? false,
          status: "Saved", statusKey: "saved", detail: "",
          outputNode: readString(p.outputNode),
          outputPort: readString(p.outputPort),
          inputNode: readString(p.inputNode),
          inputPort: readString(p.inputPort),
        }
        check(this.endpoints(rule), "Unknown or incompatible patchbay endpoints")
        rules[index] = rule
        break
      }
      case "removePatchbayRule":
        rules.splice(indexOfItem(rules, p.index), 1)
        break
      case "setPatchbayDirectory":
        this.directory = readString(p.path)
        break
      case "savePatchbay":
      case "loadPatchbay": {
        const path = readString(p.path ?? "", true) || graph.patchbayPath || this.directory + "/default.qpwgraph"
        if (type === "savePatchbay") this.files.set(path, structuredClone(rules))
        else graph.patchbayRules = structuredClone(required(this.files.get(path), "patchbay file"))
        graph.patchbayPath = path
        graph.patchbayRecentPaths = [path, ...(graph.patchbayRecentPaths ?? []).filter((item) => item !== path)]
        break
      }
      case "savePatchbayProfile":
      case "loadPatchbayProfile": {
        const name = readString(p.name)
        if (type === "savePatchbayProfile") this.profiles.set(name, structuredClone(rules))
        else graph.patchbayRules = structuredClone(required(this.profiles.get(name), "patchbay profile"))
        graph.patchbayActiveProfile = name
        graph.patchbayProfiles = Array.from(this.profiles.keys())
        break
      }
    }
  }

  private reconcile() {
    const graph = this.graph
    const report = { connected: 0, alreadyPresent: 0, disconnected: 0, warnings: [] as string[] }
    const pairs = graph.patchbayRules.map((rule) => this.endpoints(rule))
    graph.patchbayRules.forEach((rule, index) => {
      rule.index = index
      const pair = pairs[index]
      if (!graph.patchbayActivated) {
        rule.status = "Saved"
        rule.statusKey = "saved"
      } else if (!pair) {
        rule.status = "Waiting for endpoint"
        rule.statusKey = "waiting_for_endpoint"
        report.warnings.push(rule.status + ": " + rule.outputNode + " -> " + rule.inputNode)
      } else {
        if (graph.links.some((link) => samePorts(pair, link))) report.alreadyPresent++
        else {
          if (graph.settings.patchbayAutoDisconnect) {
            const before = graph.links.length
            graph.links = graph.links.filter((link) => !link.mutable || link.inputPort !== pair.inputPort)
            report.disconnected += before - graph.links.length
          }
          graph.links.push({ ...pair, id: String(this.nextId++), mutable: true })
          report.connected++
        }
        rule.status = "Satisfied"
        rule.statusKey = "satisfied"
      }
    })
    for (const link of graph.links) {
      link.patchbayPinned = link.mutable && graph.patchbayRules.some((rule, index) => rule.pinned && samePorts(pairs[index], link))
    }
    if (graph.patchbayActivated && graph.settings.patchbayExclusive && !report.warnings.length) {
      const before = graph.links.length
      graph.links = graph.links.filter((link) => !link.mutable || pairs.some((pair) => samePorts(pair, link)))
      report.disconnected += before - graph.links.length
    }
    graph.patchbayReconcile = report
  }

  private advanceRecordings() {
    for (const recorder of this.graph.recorders) {
      const start = this.started.get(recorder.id)
      if (start === undefined) continue
      recorder.elapsedFrames = Math.max(0, Math.floor(((Date.now() - start) * recorder.sampleRate) / 1000))
      recorder.framesWritten = recorder.elapsedFrames
      recorder.fileBytes = 44 + recorder.framesWritten * recorder.channels * 4
    }
  }

  private recording(type: string, p: Payload) {
    const graph = this.graph
    if (type === "createRecorder") {
      const node = this.addNode("Recorder", "Recorder", position(p, 260, 180))
      graph.recorders.push({
        id: node.id,
        nodeId: node.id,
        state: "Idle",
        writerState: "Starting",
        sampleRate: 48000,
        channels: 2,
        elapsedFrames: 0,
        framesWritten: 0,
        fileBytes: 0,
        droppedFrames: 0,
      })
      return
    }
    if (type === "saveRecoveredRecording" || type === "discardRecoveredRecording") {
      if (type === "saveRecoveredRecording") readString(p.path)
      graph.recoveredRecordings.splice(indexOfItem(graph.recoveredRecordings, p.index), 1)
      return
    }
    const recorder = required(
      graph.recorders.find((item) => item.id === p.recorder),
      "recorder",
    )
    const defaultPath = (graph.settings.recordingDir || "recordings") + "/take-" + recorder.id + ".wav"
    switch (type) {
      case "startRecording":
        check(recorder.state === "Idle", "Recorder is busy or has unsaved audio")
        this.started.set(recorder.id, Date.now())
        Object.assign(recorder, {
          state: "Recording",
          writerState: "Recording",
          temporaryPath: defaultPath + ".tmp",
          finalPath: undefined,
        })
        break
      case "stopRecording":
        check(recorder.state === "Recording", "Recorder is not recording")
        this.advanceRecordings()
        this.started.delete(recorder.id)
        recorder.writerState = "Finished"
        recorder.state = "Unsaved"
        if (graph.settings.recordingSaveMode === "auto-save") {
          Object.assign(recorder, {
            state: "Idle",
            writerState: "Starting",
            temporaryPath: undefined,
            finalPath: defaultPath,
          })
        }
        break
      case "saveRecording":
      case "discardRecording": {
        check(recorder.state === "Unsaved", "No unsaved recording")
        const finalPath = type === "saveRecording" ? readString(p.path ?? defaultPath) : undefined
        Object.assign(recorder, { state: "Idle", writerState: "Starting", temporaryPath: undefined, finalPath })
        break
      }
      case "removeRecorder":
        check(recorder.state !== "Recording", "Stop recording before removal")
        check(!recorder.temporaryPath, "Save or discard recording before removal")
        graph.recorders = graph.recorders.filter((item) => item !== recorder)
        this.removeNode(recorder.nodeId)
        break
    }
  }

  private video(type: string, p: Payload) {
    const graph = this.graph
    switch (type) {
      case "createVideoFilter": {
        const filterId = readString(p.filterId)
        check(
          ["passthrough", "grayscale", "hflip", "vflip", "crop", "scale"].includes(filterId),
          "Unknown video filter",
        )
        const params = filterId === "crop" ? p.crop : filterId === "scale" ? p.scale : undefined
        if (params != null) {
          check(
            Array.isArray(params) &&
              params.length === (filterId === "crop" ? 4 : 2) &&
              params.every((value) => Number.isInteger(value) && value >= 0) &&
              params.slice(-2).every((value) => value > 0),
            "Invalid video dimensions",
          )
        }
        const instanceId = filterId + "-" + this.nextId
        const node = this.addNode("Effect", filterId, position(p, 300, 280), instanceId)
        graph.videoFilters.push({
          instanceId,
          nodeId: node.id,
          filterId,
          enabled: true,
          state: "Idle",
          previewState: "Idle",
          summary: params ? filterId + " " + params.join(" x ") : filterId,
        })
        break
      }
      case "removeVideoFilter":
      case "setVideoFilterEnabled": {
        const filter = required(
          graph.videoFilters.find((item) => item.instanceId === p.instanceId),
          "video filter",
        )
        if (type === "removeVideoFilter") {
          this.removeNode(filter.nodeId)
          graph.videoFilters = graph.videoFilters.filter((item) => item !== filter)
        } else {
          filter.enabled = readBoolean(p.enabled)
          filter.state = filter.enabled ? "Idle" : "Bypassed"
        }
        break
      }
      case "startScreenCast": {
        check(!graph.screenCast.nodeId, "Screen capture already active")
        const source = readString(p.source)
        check(["monitor", "window", "virtual"].includes(source), "Unknown screen source")
        const node = this.addNode("PipeWire", "Demo Screen Capture", { x: 80, y: 540 }, "capture")
        graph.screenCast = { state: "Active", nodeId: node.id, source }
        break
      }
      case "stopScreenCast":
        if (graph.screenCast.nodeId) this.removeNode(graph.screenCast.nodeId)
        graph.screenCast = { state: "Idle" }
        break
      case "createVirtualDisplay":
        for (const value of [p.width, p.height, p.refreshHz]) {
          if (value != null) check(Number.isInteger(value) && readNumber(value) > 0, "Invalid display dimensions")
        }
        graph.virtualDisplay = { supported: true, active: true }
        break
      case "stopVirtualDisplay":
        graph.virtualDisplay.active = false
        break
    }
  }

  private relay(type: string, p: Payload) {
    const relay = this.graph.relay
    switch (type) {
      case "startRelayHost": {
        const port = readNumber(p.port)
        check(Number.isInteger(port) && port >= 0 && port <= 65535, "Invalid host port")
        const codec = readString(p.codec)
        const transport = readString(p.transport)
        check(["opus", "pcm"].includes(codec), "Invalid codec")
        check(["auto", "usb", "wifi", "bluetooth", "lan", "adb"].includes(transport), "Invalid transport")
        const frameMs = readNumber(p.frameMs)
        Object.assign(relay, {
          deviceName: readString(p.deviceName),
          hostPin: readString(p.pin, true) || "123456",
          hostPort: port || RELAY_DEFAULT_PORT,
          hostAddress: "192.0.2.1",
          hostActive: true,
          mode: "receiver",
          codec,
          frameMs: [5, 10, 20, 40, 60].includes(frameMs) ? frameMs : 10,
          transport,
          autoConnectTrusted: readBoolean(p.autoConnectTrusted),
        })
        break
      }
      case "stopRelayHost":
        Object.assign(relay, { hostActive: false, hostPort: undefined, hostAddress: undefined })
        break
      case "startRelayDiscovery":
        relay.discoveryActive = true
        relay.peers = [
          {
            id: "demo",
            name: "Demo phone",
            kind: "android",
            address: "192.0.2.2:" + RELAY_DEFAULT_PORT,
            trusted: false,
            connected: false,
          },
        ]
        break
      case "stopRelayDiscovery":
        relay.discoveryActive = false
        relay.peers = []
        break
      case "connectRelay": {
        const target = readString(p.target)
        const mode = readString(p.mode ?? "emitter")
        check(mode === "emitter" || mode === "receiver", "Invalid relay mode")
        check(!relay.sessions.some((session) => session.remoteAddress === target), "Already connected")
        const peer = relay.peers.find((item) => item.address === target)
        const peerId = relay.trustedPeers.find((item) => item.address === target)?.peerId ?? peer?.id ?? target
        const peerName = peer?.name ?? target
        const trusted = relay.trustedPeers.some((item) => item.peerId === peerId)
        check(trusted || readString(p.pin, true), "PIN required")
        check(trusted || !relay.pendingEnrollment, "Resolve pending enrollment first")
        const id = String(this.nextId++)
        relay.clientTarget = target
        relay.mode = mode
        relay.sessions.push({
          id,
          peerId,
          peerName,
          peerKind: peer?.kind ?? "desktop",
          peerAddress: target,
          sending: mode === "emitter",
          receiving: mode === "receiver",
          trusted,
          transport: relay.transport,
          link: "lan",
          remoteAddress: target,
          controlState: "connected",
          audioChannelState: "active",
          mode,
          level: 0,
        })
        if (!trusted) relay.pendingEnrollment = { transactionId: id, peerId, peerName, peerAddress: target }
        break
      }
      case "cancelRelayConnect":
        delete relay.connecting
        delete relay.reconnectPending
        break
      case "disconnectRelay": {
        const session = required(
          relay.sessions.find((item) => item.id === p.session),
          "relay session",
        )
        relay.sessions = relay.sessions.filter((item) => item !== session)
        if (relay.pendingEnrollment?.peerId === session.peerId) delete relay.pendingEnrollment
        break
      }
      case "acceptRelayEnrollment":
      case "rejectRelayEnrollment": {
        const pending = relay.pendingEnrollment
        check(pending && pending.transactionId === p.transactionId, "Unknown enrollment")
        if (type === "acceptRelayEnrollment")
          relay.trustedPeers.push({ peerId: pending.peerId, name: pending.peerName, address: pending.peerAddress })
        delete relay.pendingEnrollment
        break
      }
      case "removeRelayTrustedPeer":
        check(
          relay.trustedPeers.some((item) => item.peerId === p.peerId),
          "Unknown trusted peer",
        )
        relay.trustedPeers = relay.trustedPeers.filter((item) => item.peerId !== p.peerId)
        break
      case "setRelaySendSource":
        relay.sendSource = readString(p.source)
        break
      case "setRelayReceiveSink":
        relay.receiveSink = readString(p.sink)
        break
      case "setRelayPlaybackEnabled":
        relay.playback.enabled = readBoolean(p.enabled)
        break
      case "setRelayPlaybackGain":
        relay.playback.gain = clamp(p.gain, 0, 2)
        break
      case "setRelayPlaybackMuted":
        relay.playback.muted = readBoolean(p.muted)
        break
      default:
        throw new Error("Unsupported mock command: " + type)
    }
    relay.available = true
    relay.devicesActive = relay.hostActive || relay.sessions.length > 0
    relay.playback.state = relay.playback.enabled ? "waitingForSink" : "disabled"
    if (relay.playback.enabled && relay.sessions.some((session) => session.receiving))
      relay.playback.state = "connected"
    for (const session of relay.sessions)
      session.trusted = relay.trustedPeers.some((item) => item.peerId === session.peerId)
    for (const peer of relay.peers) {
      peer.connected = relay.sessions.some((session) => session.peerAddress === peer.address)
      peer.trusted = relay.trustedPeers.some((item) => item.address === peer.address)
    }
  }
}

type Pair = Pick<UiLink, "outputPort" | "inputPort">
function samePorts(a: Pair | undefined, b: Pair) {
  return a?.outputPort === b.outputPort && a.inputPort === b.inputPort
}
