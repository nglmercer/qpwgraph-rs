import { GraphError } from "@/bridge/errors"
import { defineStore } from "pinia"
import { computed, markRaw, ref, shallowRef } from "vue"
import { useUiStore } from "./ui"

export type HistoryEntry = {
  description: string
  undo: () => void | Promise<void>
  redo: () => void | Promise<void>
}

type StoredEntry = HistoryEntry & { id: number }

export const useHistoryStore = defineStore("history", () => {
  const ui = useUiStore()
  const undoStack = shallowRef<StoredEntry[]>([])
  const redoStack = shallowRef<StoredEntry[]>([])
  const busy = ref(false)
  let nextId = 0

  function pushHistory(entry: HistoryEntry) {
    undoStack.value = [...undoStack.value, markRaw({ ...entry, id: ++nextId })]
    redoStack.value = []
  }

  async function withHistory(entry: HistoryEntry) {
    try {
      await entry.redo()
      pushHistory(entry)
    } catch (error) {
      if (!(error instanceof GraphError && error.code === "superseded")) ui.notifyError(error)
    }
  }

  async function replay(direction: "undo" | "redo") {
    const source = direction === "undo" ? undoStack : redoStack
    const destination = direction === "undo" ? redoStack : undoStack
    const entry = source.value.at(-1)
    if (!entry || busy.value) return
    busy.value = true
    const revision = nextId
    try {
      await entry[direction]()
      source.value = source.value.filter((item) => item.id !== entry.id)
      if (revision === nextId) destination.value = [...destination.value, entry]
    } catch (error) {
      ui.notifyError(error)
    } finally {
      busy.value = false
    }
  }

  return {
    undoStack,
    redoStack,
    pushHistory,
    withHistory,
    undo: () => replay("undo"),
    redo: () => replay("redo"),
    canUndo: computed(() => !busy.value && undoStack.value.length > 0),
    canRedo: computed(() => !busy.value && redoStack.value.length > 0),
    undoHistory: computed(() => [...undoStack.value].reverse()),
    redoHistory: computed(() => [...redoStack.value].reverse()),
  }
})
