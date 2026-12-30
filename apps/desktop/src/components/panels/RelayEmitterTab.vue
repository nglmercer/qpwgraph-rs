<script setup lang="ts">
import { computed } from "vue"
import EndpointSelect from "./EndpointSelect.vue"
import AppButton from "@/components/ui/AppButton.vue"
import type { RelayController } from "@/composables/useRelay"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const props = defineProps<{ controller: RelayController }>()
const {
  relay,
  draft,
  canUseRelay,
  modeLabel,
  parsedTarget,
  validClientPin,
  connectPending,
  enabledFor,
  connect,
  cancelConnect,
  toggleDiscovery,
  setSendSource,
} = props.controller
const invalidTarget = computed(() => Boolean(draft.target.trim()) && !parsedTarget.value)
</script>

<template>
  <section class="rounded border border-[#42505e] bg-[#252e38] p-3">
    <div class="flex items-start justify-between gap-3">
      <div>
        <h3 class="text-[13px] font-semibold text-[#eef3f7]">{{ app.t("relay.mode_emitter") }}</h3>
        <div class="mt-1 text-[10px] text-[#8798a7]">
          {{ app.t("relay.emitter_summary", { mode: modeLabel(relay.mode) }) }}
        </div>
      </div>
      <span
        class="rounded border px-2 py-0.5 text-[10px]"
        :class="canUseRelay ? 'border-[#476a55] text-[#9bd9b3]' : 'border-[#665050] text-[#d4a2a2]'"
      >
        {{ canUseRelay ? app.t("relay.state_available") : app.t("relay.state_unavailable") }}
      </span>
    </div>
    <div class="mt-3 space-y-3">
      <EndpointSelect
        :label="app.t('relay.send_source')"
        :model-value="relay.sendSource"
        :endpoints="relay.sendSources"
        :disabled="!enabledFor('sendSource')"
        @update:model-value="setSendSource"
      />
      <label class="block">
        <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.target") }}</span>
        <input
          v-model="draft.target"
          :aria-invalid="invalidTarget"
          :aria-describedby="invalidTarget ? 'relay-target-error' : undefined"
          class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]"
          :placeholder="app.t('relay.target_help')"
        />
        <span v-if="invalidTarget" id="relay-target-error" class="mt-1 block text-[10px] text-[#ff8888]">
          {{ app.t("relay.quick_target_help") }}
        </span>
      </label>
      <div class="grid grid-cols-[1fr_150px] gap-3">
        <label>
          <span class="mb-1 block text-[10px] text-[#8798a7]">{{ app.t("relay.pin") }}</span>
          <input
            v-model="draft.clientPin"
            inputmode="numeric"
            :aria-invalid="!validClientPin"
            :aria-describedby="validClientPin ? undefined : 'relay-client-pin-error'"
            class="h-9 w-full rounded border border-[#455464] bg-[#1b222a] px-3 text-[12px] text-[#e8eef3]"
          />
          <span v-if="!validClientPin" id="relay-client-pin-error" class="mt-1 block text-[10px] text-[#ff8888]">
            {{ app.t("relay.pin_help") }}
          </span>
        </label>
        <div class="flex items-end">
          <AppButton
            class="w-full"
            :selected="!connectPending"
            :enabled="enabledFor('connect')"
            @click="connectPending ? cancelConnect() : connect('emitter')"
          >
            {{ connectPending ? app.t("app.cancel") : app.t("relay.connect") }}
          </AppButton>
        </div>
      </div>
      <div class="flex items-center justify-between rounded border border-[#3d4a58] bg-[#1d252e] px-2 py-2">
        <span class="text-[11px] text-[#aebdca]">
          {{
            app.t("relay.discovery_state", {
              state: relay.discoveryActive ? app.t("relay.state_active") : app.t("relay.state_inactive"),
            })
          }}
        </span>
        <AppButton compact :enabled="enabledFor('discovery')" @click="toggleDiscovery">
          {{ relay.discoveryActive ? app.t("relay.stop_discovery") : app.t("relay.start_discovery") }}
        </AppButton>
      </div>
    </div>
  </section>
</template>
