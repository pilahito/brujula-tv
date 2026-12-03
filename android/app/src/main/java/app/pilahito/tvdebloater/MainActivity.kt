package app.pilahito.tvdebloater

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.pilahito.tvdebloater.engine.Target
import org.json.JSONObject

class MainActivity : ComponentActivity() {
    private val model by viewModels<TvModel>()
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = darkColorScheme(
                primary = Color(0xFF66E6E0), secondary = Color(0xFFA8CDC9),
                background = Color(0xFF0A1420), surface = Color(0xFF132334),
            )) {
                TvScreen(model)
            }
        }
    }
}

private data class ConfirmAction(val title: String, val body: String, val run: () -> Unit)
private val tvProfiles = listOf(
    "google_base" to "Google TV / Android TV",
    "sony" to "Sony",
    "xiaomi" to "Xiaomi",
    "tcl_philips" to "TCL / Philips",
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TvScreen(model: TvModel) {
    val context = LocalContext.current
    var host by rememberSaveable { mutableStateOf(model.savedTarget?.host.orEmpty()) }
    var port by rememberSaveable { mutableStateOf(model.savedTarget?.port?.toString().orEmpty()) }
    var id by rememberSaveable { mutableStateOf(model.savedTarget?.deviceId.orEmpty()) }
    var legacy by rememberSaveable { mutableStateOf(model.savedTarget?.legacy ?: false) }
    var code by remember { mutableStateOf("") } // never stored in saved-instance state
    var pairingPort by rememberSaveable { mutableStateOf("") }
    var trustFirst by remember { mutableStateOf(false) }
    var profile by rememberSaveable { mutableStateOf(tvProfiles.first().first) }
    var packages by rememberSaveable { mutableStateOf("") }
    var fluid by rememberSaveable { mutableStateOf(true) }
    var allowLauncher by rememberSaveable { mutableStateOf(false) }
    var signerPin by remember { mutableStateOf("") }
    var localError by remember { mutableStateOf("") }
    var confirm by remember { mutableStateOf<ConfirmAction?>(null) }
    val ready = model.engineAvailable && model.busy == null
    val currentTarget = runCatching { Target.from(host, port, id, legacy) }.getOrNull()
    val paired = model.savedTarget != null && model.savedTarget == currentTarget
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        localError = if (it[Manifest.permission.ACCESS_FINE_LOCATION] == true)
            "Permiso concedido. Pulsa de nuevo para revisar y autorizar esta Wi-Fi."
        else "Android puede ocultar la identidad Wi-Fi sin ubicación precisa; la automatización queda desactivada."
    }

    fun useTarget(action: (Target) -> Unit) {
        localError = ""
        val target = runCatching { Target.from(host, port, id, legacy) }.getOrElse {
            localError = it.message ?: "Revisa la dirección y el puerto."
            return
        }
        action(target)
    }

    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text("BRÚJULA TV", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
            Text("Tu TV, bajo control", style = MaterialTheme.typography.headlineMedium)
            Text("Conexión local por Wi-Fi. Revisa antes de cambiar.", style = MaterialTheme.typography.bodyMedium)
            if (!model.engineAvailable) {
                Text("Motor Rust no incluido o no compatible con este dispositivo. Las acciones de red están bloqueadas.",
                    color = MaterialTheme.colorScheme.error)
            }
            model.busy?.let {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    CircularProgressIndicator(Modifier.size(21.dp), strokeWidth = 2.dp)
                    Text(model.progress?.let { pct -> "$it · $pct" } ?: it)
                }
            }
            if (localError.isNotBlank()) Text(localError, color = MaterialTheme.colorScheme.error)
            if (model.message.isNotBlank()) Text(model.message)

            Section("1 · Encuentra y conecta tu TV") {
                OutlinedButton(onClick = model::discover, enabled = ready) { Text("Buscar por Wi-Fi") }
                model.devices?.let { list ->
                    repeat(list.length().coerceAtMost(12)) { index ->
                        val entry = list.optJSONObject(index) ?: return@repeat
                        val address = entry.optString("host", entry.optString("address"))
                        val name = entry.optString("name", address.ifBlank { "Dispositivo" })
                        val type = entry.optString("kind", entry.optString("platform")).lowercase()
                        val connectionPort = entry.optInt("connect_port", entry.optInt("port"))
                        val isTizen = "tizen" in type || "smartthings" in type || entry.optBoolean("read_only")
                        if (isTizen || type == "television") {
                            Text("$name · Solo descubrimiento", style = MaterialTheme.typography.bodySmall)
                        } else if (address.isNotBlank() && connectionPort in 1..65535) {
                            if (type == "adb_tls_pairing") {
                                TextButton(onClick = {
                                    if (host != address) { port = ""; id = "" }
                                    host = address; pairingPort = connectionPort.toString()
                                    legacy = false; trustFirst = false
                                }, enabled = ready) { Text("$name · Puerto de emparejamiento: $connectionPort") }
                            } else if (type == "adb_tls_connect" || type == "adb") {
                                TextButton(onClick = {
                                    if (host != address) pairingPort = ""
                                    host = address; port = connectionPort.toString()
                                    id = entry.optString("device_id").take(48)
                                    legacy = type == "adb"; trustFirst = false
                                }, enabled = ready) { Text("$name · $address:$connectionPort" + if (type == "adb") " (ADB clásico)" else "") }
                            }
                        }
                    }
                }
                Text("Samsung con Tizen no admite estas operaciones ADB. Para las teclas usa el mando separado.")
                TextButton(onClick = {
                    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://www.samsung.com/us/smartthings/"))) }
                        .onFailure { localError = "No hay navegador disponible." }
                }) { Text("Ayuda oficial de SmartThings ↗") }
                Field(host, { host = it.take(15) }, "IP privada de la TV", KeyboardType.Uri)
                Field(port, { port = it.take(5) }, "Puerto de conexión", KeyboardType.Number)
                Field(id, { id = it.take(48) }, "Identificador opcional de la TV")
                Toggle("ADB clásico, solo si lo activaste en tu TV", legacy) { legacy = it; trustFirst = false }
                if (!legacy) {
                    Field(pairingPort, { pairingPort = it.take(5) }, "Puerto de emparejamiento", KeyboardType.Number)
                    OutlinedTextField(code, { code = it.filter(Char::isDigit).take(6) }, Modifier.fillMaxWidth(),
                        label = { Text("Código de 6 cifras") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                        visualTransformation = PasswordVisualTransformation())
                    Button(onClick = {
                        useTarget { target ->
                            val currentCode = code
                            code = ""
                            model.pair(target, pairingPort, currentCode)
                        }
                    }, enabled = ready) { Text("Emparejar") }
                    Toggle("Confío en el primer certificado de mi TV", trustFirst) { trustFirst = it }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { useTarget { model.connect(it, trustFirst.also { trustFirst = false }) } },
                        enabled = ready) { Text("Conectar") }
                    OutlinedButton(onClick = { useTarget(model::status) }, enabled = ready && paired) { Text("Escanear") }
                }
            }

            SamsungRemote(model.engineAvailable, model.busy != null)
            DnsPanel(model.engineAvailable, model.busy != null)

            Section("2 · Decide qué optimizar") {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for ((key, label) in tvProfiles) FilterChip(selected = profile == key,
                        onClick = { profile = key }, label = { Text(label) })
                }
                OutlinedTextField(packages, { packages = it.take(8000) }, Modifier.fillMaxWidth(),
                    label = { Text("Paquetes concretos (opcional)") }, placeholder = { Text("com.ejemplo.app") }, maxLines = 4)
                Text("Sin paquetes escritos, el perfil puede proponer sugerencias. Revisa la lista y los bloqueos del motor.",
                    style = MaterialTheme.typography.bodySmall)
                Toggle("Fluidez: escala de animaciones", fluid) { fluid = it }
                Toggle("Permitir propuestas para el launcher", allowLauncher) { allowLauncher = it }
                Button(onClick = { useTarget { model.preview(it, profile, packages, fluid, allowLauncher) } },
                    enabled = ready && paired) { Text("Previsualizar plan") }
                model.plan?.takeIf { it.target == currentTarget }?.let { preview ->
                    Button(onClick = {
                        confirm = ConfirmAction("Aplicar este plan a la TV",
                            "${preview.target.deviceId} · ${preview.target.host}\n\n${reviewPlan(preview.details)}",
                        ) { model.apply(preview) }
                    }, enabled = ready) { Text("Revisar y aplicar") }
                }
                OutlinedButton(onClick = {
                    useTarget { target ->
                        confirm = ConfirmAction("Restaurar cambios",
                            "Solo intentará revertir los cambios registrados por Brújula TV en ${target.deviceId} (${target.host}).") {
                            model.restore(target)
                        }
                    }
                }, enabled = ready && paired) { Text("Restaurar") }
            }

            Section("3 · Automatización autorizada") {
                Text("Solo ajustes de animación. Nunca instala ni desactiva apps. Solo en el mismo punto de acceso Wi-Fi autorizado con depuración inalámbrica.")
                if (model.scopeTrusted) Text("Red local autorizada. Identificador guardado en el teléfono.", style = MaterialTheme.typography.bodySmall)
                if (model.lastAutomatic.isNotBlank()) Text(model.lastAutomatic, style = MaterialTheme.typography.bodySmall)
                if (!model.automatic) {
                    TextButton(onClick = {
                        val permissions = buildList {
                            add(Manifest.permission.ACCESS_COARSE_LOCATION)
                            add(Manifest.permission.ACCESS_FINE_LOCATION)
                            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) add(Manifest.permission.NEARBY_WIFI_DEVICES)
                        }
                        permission.launch(permissions.toTypedArray())
                    }) { Text("Permitir verificar mi Wi-Fi") }
                    Button(onClick = {
                        useTarget { target ->
                            confirm = ConfirmAction("Autorizar animaciones automáticas",
                                "Brújula TV puede repetir el ajuste de animación en ${target.deviceId} en esta Wi‑Fi. Puedes desactivarlo en cualquier momento.") {
                                model.enableAuto(target)
                            }
                        }
                    }, enabled = ready && paired && !legacy) { Text("Autorizar en esta Wi-Fi") }
                } else {
                    OutlinedButton(onClick = model::disableAuto, enabled = model.busy == null) { Text("Desactivar automatización") }
                }
            }

            Section("4 · Instalar apps revisadas") {
                Text("Brújula TV consulta la firma del APK. No instala nada sin tu aprobación y una huella SHA‑256 confirmada por una fuente independiente.")
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for ((key, label) in listOf("flauncher" to "FLauncher", "smart_tube" to "SmartTube")) {
                        OutlinedButton(onClick = { useTarget { model.prepareApk(it, key); signerPin = "" } },
                            enabled = ready && paired) { Text("Revisar $label") }
                    }
                }
                model.apk?.takeIf { it.target == currentTarget }?.let { apk ->
                    Text("Paquete: ${apk.packageName}")
                    Text("Certificado detectado: ${apk.signerSha256}")
                    Text("Archivo SHA‑256: ${apk.fileSha256}")
                    Field(signerPin, { signerPin = it.take(100) }, "Huella aprobada de otra fuente")
                    Button(onClick = {
                        val pin = signerPin
                        confirm = ConfirmAction("Instalar en ${apk.target.deviceId}",
                            "${apk.packageName}\n\nLa instalación se inicia solo si la firma coincide con tu huella.") {
                            model.installApk(apk, pin)
                        }
                    }, enabled = ready && signerPin.isNotBlank()) { Text("Revisar e instalar") }
                    Text("Si no puedes verificar la huella, no uses este botón. Instala el APK manualmente en la TV solo desde una fuente que conozcas.",
                        style = MaterialTheme.typography.bodySmall)
                }
            }

            model.output?.let { result ->
                Section("Resultado del motor") { Text(result.toString(2).take(6500)) }
            }
        }
    }

    confirm?.let { action ->
        AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text(action.title) },
            text = { Text(action.body, Modifier.heightIn(max = 300.dp).verticalScroll(rememberScrollState())) },
            dismissButton = { TextButton(onClick = { confirm = null }) { Text("Cancelar") } },
            confirmButton = {
                Button(onClick = { confirm = null; action.run() }, enabled = ready) { Text("Confirmar") }
            },
        )
    }
}

private fun reviewPlan(data: JSONObject): String = buildString {
    for ((key, label) in listOf("changes" to "Cambios", "blocked" to "Bloqueados")) {
        append(label); append(":\n")
        val item = data.opt(key)
        append(if (item == null || item == JSONObject.NULL) "—" else item.toString())
        append("\n\n")
    }
}

@Composable
private fun Field(value: String, write: (String) -> Unit, label: String, type: KeyboardType = KeyboardType.Text) {
    OutlinedTextField(value, write, Modifier.fillMaxWidth(), label = { Text(label) },
        singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = type))
}

@Composable
private fun Toggle(label: String, value: Boolean, change: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Checkbox(value, change)
        Text(label, style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
private fun Section(title: String, content: @Composable ColumnScope.() -> Unit) {
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary)
            content()
        }
    }
}
