import { describe, expect, test } from "vitest"
import { resolveShortcut, type ShortcutKeyEvent, type ShortcutContext } from "./shortcuts"

function key(partial: Partial<ShortcutKeyEvent> & { key: string }): ShortcutKeyEvent {
  return {
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    ...partial,
  }
}
const canvas: ShortcutContext = { editingText: false, modalOpen: false, shortcutsOpen: false }

describe("resolveShortcut", () => {
  test("canvas actions match the WebView keyboard contract", () => {
    expect(resolveShortcut(key({ key: "z", ctrlKey: true }), canvas)).toEqual({ kind: "action", action: "undo" })
    expect(resolveShortcut(key({ key: "z", ctrlKey: true, shiftKey: true }), canvas)).toEqual({ kind: "action", action: "redo" })
    expect(resolveShortcut(key({ key: "y", ctrlKey: true }), canvas)).toEqual({ kind: "action", action: "redo" })
    expect(resolveShortcut(key({ key: "s", ctrlKey: true }), canvas)).toEqual({ kind: "action", action: "save-config" })
    expect(resolveShortcut(key({ key: "s", ctrlKey: true, shiftKey: true }), canvas)).toEqual({ kind: "action", action: "save-patchbay" })
    expect(resolveShortcut(key({ key: "o", ctrlKey: true }), canvas)).toEqual({ kind: "action", action: "load-patchbay" })
    expect(resolveShortcut(key({ key: "Delete" }), canvas)).toEqual({ kind: "action", action: "delete-selection" })
  })

  test("Meta or Super is never an application modifier on Linux and Windows", () => {
    expect(resolveShortcut(key({ key: "z", metaKey: true }), canvas)).toBeNull()
    expect(resolveShortcut(key({ key: "ArrowLeft", metaKey: true }), canvas)).toBeNull()
    expect(resolveShortcut(key({ key: "r", metaKey: true }), canvas)).toBeNull()
  })

  test("Command is the portable shortcut modifier on macOS", () => {
    const mac = { ...canvas, macOS: true }
    expect(resolveShortcut(key({ key: "z", metaKey: true }), mac)).toEqual({ kind: "action", action: "undo" })
    expect(resolveShortcut(key({ key: "z", ctrlKey: true }), mac)).toBeNull()
  })

  test("Alt is excluded everywhere", () => {
    expect(resolveShortcut(key({ key: "r", altKey: true }), canvas)).toBeNull()
    expect(resolveShortcut(key({ key: "s", ctrlKey: true, altKey: true }), canvas)).toBeNull()
    expect(resolveShortcut(key({ key: "ArrowLeft", altKey: true }), canvas)).toBeNull()
  })

  test("text editing suppresses canvas shortcuts but not global shortcuts", () => {
    const editing = { ...canvas, editingText: true }
    expect(resolveShortcut(key({ key: "r" }), editing)).toBeNull()
    expect(resolveShortcut(key({ key: "Delete" }), editing)).toBeNull()
    expect(resolveShortcut(key({ key: "F1" }), editing)).toEqual({ kind: "action", action: "shortcuts" })
    expect(resolveShortcut(key({ key: "Escape" }), editing)).toEqual({ kind: "action", action: "escape" })
  })

  test("modals suppress the canvas layer", () => {
    const modal = { ...canvas, modalOpen: true }
    expect(resolveShortcut(key({ key: "r" }), modal)).toBeNull()
    expect(resolveShortcut(key({ key: "0" }), modal)).toBeNull()
    expect(resolveShortcut(key({ key: "F1" }), modal)).toEqual({ kind: "action", action: "shortcuts" })
  })

  test("only navigation and zoom auto-repeat", () => {
    expect(resolveShortcut(key({ key: "ArrowLeft", repeat: true }), canvas)).toEqual({ kind: "pan", dx: -48, dy: 0 })
    expect(resolveShortcut(key({ key: "+", repeat: true }), canvas)).toEqual({ kind: "action", action: "zoom-in" })
    expect(resolveShortcut(key({ key: "r", repeat: true }), canvas)).toBeNull()
    expect(resolveShortcut(key({ key: "s", ctrlKey: true, repeat: true }), canvas)).toBeNull()
  })

  test("arrow panning matches WebView directions and step sizes", () => {
    expect(resolveShortcut(key({ key: "ArrowLeft" }), canvas)).toEqual({ kind: "pan", dx: -48, dy: 0 })
    expect(resolveShortcut(key({ key: "ArrowRight", ctrlKey: true }), canvas)).toEqual({ kind: "pan", dx: 192, dy: 0 })
    expect(resolveShortcut(key({ key: "ArrowUp", shiftKey: true }), canvas)).toEqual({ kind: "pan", dx: 0, dy: -96 })
    expect(resolveShortcut(key({ key: "ArrowDown", ctrlKey: true, shiftKey: true }), canvas)).toBeNull()
  })

  test("Ctrl+F focuses shortcut search only while shortcuts are open", () => {
    expect(resolveShortcut(key({ key: "f", ctrlKey: true }), canvas)).toBeNull()
    expect(resolveShortcut(key({ key: "f", ctrlKey: true }), { ...canvas, shortcutsOpen: true, modalOpen: true })).toEqual({ kind: "focus-shortcut-search" })
  })
})

test.each([
  ["a", "arrange"], ["t", "toggle-thumbnail"], ["0", "filter-all"], ["1", "filter-audio"],
  ["2", "filter-video"], ["3", "filter-midi"], ["+", "zoom-in"], ["=", "zoom-in"],
  ["-", "zoom-out"], ["_", "zoom-out"], ["Backspace", "delete-selection"],
])("resolves bare %s", (value, action) => {
  expect(resolveShortcut(key({ key: value }), canvas)).toEqual({ kind: "action", action })
})

test("uses physical digits and zoom on alternate keyboard layouts", () => {
  expect(resolveShortcut(key({ key: "&", code: "Digit1" }), canvas)).toMatchObject({ action: "filter-audio" })
  expect(resolveShortcut(key({ key: ")", code: "Minus", repeat: true }), canvas)).toMatchObject({ action: "zoom-out" })
  expect(resolveShortcut(key({ key: "t", repeat: true }), canvas)).toBeNull()
  const mac = { ...canvas, macOS: true, shortcutsOpen: true, modalOpen: true }
  expect(resolveShortcut(key({ key: "f", ctrlKey: true }), mac)).toBeNull()
  expect(resolveShortcut(key({ key: "f", metaKey: true }), mac)).toEqual({ kind: "focus-shortcut-search" })
})
