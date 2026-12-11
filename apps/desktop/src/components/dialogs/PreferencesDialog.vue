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
  if (editingRule.value < 0) await graph.addPatchbayRule(ruleOutputNode.value, ruleOutputPort.value, ruleInputNode.value, ruleInputPort.value)
  else await graph.setPatchbayRule(editingRule.value, ruleOutputNode.value, ruleOutputPort.value, ruleInputNode.value, ruleInputPort.value)
  editingRule.value = -2
}
async function saveProfile() {
  try {
    await graph.savePatchbayProfile(app.profileName)
    app.notify("Patchbay profile saved")
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function loadProfile(event: Event) {
  const name = (event.target as HTMLSelectElement).value
  app.profileName = name
  try {
    await graph.loadPatchbayProfile(name)
    app.notify(`Patchbay profile ${name} loaded`)
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function chooseRecordingDirectory() {
  const path = await chooseOpenPath({
    title: "Choose recording directory",
    defaultPath: app.recordingDirectory || undefined,
    properties: ["openDirectory", "createDirectory"],
  }, "Recording directory", app.recordingDirectory)
  if (path) app.recordingDirectory = path
}
async function choosePatchbayDirectory() {
  const currentDirectory = graph.snapshot.patchbayPath?.split(/[\\/]/).slice(0, -1).join("/") || ""
  const path = await chooseOpenPath({
    title: "Choose patchbay directory",
    defaultPath: currentDirectory || undefined,
    properties: ["openDirectory", "createDirectory"],
  }, "Patchbay directory", currentDirectory)
  if (!path) return
  try {
    await graph.setPatchbayDirectory(path)
    app.notify("Patchbay directory updated")
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function savePatchbayAs() {
  const currentPath = graph.snapshot.patchbayPath || "default.qpwgraph"
  const path = await chooseSavePath({
    title: "Save patchbay",
    defaultPath: currentPath,
    filters: [{ name: "QPWGraph patchbay", extensions: ["qpwgraph", "json", "xml"] }],
  }, "Save patchbay as", currentPath)
  if (!path) return
  try {
    await graph.patchbayAction("savePatchbay", undefined, path)
    app.notify("Patchbay saved")
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
async function loadPatchbayPath(path: string) {
  try {
    await graph.patchbayAction("loadPatchbay", undefined, path)
    app.notify("Patchbay loaded")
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
    title: "Load patchbay",
    defaultPath: currentPath,
    properties: ["openFile"],
    filters: [{ name: "QPWGraph patchbay", extensions: ["qpwgraph", "json", "xml"] }],
  }, "Load patchbay from", currentPath)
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
    <section class="relative flex h-[min(700px,calc(100%-32px))] w-[min(930px,calc(100%-32px))] flex-col overflow-hidden rounded-lg border border-[#607080] bg-[#202833fa] shadow-2xl shadow-black/60" @pointerdown.stop>
      <header class="relative flex h-12 shrink-0 items-center justify-center border-b border-[#3d4a56]">
        <h2 class="text-[20px] font-semibold text-[#eef3f7]">Preferences</h2>
        <button class="absolute right-3 top-2 flex h-8 w-8 items-center justify-center rounded hover:bg-[#344252]" @click="app.closeDialog()"><img src="/icons/close.svg" class="h-4 w-4" alt="Close" /></button>
      </header>
      <div class="flex h-11 shrink-0 items-end gap-2 border-b border-[#3d4a56] px-3">
        <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.preferencesTab === 0 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.preferencesTab = 0">⚙ Interface</button>
        <button class="h-8 rounded-t border border-b-0 px-4 text-[12px]" :class="app.preferencesTab === 1 ? 'border-[#617080] bg-[#29323c] text-[#f0f4f7]' : 'border-transparent text-[#8798a7]'" @click="app.preferencesTab = 1">⇄ Patchbay</button>
      </div>
      <div class="min-h-0 flex-1 overflow-y-auto p-3">
        <div v-if="app.preferencesTab === 0" class="space-y-3">
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">Configuration</h3>
            <SelectRow v-model="app.languageIndex" label="Language" description="Interface translation. Runtime retranslation is pending in the Vue migration." :options="['English', 'Español', 'Français']" @update="app.languageIndex = $event" />
            <div class="mt-2 flex items-center justify-between rounded bg-[#1d242c] p-2">
              <div class="min-w-0 text-[10px] text-[#8798a7]">Configuration is stored by the Rust service. Node positions, visual overrides and these preferences are saved together.</div>
              <AppButton compact @click="app.action('save-config')">Save configuration</AppButton>
            </div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">Interface</h3>
            <ToggleRow v-model="app.showCommonActions" label="Show toolbar actions" description="Display graph, patchbay, recorder and media actions in the navigation rail." @update="app.showCommonActions = $event" />
            <ToggleRow v-model="app.showStatusbar" label="Show status bar" description="Display backend status and graph counters at the bottom." @update="app.showStatusbar = $event" />
            <ToggleRow v-model="app.showPatchbayToolbar" label="Show patchbay toolbar" description="Display save/load/snapshot/activate patchbay actions." @update="app.showPatchbayToolbar = $event" />
            <ToggleRow v-model="app.repelOverlaps" label="Repel overlapping nodes" description="Preserve separation when nodes are moved or arranged." @update="app.repelOverlaps = $event" />
            <ToggleRow v-model="app.connectThrough" label="Connect through nodes" description="Allow easy-mode whole-node connection gestures." @update="app.connectThrough = $event" />
            <ToggleRow v-model="app.thumbnailView" label="Thumbnail view" description="Collapse all node cards into compact thumbnails." @update="app.thumbnailView = $event" />
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">Audio metering</h3>
            <SelectRow v-model="app.meterPolicyIndex" label="Audio metering policy" description="Choose when helper streams may attach to audio nodes." :options="['Off', 'On demand', 'Always']" @update="app.meterPolicyIndex = $event" />
            <div class="m-2 rounded border border-[#3f4c59] bg-[#1d242c] p-2 text-[10px] text-[#93a4b1]">{{ app.meterPolicyIndex === 0 ? 'Meters are disabled.' : app.meterPolicyIndex === 1 ? 'Meters attach only for visible nodes.' : 'Meters attach to every measurable node.' }}</div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">Recorder</h3>
            <SelectRow v-model="app.recordingSaveModeIndex" label="Save mode" description="Ask on stop or automatically save finished recordings." :options="['Ask on stop', 'Auto save']" @update="app.recordingSaveModeIndex = $event" />
            <div class="m-2 flex items-center justify-between rounded bg-[#1d242c] p-2">
              <span class="text-[10px] text-[#8798a7]">{{ app.recordingDirectory || 'Default recordings folder' }}</span>
              <AppButton compact @click="chooseRecordingDirectory()">Choose folder</AppButton>
            </div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <div class="flex items-center justify-between px-2 py-1">
              <h3 class="text-[13px] font-semibold text-[#eef3f7]">Typography</h3>
              <AppButton compact @click="app.uiTextScale = 1.1; app.panelTextScale = 1.2; app.nodeTextScale = 1.15">Recommended</AppButton>
            </div>
            <label v-for="row in [
              ['UI text scale', 'uiTextScale', app.uiTextScale],
              ['Panel text scale', 'panelTextScale', app.panelTextScale],
              ['Node text scale', 'nodeTextScale', app.nodeTextScale],
            ]" :key="row[0]" class="block rounded px-2 py-2 hover:bg-[#29323c]">
              <span class="flex justify-between text-[12px] text-[#e8eef3]"><span>{{ row[0] }}</span><span class="text-[#8798a7]">{{ Number(row[2]).toFixed(2) }}×</span></span>
              <input type="range" min="0.8" max="1.6" step="0.05" :value="row[2]" class="mt-2 w-full accent-[#62a8ff]" @input="scaleInput($event, row[1] as 'uiTextScale' | 'panelTextScale' | 'nodeTextScale')" />
            </label>
          </section>
        </div>
        <div v-else class="space-y-3">
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">Patchbay options</h3>
            <ToggleRow v-model="app.patchbayExclusive" label="Exclusive" description="Only explicitly pinned patchbay connections are restored." @update="app.patchbayExclusive = $event" />
            <ToggleRow v-model="app.patchbayAutoDisconnect" label="Auto disconnect" description="Disconnect foreign links that conflict with patchbay rules." @update="app.patchbayAutoDisconnect = $event" />
            <ToggleRow v-model="app.patchbayAutoPin" label="Auto pin" description="Pin newly created user connections automatically." @update="app.patchbayAutoPin = $event" />
            <ToggleRow :model-value="graph.snapshot.patchbayActivated" label="Patchbay activated" description="Reconcile the desired patchbay continuously." @update="setPatchbayActivated" />
            <div class="flex justify-end p-2"><AppButton compact @click="app.open('patchbayDiagnostics')">Patchbay diagnostics</AppButton></div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">Patchbay file</h3>
            <div class="flex gap-2 p-2">
              <select class="h-8 min-w-0 flex-1 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]" :value="graph.snapshot.patchbayActiveProfile ?? 'default'" @change="loadProfile">
                <option v-for="profile in graph.snapshot.patchbayProfiles ?? ['default']" :key="profile" :value="profile">{{ profile }}</option>
              </select>
            </div>
            <div class="flex gap-2 p-2">
              <input v-model="app.profileName" class="h-8 min-w-0 flex-1 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]" placeholder="default" />
              <AppButton compact @click="saveProfile()">Save profile</AppButton>
            </div>
            <div class="flex gap-2 p-2">
              <AppButton compact :enabled="graph.connected" @click="choosePatchbayDirectory()">Choose directory</AppButton>
              <AppButton compact :enabled="graph.connected" @click="loadPatchbayFrom()">Load</AppButton>
              <AppButton compact :enabled="graph.connected" @click="savePatchbayAs()">Save</AppButton>
            </div>
            <div v-if="graph.snapshot.patchbayRecentPaths?.length" class="border-t border-[#3d4a58] px-2 py-2">
              <div class="mb-1 text-[10px] text-[#8798a7]">Recent files</div>
              <button v-for="path in graph.snapshot.patchbayRecentPaths" :key="path" class="mr-1 inline-flex h-7 max-w-[31%] items-center rounded border border-[#455464] bg-[#1b222a] px-2 text-[10px] text-[#c8d5de] hover:bg-[#29323c]" :title="path" :disabled="!graph.connected" @click="loadPatchbayPath(path)"><span class="truncate">{{ baseName(path) }}</span></button>
            </div>
          </section>
          <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
            <div class="flex items-center justify-between px-2 py-1">
              <h3 class="text-[13px] font-semibold text-[#eef3f7]">Connections</h3>
              <AppButton compact @click="beginRuleEdit(-1)">Add rule</AppButton>
            </div>
            <div v-if="!rules.length" class="m-2 rounded bg-[#1d242c] p-3 text-[11px] text-[#8798a7]">No patchbay connections yet. Connect two ports on the canvas or use Snapshot to create stable rules in the service.</div>
            <div v-for="rule in rules" :key="rule.index" class="m-2 rounded border border-[#3f4c59] bg-[#242a31] p-2">
              <div class="flex items-center justify-between gap-3">
                <div class="min-w-0 text-[12px] text-[#e8eef3]"><span class="text-[#57c785]">{{ rule.outputNode }}</span> · {{ rule.outputPort }} → <span class="text-[#62a8ff]">{{ rule.inputNode }}</span> · {{ rule.inputPort }}</div>
                <div class="flex shrink-0 gap-1"><AppButton compact :enabled="graph.connected" :selected="rule.pinned" @click="graph.setPatchbayRulePinned(rule.index, !rule.pinned)">Pin</AppButton><AppButton compact :enabled="graph.connected" @click="beginRuleEdit(rule.index)">Edit</AppButton><AppButton compact :enabled="graph.connected" @click="graph.removePatchbayRule(rule.index)">Delete</AppButton></div>
              </div>
              <div class="mt-1 text-[10px] text-[#8798a7]">{{ rule.status }} · {{ rule.pinned ? 'pinned' : 'unpinned' }}</div>
            </div>
            <div v-if="editingRule > -2" class="m-2 rounded border border-[#4d6070] bg-[#1d252e] p-2">
              <div class="pb-2 text-[11px] font-semibold text-[#edf3f7]">{{ editingRule < 0 ? 'Add patchbay rule' : 'Edit patchbay rule' }}</div>
              <div class="grid grid-cols-[92px_1fr] gap-2">
                <label class="self-center text-[9px] text-[#aebdca]">Output node</label><input v-model="ruleOutputNode" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
                <label class="self-center text-[9px] text-[#aebdca]">Output port</label><input v-model="ruleOutputPort" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
                <label class="self-center text-[9px] text-[#aebdca]">Input node</label><input v-model="ruleInputNode" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
                <label class="self-center text-[9px] text-[#aebdca]">Input port</label><input v-model="ruleInputPort" class="h-6 rounded border border-[#455464] bg-[#171e25] px-2 text-[11px]" />
              </div>
              <div class="flex justify-end gap-2 pt-2"><AppButton compact @click="editingRule = -2">Close</AppButton><AppButton compact :enabled="graph.connected" @click="saveRuleEdit()">Save rule</AppButton></div>
            </div>
          </section>
        </div>
      </div>
    </section>
  </div>
</template>
