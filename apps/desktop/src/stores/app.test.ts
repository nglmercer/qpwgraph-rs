import { createPinia, setActivePinia } from "pinia"
import { beforeEach, expect, it, vi } from "vitest"
import { mockSnapshot } from "@/bridge/mock"
import { fromUiSettings, toUiSettings } from "./settings"
import { useAppStore } from "./app"

beforeEach(() => {
  setActivePinia(createPinia())
})

it("round trips saved preferences across enum and locale choices", () => {
  for (const language of ["en", "es", "fr"]) {
    for (const audioMeters of ["off", "on-demand", "always"]) {
      for (const recordingSaveMode of ["auto-save", "ask-on-stop"]) {
        const settings = {
          ...mockSnapshot().settings,
          language,
          audioMeters,
          recordingSaveMode,
          zoom: 1.25,
          recordingDir: "/recordings",
          recordingFilenameTemplate: "track",
          recordingFormat: "wav-f32",
          graphSearch: "μ",
          connectMode: "easy",
          mediaFilter: "midi",
          sortType: "name",
          sortOrder: "descending",
        }
        expect(toUiSettings(fromUiSettings(settings), settings.zoom)).toEqual(settings)
      }
    }
  }
})

it("preserves the history cursor when undo or redo fails", async () => {
  const app = useAppStore()
  const undo = vi.fn().mockRejectedValueOnce(new Error("undo"))
  const redo = vi.fn().mockRejectedValueOnce(new Error("redo"))
  const entry = { undo, redo, description: "edit" }
  await app.withHistory(entry)
  expect(app.canUndo).toBe(false)
  await app.withHistory(entry)
  await app.undo()
  expect(app.canUndo).toBe(true)
  expect(app.canRedo).toBe(false)
  await app.undo()
  redo.mockRejectedValueOnce(new Error("retry"))
  await app.redo()
  expect(app.canRedo).toBe(true)
  expect(app.canUndo).toBe(false)
  await app.redo()
  expect(app.canUndo).toBe(true)
})

it("restarts the toast timer on each notification", () => {
  vi.useFakeTimers()
  try {
    const app = useAppStore()
    app.notify("one")
    vi.advanceTimersByTime(2500)
    app.notifyError(new Error("two"))
    vi.advanceTimersByTime(2500)
    expect(app.toastVisible).toBe(true)
    expect(app.toastMessage).toBe("two")
    vi.advanceTimersByTime(1500)
    expect(app.toastVisible).toBe(false)
  } finally {
    vi.useRealTimers()
  }
})
