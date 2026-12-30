import { defineStore } from "pinia"
import type { UiSettings } from "@/bridge/types"
import { translate, type LanguageCode, type TranslationKey } from "@/i18n/catalogs"
import { useViewportStore } from "./viewport"

export type MeterPolicy = "off" | "on-demand" | "always"
export type RecordingSaveMode = "auto-save" | "ask-on-stop"

function language(value: string): LanguageCode {
  const base = value.toLowerCase().split("-")[0]
  return base === "es" || base === "fr" ? base : "en"
}

function defaults() {
  return {
    searchText: "",
    mediaFilter: "all" as "all" | "audio" | "video" | "midi",
    connectMode: "advanced" as "advanced" | "easy",
    sortType: "id" as "id" | "name",
    sortOrder: "ascending" as "ascending" | "descending",
    showStatusbar: true,
    showCommonActions: true,
    showPatchbayToolbar: true,
    showMinimap: false,
    repelOverlaps: true,
    connectThrough: false,
    thumbnailView: false,
    patchbayExclusive: false,
    patchbayAutoDisconnect: false,
    patchbayAutoPin: false,
    languageCode: language(typeof navigator === "undefined" ? "en" : navigator.language),
    meterPolicy: "on-demand" as MeterPolicy,
    recordingSaveMode: "ask-on-stop" as RecordingSaveMode,
    recordingFilenameTemplate: "",
    recordingDirectory: "",
    recordingFormat: "wav-f32",
    uiTextScale: 1.1,
    panelTextScale: 1.2,
    nodeTextScale: 1.15,
  }
}

type Preferences = ReturnType<typeof defaults>

export function fromUiSettings(settings: UiSettings): Preferences {
  const prefs = defaults()
  prefs.mediaFilter = (
    ["all", "audio", "video", "midi"].includes(settings.mediaFilter) ? settings.mediaFilter : "all"
  ) as typeof prefs.mediaFilter
  prefs.connectMode = settings.connectMode === "easy" ? "easy" : "advanced"
  prefs.sortType = settings.sortType === "id" ? "id" : "name"
  prefs.sortOrder = settings.sortOrder === "descending" ? "descending" : "ascending"
  prefs.showStatusbar = settings.statusbar
  prefs.showCommonActions = settings.toolbar
  prefs.showPatchbayToolbar = settings.patchbayToolbar
  prefs.showMinimap = settings.minimapVisible
  prefs.repelOverlaps = settings.repelOverlappingNodes
  prefs.connectThrough = settings.connectThroughNodes
  prefs.thumbnailView = settings.thumbnailView
  prefs.patchbayExclusive = settings.patchbayExclusive
  prefs.patchbayAutoDisconnect = settings.patchbayAutoDisconnect
  prefs.patchbayAutoPin = settings.patchbayAutoPin
  prefs.languageCode = language(settings.language)
  prefs.meterPolicy =
    settings.audioMeters === "always" || settings.audioMeters === "off" ? settings.audioMeters : "on-demand"
  prefs.recordingSaveMode = settings.recordingSaveMode === "auto-save" ? "auto-save" : "ask-on-stop"
  prefs.recordingFilenameTemplate = settings.recordingFilenameTemplate ?? ""
  prefs.recordingDirectory = settings.recordingDir ?? ""
  prefs.recordingFormat = settings.recordingFormat ?? "wav-f32"
  prefs.searchText = settings.graphSearch ?? ""
  prefs.uiTextScale = settings.uiTextScale || 1.1
  prefs.panelTextScale = settings.panelTextScale || 1.2
  prefs.nodeTextScale = settings.nodeTextScale || 1.15
  return prefs
}

export function toUiSettings(prefs: Preferences, zoom: number): UiSettings {
  return {
    language: prefs.languageCode,
    thumbnailView: prefs.thumbnailView,
    minimapVisible: prefs.showMinimap,
    zoom,
    uiTextScale: prefs.uiTextScale,
    panelTextScale: prefs.panelTextScale,
    nodeTextScale: prefs.nodeTextScale,
    mediaFilter: prefs.mediaFilter,
    graphSearch: prefs.searchText,
    sortType: prefs.sortType,
    sortOrder: prefs.sortOrder,
    audioMeters: prefs.meterPolicy,
    repelOverlappingNodes: prefs.repelOverlaps,
    connectThroughNodes: prefs.connectThrough,
    connectMode: prefs.connectMode,
    statusbar: prefs.showStatusbar,
    toolbar: prefs.showCommonActions,
    patchbayToolbar: prefs.showPatchbayToolbar,
    patchbayAutoPin: prefs.patchbayAutoPin,
    patchbayAutoDisconnect: prefs.patchbayAutoDisconnect,
    patchbayExclusive: prefs.patchbayExclusive,
    recordingSaveMode: prefs.recordingSaveMode,
    recordingFilenameTemplate: prefs.recordingFilenameTemplate,
    recordingFormat: prefs.recordingFormat,
    ...(prefs.recordingDirectory ? { recordingDir: prefs.recordingDirectory } : {}),
  }
}

export const useSettingsStore = defineStore("settings", {
  state: () => ({ ...defaults(), settingsHydrated: false }),
  getters: {
    collator: (state) => new Intl.Collator(state.languageCode, { numeric: true }),
    numberFormat: (state) => {
      const cache = new Map<number, Intl.NumberFormat>()
      const locale = state.languageCode
      return (value: number, precision = 0) => {
        if (!cache.has(precision))
          cache.set(
            precision,
            new Intl.NumberFormat(locale, {
              minimumFractionDigits: precision,
              maximumFractionDigits: precision,
            }),
          )
        return cache.get(precision)!.format(value)
      }
    },
  },
  actions: {
    hydrateSettings(settings: UiSettings) {
      if (this.settingsHydrated) return
      this.$patch({ ...fromUiSettings(settings), settingsHydrated: true })
      useViewportStore().setZoom(settings.zoom || 1)
    },
    settingsPayload() {
      return toUiSettings(this, useViewportStore().zoom)
    },
    translateDynamic(key: string, variables?: Record<string, string | number>) {
      return translate(this.languageCode, key, variables)
    },
    t(key: TranslationKey, variables?: Record<string, string | number>) {
      return translate(this.languageCode, key, variables)
    },
    cycleFilter() {
      this.mediaFilter =
        this.mediaFilter === "all"
          ? "audio"
          : this.mediaFilter === "audio"
            ? "video"
            : this.mediaFilter === "video"
              ? "midi"
              : "all"
    },
    setFilter(filter: "all" | "audio" | "video" | "midi") {
      this.mediaFilter = filter
    },
    toggleThumbnail() {
      this.thumbnailView = !this.thumbnailView
    },
    toggleMinimap() {
      this.showMinimap = !this.showMinimap
    },
  },
})
