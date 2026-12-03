package app.pilahito.tvdebloater.engine

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiInfo
import android.net.wifi.WifiManager
import android.os.Build
import java.net.Inet4Address
import java.security.MessageDigest
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Native calls are serial while process network binding is in effect. */
internal object WifiOnlyNetwork {
    private val lock = Mutex()
    data class Route(val network: Network, val fingerprint: String?)

    @Suppress("DEPRECATION")
    fun resolve(context: Context, target: String?): Route {
        val ip = target?.let { Ipv4.privateAddress(it) ?: error("Introduce una IPv4 privada de la TV.") }
        val manager = context.getSystemService(ConnectivityManager::class.java)
        val wifi = manager.allNetworks.mapNotNull { n ->
            val caps = manager.getNetworkCapabilities(n) ?: return@mapNotNull null
            if (!caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) null else n to caps
        }
        val candidates = if (ip == null) wifi else wifi.filter { (n, _) ->
            manager.getLinkProperties(n)?.linkAddresses?.any { link ->
                val address = link.address as? Inet4Address ?: return@any false
                val local = Ipv4.parse(address.hostAddress ?: return@any false) ?: return@any false
                val length = link.prefixLength
                if (ip == local || !Ipv4.inPrefix(ip, local, length)) return@any false
                if (length <= 30) {
                    val hostMask = (1L shl (32 - length)) - 1
                    if ((ip and hostMask) == 0L || (ip and hostMask) == hostMask) return@any false
                }
                true
            } == true
        }
        if (candidates.size != 1) error("Conecta el móvil a la Wi-Fi de la TV. La IP debe estar en la misma red local.")
        val (network, caps) = candidates.single()
        val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) caps.transportInfo as? WifiInfo else null
        val fallback = if (wifi.size == 1) context.applicationContext.getSystemService(WifiManager::class.java) else null
        return Route(network, fingerprint(info) ?: fingerprint(runCatching { fallback?.connectionInfo }.getOrNull()))
    }

    private fun fingerprint(info: WifiInfo?): String? {
        val ssid = info?.ssid?.takeUnless { it.isBlank() || it.equals("<unknown ssid>", true) } ?: return null
        val bssid = info.bssid?.lowercase()?.takeIf {
            it.matches(Regex("([0-9a-f]{2}:){5}[0-9a-f]{2}")) &&
                it !in setOf("02:00:00:00:00:00", "00:00:00:00:00:00", "ff:ff:ff:ff:ff:ff")
        } ?: return null
        return MessageDigest.getInstance("SHA-256").digest("$ssid|$bssid".toByteArray())
            .joinToString("") { "%02x".format(it.toInt() and 0xff) }
    }

    suspend fun <T> bound(context: Context, target: String?, trusted: String?, block: () -> T): T = lock.withLock {
        val route = resolve(context, target)
        if (trusted != null && route.fingerprint != trusted) error("La Wi-Fi actual no coincide con la red autorizada.")
        val manager = context.getSystemService(ConnectivityManager::class.java)
        val before = manager.boundNetworkForProcess
        if (!manager.bindProcessToNetwork(route.network)) error("No se pudo limitar la conexión a la Wi-Fi.")
        try {
            block()
        } finally {
            if (!manager.bindProcessToNetwork(before)) manager.bindProcessToNetwork(null)
        }
    }
}
