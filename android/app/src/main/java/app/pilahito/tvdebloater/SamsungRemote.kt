package app.pilahito.tvdebloater

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.unit.dp
import app.pilahito.tvdebloater.engine.NativeEngine
import app.pilahito.tvdebloater.engine.Target
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Philips and Android plan operations never call this Samsung Tizen remote. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SamsungRemote(engineAvailable: Boolean, engineBusy: Boolean) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var host by rememberSaveable { mutableStateOf("") }
    var connectedHost by remember { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf("") }
    val ready = engineAvailable && !engineBusy && !busy

    fun operate(operation: String, options: JSONObject = JSONObject()) {
        if (!ready) return
        val target = runCatching { Target.from(host, "8002", "samsung-" + host.trim().replace('.', '-'), false) }
            .getOrElse { status = it.message ?: "Introduce la IP privada de tu TV."; return }
        busy = true
        status = if (operation == "samsung_connect") "Conectando. Acepta el mando en la pantalla de la TV si te lo pide." else "Enviando comando…"
        scope.launch {
            try {
                val result = NativeEngine.request(context, operation, target, options)
                if (operation == "samsung_connect") {
                    check(result.optBoolean("connected")) { "La TV no confirmó la conexión del mando." }
                    connectedHost = target.host
                    status = "Mando conectado por Wi-Fi."
                } else {
                    check(result.optBoolean("sent")) { "No se pudo enviar el comando." }
                    status = "Comando enviado. Comprueba el efecto en la TV."
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                connectedHost = null
                status = e.message.orEmpty().take(500).ifBlank { "No se pudo utilizar el mando." }
            } finally { busy = false }
        }
    }

    val remoteReady = connectedHost == host.trim()
    Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = BrujulaPanel)) {
        Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically) {
                Text("Mando manual", style = MaterialTheme.typography.titleMedium, color = BrujulaCyan)
                LivePill(if (remoteReady) "Vínculo verificado" else "Sin vincular", accent = remoteReady)
            }
            Text("Solo envía teclas a tu Samsung. No instala ni optimiza la TV.",
                style = MaterialTheme.typography.bodySmall, color = BrujulaMuted)
            OutlinedTextField(host, { host = it.take(15); connectedHost = null; status = "" },
                Modifier.fillMaxWidth(), enabled = !busy, singleLine = true,
                label = { Text("IP privada de tu Samsung") },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { operate("samsung_connect") }, enabled = ready) { Text("Conectar mando") }
                OutlinedButton(onClick = { confirm = true }, enabled = ready) { Text("Autorizar primer vínculo") }
            }
            if (!remoteReady) Text("Conecta la TV para activar las teclas.",
                style = MaterialTheme.typography.bodySmall, color = BrujulaMuted)
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    SamsungKey("Arriba", "up", ready && remoteReady) { operate("samsung_key", JSONObject().put("key", it)) }
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        SamsungKey("Izquierda", "left", ready && remoteReady) { operate("samsung_key", JSONObject().put("key", it)) }
                        SamsungKey("Aceptar", "select", ready && remoteReady) { operate("samsung_key", JSONObject().put("key", it)) }
                        SamsungKey("Derecha", "right", ready && remoteReady) { operate("samsung_key", JSONObject().put("key", it)) }
                    }
                    SamsungKey("Abajo", "down", ready && remoteReady) { operate("samsung_key", JSONObject().put("key", it)) }
                }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for ((key, text) in listOf(
                        "back" to "Atrás", "home" to "Inicio", "volume_down" to "Vol −",
                        "volume_up" to "Vol +", "mute" to "Silenciar",
                    )) SamsungKey(text, key, ready && remoteReady) { operate("samsung_key", JSONObject().put("key", it)) }
                }
            }
            if (status.isNotBlank()) Text(status, style = MaterialTheme.typography.bodySmall)
        }
    }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false },
        title = { Text("Autorizar este Samsung") },
        text = { Text("Autoriza el primer certificado solo si reconoces la IP y tienes la TV delante. Acepta el mando en su pantalla. No se piden contraseñas.") },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text("Cancelar") } },
        confirmButton = {
            Button(onClick = {
                confirm = false
                operate("samsung_connect", JSONObject().put("approve_first_cert", true))
            }, enabled = ready) { Text("Autorizar") }
        },
    )
}

@Composable
private fun SamsungKey(label: String, key: String, enabled: Boolean, send: (String) -> Unit) {
    OutlinedButton(onClick = { send(key) }, enabled = enabled, contentPadding = PaddingValues(horizontal = 10.dp)) {
        Text(label)
    }
}
