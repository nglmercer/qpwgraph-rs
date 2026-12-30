> Archivo histórico. La aplicación actual usa [Vue y WebView](ui-components.md).

# gpuijs blockers found during the qpwgraph-rs migration

These blockers are filed in `nglmercer/gpuijs`. The verification notes below
keep the migration-specific reproduction context in one place.

## 1. [#32](https://github.com/nglmercer/gpuijs/issues/32): Linux npm packages are missing although the runtime supports Linux

**Evidence**

- `npm view @gpuijs/linux-x64` and `npm view @gpuijs/linux-arm64` return 404.
- `js/package.json` declares `"os": ["darwin"]` and only optional
  `@gpuijs/darwin-*` packages.
- `bun x gpuijs dev .` on Linux reports that `@gpuijs/linux-x64` is not
  installed and that gpuijs runs on macOS only.
- A Linux host binary built from source (`target/debug/gpuijs`) does run the
  Vue demo shell when pointed to with `GPUIJS_HOST`.

**Requested fix**

Publish Linux host packages and include them in `optionalDependencies`, or
clearly document that Linux users must build the host from source and set
`GPUIJS_HOST`.

**2026-12-11 verification against gpuijs `4a8258e`:** still unresolved.
`@gpuijs/linux-x64` remains unpublished and the package metadata remains
Darwin-only; qpwgraph-rs still needs the source-built host plus `GPUIJS_HOST`.

**2026-12-11 re-opened after closure:** direct npm verification still returns
404 for `@gpuijs/linux-x64`; `@gpuijs/core@0.1.0` remains Darwin-only. The
issue was reopened because closure did not reflect the published registry
state.

## 2. [#33](https://github.com/nglmercer/gpuijs/issues/33): Vue adapter startup race opens a default window before `new Window`

**Reproduction**

```sh
cd gpuijs
bun js/bin/gpuijs.js dev examples/vue-demo
```

On Linux with the current host, the app exits before rendering:

```text
gpuijs: create the Window before rendering or touching the document
```

The same failure occurs even if app components are imported lazily. Vue's
module-time DOM probes cause gpuijs to auto-open window 1 before the example's
`new Window({ width, height })` constructor executes. Because constructor
options are present, the safeguard throws.

**Workaround used in qpwgraph-rs**

Construct `new Window()` without options, then call `setSize`/`setTitle` before
rendering. This works but means constructor options are effectively unusable in
Vue apps.

**Requested fix**

Either defer implicit window creation until render time, or let an explicit
window constructor reconfigure/claim the auto-created default window instead of
throwing.

**2026-12-11 verification against gpuijs `4a8258e`:** still unresolved.

**Current verification against gpuijs `1b1d291`:** fixed for qpwgraph-rs.
`new Window({ width, height, title })` now starts the Vue app natively and the
no-options constructor workaround has been removed.

## 3. [#34](https://github.com/nglmercer/gpuijs/issues/34): CSS background tiling support is limited

**Evidence**

The migration canvas initially used Tailwind's radial-gradient dot grid. gpuijs
rendered the app but logged:

```text
unsupported css: background-size other than cover, contain, auto and 100% 100% (using contain)
unsupported css: background patterns of more than 4096 tiles (not drawn)
```

**Requested fix**

Support explicit `background-size` values and larger virtual canvases, or expose
documented limits so graph applications can choose a supported grid rendering
strategy.

**2026-12-11 verification against gpuijs `4a8258e`:** partially fixed. The
css-lab `pattern (bg-size)` reproduction now paints repeated dots without the
old `background-size` warning, but a `1000x1000` area with `12px` tiles still
logs `background patterns of more than 4096 tiles (not drawn)` and does not
paint the pattern.

## 4. [#35](https://github.com/nglmercer/gpuijs/issues/35): `window` pointermove/pointerup listeners are not equivalent to browser listeners

**Evidence**

The Vue canvas initially followed the common browser pattern:

```ts
window.addEventListener("pointermove", ...)
window.addEventListener("pointerup", ..., { once: true })
```

In gpuijs, dragging a port showed the pending connection line, but releasing the
mouse did not reach those window listeners, so the pending connection stayed
visible and `pointerup` on the target port was not enough to finish the gesture.
Changing the same listeners to `document.addEventListener` made native port
dragging and connection work.

**Requested fix**

Match browser event propagation for `window` pointer listeners, or document
that gpuijs applications must listen for delegated pointer events on
`document` instead.

**2026-12-11 verification against gpuijs `4a8258e`:** fixed for the qpwgraph-rs
reproduction. Native port dragging now completes with browser-style
`window.addEventListener("pointermove"/"pointerup")`; releasing on the target
port creates the link, releasing on empty canvas cancels the pending line, and
click+Delete still removes the link. The document-listener workaround has been
removed from qpwgraph-rs.

## 5. [#43](https://github.com/nglmercer/gpuijs/issues/43): Native Vue text inputs drop/duplicate characters and break selection shortcuts

**Evidence**

In the qpwgraph-rs graph search input on Linux/X11, typing `midi` can produce `mid`,
continuing can duplicate text into `midmidi`, and Ctrl+A/Backspace do not reliably
select/delete the contents. The same input works in Chrome/Vite. qpwgraph-rs now
uses tag-name editable detection instead of browser-only `instanceof` checks, so
its global keyboard shortcuts are not the cause of the remaining failure.

**Requested fix**

Make native input editing and Vue `v-model` synchronization exactly match browser
semantics for typing, selection, Ctrl+A and Backspace.

**Current retest against gpuijs `1b1d291`:** fixed in the tested qpwgraph-rs
routes. After manual focus, native inputs accept exact text without dropped or
duplicated characters and `Ctrl+A` replacement works. A remaining mount-time
`autofocus` failure is tracked separately in #56.

## 6. [#44](https://github.com/nglmercer/gpuijs/issues/44): Native Vue dialogs can become invisible after interacting with controls

**Evidence**

Shortcuts remains visible until its search input is focused and edited; typing
then hides the whole dialog visually while Escape still closes it. Preferences
similarly disappears when activating the Patchbay tab. Chrome/Vite renders the
same state transitions correctly. qpwgraph-rs removed translate-based dialog
centering as an app-side workaround, but these two reproductions remain.

**Requested fix**

Fix the fixed/absolute overlay restyle/occlusion path so interaction-triggered
repaints do not drop the whole dialog while it remains logically open.

**Current full-matrix retest against gpuijs `1b1d291`:** closed as completed.
All reachable qpwgraph-rs surfaces stayed visible after interaction and closed
correctly: Preferences, Shortcuts, History, Effects/video, Effect diagnostics,
Video preview, Node appearance, Node diagnostics, Patchbay diagnostics, Relay,
Search overlay and Minimap. QR/Recovery were not applicable in the demo.

## 7. [#45](https://github.com/nglmercer/gpuijs/issues/45): Native hit testing does not cover full button/control boxes

**Evidence**

Across rail buttons, dialog close/footer buttons, tabs and Relay controls,
clicks on visible padding/background often do nothing; clicks only work when
they land very precisely on text glyphs or icon pixels. The same controls use
full-box hit testing in Chrome/Vite.

**Requested fix**

Hit-test the full visible border/content box of interactive elements, matching
browser behavior.

**Current full-matrix retest against gpuijs `1b1d291`:** closed as completed.
Exact bench-rect clicks in real padding outside glyph pixels passed for
representative rail buttons, tabs, inputs, selects, toggles, sliders,
footer/close buttons and small node controls. A separate stale-layout timing
race immediately after opening dialogs is tracked in #57.

**2026-12-11 retest:** qpwgraph-rs commit `c6cb727` avoids the original reproductions by
replacing percentage-translate dialog centering with flex centering. Preferences,
Effects and Shortcuts then remained visible in native gpuijs. The underlying
percentage-transform/restyle issue remains tracked upstream.

## 8. [#47](https://github.com/nglmercer/gpuijs/issues/47): Native window presentation can remain stale until another pointer/input event

**Evidence**

After opening Shortcuts in qpwgraph-rs commit `c6cb727`, the dialog can be logically
open but absent from the painted frame until the pointer moves or another input
stimulus arrives. Chrome/Vite paints the same dialog immediately and the native log
shows no JS exception.

**Requested fix**

Present JS-triggered state changes immediately instead of waiting for later pointer
or input events.

**Current full-matrix retest against gpuijs `1b1d291`:** still unresolved.
Simple-click frame completion measured roughly 749–1329 ms even when
`drawStartMs`/`presentStartMs` were low. Maximize leaves pixels from the
smaller window until pointer input, and focus switching can composite browser
content inside the native chrome until pointer input. Restore passed in one
additional `wmctrl` check, so the confirmed failures are maximize/focus rather
than every resize path.

## 9. [#52](https://github.com/nglmercer/gpuijs/issues/52): system tray API is missing

qpwgraph-rs Slint supports native tray workflows on Linux and Windows: Show,
Hide and explicit Quit, with close-to-tray semantics when a tray exists. gpuijs
`9a814cd` now exposes a consumable `Tray` API and qpwgraph-rs integrates it
with localized Show/Hide/Quit plus close-to-tray fallback semantics. Runtime
validation is still pending in a Linux desktop with a real StatusNotifierHost:
the test VM exposes the watcher object but no registered host, so gpuijs
correctly reports `tray.isAvailable=false` and icon/menu/close-to-tray behavior
cannot be confirmed there. Windows runtime validation is likewise pending.

## 10. [#53](https://github.com/nglmercer/gpuijs/issues/53): Windows hosts and npm packaging are missing

qpwgraph-rs has Windows audio backend requirements. gpuijs `9a814cd` now
includes a Windows host/runtime path, `@gpuijs/win32-x64` package metadata,
packaging script, Windows menu/tray/notification code and CI workflow entries.
However, this Linux VM cannot validate the Windows runtime, package installation
or rendering end-to-end, so the issue should remain open until those artifacts
are verified on Windows.

## 11. [#54](https://github.com/nglmercer/gpuijs/issues/54): Linux application menus are not visible and accelerators do not fire

gpuijs `9a814cd` adds the explicit Linux contract
`Menu.mountApplicationMenu(element)`: the host registers accelerators while the
Vue app mounts an in-window menu bar. qpwgraph-rs now mounts that bar. Native
validation shows File/Edit/View/Window visible, dropdown actions working
(including Save configuration, Minimap and Preferences), and physical `Ctrl+Q`
closing the app. qpwgraph intentionally keeps most shortcuts as sublabels so
text editing/modals win; Quit is the real menu accelerator used for validation.

## 12. [#55](https://github.com/nglmercer/gpuijs/issues/55): Native Vue overflow scrolling is unusable in scrollable dialogs

In qpwgraph-rs, native overflow scrolling remains unusable: wheel scrolling is
erratic or stays at `scrollTop=0` in older revisions. Against gpuijs `9a814cd`,
wheel scrolling improved and moves exact layout rects consistently, but
PageDown still does not move the scroller and direct scrollbar dragging still
falls through to `section`/`div` hits. Browser/Vite wheel scrolling works
normally.
qpwgraph now avoids the critical Patchbay Add/Edit overflow by moving the rule
editor to the top and hiding nonessential sections while editing, but generic
overflow scrolling remains an upstream gpuijs defect.

## 13. [#56](https://github.com/nglmercer/gpuijs/issues/56): Vue autofocus does not focus native inputs when dialogs mount

The Shortcuts search input uses `autofocus`, but native gpuijs leaves
`document.activeElement` as `body` when the dialog opens. Typing before a
manual click does not reach the input. Manual focus then works correctly, so
this is separate from the fixed editing bug in #43. qpwgraph now explicitly
focuses the search input after mount as a workaround; native validation then
accepts physical typing immediately. The upstream `autofocus` attribute itself
still remains broken.

## 14. [#57](https://github.com/nglmercer/gpuijs/issues/57): Native hit testing can use stale layout immediately after opening a dialog

Immediately after opening Preferences, clicking the real padding of the
statusbar toggle hits a stale `section` and does not change state. Waiting
roughly 1.8 seconds makes the same coordinate hit the actual `button` and the
toggle works. This is distinct from the geometric full-box hit testing problem
closed in #45.

## 15. [#58](https://github.com/nglmercer/gpuijs/issues/58): Native application menu dropdown is obscured by modal overlays

With a Vue modal open, clicking the mounted Linux application menu creates the
dropdown rows in the DOM, but the dropdown does not paint above the modal
overlay. qpwgraph now gives its menu slot `relative z-50` while the modal uses
`z-40`; native paint order is still wrong. Moving the pointer can repaint a
stale or inverted state. This is not a hit-testing failure: the menu button is
hit and the rows exist. The upstream compositor/stacking behavior remains
broken, so the menu is reliable only when no modal is open.

## 16. [#59](https://github.com/nglmercer/gpuijs/issues/59): Native select does not receive focus when clicked

After avoiding the stale-hit window from #57, a single physical click opens a
native `<select>`, but `document.activeElement` remains `body` and the bench
bridge reports no native/JS focus target. Mouse selection can still work after
the layout settles, but keyboard operation and focus-dependent behavior are
unreliable. qpwgraph does not currently carry a workaround for this upstream
focus defect.
