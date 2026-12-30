export class GraphError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly requestId?: number,
  ) {
    super(message)
    this.name = "GraphError"
  }
}
