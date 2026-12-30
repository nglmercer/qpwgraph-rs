<script setup lang="ts">
import { ref } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import TabStrip from "@/components/ui/TabStrip.vue"
import PreferencesInterfaceTab from "./PreferencesInterfaceTab.vue"
import PatchbayRulesEditor from "./PatchbayRulesEditor.vue"
import PatchbayFileSection from "./PatchbayFileSection.vue"
import AppButton from "@/components/ui/AppButton.vue"
import ToggleRow from "@/components/ui/ToggleRow.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const app = useAppStore()
const graph = useGraphStore()
const open = defineModel<boolean>("open", { required: true })
const tab = ref(0)

function setPatchbayActivated(activated: boolean) {
  graph.setPatchbayActivated(activated).catch(app.notifyError)
}
</script>

<template>
  <DialogShell v-model:open="open" :title="app.t('preferences.title')" :close-label="app.t('app.close')" size="xl">
    <TabStrip v-model="tab" :tabs="[app.t('preferences.tab.interface'), app.t('preferences.tab.patchbay')]" />
    <div class="min-h-0 flex-1 overflow-y-auto p-3">
      <PreferencesInterfaceTab v-if="tab === 0" />
      <div :hidden="tab !== 1" class="space-y-3">
        <PatchbayRulesEditor>
          <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("inspector.patchbay_options") }}</h3>
            <ToggleRow v-model="app.patchbayExclusive" :label="app.t('inspector.exclusive')" :description="app.t('help.exclusive')" />
            <ToggleRow v-model="app.patchbayAutoDisconnect" :label="app.t('inspector.auto_disconnect')" :description="app.t('help.auto_disconnect')" />
            <ToggleRow v-model="app.patchbayAutoPin" :label="app.t('inspector.auto_pin')" :description="app.t('help.auto_pin')" />
            <ToggleRow :model-value="graph.snapshot.patchbayActivated" :label="app.t('inspector.patchbay_activated')" :description="app.t('help.patchbay_activated')" @update:model-value="setPatchbayActivated" />
            <div class="flex justify-end p-2"><AppButton size="compact" @click="app.open('patchbayDiagnostics')">{{ app.t("inspector.patchbay_debug") }}</AppButton></div>
          </section>
          <PatchbayFileSection />
        </PatchbayRulesEditor>
      </div>
    </div>
  </DialogShell>
</template>
