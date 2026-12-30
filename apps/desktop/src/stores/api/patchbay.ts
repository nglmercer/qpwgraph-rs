import type { Session } from "../session"

export function createPatchbayApi({ rpc }: Session) {
  return {
    async patchbayAction(
      action: "savePatchbay" | "loadPatchbay" | "snapshotPatchbay",
      pinned?: boolean,
      path?: string,
    ) {
      await rpc(action, {
        ...(pinned === undefined ? {} : { pinned }),
        ...(path === undefined ? {} : { path }),
      })
    },
    async setPatchbayDirectory(path: string) {
      await rpc("setPatchbayDirectory", { path })
    },
    async setPatchbayActivated(activated: boolean) {
      await rpc("setPatchbayActivated", { activated })
    },
    async setPatchbayRulePinned(index: number, pinned: boolean) {
      await rpc("setPatchbayRulePinned", { index, pinned })
    },
    async removePatchbayRule(index: number) {
      await rpc("removePatchbayRule", { index })
    },
    async addPatchbayRule(outputNode: string, outputPort: string, inputNode: string, inputPort: string) {
      await rpc("addPatchbayRule", { outputNode, outputPort, inputNode, inputPort })
    },
    async setPatchbayRule(index: number, outputNode: string, outputPort: string, inputNode: string, inputPort: string) {
      await rpc("setPatchbayRule", { index, outputNode, outputPort, inputNode, inputPort })
    },
    async savePatchbayProfile(name: string) {
      await rpc("savePatchbayProfile", { name })
    },
    async loadPatchbayProfile(name: string) {
      await rpc("loadPatchbayProfile", { name })
    },
  }
}
