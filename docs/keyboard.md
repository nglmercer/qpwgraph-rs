# Keyboard shortcuts

[Shortcut definitions](../apps/desktop/src/shortcuts.ts) handle keyboard
events for both browser and WebView. [App.vue](../apps/desktop/src/App.vue)
passes the active editing and dialog state to the shortcut resolver.
The [shortcut tests](../apps/desktop/src/shortcuts.test.ts) exercise platform
modifiers, actions and canvas navigation.

Run `bun run test` in `apps/desktop` after changing a binding.
