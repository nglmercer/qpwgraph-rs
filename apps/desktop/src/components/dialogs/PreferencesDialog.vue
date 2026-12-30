<script setup lang="ts">
import { computed, ref } from "vue"
import AppButton from "@/components/ui/AppButton.vue"
import SelectRow from "@/components/ui/SelectRow.vue"
import ToggleRow from "@/components/ui/ToggleRow.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { chooseOpenPath, chooseSavePath } from "@/bridge/nativeDialog"

const app = useAppStore()
const graph = useGraphStore()
const rules = computed(() => graph.snapshot.patchbayRules)
function ruleStatus(rule: { status: string; statusKey?: string }) {
  return app.t(`patchbay.rule_status.${rule.statusKey || "saved"}`)
}
const editingRule = ref(-2)
const ruleOutputNode = ref("")
const ruleOutputPort = ref("")
const ruleInputNode = ref("")
const ruleInputPort = ref("")
function beginRuleEdit(index: number) {
  editingRule.value = index
  const rule = rules.value[index]
  ruleOutputNode.value = rule?.outputNode ?? ""
  ruleOutputPort.value = rule?.outputPort ?? ""
  ruleInputNode.value = rule?.inputNode ?? ""
  ruleInputPort.value = rule?.inputPort ?? ""
}
async function saveRuleEdit() {
  if (![ruleOutputNode.value, ruleOutputPort.value, ruleInputNode.value, ruleInputPort.value].every(Boolean)) return
  try {
    if (editingRule.value < 0) await graph.addPatchbayRule(ruleOutputNode.value, ruleOutputPort.value, ruleInputNode.value, ruleInputPort.value)
    else await graph.setPatchbayRule(editingRule.value, ruleOutputNode.value, ruleOutputPort.value, ruleInputNode.value, ruleInputPort.value)
    editingRule.value = -2
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    const [key, ...parts] = message.split("|")
    const variables = Object.fromEntries(parts.map((part) => part.split("=", 2)))
    app.notify(key.startsWith("status.") ? app.t(key, variables) : message, true)
  }
}
async function saveProfile() {
  try {
    await graph.savePatchbayProfile(app.profileName)
    app.notify(app.t("status.profile_saved"))
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function loadProfile(event: Event) {
  const name = (event.target as HTMLSelectElement).value
  app.profileName = name
  try {
    await graph.loadPatchbayProfile(name)
    app.notify(app.t("status.patchbay_profile_loaded", { name }))
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function chooseRecordingDirectory() {
  const path = await chooseOpenPath({
    title: app.t("recorder.dialog_choose_directory"),
    defaultPath: app.recordingDirectory || undefined,
    properties: ["openDirectory", "createDirectory"],
  }, app.t("recorder.dialog_recording_directory"), app.recordingDirectory)
  if (path) app.recordingDirectory = path
}
async function choosePatchbayDirectory() {
  const currentDirectory = graph.snapshot.patchbayPath?.split(/[\\/]/).slice(0, -1).join("/") || ""
  const path = await chooseOpenPath({
    title: app.t("patchbay.dialog_choose_directory"),
    defaultPath: currentDirectory || undefined,
    properties: ["openDirectory", "createDirectory"],
  }, app.t("patchbay.choose_directory"), currentDirectory)
  if (!path) return
  try {
    await graph.setPatchbayDirectory(path)
    app.notify(app.t("status.patchbay_directory_changed"))
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function savePatchbayAs() {
  const currentPath = graph.snapshot.patchbayPath || "default.qpwgraph"
  const path = await chooseSavePath({
    title: app.t("patchbay.dialog_save"),
    defaultPath: currentPath,
    filters: [{ name: app.t("patchbay.file_filter"), extensions: ["qpwgraph", "json", "xml"] }],
  }, app.t("patchbay.dialog_save_as"), currentPath)
  if (!path) return
  try {
    await graph.patchbayAction("savePatchbay", undefined, path)
    app.notify(app.t("status.patchbay_saved"))
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function loadPatchbayPath(path: string) {
  try {
    await graph.patchbayAction("loadPatchbay", undefined, path)
    app.notify(app.t("status.patchbay_loaded"))
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
function baseName(path: string) {
  return path.split(/[\\/]/).pop() || path
}
async function loadPatchbayFrom() {
  const currentPath = graph.snapshot.patchbayPath || "default.qpwgraph"
  const path = await chooseOpenPath({
    title: app.t("patchbay.dialog_load"),
    defaultPath: currentPath,
    properties: ["openFile"],
    filters: [{ name: app.t("patchbay.file_filter"), extensions: ["qpwgraph", "json", "xml"] }],
  }, app.t("patchbay.dialog_load_from"), currentPath)
  if (!path) return
  await loadPatchbayPath(path)
}

function setPatchbayActivated(activated: boolean) {
  app.patchbayActivated = activated
  void graph.setPatchbayActivated(activated)
}
function scaleInput(event: Event, key: "uiTextScale" | "panelTextScale" | "nodeTextScale") {
  app[key] = Number((event.target as HTMLInputElement).value)
}
</script>

<template>
  <div class="absolute inset-0 z-40 flex items-center justify-center bg-[#05070a99]" @pointerdown.self="app.closeDialog()">
    <section class="relative flex h-[min(700px,calc(100%_-_32px))] w-[min(930px,calc(100%_-_32px))] flex-col overflow-hidden rounded-lg border border-[#607080] bg-[#202833fa] shadow-2xl shadow-black/60" @pointerdown.stop>
      <header class="relative flex h-12 shrink-0 items-center justify-center border-b border-[#3d4a56]">
        <h2 class="text-[20px] font-semibold text-[#eef3f7]">{{ app.t("preferences.title") }}</h2>
        <button class="absolute right-3 top-2 flex h-8 w-8 items-center justify-center rounded hover:bg-[#344252]" @click="app.closeDialog()"><img src="/icons/close.svg" class="h-4 w-4" :alt="app.t('app.close')" /></button>
      </header>
      <div class="flex h-11 shrink-0 items-end gap-2 border-b border-[#3d4a56] px-3">
        <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.preferencesTab === 0 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.preferencesTab = 0">⚙ {{ app.t("preferences.tab.interface") }}</button>
        <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.preferencesTab === 1 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.preferencesTab = 1">⇄ {{ app.t("preferences.tab.patchbay") }}</button>
      </div>
      <div class="min-h-0 flex-1 overflow-y-auto p-3">
        <div v-if="app.preferencesTab === 0" class="space-y-3">
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">{{ app.t("inspector.configuration") }}</h3>
            <SelectRow v-model="app.languageIndex" :label="app.t('language.label')" :description="app.t('help.language')" :options="[app.t('language.english'), app.t('language.spanish'), app.t('language.french')]" @update="app.languageIndex = $event" />
            <div class="mt-2 flex items-center justify-between rounded bg-[#1d242c] p-2">
              <div class="min-w-0 text-[10px] text-[#8798a7]">{{ app.t("help.configuration") }}</div>
              <AppButton compact @click="app.action('save-config')">{{ app.t("inspector.save_configuration") }}</AppButton>
            </div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">{{ app.t("inspector.interface") }}</h3>
            <ToggleRow v-model="app.showCommonActions" :label="app.t('inspector.toolbar_visible')" :description="app.t('help.toolbar_visible')" @update="app.showCommonActions = $event" />
            <ToggleRow v-model="app.showStatusbar" :label="app.t('inspector.statusbar_visible')" :description="app.t('help.statusbar_visible')" @update="app.showStatusbar = $event" />
            <ToggleRow v-model="app.showPatchbayToolbar" :label="app.t('inspector.patchbay_toolbar_visible')" :description="app.t('help.patchbay_toolbar_visible')" @update="app.showPatchbayToolbar = $event" />
            <ToggleRow v-model="app.repelOverlaps" :label="app.t('inspector.repel_overlaps')" :description="app.t('help.repel_overlaps')" @update="app.repelOverlaps = $event" />
            <ToggleRow v-model="app.connectThrough" :label="app.t('inspector.connect_through')" :description="app.t('help.connect_through')" @update="app.connectThrough = $event" />
            <ToggleRow v-model="app.thumbnailView" :label="app.t('inspector.thumbnail_view')" :description="app.t('help.thumbnail_view')" @update="app.thumbnailView = $event" />
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">{{ app.t("inspector.audio_metering") }}</h3>
            <SelectRow v-model="app.meterPolicyIndex" :label="app.t('inspector.audio_metering_policy')" :description="app.t('help.audio_metering_policy')" :options="[app.t('meters.off'), app.t('meters.on_demand'), app.t('meters.always')]" @update="app.meterPolicyIndex = $event" />
            <div class="m-2 rounded border border-[#3f4c59] bg-[#1d242c] p-2 text-[10px] text-[#93a4b1]">{{ app.meterPolicyIndex === 0 ? app.t("meters.off_hint") : app.meterPolicyIndex === 1 ? app.t("meters.on_demand_hint") : app.t("meters.always_hint") }}</div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">{{ app.t("recorder.settings") }}</h3>
            <SelectRow v-model="app.recordingSaveModeIndex" :label="app.t('recorder.save_mode')" :description="app.t('recorder.save_mode_help')" :options="[app.t('recorder.ask_on_stop'), app.t('recorder.auto_save')]" @update="app.recordingSaveModeIndex = $event" />
            <div class="m-2 flex items-center justify-between rounded bg-[#1d242c] p-2">
              <span class="text-[10px] text-[#8798a7]">{{ app.recordingDirectory || app.t("recorder.default_folder") }}</span>
              <AppButton compact @click="chooseRecordingDirectory()">{{ app.t("recorder.choose_folder") }}</AppButton>
            </div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <div class="flex items-center justify-between px-2 py-1">
              <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("inspector.typography") }}</h3>
              <AppButton compact @click="app.uiTextScale = 1.1; app.panelTextScale = 1.2; app.nodeTextScale = 1.15">{{ app.t("inspector.typography_recommended") }}</AppButton>
            </div>
            <label v-for="row in [
              [app.t('inspector.ui_text_scale'), 'uiTextScale', app.uiTextScale],
              [app.t('inspector.panel_text_scale'), 'panelTextScale', app.panelTextScale],
              [app.t('inspector.node_text_scale'), 'nodeTextScale', app.nodeTextScale],
            ]" :key="row[0]" class="block rounded px-2 py-2 hover:bg-[#29323c]">
              <span class="flex justify-between text-[12px] text-[#e8eef3]"><span>{{ row[0] }}</span><span class="text-[#8798a7]">{{ Number(row[2]).toFixed(2) }}×</span></span>
              <input type="range" min="0.8" max="1.6" step="0.05" :value="row[2]" class="mt-2 w-full accent-[#62a8ff]" @input="scaleInput($event, row[1] as 'uiTextScale' | 'panelTextScale' | 'nodeTextScale')" />
            </label>
          </section>
        </div>
        <div v-else class="space-y-3">
          <section v-if="editingRule === -2" class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">{{ app.t("inspector.patchbay_options") }}</h3>
            <ToggleRow v-model="app.patchbayExclusive" :label="app.t('inspector.exclusive')" :description="app.t('help.exclusive')" @update="app.patchbayExclusive = $event" />
            <ToggleRow v-model="app.patchbayAutoDisconnect" :label="app.t('inspector.auto_disconnect')" :description="app.t('help.auto_disconnect')" @update="app.patchbayAutoDisconnect = $event" />
            <ToggleRow v-model="app.patchbayAutoPin" :label="app.t('inspector.auto_pin')" :description="app.t('help.auto_pin')" @update="app.patchbayAutoPin = $event" />
            <ToggleRow :model-value="graph.snapshot.patchbayActivated" :label="app.t('inspector.patchbay_activated')" :description="app.t('help.patchbay_activated')" @update="setPatchbayActivated" />
            <div class="flex justify-end p-2"><AppButton compact @click="app.open('patchbayDiagnostics')">{{ app.t("inspector.patchbay_debug") }}</AppButton></div>
          </section>
          <section v-if="editingRule === -2" class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">{{ app.t("patchbay.file_options") }}</h3>
            <div class="flex gap-2 p-2">
              <select class="h-8 min-w-0 flex-1 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]" :value="graph.snapshot.patchbayActiveProfile ?? 'default'" @change="loadProfile">
                <option v-for="profile in graph.snapshot.patchbayProfiles ?? ['default']" :key="profile" :value="profile">{{ profile }}</option>
              </select>
            </div>
            <div class="flex gap-2 p-2">
              <input v-model="app.profileName" class="h-8 min-w-0 flex-1 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]" :placeholder="app.t('patchbay.default_profile')" />
              <AppButton compact @click="saveProfile()">{{ app.t("patchbay.save_profile") }}</AppButton>
            </div>
            <div class="flex gap-2 p-2">
              <AppButton compact :enabled="graph.connected" @click="choosePatchbayDirectory()">{{ app.t("patchbay.choose_directory") }}</AppButton>
              <AppButton compact :enabled="graph.connected" @click="loadPatchbayFrom()">{{ app.t("app.load") }}</AppButton>
              <AppButton compact :enabled="graph.connected" @click="savePatchbayAs()">{{ app.t("app.save") }}</AppButton>
            </div>
            <div v-if="graph.snapshot.patchbayRecentPaths?.length" class="border-t border-[#3d4a58] px-2 py-2">
              <div class="mb-1 text-[10px] text-[#8798a7]">{{ app.t("patchbay.recent_files") }}</div>
              <button v-for="path in graph.snapshot.patchbayRecentPaths" :key="path" class="mr-1 inline-flex h-7 max-w-[31%] items-center rounded border border-[#455464] bg-[#1b222a] px-2 text-[10px] text-[#c8d5de] hover:bg-[#29323c]" :title="path" :disabled="!graph.connected" @click="loadPatchbayPath(path)"><span class="truncate">{{ baseName(path) }}</span></button>
            </div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <div class="flex items-center justify-between px-2 py-1">
              <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("patchbay.connections") }}</h3>
              <AppButton compact @click="beginRuleEdit(-1)">{{ app.t("patchbay.add_rule") }}</AppButton>
            </div>
            <div v-if="editingRule > -2" class="m-2 rounded border border-[#4d6070] bg-[#1d252e] p-2">
              <div class="pb-2 text-[11px] font-semibold text-[#edf3f7]">{{ editingRule < 0 ? app.t('patchbay.new_rule') : app.t('patchbay.edit_rule') }}</div>
              <div class="grid grid-cols-[92px_1fr] gap-2">
                <label class="self-center text-[9px] text-[#aebdca]">{{ app.t("patchbay.output_node") }}</label><input v-model="ruleOutputNode" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
                <label class="self-center text-[9px] text-[#aebdca]">{{ app.t("patchbay.output_port") }}</label><input v-model="ruleOutputPort" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
                <label class="self-center text-[9px] text-[#aebdca]">{{ app.t("patchbay.input_node") }}</label><input v-model="ruleInputNode" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
                <label class="self-center text-[9px] text-[#aebdca]">{{ app.t("patchbay.input_port") }}</label><input v-model="ruleInputPort" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
              </div>
              <div class="flex justify-end gap-2 pt-2"><AppButton compact @click="editingRule = -2">{{ app.t("app.close") }}</AppButton><AppButton compact :enabled="graph.connected" @click="saveRuleEdit()">{{ app.t("patchbay.save_rule") }}</AppButton></div>
            </div>
            <div v-if="!rules.length" class="m-2 rounded bg-[#1d242c] p-3 text-[11px] text-[#8798a7]">{{ app.t("patchbay.no_connections") }}</div>
            <div v-for="rule in rules" :key="rule.index" class="m-2 rounded border border-[#3f4c59] bg-[#242a31] p-2">
              <div class="flex items-center justify-between gap-3">
                <div class="min-w-0 text-[12px] text-[#e8eef3]"><span class="text-[#57c785]">{{ rule.outputNode }}</span> · {{ rule.outputPort }} → <span class="text-[#62a8ff]">{{ rule.inputNode }}</span> · {{ rule.inputPort }}</div>
                <div class="flex shrink-0 gap-1"><AppButton compact :enabled="graph.connected" :selected="rule.pinned" @click="graph.setPatchbayRulePinned(rule.index, !rule.pinned)">{{ rule.pinned ? app.t("patchbay.unpin") : app.t("patchbay.pin") }}</AppButton><AppButton compact :enabled="graph.connected" @click="beginRuleEdit(rule.index)">{{ app.t("app.edit") }}</AppButton><AppButton compact :enabled="graph.connected" @click="graph.removePatchbayRule(rule.index)">{{ app.t("app.delete") }}</AppButton></div>
              </div>
              <div class="mt-1 text-[10px] text-[#8798a7]">{{ ruleStatus(rule) }} · {{ rule.pinned ? app.t('inspector.pinned') : app.t('inspector.unpinned') }}</div>
            </div>
          </section>
        </div>
      </div>
    </section>
  </div>
</template>
