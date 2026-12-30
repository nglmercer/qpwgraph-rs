<script setup lang="ts">
import AppButton from "@/components/ui/AppButton.vue"
import SelectRow from "@/components/ui/SelectRow.vue"
import ToggleRow from "@/components/ui/ToggleRow.vue"
import { useAppStore } from "@/stores/app"
import { useNativePathPickers } from "@/composables/useNativePathPickers"
import ScaleRow from "./ScaleRow.vue"

const app = useAppStore()
const { chooseRecordingDirectory } = useNativePathPickers()
</script>

<template>
  <div class="space-y-3">
    <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-2">
      <h3 class="px-2 py-1 text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("inspector.configuration") }}</h3>
      <SelectRow v-model="app.languageCode" :label="app.t('language.label')" :description="app.t('help.language')" :options="[
          { value: 'en', label: app.t('language.english') },
          { value: 'es', label: app.t('language.spanish') },
          { value: 'fr', label: app.t('language.french') },
        ]" />
      <div class="mt-2 flex items-center justify-between rounded bg-[var(--surface-sunken)] p-2">
        <div class="min-w-0 text-[10px] text-[var(--text-muted)]">{{ app.t("help.configuration") }}</div>
        <AppButton size="compact" @click="app.action('save-config')">{{ app.t("inspector.save_configuration") }}</AppButton>
      </div>
    </section>
    <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-2">
      <h3 class="px-2 py-1 text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("inspector.interface") }}</h3>
      <ToggleRow v-model="app.showCommonActions" :label="app.t('inspector.toolbar_visible')" :description="app.t('help.toolbar_visible')" />
      <ToggleRow v-model="app.showStatusbar" :label="app.t('inspector.statusbar_visible')" :description="app.t('help.statusbar_visible')" />
      <ToggleRow v-model="app.showPatchbayToolbar" :label="app.t('inspector.patchbay_toolbar_visible')" :description="app.t('help.patchbay_toolbar_visible')" />
      <ToggleRow v-model="app.repelOverlaps" :label="app.t('inspector.repel_overlaps')" :description="app.t('help.repel_overlaps')" />
      <ToggleRow v-model="app.connectThrough" :label="app.t('inspector.connect_through')" :description="app.t('help.connect_through')" />
      <ToggleRow v-model="app.thumbnailView" :label="app.t('inspector.thumbnail_view')" :description="app.t('help.thumbnail_view')" />
    </section>
    <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-2">
      <h3 class="px-2 py-1 text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("inspector.audio_metering") }}</h3>
      <SelectRow v-model="app.meterPolicy" :label="app.t('inspector.audio_metering_policy')" :description="app.t('help.audio_metering_policy')" :options="[
          { value: 'off', label: app.t('meters.off') },
          { value: 'on-demand', label: app.t('meters.on_demand') },
          { value: 'always', label: app.t('meters.always') },
        ]" />
      <div class="m-2 rounded border border-[var(--border-muted)] bg-[var(--surface-sunken)] p-2 text-[10px] text-[#93a4b1]">{{ app.meterPolicy === 'off' ? app.t("meters.off_hint") : app.meterPolicy === 'on-demand' ? app.t("meters.on_demand_hint") : app.t("meters.always_hint") }}</div>
    </section>
    <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-2">
      <h3 class="px-2 py-1 text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("recorder.settings") }}</h3>
      <SelectRow v-model="app.recordingSaveMode" :label="app.t('recorder.save_mode')" :description="app.t('recorder.save_mode_help')" :options="[
          { value: 'ask-on-stop', label: app.t('recorder.ask_on_stop') },
          { value: 'auto-save', label: app.t('recorder.auto_save') },
        ]" />
      <div class="m-2 flex items-center justify-between rounded bg-[var(--surface-sunken)] p-2">
        <span class="text-[10px] text-[var(--text-muted)]">{{ app.recordingDirectory || app.t("recorder.default_folder") }}</span>
        <AppButton size="compact" @click="chooseRecordingDirectory()">{{ app.t("recorder.choose_folder") }}</AppButton>
      </div>
    </section>
    <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-2">
      <div class="flex items-center justify-between px-2 py-1">
        <h3 class="text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("inspector.typography") }}</h3>
        <AppButton size="compact" @click="app.uiTextScale = 1.1; app.panelTextScale = 1.2; app.nodeTextScale = 1.15">{{ app.t("inspector.typography_recommended") }}</AppButton>
      </div>
      <ScaleRow v-model="app.uiTextScale" :label="app.t('inspector.ui_text_scale')" />
      <ScaleRow v-model="app.panelTextScale" :label="app.t('inspector.panel_text_scale')" />
      <ScaleRow v-model="app.nodeTextScale" :label="app.t('inspector.node_text_scale')" />
    </section>
  </div>
</template>
