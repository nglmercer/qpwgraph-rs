import { GraphError } from "@/bridge/errors"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"
import type { NodeMotion } from "./useVisibleGraph"

export function useGraphActions() {
  const graph = useGraphStore()
  const app = useAppStore()

  // Optimistic slider values can be superseded before reaching the backend.
  // Only successful writes advance the next undo baseline for this node.
  const volumeWrites = new Map<string, { confirmed: number; pending: number }>()

  async function volume(id: string, value: number) {
    const node = graph.nodeById(id)
    if (!node) return
    const writes = volumeWrites.get(id) ?? { confirmed: node.audio?.volume ?? 1, pending: 0 }
    volumeWrites.set(id, writes)
    writes.pending++
    try {
      await graph.setVolume(id, value)
      const before = writes.confirmed
      writes.confirmed = value
      app.pushHistory({
        description: app.t("history.change_volume"),
        undo: () => graph.setVolume(id, before),
        redo: () => graph.setVolume(id, value),
      })
    } catch (error) {
      if (!(error instanceof GraphError && error.code === "superseded")) app.notifyError(error)
    } finally {
      if (--writes.pending === 0) volumeWrites.delete(id)
    }
  }

  function mute(id: string, muted: boolean) {
    const node = graph.nodeById(id)
    if (!node) return
    const before = node.audio?.muted ?? false
    return app.withHistory({
      description: app.t(muted ? "history.mute_node" : "history.unmute_node"),
      undo: () => graph.setMuted(id, before),
      redo: () => graph.setMuted(id, muted),
    })
  }

  async function moveNodes({ origins, offset }: NodeMotion) {
    if (!offset.x && !offset.y) return
    const before = [...origins].filter(([id]) => graph.nodeById(id))
      .map(([id, position]) => ({ id, ...position }))
    const after = before.map(({ id, x, y }) => ({ id, x: x + offset.x, y: y + offset.y }))
    try {
      await app.recordNodeMoves(before, after, count => app.t(count === 1 ? "history.move_node" : "history.move_nodes"))
    } catch (error) {
      app.notifyError(error)
    }
  }

  function openVideoPreview(id: string) {
    const node = graph.nodeById(id)
    if (!node) return
    const filter = graph.videoFilterForNode(id)
    const capture = graph.snapshot.screenCast
    app.videoPreviewTarget = node.videoPreviewTarget ?? filter?.instanceId ?? "capture"
    app.videoPreviewTitle = node.nodeType === "NativeMedia"
      ? node.customName || node.name
      : filter ? app.t("video.preview_filter_title", { name: filter.instanceId }) : app.t("video.preview_capture_title")
    app.videoPreviewStatus = filter?.summary ?? (capture.nodeId === id
      ? `${capture.state} · ${capture.source ?? "capture"}` : app.t("video.stream_inactive"))
    app.open("videoPreview")
  }

  async function stopNodeVideo(id: string) {
    if (graph.snapshot.screenCast.nodeId !== id) return
    try {
      await graph.stopScreenCast()
    } catch (error) {
      app.notifyError(error)
    }
  }

  async function recorderAction(id: string, action: Parameters<typeof graph.recorderAction>[0]) {
    const recorder = graph.recorderForNode(id)
    if (!recorder) return
    try {
      await graph.recorderAction(action, recorder.id)
    } catch (error) {
      app.notifyError(error)
    }
  }

  return { volume, mute, moveNodes, openVideoPreview, stopNodeVideo, recorderAction }
}
