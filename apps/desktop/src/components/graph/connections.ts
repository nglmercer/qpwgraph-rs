import type { UiLink, UiNode, UiPort } from "@/bridge/types"

export function groupLinks(links: UiLink[], portById: (id: string) => UiPort | undefined, easy: boolean) {
  if (!easy) return links.map(link => [link])
  const groups = new Map<string, UiLink[]>()
  for (const link of links) {
    const source = portById(link.outputPort)
    const sink = portById(link.inputPort)
    if (!source || !sink) continue
    const key = JSON.stringify([source.nodeId, sink.nodeId])
    const group = groups.get(key)
    if (group) group.push(link)
    else groups.set(key, [link])
  }
  return [...groups.values()]
}

export type PortRef = { nodeId: string; portId: string }
export type PortPair = { output: PortRef; input: PortRef }

export function portRef(port: UiPort): PortRef {
  return { nodeId: port.nodeId, portId: port.id }
}

export function canConnect(output: UiPort, input: UiPort) {
  return output.direction === "Source" && input.direction === "Sink" && output.id !== input.id
    && (output.portType === input.portType
      || output.portType === "Unknown" || input.portType === "Unknown")
}

function channel(port: UiPort) {
  const explicit = port.channel?.trim()
  if (explicit) return explicit.toUpperCase()
  const suffix = port.name.split(/[_ .:-]/).pop()?.toUpperCase() ?? ""
  return /^(FL|FR|RL|RR|SL|SR|FC|RC|LFE|MONO|LEFT|RIGHT|L|R|C|FLC|FRC|TC|TFL|TFR|TFC|TRL|TRR|TRC|BFL|BFR|BFC|BL|BR|BC|BLC|BRC|TBL|TBR|AUX\d+)$/.test(suffix) ? suffix : ""
}

function group(node: UiNode, pin?: UiPort) {
  if (!pin) return node.ports
  const base = (port: UiPort) => channel(port) ? port.name.replace(/[_ .:-][^_ .:-]+$/, "") : port.name
  const name = base(pin)
  const grouped = Boolean(channel(pin))
  return node.ports.filter(port => port.direction === pin.direction && port.portType === pin.portType
    && (pin.id === port.id || (grouped && channel(port) && base(port) === name)))
}

enum Phase {
  Exact,
  Wildcard,
  UnknownExact,
  UnknownWildcard,
  Fallback,
  UnknownFallback,
}

function priority(output: UiPort, input: UiPort) {
  if (output.nodeId === input.nodeId || !canConnect(output, input)) return -1
  const from = channel(output)
  const to = channel(input)
  const unknown = output.portType === "Unknown" || input.portType === "Unknown"
  if (from && to && from !== to) return unknown ? Phase.UnknownFallback : Phase.Fallback
  if (unknown) return from && to ? Phase.UnknownExact : Phase.UnknownWildcard
  return from && to ? Phase.Exact : Phase.Wildcard
}

export function matchPorts(outputs: UiPort[], inputs: UiPort[]): PortPair[] {
  const sources = outputs.filter(port => port.direction === "Source")
  const sinks = inputs.filter(port => port.direction === "Sink")
  const ranks = sources.map(output => sinks.map(input => priority(output, input)))
  const matches = new Map<number, number>()
  const used = new Set<number>()

  // Allow augmenting paths within a phase, freezing all higher-priority pairs.
  for (let phase = Phase.Exact; phase <= Phase.UnknownFallback; phase++) {
    if (phase === Phase.Fallback && matches.size) break // mismatched channel fallback only
    const owners = new Map<number, number>()
    function assign(source: number, visited: Set<number>): boolean {
      // Keep equally ranked channels in snapshot order when a free sink exists.
      const free = ranks[source].findIndex((rank, sink) => rank === phase && !used.has(sink) && !owners.has(sink))
      if (free >= 0) {
        owners.set(free, source)
        return true
      }
      for (const [sink, rank] of ranks[source].entries()) {
        if (rank !== phase || used.has(sink) || visited.has(sink)) continue
        visited.add(sink)
        const owner = owners.get(sink)
        if (owner === undefined || assign(owner, visited)) {
          owners.set(sink, source)
          return true
        }
      }
      return false
    }
    for (let source = 0; source < sources.length; source++) {
      if (!matches.has(source)) assign(source, new Set())
    }
    for (const [sink, source] of owners) {
      matches.set(source, sink)
      used.add(sink)
    }
  }
  // Connect-through consumes only the first pair.
  return [...matches]
    .sort(([a, left], [b, right]) => ranks[a][left] - ranks[b][right] || a - b)
    .map(([source, sink]) => ({ output: portRef(sources[source]), input: portRef(sinks[sink]) }))
}

export function nodePairs(start: UiNode, end: UiNode, from?: UiPort, to?: UiPort) {
  if (start.id === end.id) return []
  const a = group(start, from)
  const b = group(end, to)
  const forward = matchPorts(a, b)
  return forward.length ? forward : matchPorts(b, a)
}

export function connectionPairs(start: UiNode, end: UiNode, from?: UiPort, to?: UiPort) {
  return nodePairs(start, end, from, to).map(({ output, input }) => ({
    output: output.portId, input: input.portId,
  }))
}
