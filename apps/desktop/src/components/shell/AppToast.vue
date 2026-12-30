<script setup lang="ts">
import { useAppStore } from "@/stores/app"
const app = useAppStore()
</script>

<template>
  <div
    class="fixed bottom-12 left-[50%] z-50 max-w-[520px] -translate-x-[50%]"
    :role="app.toastError ? 'alert' : 'status'"
    :aria-live="app.toastError ? 'assertive' : 'polite'"
    aria-atomic="true"
  >
    <Transition name="toast">
      <div
        v-if="app.toastVisible"
        class="rounded border px-3 py-2 text-[12px] shadow-xl shadow-black/40"
        :class="app.toastError ? 'border-[#9b4b4b] bg-[#3b2428f2] text-[#ffd8d8]' : 'border-[#40505f] bg-[#202833f2] text-[#dce7ee]'"
      >
        <strong v-if="app.toastError" aria-hidden="true">!</strong>
        {{ app.toastMessage }}
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.toast-enter-active,
.toast-leave-active { transition: opacity 160ms ease, transform 160ms ease }
.toast-enter-from,
.toast-leave-to { opacity: 0; transform: translateY(8px) }
</style>
