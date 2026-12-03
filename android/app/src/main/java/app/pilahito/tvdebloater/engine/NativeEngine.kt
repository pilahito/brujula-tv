package app.pilahito.tvdebloater.engine

import android.content.Context
import android.net.wifi.WifiManager
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

object NativeEngine {
    private val loaded by lazy { runCatching { System.loadLibrary("tv_optimizer_core") } }
    @JvmStatic external fun nativeRequest(request: String): String

    internal fun directory(context: Context): File = File(context.noBackupFilesDir, "tv-engine")
    internal fun available(): Boolean = loaded.isSuccess

    internal suspend fun request(
        context: Context,
        op: String,
        target: Target? = null,
        options: JSONObject = JSONObject(),
        trustedWifi: String? = null,
        stillAuthorized: () -> Boolean = { true },
    ): JSONObject = withContext(Dispatchers.IO) {
        if (!available()) error("Motor Rust no incluido o incompatible con este dispositivo.")
        val directory = directory(context)
        check(directory.isDirectory || directory.mkdirs()) { "No se puede iniciar el almacenamiento del motor." }
        options.put("op", op).put("data_dir", directory.absolutePath)
        target?.let {
            options.put("host", it.host).put("connect_port", it.port).put("device_id", it.deviceId)
            if (it.legacy) options.put("legacy", true)
        }
        val execute: () -> JSONObject = {
            check(stillAuthorized()) { "La autorización de automatización ya no está vigente." }
            val multicast = if (op == "discover") context.applicationContext
                .getSystemService(WifiManager::class.java).createMulticastLock("tv-discovery") else null
            val raw = try {
                multicast?.acquire()
                nativeRequest(options.toString())
            } catch (_: UnsatisfiedLinkError) {
                error("La interfaz del motor Rust no coincide con esta aplicación.")
            } finally {
                if (multicast?.isHeld == true) multicast.release()
            }
            val reply = JSONObject(raw)
            if (!reply.optBoolean("ok")) {
                val info = reply.opt("error")
                val error = if (info is JSONObject) info.optString("message") else info?.toString().orEmpty()
                error(error.take(800).ifBlank { "El motor no pudo completar la operación." })
            }
            reply.optJSONObject("result") ?: JSONObject().put("value", reply.opt("result"))
        }
        if (op == "dns_config") execute() else WifiOnlyNetwork.bound(context, target?.host, trustedWifi) { execute() }
    }

    /** Read-only progress snapshot. Native dispatch does not touch the network for this operation. */
    internal suspend fun progress(): JSONObject? = withContext(Dispatchers.IO) {
        if (!available()) null else runCatching {
            JSONObject(nativeRequest(JSONObject().put("op", "progress").toString())).optJSONObject("result")
        }.getOrNull()
    }
}
