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
