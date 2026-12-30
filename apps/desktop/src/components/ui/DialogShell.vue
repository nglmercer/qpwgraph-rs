<script setup lang="ts">
import { ref, watch } from "vue"

const sizes = {
  sm: { width: "470px", height: "300px" },
  md: { width: "560px", height: "430px" },
  lg: { width: "740px", height: "540px" },
  xl: { width: "930px", height: "700px" },
  auto: { width: "430px", height: "auto" },
}
withDefaults(defineProps<{
  title: string
  closeLabel: string
  size?: keyof typeof sizes
}>(), { size: "lg" })
const open = defineModel<boolean>("open", { required: true })
const emit = defineEmits<{ close: [] }>()
const dialog = ref<HTMLElement | null>(null)

function close() {
  open.value = false
  emit("close")
}

function controls(root: HTMLElement) {
  const selector = "button, input, textarea, select, a[href], [tabindex], [contenteditable=true]"
  return Array.from(root.querySelectorAll<HTMLElement>(selector)).filter(element =>
    element.tabIndex >= 0 && !element.matches(":disabled, [type=hidden]") &&
    !element.closest("[hidden], [inert]") && getComputedStyle(element).visibility !== "hidden" &&
    getComputedStyle(element).display !== "none"
  )
}

watch(dialog, (root, _, onCleanup) => {
  if (!root) return
  const previous = document.activeElement
  const items = controls(root)
  const initial = items.find(item => item.hasAttribute("data-autofocus")) ?? items[0] ?? root
  initial.focus()
  function containFocus(event: FocusEvent) {
    if (event.target instanceof Node && root && !root.contains(event.target)) {
      const first = controls(root)[0] ?? root
      first.focus()
    }
  }
  document.addEventListener("focusin", containFocus)
  onCleanup(() => {
    document.removeEventListener("focusin", containFocus)
    if (previous instanceof HTMLElement && previous.isConnected) previous.focus()
  })
}, { flush: "post" })

function trapTab(event: KeyboardEvent) {
  if (!dialog.value) return
  const items = controls(dialog.value)
  const index = items.findIndex(item => item === document.activeElement)
  if (index < 0 || (event.shiftKey ? index === 0 : index === items.length - 1)) {
    event.preventDefault()
    const next = (event.shiftKey ? items.at(-1) : items[0]) ?? dialog.value
    next.focus()
  }
}
</script>

<template>
  <div v-if="open" class="fixed inset-0 z-40 flex items-center justify-center bg-[#05070a99]" @pointerdown.self="close">
    <section
      ref="dialog"
      role="dialog"
      aria-modal="true"
      :aria-label="title"
      tabindex="-1"
      @keydown.esc.stop.prevent="close"
      @keydown.tab="trapTab"
      class="relative flex max-h-[calc(100%_-_48px)] max-w-[calc(100%_-_48px)] flex-col overflow-hidden rounded-lg border border-[var(--border-strong)] bg-[#222a33fa] shadow-2xl shadow-black/60"
      :style="sizes[size]"
      @pointerdown.stop
    >
      <header class="flex h-11 shrink-0 items-center justify-between border-b border-[var(--divider)] bg-[var(--surface-raised)] px-4">
        <h2 class="text-[13px] font-semibold text-[var(--text-title)]">{{ title }}</h2>
        <button class="flex h-7 w-7 items-center justify-center rounded hover:bg-[var(--hover)]" :aria-label="closeLabel" @click="close">
          <img src="/icons/close.svg" alt="" class="h-4 w-4" />
        </button>
      </header>
      <div class="flex min-h-0 flex-1 flex-col overflow-auto">
        <slot />
      </div>
      <footer v-if="$slots.footer" class="flex h-12 shrink-0 items-center justify-end gap-2 border-t border-[var(--divider)] bg-[#202833] px-3">
        <slot name="footer" />
      </footer>
    </section>
  </div>
</template>
