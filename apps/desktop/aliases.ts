import { fileURLToPath } from "node:url"

export const aliases = {
  "@": fileURLToPath(new URL("./src", import.meta.url)),
  "@i18n": fileURLToPath(new URL("./src/i18n", import.meta.url)),
  "@locales": fileURLToPath(new URL("../../crates/pw-graph-i18n/locales", import.meta.url)),
}
