import type { Session } from "../session"

export function createEffectsApi({ rpc, editEffect }: Session) {
  return {
    async createEffect(effectId: string, x?: number, y?: number) {
      await rpc("createEffect", { effectId, ...(x === undefined ? {} : { x }), ...(y === undefined ? {} : { y }) })
    },
    async setEffectEnabled(instanceId: string, enabled: boolean) {
      await rpc("setEffectEnabled", { instanceId, enabled })
    },
    async removeEffect(instanceId: string) {
      await rpc("removeEffect", { instanceId })
    },
    async createRecorder(x?: number, y?: number) {
      await rpc("createRecorder", { ...(x === undefined ? {} : { x }), ...(y === undefined ? {} : { y }) })
    },
    async recorderAction(
      action: "removeRecorder" | "startRecording" | "stopRecording" | "discardRecording" | "saveRecording",
      recorder: string,
      path?: string,
    ) {
      await rpc(action, { recorder, ...(path === undefined ? {} : { path }) })
    },
    async saveRecoveredRecording(index: number, path: string) {
      await rpc("saveRecoveredRecording", { index, path })
    },
    async discardRecoveredRecording(index: number) {
      await rpc("discardRecoveredRecording", { index })
    },
    async setEffectParameter(instanceId: string, parameter: string, value: number) {
      await editEffect(
        instanceId,
        (effect) => ({
          ...effect,
          parameters: { ...effect.parameters, [parameter]: value },
        }),
        () => rpc("setEffectParameter", { instanceId, parameter, value }),
      )
    },
  }
}
