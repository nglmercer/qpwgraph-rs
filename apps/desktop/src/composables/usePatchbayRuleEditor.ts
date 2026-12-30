import { computed, ref } from "vue"
import type { UiPatchbayRule } from "@/bridge/types"
import { useGraphStore } from "@/stores/graph"
import { useAppStore } from "@/stores/app"

type Draft = Pick<UiPatchbayRule, "outputNode" | "outputPort" | "inputNode" | "inputPort"> & {
  index?: number
}

export function usePatchbayRuleEditor() {
  const graph = useGraphStore()
  const app = useAppStore()
  const draft = ref<Draft | null>(null)
  const saving = ref(false)
  const valid = computed(() => {
    const rule = draft.value
    return rule && [rule.outputNode, rule.outputPort, rule.inputNode, rule.inputPort].every(value => value.trim())
  })

  function begin(rule?: UiPatchbayRule) {
    draft.value = rule ? { ...rule } : { outputNode: "", outputPort: "", inputNode: "", inputPort: "" }
  }

  async function save() {
    const rule = draft.value
    if (!rule || !valid.value || saving.value) return
    saving.value = true
    try {
      const ports = [rule.outputNode, rule.outputPort, rule.inputNode, rule.inputPort] as const
      if (rule.index === undefined) await graph.addPatchbayRule(...ports)
      else await graph.setPatchbayRule(rule.index, ...ports)
      if (draft.value === rule) draft.value = null
    } catch (error) {
      app.notifyError(error)
    } finally {
      saving.value = false
    }
  }
  return { draft, saving, valid, begin, save }
}
