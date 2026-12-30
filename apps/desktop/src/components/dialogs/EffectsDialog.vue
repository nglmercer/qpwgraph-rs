<script setup lang="ts">
import { computed, ref } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import TabStrip from "@/components/ui/TabStrip.vue"
import { toSnakeCase } from "@/i18n/catalogs"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"
import type { UiEffectInstance, UiEffectParameter, UiVideoFilter } from "@/bridge/types"

const open = defineModel<boolean>("open", { required: true })
const app = useAppStore()
const graph = useGraphStore()
const tab = ref(0)
const selectedDescriptorIndex = ref(0)
const configuring = ref(false)
const creating = ref(false)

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
function lifecycleLabel(lifecycle: string) {
  return app.translateDynamic(`effects.lifecycle.${toSnakeCase(lifecycle)}`)
}
function healthLabel(health: string) {
  return app.translateDynamic(`effects.health.${toSnakeCase(health)}`)
}
function videoHealth(filter: UiVideoFilter) {
  return app.translateDynamic(`effects.video_state.${toSnakeCase(filter.state)}`)
}
function videoName(filter: UiVideoFilter) {
  return videoCatalog.value.find((entry) => entry.id === filter.filterId)?.name ?? filter.filterId
}
async function createEffect() {
  const descriptor = selectedDescriptor.value
  if (!descriptor || creating.value) return
  creating.value = true
  try {
    if (tab.value === 0) await graph.createEffect(descriptor.id)
    else await graph.createVideoFilter(descriptor.id)
    configuring.value = false
    app.notify(app.t("status.effect_created", { name: descriptor.name }))
  } catch (error) {
    app.notifyError(error)
  } finally {
    creating.value = false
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
  <DialogShell v-model:open="open" :title="app.t('effects.title')" :close-label="app.t('app.close')" size="xl">
    <TabStrip
      :model-value="tab"
      :tabs="[app.t('filter.audio'), app.t('filter.video')]"
      :disabled="[creating, creating || !graph.snapshot.capabilities.video]"
      @update:model-value="selectTab"
    />
    <span class="truncate px-4 pt-2 text-[11px] text-[var(--text-secondary)]">{{ app.t("effects.gallery_hint") }}</span>
    <div class="min-h-0 flex-1 overflow-y-auto px-9 py-4">
      <div v-if="!configuring && tab === 1" class="space-y-2">
        <div v-if="!videoFilters.length" class="rounded border border-[var(--border-muted)] bg-[var(--surface)] p-4 text-[11px] text-[var(--text-muted)]">{{ app.t("effects.no_video_filters") }}</div>
        <article v-for="filter in videoFilters" :key="filter.instanceId" class="relative h-[86px] rounded-md border border-[#40505f] bg-[var(--surface-raised)] p-3 pr-24">
          <div class="truncate text-[13px] font-semibold text-[var(--text-title)]">{{ videoName(filter) }}</div>
          <div class="mt-0.5 truncate text-[10px] text-[#96a8b6]">{{ filter.summary ?? filter.filterId }} · {{ app.t("effects.node_label", { id: filter.nodeId }) }}</div>
          <div class="mt-1 text-[10px]" :style="{ color: healthColor(filter.state) }">{{ app.t("effects.video_state_label", { state: videoHealth(filter) }) }}</div>
          <div class="absolute right-2 top-2 grid grid-cols-2 gap-1">
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--border)] bg-[var(--button)] hover:bg-[var(--hover)]" :title="app.t('effects.debug')" @click="debug()"><img src="/icons/diagnostics.svg" class="h-4 w-4" alt="" /></button>
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--border)] hover:bg-[var(--hover)]" :class="filter.enabled ? 'bg-[var(--primary)]' : 'bg-[var(--button)]'" :title="filter.enabled ? app.t('effects.disable') : app.t('effects.enable')" @click="graph.setVideoFilterEnabled(filter.instanceId, !filter.enabled).catch(app.notifyError)"><img src="/icons/activate.svg" class="h-4 w-4" alt="" /></button>
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--border)] bg-[var(--button)] hover:bg-[var(--hover)]" :title="app.t('effects.setup')" @click="app.notify(`${filter.instanceId}: ${filter.summary ?? filter.state}`)"><img src="/icons/settings.svg" class="h-4 w-4" alt="" /></button>
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--danger-border)] bg-[var(--danger)] hover:bg-[var(--danger-hover)]" :title="app.t('effects.remove')" @click="graph.removeVideoFilter(filter.instanceId).catch(app.notifyError)"><img src="/icons/delete.svg" class="h-4 w-4" alt="" /></button>
          </div>
        </article>
      </div>
      <div v-else-if="!configuring" class="space-y-2">
        <div v-if="!instances.length" class="rounded border border-[var(--border-muted)] bg-[var(--surface)] p-4 text-[11px] text-[var(--text-muted)]">{{ app.t("effects.no_active_effects") }}</div>
        <article v-for="effect in instances" :key="effect.instanceId" class="relative rounded-md border border-[#40505f] bg-[var(--surface-raised)] p-3 pr-24">
          <div class="truncate text-[13px] font-semibold text-[var(--text-title)]">{{ descriptorFor(effect)?.name ?? effect.effectId }}</div>
          <div class="mt-0.5 truncate text-[10px] text-[#96a8b6]">{{ descriptorFor(effect)?.vendor ?? 'qpwgraph-rs' }} · {{ app.t("effects.node_label", { id: effect.nodeId }) }}</div>
          <div class="mt-1 text-[10px]" :style="{ color: healthColor(effect.health) }">{{ app.t("effects.state_label", { health: healthLabel(effect.health), lifecycle: lifecycleLabel(effect.lifecycle) }) }}</div>
          <div v-if="effect.error" class="mt-1 truncate text-[10px] text-[#ff9a9a]">{{ effect.error }}</div>
          <div class="mt-2 space-y-1.5">
            <div v-for="parameter in parametersFor(effect)" :key="parameter.id" class="flex h-7 items-center gap-3">
              <span class="w-32 truncate text-[10px] text-[var(--text-secondary)]">{{ parameter.name }}<template v-if="parameter.unit"> ({{ parameter.unit }})</template></span>
              <input type="range" class="min-w-20 flex-1 accent-[var(--accent)]" :min="parameter.minimum" :max="parameter.maximum" :step="(parameter.maximum - parameter.minimum) / 200" :value="parameter.value" @input="graph.setEffectParameter(effect.instanceId, parameter.id, Number(($event.target as HTMLInputElement).value)).catch(app.notifyError)" />
              <span class="w-16 text-right text-[10px] text-[var(--text-button)]">{{ app.numberFormat(parameter.value, 1) }}</span>
            </div>
          </div>
          <div class="absolute right-2 top-2 grid grid-cols-2 gap-1">
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--border)] bg-[var(--button)] hover:bg-[var(--hover)]" :title="app.t('effects.debug')" @click="debug(effect.instanceId)"><img src="/icons/diagnostics.svg" class="h-4 w-4" alt="" /></button>
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--border)] hover:bg-[var(--hover)]" :class="effect.enabled ? 'bg-[var(--primary)]' : 'bg-[var(--button)]'" :title="effect.enabled ? app.t('effects.disable') : app.t('effects.enable')" @click="graph.setEffectEnabled(effect.instanceId, !effect.enabled).catch(app.notifyError)"><img src="/icons/activate.svg" class="h-4 w-4" alt="" /></button>
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--border)] bg-[var(--button)] hover:bg-[var(--hover)]" :title="app.t('effects.setup')" @click="inspect(effect)"><img src="/icons/settings.svg" class="h-4 w-4" alt="" /></button>
            <button class="flex h-8 w-8 items-center justify-center rounded border border-[var(--danger-border)] bg-[var(--danger)] hover:bg-[var(--danger-hover)]" :title="app.t('effects.remove')" @click="graph.removeEffect(effect.instanceId).catch(app.notifyError)"><img src="/icons/delete.svg" class="h-4 w-4" alt="" /></button>
          </div>
        </article>
      </div>
      <div v-else class="rounded-md border border-[#40505f] bg-[var(--surface-raised)] p-3">
        <h3 class="text-[14px] font-semibold text-[var(--text-title)]">{{ app.t("effects.initial_settings") }}</h3>
        <p class="mt-1 text-[10px] text-[var(--text-secondary)]">{{ tab === 0 ? app.t("effects.initial_settings_backend_defaults") : app.t("effects.video_geometry_defaults") }}</p>
        <div v-for="parameter in setupParameters" :key="parameter.id" class="mt-3 flex h-9 items-center gap-3">
          <span class="w-40 truncate text-[10px] text-[var(--text-secondary)]">{{ parameter.name }}<template v-if="parameter.unit"> ({{ parameter.unit }})</template></span>
          <input type="range" class="min-w-20 flex-1 accent-[var(--accent)]" :min="parameter.minimum" :max="parameter.maximum" :value="parameter.default" disabled />
          <span class="w-16 text-right text-[10px] text-[var(--text-button)]">{{ app.numberFormat(parameter.default, 1) }}</span>
        </div>
      </div>
    </div>

    <template #footer>
      <select v-model="selectedDescriptorIndex" :disabled="creating" :aria-label="app.t('effects.title')" class="h-8 w-56 rounded border border-[var(--border)] bg-[var(--field)] px-2 text-[12px] text-[var(--text)] outline-none">
        <option v-for="(descriptor, index) in descriptors" :key="descriptor.id" :value="index">{{ descriptor.name }}</option>
      </select>
      <AppButton selected :enabled="!creating && graph.connected && descriptors.length > 0 && (tab === 0 ? graph.snapshot.capabilities.effects : graph.snapshot.capabilities.video)" @click="configuring ? createEffect() : (configuring = true)">{{ configuring ? app.t("effects.create_node") : app.t("effects.add") }}</AppButton>
      <AppButton v-if="configuring" :enabled="!creating" @click="configuring = false">{{ app.t("effects.back") }}</AppButton>
      <span class="truncate text-[10px] text-[var(--text-muted)]">{{ tab === 0 ? app.t("effects.audio_summary", { types: descriptors.length, active: instances.length }) : app.t("effects.video_summary", { types: descriptors.length, active: videoFilters.length }) }}</span>
    </template>
  </DialogShell>
</template>
