package app.pilahito.tvdebloater.engine

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.text.DateFormat
import java.util.Date
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import org.json.JSONObject

class PeriodicTvWork(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val store = NetworkPreferences(applicationContext)
        if (!store.automatic()) return Result.success()
        val target = store.target()?.takeUnless { it.legacy } ?: return Result.success()
        val trusted = store.trustFingerprint() ?: return Result.success()
        val time = DateFormat.getDateTimeInstance().format(Date())
        try {
            NativeEngine.request(
                applicationContext, "auto", target, JSONObject().put("network_id", trusted), trusted
            ) {
                store.automatic() && store.target() == target && store.trustFingerprint() == trusted
            }
            store.saveAutomaticResult("Última ejecución automática: $time.")
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            store.saveAutomaticResult("Automatización omitida el $time. Revisa la Wi-Fi y la conexión de la TV.")
        }
        return Result.success()
    }

    companion object {
        private const val NAME = "tv-work-approved-wifi"
        fun schedule(context: Context) {
            val request = PeriodicWorkRequestBuilder<PeriodicTvWork>(24, TimeUnit.HOURS)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .setInitialDelay(24, TimeUnit.HOURS)
                .build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.UPDATE, request)
        }
        fun cancel(context: Context) = WorkManager.getInstance(context).cancelUniqueWork(NAME)
    }
}
