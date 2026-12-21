package com.sona.android.app.feature.settings.localmodels

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.sona.android.app.R
import com.sona.android.app.SonaApplication
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.application.recording.LocalAsrDownloadStage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

class ModelDownloadForegroundService : Service() {
    private val serviceJob = SupervisorJob()
    private val serviceScope = CoroutineScope(serviceJob + Dispatchers.Main.immediate)
    private var foregroundStarted = false
    private var observing = false

    private val coordinator: ModelDownloadCoordinator
        get() = (application as SonaApplication).container.modelDownloadCoordinator

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_PAUSE_ACTIVE -> {
                coordinator.state.value.activeTask?.modelId?.let { coordinator.pause(it) }
                return START_NOT_STICKY
            }
            ACTION_PAUSE_ALL -> {
                coordinator.pauseAll()
                return START_NOT_STICKY
            }
        }

        val current = coordinator.state.value
        if (current.activeTask == null) {
            if (!foregroundStarted) {
                promoteForeground(buildFallbackNotification())
            }
            stopForegroundAndSelf()
            return START_NOT_STICKY
        }

        promoteForeground(buildProgressNotification(current))
        if (!observing) {
            observing = true
            serviceScope.launch {
                coordinator.state.collectLatest { state ->
                    if (state.activeTask == null) {
                        stopForegroundAndSelf()
                    } else {
                        updateNotification(buildProgressNotification(state))
                    }
                }
            }
        }
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            super.onTimeout(startId, fgsType)
        }
        coordinator.pauseAll()
        stopForegroundAndSelf()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        observing = false
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun promoteForeground(notification: Notification) {
        val fgsType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        } else {
            0
        }
        try {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, fgsType)
            foregroundStarted = true
        } catch (_: Exception) {
            stopSelf()
        }
    }

    private fun updateNotification(notification: Notification) {
        if (!foregroundStarted) {
            promoteForeground(notification)
            return
        }
        if (!SonaNotificationChannels.areNotificationsEnabled(this)) return
        try {
            NotificationManagerCompat.from(this).notify(NOTIFICATION_ID, notification)
        } catch (_: SecurityException) {
        }
    }

    private fun stopForegroundAndSelf() {
        if (foregroundStarted) {
            foregroundStarted = false
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        }
        stopSelf()
    }

    private fun buildFallbackNotification(): Notification =
        NotificationCompat.Builder(this, SonaNotificationChannels.CHANNEL_TASKS)
            .setSmallIcon(R.drawable.ic_notification_recording)
            .setContentTitle(getString(R.string.settings_local_models_heading))
            .setContentText(getString(R.string.local_model_downloading))
            .setOnlyAlertOnce(true)
            .setOngoing(true)
            .build()

    private fun buildProgressNotification(state: ModelDownloadManagerState): Notification {
        val active = state.activeTask ?: return buildFallbackNotification()
        val progress = active.progress
        val launchIntent = packageManager.getLaunchIntentForPackage(packageName)
        val contentIntent = launchIntent?.let {
            PendingIntent.getActivity(
                this,
                0,
                it,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }
        val pauseIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, ModelDownloadForegroundService::class.java).setAction(ACTION_PAUSE_ACTIVE),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val cancelAllIntent = PendingIntent.getService(
            this,
            2,
            Intent(this, ModelDownloadForegroundService::class.java).setAction(ACTION_PAUSE_ALL),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val stageText = when {
            active.componentKind == DownloadComponentKind.VAD &&
                progress?.stage == LocalAsrDownloadStage.DOWNLOADING ->
                getString(R.string.local_model_stage_companion_vad)
            active.componentKind == DownloadComponentKind.PUNCTUATION &&
                progress?.stage == LocalAsrDownloadStage.DOWNLOADING ->
                getString(R.string.local_model_stage_companion_punct)
            progress?.stage == LocalAsrDownloadStage.VERIFYING ->
                getString(R.string.local_model_verifying)
            progress?.stage == LocalAsrDownloadStage.INSTALLING ->
                getString(R.string.local_model_installing)
            else -> getString(R.string.local_model_downloading)
        }

        val detailParts = buildList {
            add(stageText)
            if (progress != null && progress.totalBytes > 0L) {
                val pct = ((progress.downloadedBytes * 100) / progress.totalBytes).toInt().coerceIn(0, 100)
                add("$pct%")
            }
            active.speedBytesPerSec?.let { add(formatTransferSpeed(it)) }
            active.etaSeconds?.let { add(formatEtaShort(this@ModelDownloadForegroundService, it)) }
        }
        val title = if (state.queuedModels.isNotEmpty()) {
            getString(
                R.string.local_model_notification_title_with_queue,
                active.displayName,
                state.queuedModels.size,
            )
        } else {
            active.displayName
        }

        val builder = NotificationCompat.Builder(this, SonaNotificationChannels.CHANNEL_TASKS)
            .setSmallIcon(R.drawable.ic_notification_recording)
            .setContentTitle(title)
            .setContentText(detailParts.joinToString(" · "))
            .setContentIntent(contentIntent)
            .setOnlyAlertOnce(true)
            .setOngoing(true)
            .addAction(
                R.drawable.ic_notification_pause,
                getString(R.string.local_model_action_pause),
                pauseIntent,
            )

        if (state.queuedModels.isNotEmpty()) {
            builder.addAction(
                R.drawable.ic_notification_stop,
                getString(R.string.local_model_action_pause_all),
                cancelAllIntent,
            )
        }

        val total = progress?.totalBytes ?: 0L
        val downloaded = progress?.downloadedBytes ?: 0L
        if (total > 0L && progress?.stage == LocalAsrDownloadStage.DOWNLOADING) {
            val pct = ((downloaded * 100) / total).toInt().coerceIn(0, 100)
            builder.setProgress(100, pct, false)
        } else {
            builder.setProgress(100, 0, true)
        }
        return builder.build()
    }

    companion object {
        const val NOTIFICATION_ID = 9528
        const val ACTION_START = "com.sona.android.action.MODEL_DOWNLOAD_START"
        const val ACTION_PAUSE_ACTIVE = "com.sona.android.action.MODEL_DOWNLOAD_PAUSE_ACTIVE"
        const val ACTION_PAUSE_ALL = "com.sona.android.action.MODEL_DOWNLOAD_PAUSE_ALL"
    }
}

class AndroidModelDownloadServiceController(
    context: Context,
) : ModelDownloadServiceController {
    private val appContext = context.applicationContext

    override fun ensureStarted() {
        val intent = Intent(appContext, ModelDownloadForegroundService::class.java)
            .setAction(ModelDownloadForegroundService.ACTION_START)
        try {
            ContextCompat.startForegroundService(appContext, intent)
        } catch (_: Exception) {
            // Best-effort: download still continues in processScope if OS denies FGS launch from background.
        }
    }

    override fun stopIfIdle() {
        val intent = Intent(appContext, ModelDownloadForegroundService::class.java)
        runCatching { appContext.stopService(intent) }
    }
}

internal fun formatTransferSpeed(bytesPerSec: Long): String {
    if (bytesPerSec <= 0L) return ""
    val mib = bytesPerSec.toDouble() / (1_024.0 * 1_024.0)
    return if (mib >= 1.0) {
        String.format(java.util.Locale.getDefault(), "%.1f MB/s", mib)
    } else {
        String.format(java.util.Locale.getDefault(), "%.0f KB/s", bytesPerSec.toDouble() / 1_024.0)
    }
}

internal fun formatEtaShort(context: Context, etaSeconds: Long): String {
    if (etaSeconds <= 0L) return ""
    return when {
        etaSeconds < 60L -> context.getString(R.string.local_model_eta_seconds, etaSeconds.toInt())
        etaSeconds < 3600L -> {
            val mins = (etaSeconds / 60L).toInt()
            val secs = (etaSeconds % 60L).toInt()
            if (secs == 0) {
                context.getString(R.string.local_model_eta_minutes, mins)
            } else {
                context.getString(R.string.local_model_eta_minutes_seconds, mins, secs)
            }
        }
        else -> {
            val hours = (etaSeconds / 3600L).toInt()
            val mins = ((etaSeconds % 3600L) / 60L).toInt()
            context.getString(R.string.local_model_eta_hours_minutes, hours, mins)
        }
    }
}
