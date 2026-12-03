package app.pilahito.tvdebloater

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import app.pilahito.tvdebloater.engine.NativeEngine
import app.pilahito.tvdebloater.engine.NetworkPreferences
import app.pilahito.tvdebloater.engine.PackageVerifier
import app.pilahito.tvdebloater.engine.PeriodicTvWork
import app.pilahito.tvdebloater.engine.ReviewedApk
import app.pilahito.tvdebloater.engine.Target
import app.pilahito.tvdebloater.engine.WifiOnlyNetwork
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import org.json.JSONArray
import org.json.JSONObject

internal data class PlanPreview(val target: Target, val id: String, val details: JSONObject)

internal class TvModel(app: Application) : AndroidViewModel(app) {
    private val context = app.applicationContext
    private val preferences = NetworkPreferences(context)
    val engineAvailable = NativeEngine.available()
    var savedTarget by mutableStateOf(preferences.target())
        private set
    var scopeTrusted by mutableStateOf(preferences.trustFingerprint() != null)
        private set
    var automatic by mutableStateOf(preferences.automatic())
        private set
    var lastAutomatic by mutableStateOf(preferences.lastAutomatic())
        private set
    var busy by mutableStateOf<String?>(null)
        private set
    var progress by mutableStateOf<String?>(null)
        private set
    var message by mutableStateOf("")
        private set
    var output by mutableStateOf<JSONObject?>(null)
        private set
    var devices by mutableStateOf<JSONArray?>(null)
        private set
    var plan by mutableStateOf<PlanPreview?>(null)
        private set
    var apk by mutableStateOf<ReviewedApk?>(null)
        private set

    private fun sync() {
        savedTarget = preferences.target()
        scopeTrusted = preferences.trustFingerprint() != null
        automatic = preferences.automatic()
        lastAutomatic = preferences.lastAutomatic()
    }

    private fun launch(label: String, body: suspend () -> Unit) {
        if (busy != null) return
        busy = label
        message = ""
        viewModelScope.launch {
            try { body() }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { message = e.message.orEmpty().take(500).ifBlank { "Operación no disponible." } }
            finally { busy = null; sync() }
        }
    }

    private fun remembered(target: Target) {
        val changed = preferences.target() != target
        preferences.saveTarget(target)
        if (changed) {
            PeriodicTvWork.cancel(context)
            plan = null
            apk = null
        }
    }

    fun discover() = launch("Buscando en la Wi-Fi") {
        val response = NativeEngine.request(context, "discover")
        devices = response.optJSONArray("devices") ?: response.optJSONArray("value")
        output = response
        message = "Búsqueda local completada."
    }

    fun pair(target: Target, port: String, code: String) = launch("Emparejando") {
        require(!target.legacy) { "El emparejamiento con código solo está disponible con depuración inalámbrica." }
        require(code.matches(Regex("[0-9]{6}"))) { "Introduce el código de seis cifras de la TV." }
        output = NativeEngine.request(context, "pair", target, JSONObject()
            .put("pairing_port", Target.validPort(port)).put("code", code))
        message = "Emparejamiento completado. Ahora pulsa Conectar con el puerto de conexión de la TV."
    }

    fun connect(target: Target, trustFirst: Boolean) = launch("Conectando") {
        output = NativeEngine.request(context, "connect", target, JSONObject().put("approve_first_cert", trustFirst))
        remembered(target)
        message = "Conexión comprobada."
    }

    fun status(target: Target) = launch("Leyendo estado e inventario") {
        output = NativeEngine.request(context, "status", target)
        message = "Estado actualizado."
    }

    fun preview(target: Target, profile: String, packageText: String, fluid: Boolean, launcher: Boolean) =
        launch("Preparando plan sin cambios") {
            val packages = packageText.split(',', '\n', ' ').filter(String::isNotBlank).distinct()
            require(packages.size <= 100 && packages.all { it.matches(Regex("[A-Za-z0-9_]+(\\.[A-Za-z0-9_]+)+")) }) {
                "Usa nombres de paquete Android válidos (máx. 100)."
            }
            plan = null
            val reply = NativeEngine.request(context, "plan", target, JSONObject()
                .put("profile", profile).put("packages", JSONArray(packages)).put("fluid", fluid)
                .put("allow_launcher", launcher))
            output = reply
            val id = reply.optString("plan_id")
            if (id.isNotBlank()) plan = PlanPreview(target, id, reply)
            message = if (plan == null) "El motor no devolvió un plan aplicable." else "Revisa los cambios antes de aplicar."
        }

    fun apply(approved: PlanPreview) = launch("Aplicando plan aprobado") {
        check(plan == approved) { "El plan cambió. Vuelve a revisarlo." }
        output = NativeEngine.request(context, "apply", approved.target, JSONObject().put("plan_id", approved.id))
        plan = null
        message = "Operación terminada. Revisa el resultado y conserva la opción de restaurar."
    }

    fun restore(target: Target) = launch("Restaurando cambios registrados") {
        output = NativeEngine.request(context, "restore", target)
        plan = null
        message = "Restauración solicitada; el resultado indica qué se pudo revertir."
    }

    fun enableAuto(target: Target) = launch("Guardando autorización de Wi-Fi") {
        require(!target.legacy && preferences.target() == target) { "Conecta primero con la TV por depuración inalámbrica." }
        val fingerprint = WifiOnlyNetwork.resolve(context, target.host).fingerprint
            ?: error("Android oculta el identificador de Wi-Fi. Habilita ubicación y concede el permiso desde este control.")
        output = NativeEngine.request(context, "enable_auto", target, JSONObject()
            .put("network_id", fingerprint).put("consent", true), fingerprint)
        preferences.saveNetwork(fingerprint)
        preferences.setAutomatic(true)
        PeriodicTvWork.schedule(context)
        message = "Automatización habilitada solo en esta Wi-Fi; no instala ni desactiva aplicaciones."
    }

    fun disableAuto() {
        if (busy != null) return
        val target = preferences.target()
        val trust = preferences.trustFingerprint()
        // Stop local Android work immediately, even when away from the trusted Wi-Fi.
        preferences.clearNetwork()
        PeriodicTvWork.cancel(context)
        sync()
        launch("Desactivando automatización") {
            if (target != null && trust != null) {
                try { NativeEngine.request(context, "disable_auto", target, JSONObject().put("network_id", trust), trust) }
                catch (e: CancellationException) { throw e }
                catch (_: Exception) {
                    message = "Automatización local desactivada. No se pudo confirmar la cancelación en el motor desde esta red."
                    return@launch
                }
            }
            message = "Automatización desactivada."
        }
    }

    fun prepareApk(target: Target, app: String) = launch("Descargando APK para revisar") {
        apk = null
        val response = coroutineScope {
            val poll = launch {
                while (isActive) {
                    val state = NativeEngine.progress()
                    val received = state?.optLong("received", -1) ?: -1
                    val total = state?.optLong("total", -1) ?: -1
                    progress = if (received >= 0 && total > 0) "${(received * 100.0 / total).toInt().coerceIn(0, 100)} %" else null
                    delay(450)
                }
            }
            try { NativeEngine.request(context, "install_prepare", target, JSONObject().put("app", app)) }
            finally { poll.cancel(); progress = null }
        }
        apk = PackageVerifier.review(context, target, app, response)
        output = null
        message = "APK analizado. Introduce el certificado aprobado usando una referencia independiente."
    }

    fun installApk(review: ReviewedApk, approvedPin: String) = launch("Instalando el APK aprobado en la TV") {
        check(apk == review) { "Revisa nuevamente el APK." }
        val pin = PackageVerifier.fingerprint(approvedPin)
            ?: error("Falta la huella SHA‑256 aprobada (64 caracteres hexadecimales).")
        require(pin == review.signerSha256) { "La firma no coincide con el certificado que aprobaste." }
        output = NativeEngine.request(context, "install_confirm", review.target, JSONObject()
            .put("download_id", review.downloadId).put("archive_path", review.archivePath)
            .put("consent", true).put("package_name", review.packageName)
            .put("signer_sha256", review.signerSha256).put("approved_signer_sha256", pin))
        apk = null
        message = "Instalación solicitada. Revisa el resultado del dispositivo."
    }
}
