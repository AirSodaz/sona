package com.sona.android.app

import android.app.Application
import android.content.Context
import android.util.Log
import androidx.work.Configuration
import com.sona.android.app.composition.SonaAppContainer
import com.sona.android.app.notification.SonaNotificationChannels
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import com.sona.android.adapters.uniffi.logging.UniffiMobileLoggerAdapter

class SonaApplication : Application(), Configuration.Provider {
    companion object {
        private const val TAG = "SonaApplication"

        @Volatile
        var isNativeTlsInitialized: Boolean = false
            private set

        init {
            System.loadLibrary("sona_uniffi_bind")
        }

        @JvmStatic
        private external fun initRustlsPlatformVerifier(context: Context): Boolean
    }

    val container: SonaAppContainer by lazy { SonaAppContainer(this) }

    override fun onCreate() {
        super.onCreate()
        UniffiMobileLoggerAdapter.initialize(BuildConfig.DEBUG)
        try {
            isNativeTlsInitialized = initRustlsPlatformVerifier(this)
            check(isNativeTlsInitialized) {
                "Native TLS certificate verifier (rustls-platform-verifier) failed to initialize"
            }
            Log.i(TAG, "rustls-platform-verifier successfully initialized")
        } catch (e: Throwable) {
            isNativeTlsInitialized = false
            throw IllegalStateException("Failed to initialize native TLS verifier: ${e.message}", e)
        }
        SonaNotificationChannels.createChannels(this)
        CoroutineScope(SupervisorJob() + Dispatchers.Default).launch {
            val policy = runCatching { container.syncPolicy.load() }.getOrNull()
            if (policy != null) {
                container.syncWork.schedulePeriodic(policy)
            } else {
                container.syncWork.schedulePeriodic()
            }
            container.audioImportJobsController.reconcileAndSchedule()
        }
    }
    override val workManagerConfiguration: Configuration
        get() = Configuration.Builder()
            .setWorkerFactory(container.workerFactory)
            .build()
}
