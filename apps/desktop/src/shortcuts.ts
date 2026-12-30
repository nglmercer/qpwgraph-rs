import type { TranslationKey } from "@/i18n/catalogs"
import type { AppAction } from "@/stores/app"

export interface ShortcutKeyEvent {
  key: string
  code?: string
  ctrlKey: boolean
  metaKey: boolean
  altKey: boolean
  shiftKey: boolean
  repeat: boolean
}

export interface ShortcutContext {
  editingText: boolean
  modalOpen: boolean
  shortcutsOpen: boolean
  macOS?: boolean
}

export type ShortcutResult =
  | { kind: "action"; action: AppAction }
  | { kind: "pan"; dx: number; dy: number }
  | { kind: "focus-shortcut-search" }
  | null

type KeyBinding = {
  action: AppAction | "focus" | "pan" | "pan-mouse"
  label: TranslationKey
  keys: string[]
  display?: TranslationKey
  global?: boolean
  repeat?: boolean
}

export const SHORTCUTS: KeyBinding[] = [
  { action: "shortcuts", label: "shortcuts.help", keys: ["F1"], global: true },
  {
    action: "escape",
    label: "shortcuts.close_cancel",
    keys: ["Escape"],
    display: "shortcuts.keys.escape",
    global: true,
  },
  { action: "focus", label: "shortcuts.search_hint", keys: ["Mod+F"], global: true },
  { action: "undo", label: "shortcuts.undo", keys: ["Mod+Z"] },
  { action: "redo", label: "shortcuts.redo", keys: ["Mod+Shift+Z", "Mod+Y"] },
  { action: "save-config", label: "shortcuts.save_config", keys: ["Mod+S"] },
  { action: "save-patchbay", label: "shortcuts.save_patchbay", keys: ["Mod+Shift+S"] },
  { action: "load-patchbay", label: "shortcuts.load_patchbay", keys: ["Mod+O"] },
  {
    action: "delete-selection",
    label: "shortcuts.delete_link",
    keys: ["Delete", "Backspace"],
    display: "shortcuts.keys.delete_backspace",
  },
  { action: "refresh", label: "shortcuts.refresh", keys: ["R"] },
  { action: "arrange", label: "shortcuts.arrange", keys: ["A"] },
  { action: "toggle-thumbnail", label: "shortcuts.thumbnail", keys: ["T"] },
  { action: "filter-all", label: "shortcuts.filter_all", keys: ["0"] },
  { action: "filter-audio", label: "shortcuts.filter_audio", keys: ["1"] },
  { action: "filter-video", label: "shortcuts.filter_video", keys: ["2"] },
  { action: "filter-midi", label: "shortcuts.filter_midi", keys: ["3"] },
  {
    action: "pan",
    label: "shortcuts.pan_keyboard",
    keys: ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"],
    display: "shortcuts.keys.arrows",
    repeat: true,
  },
  {
    action: "zoom-in",
    label: "shortcuts.scroll_zoom",
    keys: ["+", "="],
    display: "shortcuts.keys.zoom_mouse",
    repeat: true,
  },
  {
    action: "zoom-out",
    label: "shortcuts.scroll_zoom",
    keys: ["-", "_"],
    display: "shortcuts.keys.zoom_mouse",
    repeat: true,
  },
  { action: "pan-mouse", label: "shortcuts.scroll_pan", keys: [], display: "shortcuts.keys.middle_mouse_wheel" },
]

export function platformKeys(value: string, macOS = isMac()) {
  return value.replace(/Ctrl\/Cmd|Mod(?=\+)|Ctrl(?=\+)/g, macOS ? "Cmd" : "Ctrl")
}

export function shortcutRows(t: (key: TranslationKey) => string, macOS = isMac()): string[][] {
  const labels = new Map<TranslationKey, string[]>()
  for (const binding of SHORTCUTS) {
    const keys = binding.display ? t(binding.display) : binding.keys.join(" / ")
    labels.set(binding.label, [platformKeys(keys, macOS), platformKeys(t(binding.label), macOS)])
  }
  return [...labels.values()]
}

export function isMac() {
  return typeof navigator !== "undefined" && /mac/i.test(navigator.platform)
}

export function primaryModifier(event: Pick<KeyboardEvent, "metaKey" | "ctrlKey">, macOS = isMac()) {
  return macOS ? event.metaKey : event.ctrlKey
}

function keyName(event: ShortcutKeyEvent) {
  if (/^(Digit|Numpad)[0-3]$/.test(event.code ?? "")) return event.code!.slice(-1)
  if (event.code === "Equal" || event.code === "NumpadAdd") return "+"
  if (event.code === "Minus" || event.code === "NumpadSubtract") return "-"
  return event.key.length === 1 ? event.key.toUpperCase() : event.key
}

export function resolveShortcut(event: ShortcutKeyEvent, context: ShortcutContext): ShortcutResult {
  const mac = context.macOS === true
  if (event.altKey || (mac ? event.ctrlKey : event.metaKey)) return null
  const mod = primaryModifier(event, mac)
  const key = keyName(event)
  const prefix = mod ? (event.shiftKey ? "Mod+Shift+" : "Mod+") : ""
  const combo = key.startsWith("Arrow") ? key : prefix + key
  const binding = SHORTCUTS.find((item) => item.keys.includes(combo))
  if (!binding || (event.repeat && !binding.repeat)) return null
  if (!binding.global && (context.editingText || context.modalOpen)) return null
  if (binding.global && event.shiftKey) return null
  switch (binding.action) {
    case "focus":
      return context.shortcutsOpen ? { kind: "focus-shortcut-search" } : null
    case "pan-mouse":
      return null
    case "pan": {
      if (mod && event.shiftKey) return null
      const step = mod ? 192 : event.shiftKey ? 96 : 48
      const dx = key === "ArrowLeft" ? -step : key === "ArrowRight" ? step : 0
      const dy = key === "ArrowUp" ? -step : key === "ArrowDown" ? step : 0
      return { kind: "pan", dx, dy }
    }
    default:
      return { kind: "action", action: binding.action }
  }
}
