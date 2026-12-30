import { vi } from "vitest"

export function bridgeWindow() {
  const postMessage = vi.fn()
  const desktop = { ipc: { postMessage }, receiveGraph: undefined as undefined | ((messages: string[]) => void) }
  vi.stubGlobal("window", Object.assign(new EventTarget(), desktop))
  vi.stubGlobal("location", { protocol: "remake-qpwgraph:" })
  const requests = () =>
    postMessage.mock.calls
      .map(([data]) => data)
      .filter((data) => data !== "poll")
      .map((data) => JSON.parse(data))
  return {
    postMessage,
    requests,
    receive: (batch: string[]) => (window as unknown as typeof desktop).receiveGraph!(batch),
  }
}
