<script setup lang="ts">
import { computed, useId } from "vue"
import { usePatchbayRuleEditor } from "@/composables/usePatchbayRuleEditor"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()
const fieldId = useId()
const fields = computed(() => [
  { key: "outputNode", label: app.t("patchbay.output_node") },
  { key: "outputPort", label: app.t("patchbay.output_port") },
  { key: "inputNode", label: app.t("patchbay.input_node") },
  { key: "inputPort", label: app.t("patchbay.input_port") },
] as const)
const rules = computed(() => graph.snapshot.patchbayRules)
const { draft, saving, valid, begin, save } = usePatchbayRuleEditor()
</script>

<template>
  <slot v-if="!draft" />
  <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-2">
    <div class="flex items-center justify-between px-2 py-1">
      <h3 class="text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("patchbay.connections") }}</h3>
      <AppButton size="compact" :enabled="!draft" @click="begin()">{{ app.t("patchbay.add_rule") }}</AppButton>
    </div>
    <div v-if="draft" class="m-2 rounded border border-[#4d6070] bg-[var(--surface-dark)] p-2">
      <div class="pb-2 text-[11px] font-semibold text-[#edf3f7]">{{ draft.index === undefined ? app.t('patchbay.new_rule') : app.t('patchbay.edit_rule') }}</div>
      <div class="grid grid-cols-[92px_1fr] gap-2">
        <template v-for="field in fields" :key="field.key">
          <label :for="fieldId + field.key" class="self-center text-[9px] text-[var(--text-secondary)]">{{ field.label }}</label>
          <input
            :id="fieldId + field.key"
            v-model="draft[field.key]"
            :disabled="saving"
            class="h-6 rounded border border-[var(--border)] bg-[#171e25] px-2 text-[11px]"
          />
        </template>
      </div>
      <div class="flex justify-end gap-2 pt-2">
        <AppButton size="compact" :enabled="!saving" @click="draft = null">{{ app.t("app.close") }}</AppButton>
        <AppButton size="compact" :enabled="graph.connected && !!valid && !saving" @click="save()">{{ app.t("patchbay.save_rule") }}</AppButton>
      </div>
    </div>
    <div v-if="!rules.length" class="m-2 rounded bg-[var(--surface-sunken)] p-3 text-[11px] text-[var(--text-muted)]">{{ app.t("patchbay.no_connections") }}</div>
    <div v-for="rule in rules" :key="rule.index" class="m-2 rounded border border-[var(--border-muted)] bg-[var(--node)] p-2">
      <div class="flex items-center justify-between gap-3">
        <div class="min-w-0 text-[12px] text-[var(--text)]"><span class="text-[var(--success)]">{{ rule.outputNode }}</span> · {{ rule.outputPort }} → <span class="text-[var(--accent)]">{{ rule.inputNode }}</span> · {{ rule.inputPort }}</div>
        <div class="flex shrink-0 gap-1">
          <AppButton size="compact" :disabled="!graph.connected" :selected="rule.pinned" @click="graph.setPatchbayRulePinned(rule.index, !rule.pinned).catch(app.notifyError)">{{ rule.pinned ? app.t("patchbay.unpin") : app.t("patchbay.pin") }}</AppButton>
          <AppButton size="compact" :enabled="graph.connected && !draft" @click="begin(rule)">{{ app.t("app.edit") }}</AppButton>
          <AppButton size="compact" :enabled="graph.connected && !draft" @click="graph.removePatchbayRule(rule.index).catch(app.notifyError)">{{ app.t("app.delete") }}</AppButton>
        </div>
      </div>
      <div class="mt-1 text-[10px] text-[var(--text-muted)]">{{ app.translateDynamic(`patchbay.rule_status.${rule.statusKey || 'saved'}`) }} · {{ rule.pinned ? app.t('inspector.pinned') : app.t('inspector.unpinned') }}</div>
    </div>
  </section>
</template>
