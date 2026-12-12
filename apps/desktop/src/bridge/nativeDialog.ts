type NativeDialog = {
  showOpenDialog: (window: unknown, options: Record<string, unknown>) => Promise<{ canceled: boolean; filePaths?: string[] }>
  showSaveDialog: (window: unknown, options: Record<string, unknown>) => Promise<{ canceled: boolean; filePath?: string }>
}

function nativeShell() {
  return (window as unknown as {
    gpuijsNative?: { dialog: NativeDialog; window: unknown }
  }).gpuijsNative
}

export async function chooseOpenPath(options: Record<string, unknown>, promptLabel: string, fallbackPath = "") {
  const native = nativeShell()
  if (native) {
    const result = await native.dialog.showOpenDialog(native.window, options)
    return result.canceled ? null : result.filePaths?.[0] ?? null
  }
  const selected = window.prompt(promptLabel, fallbackPath)
  return selected?.trim() || null
}

export async function chooseSavePath(options: Record<string, unknown>, promptLabel: string, fallbackPath = "") {
  const native = nativeShell()
  if (native) {
    const result = await native.dialog.showSaveDialog(native.window, options)
    return result.canceled ? null : result.filePath || null
  }
  const selected = window.prompt(promptLabel, fallbackPath)
  return selected?.trim() || null
}
