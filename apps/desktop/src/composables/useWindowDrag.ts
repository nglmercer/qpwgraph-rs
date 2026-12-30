import { onBeforeUnmount, onMounted, type ShallowRef } from "vue"

export type PointerSession = { kind: string; pointerId: number; button: number }

export function useWindowDrag<T extends PointerSession>(
  drag: ShallowRef<T | null>,
  move: (session: T, event: PointerEvent) => void,
  finish: (session: T, event?: PointerEvent) => void,
) {
  let frame: number | undefined
  let pending: PointerEvent | undefined

  function cancel() {
    if (frame !== undefined) cancelAnimationFrame(frame)
    frame = undefined
    pending = undefined
    drag.value = null
  }

  function pointerMove(event: PointerEvent) {
    const active = drag.value
    if (!active || active.pointerId !== event.pointerId) return
    if (!(event.buttons & (active.button === 1 ? 4 : 1))) {
      // A release outside the window may first be observed on the next move.
      if (pending) move(active, pending)
      if (drag.value) finish(drag.value)
      cancel()
      return
    }
    pending = event
    if (frame !== undefined) return
    frame = requestAnimationFrame(() => {
      frame = undefined
      if (drag.value && pending) move(drag.value, pending)
      pending = undefined
    })
  }

  function matches(event: PointerEvent) {
    return drag.value?.pointerId === event.pointerId && drag.value.button === event.button
  }

  function capture(event: PointerEvent) {
    const active = drag.value
    if (!active || !matches(event) || active.kind === "connection") return
    move(active, event)
    if (drag.value) finish(drag.value, event)
    cancel()
  }

  // Give ports and nodes first chance to accept a connection drop.
  function bubble(event: PointerEvent) {
    if (matches(event)) cancel()
  }

  function pointerCancel(event: PointerEvent) {
    if (drag.value?.pointerId === event.pointerId) cancel()
  }

  onMounted(() => {
    window.addEventListener("pointermove", pointerMove)
    window.addEventListener("pointerup", capture, true)
    window.addEventListener("pointerup", bubble)
    window.addEventListener("pointercancel", pointerCancel, true)
    window.addEventListener("blur", cancel)
  })
  onBeforeUnmount(() => {
    cancel()
    window.removeEventListener("pointermove", pointerMove)
    window.removeEventListener("pointerup", capture, true)
    window.removeEventListener("pointerup", bubble)
    window.removeEventListener("pointercancel", pointerCancel, true)
    window.removeEventListener("blur", cancel)
  })
  return { cancel, matches }
}
