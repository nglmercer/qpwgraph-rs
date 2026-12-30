import type { UiSnapshot } from "./types"

export const PROTOCOL_VERSION = 1

export interface UiPreview {
  image: string | null
  status: string
}

export interface UiRequestError {
  code: "invalid_request" | "backend" | "service_stopped"
  message: string
  requestId: number
}

type Success =
  | { snapshot: UiSnapshot }
  | { diagnostics: string }
  | { preview: UiPreview }

export type ResponseMessage = { type: "response"; id: number } & (
  | ({ ok: true } & Success)
  | { ok: false; error: UiRequestError }
)

export type ServerMessage =
  | { type: "hello"; protocolVersion: number; backend: string }
  | { type: "event"; event: "snapshot"; snapshot: UiSnapshot }
  | ResponseMessage
