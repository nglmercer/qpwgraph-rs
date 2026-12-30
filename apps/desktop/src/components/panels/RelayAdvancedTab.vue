<script setup lang="ts">
import { computed } from "vue"
import type { RelayTransport } from "@/bridge/relay"
import ToggleRow from "@/components/ui/ToggleRow.vue"
import { transportChoices, type RelayController } from "@/composables/useRelay"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const props = defineProps<{ controller: RelayController }>()
const { draft } = props.controller
const transportLabels = computed<Record<RelayTransport, string>>(() => ({
  auto: app.t("relay.transport_auto"),
  usb: "USB",
  wifi: app.t("relay.transport_wifi"),
  bluetooth: app.t("relay.transport_bluetooth_pan"),
  lan: app.t("relay.transport_lan"),
  adb: app.t("relay.transport_adb"),
}))
</script>

<template>
  <section class="rounded border border-[#42505e] bg-[#252e38] p-3">
    <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("relay.tab_advanced") }}</h3>
    <div class="mt-3 grid grid-cols-3 gap-3">
      <label>
        <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.codec") }}</span>
        <select
          v-model="draft.codec"
          class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"
        >
          <option value="opus">{{ app.t("relay.codec_opus") }}</option>
          <option value="pcm">{{ app.t("relay.codec_pcm") }}</option>
        </select>
      </label>
      <label>
        <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.frame_ms") }}</span>
        <select
          v-model="draft.frameMs"
          class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"
        >
          <option v-for="frame in [5, 10, 20, 40, 60]" :key="frame" :value="frame">
            {{ app.t("relay.frame_option", { frame }) }}
          </option>
        </select>
      </label>
      <label>
        <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.transport") }}</span>
        <select
          v-model="draft.transport"
          class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-2 text-[12px] text-[#e8eef3]"
        >
          <option v-for="transport in transportChoices" :key="transport" :value="transport">
            {{ transportLabels[transport] }}
          </option>
        </select>
      </label>
    </div>
    <div class="mt-3">
      <ToggleRow
        v-model="draft.autoConnectTrusted"
        :label="app.t('relay.auto_connect_trusted')"
        :description="app.t('relay.auto_connect_trusted_help')"
      />
    </div>
    <div class="mt-3 rounded border border-[#3d4a58] bg-[#1d252e] p-3 text-[10px] leading-5 text-[#8798a7]">
      {{ app.t("relay.advanced_help") }}
    </div>
  </section>
</template>
