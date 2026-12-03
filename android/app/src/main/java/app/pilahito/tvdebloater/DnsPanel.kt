package app.pilahito.tvdebloater

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.pilahito.tvdebloater.engine.NativeEngine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.json.JSONObject

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DnsPanel(engineAvailable: Boolean, anotherJob: Boolean) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var provider by rememberSaveable { mutableStateOf("adguard") }
    var result by remember { mutableStateOf<JSONObject?>(null) }
    var message by remember { mutableStateOf("") }
    var pending by remember { mutableStateOf(false) }
    val canRun = engineAvailable && !anotherJob && !pending

    fun callDns(op: String) {
        pending = true
        message = ""
        val chosen = provider
        scope.launch {
            try {
                val options = JSONObject().put("provider", chosen)
                val response = NativeEngine.request(context, op, options = options)
                if (op == "dns_config") {
                    result = response
                } else {
                    val elapsed = response.optLong("elapsed_ms", -1)
                    message = "Respuesta desde el móvil: ${elapsed} ms. No confirma el DNS de la TV."
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                message = e.message.orEmpty().take(500).ifBlank { "No se pudo completar la comprobación." }
            } finally { pending = false }
        }
    }

    Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = BrujulaPanel)) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Elige un perfil", style = MaterialTheme.typography.titleMedium, color = BrujulaCyan)
            Text("Guía para cambiar el DNS desde la tele. No bloquea de forma fiable los anuncios dentro de YouTube.",
                style = MaterialTheme.typography.bodySmall, color = BrujulaMuted)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((key, title) in listOf("adguard" to "AdGuard", "adguard_family" to "AdGuard familiar")) {
                    FilterChip(selected = provider == key, onClick = {
                        provider = key; result = null; message = ""
                    }, label = { Text(title) }, enabled = canRun)
                }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { callDns("dns_config") }, enabled = canRun) { Text("Ver datos para la TV") }
                OutlinedButton(onClick = { callDns("dns_test") }, enabled = canRun) {
                    Text("Probar desde este móvil")
                }
            }
            if (pending) LinearProgressIndicator(Modifier.fillMaxWidth())
            if (message.isNotBlank()) Text(message)
            result?.let { cfg ->
                val ipValue = cfg.optString("primary")
                Text("DNS primario: $ipValue")
                cfg.opt("secondary")?.takeUnless { it == JSONObject.NULL }?.let { Text("DNS secundario: $it") }
                cfg.opt("private_dns")?.takeUnless { it == JSONObject.NULL }?.let { Text("DNS privado por nombre: $it") }
                TextButton(onClick = {
                    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("DNS de la TV",ipValue))
                }) { Text("Copiar IP") }
                Text(cfg.optString("samsung_steps"))
                Text(cfg.optString("rollback"))
                val guide = cfg.optJSONArray("sources")?.optString(0).orEmpty()
                if (guide.startsWith("https://adguard-dns.io/")) {
                    TextButton(onClick = { runCatching { context.startActivity(Intent(Intent.ACTION_VIEW,Uri.parse(guide))) } }) {
                        Text("Guía oficial ↗")
                    }
                }
            }
        }
    }
}
