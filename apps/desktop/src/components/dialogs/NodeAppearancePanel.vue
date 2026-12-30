<script setup lang="ts">
import { computed, ref, watch } from "vue"
import DialogShell from "@/components/ui/DialogShell.vue"
import AppButton from "@/components/ui/AppButton.vue"
import { useAppStore } from "@/stores/app"
import { useGraphStore } from "@/stores/graph"

const open = defineModel<boolean>("open", { required: true })
const app = useAppStore()
const graph = useGraphStore()
const props = defineProps<{ nodeId: string | null }>()
const node = computed(() => props.nodeId ? graph.nodeById(props.nodeId) : undefined)
const nodeName = computed(() => node.value?.name ?? app.t("inspector.no_node_selected"))
const name = ref("")
const color = ref("")
const saving = ref(false)
const normalizedColor = computed(() => color.value.trim())
const validColor = computed(() => !normalizedColor.value || /^#[0-9a-fA-F]{6}$/.test(normalizedColor.value))

watch([open, () => props.nodeId], () => {
  name.value = node.value?.customName ?? ""
  color.value = node.value?.customColor ?? ""
}, { immediate: true })

async function save() {
  const id = props.nodeId
  if (!id || !node.value || saving.value) return
  if (!validColor.value) {
    app.notify(app.t("status.invalid_color"), true)
    return
  }
  saving.value = true
  try {
    await graph.setNodeAppearance(id, name.value.trim(), normalizedColor.value, !!node.value.collapsed)
    if (id === props.nodeId) open.value = false
    app.notify(app.t("status.node_appearance_saved"))
  } catch (error) {
    app.notifyError(error)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <DialogShell :title="app.t('inspector.node_appearance')" v-model:open="open" :close-label="app.t('app.close')" size="sm">
    <div class="relative min-h-[195px] flex-1 px-5 pt-4">
      <div class="h-5 truncate text-[10px] text-[var(--text-secondary)]" :title="nodeName">{{ nodeName }}</div>
      <label class="mt-1 grid grid-cols-[92px_1fr] items-center gap-3">
        <span class="text-[11px] text-[var(--text-secondary)]">{{ app.t("inspector.custom_name") }}</span>
        <input v-model="name" data-autofocus class="h-[29px] rounded border border-[var(--border)] bg-[var(--field)] px-2 text-[12px] text-[var(--text)] outline-none focus:border-[var(--accent)]" :placeholder="nodeName" />
      </label>
      <label class="mt-2 grid grid-cols-[92px_1fr] items-center gap-3">
        <span class="text-[11px] text-[var(--text-secondary)]">{{ app.t("inspector.custom_color") }}</span>
        <div class="flex items-center gap-2">
          <input v-model="color" class="h-[29px] min-w-0 flex-1 rounded border bg-[var(--field)] px-2 text-[12px] text-[var(--text)] outline-none" :class="validColor ? 'border-[var(--border)] focus:border-[var(--accent)]' : 'border-[#a44f52]'" placeholder="#RRGGBB" />
          <span class="h-5 w-5 rounded-full border border-[#596b7a]" :style="{ background: validColor && color ? color : '#242a31' }" />
        </div>
      </label>
      <div class="absolute left-5 top-[120px] flex gap-2">
        <AppButton class="w-[135px]" size="compact" @click="name = ''">{{ app.t("inspector.reset_name") }}</AppButton>
        <AppButton class="w-[135px]" size="compact" @click="color = ''">{{ app.t("inspector.reset_color") }}</AppButton>
      </div>
      <AppButton class="absolute left-5 top-[152px] w-[135px]" size="compact" @click="app.open('nodeDiagnostics')">{{ app.t("inspector.debug_identity") }}</AppButton>
    </div>
    <template #footer>
        <AppButton class="w-[78px]" size="compact" @click="open = false">{{ app.t("app.close") }}</AppButton>
        <AppButton class="w-[84px]" size="compact" selected :enabled="!!node && !saving" @click="save()">{{ app.t("app.save") }}</AppButton>
    </template>
  </DialogShell>
</template>
