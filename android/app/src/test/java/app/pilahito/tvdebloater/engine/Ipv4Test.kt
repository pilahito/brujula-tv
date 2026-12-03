package app.pilahito.tvdebloater.engine

import org.junit.Assert.*
import org.junit.Test

class Ipv4Test {
    @Test fun onlyPrivateNumericIpv4() {
        for (ip in listOf("10.0.0.2", "172.16.0.2", "172.31.0.2", "192.168.1.2"))
            assertNotNull(Ipv4.privateAddress(ip))
        for (ip in listOf("8.8.8.8", "localhost", "127.0.0.1", "169.254.1.2", "172.32.0.1", "::1", "010.0.0.2", "10.1.0.256"))
            assertNull(Ipv4.privateAddress(ip))
    }

    @Test fun addressMustBeOnLink() {
        val wifi = Ipv4.parse("192.168.10.8")!!
        assertTrue(Ipv4.inPrefix(Ipv4.parse("192.168.10.200")!!, wifi, 24))
        assertFalse(Ipv4.inPrefix(Ipv4.parse("192.168.11.200")!!, wifi, 24))
        assertFalse(Ipv4.inPrefix(Ipv4.parse("192.168.10.200")!!, wifi, 0))
    }
}
