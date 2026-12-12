import { describe, expect, it } from "vitest"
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
    expect(translate("fr", "missing.key")).toBe("missing.key")
    expect(translate("en", "status.graph_counts", { nodes: 1, ports: 2, links: 3 })).toBe("1 nodes · 2 ports · 3 links")
  })
})
