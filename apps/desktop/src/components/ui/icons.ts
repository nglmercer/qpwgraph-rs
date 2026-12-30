const iconNames = [
  "activate", "appearance", "arrow_down", "arrow_up", "auto_disconnect",
  "brand", "check", "chevron_down", "chevron_right", "close",
  "connect", "delete", "device_desktop", "device_generic", "device_phone",
  "diagnostics", "disconnect_all", "disconnect_link", "disconnect_node", "edit",
  "effects", "exclusive", "filter", "help", "info",
  "language", "load", "minimap", "more", "patchbay",
  "pin", "qr", "redo", "refresh", "relay",
  "repel", "save", "settings", "snapshot", "sort",
  "sort_direction", "statusbar", "thumbnail", "timer", "toolbar",
  "undo", "video", "video_filter", "video_preview", "volume",
  "volume_muted",
] as const

export type IconName = typeof iconNames[number]

// Only bundled assets supply markup. All icons share the same 24px SVG envelope.
const sources = import.meta.glob<string>("/public/icons/*.svg", {
  eager: true,
  query: "?raw",
  import: "default",
})
const shapes = new Map<IconName, string>()
for (const name of iconNames) {
  const source = sources[`/public/icons/${name}.svg`]
  if (source) {
    shapes.set(name, source.replace(/<\/?svg[^>]*>/g, "").replaceAll('"white"', '"currentColor"'))
  }
}

export function iconShapes(name: IconName) {
  return shapes.get(name) ?? shapes.get("help")
}
