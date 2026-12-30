export async function chooseOpenPath(_options: Record<string, unknown>, promptLabel: string, fallbackPath = "") {
  return window.prompt(promptLabel, fallbackPath)?.trim() || null
}

export const chooseSavePath = chooseOpenPath
