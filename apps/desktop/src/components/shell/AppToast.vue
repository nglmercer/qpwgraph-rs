<script setup lang="ts">
import { useAppStore } from "@/stores/app"
const app = useAppStore()
</script>

<template>
  <Transition name="toast">
    <div
      v-if="app.toastVisible"
      class="absolute bottom-12 left-[50%] z-50 max-w-[520px] -translate-x-[50%] rounded border px-3 py-2 text-[12px] shadow-xl shadow-black/40"
      :class="app.toastError ? 'border-[#9b4b4b] bg-[#3b2428f2] text-[#ffd8d8]' : 'border-[#40505f] bg-[#202833f2] text-[#dce7ee]'"
    >
      {{ app.toastMessage }}
    </div>
  </Transition>
</template>

<style scoped>
.toast-enter-active,
.toast-leave-active { transition: opacity 160ms ease, transform 160ms ease }
.toast-enter-from,
.toast-leave-to { opacity: 0; transform: translate(-50%, 8px) }
</style>
