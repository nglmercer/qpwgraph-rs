import type { UiNode, UiPort } from "@/bridge/types"

export type PortPair = { output: string; input: string }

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

function match(outputs: UiPort[], inputs: UiPort[]) {
  const available = inputs.filter(port => port.direction === "Sink")
  const sources = outputs.filter(port => port.direction === "Source")
  function pair(byChannel: boolean) {
    const result: PortPair[] = []
    const used = new Set<string>()
    for (const output of sources) {
      const label = channel(output)
      let best: UiPort | undefined
      let score = -1
      for (const input of available) {
        if (used.has(input.id)) continue
        if (input.portType !== output.portType && input.portType !== "Unknown" && output.portType !== "Unknown") continue
        const target = channel(input)
        if (byChannel && label && target && label !== target) continue
        const priority = byChannel && label && label === target ? 1 : 0
        if (priority > score) {
          best = input
          score = priority
        }
      }
      if (best) {
        result.push({ output: output.id, input: best.id })
        used.add(best.id)
      }
    }
    return result
  }
  const named = pair(true)
  return named.length ? named : pair(false)
}

export function connectionPairs(start: UiNode, end: UiNode, from?: UiPort, to?: UiPort) {
  if (start.id === end.id) return []
  const a = group(start, from)
  const b = group(end, to)
  const forward = match(a, b)
  return forward.length ? forward : match(b, a)
}
