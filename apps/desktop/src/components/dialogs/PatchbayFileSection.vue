<script setup lang="ts">
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import { useNativePathPickers } from "@/composables/useNativePathPickers"

const app = useAppStore()
const graph = useGraphStore()
const { choosePatchbayDirectory, savePatchbayAs, loadPatchbayPath, loadPatchbayFrom } = useNativePathPickers()

async function saveProfile() {
  try {
    await graph.savePatchbayProfile(app.profileName)
    app.notify(app.t("status.profile_saved"))
  } catch (error) {
    app.notifyError(error)
  }
}
async function loadProfile(event: Event) {
  const name = (event.target as HTMLSelectElement).value
  try {
    await graph.loadPatchbayProfile(name)
    app.profileName = name
    app.notify(app.t("status.patchbay_profile_loaded", { name }))
  } catch (error) {
    app.notifyError(error)
  }
}
function baseName(path: string) {
  return path.split(/[\\/]/).pop() || path
}
</script>

<template>
  <section class="rounded border border-[#42505e] bg-[#252e38] p-2">
    <h3 class="px-2 py-1 text-[13px] font-semibold text-[#eef3f7]">{{ app.t("patchbay.file_options") }}</h3>
    <div class="flex gap-2 p-2">
      <select :aria-label="app.t('patchbay.default_profile')" :disabled="!graph.connected" class="h-8 min-w-0 flex-1 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]" :value="graph.snapshot.patchbayActiveProfile ?? 'default'" @change="loadProfile">
        <option v-for="profile in graph.snapshot.patchbayProfiles ?? ['default']" :key="profile" :value="profile">{{ profile }}</option>
      </select>
    </div>
    <div class="flex gap-2 p-2">
      <input v-model="app.profileName" class="h-8 min-w-0 flex-1 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]" :placeholder="app.t('patchbay.default_profile')" />
      <AppButton compact :enabled="graph.connected" @click="saveProfile()">{{ app.t("patchbay.save_profile") }}</AppButton>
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
</template>
