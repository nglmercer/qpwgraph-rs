import type { Session } from "../session"

export function createVideoApi({ rpc }: Session) {
  return {
    async createVideoFilter(filterId: string, x?: number, y?: number) {
      await rpc("createVideoFilter", {
        filterId,
        x,
        y,
        crop: filterId === "crop" ? [0, 0, 640, 480] : undefined,
        scale: filterId === "scale" ? [640, 480] : undefined,
      })
    },
    async removeVideoFilter(instanceId: string) {
      await rpc("removeVideoFilter", { instanceId })
    },
    async setVideoFilterEnabled(instanceId: string, enabled: boolean) {
      await rpc("setVideoFilterEnabled", { instanceId, enabled })
    },
    async getVideoPreview(target: string) {
      return rpc("getVideoPreview", { target })
    },
    async startScreenCast(source: "monitor" | "window" | "virtual") {
      await rpc("startScreenCast", { source })
    },
    async stopScreenCast() {
      await rpc("stopScreenCast", {})
    },
    async createVirtualDisplay() {
      await rpc("createVirtualDisplay", {})
    },
    async stopVirtualDisplay() {
      await rpc("stopVirtualDisplay", {})
    },
  }
}
