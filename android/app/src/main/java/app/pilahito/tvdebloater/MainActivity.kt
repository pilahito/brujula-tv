package app.pilahito.tvdebloater

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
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
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.pilahito.tvdebloater.engine.Target
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : ComponentActivity() {
    private val model by viewModels<TvModel>()
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Remove only legacy values owned by this app; never change system or TV DNS.
        val oldDns = getSharedPreferences("private_dns_guide", MODE_PRIVATE)
        if (oldDns.contains("pihole_ip") || oldDns.contains("pihole_host")) {
            oldDns.edit().remove("pihole_ip").remove("pihole_host").apply()
        }
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            MaterialTheme(colorScheme = darkColorScheme(
                primary = BrujulaCyan, onPrimary = Color(0xFF082429), secondary = Color(0xFFA8CDC9),
                background = BrujulaBackground, surface = BrujulaPanel, surfaceVariant = BrujulaPanel,
                outline = BrujulaBorder, onSurfaceVariant = BrujulaMuted,
            )) {
                TvScreen(model)
            }
        }
    }
}

private data class ConfirmAction(val title: String, val body: String, val run: () -> Unit)
private data class PreviewDraft(
    val target: Target?,
    val profile: String,
    val packages: List<String>,
    val fluid: Boolean,
    val launcher: Boolean,
)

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
    var tabName by rememberSaveable { mutableStateOf(ConsoleTab.Radar.name) }
    var showManual by rememberSaveable { mutableStateOf(false) }
    var technicalDetails by rememberSaveable { mutableStateOf(false) }
    var previewed by remember { mutableStateOf<PreviewDraft?>(null) }
    val screen = ConsoleTab.valueOf(tabName)
    val panelStates = rememberSaveableStateHolder()
    val ready = model.engineAvailable && model.busy == null
    val currentTarget = runCatching { Target.from(host, port, id, legacy) }.getOrNull()
    val paired = model.savedTarget != null && model.savedTarget == currentTarget
    val currentDraft = PreviewDraft(currentTarget, profile, packageNames(packages), fluid, allowLauncher)
    val selectedPlan = model.plan?.takeIf { it.target == currentTarget }
    val planIsCurrent = selectedPlan != null && currentDraft == previewed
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

    ConsoleFrame(
        screen = screen,
        select = { tabName = it.name; localError = "" },
        busyLabel = model.busy?.let { running -> model.progress?.let { "$running · $it" } ?: running },
    ) { insets ->
        Box(Modifier.fillMaxSize().padding(insets).imePadding(), contentAlignment = Alignment.TopCenter) {
            panelStates.SaveableStateProvider(screen.name) {
                Column(
                    Modifier.widthIn(max = 680.dp).fillMaxSize().verticalScroll(rememberScrollState()).padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (!model.engineAvailable) ConsoleNotice(
                        "Motor Rust no incluido o incompatible con este dispositivo. Las acciones de red están bloqueadas.",
                        problem = true,
                    )
                    if (screen == ConsoleTab.Radar || screen == ConsoleTab.Optimizar) {
                        ConsoleNotice(localError, problem = true)
                        if (localError.isBlank()) ConsoleNotice(model.message)
                    }
                    when (screen) {
                        ConsoleTab.Radar -> {
                            ConsoleHero(ConsoleTab.Radar, "Encuentra tu televisor",
                                "Busca en tu red local o introduce los datos de conexión de la TV.") {
                                Button(onClick = { localError = ""; model.discover() }, enabled = ready,
                                    modifier = Modifier.fillMaxWidth()) { Text("Buscar por Wi-Fi") }
                            }
                            Section("En tu red") {
                                val devices = model.devices
                                if (devices == null) {
                                    Text("Todavía no has buscado equipos.", color = BrujulaMuted)
                                } else if (devices.length() == 0) {
                                    Text("No aparecieron equipos. También puedes usar la IP manual.", color = BrujulaMuted)
                                }
                                devices?.let { list ->
                                    repeat(list.length().coerceAtMost(12)) { index ->
                                        val entry = list.optJSONObject(index) ?: return@repeat
                                        val address = entry.optString("host", entry.optString("address"))
                                        val name = entry.optString("name", address.ifBlank { "Dispositivo" })
                                        val type = entry.optString("kind", entry.optString("platform")).lowercase()
                                        val connectionPort = entry.optInt("connect_port", entry.optInt("port"))
                                        val isTizen = "tizen" in type || "smartthings" in type || entry.optBoolean("read_only")
                                        if (isTizen || type == "television") {
                                            Row(
                                                Modifier.fillMaxWidth().padding(vertical = 3.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                            ) {
                                                Text(name, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                                                if (isTizen) TextButton(onClick = { tabName = ConsoleTab.Samsung.name }) { Text("Abrir mando") }
                                                else LivePill("Solo detección")
                                            }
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

                            }
                            Section("Conexión manual") {
                                if (paired) LivePill("TV verificada", accent = true)
                                Text("Usa el puerto de conexión que aparece en Depuración inalámbrica.",
                                    color = BrujulaMuted, style = MaterialTheme.typography.bodySmall)
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Field(host, { host = it.take(15) }, "IP privada", KeyboardType.Uri, Modifier.weight(1.25f))
                                    Field(port, { port = it.take(5) }, "Puerto", KeyboardType.Number, Modifier.weight(.75f))
                                }
                                Field(id, { id = it.take(48) }, "Identificador opcional de la TV")
                                Toggle("ADB clásico, solo si lo activaste en tu TV", legacy) { legacy = it; trustFirst = false }
                                if (!legacy) {
                                    Text("Emparejamiento inalámbrico", style = MaterialTheme.typography.labelLarge)
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                        Field(pairingPort, { pairingPort = it.take(5) }, "Puerto para código", KeyboardType.Number, Modifier.weight(1f))
                                        OutlinedTextField(code, { code = it.filter(Char::isDigit).take(6) }, Modifier.weight(1f),
                                            label = { Text("Código de 6 cifras") }, singleLine = true,
                                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                                            visualTransformation = PasswordVisualTransformation())
                                    }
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
                        }
                        ConsoleTab.Optimizar -> {
                            ConsoleHero(ConsoleTab.Optimizar, "Prepara, revisa y aplica",
                                if (paired) "TV verificada · $host" else "Vincula una TV Android para generar un plan.") {
                                if (!paired) OutlinedButton(onClick = { tabName = ConsoleTab.Radar.name }) { Text("Ir a Radar") }
                            }
                            Section("Plan de optimización") {
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    for ((key, label) in tvProfiles) FilterChip(selected = profile == key,
                                        onClick = { if (profile != key) { profile = key; packages = "" } },
                                        label = { Text(label) })
                                }
                                Toggle("Fluidez: escala de animaciones", fluid) { fluid = it }
                                Toggle("Permitir propuestas para el launcher", allowLauncher) { allowLauncher = it }
                                selectedPlan?.takeIf { previewed?.profile == profile }?.details?.optJSONArray("available")?.let { rows ->
                                    PackageChoices(rows, currentDraft.packages) { packageName, select ->
                                        val values = currentDraft.packages.toMutableSet()
                                        if (select && values.size >= 25) localError = "El motor admite hasta 25 paquetes por plan."
                                        else {
                                            if (select) values.add(packageName) else values.remove(packageName)
                                            packages = values.joinToString(", ")
                                            localError = ""
                                        }
                                    }
                                }
                                TextButton(onClick = { showManual = !showManual }) {
                                    Text(if (showManual) "Ocultar entrada manual" else "Entrada manual de paquetes")
                                }
                                if (showManual) OutlinedTextField(packages, { packages = it.take(8000) }, Modifier.fillMaxWidth(),
                                    label = { Text("Nombres de paquete Android") }, placeholder = { Text("com.ejemplo.app") }, maxLines = 4)
                                if (selectedPlan != null && !planIsCurrent) {
                                    ConsoleNotice("Cambió la selección. Genera otro plan antes de aplicar.")
                                }
                                Button(onClick = { useTarget {
                                    previewed = currentDraft
                                    model.preview(it, profile, packages, fluid, allowLauncher)
                                } }, enabled = ready && paired, modifier = Modifier.fillMaxWidth()) { Text("Previsualizar plan") }
                                if (planIsCurrent && selectedPlan != null) {
                                    val changes = selectedPlan.details.optJSONArray("changes")
                                    if (changes == null || changes.length() == 0) {
                                        Text("No hay cambios aplicables para esta selección.", color = BrujulaMuted,
                                            style = MaterialTheme.typography.bodySmall)
                                    } else Button(onClick = {
                                        confirm = ConfirmAction("Aplicar este plan a la TV",
                                            "${selectedPlan.target.deviceId} · ${selectedPlan.target.host}\n\n${reviewPlan(selectedPlan.details)}",
                                        ) { model.apply(selectedPlan) }
                                    }, enabled = ready, modifier = Modifier.fillMaxWidth()) { Text("Revisar y aplicar") }
                                }
                                OutlinedButton(onClick = {
                                    useTarget { target ->
                                        confirm = ConfirmAction("Restaurar cambios",
                                            "Solo intentará revertir los cambios registrados por Brújula TV en ${target.deviceId} (${target.host}).") {
                                            model.restore(target)
                                        }
                                    }
                                }, enabled = ready && paired, modifier = Modifier.fillMaxWidth()) { Text("Restaurar") }
                            }
                            Section("Automatización autorizada") {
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

                            Section("Instalar apps revisadas") {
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


                        }
                        ConsoleTab.Samsung -> {
                            ConsoleHero(ConsoleTab.Samsung, "Controla tu Samsung",
                                "Mando manual por Wi-Fi para televisores Tizen compatibles.")
                            SamsungRemote(model.engineAvailable, model.busy != null)
                        }
                        ConsoleTab.DNS -> {
                            ConsoleHero(ConsoleTab.DNS, "DNS con filtro",
                                "Elige un perfil y copia los datos. El cambio en la tele es manual.")
                            DnsPanel(model.engineAvailable, model.busy != null)
                        }
                    }
                    if (screen == ConsoleTab.Radar || screen == ConsoleTab.Optimizar) {
                        model.output?.let { result ->
                            TextButton(onClick = { technicalDetails = !technicalDetails }) {
                                Text(if (technicalDetails) "Ocultar detalles técnicos" else "Ver detalles técnicos")
                            }
                            if (technicalDetails) Section("Resultado del motor") {
                                Text(result.toString(2).take(6500), style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                }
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

private fun packageNames(raw: String): List<String> =
    raw.split(',', '\n', ' ').filter(String::isNotBlank).distinct()

private fun reviewPlan(data: JSONObject): String = buildString {
    val changes = data.optJSONArray("changes")
    appendLine("Cambios que se aplicarán:")
    if (changes == null || changes.length() == 0) appendLine("• Ninguno")
    if (changes != null) for (i in 0 until changes.length()) {
        val row = changes.optJSONObject(i) ?: continue
        val key = row.optString("key")
        if (row.optString("kind") == "animation") {
            val label = when (key) {
                "window_animation_scale" -> "Animación de ventanas"
                "transition_animation_scale" -> "Animación de transiciones"
                "animator_duration_scale" -> "Duración de animadores"
                else -> key
            }
            appendLine("• $label: ${row.opt("before")?.takeUnless { it == JSONObject.NULL } ?: "predeterminado"} → ${row.optString("after")}")
        } else {
            appendLine("• Desactivar para el usuario principal: $key")
        }
    }
    val blocked = data.optJSONArray("blocked")
    if (blocked != null && blocked.length() > 0) {
        appendLine()
        appendLine("No se tocarán:")
        for (i in 0 until blocked.length()) {
            val row = blocked.optJSONObject(i) ?: continue
            appendLine("• ${row.optString("package")} · ${row.opt("reason") as? String ?: "Bloqueado"}")
        }
    }
}

@Composable
private fun PackageChoices(rows: JSONArray, selected: List<String>, choose: (String, Boolean) -> Unit) {
    Text("Paquetes detectados", style = MaterialTheme.typography.labelLarge)
    if (rows.length() == 0) Text("No hay sugerencias instaladas para este perfil.",
        style = MaterialTheme.typography.bodySmall, color = BrujulaMuted)
    for (i in 0 until rows.length()) {
        val row = rows.optJSONObject(i) ?: continue
        val name = row.optString("package").takeIf { it.isNotBlank() } ?: continue
        val allowed = row.optBoolean("allowed")
        HorizontalDivider(color = BrujulaBorder)
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Checkbox(checked = name in selected, onCheckedChange = { choose(name, it) }, enabled = allowed)
            Column(Modifier.weight(1f).padding(vertical = 5.dp)) {
                Text(name, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.SemiBold)
                val note = row.opt("reason") as? String
                if (!note.isNullOrBlank()) Text(note, style = MaterialTheme.typography.bodySmall, color = BrujulaMuted)
            }
            LivePill(if (allowed) "Elegible" else "Bloqueado", accent = allowed)
        }
    }
}

@Composable
private fun Field(value: String, write: (String) -> Unit, label: String, type: KeyboardType = KeyboardType.Text,
                  modifier: Modifier = Modifier.fillMaxWidth()) {
    OutlinedTextField(value, write, modifier, label = { Text(label) },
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
    Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = BrujulaPanel)) {
        Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary)
            content()
        }
    }
}
