import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { chooseOpenPath, chooseSavePath } from "@/bridge/nativeDialog"

export function useNativePathPickers() {
  const app = useAppStore()
  const graph = useGraphStore()

  async function chooseRecordingDirectory() {
    try {
      const path = await chooseOpenPath({
        title: app.t("recorder.dialog_choose_directory"),
        defaultPath: app.recordingDirectory || undefined,
        properties: ["openDirectory", "createDirectory"],
      }, app.t("recorder.dialog_recording_directory"), app.recordingDirectory)
      if (path) app.recordingDirectory = path
    } catch (error) {
      app.notifyError(error)
    }
  }
  async function choosePatchbayDirectory() {
    try {
      const currentDirectory = graph.snapshot.patchbayPath?.split(/[\\/]/).slice(0, -1).join("/") || ""
      const path = await chooseOpenPath({
        title: app.t("patchbay.dialog_choose_directory"),
        defaultPath: currentDirectory || undefined,
        properties: ["openDirectory", "createDirectory"],
      }, app.t("patchbay.choose_directory"), currentDirectory)
      if (!path) return
      await graph.setPatchbayDirectory(path)
      app.notify(app.t("status.patchbay_directory_changed"))
    } catch (error) {
      app.notifyError(error)
    }
  }
  async function savePatchbayAs() {
    try {
      const currentPath = graph.snapshot.patchbayPath || "default.qpwgraph"
      const path = await chooseSavePath({
        title: app.t("patchbay.dialog_save"),
        defaultPath: currentPath,
        filters: [{ name: app.t("patchbay.file_filter"), extensions: ["qpwgraph", "json", "xml"] }],
      }, app.t("patchbay.dialog_save_as"), currentPath)
      if (!path) return
      await graph.patchbayAction("savePatchbay", undefined, path)
      app.notify(app.t("status.patchbay_saved"))
    } catch (error) {
      app.notifyError(error)
    }
  }
  async function loadPatchbayPath(path: string) {
    try {
      await graph.patchbayAction("loadPatchbay", undefined, path)
      app.notify(app.t("status.patchbay_loaded"))
    } catch (error) {
      app.notifyError(error)
    }
  }
  async function loadPatchbayFrom() {
    try {
      const currentPath = graph.snapshot.patchbayPath || "default.qpwgraph"
      const path = await chooseOpenPath({
        title: app.t("patchbay.dialog_load"),
        defaultPath: currentPath,
        properties: ["openFile"],
        filters: [{ name: app.t("patchbay.file_filter"), extensions: ["qpwgraph", "json", "xml"] }],
      }, app.t("patchbay.dialog_load_from"), currentPath)
      if (!path) return
      await loadPatchbayPath(path)
    } catch (error) {
      app.notifyError(error)
    }
  }

  return { chooseRecordingDirectory, choosePatchbayDirectory, savePatchbayAs, loadPatchbayPath, loadPatchbayFrom }
}
