package io.qpwgraph.relay

import java.net.URI

internal fun remoteEndpoint(input: String): String? {
    val address = input.trim()
    val url = if ("://" in address) address else "ws://$address"
    val uri = runCatching { URI(url).parseServerAuthority() }.getOrNull() ?: return null
    val scheme = uri.scheme?.lowercase()
    if (scheme != "ws" && scheme != "wss") return null
    val host = uri.host ?: return null
    if (uri.rawUserInfo != null || uri.rawFragment != null || uri.rawQuery != null ||
        uri.rawAuthority.endsWith(':') || '%' in host
    ) return null
    val port = when (uri.port) {
        -1 -> if (scheme == "ws") ":48124" else ""
        in 1..65535 -> ":${uri.port}"
        else -> return null
    }
    return "$scheme://$host$port${uri.rawPath}"
}
