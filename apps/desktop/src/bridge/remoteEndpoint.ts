export function remoteEndpoint(input: string): string | null {
  const address = input.trim()
  if (!address || /[\s\\?#@]/.test(address)) return null
  const target = address.includes("://") ? address : `ws://${address}`
  const authority = /^wss?:\/\/([^/]+)/i.exec(target)?.[1]
  if (!authority || authority.endsWith(":")) return null
  try {
    const url = new URL(target)
    if (url.port === "0") return null
    // URL normalizes an explicit :80 away, so check the original authority.
    if (url.protocol === "ws:" && !/:\d+$/.test(authority)) url.port = "48124"
    return url.href
  } catch {
    return null
  }
}
