import vue from "@vitejs/plugin-vue"
import { defineConfig } from "vitest/config"
import { aliases } from "./aliases"

export default defineConfig({
  plugins: [vue()],
  resolve: { alias: aliases },
  test: {
    environment: "node",
    restoreMocks: true,
    coverage: { provider: "v8", include: ["src/**/*.{ts,vue}"], exclude: ["src/test/**", "src/**/*.test.ts"] },
  },
})
