import { describe, expect, it, vi } from "vitest"
import { catalogs, translate } from "./catalogs"

describe("shared i18n catalogs", () => {
  it("loads all locale sections", () => {
    expect(Object.keys(catalogs.en).length).toBeGreaterThan(200)
    expect(Object.keys(catalogs.es).length).toBeGreaterThan(200)
    expect(Object.keys(catalogs.fr).length).toBeGreaterThan(200)
  })


  it("keeps locale key sets aligned", () => {
    const english = Object.keys(catalogs.en).sort()
    for (const language of ["es", "fr"] as const) {
      expect(Object.keys(catalogs[language]).sort()).toEqual(english)
    }
  })

  it("translates with fallback and variables", () => {
    expect(translate("es", "toolbar.undo")).toBe("Deshacer")
    expect(translate("es", "menu.file")).toBe("Archivo")
    expect(translate("fr", "menu.file")).toBe("Fichier")
    expect(translate("es", "patchbay.rule_status.saved")).toBe("Guardada")
    expect(translate("fr", "relay.remote_routing")).toBe("Routage audio distant")
    expect(translate("es", "effects.state_label", { health: translate("es", "effects.health.healthy"), lifecycle: translate("es", "effects.lifecycle.active") })).toBe("Estado: Correcto · Activo")
    expect(translate("fr", "effects.audio_summary", { types: 3, active: 1 })).toBe("3 types d’effet · 1 actifs")
    expect(translate("es", "status.patchbay_profile_loaded", { name: "demo" })).toBe("Perfil de patchbay demo cargado")
    const warning = vi.spyOn(console, "warn").mockImplementation(() => {})
    expect(translate("fr", "missing.key")).toBe("missing.key")
    expect(warning).toHaveBeenCalledWith("Missing fr translation: missing.key")
    expect(translate("en", "status.graph_counts", { nodes: 1, ports: 2, links: 3 })).toBe("1 nodes · 2 ports · 3 links")
  })
})

it("keeps placeholders aligned in all languages", () => {
  const placeholders = (value: string) => [...new Set(value.match(/{\w+}/g))].sort()
  for (const [key, value] of Object.entries(catalogs.en)) {
    for (const locale of [catalogs.es, catalogs.fr]) {
      expect(placeholders(locale[key]), key).toEqual(placeholders(value))
    }
  }
})

it("includes every literal translation used by the desktop", () => {
  const files = import.meta.glob(["../**/*.{vue,ts}", "!../**/*.test.ts"], { eager: true, query: "?raw", import: "default" })
  for (const [path, source] of Object.entries(files)) {
    for (const [, key] of String(source).matchAll(/\.t\(["']([^"']+)["']/g)) {
      expect(Object.hasOwn(catalogs.en, key), path + " " + key).toBe(true)
    }
  }
})
