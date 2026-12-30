export function validPort(port: string) {
  // Port zero explicitly asks the host to bind an ephemeral port.
  return /^\d+$/.test(port.trim()) && Number(port) <= 65535
}

export function validPin(pin: string) {
  // An empty PIN generates a host PIN or uses stored credentials on the client.
  return pin === "" || new TextEncoder().encode(pin).length >= 6
}

export function parseRelayTarget(input: string) {
  const text = input.trim()
  const qr = /^qpw-relay:\/\/([^?]+)(?:\?(.*))?$/.exec(text)
  const target = qr ? qr[1].replace(/\/+$/, "") : text
  const match = /^(\[[\da-f:.]+\]|[\w-]+(?:\.[\w-]+)*\.?):(\d+)$/i.exec(target)
  if (!match || !validPort(match[2]) || Number(match[2]) === 0) return null
  try {
    // URL checks IPv4 and bracketed IPv6 without resolving hostnames.
    new URL(`http://${target}`)
  } catch {
    return null
  }
  const field = qr?.[2]?.split("&").find((pair) => /^(pin|pinEncoded)=/.test(pair))
  let pin: string | undefined
  if (field) {
    const value = field.slice(field.indexOf("=") + 1)
    try {
      pin = (field.startsWith("pin=") ? value : decodeURIComponent(value)).trim()
    } catch {
      return null
    }
  }
  if (pin && !validPin(pin)) return null
  return { target, pin }
}
