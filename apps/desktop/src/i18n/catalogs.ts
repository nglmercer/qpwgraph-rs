// Canonical catalog index for the shared Rust locale JSON files.

import en_app from "@locales/en/app.json"
import en_canvas from "@locales/en/canvas.json"
import en_cli from "@locales/en/cli.json"
import en_connect from "@locales/en/connect.json"
import en_debug from "@locales/en/debug.json"
import en_effects from "@locales/en/effects.json"
import en_filter from "@locales/en/filter.json"
import en_help from "@locales/en/help.json"
import en_history from "@locales/en/history.json"
import en_inspector from "@locales/en/inspector.json"
import en_language from "@locales/en/language.json"
import en_menu from "@locales/en/menu.json"
import en_meters from "@locales/en/meters.json"
import en_nav from "@locales/en/nav.json"
import en_patchbay from "@locales/en/patchbay.json"
import en_port from "@locales/en/port.json"
import en_preferences from "@locales/en/preferences.json"
import en_recorder from "@locales/en/recorder.json"
import en_relay from "@locales/en/relay.json"
import en_screen from "@locales/en/screen.json"
import en_search from "@locales/en/search.json"
import en_shortcuts from "@locales/en/shortcuts.json"
import en_sort from "@locales/en/sort.json"
import en_status from "@locales/en/status.json"
import en_toolbar from "@locales/en/toolbar.json"
import en_tray from "@locales/en/tray.json"
import en_video from "@locales/en/video.json"
import es_app from "@locales/es/app.json"
import es_canvas from "@locales/es/canvas.json"
import es_cli from "@locales/es/cli.json"
import es_connect from "@locales/es/connect.json"
import es_debug from "@locales/es/debug.json"
import es_effects from "@locales/es/effects.json"
import es_filter from "@locales/es/filter.json"
import es_help from "@locales/es/help.json"
import es_history from "@locales/es/history.json"
import es_inspector from "@locales/es/inspector.json"
import es_language from "@locales/es/language.json"
import es_menu from "@locales/es/menu.json"
import es_meters from "@locales/es/meters.json"
import es_nav from "@locales/es/nav.json"
import es_patchbay from "@locales/es/patchbay.json"
import es_port from "@locales/es/port.json"
import es_preferences from "@locales/es/preferences.json"
import es_recorder from "@locales/es/recorder.json"
import es_relay from "@locales/es/relay.json"
import es_screen from "@locales/es/screen.json"
import es_search from "@locales/es/search.json"
import es_shortcuts from "@locales/es/shortcuts.json"
import es_sort from "@locales/es/sort.json"
import es_status from "@locales/es/status.json"
import es_toolbar from "@locales/es/toolbar.json"
import es_tray from "@locales/es/tray.json"
import es_video from "@locales/es/video.json"
import fr_app from "@locales/fr/app.json"
import fr_canvas from "@locales/fr/canvas.json"
import fr_cli from "@locales/fr/cli.json"
import fr_connect from "@locales/fr/connect.json"
import fr_debug from "@locales/fr/debug.json"
import fr_effects from "@locales/fr/effects.json"
import fr_filter from "@locales/fr/filter.json"
import fr_help from "@locales/fr/help.json"
import fr_history from "@locales/fr/history.json"
import fr_inspector from "@locales/fr/inspector.json"
import fr_language from "@locales/fr/language.json"
import fr_menu from "@locales/fr/menu.json"
import fr_meters from "@locales/fr/meters.json"
import fr_nav from "@locales/fr/nav.json"
import fr_patchbay from "@locales/fr/patchbay.json"
import fr_port from "@locales/fr/port.json"
import fr_preferences from "@locales/fr/preferences.json"
import fr_recorder from "@locales/fr/recorder.json"
import fr_relay from "@locales/fr/relay.json"
import fr_screen from "@locales/fr/screen.json"
import fr_search from "@locales/fr/search.json"
import fr_shortcuts from "@locales/fr/shortcuts.json"
import fr_sort from "@locales/fr/sort.json"
import fr_status from "@locales/fr/status.json"
import fr_toolbar from "@locales/fr/toolbar.json"
import fr_tray from "@locales/fr/tray.json"
import fr_video from "@locales/fr/video.json"

type Catalog = Record<string, string>
const en = {
  ...en_app,
  ...en_canvas,
  ...en_cli,
  ...en_connect,
  ...en_debug,
  ...en_effects,
  ...en_filter,
  ...en_help,
  ...en_history,
  ...en_inspector,
  ...en_language,
  ...en_menu,
  ...en_meters,
  ...en_nav,
  ...en_patchbay,
  ...en_port,
  ...en_preferences,
  ...en_recorder,
  ...en_relay,
  ...en_screen,
  ...en_search,
  ...en_shortcuts,
  ...en_sort,
  ...en_status,
  ...en_toolbar,
  ...en_tray,
  ...en_video,
}
export type TranslationKey = keyof typeof en
const es: typeof en = {
  ...es_app,
  ...es_canvas,
  ...es_cli,
  ...es_connect,
  ...es_debug,
  ...es_effects,
  ...es_filter,
  ...es_help,
  ...es_history,
  ...es_inspector,
  ...es_language,
  ...es_menu,
  ...es_meters,
  ...es_nav,
  ...es_patchbay,
  ...es_port,
  ...es_preferences,
  ...es_recorder,
  ...es_relay,
  ...es_screen,
  ...es_search,
  ...es_shortcuts,
  ...es_sort,
  ...es_status,
  ...es_toolbar,
  ...es_tray,
  ...es_video,
}
const fr: typeof en = {
  ...fr_app,
  ...fr_canvas,
  ...fr_cli,
  ...fr_connect,
  ...fr_debug,
  ...fr_effects,
  ...fr_filter,
  ...fr_help,
  ...fr_history,
  ...fr_inspector,
  ...fr_language,
  ...fr_menu,
  ...fr_meters,
  ...fr_nav,
  ...fr_patchbay,
  ...fr_port,
  ...fr_preferences,
  ...fr_recorder,
  ...fr_relay,
  ...fr_screen,
  ...fr_search,
  ...fr_shortcuts,
  ...fr_sort,
  ...fr_status,
  ...fr_toolbar,
  ...fr_tray,
  ...fr_video,
}
export const catalogs: Record<"en" | "es" | "fr", Catalog> = { en, es, fr }
export type LanguageCode = keyof typeof catalogs
export function translate(language: string, key: string, variables: Record<string, string | number> = {}) {
  const locale = language === "es" || language === "fr" ? language : "en"
  if (import.meta.env.DEV && !Object.hasOwn(catalogs[locale], key)) {
    console.warn(`Missing ${locale} translation: ${key}`)
  }
  let message = Object.hasOwn(catalogs[locale], key) ? catalogs[locale][key] : Object.hasOwn(en, key) ? catalogs.en[key] : key
  for (const [name, value] of Object.entries(variables)) message = message.replaceAll(`{${name}}`, () => String(value))
  return message
}

export function toSnakeCase(value: string) {
  return value.replace(/([A-Z]+)([A-Z][a-z])/g, "$1_$2").replace(/([a-z0-9])([A-Z])/g, "$1_$2").replace(/[- ]+/g, "_").toLowerCase()
}
