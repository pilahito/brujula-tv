package app.pilahito.tvdebloater.engine

import android.content.Context

internal data class Target(val host: String, val port: Int, val deviceId: String, val legacy: Boolean) {
    companion object {
        fun from(host: String, port: String, id: String, legacy: Boolean): Target {
            val ip = host.trim()
            require(Ipv4.privateAddress(ip) != null) { "Introduce la IP privada de la TV." }
            val name = id.trim().ifBlank { "tv-" + ip.replace('.', '-') }
            require(name.matches(Regex("[a-zA-Z0-9_-]{1,48}"))) { "Identificador: usa 1–48 letras, números, guiones o guiones bajos." }
            return Target(ip, validPort(port), name, legacy)
        }
        fun validPort(port: String): Int = port.trim().toIntOrNull()?.takeIf { it in 1..65535 }
            ?: error("El puerto debe estar entre 1 y 65535.")
    }
}

internal class NetworkPreferences(context: Context) {
    private val prefs = context.getSharedPreferences("transport", Context.MODE_PRIVATE)

    fun target(): Target? {
        val host = prefs.getString("host", null) ?: return null
        val port = prefs.getInt("port", 0)
        return runCatching {
            Target.from(host, port.toString(), prefs.getString("device", "").orEmpty(), prefs.getBoolean("legacy", false))
        }.getOrNull()
    }

    fun saveTarget(value: Target) {
        val same = target() == value
        prefs.edit().putString("host", value.host).putInt("port", value.port)
            .putString("device", value.deviceId).putBoolean("legacy", value.legacy).apply {
            if (!same) remove("wifi").putBoolean("automatic", false)
        }.apply()
    }

    fun trustFingerprint(): String? = prefs.getString("wifi", null)
    fun saveNetwork(value: String) = prefs.edit().putString("wifi", value).apply()
    fun clearNetwork() = prefs.edit().remove("wifi").putBoolean("automatic", false).apply()
    fun automatic(): Boolean = prefs.getBoolean("automatic", false)
    fun setAutomatic(value: Boolean) = prefs.edit().putBoolean("automatic", value).apply()
    fun lastAutomatic(): String = prefs.getString("automatic_result", "").orEmpty()
    fun saveAutomaticResult(value: String) = prefs.edit().putString("automatic_result", value.take(300)).apply()
}
