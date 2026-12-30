import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"
import type { NodeMotion } from "./useVisibleGraph"

export function useGraphActions() {
  const graph = useGraphStore()
  const app = useAppStore()

  function volume(id: string, value: number) {
    const node = graph.nodeById(id)
    if (!node) return
    const before = node.audio?.volume ?? 1
    return app.withHistory({
      description: app.t("history.change_volume"),
      undo: () => graph.setVolume(id, before),
      redo: () => graph.setVolume(id, value),
    })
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
