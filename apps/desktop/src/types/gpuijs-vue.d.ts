export class Window {
  constructor(options?: { width?: number; height?: number; title?: string })
  setSize(width: number, height: number): void
  setTitle(title: string): void
}

export function render(app: unknown, win?: Window): void
