package app.pilahito.tvdebloater.engine

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import java.io.File
import java.security.MessageDigest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

internal data class ReviewedApk(
    val downloadId: String,
    val archivePath: String,
    val packageName: String,
    val signerSha256: String,
    val fileSha256: String,
    val target: Target,
    val app: String,
)

internal object PackageVerifier {
    fun fingerprint(input: String): String? =
        input.replace(":", "").replace(" ", "").lowercase().takeIf { it.matches(Regex("[0-9a-f]{64}")) }

    private fun toHex(input: ByteArray): String = input.joinToString("") { "%02x".format(it.toInt() and 0xff) }

    @Suppress("DEPRECATION")
    suspend fun review(context: Context, target: Target, app: String, reply: JSONObject): ReviewedApk =
        withContext(Dispatchers.IO) {
            val root = NativeEngine.directory(context).canonicalFile
            val file = File(reply.getString("path")).canonicalFile
            require(file.path.startsWith(root.path + File.separator) && file.isFile && file.length() in 1..536_870_912L) {
                "El archivo recibido no está dentro del almacenamiento privado o supera el límite."
            }
            val hash = MessageDigest.getInstance("SHA-256")
            file.inputStream().buffered().use { input ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    hash.update(buffer, 0, count)
                }
            }
            val digest = toHex(hash.digest())
            require(fingerprint(reply.getString("sha256")) == digest) { "El SHA‑256 del archivo no coincide." }
            val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P)
                PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES else PackageManager.GET_SIGNATURES
            val pkg = context.packageManager.getPackageArchiveInfo(file.absolutePath, flags)
                ?: error("Android no reconoce el paquete o su firma.")
            require(pkg.packageName == reply.getString("expected_package")) { "El paquete no coincide con lo anunciado." }
            val signers = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P)
                pkg.signingInfo?.apkContentsSigners else pkg.signatures
            val signer = signers?.singleOrNull() ?: error("Se requiere exactamente un firmante verificable.")
            val fingerprint = toHex(MessageDigest.getInstance("SHA-256").digest(signer.toByteArray()))
            ReviewedApk(reply.getString("download_id"), file.absolutePath, pkg.packageName, fingerprint, digest, target, app)
        }
}
