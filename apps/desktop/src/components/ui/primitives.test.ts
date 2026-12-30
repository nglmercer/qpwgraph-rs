// @vitest-environment jsdom
import { mount } from "@vue/test-utils"
import { describe, expect, it } from "vitest"
import AppButton from "./AppButton.vue"
import AppIcon from "./AppIcon.vue"
import ToggleRow from "./ToggleRow.vue"
import type { IconName } from "./icons"

describe("AppButton", () => {
  it("defaults to an ordinary button and forwards the native event", async () => {
    const button = mount(AppButton, { slots: { default: "Save" } })
    expect(button.attributes("type")).toBe("button")
    expect(button.attributes("aria-pressed")).toBeUndefined()
    expect(button.text()).toBe("Save")
    await button.trigger("click")
    expect(button.emitted("click")).toEqual([[expect.any(MouseEvent)]])
  })

  it("supports legacy and explicit presentation and disabled states", async () => {
    const button = mount(AppButton, { props: { enabled: false, compact: true, selected: false } })
    expect(button.attributes("aria-pressed")).toBe("false")
    expect(button.classes()).toContain("h-[24px]")
    button.element.click()
    await button.setProps({ enabled: true, disabled: true, size: "default", type: "submit", selected: true })
    button.element.click()
    expect(button.emitted("click")).toBeUndefined()
    expect(button.attributes("aria-pressed")).toBe("true")
    expect(button.attributes("type")).toBe("submit")
    expect(button.classes()).toContain("h-[31px]")
    const primary = mount(AppButton, { props: { variant: "primary", size: "compact" } })
    expect(primary.attributes("aria-pressed")).toBeUndefined()
    expect(primary.classes()).toContain("h-[24px]")
  })
})

it("labels and describes a controlled switch and respects disabled", async () => {
  const row = mount(ToggleRow, { props: { label: "Toolbar", description: "Show actions", modelValue: false } })
  expect(row.attributes("role")).toBe("switch")
  expect(row.attributes("aria-label")).toBe("Toolbar")
  expect(row.attributes("aria-checked")).toBe("false")
  expect(row.get('#' + row.attributes("aria-describedby")).text()).toBe("Show actions")
  await row.trigger("click")
  await row.setProps({ modelValue: true, disabled: true, description: undefined })
  expect(row.attributes("aria-checked")).toBe("true")
  expect(row.attributes("aria-describedby")).toBeUndefined()
  row.element.click()
  expect(row.emitted("update:modelValue")).toEqual([[true]])
})

it("tints inline SVGs, hides decorative icons and falls back for unknown names", async () => {
  const icon = mount(AppIcon, { props: { name: "volume", alt: "Volume" } })
  expect(icon.attributes("role")).toBe("img")
  expect(icon.attributes("aria-label")).toBe("Volume")
  expect(icon.attributes("stroke")).toBe("currentColor")
  expect(icon.get("path").attributes("fill")).toBe("currentColor")
  await icon.setProps({ name: "help", alt: "" })
  expect(icon.attributes("aria-hidden")).toBe("true")
  expect(icon.attributes("aria-label")).toBeUndefined()
  const fallback = icon.html()
  await icon.setProps({ name: "unknown" as IconName })
  expect(icon.html()).toBe(fallback)
})
