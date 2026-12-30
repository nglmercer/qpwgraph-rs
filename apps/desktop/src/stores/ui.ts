import { defineStore } from "pinia"
import { computed, onScopeDispose, ref } from "vue"

export type DialogName =
  | "preferences"
  | "history"
  | "shortcuts"
  | "effects"
  | "effectDiagnostics"
  | "nodeEditor"
  | "nodeDiagnostics"
  | "patchbayDiagnostics"
  | "qr"
  | "recovery"
  | "videoPreview"

export function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error)
}

export const useUiStore = defineStore("ui", () => {
  const openDialog = ref<DialogName | null>(null)
  const modalOpen = computed(() => openDialog.value !== null)
  const showRelay = ref(false)
  const toastMessage = ref("")
  const toastError = ref(false)
  const toastVisible = ref(false)
  let timer: ReturnType<typeof setTimeout> | undefined
  onScopeDispose(() => clearTimeout(timer))

  function notify(message: string, error = false) {
    toastMessage.value = message
    toastError.value = error
    toastVisible.value = true
    clearTimeout(timer)
    timer = setTimeout(() => {
      toastVisible.value = false
    }, 3800)
  }

  function notifyError(error: unknown) {
    notify(errorText(error), true)
  }

  function open(dialog: DialogName) {
    openDialog.value = dialog
  }

  function closeDialog() {
    openDialog.value = null
  }

  function toggleDialog(dialog: DialogName) {
    openDialog.value = openDialog.value === dialog ? null : dialog
  }

  function toggleRelay() {
    showRelay.value = !showRelay.value
  }

  return {
    openDialog,
    modalOpen,
    showRelay,
    toastMessage,
    toastError,
    toastVisible,
    open,
    closeDialog,
    toggleDialog,
    toggleRelay,
    notify,
    notifyError,
    nodeEditorNodeId: ref<string | null>(null),
    effectDiagnosticsId: ref<string | null>(null),
    videoPreviewTitle: ref(""),
    videoPreviewStatus: ref(""),
    videoPreviewTarget: ref("capture"),
    recoveryAutoOpened: ref(false),
    profileName: ref("default"),
  }
})
