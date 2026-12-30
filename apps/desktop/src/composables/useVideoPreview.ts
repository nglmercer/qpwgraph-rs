import { ref, watch } from "vue"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"

export function useVideoPreview(target: () => string | null, initialStatus: () => string) {
  const graph = useGraphStore()
  const app = useAppStore()
  const image = ref("")
  const status = ref("")

  watch(target, (source, _, onCleanup) => {
    image.value = ""
    status.value = ""
    if (!source) return
    const current = source
    status.value = initialStatus() || app.t("status.video_preview_disconnected")
    let active = true
    let timer: ReturnType<typeof setTimeout> | undefined

    async function poll() {
      try {
        const { preview } = await graph.getVideoPreview(current)
        if (!active) return
        image.value = preview?.image || ""
        status.value = preview?.status || app.t("video.preview_live")
      } catch (error) {
        if (!active) return
        image.value = ""
        status.value = error instanceof Error ? error.message : String(error)
      }
      if (active) timer = setTimeout(poll, 100)
    }

    onCleanup(() => {
      active = false
      clearTimeout(timer)
    })
    void poll()
  }, { immediate: true })

  return { image, status }
}
