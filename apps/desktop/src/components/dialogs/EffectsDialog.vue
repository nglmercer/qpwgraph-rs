<script setup lang="ts">
import { computed, ref } from "vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import type { UiEffectInstance, UiEffectParameter, UiVideoFilter } from "@/bridge/types"

const app = useAppStore()
const graph = useGraphStore()
const tab = ref(0)
const selectedDescriptorIndex = ref(0)
const configuring = ref(false)
const setupEnabled = ref(true)

const videoCatalog = computed(() => [
  { id: "passthrough", name: app.t("video.name_passthrough") },
  { id: "grayscale", name: app.t("video.name_grayscale") },
  { id: "hflip", name: app.t("video.name_hflip") },
  { id: "vflip", name: app.t("video.name_vflip") },
  { id: "crop", name: app.t("video.name_crop") },
  { id: "scale", name: app.t("video.name_scale") },
])
const descriptors = computed(() => tab.value === 0 ? graph.snapshot.effectDescriptors : videoCatalog.value)
const instances = computed(() => graph.snapshot.effectInstances)
const videoFilters = computed(() => graph.snapshot.videoFilters)
const selectedDescriptor = computed(() => descriptors.value[selectedDescriptorIndex.value] ?? descriptors.value[0])
const setupParameters = computed<UiEffectParameter[]>(() => tab.value === 0 && selectedDescriptor.value && "parameters" in selectedDescriptor.value ? selectedDescriptor.value.parameters as UiEffectParameter[] : [])

function descriptorFor(instance: UiEffectInstance) {
  return graph.snapshot.effectDescriptors.find((descriptor) => descriptor.id === instance.effectId)
}
function parametersFor(instance: UiEffectInstance) {
  return descriptorFor(instance)?.parameters.map((parameter) => ({
    ...parameter,
    value: instance.parameters[parameter.id] ?? parameter.default,
    boolean: parameter.minimum === 0 && parameter.maximum === 1 && (parameter.id.includes("bypass") || parameter.unit === "bool"),
  })) ?? []
}
function healthColor(health: string) {
  const normalized = health.toLowerCase()
  if (normalized.includes("fail")) return "#ff7b7b"
  if (normalized.includes("overload")) return "#ffc46b"
  if (normalized.includes("bypass")) return "#c6a0f6"
  if (normalized.includes("healthy") || normalized === "live") return "#8bd5ca"
  return "#b9c7d1"
}
function enumKey(value: string) {
  return value.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase()
}
function lifecycleLabel(lifecycle: string) {
  return app.t(`effects.lifecycle.${enumKey(lifecycle)}`)
}
function healthLabel(health: string) {
  return app.t(`effects.health.${enumKey(health)}`)
}
function videoHealth(filter: UiVideoFilter) {
  return app.t(`effects.video_state.${enumKey(filter.state)}`)
}
function videoName(filter: UiVideoFilter) {
  return videoCatalog.value.find((entry) => entry.id === filter.filterId)?.name ?? filter.filterId
}
async function createEffect() {
  if (!selectedDescriptor.value) return
  try {
    if (tab.value === 0) await graph.createEffect(selectedDescriptor.value.id)
    else await graph.createVideoFilter(selectedDescriptor.value.id)
    configuring.value = false
    app.notify(app.t("status.effect_created", { name: selectedDescriptor.value.name }))
  } catch (error) {
    app.notify(error instanceof Error ? error.message : String(error), true)
  }
}
function inspect(instance: UiEffectInstance) {
  app.notify(`${instance.instanceId}: ${instance.lifecycle} · ${instance.health}`)
}
function debug(instanceId?: string) {
  app.effectDiagnosticsId = instanceId ?? null
  app.open("effectDiagnostics")
}
function selectTab(index: number) {
  tab.value = index
  selectedDescriptorIndex.value = 0
  configuring.value = false
}
</script>

<template>
  <div class="absolute inset-0 z-40 flex items-center justify-center bg-[#05070a99]" @pointerdown.self="app.closeDialog()">
    <section class="relative flex h-[min(700px,calc(100%_-_32px))] w-[min(930px,calc(100%_-_32px))] flex-col overflow-hidden rounded-lg border border-[#617080] bg-[#222a33fa] shadow-2xl shadow-black/60" @pointerdown.stop>
      <header class="relative flex h-10 items-center justify-center border-b border-[#42505e] bg-[#29323c]">
        <h2 class="text-[15px] font-semibold text-[#f0f4f7]">{{ app.t("effects.title") }}</h2>
        <button class="absolute right-2 top-1.5 flex h-7 w-7 items-center justify-center rounded hover:bg-[#344252]" @click="app.closeDialog()"><img src="/icons/close.svg" class="h-4 w-4" :alt="app.t('app.close')" /></button>
      </header>
      <div class="flex h-11 shrink-0 items-end gap-2 px-5 pt-1">
        <button class="h-8 w-[104px] rounded border text-[12px]" :class="tab === 0 ? 'border-[#68a8d5] bg-[#2b6187] text-white' : 'border-[#455464] bg-[#27313c] text-[#aebdca]'" @click="selectTab(0)">{{ app.t("filter.audio") }}</button>
        <button class="h-8 w-[104px] rounded border text-[12px]" :class="tab === 1 ? 'border-[#68a8d5] bg-[#2b6187] text-white' : 'border-[#455464] bg-[#27313c] text-[#aebdca]'" :disabled="!graph.snapshot.capabilities.video" @click="selectTab(1)">{{ app.t("filter.video") }}</button>
        <span class="truncate pb-2 pl-2 text-[11px] text-[#aebdca]">{{ app.t("effects.gallery_hint") }}</span>
      </div>

      <div class="min-h-0 flex-1 overflow-y-auto px-9 py-4">
        <div v-if="!configuring && tab === 1" class="space-y-2">
          <div v-if="!videoFilters.length" class="rounded border border-[#3f4c59] bg-[#252e38] p-4 text-[11px] text-[#8798a7]">{{ app.t("effects.no_video_filters") }}</div>
          <article v-for="filter in videoFilters" :key="filter.instanceId" class="relative h-[86px] rounded-md border border-[#40505f] bg-[#29323c] p-3 pr-24">
            <div class="truncate text-[13px] font-semibold text-[#f0f4f7]">{{ videoName(filter) }}</div>
            <div class="mt-0.5 truncate text-[10px] text-[#96a8b6]">{{ filter.summary ?? filter.filterId }} · {{ app.t("effects.node_label", { id: filter.nodeId }) }}</div>
            <div class="mt-1 text-[10px]" :style="{ color: healthColor(filter.state) }">{{ app.t("effects.video_state_label", { state: videoHealth(filter) }) }}</div>
            <div class="absolute right-2 top-2 grid grid-cols-2 gap-1">
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#455464] bg-[#27313c] hover:bg-[#344252]" :title="app.t('effects.debug')" @click="debug()"><img src="/icons/diagnostics.svg" class="h-4 w-4" alt="" /></button>
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#455464] hover:bg-[#344252]" :class="filter.enabled ? 'bg-[#2b6187]' : 'bg-[#27313c]'" :title="filter.enabled ? app.t('effects.disable') : app.t('effects.enable')" @click="graph.setVideoFilterEnabled(filter.instanceId, !filter.enabled)"><img src="/icons/activate.svg" class="h-4 w-4" alt="" /></button>
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#455464] bg-[#27313c] hover:bg-[#344252]" :title="app.t('effects.setup')" @click="app.notify(`${filter.instanceId}: ${filter.summary ?? filter.state}`)"><img src="/icons/settings.svg" class="h-4 w-4" alt="" /></button>
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#6b3f45] bg-[#39272b] hover:bg-[#4a3035]" :title="app.t('effects.remove')" @click="graph.removeVideoFilter(filter.instanceId)"><img src="/icons/delete.svg" class="h-4 w-4" alt="" /></button>
            </div>
          </article>
        </div>
        <div v-else-if="!configuring" class="space-y-2">
          <div v-if="!instances.length" class="rounded border border-[#3f4c59] bg-[#252e38] p-4 text-[11px] text-[#8798a7]">{{ app.t("effects.no_active_effects") }}</div>
          <article v-for="effect in instances" :key="effect.instanceId" class="relative rounded-md border border-[#40505f] bg-[#29323c] p-3 pr-24">
            <div class="truncate text-[13px] font-semibold text-[#f0f4f7]">{{ descriptorFor(effect)?.name ?? effect.effectId }}</div>
            <div class="mt-0.5 truncate text-[10px] text-[#96a8b6]">{{ descriptorFor(effect)?.vendor ?? 'qpwgraph-rs' }} · {{ app.t("effects.node_label", { id: effect.nodeId }) }}</div>
            <div class="mt-1 text-[10px]" :style="{ color: healthColor(effect.health) }">{{ app.t("effects.state_label", { health: healthLabel(effect.health), lifecycle: lifecycleLabel(effect.lifecycle) }) }}</div>
            <div v-if="effect.error" class="mt-1 truncate text-[10px] text-[#ff9a9a]">{{ effect.error }}</div>
            <div class="mt-2 space-y-1.5">
              <div v-for="parameter in parametersFor(effect)" :key="parameter.id" class="flex h-7 items-center gap-3">
                <span class="w-32 truncate text-[10px] text-[#aebdca]">{{ parameter.name }}<template v-if="parameter.unit"> ({{ parameter.unit }})</template></span>
                <input type="range" class="min-w-20 flex-1 accent-[#62a8ff]" :min="parameter.minimum" :max="parameter.maximum" :step="(parameter.maximum - parameter.minimum) / 200" :value="parameter.value" @input="graph.setEffectParameter(effect.instanceId, parameter.id, Number(($event.target as HTMLInputElement).value))" />
                <span class="w-16 text-right text-[10px] text-[#e7edf2]">{{ parameter.value.toFixed(1) }}</span>
              </div>
            </div>
            <div class="absolute right-2 top-2 grid grid-cols-2 gap-1">
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#455464] bg-[#27313c] hover:bg-[#344252]" :title="app.t('effects.debug')" @click="debug(effect.instanceId)"><img src="/icons/diagnostics.svg" class="h-4 w-4" alt="" /></button>
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#455464] hover:bg-[#344252]" :class="effect.enabled ? 'bg-[#2b6187]' : 'bg-[#27313c]'" :title="effect.enabled ? app.t('effects.disable') : app.t('effects.enable')" @click="graph.setEffectEnabled(effect.instanceId, !effect.enabled)"><img src="/icons/activate.svg" class="h-4 w-4" alt="" /></button>
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#455464] bg-[#27313c] hover:bg-[#344252]" :title="app.t('effects.setup')" @click="inspect(effect)"><img src="/icons/settings.svg" class="h-4 w-4" alt="" /></button>
              <button class="flex h-8 w-8 items-center justify-center rounded border border-[#6b3f45] bg-[#39272b] hover:bg-[#4a3035]" :title="app.t('effects.remove')" @click="graph.removeEffect(effect.instanceId)"><img src="/icons/delete.svg" class="h-4 w-4" alt="" /></button>
            </div>
          </article>
        </div>
        <div v-else class="rounded-md border border-[#40505f] bg-[#29323c] p-3">
          <h3 class="text-[14px] font-semibold text-[#f0f4f7]">{{ app.t("effects.initial_settings") }}</h3>
          <p class="mt-1 text-[10px] text-[#aebdca]">{{ tab === 0 ? app.t("effects.initial_settings_backend_defaults") : app.t("effects.video_geometry_defaults") }}</p>
          <label class="mt-3 flex items-center gap-2 text-[12px] text-[#e8eef3]"><input v-model="setupEnabled" type="checkbox" class="accent-[#62a8ff]" /> {{ app.t("effects.enabled") }}</label>
          <div v-if="tab === 0" v-for="parameter in setupParameters" :key="parameter.id" class="mt-3 flex h-9 items-center gap-3">
            <span class="w-40 truncate text-[10px] text-[#aebdca]">{{ parameter.name }}<template v-if="parameter.unit"> ({{ parameter.unit }})</template></span>
            <input type="range" class="min-w-20 flex-1 accent-[#62a8ff]" :min="parameter.minimum" :max="parameter.maximum" :value="parameter.default" disabled />
            <span class="w-16 text-right text-[10px] text-[#e7edf2]">{{ parameter.default.toFixed(1) }}</span>
          </div>
        </div>
      </div>

      <footer class="flex h-12 shrink-0 items-center gap-2 border-t border-[#42505e] bg-[#202833] px-5">
        <select v-model="selectedDescriptorIndex" class="h-8 w-56 rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3] outline-none">
          <option v-for="(descriptor, index) in descriptors" :key="descriptor.id" :value="index">{{ descriptor.name }}</option>
        </select>
        <AppButton selected :enabled="graph.connected && descriptors.length > 0 && (tab === 0 ? graph.snapshot.capabilities.effects : graph.snapshot.capabilities.video)" @click="configuring ? createEffect() : (configuring = true)">{{ configuring ? app.t("effects.create_node") : app.t("effects.add") }}</AppButton>
        <AppButton v-if="configuring" @click="configuring = false">{{ app.t("effects.back") }}</AppButton>
        <span class="truncate text-[10px] text-[#8798a7]">{{ tab === 0 ? app.t("effects.audio_summary", { types: descriptors.length, active: instances.length }) : app.t("effects.video_summary", { types: descriptors.length, active: videoFilters.length }) }}</span>
      </footer>
    </section>
  </div>
</template>
