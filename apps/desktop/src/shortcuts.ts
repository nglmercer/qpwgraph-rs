export interface ShortcutKeyEvent {
  key: string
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
  | { kind: "action"; action: string }
  | { kind: "pan"; dx: number; dy: number }
  | { kind: "focus-shortcut-search" }
  | null

function shortcutModifiers(event: ShortcutKeyEvent, macOS: boolean) {
  const shortcut = macOS ? event.metaKey : event.ctrlKey
  const nonShortcut = macOS ? event.ctrlKey : event.metaKey
  const ctrl = shortcut && !event.altKey && !nonShortcut
  const bare = !shortcut && !event.altKey && !nonShortcut
  return {
    ctrl,
    ctrlOnly: ctrl && !event.shiftKey,
    ctrlShift: ctrl && event.shiftKey,
    bare,
    plain: bare && !event.shiftKey,
  }
}

export function resolveShortcut(event: ShortcutKeyEvent, context: ShortcutContext): ShortcutResult {
  const key = event.key
  const lower = key.toLowerCase()
  const mods = shortcutModifiers(event, context.macOS === true)

  if (key === "F1" && mods.plain) {
    return event.repeat ? null : { kind: "action", action: "shortcuts" }
  }
  if (key === "Escape" && mods.plain) {
    return event.repeat ? null : { kind: "action", action: "escape" }
  }
  if (mods.ctrlOnly && lower === "f" && context.shortcutsOpen) {
    return event.repeat ? null : { kind: "focus-shortcut-search" }
  }

  if (context.editingText || context.modalOpen) return null

  const step = mods.ctrlOnly ? 192 : event.shiftKey ? 96 : 48
  if (key === "ArrowLeft" && (mods.bare || mods.ctrlOnly)) return { kind: "pan", dx: -step, dy: 0 }
  if (key === "ArrowRight" && (mods.bare || mods.ctrlOnly)) return { kind: "pan", dx: step, dy: 0 }
  if (key === "ArrowUp" && (mods.bare || mods.ctrlOnly)) return { kind: "pan", dx: 0, dy: -step }
  if (key === "ArrowDown" && (mods.bare || mods.ctrlOnly)) return { kind: "pan", dx: 0, dy: step }
  if (mods.bare && (key === "+" || key === "=")) return { kind: "action", action: "zoom-in" }
  if (mods.bare && (key === "-" || key === "_")) return { kind: "action", action: "zoom-out" }

  if (event.repeat) return null
  if (mods.ctrlShift && lower === "z") return { kind: "action", action: "redo" }
  if (mods.ctrlOnly && lower === "z") return { kind: "action", action: "undo" }
  if (mods.ctrlOnly && lower === "y") return { kind: "action", action: "redo" }
  if (mods.ctrlShift && lower === "s") return { kind: "action", action: "save-patchbay" }
  if (mods.ctrlOnly && lower === "s") return { kind: "action", action: "save-config" }
  if (mods.ctrlOnly && lower === "o") return { kind: "action", action: "load-patchbay" }
  if (!mods.bare) return null

  if (key === "Delete" || key === "Backspace") return { kind: "action", action: "delete-selection" }
  if (lower === "r") return { kind: "action", action: "refresh" }
  if (lower === "a") return { kind: "action", action: "arrange" }
  if (lower === "t") return { kind: "action", action: "toggle-thumbnail" }
  if (key === "0") return { kind: "action", action: "filter-all" }
  if (key === "1") return { kind: "action", action: "filter-audio" }
  if (key === "2") return { kind: "action", action: "filter-video" }
  if (key === "3") return { kind: "action", action: "filter-midi" }
  return null
}
