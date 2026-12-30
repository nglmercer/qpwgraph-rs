# Vue desktop UI

The browser and WebView load the same [Vue entry point](../apps/desktop/src/main.ts).
The [application shell](../apps/desktop/src/App.vue) mounts the canvas, navigation,
dialogs and status bar. WindRust scans Vue components during development and build.

## Adding a panel

1. Add a Vue component under `apps/desktop/src/components/panels`.
2. Register its visibility and action in the app store, then mount it in `App.vue`.
3. Read snapshots through the graph store and route graph mutations through its
   actions. The [client](../apps/desktop/src/bridge/client.ts) handles transport.
4. Test in the browser with the demo service and run `bun run dev:native` from
   `apps/desktop` to exercise the embedded version.

The desktop [host](../crates/pw-graph-ui-service/src/desktop.rs) serves embedded
assets and limits IPC to the application document. Browser sessions use the
standalone service. Both transports share the graph service and protocol.
