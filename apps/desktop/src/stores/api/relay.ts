import type { Session } from "../session"
import type { RelayCodec, RelayMode, RelayTransport } from "@/bridge/relay"

export function createRelayApi({ rpc }: Session) {
  return {
    async startRelayHost(options: {
      deviceName: string
      pin: string
      port: number
      codec: RelayCodec
      frameMs: number
      transport: RelayTransport
      autoConnectTrusted: boolean
    }) {
      await rpc("startRelayHost", options)
    },
    async stopRelayHost() {
      await rpc("stopRelayHost", {})
    },
    async connectRelay(target: string, pin: string, mode?: RelayMode) {
      await rpc("connectRelay", { target, pin, mode })
    },
    async cancelRelayConnect() {
      await rpc("cancelRelayConnect", {})
    },
    async disconnectRelay(session: string) {
      await rpc("disconnectRelay", { session })
    },
    async startRelayDiscovery() {
      await rpc("startRelayDiscovery", {})
    },
    async stopRelayDiscovery() {
      await rpc("stopRelayDiscovery", {})
    },
    async acceptRelayEnrollment(transactionId: string) {
      await rpc("acceptRelayEnrollment", { transactionId })
    },
    async rejectRelayEnrollment(transactionId: string) {
      await rpc("rejectRelayEnrollment", { transactionId })
    },
    async removeRelayTrustedPeer(peerId: string) {
      await rpc("removeRelayTrustedPeer", { peerId })
    },
    async setRelaySendSource(source: string) {
      await rpc("setRelaySendSource", { source })
    },
    async setRelayReceiveSink(sink: string) {
      await rpc("setRelayReceiveSink", { sink })
    },
    async setRelayPlaybackEnabled(enabled: boolean) {
      await rpc("setRelayPlaybackEnabled", { enabled })
    },
    async setRelayPlaybackGain(gain: number) {
      await rpc("setRelayPlaybackGain", { gain })
    },
    async setRelayPlaybackMuted(muted: boolean) {
      await rpc("setRelayPlaybackMuted", { muted })
    },
  }
}
