<script setup lang="ts">
import { computed } from "vue"
import { RELAY_DEFAULT_PORT } from "@/bridge/relay"
import ToggleRow from "@/components/ui/ToggleRow.vue"
import { toSnakeCase } from "@/i18n/catalogs"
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
  validDeviceName,
  validHostPort,
  validHostPin,
  enabledFor,
  toggleHost,
  setReceiveSink,
  setPlaybackEnabled,
  setPlaybackMuted,
  setPlaybackGain,
} = props.controller
const playbackState = computed(() =>
  app.translateDynamic(`relay.playback_state.${toSnakeCase(relay.value.playback.state)}`),
)

function meter(value: number) {
  return Math.round(Math.max(0, Math.min(1, value)) * 100)
}
</script>

<template>
  <section class="rounded border border-[var(--divider)] bg-[var(--surface)] p-3">
    <div class="flex items-start justify-between gap-3">
      <div>
        <h3 class="text-[13px] font-semibold text-[var(--text-bright)]">{{ app.t("relay.mode_receiver") }}</h3>
        <div class="mt-1 text-[10px] text-[var(--text-muted)]">
          {{
            app.t("relay.receiver_summary", {
              state: relay.devicesActive ? app.t("relay.state_active") : app.t("relay.state_inactive"),
            })
          }}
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
        :label="app.t('relay.receive_sink')"
        :model-value="relay.receiveSink"
        :endpoints="relay.receiveSinks"
        :disabled="!enabledFor('receiveSink')"
        @update:model-value="setReceiveSink"
      />
      <label class="block">
        <span class="mb-1 block text-[10px] text-[var(--text-muted)]">{{ app.t("relay.device_name") }}</span>
        <input
          v-model="draft.deviceName"
          required
          :aria-invalid="!validDeviceName"
          :aria-describedby="validDeviceName ? undefined : 'relay-device-error'"
          class="h-9 w-full rounded border border-[var(--border)] bg-[var(--field)] px-3 text-[12px] text-[var(--text)] outline-none"
        />
        <span v-if="!validDeviceName" id="relay-device-error" class="mt-1 block text-[10px] text-[#ff8888]">
          {{ app.t("relay.device_name_help") }}
        </span>
      </label>
      <div class="grid grid-cols-2 gap-3">
        <label>
          <span class="mb-1 block text-[10px] text-[var(--text-muted)]">{{ app.t("relay.pin") }}</span>
          <input
            v-model="draft.hostPin"
            inputmode="numeric"
            :disabled="relay.hostActive"
            :aria-invalid="!validHostPin"
            :aria-describedby="validHostPin ? undefined : 'relay-host-pin-error'"
            class="h-9 w-full rounded border border-[var(--border)] bg-[var(--field)] px-3 text-[12px] text-[var(--text)]"
            :placeholder="app.t('relay.pin_generated_placeholder')"
          />
          <span v-if="!validHostPin" id="relay-host-pin-error" class="mt-1 block text-[10px] text-[#ff8888]">
            {{ app.t("relay.pin_help") }}
          </span>
        </label>
        <label>
          <span class="mb-1 block text-[10px] text-[var(--text-muted)]">{{ app.t("relay.port") }}</span>
          <input
            v-model="draft.hostPort"
            inputmode="numeric"
            :disabled="relay.hostActive"
            :aria-invalid="!validHostPort"
            :aria-describedby="validHostPort ? undefined : 'relay-host-port-error'"
            class="h-9 w-full rounded border border-[var(--border)] bg-[var(--field)] px-3 text-[12px] text-[var(--text)]"
          />
          <span v-if="!validHostPort" id="relay-host-port-error" class="mt-1 block text-[10px] text-[#ff8888]">
            {{ app.t("relay.invalid_port") }}
          </span>
        </label>
      </div>
      <div class="rounded border border-[#3d4a58] bg-[var(--surface-dark)] p-2">
        <div class="mb-2 flex items-center justify-between text-[11px] text-[var(--text-secondary)]">
          <span>{{ app.t("relay.local_playback_state", { state: playbackState }) }}</span>
          <span>{{ relay.playback.sinkName || app.t("relay.default_output") }}</span>
        </div>
        <ToggleRow
          :model-value="relay.playback.enabled"
          :label="app.t('relay.playback_enabled')"
          :description="app.t('relay.playback_enabled_help')"
          :disabled="!enabledFor('enabled')"
          @update:model-value="setPlaybackEnabled"
        />
        <ToggleRow
          :model-value="relay.playback.muted"
          :label="app.t('relay.playback_muted')"
          :description="app.t('relay.playback_muted_help')"
          :disabled="!enabledFor('muted')"
          @update:model-value="setPlaybackMuted"
        />
        <label class="mt-2 block px-2">
          <span class="mb-1 flex justify-between text-[10px] text-[var(--text-muted)]">
            <span>{{ app.t("relay.playback_gain") }}</span>
            <span>{{ app.numberFormat(relay.playback.gain * 100, 0) }}%</span>
          </span>
          <input
            type="range"
            min="0"
            max="2"
            step="0.01"
            :value="relay.playback.gain"
            :disabled="!enabledFor('gain')"
            class="w-full accent-[var(--primary-border)]"
            @change="setPlaybackGain(($event.target as HTMLInputElement).valueAsNumber)"
          />
        </label>
        <div class="mt-2 grid grid-cols-2 gap-2 px-2 pb-1">
          <div>
            <div class="mb-1 text-[9px] text-[#708190]">{{ app.t("patchbay.input") }}</div>
            <div class="h-1.5 overflow-hidden rounded bg-[#151b22]">
              <div class="h-full bg-[var(--success)]" :style="{ width: `${meter(relay.playback.inputRms)}%` }" />
            </div>
          </div>
          <div>
            <div class="mb-1 text-[9px] text-[#708190]">{{ app.t("patchbay.output") }}</div>
            <div class="h-1.5 overflow-hidden rounded bg-[#151b22]">
              <div class="h-full bg-[#48a8d8]" :style="{ width: `${meter(relay.playback.outputRms)}%` }" />
            </div>
          </div>
        </div>
      </div>
      <div class="flex justify-end gap-2 pt-1">
        <AppButton :enabled="Boolean(relay.qrPayload)" @click="app.open('qr')">{{ app.t("relay.show_qr") }}</AppButton>
        <AppButton :selected="!relay.hostActive" :enabled="enabledFor('host')" @click="toggleHost">
          {{ relay.hostActive ? app.t("relay.stop_host") : app.t("relay.start_host") }}
        </AppButton>
      </div>
      <div class="text-[10px] leading-4" :class="relay.hostActive ? 'text-[#9bd9b3]' : 'text-[var(--text-muted)]'">
        {{
          relay.hostActive
            ? app.t("relay.listening_with_pin", {
                address: relay.hostAddress ?? "0.0.0.0",
                port: relay.hostPort ?? RELAY_DEFAULT_PORT,
                pin: relay.hostPin ?? "",
              })
            : app.t("relay.host_stopped")
        }}
      </div>
    </div>
  </section>
</template>
