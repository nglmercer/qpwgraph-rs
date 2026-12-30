import vue from "@vitejs/plugin-vue"
import { createBundledWasmCompiler, type WasmCompiler } from "@windrust/wasm"
import { readFile, readdir } from "node:fs/promises"
import { resolve } from "node:path"
import { defineConfig, type Plugin } from "vite"
import { aliases } from "./aliases"

function windrust(): Plugin {
  const id = "virtual:windrust.css"
  const resolved = "\0" + id
  const sources = new Set<string>()
  const dirty = new Set<string>()
  let root: string
  let compiler: WasmCompiler | undefined

  function track(path: string) {
    sources.add(path)
    dirty.add(path)
  }

  return {
    name: "windrust",
    apply: (_, env) => env.mode !== "test",
    configResolved(config) {
      root = config.root
    },
    resolveId(name) {
      if (name === id) return resolved
    },
    async buildStart() {
      const src = resolve(root, "src")
      const files = await readdir(src, { recursive: true })
      for (const file of files.sort()) {
        if (file.endsWith(".vue")) track(resolve(src, file))
      }
      track(resolve(root, "index.html"))
    },
    async load(name) {
      if (name !== resolved) return
      if (!compiler) {
        const binary = new URL(import.meta.resolve("@windrust/wasm/module.wasm"))
        compiler = await createBundledWasmCompiler({ moduleSource: await readFile(binary) })
      }
      for (const path of sources) this.addWatchFile(path)
      for (const path of dirty) {
        const source = await readFile(path, "utf8")
        compiler.updateSourceWithCandidates(path, source, path, compiler.extractCandidates(source, path))
      }
      dirty.clear()
      const { css, diagnostics } = compiler.build()
      const errors: string[] = []
      for (const diagnostic of diagnostics) {
        const message = diagnostic.source + ": " + diagnostic.message
        if (diagnostic.severity === "error") errors.push(message)
        else this.warn(message)
      }
      if (errors.length) this.error(errors.join("\n"))
      return css
    },
    hotUpdate(ctx) {
      if (!ctx.file.endsWith(".vue") && ctx.file !== resolve(root, "index.html")) return
      if (ctx.type === "delete") {
        sources.delete(ctx.file)
        dirty.delete(ctx.file)
        compiler?.removeSource(ctx.file)
      } else {
        track(ctx.file)
      }
      const graph = this.environment.moduleGraph
      const style = graph.getModuleById(resolved)
      if (style) {
        graph.invalidateModule(style)
        return [...ctx.modules, style]
      }
    },
    closeBundle() {
      compiler?.free()
      compiler = undefined
    },
  }
}

export default defineConfig({
  plugins: [vue(), windrust()],
  resolve: { alias: aliases },
  server: { host: "127.0.0.1", port: 5174, strictPort: true },
})
