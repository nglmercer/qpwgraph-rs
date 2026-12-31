package io.qpwgraph.relay

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RemoteEndpointTest {
    @Test
    fun addresses() {
        assertEquals("ws://pc.local:48124", remoteEndpoint(" pc.local "))
        assertEquals("ws://10.0.2.2:9000", remoteEndpoint("10.0.2.2:9000"))
        assertEquals("ws://[::1]:48124", remoteEndpoint("ws://[::1]"))
        assertEquals("wss://pc.local/graph", remoteEndpoint("wss://pc.local/graph"))
    }

    @Test
    fun rejectsMalformedAndSensitiveAddresses() {
        for (address in listOf("", "ws://", "http://pc", "file:///foo", "ws://a@b", "pc#x",
            "pc?token=1", "bad host", "pc:", "pc:0", "pc:65536", "pc:-1")) {
            assertNull(address, remoteEndpoint(address))
        }
    }
}
