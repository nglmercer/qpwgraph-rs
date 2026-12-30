import { defineStore } from "pinia"

export const ZOOM_MIN = 0.35
export const ZOOM_MAX = 2.5

export const useViewportStore = defineStore("viewport", {
  state: () => ({
    viewportWidth: 0,
    viewportHeight: 0,
    panX: 48,
    panY: 48,
    zoom: 1,
  }),
  actions: {
    panBy(dx: number, dy: number) {
      this.panX += dx
      this.panY += dy
    },
    setPan(x: number, y: number) {
      this.panX = x
      this.panY = y
    },
    setZoom(value: number) {
      this.zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, value))
    },
    zoomAt(factor: number, atX?: number, atY?: number) {
      const x = atX ?? this.viewportWidth / 2
      const y = atY ?? this.viewportHeight / 2
      const target = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, this.zoom * factor))
      const ratio = target / this.zoom
      this.panX = x - (x - this.panX) * ratio
      this.panY = y - (y - this.panY) * ratio
      this.zoom = target
    },
  },
})
