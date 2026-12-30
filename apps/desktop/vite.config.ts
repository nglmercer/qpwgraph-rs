import vue from "@vitejs/plugin-vue"
import { createBundledWasmCompiler } from "@windrust/wasm"
import { readFile, readdir } from "node:fs/promises"
import { resolve } from "node:path"
import type { Plugin } from "vite"
import { fileURLToPath, URL } from "node:url"
import { defineConfig } from "vite"

async function utilities(files: string[]) {
  const binary = new URL(import.meta.resolve('@windrust/wasm/module.wasm'))
  const compiler = await createBundledWasmCompiler({ moduleSource: await readFile(binary) })
  try {
    for (const path of files.sort()) {
      // Extract class and :class literals, ignoring scripts and unrelated directives.
      const source = await readFile(path, 'utf8')
      const candidates = compiler.extractCandidates(source, path)
      compiler.updateSourceWithCandidates(path, source, path, candidates)
    }
    return compiler.build()
  } finally {
    compiler.free()
  }
}

function windrust(): Plugin {
  const id = 'virtual:windrust.css'
  return {
    name: 'windrust',
    resolveId(name) {
      if (name === id) return '\0' + id
    },
    async load(name) {
      if (name !== '\0' + id) return
      const src = resolve(this.environment.config.root, 'src')
      const files = (await readdir(src, { recursive: true }))
        .filter((file) => file.endsWith('.vue'))
        .map((file) => resolve(src, file))
      for (const path of files) this.addWatchFile(path)
      const { css, diagnostics } = await utilities(files)
      const errors: string[] = []
      for (const diagnostic of diagnostics) {
        const message = diagnostic.source + ': ' + diagnostic.message
        if (diagnostic.severity === 'error') errors.push(message)
        else this.warn(message)
      }
      if (errors.length) this.error(errors.join('\n'))
      return css
    },
    handleHotUpdate(ctx) {
      if (!ctx.file.endsWith('.vue')) return
      const style = ctx.server.moduleGraph.getModuleById('\0' + id)
      if (style) {
        ctx.server.moduleGraph.invalidateModule(style)
        return [...ctx.modules, style]
      }
    },
  }

}
export default defineConfig({
  plugins: [vue(), windrust()],
  resolve: {
    alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
  },
  server: {
    host: "127.0.0.1",
    port: 5174,
  },
})
