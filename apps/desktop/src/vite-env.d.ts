/// <reference types="vite/client" />

declare module "virtual:windrust.css"

interface ImportMetaEnv {
  readonly VITE_GRAPH_TRANSPORT?: "auto" | "mock" | "ws" | "desktop"
}
