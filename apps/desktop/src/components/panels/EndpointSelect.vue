<script setup lang="ts">
import { computed } from "vue"
import { DEFAULT_RECEIVE_SINK, DEFAULT_SEND_SOURCE } from "@/bridge/relay"
import type { UiRelayEndpoint } from "@/bridge/types"
import { useAppStore } from "@/stores/app"

const app = useAppStore()
const props = defineProps<{
  label: string
  endpoints: UiRelayEndpoint[]
  modelValue: string
  disabled: boolean
}>()
const emit = defineEmits<{ "update:modelValue": [string] }>()
const description = computed(() => props.endpoints.find((endpoint) => endpoint.id === props.modelValue)?.description)

function endpointName(endpoint: UiRelayEndpoint) {
  if (endpoint.id === DEFAULT_SEND_SOURCE) return app.t("relay.default_input")
  if (endpoint.id === DEFAULT_RECEIVE_SINK) return app.t("relay.default_output")
  return endpoint.name
}
</script>

<template>
  <label class="block">
    <span class="mb-1 block text-[10px] text-[var(--text-muted)]">{{ label }}</span>
    <select
      :value="modelValue"
      :disabled="disabled"
      class="h-9 w-full rounded border border-[var(--border)] bg-[var(--field)] px-2 text-[12px] text-[var(--text)] disabled:opacity-50"
      @change="emit('update:modelValue', ($event.target as HTMLSelectElement).value)"
    >
      <option v-for="endpoint in endpoints" :key="endpoint.id" :value="endpoint.id">
        {{ endpointName(endpoint) }}
      </option>
    </select>
    <span v-if="description" class="mt-1 block text-[9px] text-[#708190]">{{ description }}</span>
  </label>
</template>
